//! «История»: что и когда делали с телефона (как journal.py, тот же journal.json).
//! Только на этом ПК, 30 дней, до 2000 записей. Пишем действия, а не каждое нажатие.
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};

use serde_json::{Value, json};

use crate::config::lk;

const KEEP_S: i64 = 30 * 24 * 3600;
const KEEP_N: usize = 2000;
const KEEP_UNKNOWN: usize = 100; // из них об отказах неизвестным: иначе за сутки-двое флуда они вытеснили бы всё остальное
const UNKNOWN: &str = " с неизвестн";

#[derive(Clone)]
struct Item {
    t: i64,
    dev: String,
    text: String,
    kind: String,
}

struct J {
    items: Option<VecDeque<Item>>,
    dirty: bool,
    quiet: HashMap<(String, String), f64>, // (устройство, ключ) → когда писали
    unk_at: f64,
    unk_n: u64,
    unk_hosts: BTreeSet<String>,
}

static J: LazyLock<Mutex<J>> = LazyLock::new(|| {
    Mutex::new(J { items: None, dirty: false, quiet: HashMap::new(), unk_at: 0.0, unk_n: 0, unk_hosts: BTreeSet::new() })
});
static WRITE: Mutex<()> = Mutex::new(()); // запись на диск — по одной, снимок берём внутри

fn now() -> f64 {
    crate::crypto::now_ms() / 1000.0
}

fn path() -> std::path::PathBuf {
    crate::config::data_dir().join("journal.json")
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn items(j: &mut J) -> &mut VecDeque<Item> {
    j.items.get_or_insert_with(|| {
        let raw: Value = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        raw.as_array().into_iter().flatten().filter_map(|x| {
            let t = x.get("t")?.as_f64()? as i64;
            let text = x.get("text")?.as_str()?;
            let s = |k: &str| match x.get(k) {
                Some(Value::String(v)) => v.clone(),
                Some(Value::Null) | None => String::new(),
                Some(v) => v.to_string(),
            };
            Some(Item { t, dev: cut(&s("dev"), 40), text: cut(text, 200), kind: cut(&s("kind"), 20) })
        }).collect()
    })
}

fn to_json(i: &Item) -> Value {
    json!({"t": i.t, "dev": i.dev, "text": i.text, "kind": i.kind})
}

pub fn save() {
    let _w = lk(&WRITE);
    let data: Vec<Value> = {
        let mut j = lk(&J);
        if !j.dirty || j.items.is_none() {
            return;
        }
        j.dirty = false;
        items(&mut j).iter().map(to_json).collect()
    };
    let tmp = path().with_extension("json.tmp");
    if std::fs::write(&tmp, Value::Array(data).to_string()).is_ok() {
        let _ = std::fs::rename(&tmp, path());
    }
}

pub fn add(device: &str, text: &str, kind: &str) {
    {
        let mut j = lk(&J);
        let t = now();
        let list = items(&mut j);
        let (device, text) = (&cut(device, 40), &cut(text, 200));
        if list.back().is_some_and(|i| i.dev == *device && i.text == *text && t as i64 - i.t < 10) {
            return; // то же самое подряд — одна запись
        }
        list.push_back(Item { t: t as i64, dev: device.clone(), text: text.clone(), kind: kind.into() });
        let old = t as i64 - KEEP_S;
        while list.front().is_some_and(|i| i.t < old) {
            list.pop_front();
        }
        while list.len() > KEEP_N {
            drop_one(list);
        }
        j.dirty = true;
    }
    std::thread::spawn(save);
}

/// Места нет — уходит самая старая запись того, у кого их больше всего: один телефон не вытеснит чужие.
fn drop_one(list: &mut VecDeque<Item>) {
    let mut n: HashMap<&str, usize> = HashMap::new();
    list.iter().for_each(|i| *n.entry(&i.dev).or_default() += 1);
    let most = n.into_iter().max_by_key(|x| x.1).map(|x| x.0.to_string());
    if let Some(i) = list.iter().position(|i| Some(&i.dev) == most.as_ref()) {
        list.remove(i);
    }
}

pub fn get(limit: usize) -> Vec<Value> {
    let mut j = lk(&J);
    items(&mut j).iter().rev().take(limit).map(to_json).collect()
}

pub fn clear() {
    {
        let mut j = lk(&J);
        items(&mut j).clear();
        j.dirty = true;
    }
    save();
}

fn base(p: &Value) -> String {
    let s = p.as_str().unwrap_or("").replace('\\', "/");
    let b = s.rsplit('/').next().unwrap_or("").trim();
    if b.is_empty() { "файл".into() } else { b.into() }
}

/// true — пора записать. extend: окно отсчитываем от последнего раза (пишем, только когда была пауза).
fn once(dev: &Value, key: &str, every: f64, extend: bool) -> bool {
    let k = (dev["id"].as_str().unwrap_or("").to_string(), key.to_string());
    let t = now();
    let mut j = lk(&J);
    if t - j.quiet.get(&k).copied().unwrap_or(0.0) < every {
        if extend {
            j.quiet.insert(k, t);
        }
        return false;
    }
    if j.quiet.len() > 2000 {
        j.quiet.clear();
    }
    j.quiet.insert(k, t);
    true
}

/// Подпись папки для истории: «downloads» → «Загрузки» (ставит main).
pub static ROOT_LABEL: Mutex<Option<fn(&str) -> Option<String>>> = Mutex::new(None);

fn folder(body: &Value) -> String {
    let root = match &body["root"] {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        v => v.to_string(),
    };
    let label = (*lk(&ROOT_LABEL)).and_then(|f| f(&root)).unwrap_or(root);
    // лишние «/», «.» и пробелы убираем: ими имя файла можно было вытолкнуть за край записи
    let rel = body["path"].as_str().unwrap_or("").split(['/', '\\']).map(str::trim).filter(|p| !p.is_empty() && *p != ".").collect::<Vec<_>>().join("\\");
    let n = rel.chars().count();
    let rel = if n > 140 { format!("…{}", rel.chars().skip(n - 140).collect::<String>()) } else { rel }; // важнее конец — само имя
    if rel.is_empty() { label } else { format!("{label}\\{rel}") }
}

/// (текст, вид) для успешной команды телефона или None — не записываем.
fn describe(path: &str, body: &Value, r: &Value, dev: &Value) -> Option<(String, &'static str)> {
    let k = |text: String, kind: &'static str| Some((text, kind));
    match path {
        "status" if body["widget"] == true => None, // виджет спрашивает сам каждые полчаса — это не человек
        "status" => once(dev, "hello", 900.0, true).then(|| ("Телефон подключился к ПК".into(), "device")),
        "device/leave" => (r["ok"] == true).then(|| ("Телефон отключился от ПК".into(), "device")),
        "power/lock" => k("Блокировка ПК".into(), "power"),
        "unlock/open" => (r["already"] != true).then(|| ("ПК открыт с телефона".into(), "power")),
        "power/sleep" => k("Спящий режим".into(), "power"),
        "power/quiet" => k(if body["on"] == true { "Отдых включён" } else { "Отдых выключен" }.into(), "power"),
        "power/calm" => k(if body["on"] == true { "Тихий режим включён" } else { "Тихий режим выключен" }.into(), "power"),
        "power/screen" => k(if body["on"] == true { "Экран ПК включён" } else { "Экран ПК погашен" }.into(), "power"),
        "power/shutdown" => {
            let d = r["delay_s"].as_f64().unwrap_or(0.0);
            k(if d == 0.0 { "Выключение ПК".into() } else { format!("Выключение ПК через {} мин", ((d / 60.0).round() as i64).max(1)) }, "power")
        }
        "power/when" => k(r["message"].as_str().filter(|m| !m.is_empty()).unwrap_or("Выключение по условию").into(), "power"),
        "power/cancel" => (r["ok"] == true).then(|| ("Выключение отменено".into(), "power")),
        "apps/list" => once(dev, path, 600.0, false).then(|| ("Просмотр запущенных программ (диспетчер задач)".into(), "look")),
        "apps/kill" => (r["closed"].as_u64().unwrap_or(0) > 0).then(|| (format!("Закрыта программа {}", base(&body["exe"])), "apps")),
        "games/list" => once(dev, path, 600.0, false).then(|| ("Просмотр библиотеки Steam".into(), "look")),
        "launcher/list" => once(dev, path, 600.0, false).then(|| ("Просмотр списка программ".into(), "look")),
        "games/launch" | "launcher/open" => {
            let m = r["message"].as_str().unwrap_or("");
            let name = m.strip_prefix("Запускаю ").or_else(|| m.strip_prefix("Открываю ")).unwrap_or(m);
            k(if path == "games/launch" { format!("Запуск {name}") } else { format!("Открыта программа {name}") }, "apps")
        }
        "history" => once(dev, path, 600.0, false).then(|| ("Просмотр графиков температуры и нагрузки".into(), "look")),
        "files/roots" => once(dev, path, 300.0, false).then(|| ("Открыты «Файлы»".into(), "look")),
        "files/search" => (r["id"].is_string() && once(dev, path, 120.0, false)).then(|| ("Поиск файлов на ПК".into(), "look")),
        "files/list" => {
            let f = cut(&folder(body), 200);
            once(dev, &format!("dir\u{0}{f}"), 120.0, false).then(|| (format!("Открыта папка {f}"), "look"))
        }
        "files/offer" => k(format!("Запрос на отправку файлов на ПК: {} шт.", body["files"].as_array().map_or(0, |a| a.len())), "files"),
        "files/finish" => k(format!("Принят файл {} → {}", r["name"].as_str().filter(|n| !n.is_empty()).unwrap_or("файл"), r["to"].as_str().unwrap_or("")), "files"),
        // с начала — всегда запись; с середины (докачка) — если давно не записывали: иначе хватило бы начать со второго байта
        "files/get" => {
            let f = folder(body);
            (first_chunk(body) | once(dev, &format!("get\u{0}{f}"), 600.0, true)).then(|| (format!("Скачан на телефон: {f}"), "files"))
        }
        "files/recent" | "files/thumb" => once(dev, "peek", 600.0, false).then(|| ("Просмотр превью файлов".into(), "look")),
        "files/out_get" if first_chunk(body) || once(dev, &format!("out\u{0}{}", body["id"].as_str().unwrap_or("")), 600.0, true) =>
            k(format!("Скачан на телефон: {}", crate::files::OUTBOX.name(body["id"].as_str().unwrap_or("")).unwrap_or_else(|| "файл".into())), "files"),
        "files/open_inbox" => k(format!("Открыта папка {} на ПК", r["to"].as_str().unwrap_or("")), "files"),
        "clip/set" => k("Текст отправлен в буфер обмена ПК".into(), "clip"),
        "clip/get" => r["text"].as_str().is_some_and(|t| !t.is_empty()).then(|| ("Текст из буфера ПК взят на телефон".into(), "clip")),
        "screen/session" => k("Открыт экран ПК — трансляция и управление".into(), "screen"),
        "screen/shot" => {
            let w = body["w"].as_f64().unwrap_or(640.0);
            if w > 400.0 { // главной хватает 360
                k("Скриншот экрана ПК сохранён на телефон".into(), "screen")
            } else {
                // маленькая картинка экрана на главной Nyx — обновляется при каждом открытии приложения
                once(dev, "mini", 1800.0, false).then(|| ("Мини-картинка экрана на главной Nyx (приложение открыто)".into(), "screen"))
            }
        }
        "plugins/action" => {
            if r["ok"] == false {
                return None;
            }
            let t = r["log"].as_str().map(String::from)
                .unwrap_or_else(|| format!("Плагин {}: {}", body["id"].as_str().unwrap_or("?"), body["name"].as_str().unwrap_or("?")));
            k(cut(&t, 160), "apps")
        }
        "input" => once(dev, path, 120.0, true).then(|| ("Управление мышью и клавиатурой ПК".into(), "screen")),
        _ => None,
    }
}

fn first_chunk(body: &Value) -> bool {
    matches!(body.get("offset"), None | Some(Value::Null)) || body["offset"] == 0
}

/// Подключение нового телефона: удачное — всегда, неудачные попытки — не чаще раза в минуту с каждого адреса.
pub fn note_pair(host: &str, by_password: bool, ok: bool) {
    let what = match (ok, by_password) {
        (true, true) => "Подключён телефон по паролю",
        (true, false) => "Подключён телефон по коду",
        (false, true) => "Неверный пароль при подключении телефона",
        (false, false) => "Неверный код при подключении телефона",
    };
    if ok || once(&json!({"id": host}), if by_password { "badpw" } else { "badcode" }, 60.0, false) {
        add(host, what, if ok { "device" } else { "warn" });
    }
}

fn dev_name(dev: &Value) -> &str {
    dev["name"].as_str().unwrap_or("Телефон")
}

pub fn note(path: &str, body: &Value, result: &Value, dev: &Value) {
    if let Some((text, kind)) = describe(path, body, result, dev) {
        add(dev_name(dev), &text, kind);
    }
}

/// Отказ, который стоит видеть: закрытая папка, неподтверждённая отправка, неверный пароль Windows.
pub fn note_denied(path: &str, body: &Value, detail: &str, dev: &Value) {
    if detail == "Нет доступа" && path.starts_with("files/") {
        let f = cut(&folder(body), 200);
        if once(dev, &format!("deny\u{0}{f}"), 300.0, false) {
            add(dev_name(dev), &format!("Отказано в доступе к закрытой папке: {f}"), "warn");
        }
    } else if path == "files/start" && detail.to_lowercase().contains("подтверд") && once(dev, "unoffered", 300.0, false) {
        add(dev_name(dev), "Попытка отправить файл без подтверждения на ПК — отклонена", "warn");
    } else if path.starts_with("unlock/") && detail.contains("пароль. Нужен") {
        add(dev_name(dev), "Неверный пароль Windows с телефона", "warn");
    }
}

/// Запрос с ключом, которого ПК не знает. Не чаще одной записи в минуту на всех вместе:
/// флуд с разных адресов не сотрёт настоящую историю.
pub fn note_unknown(host: &str) {
    let (n, hosts) = {
        let mut j = lk(&J);
        let t = now();
        j.unk_n += 1;
        if j.unk_hosts.len() < 20 {
            j.unk_hosts.insert(if host.is_empty() { "?".into() } else { host.into() });
        }
        if t - j.unk_at < 60.0 {
            return;
        }
        j.unk_at = t;
        (std::mem::take(&mut j.unk_n), std::mem::take(&mut j.unk_hosts))
    };
    let hosts: Vec<String> = hosts.into_iter().collect();
    let mut who = hosts.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if hosts.len() > 3 {
        who += " и др.";
    }
    let text = if n == 1 { "Отклонён запрос с неизвестного устройства".to_string() } else { format!("Отклонено запросов с неизвестных устройств: {n}") };
    forget_unknown(items(&mut lk(&J)));
    add(&who, &text, "warn");
}

/// Освободить место для ещё одной записи об отказе неизвестным.
fn forget_unknown(list: &mut VecDeque<Item>) {
    let is = |i: &Item| i.kind == "warn" && i.text.contains(UNKNOWN);
    let mut extra = (list.iter().filter(|i| is(i)).count() + 1).saturating_sub(KEEP_UNKNOWN);
    list.retain(|i| {
        let drop = extra > 0 && is(i);
        extra -= drop as usize;
        !drop
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padding_does_not_hide_the_name() {
        let f = folder(&json!({"root": "r", "path": format!("a/{}secret.txt", "./ /".repeat(200))}));
        assert_eq!(f, "r\\a\\secret.txt");
        let f = folder(&json!({"root": "r", "path": format!("{}/secret.txt", "a".repeat(400))}));
        assert!(f.ends_with("secret.txt") && f.chars().count() < 150);
        assert_eq!(base(&json!("x/   game.exe")), "game.exe");
        let mut l: VecDeque<Item> = ["old", "spam", "spam", "old"].map(|d| Item { t: 0, dev: d.into(), text: String::new(), kind: String::new() }).into();
        l.push_back(l[1].clone());
        drop_one(&mut l);
        assert_eq!(l.iter().map(|i| i.dev.as_str()).collect::<Vec<_>>(), ["old", "spam", "old", "spam"]);
    }

    #[test]
    fn unknown_do_not_push_out_history() {
        let item = |text: &str, kind: &str| Item { t: 0, dev: String::new(), text: text.into(), kind: kind.into() };
        let mut l: VecDeque<Item> = [item("Спящий режим", "power")].into();
        l.extend((0..KEEP_UNKNOWN + 5).map(|_| item("Отклонено запросов с неизвестных устройств: 7", "warn")));
        l.push_back(item("Отклонён запрос с неизвестного устройства", "warn"));
        l.push_back(item("Отказано в доступе к закрытой папке: C", "warn"));
        forget_unknown(&mut l);
        assert_eq!(l.len(), KEEP_UNKNOWN - 1 + 2);
        assert!(l[0].kind == "power" && l.back().unwrap().text.starts_with("Отказано"));
    }
}

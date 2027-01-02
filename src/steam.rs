//! Steam: установленные игры (appmanifest_*.acf), что качается, какие игры запущены (как procs.py / watch.py).
use crate::config::lk;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};

/// Не игры: библиотеки, Proton, SDK, обои, VR.
pub static NOT_GAMES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)redistributable|proton|steamworks|steam linux runtime|sdk|dedicated server|soundtrack|wallpaper engine|steamvr").unwrap()
});
static PATH_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""path"\s+"([^"]+)""#).unwrap());

pub fn steam_dir() -> Option<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    for (root, key, val) in [(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
                             (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath")] {
        if let Ok(k) = RegKey::predef(root).open_subkey(key) {
            if let Ok(p) = k.get_value::<String, _>(val) {
                let p = PathBuf::from(p.replace('/', "\\"));
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn read(p: &Path) -> String {
    std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// Папки библиотек Steam (основная + из libraryfolders.vdf).
pub fn libraries() -> Vec<PathBuf> {
    let Some(root) = steam_dir() else { return vec![] };
    let mut libs = vec![root.clone()];
    let vdf = read(&root.join("steamapps").join("libraryfolders.vdf"));
    for c in PATH_RE.captures_iter(&vdf) {
        let p = PathBuf::from(c[1].replace("\\\\", "\\").replace('/', "\\"));
        if !libs.iter().any(|l| l.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
            libs.push(p);
        }
    }
    libs
}

static KV_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""(\w+)"\s+"([^"]*)""#).unwrap());

/// Поля appmanifest: первое вхождение каждого ключа (как re.search в Python).
fn parse_acf(acf: &str) -> std::collections::HashMap<String, String> {
    let mut m = std::collections::HashMap::new();
    for c in KV_RE.captures_iter(acf) {
        m.entry(c[1].to_string()).or_insert_with(|| c[2].to_string());
    }
    m
}

/// Ход загрузки в процентах; None — не качается. Качается = UpdateRunning(256) или UpdateStarted(1024), не на паузе (512).
/// Всё скачано, а флаги ещё стоят — Steam устанавливает: это ещё не «докачал», 100%.
fn progress(flags: u64, todo: u64, done: u64) -> Option<u64> {
    (flags & (256 | 1024) != 0 && flags & 512 == 0 && todo > 0)
        .then(|| if done >= todo { 100 } else { ((done as f64 * 100.0 / todo as f64) as u64).min(99) })
}

/// Сколько байт загрузки уже пришло, по журналу Steam. В файл игры он пишет это лишь при паузе, и час загрузки там стоит 0.
/// В журнале — с чего начал («update started : download 140/36466») и раз в минуту средняя скорость за неё.
fn logged(log: &str, app: u64) -> Option<u64> {
    let secs = |l: &str| -> Option<i64> {
        let mut t = l.get(12..20)?.split(':').map(|x| x.parse::<i64>().ok());
        Some(t.next()?? * 3600 + t.next()?? * 60 + t.next()??)
    };
    let mine = format!(" AppID {app} update started : download ");
    let lines: Vec<&str> = log.lines().collect();
    let from = lines.iter().rposition(|l| l.contains(&mine))?;
    let mut done = lines[from].split_once(&mine)?.1.split('/').next()?.parse::<u64>().ok()? as f64;
    let (mut at, stop) = (secs(lines[from])?, format!(" AppID {app} update canceled"));
    for l in &lines[from + 1..] {
        if l.contains(&stop) || l.contains(" update started : download ") {
            break;                     // пауза или очередь другой игры: дальше скорость не наша
        }
        let Some((_, rate)) = l.split_once("] Current download rate: ") else { continue };
        let (Some(t), Some(mbps)) = (secs(l), rate.split(' ').next().and_then(|r| r.parse::<f64>().ok())) else { continue };
        done += mbps * 125_000.0 * (t - at).rem_euclid(86_400).min(120) as f64;
        at = t;
    }
    Some(done as u64)
}

static GAMES: Mutex<Option<(Instant, Vec<Value>)>> = Mutex::new(None);

/// Установленные игры: [{id, name, last, update?}], недавние первыми. Кэш 5 с (видно, как идёт загрузка).
pub fn games() -> Vec<Value> {
    let mut g = lk(&GAMES);
    if let Some((at, list)) = g.as_ref() {
        if at.elapsed() < Duration::from_secs(5) {
            return list.clone();
        }
    }
    let mut out: Vec<(i64, String, Value)> = vec![];
    let mut seen = std::collections::HashSet::new();
    let mut log: Option<String> = None;        // журнал читаем, только если что-то качается
    for lib in libraries() {
        let apps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&apps) else { continue };
        for e in rd.flatten() {
            let fname = e.file_name().to_string_lossy().into_owned();
            if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                continue;
            }
            let acf = parse_acf(&read(&e.path()));
            let num = |k: &str| acf.get(k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            let (Some(id), Some(name)) = (acf.get("appid").cloned(), acf.get("name").filter(|n| !n.is_empty()).cloned()) else { continue };
            let Ok(id_n) = id.parse::<u64>() else { continue };
            if NOT_GAMES.is_match(&name) || !seen.insert(id_n) {
                continue;
            }
            let last = num("LastPlayed") as i64;
            let mut game = json!({"id": id_n, "name": name, "last": last, "dir": acf.get("installdir").cloned().unwrap_or_default()});
            let (flags, todo, done) = (num("StateFlags"), num("BytesToDownload"), num("BytesDownloaded"));
            if let Some(mut pct) = progress(flags, todo, done) {
                if pct < 99 {
                    let log = log.get_or_insert_with(|| steam_dir().map(|d| read(&d.join("logs").join("content_log.txt"))).unwrap_or_default());
                    // оценка: «всё скачано» по ней не говорим
                    let guess = logged(log, id_n).unwrap_or(0).min(todo - 1);
                    pct = progress(flags, todo, done.max(guess)).unwrap_or(pct);
                }
                game["update"] = json!(pct);
            }
            // 4 — установлена полностью; Steam сам пишет, когда закончил и сколько качал
            if flags == 4 && todo > 0 {
                game["got"] = json!([num("LastUpdated"), todo]);
            }
            out.push((last, name.to_lowercase(), game));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let list: Vec<Value> = out.into_iter().map(|x| x.2).collect();
    *g = Some((Instant::now(), list.clone()));
    list
}

/// Что качается прямо сейчас: [{name, pct}].
pub fn downloading() -> Vec<Value> {
    games().iter().filter_map(|g| Some(json!({"name": g["name"], "pct": g.get("update")?}))).collect()
}

/// StateFlags всех приложений Steam, включая те, что в списке игр не показываем (SDK, серверы, SteamVR).
fn app_flags() -> std::collections::HashMap<u64, u64> {
    let mut out = std::collections::HashMap::new();
    for lib in libraries() {
        let Ok(rd) = std::fs::read_dir(lib.join("steamapps")) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_prefix("appmanifest_").and_then(|n| n.strip_suffix(".acf")).and_then(|n| n.parse().ok()) else { continue };
            let acf = parse_acf(&read(&e.path()));
            out.insert(id, acf.get("StateFlags").and_then(|v| v.parse().ok()).unwrap_or(0));
        }
    }
    out
}

/// Ожидание «Steam всё докачал» для выключения ПК. Ошибка здесь стоит чужой работы, поэтому «не качается» — ещё не «готово»:
/// ждём, пока каждая начатая загрузка станет установленной. Пауза, закрытый Steam, пропавший файл — ждём дальше.
pub struct Downloads(std::collections::HashSet<u64>);

impl Downloads {
    /// None — Steam закрыт или ничего не качает.
    pub fn now() -> Option<Self> {
        let mut d = Self(Default::default());
        d.settled(&app_flags());
        (!d.0.is_empty() && is_running()).then_some(d)
    }

    pub fn finished(&mut self) -> bool {
        self.settled(&app_flags())
    }

    fn settled(&mut self, apps: &std::collections::HashMap<u64, u64>) -> bool {
        // начатые по ходу дела (очередь Steam) тоже ждём; на паузе с самого начала — нет
        self.0.extend(apps.iter().filter(|(_, f)| **f & (256 | 1024) != 0 && **f & 512 == 0).map(|(id, _)| *id));
        // 4 — установлена; 2 и 256…1024, 65536… — нужно обновление, качается, пауза, проверка, установка
        const UNFINISHED: u64 = 2 | 256 | 512 | 1024 | 0x7F_0000;
        self.0.iter().all(|id| apps.get(id).is_some_and(|f| f & 4 != 0 && f & UNFINISHED == 0))
    }
}

/// Запущен ли сам Steam: закрытый посреди загрузки, он оставляет в файлах игры «качается».
pub fn is_running() -> bool {
    crate::apps::exe_paths().iter().any(|p| p.to_ascii_lowercase().ends_with("\\steam.exe"))
}

/// Корни «steamapps\common\» в нижнем регистре, с разделителем на конце.
fn common_roots() -> Vec<String> {
    libraries().into_iter()
        .map(|l| format!("{}\\", l.join("steamapps").join("common").to_string_lossy().replace('/', "\\").to_ascii_lowercase()))
        .collect()
}

/// Имена папок запущенных игр Steam (Wallpaper Engine, SteamVR и т.п. — не игры).
pub fn running_games() -> Vec<String> {
    let roots = common_roots();
    if roots.is_empty() {
        return vec![];
    }
    let mut found = vec![];
    for exe in crate::apps::exe_paths() {
        // to_ascii_lowercase не меняет длину строки в байтах — срез по смещению ниже безопасен
        let low = exe.to_ascii_lowercase();
        for r in &roots {
            if let Some(rest) = low.strip_prefix(r.as_str()) {
                let n = rest.split('\\').next().unwrap_or("").len();
                // имя папки — из исходного пути (с родным регистром, как показывает Steam)
                let start = exe.len() - rest.len();
                let folder = &exe[start..start + n];
                if !NOT_GAMES.is_match(folder) && !found.iter().any(|f: &String| f == folder) {
                    found.push(folder.to_string());
                }
                break;
            }
        }
    }
    found.sort(); // порядок процессов случайный — без сортировки имя игры на графике прыгало бы
    found
}

/// Что Steam докачал позже since (unix, с). Мелкие обновления не считаем: они идут почти каждый день.
pub fn done_since(since: i64) -> Vec<Value> {
    const MIN: u64 = 20 << 20;
    games().iter().filter_map(|g| {
        let at = g["got"][0].as_i64()?;
        (at > since && g["got"][1].as_u64()? >= MIN).then(|| json!({"id": g["id"], "name": g["name"], "at": at}))
    }).collect()
}

/// Игра по имени её папки: (номер, название как в Steam).
pub fn by_folder(dir: &str) -> Option<(Value, Value)> {
    games().iter().find(|g| g["dir"].as_str().is_some_and(|d| d.eq_ignore_ascii_case(dir))).map(|g| (g["id"].clone(), g["name"].clone()))
}

fn playtime_in(vdf: &str, appid: u64) -> Option<u64> {
    Regex::new(&format!(r#""{appid}"\s*\{{[^{{}}]*?"Playtime"\s+"(\d+)""#)).ok()?.captures(vdf)?[1].parse().ok()
}

/// Сколько минут всего наиграно, по записям Steam для того, кто сейчас в него вошёл. Раз в 5 минут: файл большой, а меняется редко.
pub fn playtime(appid: u64) -> Option<u64> {
    type Seen = Option<(Instant, u64, Option<u64>)>;
    static SEEN: Mutex<Seen> = Mutex::new(None);
    let mut seen = lk(&SEEN);
    if let Some((at, id, n)) = *seen && id == appid && at.elapsed() < Duration::from_secs(300) {
        return n;
    }
    let n = (|| {
        let user: u32 = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam\ActiveProcess").ok()?.get_value("ActiveUser").ok()?;
        playtime_in(&read(&steam_dir()?.join("userdata").join(user.to_string()).join("config").join("localconfig.vdf")), appid)
    })();
    *seen = Some((Instant::now(), appid, n));
    n
}

pub fn game_name() -> Option<String> {
    running_games().into_iter().next()
}

/// Запуск установленной игры через steam://rungameid/<id>.
pub fn launch(appid: u64) -> Result<String, String> {
    let name = games().into_iter().find(|g| g["id"].as_u64() == Some(appid))
        .and_then(|g| g["name"].as_str().map(String::from)).ok_or("Игра не найдена")?;
    crate::procs::shell_open(&format!("steam://rungameid/{appid}")).map_err(|_| "Steam не запустился".to_string())?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_waits_for_every_download() {
        let apps = |l: &[(u64, u64)]| l.iter().copied().collect::<std::collections::HashMap<_, _>>();
        let mut d = Downloads(Default::default());
        assert!(!d.settled(&apps(&[(1, 1026), (2, 4), (3, 1026 | 512)])));
        assert_eq!(d.0.len(), 1); // стоявшую на паузе не ждём
        assert!(!d.settled(&apps(&[(1, 1026 | 512), (2, 4)]))); // поставили на паузу — это не «докачал»
        assert!(!d.settled(&apps(&[(2, 4)]))); // файл пропал
        assert!(!d.settled(&apps(&[(1, 0), (2, 4)]))); // не прочитался
        assert!(!d.settled(&apps(&[(1, 4), (2, 1030)]))); // следом началась другая
        assert!(!d.settled(&apps(&[(1, 4), (2, 6)])));
        assert!(d.settled(&apps(&[(1, 4), (2, 4)])));
    }

    #[test]
    fn playtime_is_of_the_right_game() {
        let v = "\"apps\"\n{\n\"92\"\n{\n\"cloud\"\n{\n\"x\"\t\"1\"\n}\n}\n\"920\"\n{\n\"LastPlayed\"\t\t\"17\"\n\"Playtime\"\t\t\"350\"\n}\n\"20\"\n{\n\"Playtime\"\t\t\"5\"\n}\n}";
        assert_eq!((playtime_in(v, 920), playtime_in(v, 20), playtime_in(v, 92), playtime_in(v, 1)), (Some(350), Some(5), None, None));
    }

    #[test]
    fn progress_from_the_log() {
        let log = "[2027-01-02 23:58:50] AppID 7 update started : download 0/9000000000, store 0/0\n\
                   [2027-01-02 23:59:00] Current download rate: 80.000 Mbps\n\
                   [2027-01-02 23:59:30] AppID 7 update canceled : Disabled (Suspended)\n\
                   [2027-01-02 23:59:40] AppID 7 update started : download 300000000/9000000000, store 0/0\n\
                   [2027-01-02 23:59:50] Current download rate: 80.000 Mbps\n\
                   [2027-01-03 00:00:50] Current download rate: 160.000 Mbps\n\
                   [2027-01-03 00:00:55] stats: (CDN, 11) x: 5 Bytes\n\
                   [2027-01-03 00:01:00] AppID 77 update started : download 0/500, store 0/0\n\
                   [2027-01-03 00:01:50] Current download rate: 800.000 Mbps\n";
        assert_eq!(logged(log, 7), Some(300_000_000 + 100_000_000 + 1_200_000_000)); // через полночь, чужая скорость не в счёт
        assert_eq!((logged(log, 1), logged("", 7), logged("мусор AppID 7 update started : download x/", 7)), (None, None, None));
    }

    #[test]
    fn progress_covers_install() {
        assert_eq!(progress(4, 100, 100), None); // установлена
        assert_eq!(progress(1026, 200, 50), Some(25));
        assert_eq!(progress(1026, 1000, 999), Some(99)); // 100 — только когда скачано всё
        assert_eq!(progress(1026, 200, 200), Some(100)); // скачано, идёт установка
        assert_eq!(progress(1026 | 512, 200, 50), None); // пауза
        assert_eq!(progress(1026, 0, 0), None);
    }
}

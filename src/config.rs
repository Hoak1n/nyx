//! Настройки Nyx: %APPDATA%\Nyx\config.json — тот же файл, что у Python-версии
//! (ключи ПК, подключённые телефоны, пароль), поэтому переезд незаметен для телефона.
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::{Map, Value, json};

pub const APP_NAME: &str = "Nyx";
const OLD_NAME: &str = "Pult";
pub const DEFAULT_PORT: u16 = 8765;

/// Замок, который не «отравляется»: если поток упал под замком, остальные запросы продолжают работать.
pub fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn data_dir() -> PathBuf {
    DATA_DIR
        .get_or_init(|| {
            let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
            let (d, old) = (base.join(APP_NAME), base.join(OLD_NAME));
            let mut dir = d.clone();
            if !d.exists() && old.is_dir() && std::fs::rename(&old, &d).is_err() {
                dir = old; // старая папка занята — работаем в ней
            }
            let _ = std::fs::create_dir_all(&dir);
            dir
        })
        .clone()
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

/// Настройки в памяти + запись на диск. Всё под одним замком.
pub struct Config {
    pub v: Mutex<Map<String, Value>>,
}

fn token(n: usize) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(crate::crypto::random_bytes(n))
}

impl Config {
    pub fn load() -> Config {
        let path = config_path();
        let mut cfg: Map<String, Value> = match std::fs::read(&path) {
            Ok(b) => match serde_json::from_slice::<Value>(&b) {
                Ok(Value::Object(m)) => m,
                _ => {
                    // побит — не затираем молча: откладываем копию (там ключи и пароль)
                    let ts = crate::crypto::now_ms() as u64 / 1000;
                    let _ = std::fs::rename(&path, path.with_extension(format!("json.broken-{ts}")));
                    Map::new()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
            Err(e) => {
                // файл есть, но на миг занят (антивирус, другой Nyx) — ни в коем случае не затираем ключи
                let mut last = e;
                let mut got = None;
                for _ in 0..20 {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    match std::fs::read(&path) {
                        Ok(b) => {
                            got = Some(b);
                            break;
                        }
                        Err(e) => last = e,
                    }
                }
                match got.map(|b| serde_json::from_slice::<Value>(&b)) {
                    Some(Ok(Value::Object(m))) => m,
                    _ => {
                        eprintln!("Nyx: не читается {} ({last})", path.display());
                        std::process::exit(1);
                    }
                }
            }
        };
        let mut changed = false;
        let mut set = |k: &str, v: Value| {
            let empty = match cfg.get(k) {
                None | Some(Value::Null) => true,
                Some(Value::String(s)) => s.is_empty(),
                Some(Value::Number(n)) => n.as_u64() == Some(0),
                _ => false,
            };
            if empty {
                cfg.insert(k.into(), v);
                changed = true;
            }
        };
        set("pc_id", json!(hex::encode(crate::crypto::random_bytes(6))));
        set("local_token", json!(token(24)));
        set("port", json!(DEFAULT_PORT));
        set("pc_name", json!(hostname()));
        if !cfg.contains_key("devices") {
            cfg.insert("devices".into(), json!([]));
        }
        let c = Config { v: Mutex::new(cfg) };
        if changed {
            save(lk(&c.v));
        }
        c
    }

    pub fn get_str(&self, k: &str) -> String {
        lk(&self.v).get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
    }

    pub fn get_bool(&self, k: &str, default: bool) -> bool {
        lk(&self.v).get(k).and_then(|v| v.as_bool()).unwrap_or(default)
    }

    pub fn port(&self) -> u16 {
        lk(&self.v).get("port").and_then(|v| v.as_u64()).map(|p| p as u16).unwrap_or(DEFAULT_PORT)
    }
}

static SEQ: AtomicU64 = AtomicU64::new(1);
/// (записанный номер, самый свежий снимок: номер и текст)
static DISK: Mutex<(u64, u64, String)> = Mutex::new((0, 0, String::new()));

/// Записать настройки: снимок берём под замком настроек, а пишем на диск уже без него
/// (диск не держит остальные запросы). Пишем всегда самый свежий из известных снимков:
/// если чья-то запись не удалась, следующая не вернёт на диск старое. Атомарно: временный файл → rename.
pub fn save(g: MutexGuard<'_, Map<String, Value>>) {
    let text = serde_json::to_string_pretty(&*g).unwrap_or_default();
    let seq = SEQ.fetch_add(1, Ordering::SeqCst); // берётся под замком — порядок снимков верный
    drop(g);
    if text.is_empty() {
        return;
    }
    {
        let mut d = lk(&DISK);
        if seq > d.1 {
            d.1 = seq;
            d.2 = text;
        }
    }
    flush();
}

/// Дописать на диск то, что ещё не записано. false — не вышло: после перезапуска вернулось бы старое.
pub fn flush() -> bool {
    let mut d = lk(&DISK);
    if d.0 >= d.1 {
        return true; // свежее уже на диске
    }
    let path = config_path();
    let tmp = path.with_extension("json.tmp");
    // sync_all: без него при пропаже питания после rename на месте настроек остался бы пустой файл — без ключей и телефонов
    let write = || {
        let mut f = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut f, d.2.as_bytes())?;
        f.sync_all()
    };
    if let Err(e) = write() {
        eprintln!("Nyx: не удалось сохранить настройки ({e})");
        return false;
    }
    for _ in 0..5 {
        if std::fs::rename(&tmp, &path).is_ok() {
            d.0 = d.1;
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50)); // файл на миг занят
    }
    eprintln!("Nyx: не удалось сохранить настройки");
    false
}

pub fn hostname() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "ПК".into())
}

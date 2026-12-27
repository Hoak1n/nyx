//! Плагины: свои разделы в приложении, которые живут только на этом ПК (%APPDATA%\Nyx\plugins\*.py).
//! Это файлы Python, поэтому работают в отдельном процессе (plugin_host.py). Он запускается, только если
//! плагины есть и телефон о них спросил, и закрывается после 10 минут тишины. Сломанный плагин не роняет Nyx.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::config::lk;
use crate::server::{ApiErr, Ctx, Reply};

const HOST_PY: &str = include_str!("plugin_host.py");
const IDLE: Duration = Duration::from_secs(600);
const WAIT: Duration = Duration::from_secs(40); // «Виталик» отвечает до 6 с
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type Waiting = Arc<Mutex<Option<HashMap<u64, mpsc::SyncSender<Value>>>>>; // None — процесс закончился

struct Host {
    child: Child,
    stdin: ChildStdin,
    waiting: Waiting,
    used: Instant,
}

static HOST: Mutex<Option<Host>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);
static PID: AtomicU32 = AtomicU32::new(0);

/// pid процесса плагинов (0 — не запущен): в списке программ он «свой», а то, что он открыл, — нет.
pub fn pid() -> u32 {
    PID.load(Relaxed)
}

fn folder() -> PathBuf {
    let d = crate::config::data_dir().join("plugins");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn any_plugins(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|l| l.flatten().any(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        n.ends_with(".py") && !n.starts_with('_')
    }))
}

/// «3.14» → (3, 14); «3.12-32» → (3, 12).
fn version(tag: &str) -> Option<(u32, u32)> {
    let mut p = tag.split('-').next()?.split('.');
    Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?))
}

/// Самый новый Python 3.8+ из установленных (как его видит `py`).
fn python() -> Option<PathBuf> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let mut found = vec![];
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let Ok(core) = winreg::RegKey::predef(hive).open_subkey(r"Software\Python\PythonCore") else { continue };
        for tag in core.enum_keys().flatten() {
            let Some(v) = version(&tag).filter(|v| *v >= (3, 8)) else { continue };
            let Ok(k) = core.open_subkey(format!(r"{tag}\InstallPath")) else { continue };
            let exe = k.get_value::<String, _>("ExecutablePath").map(PathBuf::from)
                .or_else(|_| k.get_value::<String, _>("").map(|d| Path::new(&d).join("python.exe")));
            if let Ok(exe) = exe && exe.is_file() {
                found.push((v, exe));
            }
        }
    }
    found.into_iter().max_by_key(|f| f.0).map(|f| f.1)
}

fn start(dir: &Path) -> Result<Host, ApiErr> {
    let py = python().ok_or_else(|| ApiErr::new(503, "Для плагинов на ПК нужен Python"))?;
    let mut child = Command::new(py).args(["-X", "utf8", "-u", "-c", HOST_PY]).arg(dir).current_dir(dir)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).creation_flags(CREATE_NO_WINDOW)
        .spawn().map_err(|e| ApiErr::new(500, format!("Плагины не запустились: {e}")))?;
    let (stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
    let w = waiting.clone();
    let pid = child.id();
    PID.store(pid, Relaxed);
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            let tx = v["n"].as_u64().and_then(|n| lk(&w).as_mut()?.remove(&n));
            if let Some(tx) = tx {
                let _ = tx.send(v);
            }
        }
        *lk(&w) = None; // все, кто ждал, сразу узнают, что ответа не будет
        let _ = PID.compare_exchange(pid, 0, Relaxed, Relaxed);
    });
    Ok(Host { child, stdin, waiting, used: Instant::now() })
}

fn stop(h: Host) {
    let Host { mut child, stdin, .. } = h;
    drop(stdin); // по закрытому stdin процесс выходит сам
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        let _ = child.kill();
        let _ = child.wait();
    });
}

/// Закрыть процесс, когда плагинами давно не пользуются.
fn janitor() {
    loop {
        std::thread::sleep(Duration::from_secs(60));
        let mut g = lk(&HOST);
        match g.as_ref() {
            None => return,
            Some(h) if h.used.elapsed() > IDLE => {
                stop(g.take().unwrap());
                return;
            }
            _ => {}
        }
    }
}

fn call(op: &str, args: Value) -> Result<Value, ApiErr> {
    let dir = folder();
    let n = NEXT.fetch_add(1, Relaxed);
    let (tx, rx) = mpsc::sync_channel(1);
    {
        let mut g = lk(&HOST);
        if g.as_ref().is_some_and(|h| lk(&h.waiting).is_none()) {
            stop(g.take().unwrap()); // упал — запускаем заново
        }
        if g.is_none() {
            if !any_plugins(&dir) {
                return if op == "list" { Ok(json!([])) } else { Err(ApiErr::new(404, "Нет такого плагина")) };
            }
            *g = Some(start(&dir)?);
            std::thread::spawn(janitor);
        }
        let h = g.as_mut().unwrap();
        h.used = Instant::now();
        if let Some(w) = lk(&h.waiting).as_mut() {
            w.insert(n, tx);
        }
        let mut line = json!({"n": n, "op": op, "a": args}).to_string();
        line.push('\n');
        let _ = h.stdin.write_all(line.as_bytes()).and_then(|_| h.stdin.flush()); // не вышло — recv ниже вернёт ошибку
    }
    let mut v = match rx.recv_timeout(WAIT) {
        Ok(v) => v,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            if let Some(w) = lk(&HOST).as_ref().and_then(|h| lk(&h.waiting).as_mut().map(|w| w.remove(&n))) {
                drop(w);
            }
            return Err(ApiErr::new(504, "Плагин не ответил"));
        }
        Err(_) => return Err(ApiErr::new(500, "Плагин остановился, попробуй ещё раз")),
    };
    match v["e"].as_str() {
        Some(e) => Err(ApiErr::new(v["c"].as_u64().unwrap_or(500) as u16, e)),
        None => Ok(v["r"].take()),
    }
}

type R = Result<Reply, ApiErr>;

pub fn list(_: &Ctx, _: &Value, _: &Value) -> R {
    Ok(json!({"plugins": call("list", json!([]))?}).into())
}

pub fn status(_: &Ctx, _: &Value, b: &Value) -> R {
    call("status", json!([b["id"]])).map(Reply::Json)
}

pub fn action(_: &Ctx, _: &Value, b: &Value) -> R {
    call("action", json!([b["id"], b["name"], b["args"]])).map(Reply::Json)
}

pub fn thumb(_: &Ctx, _: &Value, b: &Value) -> R {
    let v = call("thumb", json!([b["id"], b["key"]]))?;
    v.as_str().and_then(crate::crypto::b64d).map(Reply::Bytes).ok_or_else(|| ApiErr::new(404, "Нет картинки"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(version("3.14"), Some((3, 14)));
        assert_eq!(version("3.9-32"), Some((3, 9)));
        assert!(version("3.14") > version("3.9"));
        assert_eq!(version("ContinuumAnalytics"), None);
    }
}

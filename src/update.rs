//! Обновления Nyx из выпусков на GitHub.
//!   * раз в сутки скачиваем маленький latest.json и подпись к нему; без верной подписи (ed25519) он ничего не значит —
//!     взломанный GitHub не сможет подсунуть чужой файл, а старую версию под видом новой не примем;
//!   * сам exe проверяется по размеру и sha256 из подписанного списка;
//!   * ставим, когда не мешаем: окно закрыто, телефон не на связи, файлы не идут, выключение не запланировано;
//!   * за первым запуском новой версии следит прежняя (Nyx.old.exe): не ответила за 45 с — возвращает себя на место.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject};
use windows::core::{HSTRING, PCWSTR, w};

use crate::config::{self, lk};
use crate::server::{ApiErr, Ctx, VERSION};
use crate::setup::{self, EXE, OLD, version_key};
use crate::{crypto, tray};

/// «владелец/репозиторий» на GitHub. Пусто — Nyx ещё не выложен, обновлений нет и в сеть за ними не ходим.
const REPO: &str = "Hoak1n/nyx";
const PUB: &str = include_str!("../res/update.pub");
const CONTEXT: &[u8] = b"nyx-update-1\n"; // подпись годится только для этого
const DAY: u64 = 24 * 3600;
const MAX_EXE: u64 = 64 << 20;
const QUIET: u64 = 180; // телефон молчит столько секунд — значит, не пользуются
const WATCH: Duration = Duration::from_secs(45);

#[derive(Clone, Default)]
struct Found {
    version: String,
    file: String,
    size: u64,
    sha: String,
    notes: Vec<String>,
}

#[derive(Default)]
struct State {
    phase: &'static str, // "" | check | found | load | ready | install
    done: u64,
    found: Option<Found>,
    error: Option<String>,
    check: bool,   // нажали «Проверить»
    install: bool, // нажали «Обновить»
}

static ST: Mutex<State> = Mutex::new(State { phase: "", done: 0, found: None, error: None, check: false, install: false });
static WAKE: Condvar = Condvar::new();
static PHONE: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    crypto::now_ms() as u64 / 1000
}

/// Телефон что-то спросил.
pub fn phone_seen() {
    PHONE.store(now(), Relaxed);
}

/// Адреса и ключ. В сборке для проверок (feature update_test) — из окружения, в обычной поменять их нельзя.
fn source() -> Option<(String, String)> {
    #[cfg(feature = "update_test")]
    if let (Ok(u), Ok(k)) = (std::env::var("NYX_UPDATE_URL"), std::env::var("NYX_UPDATE_KEY")) {
        return Some((u, k));
    }
    (!REPO.is_empty()).then(|| (format!("https://github.com/{REPO}/releases"), PUB.trim().to_string()))
}

/// Папка, если этот Nyx поставлен установщиком (сборку из проекта и копии не обновляем).
fn home() -> Option<PathBuf> {
    let (dir, _) = setup::installed()?;
    crate::procs::same_path(&std::env::current_exe().ok()?, &dir.join(EXE)).then_some(dir)
}

fn file() -> PathBuf {
    config::data_dir().join("update").join("Nyx.new")
}

// ---------------- сеть: WinHTTP — свой HTTPS и настройки прокси Windows, без лишних библиотек

struct H(*mut core::ffi::c_void);
impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { let _ = WinHttpCloseHandle(self.0); }
        }
    }
}
fn h(p: *mut core::ffi::c_void) -> io::Result<H> {
    if p.is_null() { Err(io::Error::last_os_error()) } else { Ok(H(p)) }
}

fn fetch(url: &str, max: u64, mut sink: impl FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let bad = |t: &str| io::Error::other(t.to_string());
    let (tls, rest) = match url.split_once("://") {
        Some(("https", r)) => (true, r),
        Some(("http", r)) if cfg!(feature = "update_test") => (false, r),
        _ => return Err(bad("адрес")),
    };
    let (host, path) = rest.split_once('/').ok_or_else(|| bad("адрес"))?;
    let (host, port) = match host.split_once(':') {
        Some((a, p)) => (a, p.parse().map_err(|_| bad("адрес"))?),
        None => (host, if tls { 443 } else { 80 }),
    };
    unsafe {
        let s = h(WinHttpOpen(w!("Nyx"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(s.0, 15000, 15000, 30000, 30000)?;
        let c = h(WinHttpConnect(s.0, &HSTRING::from(host), port, 0))?;
        let flags = if tls { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        // переадресации GitHub WinHTTP проходит сам; с https на http — отказывается
        let r = h(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(format!("/{path}")), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut _ as *mut _), &mut len, std::ptr::null_mut())?;
        if code != 200 {
            return Err(bad(&format!("ответ {code}")));
        }
        let (mut buf, mut total) = (vec![0u8; 64 << 10], 0u64);
        loop {
            let mut got = 0u32;
            WinHttpReadData(r.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut got)?;
            if got == 0 {
                return Ok(());
            }
            total += got as u64;
            if total > max {
                return Err(bad("файл больше обещанного"));
            }
            sink(&buf[..got as usize])?;
        }
    }
}

fn fetch_small(url: &str) -> io::Result<Vec<u8>> {
    let mut v = vec![];
    fetch(url, 64 << 10, |b| { v.extend_from_slice(b); Ok(()) })?;
    Ok(v)
}

// ---------------- проверка и скачивание

/// Разобрать список, только если подпись верна.
fn verified(raw: &[u8], sig: &[u8], key: &str) -> Option<Found> {
    let key: [u8; 32] = crypto::b64d(key)?.try_into().ok()?;
    let sig: [u8; 64] = crypto::b64d(std::str::from_utf8(sig).ok()?.trim())?.try_into().ok()?;
    let msg = [CONTEXT, raw].concat();
    ed25519_dalek::VerifyingKey::from_bytes(&key).ok()?.verify_strict(&msg, &ed25519_dalek::Signature::from_bytes(&sig)).ok()?;
    let v: Value = serde_json::from_slice(raw).ok()?;
    let f = Found {
        version: v["version"].as_str()?.into(),
        file: v["file"].as_str()?.into(),
        size: v["size"].as_u64().filter(|s| *s > 0 && *s <= MAX_EXE)?,
        sha: v["sha256"].as_str()?.to_lowercase(),
        notes: v["notes"].as_array()?.iter().filter_map(|n| n.as_str()).take(12).map(|n| n.chars().take(400).collect()).collect(),
    };
    let plain = |s: &str| !s.is_empty() && s.len() < 60 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    (plain(&f.version) && plain(&f.file) && f.sha.len() == 64).then_some(f)
}

fn check(skip: &str) -> Result<Option<Found>, String> {
    let (base, key) = source().ok_or("Обновления заработают, когда Nyx появится на GitHub")?;
    let get = |n: &str| fetch_small(&format!("{base}/latest/download/{n}")).map_err(|e| {
        eprintln!("Nyx: обновления: {n}: {e}");
        "Не получилось проверить — нет связи с GitHub".to_string()
    });
    let f = verified(&get("latest.json")?, &get("latest.json.sig")?, &key).ok_or("Подпись обновления неверна — ставить не буду")?;
    Ok((version_key(&f.version) > version_key(VERSION) && f.version != skip).then_some(f))
}

fn hash_ok(b: &[u8], f: &Found) -> bool {
    b.len() as u64 == f.size && hex::encode(Sha256::digest(b)) == f.sha
}

fn load(f: &Found) -> Result<(), String> {
    let path = file();
    if std::fs::read(&path).is_ok_and(|b| hash_ok(&b, f)) {
        return Ok(()); // уже скачан раньше
    }
    let (base, _) = source().ok_or("")?;
    let run = || -> io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
        let mut out = std::fs::File::create(&path)?;
        fetch(&format!("{base}/download/v{}/{}", f.version, f.file), f.size, |b| {
            lk(&ST).done += b.len() as u64;
            out.write_all(b)
        })?;
        out.sync_all()
    };
    lk(&ST).done = 0;
    let r = run();
    if r.is_ok() && std::fs::read(&path).is_ok_and(|b| hash_ok(&b, f)) {
        return Ok(());
    }
    let _ = std::fs::remove_file(&path);
    Err(match r {
        Ok(_) => "Скачанный файл повреждён — попробую позже".into(),
        Err(e) => {
            eprintln!("Nyx: обновления: {e}");
            "Не скачалось — попробую позже".to_string()
        }
    })
}

fn quiet() -> bool {
    now().saturating_sub(PHONE.load(Relaxed)) > QUIET && !tray::window_alive() && !crate::screen::HUB.watched()
        && crate::files::OFFERS.pending().is_empty() && !crate::power::pending() && !crate::quiet::busy()
}

/// Поставить скачанное: файл — на место, дальше за запуском следит прежний exe.
fn install(ctx: &Ctx, dir: &Path, f: &Found, show: bool) -> Result<(), String> {
    let bytes = std::fs::read(file()).ok().filter(|b| hash_ok(b, f)).ok_or("Скачанный файл пропал — скачаю заново")?; // проверили и пишем одни и те же байты
    setup::place(&bytes, dir, true).map_err(|e| format!("Не получилось записать файлы: {e}"))?;
    set(ctx, &[("whats_new", json!({"version": f.version, "notes": f.notes}))]);
    let mut c = Command::new(dir.join(OLD));
    c.args(["--update-watch", &std::process::id().to_string(), &f.version, &ctx.port.to_string()]);
    if show {
        c.arg("--show");
    }
    if let Err(e) = c.current_dir(dir).spawn() {
        let _ = setup::undo(dir);
        return Err(format!("Не запустилось: {e}"));
    }
    let _ = std::fs::remove_file(file());
    crate::quiet::keep();
    tray::quit();
    Ok(())
}

fn set(ctx: &Ctx, items: &[(&str, Value)]) {
    let mut v = lk(&ctx.cfg.v);
    for (k, x) in items {
        if x.is_null() { v.remove(*k); } else { v.insert((*k).into(), x.clone()); }
    }
    config::save(v);
}

pub fn start(ctx: Arc<Ctx>) {
    std::hint::black_box(crate::server::MARK); // иначе компилятор выбросит метку
    let Some(dir) = home() else { return };
    let _ = setup::refresh_version(&dir); // «Приложения» Windows показывают настоящую версию
    let _ = std::thread::Builder::new().name("nyx-update".into()).spawn(move || {
        let _ = std::fs::remove_file(dir.join(OLD)); // после прошлого обновления; занят — уберём в следующий раз
        let begin = Instant::now();
        let mut tried = 0; // последняя неудачная проверка: повторим через час, а не через сутки
        loop {
            let (ask, press) = {
                let g = lk(&ST);
                let mut g = if g.check || g.install { g } else { WAKE.wait_timeout(g, Duration::from_secs(60)).map(|x| x.0).unwrap_or_else(|e| e.into_inner().0) };
                (std::mem::take(&mut g.check), std::mem::take(&mut g.install))
            };
            let auto = ctx.cfg.get_bool("auto_update", true);
            let last = lk(&ctx.cfg.v).get("update_checked").and_then(|v| v.as_u64()).unwrap_or(0);
            // часы могли перевести назад — тогда тоже проверяем
            let due = source().is_some() && begin.elapsed() > Duration::from_secs(120) && !(last..last + DAY).contains(&now()) && now() > tried + 3600;
            if ask || due {
                step("check", None);
                let skip = if ask { String::new() } else { ctx.cfg.get_str("update_skip") };
                match check(&skip) {
                    Ok(f) => {
                        set(&ctx, &[("update_checked", json!(now()))]);
                        let mut g = lk(&ST);
                        g.phase = if f.is_some() { "found" } else { "" };
                        g.found = f;
                    }
                    Err(e) => {
                        tried = now();
                        let had = lk(&ST).found.is_some(); // найденное раньше не теряем
                        step(if had { "found" } else { "" }, ask.then_some(e)); // сама проверка не вышла — молчим, это не беда человека
                    }
                }
            }
            let Some(f) = lk(&ST).found.clone() else { continue };
            let auto = auto && f.version != ctx.cfg.get_str("update_skip"); // уже не запустилась однажды — только по кнопке
            if (press || auto) && lk(&ST).phase == "found" && (press || now() > tried + 3600) {
                step("load", None);
                match load(&f) {
                    Ok(_) => step("ready", None),
                    Err(e) => {
                        tried = now();
                        step("found", Some(e));
                    }
                }
            }
            if lk(&ST).phase == "ready" && (press || auto && quiet()) {
                step("install", None);
                match install(&ctx, &dir, &f, press) {
                    Ok(_) => return,
                    Err(e) => {
                        tried = now();
                        set(&ctx, &[("whats_new", Value::Null)]);
                        step("found", Some(e));
                    }
                }
            }
        }
    });
}

fn step(phase: &'static str, error: Option<String>) {
    let mut g = lk(&ST);
    (g.phase, g.error) = (phase, error);
}

/// Для окна Nyx.
pub fn view(ctx: &Ctx) -> Value {
    let on = source().is_some() && home().is_some();
    let g = lk(&ST);
    let f = g.found.as_ref();
    let failed = Some(ctx.cfg.get_str("update_skip")).filter(|v| version_key(v) > version_key(VERSION));
    let news = lk(&ctx.cfg.v).get("whats_new").filter(|n| n["version"] == VERSION).cloned();
    json!({
        "version": VERSION, "on": on, "why": if source().is_none() { "Обновления заработают, когда Nyx появится на GitHub" } else { "Эта копия запущена не из папки установки" },
        "auto": ctx.cfg.get_bool("auto_update", true), "phase": g.phase, "new": f.map(|f| f.version.as_str()), "notes": f.map(|f| &f.notes),
        "percent": f.map(|f| g.done * 100 / f.size), "error": g.error, "news": news, "failed": failed,
    })
}

pub fn command(ctx: &Ctx, what: &str) -> Result<Value, ApiErr> {
    match what {
        "seen" => set(ctx, &[("whats_new", Value::Null)]),
        "check" | "install" if source().is_none() || home().is_none() => return Err(ApiErr::new(409, "Обновления здесь не работают")),
        "check" => lk(&ST).check = true,
        "install" => lk(&ST).install = true,
        _ => return Err(ApiErr::new(404, "Нет такой команды")),
    }
    WAKE.notify_all();
    Ok(json!({"ok": true}))
}

// ---------------- прежний exe присматривает за новым

/// Отвечает ли Nyx на этом ПК и какой он версии.
fn ping(port: u16) -> Option<String> {
    let mut s = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    s.write_all(format!("GET /api/ping HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut t = String::new();
    s.take(8192).read_to_string(&mut t).ok()?;
    let v: Value = serde_json::from_str(t.split_once("\r\n\r\n")?.1).ok()?;
    v["version"].as_str().map(String::from)
}

/// `Nyx.old.exe --update-watch <pid прежнего> <версия> <порт> [--show]`
pub fn watch(args: &[String]) {
    let (Some(pid), Some(ver), Some(port)) = (args.get(1).and_then(|a| a.parse::<u32>().ok()), args.get(2), args.get(3).and_then(|a| a.parse().ok())) else { return };
    let Some(dir) = std::env::current_exe().ok().filter(|e| e.file_name().is_some_and(|n| n == OLD)).and_then(|e| e.parent().map(PathBuf::from)) else { return };
    let show = args.iter().any(|a| a == "--show");
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) {
            if WaitForSingleObject(p, 20_000).0 != 0 {
                let _ = TerminateProcess(p, 0);
                WaitForSingleObject(p, 5000);
            }
            let _ = CloseHandle(p);
        }
    }
    let exe = dir.join(EXE);
    let run = |show: bool| {
        let mut c = Command::new(&exe);
        if show {
            c.arg("--show");
        }
        c.current_dir(&dir).spawn()
    };
    let mut end = Instant::now() + WATCH;
    let mut child = run(show);
    if let Ok(c) = &mut child {
        let mut gone = false;
        while Instant::now() < end {
            if !gone && !matches!(c.try_wait(), Ok(None)) {
                gone = true; // вышел сам — может быть, Nyx в этот миг открыли ярлыком: немного подождём ответа того
                end = end.min(Instant::now() + Duration::from_secs(6));
            }
            if ping(port).as_deref() == Some(ver) {
                return; // новая версия работает
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        let _ = c.kill();
        let _ = c.wait();
    }
    eprintln!("Nyx: версия {ver} не запустилась — возвращаю прежнюю");
    for p in crate::apps::pids_of(&exe) { // окно новой версии, если успело открыться
        setup::kill(p);
    }
    if let Err(e) = setup::undo(&dir) {
        eprintln!("Nyx: прежняя версия не вернулась на место: {e}");
    }
    let cfg = config::Config::load();
    let mut v = lk(&cfg.v);
    v.insert("update_skip".into(), json!(ver));
    v.remove("whats_new");
    config::save(v);
    let _ = run(show);
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn only_signed_lists() {
        let k = SigningKey::from_bytes(&[7; 32]);
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let key = b64(k.verifying_key().as_bytes());
        let list = |file: &str, size: u64| json!({"version": "9.0.0", "file": file, "size": size, "sha256": "a".repeat(64), "notes": ["раз"]}).to_string().into_bytes();
        let sign = |m: &[u8]| b64(&k.sign(&[CONTEXT, m].concat()).to_bytes()).into_bytes();
        let good = list("Nyx-Setup.exe", 5);
        assert_eq!(verified(&good, &sign(&good), &key).unwrap().version, "9.0.0");
        assert!(verified(&list("Nyx-Setup.exe", 6), &sign(&good), &key).is_none()); // подменили список
        assert!(verified(&good, b64(&k.sign(&good).to_bytes()).as_bytes(), &key).is_none()); // подпись не для обновлений
        assert!(verified(&good, &sign(&good), PUB.trim()).is_none()); // чужой ключ
        for bad in [list("../x.exe", 5), list("a/b", 5), list("x.exe", MAX_EXE + 1), list("x.exe", 0)] {
            assert!(verified(&bad, &sign(&bad), &key).is_none());
        }
    }

    #[test]
    fn built_in_key_is_valid() {
        let k: [u8; 32] = crypto::b64d(PUB.trim()).unwrap().try_into().unwrap();
        assert!(ed25519_dalek::VerifyingKey::from_bytes(&k).is_ok());
    }
}

//! Разблокировка ПК с телефона. Пароль Windows живёт только на телефоне (под отпечатком); здесь он нигде не записывается:
//! пришёл, ушёл модулю экрана входа (../unlock) и стёрт. Верен ли он, решает сама Windows.
//! Модуль ставится в Program Files только по кнопке в окне Nyx и с разрешения администратора.
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crypto_box::aead::OsRng;
use crypto_box::{PublicKey, SalsaBox, SecretKey};
use serde_json::{Value, json};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW, GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::{IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, WinLocalSystemSid};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
use zeroize::Zeroizing;

use crate::config::{Config, lk};
use crate::crypto::{b64d, b64e};
use crate::server::{ApiErr, Ctx, Reply};

type R = Result<Reply, ApiErr>;

static DLL: &[u8] = include_bytes!(env!("NYX_UNLOCK_DLL"));
/// Поднять, если модуль изменился по делу: окно предложит поставить его заново.
const VERSION: u32 = 1;
const CLSID: &str = "{6f0c8f5e-3a51-4c0e-9b7a-4e59580271d4}"; // тот же, что в ../unlock/src/lib.rs
const NYX: &str = r"SOFTWARE\Nyx\Unlock";
const PROVIDERS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\Credential Providers";
const CLASSES: &str = r"SOFTWARE\Classes\CLSID";
pub const ALLOW: &str = "allow_unlock";
const BAD: &str = "unlock_bad"; // неверных паролей подряд
/// Столько подряд — и функция выключается сама: обычно Windows запирает вход после десяти.
const MAX_BAD: u64 = 3;
const KEY_LIVES: Duration = Duration::from_secs(60);
const WAIT: Duration = Duration::from_secs(32); // больше, чем ждёт сам модуль (../unlock/src/pipe.rs)

// ---------------------------------------------------------------- установка
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Module {
    Off,
    Old,
    On,
}

/// Стоит ли модуль и для этого ли пользователя.
pub fn module() -> Module {
    let read = || -> io::Result<Module> {
        let hk = RegKey::predef(HKEY_LOCAL_MACHINE);
        let k = hk.open_subkey_with_flags(NYX, KEY_READ)?;
        let sid: String = k.get_value("Sid")?;
        hk.open_subkey_with_flags(format!(r"{PROVIDERS}\{CLSID}"), KEY_READ)?;
        let file: String = hk.open_subkey_with_flags(format!(r"{CLASSES}\{CLSID}\InprocServer32"), KEY_READ)?.get_value("")?;
        if Some(sid) != me().map(|m| m.sid) || !std::path::Path::new(&file).is_file() {
            return Ok(Module::Off);
        }
        Ok(if k.get_value::<u32, _>("Version").unwrap_or(0) == VERSION { Module::On } else { Module::Old })
    };
    read().unwrap_or(Module::Off)
}

/// Осталось ли от модуля хоть что-то: пропал файл, установка оборвалась. Модуль другого пользователя этого ПК не наш.
pub fn traces() -> bool {
    let hk = RegKey::predef(HKEY_LOCAL_MACHINE);
    let sid = hk.open_subkey_with_flags(NYX, KEY_READ).and_then(|k| k.get_value::<String, _>("Sid"));
    if sid.is_ok_and(|s| me().is_some_and(|m| m.sid != s)) {
        return false;
    }
    [format!(r"{PROVIDERS}\{CLSID}"), format!(r"{CLASSES}\{CLSID}"), NYX.into()].iter().any(|k| hk.open_subkey_with_flags(k, KEY_READ).is_ok())
}

static SEEN: Mutex<Option<(Module, Instant)>> = Mutex::new(None);

/// Для окна: «off», «old» (модуль пора поставить заново), «on».
pub fn view(cfg: &Config) -> &'static str {
    if !cfg.get_bool(ALLOW, false) {
        return "off";
    }
    let mut s = lk(&SEEN);
    let m = match *s {
        Some((m, at)) if at.elapsed() < Duration::from_secs(5) => m,
        _ => {
            let m = module();
            *s = Some((m, Instant::now()));
            m
        }
    };
    match m {
        Module::Off => "off",
        Module::Old => "old",
        Module::On => "on",
    }
}

/// Переключатель в окне. Выключить можно и без разрешения администратора: модуль останется, но Nyx им больше не пользуется.
pub fn switch(cfg: &Config, on: bool) -> Result<(), ApiErr> {
    let put = |on: bool| {
        let mut v = lk(&cfg.v);
        v.insert(ALLOW.into(), json!(on));
        v.insert(BAD.into(), json!(0));
        save(v);
    };
    if !on {
        put(false);
        *lk(&KEY) = None;
    }
    if if on { module() != Module::On } else { traces() } {
        let r = elevate(on);
        *lk(&SEEN) = None;
        r.map_err(|e| ApiErr::new(500, e))?;
    }
    if on {
        put(true);
    }
    Ok(())
}

/// Запустить себя с правами администратора; Windows спросит разрешение.
pub fn elevate(on: bool) -> Result<(), String> {
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    static ONE: Mutex<()> = Mutex::new(());
    if cfg!(test) {
        return Err("в проверках ничего не ставим".into());
    }
    let _one = ONE.try_lock().map_err(|_| "Windows уже ждёт ответа на прошлый вопрос")?;
    let sid = me().ok_or("Windows не назвала пользователя")?.sid;
    let exe = HSTRING::from(std::env::current_exe().map_err(|e| e.to_string())?.as_os_str());
    let args = HSTRING::from(if on { format!("--unlock-module on {sid}") } else { "--unlock-module off".into() });
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC, lpVerb: w!("runas"),
        hwnd: unsafe { GetForegroundWindow() }, // иначе вопрос Windows мог бы открыться свёрнутым
        lpFile: PCWSTR(exe.as_ptr()), lpParameters: PCWSTR(args.as_ptr()), nShow: 0, ..Default::default()
    };
    let code = unsafe {
        ShellExecuteExW(&mut i).map_err(|_| "Windows не дала разрешения")?;
        WaitForSingleObject(i.hProcess, 60_000);
        let mut c = 1;
        let _ = GetExitCodeProcess(i.hProcess, &mut c);
        let _ = CloseHandle(i.hProcess);
        c
    };
    if code != 0 || if on { module() != Module::On } else { traces() } {
        return Err("Не получилось настроить экран входа".into());
    }
    Ok(())
}

/// Сюда приходит запуск с правами администратора: --unlock-module on S-1-… | off. Возвращает код выхода.
pub fn admin(args: &[String]) -> i32 {
    let r = match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("on"), Some(sid)) if good_sid(sid) => install(sid),
        (Some("off"), None) => remove(),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    };
    match r {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

fn good_sid(s: &str) -> bool {
    let mut p = PSID::default();
    let ok = s.starts_with("S-1-") && s.len() < 190 && unsafe { ConvertStringSidToSidW(&HSTRING::from(s), &mut p) }.is_ok();
    unsafe { LocalFree(Some(HLOCAL(p.0))) };
    ok
}

/// Программы ставит туда только администратор: подменить модуль без его прав нельзя. Путь — у самой Windows, а не из окружения.
fn dir() -> io::Result<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).map_err(io::Error::other)?;
        let s = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        Ok(PathBuf::from(s.map_err(io::Error::other)?).join("Nyx Unlock"))
    }
}

fn install(sid: &str) -> io::Result<()> {
    let dir = dir()?;
    std::fs::create_dir_all(&dir)?;
    // каждый раз новое имя: прежний файл может быть занят экраном входа или уже ждать удаления при перезагрузке
    let file = dir.join(format!("nyx_unlock-{}.dll", hex::encode(crate::crypto::random_bytes(6))));
    std::fs::write(&file, DLL)?;
    let hk = RegKey::predef(HKEY_LOCAL_MACHINE);
    let set = || -> io::Result<()> {
        let (k, _) = hk.create_subkey(NYX)?;
        k.set_value("Sid", &sid)?;
        k.set_value("Version", &VERSION)?;
        let (k, _) = hk.create_subkey(format!(r"{CLASSES}\{CLSID}"))?;
        k.set_value("", &"Nyx")?;
        let (k, _) = k.create_subkey("InprocServer32")?;
        k.set_value("", &file.as_os_str())?;
        k.set_value("ThreadingModel", &"Apartment")?;
        // последним: до этой записи экран входа о модуле не знает
        hk.create_subkey(format!(r"{PROVIDERS}\{CLSID}"))?.0.set_value("", &"Nyx")
    };
    if let Err(e) = set() {
        let _ = remove();
        return Err(e);
    }
    sweep(&dir, Some(&file));
    Ok(())
}

fn remove() -> io::Result<()> {
    let hk = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut bad = None;
    // сначала то, по чему модуль находит экран входа
    for k in [format!(r"{PROVIDERS}\{CLSID}"), format!(r"{CLASSES}\{CLSID}"), NYX.into()] {
        match hk.delete_subkey_all(&k) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => bad = Some(e),
            _ => {}
        }
    }
    let _ = hk.delete_subkey(r"SOFTWARE\Nyx"); // только если пуст
    if let Ok(d) = dir() {
        sweep(&d, None);
    }
    bad.map_or(Ok(()), Err)
}

/// Убрать свои файлы, кроме нужного. Занятый Windows удалит при перезагрузке.
fn sweep(dir: &std::path::Path, keep: Option<&std::path::Path>) {
    use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
    let later = |p: &std::path::Path| _ = unsafe { MoveFileExW(&HSTRING::from(p.as_os_str()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        let ours = f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("nyx_unlock-"));
        if ours && Some(f.as_path()) != keep && std::fs::remove_file(&f).is_err() {
            later(&f);
        }
    }
    if keep.is_none() && std::fs::remove_dir(dir).is_err() {
        later(dir);
    }
}

// ---------------------------------------------------------------- кто вошёл в Windows
struct Me {
    sid: String,
    domain: String,
    user: String,
}

fn me() -> Option<Me> {
    use windows::Win32::Security::{GetTokenInformation, LookupAccountSidW, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).ok()?;
        let mut buf = [0u64; 32]; // с выравниванием под указатель
        let mut n = 0;
        let ok = GetTokenInformation(t, TokenUser, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as u32, &mut n);
        let _ = CloseHandle(t);
        ok.ok()?;
        let sid = (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut p = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut p).ok()?;
        let text = p.to_string().ok();
        LocalFree(Some(HLOCAL(p.0.cast())));
        let (mut user, mut domain, mut kind) = ([0u16; 257], [0u16; 257], SID_NAME_USE::default());
        let (mut un, mut dn) = (user.len() as u32, domain.len() as u32);
        LookupAccountSidW(None, sid, Some(PWSTR(user.as_mut_ptr())), &mut un, Some(PWSTR(domain.as_mut_ptr())), &mut dn, &mut kind).ok()?;
        let s = |b: &[u16], n: u32| b.get(..n as usize).map(String::from_utf16_lossy);
        Some(Me { sid: text?, domain: s(&domain, dn)?, user: s(&user, un)? })
    }
}

// ---------------------------------------------------------------- пароль с телефона
/// Одноразовый ключ: пароль зашифрован ещё и им. Записанный раньше трафик не откроет даже тот, кто потом достанет ключ ПК.
static KEY: Mutex<Option<(SecretKey, String, Instant)>> = Mutex::new(None);

fn dev_id(d: &Value) -> &str {
    d["id"].as_str().unwrap_or("")
}

pub fn key(_: &Ctx, d: &Value, _: &Value) -> R {
    if module() == Module::Off {
        return Err(ApiErr::new(409, "Модуль экрана входа не стоит. Включи разблокировку в окне Nyx на ПК заново"));
    }
    let sk = SecretKey::generate(&mut OsRng);
    let pk = b64e(sk.public_key().as_bytes());
    *lk(&KEY) = Some((sk, dev_id(d).into(), Instant::now()));
    Ok(json!({"pk": pk}).into())
}

/// Открыть пароль: {"k": одноразовый ключ телефона, "n": nonce, "c": шифротекст}. Наш ключ годится на один раз.
fn password(d: &Value, b: &Value) -> Result<Zeroizing<String>, ApiErr> {
    let bad = || ApiErr::new(400, "Неверный запрос");
    let (sk, who, at) = lk(&KEY).take().ok_or_else(|| ApiErr::new(409, "Не успели, попробуй ещё раз"))?;
    if who != dev_id(d) || at.elapsed() > KEY_LIVES {
        return Err(ApiErr::new(409, "Не успели, попробуй ещё раз"));
    }
    let part = |k: &str| b[k].as_str().filter(|s| s.len() <= 4000).and_then(b64d).ok_or_else(bad);
    let pk: [u8; 32] = part("k")?.try_into().map_err(|_| bad())?;
    let plain = crate::crypto::decrypt(&SalsaBox::new(&PublicKey::from(pk), &sk), &part("n")?, &part("c")?).map_err(|_| bad())?;
    let plain = Zeroizing::new(plain);
    let s = Zeroizing::new(std::str::from_utf8(&plain).map_err(|_| bad())?.to_string());
    if s.is_empty() || s.encode_utf16().count() > 256 || s.contains('\0') {
        return Err(ApiErr::new(400, "Пароль пустой или слишком длинный"));
    }
    Ok(s)
}

/// Попытка одна за раз, в том числе между проверкой и разблокировкой: иначе счётчик неверных можно было бы обогнать.
static BUSY: AtomicBool = AtomicBool::new(false);
struct Turn;
impl Turn {
    fn take() -> Result<Turn, ApiErr> {
        if BUSY.swap(true, Ordering::SeqCst) { Err(ApiErr::new(429, "Уже открываю")) } else { Ok(Turn) }
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

fn good(cfg: &Config) {
    let mut v = lk(&cfg.v);
    if v.get(BAD).and_then(Value::as_u64).unwrap_or(0) != 0 {
        v.insert(BAD.into(), json!(0));
        save(v);
    }
}

/// На диск — сразу. Проверки настоящие настройки и историю не трогают.
fn save(v: std::sync::MutexGuard<'_, serde_json::Map<String, Value>>) {
    if !cfg!(test) {
        crate::config::save(v);
    }
}

/// Попытку считаем неверной заранее и сразу на диск: ни обрыв, ни перезапуск Nyx лишних попыток не дадут.
fn spend(cfg: &Config) -> Result<u64, ApiErr> {
    let n = {
        let mut v = lk(&cfg.v);
        let n = v.get(BAD).and_then(Value::as_u64).unwrap_or(0) + 1;
        v.insert(BAD.into(), json!(n));
        save(v);
        n
    };
    if n > MAX_BAD { Err(over(cfg)) } else { Ok(n) }
}

/// Пароль до Windows не дошёл — попытка не в счёт.
fn refund(cfg: &Config, n: u64) {
    let mut v = lk(&cfg.v);
    v.insert(BAD.into(), json!(n - 1));
    save(v);
}

/// Три неверных подряд: включить снова можно только в окне на ПК.
fn over(cfg: &Config) -> ApiErr {
    let mut v = lk(&cfg.v);
    v.insert(ALLOW.into(), json!(false));
    save(v);
    if !cfg!(test) {
        crate::journal::add("ПК", "Разблокировка с телефона выключена: слишком много неверных паролей", "warn");
    }
    ApiErr::new(403, "Слишком много неверных паролей. Разблокировка выключена, включить её можно в окне Nyx на ПК")
}

/// Сколько неверных паролей насчитала сама Windows и после скольких она закроет вход (0 — не закрывает).
fn windows_count(user: &str) -> Option<(u32, u32)> {
    use windows::Win32::NetworkManagement::NetManagement::{NetApiBufferFree, NetUserGetInfo, NetUserModalsGet, USER_INFO_3, USER_MODALS_INFO_3};
    unsafe {
        let mut p = std::ptr::null_mut::<u8>();
        let bad = (NetUserGetInfo(PCWSTR::null(), &HSTRING::from(user), 3, &mut p) == 0 && !p.is_null()).then(|| (*p.cast::<USER_INFO_3>()).usri3_bad_pw_count);
        NetApiBufferFree(Some(p.cast()));
        let mut p = std::ptr::null_mut::<u8>();
        let max = (NetUserModalsGet(PCWSTR::null(), 3, &mut p) == 0 && !p.is_null()).then(|| (*p.cast::<USER_MODALS_INFO_3>()).usrmod3_lockout_threshold);
        NetApiBufferFree(Some(p.cast()));
        Some((bad?, max?))
    }
}

/// Полпути до блокировки Windows — дальше не пробуем: ошибки могли набраться и не через Nyx.
fn too_close((bad, max): (u32, u32)) -> bool {
    max > 0 && bad * 2 >= max
}

fn wrong(cfg: &Config, n: u64) -> ApiErr {
    // счёт свежий только сразу после ошибки: старый Windows обнуляет при следующей попытке
    let seen = if cfg!(test) { None } else { me().and_then(|m| windows_count(&m.user)) };
    if let Some((bad, max)) = seen {
        eprintln!("Nyx: неверный пароль Windows: у Nyx подряд {n}, у Windows {bad} из {max}");
    }
    if n >= MAX_BAD || seen.is_some_and(too_close) {
        ApiErr(423, over(cfg).1) // пароль точно неверный: по этому коду телефон его забудет
    } else {
        ApiErr::new(422, "Windows не приняла пароль. Нужен пароль от учётной записи, не PIN")
    }
}

/// Проверить пароль, когда его сохраняют на телефоне: экран входа для этого не нужен.
pub fn check(c: &Ctx, d: &Value, b: &Value) -> R {
    let _turn = Turn::take()?;
    let pw = password(d, b)?;
    still(c)?;
    let m = me().ok_or_else(|| ApiErr::new(500, "Windows не назвала пользователя"))?;
    let n = spend(&c.cfg)?;
    match logon(&m, &pw) {
        Ok(()) => {
            good(&c.cfg);
            Ok(json!({"ok": true}).into())
        }
        Err(1326) => Err(wrong(&c.cfg, n)), // ERROR_LOGON_FAILURE
        Err(1909) => {
            refund(&c.cfg, n);
            Err(ApiErr::new(409, "Windows на время закрыла вход из-за неверных паролей. Подожди и попробуй снова"))
        }
        Err(code) => {
            refund(&c.cfg, n);
            Err(ApiErr::new(500, format!("Windows не смогла проверить пароль ({code})")))
        }
    }
}

fn logon(m: &Me, pw: &str) -> Result<(), u32> {
    use windows::Win32::Security::{LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT, LogonUserW};
    let z = |s: &str| Zeroizing::new(s.encode_utf16().chain([0]).collect::<Vec<u16>>());
    let (user, domain, pw) = (z(&m.user), z(&m.domain), z(pw));
    let mut t = HANDLE::default();
    match unsafe {
        LogonUserW(PCWSTR(user.as_ptr()), PCWSTR(domain.as_ptr()), PCWSTR(pw.as_ptr()), LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT, &mut t)
    } {
        Ok(()) => {
            let _ = unsafe { CloseHandle(t) };
            Ok(())
        }
        Err(e) => Err(e.code().0 as u32 & 0xffff),
    }
}

/// Пока ждали очереди, разблокировку могли выключить.
fn still(c: &Ctx) -> Result<(), ApiErr> {
    if crate::allow::ok(&c.cfg, "unlock/open") { Ok(()) } else { Err(ApiErr::new(403, crate::allow::DENIED)) }
}

pub fn open(c: &Ctx, d: &Value, b: &Value) -> R {
    let _turn = Turn::take()?;
    let pw = password(d, b)?;
    still(c)?;
    if crate::quiet::unlocked() {
        return Ok(json!({"ok": true, "already": true, "message": "ПК уже открыт"}).into());
    }
    let m = me().ok_or_else(|| ApiErr::new(500, "Windows не назвала пользователя"))?;
    let msg = message(&[&m.domain, &m.user, &pw]);
    drop(pw);
    crate::quiet::screen_on(); // у погашенного экрана вход может спать
    let n = spend(&c.cfg)?;
    let (tx, rx) = std::sync::mpsc::channel();
    if let Err(e) = std::thread::Builder::new().name("nyx-unlock".into()).spawn(move || _ = tx.send(send(&msg))) {
        refund(&c.cfg, n);
        return Err(ApiErr::new(500, e.to_string()));
    }
    let end = Instant::now() + WAIT;
    let mut said = None;
    let mut left = Duration::from_secs(4); // «вошли» от модуля приходит чуть раньше, чем открывается сеанс
    while Instant::now() < end && !left.is_zero() {
        // верим не словам модуля, а самой Windows: сеанс открыт
        if crate::quiet::unlocked() {
            good(&c.cfg);
            return Ok(json!({"ok": true, "message": "ПК открыт"}).into());
        }
        if said.is_none() {
            said = rx.try_recv().ok();
        }
        match said {
            Some(Said::Module(2)) => return Err(wrong(&c.cfg, n)),
            Some(Said::NotSent | Said::Module(3 | 4 | 6)) => break,
            Some(_) => left = left.saturating_sub(Duration::from_millis(100)),
            None => {}
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    match said {
        Some(Said::NotSent | Said::Module(3 | 4)) => refund(&c.cfg, n),
        Some(Said::Module(6)) => {
            refund(&c.cfg, n);
            return Err(ApiErr::new(409, "Windows не пустила, хотя пароль мог быть верным. Войди на самом ПК и посмотри, что она пишет"));
        }
        Some(Said::Module(1)) => good(&c.cfg), // Windows приняла, просто открывается долго
        // пароль ушёл, а чем кончилось — неизвестно: попытка остаётся потраченной
        _ if n >= MAX_BAD => return Err(over(&c.cfg)),
        _ => {}
    }
    Err(ApiErr::new(503, "Экран входа не ответил. Разбуди ПК и попробуй ещё раз"))
}

#[derive(Clone, Copy)]
enum Said {
    /// Экрана входа нет или канал чужой: пароль никуда не ушёл.
    NotSent,
    /// Ушёл, но связь оборвалась; так бывает и при удачном входе.
    Lost,
    /// Ответ модуля, числа — в ../unlock/src/pipe.rs.
    Module(u8),
}

/// Как читает ../unlock/src/pack.rs: домен, имя, пароль в UTF-8, перед каждым длина (u16).
fn message(parts: &[&str]) -> Zeroizing<Vec<u8>> {
    let mut m = Zeroizing::new(Vec::with_capacity(4096)); // сразу с запасом: при росте старая копия осталась бы в памяти
    for p in parts {
        m.extend_from_slice(&(p.len() as u16).to_le_bytes());
        m.extend_from_slice(p.as_bytes());
    }
    m
}

/// Отдать пароль экрану входа.
fn send(msg: &[u8]) -> Said {
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_GENERIC_READ, FILE_SHARE_NONE, FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA, OPEN_EXISTING, ReadFile, SECURITY_IDENTIFICATION,
        SECURITY_SQOS_PRESENT, WriteFile,
    };
    struct H(HANDLE);
    impl Drop for H {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
    let end = Instant::now() + Duration::from_secs(8); // экран входа мог только просыпаться
    let pipe = loop {
        // не GENERIC_WRITE: в нём есть право создавать свои концы канала, а его модуль не даёт
        let h = unsafe {
            CreateFileW(w!(r"\\.\pipe\nyx-unlock"), (FILE_GENERIC_READ | FILE_WRITE_DATA | FILE_WRITE_ATTRIBUTES).0, FILE_SHARE_NONE, None,
                        OPEN_EXISTING, SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, None)
        };
        match h {
            Ok(h) => break H(h),
            Err(_) if Instant::now() < end => std::thread::sleep(Duration::from_millis(200)),
            Err(_) => return Said::NotSent,
        }
    };
    if !by_system(pipe.0) {
        eprintln!("Nyx: канал экрана входа открыла не Windows — пароль не отдаём");
        return Said::NotSent;
    }
    let (mut n, mut answer) = (0, [0u8; 1]);
    let ok = unsafe { WriteFile(pipe.0, Some(msg), Some(&mut n), None).is_ok() && ReadFile(pipe.0, Some(&mut answer), Some(&mut n), None).is_ok() };
    if ok && n == 1 { Said::Module(answer[0]) } else { Said::Lost }
}

/// Канал с таким именем могла бы открыть и чужая программа, но владельцем-системой ей не стать.
fn by_system(h: HANDLE) -> bool {
    let (mut owner, mut sd) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    unsafe {
        let ok = GetSecurityInfo(h, SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut owner), None, None, None, Some(&mut sd)).is_ok()
            && !owner.is_invalid() && IsWellKnownSid(owner, WinLocalSystemSid).as_bool();
        LocalFree(Some(HLOCAL(sd.0)));
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_strict() {
        let a = |s: &str| admin(&s.split(' ').map(String::from).collect::<Vec<_>>());
        for bad in ["--unlock-module", "--unlock-module on", "--unlock-module on S-1-5-18;)(A;;FA;;;WD", "--unlock-module on x", "--unlock-module off now"] {
            assert_eq!(a(bad), 1, "{bad}");
        }
        assert!(good_sid("S-1-5-21-1-2-3-1001") && !good_sid("BA") && good_sid(&me().unwrap().sid));
    }

    #[test]
    fn password_key_works_once_and_for_one_phone() {
        let (d, other) = (json!({"id": "a"}), json!({"id": "b"}));
        let phone = SecretKey::generate(&mut OsRng);
        let ask = |text: &str| {
            let sk = SecretKey::generate(&mut OsRng);
            let raw = crate::crypto::encrypt(&SalsaBox::new(&sk.public_key(), &phone), text.as_bytes());
            *lk(&KEY) = Some((sk, "a".into(), Instant::now()));
            json!({"k": b64e(phone.public_key().as_bytes()), "n": b64e(&raw[..24]), "c": b64e(&raw[24..])})
        };
        let b = ask("пароль 1");
        assert_eq!(password(&d, &b).ok().unwrap().as_str(), "пароль 1");
        assert!(password(&d, &b).is_err()); // второй раз — нет
        let b = ask("x");
        assert!(password(&other, &b).is_err() && password(&d, &b).is_err()); // чужой телефон ключ сжигает
        for t in ["", "a\0b", &"я".repeat(257)] {
            let b = ask(t);
            assert!(password(&d, &b).is_err());
        }
    }

    #[test]
    fn stops_before_windows_does() {
        assert!(too_close((5, 10)) && too_close((2, 3)) && !too_close((4, 10)) && !too_close((90, 0)));
        assert!(windows_count(&me().unwrap().user).is_some());
    }

    #[test]
    fn message_is_what_the_module_reads() {
        assert_eq!(&message(&["PC", "я", ""])[..], b"\x02\0PC\x02\0\xd1\x8f\0\0");
        let mut b: &[u8] = &message(&["PC", "user", "word"]);
        let mut got = vec![];
        while let Some((n, rest)) = b.split_first_chunk::<2>() {
            let n = u16::from_le_bytes(*n) as usize;
            got.push(&rest[..n]);
            b = &rest[n..];
        }
        assert_eq!(got, [&b"PC"[..], b"user", b"word"]);
    }

    /// Каждая попытка в счёт, пока не вышло; после третьей — выключено.
    #[test]
    fn three_wrong_turn_it_off() {
        let cfg = Config { v: Mutex::new(serde_json::Map::from_iter([(ALLOW.into(), json!(true))])) };
        assert_eq!(wrong(&cfg, spend(&cfg).ok().unwrap()).0, 422);
        refund(&cfg, spend(&cfg).ok().unwrap());
        assert_eq!(wrong(&cfg, spend(&cfg).ok().unwrap()).0, 422);
        assert!(cfg.get_bool(ALLOW, false));
        good(&cfg);
        for code in [422, 422, 423] {
            assert_eq!(wrong(&cfg, spend(&cfg).ok().unwrap()).0, code);
        }
        assert!(!cfg.get_bool(ALLOW, true) && spend(&cfg).is_err());
    }
}

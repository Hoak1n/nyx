//! Установщик: тот же exe. Файл с «setup» в имени (Nyx-Setup.exe) или `--setup` открывает окно
//! «Установить / Обновить / Переустановить / Удалить», `--uninstall` — сразу «Удалить» (его зовёт Windows).
//!   * ставится в папку пользователя: прав администратора не нужно ни сейчас, ни для обновлений;
//!   * пишет и удаляет только свои файлы по именам — никогда папку целиком;
//!   * NYX_SETUP_ROOT — «понарошку»: ярлыки, папка и ветка реестра для проверок свои.
use std::borrow::Cow;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, WindowBuilder};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
                                  IPersistFile, STGM_READ};
use windows::Win32::System::Threading::{CreateMutexW, OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
                                IShellItem, IShellLinkW, KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderPath, SIGDN_FILESYSPATH, ShellLink};
use windows::core::{GUID, HSTRING, Interface};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

use crate::lang::tr;
use crate::server::VERSION;
use crate::window::dwm;
use crate::{apps, autostart, tray};

pub const EXE: &str = "Nyx.exe";
const NEW: &str = "Nyx.new.exe";
pub const OLD: &str = "Nyx.old.exe";
const TEMP: &str = "Nyx-setup-";
const SIZE: (f64, f64) = (560.0, 522.0);
const HOST: &str = "http://nyx.localhost/";
/// Что стирает «Удалить и настройки». Плагины (их пишет сам человек) и полученные файлы — никогда.
const DATA: &[&str] = &["config.json", "history.json", "journal.json", "outbox.json", "quiet-plan", "nyx.log", "nyx.old.log",
                       "config.json.tmp", "history.json.tmp", "journal.json.tmp", "outbox.json.tmp"];
const BROKEN: &str = "config.json.broken-"; // отложенные копии настроек: в них тоже ключи и пароль

type Res<T> = Result<T, String>;

fn test_root() -> Option<PathBuf> {
    std::env::var_os("NYX_SETUP_ROOT").map(PathBuf::from)
}

/// Папка настроек Nyx. Не config::data_dir(): та создаёт папку, а в проверке настоящие настройки трогать нельзя.
pub fn data_dir() -> Option<PathBuf> {
    test_root().or_else(|| std::env::var_os("APPDATA").map(PathBuf::from)).map(|b| b.join("Nyx"))
}

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

fn start_link() -> Option<PathBuf> {
    test_root().map(|r| r.join("start")).or_else(|| known(&FOLDERID_Programs)).map(|d| d.join("Nyx.lnk"))
}

fn desktop_link() -> Option<PathBuf> {
    test_root().map(|r| r.join("desktop")).or_else(|| known(&FOLDERID_Desktop)).map(|d| d.join("Nyx.lnk"))
}

fn default_dir() -> PathBuf {
    let base = test_root().or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from(r"C:\"));
    base.join("Programs").join("Nyx")
}

fn uninstall_key() -> &'static str {
    if test_root().is_some() { r"Software\NyxSetupTest\Uninstall" } else { r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Nyx" }
}

use crate::procs::same_path as same;

/// Где и какой версии Nyx стоит (если его exe на месте).
pub fn installed() -> Option<(PathBuf, String)> {
    let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(uninstall_key(), KEY_READ).ok()?;
    let dir = PathBuf::from(k.get_value::<String, _>("InstallLocation").ok()?);
    (dir.is_absolute() && dir.join(EXE).is_file()).then(|| (dir, k.get_value("DisplayVersion").unwrap_or_default()))
}

pub fn version_key(v: &str) -> [u64; 3] {
    let mut n = v.split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0));
    std::array::from_fn(|_| n.next().unwrap_or(0))
}

/// Папка из выбора человека → наша собственная папка «…\Nyx»: чужие файлы рядом с программой не окажутся.
fn own_dir(picked: &str) -> Res<PathBuf> {
    let p = PathBuf::from(picked.trim().replace('/', "\\"));
    let mut c = p.components();
    let ok = matches!(c.next(), Some(Component::Prefix(x)) if matches!(x.kind(), Prefix::Disk(_)))
        && matches!(c.next(), Some(Component::RootDir)) && c.all(|x| matches!(x, Component::Normal(_)));
    if !ok {
        return Err("Нужна папка на диске этого ПК, например D:\\Программы".into());
    }
    let p: PathBuf = p.components().collect(); // без лишних «\»
    let dir = if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("nyx")) { p } else { p.join("Nyx") };
    if dir.as_os_str().len() > 180 {
        return Err("Слишком длинный путь — выбери папку поближе к началу диска".into());
    }
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    let inside = |root: Option<std::ffi::OsString>, tail: &str| root.is_some_and(|r| {
        let r = PathBuf::from(r).join(tail).components().collect::<PathBuf>();
        low(&dir) == low(&r) || low(&dir).starts_with(&format!("{}\\", low(&r)))
    });
    if inside(std::env::var_os("SystemRoot"), "") {
        return Err("Это папка самой Windows — выбери другую".into());
    }
    if inside(data_dir().map(PathBuf::into_os_string), "") {
        return Err("Здесь Nyx хранит настройки — выбери другую папку".into());
    }
    let saved = std::fs::read(crate::config::config_path()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    crate::files::set_inbox(saved.as_ref().and_then(|v| v["inbox"].as_str()).unwrap_or(""));
    if crate::files::meets_inbox(&dir) {
        return Err("Сюда Nyx складывает файлы с телефона — выбери другую папку".into());
    }
    if dir.exists() && !dir.is_dir() {
        return Err("Здесь уже лежит файл с именем Nyx — выбери другую папку".into());
    }
    Ok(dir)
}

fn nearest(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|a| a.is_dir())
}

fn free_mb(dir: &Path) -> Option<u64> {
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(nearest(dir)?), Some(&mut free), None, None) }.ok()?;
    Some(free >> 20)
}

/// Подходит ли папка: место есть и туда можно писать без прав администратора.
fn check(picked: &str) -> Res<(PathBuf, u64)> {
    let dir = own_dir(picked)?;
    let free = free_mb(&dir).ok_or("Такого диска нет")?;
    let need = need_mb();
    if free < need * 2 {
        return Err(format!("Мало места: свободно {free} МБ, нужно {} МБ", need * 2));
    }
    let probe = nearest(&dir).ok_or("Такого диска нет")?.join(format!(".nyx-{}.tmp", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(f) => {
            drop(f);
            let _ = std::fs::remove_file(&probe);
            Ok((dir, free))
        }
        Err(_) => Err("Сюда нельзя писать без прав администратора — выбери другую папку".into()),
    }
}

fn need_mb() -> u64 {
    std::env::current_exe().and_then(std::fs::metadata).map(|m| m.len().div_ceil(1 << 20)).unwrap_or(10)
}

/// Файл бывает занят на миг (антивирус, только что закрытый процесс) — пробуем до 4 с.
pub fn retry<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        match f() {
            Err(e) if e.kind() != io::ErrorKind::NotFound && Instant::now() < end => std::thread::sleep(Duration::from_millis(120)),
            r => return r,
        }
    }
}

fn remove(p: &Path) -> io::Result<()> {
    match retry(|| std::fs::remove_file(p)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Вернуть Nyx.old.exe на место. Нового может уже не быть (забрал антивирус) или он занят — тогда отодвигаем.
pub fn undo(dir: &Path) -> io::Result<()> {
    let (exe, old) = (dir.join(EXE), dir.join(OLD));
    if !old.exists() {
        return Err(io::ErrorKind::NotFound.into());
    }
    if remove(&exe).is_err() {
        let aside = dir.join(NEW);
        let _ = std::fs::remove_file(&aside);
        let _ = retry(|| std::fs::rename(&exe, &aside));
    }
    retry(|| std::fs::rename(&old, &exe))
}

/// Положить новый exe на место старого. Не вышло — старый возвращается, программа не пропадёт.
/// keep — прежний exe ещё работает и остаётся рядом как Nyx.old.exe (обновление на ходу).
pub fn place(bytes: &[u8], dir: &Path, keep: bool) -> io::Result<()> {
    let (exe, new, old) = (dir.join(EXE), dir.join(NEW), dir.join(OLD));
    let mut f = std::fs::File::create(&new)?; // запись, а не копия: пометка «из интернета» с установщика не переезжает
    f.write_all(bytes).and_then(|_| f.sync_all()).inspect_err(|_| { let _ = std::fs::remove_file(&new); })?;
    drop(f);
    remove(&old)?;
    let had = exe.exists();
    if had {
        retry(|| std::fs::rename(&exe, &old))?;
    }
    if let Err(e) = retry(|| std::fs::rename(&new, &exe)) {
        if had {
            let _ = retry(|| std::fs::rename(&old, &exe));
        }
        let _ = std::fs::remove_file(&new);
        return Err(e);
    }
    if !keep {
        let _ = remove(&old);
    }
    Ok(())
}

pub fn kill(pid: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(h, 0);
            let _ = CloseHandle(h);
        }
    }
}

/// После обновления: версия и размер в «Приложениях».
pub fn refresh_version(dir: &Path) -> io::Result<()> {
    if installed().is_some_and(|(_, v)| v != VERSION) { register(dir) } else { Ok(()) }
}

/// Закрыть Nyx, запущенный именно из этой папки: сначала попросить, через 6 с — завершить. true — он работал.
fn stop(exe: &Path) -> Res<bool> {
    let me = std::process::id();
    let live = || apps::pids_of(exe).into_iter().filter(|p| *p != me).collect::<Vec<_>>();
    let first = live();
    if first.is_empty() {
        return Ok(false);
    }
    if tray::tray_pid().is_some_and(|p| first.contains(&p)) {
        tray::ask_running(tray::MSG_QUIT);
        let end = Instant::now() + Duration::from_secs(6);
        while !live().is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    for pid in live() {
        kill(pid);
    }
    let end = Instant::now() + Duration::from_secs(3);
    while !live().is_empty() {
        if Instant::now() >= end {
            return Err("Nyx не закрывается — закрой его через значок у часов и попробуй ещё раз".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(true)
}

fn link_target(lnk: &Path) -> Option<PathBuf> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(lnk), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        l.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?])))
    }
}

/// Ярлык есть и ведёт на этот exe (чужой ярлык с тем же именем не трогаем).
fn has_link(lnk: &Option<PathBuf>, exe: &Path) -> bool {
    lnk.as_deref().filter(|l| l.is_file()).and_then(link_target).is_some_and(|t| same(&t, exe))
}

fn set_link(lnk: &Option<PathBuf>, exe: &Path, on: bool) -> Res<()> {
    let Some(p) = lnk else { return Ok(()) };
    if !on {
        return if has_link(lnk, exe) { remove(p).map_err(|e| format!("Не убрался ярлык: {e}")) } else { Ok(()) };
    }
    let make = || -> windows::core::Result<()> {
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&HSTRING::from(exe))?;
            l.SetArguments(&HSTRING::from("--show"))?;
            l.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(exe)))?;
            l.SetDescription(&HSTRING::from(tr("Nyx — пульт для ПК с телефона", &[])))?;
            l.cast::<IPersistFile>()?.Save(&HSTRING::from(p.as_path()), true)
        }
    };
    let _ = p.parent().map(std::fs::create_dir_all);
    make().map_err(|e| format!("Не создался ярлык: {}", e.message()))
}

struct Com;
impl Com {
    fn new() -> Com {
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        Com
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// Что показать при открытии.
fn state() -> Value {
    let _com = Com::new();
    let cur = installed();
    let dir = cur.as_ref().map(|c| c.0.clone()).unwrap_or_else(default_dir);
    let exe = dir.join(EXE);
    let mode = cur.as_ref().map(|c| match version_key(&c.1).cmp(&version_key(VERSION)) {
        std::cmp::Ordering::Less => "update",
        std::cmp::Ordering::Equal => "same",
        std::cmp::Ordering::Greater => "newer",
    }).unwrap_or("fresh");
    json!({
        "mode": mode, "version": VERSION, "have": cur.as_ref().map(|c| c.1.as_str()), "dir": dir, "need": need_mb(), "free": free_mb(&dir),
        "autostart": cur.is_some() && autostart::points_to(&exe),
        "start": cur.is_none() || has_link(&start_link(), &exe),
        "desktop": cur.is_some() && has_link(&desktop_link(), &exe),
    })
}

fn register(dir: &Path) -> io::Result<()> {
    let exe = dir.join(EXE);
    let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(uninstall_key())?;
    for (n, v) in [("DisplayName", "Nyx".to_string()), ("DisplayVersion", VERSION.into()), ("Publisher", "Nyx".into()),
                   ("InstallLocation", dir.display().to_string()), ("DisplayIcon", format!("{},0", exe.display())),
                   ("UninstallString", format!("\"{}\" --uninstall", exe.display())), ("ModifyPath", format!("\"{}\" --setup", exe.display()))] {
        k.set_value(n, &v)?;
    }
    k.set_value("NoRepair", &1u32)?;
    k.set_value("EstimatedSize", &(std::fs::metadata(&exe)?.len().div_ceil(1024) as u32))
}

/// Папка вне профиля (D:\Nyx) по умолчанию открыта на запись всем пользователям ПК: подменённый там Nyx.exe запускался бы
/// вместе с Windows. Оставляем доступ себе, системе и администраторам. На флешках без прав доступа это не действует.
fn only_mine(dir: &Path) {
    use std::os::windows::process::CommandExt;
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    let home = PathBuf::from(env("USERPROFILE"));
    // в папке уже лежит что-то кроме Nyx — права на чужие файлы не меняем
    let ours = std::fs::read_dir(dir).is_ok_and(|l| l.flatten().all(|f| f.file_name().to_string_lossy().to_lowercase().starts_with("nyx")
        && f.file_type().is_ok_and(|t| t.is_file())));
    if !ours || env("USERNAME").is_empty() || (home.is_absolute() && dir.starts_with(&home)) {
        return;
    }
    let me = format!("{}\\{}:(OI)(CI)F", env("USERDOMAIN"), env("USERNAME"));
    let ok = Command::new(crate::procs::system32("icacls.exe")).arg(dir)
        .args(["/inheritance:r", "/grant:r", &me, "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F", "/Q"])
        .creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    if !ok.is_ok_and(|s| s.success()) {
        eprintln!("Nyx: не получилось закрыть папку программы от других пользователей");
    }
}

fn install(b: &Value) -> Res<Value> {
    let _com = Com::new();
    let (dir, _) = check(b["dir"].as_str().unwrap_or(""))?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&me).map_err(|e| format!("Не читается установщик: {e}"))?;
    let before = installed();
    let exe = dir.join(EXE);
    stop(&dir.join(OLD))?; // присматривает за обновлением: иначе примет установку за сбой и вернёт старое
    let mut ran = stop(&exe)?;
    if let Some((d, _)) = before.as_ref().filter(|x| !same(&x.0, &dir)) {
        ran |= stop(&d.join(EXE))?;
    }
    let fresh_dir = !dir.exists();
    let put = std::fs::create_dir_all(&dir).map(|_| only_mine(&dir)).and_then(|_| place(&bytes, &dir, false)).and_then(|_| register(&dir));
    if let Err(e) = put {
        if fresh_dir {
            let _ = std::fs::remove_dir(&dir); // только если пустая
        }
        if ran && let Some((d, _)) = &before {
            let _ = launch(&d.join(EXE), false); // прежний Nyx работал — возвращаем
        }
        return Err(format!("Не получилось записать файлы: {e}"));
    }
    // мелочи не должны срывать установку: программа уже на месте
    let mut warn = vec![];
    let on = |k: &str| b[k] == true;
    if let Some((d, _)) = before.filter(|x| !same(&x.0, &dir)) {
        let old = d.join(EXE); // переехали: старая копия и её ярлыки больше не нужны
        for l in [start_link(), desktop_link()] {
            let _ = set_link(&l, &old, false);
        }
        let _ = autostart::set_for(&old, false);
        if clean_dir(&d).is_err() {
            warn.push(format!("Старая копия осталась в {}", d.display()));
        }
    }
    for (l, k) in [(start_link(), "start"), (desktop_link(), "desktop")] {
        if let Err(e) = set_link(&l, &exe, on(k)) {
            warn.push(e);
        }
    }
    if let Err(e) = autostart::set_for(&exe, on("autostart")) {
        warn.push(format!("Автозапуск не настроился: {e}"));
    }
    // порт занят чужим (например, старым Nyx на Python) — новый не запустится, лучше сказать сразу
    let busy = port_busy();
    if ran && !busy {
        let _ = launch(&exe, false);
    }
    Ok(json!({"warn": warn, "busy": busy, "running": ran && !busy}))
}

fn port_busy() -> bool {
    let port = std::env::var("NYX_PORT").ok().and_then(|p| p.parse().ok()).or_else(|| {
        let p = data_dir()?.join("config.json");
        serde_json::from_slice::<Value>(&std::fs::read(p).ok()?).ok()?["port"].as_u64().map(|p| p as u16)
    }).unwrap_or(crate::config::DEFAULT_PORT);
    std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300)).is_ok()
}

fn launch(exe: &Path, show: bool) -> io::Result<()> {
    let mut c = Command::new(exe);
    if show {
        c.arg("--show");
    }
    c.current_dir(exe.parent().unwrap_or(exe)).spawn().map(|_| ())
}

/// Убрать свои файлы и папку, если в ней больше ничего нет.
fn clean_dir(dir: &Path) -> io::Result<()> {
    for f in [NEW, OLD, EXE] { // главный — последним: сорвётся раньше — удаление можно повторить
        remove(&dir.join(f))?;
    }
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

fn uninstall(data: bool) -> Res<Value> {
    let _com = Com::new();
    let (dir, _) = installed().ok_or("Nyx уже удалён")?;
    let exe = dir.join(EXE);
    stop(&dir.join(OLD))?;
    stop(&exe)?;
    let mut warn = vec![];
    // «Тихо» могло остаться включённым, если Nyx был закрыт не сам; в проверке план этого ПК не трогаем
    if test_root().is_none() && data_dir().is_some_and(|d| !crate::quiet::restore(&d)) {
        warn.push("План питания Windows не вернулся — выбери его в настройках питания".into());
    }
    for l in [start_link(), desktop_link()] {
        if let Err(e) = set_link(&l, &exe, false) {
            warn.push(e);
        }
    }
    if test_root().is_none() && crate::unlock::traces() && crate::unlock::elevate(false).is_err() {
        warn.push("На экране входа остался модуль разблокировки: Windows не дала разрешения его убрать".into());
    }
    if autostart::set_for(&exe, false).is_err() {
        warn.push("Не убралась запись автозапуска".into());
    }
    clean_dir(&dir).map_err(|e| format!("Не удалился файл программы: {e}"))?;
    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(uninstall_key());
    if data && let Some(d) = data_dir() {
        let broken = std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(BROKEN)));
        let bad = DATA.iter().map(|f| d.join(f)).chain(broken).filter(|p| remove(p).is_err()).count();
        let _ = std::fs::remove_dir_all(d.join("update"));
        let web = d.join("window"); // кэш окна; процессы Edge закрываются не сразу
        if bad > 0 || (web.exists() && retry(|| std::fs::remove_dir_all(&web)).is_err()) {
            warn.push(format!("Часть настроек осталась в {}", d.display()));
        }
        let _ = std::fs::remove_dir(&d);
    }
    Ok(json!({"warn": warn, "left": dir.exists().then(|| dir.display().to_string())}))
}

/// Обычное окно Windows «Выбор папки».
pub fn pick(owner: isize, start: &str, title: &str) -> Option<String> {
    let _com = Com::new();
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        let _ = d.SetTitle(&HSTRING::from(title));
        if let Some(n) = nearest(Path::new(start))
            && let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(n), None) {
            let _ = d.SetFolder(&i);
        }
        d.Show(Some(HWND(owner as *mut _))).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

// ---------------- запуск

/// Просят ли этим запуском установщик. Some(true) — сразу страница «Удалить».
pub fn wanted(args: &[String]) -> Option<bool> {
    let has = |a: &str| args.iter().any(|x| x == a);
    let named = || args.is_empty() && std::env::current_exe().ok()
        .and_then(|e| Some(e.file_stem()?.to_string_lossy().to_lowercase().contains("setup"))).unwrap_or(false);
    if has("--uninstall") { Some(true) } else { (has("--setup") || named()).then_some(false) }
}

fn work_dir() -> PathBuf {
    std::env::temp_dir().join(format!("{TEMP}{}", std::process::id()))
}

/// Работающий exe не может заменить или удалить сам себя — продолжаем из копии во временной папке.
fn from_copy(remove: bool) -> io::Result<bool> {
    let me = std::env::current_exe()?;
    if !installed().is_some_and(|(d, _)| same(&d.join(EXE), &me)) {
        return Ok(false);
    }
    let dir = work_dir();
    std::fs::create_dir_all(&dir)?;
    let copy = dir.join("Nyx-Setup.exe");
    std::fs::write(&copy, std::fs::read(&me)?)?;
    Command::new(&copy).arg(if remove { "--uninstall" } else { "--setup" }).current_dir(std::env::temp_dir()).spawn()?;
    Ok(true)
}

/// Временные папки прошлых установщиков (по точному имени), кроме той, откуда запущены сейчас.
fn sweep() {
    let me = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from));
    for e in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let ours = n.strip_prefix(TEMP).is_some_and(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()));
        if ours && !me.as_ref().is_some_and(|m| same(m, &e.path())) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

pub fn run(remove: bool) {
    let r = match from_copy(remove) {
        Ok(true) => return,
        Ok(false) => open(remove),
        Err(e) => Err(e.into()),
    };
    if let Err(e) = r {
        crate::message(&tr("Установщик Nyx не открылся.\n{0}\n\nНужен Microsoft Edge WebView2 — он есть в Windows 10/11.", &[&e.to_string()]));
    }
}

enum Msg {
    Loaded,
    Ipc(String),
    Js(String),
    Done(String), // то же, но установка или удаление закончились — окно снова можно закрыть
}

/// Страница: зверёк, анимация окна и цвета — те же, что в окне Nyx (берём из него, чтобы не держать две копии).
pub fn page() -> String {
    let ui = crate::local::PAGE;
    let cut = |a: &str, b: &str| ui.split_once(a).and_then(|x| x.1.split_once(b)).map(|x| x.0).unwrap_or("");
    crate::lang::page(include_str!("../ui/setup.html"))
        .replace("/*FONTS+COLORS*/", &format!("@font-face{}*{{box-sizing", cut("@font-face", "*{box-sizing")))
        .replace("<!--EYE-->", &format!("<svg id=\"eye\"{}</svg>", cut("<svg id=\"eye\"", "</svg>")))
        .replace("/*EYE*/", &format!("const Eye = {}\n// ---------- ночь", cut("const Eye = ", "\n// ---------- ночь")))
}

fn serve(path: &str) -> (u16, &'static str, Cow<'static, [u8]>) {
    if path == "/" {
        return (200, "text/html; charset=utf-8", page().into_bytes().into());
    }
    match crate::local::FONTS.iter().find(|f| path.strip_prefix("/ui/fonts/") == Some(f.0)) {
        Some(f) => (200, "font/ttf", f.1.into()),
        None => (404, "text/plain", Cow::Borrowed(b"")),
    }
}

fn reply(p: &EventLoopProxy<Msg>, kind: &str, r: Res<Value>) {
    let v = match r {
        Ok(v) => json!({"kind": kind, "ok": true, "r": v}),
        Err(e) => json!({"kind": kind, "ok": false, "error": e}),
    };
    let js = format!("nyxSetup({v})");
    let _ = p.send_event(if matches!(kind, "install" | "uninstall") { Msg::Done(js) } else { Msg::Js(js) });
}

/// Команда страницы. Долгое — в отдельном потоке, окно не замирает.
fn command(p: EventLoopProxy<Msg>, owner: isize, m: Value) {
    std::thread::spawn(move || {
        let dir = |v: Res<(PathBuf, u64)>| v.map(|(d, free)| json!({"dir": d, "free": free, "need": need_mb()}));
        match m["do"].as_str().unwrap_or("") {
            "install" => reply(&p, "install", install(&m)),
            "uninstall" => reply(&p, "uninstall", uninstall(m["data"] == true)),
            "check" => reply(&p, "dir", dir(check(m["dir"].as_str().unwrap_or("")))),
            "pick" => match pick(owner, m["dir"].as_str().unwrap_or(""), &tr("Куда установить Nyx", &[])) {
                Some(d) => reply(&p, "dir", dir(check(&d))),
                None => reply(&p, "cancel", Ok(Value::Null)),
            },
            "launch" => {
                let r = installed().ok_or("Nyx не найден".to_string())
                    .and_then(|(d, _)| launch(&d.join(EXE), true).map_err(|e| format!("Nyx не запустился: {e}")));
                reply(&p, "launch", r.map(|_| Value::Null));
            }
            _ => {}
        }
    });
}

fn open(remove: bool) -> Result<(), Box<dyn std::error::Error>> {
    let tail = if test_root().is_some() { "Test" } else { "" };
    unsafe {
        let _mutex = CreateMutexW(None, false, &HSTRING::from(format!("Local\\NyxSetupMutex{tail}")))?; // до конца процесса
        if GetLastError() == ERROR_ALREADY_EXISTS {
            crate::message(&tr("Установщик Nyx уже открыт.", &[]));
            return Ok(());
        }
    }
    sweep();
    let el = EventLoopBuilder::<Msg>::with_user_event().build();
    let mut wb = WindowBuilder::new().with_title(tr("Установка Nyx", &[])).with_inner_size(LogicalSize::new(SIZE.0, SIZE.1)).with_resizable(false)
        .with_maximizable(false).with_visible(false).with_drag_and_drop(false).with_decorations(false).with_transparent(true).with_undecorated_shadow(false);
    if let Ok(i) = Icon::from_resource(1, Some(PhysicalSize::new(32, 32))) {
        wb = wb.with_window_icon(Some(i));
    }
    if let Ok(i) = Icon::from_resource(1, Some(PhysicalSize::new(48, 48))) {
        wb = wb.with_taskbar_icon(Some(i));
    }
    let win = wb.build(&el)?;
    let h = HWND(win.hwnd() as *mut _);
    dwm(h, DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
    dwm(h, DWMWA_WINDOW_CORNER_PREFERENCE, 2);
    dwm(h, DWMWA_TRANSITIONS_FORCEDISABLED, 1);
    if let Some(m) = win.current_monitor().or(win.primary_monitor()) {
        let (ms, mp, ws) = (m.size(), m.position(), win.outer_size());
        win.set_outer_position(PhysicalPosition::new(mp.x + (ms.width as i32 - ws.width as i32) / 2, mp.y + (ms.height as i32 - ws.height as i32) / 2));
    }
    let web_dir = work_dir().join("web");
    let mut ctx = WebContext::new(Some(web_dir));
    let (p1, p2, proxy) = (el.create_proxy(), el.create_proxy(), el.create_proxy());
    let web = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_custom_protocol("nyx".into(), |_, r| {
            let (code, mime, body) = serve(r.uri().path());
            wry::http::Response::builder().status(code).header("Content-Type", mime).header("X-Content-Type-Options", "nosniff")
                .header("Content-Security-Policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; font-src 'self'; base-uri 'none'; form-action 'none'")
                .body(body).expect("ответ страницы")
        })
        .with_url("nyx://localhost/").with_transparent(true).with_devtools(cfg!(debug_assertions)).with_hotkeys_zoom(false)
        .with_browser_accelerator_keys(cfg!(debug_assertions)).with_default_context_menus(cfg!(debug_assertions))
        .with_navigation_handler(|u| u.starts_with(HOST) || u.starts_with("nyx://localhost/"))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |e, _| if matches!(e, PageLoadEvent::Finished) { let _ = p1.send_event(Msg::Loaded); })
        .with_ipc_handler(move |r| { let _ = p2.send_event(Msg::Ipc(r.into_body())); })
        .build(&win)?;

    let mut page = Some((web, ctx));
    let mut closing: Option<Instant> = None;
    let mut busy = false; // идёт установка или удаление — окно не закрываем
    el.run(move |e, _, flow| {
        let js = |s: &str| if let Some((w, _)) = &page { let _ = w.evaluate_script(s); };
        let mut close = false;
        match e {
            Event::UserEvent(Msg::Loaded) => {
                let mut s = state();
                s["remove"] = json!(remove && s["mode"] != "fresh");
                win.set_visible(true);
                win.set_focus();
                js(&format!("nyxOpen({s})"));
            }
            Event::UserEvent(Msg::Js(s)) => js(&s),
            Event::UserEvent(Msg::Done(s)) => {
                busy = false;
                js(&s);
            }
            Event::UserEvent(Msg::Ipc(m)) => match m.as_str() {
                "drag" => { let _ = win.drag_window(); }
                "min" => win.set_minimized(true),
                "opened" => if closing.is_none() { win.set_undecorated_shadow(true) },
                "close" => close = true,
                "closed" => if closing.is_some() { closing = Some(Instant::now()) },
                _ => if let Ok(v) = serde_json::from_str::<Value>(&m) && !busy {
                    busy = matches!(v["do"].as_str(), Some("install" | "uninstall"));
                    command(proxy.clone(), win.hwnd() as isize, v);
                },
            },
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => close = true,
            _ => {}
        }
        if close && !busy && closing.is_none() {
            closing = Some(Instant::now() + Duration::from_millis(1500)); // страница не ответила — закрываем без анимации
            win.set_undecorated_shadow(false);
            js("nyxClose()");
        }
        *flow = match closing {
            Some(t) if Instant::now() >= t => {
                win.set_visible(false);
                page = None; // Edge закрывается — потом убираем за ним папку
                let end = Instant::now() + Duration::from_secs(3);
                while std::fs::remove_dir_all(work_dir()).is_err_and(|e| e.kind() != io::ErrorKind::NotFound) && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(100));
                }
                ControlFlow::Exit
            }
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_when_new_is_gone() {
        let d = std::env::temp_dir().join(format!("nyx-undo-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for new in [false, true] { // нового нет (карантин) — и новый на месте
            std::fs::write(d.join(OLD), b"old").unwrap();
            let _ = std::fs::remove_file(d.join(EXE));
            if new {
                std::fs::write(d.join(EXE), b"new").unwrap();
            }
            undo(&d).unwrap();
            assert_eq!(std::fs::read(d.join(EXE)).unwrap(), b"old");
        }
        assert!(undo(&d).is_err() && d.join(EXE).exists()); // возвращать нечего — рабочий файл не трогаем
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Весь путь «понарошку»: NYX_SETUP_ROOT=<пустая папка> cargo test installs_and_leaves -- --ignored
    #[test]
    #[ignore]
    fn installs_and_leaves_nothing() {
        let root = test_root().expect("нужна NYX_SETUP_ROOT");
        let r = install(&json!({"dir": default_dir().display().to_string(), "start": true, "desktop": true, "autostart": true})).unwrap();
        assert_eq!(r["warn"], json!([]));
        let (dir, v) = installed().unwrap();
        assert!(dir.starts_with(&root) && v == VERSION);
        assert!(start_link().unwrap().exists() && desktop_link().unwrap().exists());
        std::fs::create_dir_all(data_dir().unwrap()).unwrap();
        std::fs::write(data_dir().unwrap().join("config.json"), b"{}").unwrap();
        assert_eq!(uninstall(true).unwrap(), json!({"warn": [], "left": null}));
        assert!(installed().is_none() && !dir.exists() && !data_dir().unwrap().exists());
        assert!(!start_link().unwrap().exists() && !desktop_link().unwrap().exists());
    }

    #[test]
    fn own_dir_rules() {
        let ok = |a: &str| own_dir(a).unwrap().display().to_string();
        assert_eq!(ok(r"D:\"), r"D:\Nyx");
        assert_eq!(ok(r"D:\Programs\"), r"D:\Programs\Nyx");
        assert_eq!(ok("D:/Programs/nyx"), r"D:\Programs\nyx");
        for bad in ["", "Nyx", r"..\x", r"C:Nyx", r"\\srv\share\x", r"\\?\C:\x", r"D:\a\..\b", r"C:\Windows", r"c:\WINDOWS\system32\x"] {
            assert!(own_dir(bad).is_err(), "{bad}");
        }
        let data = PathBuf::from(std::env::var_os("APPDATA").unwrap());
        assert!(own_dir(&data.to_string_lossy()).is_err()); // стало бы …\Roaming\Nyx — папкой настроек
    }

    #[test]
    fn versions() {
        assert!(version_key("0.10.0") > version_key("0.9.9"));
        assert!(version_key("1.0") > version_key("0.99.1-beta"));
        assert_eq!(version_key("1.2.3"), version_key("1.2.3-rc1"));
    }

    #[test]
    fn place_and_clean_touch_only_own_files() {
        let d = std::env::temp_dir().join(format!("nyx-place-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("чужой.txt"), "1").unwrap();
        place(b"one", &d, false).unwrap();
        place(b"two", &d, false).unwrap();
        assert_eq!(std::fs::read(d.join(EXE)).unwrap(), b"two");
        assert!(!d.join(OLD).exists() && !d.join(NEW).exists());
        clean_dir(&d).unwrap();
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1); // чужое осталось, папка тоже
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn page_has_all_parts() {
        let p = page();
        assert!(!p.contains("/*EYE*/") && !p.contains("<!--EYE-->") && !p.contains("/*FONTS+COLORS*/"));
        assert!(p.contains("id=\"e-iris\"") && p.contains("--acc2:") && p.contains("return {\n    blink, lid,") && p.contains("const Curl = "));
    }
}

//! Профили HP Victus: тихий, обычный, производительность — те же три режима, что в OMEN Gaming Hub.
//! BIOS принимает их только от администратора, а Nyx работает без его прав и получить их не должен. Поэтому при
//! включении (Windows один раз спросит разрешение) создаются три задания планировщика от имени системы. Команда в каждом
//! зашита целиком, изменить её может только администратор, а запустить — этот пользователь. Ни файлов, ни службы.
//! Обороты сами не задаём: за температурой в любом профиле следит BIOS.
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::TaskScheduler::{IRegisteredTask, ITaskService, TASK_STATE_QUEUED, TASK_STATE_RUNNING, TaskScheduler};
use windows::Win32::System::Variant::VARIANT;
use windows::core::BSTR;

use crate::config::lk;

/// Платы, для которых эти команды описаны в драйвере Linux (hp-wmi.c, victus_thermal_profile_boards). На остальных не пробуем.
const BOARDS: [&str; 4] = ["88EE", "88F8", "8A25", "8A26"];
const MODES: [(&str, u8); 3] = [("quiet", 3), ("normal", 0), ("fast", 1)];
const FOLDER: &str = r"\Nyx";
const WAIT: Duration = Duration::from_secs(15);

/// Выключено 29.12.2026: на 88EE после сна и смены профилей вентиляторы почти не крутились при 98°. Пока причина не найдена,
/// Nyx сам ничего в BIOS не отправляет; убрать уже созданные задания можно.
pub const TRUSTED: bool = false;

static LAST: AtomicU8 = AtomicU8::new(0); // номер в MODES + 1; узнать режим у BIOS без администратора нельзя — помним сами (config: «fans»)
static ONE: Mutex<()> = Mutex::new(());
static READY: Mutex<Option<(bool, Instant)>> = Mutex::new(None); // телефон спрашивает каждые 3 с, а планировщик — раз в минуту

fn board() -> Option<String> {
    let k = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS").ok()?;
    let maker: String = k.get_value("BaseBoardManufacturer").ok()?;
    maker.trim().eq_ignore_ascii_case("HP").then(|| k.get_value("BaseBoardProduct").ok()).flatten()
}

pub fn supported() -> bool {
    static S: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| board().is_some_and(|b| BOARDS.contains(&b.trim())));
    *S
}

struct Com;
impl Com {
    fn new() -> Option<Com> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok().then_some(Com)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn task(mode: &str) -> windows::core::Result<IRegisteredTask> {
    let none = VARIANT::default();
    unsafe {
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        s.Connect(&none, &none, &none, &none)?;
        s.GetFolder(&BSTR::from(FOLDER))?.GetTask(&BSTR::from(format!("victus-{mode}")))
    }
}

/// Задания на месте — профили включены.
pub fn ready() -> bool {
    let mut g = lk(&READY);
    if let Some((r, at)) = *g && at.elapsed() < Duration::from_secs(60) {
        return r;
    }
    let r = look();
    *g = Some((r, Instant::now()));
    r
}

fn look() -> bool {
    supported() && std::thread::spawn(|| Com::new().is_some_and(|_c| MODES.iter().all(|(m, _)| task(m).is_ok()))).join().unwrap_or(false)
}

pub fn info() -> Value {
    if !supported() {
        return Value::Null;
    }
    let last = LAST.load(Ordering::Relaxed);
    if !TRUSTED && !ready() {
        return Value::Null; // включить нельзя, убирать нечего — и строки в окне нет
    }
    json!({"ready": ready(), "mode": MODES.get((last as usize).wrapping_sub(1)).map(|m| m.0)})
}

/// При запуске: включить то, что выбрано в прошлый раз, — BIOS после перезагрузки мог его забыть, а Nyx мог закрыться посреди дрёмы.
pub fn init(ctx: std::sync::Arc<crate::server::Ctx>) {
    if TRUSTED && supported() {
        std::thread::spawn(move || {
            let mode = ctx.cfg.get_str("fans");
            if MODES.iter().any(|m| m.0 == mode) && ready() && let Err(e) = set(&ctx.cfg, &mode) {
                eprintln!("Nyx: профиль не включился: {e}");
            }
        });
    }
}

/// Дрёма: на время — тихий, потом — как было. Не выбирали — не трогаем: не знали бы, что возвращать.
pub fn nap(on: bool) {
    if !TRUSTED {
        return;
    }
    let last = LAST.load(Ordering::Relaxed) as usize;
    let Some(was) = MODES.get(last.wrapping_sub(1)) else { return };
    let _one = lk(&ONE);
    let mode = if on { "quiet" } else { was.0 };
    let _ = std::thread::spawn(move || run(mode)).join();
}

pub fn set(cfg: &crate::config::Config, mode: &str) -> Result<(), String> {
    let i = MODES.iter().position(|m| m.0 == mode).ok_or("Неверный запрос")?;
    if !supported() {
        return Err("На этом ноутбуке профилей нет".into());
    }
    if !TRUSTED {
        return Err("Профили пока выключены: проверяем вентиляторы".into());
    }
    let _one = lk(&ONE);
    let code = std::thread::spawn(move || run(MODES[i].0)).join().unwrap_or(None).ok_or("Сначала включи профили в окне Nyx на ПК")?;
    if code != 0 {
        eprintln!("Nyx: профиль Victus — BIOS ответил {code}");
        return Err("Ноутбук не принял этот профиль".into());
    }
    LAST.store(i as u8 + 1, Ordering::Relaxed);
    if cfg.get_str("fans") != MODES[i].0 {
        let mut v = lk(&cfg.v);
        v.insert("fans".into(), json!(MODES[i].0));
        crate::config::save(v);
    }
    Ok(())
}

/// Код ответа BIOS; None — заданий нет.
fn run(mode: &str) -> Option<i32> {
    let _c = Com::new()?;
    unsafe {
        let t = task(mode).ok()?;
        t.Run(&VARIANT::default()).ok()?;
        let end = Instant::now() + WAIT;
        std::thread::sleep(Duration::from_millis(300));
        while matches!(t.State(), Ok(s) if s == TASK_STATE_RUNNING || s == TASK_STATE_QUEUED) {
            if Instant::now() > end {
                return Some(-1);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Some(t.LastTaskResult().unwrap_or(-1))
    }
}

fn user_sid() -> Option<String> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).ok()?;
        let mut buf = [0u64; 32]; // с выравниванием под указатель
        let mut n = 0;
        let ok = GetTokenInformation(t, TokenUser, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as u32, &mut n);
        let _ = CloseHandle(t);
        ok.ok()?;
        let mut p = windows::core::PWSTR::null();
        ConvertSidToStringSidW((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut p).ok()?;
        let s = p.to_string().ok();
        LocalFree(Some(HLOCAL(p.0.cast())));
        s
    }
}

/// Включить или убрать профили. Windows спросит разрешение администратора; ждём ответа.
pub fn enable(on: bool) -> Result<(), String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::core::{HSTRING, PCWSTR, w};
    if !supported() {
        return Err("На этом ноутбуке профилей нет".into());
    }
    if on && !TRUSTED {
        return Err("Профили пока выключены: проверяем вентиляторы".into());
    }
    let _one = lk(&ONE);
    let ps = crate::procs::system32(r"WindowsPowerShell\v1.0\powershell.exe").to_string_lossy().into_owned();
    let sid = user_sid().ok_or("Windows не назвала пользователя")?;
    let file = HSTRING::from(&ps);
    let args = HSTRING::from(format!("-NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand {}", encoded(&setup_script(on, &sid, &ps))));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS, lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()), lpParameters: PCWSTR(args.as_ptr()), nShow: 0, ..Default::default()
    };
    let code = unsafe {
        ShellExecuteExW(&mut i).map_err(|_| "Windows не дала разрешения")?;
        WaitForSingleObject(i.hProcess, 60_000);
        let mut c = 1;
        let _ = GetExitCodeProcess(i.hProcess, &mut c);
        let _ = CloseHandle(i.hProcess);
        c
    };
    *lk(&READY) = None;
    if code != 0 || ready() != on {
        return Err("Не получилось настроить профили".into());
    }
    if !on {
        LAST.store(0, Ordering::Relaxed);
    }
    Ok(())
}

/// Команда BIOS 0x1A с данными FF, режим — так же её отправляет сам OMEN Gaming Hub.
fn bios(mode: u8) -> String {
    format!(
        "$ErrorActionPreference='Stop';try{{$n='root/wmi';\
$d=New-CimInstance -Namespace $n -ClassName hpqBDataIn -ClientOnly -Property @{{Sign=[byte[]](83,69,67,85);Command=[uint32]131080;CommandType=[uint32]26;Size=[uint32]4;hpqBData=[byte[]](255,{mode},0,0)}};\
$r=Get-CimInstance -Namespace $n -ClassName hpqBIntM|Select-Object -First 1|Invoke-CimMethod -MethodName hpqBIOSInt0 -Arguments @{{InData=[ciminstance]$d}};\
exit [int]$r.OutData.rwReturnCode}}catch{{exit 999}}"
    )
}

fn encoded(script: &str) -> String {
    crate::crypto::b64e(&script.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>())
}

/// Что выполнит администратор: создать задания для пользователя sid или убрать их.
fn setup_script(on: bool, sid: &str, powershell: &str) -> String {
    // свои модули пользователя администратору не подсовываем
    let mut s = String::from("$ErrorActionPreference='Stop';$env:PSModulePath=\"$PSHOME\\Modules\";try{$s=New-Object -ComObject Schedule.Service;$s.Connect();$root=$s.GetFolder('\\');");
    if on {
        s += "try{$f=$s.GetFolder('\\Nyx')}catch{$f=$root.CreateFolder('\\Nyx')};";
        for (name, mode) in MODES {
            s += &format!(
                "$t=$s.NewTask(0);$t.Settings.DisallowStartIfOnBatteries=$false;$t.Settings.StopIfGoingOnBatteries=$false;\
$t.Settings.ExecutionTimeLimit='PT1M';$t.Settings.Hidden=$true;$t.Principal.RunLevel=1;$a=$t.Actions.Create(0);$a.Path='{powershell}';\
$a.Arguments='-NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand {}';\
[void]$f.RegisterTaskDefinition('victus-{name}',$t,6,'SYSTEM',$null,5,'D:P(A;;FA;;;BA)(A;;FA;;;SY)(A;;GRGX;;;{sid})');",
                encoded(&bios(mode))
            );
        }
    } else {
        for (name, _) in MODES {
            s += &format!("try{{$s.GetFolder('\\Nyx').DeleteTask('victus-{name}',0)}}catch{{}};");
        }
        s += "try{$root.DeleteFolder('Nyx',0)}catch{};";
    }
    s + "exit 0}catch{exit 1}"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_fixed() {
        let on = setup_script(true, "S-1-5-21-1", r"C:\Windows\System32\x.exe");
        assert_eq!(on.matches("RegisterTaskDefinition").count(), 3);
        assert!(encoded(&on).len() < 30_000); // командная строка Windows — до 32767 знаков
        assert!(!setup_script(false, "S", "x").contains("Register"));
        assert!(bios(3).contains("(255,3,0,0)"));
    }
}

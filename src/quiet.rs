//! Погасить экран с телефона, а ПК пусть работает дальше.
//! И дрёма (эксперимент): ПК заперт, экран погашен, план питания — экономный, но ПК на связи и возвращается с телефона.
//! Настоящий сон так не умеет: во сне ноутбук не слышит Wi-Fi.
//! Прежний план питания записан в файл: если Nyx закроют или ПК выключится, он вернётся при следующем запуске.
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::config::lk;

const TICK: Duration = Duration::from_secs(2);
const LOW_BATTERY: u8 = 20; // меньше — отпускаем: дальше ПК уснёт сам по настройкам Windows
const SAVER: Guid = Guid(0xa184_1308, 0x3541, 0x4fab, [0xbc, 0x81, 0xf7, 0x15, 0x56, 0xf2, 0x0b, 0x4a]);

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
struct Guid(u32, u16, u16, [u8; 8]);

#[repr(C)]
#[derive(Default)]
struct Power {
    ac: u8,
    flag: u8,
    percent: u8,
    saver: u8,
    left: u32,
    full: u32,
}

#[repr(C)]
struct Subscribe {
    call: unsafe extern "system" fn(usize, u32, *const Setting) -> u32,
    ctx: usize,
}

#[repr(C)]
struct Setting {
    what: Guid,
    len: u32,
    data: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetThreadExecutionState(flags: u32) -> u32;
    fn GetSystemPowerStatus(p: *mut Power) -> i32;
    fn LocalFree(p: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
}
#[link(name = "powrprof")]
unsafe extern "system" {
    fn PowerGetActiveScheme(root: usize, out: *mut *mut Guid) -> u32;
    fn PowerSetActiveScheme(root: usize, scheme: *const Guid) -> u32;
    fn PowerSettingRegisterNotification(setting: *const Guid, flags: u32, to: *const Subscribe, handle: *mut isize) -> u32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> isize;
    fn CloseDesktop(d: isize) -> i32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn PostMessageW(w: isize, msg: u32, wp: usize, lp: isize) -> i32;
    fn mouse_event(flags: u32, dx: i32, dy: i32, data: u32, extra: usize);
}
const CONTINUOUS: u32 = 0x8000_0000;
const SYSTEM: u32 = 1;
const DISPLAY: u32 = 2;

static RUN: AtomicU64 = AtomicU64::new(0); // номер идущего режима, 0 — выключен
static NEXT: AtomicU64 = AtomicU64::new(1);
static PLAN: Mutex<()> = Mutex::new(()); // план питания меняет кто-то один

pub fn on() -> bool {
    RUN.load(Ordering::SeqCst) != 0
}

/// Рабочий стол доступен — значит, ПК не заперт. На экране входа Windows не даёт его открыть.
pub fn unlocked() -> bool {
    unsafe {
        let d = OpenInputDesktop(0, 0, 0x0100); // DESKTOP_SWITCHDESKTOP
        d != 0 && CloseDesktop(d) != 0
    }
}

static DARK: AtomicBool = AtomicBool::new(false); // экран погашен (или погас сам) — говорит Windows
const DISPLAY_STATE: Guid = Guid(0x6fe6_9556, 0x704a, 0x47a0, [0x8f, 0x24, 0xc2, 0x8d, 0x93, 0x6f, 0xda, 0x47]);

unsafe extern "system" fn display_changed(_: usize, _: u32, s: *const Setting) -> u32 {
    if let Some(s) = unsafe { s.as_ref() } && s.what == DISPLAY_STATE && s.len >= 4 {
        DARK.store(s.data == 0, Ordering::Relaxed); // 0 — погашен, 1 — горит, 2 — притушен
    }
    0
}

/// Один раз при запуске: следить за экраном и вернуть план питания, если прошлый раз оборвался.
pub fn init() {
    restore();
    let to = Subscribe { call: display_changed, ctx: 0 };
    let mut h = 0;
    unsafe { PowerSettingRegisterNotification(&DISPLAY_STATE, 2, &to, &mut h) }; // DEVICE_NOTIFY_CALLBACK; до конца работы
}

pub fn dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// 2 — погасить, -1 — зажечь. Просим через своё окно: разосланное всем могло бы сработать позже и погасить экран ещё раз.
fn monitor(state: isize) {
    let w = crate::tray::hwnd();
    unsafe {
        PostMessageW(if w != 0 { w } else { 0xffff }, 0x0112, 0xF170, state); // WM_SYSCOMMAND, SC_MONITORPOWER
    }
}

static OFF: AtomicU64 = AtomicU64::new(0); // не 0 — экран погасили с телефона, номер этого раза

/// Экран погашен с телефона: обновление подождёт, иначе новый Nyx зажёг бы его.
pub fn busy() -> bool {
    on() || OFF.load(Ordering::SeqCst) != 0
}

/// Погасить экран; пока он погашен, ПК не засыпает. hold — гасить снова, если его зажгли мышкой или клавиатурой.
/// Удержание снимают телефон, Esc на 3 секунды или экран входа Windows (Ctrl+Alt+Del): без телефона ПК не должен остаться тёмным.
pub fn screen_off(hold: bool) {
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    OFF.store(id, Ordering::SeqCst);
    monitor(2);
    std::thread::spawn(move || {
        unsafe { SetThreadExecutionState(CONTINUOUS | SYSTEM) }; // действует, пока жив этот поток
        let mut hold = hold && unlocked();
        let (mut esc, mut seen) = (0, std::time::SystemTime::now());
        std::thread::sleep(TICK); // гаснет не сразу
        while OFF.load(Ordering::SeqCst) == id {
            let slept = seen.elapsed().is_ok_and(|d| d > Duration::from_secs(30)); // ПК всё-таки усыпили
            seen = std::time::SystemTime::now();
            if hold && !unlocked() {
                hold = false; // заперли или открыли экран входа: сам экран не трогаем
            }
            if hold {
                esc = if unsafe { GetAsyncKeyState(0x1B) } < 0 { esc + 1 } else { 0 };
            }
            let done = slept || low() || if hold { esc >= 12 } else { !dark() };
            if done {
                if OFF.compare_exchange(id, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() && esc >= 12 {
                    screen_on();
                }
                break;
            }
            if hold && !dark() {
                monitor(2);
            }
            std::thread::sleep(if hold { Duration::from_millis(250) } else { TICK });
        }
        unsafe { SetThreadExecutionState(CONTINUOUS) };
    });
}

/// Экран загорается; запертый ПК остаётся на экране входа.
pub fn screen_on() {
    unsafe {
        OFF.store(0, Ordering::SeqCst);
        monitor(-1);
        SetThreadExecutionState(DISPLAY | SYSTEM);
        mouse_event(1, 1, 0, 0, 0);
        mouse_event(1, -1, 0, 0, 0);
    }
}

fn low() -> bool {
    let mut p = Power::default();
    let known = unsafe { GetSystemPowerStatus(&mut p) } != 0;
    known && p.ac == 0 && p.percent < LOW_BATTERY
}

fn file() -> PathBuf {
    crate::config::data_dir().join("quiet-plan")
}

fn active() -> Option<Guid> {
    let mut p = std::ptr::null_mut();
    if unsafe { PowerGetActiveScheme(0, &mut p) } != 0 || p.is_null() {
        return None;
    }
    let g = unsafe { *p };
    unsafe { LocalFree(p.cast()) };
    Some(g)
}

fn text(g: &Guid) -> String {
    format!("{:08x}{:04x}{:04x}{}", g.0, g.1, g.2, hex::encode(g.3))
}

fn parse(s: &str) -> Option<Guid> {
    let b: [u8; 16] = hex::decode(s.trim()).ok()?.try_into().ok()?;
    Some(Guid(u32::from_be_bytes(b[..4].try_into().ok()?), u16::from_be_bytes([b[4], b[5]]), u16::from_be_bytes([b[6], b[7]]), b[8..].try_into().ok()?))
}

/// Экономный план. Не записали прежний — не меняем: иначе некуда было бы возвращаться.
fn save_power() {
    let _one = lk(&PLAN);
    let (f, Some(was)) = (file(), active()) else { return };
    if was != SAVER && !f.exists() && std::fs::write(&f, text(&was)).is_ok() && unsafe { PowerSetActiveScheme(0, &SAVER) } != 0 {
        let _ = std::fs::remove_file(&f); // такого плана в этой Windows нет
    }
}

/// Вернуть прежний план.
fn restore() {
    let _one = lk(&PLAN);
    let f = file();
    let Ok(s) = std::fs::read_to_string(&f) else { return };
    // за это время план сменил хозяин ПК — его выбор важнее
    let ok = match parse(&s) {
        Some(g) if active() == Some(SAVER) => unsafe { PowerSetActiveScheme(0, &g) == 0 },
        _ => true,
    };
    if ok {
        let _ = std::fs::remove_file(&f);
    }
}

pub fn start() -> Result<(), String> {
    if on() {
        screen_off(false);
        return Ok(());
    }
    crate::power::lock()?;
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    RUN.store(id, Ordering::SeqCst);
    std::thread::spawn(move || {
        // запрет сна действует, пока жив поток, который его попросил
        unsafe { SetThreadExecutionState(CONTINUOUS | SYSTEM) };
        save_power();
        crate::victus::nap(true);
        let began = Instant::now();
        let mut locked = false;
        std::thread::sleep(TICK);
        if RUN.load(Ordering::SeqCst) == id {
            screen_off(false);
        }
        while RUN.load(Ordering::SeqCst) == id {
            let free = unlocked();
            locked |= !free;
            // отперли на самом ПК, или запереть так и не вышло, или садится батарея
            if (free && (locked || began.elapsed() > Duration::from_secs(20))) || low() {
                let _ = RUN.compare_exchange(id, 0, Ordering::SeqCst, Ordering::SeqCst);
                break;
            }
            std::thread::sleep(TICK);
        }
        // отсюда, а не из stop(): вернёт и после тихого профиля, который ещё включался
        if !on() {
            restore();
            crate::victus::nap(false);
        }
        unsafe { SetThreadExecutionState(CONTINUOUS) };
    });
    Ok(())
}

pub fn stop() -> bool {
    let was = RUN.swap(0, Ordering::SeqCst) != 0;
    if was {
        restore();
        screen_on();
    }
    was
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_survives_the_file() {
        assert_eq!(text(&SAVER), "a184130835414fabbc81f71556f20b4a");
        assert_eq!(parse(&text(&SAVER)), Some(SAVER));
        for bad in ["", "zz", "a1841308", "a184130835414fabbc81f71556f20b4a00"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_the_real_plan() {
        assert!(active().is_some());
    }
}

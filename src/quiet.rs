//! Погасить экран с телефона, а ПК пусть работает дальше.
//! И дрёма (на кнопке «Отдых», эксперимент): ПК заперт, экран погашен, план питания — экономный, но ПК на связи и возвращается с телефона.
//! Настоящий сон так не умеет: во сне ноутбук не слышит Wi-Fi.
//! И «Тихо»: ПК работает как обычно, но процессор не разгоняется — меньше тепла и шума.
//! Прежний план питания записан в файл: если Nyx закроют или ПК выключится, он вернётся при следующем запуске.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::config::lk;

const TICK: Duration = Duration::from_secs(2);
const LOW_BATTERY: u8 = 20; // меньше — отпускаем: дальше ПК уснёт сам по настройкам Windows
const BALANCED: Guid = Guid(0x381b_4222, 0xf694, 0x41f0, [0x96, 0x85, 0xff, 0x5b, 0xb2, 0x60, 0xdf, 0x2e]);
const CALM: Guid = Guid(0x4e79_7863, 0x616c, 0x4d00, [0x9b, 0x1e, 0x6e, 0x79, 0x78, 0x71, 0x75, 0x69]); // наш
const CPU: Guid = Guid(0x5453_3251, 0x82be, 0x4824, [0x96, 0xc1, 0x47, 0xb6, 0x0b, 0x74, 0x0d, 0x00]);
/// (настройка процессора, значение, без неё никак)
const CALM_CPU: [(Guid, u32, bool); 4] = [
    (Guid(0xbc50_38f7, 0x23e0, 0x4960, [0x96, 0xda, 0x33, 0xab, 0xaf, 0x59, 0x35, 0xec]), CALM_MAX, true), // наибольшая частота, %
    (Guid(0x893d_ee8e, 0x2bef, 0x41e0, [0x89, 0xc6, 0xb5, 0x5d, 0x09, 0x29, 0x96, 0x4c]), 5, true),        // наименьшая, %
    (Guid(0xbe33_7238, 0x0d82, 0x4146, [0xa9, 0x60, 0x4f, 0x37, 0x49, 0xd4, 0x70, 0xc7]), 0, false),       // разгон: выключен
    (Guid(0x3668_7f9e, 0xe3a5, 0x4dbf, [0xb1, 0xdc, 0x15, 0xeb, 0x38, 0x1c, 0x68, 0x63]), 80, false),      // 0 — скорость, 100 — экономия
];
const CALM_MAX: u32 = 70;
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
    fn PowerDuplicateScheme(root: usize, from: *const Guid, to: *mut *mut Guid) -> u32;
    fn PowerDeleteScheme(root: usize, scheme: *const Guid) -> u32;
    fn PowerWriteACValueIndex(root: usize, scheme: *const Guid, group: *const Guid, what: *const Guid, value: u32) -> u32;
    fn PowerWriteDCValueIndex(root: usize, scheme: *const Guid, group: *const Guid, what: *const Guid, value: u32) -> u32;
    fn PowerWriteFriendlyName(root: usize, scheme: *const Guid, group: *const Guid, what: *const Guid, name: *const u8, bytes: u32) -> u32;
    fn PowerSettingRegisterNotification(setting: *const Guid, flags: u32, to: *const Subscribe, handle: *mut isize) -> u32;
}
#[link(name = "wtsapi32")]
unsafe extern "system" {
    fn WTSQuerySessionInformationW(server: isize, session: u32, what: i32, out: *mut *mut i32, bytes: *mut u32) -> i32;
    fn WTSFreeMemory(p: *mut core::ffi::c_void);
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
static WANT_CALM: AtomicBool = AtomicBool::new(false); // «Тихо» просили включить

pub fn on() -> bool {
    RUN.load(Ordering::SeqCst) != 0
}

/// ПК не заперт? Спрашиваем у самого сеанса Windows: доступность рабочего стола у запертого ПК на миг мелькает
/// (гаснет экран, меняется картинка блокировки), и дрёма от этого обрывалась.
pub fn unlocked() -> bool {
    unsafe {
        let (mut p, mut n) = (std::ptr::null_mut::<i32>(), 0);
        if WTSQuerySessionInformationW(0, u32::MAX, 25, &mut p, &mut n) != 0 && !p.is_null() { // свой сеанс, WTSSessionInfoEx
            // WTSINFOEXW: Level, выравнивание, SessionId, SessionState, SessionFlags (0 — заперт, 1 — нет)
            let flag = (n >= 20 && *p == 1).then(|| *p.add(4));
            WTSFreeMemory(p.cast());
            if let Some(f @ (0 | 1)) = flag {
                return f == 1;
            }
        }
        // не ответила — по старинке: на экране входа Windows не даёт открыть рабочий стол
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
    // «Тихо» переживает перезагрузку и обновление Nyx, даже если всё оборвалось посреди дрёмы
    let now = active();
    let nap = now == Some(SAVER) && saved(&file()).is_some_and(|s| s.nap && s.calm);
    WANT_CALM.store(now == Some(CALM) || nap, Ordering::SeqCst);
    sync();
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

/// Наш план «Тихо»: копия того, что был, но процессор не разгоняется. Планы хозяина ПК не правим, только переключаемся.
/// К вентиляторам и BIOS не обращаемся: меньше тепла — и они сами крутятся тише.
fn make_calm(base: &Guid) -> bool {
    unsafe {
        PowerDeleteScheme(0, &CALM); // остался от прошлого раза; у включённого плана не выйдет — и копия ниже тоже
        let mut id = CALM;
        let mut to = &raw mut id;
        if PowerDuplicateScheme(0, base, &mut to) != 0 {
            return false;
        }
        let name: Vec<u16> = crate::lang::tr("Nyx: тихо", &[]).encode_utf16().chain([0]).collect();
        PowerWriteFriendlyName(0, &CALM, std::ptr::null(), std::ptr::null(), name.as_ptr().cast(), name.len() as u32 * 2);
        let ok = CALM_CPU.iter().all(|(what, v, must)| {
            let ac = PowerWriteACValueIndex(0, &CALM, &CPU, what, *v);
            let dc = PowerWriteDCValueIndex(0, &CALM, &CPU, what, *v);
            !must || ac == 0 && dc == 0
        });
        if !ok {
            PowerDeleteScheme(0, &CALM);
        }
        ok
    }
}

/// Запись в файле: прежний план и что поверх него включил Nyx. «<план> nap calm»; один план без слов — от прежних версий, те писали только в дрёме.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Saved {
    base: Guid,
    nap: bool,
    calm: bool,
}

impl Saved {
    fn read(s: &str) -> Option<Saved> {
        let mut w = s.split_whitespace();
        let base = parse(w.next()?).filter(|g| *g != CALM)?;
        let rest: Vec<&str> = w.collect();
        Some(Saved { base, nap: rest.is_empty() || rest.contains(&"nap"), calm: rest.contains(&"calm") })
    }

    fn line(&self) -> String {
        format!("{}{}{}", text(&self.base), if self.nap { " nap" } else { "" }, if self.calm { " calm" } else { "" })
    }
}

fn saved(f: &Path) -> Option<Saved> {
    Saved::read(&std::fs::read_to_string(f).ok()?)
}

/// Привести план питания к тому, что включено: дрёма — экономный, «Тихо» — свой, иначе — прежний.
/// Прежний записан в файл. Не записали — не меняем: иначе некуда было бы возвращаться.
fn sync() -> bool {
    sync_at(&file())
}

fn sync_at(f: &Path) -> bool {
    let _one = lk(&PLAN);
    let Some(now) = active() else { return false };
    let old = saved(f);
    // экономный план мог выбрать и сам хозяин ПК: наш он, только если его включила дрёма
    let ours = now == CALM || now == SAVER && old.is_some_and(|o| o.nap);
    let (nap, calm) = (on(), WANT_CALM.load(Ordering::SeqCst));
    if !nap && !calm {
        // за это время план сменил хозяин ПК — его выбор важнее
        let ok = !ours || {
            let back = old.map_or(BALANCED, |o| o.base);
            // прежний план могли удалить — тогда обычный, он есть всегда
            unsafe { PowerSetActiveScheme(0, &back) == 0 || PowerSetActiveScheme(0, &BALANCED) == 0 }
        };
        if ok {
            let _ = std::fs::remove_file(f);
            unsafe { PowerDeleteScheme(0, &CALM) };
        }
        return ok;
    }
    let want = if nap { SAVER } else { CALM };
    let base = if ours { old.map_or(BALANCED, |o| o.base) } else { now };
    let new = Saved { base, nap, calm };
    if old != Some(new) && std::fs::write(f, new.line()).is_err() {
        return false;
    }
    if now == want {
        return true;
    }
    let ok = (want != CALM || make_calm(&base)) && unsafe { PowerSetActiveScheme(0, &want) } == 0;
    if !ok {
        // такого плана в этой Windows нет или менять его нельзя: всё как было
        let _ = match old.filter(|_| ours) {
            Some(o) => std::fs::write(f, o.line()),
            None => std::fs::remove_file(f),
        };
    }
    ok
}

/// Nyx удаляют (он уже закрыт): вернуть план, если прошлый раз оборвался. Папку настроек не создаём.
pub fn restore(dir: &Path) -> bool {
    sync_at(&dir.join("quiet-plan"))
}

/// «Тихо» включено? Во время дрёмы — включится ли после неё. План сменил хозяин ПК — уже нет.
pub fn calm() -> bool {
    if on() { WANT_CALM.load(Ordering::SeqCst) } else { active() == Some(CALM) }
}

pub fn set_calm(yes: bool) -> Result<(), String> {
    let was = WANT_CALM.swap(yes, Ordering::SeqCst);
    if sync() {
        return Ok(());
    }
    WANT_CALM.store(was, Ordering::SeqCst);
    Err("Windows не дала сменить план питания".into())
}

static KEEP: AtomicBool = AtomicBool::new(false);

/// Nyx сейчас перезапустится (обновление): «Тихо» пусть останется, новый Nyx его подхватит.
pub fn keep() {
    KEEP.store(true, Ordering::SeqCst);
}

/// Nyx закрывается: без него «Тихо» было бы нечем выключить.
pub fn exit() {
    stop();
    if !KEEP.load(Ordering::SeqCst) {
        let _ = set_calm(false);
    }
}

pub fn start() -> Result<(), String> {
    if on() {
        screen_off(false);
        return Ok(());
    }
    crate::power::lock()?;
    WANT_CALM.store(calm(), Ordering::SeqCst); // план мог смениться без нас
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    RUN.store(id, Ordering::SeqCst);
    std::thread::spawn(move || {
        // запрет сна действует, пока жив поток, который его попросил
        unsafe { SetThreadExecutionState(CONTINUOUS | SYSTEM) };
        sync();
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
            sync();
            crate::victus::nap(false);
        }
        unsafe { SetThreadExecutionState(CONTINUOUS) };
    });
    Ok(())
}

pub fn stop() -> bool {
    let was = RUN.swap(0, Ordering::SeqCst) != 0;
    if was {
        sync();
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

    /// Меняет настоящий план питания и возвращает: cargo test quiet::tests::calm -- --ignored
    /// NYX_HOLD=секунды — подержать «Тихо», чтобы замерить частоту и температуру.
    #[test]
    #[ignore]
    fn calm_goes_and_comes_back() {
        let was = active().unwrap();
        assert!(was != CALM && was != SAVER);
        set_calm(true).unwrap();
        let ok = calm() && file().exists();
        // дрёма поверх «Тихо» и обратно
        RUN.store(1, Ordering::SeqCst);
        let nap = sync() && active() == Some(SAVER) && calm();
        RUN.store(0, Ordering::SeqCst);
        let again = sync() && active() == Some(CALM);
        if let Some(n) = std::env::var("NYX_HOLD").ok().and_then(|v| v.parse().ok()) {
            std::thread::sleep(Duration::from_secs(n));
        }
        set_calm(false).unwrap();
        assert_eq!(active(), Some(was));
        assert!(!file().exists());
        assert!(ok && nap && again, "{ok} {nap} {again}");
        // план сменил хозяин ПК — «Тихо» выключено, а его выбор остаётся
        set_calm(true).unwrap();
        unsafe { PowerSetActiveScheme(0, &BALANCED) };
        let off = !calm() && set_calm(false).is_ok() && active() == Some(BALANCED) && !file().exists();
        // то же, но выбран экономный: он не от дрёмы, трогать нельзя
        set_calm(true).unwrap();
        unsafe { PowerSetActiveScheme(0, &SAVER) };
        let saver = !calm() && set_calm(false).is_ok() && active() == Some(SAVER) && !file().exists();
        // Nyx убили посреди дрёмы поверх «Тихо»: новый запуск возвращает «Тихо»
        unsafe { PowerSetActiveScheme(0, &was) };
        set_calm(true).unwrap();
        RUN.store(1, Ordering::SeqCst);
        sync();
        RUN.store(0, Ordering::SeqCst);
        WANT_CALM.store(false, Ordering::SeqCst);
        init();
        let crash = calm();
        // Nyx удаляют: план возвращается и без него
        WANT_CALM.store(false, Ordering::SeqCst);
        let gone = restore(&crate::config::data_dir()) && active() == Some(was) && !file().exists();
        unsafe { PowerSetActiveScheme(0, &was) };
        assert!(off && saver && crash && gone, "{off} {saver} {crash} {gone}");
    }

    /// NYX_LOCKED=1 или 0 — что должно быть сейчас
    #[test]
    #[ignore]
    fn lock_state() {
        assert_eq!(unlocked(), std::env::var("NYX_LOCKED").unwrap() == "0");
    }

    #[test]
    fn saved_plan_reads_back() {
        for (nap, calm) in [(true, false), (false, true), (true, true)] {
            let s = Saved { base: BALANCED, nap, calm };
            assert_eq!(Saved::read(&s.line()), Some(s));
        }
        assert_eq!(Saved::read(&text(&BALANCED)), Some(Saved { base: BALANCED, nap: true, calm: false })); // от старого Nyx
        assert_eq!(Saved::read(&text(&CALM)), None); // свой план прежним быть не может
        assert_eq!(Saved::read(""), None);
    }

    #[test]
    fn reads_the_real_plan() {
        assert!(active().is_some());
    }
}

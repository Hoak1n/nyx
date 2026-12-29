//! Значок Nyx возле часов: открыть окно, выйти, уведомления. Напрямую через Windows — без лишних библиотек в фоне.
//! Окно (window.rs) — отдельный процесс: закрылось, и его память свободна.
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use crate::config::lk;
use crate::lang::tr;

const KEY_SELECT: u32 = NIN_SELECT | 1; // Enter/пробел на значке (NINF_KEY)
const MSG_ICON: u32 = WM_APP + 1;
const MSG_NOTIFY: u32 = WM_APP + 2;
const MSG_OPEN: u32 = WM_APP + 3;
pub const MSG_QUIT: u32 = WM_APP + 4;

static WND: AtomicIsize = AtomicIsize::new(0);
static TASKBAR: AtomicU32 = AtomicU32::new(0);
static TEXTS: Mutex<Vec<String>> = Mutex::new(vec![]);
static UI: Mutex<Option<Child>> = Mutex::new(None);

/// Имя общего объекта Windows. С NYX_PORT (проверка рядом с рабочим Nyx) имена свои.
pub fn shared(name: &str) -> HSTRING {
    let tail = std::env::var("NYX_PORT").unwrap_or_default();
    HSTRING::from(format!("{name}{tail}"))
}

/// Окно значка (0 — ещё или уже нет).
pub fn hwnd() -> isize {
    WND.load(Relaxed) as isize
}

fn post(msg: u32) {
    let h = WND.load(Relaxed);
    if h != 0 {
        unsafe { let _ = PostMessageW(Some(HWND(h as *mut _)), msg, WPARAM(0), LPARAM(0)); }
    }
}

/// Уведомление Windows (без значка в трее — ничего не делает).
pub fn notify(text: &str) {
    lk(&TEXTS).push(text.into());
    post(MSG_NOTIFY);
}

pub fn open_window() {
    post(MSG_OPEN);
}

/// Процесс, чей значок сейчас у часов.
pub fn tray_pid() -> Option<u32> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(FindWindowW(&shared("NyxTray"), PCWSTR::null()).ok()?, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

/// Попросить уже запущенный Nyx что-то сделать (из другого процесса). false — его значка нет.
pub fn ask_running(msg: u32) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(&shared("NyxTray"), PCWSTR::null()) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        PostMessageW(Some(h), msg, WPARAM(0), LPARAM(0)).is_ok()
    }
}

pub fn quit() {
    post(MSG_QUIT);
}

/// Процесс окна жив (открыто или ещё дремлет).
pub fn window_alive() -> bool {
    lk(&UI).as_mut().is_some_and(alive)
}

pub fn ask_open() -> bool {
    ask_running(MSG_OPEN)
}

fn spawn_ui() -> Option<Child> {
    let c = Command::new(std::env::current_exe().ok()?).arg("--ui").creation_flags(0x0800_0000).spawn();
    match c {
        Ok(c) => {
            unsafe { let _ = AllowSetForegroundWindow(c.id()); }
            Some(c)
        }
        Err(e) => {
            eprintln!("Nyx: окно не открылось ({e})");
            None
        }
    }
}

fn alive(c: &mut Child) -> bool {
    matches!(c.try_wait(), Ok(None))
}

fn open_ui() {
    let mut ui = lk(&UI);
    let Some(pid) = ui.as_mut().and_then(|c| alive(c).then(|| c.id())) else {
        *ui = spawn_ui();
        return;
    };
    // окно дремлет — будим; ещё запускается — покажется само
    unsafe {
        let _ = AllowSetForegroundWindow(pid);
        if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, &shared("Local\\NyxShowWindow")) {
            let _ = SetEvent(e);
            let _ = CloseHandle(e);
        }
    }
    // а если оно в этот миг закрывалось само — откроем новое
    std::thread::spawn(move || {
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(250));
            let mut ui = lk(&UI);
            match ui.as_mut() {
                Some(c) if c.id() == pid => if !alive(c) {
                    *ui = spawn_ui();
                    return;
                },
                _ => return,
            }
        }
    });
}

fn data(h: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, ..Default::default() }
}

fn put(dst: &mut [u16], text: &str) {
    let mut n = 0;
    for c in text.chars() {
        let mut b = [0; 2];
        let u = c.encode_utf16(&mut b);
        if n + u.len() >= dst.len() {
            break;
        }
        dst[n..n + u.len()].copy_from_slice(u);
        n += u.len();
    }
    dst[n] = 0;
}

static ADD_TRIES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const ADD_TIMER: usize = 1;

unsafe fn add_icon(h: HWND) {
    unsafe {
        let mut d = data(h);
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = MSG_ICON;
        let size = GetSystemMetrics(SM_CXSMICON);
        if let Ok(inst) = GetModuleHandleW(None)
            && let Ok(i) = LoadImageW(Some(inst.into()), PCWSTR(2 as _), IMAGE_ICON, size, size, LR_SHARED) {
            d.hIcon = HICON(i.0);
        }
        put(&mut d.szTip, "Nyx");
        // проводник занят (вход в Windows) — значок не встал: пробуем ещё, но не бесконечно
        if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() && !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
            if ADD_TRIES.fetch_add(1, Relaxed) < 20 {
                SetTimer(Some(h), ADD_TIMER, 3000, None);
            }
            return;
        }
        ADD_TRIES.store(0, Relaxed);
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
    }
}

unsafe fn menu(h: HWND) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, 1, &HSTRING::from(tr("Открыть Nyx", &[])));
        let _ = AppendMenuW(m, MF_STRING, 2, &HSTRING::from(tr("Выйти", &[])));
        let _ = SetMenuDefaultItem(m, 1, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(h); // иначе меню не закроется по клику мимо
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, h, None);
        let _ = PostMessageW(Some(h), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        match id.0 {
            1 => open_ui(),
            2 => { let _ = DestroyWindow(h); }
            _ => {}
        }
    }
}

extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            MSG_ICON => match lp.0 as u32 & 0xFFFF {
                NIN_SELECT | KEY_SELECT | NIN_BALLOONUSERCLICK => open_ui(),
                WM_CONTEXTMENU => menu(h),
                _ => {}
            },
            MSG_NOTIFY => {
                let texts = std::mem::take(&mut *lk(&TEXTS));
                for t in texts {
                    let mut d = data(h);
                    d.uFlags = NIF_INFO;
                    d.dwInfoFlags = NIIF_USER;
                    put(&mut d.szInfoTitle, "Nyx");
                    put(&mut d.szInfo, &t);
                    let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
                }
            }
            WM_TIMER if wp.0 == ADD_TIMER => {
                let _ = KillTimer(Some(h), ADD_TIMER);
                add_icon(h);
            }
            MSG_OPEN => open_ui(),
            MSG_QUIT => { let _ = DestroyWindow(h); }
            WM_ENDSESSION if wp.0 != 0 => crate::save_all(), // Windows выключается — потом времени не будет
            WM_DESTROY => {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data(h));
                WND.store(0, Relaxed);
                PostQuitMessage(0);
            }
            m if m != 0 && m == TASKBAR.load(Relaxed) => add_icon(h), // проводник перезапустился — вернуть значок
            _ => return DefWindowProcW(h, msg, wp, lp),
        }
        LRESULT(0)
    }
}

/// С Новым годом: ровно в 00:00 1 января (если Nyx запущен в эти дни).
fn new_year() {
    std::thread::spawn(|| loop {
        let t = unsafe { GetLocalTime() };
        if t.wMonth != 12 || t.wDay < 20 {
            return;
        }
        let day = t.wHour as u64 * 3600 + t.wMinute as u64 * 60 + t.wSecond as u64;
        let left = (32 - t.wDay as u64) * 86400 - day;
        if left > 1800 {
            std::thread::sleep(Duration::from_secs(1500)); // по частям: ПК мог спать
            continue;
        }
        std::thread::sleep(Duration::from_secs(left));
        let t = unsafe { GetLocalTime() };
        if t.wMonth == 1 && t.wDay == 1 && t.wHour == 0 && t.wMinute < 10 {
            notify(&tr("С Новым годом! 🎆 Пусть всё будет мур", &[]));
            return;
        }
    });
}

/// Крутит значок, пока не нажмут «Выйти».
pub fn run(show: bool) {
    unsafe {
        let class = shared("NyxTray");
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: PCWSTR(class.as_ptr()), ..Default::default() };
        RegisterClassW(&wc);
        TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        let h = match CreateWindowExW(WINDOW_EX_STYLE(0), &class, w!("Nyx"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(inst.into()), None) {
            Ok(h) => h,
            Err(e) => return eprintln!("Nyx: значок не создан ({e})"),
        };
        add_icon(h);
        WND.store(h.0 as isize, Relaxed);
        new_year();
        if show {
            open_ui();
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    if let Some(mut c) = lk(&UI).take() {
        let _ = c.kill();
    }
}

//! Окно Nyx (процесс `nyxd --ui`): страница /ui в WebView2 — движок Edge, он уже есть в Windows 10/11.
//!   * открывается невидимым и показывается, когда страница нарисована, — без белой вспышки;
//!   * рамка своя (кнопки и заголовок рисует страница), открытие и закрытие анимирует тоже она;
//!   * ✕ прячет окно, и ещё 3 минуты оно дремлет: повторное открытие мгновенное; потом процесс выходит;
//!   * трей будит его именованным событием.
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, WindowBuilder};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, WAIT_OBJECT_0};
use windows::Win32::Graphics::Dwm::{DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
                                      DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
use windows::core::{HSTRING, s, w};
use wry::{DragDropEvent, MemoryUsageLevel, NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder, WebViewBuilderExtWindows,
          WebViewExtWindows};

use crate::tray::{self, shared};

const SIZE: (f64, f64) = (900.0, 552.0);
const CLOSE_WAIT: Duration = Duration::from_millis(1500); // страница не ответила — прячем окно без анимации
const KEEP: Duration = Duration::from_secs(180);

enum Msg {
    Show,
    Loaded,
    Ipc(String),
    Drag(bool),
    Drop(Vec<String>),
    Picked(Option<String>),
}

pub fn dwm(h: HWND, what: DWMWINDOWATTRIBUTE, v: i32) -> bool {
    unsafe { DwmSetWindowAttribute(h, what, &v as *const _ as *const _, 4) }.is_ok()
}

/// Матовое стекло под страницей. false — эта Windows не умеет.
fn glass(h: HWND, on: bool) -> bool {
    // обычное стекло Windows 11 почти непрозрачное, а в неактивном окне — просто серая заливка,
    // поэтому сначала размытие со своим оттенком, а оно — запасное (3 — acrylic, 1 — без него)
    if blur(h, on) {
        return true;
    }
    dwm(h, DWMWA_SYSTEMBACKDROP_TYPE, if on { 3 } else { 1 }) || !on
}

/// Размытие того, что за окном, со своим оттенком. Функции нет в документации Windows, поэтому ищем её при запуске.
fn blur(h: HWND, on: bool) -> bool {
    #[repr(C)]
    struct Accent { state: u32, flags: u32, abgr: u32, animation: u32 }
    #[repr(C)]
    struct Data { what: u32, accent: *mut Accent, size: usize }
    type Set = unsafe extern "system" fn(HWND, *mut Data) -> i32;
    let Some(f) = (unsafe { GetModuleHandleW(w!("user32.dll")).ok().and_then(|m| GetProcAddress(m, s!("SetWindowCompositionAttribute"))) }) else { return false };
    let set: Set = unsafe { std::mem::transmute(f) };
    let mut a = Accent { state: if on { 4 } else { 0 }, flags: 0, abgr: 0x47280A14, animation: 0 }; // 4 — acrylic, 0 — выключено
    unsafe { set(h, &mut Data { what: 19, accent: &mut a, size: size_of::<Accent>() }) != 0 }
}

fn cfg() -> Value {
    std::fs::read(crate::config::config_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

pub fn run() {
    if let Err(e) = open() {
        eprintln!("Nyx: окно: {e}");
        let t = HSTRING::from(crate::lang::tr("Окно Nyx не открылось.\n{0}\n\nНужен Microsoft Edge WebView2 — он есть в Windows 10/11.", &[&e.to_string()]));
        unsafe { MessageBoxW(None, &t, w!("Nyx"), MB_ICONERROR) };
    }
}

fn open() -> Result<(), Box<dyn std::error::Error>> {
    let event = unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("Nyx.PC"));
        let ev = CreateEventW(None, false, false, &shared("Local\\NyxShowWindow"))?;
        let _mutex = CreateMutexW(None, false, &shared("Local\\NyxWindowMutex"))?; // держим до конца процесса
        if GetLastError() == ERROR_ALREADY_EXISTS {
            SetEvent(ev)?; // окно уже есть — пусть покажется
            return Ok(());
        }
        ev
    };
    let c = cfg();
    let port = std::env::var("NYX_PORT").ok().and_then(|p| p.parse().ok()).or(c["port"].as_u64()).unwrap_or(crate::config::DEFAULT_PORT as u64);
    let origin = format!("http://127.0.0.1:{port}/");
    // ключ окна — после «#»: эта часть адреса не уходит на сервер и не попадает в журналы
    let url = format!("{origin}ui#{}", c["local_token"].as_str().unwrap_or(""));

    let el = EventLoopBuilder::<Msg>::with_user_event().build();
    let mut wb = WindowBuilder::new().with_title("Nyx").with_inner_size(LogicalSize::new(SIZE.0, SIZE.1)).with_resizable(false)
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
    dwm(h, DWMWA_WINDOW_CORNER_PREFERENCE, 2); // скруглённые углы
    let mut glass_ok = c["glass"] != true || glass(h, true);
    glass(h, false); // само стекло — когда «веко» откроется: Windows рисует его сразу прямоугольником
    if let Some(m) = win.current_monitor().or(win.primary_monitor()) {
        let (ms, mp, ws) = (m.size(), m.position(), win.outer_size());
        win.set_outer_position(PhysicalPosition::new(mp.x + (ms.width as i32 - ws.width as i32) / 2, mp.y + (ms.height as i32 - ws.height as i32) / 2));
    }

    let mut ctx = WebContext::new(Some(crate::config::data_dir().join("window"))); // кэш: второй запуск быстрее
    let (p1, p2, p4) = (el.create_proxy(), el.create_proxy(), el.create_proxy());
    let web = WebViewBuilder::new_with_web_context(&mut ctx).with_url(&url).with_transparent(true)
        .with_devtools(cfg!(debug_assertions)).with_hotkeys_zoom(false).with_browser_accelerator_keys(cfg!(debug_assertions))
        .with_default_context_menus(cfg!(debug_assertions))
        .with_navigation_handler(move |u| u.starts_with(&origin)) // только своя страница
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |e, _| if matches!(e, PageLoadEvent::Finished) { let _ = p1.send_event(Msg::Loaded); })
        .with_ipc_handler(move |r| { let _ = p4.send_event(Msg::Ipc(r.into_body())); })
        .with_drag_drop_handler(move |e| {
            let _ = match e {
                DragDropEvent::Enter { paths, .. } => p2.send_event(Msg::Drag(!paths.is_empty())),
                DragDropEvent::Drop { paths, .. } => p2.send_event(Msg::Drop(paths.iter().map(|p| p.to_string_lossy().into_owned()).collect())),
                DragDropEvent::Leave => p2.send_event(Msg::Drag(false)),
                _ => Ok(()),
            };
            true
        })
        .build(&win)?;

    let ev = event.0 as isize;
    let (p3, p5) = (el.create_proxy(), el.create_proxy());
    std::thread::spawn(move || {
        while unsafe { WaitForSingleObject(HANDLE(ev as *mut _), INFINITE) } == WAIT_OBJECT_0 {
            if p3.send_event(Msg::Show).is_err() {
                return;
            }
        }
    });

    let (mut shown, mut loaded, mut doze_till, mut closing) = (false, false, None::<Instant>, None::<Instant>);
    el.run(move |e, _, flow| {
        let _keep = &ctx;
        let page_on = |on: bool| {
            let _ = web.set_visible(on); // спрятанную страницу Edge не рисует и отдаёт память
            let _ = web.set_memory_usage_level(if on { MemoryUsageLevel::Normal } else { MemoryUsageLevel::Low });
        };
        let mut show = false;
        let mut doze = false;
        match e {
            Event::UserEvent(Msg::Show) => show = loaded,
            Event::UserEvent(Msg::Loaded) => {
                show = !loaded;
                loaded = true;
            }
            Event::UserEvent(Msg::Drag(on)) => { let _ = web.evaluate_script(&format!("nyxDrag({on})")); }
            Event::UserEvent(Msg::Drop(paths)) => {
                let _ = web.evaluate_script(&format!("nyxDrop({}, {})", json!(paths.iter().take(50).collect::<Vec<_>>()), paths.len()));
            }
            Event::UserEvent(Msg::Picked(p)) => { let _ = web.evaluate_script(&format!("nyxInbox({})", json!(p))); }
            Event::UserEvent(Msg::Ipc(m)) => match m.as_str() {
                "pick-inbox" => {
                    let (p, owner) = (p5.clone(), h.0 as isize);
                    // язык могли сменить, пока окно открыто
                    crate::lang::init();
                    std::thread::spawn(move || {
                        let start = std::env::var("USERPROFILE").unwrap_or_default();
                        let _ = p.send_event(Msg::Picked(crate::setup::pick(owner, &start, &crate::lang::tr("Куда складывать файлы с телефона", &[]))));
                    });
                }
                "drag" => { let _ = win.drag_window(); }
                "min" => win.set_minimized(true),
                "close" if closing.is_none() => {
                    closing = Some(Instant::now() + CLOSE_WAIT);
                    win.set_undecorated_shadow(false);
                    glass(h, false);
                    let _ = web.evaluate_script("nyxClose()");
                }
                "opened" => if shown && closing.is_none() {
                    win.set_undecorated_shadow(true); // тень — когда окно развернулось: у клубка её быть не должно
                    dwm(h, DWMWA_TRANSITIONS_FORCEDISABLED, 0);
                    if cfg()["glass"] == true {
                        glass(h, true);
                    }
                }
                "closed" => if closing.is_some() { closing = Some(Instant::now()) },
                "glass:true" | "glass:false" => {
                    let ok = glass(h, m == "glass:true");
                    let _ = web.evaluate_script(&format!("nyxGlass({ok})"));
                }
                _ => {}
            },
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } if closing.is_none() => {
                closing = Some(Instant::now() + CLOSE_WAIT);
                win.set_undecorated_shadow(false);
                glass(h, false);
                let _ = web.evaluate_script("nyxClose()");
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } if shown => {
                if win.is_minimized() {
                    if cfg()["minimize_to_tray"] == true { doze = true } else { page_on(false) }
                } else {
                    page_on(true);
                }
            }
            Event::WindowEvent { event: WindowEvent::Focused(true), .. } if shown => { let _ = web.focus(); }
            _ => {}
        }
        if closing.is_some_and(|t| Instant::now() >= t) {
            closing = None;
            if !show && cfg()["close_quits"] == true && tray::ask_running(tray::MSG_QUIT) {
                win.set_visible(false);
                *flow = ControlFlow::Exit;
                return;
            }
            doze = true;
        }
        if show {
            let was = shown && !doze && closing.is_none(); // позвали, пока закрывалось, — открываем заново
            closing = None;
            (shown, doze_till) = (true, None);
            page_on(true);
            win.set_minimized(false);
            if !was {
                dwm(h, DWMWA_TRANSITIONS_FORCEDISABLED, 1); // вместо анимации Windows — своя
            }
            win.set_visible(true);
            win.set_focus();
            if !was {
                let _ = web.evaluate_script("nyxOpen()");
                if !glass_ok {
                    glass_ok = true;
                    let _ = web.evaluate_script("nyxGlass(false)");
                }
            }
        } else if doze {
            (shown, doze_till) = (false, Some(Instant::now() + KEEP));
            let _ = web.evaluate_script("document.documentElement.classList.remove('open')"); // в следующий раз — снова из клубка
            dwm(h, DWMWA_TRANSITIONS_FORCEDISABLED, 1);
            win.set_undecorated_shadow(false);
            glass(h, false);
            win.set_visible(false);
            page_on(false);
        }
        *flow = match closing.or(doze_till) {
            // позвали в этот самый миг — трей увидит, что процесс закончился, и откроет новое окно
            Some(t) if closing.is_none() && Instant::now() >= t => ControlFlow::Exit,
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        };
    });
}

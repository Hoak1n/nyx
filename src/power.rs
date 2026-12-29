//! Заблокировать, усыпить, выключить (сейчас/по таймеру/«когда закроется игра»), отменить.
//! Стандартные средства Windows: выключение — `shutdown /s /t N` (Windows сама предупредит), отмена — `shutdown /a`.
use crate::config::lk;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

const CREATE_NO_WINDOW: u32 = 0x0800_0000; // чтобы не мелькало окно консоли
const CHECK: Duration = Duration::from_secs(10);
const GRACE_S: u64 = 60;

#[link(name = "user32")]
unsafe extern "system" {
    fn LockWorkStation() -> i32;
}
#[link(name = "powrprof")]
unsafe extern "system" {
    fn SetSuspendState(hibernate: u8, force: u8, wake_off: u8) -> u8;
}

pub fn lock() -> Result<(), String> {
    if unsafe { LockWorkStation() } != 0 { Ok(()) } else { Err("Windows не дала заблокировать экран".into()) }
}

pub fn sleep() -> Result<(), String> {
    // обычный сон; если в системе вместо сна гибернация — Windows может уйти в неё
    if unsafe { SetSuspendState(0, 0, 0) } != 0 { Ok(()) } else { Err("Windows не дала перевести ПК в сон".into()) }
}

fn run_shutdown(args: &[&str]) -> bool {
    if cfg!(test) {
        return true; // тесты ПК не выключают
    }
    // полный путь: иначе Windows сначала поискала бы shutdown.exe рядом с Nyx.exe
    Command::new(crate::procs::system32("shutdown.exe")).args(args).creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// Выключить через delay_s. План всегда один: ожидание «когда закроется игра» снимается, иначе ПК выключился бы раньше.
pub fn schedule(delay_s: u64) -> Result<(), ()> {
    let _op = lk(&OP);
    watch_cancel();
    shutdown(delay_s)
}

// вызывать, уже держа OP
fn shutdown(delay_s: u64) -> Result<(), ()> {
    let d = delay_s.min(24 * 3600).to_string();
    cancel_shutdown(); // идущий таймер не даст поставить новый (ошибка 1190)
    if run_shutdown(&["/s", "/t", &d]) {
        *lk(&TIMER) = Some(unix() + delay_s.min(24 * 3600) as f64);
        Ok(())
    } else {
        Err(())
    }
}

static TIMER: Mutex<Option<f64>> = Mutex::new(None); // когда выключится по таймеру (unix, с)

/// Выключение запланировано: по таймеру или «когда закроется игра».
pub fn pending() -> bool {
    off_at().is_some() || !watch_status().is_null()
}

/// Когда ПК выключится (unix, с) — по таймеру или потому что условие сработало: телефон покажет «Отменить», даже если его перезапускали.
pub fn off_at() -> Option<f64> {
    let timer = *lk(&TIMER);
    timer.filter(|t| *t > unix()).or_else(fired_at)
}

/// true — отменили запланированное выключение, false — его и не было.
fn cancel_shutdown() -> bool {
    *lk(&TIMER) = None;
    run_shutdown(&["/a"])
}

/// Ответ телефону уходит раньше, чем ПК заблокируется/уснёт, иначе приложение увидит обрыв связи.
pub fn later(f: fn() -> Result<(), String>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        if let Err(e) = f() {
            eprintln!("Nyx: действие не выполнено: {e}");
        }
    });
}

// ---------------------------------------------------------------- «Выключить, когда…»
struct Watch {
    when: Option<String>,
    game: Option<String>,
    stop: Option<Arc<AtomicBool>>,
    at: Option<f64>, // условие сработало: выключение до этого момента (unix, с)
}

static WATCH: Mutex<Watch> = Mutex::new(Watch { when: None, game: None, stop: None, at: None });

fn unix() -> f64 {
    crate::crypto::now_ms() / 1000.0
}

pub fn watch_status() -> Value {
    let w = lk(&WATCH);
    match &w.when {
        Some(when) => json!({"when": when, "game": w.game}),
        None => Value::Null,
    }
}

/// Когда сработало и выключение уже идёт — до какого момента (unix, с).
fn fired_at() -> Option<f64> {
    let w = lk(&WATCH);
    w.at.filter(|a| *a > unix())
}

/// Срабатывание и отмена — по очереди: иначе отмена, пришедшая в этот миг, отменила бы ещё не поставленное выключение.
static OP: Mutex<()> = Mutex::new(());

/// Отменить всё: и ожидание, и уже идущий отсчёт. true — было что отменять.
pub fn cancel_all() -> bool {
    let _op = lk(&OP);
    let waiting = watch_cancel();
    cancel_shutdown() || waiting
}

/// Отменить только то, что запланировал Nyx: чужое выключение (обновление Windows, администратор) не трогаем.
pub fn cancel_ours() -> bool {
    let _op = lk(&OP); // заодно ждём план, который ставится прямо сейчас
    if !pending() {
        return false;
    }
    watch_cancel();
    cancel_shutdown();
    true
}

fn watch_cancel() -> bool {
    let mut w = lk(&WATCH);
    let stop = w.stop.take();
    *w = Watch { when: None, game: None, stop: None, at: None };
    match stop {
        Some(s) => {
            s.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    }
}

/// Новое ожидание вместо любого прежнего плана.
fn set_watch(when: &str, game: Option<String>, stop: Arc<AtomicBool>) {
    let _op = lk(&OP);
    // прежний таймер или последняя минута отсчёта выключили бы ПК посреди загрузки
    if lk(&TIMER).is_some_and(|t| t > unix()) {
        cancel_shutdown();
    }
    // отмена прежнего и установка нового — под одним замком (два запроса подряд не оставят «сироту»)
    let mut w = lk(&WATCH);
    if let Some(old) = w.stop.take() {
        old.store(true, Ordering::SeqCst);
    }
    *w = Watch { when: Some(when.into()), game, stop: Some(stop), at: None };
}

/// when: "game" | "steam". Err — нечего ждать.
pub fn arm(when: &str) -> Result<Value, String> {
    let (name, mut done): (Option<String>, Box<dyn FnMut() -> bool + Send>) = match when {
        "game" => {
            let g = crate::steam::game_name().ok_or("Сейчас не запущена ни одна игра Steam")?;
            (Some(g), Box::new(|| crate::steam::running_games().is_empty()))
        }
        "steam" => {
            let mut d = crate::steam::Downloads::now().ok_or("Steam сейчас ничего не качает")?;
            (None, Box::new(move || d.finished()))
        }
        _ => return Err("Неверный запрос".into()),
    };
    let stop = Arc::new(AtomicBool::new(false));
    set_watch(when, name.clone(), stop.clone());
    /// Если поток завершится не по плану (паника) — не оставляем на телефоне вечное «выключится, когда…».
    struct Reset(Arc<AtomicBool>);
    impl Drop for Reset {
        fn drop(&mut self) {
            let mut w = lk(&WATCH);
            if w.stop.as_ref().is_some_and(|s| Arc::ptr_eq(s, &self.0)) {
                *w = Watch { when: None, game: None, stop: None, at: None };
            }
        }
    }
    std::thread::Builder::new().name("nyx-shutdown-when".into()).spawn(move || {
        let _reset = Reset(stop.clone());
        let mut calm = 0;
        loop {
            // ждём шаг, но быстро замечаем отмену
            for _ in 0..(CHECK.as_millis() / 250) {
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            calm = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(&mut done)) {
                Ok(true) => calm + 1,
                _ => 0, // сбой проверки — как «ещё не всё»
            };
            // 3 замера подряд (~30 с): лаунчер закрылся, а игра ещё грузится — не выключаем
            if calm >= 3 {
                let _op = lk(&OP);
                {
                    let mut w = lk(&WATCH);
                    if !w.stop.as_ref().is_some_and(|s| Arc::ptr_eq(s, &stop)) {
                        return;
                    }
                    *w = Watch { when: None, game: None, stop: None, at: Some(unix() + GRACE_S as f64) };
                }
                if shutdown(GRACE_S).is_err() {
                    lk(&WATCH).at = None; // отсчёта нет — телефон не должен его показывать
                    eprintln!("Nyx: не удалось выключить");
                    crate::journal::add("ПК", "Windows не дала запланировать выключение", "power");
                }
                return;
            }
        }
    }).ok();
    Ok(json!({"when": when, "game": name}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// План выключения всегда один, и отмена снимает любой.
    #[test]
    fn one_plan_at_a_time() {
        let stop = Arc::new(AtomicBool::new(false));
        set_watch("steam", None, stop.clone());
        schedule(1800).unwrap();
        assert!(stop.load(Ordering::SeqCst) && watch_status().is_null());
        assert!(off_at().is_some_and(|t| (t - unix() - 1800.0).abs() < 5.0));

        let stop = Arc::new(AtomicBool::new(false));
        set_watch("steam", None, stop.clone());
        assert!(off_at().is_none() && watch_status()["when"] == "steam" && !stop.load(Ordering::SeqCst));

        assert!(cancel_all() && !pending() && stop.load(Ordering::SeqCst));
        assert!(!cancel_ours()); // своего плана нет
        schedule(600).unwrap();
        assert!(cancel_ours() && !pending());
    }
}

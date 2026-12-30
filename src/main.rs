//! Nyx — пульт для ПК с телефона. Часть на ПК (замена Python-версии).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod allow;
mod apps;
mod auth;
mod autostart;
mod clip;
mod config;
mod crypto;
mod door;
mod front;
mod files;
mod gpu_light;
mod history;
mod input;
mod journal;
mod lang;
mod launcher;
mod local;
mod media;
mod net;
mod plugins;
mod power;
mod procs;
mod quiet;
mod remote;
mod screen;
mod screen_ws;
mod sensors;
mod temps;
mod server;
mod setup;
mod steady;
mod steam;
mod tray;
mod unlock;
mod update;
mod video;
mod window;

use crate::config::lk;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use serde_json::{Value, json};

use server::{ApiErr, Ctx, Handler, Reply};

type R = Result<Reply, ApiErr>;

fn status(c: &Ctx, d: &Value, _: &Value) -> R {
    let mut r = sensors::snapshot(true);
    r["shutdown_when"] = power::watch_status();
    r["dark"] = json!(quiet::dark()); // экран погашен
    r["quiet"] = json!(quiet::on()); // поля нет — старый Nyx, тихого режима не умеет
    r["calm"] = json!(quiet::calm()); // «Тихо»; поля нет — старый Nyx
    r["game"] = history::game_now(); // null — не играет; поля нет совсем — старый Nyx
    r["locked"] = json!(!quiet::unlocked()); // заперт; поля нет — старый Nyx, открывать с телефона не умеет
    r["denied"] = json!(allow::denied(&c.cfg));
    r["remote"] = remote::info(c, d);
    r["shutdown_at"] = json!(power::off_at().map(|at| (at * 1000.0) as i64)); // null — не запланировано; поля нет совсем — старый Nyx
    Ok(r.into())
}

fn history_get(_: &Ctx, _: &Value, b: &Value) -> R {
    // только целое число (true/1.5 — как «по умолчанию»)
    let r = b.get("range").filter(|v| v.is_i64() || v.is_u64()).and_then(|v| v.as_i64()).unwrap_or(600);
    Ok(history::get(r).into())
}

fn power_lock(_: &Ctx, _: &Value, _: &Value) -> R {
    power::later(power::lock);
    Ok(json!({"ok": true, "message": "Блокирую"}).into())
}

fn power_sleep(_: &Ctx, _: &Value, _: &Value) -> R {
    power::later(power::sleep);
    Ok(json!({"ok": true, "message": "Усыпляю"}).into())
}

/// Тихий режим: {"on": true} — запереть и погасить экран, false — вернуть.
fn power_quiet(_: &Ctx, _: &Value, b: &Value) -> R {
    let on = b.get("on").and_then(|v| v.as_bool()).ok_or_else(|| ApiErr::new(400, "Неверный запрос"))?;
    if on {
        power::later(quiet::start);
    } else {
        quiet::stop();
    }
    Ok(json!({"ok": true, "message": if on { "Отдых" } else { "Возвращаю" }}).into())
}

/// «Тихо»: {"on": true} — процессор не разгоняется, false — как было.
fn power_calm(_: &Ctx, _: &Value, b: &Value) -> R {
    let on = b.get("on").and_then(|v| v.as_bool()).ok_or_else(|| ApiErr::new(400, "Неверный запрос"))?;
    quiet::set_calm(on).map_err(|e| ApiErr::new(500, e))?;
    Ok(json!({"ok": true, "message": if on { "Теперь тише" } else { "Скорость как раньше" }}).into())
}

/// Только экран: {"on": false} — погасить, true — зажечь; "hold": true — мышка и клавиатура его не включат. ПК работает дальше и не запирается.
fn power_screen(_: &Ctx, _: &Value, b: &Value) -> R {
    let on = b.get("on").and_then(|v| v.as_bool()).ok_or_else(|| ApiErr::new(400, "Неверный запрос"))?;
    if on { quiet::screen_on() } else { quiet::screen_off(b["hold"] == true) }
    Ok(json!({"ok": true, "message": if on { "Включаю экран" } else { "Гашу экран" }}).into())
}

/// Питание могли запретить, пока план ставился, — тогда он не должен остаться.
fn still_allowed(c: &Ctx) -> Result<(), ApiErr> {
    if allow::ok(&c.cfg, "power/shutdown") {
        return Ok(());
    }
    power::cancel_ours();
    Err(ApiErr::new(403, allow::DENIED))
}

fn power_shutdown(c: &Ctx, _: &Value, b: &Value) -> R {
    let bad = || ApiErr::new(400, "Неверное время");
    let delay: i64 = match b.get("delay_s") {
        None => 0,
        Some(Value::Number(n)) => n.as_f64().map(|f| f as i64).ok_or_else(bad)?,
        Some(Value::Bool(b)) => *b as i64, // как int(True) в Python
        Some(Value::String(s)) => s.trim().parse().map_err(|_| bad())?,
        _ => return Err(bad()),
    };
    let delay = delay.clamp(0, 24 * 3600) as u64;
    power::schedule(delay).map_err(|_| ApiErr::new(500, "Windows не дала запланировать выключение"))?;
    still_allowed(c)?;
    let msg = if delay == 0 {
        "Выключаю".to_string()
    } else {
        format!("Выключу через {} мин {} с", delay / 60, delay % 60).replace(" 0 с", "")
    };
    Ok(json!({"ok": true, "message": msg, "delay_s": delay}).into())
}

fn power_when(c: &Ctx, _: &Value, b: &Value) -> R {
    let r = power::arm(b.get("when").and_then(|w| w.as_str()).unwrap_or("")).map_err(|e| ApiErr::new(409, e))?;
    still_allowed(c)?;
    let msg = match r["game"].as_str() {
        Some(g) if r["when"] == "game" => format!("Выключу, когда закроется {g}"),
        _ => "Выключу, когда Steam всё докачает".to_string(),
    };
    let mut out = json!({"ok": true, "message": msg});
    out["when"] = r["when"].clone();
    out["game"] = r["game"].clone();
    Ok(out.into())
}

fn power_cancel(c: &Ctx, _: &Value, _: &Value) -> R {
    // питание телефону выключено — отменит только план самого Nyx
    let done = if allow::ok(&c.cfg, "power/shutdown") { power::cancel_all() } else { power::cancel_ours() };
    Ok(json!({"ok": done, "message": if done { "Выключение отменено" } else { "Выключение не было запланировано" }}).into())
}

fn disks(_: &Ctx, _: &Value, _: &Value) -> R {
    Ok(json!({"disks": files::disks()}).into())
}

// ---------------- музыка и громкость
fn media_get(_: &Ctx, _: &Value, _: &Value) -> R {
    media::get().map(Reply::Json).map_err(|e| ApiErr::new(503, e))
}

fn media_cmd(_: &Ctx, _: &Value, b: &Value) -> R {
    media::cmd(str_arg(b, "do", 10, false)?, b["v"].as_f64(), b["own"] == true).map(Reply::Json).map_err(|e| ApiErr::new(409, e))
}

fn media_art(_: &Ctx, _: &Value, b: &Value) -> R {
    // 404 телефон запомнит как «картинки нет», поэтому временный сбой — это 503
    media::art(str_arg(b, "key", 20, false)?).map_err(|e| ApiErr::new(503, e))?.map(Reply::Bytes).ok_or_else(|| ApiErr::new(404, "Обложки нет"))
}

// ---------------- программы
fn apps_list(_: &Ctx, _: &Value, _: &Value) -> R {
    Ok(apps::list().into())
}

fn apps_kill(_: &Ctx, _: &Value, b: &Value) -> R {
    let exe = b.get("exe").and_then(|e| e.as_str()).ok_or_else(|| ApiErr::new(400, "Неверный запрос"))?;
    let n = apps::kill(exe).map_err(|e| ApiErr::new(409, e))?;
    Ok(json!({"ok": true, "message": if n > 0 { "Закрыто" } else { "Не закрылось" }, "closed": n}).into())
}

/// id игры Steam: целое 1..2^32 (true/1.5 — неверный запрос).
fn game_id(b: &Value) -> Result<u64, ApiErr> {
    b.get("id").filter(|v| v.is_u64()).and_then(|v| v.as_u64()).filter(|v| *v > 0 && *v < (1 << 32))
        .ok_or_else(|| ApiErr::new(400, "Неверный запрос"))
}

fn app_id(b: &Value) -> Result<String, ApiErr> {
    b.get("id").and_then(|v| v.as_str()).filter(|v| { let n = v.chars().count(); n > 0 && n <= 32 })
        .map(String::from).ok_or_else(|| ApiErr::new(400, "Неверный запрос"))
}

fn games_list(_: &Ctx, _: &Value, _: &Value) -> R {
    Ok(json!({"games": steam::games()}).into())
}

/// Что Steam докачал с прошлого вопроса. Время — по часам ПК: у телефона они могут отличаться.
fn games_done(_: &Ctx, _: &Value, b: &Value) -> R {
    let now = (crypto::now_ms() / 1000.0) as i64;
    let done = b["since"].as_i64().map(steam::done_since).unwrap_or_default();
    let mut loading = steam::downloading();
    if !loading.is_empty() && !steam::is_running() {
        loading.clear();
    }
    Ok(json!({"now": now, "done": done, "busy": !loading.is_empty(), "loading": loading}).into())
}

fn games_launch(_: &Ctx, _: &Value, b: &Value) -> R {
    let id = game_id(b)?;
    let name = steam::launch(id).map_err(|e| ApiErr::new(if e == "Игра не найдена" { 404 } else { 500 }, e))?;
    Ok(json!({"ok": true, "message": format!("Запускаю {name}")}).into())
}

fn games_cover(_: &Ctx, _: &Value, b: &Value) -> R {
    let id = game_id(b)?;
    launcher::cover(id).map(Reply::Bytes).ok_or_else(|| ApiErr::new(404, "Обложки нет"))
}

fn launcher_list(_: &Ctx, _: &Value, _: &Value) -> R {
    Ok(json!({"apps": launcher::list()}).into())
}

fn launcher_icon(_: &Ctx, _: &Value, b: &Value) -> R {
    let id = app_id(b)?;
    launcher::icon(&id).map(Reply::Bytes).ok_or_else(|| ApiErr::new(404, "Нет значка"))
}

fn launcher_open(_: &Ctx, _: &Value, b: &Value) -> R {
    let id = app_id(b)?;
    match launcher::open(&id) {
        Ok(name) => Ok(json!({"ok": true, "message": format!("Открываю {name}")}).into()),
        Err(launcher::OpenErr::NotFound) => Err(ApiErr::new(404, "Программа не найдена")),
        Err(launcher::OpenErr::Failed) => Err(ApiErr::new(500, "Windows не открыла программу")),
    }
}

// ---------------- файлы
fn str_arg<'a>(b: &'a Value, key: &str, limit: usize, empty: bool) -> Result<&'a str, ApiErr> {
    let v = match b.get(key) {
        None => Some(""),
        Some(v) => v.as_str(),
    };
    v.filter(|v| (empty || !v.is_empty()) && v.chars().count() <= limit).ok_or_else(|| ApiErr::new(400, "Неверный запрос"))
}

fn offset(b: &Value) -> Result<u64, ApiErr> {
    match b.get("offset") {
        None => Ok(0),
        Some(v) => v.as_u64().filter(|o| *o <= files::MAX_FILE * 4).ok_or_else(|| ApiErr::new(400, "Неверный запрос")),
    }
}

fn dev_id(d: &Value) -> &str {
    d["id"].as_str().unwrap_or("")
}

fn drives_on(c: &Ctx) -> bool {
    c.cfg.get_bool("phone_drives", true)
}

fn files_roots(c: &Ctx, _: &Value, _: &Value) -> R {
    Ok(json!({"roots": files::list_roots(drives_on(c)), "chunk": files::CHUNK, "search": true, "inbox": files::inbox_label(), "auto_accept": c.cfg.get_bool("auto_accept", false)}).into())
}

fn files_search(c: &Ctx, d: &Value, b: &Value) -> R {
    let q = str_arg(b, "q", 100, true)?;
    if q.trim().is_empty() {
        files::search::stop(dev_id(d));
        return Ok(json!({"id": null}).into());
    }
    files::search::start(dev_id(d), q, drives_on(c)).map(Reply::Json)
}

fn files_found(c: &Ctx, d: &Value, b: &Value) -> R {
    let from = b["from"].as_u64().unwrap_or(0) as usize;
    Ok(files::search::found(dev_id(d), str_arg(b, "id", 40, false)?, from, drives_on(c)).into())
}

fn files_list(c: &Ctx, _: &Value, b: &Value) -> R {
    files::list_dir(str_arg(b, "root", 20, false)?, str_arg(b, "path", 1000, true)?, drives_on(c)).map(Reply::Json)
}

fn files_recent(_: &Ctx, _: &Value, _: &Value) -> R {
    Ok(json!({"items": files::recent(12)}).into())
}

fn files_get(c: &Ctx, _: &Value, b: &Value) -> R {
    files::read_chunk(str_arg(b, "root", 20, false)?, str_arg(b, "path", 1000, false)?, offset(b)?, drives_on(c)).map(Reply::Bytes)
}

fn files_thumb(c: &Ctx, _: &Value, b: &Value) -> R {
    files::thumb(str_arg(b, "root", 20, false)?, str_arg(b, "path", 1000, false)?, drives_on(c)).map(Reply::Bytes)
}

fn files_offer(c: &Ctx, d: &Value, b: &Value) -> R {
    let name = d["name"].as_str().unwrap_or("Телефон");
    let id = files::OFFERS.offer(dev_id(d), name, b.get("files"))?;
    if c.cfg.get_bool("auto_accept", false) {
        files::OFFERS.answer(&id, true);
        tray::notify(&lang::tr("Принимаю файлы с телефона", &[]));
        return Ok(json!({"id": id}).into());
    }
    tray::open_window(); // там «Принять / Отклонить»
    tray::notify(&lang::tr("Телефон хочет отправить файлы — подтверди в окне Nyx", &[]));
    Ok(json!({"id": id}).into())
}

fn files_offer_state(_: &Ctx, d: &Value, b: &Value) -> R {
    Ok(json!({"state": files::OFFERS.state(dev_id(d), b["id"].as_str().unwrap_or(""))}).into())
}

fn files_start(_: &Ctx, d: &Value, b: &Value) -> R {
    let name = str_arg(b, "name", 300, false)?;
    let folder = files::inbox().map_err(files::io_err)?;
    let (mime, offer) = (b["mime"].as_str().unwrap_or(""), b["offer"].as_str().unwrap_or(""));
    files::UPLOADS.start(&files::OFFERS, &folder, dev_id(d), name, b.get("size"), mime, offer).map(Reply::Json)
}

fn files_finish(_: &Ctx, d: &Value, b: &Value) -> R {
    files::UPLOADS.finish(dev_id(d), str_arg(b, "id", 40, false)?).map(Reply::Json)
}

fn files_cancel(_: &Ctx, d: &Value, b: &Value) -> R {
    files::UPLOADS.cancel(dev_id(d), str_arg(b, "id", 40, false)?)?;
    Ok(json!({"ok": true}).into())
}

fn files_open_inbox(_: &Ctx, _: &Value, _: &Value) -> R {
    let to = files::open_inbox()?;
    Ok(json!({"ok": true, "to": to}).into())
}

fn files_outbox(_: &Ctx, _: &Value, _: &Value) -> R {
    Ok(json!({"items": files::OUTBOX.list()}).into())
}

fn files_out_get(_: &Ctx, _: &Value, b: &Value) -> R {
    files::OUTBOX.read(str_arg(b, "id", 40, false)?, offset(b)?).map(Reply::Bytes)
}

fn files_out_thumb(_: &Ctx, _: &Value, b: &Value) -> R {
    files::OUTBOX.thumb(str_arg(b, "id", 40, false)?).map(Reply::Bytes)
}

// ---------------- буфер обмена
fn clip_get(_: &Ctx, _: &Value, _: &Value) -> R {
    Ok(json!({"text": clip::get_text().map_err(|e| ApiErr::new(409, e))?}).into())
}

fn clip_set(_: &Ctx, _: &Value, b: &Value) -> R {
    let text = b["text"].as_str().filter(|t| t.chars().count() <= clip::MAX_CHARS).ok_or_else(|| ApiErr::new(400, "Неверный запрос"))?;
    clip::set_text(text).map_err(|e| ApiErr::new(409, e))?;
    Ok(json!({"ok": true}).into())
}

// ---------------- экран
fn screen_shot(_: &Ctx, _: &Value, b: &Value) -> R {
    let w = match b.get("w") {
        None => 480,
        Some(v) => v.as_f64().ok_or_else(|| ApiErr::new(400, "Неверная ширина"))? as i64,
    };
    screen::snapshot(w.clamp(120, 1920) as u32).map(Reply::Bytes)
        .ok_or_else(|| ApiErr::new(503, "Экран сейчас не снять (экран блокировки или UAC)"))
}

fn input_cmd(_: &Ctx, _: &Value, b: &Value) -> R {
    input::handle(b).map_err(|e| ApiErr::new(400, e))?;
    Ok(json!({"ok": true}).into())
}

/// «Отключиться от ПК» на телефоне: убираем его из списка, иначе после нового подключения он был бы там дважды.
fn device_leave(ctx: &Ctx, dev: &Value, _: &Value) -> R {
    let id = dev["id"].as_str().unwrap_or("");
    let ok = ctx.auth.remove_device(&ctx.cfg, id);
    ctx.tickets.revoke(Some(id));
    Ok(json!({"ok": ok}).into())
}

fn handlers() -> HashMap<&'static str, Handler> {
    let mut h: HashMap<&'static str, Handler> = HashMap::new();
    h.insert("status", status);
    h.insert("history", history_get);
    h.insert("device/leave", device_leave);
    h.insert("power/lock", power_lock);
    h.insert("power/sleep", power_sleep);
    h.insert("power/quiet", power_quiet);
    h.insert("power/calm", power_calm);
    h.insert("power/screen", power_screen);
    h.insert("power/shutdown", power_shutdown);
    h.insert("power/when", power_when);
    h.insert("power/cancel", power_cancel);
    h.insert("apps/list", apps_list);
    h.insert("apps/kill", apps_kill);
    h.insert("games/list", games_list);
    h.insert("disks", disks);
    h.insert("media/get", media_get);
    h.insert("media/cmd", media_cmd);
    h.insert("media/art", media_art);
    h.insert("games/done", games_done);
    h.insert("games/launch", games_launch);
    h.insert("games/cover", games_cover);
    h.insert("launcher/list", launcher_list);
    h.insert("launcher/icon", launcher_icon);
    h.insert("launcher/open", launcher_open);
    h.insert("files/roots", files_roots);
    h.insert("files/list", files_list);
    h.insert("files/search", files_search);
    h.insert("files/found", files_found);
    h.insert("files/recent", files_recent);
    h.insert("files/get", files_get);
    h.insert("files/thumb", files_thumb);
    h.insert("files/offer", files_offer);
    h.insert("files/offer_state", files_offer_state);
    h.insert("files/start", files_start);
    h.insert("files/finish", files_finish);
    h.insert("files/cancel", files_cancel);
    h.insert("files/open_inbox", files_open_inbox);
    h.insert("files/outbox", files_outbox);
    h.insert("files/out_get", files_out_get);
    h.insert("files/out_thumb", files_out_thumb);
    h.insert("clip/get", clip_get);
    h.insert("clip/set", clip_set);
    h.insert("screen/shot", screen_shot);
    h.insert("screen/session", screen_ws::session);
    h.insert("screen/renew", screen_ws::renew);
    h.insert("input", input_cmd);
    h.insert("unlock/key", unlock::key);
    h.insert("unlock/check", unlock::check);
    h.insert("unlock/open", unlock::open);
    h.insert("remote/hello", remote::hello);
    h.insert("plugins/list", plugins::list);
    h.insert("plugins/status", plugins::status);
    h.insert("plugins/action", plugins::action);
    h.insert("plugins/thumb", plugins::thumb);
    h
}

fn load_keys(cfg: &config::Config) -> crypto::Keys {
    let mut v = lk(&cfg.v);
    if let Some(k) = v.get("box_sk").and_then(|s| s.as_str()).and_then(crypto::b64d).and_then(|b| crypto::Keys::from_secret(&b)) {
        return k;
    }
    let (k, raw) = crypto::Keys::generate();
    v.insert("box_sk".into(), json!(crypto::b64e(&raw)));
    config::save(v);
    k
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
}

/// Без консоли ошибки пишем в %APPDATA%\\Nyx\\nyx.log (не больше 1 МБ).
fn log_to_file() {
    use std::os::windows::io::IntoRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
    if unsafe { GetStdHandle(STD_ERROR_HANDLE) }.is_ok_and(|h| !h.is_invalid() && !h.0.is_null()) {
        return;
    }
    let path = config::data_dir().join("nyx.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = std::fs::rename(&path, path.with_extension("old.log"));
    }
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let h = HANDLE(f.into_raw_handle());
        unsafe {
            let _ = SetStdHandle(STD_OUTPUT_HANDLE, h);
            let _ = SetStdHandle(STD_ERROR_HANDLE, h);
        }
    }
}

/// При закрытии — не терять последние минуты графиков и историю.
pub fn save_all() {
    journal::save();
    history::save();
    config::flush();
}

pub fn message(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MessageBoxW};
    unsafe { MessageBoxW(None, &windows::core::HSTRING::from(text), windows::core::w!("Nyx"), MB_ICONINFORMATION) };
}

/// Второй Nyx не нужен: true — уже запущен другой.
fn already_running() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    unsafe { CreateMutexW(None, false, &tray::shared("Local\\NyxServerMutex")).is_ok() && GetLastError() == ERROR_ALREADY_EXISTS }
}

/// nyxd            — значок в трее и сервер (обычный режим)
/// nyxd --show     — то же и сразу открыть окно
/// nyxd --console  — только сервер, без значка (для проверок)
/// nyxd --ui       — только окно (его запускает значок)
/// nyxd --setup / --uninstall или файл Nyx-Setup.exe — установщик
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--update-watch") {
        log_to_file();
        return update::watch(&args);
    }
    if args.first().is_some_and(|a| a == "--unlock-module") {
        std::process::exit(unlock::admin(&args)); // с правами администратора: только поставить или убрать модуль
    }
    lang::init();
    if let Some(remove) = setup::wanted(&args) {
        return setup::run(remove);
    }
    let has = |a: &str| args.iter().any(|x| x == a);
    log_to_file();
    if has("--ui") {
        return window::run();
    }
    // настоящие пиксели: иначе при масштабе 125–150% курсор и картинка не совпадут
    unsafe { SetProcessDpiAwarenessContext(-4) };
    let console = has("--console");
    if already_running() {
        if console || !tray::ask_open() {
            message(&lang::tr("Nyx уже запущен — значок возле часов.", &[]));
        }
        return;
    }
    // телефон один-два, работы мало: лишние потоки только занимают память
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).max_blocking_threads(64)
        .thread_keep_alive(std::time::Duration::from_secs(5)).enable_all().build().expect("tokio");
    let (listener, app, ctx) = match rt.block_on(prepare()) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("Nyx: {e}");
            if !console {
                message(&e);
            }
            std::process::exit(1);
        }
    };
    let away = ctx.clone();
    let serve = async move {
        remote::start(away);
        door::serve(listener, app).await;
    };
    if console {
        rt.block_on(async {
            tokio::select! { _ = serve => {}, _ = tokio::signal::ctrl_c() => {} }
        });
    } else {
        rt.spawn(serve);
        update::start(ctx);
        tray::run(has("--show"));
    }
    quiet::exit();
    save_all();
    std::process::exit(0); // не ждём открытые соединения телефона
}

async fn prepare() -> Result<(tokio::net::TcpListener, axum::Router, Arc<Ctx>), String> {
    let cfg = config::Config::load();
    lang::set(&cfg.get_str("lang")); // папка настроек могла только что переехать со старого места
    let keys = load_keys(&cfg);
    files::set_inbox(&cfg.get_str("inbox"));
    let auth = auth::Auth::new(&cfg);
    // NYX_PORT — чтобы во время переезда запускать рядом со старым Nyx (тот занимает 8765)
    let port: u16 = std::env::var("NYX_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or_else(|| cfg.port());
    // NYX_LOCAL=1 — слушать только этот ПК (для тестов: без вопроса брандмауэра и без доступа из сети)
    let ip = if std::env::var_os("NYX_LOCAL").is_some() { [127, 0, 0, 1] } else { [0, 0, 0, 0] };
    // после перезапуска (обновление) порт прежнего Nyx освобождается не сразу
    let mut tries = 0;
    let listener = loop {
        match door::bind(SocketAddr::from((ip, port))) {
            Err(_) if tries < 60 => tries += 1,
            r => break r,
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    };
    let listener = listener.map_err(|e| lang::tr("Порт {0} занят другой программой, поэтому Nyx не запустился.\n{1}", &[&port.to_string(), &e.to_string()]))?;
    let ctx = Arc::new(Ctx {
        cfg,
        port,
        auth,
        keys,
        replay: crypto::ReplayGuard::new(0),
        pair_replay: crypto::ReplayGuard::new(50),
        handlers: handlers(),
        tickets: Default::default(),
    });
    quiet::init();
    history::start();
    *lk(&journal::ROOT_LABEL) = Some(files::root_label);
    println!("Nyx {} слушает порт {port}", server::VERSION);
    Ok((listener, server::router(ctx.clone()), ctx))
}

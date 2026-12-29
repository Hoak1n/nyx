//! Окно Nyx на этом ПК: страница /ui и её команды /api/local/* (не для телефона).
//! Только с самого ПК и только с ключом окна: управлять телефонами можно, лишь сидя за ПК.
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::{Value, json};

use crate::config::{self, lk};
use crate::files::{OFFERS, OUTBOX};
use crate::server::{ApiErr, Ctx};
use crate::{autostart, journal, net};

pub const PAGE: &str = include_str!("../ui/index.html");
const CACHE: &str = "max-age=86400"; // шрифты и котики не меняются
// страница грузит только своё; даже если в неё попадёт чужой текст, наружу он ничего не отправит
const CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; font-src 'self'; \
                   img-src 'self' blob: data:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

macro_rules! assets {
    ($dir:literal, $($name:literal),+ $(,)?) => { &[$(($name, include_bytes!(concat!("../ui/", $dir, "/", $name)) as &[u8])),+] };
}
pub static FONTS: &[(&str, &[u8])] = assets!("fonts", "Nunito_400Regular.ttf", "Nunito_600SemiBold.ttf", "Nunito_700Bold.ttf",
    "Nunito_800ExtraBold.ttf", "Nunito_900Black.ttf");
static CATS: &[(&str, &[u8])] = assets!("cats", "angry.jpg", "blep.jpg", "bye.jpg", "fbi.jpg", "fixer.jpg", "glasses.jpg", "judge.jpg",
    "lick.jpg", "nerd.jpg", "shock.jpg", "sleep.jpg", "tree.jpg", "typing.jpg");

pub fn routes() -> Router<Arc<Ctx>> {
    Router::new()
        .route("/ui", get(page))
        .route("/ui/{dir}/{name}", get(asset))
        .route("/api/local/{*path}", get(api).post(api))
}

fn no(code: StatusCode, detail: &str) -> Response {
    (code, axum::Json(json!({"detail": detail}))).into_response()
}

async fn page(ConnectInfo(peer): ConnectInfo<SocketAddr>) -> Response {
    if !peer.ip().to_canonical().is_loopback() {
        return no(StatusCode::FORBIDDEN, "forbidden");
    }
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-store"),
      (header::CONTENT_SECURITY_POLICY, CSP), (header::X_CONTENT_TYPE_OPTIONS, "nosniff")], crate::lang::page(PAGE)).into_response()
}

async fn asset(ConnectInfo(peer): ConnectInfo<SocketAddr>, Path((dir, name)): Path<(String, String)>) -> Response {
    if !peer.ip().to_canonical().is_loopback() {
        return no(StatusCode::FORBIDDEN, "forbidden");
    }
    let (list, mime) = match dir.as_str() {
        "fonts" => (FONTS, "font/ttf"),
        "cats" => (CATS, "image/jpeg"),
        _ => return no(StatusCode::NOT_FOUND, "not found"),
    };
    match list.iter().find(|a| a.0 == name) {
        Some(a) => ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, CACHE)], a.1).into_response(),
        None => no(StatusCode::NOT_FOUND, "not found"),
    }
}

enum Out {
    Json(Value),
    Png(Vec<u8>),
}

/// Только сам ПК. Стоит раньше тела запроса: чужому в сети незачем даже начинать его слать.
struct ThisPc;

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for ThisPc {
    type Rejection = Response;
    async fn from_request_parts(p: &mut axum::http::request::Parts, _: &S) -> Result<Self, Response> {
        match p.extensions.get::<ConnectInfo<SocketAddr>>() {
            Some(c) if c.0.ip().to_canonical().is_loopback() => Ok(ThisPc),
            _ => Err(no(StatusCode::FORBIDDEN, "forbidden")),
        }
    }
}

async fn api(_: ThisPc, State(ctx): State<Arc<Ctx>>, method: Method, Path(path): Path<String>,
             Query(q): Query<std::collections::HashMap<String, String>>, h: HeaderMap, body: Bytes) -> Response {
    let given = h.get("x-nyx-local").map(|v| v.as_bytes().to_vec()).unwrap_or_default();
    let r = tokio::task::spawn_blocking(move || {
        let token = ctx.cfg.get_str("local_token");
        if token.is_empty() || !crate::auth::ct_eq(&given, token.as_bytes()) {
            return Err(ApiErr::new(403, "Только для окна Nyx на этом ПК"));
        }
        if method == Method::POST {
            let b: Value = serde_json::from_slice(&body).ok().filter(Value::is_object).ok_or_else(bad)?;
            post(&ctx, &path, &b).map(Out::Json)
        } else {
            let arg = |k: &str| q.get(k).map(String::as_str).unwrap_or("");
            match path.as_str() {
                "state" => Ok(Out::Json(state(&ctx, arg("have")))),
                "outbox" => Ok(Out::Json(json!({"items": OUTBOX.list()}))),
                "outbox/thumb" => OUTBOX.thumb(arg("id")).map(Out::Png),
                "journal" => Ok(Out::Json(json!({"items": journal::get(300)}))),
                _ => Err(ApiErr::new(404, "Нет такой команды")),
            }
        }
    }).await;
    match r {
        Ok(Ok(Out::Json(v))) => axum::Json(v).into_response(),
        Ok(Ok(Out::Png(b))) => ([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, CACHE)], b).into_response(),
        Ok(Err(ApiErr(code, d))) => no(StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), &d),
        Err(_) => no(StatusCode::INTERNAL_SERVER_ERROR, "Ошибка сервера"),
    }
}

fn bad() -> ApiErr {
    ApiErr::new(400, "Неверный запрос")
}

fn id(b: &Value) -> Result<&str, ApiErr> {
    b["id"].as_str().filter(|s| s.len() <= 40).ok_or_else(bad)
}

fn post(ctx: &Ctx, path: &str, b: &Value) -> Result<Value, ApiErr> {
    let (cfg, auth) = (&ctx.cfg, &ctx.auth);
    Ok(match path {
        "device/remove" => {
            let ok = auth.remove_device(cfg, id(b)?);
            ctx.tickets.revoke(Some(id(b)?));
            on_disk()?;
            json!({"ok": ok})
        }
        "devices/remove_all" => {
            auth.remove_all(cfg);
            ctx.tickets.revoke(None);
            on_disk()?;
            json!({"ok": true})
        }
        "password" => {
            let pw = match &b["password"] {
                Value::Null => None,
                Value::String(s) if s.chars().count() <= 200 => Some(s.as_str()),
                _ => return Err(bad()),
            };
            if pw.is_some_and(|p| p.chars().count() < 8) {
                return Err(ApiErr::new(400, "Пароль короче 8 символов слишком легко подобрать"));
            }
            auth.set_password(cfg, pw);
            on_disk()?;
            json!({"ok": true})
        }
        "outbox/stage" => {
            let paths: Vec<String> = b["paths"].as_array().filter(|a| a.len() <= 50).ok_or_else(bad)?
                .iter().filter_map(|p| p.as_str().map(String::from)).collect();
            OUTBOX.stage(&paths)
        }
        "outbox/commit" => {
            let added = OUTBOX.commit(id(b)?);
            for n in added.iter().take(10) {
                journal::add("ПК", &format!("Отправлено на телефон: {n}"), "files");
            }
            json!({"added": added})
        }
        "outbox/remove" => json!({"ok": OUTBOX.remove(id(b)?)}),
        "offers/answer" => {
            let (id, accept) = (id(b)?, b["accept"].as_bool().ok_or_else(bad)?);
            let dev = OFFERS.pending().iter().find(|o| o["id"] == id).and_then(|o| o["device"].as_str().map(String::from));
            let ok = OFFERS.answer(id, accept);
            if ok && !accept {
                journal::add(dev.as_deref().unwrap_or("Телефон"), "Отклонена отправка файлов на ПК", "files");
            }
            json!({"ok": ok})
        }
        "journal/clear" => {
            journal::clear();
            json!({"ok": true})
        }
        "inbox/open" => {
            crate::files::open_inbox()?;
            json!({"ok": true})
        }
        "settings" => settings(ctx, b)?,
        "fans" => {
            let on = b["on"].as_bool().ok_or_else(bad)?;
            crate::victus::enable(on).map_err(|e| ApiErr::new(409, e))?;
            if on {
                // чтобы телефон сразу показывал, какой включён
                let was = cfg.get_str("fans");
                crate::victus::set(cfg, if was.is_empty() { "normal" } else { &was }).map_err(|e| ApiErr::new(409, e))?;
            }
            json!({"ok": true})
        }
        p if p.starts_with("update/") => crate::update::command(ctx, &p[7..])?,
        _ => return Err(ApiErr::new(404, "Нет такой команды")),
    })
}

/// Настройка уже действует, но после перезапуска вернулась бы старая, — об этом надо сказать.
fn on_disk() -> Result<(), ApiErr> {
    if config::flush() { Ok(()) } else { Err(ApiErr::new(500, "Применилось, но не сохранилось на диск: после перезапуска вернётся как было. Попробуй ещё раз")) }
}

fn settings(ctx: &Ctx, b: &Value) -> Result<Value, ApiErr> {
    // сначала проверяем всё, потом меняем: половина настроек не применится
    let flag = |k: &str| match &b[k] {
        Value::Null => Ok(None),
        Value::Bool(v) => Ok(Some(*v)),
        _ => Err(bad()),
    };
    let name = match &b["pc_name"] {
        Value::Null => None,
        Value::String(s) if s.chars().count() <= 40 => Some(s.trim()),
        _ => return Err(bad()),
    };
    if name == Some("") {
        return Err(ApiErr::new(400, "Имя ПК не может быть пустым"));
    }
    let lang = match &b["lang"] {
        Value::Null => None,
        Value::String(s) if ["auto", "ru", "en"].contains(&s.as_str()) => Some(s.as_str()),
        _ => return Err(bad()),
    };
    let mut set = vec![];
    if let Some(l) = lang {
        set.push(("lang", json!(l)));
    }
    for k in ["notify_new_device", "minimize_to_tray", "close_quits", "phone_drives", "glass", "live_bg", "auto_update", "auto_accept", "remote"].into_iter().chain(crate::allow::KEYS) {
        if let Some(v) = flag(k)? {
            set.push((k, json!(v)));
        }
    }
    let auto = flag("autostart")?;
    let inbox = match &b["inbox"] {
        Value::Null => None,
        Value::String(s) if s.is_empty() => Some(String::new()),
        Value::String(s) => Some(crate::files::check_inbox(s)?),
        _ => return Err(bad()),
    };
    if let Some(p) = &inbox {
        set.push(("inbox", json!(p)));
    }
    if let Some(n) = name {
        set.push(("pc_name", json!(n)));
    }
    if !set.is_empty() {
        let mut v = lk(&ctx.cfg.v);
        for (k, x) in set {
            v.insert(k.into(), x);
        }
        config::save(v);
    }
    if let Some(on) = b["remote"].as_bool() {
        crate::remote::set(on);
    }
    if b["allow_screen"] == false {
        ctx.tickets.revoke(None);
    }
    if b["allow_power"] == false {
        // телефону питание больше нельзя — и то, что он уже запланировал или планирует прямо сейчас, тоже
        crate::power::cancel_ours();
        crate::quiet::stop();
        let _ = crate::quiet::set_calm(false);
    }
    if let Some(l) = lang {
        crate::lang::set(l);
    }
    if let Some(p) = inbox {
        crate::files::set_inbox(&p);
    }
    if let Some(on) = auto {
        autostart::set_enabled(on).map_err(|e| ApiErr::new(500, format!("Не получилось: {e}")))?;
        *lk(&AUTO) = None;
    }
    on_disk()?;
    Ok(json!({"ok": true}))
}

static QR: Mutex<(String, String)> = Mutex::new((String::new(), String::new())); // код и готовая картинка
static AUTO: Mutex<Option<(bool, Instant)>> = Mutex::new(None);

fn state(ctx: &Ctx, have: &str) -> Value {
    let cfg = &ctx.cfg;
    let (code, left) = ctx.auth.pair_code(false);
    let qr = (have != code).then(|| {
        let mut q = lk(&QR);
        if q.0 != code {
            *q = (code.clone(), qr_svg(&net::qr_payload(ctx.port, &code, &cfg.get_str("pc_id"), &crate::crypto::b64e(&ctx.keys.pk))));
        }
        q.1.clone()
    });
    // реестр — раз в 10 с, а не каждую секунду, пока окно открыто
    let auto = lk(&AUTO).filter(|a| a.1.elapsed() < Duration::from_secs(10)).unwrap_or_else(|| (autostart::is_enabled(), Instant::now()));
    *lk(&AUTO) = Some(auto);
    json!({
        "pc_name": cfg.get_str("pc_name"),
        "addresses": net::lan_addresses(2),
        "code": code, "left": left, "locked": ctx.auth.pair_locked_for(None), "qr_svg": qr,
        "devices": ctx.auth.devices(cfg),
        "has_password": ctx.auth.has_password(cfg),
        "fingerprint": crate::crypto::fingerprint(&ctx.keys.pk),
        "autostart": auto.0,
        "fans": crate::victus::info(),
        "notify_new_device": cfg.get_bool("notify_new_device", true),
        "minimize_to_tray": cfg.get_bool("minimize_to_tray", false),
        "close_quits": cfg.get_bool("close_quits", false),
        "phone_drives": cfg.get_bool("phone_drives", true),
        "glass": cfg.get_bool("glass", false),
        "live_bg": cfg.get_bool("live_bg", true),
        "lang": crate::lang::pref(),
        "auto_accept": cfg.get_bool("auto_accept", false),
        "remote": crate::remote::state(ctx),
        "denied": crate::allow::denied(cfg),
        "inbox": crate::files::inbox_label(),
        "inbox_own": !cfg.get_str("inbox").is_empty(),
        "offers": OFFERS.pending(),
        "update": crate::update::view(ctx),
    })
}

fn qr_svg(text: &str) -> String {
    let Ok(qr) = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M) else { return String::new() };
    let w = qr.width();
    let mut d = String::new();
    for (y, row) in qr.to_colors().chunks(w).enumerate() {
        let mut x = 0;
        while x < w {
            let n = row[x..].iter().take_while(|c| **c == qrcode::Color::Dark).count();
            if n > 0 {
                d += &format!("M{x} {y}h{n}v1h-{n}z");
            }
            x += n.max(1);
        }
    }
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {w}\" shape-rendering=\"crispEdges\"><path fill=\"#1B0F33\" d=\"{d}\"/></svg>")
}

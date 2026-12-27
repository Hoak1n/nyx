//! HTTP-сервер для телефона (как app.py):
//!   GET  /api/ping — открыто: «сервер тут», имя/номер ПК, открытый ключ, есть ли пароль, время ПК
//!   POST /api/x    — всё остальное, зашифровано (crypto.rs)
//!   WS   /api/screen/ws — экран и мышь (screen_ws.rs)
//!   POST /api/xb   — кусок файла с телефона: то же шифрование, но без base64
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};

use crate::auth::{Auth, PairErr};
use crate::config::Config;
use crate::crypto::{self, Keys, ReplayGuard};
use crate::net;

pub const VERSION: &str = match option_env!("NYX_TEST_VERSION") { Some(v) if cfg!(feature = "update_test") => v, _ => env!("CARGO_PKG_VERSION") };
pub static MARK: &[u8] = concat!("nyx-version=", env!("CARGO_PKG_VERSION"), ";").as_bytes(); // по ней tools/release.py узнаёт версию exe
const MAX_BODY: usize = 64 * 1024; // самый большой честный запрос — пара сотен байт
const MAX_BIN: usize = crate::files::CHUNK + 4096; // /api/xb: кусок файла + заголовок и шифр

/// Ошибка для телефона: код + понятный текст (приходит внутри шифрованного ответа).
pub struct ApiErr(pub u16, pub String);

impl ApiErr {
    pub fn new(code: u16, msg: impl Into<String>) -> Self {
        ApiErr(code, msg.into())
    }
}

pub enum Reply {
    Json(Value),
    Bytes(Vec<u8>),
}

impl From<Value> for Reply {
    fn from(v: Value) -> Self {
        Reply::Json(v)
    }
}

pub type Handler = fn(&Ctx, &Value, &Value) -> Result<Reply, ApiErr>;

pub struct Ctx {
    pub cfg: Config,
    pub port: u16, // на котором сервер слушает на самом деле
    pub auth: Auth,
    pub keys: Keys,
    pub replay: ReplayGuard,      // запросы подключённых телефонов
    pub pair_replay: ReplayGuard, // pair/login: ключ может прислать кто угодно — с пределом на адрес
    pub handlers: HashMap<&'static str, Handler>,
    pub tickets: crate::screen_ws::Tickets,
}

pub fn router(ctx: Arc<Ctx>) -> Router {
    shared().merge(crate::local::routes())
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn(guard))
        .with_state(ctx)
}

/// То, что доступно телефону: и дома, и через интернет (remote.rs). Команд окна здесь нет.
pub fn shared() -> Router<Arc<Ctx>> {
    Router::new()
        .route("/api/ping", get(ping))
        .route("/api/x", post(secure_call))
        .route("/api/xb", post(secure_bin))
        .route("/api/screen/ws", get(crate::screen_ws::upgrade))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

/// Первый фильтр для всех запросов: только свои сети и правильный Host.
async fn guard(ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request<Body>, next: Next) -> Response {
    let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    if !net::is_allowed_peer(&peer.ip()) || !net::is_allowed_host(host) {
        return (StatusCode::FORBIDDEN, axum::Json(json!({"detail": "forbidden"}))).into_response();
    }
    next.run(req).await
}

async fn ping(State(ctx): State<Arc<Ctx>>) -> Response {
    // замок настроек может быть занят — не держим поток сервера
    tokio::task::spawn_blocking(move || ping_body(&ctx).into_response()).await
        .unwrap_or_else(|_| deny(StatusCode::INTERNAL_SERVER_ERROR, "Ошибка сервера"))
}

fn ping_body(ctx: &Ctx) -> axum::Json<Value> {
    axum::Json(json!({
        "app": "pult", "version": VERSION, "pc_name": ctx.cfg.get_str("pc_name"), "pc_id": ctx.cfg.get_str("pc_id"),
        "pk": crypto::b64e(&ctx.keys.pk), "has_password": ctx.auth.has_password(&ctx.cfg),
        "time": crypto::now_ms() as u64,
    }))
}

fn deny(code: StatusCode, detail: &str) -> Response {
    (code, axum::Json(json!({"detail": detail}))).into_response()
}

fn sealed(bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response()
}

async fn secure_call(State(ctx): State<Arc<Ctx>>, ConnectInfo(peer): ConnectInfo<SocketAddr>, _h: HeaderMap,
                     body: Bytes) -> Response {
    let host = peer.ip().to_string().trim_start_matches("::ffff:").to_string();
    // всё дальше — синхронная работа (диск, датчики, PBKDF2): в отдельном потоке, сервер не стоит
    let away = crate::remote::is_away(&peer);
    tokio::task::spawn_blocking(move || handle(&ctx, &host, away, &body)).await
        .unwrap_or_else(|_| deny(StatusCode::INTERNAL_SERVER_ERROR, "Ошибка сервера"))
}

fn handle(ctx: &Ctx, host: &str, away: bool, body: &[u8]) -> Response {
    // конверт: {"d": id телефона | "k": ключ телефона (pair/login), "n": nonce, "c": шифротекст}
    let env: Value = match serde_json::from_slice(body) {
        Ok(v @ Value::Object(_)) => v,
        _ => return deny(StatusCode::UNPROCESSABLE_ENTITY, "Неверный запрос"),
    };
    let s = |k: &str, max: usize| -> Result<Option<String>, ()> {
        match env.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(v)) if v.len() <= max => Ok(Some(v.clone())),
            _ => Err(()),
        }
    };
    let (Ok(d), Ok(k), Ok(Some(n)), Ok(Some(c))) = (s("d", 40), s("k", 60), s("n", 40), s("c", 60_000)) else {
        return deny(StatusCode::UNPROCESSABLE_ENTITY, "Неверный запрос");
    };
    let mut dev: Option<Value> = None;
    let phone_pk: Vec<u8>;
    if let Some(d) = d.filter(|d| !d.is_empty()) {
        match ctx.auth.device(&ctx.cfg, &d) {
            Some(rec) => {
                phone_pk = rec.get("pk").and_then(|p| p.as_str()).and_then(crypto::b64d).unwrap_or_default();
                dev = Some(rec);
            }
            None => {
                crate::journal::note_unknown(host);
                return deny(StatusCode::UNAUTHORIZED, "Этот телефон отключён от ПК. Подключись заново.");
            }
        }
    } else if away {
        // новый телефон — только дома: код и пароль через интернет не принимаем
        return deny(StatusCode::FORBIDDEN, "forbidden");
    } else if let Some(k) = k.filter(|k| !k.is_empty()) {
        match crypto::b64d(&k) {
            Some(pk) if pk.len() == 32 => phone_pk = pk,
            _ => return deny(StatusCode::UNAUTHORIZED, "Ключи не совпадают. Подключись к ПК заново."),
        }
    } else {
        return deny(StatusCode::BAD_REQUEST, "Неверный запрос");
    }
    let Some(bx) = ctx.keys.boxed(&phone_pk) else {
        return deny(StatusCode::UNAUTHORIZED, "Ключи не совпадают. Подключись к ПК заново.");
    };
    let guard = if dev.is_some() { &ctx.replay } else { &ctx.pair_replay };
    let msg = match crypto::open_request(&bx, &n, &c, guard, host) {
        Ok(m) => m,
        Err(_) => {
            // повтор от своего телефона после обрыва сети — не «чужой»
            if dev.is_none() {
                crate::journal::note_unknown(host);
            }
            return deny(StatusCode::UNAUTHORIZED, "Ключи не совпадают. Подключись к ПК заново.");
        }
    };
    if let Some(d) = &dev {
        ctx.auth.seen(&ctx.cfg, d);
    }
    let path = msg["p"].as_str().unwrap_or("").to_string();
    let body = match msg.get("b") {
        Some(b @ Value::Object(_)) => b.clone(),
        _ => json!({}),
    };
    let result: Result<Reply, ApiErr> = if path == "pair" || path == "login" {
        if dev.is_some() { Err(ApiErr::new(400, "Неверный запрос")) } else { do_pair(ctx, &path, &body, host, &phone_pk) }
    } else {
        match (dev.as_ref(), ctx.handlers.get(path.as_str())) {
            (Some(_), Some(_)) if !crate::allow::ok(&ctx.cfg, &path) => Err(ApiErr::new(403, crate::allow::DENIED)),
            (Some(d), Some(f)) => {
                crate::update::phone_seen();
                let r = f(ctx, d, &body);
                if let Ok(res) = &r {
                    let v = match res {
                        Reply::Json(v) => v,
                        Reply::Bytes(_) => &Value::Null,
                    };
                    crate::journal::note(&path, &body, v, d);
                }
                r
            }
            _ => Err(ApiErr::new(404, "Нет такой команды")),
        }
    };
    match result {
        Ok(Reply::Json(v)) => sealed(crypto::seal_json(&bx, 200, &v, &n)),
        Ok(Reply::Bytes(b)) => sealed(crypto::seal_bytes(&bx, &b, &n)),
        Err(ApiErr(code, detail)) => {
            if let Some(d) = &dev {
                crate::journal::note_denied(&path, &body, &detail, d);
            }
            sealed(crypto::seal_json(&bx, code, &json!({"detail": detail}), &n))
        }
    }
}

/// Двоичный запрос — только кусок файла (в 1,8 раза меньше трафика, чем через JSON).
async fn secure_bin(State(ctx): State<Arc<Ctx>>, ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request<Body>) -> Response {
    let fail = |_| deny(StatusCode::INTERNAL_SERVER_ERROR, "Ошибка сервера");
    let host = peer.ip().to_string().trim_start_matches("::ffff:").to_string();
    let id = req.headers().get("x-nyx-device").and_then(|h| h.to_str().ok()).unwrap_or("").to_string();
    // сначала — известен ли телефон; тело (до 512 КБ) читаем только потом
    let c = ctx.clone();
    let dev = match tokio::task::spawn_blocking(move || c.auth.device(&c.cfg, &id)).await {
        Ok(Some(d)) => d,
        Ok(None) => return deny(StatusCode::UNAUTHORIZED, "Этот телефон отключён от ПК. Подключись заново."),
        Err(e) => return fail(e),
    };
    let Ok(raw) = axum::body::to_bytes(req.into_body(), MAX_BIN).await else {
        return deny(StatusCode::PAYLOAD_TOO_LARGE, "bad request");
    };
    tokio::task::spawn_blocking(move || handle_bin(&ctx, &host, &dev, &raw)).await.unwrap_or_else(fail)
}

fn handle_bin(ctx: &Ctx, host: &str, dev: &Value, raw: &[u8]) -> Response {
    let bx = dev["pk"].as_str().and_then(crypto::b64d).and_then(|pk| ctx.keys.boxed(&pk));
    let Some((bx, Ok((msg, data, nonce)))) = bx.map(|b| { let r = crypto::open_request_bin(&b, raw, &ctx.replay, host); (b, r) }) else {
        return deny(StatusCode::UNAUTHORIZED, "Ключи не совпадают. Подключись к ПК заново.");
    };
    ctx.auth.seen(&ctx.cfg, dev);
    let put = || {
        if msg["p"] != "files/put" {
            return Err(ApiErr::new(404, "Нет такой команды"));
        }
        if !crate::allow::ok(&ctx.cfg, "files/put") {
            return Err(ApiErr::new(403, crate::allow::DENIED));
        }
        crate::update::phone_seen();
        let b = &msg["b"];
        let off = b["offset"].as_u64().ok_or_else(|| ApiErr::new(400, "Неверный запрос"))?;
        crate::files::UPLOADS.put(&crate::files::OFFERS, dev["id"].as_str().unwrap_or(""), b["id"].as_str().unwrap_or(""), off, &data)
    };
    sealed(match put() {
        Ok(got) => crypto::seal_json(&bx, 200, &json!({"got": got}), &nonce),
        Err(ApiErr(code, detail)) => crypto::seal_json(&bx, code, &json!({"detail": detail}), &nonce),
    })
}

pub fn text(body: &Value, name: &str, limit: usize) -> Result<String, ApiErr> {
    match body.get(name) {
        None => Ok(String::new()),
        Some(Value::String(v)) if v.chars().count() <= limit => Ok(v.clone()),
        _ => Err(ApiErr::new(400, "Неверный запрос")),
    }
}

fn do_pair(ctx: &Ctx, path: &str, body: &Value, host: &str, pk: &[u8]) -> Result<Reply, ApiErr> {
    let mut device = text(body, "device", 40)?;
    if device.is_empty() {
        device = "Телефон".into();
    }
    let r = if path == "pair" {
        ctx.auth.pair(&ctx.cfg, &text(body, "code", 20)?, &device, host, pk)
    } else {
        if !ctx.auth.has_password(&ctx.cfg) {
            return Err(ApiErr::new(403, "На ПК не задан пароль. Подключись по QR-коду."));
        }
        ctx.auth.login(&ctx.cfg, &text(body, "password", 200)?, &device, host, pk)
    };
    match r {
        Ok(id) => Ok(json!({"device_id": id, "pc_name": ctx.cfg.get_str("pc_name"), "pc_id": ctx.cfg.get_str("pc_id")}).into()),
        Err(PairErr::Locked(s)) => Err(ApiErr::new(429, format!("Слишком много неверных попыток. Попробуй через {} мин.", (s / 60).max(1)))),
        Err(PairErr::Wrong) => Err(ApiErr::new(403, if path == "pair" {
            "Код неверный или уже сменился. Введи тот, что сейчас в окне Nyx."
        } else {
            "Неверный пароль."
        })),
    }
}

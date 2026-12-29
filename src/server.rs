//! HTTP-сервер для телефона (как app.py):
//!   GET  /api/ping — открыто: «сервер тут», имя/номер ПК, открытый ключ, есть ли пароль, время ПК
//!   POST /api/x    — всё остальное, зашифровано (crypto.rs)
//!   WS   /api/screen/ws — экран и мышь (screen_ws.rs)
//!   POST /api/xb   — кусок файла с телефона: то же шифрование, но без base64
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::auth::{Auth, PairErr};
use crate::config::Config;
use crate::crypto::{self, Keys, ReplayGuard};
use crate::net;

pub const VERSION: &str = match option_env!("NYX_TEST_VERSION") { Some(v) if cfg!(feature = "update_test") => v, _ => env!("CARGO_PKG_VERSION") };
pub static MARK: &[u8] = concat!("nyx-version=", env!("CARGO_PKG_VERSION"), ";").as_bytes(); // по ней tools/release.py узнаёт версию exe
const MAX_BODY: usize = 64 * 1024; // самый большой честный запрос — пара сотен байт
const MAX_BIN: usize = crate::files::CHUNK + 4096; // /api/xb: кусок файла + заголовок и шифр
static BIN_DOOR: Semaphore = Semaphore::const_new(16); // столько кусков разом держим в памяти
const BIN_EACH: usize = 4; // из них с одного адреса: иначе чужой занял бы все места, и свой телефон ждал бы вечно
static BIN_FROM: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
const BIN_WAIT: std::time::Duration = std::time::Duration::from_secs(35); // телефон сам ждёт не дольше 30 с

const BODY_WAIT: std::time::Duration = std::time::Duration::from_secs(12); // за это время приходит и весь честный запрос
const LANE: usize = 12; // запросов одного телефона разом, остальные ждут очереди
static LANES: std::sync::Mutex<Option<HashMap<String, Arc<Semaphore>>>> = std::sync::Mutex::new(None);
static PHONES: Semaphore = Semaphore::const_new(48); // всех телефонов вместе: из 64 потоков часть всегда свободна для окна

/// Место в очереди этого телефона.
fn lane(who: &str) -> Arc<Semaphore> {
    let mut g = crate::config::lk(&LANES);
    let m = g.get_or_insert_default();
    if m.len() > 200 {
        m.retain(|_, s| Arc::strong_count(s) > 1);
    }
    m.entry(who.into()).or_insert_with(|| Arc::new(Semaphore::new(LANE))).clone()
}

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

/// Через интернет адрес у всех один, поэтому проверяем только Host: чужой сайт в браузере телефона не прочтёт ответ.
pub async fn host_only(req: Request<Body>, next: Next) -> Response {
    let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    if !net::is_allowed_host(host) {
        return (StatusCode::FORBIDDEN, axum::Json(json!({"detail": "forbidden"}))).into_response();
    }
    next.run(req).await
}

async fn ping(State(ctx): State<Arc<Ctx>>, ConnectInfo(peer): ConnectInfo<SocketAddr>) -> Response {
    let own = peer.ip().to_canonical().is_loopback();
    // замок настроек может быть занят — не держим поток сервера
    tokio::task::spawn_blocking(move || ping_body(&ctx, own).into_response()).await
        .unwrap_or_else(|_| deny(StatusCode::INTERNAL_SERVER_ERROR, "Ошибка сервера"))
}

fn ping_body(ctx: &Ctx, own: bool) -> axum::Json<Value> {
    axum::Json(json!({
        "app": "pult", "version": own.then_some(VERSION), // версия — только самому ПК (обновление): соседям по сети её знать незачем
        "pc_name": ctx.cfg.get_str("pc_name"), "pc_id": ctx.cfg.get_str("pc_id"),
        "pk": crypto::b64e(&ctx.keys.pk), "has_password": ctx.auth.has_password(&ctx.cfg),
        "time": crypto::clock_ms() as u64,
    }))
}

fn deny(code: StatusCode, detail: &str) -> Response {
    (code, axum::Json(json!({"detail": detail}))).into_response()
}

fn sealed(bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response()
}

async fn secure_call(State(ctx): State<Arc<Ctx>>, ConnectInfo(peer): ConnectInfo<SocketAddr>, _h: HeaderMap,
                     body: Body) -> Response {
    let body = match tokio::time::timeout(BODY_WAIT, axum::body::to_bytes(body, MAX_BODY)).await {
        Ok(Ok(b)) => b,
        Ok(Err(_)) => return deny(StatusCode::PAYLOAD_TOO_LARGE, "bad request"),
        Err(_) => return deny(StatusCode::REQUEST_TIMEOUT, "bad request"),
    };
    let host = peer.ip().to_string().trim_start_matches("::ffff:").to_string();
    // всё дальше — синхронная работа (диск, датчики, PBKDF2): в отдельном потоке, сервер не стоит
    let away = crate::remote::is_away(&peer);
    // дома очередь своя у каждого адреса, из интернета адрес общий — делим по номеру телефона
    let who = if away { format!("away:{}", device_of(&body)) } else { host.clone() };
    let line = lane(&who);
    let (Ok(mine), Ok(all)) = (line.acquire_owned().await, PHONES.acquire().await) else { return deny(StatusCode::SERVICE_UNAVAILABLE, "bad request") };
    // места держит сама работа: телефон мог уже отключиться, а она ещё идёт
    tokio::task::spawn_blocking(move || {
        let _places = (mine, all);
        handle(&ctx, &host, away, &body)
    }).await
        .unwrap_or_else(|_| deny(StatusCode::INTERNAL_SERVER_ERROR, "Ошибка сервера"))
}

fn device_of(body: &[u8]) -> String {
    #[derive(serde::Deserialize)]
    struct Env {
        d: Option<String>,
    }
    serde_json::from_slice::<Env>(body).ok().and_then(|e| e.d).unwrap_or_default().chars().take(40).collect()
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
                // раньше подключённому телефону отказ подписываем его ключом: тогда он точно от этого ПК
                if let Some(bx) = ctx.auth.gone(&ctx.cfg, &d).and_then(|pk| ctx.keys.boxed(&pk)) {
                    match crypto::open_request(&bx, &n, &c, &ctx.pair_replay, host) {
                        Ok(_) => return sealed(crypto::seal_json(&bx, 401, &json!({"detail": "Этот телефон отключён от ПК. Подключись заново."}), &n)),
                        Err(crypto::CryptoFail("clock")) => return sealed(crypto::seal_json(&bx, 425, &json!({"time": crypto::clock_ms() as u64}), &n)),
                        Err(_) => {}
                    }
                }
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
        Err(crypto::CryptoFail("clock")) => return sealed(crypto::seal_json(&bx, 425, &json!({"time": crypto::clock_ms() as u64}), &n)),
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
        if dev.is_some() { Err(ApiErr::new(400, "Неверный запрос")) } else {
            let r = do_pair(ctx, &path, &body, host, &phone_pk);
            crate::journal::note_pair(host, path == "login", r.is_ok());
            r
        }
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

/// Место для куска файла с этого адреса; освобождается само, даже если телефон пропал.
struct Seat(String);
impl Seat {
    fn take(who: String) -> Option<Seat> {
        let mut g = crate::config::lk(&BIN_FROM);
        if g.iter().filter(|x| **x == who).count() >= BIN_EACH {
            return None;
        }
        g.push(who.clone());
        Some(Seat(who))
    }
}
impl Drop for Seat {
    fn drop(&mut self) {
        let mut g = crate::config::lk(&BIN_FROM);
        if let Some(i) = g.iter().position(|x| *x == self.0) {
            g.swap_remove(i);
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
    // номер телефона виден в сети открыто: чужой мог бы начать тысячи таких запросов, не дослать и съесть всю память
    // из интернета сюда попадают только свои телефоны, и адрес у них общий — делим по номеру телефона
    let who = if crate::remote::is_away(&peer) { format!("away:{}", dev["id"].as_str().unwrap_or("")) } else { host.clone() };
    let Some(_seat) = Seat::take(who) else { return deny(StatusCode::SERVICE_UNAVAILABLE, "bad request") };
    let Ok(Ok(_place)) = tokio::time::timeout(BIN_WAIT, BIN_DOOR.acquire()).await else { return deny(StatusCode::SERVICE_UNAVAILABLE, "bad request") };
    let raw = match tokio::time::timeout(BIN_WAIT, axum::body::to_bytes(req.into_body(), MAX_BIN)).await {
        Ok(Ok(raw)) => raw,
        Ok(Err(_)) => return deny(StatusCode::PAYLOAD_TOO_LARGE, "bad request"),
        Err(_) => return deny(StatusCode::REQUEST_TIMEOUT, "bad request"),
    };
    tokio::task::spawn_blocking(move || handle_bin(&ctx, &host, &dev, &raw)).await.unwrap_or_else(fail)
}

fn handle_bin(ctx: &Ctx, host: &str, dev: &Value, raw: &[u8]) -> Response {
    let bx = dev["pk"].as_str().and_then(crypto::b64d).and_then(|pk| ctx.keys.boxed(&pk));
    let opened = bx.map(|b| { let r = crypto::open_request_bin(&b, raw, &ctx.replay, host); (b, r) });
    if let Some((bx, Err(crypto::CryptoFail("clock")))) = &opened {
        return sealed(crypto::seal_json(bx, 425, &json!({"time": crypto::clock_ms() as u64}), &crypto::b64e(&raw[..crypto::NONCE])));
    }
    let Some((bx, Ok((msg, data, nonce)))) = opened else {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_address_does_not_take_all_seats() {
        let ip = |n| format!("10.9.8.{n}");
        let mut held: Vec<Seat> = (0..BIN_EACH).map(|_| Seat::take(ip(1)).unwrap()).collect();
        assert!(Seat::take(ip(1)).is_none());
        assert!(Seat::take(ip(2)).is_some()); // свой телефон проходит
        held.pop();
        assert!(Seat::take(ip(1)).is_some()); // место освободилось
    }
}

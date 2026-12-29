//! Доступ не из дома: телефон находит ПК через интернет (iroh), без открытых портов и учётных записей.
//! Выключено, пока хозяин не включит в окне. Пускаем только телефоны, уже подключённые дома: дома телефон
//! сообщает свой номер в iroh по шифрованному каналу, остальным закрываем дверь до первого запроса.
//! Внутри — тот же шифр Nyx, что и дома; страницы и команды окна отсюда недоступны.
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::Extension;
use axum::extract::ConnectInfo;
use iroh::endpoint::{Connection, Endpoint, Incoming, QuicTransportConfig, RecvStream, SendStream, presets};
use iroh::{EndpointId, SecretKey, Watcher};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, mpsc, watch};

use crate::config::lk;
use crate::server::{ApiErr, Ctx, Reply};

const ALPN: &[u8] = b"nyx/1";
const HANDSHAKE: Duration = Duration::from_secs(8);
const RECHECK: Duration = Duration::from_secs(5); // как часто проверяем, что телефон не отключили
const RETRY: Duration = Duration::from_secs(30);
const MAX_STREAMS: usize = 64; // запросов одного телефона разом

static ON: OnceLock<watch::Sender<bool>> = OnceLock::new();
static EP: Mutex<Option<Endpoint>> = Mutex::new(None);

type Io = tokio::io::Join<RecvStream, SendStream>;

/// Адрес, под которым запросы из интернета видит остальной сервер. У обычного соединения такого не бывает.
pub fn is_away(peer: &SocketAddr) -> bool {
    peer.ip().is_unspecified()
}

fn away() -> SocketAddr {
    SocketAddr::from(([0, 0, 0, 0], 0))
}

fn enabled(ctx: &Ctx) -> bool {
    ctx.cfg.get_bool("remote", false)
}

/// Включили или выключили в окне.
pub fn set(on: bool) {
    if let Some(s) = ON.get() {
        s.send_replace(on);
    }
}

/// Для окна: "off" — выключено, "wait" — подключается, "ready" — ПК можно найти из интернета.
pub fn state(ctx: &Ctx) -> &'static str {
    if !enabled(ctx) {
        return "off";
    }
    let up = lk(&EP).as_ref().is_some_and(|e| e.home_relay_status().get().iter().any(|r| r.is_connected()));
    if up { "ready" } else { "wait" }
}

fn my_id(ctx: &Ctx) -> String {
    SecretKey::from_bytes(&ctx.keys.derive(b"nyx-remote-1")).public().to_string()
}

/// Для сводки: номер ПК и знает ли он этот телефон; null — выключено.
pub fn info(ctx: &Ctx, dev: &Value) -> Value {
    if !enabled(ctx) {
        return Value::Null;
    }
    static ID: OnceLock<String> = OnceLock::new();
    json!({"id": ID.get_or_init(|| my_id(ctx)), "known": dev["iroh"].is_string()})
}

/// Телефон сообщает свой номер; в ответ — где ПК искать дома (роутер мог сменить ему адрес).
pub fn hello(ctx: &Ctx, dev: &Value, b: &Value) -> Result<Reply, ApiErr> {
    if enabled(ctx) && let Some(id) = b["id"].as_str() {
        let id: EndpointId = id.parse().map_err(|_| ApiErr::new(400, "Неверный запрос"))?;
        ctx.auth.set_iroh(&ctx.cfg, dev, &id.to_string());
    }
    Ok(json!({"remote": info(ctx, dev)["id"], "hosts": crate::net::lan_addresses(4)}).into())
}

pub fn start(ctx: Arc<Ctx>) {
    let (tx, mut rx) = watch::channel(enabled(&ctx));
    if ON.set(tx).is_err() {
        return;
    }
    tokio::spawn(async move {
        let key = SecretKey::from_bytes(&ctx.keys.derive(b"nyx-remote-1"));
        let (io_tx, io_rx) = mpsc::channel(32);
        let app = crate::server::shared().layer(axum::middleware::from_fn(crate::server::host_only)).layer(Extension(ConnectInfo(away()))).with_state(ctx.clone());
        tokio::spawn(async move { axum::serve(Door(io_rx), app).await.ok() });
        loop {
            if rx.wait_for(|on| *on).await.is_err() {
                return;
            }
            match Endpoint::builder(presets::N0).secret_key(key.clone()).alpns(vec![ALPN.to_vec()])
                .transport_config(QuicTransportConfig::builder().congestion_controller_factory(Arc::new(crate::steady::SteadyConfig)).build()).bind().await {
                Ok(ep) => {
                    *lk(&EP) = Some(ep.clone());
                    tokio::select! {
                        _ = accept(&ep, &ctx, &io_tx) => {}
                        _ = rx.wait_for(|on| !*on) => {}
                    }
                    *lk(&EP) = None;
                    let _ = tokio::time::timeout(Duration::from_secs(5), ep.close()).await;
                }
                Err(e) => eprintln!("Доступ не из дома: {e}"),
            }
            if *rx.borrow() {
                tokio::select! { _ = tokio::time::sleep(RETRY) => {}, _ = rx.wait_for(|on| !*on) => {} }
            }
        }
    });
}

async fn accept(ep: &Endpoint, ctx: &Arc<Ctx>, io: &mpsc::Sender<Io>) {
    let door = Arc::new(Semaphore::new(64)); // столько незнакомцев разом могут стучаться
    while let Some(inc) = ep.accept().await {
        let Ok(place) = door.clone().try_acquire_owned() else {
            inc.refuse();
            continue;
        };
        let (ctx, io) = (ctx.clone(), io.clone());
        tokio::spawn(async move {
            let conn = enter(inc, &ctx).await;
            drop(place);
            if let Some(c) = conn {
                serve(c, ctx, io).await;
            }
        });
    }
}

/// Номер телефона доказан его ключом при соединении — сверяем со списком подключённых.
async fn enter(inc: Incoming, ctx: &Arc<Ctx>) -> Option<Connection> {
    let conn = tokio::time::timeout(HANDSHAKE, async { inc.await.ok() }).await.ok()??;
    if known(ctx, &conn).await {
        return Some(conn);
    }
    conn.close(1u32.into(), b"unknown");
    None
}

async fn known(ctx: &Arc<Ctx>, conn: &Connection) -> bool {
    let (ctx, id) = (ctx.clone(), conn.remote_id().to_string());
    // замок настроек может быть занят записью на диск
    tokio::task::spawn_blocking(move || enabled(&ctx) && ctx.auth.has_iroh(&ctx.cfg, &id)).await.unwrap_or(false)
}

async fn serve(conn: Connection, ctx: Arc<Ctx>, io: mpsc::Sender<Io>) {
    let streams = async {
        while let Ok((s, r)) = conn.accept_bi().await {
            if io.send(tokio::io::join(r, s)).await.is_err() {
                return;
            }
        }
    };
    let watch = async {
        loop {
            tokio::time::sleep(RECHECK).await;
            if !known(&ctx, &conn).await {
                return;
            }
        }
    };
    conn.set_max_concurrent_bi_streams((MAX_STREAMS as u32).into());
    tokio::select! { _ = streams => {}, _ = watch => {} }
    conn.close(0u32.into(), b"");
}

/// Потоки телефонов — для axum это обычные соединения.
struct Door(mpsc::Receiver<Io>);

impl axum::serve::Listener for Door {
    type Io = Io;
    type Addr = ();

    async fn accept(&mut self) -> (Io, ()) {
        match self.0.recv().await {
            Some(io) => (io, ()),
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> std::io::Result<()> {
        Ok(())
    }
}

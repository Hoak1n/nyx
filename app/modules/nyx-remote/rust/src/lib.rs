//! Дорога до ПК не из дома. Приложение ходит на 127.0.0.1:порт, как на обычный ПК в сети, а отсюда всё
//! уходит через интернет (iroh) к ПК с нужным номером. Содержимое уже зашифровано приложением, здесь его не разбираем.
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, Endpoint, QuicTransportConfig, presets};
use iroh::{EndpointId, SecretKey};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::sync::{Mutex as AsyncMutex, Semaphore, watch};

#[cfg(target_os = "android")]
mod android;
// общий с ПК (src/steady.rs): собирать только из репозитория, где он лежит рядом
#[path = "../../../../../src/steady.rs"]
mod steady;

const ALPN: &[u8] = b"nyx/1";
const CONNECT: Duration = Duration::from_secs(20);
// ни байта столько времени — приложение свёрнуто: дорогу закрываем, держать её стоит батареи.
// Пока открыта, iroh подаёт голос каждые 5 с, и радио телефона не засыпает
const IDLE_S: u64 = 40;
// Порт на 127.0.0.1 видят все приложения телефона: молчунов выгоняем и всю дорогу занять не даём (ПК принимает 64 потока)
const CROWD: usize = 60;
const FIRST_BYTE: Duration = Duration::from_secs(5);
// место даём только тому, кто прислал весь заголовок запроса; замолчал в обе стороны — место отдаём другим
const HEAD_MAX: usize = 16 << 10;
const QUIET: Duration = Duration::from_secs(120);

struct Road {
    ep: Endpoint,
    pc: EndpointId,
    secret: [u8; 32],
    port: u16,
    used: AtomicU64, // секунда, когда по дороге что-то шло
    conn: AsyncMutex<Option<Connection>>, // держим замок, пока соединяемся: одно соединение на всех
}

struct Tunnel {
    road: Arc<Road>,
    stop: watch::Sender<bool>,
}

static NOW: Mutex<Option<Tunnel>> = Mutex::new(None);

fn now() -> MutexGuard<'static, Option<Tunnel>> {
    NOW.lock().unwrap_or_else(|e| e.into_inner())
}

fn rt() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio"))
}

fn clock() -> u64 {
    static T: OnceLock<Instant> = OnceLock::new();
    T.get_or_init(Instant::now).elapsed().as_secs()
}

/// Номер этого телефона: его сообщают ПК дома.
pub fn public_id(secret: &[u8; 32]) -> String {
    SecretKey::from_bytes(secret).public().to_string()
}

/// Открыть дорогу; уже открыта к этому ПК — вернуть её же. Возвращает порт на 127.0.0.1.
pub fn start(secret: &[u8; 32], pc: &str) -> Result<u16, String> {
    let pc: EndpointId = pc.parse().map_err(|_| "номер ПК".to_string())?;
    // приложение и виджет могут прийти разом: второй должен получить ту же дорогу, а не закрыть её первому
    static OPENING: Mutex<()> = Mutex::new(());
    let _one = OPENING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = now().as_ref().filter(|t| t.road.pc == pc && t.road.secret == *secret) {
        t.road.used.store(clock(), Ordering::Relaxed);
        return Ok(t.road.port);
    }
    stop();
    let key = SecretKey::from_bytes(secret);
    rt().block_on(async {
        let ep = Endpoint::builder(presets::N0).secret_key(key)
            .transport_config(QuicTransportConfig::builder().congestion_controller_factory(Arc::new(crate::steady::SteadyConfig)).build()).bind().await.map_err(|e| e.to_string())?;
        let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.map_err(|e| e.to_string())?;
        let port = tcp.local_addr().map_err(|e| e.to_string())?.port();
        let road = Arc::new(Road { ep, pc, secret: *secret, port, used: AtomicU64::new(clock()), conn: AsyncMutex::new(None) });
        let (stop, over) = watch::channel(false);
        tokio::spawn(run(tcp, road.clone(), over));
        *now() = Some(Tunnel { road, stop });
        Ok(port)
    })
}

pub fn stop() {
    if let Some(t) = now().take() {
        t.stop.send_replace(true);
    }
}

/// Телефон сменил сеть: проверить пути сразу, а не когда старые замолчат.
pub fn network_changed() {
    if let Some(r) = now().as_ref().map(|t| t.road.clone()) {
        rt().spawn(async move { r.ep.network_change().await });
    }
}

/// "direct" — напрямую, "relay" — через посредника, "" — соединения нет.
pub fn path() -> &'static str {
    let Some(r) = now().as_ref().map(|t| t.road.clone()) else { return "" };
    let Ok(c) = r.conn.try_lock() else { return "" };
    let Some(c) = c.as_ref().filter(|c| c.close_reason().is_none()) else { return "" };
    match c.paths().iter().find(|p| p.is_selected()) {
        Some(p) if p.is_ip() => "direct",
        Some(_) => "relay",
        None => "",
    }
}

async fn run(tcp: TcpListener, road: Arc<Road>, mut over: watch::Receiver<bool>) {
    let ends = over.clone();
    let crowd = Arc::new(Semaphore::new(CROWD));
    let accept = async {
        loop {
            match tcp.accept().await {
                Ok((s, _)) => {
                    let Ok(place) = crowd.clone().try_acquire_owned() else { continue };
                    let (road, mut over) = (road.clone(), ends.clone());
                    tokio::spawn(async move {
                        let _place = place;
                        tokio::select! { _ = carry(s, road) => {}, _ = over.wait_for(|o| *o) => {} }
                    });
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        }
    };
    let idle = async {
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let mut n = now();
            if clock().saturating_sub(road.used.load(Ordering::Relaxed)) >= IDLE_S {
                if n.as_ref().is_some_and(|t| Arc::ptr_eq(&t.road, &road)) && let Some(t) = n.take() {
                    t.stop.send_replace(true);
                }
                return;
            }
        }
    };
    tokio::select! { _ = accept => {}, _ = idle => {}, _ = over.wait_for(|o| *o) => {} }
    let _ = tokio::time::timeout(Duration::from_secs(3), road.ep.close()).await;
}

impl Road {
    async fn conn(&self) -> Option<Connection> {
        let mut c = self.conn.lock().await;
        if let Some(c) = c.as_ref().filter(|c| c.close_reason().is_none()) {
            return Some(c.clone());
        }
        *c = tokio::time::timeout(CONNECT, self.ep.connect(self.pc, ALPN)).await.ok()?.ok();
        c.clone()
    }
}

/// Одно соединение приложения — один поток до ПК. Не вышло — просто закрываем: приложение увидит «ПК не отвечает».
async fn carry(mut s: TcpStream, road: Arc<Road>) {
    let _ = s.set_nodelay(true);
    let Ok(Some(head)) = tokio::time::timeout(FIRST_BYTE, head(&mut s)).await else { return };
    let Some(c) = road.conn().await else { return };
    let Ok((mut tx, rx)) = c.open_bi().await else { return };
    if tx.write_all(&head).await.is_err() {
        return;
    }
    drop(head);
    let (r, w) = s.split();
    let last = AtomicU64::new(clock());
    let quiet = async {
        while clock().saturating_sub(last.load(Ordering::Relaxed)) < QUIET.as_secs() {
            tokio::time::sleep(Duration::from_secs(15)).await;
        }
    };
    tokio::select! {
        _ = async { tokio::try_join!(pump(r, tx, &road, &last), pump(rx, w, &road, &last)) } => {}
        _ = quiet => {}
    }
}

/// Начало запроса вместе со всем заголовком; None — это не запрос.
async fn head(s: &mut (impl AsyncRead + Unpin)) -> Option<Vec<u8>> {
    let mut all = Vec::with_capacity(4096);
    loop {
        let from = all.len().saturating_sub(3);
        if s.read_buf(&mut all).await.ok()? == 0 {
            return None;
        }
        if all[from..].windows(4).any(|w| w == b"\r\n\r\n") {
            return Some(all);
        }
        if all.len() > HEAD_MAX {
            return None;
        }
    }
}

async fn pump(mut r: impl AsyncRead + Unpin, mut w: impl AsyncWrite + Unpin, road: &Road, last: &AtomicU64) -> std::io::Result<()> {
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let n = r.read(&mut buf).await?;
        if n == 0 {
            return w.shutdown().await;
        }
        road.used.store(clock(), Ordering::Relaxed);
        last.store(clock(), Ordering::Relaxed);
        w.write_all(&buf[..n]).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_header_gets_a_place() {
        rt().block_on(async {
            assert_eq!(head(&mut &b"GET / HTTP/1.1\r\nHost: a\r\n\r\nbody"[..]).await.unwrap(), b"GET / HTTP/1.1\r\nHost: a\r\n\r\nbody");
            assert!(head(&mut &b"G"[..]).await.is_none());
            assert!(head(&mut &vec![b'a'; HEAD_MAX * 2][..]).await.is_none());
            // конец заголовка разрезан между двумя кусками
            let (mut a, mut b) = tokio::io::duplex(64);
            tokio::spawn(async move {
                a.write_all(b"GET / HTTP/1.1\r\n\r").await.unwrap();
                tokio::time::sleep(Duration::from_millis(30)).await;
                a.write_all(b"\n").await.unwrap();
                tokio::time::sleep(Duration::from_secs(1)).await;
            });
            assert!(head(&mut b).await.is_some());
        });
    }
}

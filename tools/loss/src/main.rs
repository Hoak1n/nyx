//! Стенд: клиент → прокси (теряет, задерживает, ограничивает скорость) → сервер. Сравнивает управление потоком.
//! cargo run --release -- steady cubic bbr3
//! cargo run --release -- long steady cubic — минуту слать без остановки через медленный канал с глубокой очередью: растёт ли задержка
#[path = "../../../src/steady.rs"]
mod steady;
use noq_proto::congestion::Bbr3Config;
use std::{net::SocketAddr, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tokio::net::UdpSocket;
type R<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn rnd(s: &mut u64) -> f64 { *s ^= *s << 13; *s ^= *s >> 7; *s ^= *s << 17; (*s >> 11) as f64 / (1u64 << 53) as f64 }
// delay — в одну сторону; rate — байт/с к серверу; deep — сколько мс очереди помещается
async fn proxy(to: SocketAddr, loss: f64, delay: u64, rate: f64, deep: u64) -> R<SocketAddr> {
    let (a, b) = (Arc::new(UdpSocket::bind("127.0.0.1:0").await?), Arc::new(UdpSocket::bind("127.0.0.1:0").await?)); b.connect(to).await?;
    let addr = a.local_addr()?; let peer = Arc::new(Mutex::new(None::<SocketAddr>)); let (a2, b2, p2) = (a.clone(), b.clone(), peer.clone());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
    tokio::spawn(async move { while let Some((t, m)) = rx.recv().await { tokio::time::sleep_until(t.into()).await; let _ = b2.send(&m).await; } });
    tokio::spawn(async move { let (mut m, mut s, mut free) = (vec![0u8; 65536], 0x9E3779B97F4A7C15u64, Instant::now());
        loop { let Ok((n, f)) = a2.recv_from(&mut m).await else { continue }; *p2.lock().unwrap() = Some(f); if rnd(&mut s) < loss { continue }
            let now = Instant::now(); free = free.max(now); if free - now > Duration::from_millis(deep) { continue } free += Duration::from_secs_f64(n as f64 / rate); let _ = tx.send((free + Duration::from_millis(delay), m[..n].to_vec())); } });
    tokio::spawn(async move { let mut m = vec![0u8; 65536]; let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>(); let (a3, p3) = (a.clone(), peer.clone());
        tokio::spawn(async move { while let Some((t, m)) = rx.recv().await { tokio::time::sleep_until(t.into()).await; let p = *p3.lock().unwrap(); if let Some(p) = p { let _ = a3.send_to(&m, p).await; } } });
        loop { if let Ok(n) = b.recv(&mut m).await { let _ = tx.send((Instant::now() + Duration::from_millis(delay), m[..n].to_vec())); } } });
    Ok(addr)
}
async fn run(kind: &str, loss: f64, rate: f64, long: bool) -> R<String> {
    let k = rcgen::generate_simple_self_signed(vec!["x".into()])?; let cert = k.cert.der().clone();
    let sc = noq::ServerConfig::with_single_cert(vec![cert.clone()], rustls::pki_types::PrivateKeyDer::Pkcs8(k.signing_key.serialize_der().into()))?;
    let s = noq::Endpoint::server(sc, "127.0.0.1:0".parse()?)?; let to = proxy(s.local_addr()?, loss, 65, rate, if long { 8000 } else { 250 }).await?;
    let start = Instant::now();
    let srv = tokio::spawn(async move { let c = s.accept().await.unwrap().await.unwrap(); let mut lat = vec![];
        let mut r = c.accept_uni().await.unwrap(); if long { let mut b = vec![0u8; 65536]; while let Ok(Some(_)) = r.read(&mut b).await {} return lat } let mut b = [0u8; 60]; while r.read_exact(&mut b).await.is_ok() { lat.push(start.elapsed().as_millis() as i64 - u64::from_le_bytes(b[..8].try_into().unwrap()) as i64); }
        let mut r = c.accept_uni().await.unwrap(); let _ = r.read_to_end(9 << 20).await; tokio::time::sleep(Duration::from_secs(2)).await; lat });
    let mut roots = rustls::RootCertStore::empty(); roots.add(cert)?; let mut cc = noq::ClientConfig::with_root_certificates(Arc::new(roots))?;
    let mut t = noq::TransportConfig::default();
    match kind { "bbr3" => { t.congestion_controller_factory(Arc::new(Bbr3Config::default())); } "steady" => { t.congestion_controller_factory(Arc::new(steady::SteadyConfig)); } "cubic" => {} _ => return Err("steady, cubic или bbr3".into()) }
    cc.transport_config(Arc::new(t)); let e = noq::Endpoint::client("127.0.0.1:0".parse()?)?; e.set_default_client_config(cc);
    let c = e.connect(to, "x")?.await?;
    if long {
        let c2 = c.clone(); tokio::spawn(async move { let Ok(mut u) = c2.open_uni().await else { return }; while u.write_all(&[7u8; 16384]).await.is_ok() {} });
        let mut out = String::new(); let sent0 = Instant::now();
        for _ in 0..6 { tokio::time::sleep(Duration::from_secs(10)).await; let p = c.path(noq::PathId::ZERO).unwrap().stats(); out += &format!(" {}/{}К", c.rtt(noq::PathId::ZERO).unwrap_or_default().as_millis(), p.cwnd / 1024); }
        let tx = c.path(noq::PathId::ZERO).unwrap().stats().udp_tx.bytes as f64 / 1024. / sent0.elapsed().as_secs_f64(); c.close(0u32.into(), b"");
        return Ok(format!("{kind:>7} потери {:>2.0}% канал {:>4.0} КБ/с: отправляла {tx:.0} КБ/с; задержка мс/окно каждые 10 с:{out}", loss * 100., rate / 1024.));
    }
    let mut u = c.open_uni().await?; let mut tick = tokio::time::interval(Duration::from_millis(16));
    for _ in 0..400 { tick.tick().await; let mut b = [0u8; 60]; b[..8].copy_from_slice(&(start.elapsed().as_millis() as u64).to_le_bytes()); u.write_all(&b).await?; } u.finish()?; let _ = tokio::time::timeout(Duration::from_secs(8), u.stopped()).await;
    let mut u = c.open_uni().await?; let t0 = Instant::now(); let n = 3usize << 20;
    let ok = tokio::time::timeout(Duration::from_secs(45), async { u.write_all(&vec![7u8; n]).await.ok(); u.finish().ok(); u.stopped().await.ok(); }).await.is_ok();
    let sp = n as f64 / 1024. / t0.elapsed().as_secs_f64(); let p = c.path(noq::PathId::ZERO).map(|p| p.stats());
    let extra = p.map(|p| p.udp_tx.bytes as f64 / n as f64).unwrap_or(0.); c.close(0u32.into(), b"");
    let mut l = tokio::time::timeout(Duration::from_secs(5), srv).await.map(|x| x.unwrap()).unwrap_or_default(); l.sort(); let q = |p: usize| l.get(l.len() * p / 100).copied().unwrap_or(-1);
    Ok(format!("{kind:>7} потери {:>2.0}% канал {:>4.0} КБ/с: файл {} КБ/с, передано x{extra:.1}; мышка p50 {} p90 {} p99 {} мс", loss * 100., rate / 1024., if ok { format!("{sp:.0}") } else { "не успел".into() }, q(50), q(90), q(99)))
}
#[tokio::main]
async fn main() -> R<()> {
    let mut kinds: Vec<String> = std::env::args().skip(1).collect(); let long = kinds.first().is_some_and(|k| k == "long"); if long { kinds.remove(0); } let mut v = vec![];
    for (l, r) in [(0., 2400.), (0.02, 2400.), (0.1, 2400.), (0.3, 2400.), (0.5, 2400.), (0.7, 2400.), (0., 100.), (0.1, 100.)] { if long && !matches!((l, r), (0. | 0.1, 100.) | (0.1, 2400.)) { continue } for k in &kinds { let k = k.clone(); v.push(tokio::spawn(async move { run(&k, l, r * 1024., long).await.unwrap_or_else(|e| format!("{k} {l}: ошибка {e}")) })); } }
    for x in v { println!("{}", x.await?); } Ok(())
}

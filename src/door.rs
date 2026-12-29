//! Приём соединений из домашней сети. axum::serve берёт сколько угодно и ждёт сколько угодно: чужое устройство
//! в той же Wi-Fi могло бы открыть тысячи недосланных запросов и съесть память ПК, ничего не зная о ключах.
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::os::windows::io::AsRawSocket;
use std::sync::Mutex;
use std::time::Duration;

use axum::extract::ConnectInfo;
use axum::{Extension, Router};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::net::{TcpListener, TcpSocket};
use windows::Win32::Networking::WinSock::{SO_EXCLUSIVEADDRUSE, SOCKET, SOL_SOCKET, setsockopt};

use crate::config::lk;

const EACH: usize = 64; // соединений с одного адреса: телефону хватает десятка
const ALL: usize = 384;
const HEAD: Duration = Duration::from_secs(75); // столько ждём запрос; телефон держит соединение открытым между запросами

static FROM: Mutex<Option<HashMap<IpAddr, usize>>> = Mutex::new(None);

struct Seat(IpAddr);

impl Seat {
    fn take(ip: IpAddr) -> Option<Seat> {
        let mut g = lk(&FROM);
        let m = g.get_or_insert_default();
        // окну на самом ПК место есть всегда: из него и отключают лишних
        let others: usize = m.iter().filter(|(a, _)| !a.is_loopback()).map(|(_, n)| n).sum();
        if m.get(&ip).is_some_and(|n| *n >= EACH) || (!ip.is_loopback() && others >= ALL) {
            return None;
        }
        *m.entry(ip).or_insert(0) += 1;
        Some(Seat(ip))
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut g = lk(&FROM);
        let m = g.get_or_insert_default();
        if let Some(n) = m.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                m.remove(&self.0);
            }
        }
    }
}

/// Занять порт только для себя. Без этого другой пользователь этого же ПК мог бы раньше встать на 127.0.0.1 с тем же
/// портом, и окно Nyx отдало бы свой ключ ему.
pub fn bind(addr: SocketAddr) -> std::io::Result<TcpListener> {
    let s = TcpSocket::new_v4()?;
    let on = 1i32.to_ne_bytes();
    if unsafe { setsockopt(SOCKET(s.as_raw_socket() as usize), SOL_SOCKET, SO_EXCLUSIVEADDRUSE, Some(&on)) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    s.bind(addr)?;
    s.listen(256)
}

pub async fn serve(listener: TcpListener, app: Router) {
    loop {
        let (io, peer) = match listener.accept().await {
            Ok(x) => x,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let ip = peer.ip().to_canonical();
        if !crate::net::is_allowed_peer(&ip) {
            continue;
        }
        let Some(seat) = Seat::take(ip) else { continue };
        // без TCP_NODELAY Windows придерживает мелкие пакеты — мышь и кадры шли бы рывками
        let _ = io.set_nodelay(true);
        let app = app.clone().layer(Extension(ConnectInfo(peer)));
        tokio::spawn(async move {
            let _seat = seat;
            let mut b = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new()).http1_only();
            b.http1().timer(TokioTimer::new()).header_read_timeout(HEAD).max_buf_size(64 * 1024);
            let _ = b.serve_connection_with_upgrades(TokioIo::new(io), TowerToHyperService::new(app)).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strangers_do_not_take_every_place() {
        let ip = |a, b| IpAddr::from([10, 77, a, b]);
        let mut held: Vec<Seat> = (0..EACH).map(|_| Seat::take(ip(0, 1)).unwrap()).collect();
        assert!(Seat::take(ip(0, 1)).is_none());
        held.extend((2..).flat_map(|b| std::iter::repeat_n(b, EACH)).map_while(|b| Seat::take(ip(0, b))));
        assert_eq!(held.len(), ALL);
        assert!(Seat::take(ip(9, 9)).is_none());
        assert!(Seat::take(IpAddr::from([127, 0, 0, 1])).is_some()); // окно на ПК работает
        held.clear();
        assert!(Seat::take(ip(0, 1)).is_some());
    }

    #[tokio::test]
    async fn port_is_ours_alone() {
        let l = bind(([127, 0, 0, 1], 0).into()).unwrap();
        let a = l.local_addr().unwrap();
        assert!(bind(a).is_err());
        assert!(std::net::TcpListener::bind(a).is_err());
    }
}

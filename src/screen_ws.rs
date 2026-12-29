//! Сессии экрана и WebSocket: ПК шлёт видео и курсор, телефон — жесты. Всё зашифровано ключом сессии,
//! который ПК выдал по основному шифрованному каналу (screen/session). Билет живёт 10 минут и сам по себе
//! ничего не открывает: пока телефон не доказал, что знает ключ, он не зритель.
//!
//! Сообщение новому приложению: вид (1 байт), номер (8 байт, растёт), данные:
//!   V — видео: ключевой ли (1), номер кадра (4), H.264 · C — курсор: x (2), y (2), виден ли (1)
//!   S — состояние (JSON) · J — JPEG · P — «я жив». Старому приложению — просто JPEG.
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::Response;
use crypto_secretbox::aead::{Aead, KeyInit};
use crypto_secretbox::XSalsa20Poly1305;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};

use crate::config::lk;
use crate::crypto::{NONCE, b64e, random_bytes};
use crate::screen::{HUB, Out};
use crate::server::{ApiErr, Ctx, Reply};

const TICKET_TTL: Duration = Duration::from_secs(600);
const RECHECK: Duration = Duration::from_secs(5); // как часто проверяем, что телефон не отключили
const PULSE: Duration = Duration::from_secs(2);
const SILENCE: Duration = Duration::from_secs(15); // приложение подаёт голос каждые 3 с; молчит — связь мёртвая
const MAX_MSG: usize = 64 * 1024;
const STALE: Duration = Duration::from_secs(8); // команда мыши отвечает на картинку не старше этого: придержанную в сети не выполним

pub struct Session {
    cipher: XSalsa20Poly1305,
    last_in: Mutex<i64>, // номер команды обязан расти (и между переподключениями) — перехваченную не повторить
    out: AtomicU64,      // номер нашего сообщения — старый кадр телефону тоже не подсунуть
    dead: AtomicBool,    // телефон отключили или экран запретили
    live: AtomicU64,     // какое по счёту соединение сейчас главное: у билета оно одно
    wake: tokio::sync::Notify,
    pulses: Mutex<(VecDeque<(u64, Instant)>, u64)>, // номера «я жив» и самый новый из тех, что старше STALE
}

impl Session {
    fn new(key: &[u8]) -> Session {
        Session { cipher: XSalsa20Poly1305::new_from_slice(key).expect("ключ 32 байта"), last_in: Mutex::new(0), out: AtomicU64::new(1),
                  dead: AtomicBool::new(false), live: AtomicU64::new(0), wake: Default::default(), pulses: Mutex::default() }
    }

    fn seal(&self, plain: &[u8]) -> Vec<u8> {
        let mut out = random_bytes(NONCE);
        let body = self.cipher.encrypt(out.as_slice().into(), plain).expect("encrypt");
        out.extend(body);
        out
    }

    fn open(&self, raw: &[u8]) -> Option<Value> {
        if raw.len() < NONCE || raw.len() > MAX_MSG {
            return None;
        }
        let (n, c) = raw.split_at(NONCE);
        let v: Value = serde_json::from_slice(&self.cipher.decrypt(n.into(), c).ok()?).ok()?;
        let i = v.get("i")?.as_i64()?;
        let mut last = lk(&self.last_in);
        if i <= *last {
            return None;
        }
        *last = i;
        Some(v)
    }

    fn kill(&self) {
        self.dead.store(true, Ordering::SeqCst);
        self.wake.notify_waiters();
    }

    /// Соединение номер `n` ещё можно слушать?
    fn alive(&self, n: u64) -> bool {
        !self.dead.load(Ordering::SeqCst) && self.live.load(Ordering::SeqCst) == n
    }

    /// Ждать, пока соединение `n` не закроют. Проверка и по времени: сигнал мог прийти между проверкой и ожиданием.
    async fn ended(&self, n: u64) {
        while self.alive(n) {
            let _ = tokio::time::timeout(Duration::from_millis(500), self.wake.notified()).await;
        }
    }

    fn pulse(&self, now: Instant) -> Vec<u8> {
        lk(&self.pulses).0.push_back((self.out.load(Ordering::Relaxed), now));
        self.message(b'P', &[])
    }

    /// Команду отправили, видя старую картинку? `a` — номер последнего сообщения, которое получил телефон.
    /// Старое приложение его не присылает.
    fn stale(&self, c: &Value, now: Instant) -> bool {
        if c["t"] == "up" {
            return false; // отпустить кнопку можно всегда
        }
        let Some(a) = c["a"].as_u64() else { return false };
        let mut g = lk(&self.pulses);
        while g.0.front().is_some_and(|p| now.saturating_duration_since(p.1) > STALE) {
            g.1 = g.0.pop_front().unwrap().0;
        }
        a < g.1
    }

    fn message(&self, kind: u8, parts: &[&[u8]]) -> Vec<u8> {
        let mut m = Vec::with_capacity(9 + parts.iter().map(|p| p.len()).sum::<usize>());
        m.push(kind);
        m.extend(self.out.fetch_add(1, Ordering::Relaxed).to_be_bytes());
        parts.iter().for_each(|p| m.extend_from_slice(p));
        self.seal(&m)
    }

    fn pack(&self, o: Out, v2: bool) -> Option<Vec<u8>> {
        Some(match o {
            Out::Jpeg(j) if !v2 => self.seal(&j),
            _ if !v2 => return None,
            Out::Jpeg(j) => self.message(b'J', &[&j]),
            Out::Video { n, key, data } => self.message(b'V', &[&[key as u8], &n.to_be_bytes(), &data]),
            Out::Cursor(x, y, on) => self.message(b'C', &[&x.to_be_bytes(), &y.to_be_bytes(), &[on as u8]]),
            Out::State(s) => self.message(b'S', &[s.as_bytes()]),
        })
    }
}

struct Ticket {
    until: Instant,
    dev: String,
    sess: Arc<Session>,
}

#[derive(Default)]
pub struct Tickets(Mutex<HashMap<String, Ticket>>);

impl Tickets {
    fn find(&self, ctx: &Ctx, t: &str) -> Option<Arc<Session>> {
        let (dev, sess) = {
            let mut m = lk(&self.0);
            m.retain(|_, v| v.until > Instant::now());
            m.get(t).map(|v| (v.dev.clone(), v.sess.clone()))?
        };
        // телефон отключили или управление выключили в настройках — билет больше не годится
        (ctx.auth.exists(&ctx.cfg, &dev) && crate::allow::ok(&ctx.cfg, "screen/ws")).then_some(sess)
    }

    /// Телефон отключили (None — все) или экран запретили: билеты не годятся, открытые соединения закрываем сразу.
    pub fn revoke(&self, dev: Option<&str>) {
        lk(&self.0).retain(|_, t| {
            let gone = dev.is_none_or(|d| d == t.dev);
            if gone {
                t.sess.kill();
            }
            !gone
        });
    }
}

pub fn session(ctx: &Ctx, dev: &Value, _: &Value) -> Result<Reply, ApiErr> {
    let (t, key) = (hex::encode(random_bytes(24)), random_bytes(32));
    let mut m = lk(&ctx.tickets.0);
    let now = Instant::now();
    let id = dev["id"].as_str().unwrap_or("");
    m.retain(|_, v| {
        let old = v.dev == id; // экран на телефоне один: новый билет отменяет прежний
        if old {
            v.sess.kill();
        }
        !old && v.until > now
    });
    m.insert(t.clone(), Ticket { until: now + TICKET_TTL, dev: id.into(), sess: Arc::new(Session::new(&key)) });
    Ok(json!({"ticket": t, "key": b64e(&key), "expires_in": TICKET_TTL.as_secs()}).into())
}

pub fn renew(ctx: &Ctx, dev: &Value, b: &Value) -> Result<Reply, ApiErr> {
    let mut m = lk(&ctx.tickets.0);
    match m.get_mut(b["ticket"].as_str().unwrap_or("")) {
        Some(t) if t.dev == dev["id"].as_str().unwrap_or("") && t.until > Instant::now() => {
            t.until = Instant::now() + TICKET_TTL;
            Ok(json!({"ok": true, "expires_in": TICKET_TTL.as_secs()}).into())
        }
        _ => Err(ApiErr::new(404, "Билет устарел. Открой экран заново.")),
    }
}

pub async fn upgrade(State(ctx): State<Arc<Ctx>>, Query(q): Query<HashMap<String, String>>, ws: WebSocketUpgrade) -> Response {
    let t = q.get("t").cloned().unwrap_or_default();
    ws.max_message_size(MAX_MSG).max_frame_size(MAX_MSG).on_upgrade(move |ws| run(ctx, t, ws))
}

async fn close(mut ws: WebSocket, code: u16) {
    let _ = ws.send(Message::Close(Some(CloseFrame { code, reason: "".into() }))).await;
}

/// Зажатые телефоном кнопки мыши: связь оборвалась посреди перетаскивания — отпускаем.
#[derive(Default)]
struct Held(Vec<String>);

impl Held {
    fn note(&mut self, c: &Value) {
        let b = c["b"].as_str().unwrap_or("left");
        match c["t"].as_str() {
            Some("down") if !self.0.iter().any(|x| x == b) => self.0.push(b.into()),
            Some("up") => self.0.retain(|x| x != b),
            _ => {}
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        for b in &self.0 {
            let _ = crate::input::handle(&json!({"t": "up", "b": b}));
        }
    }
}

async fn run(ctx: Arc<Ctx>, t: String, mut ws: WebSocket) {
    let find = || {
        let (ctx, t) = (ctx.clone(), t.clone());
        async move { tokio::task::spawn_blocking(move || ctx.tickets.find(&ctx, &t)).await.ok().flatten() }
    };
    // сначала принять, потом закрыть с кодом: иначе телефон увидит просто обрыв и не возьмёт новый билет
    let Some(sess) = find().await else { return close(ws, 4401).await };
    let hello = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(Ok(m)) = ws.recv().await {
            if let Message::Binary(b) = m {
                // только приветствие: перехваченным движением мыши соединение не открыть
                if let Some(v) = sess.open(&b).filter(|v| v["t"] == "hello") {
                    return Some(v);
                }
            }
        }
        None
    }).await;
    let hello = match hello {
        Ok(Some(h)) => h,
        Ok(None) => return,
        Err(_) => return close(ws, 4401).await,
    };
    // пока ждали приветствия, телефон могли отключить
    if !find().await.is_some_and(|s| Arc::ptr_eq(&s, &sess)) {
        return close(ws, 4401).await;
    }
    let me = sess.live.fetch_add(1, Ordering::SeqCst) + 1; // прежнее соединение этого билета закроется
    sess.wake.notify_waiters();
    let v2 = hello["v"].as_i64() == Some(2);
    let Some((viewer, mut rx)) = HUB.join(v2, hello["h264"] == true, hello["fps"].as_i64(), hello["q"].as_i64()) else { return close(ws, 4429).await };
    let (mut tx, mut inc) = ws.split();

    let send = async {
        let mut pulse = tokio::time::interval(PULSE);
        loop {
            let m = tokio::select! {
                o = rx.recv() => match o {
                    Some(o) => sess.pack(o, v2),
                    None => return,
                },
                _ = pulse.tick() => v2.then(|| sess.pulse(Instant::now())),
            };
            if let Some(m) = m {
                if tx.send(Message::Binary(m.into())).await.is_err() {
                    return;
                }
            }
        }
    };
    let receive = async {
        let mut held = Held::default();
        loop {
            // старое приложение само голос не подаёт — ему ждать можно сколько угодно
            let m = match tokio::time::timeout(if v2 { SILENCE } else { TICKET_TTL * 6 }, inc.next()).await {
                Ok(Some(Ok(m))) => m,
                _ => return,
            };
            let Message::Binary(b) = m else { continue };
            let Some(c) = sess.open(&b) else { continue }; // чужое, повтор — молча пропускаем, связь не рвём
            if !sess.alive(me) {
                return;
            }
            match c["t"].as_str().unwrap_or("") {
                "ack" => viewer.ack(c["n"].as_u64().unwrap_or(0) as u32),
                "idr" => viewer.resync(),
                "fps" => viewer.set_fps(c["v"].as_i64()),
                "hello" | "hb" => {}
                _ if sess.stale(&c, Instant::now()) => {}
                "text" => {
                    let _ = tokio::task::spawn_blocking(move || crate::input::handle(&c)).await; // длинный текст — долго
                }
                _ => {
                    held.note(&c);
                    let _ = crate::input::handle(&c);
                }
            }
        }
    };
    // отдельно от ввода: кадры идут и без касаний, а отключённый телефон не должен видеть экран
    let watch = async {
        loop {
            tokio::time::sleep(RECHECK).await;
            if !find().await.is_some_and(|s| Arc::ptr_eq(&s, &sess)) {
                return;
            }
        }
    };
    tokio::select! { biased; _ = sess.ended(me) => {}, _ = watch => {}, _ = send => {}, _ = receive => {} }
    HUB.leave(&viewer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_rejects_replay_and_foreign() {
        let key = random_bytes(32);
        let (pc, phone) = (Session::new(&key), Session::new(&key));
        let m = phone.seal(json!({"i": 5, "t": "x"}).to_string().as_bytes());
        assert_eq!(pc.open(&m).unwrap()["t"], "x");
        assert!(pc.open(&m).is_none()); // повтор
        assert!(pc.open(&phone.seal(br#"{"i":4}"#)).is_none()); // старый номер
        assert!(pc.open(&phone.seal(br#"{"t":"x"}"#)).is_none()); // без номера
        assert!(pc.open(&Session::new(&random_bytes(32)).seal(br#"{"i":9}"#)).is_none()); // чужой ключ
        assert!(pc.open(b"short").is_none());
        // старому приложению — только JPEG
        assert!(pc.pack(Out::Cursor(1, 2, true), false).is_none());
        assert!(pc.pack(Out::Jpeg(Arc::new(vec![1])), false).is_some());
    }

    #[test]
    fn removed_phone_stops_at_once() {
        let t = Tickets::default();
        let s = Arc::new(Session::new(&random_bytes(32)));
        lk(&t.0).insert("x".into(), Ticket { until: Instant::now() + TICKET_TTL, dev: "a".into(), sess: s.clone() });
        s.live.store(2, Ordering::SeqCst);
        assert!(s.alive(2) && !s.alive(1)); // у билета одно соединение — последнее
        t.revoke(Some("b"));
        assert!(s.alive(2));
        t.revoke(Some("a"));
        assert!(!s.alive(2) && lk(&t.0).is_empty());
    }

    #[test]
    fn held_back_click_is_ignored() {
        let s = Session::new(&random_bytes(32));
        let t = Instant::now();
        s.pulse(t); // номер 1
        s.message(b'V', &[]); // 2
        s.pulse(t + Duration::from_secs(6)); // 3
        let c = |a: u64| json!({"t": "click", "a": a});
        assert!(!s.stale(&c(0), t + Duration::from_secs(7)));
        assert!(s.stale(&c(0), t + Duration::from_secs(9)));
        assert!(!s.stale(&c(2), t + Duration::from_secs(9))); // следующее сообщение ушло всего 3 с назад
        assert!(s.stale(&c(2), t + Duration::from_secs(15)));
        assert!(!s.stale(&json!({"t": "click"}), t + Duration::from_secs(99))); // старое приложение
    }

    #[test]
    fn held_buttons() {
        let mut h = Held::default();
        h.note(&json!({"t": "down", "b": "left"}));
        h.note(&json!({"t": "down"}));
        assert_eq!(h.0, ["left"]);
        h.note(&json!({"t": "up"}));
        assert!(h.0.is_empty());
    }
}

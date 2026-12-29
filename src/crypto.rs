//! Шифрованный канал телефон ↔ ПК (как в Python-версии secure.py, байт в байт).
//!
//! NaCl box: X25519 + XSalsa20-Poly1305. Ответ = nonce(24) + шифротекст (тег Poly1305 в начале, как в NaCl).
//! Повтор перехваченного запроса не сработает: время должно быть свежим, а nonce — новым.
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use crypto_box::aead::{Aead, AeadCore, OsRng};
use crypto_box::{PublicKey, SalsaBox, SecretKey};
use sha2::{Digest, Sha512};

pub const NONCE: usize = 24;
const MAX_SKEW_MS: f64 = 5.0 * 60.0 * 1000.0;
const MAX_AHEAD_MS: f64 = 60.0 * 1000.0;
const START_GRACE_MS: f64 = 2000.0;
const KEEP_S: f64 = 700.0;

pub fn b64e(b: &[u8]) -> String {
    B64.encode(b)
}

pub fn b64d(s: &str) -> Option<Vec<u8>> {
    B64.decode(s.as_bytes()).ok()
}

pub fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// Часы для проверки свежести: как обычные, но назад не идут. Иначе после перевода времени назад снова подошёл бы
/// старый перехваченный запрос. Телефон сверяется с ними же, поэтому свой запрос всегда пройдёт.
pub fn clock_ms() -> f64 {
    static LAST: Mutex<Option<(Instant, f64)>> = Mutex::new(None);
    clock_step(&mut crate::config::lk(&LAST), Instant::now(), now_ms())
}

fn clock_step(last: &mut Option<(Instant, f64)>, mono: Instant, wall: f64) -> f64 {
    let t = last.map_or(wall, |(m, t)| wall.max(t + mono.saturating_duration_since(m).as_secs_f64() * 1000.0));
    *last = Some((mono, t));
    t
}

const FP: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Отпечаток ключа ПК «ABCD-EFGH-JKLM-NPQR» (тот же считает приложение). 80 бит: 40 можно было подобрать за дни.
pub fn fingerprint(pk: &[u8]) -> String {
    let h = Sha512::digest(pk);
    let val = h[..10].iter().fold(0u128, |v, b| (v << 8) | *b as u128);
    let s: String = (0..16).map(|i| FP[((val >> (75 - 5 * i)) & 31) as usize] as char).collect();
    [&s[..4], &s[4..8], &s[8..12], &s[12..]].join("-")
}

#[derive(Debug)]
#[allow(dead_code)] // причина видна в отладочном выводе
pub struct CryptoFail(pub &'static str);

/// Пара ключей ПК. Секретный хранится в config.json (box_sk, base64) — тот же, что у Python-версии.
pub struct Keys {
    sk: SecretKey,
    pub pk: [u8; 32],
    boxes: Mutex<HashMap<[u8; 32], std::sync::Arc<SalsaBox>>>,
}

impl Keys {
    pub fn from_secret(sk_bytes: &[u8]) -> Option<Keys> {
        let arr: [u8; 32] = sk_bytes.try_into().ok()?;
        let sk = SecretKey::from(arr);
        let pk = *sk.public_key().as_bytes();
        Some(Keys { sk, pk, boxes: Mutex::new(HashMap::new()) })
    }

    pub fn generate() -> (Keys, Vec<u8>) {
        let sk = SecretKey::generate(&mut OsRng);
        let raw = sk.to_bytes().to_vec();
        (Keys::from_secret(&raw).unwrap(), raw)
    }

    /// Ещё один ключ из секретного: свой для каждого дела, по нему секретный не восстановить.
    pub fn derive(&self, what: &[u8]) -> [u8; 32] {
        let mut h = Sha512::new();
        h.update(what);
        h.update(self.sk.to_bytes());
        h.finalize()[..32].try_into().unwrap()
    }

    /// Готовый box для ключа телефона (X25519 не считаем каждый раз).
    pub fn boxed(&self, phone_pk: &[u8]) -> Option<std::sync::Arc<SalsaBox>> {
        let key: [u8; 32] = phone_pk.try_into().ok()?;
        let mut m = self.boxes.lock().unwrap();
        if let Some(b) = m.get(&key) {
            return Some(b.clone());
        }
        if m.len() > 64 {
            m.clear();
        }
        let b = std::sync::Arc::new(SalsaBox::new(&PublicKey::from(key), &self.sk));
        m.insert(key, b.clone());
        Some(b)
    }
}

pub fn decrypt(b: &SalsaBox, nonce: &[u8], cipher: &[u8]) -> Result<Vec<u8>, CryptoFail> {
    if nonce.len() != NONCE {
        return Err(CryptoFail("nonce"));
    }
    b.decrypt(nonce.into(), cipher).map_err(|_| CryptoFail("decrypt"))
}

/// nonce(24) + шифротекст — как Box.encrypt в PyNaCl.
pub fn encrypt(b: &SalsaBox, plain: &[u8]) -> Vec<u8> {
    let nonce = SalsaBox::generate_nonce(&mut OsRng);
    let mut out = nonce.to_vec();
    out.extend(b.encrypt(&nonce, plain).expect("encrypt"));
    out
}

/// Ответ JSON: "J" + {"s": код, "r": результат, "q": nonce запроса}.
pub fn seal_json(b: &SalsaBox, status: u16, result: &serde_json::Value, req_nonce: &str) -> Vec<u8> {
    let body = serde_json::json!({"s": status, "r": result, "q": req_nonce});
    let mut data = b"J".to_vec();
    data.extend(serde_json::to_vec(&body).unwrap());
    encrypt(b, &data)
}

/// Ответ байтами: "B" + nonce запроса (24) + данные.
pub fn seal_bytes(b: &SalsaBox, data: &[u8], req_nonce: &str) -> Vec<u8> {
    let q = b64d(req_nonce).filter(|v| v.len() == NONCE).unwrap_or_else(|| vec![0; NONCE]);
    let mut plain = Vec::with_capacity(1 + NONCE + data.len());
    plain.push(b'B');
    plain.extend(q);
    plain.extend_from_slice(data);
    encrypt(b, &plain)
}

/// Каждый nonce — один раз; запросы старше 5 минут, «из будущего» больше чем на минуту
/// и подписанные до запуска сервера — не принимаются.
pub struct ReplayGuard {
    inner: Mutex<Replay>,
    start: Instant,
    per_host: usize,
}

struct Replay {
    seen: HashMap<Vec<u8>, String>,
    order: VecDeque<(Instant, Vec<u8>)>,
    hosts: HashMap<String, usize>,
}

impl ReplayGuard {
    pub fn new(per_host: usize) -> Self {
        ReplayGuard {
            inner: Mutex::new(Replay { seen: HashMap::new(), order: VecDeque::new(), hosts: HashMap::new() }),
            start: Instant::now(),
            per_host,
        }
    }

    pub fn check(&self, nonce: &[u8], ts_ms: Option<f64>, host: &str) -> Result<(), CryptoFail> {
        let now = clock_ms();
        let started = now - self.start.elapsed().as_secs_f64() * 1000.0 - START_GRACE_MS;
        let ts = ts_ms.ok_or(CryptoFail("stale"))?;
        if !(now - MAX_SKEW_MS <= ts && ts <= now + MAX_AHEAD_MS) || ts < started {
            return Err(CryptoFail("stale"));
        }
        let mut r = self.inner.lock().unwrap();
        let mono = Instant::now();
        while let Some((t, _)) = r.order.front() {
            if mono.duration_since(*t).as_secs_f64() <= KEEP_S {
                break;
            }
            let (_, n) = r.order.pop_front().unwrap();
            if let Some(h) = r.seen.remove(&n) {
                if let Some(c) = r.hosts.get_mut(&h) {
                    *c -= 1;
                    if *c == 0 {
                        r.hosts.remove(&h);
                    }
                }
            }
        }
        if r.seen.contains_key(nonce) {
            return Err(CryptoFail("replay"));
        }
        if self.per_host > 0 && r.hosts.get(host).copied().unwrap_or(0) >= self.per_host {
            return Err(CryptoFail("busy"));
        }
        r.seen.insert(nonce.to_vec(), host.to_string());
        r.order.push_back((mono, nonce.to_vec()));
        *r.hosts.entry(host.to_string()).or_insert(0) += 1;
        Ok(())
    }
}

/// Время не сошлось, а запрос — свой: новое приложение («c»: 1) поймёт зашифрованный ответ с часами ПК.
fn later(e: CryptoFail, msg: &serde_json::Value) -> CryptoFail {
    if e.0 == "stale" && msg["c"] == 1 { CryptoFail("clock") } else { e }
}

/// Расшифровать обычный запрос: внутри JSON {"ts", "p", "b"}.
pub fn open_request(b: &SalsaBox, nonce_b64: &str, cipher_b64: &str, replay: &ReplayGuard, host: &str)
                    -> Result<serde_json::Value, CryptoFail> {
    let nonce = b64d(nonce_b64).ok_or(CryptoFail("nonce"))?;
    let cipher = b64d(cipher_b64).ok_or(CryptoFail("decrypt"))?;
    let plain = decrypt(b, &nonce, &cipher)?;
    let msg: serde_json::Value = serde_json::from_slice(&plain).map_err(|_| CryptoFail("decrypt"))?;
    if !msg.is_object() || !msg.get("p").map(|p| p.is_string()).unwrap_or(false) {
        return Err(CryptoFail("format"));
    }
    replay.check(&nonce, msg.get("ts").and_then(|t| t.as_f64()), host).map_err(|e| later(e, &msg))?;
    Ok(msg)
}

/// Двоичный запрос (кусок файла): nonce(24) + шифр; внутри 2 байта длины + JSON-заголовок + данные.
pub fn open_request_bin(b: &SalsaBox, raw: &[u8], replay: &ReplayGuard, host: &str)
                        -> Result<(serde_json::Value, Vec<u8>, String), CryptoFail> {
    if raw.len() < NONCE {
        return Err(CryptoFail("nonce"));
    }
    let (nonce, cipher) = raw.split_at(NONCE);
    let plain = decrypt(b, nonce, cipher)?;
    if plain.len() < 2 {
        return Err(CryptoFail("decrypt"));
    }
    let n = u16::from_be_bytes([plain[0], plain[1]]) as usize;
    if plain.len() < 2 + n {
        return Err(CryptoFail("decrypt"));
    }
    let msg: serde_json::Value = serde_json::from_slice(&plain[2..2 + n]).map_err(|_| CryptoFail("decrypt"))?;
    if !msg.is_object() || !msg.get("p").map(|p| p.is_string()).unwrap_or(false) {
        return Err(CryptoFail("format"));
    }
    replay.check(nonce, msg.get("ts").and_then(|t| t.as_f64()), host).map_err(|e| later(e, &msg))?;
    Ok((msg, plain[2 + n..].to_vec(), b64e(nonce)))
}

pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut v = vec![0u8; n];
    getrandom::getrandom(&mut v).expect("random");
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_replay() {
        let (pc, _) = Keys::generate();
        let (phone, _) = Keys::generate();
        let to_pc = pc.boxed(&phone.pk).unwrap();
        let to_phone = phone.boxed(&pc.pk).unwrap();
        let msg = serde_json::json!({"ts": now_ms(), "p": "status", "b": {}});
        let sealed = encrypt(&to_phone, msg.to_string().as_bytes());
        let (n, c) = sealed.split_at(NONCE);
        let g = ReplayGuard::new(0);
        assert!(open_request(&to_pc, &b64e(n), &b64e(c), &g, "h").is_ok());
        assert!(matches!(open_request(&to_pc, &b64e(n), &b64e(c), &g, "h"), Err(CryptoFail("replay"))));
        // испорченный шифротекст
        let mut bad = c.to_vec();
        bad[5] ^= 1;
        assert!(open_request(&to_pc, &b64e(n), &b64e(&bad), &g, "h").is_err());
    }

    #[test]
    fn stale_and_future() {
        let g = ReplayGuard::new(0);
        assert!(g.check(&[1; 24], Some(now_ms() - 6.0 * 60_000.0), "h").is_err());
        assert!(g.check(&[2; 24], Some(now_ms() + 2.0 * 60_000.0), "h").is_err());
        assert!(g.check(&[3; 24], None, "h").is_err());
        assert!(g.check(&[4; 24], Some(now_ms()), "h").is_ok());
    }

    #[test]
    fn clock_never_goes_back() {
        let (t, mut last) = (Instant::now(), None);
        let s = |n| t + std::time::Duration::from_secs(n);
        assert_eq!(clock_step(&mut last, t, 1000.0), 1000.0);
        assert_eq!(clock_step(&mut last, s(1), 9_000_000.0), 9_000_000.0); // часы поправили вперёд
        assert_eq!(clock_step(&mut last, s(3), 5000.0), 9_002_000.0); // назад — не идём
    }

    #[test]
    fn fingerprint_is_the_same_as_in_the_app() {
        assert_eq!(fingerprint(&[7; 32]), "F8YV-V9Z7-R8T8-EAFK");
    }

    #[test]
    fn stale_request_from_new_app_gets_the_clock() {
        let (pc, _) = Keys::generate();
        let (phone, _) = Keys::generate();
        let g = ReplayGuard::new(0);
        for (c, want) in [(1, "clock"), (0, "stale")] {
            let msg = serde_json::json!({"ts": 5, "p": "status", "c": c});
            let raw = encrypt(&phone.boxed(&pc.pk).unwrap(), msg.to_string().as_bytes());
            let r = open_request(&pc.boxed(&phone.pk).unwrap(), &b64e(&raw[..NONCE]), &b64e(&raw[NONCE..]), &g, "h");
            assert_eq!(r.unwrap_err().0, want);
        }
    }

    #[test]
    fn per_host_limit() {
        let g = ReplayGuard::new(2);
        assert!(g.check(&[1; 24], Some(now_ms()), "a").is_ok());
        assert!(g.check(&[2; 24], Some(now_ms()), "a").is_ok());
        assert!(g.check(&[3; 24], Some(now_ms()), "a").is_err());
        assert!(g.check(&[4; 24], Some(now_ms()), "b").is_ok());
    }
}

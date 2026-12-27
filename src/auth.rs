//! Подключённые телефоны, код подключения (6 знаков, 30 с, одноразовый), пароль (PBKDF2).
//! Логика и формат в config.json — как у Python-версии (auth.py).
use crate::config::lk;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::config::{Config, save};
use crate::crypto::{b64e, random_bytes};

const PAIR_CODE_TTL: Duration = Duration::from_secs(30);
const PAIR_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const PAIR_LOCKOUT: Duration = Duration::from_secs(5 * 60);
const LOGIN_LOCKOUT: Duration = Duration::from_secs(15 * 60);
const MAX_FAILS: u32 = 5;
const LOGIN_FAILS_ALL: usize = 30; // неверных паролей со всех адресов за LOGIN_LOCKOUT: дальше вход только по QR
const PBKDF2_ITER: u32 = 200_000;

/// Неверные попытки отдельно для каждого адреса в сети.
struct Limiter {
    lock: Duration,
    fails: HashMap<String, u32>,
    until: HashMap<String, Instant>,
}

impl Limiter {
    fn new(lock: Duration) -> Self {
        Limiter { lock, fails: HashMap::new(), until: HashMap::new() }
    }
    fn locked_for(&self, host: &str) -> u64 {
        self.until.get(host).map(|u| u.saturating_duration_since(Instant::now()).as_secs()).unwrap_or(0)
    }
    fn any_locked(&self) -> u64 {
        let now = Instant::now();
        self.until.values().map(|u| u.saturating_duration_since(now).as_secs()).max().unwrap_or(0)
    }
    fn fail(&mut self, host: &str) {
        let n = self.fails.get(host).copied().unwrap_or(0) + 1;
        if n >= MAX_FAILS {
            self.fails.remove(host);
            self.until.insert(host.into(), Instant::now() + self.lock);
        } else {
            self.fails.insert(host.into(), n);
        }
        if self.fails.len() > 1000 {
            self.fails.clear();
        }
        if self.until.len() > 1000 {
            let now = Instant::now();
            self.until.retain(|_, u| *u > now);
        }
    }
    fn ok(&mut self, host: &str) {
        self.fails.remove(host);
    }
    fn reset(&mut self) {
        self.fails.clear();
        self.until.clear();
    }
}

pub fn hash_password(password: &str, salt_hex: &str) -> String {
    let salt = hex::decode(salt_hex).unwrap_or_default();
    let mut out = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), &salt, PBKDF2_ITER, &mut out);
    hex::encode(out)
}

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub enum PairErr {
    Locked(u64),
    Wrong,
}

struct Pairing {
    code: Option<String>,
    expires: Instant,
    pair_limit: Limiter,
    login_limit: Limiter,
    login_fails: VecDeque<Instant>, // со всех адресов сразу: перебор с многих адресов предел на адрес не остановит
}

/// Сколько секунд ещё закрыт вход по паролю для всех.
fn all_locked(fails: &mut VecDeque<Instant>, now: Instant) -> u64 {
    while fails.front().is_some_and(|t| now.saturating_duration_since(*t) >= LOGIN_LOCKOUT) {
        fails.pop_front();
    }
    if fails.len() < LOGIN_FAILS_ALL {
        return 0;
    }
    (LOGIN_LOCKOUT - now.saturating_duration_since(fails[0])).as_secs().max(1)
}

pub struct Auth {
    pair: Mutex<Pairing>,
    // попытки входа по паролю — строго по одной: проверка лимита, PBKDF2 и учёт ошибки
    // идут без «окна», в которое пролезли бы десятки параллельных попыток
    login_gate: Mutex<()>,
}

fn unix() -> i64 {
    (crate::crypto::now_ms() / 1000.0) as i64
}

impl Auth {
    pub fn new(cfg: &Config) -> Auth {
        // старые устройства без ключа шифрованный канал не умеют — им нужно подключиться заново
        let mut v = lk(&cfg.v);
        let before = v.get("devices").and_then(|d| d.as_array()).map(|a| a.len()).unwrap_or(0);
        let kept: Vec<Value> = v.get("devices").and_then(|d| d.as_array()).cloned().unwrap_or_default()
            .into_iter().filter(|d| d.get("pk").and_then(|p| p.as_str()).is_some()).collect();
        let removed_token = v.remove("token").is_some();
        if kept.len() != before || removed_token {
            v.insert("devices".into(), Value::Array(kept));
            save(v);
        }
        Auth {
            pair: Mutex::new(Pairing {
                code: None,
                expires: Instant::now(),
                pair_limit: Limiter::new(PAIR_LOCKOUT),
                login_limit: Limiter::new(LOGIN_LOCKOUT),
                login_fails: VecDeque::new(),
            }),
            login_gate: Mutex::new(()),
        }
    }

    // ---------------- устройства ----------------
    pub fn new_device(&self, cfg: &Config, name: &str, pk: &[u8]) -> String {
        let pk_b64 = b64e(pk);
        let name: String = name.trim().chars().take(40).collect();
        let id = hex::encode(random_bytes(6));
        let rec = json!({"id": id, "name": if name.is_empty() { "Телефон".to_string() } else { name },
                         "pk": pk_b64, "added": unix(), "last_seen": unix()});
        let mut v = lk(&cfg.v);
        let mut list: Vec<Value> = v.get("devices").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        list.retain(|d| d.get("pk").and_then(|p| p.as_str()) != Some(pk_b64.as_str())); // тот же телефон заново
        let name = rec["name"].as_str().unwrap_or("").to_string();
        list.push(rec);
        v.insert("devices".into(), Value::Array(list));
        let tell = v.get("notify_new_device").and_then(|x| x.as_bool()).unwrap_or(true);
        save(v);
        if tell {
            crate::tray::notify(&crate::lang::tr("Подключился новый телефон: {0}", &[&name]));
        }
        id
    }

    /// Запись устройства по id. Номер идёт по сети открыто, поэтому сам по себе ещё ничего не доказывает.
    pub fn device(&self, cfg: &Config, dev_id: &str) -> Option<Value> {
        lk(&cfg.v).get("devices")?.as_array()?.iter().find(|d| d.get("id").and_then(|x| x.as_str()) == Some(dev_id)).cloned()
    }

    /// «Был на связи» — только после расшифровки запроса; на диск не чаще раза в минуту.
    pub fn seen(&self, cfg: &Config, dev: &Value) {
        let now = unix();
        if (0..=60).contains(&(now - dev["last_seen"].as_i64().unwrap_or(0))) {
            return;
        }
        let mut v = lk(&cfg.v);
        let d = v.get_mut("devices").and_then(|l| l.as_array_mut()).and_then(|l| l.iter_mut().find(|d| d["id"] == dev["id"]));
        if let Some(d) = d {
            d["last_seen"] = json!(now);
            save(v);
        }
    }

    /// Номер телефона для связи не из дома (remote.rs).
    pub fn set_iroh(&self, cfg: &Config, dev: &Value, id: &str) {
        let mut v = lk(&cfg.v);
        let d = v.get_mut("devices").and_then(|l| l.as_array_mut()).and_then(|l| l.iter_mut().find(|d| d["id"] == dev["id"]));
        if let Some(d) = d && d["iroh"] != id {
            d["iroh"] = json!(id);
            save(v);
        }
    }

    pub fn has_iroh(&self, cfg: &Config, id: &str) -> bool {
        lk(&cfg.v).get("devices").and_then(|d| d.as_array()).is_some_and(|l| l.iter().any(|d| d["iroh"] == id))
    }

    /// Телефон ещё подключён к ПК?
    pub fn exists(&self, cfg: &Config, dev_id: &str) -> bool {
        lk(&cfg.v).get("devices").and_then(|d| d.as_array())
            .is_some_and(|l| l.iter().any(|d| d.get("id").and_then(|x| x.as_str()) == Some(dev_id)))
    }

    pub fn devices(&self, cfg: &Config) -> Vec<Value> {
        let v = lk(&cfg.v);
        v.get("devices").and_then(|d| d.as_array()).cloned().unwrap_or_default().into_iter()
            .map(|d| json!({"id": d.get("id"), "name": d.get("name"), "added": d.get("added"), "last_seen": d.get("last_seen")}))
            .collect()
    }

    pub fn remove_device(&self, cfg: &Config, dev_id: &str) -> bool {
        let mut v = lk(&cfg.v);
        let mut list: Vec<Value> = v.get("devices").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        let before = list.len();
        list.retain(|d| d.get("id").and_then(|x| x.as_str()) != Some(dev_id));
        let changed = list.len() != before;
        if changed {
            v.insert("devices".into(), Value::Array(list));
            save(v);
        }
        changed
    }

    pub fn remove_all(&self, cfg: &Config) {
        let mut v = lk(&cfg.v);
        v.insert("devices".into(), json!([]));
        save(v);
        lk(&self.pair).code = None;
    }

    // ---------------- код подключения ----------------
    pub fn pair_code(&self, renew: bool) -> (String, u64) {
        let mut p = lk(&self.pair);
        let now = Instant::now();
        if renew || p.code.is_none() || now >= p.expires {
            let rnd = random_bytes(6);
            p.code = Some(rnd.iter().map(|b| PAIR_ALPHABET[(*b as usize) % PAIR_ALPHABET.len()] as char).collect());
            p.expires = now + PAIR_CODE_TTL;
        }
        (p.code.clone().unwrap(), p.expires.saturating_duration_since(now).as_secs())
    }

    pub fn pair_locked_for(&self, host: Option<&str>) -> u64 {
        let p = lk(&self.pair);
        match host {
            None => p.pair_limit.any_locked(),
            Some(h) => p.pair_limit.locked_for(h),
        }
    }

    pub fn pair(&self, cfg: &Config, code: &str, name: &str, host: &str, pk: &[u8]) -> Result<String, PairErr> {
        let code: String = code.trim().to_uppercase().replace([' ', '-'], "");
        {
            let mut p = lk(&self.pair);
            let left = p.pair_limit.locked_for(host);
            if left > 0 {
                return Err(PairErr::Locked(left));
            }
            let ok = match &p.code {
                Some(c) => Instant::now() < p.expires && ct_eq(code.as_bytes(), c.as_bytes()),
                None => false,
            };
            if !ok {
                p.pair_limit.fail(host);
                return Err(PairErr::Wrong);
            }
            p.pair_limit.ok(host);
            p.code = None; // одноразовый
        }
        Ok(self.new_device(cfg, name, pk))
    }

    // ---------------- пароль ----------------
    pub fn has_password(&self, cfg: &Config) -> bool {
        lk(&cfg.v).get("password").and_then(|p| p.get("hash")).and_then(|h| h.as_str()).is_some_and(|h| !h.is_empty())
    }

    pub fn set_password(&self, cfg: &Config, password: Option<&str>) {
        let mut v = lk(&cfg.v);
        match password {
            Some(pw) if !pw.is_empty() => {
                let salt = hex::encode(random_bytes(16));
                let h = hash_password(pw, &salt);
                v.insert("password".into(), json!({"salt": salt, "hash": h, "iter": PBKDF2_ITER}));
            }
            _ => {
                v.remove("password");
            }
        }
        save(v);
        let mut p = lk(&self.pair);
        p.login_limit.reset();
        p.login_fails.clear();
    }

    pub fn login(&self, cfg: &Config, password: &str, name: &str, host: &str, pk: &[u8]) -> Result<String, PairErr> {
        let _gate = lk(&self.login_gate);
        {
            let mut p = lk(&self.pair);
            let left = p.login_limit.locked_for(host).max(all_locked(&mut p.login_fails, Instant::now()));
            if left > 0 {
                return Err(PairErr::Locked(left));
            }
        }
        let stored = lk(&cfg.v).get("password").cloned();
        // PBKDF2 ~0.1 с — без замка настроек (под login_gate)
        let ok = match stored {
            Some(s) => {
                let salt = s.get("salt").and_then(|x| x.as_str()).unwrap_or("");
                let want = s.get("hash").and_then(|x| x.as_str()).unwrap_or("");
                !want.is_empty() && ct_eq(hash_password(password, salt).as_bytes(), want.as_bytes())
            }
            None => false,
        };
        {
            let mut p = lk(&self.pair);
            if !ok {
                p.login_limit.fail(host);
                p.login_fails.push_back(Instant::now());
                return Err(PairErr::Wrong);
            }
            p.login_limit.ok(host);
        }
        Ok(self.new_device(cfg, name, pk))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_limit_for_all_hosts() {
        let t = Instant::now();
        let mut f: VecDeque<Instant> = (1..LOGIN_FAILS_ALL).map(|_| t).collect();
        assert_eq!(all_locked(&mut f, t), 0);
        f.push_back(t);
        assert_eq!(all_locked(&mut f, t), LOGIN_LOCKOUT.as_secs());
        assert_eq!(all_locked(&mut f, t + LOGIN_LOCKOUT), 0); // срок вышел — старые ошибки забыты
        assert!(f.is_empty());
    }
}

//! История датчиков за сутки — для графиков (как history.py, тот же history.json).
//! Замер раз в 10 с; телефону — не больше 360 точек (температуры — максимум за отрезок, чтобы пики не терялись).
use crate::config::lk;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};

const STEP_S: i64 = 10;
const KEEP: usize = (24 * 3600 / STEP_S) as usize;
const MAX_POINTS: usize = 360;
const RANGES: [i64; 4] = [600, 3600, 6 * 3600, 24 * 3600];
const SAVE_EVERY: u32 = 90; // замеров (~15 мин): файл за сутки — полмегабайта, чаще писать незачем

#[derive(Clone)]
struct Point {
    t: i64,
    v: [Option<f64>; 6], // cpu°, gpu°, cpu%, gpu%, cpu МГц, gpu МГц
    cpu_hot: bool,
    gpu_hot: bool,
}

struct Hist {
    points: VecDeque<Point>,
    games: VecDeque<(i64, i64, String)>, // начало, конец, имя
}

static H: Mutex<Hist> = Mutex::new(Hist { points: VecDeque::new(), games: VecDeque::new() });

fn now() -> i64 {
    (crate::crypto::now_ms() / 1000.0) as i64
}

fn path() -> std::path::PathBuf {
    crate::config::data_dir().join("history.json")
}

fn sample() {
    let s = crate::sensors::snapshot(false);
    let (mhz, limit) = crate::sensors::cpu_clock();
    let f = |v: &Value| v.as_f64();
    let cpu_t = f(&s["cpu"]["temp"]);
    // ЦП «урезан от перегрева»: Windows ограничила частоту, а температура высокая
    let cpu_hot = limit.is_some_and(|l| l < 95.0) && cpu_t.unwrap_or(0.0) >= 90.0;
    let p = Point {
        t: now(),
        v: [cpu_t, f(&s["gpu"]["temp"]), f(&s["cpu"]["load"]), f(&s["gpu"]["load"]), mhz, f(&s["gpu"]["clock_mhz"])],
        cpu_hot,
        gpu_hot: s["gpu"]["thermal"].as_bool().unwrap_or(false),
    };
    let game = crate::steam::game_name();
    let mut h = lk(&H);
    let t = p.t;
    h.points.push_back(p);
    while h.points.len() > KEEP {
        h.points.pop_front();
    }
    if let Some(g) = game {
        match h.games.back_mut() {
            Some(last) if last.2 == g && t - last.1 <= 3 * STEP_S => last.1 = t,
            _ => {
                h.games.push_back((t, t, g));
                if h.games.len() > 200 {
                    h.games.pop_front();
                }
            }
        }
    }
}

/// На диск — чтобы история пережила перезапуск Nyx и выключение ПК.
static WRITE: Mutex<()> = Mutex::new(());

pub fn save() {
    let _w = lk(&WRITE); // поток истории и выход программы не пишут файл одновременно
    let data = {
        let h = lk(&H);
        let pts: Vec<Value> = h.points.iter()
            .map(|p| json!([p.t, p.v[0], p.v[1], p.v[2], p.v[3], p.v[4], p.v[5], p.cpu_hot, p.gpu_hot])).collect();
        let games: Vec<Value> = h.games.iter().map(|g| json!([g.0, g.1, g.2])).collect();
        json!({"points": pts, "games": games})
    };
    let tmp = path().with_extension("json.tmp");
    if std::fs::write(&tmp, data.to_string()).is_ok() {
        let _ = std::fs::rename(&tmp, path());
    }
}

fn load() {
    let Ok(b) = std::fs::read(path()) else { return };
    let Ok(data) = serde_json::from_slice::<Value>(&b) else { return };
    let since = now() - 24 * 3600;
    let mut h = lk(&H);
    for p in data["points"].as_array().into_iter().flatten() {
        let Some(a) = p.as_array().filter(|a| a.len() == 9) else { continue };
        let Some(t) = a[0].as_f64().map(|t| t as i64).filter(|t| *t >= since) else { continue };
        let mut v = [None; 6];
        for (i, x) in v.iter_mut().enumerate() {
            *x = a[i + 1].as_f64();
        }
        h.points.push_back(Point { t, v, cpu_hot: a[7].as_bool().unwrap_or(false), gpu_hot: a[8].as_bool().unwrap_or(false) });
    }
    while h.points.len() > KEEP {
        h.points.pop_front();
    }
    for g in data["games"].as_array().into_iter().flatten() {
        let Some(a) = g.as_array().filter(|a| a.len() == 3) else { continue };
        if let (Some(s), Some(e), Some(n)) = (a[0].as_f64(), a[1].as_f64(), a[2].as_str()) {
            if e as i64 >= since {
                h.games.push_back((s as i64, e as i64, n.to_string()));
            }
        }
    }
    while h.games.len() > 200 {
        h.games.pop_front();
    }
}

pub fn start() {
    load();
    std::thread::Builder::new().name("nyx-history".into()).spawn(|| {
        // «прогреть» датчики: первая загрузка ЦП всегда 0, а сам прогрев — полсекунды, телефон его ждать не должен
        let _ = std::panic::catch_unwind(|| crate::sensors::snapshot(false));
        let mut n = 0u32;
        loop {
            // датчик может упасть (драйвер) — поток истории не должен умереть
            let _ = std::panic::catch_unwind(sample);
            if n % 181 == 0 {
                let _ = std::panic::catch_unwind(|| crate::files::UPLOADS.tidy()); // при старте и раз в полчаса
            }
            n += 1;
            if n % SAVE_EVERY == 0 {
                save();
            }
            std::thread::sleep(Duration::from_secs(STEP_S as u64));
        }
    }).ok();
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn agg(vals: impl Iterator<Item = Option<f64>>, how: u8) -> Option<f64> {
    let nums: Vec<f64> = vals.flatten().collect();
    if nums.is_empty() {
        return None;
    }
    let v = match how {
        b'x' => nums.iter().cloned().fold(f64::MIN, f64::max),
        b'n' => nums.iter().cloned().fold(f64::MAX, f64::min),
        _ => nums.iter().sum::<f64>() / nums.len() as f64,
    };
    Some(round1(v))
}

/// Сколько раз начинался сброс частоты (переход «нет → да»).
fn events(flags: impl Iterator<Item = bool>) -> u32 {
    let (mut n, mut prev) = (0, false);
    for f in flags {
        if f && !prev {
            n += 1;
        }
        prev = f;
    }
    n
}

/// Сколько секунд играли в dir начиная с from.
fn played(games: &VecDeque<(i64, i64, String)>, dir: &str, from: i64) -> i64 {
    games.iter().filter(|g| g.2 == dir).map(|g| (g.1 - g.0.max(from)).max(0)).sum()
}

/// Когда на этом ПК начался сегодняшний день.
fn midnight() -> i64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    now() - (t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64)
}

/// Игра, которая идёт прямо сейчас: {id, name, mins, today, total}; today и total — тоже минуты, total без этого раза (null — Steam не сказал).
/// По последнему замеру — процессы заново не перебираем.
pub fn game_now() -> Value {
    let (since, dir, today) = {
        let h = lk(&H);
        let Some((since, _, dir)) = h.games.back().filter(|g| now() - g.1 <= 2 * STEP_S + 5).cloned() else { return Value::Null };
        let today = played(&h.games, &dir, midnight());
        (since, dir, today)
    };
    let (id, name) = crate::steam::by_folder(&dir).unwrap_or((Value::Null, json!(dir)));
    let total = id.as_u64().and_then(crate::steam::playtime);
    json!({"id": id, "name": name, "mins": (now() - since).max(0) / 60, "today": today / 60, "total": total})
}

pub fn get(range_s: i64) -> Value {
    let range_s = if RANGES.contains(&range_s) { range_s } else { 600 };
    let since = now() - range_s;
    let (pts, games): (Vec<Point>, Vec<Value>) = {
        let h = lk(&H);
        (h.points.iter().filter(|p| p.t >= since).cloned().collect(),
         h.games.iter().filter(|g| g.1 >= since).map(|g| json!([g.0, g.1, g.2])).collect())
    };
    let throttle = json!({"cpu": events(pts.iter().map(|p| p.cpu_hot)), "gpu": events(pts.iter().map(|p| p.gpu_hot))});
    let k = pts.len().div_ceil(MAX_POINTS).max(1);
    let mut cols: [Vec<Value>; 7] = Default::default();
    for b in pts.chunks(k) {
        cols[0].push(json!(b[b.len() - 1].t));
        for (j, how) in [(0, b'x'), (1, b'x'), (2, b'a'), (3, b'a'), (4, b'n'), (5, b'n')] {
            cols[j + 1].push(json!(agg(b.iter().map(|p| p.v[j]), how)));
        }
    }
    let [t, cpu, gpu, cl, gl, cc, gc] = cols;
    json!({"t": t, "cpu": cpu, "gpu": gpu, "cpu_load": cl, "gpu_load": gl, "cpu_clock": cc, "gpu_clock": gc,
           "step": STEP_S * k as i64, "range": range_s, "games": games, "throttle": throttle})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn today_counts_only_after_midnight() {
        let g: VecDeque<(i64, i64, String)> = [(0, 50, "a"), (90, 130, "a"), (140, 150, "b"), (200, 230, "a")].map(|(x, y, n)| (x, y, n.to_string())).into();
        assert_eq!(played(&g, "a", 100), 60);
    }
}

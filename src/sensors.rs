//! Датчики ПК без прав администратора (как sensors.py):
//!  * процессор — PDH «Thermal Zone Information» (температура), «Processor Information» (частота, лимит);
//!  * видеокарта NVIDIA — NVML (идёт с драйвером);
//!  * нагрузка, память, диск, аптайм — sysinfo.
//! Недоступный датчик → null, приложение покажет «—».
use crate::config::lk;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

// ---------------------------------------------------------------- PDH (pdh.dll)
#[allow(non_snake_case)]
mod pdh {
    pub type Handle = isize;
    pub const FMT_DOUBLE: u32 = 0x0000_0200;
    pub const MORE_DATA: u32 = 0x8000_07D2;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct FmtValue {
        pub status: u32,
        pub _pad: u32,
        pub value: f64,
    }

    #[repr(C)]
    pub struct FmtItem {
        pub name: *const u16,
        pub value: FmtValue,
    }

    #[link(name = "pdh")]
    unsafe extern "system" {
        pub fn PdhOpenQueryW(src: *const u16, user: usize, q: *mut Handle) -> u32;
        pub fn PdhAddEnglishCounterW(q: Handle, path: *const u16, user: usize, c: *mut Handle) -> u32;
        pub fn PdhCollectQueryData(q: Handle) -> u32;
        pub fn PdhCloseQuery(q: Handle) -> u32;
        pub fn PdhGetFormattedCounterValue(c: Handle, fmt: u32, typ: *mut u32, v: *mut FmtValue) -> u32;
        pub fn PdhGetFormattedCounterArrayW(c: Handle, fmt: u32, size: *mut u32, count: *mut u32, items: *mut u8) -> u32;
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Запрос PDH, открытый один раз (каждое чтение — быстрое).
pub(crate) struct Query {
    q: pdh::Handle,
    counters: Vec<pdh::Handle>,
}

// дескрипторы PDH можно использовать из любого потока (мы держим их под Mutex)
unsafe impl Send for Query {}

impl Query {
    pub(crate) fn open(paths: &[&str]) -> Option<Query> {
        unsafe {
            let mut q: pdh::Handle = 0;
            if pdh::PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
                return None;
            }
            let mut counters = vec![];
            for p in paths {
                let mut c: pdh::Handle = 0;
                if pdh::PdhAddEnglishCounterW(q, wide(p).as_ptr(), 0, &mut c) != 0 {
                    pdh::PdhCloseQuery(q);
                    return None;
                }
                counters.push(c);
            }
            pdh::PdhCollectQueryData(q);
            Some(Query { q, counters })
        }
    }

    pub(crate) fn collect(&self) -> bool {
        unsafe { pdh::PdhCollectQueryData(self.q) == 0 }
    }

    fn value(&self, i: usize) -> Option<f64> {
        let mut v = pdh::FmtValue::default();
        let st = unsafe { pdh::PdhGetFormattedCounterValue(self.counters[i], pdh::FMT_DOUBLE, std::ptr::null_mut(), &mut v) };
        (st == 0 && (v.status == 0 || v.status == 1)).then_some(v.value)
    }

    /// Все экземпляры счётчика (тепловые зоны).
    fn array(&self, i: usize) -> Vec<f64> {
        self.array_named(i).into_iter().map(|x| x.1).collect()
    }

    /// Экземпляры счётчика с именами (например, «pid_1234_..._engtype_3D»).
    pub(crate) fn array_named(&self, i: usize) -> Vec<(String, f64)> {
        unsafe {
            let (mut size, mut count) = (0u32, 0u32);
            let st = pdh::PdhGetFormattedCounterArrayW(self.counters[i], pdh::FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut());
            if st != pdh::MORE_DATA || size == 0 {
                return vec![];
            }
            // буфер выровнен под 8 байт (внутри f64)
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let p = buf.as_mut_ptr() as *mut u8;
            if pdh::PdhGetFormattedCounterArrayW(self.counters[i], pdh::FMT_DOUBLE, &mut size, &mut count, p) != 0 {
                return vec![];
            }
            let items = std::slice::from_raw_parts(p as *const pdh::FmtItem, count as usize);
            items.iter().filter(|it| it.value.status == 0 || it.value.status == 1).map(|it| {
                let mut name = String::new();
                if !it.name.is_null() {
                    let mut n = 0;
                    while n < 512 && *it.name.add(n) != 0 {
                        n += 1;
                    }
                    name = String::from_utf16_lossy(std::slice::from_raw_parts(it.name, n));
                }
                (name, it.value.value)
            }).collect()
        }
    }
}

struct Pdh {
    thermal: Option<Query>,
    perf: Option<Query>,
    retry_at: Instant,
}

static PDH: Mutex<Option<Pdh>> = Mutex::new(None);

fn with_pdh<T>(f: impl FnOnce(&Pdh) -> T) -> T {
    let mut g = lk(&PDH);
    let p = g.get_or_insert_with(|| Pdh { thermal: None, perf: None, retry_at: Instant::now() });
    // сразу после входа в Windows счётчики бывают не готовы — пробуем снова раз в минуту
    if (p.thermal.is_none() || p.perf.is_none()) && Instant::now() >= p.retry_at {
        p.retry_at = Instant::now() + Duration::from_secs(60);
        if p.thermal.is_none() {
            p.thermal = Query::open(&[r"\Thermal Zone Information(*)\High Precision Temperature"]);
        }
        if p.perf.is_none() {
            p.perf = Query::open(&[
                r"\Processor Information(_Total)\Processor Frequency",
                r"\Processor Information(_Total)\% Processor Performance",
                r"\Processor Information(_Total)\% Performance Limit",
            ]);
        }
    }
    f(p)
}

/// Максимальная температура среди тепловых зон, °C.
pub fn cpu_temp() -> Option<f64> {
    with_pdh(|p| {
        let q = p.thermal.as_ref()?;
        if !q.collect() {
            return None;
        }
        // «High Precision Temperature» — в десятых долях кельвина
        q.array(0).into_iter().map(|v| v / 10.0 - 273.15).filter(|c| *c > 0.0 && *c < 130.0)
            .fold(None, |m: Option<f64>, c| Some(m.map_or(c, |m| m.max(c))))
            .map(|c| (c * 10.0).round() / 10.0)
    })
}

/// (частота ЦП, МГц; % лимита производительности — меньше 100, значит частоту урезали).
pub fn cpu_clock() -> (Option<f64>, Option<f64>) {
    with_pdh(|p| {
        let Some(q) = p.perf.as_ref() else { return (None, None) };
        if !q.collect() {
            return (None, None);
        }
        match (q.value(0), q.value(1), q.value(2)) {
            (Some(base), Some(perf), Some(limit)) => (Some((base * perf / 100.0).round()), Some(limit.round())),
            _ => (None, None),
        }
    })
}

// ---------------------------------------------------------------- NVML
pub fn gpu_info() -> Value {
    use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
    let empty = json!({"temp": null, "power_w": null, "load": null, "name": null});
    let mut g = lk(&GPU);
    if g.failed || Instant::now() < g.retry_at {
        return empty;
    }
    if g.nvml.is_none() {
        let lib = crate::procs::system32("nvml.dll");
        if !lib.is_file() {
            g.failed = true; // нет NVIDIA/драйвера — больше не пытаемся
            return empty;
        }
        match nvml_wrapper::Nvml::builder().lib_path(lib.as_os_str()).init() {
            Ok(n) => g.nvml = Some(n),
            Err(_) => {
                // драйвер ещё не готов (только что включили ПК) — попробуем через минуту
                g.retry_at = Instant::now() + Duration::from_secs(60);
                return empty;
            }
        }
    }
    let res = (|| -> Result<Value, nvml_wrapper::error::NvmlError> {
        let nvml = g.nvml.as_ref().unwrap();
        let d = nvml.device_by_index(0)?;
        let name = d.name().ok();
        let mut out = json!({"temp": d.temperature(TemperatureSensor::Gpu)?, "power_w": null, "load": null, "name": name});
        if let Ok(mw) = d.power_usage() {
            out["power_w"] = json!((mw as f64 / 100.0).round() / 10.0);
        }
        if let Ok(u) = d.utilization_rates() {
            out["load"] = json!(u.gpu);
        }
        if let Ok(c) = d.clock_info(Clock::Graphics) {
            out["clock_mhz"] = json!(c);
            if let Ok(r) = d.current_throttle_reasons() {
                // SW/HW thermal slowdown — сброс частоты от перегрева
                out["thermal"] = json!(r.bits() & (0x20 | 0x40) != 0);
            }
        }
        Ok(out)
    })();
    match res {
        Ok(v) => {
            if let Some(n) = v["name"].as_str() {
                g.name = Some(n.to_string());
            }
            v
        }
        Err(_) => {
            // временный сбой (сон, сброс драйвера) — попробуем через минуту
            g.nvml = None;
            g.retry_at = Instant::now() + Duration::from_secs(60);
            empty
        }
    }
}

const NVML_KEEP: Duration = Duration::from_secs(60);
const HOT: f64 = 75.0; // выше — спрашиваем NVML, не сбросила ли карта частоту от перегрева

/// Телефон смотрит — полные данные NVML. Для фоновых графиков хватает лёгкого источника (gpu_light.rs),
/// а NVML через минуту без телефона выгружаем: это ~20 МБ памяти.
fn gpu(phone: bool) -> Value {
    if phone {
        lk(&GPU).asked = Some(Instant::now());
    }
    let light = crate::gpu_light::read();
    let nvml = {
        let mut g = lk(&GPU);
        let fresh = g.asked.is_some_and(|t| t.elapsed() < NVML_KEEP);
        let want = fresh || light.as_ref().is_none_or(|l| l.nvidia && l.temp >= HOT);
        if !want {
            g.nvml = None;
        }
        want
    };
    if nvml {
        let v = gpu_info();
        if !v["temp"].is_null() {
            return v;
        }
    }
    let name = lk(&GPU).name.clone();
    match light {
        Some(l) => json!({"temp": l.temp.round(), "power_w": null, "load": crate::gpu_light::load(&l), "name": name, "clock_mhz": l.mhz}),
        None => json!({"temp": null, "power_w": null, "load": null, "name": null}),
    }
}

static GPU: std::sync::LazyLock<Mutex<Gpu>> =
    std::sync::LazyLock::new(|| Mutex::new(Gpu { nvml: None, failed: false, retry_at: Instant::now(), name: None, asked: None }));

struct Gpu {
    nvml: Option<nvml_wrapper::Nvml>,
    failed: bool,
    retry_at: Instant,
    name: Option<String>,
    asked: Option<Instant>, // когда телефон последний раз спрашивал датчики
}

// ---------------------------------------------------------------- сводка
static SYS: std::sync::LazyLock<Mutex<Option<sysinfo::System>>> = std::sync::LazyLock::new(|| {
    let mut s = sysinfo::System::new().ok();
    if let Some(s) = s.as_mut() {
        s.refresh_cpu_usage(); // первое чтение всегда 0 — «прогреваем»
    }
    Mutex::new(s)
});

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDiskFreeSpaceExW(dir: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
}

fn system_disk() -> Option<(f64, f64)> {
    let root = format!("{}\\", std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()));
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    let ok = unsafe { GetDiskFreeSpaceExW(wide(&root).as_ptr(), &mut avail, &mut total, &mut free) };
    let _ = avail;
    (ok != 0).then_some((free as f64, total as f64))
}

/// Общая загрузка ЦП (%) и память (занято, всего — ГБ) для «Программ».
pub fn cpu_mem() -> (f64, f64, f64) {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let mut g = lk(&SYS);
    match g.as_mut() {
        Some(s) => {
            s.refresh_cpu_usage();
            s.refresh_memory();
            let (t, a) = (s.total_memory() as f64, s.available_memory() as f64);
            (round1(s.global_cpu_usage() as f64), round1((t - a) / GB), round1(t / GB))
        }
        None => (0.0, 0.0, 0.0),
    }
}

/// phone: спрашивает телефон (а не фоновые графики).
pub fn snapshot(phone: bool) -> Value {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let (load, mem) = {
        let mut g = lk(&SYS);
        match g.as_mut() {
            Some(s) => {
                s.refresh_cpu_usage();
                s.refresh_memory();
                (Some(s.global_cpu_usage() as f64), (s.total_memory() as f64, s.available_memory() as f64))
            }
            None => (None, (0.0, 0.0)),
        }
    };
    // только системный диск: перебор всех томов мог бы зависнуть на отвалившемся сетевом
    let disk = match system_disk() {
        Some((free, total)) => json!({"free_gb": round1(free / GB), "total_gb": round1(total / GB)}),
        None => json!({"free_gb": null, "total_gb": null}),
    };
    let (total, avail) = mem;
    json!({
        "cpu": {"temp": cpu_temp().or_else(crate::temps::cpu), "load": load.map(round1)},
        "gpu": gpu(phone),
        "memory": {"used_gb": round1((total - avail) / GB), "total_gb": round1(total / GB),
                   "percent": if total > 0.0 { round1((total - avail) / total * 100.0) } else { 0.0 }},
        "disk_c": disk,
        "uptime_s": sysinfo::System::uptime().ok(),
    })
}

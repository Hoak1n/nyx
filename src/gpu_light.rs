//! Температура, частота и загрузка видеокарты прямо из ядра Windows — как в диспетчере задач.
//! Для фоновых графиков: NVML ради тех же чисел держит в памяти ~20 МБ. Работает и с AMD/Intel.
use std::sync::Mutex;

use crate::config::lk;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Adapter {
    handle: u32,
    luid_low: u32,
    luid_high: i32,
    sources: u32,
    present_move: i32,
}

#[repr(C)]
struct Enum {
    count: u32,
    list: *mut Adapter,
}

#[repr(C)]
struct Query {
    handle: u32,
    kind: i32,
    data: *mut core::ffi::c_void,
    size: u32,
}

#[repr(C)]
#[derive(Default)]
struct NodePerf {
    node: u32,
    adapter: u32,
    freq: u64,
    max: u64,
    max_oc: u64,
    volt: [u32; 3],
    latency: u64,
}

#[repr(C)]
#[derive(Default)]
struct AdapterPerf {
    adapter: u32,
    memory: [u64; 5],
    fan: u32,
    power: u32,
    temp: u32, // десятые доли °C
    state: u8,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn D3DKMTEnumAdapters2(e: *mut Enum) -> i32;
    fn D3DKMTQueryAdapterInfo(q: *const Query) -> i32;
    fn D3DKMTCloseAdapter(h: *const u32) -> i32;
}

fn ask<T: Default>(handle: u32, kind: i32, mut data: T) -> Option<T> {
    let q = Query { handle, kind, data: &mut data as *mut T as *mut _, size: size_of::<T>() as u32 };
    (unsafe { D3DKMTQueryAdapterInfo(&q) } == 0).then_some(data)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Light {
    pub temp: f64,
    pub mhz: Option<u64>,
    pub nvidia: bool,
    luids: Vec<String>, // как в счётчиках Windows: «luid_0x00000000_0x000194a6»
}

/// Главная видеокарта: отдельная NVIDIA, иначе AMD, иначе Intel. None — температуру драйвер не отдаёт.
pub fn read() -> Option<Light> {
    let mut list = [Adapter::default(); 16];
    let mut e = Enum { count: 16, list: list.as_mut_ptr() };
    if unsafe { D3DKMTEnumAdapters2(&mut e) } != 0 {
        return None;
    }
    let mut best: Option<(usize, Light)> = None;
    for a in &list[..(e.count as usize).min(16)] {
        let ids: Option<[u32; 7]> = ask(a.handle, 31, [0; 7]); // PHYSICALADAPTERDEVICEIDS
        let place = ids.and_then(|i| [0x10de, 0x1002, 0x8086].iter().position(|v| *v == i[1]));
        if let Some(place) = place
            && let Some(p) = ask(a.handle, 62, AdapterPerf::default()) // ADAPTERPERFDATA
            && (1..1500).contains(&p.temp) {
            let luid = format!("luid_0x{:08x}_0x{:08x}", a.luid_high, a.luid_low);
            match &mut best {
                Some((b, l)) if *b == place => l.luids.push(luid), // та же карта под вторым именем (виртуальный монитор)
                Some((b, _)) if *b < place => {}
                _ => {
                    let mhz = ask(a.handle, 61, NodePerf::default()).map(|n| n.freq / 1_000_000).filter(|m| *m > 0);
                    best = Some((place, Light { temp: p.temp as f64 / 10.0, mhz, nvidia: place == 0, luids: vec![luid] }));
                }
            }
        }
        unsafe { D3DKMTCloseAdapter(&a.handle) };
    }
    best.map(|b| b.1)
}

static LOAD: Mutex<Option<crate::sensors::Query>> = Mutex::new(None);

/// Загрузка, %: самая занятая часть карты с прошлого вызова (первый вызов — 0).
pub fn load(l: &Light) -> Option<f64> {
    let mut g = lk(&LOAD);
    if g.is_none() {
        *g = crate::sensors::Query::open(&[r"\GPU Engine(*engtype_3D)\Utilization Percentage"]);
    }
    let q = g.as_ref()?;
    if !q.collect() {
        return None;
    }
    let sum: f64 = q.array_named(0).into_iter()
        .filter(|(n, _)| { let n = n.to_lowercase(); l.luids.iter().any(|x| n.contains(x)) }).map(|x| x.1).sum();
    Some(sum.min(100.0).round())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_match_windows() {
        assert_eq!((size_of::<AdapterPerf>(), size_of::<NodePerf>(), size_of::<Adapter>()), (64, 56, 20));
    }

    /// На этом ПК: температура почти совпадает с NVML.
    #[test]
    #[ignore]
    fn close_to_nvml() {
        let l = read().unwrap();
        let n = crate::sensors::gpu_info();
        println!("{l:?} {:?} / {n}", load(&l));
        if l.nvidia {
            assert!((l.temp - n["temp"].as_f64().unwrap()).abs() <= 3.0);
        }
    }
}

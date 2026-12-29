//! Запасная температура процессора: не каждый ПК отдаёт её Windows. Если запущены MSI Afterburner или HWiNFO,
//! они кладут показания в общую память, открытую для чтения. Прав администратора и своих драйверов не нужно.
use std::time::{Duration, Instant};
use std::sync::Mutex;

use crate::config::lk;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> isize;
    fn MapViewOfFile(h: isize, access: u32, hi: u32, lo: u32, len: usize) -> *const u8;
    fn UnmapViewOfFile(p: *const u8) -> i32;
    fn VirtualQuery(p: *const u8, out: *mut Region, len: usize) -> usize;
    fn CloseHandle(h: isize) -> i32;
}

#[repr(C)]
#[derive(Default)]
struct Region {
    base: usize,
    alloc: usize,
    alloc_protect: u32,
    part: u32,
    size: usize,
    state: u32,
    protect: u32,
    kind: u32,
    _pad: u32,
}

const READ: u32 = 4; // FILE_MAP_READ
const MAX: usize = 4 << 20;

/// Копия общей памяти: дальше разбираем её как обычные недоверенные байты.
fn shared(name: &str) -> Option<Vec<u8>> {
    let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let h = OpenFileMappingW(READ, 0, w.as_ptr());
        if h == 0 {
            return None;
        }
        let p = MapViewOfFile(h, READ, 0, 0, 0);
        CloseHandle(h);
        if p.is_null() {
            return None;
        }
        let mut r = Region::default();
        let ok = VirtualQuery(p, &mut r, size_of::<Region>()) != 0;
        let mut out = vec![0u8; if ok { r.size.min(MAX) } else { 0 }];
        std::ptr::copy_nonoverlapping(p, out.as_mut_ptr(), out.len());
        UnmapViewOfFile(p);
        Some(out)
    }
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

fn sane(t: f64) -> Option<f64> {
    (t > 0.0 && t < 130.0).then(|| (t * 10.0).round() / 10.0)
}

/// MSI Afterburner (MAHMSharedMemory): номер датчика 0x80 — температура процессора.
fn afterburner(b: &[u8]) -> Option<f64> {
    if u32_at(b, 0)? != 0x4D41_484D {
        return None; // «MAHM»; при закрытии программа ставит сюда другое
    }
    let (head, count, size) = (u32_at(b, 8)?, u32_at(b, 12)?.min(1024), u32_at(b, 16)?);
    (0..count).find_map(|i| {
        let e = i.checked_mul(size)?.checked_add(head)?;
        if u32_at(b, e.checked_add(1320)?)? != 0x80 {
            return None;
        }
        sane(f32::from_bits(u32_at(b, e + 1300)? as u32) as f64)
    })
}

/// HWiNFO (Shared Memory Support): среди температур ищем процессор по названию датчика.
fn hwinfo(b: &[u8]) -> Option<f64> {
    if b.get(..4)? != b"HWiS" && b.get(..4)? != b"SiWH" {
        return None;
    }
    let (off, size, count) = (u32_at(b, 32)?, u32_at(b, 36)?, u32_at(b, 40)?.min(8192));
    let mut best: Option<(usize, f64)> = None;
    for i in 0..count {
        let Some(e) = i.checked_mul(size).and_then(|x| x.checked_add(off)) else { break };
        let Some(item) = e.checked_add(292).and_then(|end| b.get(e..end)) else { break };
        if u32_at(item, 0)? != 1 {
            continue;
        }
        let label: Vec<u8> = item[12..140].iter().copied().take_while(|c| *c != 0).collect();
        let label = String::from_utf8_lossy(&label);
        let Some(rank) = ["CPU (Tctl/Tdie)", "CPU Package", "Core Max", "CPU"].iter().position(|n| label == *n) else { continue };
        let Some(t) = sane(f64::from_le_bytes(item[284..292].try_into().ok()?)) else { continue };
        if best.is_none_or(|(r, _)| rank < r) {
            best = Some((rank, t));
        }
    }
    best.map(|x| x.1)
}

static NEXT: Mutex<Option<Instant>> = Mutex::new(None); // ничего не нашли — снова ищем через минуту

pub fn cpu() -> Option<f64> {
    let mut next = lk(&NEXT);
    if next.is_some_and(|t| Instant::now() < t) {
        return None;
    }
    let t = shared("MAHMSharedMemory").and_then(|b| afterburner(&b))
        .or_else(|| shared(r"Global\HWiNFO_SENS_SM2").and_then(|b| hwinfo(&b)));
    *next = t.is_none().then(|| Instant::now() + Duration::from_secs(60));
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    #[test]
    fn reads_afterburner() {
        let mut b = vec![0u8; 32 + 2 * 1324];
        for (at, v) in [(0, 0x4D41_484D), (8, 32), (12, 2), (16, 1324), (32 + 1324 + 1320, 0x80), (32 + 1324 + 1300, 61.5f32.to_bits())] {
            put(&mut b, at, v);
        }
        assert_eq!(afterburner(&b), Some(61.5));
        assert_eq!(afterburner(&b[..900]), None);
        put(&mut b, 16, u32::MAX);
        assert_eq!(afterburner(&b), None);
    }

    #[test]
    fn reads_hwinfo() {
        let mut b = vec![0u8; 44 + 2 * 460];
        b[..4].copy_from_slice(b"HWiS");
        for (at, v) in [(32, 44), (36, 460), (40, 2)] {
            put(&mut b, at, v);
        }
        for (i, (name, t)) in [("CPU Package", 70.0f64), ("CPU (Tctl/Tdie)", 72.25)].iter().enumerate() {
            let e = 44 + i * 460;
            put(&mut b, e, 1);
            b[e + 12..e + 12 + name.len()].copy_from_slice(name.as_bytes());
            b[e + 284..e + 292].copy_from_slice(&t.to_le_bytes());
        }
        assert_eq!(hwinfo(&b), Some(72.3));
        assert_eq!(hwinfo(&b[..100]), None);
        assert_eq!(hwinfo(b"HWiS"), None);
    }
}

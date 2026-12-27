//! «Программы» → лаунчер (как launcher.py): ярлыки из меню «Пуск» с иконками, открыть на ПК; обложки игр Steam.
//! Открываем только то, что сами нашли в меню «Пуск» (id = хэш пути): телефон не может подсунуть свой путь.
#![allow(non_snake_case)]
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};
use sha1::Digest;

use crate::config::lk;

static SKIP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)uninstall|удал|help|справк|readme|read me|documentation|manual|website|web site|support|release notes|license|лиценз|changelog|what's new|repair|восстанов").unwrap()
});
const ICON: u32 = 96; // px на телефоне: чётко и на плотных экранах

#[derive(Clone)]
struct App {
    name: String,
    path: PathBuf,
}

static APPS: Mutex<Option<(Instant, HashMap<String, App>)>> = Mutex::new(None);
static ICONS: LazyLock<Mutex<HashMap<String, Vec<u8>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static COVERS: LazyLock<Mutex<HashMap<u64, Vec<u8>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn start_dirs() -> Vec<PathBuf> {
    let pd = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    let ad = std::env::var("APPDATA").unwrap_or_default();
    [PathBuf::from(pd), PathBuf::from(ad)].into_iter()
        .map(|b| b.join(r"Microsoft\Windows\Start Menu\Programs"))
        .filter(|d| d.is_dir()).collect()
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if depth > 8 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut ents: Vec<_> = rd.flatten().collect();
    ents.sort_by_key(|e| e.file_name()); // стабильный порядок: при одинаковых именах побеждает первый
    let (mut files, mut dirs) = (vec![], vec![]);
    for e in ents {
        match e.file_type() {
            Ok(t) if t.is_dir() => dirs.push(e.path()),
            Ok(t) if t.is_file() => files.push(e.path()),
            _ => {}
        }
    }
    out.extend(files); // как os.walk: сначала файлы папки, потом подпапки
    for d in dirs {
        walk(&d, out, depth + 1);
    }
}

/// {id: App} — ярлыки из меню «Пуск». Кэш на 5 минут.
fn installed() -> HashMap<String, App> {
    let mut g = lk(&APPS);
    if let Some((at, m)) = g.as_ref() {
        if at.elapsed() < Duration::from_secs(300) {
            return m.clone();
        }
    }
    let mut found = HashMap::new();
    let mut names = std::collections::HashSet::new();
    for root in start_dirs() {
        let mut files = vec![];
        walk(&root, &mut files, 0);
        for path in files {
            let fname = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            let is_lnk = fname.len() >= 4 && fname.is_char_boundary(fname.len() - 4)
                && fname[fname.len() - 4..].eq_ignore_ascii_case(".lnk");
            if !is_lnk {
                continue;
            }
            let name = fname[..fname.len() - 4].trim().to_string();
            if name.is_empty() || SKIP.is_match(&name) || !names.insert(name.to_lowercase()) {
                continue;
            }
            let id = hex::encode(sha1::Sha1::digest(path.to_string_lossy().to_lowercase().as_bytes()))[..16].to_string();
            found.insert(id, App { name, path });
        }
    }
    *g = Some((Instant::now(), found.clone()));
    found
}

pub fn list() -> Vec<Value> {
    let mut v: Vec<(String, String)> = installed().into_iter().map(|(id, a)| (id, a.name)).collect();
    v.sort_by_key(|a| a.1.to_lowercase());
    v.into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect()
}

pub enum OpenErr {
    NotFound,
    Failed,
}

pub fn open(id: &str) -> Result<String, OpenErr> {
    if id == "steam" {
        crate::procs::shell_open("steam://open/main").map_err(|_| OpenErr::Failed)?;
        return Ok("Steam".into());
    }
    let app = installed().remove(id).ok_or(OpenErr::NotFound)?;
    crate::procs::shell_open(&app.path.to_string_lossy()).map_err(|_| OpenErr::Failed)?;
    Ok(app.name)
}

// ---------------------------------------------------------------- иконки (системный список картинок Windows)
#[repr(C)]
struct ShFileInfoW {
    hIcon: isize,
    iIcon: i32,
    dwAttributes: u32,
    szDisplayName: [u16; 260],
    szTypeName: [u16; 80],
}

#[repr(C)]
struct BitmapInfoHeader {
    biSize: u32,
    biWidth: i32,
    biHeight: i32,
    biPlanes: u16,
    biBitCount: u16,
    biCompression: u32,
    biSizeImage: u32,
    biXPelsPerMeter: i32,
    biYPelsPerMeter: i32,
    biClrUsed: u32,
    biClrImportant: u32,
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const IID_IIMAGELIST: Guid = Guid(0x46EB5926, 0x582E, 0x4017, [0x9F, 0xDF, 0xE8, 0x99, 0x8D, 0xAA, 0x09, 0x50]);
const SHIL_EXTRALARGE: i32 = 2; // 48×48
const SHIL_JUMBO: i32 = 4; // 256×256

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetFileInfoW(path: *const u16, attrs: u32, info: *mut ShFileInfoW, size: u32, flags: u32) -> usize;
    fn SHGetImageList(list: i32, riid: *const Guid, out: *mut *mut *const usize) -> i32;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(r: *const u8, mode: u32) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn DrawIconEx(dc: isize, x: i32, y: i32, icon: isize, w: i32, h: i32, step: u32, brush: isize, flags: u32) -> i32;
    fn DestroyIcon(icon: isize) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: isize) -> isize;
    fn CreateDIBSection(dc: isize, bmi: *const BitmapInfoHeader, usage: u32, bits: *mut *mut u8, sec: isize, off: u32) -> isize;
    fn SelectObject(dc: isize, obj: isize) -> isize;
    fn DeleteObject(obj: isize) -> i32;
    fn DeleteDC(dc: isize) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Рисует значок на сплошном фоне, возвращает BGRA-пиксели.
fn draw(hicon: isize, background: u8, side: i32) -> Option<Vec<u8>> {
    unsafe {
        let bmi = BitmapInfoHeader {
            biSize: std::mem::size_of::<BitmapInfoHeader>() as u32, biWidth: side, biHeight: -side, biPlanes: 1,
            biBitCount: 32, biCompression: 0, biSizeImage: 0, biXPelsPerMeter: 0, biYPelsPerMeter: 0, biClrUsed: 0, biClrImportant: 0,
        };
        let dc = CreateCompatibleDC(0);
        if dc == 0 {
            return None;
        }
        let mut bits: *mut u8 = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bmi, 0, &mut bits, 0, 0);
        if bmp == 0 || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp);
        let n = (side * side * 4) as usize;
        std::ptr::write_bytes(bits, background, n);
        DrawIconEx(dc, 0, 0, hicon, side, side, 0, 0, 3); // DI_NORMAL
        let out = std::slice::from_raw_parts(bits, n).to_vec();
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        Some(out)
    }
}

fn icon_img(path: &str, shil: i32, side: u32) -> Option<image::RgbaImage> {
    unsafe {
        CoInitializeEx(std::ptr::null(), 2); // оболочке Windows нужен COM в этом потоке (STA)
        let mut info: ShFileInfoW = std::mem::zeroed();
        if SHGetFileInfoW(wide(path).as_ptr(), 0, &mut info, std::mem::size_of::<ShFileInfoW>() as u32, 0x4000) == 0 {
            return None; // SHGFI_SYSICONINDEX
        }
        let mut list: *mut *const usize = std::ptr::null_mut();
        if SHGetImageList(shil, &IID_IIMAGELIST, &mut list) != 0 || list.is_null() {
            return None;
        }
        let vtbl = *list;
        type GetIcon = unsafe extern "system" fn(*mut *const usize, i32, u32, *mut isize) -> i32;
        type Release = unsafe extern "system" fn(*mut *const usize) -> u32;
        let get_icon: GetIcon = std::mem::transmute(*vtbl.add(10)); // IImageList::GetIcon
        let release: Release = std::mem::transmute(*vtbl.add(2));
        let mut hicon: isize = 0;
        get_icon(list, info.iIcon, 1, &mut hicon); // ILD_TRANSPARENT
        release(list);
        if hicon == 0 {
            return None;
        }
        let (black, white) = (draw(hicon, 0, side as i32), draw(hicon, 255, side as i32));
        DestroyIcon(hicon);
        let (black, white) = (black?, white?);
        // прозрачность: на чёрном и белом фоне непрозрачные пиксели одинаковы, прозрачные — нет
        let mut img = image::RgbaImage::new(side, side);
        for (i, px) in img.pixels_mut().enumerate() {
            let o = i * 4;
            let a = 255 - white[o + 1].saturating_sub(black[o + 1]) as u32;
            // на чёрном фоне цвет уже «умножен» на прозрачность — так и оставляем до уменьшения
            // (иначе при ресайзе у краёв появится тёмная кайма), делим после — в unpremultiply()
            let c = |v: u8| (v as u32).min(a) as u8;
            *px = image::Rgba([c(black[o + 2]), c(black[o + 1]), c(black[o]), a as u8]);
        }
        Some(img)
    }
}

fn icon_png(path: &str) -> Option<Vec<u8>> {
    let mut img = icon_img(path, SHIL_JUMBO, 256);
    // у старых программ большого значка нет: Windows кладёт маленький в угол холста 256 — тогда берём 48
    let small = img.as_ref().is_none_or(|im| {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (x, y, p) in im.enumerate_pixels() {
            if p[3] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
        x0 == u32::MAX || (x1 - x0 <= 64 && y1 - y0 <= 64)
    });
    if small {
        img = icon_img(path, SHIL_EXTRALARGE, 48);
    }
    let mut img = image::imageops::resize(&img?, ICON, ICON, image::imageops::FilterType::Lanczos3);
    // цвет без «затемнения» чёрным фоном: c = c / alpha
    for p in img.pixels_mut() {
        let a = p[3] as u32;
        for i in 0..3 {
            p[i] = if a == 0 { 0 } else if a < 255 { (p[i] as u32 * 255 / a).min(255) as u8 } else { p[i] };
        }
    }
    let mut out = std::io::Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

pub fn icon(id: &str) -> Option<Vec<u8>> {
    let path = if id == "steam" {
        crate::steam::steam_dir().map(|r| r.join("steam.exe"))
    } else {
        installed().remove(id).map(|a| a.path)
    }?;
    if !path.exists() {
        return None;
    }
    if let Some(b) = lk(&ICONS).get(id) {
        return Some(b.clone());
    }
    let png = icon_png(&path.to_string_lossy())?;
    lk(&ICONS).insert(id.to_string(), png.clone());
    Some(png)
}

// ---------------------------------------------------------------- обложки игр Steam
fn find_covers(dir: &Path, found: &mut HashMap<&'static str, PathBuf>, depth: u32) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut ents: Vec<_> = rd.flatten().collect();
    ents.sort_by_key(|e| e.file_name());
    let mut dirs = vec![];
    for e in ents {
        let p = e.path();
        if p.is_dir() {
            dirs.push(p);
            continue;
        }
        let low = e.file_name().to_string_lossy().to_lowercase();
        for kind in ["library_600x900", "library_capsule"] {
            if low.starts_with(kind) && low.ends_with(".jpg") {
                found.entry(kind).or_insert_with(|| p.clone());
            }
        }
    }
    for d in dirs {
        find_covers(&d, found, depth + 1);
    }
}

pub fn cover(appid: u64) -> Option<Vec<u8>> {
    if !crate::steam::games().iter().any(|g| g["id"].as_u64() == Some(appid)) {
        return None;
    }
    if let Some(b) = lk(&COVERS).get(&appid) {
        return Some(b.clone());
    }
    let cache = crate::steam::steam_dir()?.join("appcache").join("librarycache");
    // новый Steam кладёт обложки в папку игры, часто в подпапку-хэш; имя бывает с языком (_russian)
    let mut found = HashMap::new();
    find_covers(&cache.join(appid.to_string()), &mut found, 0);
    let candidates = [found.remove("library_600x900"), found.remove("library_capsule"),
                      Some(cache.join(format!("{appid}_library_600x900.jpg")))];
    for path in candidates.into_iter().flatten() {
        if !path.is_file() {
            continue;
        }
        let Ok(img) = image::open(&path) else { continue };
        let mut img = img.to_rgb8();
        if img.width() > 240 || img.height() > 360 {
            let k = (240.0 / img.width() as f64).min(360.0 / img.height() as f64);
            let (w, h) = (((img.width() as f64 * k).round() as u32).max(1), ((img.height() as f64 * k).round() as u32).max(1));
            img = image::imageops::resize(&img, w, h, image::imageops::FilterType::Lanczos3);
        }
        let mut out = std::io::Cursor::new(vec![]);
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
        if enc.encode_image(&img).is_err() {
            continue;
        }
        let jpg = out.into_inner();
        lk(&COVERS).insert(appid, jpg.clone());
        return Some(jpg);
    }
    None
}

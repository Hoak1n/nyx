//! Обмен файлами телефон ↔ ПК (как files.py).
//!
//! Телефон → ПК: сначала «Принять» на ПК (Offers), потом куски до CHUNK байт пишутся в «Загрузки\Nyx\имя.nyxpart»,
//! в конце файл переименовывается. Имя чистим, существующий файл не перезаписываем — «имя (1).ext».
//!
//! ПК → телефон: телефон видит папки пользователя и (если разрешено) диски. Настоящий путь — после «..»,
//! ссылок и коротких имён — обязан лежать внутри корня. Скрытое и системное не показываем и не открываем.
#![allow(non_snake_case)]
pub mod search;

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde_json::{Value, json};

use crate::config::lk;
use crate::crypto::random_bytes;
use crate::server::ApiErr;

pub const CHUNK: usize = 512 * 1024;
pub const MAX_FILE: u64 = 8 << 30; // 8 ГБ на файл
const UPLOAD_TTL: u64 = 30 * 60; // брошенная загрузка удаляется через 30 мин тишины
const LIST_LIMIT: usize = 2000;

type Res<T> = Result<T, ApiErr>;

fn no_access() -> ApiErr {
    ApiErr::new(409, "Нет доступа")
}
fn conflict(m: &str) -> ApiErr {
    ApiErr::new(409, m)
}
fn not_found(m: &str) -> ApiErr {
    ApiErr::new(404, m)
}

pub fn io_err(e: io::Error) -> ApiErr {
    // 32/33 — файл занят другой программой
    if e.kind() == io::ErrorKind::NotFound {
        not_found("Не найдено")
    } else if e.kind() == io::ErrorKind::PermissionDenied || matches!(e.raw_os_error(), Some(32 | 33)) {
        ApiErr::new(403, "Windows не дала доступ к этому файлу")
    } else {
        ApiErr::new(500, format!("Ошибка диска: {e}"))
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

// ---------------------------------------------------------------- Windows
#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    cx: i32,
    cy: i32,
}
#[repr(C)]
struct Bitmap {
    bmType: i32,
    bmWidth: i32,
    bmHeight: i32,
    bmWidthBytes: i32,
    bmPlanes: u16,
    bmBitsPixel: u16,
    bmBits: *mut u8,
}

type Com = *mut *const usize; // указатель на COM-объект: первое поле — таблица методов

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: isize, out: *mut *mut u16) -> i32;
    fn SHCreateItemFromParsingName(path: *const u16, ctx: *const u8, iid: *const Guid, out: *mut Com) -> i32;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(p: *mut u16);
    fn CoInitializeEx(r: *const u8, mode: u32) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetDC(h: isize) -> isize;
    fn ReleaseDC(h: isize, dc: isize) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(h: isize, size: i32, out: *mut Bitmap) -> i32;
    fn GetDIBits(dc: isize, bmp: isize, start: u32, lines: u32, bits: *mut u8, bmi: *mut core::ffi::c_void, usage: u32) -> i32;
    fn DeleteObject(h: isize) -> i32;
}

#[repr(C)]
struct BitmapInfo {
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
    bmiColors: [u32; 4], // место под маски/палитру: GetDIBits может туда писать
}

// ---------------------------------------------------------------- корни: папки пользователя и диски
const FOLDERS: &[(&str, &str, Guid)] = &[
    ("desktop", "Рабочий стол", Guid(0xB4BFCC3A, 0xDB2C, 0x424C, [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41])),
    ("downloads", "Загрузки", Guid(0x374DE290, 0x123F, 0x4565, [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B])),
    ("documents", "Документы", Guid(0xFDD39AD0, 0x238F, 0x46AF, [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7])),
    ("pictures", "Изображения", Guid(0x33E28130, 0x4E1E, 0x4676, [0x83, 0x5A, 0x98, 0x39, 0x5C, 0x3B, 0xC3, 0xBB])),
    ("videos", "Видео", Guid(0x18989B1D, 0x99B5, 0x455B, [0x84, 0x1C, 0xAB, 0x7C, 0x74, 0xE4, 0xDD, 0xFC])),
    ("music", "Музыка", Guid(0x4BD8D571, 0x6D19, 0x48D3, [0xBE, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0E, 0x43])),
];

// на дисках это не показываем и не открываем даже по прямому пути: система, программы,
// настройки и пароли программ (AppData), корзина
const SYS_TOP: &[&str] = &[
    "windows", "program files", "program files (x86)", "programdata", "recovery", "perflogs", "$recycle.bin",
    "system volume information", "$windows.~bt", "$windows.~ws", "$winreagent", "msocache", "config.msi", "windowsapps",
    "boot", "efi", "documents and settings", "amd", "nvidia", "intel", "swsetup", "system.sav", "inetpub", "drivers",
    "onedrivetemp", "windows.old", "$sysreset", "$getcurrent",
];
const SYS_ANY: &[&str] = &["appdata", "$recycle.bin", "system volume information", "windowsapps", "ntuser.dat"];

#[derive(Clone)]
struct Root {
    id: String,
    label: String,
    path: PathBuf,
    drive: bool,
}

/// Настоящий путь (ссылки и короткие имена раскрыты) без приставки \\?\.
fn realpath(p: &Path) -> io::Result<PathBuf> {
    let c = std::fs::canonicalize(p)?;
    let s = c.to_string_lossy();
    Ok(match s.strip_prefix(r"\\?\UNC\") {
        Some(r) => PathBuf::from(format!(r"\\{r}")),
        None => match s.strip_prefix(r"\\?\") {
            Some(r) if r.as_bytes().get(1) == Some(&b':') => PathBuf::from(r),
            _ => c,
        },
    })
}

fn known_folder(id: &Guid) -> Option<PathBuf> {
    unsafe {
        let mut p: *mut u16 = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(id, 0, 0, &mut p);
        let path = (hr == 0 && !p.is_null()).then(|| {
            let n = (0..).take_while(|i| *p.add(*i) != 0).count();
            PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
        });
        CoTaskMemFree(p); // освобождать нужно и при ошибке; null допустим
        realpath(&path?).ok().filter(|d| d.is_dir())
    }
}

fn user_roots() -> &'static [Root] {
    static R: OnceLock<Vec<Root>> = OnceLock::new();
    R.get_or_init(|| FOLDERS.iter().filter_map(|(id, label, guid)| {
        Some(Root { id: id.to_string(), label: label.to_string(), path: known_folder(guid)?, drive: false })
    }).collect())
}

/// Локальные диски и флешки (сетевые и CD — нет): dC → «Диск C:».
fn drives() -> Vec<Root> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask >> i & 1 == 1).filter_map(|i| {
        let l = (b'A' + i) as char;
        let path = format!("{l}:\\");
        let label = match unsafe { GetDriveTypeW(wide(&path).as_ptr()) } {
            2 => "Флешка",
            3 => "Диск",
            _ => return None,
        };
        Some(Root { id: format!("d{l}"), label: format!("{label} {l}:"), path: path.into(), drive: true })
    }).collect()
}

fn all_roots(drives_on: bool) -> Vec<Root> {
    let mut r = user_roots().to_vec();
    if drives_on {
        r.extend(drives());
    }
    r
}

/// Место на дисках: [{name, free, total}] в байтах.
pub fn disks() -> Vec<Value> {
    drives().into_iter().filter_map(|d| {
        let (mut free, mut total, mut all) = (0u64, 0u64, 0u64);
        let ok = unsafe { GetDiskFreeSpaceExW(wide(&d.path.to_string_lossy()).as_ptr(), &mut free, &mut total, &mut all) };
        (ok != 0 && total > 0).then(|| json!({"name": d.label, "free": free, "total": total}))
    }).collect()
}

pub fn list_roots(drives_on: bool) -> Vec<Value> {
    all_roots(drives_on).into_iter().map(|r| {
        let mut v = json!({"id": r.id, "name": r.label});
        if r.drive {
            v["drive"] = json!(true);
        }
        v
    }).collect()
}

/// Подпись корня для истории.
pub fn root_label(id: &str) -> Option<String> {
    all_roots(true).into_iter().find(|r| r.id == id).map(|r| r.label)
}

static INBOX: Mutex<Option<PathBuf>> = Mutex::new(None); // None — «Загрузки\Nyx»

pub fn set_inbox(p: &str) {
    *lk(&INBOX) = (!p.is_empty()).then(|| PathBuf::from(p));
}

/// Годится ли папка для файлов с телефона: своя, не системная, и в неё можно писать.
pub fn check_inbox(p: &str) -> Res<String> {
    let bad = |t: &str| ApiErr::new(400, t);
    let full = Path::new(p).is_absolute().then(|| realpath(Path::new(p)).ok()).flatten().filter(|d| d.is_dir())
        .ok_or_else(|| bad("Такой папки нет"))?;
    let s = full.to_string_lossy().into_owned();
    if s.chars().count() > 180 {
        return Err(bad("Слишком длинный путь — выбери папку поближе к началу диска"));
    }
    if s.starts_with(r"\\") {
        return Err(bad("Нужна папка на этом ПК, а не в сети")); // сервер пропадёт — и окно, и телефон будут ждать его ответа
    }
    if beside_program(&full) {
        return Err(bad("Здесь стоит сам Nyx — выбери другую папку"));
    }
    if in_data_dir(&full) || blocked(true, &split(&s[2..])) {
        return Err(bad("Это системная папка — выбери другую"));
    }
    let probe = full.join(format!("nyx-{}.tmp", hex::encode(random_bytes(6))));
    std::fs::File::create_new(&probe).map_err(|_| bad("Сюда нельзя писать без прав администратора — выбери другую папку"))?;
    let _ = std::fs::remove_file(probe);
    Ok(s)
}

/// Как назвать эту папку человеку.
pub fn inbox_label() -> String {
    label_of(&inbox().unwrap_or_default())
}

fn label_of(d: &Path) -> String {
    let own = user_roots().iter().find(|r| r.id == "downloads").is_some_and(|r| r.path.join("Nyx") == d);
    if own { r"Загрузки\Nyx".into() } else { d.to_string_lossy().into_owned() }
}

/// Сюда складываем файлы с телефона: выбранная папка, а если её сейчас нет (флешку вынули) — «Загрузки\Nyx».
pub fn inbox() -> io::Result<PathBuf> {
    let d = inbox_path()?;
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

/// Папка самой программы (или внутри неё): файл с телефона, например nvml.dll, Windows загрузила бы вместе с Nyx.
fn beside_program(d: &Path) -> bool {
    let exe = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.to_path_buf()));
    exe.into_iter().chain(crate::setup::installed().map(|i| i.0)).any(|p| {
        let (p, d) = (realpath(&p).unwrap_or(p), realpath(d).unwrap_or(d.to_path_buf()));
        inside(&d, &p).is_some()
    })
}

/// Пересекается ли папка с той, куда складываются файлы с телефона (для установщика).
pub fn meets_inbox(d: &Path) -> bool {
    // смотрим и на те, что рядом с установщиком: его часто запускают прямо из «Загрузок»
    let chosen = lk(&INBOX).clone();
    let usual = downloads().map(|b| b.join("Nyx"));
    chosen.into_iter().chain(usual).chain(inbox_path().ok()).any(|i| inside(d, &i).is_some() || inside(&i, d).is_some())
}

fn downloads() -> Option<PathBuf> {
    user_roots().iter().find(|r| r.id == "downloads").map(|r| r.path.clone())
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads")))
}

fn inbox_path() -> io::Result<PathBuf> {
    if let Some(d) = lk(&INBOX).clone().filter(|d| d.is_dir() && !beside_program(d)) {
        return Ok(d);
    }
    let base = downloads().ok_or(io::ErrorKind::NotFound)?;
    let d = base.join("Nyx");
    Ok(if beside_program(&d) { base.join("Nyx files") } else { d })
}

pub fn open_inbox() -> Res<String> {
    let d = inbox().map_err(io_err)?;
    // «\» в конце: без неё Windows могла бы запустить лежащий рядом «Nyx.exe» или «Nyx.bat» вместо папки
    crate::procs::shell_open(&format!("{}\\", d.to_string_lossy().trim_end_matches('\\'))).map_err(|_| ApiErr::new(500, "Windows не открыла папку"))?;
    Ok(label_of(&d))
}

// ---------------------------------------------------------------- проверка путей
fn blocked<S: AsRef<str>>(drive: bool, parts: &[S]) -> bool {
    drive && parts.iter().enumerate().any(|(i, p)| {
        let low = p.as_ref().to_lowercase();
        SYS_ANY.contains(&low.as_str()) || (i == 0 && SYS_TOP.contains(&low.as_str()))
    })
}

fn hidden(name: &str, md: &std::fs::Metadata) -> bool {
    name.starts_with('.') || md.file_attributes() & 0x6 != 0 // HIDDEN | SYSTEM
}

fn split(p: &str) -> Vec<&str> {
    p.split(['\\', '/']).filter(|p| !p.is_empty() && *p != ".").collect()
}

/// Части пути full внутри base (без учёта регистра); None — снаружи.
fn inside(full: &Path, base: &Path) -> Option<Vec<String>> {
    let (f, b) = (full.to_string_lossy(), base.to_string_lossy());
    if f.starts_with(r"\\") != b.starts_with(r"\\") {
        return None;
    }
    let (f, b) = (split(&f), split(&b));
    let same = f.len() >= b.len() && f.iter().zip(&b).all(|(x, y)| x.to_lowercase() == y.to_lowercase());
    same.then(|| f[b.len()..].iter().map(|s| s.to_string()).collect())
}

/// Папка данных Nyx: ключи и пароль — телефону никогда.
fn in_data_dir(full: &Path) -> bool {
    static D: OnceLock<PathBuf> = OnceLock::new();
    let d = D.get_or_init(|| { let d = crate::config::data_dir(); realpath(&d).unwrap_or(d) });
    inside(full, d).is_some()
}

const REL_MAX: usize = 1000;

fn bad_name(p: &str) -> bool {
    p == ".." || p.ends_with(['.', ' ']) || p.contains(|c: char| c == ':' || c < ' ') || RESERVED.is_match(p)
}

/// Путь внутри корня или «Нет доступа».
fn resolve_in(root: &Root, rel: &str) -> Res<PathBuf> {
    let parts = split(rel);
    // «..», потоки «:», управляющие символы, хвостовые точки/пробелы («Windows.» Windows молча превращает
    // в «Windows») и имена устройств (CON, COM1…)
    if rel.chars().count() > REL_MAX || parts.iter().any(|p| bad_name(p)) || blocked(root.drive, &parts) {
        return Err(no_access());
    }
    // по шагам: скрытое, ссылки и junction не открываем, даже если путь угадан
    let mut cur = root.path.clone();
    for p in &parts {
        cur.push(p);
        let md = std::fs::symlink_metadata(&cur).map_err(|_| not_found("Не найдено"))?;
        if hidden(p, &md) || md.file_type().is_symlink() {
            return Err(no_access());
        }
    }
    let full = realpath(&cur).map_err(io_err)?;
    // ещё раз — по настоящим именам: короткие (PROGRA~1, SSH~1) раскрываются только тут
    let real = inside(&full, &root.path).ok_or_else(no_access)?;
    if real.iter().any(|p| p.starts_with('.')) || blocked(root.drive, &real) || in_data_dir(&full) {
        return Err(no_access());
    }
    Ok(full)
}

fn find_root(id: &str, drives_on: bool) -> Res<Root> {
    all_roots(drives_on).into_iter().find(|r| r.id == id).ok_or_else(no_access)
}

fn file_in(root: &Root, rel: &str) -> Res<PathBuf> {
    let p = resolve_in(root, rel)?;
    if p.is_file() { Ok(p) } else { Err(not_found("Файла нет")) }
}

fn list_in(root: &Root, rel: &str) -> Res<Value> {
    let path = resolve_in(root, rel)?;
    if !path.is_dir() {
        return Err(not_found("Папки нет"));
    }
    struct Item {
        name: String,
        low: String,
        dir: bool,
        size: u64,
        mtime: i64,
    }
    let top = split(rel).is_empty();
    let mut items: Vec<Item> = vec![];
    for e in std::fs::read_dir(&path).map_err(io_err)?.flatten() {
        let Ok(name) = e.file_name().into_string() else { continue }; // не-Unicode имя телефон всё равно не откроет
        let Ok(md) = e.metadata() else { continue }; // из самого листинга, без похода за каждым файлом
        // родителей уже проверил resolve_in, здесь — только само имя
        let sys = root.drive && {
            let low = name.to_lowercase();
            SYS_ANY.contains(&low.as_str()) || (top && SYS_TOP.contains(&low.as_str()))
        };
        if hidden(&name, &md) || md.file_type().is_symlink() || sys {
            continue;
        }
        let mtime = (md.last_write_time() / 10_000_000) as i64 - 11_644_473_600; // FILETIME → unix
        items.push(Item { low: name.to_lowercase(), name, dir: md.is_dir(), size: md.len(), mtime });
        if items.len() >= 20 * LIST_LIMIT {
            break; // совсем огромная папка — дальше не читаем
        }
    }
    // папки по имени, потом файлы — новые сверху
    items.sort_by(|a, b| {
        b.dir.cmp(&a.dir)
            .then_with(|| if a.dir { std::cmp::Ordering::Equal } else { b.mtime.cmp(&a.mtime) })
            .then_with(|| a.low.cmp(&b.low))
    });
    let truncated = items.len() > LIST_LIMIT;
    items.truncate(LIST_LIMIT);
    let items: Vec<Value> = items.into_iter().map(|i| {
        json!({"name": i.name, "dir": i.dir, "size": (!i.dir).then_some(i.size), "mtime": i.mtime})
    }).collect();
    Ok(json!({"items": items, "truncated": truncated}))
}

fn read_at(path: &Path, offset: u64) -> io::Result<Vec<u8>> {
    let mut f = std::fs::File::open(path)?;
    let left = f.metadata()?.len().saturating_sub(offset);
    let mut out = Vec::with_capacity(left.min(CHUNK as u64) as usize);
    f.seek(SeekFrom::Start(offset))?;
    f.take(CHUNK as u64).read_to_end(&mut out)?;
    Ok(out)
}

pub fn list_dir(root: &str, rel: &str, drives_on: bool) -> Res<Value> {
    list_in(&find_root(root, drives_on)?, rel)
}

/// Свежие файлы из папок человека (сами папки и скриншоты, без вложенных): новые сверху.
pub fn recent(limit: usize) -> Vec<Value> {
    let places = [("desktop", ""), ("downloads", ""), ("downloads", "Nyx"), ("documents", ""), ("pictures", ""), ("pictures", "Screenshots"),
                  ("videos", ""), ("videos", "Captures"), ("music", "")];
    let mut out: Vec<Value> = vec![];
    for (root, rel) in places {
        // через те же проверки, что и обычный список: скрытое и ссылки сюда не попадут
        let Some(list) = find_root(root, false).and_then(|r| list_in(&r, rel)).ok() else { continue };
        out.extend(list["items"].as_array().into_iter().flatten().filter(|i| i["dir"] == false).take(limit).map(|i| {
            let name = i["name"].as_str().unwrap_or("");
            let path = if rel.is_empty() { name.to_string() } else { format!("{rel}/{name}") };
            json!({"root": root, "path": path, "name": name, "size": i["size"], "mtime": i["mtime"]})
        }));
    }
    out.sort_by_key(|i| std::cmp::Reverse(i["mtime"].as_i64()));
    out.truncate(limit);
    out
}

pub fn read_chunk(root: &str, rel: &str, offset: u64, drives_on: bool) -> Res<Vec<u8>> {
    read_at(&file_in(&find_root(root, drives_on)?, rel)?, offset).map_err(io_err)
}

pub fn thumb(root: &str, rel: &str, drives_on: bool) -> Res<Vec<u8>> {
    thumb_of(&file_in(&find_root(root, drives_on)?, rel)?)
}

// ---------------------------------------------------------------- превью (как в проводнике)
const THUMB: u32 = 128;
const THUMBS_MAX: usize = 4 << 20; // кэш превью — не больше 4 МБ памяти
const IID_FACTORY: Guid = Guid(0xBCC18B79, 0xBA16, 0x442F, [0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B]);

type ThumbKey = (PathBuf, u64, u64); // путь, размер, время изменения

#[derive(Default)]
struct Thumbs {
    items: HashMap<ThumbKey, (u64, Vec<u8>)>, // (когда брали, png)
    tick: u64,
    bytes: usize,
}

impl Thumbs {
    fn get(&mut self, k: &ThumbKey) -> Option<Vec<u8>> {
        self.tick += 1;
        let v = self.items.get_mut(k)?;
        v.0 = self.tick;
        Some(v.1.clone())
    }
    fn put(&mut self, k: ThumbKey, png: Vec<u8>) {
        self.tick += 1;
        self.bytes += png.len();
        if let Some(old) = self.items.insert(k, (self.tick, png)) {
            self.bytes -= old.1.len();
        }
        while self.bytes > THUMBS_MAX {
            let Some(k) = self.items.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| k.clone()) else { break };
            if let Some(v) = self.items.remove(&k) {
                self.bytes -= v.1.len();
            }
        }
    }
}

static THUMBS: LazyLock<Mutex<Thumbs>> = LazyLock::new(Default::default);

/// Превью от Windows (фото, видео, PDF…) или значок типа файла. Цвет «умножен» на прозрачность.
fn shell_image(path: &Path, side: i32) -> Option<image::RgbaImage> {
    unsafe {
        CoInitializeEx(std::ptr::null(), 2); // оболочке нужен COM (STA) в этом потоке
        let mut fac: Com = std::ptr::null_mut();
        if SHCreateItemFromParsingName(wide(&path.to_string_lossy()).as_ptr(), std::ptr::null(), &IID_FACTORY, &mut fac) != 0
            || fac.is_null() {
            return None;
        }
        type GetImage = unsafe extern "system" fn(Com, Size, i32, *mut isize) -> i32;
        type Release = unsafe extern "system" fn(Com) -> u32;
        let vtbl = *fac;
        let get_image: GetImage = std::mem::transmute(*vtbl.add(3)); // IShellItemImageFactory::GetImage
        let release: Release = std::mem::transmute(*vtbl.add(2));
        let mut hbm = 0isize;
        let hr = get_image(fac, Size { cx: side, cy: side }, 0, &mut hbm); // SIIGBF_RESIZETOFIT
        release(fac);
        if hbm == 0 {
            return None;
        }
        let px = if hr == 0 { bitmap_bgra(hbm) } else { None };
        DeleteObject(hbm);
        let (w, h, mut px) = px?;
        let no_alpha = px.chunks_exact(4).all(|p| p[3] == 0); // у фото-превью альфы нет вовсе — непрозрачное
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            if no_alpha {
                p[3] = 255;
            }
        }
        image::RgbaImage::from_raw(w, h, px)
    }
}

unsafe fn bitmap_bgra(hbm: isize) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut bm: Bitmap = std::mem::zeroed();
        if GetObjectW(hbm, std::mem::size_of::<Bitmap>() as i32, &mut bm) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
            return None;
        }
        let mut bmi: BitmapInfo = std::mem::zeroed();
        bmi.biSize = 40;
        bmi.biWidth = w;
        bmi.biHeight = -h; // строки сверху вниз
        bmi.biPlanes = 1;
        bmi.biBitCount = 32;
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(0);
        let n = GetDIBits(dc, hbm, 0, h as u32, px.as_mut_ptr(), &mut bmi as *mut _ as _, 0);
        ReleaseDC(0, dc);
        (n != 0).then_some((w as u32, h as u32, px))
    }
}

/// PNG до 128×128. Кэш — по пути, размеру и времени файла.
fn thumb_of(path: &Path) -> Res<Vec<u8>> {
    let md = std::fs::metadata(path).map_err(io_err)?;
    let key = (path.to_path_buf(), md.len(), md.last_write_time());
    if let Some(b) = lk(&THUMBS).get(&key) {
        return Ok(b);
    }
    let none = || not_found("нет превью"); // 404: телефон запомнит и не будет спрашивать снова
    let mut img = shell_image(path, THUMB as i32).ok_or_else(none)?;
    let (w, h) = img.dimensions();
    if w > THUMB || h > THUMB {
        let k = THUMB as f64 / w.max(h) as f64;
        let s = |v: u32| ((v as f64 * k).round() as u32).max(1);
        img = image::imageops::resize(&img, s(w), s(h), image::imageops::FilterType::Lanczos3);
    }
    for p in img.pixels_mut() {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for i in 0..3 {
                p[i] = (p[i] as u32 * 255 / a).min(255) as u8;
            }
        }
    }
    let mut out = io::Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|_| none())?;
    let png = out.into_inner();
    lk(&THUMBS).put(key, png.clone());
    Ok(png)
}

// ---------------------------------------------------------------- имена файлов
static RESERVED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(con|prn|aux|nul|conin\$|conout\$|com[0-9¹²³]|lpt[0-9¹²³])[ .]*(\..*)?$").unwrap()
});
// срабатывают без запуска — при показе папки/иконки (ярлыки, ссылки на сетевые папки и т.п.)
const DANGEROUS: &[&str] = &[
    ".lnk", ".url", ".scf", ".library-ms", ".searchconnector-ms", ".settingcontent-ms", ".appref-ms", ".theme",
    ".themepack", ".desktopthemepackfile", ".website", ".pif",
    ".nyxpart", // наш недописанный файл: готовый с таким именем стёрла бы уборка
];

/// Невидимые символы (категория Cf): с U+202E «фото…gpj.exe» выглядит как «фотоexe.jpg».
fn invisible(c: char) -> bool {
    matches!(c as u32,
        0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2 | 0x180E | 0x200B..=0x200F
        | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD
        | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

pub fn no_cf(s: &str) -> String {
    s.chars().filter(|c| !invisible(*c)).collect()
}

/// («имя», «.расширение»); точки в начале имени — не расширение.
fn splitext(name: &str) -> (&str, &str) {
    let lead = name.len() - name.trim_start_matches('.').len();
    match name.rfind('.') {
        Some(i) if i > lead => name.split_at(i),
        _ => (name, ""),
    }
}

pub fn clean_name(name: &str) -> String {
    let dots = ['.', ' '];
    let name = no_cf(name).replace('\\', "/");
    let name: String = name.rsplit('/').next().unwrap_or("").trim().chars()
        .map(|c| if c < ' ' || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let (stem, ext) = splitext(name.trim_matches(dots));
    let stem: String = stem.chars().take(120).collect();
    let ext: String = ext.chars().take(20).collect();
    let mut out = format!("{}{ext}", stem.trim_end_matches(dots)).trim_end_matches(dots).to_string();
    if out.is_empty() || RESERVED.is_match(&out) {
        out = format!("file_{}{ext}", unix()).trim_end_matches(dots).to_string();
    }
    if DANGEROUS.contains(&splitext(&out).1.to_lowercase().as_str()) {
        out += ".blocked"; // такой файл просто лежит и ничего не делает
    }
    out
}

/// Недописанный файл. Окончание своё: чужие «.part» (недокачанное браузером, части архивов) уборка не тронет.
const PART: &str = "nyxpart";

fn part_name(name: &str) -> String {
    format!("{name}.{PART}")
}

/// Свободное имя: «фото.jpg», «фото (1).jpg»….
fn free_name(folder: &Path, name: &str) -> String {
    let (stem, ext) = splitext(name);
    let taken = |n: &str| std::fs::symlink_metadata(folder.join(n)).is_ok();
    let mut cand = name.to_string();
    let mut i = 1;
    while taken(&cand) || taken(&part_name(&cand)) {
        cand = format!("{stem} ({i}){ext}");
        i += 1;
    }
    cand
}

// галерея Android отдаёт имя без расширения («image_1000755039») — восстанавливаем
fn ext_of_mime(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or("").trim().to_lowercase().as_str() {
        "image/jpeg" => ".jpg",
        "image/png" => ".png",
        "image/webp" => ".webp",
        "image/gif" => ".gif",
        "image/heic" | "image/heif" => ".heic",
        "video/mp4" => ".mp4",
        "video/quicktime" => ".mov",
        "video/webm" => ".webm",
        "video/3gpp" => ".3gp",
        "audio/mpeg" => ".mp3",
        "audio/mp4" => ".m4a",
        "audio/ogg" => ".ogg",
        "application/pdf" => ".pdf",
        "application/zip" => ".zip",
        "text/plain" => ".txt",
        _ => "",
    }
}

fn guess_ext(head: &[u8]) -> &'static str {
    const MAGIC: &[(&[u8], &str)] = &[
        (b"\xff\xd8\xff", ".jpg"), (b"\x89PNG", ".png"), (b"GIF8", ".gif"), (b"%PDF", ".pdf"), (b"PK\x03\x04", ".zip"),
        (b"Rar!", ".rar"), (b"7z\xbc\xaf", ".7z"), (b"ID3", ".mp3"), (b"OggS", ".ogg"),
    ];
    if let Some((_, e)) = MAGIC.iter().find(|(sig, _)| head.starts_with(sig)) {
        return e;
    }
    if head.len() >= 12 {
        if &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
            return ".webp";
        }
        if &head[4..8] == b"ftyp" {
            return match &head[8..12] {
                b"heic" | b"heix" | b"mif1" | b"msf1" => ".heic",
                b"qt  " => ".mov",
                _ => ".mp4",
            };
        }
    }
    ""
}

/// «Метка интернета» (как у файлов из браузера): .exe не запустится молча, Office откроет в защищённом режиме.
fn mark_from_internet(path: &Path) {
    let mut p = path.as_os_str().to_owned();
    p.push(":Zone.Identifier");
    // на флешках FAT/exFAT потоков нет — остаётся только .blocked для опасных
    let _ = std::fs::write(p, b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=about:internet\r\n");
}

/// Переименовать, НЕ перезаписывая чужой файл (std::fs::rename на Windows перезаписывает).
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let w = |p: &Path| wide(&format!(r"\\?\{}", p.to_string_lossy()));
    let raw = |p: &Path| p.to_string_lossy().starts_with(r"\\");
    let (f, t) = if raw(from) { (wide(&from.to_string_lossy()), wide(&to.to_string_lossy())) } else { (w(from), w(to)) };
    if unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), 0) } != 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

fn disk_free(dir: &Path) -> Option<u64> {
    let mut free = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(wide(&dir.to_string_lossy()).as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
    };
    (ok != 0).then_some(free)
}

// ---------------------------------------------------------------- «телефон хочет отправить» → «Принять» на ПК
const OFFER_TTL: Duration = Duration::from_secs(120);
const ACCEPTED_TTL: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, PartialEq)]
enum OfferState {
    Pending,
    Accepted,
    Declined,
}

struct OfferFile {
    name: String,
    show: String,
    size: u64,
    left: bool,
}

struct Offer {
    id: String,
    dev: String,
    dev_name: String,
    files: Vec<OfferFile>,
    state: OfferState,
    at: Instant,
}

/// Без «Принять» в окне Nyx загрузка не начнётся, и принять можно ровно те файлы (имя + размер), что были в запросе.
#[derive(Default)]
pub struct Offers {
    items: Mutex<Vec<Offer>>,
}

impl Offers {
    fn live(&self) -> std::sync::MutexGuard<'_, Vec<Offer>> {
        let mut g = lk(&self.items);
        g.retain(|o| o.at.elapsed() <= if o.state == OfferState::Pending { OFFER_TTL } else { ACCEPTED_TTL });
        g
    }

    pub fn offer(&self, dev: &str, dev_name: &str, files: Option<&Value>) -> Res<String> {
        let bad = || conflict("Неверный запрос");
        let list = files.and_then(|f| f.as_array()).filter(|a| (1..=50).contains(&a.len())).ok_or_else(bad)?;
        let mut clean = vec![];
        for f in list {
            let name = f.get("name").and_then(|n| n.as_str()).filter(|n| n.chars().count() <= 300).ok_or_else(bad)?;
            clean.push(OfferFile { name: name.into(), show: clean_name(name), size: file_size(f.get("size"))?, left: true });
        }
        let mut g = self.live();
        if g.iter().filter(|o| o.dev == dev && o.state == OfferState::Pending).count() >= 3 {
            return Err(conflict("Уже ждём ответа на ПК"));
        }
        let id = hex::encode(random_bytes(8));
        g.push(Offer { id: id.clone(), dev: dev.into(), dev_name: no_cf(dev_name), files: clean, state: OfferState::Pending, at: Instant::now() });
        Ok(id)
    }

    pub fn state(&self, dev: &str, id: &str) -> &'static str {
        match self.live().iter().find(|o| o.id == id && o.dev == dev).map(|o| o.state) {
            None => "expired",
            Some(OfferState::Pending) => "pending",
            Some(OfferState::Accepted) => "accepted",
            Some(OfferState::Declined) => "declined",
        }
    }

    /// Для окна Nyx: что сейчас ждёт ответа.
    pub fn pending(&self) -> Vec<Value> {
        self.live().iter().filter(|o| o.state == OfferState::Pending).map(|o| json!({
            "id": o.id, "device": o.dev_name,
            "files": o.files.iter().map(|f| json!({"name": f.show, "size": f.size})).collect::<Vec<_>>(),
            "left": OFFER_TTL.saturating_sub(o.at.elapsed()).as_secs(),
        })).collect()
    }

    pub fn answer(&self, id: &str, accept: bool) -> bool {
        let mut g = self.live();
        let Some(o) = g.iter_mut().find(|o| o.id == id && o.state == OfferState::Pending) else { return false };
        o.state = if accept { OfferState::Accepted } else { OfferState::Declined };
        o.at = Instant::now();
        true
    }

    /// Списать один файл из принятого запроса; возвращает его номер (для give_back).
    fn take(&self, dev: &str, id: &str, name: &str, size: u64) -> Res<usize> {
        let mut g = self.live();
        let o = g.iter_mut().find(|o| o.id == id && o.dev == dev && o.state == OfferState::Accepted)
            .ok_or_else(|| conflict("На ПК не подтвердили эту отправку"))?;
        let i = o.files.iter().position(|f| f.left && f.name == name && f.size == size)
            .ok_or_else(|| conflict("Этот файл не был в подтверждённом списке"))?;
        o.files[i].left = false;
        o.at = Instant::now(); // большие файлы идут долго — срок считаем от последнего
        Ok(i)
    }

    /// Файл ещё идёт — «Принять» для остальных файлов этой отправки не должно истечь.
    fn touch(&self, id: &str) {
        if let Some(o) = lk(&self.items).iter_mut().find(|o| o.id == id && o.state == OfferState::Accepted) {
            o.at = Instant::now();
        }
    }

    /// Загрузка не началась — файл можно отправить ещё раз без нового «Принять».
    fn give_back(&self, id: &str, i: usize) {
        if let Some(f) = lk(&self.items).iter_mut().find(|o| o.id == id).and_then(|o| o.files.get_mut(i)) {
            f.left = true;
        }
    }
}

pub static OFFERS: LazyLock<Offers> = LazyLock::new(Default::default);

fn file_size(v: Option<&Value>) -> Res<u64> {
    v.and_then(|s| s.as_u64()).filter(|s| *s <= MAX_FILE).ok_or_else(|| conflict("Файл слишком большой"))
}

// ---------------------------------------------------------------- загрузка с телефона
struct Upload {
    dev: String,
    offer: String,
    asked: String, // имя, как его назвал телефон
    part: PathBuf,
    size: u64,
    got: AtomicU64,
    seen: AtomicU64,           // unix-время последнего куска
    io: Mutex<Option<String>>, // итоговое имя; None — загрузка закончена или отменена
}

#[derive(Default)]
pub struct Uploads {
    items: Mutex<HashMap<String, Arc<Upload>>>,
    orphans_at: AtomicU64,
}

pub static UPLOADS: LazyLock<Uploads> = LazyLock::new(Default::default);

impl Uploads {
    /// Убрать брошенные загрузки и недописанное от прошлых запусков Nyx.
    fn sweep(&self, items: &mut HashMap<String, Arc<Upload>>, folder: &Path) {
        let now = unix();
        items.retain(|_, u| {
            if now.saturating_sub(u.seen.load(Ordering::Relaxed)) <= UPLOAD_TTL {
                return true;
            }
            let Ok(mut io) = u.io.try_lock() else { return true }; // прямо сейчас пишет
            *io = None;
            let _ = std::fs::remove_file(&u.part);
            false
        });
        if now.saturating_sub(self.orphans_at.load(Ordering::Relaxed)) <= UPLOAD_TTL {
            return;
        }
        self.orphans_at.store(now, Ordering::Relaxed);
        for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let p = e.path();
            let old = e.metadata().is_ok_and(|m| {
                m.is_file() && m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d.as_secs() > UPLOAD_TTL)
            });
            if old && p.extension().is_some_and(|x| x == PART) && !items.values().any(|u| u.part == p) {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    /// Раз в полчаса: оборвалась отправка на 5 ГБ, а новых не было — недописанный файл не должен лежать вечно.
    pub fn tidy(&self) {
        if let Ok(folder) = inbox_path() {
            self.sweep(&mut lk(&self.items), &folder);
        }
    }

    pub fn start(&self, offers: &Offers, folder: &Path, dev: &str, name: &str, size: Option<&Value>, mime: &str, offer: &str) -> Res<Value> {
        let size = file_size(size)?;
        if let Some(r) = self.same(dev, name, size, offer) {
            return Ok(r);
        }
        let i = offers.take(dev, offer, name, size)?; // без «Принять» на ПК — ни байта
        self.begin(folder, dev, name, size, mime, offer).inspect_err(|_| offers.give_back(offer, i))
    }

    /// Телефон просит то же самое ещё раз: ответ до него не дошёл. Ничего ещё не прислано — отдаём ту же загрузку.
    fn same(&self, dev: &str, name: &str, size: u64, offer: &str) -> Option<Value> {
        let items = lk(&self.items);
        let (id, u) = items.iter().find(|(_, u)| u.dev == dev && u.offer == offer && u.asked == name && u.size == size && u.got.load(Ordering::Relaxed) == 0)?;
        let name = u.io.try_lock().ok()?.clone()?; // занято — уже пишут, значит ответ дошёл
        Some(json!({"id": id, "name": name, "chunk": CHUNK}))
    }

    fn begin(&self, folder: &Path, dev: &str, name: &str, size: u64, mime: &str, offer: &str) -> Res<Value> {
        let mut items = lk(&self.items);
        self.sweep(&mut items, folder);
        let reserved: u64 = items.values().map(|u| u.size - u.got.load(Ordering::Relaxed)).sum(); // ещё не дописанные
        let free = disk_free(folder).ok_or_else(|| io_err(io::Error::last_os_error()))?;
        if free < size + reserved + (1 << 30) {
            return Err(conflict("На ПК мало места"));
        }
        if items.values().filter(|u| u.dev == dev).count() >= 4 {
            return Err(conflict("Слишком много загрузок сразу"));
        }
        let asked = name.to_string();
        let mut name = clean_name(name);
        if splitext(&name).1.is_empty() {
            name += ext_of_mime(mime);
        }
        let name = free_name(folder, &name);
        let part = folder.join(part_name(&name));
        std::fs::File::create_new(&part).map_err(io_err)?;
        mark_from_internet(&part); // метка переедет вместе с файлом
        let id = hex::encode(random_bytes(16));
        items.insert(id.clone(), Arc::new(Upload {
            dev: dev.into(), offer: offer.into(), asked, part, size, got: AtomicU64::new(0), seen: AtomicU64::new(unix()), io: Mutex::new(Some(name.clone())),
        }));
        Ok(json!({"id": id, "name": name, "chunk": CHUNK}))
    }

    fn find(&self, dev: &str, id: &str) -> Res<Arc<Upload>> {
        lk(&self.items).get(id).filter(|u| u.dev == dev).cloned().ok_or_else(lost)
    }

    /// Дописать кусок; возвращает, сколько уже есть (повтор или пропуск — телефон продолжит с этого места).
    pub fn put(&self, offers: &Offers, dev: &str, id: &str, offset: u64, data: &[u8]) -> Res<u64> {
        let u = self.find(dev, id)?;
        let io = lk(&u.io);
        if io.is_none() {
            return Err(lost());
        }
        let got = u.got.load(Ordering::Relaxed);
        if offset != got {
            return Ok(got);
        }
        let new = got + data.len() as u64;
        if data.len() > CHUNK || new > u.size {
            return Err(conflict("Неверный кусок файла"));
        }
        let write = || -> io::Result<()> {
            let mut f = std::fs::OpenOptions::new().write(true).open(&u.part)?;
            f.seek(SeekFrom::Start(offset))?;
            f.write_all(data)
        };
        write().map_err(|e| {
            let full = matches!(e.raw_os_error(), Some(39 | 112)); // диск заполнен
            ApiErr::new(if full { 507 } else { 500 }, format!("Ошибка диска на ПК: {e}"))
        })?;
        u.got.store(new, Ordering::Relaxed);
        u.seen.store(unix(), Ordering::Relaxed);
        drop(io);
        offers.touch(&u.offer);
        Ok(new)
    }

    pub fn finish(&self, dev: &str, id: &str) -> Res<Value> {
        let u = self.find(dev, id)?;
        let mut io = lk(&u.io);
        let mut name = io.clone().ok_or_else(lost)?;
        if u.got.load(Ordering::Relaxed) != u.size {
            return Err(conflict("Файл пришёл не целиком"));
        }
        let folder = u.part.parent().ok_or_else(lost)?;
        if splitext(&name).1.is_empty() {
            // расширения нет — смотрим первые байты
            let mut head = vec![];
            std::fs::File::open(&u.part).and_then(|f| f.take(16).read_to_end(&mut head)).map_err(io_err)?;
            name = clean_name(&format!("{name}{}", guess_ext(&head)));
        }
        let mut cand = name.clone();
        for _ in 0..20 {
            match rename_new(&u.part, &folder.join(&cand)) {
                Ok(()) => {
                    *io = None;
                    drop(io);
                    lk(&self.items).remove(id);
                    return Ok(json!({"name": cand, "to": label_of(folder)}));
                }
                Err(e) if matches!(e.raw_os_error(), Some(80 | 183)) => cand = free_name(folder, &name),
                Err(e) => return Err(io_err(e)),
            }
        }
        Err(conflict("Не получилось сохранить файл"))
    }

    pub fn cancel(&self, dev: &str, id: &str) -> Res<()> {
        let u = self.find(dev, id)?;
        let mut io = lk(&u.io); // дождёмся куска, который пишется сейчас
        if io.take().is_some() {
            let _ = std::fs::remove_file(&u.part);
        }
        drop(io);
        lk(&self.items).remove(id);
        Ok(())
    }
}

fn lost() -> ApiErr {
    not_found("Загрузка не найдена")
}

// ---------------------------------------------------------------- ПК → телефон («перетащи в окно»)
const OUT_TTL: f64 = 24.0 * 3600.0;
const OUT_MAX: usize = 50;
const STAGE_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Clone)]
struct OutItem {
    id: String,
    path: PathBuf,
    name: String,
    size: u64,
    added: f64,
    got: bool,
}

struct Staged {
    id: String,
    files: Vec<(PathBuf, u64)>,
    at: Instant,
}

#[derive(Default)]
struct OutState {
    items: Option<Vec<OutItem>>, // None — список с диска ещё не читали
    staged: Vec<Staged>,
}

/// Файлы, которые человек сам перетащил в окно Nyx. Телефон видит их по номеру, без пути; через сутки пропадают.
/// Список (только пути) переживает перезапуск: outbox.json, формат как у Python-версии.
pub struct Outbox {
    st: Mutex<OutState>,
    file: Option<PathBuf>,
}

pub static OUTBOX: LazyLock<Outbox> = LazyLock::new(|| Outbox::new(Some(crate::config::data_dir().join("outbox.json"))));

fn base_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Можно ли отправить этот файл: обычный, на локальном диске, не ярлык и не из папки данных Nyx.
fn sendable(p: &str) -> Option<(PathBuf, u64)> {
    let b = p.as_bytes();
    if p.len() > 4000 || b.len() < 4 || !b[0].is_ascii_alphabetic() || b[1] != b':' || !matches!(b[2], b'\\' | b'/') {
        return None; // \\сервер\папка и \\.\устройства не трогаем вовсе
    }
    let full = realpath(Path::new(p)).ok()?;
    let lnk = full.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    if full.to_string_lossy().starts_with(r"\\") || lnk || in_data_dir(&full) {
        return None;
    }
    let md = std::fs::metadata(&full).ok()?;
    (md.is_file() && md.len() <= MAX_FILE).then(|| (full, md.len()))
}

impl Outbox {
    pub fn new(file: Option<PathBuf>) -> Outbox {
        Outbox { st: Mutex::default(), file }
    }

    fn load(&self) -> Vec<OutItem> {
        let v: Value = self.file.as_ref().and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        v.as_object().into_iter().flatten().filter_map(|(k, v)| {
            let path = PathBuf::from(v.get("path")?.as_str()?);
            Some(OutItem {
                id: k.chars().take(40).collect(), name: base_name(&path), path, size: v["size"].as_u64().unwrap_or(0),
                added: v.get("added")?.as_f64()?, got: v["got"].as_bool().unwrap_or(false),
            })
        }).collect()
    }

    fn save(&self, items: &[OutItem]) {
        let Some(f) = &self.file else { return };
        let m: serde_json::Map<String, Value> = items.iter().map(|i| (i.id.clone(), json!({
            "path": i.path.to_string_lossy(), "name": i.name, "size": i.size, "added": i.added, "got": i.got,
        }))).collect();
        let tmp = f.with_extension("json.tmp");
        if std::fs::write(&tmp, Value::Object(m).to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, f);
        }
    }

    /// Работа со списком: читаем при первом обращении, выкидываем старые.
    fn with<T>(&self, f: impl FnOnce(&mut Vec<OutItem>) -> T) -> T {
        let mut st = lk(&self.st);
        let items = st.items.get_or_insert_with(|| self.load());
        let now = crate::crypto::now_ms() / 1000.0;
        items.retain(|i| now - i.added <= OUT_TTL);
        f(items)
    }

    /// Перетащили в окно: пока только «Отправить на телефон?», телефон ещё ничего не видит.
    pub fn stage(&self, paths: &[String]) -> Value {
        let files: Vec<(PathBuf, u64)> = paths.iter().take(OUT_MAX).filter_map(|p| sendable(p)).collect();
        if files.is_empty() {
            return json!({"id": null, "names": [], "size": 0});
        }
        let id = hex::encode(random_bytes(8));
        let out = json!({
            "id": id, "names": files.iter().map(|f| base_name(&f.0)).collect::<Vec<_>>(),
            "size": files.iter().map(|f| f.1).sum::<u64>(),
        });
        let mut st = lk(&self.st);
        st.staged.retain(|s| s.at.elapsed() < STAGE_TTL);
        st.staged.push(Staged { id, files, at: Instant::now() });
        out
    }

    /// Нажали «Отправить»: файлы становятся видны телефону. Возвращает имена добавленных.
    pub fn commit(&self, id: &str) -> Vec<String> {
        let files = {
            let mut st = lk(&self.st);
            st.staged.retain(|s| s.at.elapsed() < STAGE_TTL);
            match st.staged.iter().position(|s| s.id == id) {
                Some(i) => st.staged.remove(i).files,
                None => return vec![],
            }
        };
        // файл могли подменить, пока висел вопрос, — проверяем ещё раз
        let files: Vec<_> = files.iter().filter_map(|(p, _)| sendable(&p.to_string_lossy())).collect();
        self.with(|items| {
            let mut added = vec![];
            for (path, size) in files {
                items.retain(|i| i.path != path); // перетащили снова — файл могли обновить: для телефона он новый
                if items.len() >= OUT_MAX {
                    break;
                }
                let name = base_name(&path);
                added.push(name.clone());
                items.push(OutItem {
                    id: hex::encode(random_bytes(8)), path, name, size, added: crate::crypto::now_ms() / 1000.0, got: false,
                });
            }
            self.save(items);
            added
        })
    }

    pub fn remove(&self, id: &str) -> bool {
        self.with(|items| {
            let n = items.len();
            items.retain(|i| i.id != id);
            self.save(items);
            items.len() != n
        })
    }

    pub fn list(&self) -> Vec<Value> {
        let mut v = self.with(|items| {
            // размер — сегодняшний: файл могли дописать, а по старому телефон скачал бы только начало
            items.retain_mut(|i| std::fs::metadata(&i.path).is_ok_and(|m| { i.size = m.len(); m.is_file() }));
            items.clone()
        });
        v.sort_by(|a, b| b.added.total_cmp(&a.added));
        v.into_iter().map(|i| json!({"id": i.id, "name": i.name, "size": i.size, "added": i.added as i64, "got": i.got})).collect()
    }

    pub fn name(&self, id: &str) -> Option<String> {
        self.with(|items| items.iter().find(|i| i.id == id).map(|i| i.name.clone()))
    }

    fn find(&self, id: &str) -> Res<OutItem> {
        self.with(|items| items.iter().find(|i| i.id == id).cloned()).filter(|i| i.path.is_file())
            .ok_or_else(|| not_found("Файл уже убрали из окна Nyx"))
    }

    pub fn thumb(&self, id: &str) -> Res<Vec<u8>> {
        thumb_of(&self.find(id)?.path)
    }

    pub fn read(&self, id: &str, offset: u64) -> Res<Vec<u8>> {
        let it = self.find(id)?;
        let data = read_at(&it.path, offset).map_err(io_err)?;
        if !it.got && offset + data.len() as u64 >= it.size {
            // в окне Nyx покажем «✓ на телефоне»
            self.with(|items| {
                if let Some(i) = items.iter_mut().find(|i| i.id == id) {
                    i.got = true;
                }
                self.save(items);
            });
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Временная папка теста; удаляется сама.
    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Tmp {
            let d = std::env::temp_dir().join(format!("nyx-test-{}", hex::encode(random_bytes(6))));
            std::fs::create_dir_all(&d).unwrap();
            Tmp(realpath(&d).unwrap())
        }
        fn root(&self) -> Root {
            Root { id: "t".into(), label: "Тест".into(), path: self.0.clone(), drive: false }
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn code<T>(r: Res<T>) -> u16 {
        r.err().map_or(200, |e| e.0)
    }

    fn accepted(o: &Offers, dev: &str, name: &str, size: usize) -> String {
        let id = o.offer(dev, "Тел", Some(&json!([{"name": name, "size": size}]))).ok().unwrap();
        assert_eq!(o.state(dev, &id), "pending");
        assert!(o.answer(&id, true));
        id
    }

    #[test]
    fn names() {
        for (raw, want) in [
            ("../../evil.txt", "evil.txt"), ("a\u{202E}txt.exe", "atxt.exe"), ("a<b>:c?.txt", "a_b__c_.txt"),
            ("x.lnk", "x.lnk.blocked"), ("X.URL. ", "X.URL.blocked"), (r"C:\dir\фото.jpg", "фото.jpg"), ("a.tar.gz", "a.tar.gz"),
            ("...hid", "hid"),
        ] {
            assert_eq!(clean_name(raw), want, "{raw}");
        }
        for raw in ["", "..", "CON", "nul.txt", "com1", "LPT¹.log"] {
            assert!(clean_name(raw).starts_with("file_"), "{raw} → {}", clean_name(raw));
        }
        let long = clean_name(&format!("{}.jpeg", "я".repeat(400)));
        assert_eq!(long.chars().count(), 125);
        assert_eq!(splitext(".gitignore"), (".gitignore", ""));
    }

    #[test]
    fn upload_needs_approval() {
        let (t, o, u) = (Tmp::new(), Offers::default(), Uploads::default());
        let start = |dev: &str, name: &str, size: usize, id: &str| code(u.start(&o, &t.0, dev, name, Some(&json!(size)), "", id));
        assert_eq!(start("d", "a.txt", 3, ""), 409);
        let no = o.offer("d", "Тел", Some(&json!([{"name": "a.txt", "size": 3}]))).ok().unwrap();
        assert_eq!(start("d", "a.txt", 3, &no), 409); // ещё не ответили
        assert!(o.answer(&no, false));
        assert!(!o.answer(&no, true)); // передумать нельзя
        assert_eq!(o.state("d", &no), "declined");
        assert_eq!(start("d", "a.txt", 3, &no), 409);
        let id = accepted(&o, "d", "a.txt", 3);
        assert_eq!(o.state("other", &id), "expired");
        assert_eq!(start("other", "a.txt", 3, &id), 409);
        assert_eq!(start("d", "b.txt", 3, &id), 409);
        assert_eq!(start("d", "a.txt", 4, &id), 409);
        let begin = || u.start(&o, &t.0, "d", "a.txt", Some(&json!(3)), "", &id);
        let first = begin().ok().unwrap();
        assert_eq!(begin().ok().unwrap(), first); // ответ потерялся, телефон повторил — та же загрузка, а не вторая
        assert_eq!(std::fs::read_dir(&t.0).unwrap().count(), 1);
        assert_eq!(start("other", "a.txt", 3, &id), 409); // чужому телефону её не отдаём
        u.put(&o, "d", first["id"].as_str().unwrap(), 0, b"a").ok().unwrap();
        assert_eq!(start("d", "a.txt", 3, &id), 409); // файл уже пошёл — второй раз нет
        for bad in [json!([]), json!("x"), json!([{"name": 1, "size": 1}]), json!([{"name": "a", "size": -1}]), json!([{"name": "a", "size": true}])] {
            assert_eq!(code(o.offer("d", "Тел", Some(&bad))), 409);
        }
    }

    #[test]
    fn upload_roundtrip() {
        let (t, o, u) = (Tmp::new(), Offers::default(), Uploads::default());
        std::fs::write(t.0.join("evil.txt"), b"old").unwrap(); // чужой файл не перезаписываем
        let data = random_bytes(CHUNK + 1000);
        let oid = accepted(&o, "d", "../../evil.txt", data.len());
        let r = u.start(&o, &t.0, "d", "../../evil.txt", Some(&json!(data.len())), "", &oid).ok().unwrap();
        let id = r["id"].as_str().unwrap();
        assert_eq!(r["name"], "evil (1).txt");
        assert_eq!(code(u.put(&o, "other", id, 0, b"x")), 404);
        assert_eq!(u.put(&o, "d", id, 0, &data[..CHUNK]).ok(), Some(CHUNK as u64));
        assert_eq!(u.put(&o, "d", id, 0, &data[..10]).ok(), Some(CHUNK as u64)); // повтор не пишем
        assert_eq!(code(u.finish("d", id)), 409); // не целиком
        assert_eq!(code(u.put(&o, "d", id, CHUNK as u64, &[0; 2000])), 409); // больше обещанного
        assert_eq!(u.put(&o, "d", id, CHUNK as u64, &data[CHUNK..]).ok(), Some(data.len() as u64));
        // имя заняли, пока файл шёл
        std::fs::write(t.0.join("evil (1).txt"), b"other").unwrap();
        assert_eq!(code(u.finish("other", id)), 404);
        let name = u.finish("d", id).ok().unwrap()["name"].as_str().unwrap().to_string();
        assert_eq!(std::fs::read(t.0.join(&name)).unwrap(), data);
        assert_eq!(std::fs::read(t.0.join("evil.txt")).unwrap(), b"old");
        assert_eq!(std::fs::read(t.0.join("evil (1).txt")).unwrap(), b"other");
        assert_eq!(code(u.finish("d", id)), 404);
        assert!(std::fs::read_dir(&t.0).unwrap().flatten().all(|e| e.path().extension().is_none_or(|x| x != PART)));
        let zone = std::fs::read_to_string(format!("{}:Zone.Identifier", t.0.join(&name).display())).unwrap();
        assert!(zone.contains("ZoneId=3"));
    }

    #[test]
    fn upload_cancel_and_ext() {
        let (t, o, u) = (Tmp::new(), Offers::default(), Uploads::default());
        let begin = |name: &str, mime: &str, size: usize| {
            let oid = accepted(&o, "d", name, size);
            u.start(&o, &t.0, "d", name, Some(&json!(size)), mime, &oid).ok().unwrap()
        };
        let r = begin("a.bin", "", 5);
        assert_eq!(code(u.cancel("d", r["id"].as_str().unwrap())), 200);
        assert_eq!(code(u.put(&o, "d", r["id"].as_str().unwrap(), 0, b"12345")), 404);
        assert_eq!(std::fs::read_dir(&t.0).unwrap().count(), 0);
        assert_eq!(begin("image_1", "image/jpeg", 1)["name"], "image_1.jpg");
        let r = begin("image_2", "", 8);
        let id = r["id"].as_str().unwrap();
        u.put(&o, "d", id, 0, b"\x89PNG\r\n\x1a\n").ok().unwrap();
        assert_eq!(u.finish("d", id).ok().unwrap()["name"], "image_2.png");
        assert_eq!(begin("x.nyxpart", "", 1)["name"], "x.nyxpart.blocked");
        let r = begin("empty.txt", "", 0); // пустой файл — без единого куска
        assert_eq!(u.finish("d", r["id"].as_str().unwrap()).ok().unwrap()["name"], "empty.txt");
    }

    #[test]
    fn approval_lives_while_file_goes() {
        let (t, o, u) = (Tmp::new(), Offers::default(), Uploads::default());
        let oid = accepted(&o, "d", "big.mkv", 4);
        let r = u.start(&o, &t.0, "d", "big.mkv", Some(&json!(4)), "", &oid).ok().unwrap();
        let before = lk(&o.items)[0].at;
        std::thread::sleep(Duration::from_millis(20));
        u.put(&o, "d", r["id"].as_str().unwrap(), 0, b"ab").ok().unwrap();
        assert!(lk(&o.items)[0].at > before);
    }

    #[test]
    fn sweep_removes_only_own_leftovers() {
        let (t, o, u) = (Tmp::new(), Offers::default(), Uploads::default());
        for n in ["movie.mkv.part", "doc.txt", "old.bin.nyxpart", "fresh.bin.nyxpart"] {
            let f = std::fs::File::create(t.0.join(n)).unwrap();
            if !n.starts_with("fresh") {
                f.set_modified(SystemTime::now() - Duration::from_secs(UPLOAD_TTL + 60)).unwrap();
            }
        }
        let oid = accepted(&o, "d", "a.txt", 1);
        assert_eq!(code(u.start(&o, &t.0, "d", "a.txt", Some(&json!(1)), "", &oid)), 200);
        for (n, there) in [("movie.mkv.part", true), ("doc.txt", true), ("fresh.bin.nyxpart", true), ("old.bin.nyxpart", false), ("a.txt.nyxpart", true)] {
            assert_eq!(t.0.join(n).exists(), there, "{n}");
        }
    }

    #[test]
    fn browse_stays_inside() {
        let t = Tmp::new();
        let root = t.root();
        std::fs::write(t.0.join("doc.txt"), b"hello").unwrap();
        std::fs::write(t.0.join(".secret"), b"x").unwrap();
        std::fs::create_dir_all(t.0.join("in").join("sub")).unwrap();
        let l = list_in(&root, "").ok().unwrap();
        let names: Vec<&str> = l["items"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["in", "doc.txt"]);
        assert!(l["items"][0]["size"].is_null());
        assert_eq!(l["items"][1]["size"], 5);
        assert!((l["items"][1]["mtime"].as_i64().unwrap() - unix() as i64).abs() < 60);
        assert_eq!(read_at(&file_in(&root, "doc.txt").ok().unwrap(), 1).unwrap(), b"ello");
        assert!(read_at(&file_in(&root, "DOC.TXT").ok().unwrap(), 99).unwrap().is_empty());
        assert!(resolve_in(&root, "in/sub").is_ok());
        for bad in ["..", "../x", "C:/Windows/win.ini", "in/../../x", ".secret", "doc.txt.", "doc.txt ", "doc.txt::$DATA", "NUL", "a\0b"] {
            assert_eq!(code(resolve_in(&root, bad)), 409, "{bad:?}");
        }
        assert_eq!(code(resolve_in(&root, "nope")), 404);
        assert_eq!(code(list_in(&root, "doc.txt")), 404);
        assert_eq!(code(file_in(&root, "in")), 404);
        // junction наружу: не показываем и не открываем
        let j = t.0.join("jump");
        let ok = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&j).arg(r"C:\Windows").output().unwrap();
        assert!(ok.status.success());
        assert_eq!(code(resolve_in(&root, "jump")), 409);
        assert_eq!(code(resolve_in(&root, "jump/win.ini")), 409);
        assert!(!list_in(&root, "").ok().unwrap().to_string().contains("jump"));
        std::fs::remove_dir(&j).unwrap(); // сама ссылка, не её содержимое
    }

    #[test]
    fn drives_hide_system() {
        for p in [vec!["Windows"], vec!["PROGRAM FILES", "x"], vec!["Users", "me", "AppData", "Roaming"], vec!["$Recycle.Bin"]] {
            assert!(blocked(true, &p), "{p:?}");
            assert!(!blocked(false, &p));
        }
        assert!(!blocked(true, &["Users", "me", "Documents"]));
        for rel in ["Windows", "windows/System32", "Windows.", "Windows ", "PROGRA~1", "Users/x/AppData"] {
            assert!(matches!(code(list_dir("dC", rel, true)), 404 | 409), "{rel}");
        }
        assert_eq!(code(list_dir("dC", "", false)), 409); // диски выключены в настройках
        assert_eq!(code(list_dir("system32", "", true)), 409);
        assert_eq!(code(list_dir("dC", "", true)), 200);
        // папка данных Nyx закрыта через любой корень
        let data = realpath(&crate::config::data_dir()).unwrap();
        let root = Root { id: "x".into(), label: "x".into(), path: data.parent().unwrap().into(), drive: false };
        let want = if data.join("config.json").exists() { 409 } else { 404 }; // на чистом ПК файла ещё нет
        assert_eq!(code(resolve_in(&root, &format!("{}/config.json", base_name(&data)))), want);
        assert_eq!(code(resolve_in(&root, &base_name(&data))), 409);
    }

    #[test]
    fn outbox() {
        let t = Tmp::new();
        let p = t.0.join("send.bin");
        std::fs::write(&p, b"xyz").unwrap();
        let store = t.0.join("outbox.json");
        let o = Outbox::new(Some(store.clone()));
        let s = |p: &Path| p.to_string_lossy().into_owned();
        assert!(o.stage(&[s(&t.0), r"\\srv\x\y.txt".into()])["id"].is_null()); // папку и сеть не берём
        let st = o.stage(&[s(&p), s(&t.0)]);
        assert_eq!(st["names"], json!(["send.bin"]));
        assert!(o.list().is_empty()); // до «Отправить» телефон не видит
        assert_eq!(o.commit(st["id"].as_str().unwrap()), ["send.bin"]);
        assert!(o.commit(st["id"].as_str().unwrap()).is_empty());
        let id = o.list()[0]["id"].as_str().unwrap().to_string();
        assert_eq!(o.read(&id, 0).ok().unwrap(), b"xyz");
        assert_eq!(code(o.read("nope", 0)), 404);
        let again = Outbox::new(Some(store)); // после перезапуска список на месте
        assert_eq!(again.list()[0]["got"], true);
        let first = id.clone();
        std::fs::write(&p, b"xyz-longer").unwrap();
        assert_eq!(again.list()[0]["size"], 10); // файл дописали — размер новый
        let st = again.stage(&[s(&p)]);
        assert_eq!(again.commit(st["id"].as_str().unwrap()), ["send.bin"]); // перетащили снова — отправляем снова
        let l = again.list();
        assert_eq!((l.len(), &l[0]["got"], &l[0]["size"]), (1, &json!(false), &json!(10)));
        assert_eq!(code(again.read(&first, 0)), 404);
        std::fs::write(&p, b"xyz-even-longer").unwrap(); // телефон ещё не скачал, а файл снова обновили
        assert_eq!(again.list()[0]["size"], 15);
        let st = again.stage(&[s(&p)]);
        assert_eq!(again.commit(st["id"].as_str().unwrap()), ["send.bin"]);
        assert_eq!(again.list().len(), 1); // второй записи нет
        assert_ne!(again.list()[0]["id"], l[0]["id"]);
        let id = again.list()[0]["id"].as_str().unwrap().to_string();
        assert!(again.remove(&id));
        assert_eq!(code(again.read(&id, 0)), 404);
    }

    #[test]
    fn inbox_folder_is_checked() {
        let t = Tmp::new();
        let ok = check_inbox(&t.0.to_string_lossy());
        // папка теста лежит в AppData — туда нельзя; если %TEMP% перенесли, можно
        assert_eq!(ok.is_ok(), !t.0.to_string_lossy().to_lowercase().contains("appdata"));
        for p in ["", "Загрузки", r"C:\Windows", r"C:\Windows\System32", r"C:\нет такой", r"C:\ProgramData"] {
            assert_eq!(code(check_inbox(p)), 400, "{p}");
        }
        assert_eq!(std::fs::read_dir(&t.0).unwrap().count(), 0); // проба за собой убрала
    }

    #[test]
    fn thumbs() {
        let t = Tmp::new();
        let p = t.0.join("red.png");
        image::RgbImage::from_pixel(400, 200, image::Rgb([200, 10, 10])).save(&p).unwrap();
        let img = image::load_from_memory(&thumb_of(&p).ok().unwrap()).unwrap().to_rgba8();
        assert!(img.width() <= THUMB && img.height() <= THUMB);
        let c = img.get_pixel(img.width() / 2, img.height() / 2);
        assert!(c[0] > 150 && c[2] < 60 && c[3] == 255, "{c:?}");
        let mut c = Thumbs::default();
        for i in 0..10u64 {
            c.put((PathBuf::from("x"), i, 0), vec![0; 1 << 20]);
        }
        assert!(c.bytes <= THUMBS_MAX && c.get(&("x".into(), 9, 0)).is_some() && c.get(&("x".into(), 0, 0)).is_none());
    }
}

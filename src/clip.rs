//! Буфер обмена Windows: только текст (как clip.py).
#![allow(non_snake_case)]
use std::time::Duration;

const CF_UNICODETEXT: u32 = 13;
const GMEM_MOVEABLE: u32 = 0x0002;
pub const MAX_CHARS: usize = 100_000;

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(hwnd: isize) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn GetClipboardData(format: u32) -> isize;
    fn SetClipboardData(format: u32, mem: isize) -> isize;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, size: usize) -> isize;
    fn GlobalFree(mem: isize) -> isize;
    fn GlobalLock(mem: isize) -> *mut u16;
    fn GlobalUnlock(mem: isize) -> i32;
    fn GlobalSize(mem: isize) -> usize;
}

/// Открытый буфер обмена; закрывается сам при любом выходе из функции.
struct Clipboard;

impl Clipboard {
    fn open() -> Result<Clipboard, String> {
        for i in 0..10 {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(50)); // занят другой программой — подождём чуть-чуть
            }
            if unsafe { OpenClipboard(0) } != 0 {
                return Ok(Clipboard);
            }
        }
        Err("Буфер обмена занят другой программой, попробуй ещё раз".into())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

pub fn get_text() -> Result<String, String> {
    let _c = Clipboard::open()?;
    unsafe {
        let h = GetClipboardData(CF_UNICODETEXT);
        if h == 0 {
            return Ok(String::new());
        }
        let p = GlobalLock(h);
        if p.is_null() {
            return Ok(String::new());
        }
        // не дальше размера блока: завершающий ноль — на совести чужой программы
        let all = std::slice::from_raw_parts(p, GlobalSize(h) / 2);
        let text = all.split(|c| *c == 0).next().unwrap_or(&[]);
        let text = &text[..text.len().min(MAX_CHARS * 2)];
        let s = String::from_utf16_lossy(text).chars().take(MAX_CHARS).collect();
        GlobalUnlock(h);
        Ok(s)
    }
}

pub fn set_text(text: &str) -> Result<(), String> {
    let data: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        if h == 0 {
            return Err("Не хватило памяти".into());
        }
        let p = GlobalLock(h);
        if p.is_null() {
            GlobalFree(h);
            return Err("Не хватило памяти".into());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        GlobalUnlock(h);
        let _c = match Clipboard::open() {
            Ok(c) => c,
            Err(e) => {
                GlobalFree(h);
                return Err(e);
            }
        };
        EmptyClipboard();
        if SetClipboardData(CF_UNICODETEXT, h) == 0 {
            GlobalFree(h);
            return Err("Windows не дала записать в буфер обмена".into());
        }
        Ok(()) // память теперь принадлежит Windows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowStationW(name: *const u16, flags: u32, access: u32, sa: *const u8) -> isize;
        fn SetProcessWindowStation(h: isize) -> i32;
    }

    /// Запускать отдельно (`cargo test clip -- --ignored`): весь процесс переходит в свою «оконную станцию»
    /// с отдельным буфером обмена, чтобы не стереть то, что скопировал человек.
    #[test]
    #[ignore]
    fn roundtrip_in_private_station() {
        unsafe {
            let st = CreateWindowStationW(std::ptr::null(), 0, 0x37F, std::ptr::null());
            assert!(st != 0 && SetProcessWindowStation(st) != 0, "нет своей оконной станции — настоящий буфер не трогаем");
        }
        assert_eq!(get_text().unwrap(), "");
        for s in ["Привет 👋\nстрока 2", "", "x"] {
            set_text(s).unwrap();
            assert_eq!(get_text().unwrap(), s);
        }
        let long = "я".repeat(MAX_CHARS);
        set_text(&long).unwrap();
        assert_eq!(get_text().unwrap(), long);
    }
}

//! Язык. Русский текст остаётся в коде; английский — в lang/en.json (собирает tools/lang.py).
//! Сервер отвечает телефону и окну по-русски, переводят они сами: языки у них могут быть разные.
//! Здесь — то, что показывает сама Windows: меню значка, уведомления, сообщения.
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

const EN: &str = include_str!("../lang/en.json");
static PREF: AtomicU8 = AtomicU8::new(0); // 0 — как в Windows, 1 — русский, 2 — английский

pub fn set(pref: &str) {
    PREF.store(match pref { "ru" => 1, "en" => 2, _ => 0 }, Ordering::Relaxed);
}

/// Взять выбор из настроек (до запуска сервера и в процессах окна и установщика).
pub fn init() {
    let v = crate::setup::data_dir().and_then(|d| std::fs::read(d.join("config.json")).ok()).and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    set(v.as_ref().and_then(|v| v["lang"].as_str()).unwrap_or(""));
}

pub fn pref() -> &'static str {
    ["auto", "ru", "en"][PREF.load(Ordering::Relaxed) as usize]
}

pub fn en() -> bool {
    match PREF.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        // младшие 10 бит — сам язык: русский, украинский, белорусский, казахский
        _ => !matches!(unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff, 0x19 | 0x22 | 0x23 | 0x3f),
    }
}

pub fn tr(ru: &str, args: &[&str]) -> String {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    let s = if en() { MAP.get_or_init(|| serde_json::from_str(EN).unwrap_or_default()).get(ru).map_or(ru, |s| s) } else { ru };
    fill(s, args)
}

fn fill(s: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some((a, b)) = rest.split_once('{') {
        out.push_str(a);
        match b.split_once('}').and_then(|(n, tail)| Some((*args.get(n.parse::<usize>().ok()?)?, tail))) {
            Some((v, tail)) => { out.push_str(v); rest = tail; }
            None => { out.push('{'); rest = b; }
        }
    }
    out + rest
}

/// Вставить язык в страницу: словарь нужен только английской.
pub fn page(html: &str) -> String {
    let (l, d) = if en() { ("en", EN) } else { ("ru", "{}") };
    html.replacen("/*LANG*/", &format!("const LANG = '{l}', EN = {d};\n{}", include_str!("../ui/lang.js")), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_not_reparsed() {
        assert_eq!(fill("{0} из {1}", &["{1}", "б"]), "{1} из б");
        assert_eq!(fill("{ {n} {5}", &["а"]), "{ {n} {5}");
    }

    /// Каждая фраза, которую показывает Windows, есть в словаре.
    #[test]
    fn native_texts_are_translated() {
        let map: HashMap<String, String> = serde_json::from_str(EN).unwrap();
        let mut n = 0;
        for src in [include_str!("main.rs"), include_str!("tray.rs"), include_str!("window.rs"), include_str!("setup.rs"), include_str!("auth.rs")] {
            for part in src.replace("_str(", "(").split("tr(\"").skip(1) {
                let key = part.split("\", &[").next().unwrap().replace("\\n", "\n");
                assert!(map.contains_key(&key), "нет перевода: {key}");
                n += 1;
            }
        }
        assert!(n >= 10, "{n}");
    }
}

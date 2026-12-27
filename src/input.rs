//! Мышь и клавиатура ПК с телефона (как inputs.py): стандартный SendInput, без драйверов.
//!   {"t":"move","dx":5,"dy":-3} · {"t":"abs","x":0.5,"y":0.25} · {"t":"click","b":"left","n":2}
//!   {"t":"down"|"up","b":"left"} · {"t":"scroll","dy":-2} · {"t":"text","s":"привет"} · {"t":"key","k":"ctrl+c"}
#![allow(non_snake_case)]
use serde_json::Value;

#[repr(C)]
#[derive(Clone, Copy)]
struct MouseInput {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct KeyInput {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
union Body {
    mouse: MouseInput,
    key: KeyInput,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Input {
    kind: u32,
    body: Body,
}
const _: () = assert!(std::mem::size_of::<Input>() == 40); // размер INPUT на x64

#[link(name = "user32")]
unsafe extern "system" {
    fn SendInput(n: u32, inputs: *const Input, size: i32) -> u32;
    fn SetCursorPos(x: i32, y: i32) -> i32;
    fn GetSystemMetrics(i: i32) -> i32;
}

const KEYUP: u32 = 0x2;
const UNICODE: u32 = 0x4;
const EXTENDED: u32 = 0x1;

fn mouse(flags: u32, dx: i32, dy: i32, data: i32) -> Input {
    Input { kind: 0, body: Body { mouse: MouseInput { dx, dy, data: data as u32, flags, time: 0, extra: 0 } } }
}

fn key(vk: u16, scan: u16, flags: u32) -> Input {
    Input { kind: 1, body: Body { key: KeyInput { vk, scan, flags, time: 0, extra: 0 } } }
}

fn send(list: &[Input]) {
    if !list.is_empty() {
        unsafe { SendInput(list.len() as u32, list.as_ptr(), std::mem::size_of::<Input>() as i32) };
    }
}

/// Размер основного монитора в настоящих пикселях (его левый верхний угол в Windows всегда 0,0).
pub fn primary_size() -> (i32, i32) {
    unsafe { (GetSystemMetrics(0).max(1), GetSystemMetrics(1).max(1)) }
}

/// (виртуальный код, «расширенная» клавиша).
fn vk(name: &str) -> Result<(u16, bool), String> {
    let n = name.to_lowercase();
    Ok(match n.as_str() {
        "enter" => (0x0D, false),
        "backspace" => (0x08, false),
        "tab" => (0x09, false),
        "esc" => (0x1B, false),
        "space" => (0x20, false),
        "delete" => (0x2E, true),
        "left" => (0x25, true),
        "up" => (0x26, true),
        "right" => (0x27, true),
        "down" => (0x28, true),
        "home" => (0x24, true),
        "end" => (0x23, true),
        "pageup" => (0x21, true),
        "pagedown" => (0x22, true),
        "win" => (0x5B, true),
        "ctrl" => (0x11, false),
        "alt" => (0x12, false),
        "shift" => (0x10, false),
        "volup" => (0xAF, false),
        "voldown" => (0xAE, false),
        "mute" => (0xAD, false),
        "playpause" => (0xB3, false),
        "next" => (0xB0, false),
        "prev" => (0xB1, false),
        _ => {
            let b = n.as_bytes();
            if b.len() == 1 && b[0].is_ascii_alphanumeric() {
                (b[0].to_ascii_uppercase() as u16, false) // буквы и цифры: код = ASCII заглавной
            } else if let Some(f) = n.strip_prefix('f').and_then(|x| x.parse::<u16>().ok()).filter(|f| (1..=12).contains(f)) {
                (0x6F + f, false)
            } else {
                return Err(format!("неизвестная клавиша: {n}"));
            }
        }
    })
}

/// «ctrl+c», «alt+tab», «win+d» — нажать и отпустить в правильном порядке.
fn combo(s: &str) -> Result<Vec<Input>, String> {
    let keys = s.split('+').filter(|k| !k.is_empty()).map(vk).collect::<Result<Vec<_>, _>>()?;
    if keys.len() > 5 {
        return Err("слишком длинное сочетание клавиш".into()); // иначе одна команда = тысячи нажатий
    }
    let ext = |e: bool| if e { EXTENDED } else { 0 };
    let down = keys.iter().map(|(v, e)| key(*v, 0, ext(*e)));
    Ok(down.chain(keys.iter().rev().map(|(v, e)| key(*v, 0, ext(*e) | KEYUP))).collect())
}

fn text(s: &str) -> Vec<Input> {
    let mut out = vec![];
    for ch in s.chars().take(2000) {
        if ch == '\n' {
            out.extend([key(0x0D, 0, 0), key(0x0D, 0, KEYUP)]);
            continue;
        }
        // эмодзи — две половинки UTF-16
        for u in ch.encode_utf16(&mut [0; 2]) {
            out.extend([key(0, *u, UNICODE), key(0, *u, UNICODE | KEYUP)]);
        }
    }
    out
}

fn num(c: &Value, k: &str) -> Result<Option<f64>, String> {
    match c.get(k) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).map(Some).ok_or_else(|| "Неверный запрос".into()),
    }
}

fn button(c: &Value) -> Result<(u32, u32), String> {
    match c.get("b").map_or(Some("left"), |b| b.as_str()) {
        Some("left") => Ok((0x02, 0x04)),
        Some("right") => Ok((0x08, 0x10)),
        Some("middle") => Ok((0x20, 0x40)),
        _ => Err("неизвестная кнопка".into()),
    }
}

pub fn handle(c: &Value) -> Result<(), String> {
    match c["t"].as_str().unwrap_or("") {
        "move" => {
            let d = |k| num(c, k).map(|v| v.unwrap_or(0.0).clamp(-2000.0, 2000.0) as i32);
            let (dx, dy) = (d("dx")?, d("dy")?);
            if dx != 0 || dy != 0 {
                send(&[mouse(0x1, dx, dy, 0)]);
            }
        }
        "abs" => {
            let (w, h) = primary_size();
            let p = |k, size: i32| -> Result<i32, String> {
                Ok((num(c, k)?.ok_or("Неверный запрос")?.clamp(0.0, 1.0) * (size - 1) as f64).round() as i32)
            };
            let (x, y) = (p("x", w)?, p("y", h)?);
            unsafe { SetCursorPos(x, y) };
        }
        "click" => {
            let (down, up) = button(c)?;
            for _ in 0..num(c, "n")?.unwrap_or(1.0).clamp(1.0, 3.0) as i32 {
                send(&[mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)]);
            }
        }
        t @ ("down" | "up") => {
            let (down, up) = button(c)?;
            send(&[mouse(if t == "down" { down } else { up }, 0, 0, 0)]);
        }
        "scroll" => {
            let d = |k| num(c, k).map(|v| (v.unwrap_or(0.0).clamp(-100.0, 100.0) * 120.0) as i32);
            let (dy, dx) = (d("dy")?, d("dx")?);
            if dy != 0 {
                send(&[mouse(0x0800, 0, 0, -dy)]);
            }
            if dx != 0 {
                send(&[mouse(0x1000, 0, 0, dx)]);
            }
        }
        "text" => send(&text(c["s"].as_str().ok_or("Неверный запрос")?)),
        "key" => send(&combo(c["k"].as_str().ok_or("Неверный запрос")?)?),
        t => return Err(format!("неизвестная команда: {t}")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Только разбор: сами тесты ничего не нажимают и мышь не двигают.
    #[test]
    fn parsing() {
        assert_eq!(combo("ctrl+shift+esc").unwrap().len(), 6);
        assert_eq!(vk("F12").unwrap().0, 0x7B);
        assert_eq!(vk("c").unwrap().0, b'C' as u16);
        for bad in ["ctrl+фу", "f13", "a+b+c+d+e+f"] {
            assert!(combo(bad).is_err(), "{bad}");
        }
        assert_eq!(text("я\n👋").len(), 2 + 2 + 4);
        assert_eq!(text(&"x".repeat(9000)).len(), 4000);
        use serde_json::json;
        for bad in [json!({}), json!({"t": "x"}), json!({"t": "abs", "x": "1", "y": 0}), json!({"t": "abs"}),
                    json!({"t": "click", "b": "nope"}), json!({"t": "move", "dx": "5"}), json!({"t": "text"}), json!({"t": "key", "k": 5})] {
            assert!(handle(&bad).is_err(), "{bad}");
        }
    }
}

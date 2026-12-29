//! Экран ПК на телефоне: кто смотрит, съёмка в отдельном потоке, подстройка под сеть, снимок для главной.
//!
//! Новое приложение получает H.264 с видеокарты (video.rs), а курсор — отдельными сообщениями: телефон рисует его
//! сам, без задержки сжатия. Старое приложение и ПК без аппаратного кодировщика получают JPEG.
//! Никто не смотрит или телефон свёрнут — поток съёмки завершается.
#![allow(non_snake_case)]
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use tokio::sync::mpsc;

use crate::config::lk;
use crate::video;

pub const MAX_VIEWERS: usize = 4;
const QUEUE: usize = 128;
const STALL_MS: u64 = 2000; // телефон столько не подтверждает кадры — остальных зрителей им не держим
const LOST_MS: u64 = 5000; // и столько — подтверждение уже не придёт: начинаем с ключевого, иначе ждали бы друг друга вечно
const KEY_AGAIN: Duration = Duration::from_secs(1); // ключевой кадр просили, а его всё нет — просим снова
const LAG_MS: u64 = 200; // задержка выросла на столько сверх обычной для этой сети — сеть не успевает
const MIN_BITRATE: u32 = 1_000_000;

#[derive(Clone)]
pub enum Out {
    Video { n: u32, key: bool, data: Arc<Vec<u8>> },
    Jpeg(Arc<Vec<u8>>),
    /// Доли экрана 0..65535; видим ли курсор (игры его прячут).
    Cursor(u16, u16, bool),
    State(Arc<String>),
}

pub struct Viewer {
    pub v2: bool, // новое приложение; иначе — просто JPEG, как у Python-версии
    h264: bool,
    fps: AtomicU32,
    quality: u32, // проценты от обычного битрейта: 40 — экономить трафик, 160 — чётче
    tx: mpsc::Sender<Out>,
    flight: Mutex<Flight>,
    synced: AtomicBool, // получил ключевой кадр, дальше можно слать разницу
}

/// Кадры в пути и обычная задержка сети: у далёкого телефона (Tailscale) она большая сама по себе,
/// поэтому «сеть не успевает» — это рост над обычной, а не просто много кадров в пути.
#[derive(Default)]
struct Flight {
    sent: VecDeque<(u32, u64)>, // (номер кадра, когда отправлен)
    low: [Option<u64>; 2],      // наименьшая задержка: в текущие 30 с и в предыдущие
    since: u64,
}

impl Flight {
    fn ack(&mut self, n: u32, now: u64) {
        while self.sent.front().is_some_and(|f| f.0 <= n) {
            let (k, at) = self.sent.pop_front().unwrap();
            if k == n {
                if now - self.since > 30_000 {
                    self.low = [None, self.low[0]];
                    self.since = now;
                }
                let d = now.saturating_sub(at);
                self.low[0] = Some(self.low[0].map_or(d, |l| l.min(d)));
            }
        }
    }
    /// Сколько ждёт самый старый неподтверждённый кадр.
    fn age(&self, now: u64) -> u64 {
        self.sent.front().map_or(0, |f| now.saturating_sub(f.1))
    }
    fn lagging(&self, now: u64) -> bool {
        let base = self.low.iter().flatten().min().copied().unwrap_or(0);
        self.age(now) > base + LAG_MS || self.sent.len() > QUEUE / 2
    }
}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
fn ms() -> u64 {
    START.elapsed().as_millis() as u64
}

pub fn clamp_fps(v: Option<i64>) -> u32 {
    match v {
        Some(30) => 30,
        Some(60) => 60,
        _ => 15,
    }
}

fn max_bitrate(fps: u32) -> u32 {
    match fps {
        60 => 12_000_000,
        30 => 8_000_000,
        _ => 5_000_000,
    }
}

/// «Качество» из настроек телефона: 0 — экономно, 1 — обычно, 2 — чётче.
fn quality(v: Option<i64>) -> u32 {
    match v {
        Some(0) => 40,
        Some(2) => 160,
        _ => 100,
    }
}

impl Viewer {
    pub fn set_fps(&self, v: Option<i64>) {
        self.fps.store(clamp_fps(v), Relaxed);
    }

    /// Телефон показал кадр n.
    pub fn ack(&self, n: u32) {
        lk(&self.flight).ack(n, ms());
    }

    /// Декодер телефона сбился — нужен ключевой кадр.
    pub fn resync(&self) {
        lk(&self.flight).sent.clear();
        self.synced.store(false, Relaxed);
    }

    /// Телефон перестал подтверждать кадры: сначала не ждём его, а потом начинаем для него заново.
    fn check_stall(&self, now: u64) {
        let age = lk(&self.flight).age(now);
        if age > LOST_MS {
            self.resync();
        } else if age > STALL_MS {
            self.synced.store(false, Relaxed);
        }
    }

    /// Готов начать с ключевого кадра: старое подтверждено и в очереди есть место.
    fn wants_key(&self) -> bool {
        !self.synced.load(Relaxed) && lk(&self.flight).sent.is_empty() && self.roomy()
    }

    fn roomy(&self) -> bool {
        self.tx.capacity() > QUEUE / 2
    }
}

#[derive(Default)]
struct HubState {
    viewers: Vec<Arc<Viewer>>,
    video_on: bool, // поток H.264 запущен
    jpeg_on: bool,
    jpeg_until: Option<Instant>, // видео с видеокарты не вышло — до этого времени всем JPEG, потом пробуем снова
}

impl HubState {
    fn video_for(&self, v: &Viewer) -> bool {
        v.h264 && self.jpeg_until.is_none_or(|t| Instant::now() >= t)
    }
}

#[derive(Default)]
pub struct Hub {
    st: Mutex<HubState>,
}

pub static HUB: LazyLock<Arc<Hub>> = LazyLock::new(Default::default);

impl Hub {
    /// Кто-то смотрит экран.
    pub fn watched(&self) -> bool {
        !lk(&self.st).viewers.is_empty()
    }

    pub fn join(self: &Arc<Self>, v2: bool, h264: bool, fps: Option<i64>, q: Option<i64>) -> Option<(Arc<Viewer>, mpsc::Receiver<Out>)> {
        let (tx, rx) = mpsc::channel(QUEUE);
        let v = Arc::new(Viewer {
            v2, h264: v2 && h264, fps: AtomicU32::new(clamp_fps(fps)), quality: quality(q), tx, flight: Mutex::default(),
            synced: AtomicBool::new(false),
        });
        let mut st = lk(&self.st);
        if st.viewers.len() >= MAX_VIEWERS {
            return None;
        }
        st.viewers.push(v.clone());
        self.start(&mut st);
        Some((v, rx))
    }

    pub fn leave(&self, v: &Arc<Viewer>) {
        lk(&self.st).viewers.retain(|x| !Arc::ptr_eq(x, v)); // потоки съёмки сами увидят, что смотреть некому
    }

    /// Запустить нужные потоки съёмки (под замком: не появится второго).
    fn start(self: &Arc<Self>, st: &mut HubState) {
        if !st.video_on && st.viewers.iter().any(|v| st.video_for(v)) {
            st.video_on = true;
            let hub = self.clone();
            std::thread::spawn(move || {
                let _done = Done(&hub, true);
                video_loop(&hub);
            });
        }
        if !st.jpeg_on && st.viewers.iter().any(|v| !st.video_for(v)) {
            st.jpeg_on = true;
            let hub = self.clone();
            std::thread::spawn(move || {
                let _done = Done(&hub, false);
                jpeg_loop(&hub);
            });
        }
    }

    fn list(&self, video: bool) -> Vec<Arc<Viewer>> {
        let st = lk(&self.st);
        st.viewers.iter().filter(|v| st.video_for(v) == video).cloned().collect()
    }
}

/// Поток съёмки кончился (или упал): снимаем отметку, а если за это время пришёл зритель — запускаем снова.
struct Done<'a>(&'a Arc<Hub>, bool);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            std::thread::sleep(Duration::from_millis(500));
        }
        let mut st = lk(&self.0.st);
        if self.1 { st.video_on = false } else { st.jpeg_on = false }
        self.0.start(&mut st);
    }
}

// ---------------------------------------------------------------- Windows
#[repr(C)]
#[derive(Default)]
struct CursorInfo {
    size: u32,
    flags: u32,
    cursor: isize,
    x: i32,
    y: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetCursorInfo(i: *mut CursorInfo) -> i32;
    fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> isize;
    fn CloseDesktop(h: isize) -> i32;
    fn GetUserObjectInformationW(h: isize, index: i32, buf: *mut u16, len: u32, need: *mut u32) -> i32;
    fn GetDC(h: isize) -> isize;
    fn ReleaseDC(h: isize, dc: isize) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: isize) -> isize;
    fn CreateCompatibleBitmap(dc: isize, w: i32, h: i32) -> isize;
    fn SelectObject(dc: isize, obj: isize) -> isize;
    fn SetStretchBltMode(dc: isize, mode: i32) -> i32;
    fn StretchBlt(dst: isize, x: i32, y: i32, w: i32, h: i32, src: isize, sx: i32, sy: i32, sw: i32, sh: i32, rop: u32) -> i32;
    fn GetDIBits(dc: isize, bmp: isize, start: u32, lines: u32, bits: *mut u8, bmi: *mut core::ffi::c_void, usage: u32) -> i32;
    fn DeleteObject(o: isize) -> i32;
    fn DeleteDC(dc: isize) -> i32;
}
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
    fn timeEndPeriod(ms: u32) -> u32;
}

/// Точные таймеры Windows (1 мс вместо 15) — только пока идёт поток.
struct FineTimer;
impl FineTimer {
    fn new() -> FineTimer {
        unsafe { timeBeginPeriod(1) };
        FineTimer
    }
}
impl Drop for FineTimer {
    fn drop(&mut self) {
        unsafe { timeEndPeriod(1) };
    }
}

/// Курсор в долях экрана 0..65535 и виден ли он на основном мониторе.
fn cursor() -> (u16, u16, bool) {
    let mut i = CursorInfo { size: std::mem::size_of::<CursorInfo>() as u32, ..Default::default() };
    if unsafe { GetCursorInfo(&mut i) } == 0 {
        return (0, 0, false);
    }
    let (w, h) = crate::input::primary_size();
    let on = (0..w).contains(&i.x) && (0..h).contains(&i.y);
    let part = |v: i32, size: i32| (v.clamp(0, size - 1) as i64 * 65535 / (size - 1).max(1) as i64) as u16;
    (part(i.x, w), part(i.y, h), on && i.flags & 1 != 0)
}

/// false — ПК заблокирован или открыт запрос UAC: защищённый стол снять нельзя, а старую картинку
/// выдавать за живую нельзя тем более.
pub fn on_user_desktop() -> bool {
    unsafe {
        let h = OpenInputDesktop(0, 0, 1);
        if h == 0 {
            return false;
        }
        let mut buf = [0u16; 64];
        let ok = GetUserObjectInformationW(h, 2, buf.as_mut_ptr(), 128, std::ptr::null_mut());
        CloseDesktop(h);
        let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
        ok == 0 || String::from_utf16_lossy(&buf[..n]).eq_ignore_ascii_case("default")
    }
}

fn test_pattern() -> bool {
    cfg!(test) || std::env::var_os("NYX_TEST_PATTERN").is_some()
}

/// Основной монитор через GDI, уменьшенный до w×h; пиксели BGRA.
pub fn grab_bgra(w: i32, h: i32) -> Option<Vec<u8>> {
    if test_pattern() {
        return Some([40, 160, 40, 255].repeat((w * h) as usize));
    }
    if !on_user_desktop() {
        return None;
    }
    let (sw, sh) = crate::input::primary_size();
    let mut px = vec![0u8; (w * h * 4) as usize];
    let ok = unsafe {
        let screen = GetDC(0);
        let dc = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bmp);
        SetStretchBltMode(dc, 4); // HALFTONE — сглаживание при уменьшении
        let ok = StretchBlt(dc, 0, 0, w, h, screen, 0, 0, sw, sh, 0x00CC_0020) != 0;
        SelectObject(dc, old);
        let mut bmi = [0u32; 14]; // BITMAPINFOHEADER: 32 бита, строки сверху вниз
        bmi[0] = 40;
        bmi[1] = w as u32;
        bmi[2] = -h as u32;
        bmi[3] = 1 | 32 << 16;
        let n = if bmp != 0 { GetDIBits(dc, bmp, 0, h as u32, px.as_mut_ptr(), bmi.as_mut_ptr() as _, 0) } else { 0 };
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(0, screen);
        ok && n != 0
    };
    ok.then_some(px)
}

/// Снимок основного монитора шириной не больше width, с курсором.
fn grab_rgb(width: u32) -> Option<image::RgbImage> {
    let (sw, sh) = crate::input::primary_size();
    let w = (width as i32).min(sw).max(1);
    let h = ((sh as i64 * w as i64 / sw as i64) as i32).max(1);
    let px = grab_bgra(w, h)?;
    let mut img = image::RgbImage::from_fn(w as u32, h as u32, |x, y| {
        let i = ((y * w as u32 + x) * 4) as usize;
        image::Rgb([px[i + 2], px[i + 1], px[i]])
    });
    let (cx, cy, on) = cursor();
    if on && !test_pattern() {
        dot(&mut img, cx as i64 * (w - 1) as i64 / 65535, cy as i64 * (h - 1) as i64 / 65535);
    }
    Some(img)
}

/// Курсор на картинке: белый кружок с тёмным ободком и фиолетовой точкой.
fn dot(img: &mut image::RgbImage, cx: i64, cy: i64) {
    let r = (img.width() as i64 / 220).max(4);
    for y in cy - r - 2..=cy + r + 2 {
        for x in cx - r - 2..=cx + r + 2 {
            let d = (x - cx).pow(2) + (y - cy).pow(2);
            let c = match d {
                _ if d <= 4 => [168, 85, 247],
                _ if d <= r * r => [255, 255, 255],
                _ if d <= (r + 2).pow(2) => [20, 10, 40],
                _ => continue,
            };
            if x >= 0 && y >= 0 && x < img.width() as i64 && y < img.height() as i64 {
                img.put_pixel(x as u32, y as u32, image::Rgb(c));
            }
        }
    }
}

fn jpeg(img: &image::RgbImage, quality: u8) -> Option<Vec<u8>> {
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(img).ok()?;
    Some(out)
}

/// Один кадр для главной и скриншотов.
pub fn snapshot(width: u32) -> Option<Vec<u8>> {
    jpeg(&grab_rgb(width)?, if width > 1000 { 85 } else { 70 })
}

// ---------------------------------------------------------------- H.264
/// Битрейт под сеть: отстаёт — сразу вниз, долго всё хорошо — понемногу вверх.
struct Rate {
    now: u32,
    max: u32,
    changed: Instant,
}

impl Rate {
    fn new(max: u32) -> Rate {
        Rate { now: max / 2, max, changed: Instant::now() }
    }
    fn update(&mut self, congested: bool, t: Instant) {
        let since = t.saturating_duration_since(self.changed);
        let next = if congested && since > Duration::from_millis(500) {
            (self.now / 10 * 7).max(MIN_BITRATE)
        } else if !congested && since > Duration::from_secs(2) {
            (self.now / 100 * 120).min(self.max)
        } else {
            return;
        };
        self.now = next;
        self.changed = t;
    }
}

fn state(v: serde_json::Value) -> Out {
    Out::State(Arc::new(v.to_string()))
}

fn send_all(vs: &[Arc<Viewer>], m: Out) {
    for v in vs {
        let _ = v.tx.try_send(m.clone());
    }
}

/// Раздать сжатый кадр. Кто ещё не начал — ждёт ключевого.
fn deliver(vs: &[Arc<Viewer>], p: video::Packet, n: u32) {
    let data = Arc::new(p.data);
    for v in vs {
        if p.key && !v.synced.load(Relaxed) && v.roomy() {
            lk(&v.flight).sent.clear(); // с ключевого всё начинается заново
            v.synced.store(true, Relaxed);
        }
        if !v.synced.load(Relaxed) {
            continue;
        }
        if v.tx.try_send(Out::Video { n, key: p.key, data: data.clone() }).is_ok() {
            lk(&v.flight).sent.push_back((n, ms()));
        } else {
            v.synced.store(false, Relaxed); // очередь полна — после паузы начнёт с ключевого
        }
    }
}

/// Видео с видеокарты не вышло: на время переводим всех на JPEG (поток JPEG запустит Done).
fn use_jpeg(hub: &Hub, secs: u64, why: &str) {
    eprintln!("Nyx: видео с видеокарты недоступно ({why}), пока показываю картинками");
    lk(&hub.st).jpeg_until = Some(Instant::now() + Duration::from_secs(secs));
}

fn video_loop(hub: &Hub) {
    let _t = FineTimer::new();
    let _mf = match video::Mf::start() {
        Ok(m) => m,
        Err(e) => return use_jpeg(hub, 600, &e.message()),
    };
    let mut pipe: Option<(video::Pipeline, u32)> = None; // и её частота
    let (mut fails, mut frame) = (0, 0u32);
    let mut rate = Rate::new(max_bitrate(15));
    let (mut dirty, mut refine) = (false, 0); // есть несжатое изменение; сколько раз ещё «дочистить» картинку
    let (mut due, mut last_enc) = (Instant::now(), Instant::now());
    let mut desk_at: Option<Instant> = None;
    let mut stuck: Option<Instant> = None; // с какого момента кодировщик не берёт кадры
    let mut key_asked: Option<Instant> = None; // ключевой уже в пути — не просить на каждом шаге
    let mut greeted: Vec<Arc<Viewer>> = vec![]; // кому уже сказали размер и курсор
    let (mut cur, mut cur_at) = ((0, 0, false), Instant::now());
    let mut out = vec![];
    loop {
        let vs = hub.list(true);
        if vs.is_empty() {
            return;
        }
        let now = Instant::now();
        if desk_at.is_none_or(|t| now - t > Duration::from_millis(500)) {
            desk_at = Some(now);
            if !on_user_desktop() {
                pipe = None;
                send_all(&vs, state(json!({"state": "locked"})));
                std::thread::sleep(Duration::from_millis(500));
                desk_at = None;
                continue;
            }
        }
        let fps = vs.iter().map(|v| v.fps.load(Relaxed)).max().unwrap_or(15);
        let top = max_bitrate(fps) / 100 * vs.iter().map(|v| v.quality).max().unwrap_or(100);
        if rate.max != top {
            rate = Rate { max: top, now: rate.now.min(top), changed: now };
        }
        if pipe.as_ref().is_none_or(|p| p.1 != fps) {
            pipe = None; // сначала освободить старый захват: второй на тот же экран Windows не даст
            match video::Pipeline::new(fps, rate.now) {
                Ok(p) => {
                    greeted.clear();
                    vs.iter().for_each(|v| v.resync());
                    pipe = Some((p, fps));
                    out.clear();
                    (dirty, due, key_asked) = (false, now, None);
                    stuck = None;
                }
                Err(e) if e.encoder => return use_jpeg(hub, 600, &e.err.message()), // кодировщик не подходит
                Err(e) => {
                    // экран временно не снять (игра меняет режим, монитор просыпается) — или нельзя вовсе (RDP)
                    fails += 1;
                    if fails >= 10 {
                        return use_jpeg(hub, 60, &e.err.message());
                    }
                    if fails == 2 {
                        send_all(&vs, state(json!({"state": "wait"}))); // старый кадр за живой не выдаём
                    }
                    std::thread::sleep(Duration::from_millis(300));
                    continue;
                }
            }
        }
        let Some((p, _)) = pipe.as_mut() else { continue };
        let gap = Duration::from_secs(1) / fps;

        // курсор — не чаще кадров: у игровой мыши до 1000 движений в секунду, телефону столько не нужно
        for v in vs.iter().filter(|v| !greeted.iter().any(|g| Arc::ptr_eq(g, v))) {
            let _ = v.tx.try_send(state(json!({"state": "video", "w": p.size.0, "h": p.size.1, "encoder": p.encoder_name()})));
            let _ = v.tx.try_send(Out::Cursor(cur.0, cur.1, cur.2));
        }
        if greeted.len() != vs.len() || !greeted.iter().zip(&vs).all(|(a, b)| Arc::ptr_eq(a, b)) {
            greeted = vs.clone();
        }
        if now >= cur_at {
            let c = cursor();
            if c != cur {
                (cur, cur_at) = (c, now + gap);
                for v in vs.iter().filter(|v| v.roomy()) {
                    let _ = v.tx.try_send(Out::Cursor(c.0, c.1, c.2));
                }
            }
        }

        let step = (|| -> windows::core::Result<()> {
            p.poll(&mut out)?;
            for pk in out.drain(..) {
                fails = 0;
                frame += 1;
                if pk.key {
                    key_asked = None;
                }
                deliver(&vs, pk, frame);
            }
            if now >= due && !p.ready() {
                // кодировщик молчит (сбросился драйвер видеокарты) — картинка застыла бы навсегда: создаём заново, потом JPEG
                if now - *stuck.get_or_insert(now) > Duration::from_secs(3) {
                    fails += 3;
                    return Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "кодировщик не отвечает"));
                }
            } else if now >= due {
                stuck = None;
            }
            if now < due || !p.ready() {
                // рано или кодировщик занят: снимать нечего, только забираем готовое
                let nap = if p.busy() || now >= due { Duration::from_millis(1) } else { (due - now).min(Duration::from_millis(8)) };
                std::thread::sleep(nap);
                return Ok(());
            }
            match p.grab(Duration::from_millis(if p.busy() { 1 } else { 12 }))? {
                // после мелочи хватит одного повтора: каждый — почти целый кадр, и курсор, мигающий в тексте, слал бы их без конца.
                // max — чтобы он не отменил дочистку после большого движения
                video::Grab::Image { small } => (dirty, refine) = (true, if small { refine.max(1) } else { 4 }),
                video::Grab::Pointer if !dirty => due = Instant::now() + gap,
                _ => {}
            }
            let now = Instant::now();
            let t = ms();
            vs.iter().for_each(|v| v.check_stall(t));
            let congested = vs.iter().any(|v| v.synced.load(Relaxed) && lk(&v.flight).lagging(t));
            rate.update(congested, now);
            p.set_bitrate(rate.now);
            if congested {
                std::thread::sleep(Duration::from_millis(2));
                return Ok(());
            }
            // отставший вернётся с ключевым кадром, когда подтвердит всё старое; новый — сразу
            let key = key_asked.is_none_or(|t| now - t > KEY_AGAIN) && vs.iter().any(|v| v.wants_key());
            // экран замер — ещё несколько раз сжимаем то же самое: текст после движения становится чётким
            let polish = !dirty && refine > 0 && now - last_enc > Duration::from_millis(120);
            if p.has_image() && (dirty || key || polish) {
                p.encode(key)?;
                if key {
                    key_asked = Some(now);
                    refine = refine.max(1); // многие декодеры показывают кадр, только когда придёт следующий
                }
                if polish {
                    refine -= 1;
                }
                (dirty, last_enc) = (false, now);
                due = if now - due > gap { now + gap } else { due + gap };
            }
            Ok(())
        })();
        if let Err(e) = step {
            // сменилось разрешение, полный экран, UAC — съёмку создаём заново; но если кадров так и нет — картинками
            fails += 1;
            if fails >= 10 {
                return use_jpeg(hub, 60, &e.message());
            }
            pipe = None;
            std::thread::sleep(Duration::from_millis(100));
            desk_at = None;
        }
    }
}

// ---------------------------------------------------------------- JPEG: старое приложение или ПК без кодировщика
fn jpeg_loop(hub: &Arc<Hub>) {
    let _t = FineTimer::new();
    let mut last: Option<image::RgbImage> = None;
    let mut sent_at = Instant::now();
    loop {
        hub.start(&mut lk(&hub.st)); // вышел срок «пока картинками» — снова пробуем видео
        let vs = hub.list(false);
        if vs.is_empty() {
            return;
        }
        let t0 = Instant::now();
        let fps = vs.iter().map(|v| v.fps.load(Relaxed)).max().unwrap_or(15).min(30);
        match grab_rgb(1280) {
            Some(img) => {
                // не изменилось — не шлём; раз в 2 с всё равно, для новых зрителей и на случай потерь
                if last.as_ref() != Some(&img) || t0 - sent_at > Duration::from_secs(2) {
                    if let Some(j) = jpeg(&img, 60) {
                        let j = Arc::new(j);
                        for v in &vs {
                            if v.tx.capacity() > QUEUE - 2 {
                                let _ = v.tx.try_send(Out::Jpeg(j.clone())); // не успевает — кадр пропускаем
                            }
                        }
                        sent_at = t0;
                    }
                    last = Some(img);
                }
            }
            None => {
                last = None;
                for v in vs.iter().filter(|v| v.v2) {
                    let _ = v.tx.try_send(state(json!({"state": "locked"})));
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        std::thread::sleep((Duration::from_secs(1) / fps).saturating_sub(t0.elapsed()).max(Duration::from_millis(1)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_follows_network() {
        let t = Instant::now();
        let mut r = Rate { now: 12_000_000, max: 12_000_000, changed: t };
        for i in 1..40 {
            r.update(true, t + Duration::from_millis(600 * i));
        }
        assert_eq!(r.now, MIN_BITRATE);
        let t = r.changed;
        for i in 1..40 {
            r.update(false, t + Duration::from_millis(2100 * i));
        }
        assert_eq!(r.now, 12_000_000);
        assert_eq!((clamp_fps(Some(60)), clamp_fps(Some(7)), clamp_fps(None)), (60, 15, 15));
    }

    #[test]
    fn frames_start_with_key_and_acks_count() {
        // поток съёмки тут не нужен: зритель собран без Hub
        let (tx, mut rx) = mpsc::channel(QUEUE);
        let v = Arc::new(Viewer { v2: true, h264: true, fps: AtomicU32::new(60), quality: 100, tx, flight: Mutex::default(), synced: AtomicBool::new(false) });
        let vs = [v.clone()];
        let p = |key| video::Packet { key, data: vec![1] };
        deliver(&vs, p(false), 5);
        assert!(rx.try_recv().is_err()); // до ключевого — ничего
        deliver(&vs, p(true), 6);
        deliver(&vs, p(false), 7);
        let left = || lk(&v.flight).sent.len();
        v.ack(5); // уже неактуальное
        assert_eq!(left(), 2);
        v.ack(7);
        assert_eq!(left(), 0);
        for n in 8..8 + QUEUE as u32 {
            deliver(&vs, p(false), n);
        }
        assert!(!v.synced.load(Relaxed)); // очередь переполнилась
        v.resync();
        assert!(!v.wants_key()); // пока очередь полна, ключевых не просим — иначе они пошли бы потоком
        while rx.try_recv().is_ok() {}
        assert!(v.wants_key());
    }

    /// Телефон придержал последний кадр и не подтвердил его: раньше картинка застывала навсегда.
    #[test]
    fn lost_ack_does_not_freeze_forever() {
        let (tx, mut rx) = mpsc::channel(QUEUE);
        let v = Arc::new(Viewer { v2: true, h264: true, fps: AtomicU32::new(30), quality: 100, tx, flight: Mutex::default(), synced: AtomicBool::new(false) });
        deliver(&[v.clone()], video::Packet { key: true, data: vec![1] }, 1);
        while rx.try_recv().is_ok() {}
        let t = ms();
        v.check_stall(t + STALL_MS / 2);
        assert!(v.synced.load(Relaxed));
        v.check_stall(t + STALL_MS + 100);
        assert!(!v.synced.load(Relaxed) && !v.wants_key());
        v.check_stall(t + LOST_MS + 100);
        assert!(v.wants_key());
    }

    #[test]
    fn far_phone_is_not_congestion() {
        let mut f = Flight::default();
        // Tailscale: 250 мс туда-обратно, 60 кадров в секунду — это норма
        for i in 0..200u32 {
            let t = i as u64 * 16;
            f.sent.push_back((i, t));
            if i >= 16 {
                f.ack(i - 16, t);
                assert!(!f.lagging(t), "{i}");
            }
        }
        assert!(f.lagging(200 * 16 + 300)); // а вот теперь подтверждений нет
    }

    #[test]
    fn viewers_capped_and_snapshot() {
        let hub = Arc::new(Hub::default());
        lk(&hub.st).jpeg_on = true; // не запускать съёмку в тесте
        let all: Vec<_> = (0..MAX_VIEWERS).map(|_| hub.join(false, false, None, None).unwrap()).collect();
        assert!(hub.join(false, false, None, None).is_none());
        hub.leave(&all[0].0);
        assert!(hub.join(false, false, None, None).is_some());
        let j = snapshot(480).unwrap();
        assert_eq!(image::load_from_memory(&j).unwrap().width(), 480);
    }
}

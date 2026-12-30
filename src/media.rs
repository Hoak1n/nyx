//! Музыка на ПК: что играет (то же, что показывает Windows на клавише громкости), пауза/треки и громкость.
//! Работаем только по запросу телефона: сама по себе эта часть ничего не опрашивает.
use crate::config::lk;
use std::cell::RefCell;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::Interface;

const WAIT: Duration = Duration::from_millis(2500);
const ART_MAX: u32 = 8 * 1024 * 1024;
const ART_SIDE: u32 = 240;

type Job = Box<dyn FnOnce() + Send>;

/// Свой поток для плеера и свой для громкости: плеер может зависнуть — тогда ждёт только он, а не сервер и не громкость.
struct Worker {
    tx: SyncSender<Job>,
    since: Arc<Mutex<Option<Instant>>>, // когда взялся за текущее дело
}
static PLAYER: Mutex<Option<Worker>> = Mutex::new(None);
static SOUND: Mutex<Option<Worker>> = Mutex::new(None);
const STUCK: Duration = Duration::from_secs(10);

fn spawn() -> Option<Worker> {
    let (tx, rx) = sync_channel::<Job>(4);
    let since = Arc::new(Mutex::new(None));
    let s = since.clone();
    std::thread::Builder::new().name("nyx-media".into()).spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        while let Ok(j) = rx.recv() {
            *lk(&s) = Some(Instant::now());
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(j));
            *lk(&s) = None;
        }
    }).ok()?;
    Some(Worker { tx, since })
}

fn on_worker<T: Send + 'static>(who: &Mutex<Option<Worker>>, f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let bad = || "Плеер на ПК не отвечает".to_string();
    let (tx, rx) = sync_channel(1);
    {
        let mut w = lk(who);
        // застрял — берём новый поток; старый закончится сам, когда его отпустит
        if w.as_ref().is_none_or(|w| lk(&w.since).is_some_and(|t| t.elapsed() > STUCK)) {
            *w = spawn();
        }
        let asked = Instant::now();
        let job: Job = Box::new(move || {
            // телефон уже получил ошибку: опоздавшая «пауза» только удивит
            if asked.elapsed() < WAIT {
                let _ = tx.send(f());
            }
        });
        w.as_ref().ok_or_else(bad)?.tx.try_send(job).map_err(|_| bad())?;
    }
    rx.recv_timeout(WAIT).map_err(|_| bad())
}

fn session() -> Option<Session> {
    thread_local!(static M: RefCell<Option<Manager>> = const { RefCell::new(None) });
    M.with_borrow_mut(|m| {
        if m.is_none() {
            *m = Manager::RequestAsync().ok()?.join().ok();
        }
        m.as_ref()?.GetCurrentSession().ok()
    })
}

fn volume() -> Option<IAudioEndpointVolume> {
    // каждый раз заново: наушники могли подключить или отключить
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?.Activate(CLSCTX_ALL, None).ok()
    }
}

/// Громкость самого плеера — та же, что в «Микшере громкости» Windows. Смотрим все устройства: плеер может играть не в главное.
fn own_volume(app: &str) -> Vec<ISimpleAudioVolume> {
    let mut all: Vec<(u32, ISimpleAudioVolume)> = vec![];
    let mut scan = || unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devs = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..devs.GetCount()? {
            let Ok(list) = devs.Item(i).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)).and_then(|m| m.GetSessionEnumerator()) else { continue };
            for k in 0..list.GetCount().unwrap_or(0) {
                let Ok(s) = list.GetSession(k).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                if s.GetState().is_ok_and(|x| x != AudioSessionStateExpired) && let (Ok(pid), Ok(v)) = (s.GetProcessId(), s.cast()) {
                    all.push((pid, v));
                }
            }
        }
        Ok::<_, windows::core::Error>(())
    };
    let _ = scan();
    let mut pids: Vec<u32> = all.iter().map(|x| x.0).collect();
    pids.sort_unstable();
    pids.dedup();
    let mine = crate::front::pids_of(app, &pids);
    all.into_iter().filter(|x| mine.contains(&x.0)).map(|x| x.1).collect()
}

/// Название и исполнитель — чужой текст: слишком длинный обрезаем.
fn short(s: windows::core::Result<windows::core::HSTRING>) -> String {
    s.map(|s| s.to_string_lossy().trim().chars().take(200).collect()).unwrap_or_default()
}

/// Метка обложки: сменился трек — телефон загрузит новую.
fn art_key(title: &str, artist: &str) -> String {
    use sha2::Digest;
    hex::encode(&sha2::Sha256::digest(format!("{title}\0{artist}"))[..8])
}

fn read_pc() -> (Option<u32>, bool) {
    let Some(v) = volume() else { return (None, false) };
    unsafe { (v.GetMasterVolumeLevelScalar().ok().map(|x| (x * 100.0).round() as u32), v.GetMute().is_ok_and(|m| m.as_bool())) }
}

fn read_own(app: &str) -> (Option<u32>, bool) {
    let l = own_volume(app);
    let loud = l.iter().filter_map(|v| unsafe { v.GetMasterVolume() }.ok()).reduce(f32::max);
    (loud.map(|x| (x * 100.0).round() as u32), !l.is_empty() && l.iter().all(|v| unsafe { v.GetMute() }.is_ok_and(|m| m.as_bool())))
}

/// Чей плеер сейчас играет; пусто — никто.
fn player_app() -> String {
    let Some(s) = session() else { return String::new() };
    let title = s.TryGetMediaPropertiesAsync().ok().and_then(|p| p.join().ok()).map(|p| short(p.Title())).unwrap_or_default();
    if title.is_empty() { String::new() } else { s.SourceAppUserModelId().map(|a| a.to_string_lossy()).unwrap_or_default() }
}

fn read_player() -> Value {
    let mut out = json!({"playing": false, "title": null, "artist": null, "art": null});
    let Some(s) = session() else { return out };
    let Some(p) = s.TryGetMediaPropertiesAsync().ok().and_then(|p| p.join().ok()) else { return out };
    let (title, artist) = (short(p.Title()), short(p.Artist()));
    if title.is_empty() {
        return out;
    }
    if let Ok(i) = s.GetPlaybackInfo() {
        out["playing"] = json!(i.PlaybackStatus().is_ok_and(|x| x == Status::Playing));
        if let Ok(c) = i.Controls() {
            out["next"] = json!(c.IsNextEnabled().unwrap_or(false));
            out["prev"] = json!(c.IsPreviousEnabled().unwrap_or(false));
        }
    }
    if p.Thumbnail().is_ok() {
        out["art"] = json!(art_key(&title, &artist));
    }
    out["title"] = json!(title);
    out["artist"] = json!(artist);
    out
}

pub fn get() -> Result<Value, String> {
    let player = on_worker(&PLAYER, || (read_player(), player_app()));
    let app = player.as_ref().ok().map(|p| p.1.clone());
    let sound = on_worker(&SOUND, move || (read_pc(), app.filter(|a| !a.is_empty()).map(|a| read_own(&a))));
    if let (Err(e), Err(_)) = (&player, &sound) {
        return Err(e.clone());
    }
    let hung = player.is_err();
    let mut out = player.map(|p| p.0).unwrap_or_else(|_| json!({"playing": false, "title": null, "artist": null, "art": null}));
    let (pc, own) = sound.unwrap_or(((None, false), None));
    // играет плеер — громкость только его; если Windows её не даёт, ползунка не будет: менять вместо неё весь ПК нельзя
    let (vol, muted) = own.map(|(v, m)| (v, m || pc.1)).unwrap_or(if hung { (None, false) } else { pc }); // весь ПК без звука — плеер тоже не слышно
    out["volume"] = json!(vol);
    out["muted"] = json!(muted);
    out["own"] = json!(own.is_some()); // громкость плеера, а не всего ПК; поля нет — старый Nyx, там всегда весь ПК
    out["pc_muted"] = json!(pc.1);
    Ok(out)
}

fn read_art(key: &str) -> Option<Vec<u8>> {
    let p = session()?.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    if art_key(&short(p.Title()), &short(p.Artist())) != key {
        return None; // трек уже сменился
    }
    let st = p.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let n = u32::try_from(st.Size().ok()?).ok().filter(|n| *n > 0 && *n <= ART_MAX)?;
    let b = st.ReadAsync(&Buffer::Create(n).ok()?, n, InputStreamOptions::None).ok()?.join().ok()?;
    let mut raw = vec![0u8; b.Length().ok()? as usize];
    DataReader::FromBuffer(&b).ok()?.ReadBytes(&mut raw).ok()?;
    Some(raw)
}

/// Обложка трека (JPEG). Ok(None) — картинка негодная, Err — сейчас не вышло (плеер занят, трек уже другой).
pub fn art(key: &str) -> Result<Option<Vec<u8>>, String> {
    static LAST: Mutex<Option<(String, Vec<u8>)>> = Mutex::new(None);
    if let Some((k, b)) = lk(&LAST).as_ref() {
        if k == key {
            return Ok(Some(b.clone()));
        }
    }
    let k = key.to_string();
    let raw = on_worker(&PLAYER, move || read_art(&k))?.ok_or("Обложки нет")?;
    let Some(jpg) = small(raw) else { return Ok(None) };
    *lk(&LAST) = Some((key.to_string(), jpg.clone()));
    Ok(Some(jpg))
}

fn small(raw: Vec<u8>) -> Option<Vec<u8>> {
    // картинку даёт плеер: раскрываем с пределом, чтобы «бомба» не съела память
    let mut r = image::ImageReader::new(std::io::Cursor::new(raw)).with_guessed_format().ok()?;
    let mut lim = image::Limits::default();
    (lim.max_image_width, lim.max_image_height, lim.max_alloc) = (Some(4096), Some(4096), Some(80 << 20));
    r.limits(lim);
    let img = r.decode().ok()?;
    let img = if img.width().max(img.height()) > ART_SIDE { img.thumbnail(ART_SIDE, ART_SIDE) } else { img };
    let mut out = std::io::Cursor::new(vec![]);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82).encode_image(&img.to_rgb8()).ok()?;
    Some(out.into_inner())
}

/// play | next | prev | show (открыть окно плеера) | volume (v: 0–100) | mute — громкость плеера, а если ничего не играет — всего ПК;
/// mute_pc — весь ПК. own — телефон показывал громкость плеера: если плеер успел закрыться, весь ПК не трогаем.
/// Отвечаем сразу новым состоянием.
pub fn cmd(what: &str, v: Option<f64>, own: bool) -> Result<Value, String> {
    let vol = match (what, v) {
        ("volume", Some(v)) if v.is_finite() => Some((v.clamp(0.0, 100.0) / 100.0) as f32),
        ("play" | "next" | "prev" | "mute" | "mute_pc" | "show", _) => None,
        _ => return Err("Неверный запрос".into()),
    };
    let done = if matches!(what, "mute" | "mute_pc" | "volume") {
        let app = if what == "mute_pc" { String::new() } else { on_worker(&PLAYER, player_app)? };
        if own && app.is_empty() && what != "mute_pc" {
            return Err("На ПК сейчас ничего не играет".into());
        }
        on_worker(&SOUND, move || {
            if !app.is_empty() {
                let l = own_volume(&app);
                if l.is_empty() {
                    return Err("Громкость этого плеера Windows отдельно не меняет".into());
                }
                let pc = volume().filter(|v| unsafe { v.GetMute() }.is_ok_and(|m| m.as_bool()));
                let mute = vol.map_or_else(|| pc.is_none() && !l.iter().all(|v| unsafe { v.GetMute() }.is_ok_and(|m| m.as_bool())), |x| x == 0.0);
                if !mute && let Some(pc) = pc {
                    let _ = unsafe { pc.SetMute(false, std::ptr::null()) }; // иначе звук «включили», а его всё равно не слышно
                }
                return Ok(l.iter().fold(false, |ok, v| unsafe {
                    let set = vol.is_none_or(|x| v.SetMasterVolume(x, std::ptr::null()).is_ok());
                    (v.SetMute(mute, std::ptr::null()).is_ok() && set) || ok
                }));
            }
            let v = volume().ok_or("На ПК нет устройства для звука")?;
            Ok::<_, String>(unsafe {
                match vol {
                    Some(x) => v.SetMasterVolumeLevelScalar(x, std::ptr::null()).and_then(|_| v.SetMute(x == 0.0, std::ptr::null())),
                    None => v.GetMute().and_then(|m| v.SetMute(!m.as_bool(), std::ptr::null())),
                }.is_ok()
            })
        })??
    } else {
        let what = what.to_string();
        on_worker(&PLAYER, move || {
            let s = session().ok_or("На ПК сейчас ничего не играет")?;
            if what == "show" {
                let title = s.TryGetMediaPropertiesAsync().ok().and_then(|p| p.join().ok()).map(|p| short(p.Title())).unwrap_or_default();
                return if crate::front::player(&short(s.SourceAppUserModelId()), &title) { Ok(true) } else { Err("Окно плеера не нашлось".into()) };
            }
            Ok::<_, String>(match what.as_str() {
                "play" => s.TryTogglePlayPauseAsync(),
                "next" => s.TrySkipNextAsync(),
                _ => s.TrySkipPreviousAsync(),
            }.and_then(|x| x.join()).unwrap_or(false))
        })??
    };
    if !done {
        return Err("Плеер на ПК не послушался".into());
    }
    get()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Нужен играющий плеер. Ставит ему ту же громкость, что была: cargo test media -- --ignored --nocapture
    #[test]
    #[ignore]
    fn only_the_player_changes() {
        let a = get().unwrap();
        println!("{} own={} vol={} muted={} pc_muted={}", on_worker(&PLAYER, player_app).unwrap(), a["own"], a["volume"], a["muted"], a["pc_muted"]);
        let pc = on_worker(&SOUND, read_pc).unwrap();
        assert_eq!(a["own"], true);
        let v = a["volume"].as_f64().unwrap();
        let b = cmd("volume", Some(v), true).unwrap();
        assert_eq!(b["volume"], a["volume"]);
        assert_eq!(on_worker(&SOUND, read_pc).unwrap(), pc);
    }
}

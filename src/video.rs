//! Экран → H.264 целиком на видеокарте: DXGI Desktop Duplication → видеопроцессор (уменьшение, NV12) →
//! аппаратный кодировщик Media Foundation на ТОЙ ЖЕ карте, к которой подключён монитор.
//! Через процессор картинка не проходит, а вторая (игровая) видеокарта ноутбука не просыпается.
use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{Error, Interface, Result, w};

const MAX_W: u32 = 1920; // больше телефону не нужно, а сети и батарее — лишняя работа
const MAX_H: u32 = 1200;
const POOL: usize = 6; // кадры NV12: кодировщик держит их, пока сжимает
const IN_FLIGHT: usize = 3;

/// Сжатый кадр (Annex B).
pub struct Packet {
    pub key: bool,
    pub data: Vec<u8>,
}

fn fail(msg: &str) -> Error {
    Error::new(windows::Win32::Foundation::E_FAIL, msg)
}

/// COM и Media Foundation для потока съёмки; живёт, пока идёт поток.
pub struct Mf;

impl Mf {
    pub fn start() -> Result<Mf> {
        unsafe {
            // отложенная загрузка (build.rs) без библиотеки уронила бы поток — проверяем сами; тогда экран идёт картинками
            LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        }
        Ok(Mf)
    }
}

impl Drop for Mf {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            windows::Win32::System::Com::CoUninitialize();
        }
    }
}

struct Gpu {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    luid: windows::Win32::Foundation::LUID,
    output: IDXGIOutput1,
    size: (u32, u32),
}

/// Видеокарта, к которой подключён основной монитор.
fn primary_gpu() -> Result<Gpu> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for ai in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(ai) else { break };
            for oi in 0.. {
                let Ok(output) = adapter.EnumOutputs(oi) else { break };
                let r: RECT = output.GetDesc()?.DesktopCoordinates;
                if (r.left, r.top) != (0, 0) || r.right <= 0 {
                    continue; // левый верхний угол основного монитора всегда 0,0
                }
                let (mut dev, mut ctx) = (None, None);
                D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT, None, D3D11_SDK_VERSION,
                    Some(&mut dev), None, Some(&mut ctx))?;
                let (dev, ctx) = (dev.ok_or_else(|| fail("D3D11"))?, ctx.ok_or_else(|| fail("D3D11"))?);
                // кодировщик работает с картой из своих потоков
                let _ = dev.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
                return Ok(Gpu { dev, ctx, luid: adapter.GetDesc1()?.AdapterLuid, output: output.cast()?,
                    size: (r.right as u32, r.bottom as u32) });
            }
        }
    }
    Err(fail("основной монитор не найден"))
}

fn texture(dev: &ID3D11Device, (w, h): (u32, u32), format: DXGI_FORMAT, bind: i32) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: bind as u32,
        CPUAccessFlags: 0, MiscFlags: 0,
    };
    let mut t = None;
    unsafe { dev.CreateTexture2D(&desc, None, Some(&mut t))? };
    t.ok_or_else(|| fail("текстура"))
}

// ---------------------------------------------------------------- уменьшение и перевод в NV12
struct Scaler {
    ctx: ID3D11VideoContext,
    vp: ID3D11VideoProcessor,
    input: ID3D11VideoProcessorInputView,
    out: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
    next: usize,
}

impl Scaler {
    fn new(gpu: &Gpu, src: &ID3D11Texture2D, size: (u32, u32), turn: D3D11_VIDEO_PROCESSOR_ROTATION) -> Result<Scaler> {
        unsafe {
            let vdev: ID3D11VideoDevice = gpu.dev.cast()?;
            let ctx: ID3D11VideoContext = gpu.ctx.cast()?;
            let mut sd = D3D11_TEXTURE2D_DESC::default();
            src.GetDesc(&mut sd);
            let rate = DXGI_RATIONAL { Numerator: 60, Denominator: 1 };
            let en = vdev.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate, InputWidth: sd.Width, InputHeight: sd.Height,
                OutputFrameRate: rate, OutputWidth: size.0, OutputHeight: size.1,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            })?;
            let turned = turn != D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY;
            let mut caps = D3D11_VIDEO_PROCESSOR_CAPS::default();
            en.GetVideoProcessorCaps(&mut caps)?;
            if turned && caps.FeatureCaps & D3D11_VIDEO_PROCESSOR_FEATURE_CAPS_ROTATION.0 as u32 == 0 {
                return Err(fail("видеокарта не умеет поворачивать картинку"));
            }
            let vp = vdev.CreateVideoProcessor(&en, 0)?;
            let mut input = None;
            vdev.CreateVideoProcessorInputView(src, &en, &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0, ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default()
            }, Some(&mut input))?;
            let mut out = vec![];
            for _ in 0..POOL {
                let t = texture(&gpu.dev, size, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET.0)?;
                let mut v = None;
                vdev.CreateVideoProcessorOutputView(&t, &en, &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default()
                }, Some(&mut v))?;
                out.push((t, v.ok_or_else(|| fail("видеопроцессор"))?));
            }
            // вход — обычный RGB; выход — BT.709, 16–235 (так же объявлено в потоке H.264)
            ctx.VideoProcessorSetStreamColorSpace(&vp, 0, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 });
            ctx.VideoProcessorSetOutputColorSpace(&vp, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0b01_0100 });
            if turned {
                ctx.VideoProcessorSetStreamRotation(&vp, 0, true, turn);
            }
            // «улучшения» драйвера (шумодав, резкость) портят текст
            ctx.VideoProcessorSetStreamAutoProcessingMode(&vp, 0, false);
            Ok(Scaler { ctx, vp, input: input.ok_or_else(|| fail("видеопроцессор"))?, out, next: 0 })
        }
    }

    fn run(&mut self) -> Result<ID3D11Texture2D> {
        let (tex, view) = &self.out[self.next];
        self.next = (self.next + 1) % self.out.len();
        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(), pInputSurface: ManuallyDrop::new(Some(self.input.clone())), ..Default::default()
        };
        let r = unsafe { self.ctx.VideoProcessorBlt(&self.vp, view, 0, std::slice::from_ref(&stream)) };
        unsafe { ManuallyDrop::drop(&mut stream.pInputSurface) };
        r?;
        Ok(tex.clone())
    }
}

// ---------------------------------------------------------------- кодировщик
struct Encoder {
    mft: IMFTransform,
    events: IMFMediaEventGenerator,
    codec: Option<ICodecAPI>,
    name: String,
    need: usize,      // сколько кадров кодировщик готов принять
    in_flight: usize, // отдано, но ещё не вернулось сжатым
    t0: Instant,
    bitrate: u32,
}

fn pack(hi: u32, lo: u32) -> u64 {
    (hi as u64) << 32 | lo as u64
}

impl Encoder {
    fn new(gpu: &Gpu, size: (u32, u32), fps: u32, bitrate: u32) -> Result<Encoder> {
        unsafe {
            let out = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1)?;
            let attrs = attrs.ok_or_else(|| fail("MF"))?;
            let l = gpu.luid;
            let mut luid = [0u8; 8];
            luid[..4].copy_from_slice(&l.LowPart.to_ne_bytes());
            luid[4..].copy_from_slice(&l.HighPart.to_ne_bytes());
            attrs.SetBlob(&MFT_ENUM_ADAPTER_LUID, &luid)?; // только кодировщики этой видеокарты
            let (mut list, mut n) = (std::ptr::null_mut(), 0u32);
            MFTEnum2(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, None, Some(&out),
                &attrs, &mut list, &mut n)?;
            let found: Vec<IMFActivate> = (0..n as usize).filter_map(|i| (*list.add(i)).take()).collect();
            CoTaskMemFree(Some(list as *const _));
            let mut last = fail("у видеокарты нет кодировщика H.264");
            for a in &found {
                match Encoder::open(a, gpu, size, fps, bitrate) {
                    Ok(e) => return Ok(e),
                    Err(e) => {
                        let _ = a.ShutdownObject(); // недооткрытый кодировщик держит потоки и память видеокарты
                        last = e;
                    }
                }
            }
            Err(last)
        }
    }

    fn open(a: &IMFActivate, gpu: &Gpu, size: (u32, u32), fps: u32, bitrate: u32) -> Result<Encoder> {
        unsafe {
            let mut name = [0u16; 128];
            let mut len = 0;
            let _ = a.GetString(&MFT_FRIENDLY_NAME_Attribute, &mut name, Some(&mut len));
            let name = String::from_utf16_lossy(&name[..(len as usize).min(name.len())]);
            let mft: IMFTransform = a.ActivateObject()?;
            let at = mft.GetAttributes()?;
            at.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            let _ = at.SetUINT32(&MF_LOW_LATENCY, 1);
            let (mut token, mut man) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut man)?;
            let man = man.ok_or_else(|| fail("MF"))?;
            man.ResetDevice(&gpu.dev, token)?;
            mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, man.as_raw() as usize)?;
            let codec: Option<ICodecAPI> = mft.cast().ok();
            let set = |k: &windows::core::GUID, v: VARIANT| {
                if let Some(c) = &codec {
                    let _ = c.SetValue(k, &v); // чего кодировщик не умеет — пропускаем
                }
            };
            set(&CODECAPI_AVEncCommonRateControlMode, VARIANT::from(eAVEncCommonRateControlMode_CBR.0 as u32));
            set(&CODECAPI_AVEncCommonMeanBitRate, VARIANT::from(bitrate));
            set(&CODECAPI_AVLowLatencyMode, VARIANT::from(true));
            set(&CODECAPI_AVEncMPVDefaultBPictureCount, VARIANT::from(0u32));
            set(&CODECAPI_AVEncMPVGOPSize, VARIANT::from(fps * 600)); // ключевые — по запросу, а не по часам

            // Constrained Baseline: кадры никогда не переставляются — декодер телефона не держит их «про запас»
            let mut set_out = Err(fail("тип выхода"));
            for profile in [eAVEncH264VProfile_ConstrainedBase, eAVEncH264VProfile_Base, eAVEncH264VProfile_Main] {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
                t.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
                t.SetUINT32(&MF_MT_MPEG2_PROFILE, profile.0 as u32)?;
                video_type(&t, size, fps)?;
                set_out = mft.SetOutputType(0, &t, 0);
                if set_out.is_ok() {
                    break;
                }
            }
            set_out?;
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            video_type(&t, size, fps)?;
            mft.SetInputType(0, &t, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Encoder { events: mft.cast()?, mft, codec, name, need: 0, in_flight: 0, t0: Instant::now(), bitrate })
        }
    }

    fn set(&self, k: &windows::core::GUID, v: u32) {
        if let Some(c) = &self.codec {
            let _ = unsafe { c.SetValue(k, &VARIANT::from(v)) };
        }
    }

    fn feed(&mut self, tex: &ID3D11Texture2D, key: bool, fps: u32) -> Result<()> {
        unsafe {
            if key {
                self.set(&CODECAPI_AVEncVideoForceKeyFrame, 1);
            }
            let buf = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, tex, 0, false)?;
            buf.SetCurrentLength(buf.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&buf)?;
            s.SetSampleTime((self.t0.elapsed().as_nanos() / 100) as i64)?;
            s.SetSampleDuration(10_000_000 / fps.max(1) as i64)?;
            self.mft.ProcessInput(0, &s, 0)?;
        }
        self.need -= 1;
        self.in_flight += 1;
        Ok(())
    }

    /// Забрать всё, что кодировщик успел сделать; не ждёт.
    fn poll(&mut self, out: &mut Vec<Packet>) -> Result<()> {
        loop {
            let ev = match unsafe { self.events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(e) => e,
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                Err(e) => return Err(e),
            };
            unsafe { ev.GetStatus()?.ok()? };
            let kind = unsafe { ev.GetType()? } as i32;
            if kind == METransformNeedInput.0 {
                self.need += 1;
            } else if kind == METransformHaveOutput.0 {
                if let Some(p) = self.output()? {
                    self.in_flight = self.in_flight.saturating_sub(1);
                    out.push(p);
                }
            }
        }
    }

    fn output(&mut self) -> Result<Option<Packet>> {
        unsafe {
            let info = self.mft.GetOutputStreamInfo(0)?;
            let own = MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0;
            let mut b = [MFT_OUTPUT_DATA_BUFFER::default()];
            if info.dwFlags & own as u32 == 0 {
                let s = MFCreateSample()?;
                s.AddBuffer(&MFCreateMemoryBuffer(info.cbSize.max(1 << 20))?)?;
                b[0].pSample = ManuallyDrop::new(Some(s));
            }
            let mut st = 0;
            let r = self.mft.ProcessOutput(0, &mut b, &mut st);
            let [mut b] = b;
            let sample = ManuallyDrop::take(&mut b.pSample);
            ManuallyDrop::drop(&mut b.pEvents);
            match r {
                Ok(()) => {}
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let t = self.mft.GetOutputAvailableType(0, 0)?;
                    self.mft.SetOutputType(0, &t, 0)?;
                    return Ok(None);
                }
                Err(e) => return Err(e),
            }
            let Some(s) = sample else { return Ok(None) };
            let buf = s.ConvertToContiguousBuffer()?;
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            buf.Lock(&mut p, None, Some(&mut n))?;
            let data = std::slice::from_raw_parts(p, n as usize).to_vec();
            buf.Unlock()?;
            let key = nal_types(&data).any(|t| t == 5);
            Ok(Some(Packet { key, data }))
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, 0);
            if let Ok(s) = self.mft.cast::<IMFShutdown>() {
                let _ = s.Shutdown(); // иначе асинхронный кодировщик оставляет свои потоки
            }
        }
    }
}

fn video_type(t: &IMFMediaType, (w, h): (u32, u32), fps: u32) -> Result<()> {
    unsafe {
        t.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)
    }
}

/// Начала блоков (NAL) в потоке Annex B: позиция первого байта после 00 00 01.
fn nals(d: &[u8]) -> impl Iterator<Item = usize> + '_ {
    d.windows(3).enumerate().filter(|(_, w)| *w == [0, 0, 1]).map(|(i, _)| i + 3).filter(|i| *i < d.len())
}

fn nal_types(d: &[u8]) -> impl Iterator<Item = u8> + '_ {
    nals(d).map(|i| d[i] & 31)
}

/// Имя кодека для браузера («avc1.42e01f») — из настоящего SPS потока.
#[cfg(test)]
pub fn codec_string(d: &[u8]) -> Option<String> {
    let i = nals(d).find(|i| d[*i] & 31 == 7)?;
    let b = d.get(i + 1..i + 4)?;
    Some(format!("avc1.{:02x}{:02x}{:02x}", b[0], b[1], b[2]))
}

// ---------------------------------------------------------------- всё вместе
/// Что нового на экране.
#[derive(PartialEq)]
pub enum Grab {
    Nothing,
    Pointer, // двинулся только курсор
    Image { small: bool }, // small — изменилась мелочь
}

/// Почему не вышло начать: экран временно недоступен или кодировщик не подходит.
pub struct StartErr {
    pub encoder: bool,
    pub err: Error,
}

enum Source {
    Screen(IDXGIOutputDuplication),
    /// Движущиеся квадраты вместо экрана (NYX_TEST_PATTERN=1): проверка без съёмки настоящего экрана.
    Pattern(u32),
}

pub struct Pipeline {
    gpu: Gpu,
    source: Source,
    last: ID3D11Texture2D, // копия последнего кадра экрана
    filled: bool,          // в last уже есть картинка (пустую чёрную не показываем)
    born: Instant,
    turned: bool,
    scaler: Scaler,
    enc: Encoder,
    pub size: (u32, u32),
    fps: u32,
}

/// Изменилась мелочь — мигнул курсор в тексте, сменились секунды на часах: меньше сотой доли экрана и ничего не сдвинулось.
/// Windows не сказала — считаем изменение большим.
fn small_change(dup: &IDXGIOutputDuplication, (w, h): (u32, u32)) -> bool {
    let (mut moves, mut rects, mut n) = ([DXGI_OUTDUPL_MOVE_RECT::default(); 1], [RECT::default(); 32], 0u32);
    unsafe {
        if dup.GetFrameMoveRects(size_of_val(&moves) as u32, moves.as_mut_ptr(), &mut n).is_err() || n > 0
            || dup.GetFrameDirtyRects(size_of_val(&rects) as u32, rects.as_mut_ptr(), &mut n).is_err() {
            return false;
        }
    }
    is_small(&rects[..(n as usize / size_of::<RECT>()).min(rects.len())], (w, h))
}

fn is_small(rects: &[RECT], (w, h): (u32, u32)) -> bool {
    let area: i64 = rects.iter().map(|r| (r.right - r.left).max(0) as i64 * (r.bottom - r.top).max(0) as i64).sum();
    !rects.is_empty() && area * 100 < w as i64 * h as i64
}

fn fit((w, h): (u32, u32)) -> (u32, u32) {
    let k = (MAX_W as f64 / w as f64).min(MAX_H as f64 / h as f64).min(1.0);
    let even = |v: u32| (((v as f64 * k) / 2.0).round() as u32 * 2).max(2);
    (even(w), even(h))
}

impl Pipeline {
    pub fn new(fps: u32, bitrate: u32) -> std::result::Result<Pipeline, StartErr> {
        let (gpu, source, tex, turn) = Pipeline::capture().map_err(|err| StartErr { encoder: false, err })?;
        Pipeline::build(gpu, source, tex, turn, fps, bitrate).map_err(|err| StartErr { encoder: true, err })
    }

    fn capture() -> Result<(Gpu, Source, (u32, u32), D3D11_VIDEO_PROCESSOR_ROTATION)> {
        let gpu = primary_gpu()?;
        let source = if std::env::var_os("NYX_TEST_PATTERN").is_some() || cfg!(test) {
            Source::Pattern(0)
        } else {
            Source::Screen(unsafe { gpu.output.DuplicateOutput(&gpu.dev)? })
        };
        // у повёрнутого монитора Windows отдаёт картинку неповёрнутой — крутим сами
        let (mut tex, mut turn) = (gpu.size, D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY);
        if let Source::Screen(d) = &source {
            let desc = unsafe { d.GetDesc() };
            tex = (desc.ModeDesc.Width, desc.ModeDesc.Height);
            turn = match desc.Rotation {
                DXGI_MODE_ROTATION_ROTATE90 => D3D11_VIDEO_PROCESSOR_ROTATION_90,
                DXGI_MODE_ROTATION_ROTATE180 => D3D11_VIDEO_PROCESSOR_ROTATION_180,
                DXGI_MODE_ROTATION_ROTATE270 => D3D11_VIDEO_PROCESSOR_ROTATION_270,
                _ => turn,
            };
            let sideways = matches!(desc.Rotation, DXGI_MODE_ROTATION_ROTATE90 | DXGI_MODE_ROTATION_ROTATE270);
            if sideways && tex == gpu.size {
                tex = (tex.1, tex.0); // размер режима бывает и уже повёрнутым — приводим к неповёрнутому
            }
            if tex != if sideways { (gpu.size.1, gpu.size.0) } else { gpu.size } {
                return Err(fail("разрешение экрана как раз меняется")); // попробуем ещё раз через миг
            }
        }
        Ok((gpu, source, tex, turn))
    }

    fn build(gpu: Gpu, source: Source, tex: (u32, u32), turn: D3D11_VIDEO_PROCESSOR_ROTATION, fps: u32, bitrate: u32) -> Result<Pipeline> {
        let size = fit(gpu.size);
        let last = texture(&gpu.dev, tex, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0)?;
        let scaler = Scaler::new(&gpu, &last, size, turn)?;
        let enc = Encoder::new(&gpu, size, fps, bitrate)?;
        Ok(Pipeline { gpu, source, last, scaler, enc, size, fps, filled: false, born: Instant::now(), turned: turn != D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY })
    }

    pub fn encoder_name(&self) -> &str {
        &self.enc.name
    }

    /// Есть что показывать?
    pub fn has_image(&self) -> bool {
        self.filled
    }

    /// Новое на экране. Ждёт не дольше wait. Ошибка — съёмку надо создать заново
    /// (блокировка, UAC, сменилось разрешение, игра перешла в полный экран).
    pub fn grab(&mut self, wait: Duration) -> Result<Grab> {
        let filled = self.filled;
        match &mut self.source {
            Source::Screen(dup) => unsafe {
                let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
                match dup.AcquireNextFrame(wait.as_millis() as u32, &mut info, &mut res) {
                    Ok(()) => {}
                    Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return self.seed(),
                    Err(e) => return Err(e),
                }
                let fresh = info.LastPresentTime != 0; // 0 — двинулся только курсор
                let small = fresh && filled && small_change(dup, self.gpu.size); // спрашивать можно только до ReleaseFrame
                // повёрнутый экран через GDI не заполнить (seed) — берём и первый «пустой» кадр
                let copied = match (&res, fresh || (!filled && self.turned)) {
                    (Some(r), true) => r.cast::<ID3D11Texture2D>().map(|t| self.gpu.ctx.CopyResource(&self.last, &t)),
                    _ => Ok(()),
                };
                drop(res);
                dup.ReleaseFrame()?;
                copied?;
                if fresh || (!filled && self.turned) {
                    self.filled = true;
                    return Ok(Grab::Image { small });
                }
                Ok(match self.seed()? { Grab::Nothing => Grab::Pointer, g => g })
            },
            Source::Pattern(n) => {
                *n += 1;
                let (w, h) = self.gpu.size;
                let fill = |x: u32, y: u32, w: u32, h: u32, bgra: [u8; 4]| {
                    let px = bgra.repeat((w * h) as usize);
                    let r = D3D11_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
                    unsafe { self.gpu.ctx.UpdateSubresource(&self.last, 0, Some(&r), px.as_ptr() as *const _, w * 4, 0) };
                };
                if *n == 1 {
                    fill(0, 0, w, h, [40, 160, 40, 255]); // зелёный фон
                }
                fill(0, 0, 128, 128, [20, 20, 220, 255]); // красный угол — проверка цвета и ориентации
                let x = (*n * 16) % (w - 200);
                fill(0, h / 2, w, 100, [40, 160, 40, 255]);
                fill(x, h / 2, 100, 100, [220, 60, 60, 255]);
                self.filled = true;
                Ok(Grab::Image { small: false })
            }
        }
    }

    /// Экран неподвижен, и Windows ещё не дала ни одного кадра — первую картинку берём обычным снимком.
    fn seed(&mut self) -> Result<Grab> {
        if self.filled || self.turned || self.born.elapsed() < Duration::from_millis(150) {
            return Ok(Grab::Nothing);
        }
        let (w, h) = self.gpu.size;
        let px = crate::screen::grab_bgra(w as i32, h as i32).ok_or_else(|| fail("экран не снять"))?;
        unsafe { self.gpu.ctx.UpdateSubresource(&self.last, 0, None, px.as_ptr() as *const _, w * 4, 0) };
        self.filled = true;
        Ok(Grab::Image { small: false })
    }

    pub fn ready(&self) -> bool {
        self.enc.need > 0 && self.enc.in_flight < IN_FLIGHT
    }

    pub fn busy(&self) -> bool {
        self.enc.in_flight > 0
    }

    /// Сжать последнюю картинку экрана.
    pub fn encode(&mut self, key: bool) -> Result<()> {
        let nv12 = self.scaler.run()?;
        self.enc.feed(&nv12, key, self.fps)
    }

    pub fn poll(&mut self, out: &mut Vec<Packet>) -> Result<()> {
        self.enc.poll(out)
    }

    pub fn set_bitrate(&mut self, b: u32) {
        if b != self.enc.bitrate {
            self.enc.bitrate = b;
            self.enc.set(&CODECAPI_AVEncCommonMeanBitRate, b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_nals() {
        assert_eq!(fit((1920, 1080)), (1920, 1080));
        assert_eq!(fit((2560, 1440)), (1920, 1080));
        assert_eq!(fit((3440, 1440)), (1920, 804));
        assert_eq!(fit((1366, 768)), (1366, 768));
        let r = |w, h| RECT { left: 10, top: 10, right: 10 + w, bottom: 10 + h };
        assert!(is_small(&[r(2, 20), r(100, 30)], (1920, 1080))); // курсор в тексте и часы
        assert!(!is_small(&[r(2, 20), r(300, 100)], (1920, 1080)));
        assert!(!is_small(&[], (1920, 1080))); // не знаем, что изменилось
        let d = [0, 0, 0, 1, 0x67, 0x42, 0xC0, 0x1F, 0, 0, 1, 0x68, 1, 0, 0, 1, 0x65, 9];
        assert_eq!(nal_types(&d).collect::<Vec<_>>(), [7, 8, 5]);
        assert_eq!(codec_string(&d).unwrap(), "avc1.42c01f");
    }

    /// Поворот по часовой: красный левый верхний угол уходит в правый верхний.
    #[test]
    #[ignore]
    fn rotates_clockwise() {
        let _mf = Mf::start().unwrap();
        let mut gpu = primary_gpu().unwrap();
        gpu.size = (1920, 1080);
        let last = texture(&gpu.dev, gpu.size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0).unwrap();
        let px: Vec<u8> = (0..1080 * 1920u32).flat_map(|i| if i / 1920 < 200 && i % 1920 < 200 { [255, 255, 255, 255] } else { [0, 0, 0, 255] }).collect();
        unsafe { gpu.ctx.UpdateSubresource(&last, 0, None, px.as_ptr() as *const _, 1920 * 4, 0) };
        let out = Scaler::new(&gpu, &last, (1080, 1920), D3D11_VIDEO_PROCESSOR_ROTATION_90).unwrap().run().unwrap();
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            out.GetDesc(&mut d);
            (d.Usage, d.BindFlags, d.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
            let mut st = None;
            gpu.dev.CreateTexture2D(&d, None, Some(&mut st)).unwrap();
            let st = st.unwrap();
            gpu.ctx.CopyResource(&st, &out);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            gpu.ctx.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
            let y = |x: usize, y: usize| *(m.pData as *const u8).add(y * m.RowPitch as usize + x);
            let c = [y(50, 50), y(1030, 50), y(50, 1870), y(1030, 1870)];
            assert!(c[1] > 200 && c[0] < 40 && c[2] < 40 && c[3] < 40, "{c:?}");
        }
    }

    /// Настоящий кодировщик видеокарты на нарисованных кадрах (экран не снимается).
    #[test]
    #[ignore]
    fn encodes_pattern() {
        let _mf = Mf::start().unwrap();
        let mut p = Pipeline::new(60, 12_000_000).map_err(|e| e.err).unwrap();
        println!("кодировщик: {}, {:?}", p.encoder_name(), p.size);
        let (mut out, mut lat, mut bytes) = (vec![], vec![], 0);
        for i in 0..180 {
            let t = Instant::now();
            while !p.ready() {
                p.poll(&mut out).unwrap();
                std::thread::sleep(Duration::from_micros(200));
                assert!(t.elapsed() < Duration::from_secs(2), "кодировщик не просит кадр");
            }
            p.grab(Duration::ZERO).unwrap();
            if i == 90 {
                p.set_bitrate(3_000_000);
            }
            let t = Instant::now();
            p.encode(i == 100).unwrap();
            while p.busy() {
                p.poll(&mut out).unwrap();
                std::thread::sleep(Duration::from_micros(200));
                assert!(t.elapsed() < Duration::from_secs(2), "кадр не вышел: кодировщик копит кадры");
            }
            lat.push(t.elapsed());
        }
        assert_eq!(out.len(), 180);
        let keys: Vec<usize> = out.iter().enumerate().filter(|(_, p)| p.key).map(|(i, _)| i).collect();
        bytes += out.iter().map(|p| p.data.len()).sum::<usize>();
        lat.sort();
        println!("ключевые: {keys:?}, {}, всего {} КБ, сжатие кадра: медиана {:?}, худшее {:?}",
            codec_string(&out[0].data).unwrap(), bytes / 1024, lat[90], lat[179]);
        assert_eq!(keys, [0, 100]);
        assert!(nal_types(&out[100].data).any(|t| t == 7), "в ключевом кадре нет SPS — новый зритель не начнёт с него");
    }
}

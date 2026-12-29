//! Канал от Nyx к экрану входа. Открыть его может только пользователь, для которого включили разблокировку, и только с этого ПК.
//! Кто на другом конце, Nyx проверяет сам: владельцем канала должна быть система.
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject};
use windows::core::{HSTRING, PCWSTR, w};
use zeroize::Zeroizing;

use crate::{Shared, pack::Login};

pub const NAME: PCWSTR = w!(r"\\.\pipe\nyx-unlock");
const READ_MS: u32 = 3000;
const LOGIN: Duration = Duration::from_secs(10); // экран входа забирает пароль
const CHECK: Duration = Duration::from_secs(12); // и Windows его проверяет

struct Event(HANDLE);
// SAFETY: дескриптор события можно использовать из любого потока.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}
impl Event {
    fn new() -> Option<Event> {
        unsafe { CreateEventW(None, true, false, None) }.ok().map(Event)
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub struct Server(Arc<Event>);

impl Server {
    pub fn start(shared: Arc<Shared>) -> Option<Server> {
        let stop = Arc::new(Event::new()?);
        let s = stop.clone();
        std::thread::Builder::new().name("nyx-unlock".into()).spawn(move || serve(&shared, &s)).ok()?;
        Some(Server(stop))
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.0.0) };
    }
}

/// SID пользователя записывает установка (HKLM, менять может только администратор).
pub fn allowed_sid() -> Option<String> {
    let mut b = [0u16; 200];
    let mut n = size_of_val(&b) as u32;
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, w!(r"SOFTWARE\Nyx\Unlock"), w!("Sid"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) }.ok().ok()?;
    let s = String::from_utf16_lossy(b.get(..(n as usize / 2).saturating_sub(1))?);
    (s.starts_with("S-1-") && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')).then_some(s)
}

struct Pipe(HANDLE);
impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn create() -> Option<Pipe> {
    let sddl = HSTRING::from(format!("O:SYG:SYD:P(A;;FA;;;SY)(A;;0x12019b;;;{})", allowed_sid()?)); // читать и писать, без создания своих концов
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None).ok()?;
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let h = CreateNamedPipeW(NAME, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                                 PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 64, 4096, 0, Some(&sa));
        LocalFree(Some(HLOCAL(sd.0)));
        (!h.is_invalid()).then_some(Pipe(h))
    }
}

fn stopped(stop: &Event, ms: u32) -> bool {
    unsafe { WaitForSingleObject(stop.0, ms) == WAIT_OBJECT_0 }
}

/// Дождаться операции; None — остановка, срок или ошибка. Незаконченную отменяем и дожидаемся отмены: буфер ещё наш.
fn finish(p: &Pipe, ov: &mut OVERLAPPED, stop: &Event, ms: u32) -> Option<u32> {
    let mut n = 0;
    unsafe {
        let got = WaitForMultipleObjects(&[ov.hEvent, stop.0], false, ms) == WAIT_OBJECT_0;
        if !got {
            let _ = CancelIoEx(p.0, Some(ov));
        }
        let r = GetOverlappedResult(p.0, ov, &mut n, true);
        (got && r.is_ok()).then_some(n)
    }
}

fn serve(shared: &Shared, stop: &Event) {
    let Some(ev) = Event::new() else { return };
    // прежний экран входа мог ещё не отпустить канал
    let pipe = loop {
        if let Some(p) = create() {
            break p;
        }
        if stopped(stop, 500) {
            return;
        }
    };
    while !stopped(stop, 0) {
        let mut ov = OVERLAPPED { hEvent: ev.0, ..Default::default() };
        let _ = unsafe { ResetEvent(ev.0) };
        let ready = match unsafe { ConnectNamedPipe(pipe.0, Some(&mut ov)) } {
            Ok(()) => true,
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => true,
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => finish(&pipe, &mut ov, stop, u32::MAX).is_some(),
            Err(_) => false,
        };
        if ready {
            let answer = talk(&pipe, &ev, shared, stop);
            let mut ov = OVERLAPPED { hEvent: ev.0, ..Default::default() };
            unsafe {
                let _ = ResetEvent(ev.0);
                if WriteFile(pipe.0, Some(&[answer]), None, Some(&mut ov)).is_ok() || windows::core::Error::from_thread().code() == ERROR_IO_PENDING.to_hresult() {
                    let _ = finish(&pipe, &mut ov, stop, 1000);
                }
                // DisconnectNamedPipe выбрасывает непрочитанное: ждём, пока Nyx заберёт ответ и закроет свой конец
                let mut ov = OVERLAPPED { hEvent: ev.0, ..Default::default() };
                let _ = ResetEvent(ev.0);
                let mut rest = [0u8; 1];
                match ReadFile(pipe.0, Some(&mut rest), None, Some(&mut ov)) {
                    Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => _ = finish(&pipe, &mut ov, stop, 1000),
                    _ => {}
                }
            }
        } else if stopped(stop, 200) {
            return;
        }
        let _ = unsafe { DisconnectNamedPipe(pipe.0) };
    }
}

/// Ответ Nyx: 1 — вошли, 2 — пароль неверный, 3 — экран входа его не взял, 4 — не разобрали, 5 — взял, но ответа нет, 6 — Windows отказала по другой причине.
fn talk(p: &Pipe, ev: &Event, shared: &Shared, stop: &Event) -> u8 {
    let mut buf = Zeroizing::new([0u8; 4096]);
    let mut ov = OVERLAPPED { hEvent: ev.0, ..Default::default() };
    let r = unsafe {
        let _ = ResetEvent(ev.0);
        ReadFile(p.0, Some(&mut buf[..]), None, Some(&mut ov))
    };
    if let Err(e) = r && e.code() != ERROR_IO_PENDING.to_hresult() {
        return 4;
    }
    let Some(n) = finish(p, &mut ov, stop, READ_MS) else { return 4 };
    let Some(login) = buf.get(..n as usize).and_then(Login::parse) else { return 4 };
    shared.result.store(0, Ordering::SeqCst);
    *crate::lk(&shared.login) = Some(login);
    let asked = Instant::now();
    if shared.changed() {
        while !stopped(stop, 50) && shared.result.load(Ordering::SeqCst) == 0 {
            // взяли — Windows может проверять долго (домен, сеть); не взяли — столько не ждём
            let taken = crate::lk(&shared.login).is_none();
            if asked.elapsed() > if taken { LOGIN + CHECK } else { LOGIN } {
                break;
            }
        }
    }
    // не взяли вовремя — больше не действует: иначе ПК открылся бы сам когда-нибудь потом
    let taken = crate::lk(&shared.login).take().is_none();
    let answer = match shared.result.load(Ordering::SeqCst) {
        0 if taken => 5,
        0 => 3,
        r => r as u8,
    };
    if answer != 1 {
        shared.changed(); // убрать свою плитку: пользы от неё больше нет
    }
    answer
}

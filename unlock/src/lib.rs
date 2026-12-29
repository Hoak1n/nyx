//! Разблокировка ПК с телефона: поставщик учётных данных для экрана входа Windows (LogonUI, права системы).
//!
//! Своей плитки не показывает и другим способам входа не мешает: пока телефон молчит, у него ноль учётных записей.
//! Nyx присылает имя и пароль по каналу pipe::NAME, модуль один раз отдаёт их Windows, а проверяет пароль сама Windows.
//! Здесь ничего не хранится. Ошибка в этом коде роняла бы экран входа, поэтому никаких unwrap, индексов без проверки и ожиданий без срока.
#![cfg(windows)]
mod pack;
mod pipe;

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_INVALIDARG, E_NOTIMPL, E_POINTER, NTSTATUS, S_FALSE};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::UI::Shell::*;
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, PCWSTR, PWSTR, Ref, Result, implement};

pub const CLSID: GUID = GUID::from_u128(0x6f0c8f5e_3a51_4c0e_9b7a_4e59_5802_71d4);

pub fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Общее для поставщика, его учётной записи и потока канала.
#[derive(Default)]
pub struct Shared {
    /// Пришло от телефона и ещё не отдано Windows.
    pub login: Mutex<Option<pack::Login>>,
    /// Чем кончилась попытка: 0 — ждём, 1 — вошли, 2 — пароль неверный, 6 — Windows отказала по другой причине.
    pub result: AtomicU32,
    events: Mutex<Option<(Events, usize)>>,
}

struct Events(ICredentialProviderEvents);
// SAFETY: Windows разрешает звать CredentialsChanged из любого потока поставщика; ссылка своя, под замком.
unsafe impl Send for Events {}

impl Shared {
    /// Попросить экран входа перечитать учётные записи.
    pub fn changed(&self) -> bool {
        let e = lk(&self.events).as_ref().map(|(e, ctx)| (e.0.clone(), *ctx));
        e.is_some_and(|(e, ctx)| unsafe { e.CredentialsChanged(ctx) }.is_ok())
    }
}

#[implement(ICredentialProvider)]
struct Provider {
    shared: Arc<Shared>,
    scenario: Mutex<CREDENTIAL_PROVIDER_USAGE_SCENARIO>,
    server: Mutex<Option<pipe::Server>>,
}

impl ICredentialProvider_Impl for Provider_Impl {
    fn SetUsageScenario(&self, cpus: CREDENTIAL_PROVIDER_USAGE_SCENARIO, _flags: u32) -> Result<()> {
        // только вход и разблокировка; в окнах «введите пароль» и смене пароля нас нет
        if cpus != CPUS_LOGON && cpus != CPUS_UNLOCK_WORKSTATION {
            return Err(E_NOTIMPL.into());
        }
        *lk(&self.scenario) = cpus;
        Ok(())
    }

    fn SetSerialization(&self, _: *const CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Advise(&self, events: Ref<ICredentialProviderEvents>, ctx: usize) -> Result<()> {
        *lk(&self.shared.events) = events.cloned().map(|e| (Events(e), ctx));
        let mut s = lk(&self.server);
        if s.is_none() {
            *s = pipe::Server::start(self.shared.clone());
        }
        Ok(())
    }

    fn UnAdvise(&self) -> Result<()> {
        *lk(&self.shared.events) = None;
        *lk(&self.server) = None; // просит поток закончить, но не ждёт его
        *lk(&self.shared.login) = None;
        Ok(())
    }

    fn GetFieldDescriptorCount(&self) -> Result<u32> {
        Ok(1)
    }

    fn GetFieldDescriptorAt(&self, i: u32) -> Result<*mut CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR> {
        if i != 0 {
            return Err(E_INVALIDARG.into());
        }
        let label = pack::co_string("Nyx")?;
        let d = CREDENTIAL_PROVIDER_FIELD_DESCRIPTOR { dwFieldID: 0, cpft: CPFT_LARGE_TEXT, pszLabel: label, guidFieldType: GUID::zeroed() };
        pack::co_value(d)
    }

    fn GetCredentialCount(&self, count: *mut u32, default: *mut u32, auto: *mut BOOL) -> Result<()> {
        if count.is_null() || default.is_null() || auto.is_null() {
            return Err(E_POINTER.into());
        }
        let ready = lk(&self.shared.login).is_some();
        unsafe {
            *count = ready as u32;
            *default = if ready { 0 } else { u32::MAX }; // CREDENTIAL_PROVIDER_NO_DEFAULT
            *auto = ready.into();
        }
        Ok(())
    }

    fn GetCredentialAt(&self, i: u32) -> Result<ICredentialProviderCredential> {
        if i != 0 {
            return Err(E_INVALIDARG.into());
        }
        let c: ICredentialProviderCredential2 = Credential { shared: self.shared.clone(), unlock: *lk(&self.scenario) == CPUS_UNLOCK_WORKSTATION }.into();
        c.cast()
    }
}

#[implement(ICredentialProviderCredential2)]
struct Credential {
    shared: Arc<Shared>,
    unlock: bool,
}

impl ICredentialProviderCredential2_Impl for Credential_Impl {
    /// Чья это учётная запись: без этого Windows положила бы её под «Другой пользователь».
    fn GetUserSid(&self) -> Result<PWSTR> {
        pack::co_string(&pipe::allowed_sid().ok_or(E_NOTIMPL)?)
    }
}

impl ICredentialProviderCredential_Impl for Credential_Impl {
    fn Advise(&self, _: Ref<ICredentialProviderCredentialEvents>) -> Result<()> {
        Ok(())
    }
    fn UnAdvise(&self) -> Result<()> {
        Ok(())
    }
    fn SetSelected(&self) -> Result<BOOL> {
        Ok(lk(&self.shared.login).is_some().into())
    }
    fn SetDeselected(&self) -> Result<()> {
        Ok(())
    }
    fn GetFieldState(&self, i: u32, state: *mut CREDENTIAL_PROVIDER_FIELD_STATE, inter: *mut CREDENTIAL_PROVIDER_FIELD_INTERACTIVE_STATE) -> Result<()> {
        if i != 0 || state.is_null() || inter.is_null() {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            *state = CPFS_DISPLAY_IN_BOTH;
            *inter = CPFIS_NONE;
        }
        Ok(())
    }
    fn GetStringValue(&self, i: u32) -> Result<PWSTR> {
        if i != 0 { Err(E_INVALIDARG.into()) } else { pack::co_string("Nyx") }
    }
    fn GetBitmapValue(&self, _: u32) -> Result<HBITMAP> {
        Err(E_NOTIMPL.into())
    }
    fn GetCheckboxValue(&self, _: u32, _: *mut BOOL, _: *mut PWSTR) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetSubmitButtonValue(&self, _: u32) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }
    fn GetComboBoxValueCount(&self, _: u32, _: *mut u32, _: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetComboBoxValueAt(&self, _: u32, _: u32) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }
    fn SetStringValue(&self, _: u32, _: &PCWSTR) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SetCheckboxValue(&self, _: u32, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SetComboBoxSelectedValue(&self, _: u32, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CommandLinkClicked(&self, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetSerialization(&self, response: *mut CREDENTIAL_PROVIDER_GET_SERIALIZATION_RESPONSE, out: *mut CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION,
                        text: *mut PWSTR, icon: *mut CREDENTIAL_PROVIDER_STATUS_ICON) -> Result<()> {
        if response.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *response = CPGSR_NO_CREDENTIAL_NOT_FINISHED;
            if !text.is_null() {
                *text = PWSTR::null();
            }
            if !icon.is_null() {
                *icon = CPSI_NONE;
            }
        }
        // забираем: одна команда телефона — одна попытка входа
        let Some(login) = lk(&self.shared.login).take() else { return Ok(()) };
        let package = pack::negotiate()?; // до пароля: при ошибке его копия осталась бы в памяти
        let (bytes, size) = login.serialize(self.unlock)?;
        unsafe {
            *out = CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION {
                ulAuthenticationPackage: package, clsidCredentialProvider: CLSID, cbSerialization: size, rgbSerialization: bytes,
            };
            *response = CPGSR_RETURN_CREDENTIAL_FINISHED;
        }
        Ok(())
    }

    fn ReportResult(&self, status: NTSTATUS, _: NTSTATUS, text: *mut PWSTR, icon: *mut CREDENTIAL_PROVIDER_STATUS_ICON) -> Result<()> {
        let r = match status.0 as u32 {
            _ if status.is_ok() => 1,
            0xC000_006D | 0xC000_006A => 2, // STATUS_LOGON_FAILURE, STATUS_WRONG_PASSWORD
            _ => 6,
        };
        self.shared.result.store(r, Ordering::SeqCst);
        unsafe {
            if !text.is_null() {
                *text = PWSTR::null(); // что сказать человеку, решит сама Windows
            }
            if !icon.is_null() {
                *icon = CPSI_NONE;
            }
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *out = std::ptr::null_mut() };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let p: ICredentialProvider = Provider { shared: Arc::default(), scenario: Mutex::new(CPUS_INVALID), server: Mutex::new(None) }.into();
        unsafe { p.query(iid, out).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
/// Зовёт COM с верными указателями.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(class: *const GUID, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if class.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    unsafe {
        *out = std::ptr::null_mut();
        if *class != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let f: IClassFactory = Factory.into();
        f.query(iid, out)
    }
}

/// Не выгружаемся: поток канала мог ещё не закончить. LogonUI живёт только до входа.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

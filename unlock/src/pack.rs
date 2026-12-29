//! Имя и пароль в виде, который понимает Windows (KERB_INTERACTIVE_UNLOCK_LOGON), и строки в памяти COM.
use std::mem::{offset_of, size_of};

use windows::Win32::Foundation::{E_INVALIDARG, E_OUTOFMEMORY, HANDLE};
use windows::Win32::Security::Authentication::Identity::{
    KERB_INTERACTIVE_LOGON, KERB_INTERACTIVE_UNLOCK_LOGON, KerbInteractiveLogon, KerbWorkstationUnlockLogon, LSA_STRING, LsaConnectUntrusted,
    LsaDeregisterLogonProcess, LsaLookupAuthenticationPackage,
};
use windows::Win32::System::Com::CoTaskMemAlloc;
use windows::core::{PSTR, PWSTR, Result};
use zeroize::Zeroizing;

const MAX: usize = 512;

pub struct Login {
    pub domain: Zeroizing<Vec<u16>>,
    pub user: Zeroizing<Vec<u16>>,
    pub password: Zeroizing<Vec<u16>>,
}

impl Login {
    /// Сообщение Nyx: домен, имя и пароль в UTF-8, каждый с длиной впереди (u16). Лишнего и недостающего быть не должно.
    pub fn parse(mut b: &[u8]) -> Option<Login> {
        let mut next = || {
            let (n, rest) = b.split_first_chunk::<2>()?;
            let n = u16::from_le_bytes(*n) as usize;
            let s = std::str::from_utf8(rest.get(..n)?).ok()?;
            b = rest.get(n..)?;
            let w = Zeroizing::new(s.encode_utf16().collect::<Vec<u16>>());
            (w.len() <= MAX && !w.contains(&0)).then_some(w)
        };
        let l = Login { domain: next()?, user: next()?, password: next()? };
        (b.is_empty() && !l.user.is_empty()).then_some(l)
    }

    /// Память выделяет COM, освобождает (и затирает) LogonUI. Вместо указателей внутри — смещения от начала.
    pub fn serialize(&self, unlock: bool) -> Result<(*mut u8, u32)> {
        let head = size_of::<KERB_INTERACTIVE_UNLOCK_LOGON>();
        let parts = [&self.domain, &self.user, &self.password];
        let total = head + parts.iter().map(|p| p.len() * 2).sum::<usize>();
        let p = unsafe { CoTaskMemAlloc(total) }.cast::<u8>();
        if p.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        unsafe {
            std::ptr::write_bytes(p, 0, total);
            let k = p.cast::<KERB_INTERACTIVE_UNLOCK_LOGON>();
            (*k).Logon.MessageType = if unlock { KerbWorkstationUnlockLogon } else { KerbInteractiveLogon };
            let mut at = head;
            for (s, field) in parts.iter().zip([offset_of!(KERB_INTERACTIVE_LOGON, LogonDomainName), offset_of!(KERB_INTERACTIVE_LOGON, UserName),
                                               offset_of!(KERB_INTERACTIVE_LOGON, Password)]) {
                let n = s.len() * 2;
                std::ptr::copy_nonoverlapping(s.as_ptr().cast::<u8>(), p.add(at), n);
                let u = p.add(offset_of!(KERB_INTERACTIVE_UNLOCK_LOGON, Logon) + field).cast::<windows::Win32::Foundation::UNICODE_STRING>();
                (*u).Length = n as u16;
                (*u).MaximumLength = n as u16;
                (*u).Buffer = PWSTR(at as *mut u16);
                at += n;
            }
        }
        Ok((p, total as u32))
    }
}

/// Номер пакета проверки «Negotiate».
pub fn negotiate() -> Result<u32> {
    let mut name = *b"Negotiate";
    let s = LSA_STRING { Length: name.len() as u16, MaximumLength: name.len() as u16, Buffer: PSTR(name.as_mut_ptr()) };
    let (mut lsa, mut id) = (HANDLE::default(), 0);
    unsafe {
        LsaConnectUntrusted(&mut lsa).ok()?;
        let r = LsaLookupAuthenticationPackage(lsa, &s, &mut id).ok();
        let _ = LsaDeregisterLogonProcess(lsa);
        r?;
    }
    Ok(id)
}

pub fn co_string(s: &str) -> Result<PWSTR> {
    let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
    let p = unsafe { CoTaskMemAlloc(w.len() * 2) }.cast::<u16>();
    if p.is_null() {
        return Err(E_OUTOFMEMORY.into());
    }
    unsafe { std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len()) };
    Ok(PWSTR(p))
}

pub fn co_value<T>(v: T) -> Result<*mut T> {
    let p = unsafe { CoTaskMemAlloc(size_of::<T>().max(1)) }.cast::<T>();
    if p.is_null() {
        return Err(E_INVALIDARG.into());
    }
    unsafe { p.write(v) };
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(parts: &[&str]) -> Vec<u8> {
        parts.iter().flat_map(|p| [&(p.len() as u16).to_le_bytes()[..], p.as_bytes()].concat()).collect()
    }

    #[test]
    fn reads_only_whole_messages() {
        let m = msg(&["PC", "Имя", "тест 1"]);
        let l = Login::parse(&m).unwrap();
        assert_eq!(String::from_utf16_lossy(&l.user), "Имя");
        for n in 0..m.len() {
            assert!(Login::parse(&m[..n]).is_none(), "{n}");
        }
        assert!(Login::parse(&[&m[..], b"x"].concat()).is_none());
        assert!(Login::parse(&msg(&["PC", "", "p"])).is_none());
        assert!(Login::parse(&msg(&["PC", "a\0b", "p"])).is_none());
    }

    #[test]
    fn packs_with_offsets() {
        let l = Login::parse(&msg(&["PC", "user", "word"])).unwrap();
        let (p, n) = l.serialize(true).unwrap();
        let b = unsafe { std::slice::from_raw_parts(p, n as usize) };
        let k = unsafe { &*p.cast::<KERB_INTERACTIVE_UNLOCK_LOGON>() };
        assert_eq!(k.Logon.MessageType, KerbWorkstationUnlockLogon);
        let at = k.Logon.Password.Buffer.0 as usize;
        assert_eq!(&b[at..at + k.Logon.Password.Length as usize], "word".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
        assert_eq!(at + 8, n as usize);
        assert!(negotiate().is_ok());
    }
}

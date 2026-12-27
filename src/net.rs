//! Кого сервер вообще слушает, какие имена принимает и по каким адресам виден телефону (как net.py).
use std::net::Ipv4Addr;
use std::sync::Mutex;
use std::time::Instant;

use crate::config::lk;

/// Этот ПК, домашние сети и Tailscale. Если порт когда-нибудь окажется открыт в интернет — молчим.
pub fn is_allowed_peer(ip: &std::net::IpAddr) -> bool {
    let v4 = match ip {
        std::net::IpAddr::V4(a) => *a,
        std::net::IpAddr::V6(a) => {
            if a.is_loopback() {
                return true;
            }
            match a.to_ipv4_mapped() {
                Some(m) => m,
                None => return false,
            }
        }
    };
    let [a, b, ..] = v4.octets();
    v4.is_loopback() || a == 10 || (a == 192 && b == 168) || (a == 172 && (16..=31).contains(&b)) || (a == 100 && (64..=127).contains(&b))
}

const LOCAL_SUFFIXES: [&str; 6] = [".local", ".lan", ".home", ".home.arpa", ".internal", ".ts.net"];

/// Защита от DNS rebinding: Host — IP или локальное имя ПК (чужой сайт шлёт Host: evil.com).
pub fn is_allowed_host(host_header: &str) -> bool {
    let mut h = host_header.trim().to_lowercase();
    if h.starts_with('[') {
        h = match h.find(']') {
            Some(i) => h[1..i].to_string(),
            None => String::new(),
        };
    } else if h.matches(':').count() == 1 {
        h = h.split(':').next().unwrap_or("").to_string();
    }
    if h.is_empty() {
        return false;
    }
    if h.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    let h = h.trim_end_matches('.');
    !h.is_empty() && (h == "localhost" || !h.contains('.') || LOCAL_SUFFIXES.iter().any(|s| h.ends_with(s)))
}

// Виртуальные адаптеры, через которые телефон ПК точно не увидит
const SKIP: [&str; 6] = ["vethernet", "virtualbox", "vmware", "loopback", "hyper-v", "wsl"];

/// Чем меньше, тем раньше телефон попробует адрес: дом, потом Tailscale, потом прочие VPN.
fn rank(ip: Ipv4Addr) -> u8 {
    match ip.octets() {
        [192, 168, ..] | [10, ..] => 0,
        [172, b, ..] if (16..=31).contains(&b) => 1,
        [100, b, ..] if (64..=127).contains(&b) => 2,
        _ => 3,
    }
}

/// Адреса включённых адаптеров, лучшие первыми.
fn scan() -> Vec<Ipv4Addr> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024u32;
    for _ in 0..4 {
        let mut buf = vec![0u64; size as usize / 8 + 1];
        size = (buf.len() * 8) as u32;
        let first = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        match unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(first), &mut size) } {
            0 => {}
            111 => continue, // ERROR_BUFFER_OVERFLOW: размер уже подсказан
            _ => return vec![],
        }
        let mut out = vec![];
        let mut a = first as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(ad) = unsafe { a.as_ref() } {
            a = ad.Next;
            let name = unsafe { ad.FriendlyName.to_string() }.unwrap_or_default().to_lowercase();
            if ad.OperStatus != IfOperStatusUp || SKIP.iter().any(|s| name.contains(s)) {
                continue;
            }
            let mut u = ad.FirstUnicastAddress as *const IP_ADAPTER_UNICAST_ADDRESS_LH;
            while let Some(ua) = unsafe { u.as_ref() } {
                u = ua.Next;
                if let Some(sa) = unsafe { (ua.Address.lpSockaddr as *const SOCKADDR_IN).as_ref() } && sa.sin_family == AF_INET {
                    let ip = Ipv4Addr::from(unsafe { sa.sin_addr.S_un.S_addr }.to_ne_bytes());
                    if !ip.is_loopback() && !ip.is_link_local() {
                        out.push(ip);
                    }
                }
            }
        }
        out.sort_by_key(|ip| rank(*ip));
        return out;
    }
    vec![]
}

static CACHE: Mutex<Option<(Instant, Vec<Ipv4Addr>)>> = Mutex::new(None);

pub fn addresses() -> Vec<Ipv4Addr> {
    let mut c = lk(&CACHE);
    if c.as_ref().is_none_or(|c| c.0.elapsed().as_secs() >= 5) {
        *c = Some((Instant::now(), scan()));
    }
    c.as_ref().unwrap().1.clone()
}

/// Для показа в окне: домашняя сеть и Tailscale, без прочих VPN.
pub fn lan_addresses(limit: usize) -> Vec<String> {
    addresses().into_iter().filter(|ip| rank(*ip) < 3).take(limit).map(|ip| ip.to_string()).collect()
}

/// Что лежит в QR-коде: адреса, порт, одноразовый код, номер и ключ ПК.
pub fn qr_payload(port: u16, code: &str, pc_id: &str, pk: &str) -> String {
    let hosts: Vec<String> = addresses().iter().take(4).map(|ip| ip.to_string()).collect();
    serde_json::json!({"nyx": 1, "h": hosts, "p": port, "c": code, "id": pc_id, "k": pk}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peers() {
        for ok in ["127.0.0.1", "192.168.1.5", "10.0.0.2", "172.20.1.1", "100.100.1.1", "::1", "::ffff:192.168.1.9"] {
            assert!(is_allowed_peer(&ok.parse().unwrap()), "{ok}");
        }
        for bad in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "2001:db8::1"] {
            assert!(!is_allowed_peer(&bad.parse().unwrap()), "{bad}");
        }
    }

    #[test]
    fn hosts() {
        for ok in ["192.168.1.5:8765", "127.0.0.1", "[::1]:8765", "localhost:8765", "mypc", "mypc.local", "pc.tail1.ts.net"] {
            assert!(is_allowed_host(ok), "{ok}");
        }
        for bad in ["evil.com", "evil.com:8765", "", "[::1"] {
            assert!(!is_allowed_host(bad), "{bad}");
        }
    }
}

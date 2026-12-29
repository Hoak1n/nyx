//! Процессы и оболочка Windows: пути exe всех процессов, открыть ссылку/файл.
#![allow(non_snake_case)]

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn QueryFullProcessImageNameW(h: isize, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
    fn CloseHandle(h: isize) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(hwnd: isize, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Файл из System32 по полному пути: по короткому имени Windows сначала смотрит в папку программы.
pub fn system32(name: &str) -> std::path::PathBuf {
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut b = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(Some(&mut b)) } as usize;
    let dir = if n == 0 || n > b.len() { r"C:\Windows\System32".into() } else { String::from_utf16_lossy(&b[..n]) };
    std::path::Path::new(&dir).join(name)
}

/// Один и тот же файл или папка: регистр не важен, короткие имена (PROGRA~1) и ссылки раскрываются.
pub fn same_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// Полный путь exe процесса (None — системный/чужой, не открыть).
pub fn exe_of(pid: u32) -> Option<String> {
    if pid == 0 || pid == 4 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(h);
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..size as usize]))
    }
}

/// Открыть ссылку или файл тем, чем Windows открывает его по умолчанию.
pub fn shell_open(target: &str) -> Result<(), ()> {
    let r = unsafe {
        ShellExecuteW(0, wide("open").as_ptr(), wide(target).as_ptr(), std::ptr::null(), std::ptr::null(), 1)
    };
    if r > 32 { Ok(()) } else { Err(()) } // ShellExecute: >32 — успех
}

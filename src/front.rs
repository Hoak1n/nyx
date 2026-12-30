//! Вывести вперёд окно программы, которая сейчас играет музыку.
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, PROPERTYKEY};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
};
use windows::core::{BOOL, GUID, PWSTR};

const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
    unsafe {
        if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_err() {
            (*(lp.0 as *mut Vec<HWND>)).push(h);
        }
    }
    true.into()
}

fn title(h: HWND) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut b) }.max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}

/// Имя программы, как его знает Windows: у окна, а если там пусто — у процесса из магазина приложений.
fn app_id(h: HWND, pid: u32) -> Option<String> {
    unsafe {
        if let Ok(v) = SHGetPropertyStoreForWindow::<IPropertyStore>(h).and_then(|s| s.GetValue(&APP_ID)) {
            let v = v.to_string();
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    store_id(pid)
}

fn exe_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase()
}

/// Плеер назвался именем своей программы? Firefox называет себя номером своей папки.
fn same_exe(exe: &str, app: &str) -> bool {
    let app = app.to_lowercase();
    let firefox = app.len() == 16 && app.bytes().all(|c| c.is_ascii_hexdigit());
    !exe.is_empty() && (exe == app || exe.strip_suffix(".exe") == Some(app.as_str()) || firefox && exe == "firefox.exe")
}

/// Имя программы из магазина приложений.
fn store_id(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut n, mut b) = (256u32, [0u16; 256]);
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr())));
        let _ = CloseHandle(p);
        (r.0 == 0 && n > 1).then(|| String::from_utf16_lossy(&b[..n as usize - 1]))
    }
}

unsafe extern "system" fn every(h: HWND, lp: LPARAM) -> BOOL {
    unsafe { (*(lp.0 as *mut Vec<HWND>)).push(h) };
    true.into()
}

/// Какие из этих процессов — программа, которая назвалась app. Звук у многих плееров играет отдельный процесс без окон,
/// поэтому если имя не совпало, узнаём программу по её окну (и спрятанному тоже) и берём все процессы того же exe.
pub fn pids_of(app: &str, pids: &[u32]) -> Vec<u32> {
    let exe: Vec<(u32, String)> = pids.iter().filter_map(|p| Some((*p, crate::procs::exe_of(*p)?.to_lowercase()))).collect();
    let direct: Vec<u32> = exe.iter().filter(|(p, e)| same_exe(&exe_name(e), app) || store_id(*p).is_some_and(|i| i.eq_ignore_ascii_case(app))).map(|x| x.0).collect();
    if !direct.is_empty() || exe.is_empty() {
        return direct;
    }
    let mut all: Vec<HWND> = vec![];
    unsafe { let _ = EnumWindows(Some(every), LPARAM(&mut all as *mut _ as isize)); }
    let mine = all.into_iter().find_map(|h| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        let e = crate::procs::exe_of(pid)?.to_lowercase();
        // чужие окна не спрашиваем: нужна только программа, у которой сейчас есть звук
        (exe.iter().any(|x| x.1 == e) && app_id(h, pid)?.eq_ignore_ascii_case(app)).then_some(e)
    });
    exe.into_iter().filter(|x| Some(&x.1) == mine.as_ref()).map(|x| x.0).collect()
}

/// Окно плеера: своё у программы, а у браузера — лучше то, где в заголовке эта песня.
fn find(app: &str, song: &str) -> Option<HWND> {
    let mut all: Vec<HWND> = vec![];
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)); }
    let mine: Vec<(HWND, String)> = all.into_iter().filter_map(|h| {
        let name = title(h);
        if name.is_empty() {
            return None;
        }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        let exe = crate::procs::exe_of(pid).map(|p| exe_name(&p)).unwrap_or_default();
        (same_exe(&exe, app) || app_id(h, pid).is_some_and(|i| i.eq_ignore_ascii_case(app))).then_some((h, name))
    }).collect();
    mine.iter().find(|(_, n)| !song.is_empty() && n.contains(song)).or(mine.first()).map(|(h, _)| *h)
}

pub fn player(app: &str, song: &str) -> bool {
    if app.is_empty() {
        return false;
    }
    let Some(h) = find(app, song) else {
        // окна нет (плеер спрятан у часов) — просим Windows открыть саму программу
        let safe = app.contains('!') || app.to_lowercase().ends_with(".exe");
        return safe && !app.contains(['\\', '/', '"', '%']) && crate::procs::shell_open(&format!("shell:AppsFolder\\{app}")).is_ok();
    };
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE); // Async — зависший плеер нас не задержит
        }
        // чужое окно вперёд Windows пускает только того, от кого был последний ввод: шлём пустое движение мыши
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
        SetForegroundWindow(h).as_bool()
    }
}

#[cfg(test)]
mod tests {
    /// Только ищет окна, вперёд ничего не выводит: cargo test front -- --ignored --nocapture
    #[test]
    fn names_of_players() {
        for (exe, app) in [("spotify.exe", "Spotify.exe"), ("chrome.exe", "Chrome"), ("firefox.exe", "308046B0AF4A39CB")] {
            assert!(super::same_exe(exe, app), "{app}");
        }
        for (exe, app) in [("", ""), ("game.exe", "Chrome"), ("chrome.exe", "308046B0AF4A39CB"), ("game.exe", "ru.yandex.desktop.music")] {
            assert!(!super::same_exe(exe, app), "{app}");
        }
    }

    #[test]
    #[ignore]
    fn finds_player() {
        for a in ["Spotify.exe", "Spotify", "308046B0AF4A39CB", "nope.exe"] {
            println!("{a}: {}", super::find(a, "").is_some());
        }
        assert!(super::find("nope.exe", "").is_none());
    }
}

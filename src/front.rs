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
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut n, mut b) = (256u32, [0u16; 256]);
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr())));
        let _ = CloseHandle(p);
        (r.0 == 0 && n > 1).then(|| String::from_utf16_lossy(&b[..n as usize - 1]))
    }
}

/// Окно плеера: своё у программы, а у браузера — лучше то, где в заголовке эта песня.
fn find(app: &str, song: &str) -> Option<HWND> {
    let mut all: Vec<HWND> = vec![];
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)); }
    // Firefox называет себя номером своей папки, а не именем
    let firefox = app.len() == 16 && app.bytes().all(|c| c.is_ascii_hexdigit());
    let mine: Vec<(HWND, String)> = all.into_iter().filter_map(|h| {
        let name = title(h);
        if name.is_empty() {
            return None;
        }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        let exe = crate::procs::exe_of(pid).and_then(|p| p.rsplit(['\\', '/']).next().map(str::to_lowercase)).unwrap_or_default();
        let app = app.to_lowercase();
        let same = !exe.is_empty() && (exe == app || exe.strip_suffix(".exe") == Some(app.as_str()) || firefox && exe == "firefox.exe");
        (same || app_id(h, pid).is_some_and(|i| i.eq_ignore_ascii_case(&app))).then_some((h, name))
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
    #[ignore]
    fn finds_player() {
        for a in ["Spotify.exe", "Spotify", "308046B0AF4A39CB", "nope.exe"] {
            println!("{a}: {}", super::find(a, "").is_some());
        }
        assert!(super::find("nope.exe", "").is_none());
    }
}

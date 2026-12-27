//! Steam: установленные игры (appmanifest_*.acf), что качается, какие игры запущены (как procs.py / watch.py).
use crate::config::lk;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};

/// Не игры: библиотеки, Proton, SDK, обои, VR.
pub static NOT_GAMES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)redistributable|proton|steamworks|steam linux runtime|sdk|dedicated server|soundtrack|wallpaper engine|steamvr").unwrap()
});
static PATH_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""path"\s+"([^"]+)""#).unwrap());

pub fn steam_dir() -> Option<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    for (root, key, val) in [(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
                             (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath")] {
        if let Ok(k) = RegKey::predef(root).open_subkey(key) {
            if let Ok(p) = k.get_value::<String, _>(val) {
                let p = PathBuf::from(p.replace('/', "\\"));
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn read(p: &Path) -> String {
    std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// Папки библиотек Steam (основная + из libraryfolders.vdf).
pub fn libraries() -> Vec<PathBuf> {
    let Some(root) = steam_dir() else { return vec![] };
    let mut libs = vec![root.clone()];
    let vdf = read(&root.join("steamapps").join("libraryfolders.vdf"));
    for c in PATH_RE.captures_iter(&vdf) {
        let p = PathBuf::from(c[1].replace("\\\\", "\\").replace('/', "\\"));
        if !libs.iter().any(|l| l.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
            libs.push(p);
        }
    }
    libs
}

static KV_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""(\w+)"\s+"([^"]*)""#).unwrap());

/// Поля appmanifest: первое вхождение каждого ключа (как re.search в Python).
fn parse_acf(acf: &str) -> std::collections::HashMap<String, String> {
    let mut m = std::collections::HashMap::new();
    for c in KV_RE.captures_iter(acf) {
        m.entry(c[1].to_string()).or_insert_with(|| c[2].to_string());
    }
    m
}

/// Ход загрузки в процентах; None — не качается. Качается = UpdateRunning(256) или UpdateStarted(1024), не на паузе (512).
/// Всё скачано, а флаги ещё стоят — Steam устанавливает: это ещё не «докачал», 100%.
fn progress(flags: u64, todo: u64, done: u64) -> Option<u64> {
    (flags & (256 | 1024) != 0 && flags & 512 == 0 && todo > 0)
        .then(|| if done >= todo { 100 } else { ((done as f64 * 100.0 / todo as f64) as u64).min(99) })
}

static GAMES: Mutex<Option<(Instant, Vec<Value>)>> = Mutex::new(None);

/// Установленные игры: [{id, name, last, update?}], недавние первыми. Кэш 5 с (видно, как идёт загрузка).
pub fn games() -> Vec<Value> {
    let mut g = lk(&GAMES);
    if let Some((at, list)) = g.as_ref() {
        if at.elapsed() < Duration::from_secs(5) {
            return list.clone();
        }
    }
    let mut out: Vec<(i64, String, Value)> = vec![];
    let mut seen = std::collections::HashSet::new();
    for lib in libraries() {
        let apps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&apps) else { continue };
        for e in rd.flatten() {
            let fname = e.file_name().to_string_lossy().into_owned();
            if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                continue;
            }
            let acf = parse_acf(&read(&e.path()));
            let num = |k: &str| acf.get(k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            let (Some(id), Some(name)) = (acf.get("appid").cloned(), acf.get("name").filter(|n| !n.is_empty()).cloned()) else { continue };
            let Ok(id_n) = id.parse::<u64>() else { continue };
            if NOT_GAMES.is_match(&name) || !seen.insert(id_n) {
                continue;
            }
            let last = num("LastPlayed") as i64;
            let mut game = json!({"id": id_n, "name": name, "last": last, "dir": acf.get("installdir").cloned().unwrap_or_default()});
            let (flags, todo, done) = (num("StateFlags"), num("BytesToDownload"), num("BytesDownloaded"));
            if let Some(pct) = progress(flags, todo, done) {
                game["update"] = json!(pct);
            }
            // 4 — установлена полностью; Steam сам пишет, когда закончил и сколько качал
            if flags == 4 && todo > 0 {
                game["got"] = json!([num("LastUpdated"), todo]);
            }
            out.push((last, name.to_lowercase(), game));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let list: Vec<Value> = out.into_iter().map(|x| x.2).collect();
    *g = Some((Instant::now(), list.clone()));
    list
}

/// Что качается прямо сейчас: [{name, pct}].
pub fn downloading() -> Vec<Value> {
    games().iter().filter_map(|g| Some(json!({"name": g["name"], "pct": g.get("update")?}))).collect()
}

/// Запущен ли сам Steam: закрытый посреди загрузки, он оставляет в файлах игры «качается».
pub fn is_running() -> bool {
    crate::apps::exe_paths().iter().any(|p| p.to_ascii_lowercase().ends_with("\\steam.exe"))
}

/// Корни «steamapps\common\» в нижнем регистре, с разделителем на конце.
fn common_roots() -> Vec<String> {
    libraries().into_iter()
        .map(|l| format!("{}\\", l.join("steamapps").join("common").to_string_lossy().replace('/', "\\").to_ascii_lowercase()))
        .collect()
}

/// Имена папок запущенных игр Steam (Wallpaper Engine, SteamVR и т.п. — не игры).
pub fn running_games() -> Vec<String> {
    let roots = common_roots();
    if roots.is_empty() {
        return vec![];
    }
    let mut found = vec![];
    for exe in crate::apps::exe_paths() {
        // to_ascii_lowercase не меняет длину строки в байтах — срез по смещению ниже безопасен
        let low = exe.to_ascii_lowercase();
        for r in &roots {
            if let Some(rest) = low.strip_prefix(r.as_str()) {
                let n = rest.split('\\').next().unwrap_or("").len();
                // имя папки — из исходного пути (с родным регистром, как показывает Steam)
                let start = exe.len() - rest.len();
                let folder = &exe[start..start + n];
                if !NOT_GAMES.is_match(folder) && !found.iter().any(|f: &String| f == folder) {
                    found.push(folder.to_string());
                }
                break;
            }
        }
    }
    found.sort(); // порядок процессов случайный — без сортировки имя игры на графике прыгало бы
    found
}

/// Что Steam докачал позже since (unix, с). Мелкие обновления не считаем: они идут почти каждый день.
pub fn done_since(since: i64) -> Vec<Value> {
    const MIN: u64 = 20 << 20;
    games().iter().filter_map(|g| {
        let at = g["got"][0].as_i64()?;
        (at > since && g["got"][1].as_u64()? >= MIN).then(|| json!({"id": g["id"], "name": g["name"], "at": at}))
    }).collect()
}

/// Игра по имени её папки: (номер, название как в Steam).
pub fn by_folder(dir: &str) -> Option<(Value, Value)> {
    games().iter().find(|g| g["dir"].as_str().is_some_and(|d| d.eq_ignore_ascii_case(dir))).map(|g| (g["id"].clone(), g["name"].clone()))
}

pub fn game_name() -> Option<String> {
    running_games().into_iter().next()
}

/// Запуск установленной игры через steam://rungameid/<id>.
pub fn launch(appid: u64) -> Result<String, String> {
    let name = games().into_iter().find(|g| g["id"].as_u64() == Some(appid))
        .and_then(|g| g["name"].as_str().map(String::from)).ok_or("Игра не найдена")?;
    crate::procs::shell_open(&format!("steam://rungameid/{appid}")).map_err(|_| "Steam не запустился".to_string())?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_covers_install() {
        assert_eq!(progress(4, 100, 100), None); // установлена
        assert_eq!(progress(1026, 200, 50), Some(25));
        assert_eq!(progress(1026, 1000, 999), Some(99)); // 100 — только когда скачано всё
        assert_eq!(progress(1026, 200, 200), Some(100)); // скачано, идёт установка
        assert_eq!(progress(1026 | 512, 200, 50), None); // пауза
        assert_eq!(progress(1026, 0, 0), None);
    }
}

//! «Программы» → диспетчер задач (как procs.py): что ест процессор, видеокарту и память, закрыть зависшее.
//! Группируем по имени exe, как «Приложения» в диспетчере задач. Системные процессы не показываем и не закрываем.
#![allow(non_snake_case)]
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};

use crate::config::lk;

/// Без этих Windows падает или выходит из сеанса.
const PROTECTED: &[&str] = &[
    "system", "system idle process", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe",
    "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "dwm.exe", "fontdrvhost.exe", "memory compression",
    "sihost.exe", "ctfmon.exe", "explorer.exe", "taskhostw.exe", "runtimebroker.exe", "searchhost.exe",
    "startmenuexperiencehost.exe", "shellexperiencehost.exe", "textinputhost.exe", "securityhealthservice.exe",
    "msmpeng.exe", "nissrv.exe", "audiodg.exe", "spoolsv.exe", "wudfhost.exe", "conhost.exe", "dllhost.exe",
    "applicationframehost.exe", "systemsettings.exe", "lockapp.exe", "logonui.exe", "userinit.exe",
    "memcompression", "secure system", "lsm.exe", "sgrmbroker.exe",
    "mpdefendercoreservice.exe", "smartscreen.exe", "consent.exe",
];
const TOP: usize = 40;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn TerminateProcess(h: isize, code: u32) -> i32;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
    fn CloseHandle(h: isize) -> i32;
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: u32, buf: *mut u8, len: u32, ret: *mut u32) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(cb: extern "system" fn(isize, isize) -> i32, lp: isize) -> i32;
    fn IsWindowVisible(h: isize) -> i32;
    fn GetWindowTextLengthW(h: isize) -> i32;
    fn GetWindow(h: isize, cmd: u32) -> isize;
    fn GetWindowThreadProcessId(h: isize, pid: *mut u32) -> u32;
}
#[link(name = "version")]
unsafe extern "system" {
    fn GetFileVersionInfoSizeW(path: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(path: *const u16, handle: u32, len: u32, data: *mut u8) -> i32;
    fn VerQueryValueW(block: *const u8, sub: *const u16, buf: *mut *const u16, len: *mut u32) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn session(pid: u32) -> Option<u32> {
    let mut s = 0u32;
    (unsafe { ProcessIdToSessionId(pid, &mut s) } != 0).then_some(s)
}

static MY_SESSION: LazyLock<Option<u32>> = LazyLock::new(|| session(unsafe { GetCurrentProcessId() }));

struct Proc {
    pid: u32,
    ppid: u32,
    created: i64,
    name: String,
    cpu: i64, // время ЦП, единицы по 100 нс
    mem: i64, // личный рабочий набор, байт
    session: u32,
}

/// Процессы, запущенные из этого файла.
pub fn pids_of(exe: &std::path::Path) -> Vec<u32> {
    let name = exe.file_name().unwrap_or_default().to_string_lossy();
    snapshot().iter().filter(|p| p.name.eq_ignore_ascii_case(&name))
        .filter(|p| crate::procs::exe_of(p.pid).is_some_and(|e| crate::procs::same_path(e.as_ref(), exe))).map(|p| p.pid).collect()
}

/// Пути exe всех процессов. Путь спрашиваем один раз на процесс: открывать ~330 процессов каждые 10 с дорого.
/// Ключ — (pid, время создания): повторно выданный pid не спутается, закрытые процессы выпадают сами.
pub fn exe_paths() -> Vec<String> {
    static SEEN: LazyLock<Mutex<HashMap<(u32, i64), String>>> = LazyLock::new(Default::default);
    let mut seen = lk(&SEEN);
    let mut now = HashMap::with_capacity(seen.len() + 16);
    for p in snapshot() {
        let k = (p.pid, p.created);
        if let Some(path) = seen.remove(&k).or_else(|| crate::procs::exe_of(p.pid)) {
            now.insert(k, path);
        }
    }
    *seen = now;
    seen.values().cloned().collect()
}

/// Все процессы одним вызовом Windows (SystemProcessInformation) — пара миллисекунд на ~350 процессов.
fn snapshot() -> Vec<Proc> {
    const MISMATCH: i32 = 0xC000_0004u32 as i32;
    let mut size: usize = 1 << 20;
    let mut buf: Vec<u64>;
    loop {
        buf = vec![0u64; size / 8]; // выровнено под 8: внутри 64-битные поля
        let mut need = 0u32;
        let st = unsafe { NtQuerySystemInformation(5, buf.as_mut_ptr() as *mut u8, size as u32, &mut need) };
        if st == MISMATCH && size < (256 << 20) {
            size = (size * 2).max(need as usize + 65536).next_multiple_of(8);
            continue;
        }
        if st != 0 {
            return vec![];
        }
        break;
    }
    let raw = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, size) };
    let base = raw.as_ptr() as usize;
    let rd = |o: usize, n: usize| -> &[u8] { &raw[o..o + n] };
    let u32_at = |o: usize| u32::from_le_bytes(rd(o, 4).try_into().unwrap());
    let i64_at = |o: usize| i64::from_le_bytes(rd(o, 8).try_into().unwrap());
    let mut out = vec![];
    let mut off = 0usize;
    while off + 104 <= size {
        let next = u32_at(off) as usize;
        let name_len = u16::from_le_bytes(rd(off + 56, 2).try_into().unwrap()) as usize;
        let name_ptr = i64_at(off + 64) as usize;
        // имя лежит в нашем же буфере — читаем по смещению с проверкой границ, а не по сырому указателю
        let name = match name_ptr.checked_sub(base) {
            Some(rel) if name_len > 0 && rel.checked_add(name_len).is_some_and(|e| e <= size) && rel % 2 == 0 => {
                let w: Vec<u16> = rd(rel, name_len).chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&w)
            }
            _ => String::new(),
        };
        out.push(Proc {
            pid: i64_at(off + 80) as u32,
            ppid: i64_at(off + 88) as u32,
            created: i64_at(off + 32),
            name,
            cpu: i64_at(off + 40) + i64_at(off + 48),
            mem: i64_at(off + 8),
            session: u32_at(off + 100),
        });
        if next < 104 {
            break;
        }
        off += next;
    }
    out
}

/// Свои процессы: Nyx, его окно с WebView и процесс плагинов — и предки (оболочка, что его запустила).
/// Программы, которые Nyx открыл по просьбе телефона, — тоже его потомки, но не свои: их видно и можно закрыть.
/// Потомков предков НЕ берём: предок обычно explorer.exe, и своими стали бы все программы человека.
fn own_from(seeds: &[u32], procs: &[Proc]) -> HashSet<u32> {
    let by_pid: HashMap<u32, &Proc> = procs.iter().map(|p| (p.pid, p)).collect();
    // Windows переиспользует pid: настоящий родитель создан не позже ребёнка
    let parent = |p: &Proc| by_pid.get(&p.ppid).copied().filter(|pp| pp.pid > 4 && pp.pid != p.pid && pp.created <= p.created);
    let mut mine: HashSet<u32> = seeds.iter().copied().collect();
    loop {
        let before = mine.len();
        for p in procs {
            if p.name.eq_ignore_ascii_case("msedgewebview2.exe") && parent(p).is_some_and(|pp| mine.contains(&pp.pid)) {
                mine.insert(p.pid);
            }
        }
        if mine.len() == before {
            break;
        }
    }
    for s in seeds {
        let mut cur = by_pid.get(s).copied();
        for _ in 0..32 {
            cur = cur.and_then(parent);
            let Some(p) = cur else { break };
            mine.insert(p.pid);
        }
    }
    mine
}

fn own_pids(procs: &[Proc]) -> HashSet<u32> {
    let me = unsafe { GetCurrentProcessId() };
    let mut seeds = vec![me];
    if let (Some(my), Some(my_exe)) = (procs.iter().find(|p| p.pid == me), crate::procs::exe_of(me)) {
        // копии самого Nyx: сначала по имени, полный путь спрашиваем только у совпавших
        seeds.extend(procs.iter().filter(|p| p.pid != me && p.name.eq_ignore_ascii_case(&my.name))
            .filter(|p| crate::procs::exe_of(p.pid).is_some_and(|e| e.eq_ignore_ascii_case(&my_exe))).map(|p| p.pid));
    }
    let mut mine = own_from(&seeds, procs);
    mine.extend(Some(crate::plugins::pid()).filter(|p| *p != 0));
    mine
}

extern "system" fn win_cb(h: isize, lp: isize) -> i32 {
    unsafe {
        if IsWindowVisible(h) != 0 && GetWindowTextLengthW(h) > 0 && GetWindow(h, 4) == 0 {
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            (*(lp as *mut HashSet<u32>)).insert(pid);
        }
    }
    1
}

/// Процессы с видимым окном — это «программы», остальное — фоновые.
fn window_pids() -> HashSet<u32> {
    let mut set: HashSet<u32> = HashSet::new();
    unsafe { EnumWindows(win_cb, &mut set as *mut _ as isize) };
    set
}

/// «Описание» из свойств exe (как в диспетчере задач): GhostOfTsushima.exe → Ghost of Tsushima.
fn description(path: &str) -> String {
    unsafe {
        let wp = wide(path);
        let size = GetFileVersionInfoSizeW(wp.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return String::new();
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(wp.as_ptr(), 0, size, data.as_mut_ptr()) == 0 {
            return String::new();
        }
        let (mut p, mut n): (*const u16, u32) = (std::ptr::null(), 0);
        let mut langs = vec![];
        if VerQueryValueW(data.as_ptr(), wide("\\VarFileInfo\\Translation").as_ptr(), &mut p, &mut n) != 0 && n >= 4 {
            langs.push((p.read_unaligned(), p.add(1).read_unaligned()));
        }
        langs.extend([(0x0409, 0x04B0), (0x0409, 0x04E4)]);
        for (lang, cp) in langs {
            let key = format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription");
            if VerQueryValueW(data.as_ptr(), wide(&key).as_ptr(), &mut p, &mut n) != 0 && n > 1 && !p.is_null() {
                // p указывает внутрь data; длина бывает с хвостом мусора — режем по первому нулю
                let s: Vec<u16> = (0..n as usize).map(|i| p.add(i).read_unaligned()).take_while(|c| *c != 0).collect();
                let text = String::from_utf16_lossy(&s).trim().to_string();
                if !text.is_empty() {
                    return text;
                }
            }
        }
        String::new()
    }
}

static NAMES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn nice(exe: &str, pid: u32) -> String {
    let key = exe.to_lowercase();
    if let Some(n) = lk(&NAMES).get(&key) {
        return n.clone();
    }
    let mut name = crate::procs::exe_of(pid).map(|p| description(&p)).unwrap_or_default();
    if name.is_empty() || name.chars().count() > 40 {
        let base = if key.ends_with(".exe") { &exe[..exe.len() - 4] } else { exe };
        let mut c = base.chars();
        name = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    }
    let mut m = lk(&NAMES);
    if m.len() > 2000 {
        m.clear();
    }
    m.insert(key, name.clone());
    name
}

// ---------------- загрузка видеокарты по процессам (колонка «ГП» диспетчера задач)
struct GpuUse {
    q: Option<crate::sensors::Query>,
    retry_at: Option<Instant>,
}
static GPU: Mutex<GpuUse> = Mutex::new(GpuUse { q: None, retry_at: None });
static ENG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^pid_(\d+)_.*engtype_(.+)$").unwrap());

fn gpu_by_pid() -> HashMap<u32, f64> {
    let mut g = lk(&GPU); // один PDH-запрос на всех: параллельные чтения ломают его
    if g.q.is_none() {
        if g.retry_at.is_some_and(|t| Instant::now() < t) {
            return HashMap::new();
        }
        g.q = crate::sensors::Query::open(&[r"\GPU Engine(*)\Utilization Percentage"]);
        if g.q.is_none() {
            g.retry_at = Some(Instant::now() + Duration::from_secs(60)); // сразу после входа в Windows счётчики бывают не готовы
            return HashMap::new();
        }
    }
    let q = g.q.as_ref().unwrap();
    if !q.collect() {
        return HashMap::new();
    }
    // самая загруженная «часть» видеокарты (3D, видео, копирование…), как в диспетчере
    let mut per: HashMap<(u32, String), f64> = HashMap::new();
    for (name, v) in q.array_named(0) {
        if let Some(c) = ENG_RE.captures(&name) {
            if let Ok(pid) = c[1].parse::<u32>() {
                *per.entry((pid, c[2].to_string())).or_insert(0.0) += v;
            }
        }
    }
    let mut out: HashMap<u32, f64> = HashMap::new();
    for ((pid, _), v) in per {
        let e = out.entry(pid).or_insert(0.0);
        *e = e.max(v).min(100.0);
    }
    out
}

// ---------------- список
struct State {
    prev: HashMap<(u32, i64), i64>,
    prev_at: Option<Instant>,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State { prev: HashMap::new(), prev_at: None }));
static LAST: Mutex<Option<Value>> = Mutex::new(None);

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// {apps: [{exe, cpu, gpu, count, window, name, mem_mb}], cpu: общий %, mem: {used_gb, total_gb}}
pub fn list() -> Value {
    let empty = || json!({"apps": [], "cpu": 0, "mem": {"used_gb": 0, "total_gb": 0}});
    // уже считаем (второй запрос) — отдаём прошлый результат
    let got = match STATE.try_lock() {
        Ok(g) => Some(g),
        Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    };
    let stale = match got {
        Some(mut st) => {
            let stale = st.prev_at.is_none_or(|t| t.elapsed() > Duration::from_secs(30));
            if stale {
                // нет свежей точки отсчёта для % ЦП — делаем её
                st.prev = snapshot().into_iter().map(|p| ((p.pid, p.created), p.cpu)).collect();
                st.prev_at = Some(Instant::now());
            }
            stale
        }
        None => return lk(&LAST).clone().unwrap_or_else(empty),
    };
    if stale {
        std::thread::sleep(Duration::from_millis(500)); // спим без замка
    }
    let (snap, prev, span) = {
        let mut st = lk(&STATE);
        let snap = snapshot();
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        let span = st.prev_at.map_or(0.05, |t| t.elapsed().as_secs_f64().max(0.05)) * 1e7 * cores;
        let prev = std::mem::replace(&mut st.prev, snap.iter().map(|p| ((p.pid, p.created), p.cpu)).collect());
        st.prev_at = Some(Instant::now());
        (snap, prev, span)
    };
    let (mine, windows, gpu) = (own_pids(&snap), window_pids(), gpu_by_pid());
    struct G {
        exe: String,
        pid: u32,
        cpu: f64,
        gpu: f64,
        mem: i64,
        count: u32,
        window: bool,
    }
    let mut groups: HashMap<String, G> = HashMap::new();
    let mut order: Vec<String> = vec![];
    for p in &snap {
        let low = p.name.to_lowercase();
        if p.name.is_empty() || p.pid < 10 || mine.contains(&p.pid) || Some(p.session) != *MY_SESSION
            || PROTECTED.contains(&low.as_str()) {
            continue;
        }
        let used = (p.cpu - prev.get(&(p.pid, p.created)).copied().unwrap_or(p.cpu)).max(0);
        let g = groups.entry(low.clone()).or_insert_with(|| {
            order.push(low.clone());
            G { exe: p.name.clone(), pid: p.pid, cpu: 0.0, gpu: 0.0, mem: 0, count: 0, window: false }
        });
        g.cpu += used as f64 * 100.0 / span;
        g.mem += p.mem;
        g.gpu = (g.gpu + gpu.get(&p.pid).copied().unwrap_or(0.0)).min(100.0);
        g.count += 1;
        g.window |= windows.contains(&p.pid);
    }
    let mut apps: Vec<G> = order.into_iter().filter_map(|k| groups.remove(&k)).collect();
    // как Python: по (округлённые ЦП+ГП, память), по убыванию; при равенстве — порядок появления
    apps.sort_by(|a, b| {
        let ka = ((a.cpu + a.gpu).round() as i64, a.mem);
        let kb = ((b.cpu + b.gpu).round() as i64, b.mem);
        kb.cmp(&ka)
    });
    apps.truncate(TOP);
    let list: Vec<Value> = apps.into_iter().map(|g| json!({
        "exe": g.exe, "cpu": round1(g.cpu), "gpu": round1(g.gpu), "count": g.count, "window": g.window,
        "name": nice(&g.exe, g.pid), "mem_mb": (g.mem as f64 / 1048576.0).round() as i64,
    })).collect();
    let (cpu, used, total) = crate::sensors::cpu_mem();
    let out = json!({"apps": list, "cpu": cpu, "mem": {"used_gb": used, "total_gb": total}});
    *lk(&LAST) = Some(out.clone());
    out
}

// ---------------- закрыть
static KILL: Mutex<()> = Mutex::new(());

/// Закрывает все процессы программы в своём сеансе. Ok(сколько закрыто); Err — нельзя/не найдено.
pub fn kill(exe: &str) -> Result<usize, String> {
    let exe = exe.trim().to_lowercase();
    if exe.is_empty() || exe.chars().count() > 260 || PROTECTED.contains(&exe.as_str()) {
        return Err("Эту программу закрыть нельзя".into());
    }
    // по одной за раз — спамом не займёшь все потоки сервера
    let try_kill = || match KILL.try_lock() {
        Ok(g) => Some(g),
        Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    };
    let mut guard = try_kill();
    if guard.is_none() {
        std::thread::sleep(Duration::from_millis(100));
        guard = try_kill();
    }
    let Some(_g) = guard else { return Err("Уже закрываю другую программу".into()) };
    let snap = snapshot();
    let mine = own_pids(&snap);
    let targets: Vec<u32> = snap.iter()
        .filter(|p| p.name.to_lowercase() == exe && p.pid >= 10 && !mine.contains(&p.pid) && Some(p.session) == *MY_SESSION)
        .map(|p| p.pid).collect();
    if targets.is_empty() {
        return Err("Программа уже закрыта".into());
    }
    const TERMINATE_SYNC: u32 = 0x0001 | 0x0010_0000; // PROCESS_TERMINATE | SYNCHRONIZE
    let mut asked = vec![];
    for pid in targets {
        let h = unsafe { OpenProcess(TERMINATE_SYNC, 0, pid) };
        if h == 0 {
            continue; // нет прав — и ждать нечего
        }
        if unsafe { TerminateProcess(h, 1) } != 0 {
            asked.push(h);
        } else {
            unsafe { CloseHandle(h) };
        }
    }
    if asked.is_empty() {
        return Err("Windows не дала закрыть (нужны права администратора)".into());
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut closed = 0;
    for h in asked {
        let left = deadline.saturating_duration_since(Instant::now()).as_millis() as u32;
        if unsafe { WaitForSingleObject(h, left) } == 0 {
            closed += 1;
        }
        unsafe { CloseHandle(h) };
    }
    Ok(closed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_is_only_nyx_tree() {
        let p = |pid, ppid, created| Proc { pid, ppid, created, name: "MsEdgeWebView2.exe".into(), cpu: 0, mem: 0, session: 1 };
        let procs = [
            p(100, 50, 10), // explorer (его родитель уже закрыт)
            p(200, 100, 20), // Nyx
            p(210, 200, 30), // окно Nyx
            p(211, 210, 31), // WebView
            p(300, 100, 15), // браузер из того же explorer
            p(301, 300, 16),
            Proc { name: "game.exe".into(), ..p(220, 200, 32) }, // открыта с телефона
            p(400, 200, 5), // старше «родителя»: pid Nyx раньше был у другой программы
        ];
        assert_eq!(own_from(&[200], &procs), HashSet::from([100, 200, 210, 211]));
    }

    #[test]
    fn opened_programs_are_visible() {
        let me = unsafe { GetCurrentProcessId() };
        let mut child = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null()).spawn().unwrap();
        let snap = snapshot();
        let own = own_pids(&snap);
        let found = snap.iter().find(|p| p.pid == child.id()).map(|p| p.ppid);
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(found, Some(me));
        assert!(own.contains(&me) && !own.contains(&child.id()));
        // «своих» — единицы, а не полсистемы
        assert!(own.len() < snap.len() / 4, "{} из {}", own.len(), snap.len());
    }

    #[test]
    fn protected_not_killed() {
        for e in ["explorer.exe", "LSASS.exe", " csrss.exe ", ""] {
            assert_eq!(kill(e).unwrap_err(), "Эту программу закрыть нельзя");
        }
        assert_eq!(kill("no-such-nyx-app.exe").unwrap_err(), "Программа уже закрыта");
    }
}

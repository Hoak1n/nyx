//! Поиск файла по имени во всех папках, которые телефону и так видны.
//! Индекса нет: в покое ни памяти, ни диска. Ищем, только пока телефон забирает находки, — перестал спрашивать, и поиск стоит.
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

use super::*;

const LIMIT: usize = 300;
const THREADS: usize = 3; // на диск
const IDLE: Duration = Duration::from_secs(6);
const SKIP: &[&str] = &["node_modules", "__pycache__", "site-packages"]; // тысячи служебных файлов программ

struct Job {
    id: String,
    drives: bool,
    words: Vec<String>,
    found: Mutex<Vec<Value>>,
    asked: Mutex<Instant>,
    stop: AtomicBool,
    full: AtomicBool,
    done: AtomicBool,
    scanned: AtomicU64,
}

static JOBS: LazyLock<Mutex<HashMap<String, Arc<Job>>>> = LazyLock::new(Default::default); // телефон → его поиск

/// «Ё» и «е», большие и маленькие буквы — одно и то же.
fn norm(s: &str) -> String {
    s.to_lowercase().replace('ё', "е")
}

impl Job {
    fn over(&self) -> bool {
        self.stop.load(Relaxed) || self.full.load(Relaxed)
    }

    fn add(&self, v: Value) {
        let mut f = lk(&self.found);
        if f.len() < LIMIT {
            f.push(v);
        } else {
            self.full.store(true, Relaxed);
        }
    }

    /// Одна папка: подходящее — в находки, вложенные папки — вернуть.
    fn scan(&self, root: &Root, rel: &str, skip: &[PathBuf]) -> Vec<String> {
        let mut dirs = vec![];
        let Ok(list) = std::fs::read_dir(root.path.join(rel.replace('/', "\\"))) else { return dirs };
        for (i, e) in list.flatten().enumerate() {
            if i % 256 == 0 && self.over() {
                return vec![];
            }
            let (Ok(name), Ok(md)) = (e.file_name().into_string(), e.metadata()) else { continue };
            self.scanned.fetch_add(1, Relaxed);
            if hidden(&name, &md) || md.file_type().is_symlink() {
                continue;
            }
            let low = name.to_lowercase();
            if root.drive && (SYS_ANY.contains(&low.as_str()) || (rel.is_empty() && SYS_TOP.contains(&low.as_str()))) {
                continue;
            }
            let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if path.len() > REL_MAX && path.chars().count() > REL_MAX {
                continue;
            }
            // такие имена телефон не откроет; проверяем только подходящие и папки — это не на каждый файл
            let n = norm(&name);
            let fits = self.words.iter().all(|w| n.contains(w.as_str()));
            if (fits || md.is_dir()) && bad_name(&name) {
                continue;
            }
            if md.is_dir() {
                let full = e.path();
                if in_data_dir(&full) {
                    continue;
                }
                if !SKIP.contains(&low.as_str()) && !skip.iter().any(|s| same(s, &full)) {
                    dirs.push(path.clone());
                }
            }
            if fits {
                let mtime = (md.last_write_time() / 10_000_000) as i64 - 11_644_473_600;
                self.add(json!({"root": root.id, "label": root.label, "path": path, "name": name, "dir": md.is_dir(),
                    "size": (!md.is_dir()).then_some(md.len()), "mtime": mtime}));
            }
        }
        dirs
    }

    /// Обойти корень вширь: то, что лежит неглубоко, находится первым.
    fn walk(&self, root: &Root, skip: &[PathBuf]) {
        // очередь папок и сколько потоков сейчас читают (они ещё могут добавить)
        let (q, wake) = (Mutex::new((VecDeque::from([String::new()]), 0usize)), Condvar::new());
        std::thread::scope(|s| for _ in 0..THREADS {
            let _ = std::thread::Builder::new().name("nyx-search".into()).stack_size(256 << 10).spawn_scoped(s, || {
                unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
                loop {
                    let rel = {
                        let mut g = lk(&q);
                        loop {
                            if self.over() || (g.0.is_empty() && g.1 == 0) {
                                wake.notify_all();
                                return;
                            }
                            if let Some(r) = g.0.pop_front() {
                                g.1 += 1;
                                break r;
                            }
                            g = wake.wait(g).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let dirs = self.scan(root, &rel, skip);
                    if lk(&self.asked).elapsed() > IDLE {
                        self.stop.store(true, Relaxed); // телефон ушёл
                    }
                    let mut g = lk(&q);
                    g.0.extend(dirs);
                    g.1 -= 1;
                    drop(g);
                    wake.notify_all();
                }
            });
        });
    }
}

fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().len() == b.as_os_str().len() && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Где искать: папки пользователя (без вложенных друг в друга), потом диски — уже без этих папок.
fn plan(drives_on: bool) -> (Vec<Root>, Vec<Root>, Vec<PathBuf>) {
    let all = user_roots();
    let own: Vec<Root> = all.iter().enumerate().filter(|(i, r)| {
        !all.iter().enumerate().any(|(j, o)| j != *i && inside(&r.path, &o.path).is_some_and(|p| !p.is_empty() || j < *i))
    }).map(|(_, r)| r.clone()).collect();
    let skip = own.iter().map(|r| r.path.clone()).collect();
    (own, if drives_on { drives() } else { vec![] }, skip)
}

pub fn start(dev: &str, query: &str, drives_on: bool) -> Res<Value> {
    let words: Vec<String> = norm(query).split_whitespace().map(String::from).collect();
    if words.iter().map(|w| w.chars().count()).sum::<usize>() < 2 {
        return Err(ApiErr::new(400, "Напиши хотя бы две буквы"));
    }
    let job = Arc::new(Job {
        id: hex::encode(crate::crypto::random_bytes(8)), drives: drives_on, words, found: Mutex::default(), asked: Mutex::new(Instant::now()),
        stop: AtomicBool::new(false), full: AtomicBool::new(false), done: AtomicBool::new(false), scanned: AtomicU64::new(0),
    });
    let id = job.id.clone();
    {
        let mut jobs = lk(&JOBS);
        jobs.retain(|_, j| lk(&j.asked).elapsed() < Duration::from_secs(120));
        if let Some(old) = jobs.insert(dev.into(), job.clone()) {
            old.stop.store(true, Relaxed); // новый запрос отменяет прежний
        }
    }
    std::thread::spawn(move || {
        let (own, disks, skip) = plan(drives_on);
        for r in &own {
            job.walk(r, &[]);
        }
        std::thread::scope(|s| for r in &disks {
            let (job, skip) = (&job, &skip);
            s.spawn(move || job.walk(r, skip));
        });
        job.done.store(true, Relaxed);
    });
    Ok(json!({"id": id}))
}

/// Находки начиная с номера from. gone — поиск уже забыт, нужно начать заново.
pub fn found(dev: &str, id: &str, from: usize, drives_on: bool) -> Value {
    let Some(j) = lk(&JOBS).get(dev).filter(|j| j.id == id).cloned() else { return json!({"gone": true}) };
    *lk(&j.asked) = Instant::now();
    let done = j.done.load(Relaxed); // до списка: иначе последняя находка могла бы потеряться
    if j.stop.load(Relaxed) || (j.drives && !drives_on) { // диски успели закрыть
        j.stop.store(true, Relaxed);
        return json!({"gone": true});
    }
    let items: Vec<Value> = lk(&j.found).iter().skip(from).cloned().collect();
    json!({"items": items, "done": done, "more": j.full.load(Relaxed), "scanned": j.scanned.load(Relaxed)})
}

pub fn stop(dev: &str) {
    if let Some(j) = lk(&JOBS).remove(dev) {
        j.stop.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(q: &str) -> Job {
        Job { id: String::new(), drives: false, words: norm(q).split_whitespace().map(String::from).collect(), found: Mutex::default(), asked: Mutex::new(Instant::now()),
            stop: AtomicBool::new(false), full: AtomicBool::new(false), done: AtomicBool::new(false), scanned: AtomicU64::new(0) }
    }

    #[test]
    fn finds_and_hides() {
        let d = std::env::temp_dir().join(format!("nyx-search-{}", std::process::id()));
        for p in ["a/Отчёт за МАЙ.pdf", "a/b/май отчет.txt", ".git/отчет май", "Windows/отчет май", "x/AppData/отчет май", "node_modules/отчет май", "c/другое.txt"] {
            let f = d.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "1").unwrap();
        }
        let root = |drive| Root { id: "t".into(), label: "t".into(), path: realpath(&d).unwrap(), drive };
        let names = |j: &Job| { let mut v: Vec<String> = lk(&j.found).iter().map(|i| i["path"].as_str().unwrap().into()).collect(); v.sort(); v };
        let j = job("отчет МАЙ");
        j.walk(&root(true), &[]);
        assert_eq!(names(&j), ["a/b/май отчет.txt", "a/Отчёт за МАЙ.pdf"]);
        for i in lk(&j.found).iter() { // всё найденное действительно открывается обычным путём
            assert!(resolve_in(&root(true), i["path"].as_str().unwrap()).is_ok());
        }
        let j = job("отчет");
        j.walk(&root(true), &[realpath(&d).unwrap().join("a")]);
        assert!(names(&j).is_empty()); // папка уже обойдена раньше
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore] // замер на настоящих дисках: cargo test --release real_disks -- --ignored --nocapture
    fn real_disks() {
        for _ in 0..2 {
            let t = Instant::now();
            let id = start("t", "zzqx-нет-такого", true).ok().unwrap()["id"].as_str().unwrap().to_string();
            loop {
                std::thread::sleep(Duration::from_millis(100));
                let r = found("t", &id, 0, true);
                if r["done"] == true || r["gone"] == true {
                    println!("{:.1} c, просмотрено {}", t.elapsed().as_secs_f32(), r["scanned"]);
                    break;
                }
            }
        }
    }
}

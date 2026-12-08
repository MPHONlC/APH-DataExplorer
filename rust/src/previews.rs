use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Instant, SystemTime};

use crate::config;
use crate::engine::{self, WineBuild};
use crate::plan;
use crate::tables::{Archive, Kind};
use crate::tool::{Arg, Tool};

const PREFETCH_SECONDS: f64 = 25.0;
const NEIGHBOURS: usize = 6;
const PRUNE_EVERY: u64 = 20;

pub enum PreviewEvent {
    Ready { key: String, row: usize, files: Vec<PathBuf>, source: String },
    Failed { key: String, row: usize, message: String },
    Status(String),
}

pub fn cache_root() -> PathBuf {
    config::cache_dir().join("preview")
}

fn row_dir(a: &Archive, row: usize) -> PathBuf {
    cache_root().join(&a.info.key).join(row.to_string())
}

pub fn cached(a: &Archive, row: usize) -> Vec<PathBuf> {
    let base = row_dir(a, row);
    if !base.is_dir() {
        return Vec::new();
    }
    let (named, twins) = plan::find_output(&base, a, row);
    let hits: Vec<PathBuf> = named.into_iter().chain(twins).collect();
    if !hits.is_empty() {
        if let Ok(f) = fs::File::open(&base) {
            let _ = f.set_modified(SystemTime::now());
        }
    }
    hits
}

fn place(tmp: &Path, a: &Archive, row: usize) -> bool {
    let (named, twins) = plan::find_output(tmp, a, row);
    if named.is_empty() && twins.is_empty() {
        return false;
    }
    let base = row_dir(a, row);
    let _ = fs::remove_dir_all(&base);
    for path in named.iter().chain(twins.iter()) {
        if let Ok(rel) = path.strip_prefix(tmp) {
            let _ = plan::move_file(path, &base.join(rel));
        }
    }
    true
}

fn tree_size(path: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(_) => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                Err(_) => {}
            }
        }
    }
    total
}

pub fn cache_size() -> u64 {
    tree_size(&cache_root())
}

pub fn clear_cache() {
    let _ = fs::remove_dir_all(cache_root());
}

pub fn prune(limit: u64) {
    let root = cache_root();
    let Ok(keys) = fs::read_dir(&root) else { return };
    let mut entries = Vec::new();
    let mut total = 0u64;
    for key in keys.flatten() {
        if !key.path().is_dir() || key.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(rows) = fs::read_dir(key.path()) else { continue };
        for row in rows.flatten() {
            let path = row.path();
            let size = tree_size(&path);
            let mtime = fs::metadata(&path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            entries.push((mtime, size, path));
            total += size;
        }
    }
    entries.sort_by_key(|e| e.0);
    for (_, size, path) in entries {
        if total <= limit {
            break;
        }
        let _ = fs::remove_dir_all(&path);
        total -= size;
    }
}

struct Wanted {
    archive: Arc<Archive>,
    row: usize,
    lang_csv: bool,
}

enum Background {
    Decide(Arc<Archive>, usize),
    Rows(Arc<Archive>, Vec<u32>),
}

enum Task {
    Fetch(Wanted),
    Back(Background),
}

struct State {
    wanted: Option<Wanted>,
    background: Vec<Background>,
    fetch_tool: Tool,
    prefetch_tool: Tool,
    roots: Vec<PathBuf>,
    limit: u64,
}

type Emit = Arc<dyn Fn(PreviewEvent) + Send + Sync>;

pub struct PreviewService {
    shared: Arc<(Mutex<State>, Condvar)>,
}

fn emit_failed(emit: &Emit, w: &Wanted, message: String) {
    emit(PreviewEvent::Failed { key: w.archive.info.key.clone(), row: w.row, message });
}

impl PreviewService {
    pub fn new(dir: PathBuf, build: Option<WineBuild>, roots: Vec<PathBuf>, limit: u64, emit: Emit) -> Self {
        let state = State {
            wanted: None,
            background: Vec::new(),
            fetch_tool: Tool::new(dir.clone(), build.clone()),
            prefetch_tool: Tool::new(dir, build),
            roots,
            limit,
        };
        let shared = Arc::new((Mutex::new(state), Condvar::new()));
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("previews".into())
            .spawn(move || run_loop(worker, emit))
            .expect("preview thread");
        PreviewService { shared }
    }

    pub fn reconfigure(&self, dir: PathBuf, build: Option<WineBuild>, roots: Vec<PathBuf>, limit: u64) {
        if let Ok(mut s) = self.shared.0.lock() {
            s.prefetch_tool.kill(false);
            s.fetch_tool = Tool::new(dir.clone(), build.clone());
            s.prefetch_tool = Tool::new(dir, build);
            s.roots = roots;
            s.limit = limit;
        }
    }

    fn roots(&self) -> Vec<PathBuf> {
        self.shared.0.lock().map(|s| s.roots.clone()).unwrap_or_default()
    }

    pub fn lookup(&self, a: &Archive, row: usize) -> Option<(Vec<PathBuf>, String)> {
        lookup(&self.roots(), a, row)
    }

    pub fn request(&self, a: &Arc<Archive>, row: usize, lang_csv: bool) -> Option<(Vec<PathBuf>, String)> {
        if !lang_csv {
            if let Some(hit) = self.lookup(a, row) {
                return Some(hit);
            }
        }
        let (lock, cv) = &*self.shared;
        if let Ok(mut s) = lock.lock() {
            s.wanted = Some(Wanted { archive: a.clone(), row, lang_csv });
            s.prefetch_tool.kill(false);
            cv.notify_one();
        }
        None
    }

    pub fn prefetch_folder(&self, a: &Arc<Archive>, folder: usize) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut s) = lock.lock() {
            s.background = vec![Background::Decide(a.clone(), folder)];
            cv.notify_one();
        }
    }

    pub fn prefetch_rows(&self, a: &Arc<Archive>, rows: Vec<u32>) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut s) = lock.lock() {
            s.background = vec![Background::Rows(a.clone(), rows)];
            cv.notify_one();
        }
    }

    pub fn stop(&self) {
        if let Ok(mut s) = self.shared.0.lock() {
            s.background.clear();
            s.prefetch_tool.kill(false);
            s.fetch_tool.kill(false);
        }
    }
}

fn lookup(roots: &[PathBuf], a: &Archive, row: usize) -> Option<(Vec<PathBuf>, String)> {
    let hits = engine::find_extracted(roots, a, row);
    if !hits.is_empty() {
        return Some((hits, "extracted".into()));
    }
    let hits = cached(a, row);
    if !hits.is_empty() {
        return Some((hits, "cache".into()));
    }
    None
}

fn run_loop(shared: Arc<(Mutex<State>, Condvar)>, emit: Emit) {
    let (lock, cv) = &*shared;
    let mut fetches = 0u64;
    loop {
        let (task, fetch_tool, prefetch_tool, roots, limit) = {
            let Ok(mut s) = lock.lock() else { return };
            while s.wanted.is_none() && s.background.is_empty() {
                s = match cv.wait(s) {
                    Ok(g) => g,
                    Err(_) => return,
                };
            }
            let task = match s.wanted.take() {
                Some(w) => Task::Fetch(w),
                None => Task::Back(s.background.remove(0)),
            };
            (task, s.fetch_tool.clone(), s.prefetch_tool.clone(), s.roots.clone(), s.limit)
        };
        match task {
            Task::Fetch(w) => fetch(&fetch_tool, &roots, &w, &emit),
            Task::Back(Background::Decide(a, folder)) => decide(&shared, &prefetch_tool, &roots, &a, folder, &emit),
            Task::Back(Background::Rows(a, rows)) => prefetch_rows(&shared, &prefetch_tool, &roots, &a, &rows),
        }
        fetches += 1;
        if fetches % PRUNE_EVERY == 0 {
            prune(limit);
        }
    }
}

fn interrupted(shared: &Arc<(Mutex<State>, Condvar)>, background_too: bool) -> bool {
    shared.0.lock().map(|s| s.wanted.is_some() || (background_too && !s.background.is_empty())).unwrap_or(true)
}

fn pull_one(tool: &Tool, a: &Archive, row: usize) -> Vec<PathBuf> {
    let tmp = cache_root().join(format!(".tmp-{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    let _ = fs::remove_dir_all(&tmp);
    if fs::create_dir_all(&tmp).is_err() {
        return Vec::new();
    }
    tool.run(
        vec![Arg::Path(a.info.mnf.clone()), Arg::Path(tmp.clone()), "-f".into(), Arg::Text(a.fidx[row].to_string()), "--noparsegr2".into()],
        &mut |_| {},
        None,
    );
    place(&tmp, a, row);
    for other in plan::find_other_rows(&tmp, a) {
        place(&tmp, a, other);
    }
    let _ = fs::remove_dir_all(&tmp);
    cached(a, row)
}

fn fetch(tool: &Tool, roots: &[PathBuf], w: &Wanted, emit: &Emit) {
    let a = &w.archive;
    if let Some(problem) = tool.problem() {
        emit_failed(emit, w, problem);
        return;
    }
    let (mut hits, mut source) = match lookup(roots, a, w.row) {
        Some(found) => found,
        None => {
            let started = Instant::now();
            let hits = pull_one(tool, a, w.row);
            (hits, format!("engine {:.1} s", started.elapsed().as_secs_f64()))
        }
    };
    if hits.is_empty() {
        emit_failed(emit, w, "EsoExtractData did not write this file.".into());
        return;
    }
    if w.lang_csv {
        let base = hits[0].file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let csv = row_dir(a, w.row).join(format!("{base}.csv"));
        if !csv.exists() {
            let _ = fs::create_dir_all(row_dir(a, w.row));
            tool.run(vec!["-l".into(), Arg::Path(hits[0].clone()), "-o".into(), Arg::Path(csv.clone())], &mut |_| {}, None);
        }
        if csv.exists() {
            hits = vec![csv];
            source = "LANG as CSV".into();
        }
    }
    emit(PreviewEvent::Ready { key: a.info.key.clone(), row: w.row, files: hits, source });
}

fn missing(shared: &Arc<(Mutex<State>, Condvar)>, roots: &[PathBuf], a: &Archive, rows: &[u32], limit: Option<usize>) -> Option<Vec<u32>> {
    let live: Vec<PathBuf> = roots.iter().filter(|r| !r.as_os_str().is_empty() && r.is_dir()).cloned().collect();
    let mut out = Vec::new();
    for &r in rows {
        if interrupted(shared, false) {
            return None;
        }
        if lookup(&live, a, r as usize).is_none() {
            out.push(r);
            if limit.map(|l| out.len() >= l).unwrap_or(false) {
                break;
            }
        }
    }
    Some(out)
}

fn decide(shared: &Arc<(Mutex<State>, Condvar)>, tool: &Tool, roots: &[PathBuf], a: &Arc<Archive>, folder: usize, emit: &Emit) {
    if tool.problem().is_some() {
        return;
    }
    let (files, _, size, _) = a.stats(folder);
    let seconds = plan::run_overhead(a) + size as f64 / plan::WRITE_RATE + plan::PER_FILE * files as f64;
    if a.folders[folder].kind == Kind::Dir && seconds <= PREFETCH_SECONDS {
        let rows = a.rows_below(folder);
        if let Some(todo) = missing(shared, roots, a, &rows, None) {
            if !todo.is_empty() {
                prefetch_whole(tool, a, folder, &todo, emit);
            }
        }
    } else {
        let rows: Vec<u32> = a.folders[folder].files.iter().take(NEIGHBOURS * 4).copied().collect();
        prefetch_rows(shared, tool, roots, a, &rows);
    }
}

fn prefetch_whole(tool: &Tool, a: &Archive, folder: usize, rows: &[u32], emit: &Emit) {
    let label = a.label_path(folder);
    emit(PreviewEvent::Status(format!("Prefetching {label} ({} files)", crate::tables::thousands(rows.len() as u64))));
    let tmp = cache_root().join(".prefetch");
    let _ = fs::remove_dir_all(&tmp);
    if fs::create_dir_all(&tmp).is_err() {
        return;
    }
    let code = tool.run(
        vec![
            Arg::Path(a.info.mnf.clone()),
            Arg::Path(tmp.clone()),
            "--matchfilename".into(),
            Arg::Text(a.folder_path(folder).replace('/', "\\")),
            "--noparsegr2".into(),
        ],
        &mut |_| {},
        None,
    );
    let placed = rows.iter().filter(|&&r| place(&tmp, a, r as usize)).count();
    let _ = fs::remove_dir_all(&tmp);
    emit(PreviewEvent::Status(if code == 0 {
        format!("{label}: {} files ready to preview", crate::tables::thousands(placed as u64))
    } else {
        String::new()
    }));
}

fn prefetch_rows(shared: &Arc<(Mutex<State>, Condvar)>, tool: &Tool, roots: &[PathBuf], a: &Archive, rows: &[u32]) {
    if tool.problem().is_some() {
        return;
    }
    let Some(todo) = missing(shared, roots, a, rows, Some(NEIGHBOURS)) else { return };
    for row in todo {
        if interrupted(shared, true) {
            return;
        }
        pull_one(tool, a, row as usize);
    }
}

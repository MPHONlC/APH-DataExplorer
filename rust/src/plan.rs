use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use crate::images;
use crate::tables::{Archive, Kind};
use crate::tool::{Arg, Tool};

pub const RUN_BASE: f64 = 0.6;
pub const RUN_PER_ROW: f64 = 2.2e-6;
pub const WRITE_RATE: f64 = 25e6;
pub const PER_FILE: f64 = 2.3e-3;

#[derive(Clone, Debug, PartialEq)]
pub enum RunKind {
    All,
    Match(String),
    DatArchive(u16),
    File(u32),
}

#[derive(Clone, Debug)]
pub struct Run {
    pub kind: RunKind,
    pub rows: Vec<u32>,
    pub seconds: f64,
    pub size: u64,
}

impl Run {
    pub fn args(&self) -> Vec<Arg> {
        match &self.kind {
            RunKind::Match(v) => vec!["--matchfilename".into(), Arg::Text(v.clone())],
            RunKind::DatArchive(a) => vec!["-a".into(), Arg::Text(a.to_string())],
            RunKind::File(f) => vec!["-f".into(), Arg::Text(f.to_string())],
            RunKind::All => Vec::new(),
        }
    }

    pub fn describe(&self) -> String {
        match &self.kind {
            RunKind::All => "everything in the archive".into(),
            RunKind::Match(v) => format!("names containing {v}"),
            RunKind::DatArchive(a) => format!("all of archive {a}"),
            RunKind::File(f) => format!("file index {f}"),
        }
    }
}

pub fn run_overhead(a: &Archive) -> f64 {
    RUN_BASE + RUN_PER_ROW * a.n as f64
}

pub fn fmt_seconds(s: f64) -> String {
    let s = s.round() as u64;
    if s < 60 {
        format!("{} s", s.max(1))
    } else if s < 3600 {
        format!("{} min {:02} s", s / 60, s % 60)
    } else {
        format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
    }
}

fn file_runs(a: &Archive, rows: &[u32], overhead: f64) -> Vec<Run> {
    let mut by_fidx: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &row in rows {
        by_fidx.entry(a.fidx[row as usize]).or_default().push(row);
    }
    by_fidx
        .into_iter()
        .map(|(fidx, rws)| {
            let sharing = a.fidx_count(fidx).max(rws.len()) as u64;
            let own: u64 = rws.iter().map(|&r| a.size[r as usize] as u64).sum();
            let size = own * sharing / rws.len() as u64;
            Run { kind: RunKind::File(fidx), rows: rws, seconds: overhead + size as f64 / WRITE_RATE + PER_FILE * sharing as f64, size }
        })
        .collect()
}

fn whole(a: &Archive, folder: usize, overhead: f64) -> Option<Run> {
    let f = &a.folders[folder];
    match f.kind {
        Kind::Root | Kind::Dir => {
            let (files, _, size, _) = a.stats(folder);
            let seconds = overhead + size as f64 / WRITE_RATE + PER_FILE * files as f64;
            let kind = if f.kind == Kind::Root { RunKind::All } else { RunKind::Match(a.folder_path(folder).replace('/', "\\")) };
            Some(Run { kind, rows: Vec::new(), seconds, size })
        }
        Kind::Dat => {
            let (count, size) = a.arch_total(f.arch);
            Some(Run { kind: RunKind::DatArchive(f.arch), rows: Vec::new(), seconds: overhead + size as f64 / WRITE_RATE + PER_FILE * count as f64, size })
        }
        Kind::Unmapped => None,
    }
}

pub fn covers(a: &Archive, run: &Run, row: u32) -> bool {
    match &run.kind {
        RunKind::All => true,
        RunKind::DatArchive(x) => a.arch[row as usize] == *x,
        RunKind::Match(v) => a.native_name(row as usize).map(|n| n.to_lowercase().contains(&v.to_lowercase())).unwrap_or(false),
        RunKind::File(f) => a.fidx[row as usize] == *f,
    }
}

pub fn plan(a: &Archive, selected: &[u32]) -> Vec<Run> {
    let selected: HashSet<u32> = selected.iter().copied().collect();
    if selected.is_empty() {
        return Vec::new();
    }
    let overhead = run_overhead(a);
    let mut inside: HashMap<usize, Vec<u32>> = HashMap::new();
    let mut marked: HashSet<usize> = HashSet::new();
    let mut sorted: Vec<u32> = selected.iter().copied().collect();
    sorted.sort_unstable();
    for &row in &sorted {
        let f = a.folder_of(row as usize);
        inside.entry(f).or_default().push(row);
        let mut cur = Some(f);
        while let Some(c) = cur {
            if !marked.insert(c) {
                break;
            }
            cur = a.folders[c].parent;
        }
    }
    fn best(a: &Archive, folder: usize, inside: &HashMap<usize, Vec<u32>>, marked: &HashSet<usize>, overhead: f64) -> Vec<Run> {
        let mut runs = file_runs(a, inside.get(&folder).map(|v| v.as_slice()).unwrap_or(&[]), overhead);
        for &sub in &a.folders[folder].subs {
            if marked.contains(&sub) {
                runs.extend(best(a, sub, inside, marked, overhead));
            }
        }
        if let Some(one) = whole(a, folder, overhead) {
            let total: f64 = runs.iter().map(|r| r.seconds).sum();
            if one.seconds <= total {
                return vec![one];
            }
        }
        runs
    }
    let mut runs = best(a, a.root(), &inside, &marked, overhead);
    let mut remaining = selected;
    for run in &runs {
        if matches!(run.kind, RunKind::File(_)) {
            for r in &run.rows {
                remaining.remove(r);
            }
        }
    }
    for run in runs.iter_mut() {
        if !matches!(run.kind, RunKind::File(_)) {
            let mut rows: Vec<u32> = remaining.iter().copied().filter(|&r| covers(a, run, r)).collect();
            rows.sort_unstable();
            for r in &rows {
                remaining.remove(r);
            }
            run.rows = rows;
        }
    }
    runs.retain(|r| !r.rows.is_empty());
    if !remaining.is_empty() {
        let mut rest: Vec<u32> = remaining.into_iter().collect();
        rest.sort_unstable();
        runs.extend(file_runs(a, &rest, overhead));
    }
    runs
}

pub fn substring_plan(a: &Archive, needle: &str, rows: &[u32]) -> Vec<Run> {
    let size: u64 = rows.iter().map(|&r| a.size[r as usize] as u64).sum();
    vec![Run {
        kind: RunKind::Match(needle.to_string()),
        rows: rows.to_vec(),
        seconds: run_overhead(a) + size as f64 / WRITE_RATE + PER_FILE * rows.len() as f64,
        size,
    }]
}

pub fn plan_seconds(runs: &[Run]) -> f64 {
    runs.iter().map(|r| r.seconds).sum()
}

pub fn find_output(tmp: &Path, a: &Archive, row: usize) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut found = Vec::new();
    if let Some(name) = a.name(row) {
        let path = tmp.join(name.trim_matches('/'));
        if path.exists() {
            found.push(path);
        }
    }
    let stem = tmp.join(a.twin_stem(row));
    let mut twins = Vec::new();
    if let (Some(dir), Some(base)) = (stem.parent(), stem.file_name().map(|b| b.to_string_lossy().to_string())) {
        if let Ok(entries) = fs::read_dir(dir) {
            let prefix = format!("{base}.");
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with(&prefix) {
                    twins.push(e.path());
                }
            }
        }
    }
    twins.sort();
    (found, twins)
}

pub fn find_other_rows(tmp: &Path, a: &Archive) -> Vec<usize> {
    let mut rows = Vec::new();
    let Ok(dirs) = fs::read_dir(tmp) else { return rows };
    for d in dirs.flatten() {
        let name = d.file_name().to_string_lossy().to_string();
        if name.len() != 3 || !name.bytes().all(|b| b.is_ascii_digit()) || !d.path().is_dir() {
            continue;
        }
        let Ok(files) = fs::read_dir(d.path()) else { continue };
        for f in files.flatten() {
            let fname = f.file_name().to_string_lossy().to_string();
            let stem = fname.split('.').next().unwrap_or("");
            if !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(n) = stem.parse::<usize>() {
                    if n < a.n {
                        rows.push(n);
                    }
                }
            }
        }
    }
    rows.sort_unstable();
    rows.dedup();
    rows
}

pub fn move_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(dir) = dst.parent() {
        fs::create_dir_all(dir)?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(src, dst)?;
            fs::remove_file(src)
        }
    }
}

#[derive(Clone)]
pub struct Options {
    pub dest: PathBuf,
    pub preserve_parents: bool,
    pub base: String,
    pub png: bool,
    pub keep_dds: bool,
    pub lang_csv: bool,
    pub keep_numbered: bool,
}

pub struct Job {
    pub tool: Tool,
    pub archive: Arc<Archive>,
    pub runs: Vec<Run>,
    pub options: Options,
    pub cancel: Arc<AtomicBool>,
    pub written: Vec<PathBuf>,
    pub missing: Vec<u32>,
    pub failed_conversions: Vec<String>,
}

impl Job {
    pub fn new(tool: Tool, archive: Arc<Archive>, runs: Vec<Run>, options: Options, cancel: Arc<AtomicBool>) -> Self {
        Job { tool, archive, runs, options, cancel, written: Vec::new(), missing: Vec::new(), failed_conversions: Vec::new() }
    }

    fn target(&self, row: usize, src_ext: Option<&str>) -> PathBuf {
        let a = &self.archive;
        let o = &self.options;
        match a.name(row) {
            None => o.dest.join("unmapped").join(a.dat_name(a.arch[row])).join(format!("{row:06}{}", src_ext.unwrap_or(""))),
            Some(name) => {
                let mut rel = name.to_string();
                if !o.preserve_parents && !o.base.is_empty() && rel.to_lowercase().starts_with(&o.base.to_lowercase()) {
                    rel = rel[o.base.len()..].to_string();
                }
                o.dest.join(rel.trim_matches('/'))
            }
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn execute(&mut self, progress: &mut dyn FnMut(f64, &str), log: &mut dyn FnMut(&str)) -> bool {
        let _ = fs::create_dir_all(&self.options.dest);
        let total = plan_seconds(&self.runs).max(1e-9);
        let mut done = 0.0f64;
        let tmp = self.options.dest.join(".aph-extract-tmp");
        let runs = self.runs.clone();
        let count = runs.len();
        for (i, run) in runs.iter().enumerate() {
            if self.cancelled() {
                break;
            }
            let _ = fs::remove_dir_all(&tmp);
            let _ = fs::create_dir_all(&tmp);
            let label = format!("Run {} of {count}: {} ({} files)", i + 1, run.describe(), crate::tables::thousands(run.rows.len() as u64));
            log(&label);
            let start = Instant::now();
            progress(done / total, &label);
            let subfile = regex::Regex::new(r"Subfile\s+(\d+)\s+of\s+(\d+)").expect("regex");
            let mut args = vec![Arg::Path(self.archive.info.mnf.clone()), Arg::Path(tmp.clone())];
            args.extend(run.args());
            args.push("--noparsegr2".into());
            let seconds = run.seconds;
            let code = {
                let mut on_line = |text: &str| {
                    let inside = if let Some(c) = subfile.captures(text) {
                        let a: f64 = c[1].parse().unwrap_or(0.0);
                        let b: f64 = c[2].parse::<f64>().unwrap_or(1.0).max(1.0);
                        a / b
                    } else {
                        if !text.trim().is_empty() {
                            log(&format!("  {}", text.trim()));
                        }
                        start.elapsed().as_secs_f64().min(seconds) / seconds.max(0.001)
                    };
                    progress(((done + inside.min(1.0) * seconds) / total).min(0.98), &label);
                };
                self.tool.run(args, &mut on_line, Some(&self.cancel))
            };
            if self.cancelled() {
                break;
            }
            if code != 0 {
                log(&format!("  EsoExtractData stopped with exit code {code}"));
            }
            self.collect(&tmp, &run.rows, log);
            done += run.seconds;
            progress(done / total, &label);
        }
        let _ = fs::remove_dir_all(&tmp);
        if !self.cancelled() {
            self.convert(progress, log);
        }
        let ok = !self.cancelled();
        progress(1.0, if ok { "Done" } else { "Cancelled" });
        ok
    }

    fn collect(&mut self, tmp: &Path, rows: &[u32], log: &mut dyn FnMut(&str)) {
        let before = self.missing.len();
        for &row in rows {
            let row = row as usize;
            let (named, twins) = find_output(tmp, &self.archive, row);
            if named.is_empty() && twins.is_empty() {
                self.missing.push(row as u32);
                continue;
            }
            if let Some(first) = named.first() {
                let dst = self.target(row, None);
                if move_file(first, &dst).is_ok() {
                    self.written.push(dst);
                }
                if self.options.keep_numbered {
                    for twin in &twins {
                        if let Ok(rel) = twin.strip_prefix(tmp) {
                            let keep = self.options.dest.join("numbered").join(rel);
                            let _ = move_file(twin, &keep);
                        }
                    }
                }
                continue;
            }
            if self.archive.name(row).is_some() {
                let twin = twins.iter().min_by_key(|t| t.as_os_str().len()).cloned().unwrap_or_default();
                let dst = self.target(row, None);
                if move_file(&twin, &dst).is_ok() {
                    self.written.push(dst);
                }
                continue;
            }
            for twin in &twins {
                let ext = twin.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
                let dst = self.target(row, Some(&ext));
                if move_file(twin, &dst).is_ok() {
                    self.written.push(dst);
                }
            }
        }
        let missing = self.missing.len() - before;
        if missing > 0 {
            log(&format!("  {} files were not written by EsoExtractData so far", crate::tables::thousands(self.missing.len() as u64)));
        }
    }

    fn convert(&mut self, progress: &mut dyn FnMut(f64, &str), log: &mut dyn FnMut(&str)) {
        if self.options.png {
            let dds: Vec<PathBuf> = self.written.iter().filter(|p| p.to_string_lossy().to_lowercase().ends_with(".dds")).cloned().collect();
            if !dds.is_empty() {
                log(&format!("Converting {} DDS files to PNG", crate::tables::thousands(dds.len() as u64)));
                let errors = images::convert_many(&dds, &mut |n, total| {
                    if n % 200 == 0 || n == total {
                        progress(0.99, &format!("PNG {} of {}", crate::tables::thousands(n as u64), crate::tables::thousands(total as u64)));
                    }
                });
                if !self.options.keep_dds {
                    let failed: HashSet<&PathBuf> = errors.iter().map(|(p, _)| p).collect();
                    for p in &dds {
                        if !failed.contains(p) && p.with_extension("png").exists() {
                            let _ = fs::remove_file(p);
                        }
                    }
                }
                for (p, e) in &errors {
                    self.failed_conversions.push(format!("{}: {e}", p.display()));
                }
            }
        }
        if self.options.lang_csv {
            let langs: Vec<PathBuf> = self.written.iter().filter(|p| p.to_string_lossy().to_lowercase().ends_with(".lang")).cloned().collect();
            for p in langs {
                log(&format!("LANG to CSV: {}", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
                let csv = PathBuf::from(format!("{}.csv", p.display()));
                self.tool.run(vec!["-l".into(), Arg::Path(p.clone()), "-o".into(), Arg::Path(csv)], &mut |_| {}, None);
            }
        }
        for err in &self.failed_conversions {
            log(&format!("  PNG failed: {err}"));
        }
    }
}

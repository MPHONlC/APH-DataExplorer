use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::config;
use crate::tables::Archive;

pub const UESP_PAGE: &str = "https://en.uesp.net/wiki/ESOMod:EsoExtractData";
const SIZE_SLACK: u64 = 1024;

pub fn kind_by_top(top: &str) -> Option<&'static str> {
    match top {
        "esoui" => Some("UI"),
        "gamedata" => Some("GAMEDATA"),
        "granny" => Some("MODELS"),
        "shaders" => Some("SHADERS"),
        _ => None,
    }
}

pub fn kind_by_ext(ext: &str) -> &'static str {
    match ext {
        "dds" | "png" | "tga" => "TEXTURES",
        "gr2" => "MODELS",
        "wav" | "ogg" | "riff" | "fsb" | "bnk" | "wem" => "SOUNDS",
        "xv4" | "bik" | "bk2" => "VIDEO",
        "ttf" | "otf" | "slug" => "FONTS",
        "fx" | "fxh" | "ffx" | "hlsl" => "SHADERS",
        "lua" | "luac" | "xml" => "UI",
        "lang" | "csv" => "LANG",
        "hkx" => "ANIMATIONS",
        "psb2" => "EFFECTS",
        "esoiddata" | "esofiledata" | "zosft" | "dat" | "txt" => "DATA",
        _ => "OTHER",
    }
}

#[derive(Clone, PartialEq)]
pub struct WineBuild {
    pub label: String,
    pub wine: PathBuf,
    pub system: bool,
}

impl WineBuild {
    pub fn wineserver(&self) -> PathBuf {
        if self.system {
            return which("wineserver").unwrap_or_else(|| PathBuf::from("wineserver"));
        }
        self.wine.parent().map(|p| p.join("wineserver")).unwrap_or_else(|| PathBuf::from("wineserver"))
    }

    pub fn prefix(&self) -> PathBuf {
        let base = config::wine_prefix();
        if self.system {
            base
        } else {
            PathBuf::from(format!("{}-proton", base.to_string_lossy()))
        }
    }
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

pub fn is_executable(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

pub fn find_wine_builds() -> Vec<WineBuild> {
    let mut builds = Vec::new();
    if let Some(system) = which("wine") {
        builds.push(WineBuild { label: "Wine (system)".into(), wine: system, system: true });
    }
    let mut roots = Vec::new();
    for lib in config::steam_libraries() {
        roots.push(lib.join("steamapps").join("common"));
    }
    for root in config::steam_roots() {
        roots.push(root.join("compatibilitytools.d"));
    }
    roots.push(PathBuf::from("/usr/share/steam/compatibilitytools.d"));
    let mut seen = HashSet::new();
    for root in roots {
        let mut hits = config::expand(&root.join("*/files/bin/wine"));
        hits.sort();
        for wine in hits {
            let real = fs::canonicalize(&wine).unwrap_or_else(|_| wine.clone());
            if seen.contains(&real) || !is_executable(&wine) {
                continue;
            }
            seen.insert(real);
            let name = wine
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
                .and_then(Path::file_name)
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.to_lowercase().contains("proton") || wine.to_string_lossy().contains("compatibilitytools.d") {
                builds.push(WineBuild { label: name, wine, system: false });
            }
        }
    }
    builds
}

pub fn pick_wine(builds: &[WineBuild], wanted: &str) -> Option<WineBuild> {
    builds
        .iter()
        .find(|b| b.wine.to_string_lossy() == wanted)
        .or_else(|| builds.first())
        .cloned()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ExeProblem {
    MissingFolder,
    MissingExe,
    MissingOodle,
}

pub fn exe_problem(dir: &Path) -> Option<ExeProblem> {
    if dir.as_os_str().is_empty() || !dir.is_dir() {
        return Some(ExeProblem::MissingFolder);
    }
    if !dir.join("EsoExtractData.exe").exists() {
        return Some(ExeProblem::MissingExe);
    }
    if !dir.join("oo2core_8_win64.dll").exists() {
        return Some(ExeProblem::MissingOodle);
    }
    None
}

pub fn best_tool_folder(exe_dirs: &[PathBuf]) -> Option<PathBuf> {
    exe_dirs
        .iter()
        .max_by_key(|d| {
            let sibling = d.parent().map(|p| p.join("EXTRACTED")).unwrap_or_default();
            let mtime = fs::metadata(d.join("EsoExtractData.exe"))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (exe_problem(d).is_none(), config::looks_like_dump(&sibling), mtime)
        })
        .cloned()
}

pub fn cloexec_inherited() {
    let Ok(dir) = fs::read_dir("/proc/self/fd") else { return };
    let fds: Vec<i32> = dir.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).filter(|&fd| fd > 2).collect();
    for fd in fds {
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
            }
        }
    }
}

pub fn spawn_reaped(cmd: &mut Command) -> std::io::Result<()> {
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub struct WarmWine {
    build: Option<WineBuild>,
    started: bool,
}

impl WarmWine {
    pub fn new() -> Self {
        WarmWine { build: None, started: false }
    }

    pub fn start(&mut self, build: Option<&WineBuild>) {
        if self.build.as_ref() == build && self.started {
            return;
        }
        self.stop();
        let Some(build) = build else { return };
        let _ = fs::create_dir_all(build.prefix());
        let mut cmd = Command::new(build.wineserver());
        cmd.arg("-p900")
            .env("WINEPREFIX", build.prefix())
            .env("WINEDEBUG", "-all")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        self.started = spawn_reaped(&mut cmd).is_ok();
        self.build = Some(build.clone());
    }

    pub fn stop(&mut self) {
        if let Some(build) = self.build.take() {
            let _ = Command::new(build.wineserver())
                .arg("-k")
                .env("WINEPREFIX", build.prefix())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        self.started = false;
    }
}

fn extracted_candidates(root: &Path, archive: &Archive, row: usize) -> Vec<PathBuf> {
    if let Some(name) = archive.name(row) {
        let rel = name.trim_matches('/');
        let top = rel.split('/').next().unwrap_or("").to_lowercase();
        let ext = rel.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
        let mut out = Vec::new();
        if let Some(kind) = kind_by_top(&top) {
            out.push(root.join(kind).join(rel));
        } else if rel.to_lowercase().starts_with("art/maps/") {
            out.push(root.join("MAPS").join("tiles").join(&rel["art/maps/".len()..]));
        } else {
            out.push(root.join(kind_by_ext(&ext)).join(rel));
        }
        out.push(root.join(rel));
        return out;
    }
    let arch = archive.arch[row];
    let Ok(mut guard) = UNNAMED.lock() else { return Vec::new() };
    let map = guard.get_or_insert_with(HashMap::new);
    let index = map.entry((root.to_path_buf(), arch)).or_insert_with(|| unnamed_index(root, arch));
    index.get(&row).cloned().unwrap_or_default()
}

type UnnamedIndex = HashMap<usize, Vec<PathBuf>>;

static UNNAMED: Mutex<Option<HashMap<(PathBuf, u16), UnnamedIndex>>> = Mutex::new(None);

fn unnamed_index(root: &Path, arch: u16) -> UnnamedIndex {
    let mut index: UnnamedIndex = HashMap::new();
    let base = root.join("UNNAMED");
    let Ok(kinds) = fs::read_dir(&base) else { return index };
    for kind in kinds.flatten() {
        let folder = kind.path().join(format!("{arch:03}"));
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let stem = name.split('.').next().unwrap_or("");
            if !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(n) = stem.parse::<usize>() {
                    index.entry(n).or_default().push(entry.path());
                }
            }
        }
    }
    index
}

pub fn find_extracted(roots: &[PathBuf], archive: &Archive, row: usize) -> Vec<PathBuf> {
    let Ok(mnf_time) = fs::metadata(&archive.info.mnf).and_then(|m| m.modified()) else { return Vec::new() };
    let expected = archive.size[row] as u64;
    for root in roots {
        if root.as_os_str().is_empty() || !root.is_dir() {
            continue;
        }
        for path in extracted_candidates(root, archive, row) {
            let Ok(meta) = fs::metadata(&path) else { continue };
            if meta.modified().map(|t| t < mnf_time).unwrap_or(true) {
                continue;
            }
            let size = meta.len();
            if size <= expected && expected - size <= SIZE_SLACK {
                let mut out = vec![path.clone()];
                if path.to_string_lossy().to_lowercase().ends_with(".riff") {
                    let text = path.to_string_lossy().to_string();
                    let stem = path.with_extension("").to_string_lossy().to_string();
                    for extra in [format!("{text}.ogg"), format!("{text}.wav"), format!("{stem}.ogg"), format!("{stem}.wav")] {
                        let p = PathBuf::from(extra);
                        if p.exists() && !out.contains(&p) {
                            out.push(p);
                        }
                    }
                }
                return out;
            }
        }
    }
    Vec::new()
}

pub fn forget_unnamed() {
    if let Ok(mut cache) = UNNAMED.lock() {
        *cache = None;
    }
}

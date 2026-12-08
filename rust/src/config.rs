use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const APP_NAME: &str = "APH Data Explorer";
pub const APP_ID: &str = "aph-data-explorer";
pub const INSTALL_NAMES: [&str; 2] = ["The Elder Scrolls Online", "The Elder Scrolls Online PTS"];
pub const ARCHIVE_ORDER: [&str; 2] = ["depot/eso.mnf", "game/client/game.mnf"];
const STEAM_ROOTS: [&str; 6] = [
    ".local/share/Steam",
    ".steam/steam",
    ".steam/root",
    ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ".var/app/com.valvesoftware.Steam/data/Steam",
    "snap/steam/common/.local/share/Steam",
];
const PREFIX_PLACES: [&str; 9] = [
    ".wine",
    "Games/*",
    "Games/Heroic/Prefixes/*",
    "Games/Heroic/Prefixes/default/*",
    ".local/share/lutris/prefixes/*",
    ".local/share/bottles/bottles/*",
    ".var/app/com.usebottles.bottles/data/bottles/bottles/*",
    ".var/app/net.lutris.Lutris/data/lutris/prefixes/*",
    ".local/share/wineprefixes/*",
];
const WINDOWS_GAME_DIRS: [&str; 2] = [
    "drive_c/Program Files (x86)/Zenimax Online",
    "drive_c/Program Files/Zenimax Online",
];
const SKIP_DIRS: [&str; 17] = [
    ".cache", ".git", "node_modules", "__pycache__", ".npm", ".cargo", ".rustup", "proc", "sys", "dev",
    "compatdata", "shadercache", "steamapps", "pfx", ".local", ".var", "snap",
];

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

pub fn wine_prefix() -> PathBuf {
    home().join(".local/share/wineprefixes/esoextract")
}

pub fn cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".cache"));
    let path = base.join(APP_ID);
    let _ = fs::create_dir_all(&path);
    path
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config"));
    base.join(APP_ID)
}

pub fn expand(pattern: &Path) -> Vec<PathBuf> {
    let text = pattern.to_string_lossy().to_string();
    if !text.contains('*') {
        return if pattern.exists() { vec![pattern.to_path_buf()] } else { Vec::new() };
    }
    let mut parts = Vec::new();
    let mut fixed = PathBuf::new();
    let mut seen_star = false;
    for comp in pattern.components() {
        let s = comp.as_os_str().to_string_lossy().to_string();
        if !seen_star && !s.contains('*') {
            fixed.push(comp);
        } else {
            seen_star = true;
            parts.push(s);
        }
    }
    let mut current = vec![fixed];
    for part in parts {
        let mut next = Vec::new();
        for base in &current {
            if part.contains('*') {
                let Ok(entries) = fs::read_dir(base) else { continue };
                let mut names: Vec<_> = entries.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
                names.sort();
                for name in names {
                    if wildcard(&part, &name) && !(name.starts_with('.') && !part.starts_with('.')) {
                        next.push(base.join(name));
                    }
                }
            } else {
                let p = base.join(&part);
                if p.exists() {
                    next.push(p);
                }
            }
        }
        current = next;
    }
    current
}

fn wildcard(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == n[ni] || p[pi] == '?') {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn user_name() -> String {
    std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_default()
}

pub fn mount_roots() -> Vec<PathBuf> {
    let user = user_name();
    let mut out = Vec::new();
    let mut patterns = vec!["/mnt/*".to_string(), "/media/*".to_string()];
    if !user.is_empty() {
        patterns.push(format!("/media/{user}/*"));
        patterns.push(format!("/run/media/{user}/*"));
    }
    patterns.push("/data".into());
    patterns.push("/games".into());
    for pattern in patterns {
        for p in expand(Path::new(&pattern)) {
            if p.is_dir() {
                out.push(p);
            }
        }
    }
    out
}

fn real(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

pub fn steam_roots() -> Vec<PathBuf> {
    STEAM_ROOTS.iter().map(|r| home().join(r)).collect()
}

pub fn steam_libraries() -> Vec<PathBuf> {
    let mut libs = Vec::new();
    let quoted = regex::Regex::new(r#""path"\s+"([^"]+)""#).expect("regex");
    for root in steam_roots() {
        let vdf = root.join("steamapps/libraryfolders.vdf");
        if let Ok(bytes) = fs::read(&vdf) {
            let text = String::from_utf8_lossy(&bytes);
            for cap in quoted.captures_iter(&text) {
                libs.push(PathBuf::from(&cap[1]));
            }
        }
        if root.join("steamapps").is_dir() {
            libs.push(root);
        }
    }
    for root in mount_roots() {
        for pattern in ["steamapps", "*/steamapps", "*/*/steamapps"] {
            for hit in expand(&root.join(pattern)) {
                if let Some(parent) = hit.parent() {
                    libs.push(parent.to_path_buf());
                }
            }
        }
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for lib in libs {
        let r = real(&lib);
        if r.is_dir() && seen.insert(r) {
            out.push(lib);
        }
    }
    out
}

pub fn is_install(path: &Path) -> bool {
    path.join("depot/eso.mnf").exists() || path.join("game/client/game.mnf").exists()
}

pub fn detect_installs() -> Vec<PathBuf> {
    let libraries = steam_libraries();
    let mut candidates = Vec::new();
    for lib in &libraries {
        for name in INSTALL_NAMES {
            candidates.push(lib.join("steamapps/common/Zenimax Online").join(name));
        }
    }
    let mut prefixes = Vec::new();
    for place in PREFIX_PLACES {
        prefixes.extend(expand(&home().join(place)));
    }
    for lib in &libraries {
        prefixes.extend(expand(&lib.join("steamapps/compatdata/*/pfx")));
    }
    for prefix in &prefixes {
        for games in WINDOWS_GAME_DIRS {
            for name in INSTALL_NAMES {
                candidates.push(prefix.join(games).join(name));
            }
        }
    }
    for root in mount_roots() {
        for pattern in ["Zenimax Online/*", "*/Zenimax Online/*", "*/*/Zenimax Online/*"] {
            candidates.extend(expand(&root.join(pattern)));
        }
    }
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for path in candidates {
        let r = real(&path);
        if seen.contains(&r) || !is_install(&path) {
            continue;
        }
        seen.insert(r);
        found.push(path);
    }
    found
}

pub fn looks_like_dump(path: &Path) -> bool {
    path.join("MAPS").join("tiles").is_dir() || path.join("_raw").join("game_mnf.txt").exists()
}

pub fn find_tools(time_limit: Duration, max_depth: usize) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let started = Instant::now();
    let mut exe_dirs: Vec<PathBuf> = Vec::new();
    let mut dumps: Vec<PathBuf> = Vec::new();
    let mut tops = vec![home()];
    tops.extend(mount_roots());
    for top in tops {
        let mut stack = vec![(top, 0usize)];
        while let Some((folder, depth)) = stack.pop() {
            if started.elapsed() > time_limit {
                return (exe_dirs, dumps);
            }
            let Ok(entries) = fs::read_dir(&folder) else { continue };
            let mut subs = Vec::new();
            let mut has_exe = false;
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let Ok(kind) = entry.file_type() else { continue };
                if kind.is_dir() {
                    if SKIP_DIRS.contains(&name.as_str()) || name == "Trash" || (depth == 0 && name.starts_with('.')) {
                        continue;
                    }
                    subs.push(entry.path());
                } else if name == "EsoExtractData.exe" {
                    has_exe = true;
                }
            }
            if has_exe && !exe_dirs.contains(&folder) {
                exe_dirs.push(folder.clone());
                if let Some(parent) = folder.parent() {
                    let sibling = parent.join("EXTRACTED");
                    if looks_like_dump(&sibling) && !dumps.contains(&sibling) {
                        dumps.push(sibling);
                    }
                }
            }
            if looks_like_dump(&folder) {
                if !dumps.contains(&folder) {
                    dumps.push(folder.clone());
                }
                continue;
            }
            if depth >= max_depth {
                continue;
            }
            subs.sort();
            for sub in subs.into_iter().rev() {
                stack.push((sub, depth + 1));
            }
        }
    }
    (exe_dirs, dumps)
}

pub fn default_dump_folder(known: &[PathBuf]) -> PathBuf {
    known.first().cloned().unwrap_or_else(|| home().join("ESO-Extracted").join("EXTRACTED"))
}

pub fn archives_in(install: &Path) -> Vec<String> {
    let mut rels = Vec::new();
    for pattern in ["*/*.mnf", "*/*/*.mnf"] {
        for path in expand(&install.join(pattern)) {
            if let Ok(rel) = path.strip_prefix(install) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                if !rels.contains(&rel) {
                    rels.push(rel);
                }
            }
        }
    }
    rels.sort_by(|a, b| {
        let ra = ARCHIVE_ORDER.iter().position(|o| o == a).unwrap_or(ARCHIVE_ORDER.len());
        let rb = ARCHIVE_ORDER.iter().position(|o| o == b).unwrap_or(ARCHIVE_ORDER.len());
        (ra, a.as_str()).cmp(&(rb, b.as_str()))
    });
    rels
}

pub fn install_label(install: &Path) -> String {
    let text = install.to_string_lossy().trim_end_matches('/').to_string();
    let name = text.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(&text).to_string();
    let where_ = if let Some(at) = text.find("/steamapps/") {
        text[..at].to_string()
    } else if let Some(at) = text.find("/drive_c/") {
        text[..at].to_string()
    } else {
        Path::new(&text).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
    };
    format!("{name}  ·  {where_}")
}

pub fn is_pts(path: &Path) -> bool {
    path.components().any(|c| c.as_os_str().to_string_lossy().ends_with("PTS"))
}

pub fn expand_user(text: &str) -> PathBuf {
    let t = text.trim();
    if t == "~" {
        return home();
    }
    if let Some(rest) = t.strip_prefix("~/") {
        return home().join(rest);
    }
    PathBuf::from(t)
}

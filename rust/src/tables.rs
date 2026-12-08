use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::config;
use crate::tool::{Arg, Tool};

const CACHE_MAGIC: &[u8; 8] = b"APHDE\x00\x00\x01";

pub fn human_size(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "kB", "MB", "GB", "TB"] {
        if v < 1024.0 || unit == "TB" {
            return if unit == "B" { format!("{v:.0} {unit}") } else { format!("{v:.1} {unit}") };
        }
        v /= 1024.0;
    }
    format!("{n} B")
}

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn exact_size(n: u64) -> String {
    format!("{} ({} bytes)", human_size(n), thousands(n))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Root,
    Dir,
    Unmapped,
    Dat,
}

pub struct Folder {
    pub name: String,
    pub parent: Option<usize>,
    pub subs: Vec<usize>,
    pub files: Vec<u32>,
    pub kind: Kind,
    pub arch: u16,
    pub stats: (u64, u64, u64, u64),
}

#[derive(Clone)]
pub struct ArchiveInfo {
    pub install: PathBuf,
    pub rel: String,
    pub mnf: PathBuf,
    pub key: String,
    pub dat_prefix: String,
}

impl ArchiveInfo {
    pub fn new(install: &Path, rel: &str) -> Self {
        let mnf = install.join(rel);
        let dat_prefix = Path::new(rel).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let mut hasher = Sha1::new();
        hasher.update(mnf.to_string_lossy().as_bytes());
        let key: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>()[..16].to_string();
        ArchiveInfo { install: install.to_path_buf(), rel: rel.to_string(), mnf, key, dat_prefix }
    }

    pub fn label(&self) -> String {
        self.rel.replace('/', "\\")
    }

    pub fn short(&self) -> String {
        self.rel.rsplit('/').next().unwrap_or(&self.rel).trim_end_matches(".mnf").to_string()
    }

    fn cache_file(&self) -> Option<PathBuf> {
        let meta = fs::metadata(&self.mnf).ok()?;
        let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
        Some(config::cache_dir().join("tables-rs").join(format!("{}-{}-{}.bin", self.key, meta.len(), mtime)))
    }
}

pub struct Archive {
    pub info: ArchiveInfo,
    pub n: usize,
    pub fidx: Vec<u32>,
    pub size: Vec<u32>,
    pub zsize: Vec<u32>,
    pub arch: Vec<u16>,
    names: HashMap<u32, Box<str>>,
    pub folders: Vec<Folder>,
    pub named: Vec<u32>,
    lower: Vec<Box<str>>,
    folder_of: Vec<u32>,
    unmapped: HashMap<u16, usize>,
    fidx_sorted: Vec<u32>,
    arch_totals: HashMap<u16, (u64, u64)>,
}

struct Dump {
    fidx: Vec<u32>,
    size: Vec<u32>,
    zsize: Vec<u32>,
    arch: Vec<u16>,
    names: HashMap<u32, Box<str>>,
}

pub fn hex32(s: &str) -> Result<u32, String> {
    let t = s.trim();
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    u32::from_str_radix(t, 16).map_err(|e| format!("{s:?}: {e}"))
}

fn parse_dump(path: &Path) -> Result<Dump, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(file);
    let mut d = Dump { fidx: Vec::new(), size: Vec::new(), zsize: Vec::new(), arch: Vec::new(), names: HashMap::new() };
    let mut raw = Vec::new();
    let mut first = true;
    loop {
        raw.clear();
        let n = reader.read_until(b'\n', &mut raw).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if first {
            first = false;
            continue;
        }
        let line = String::from_utf8_lossy(&raw);
        let line = line.trim_end_matches(['\r', '\n']);
        let parts: Vec<&str> = line.splitn(12, ',').collect();
        if parts.len() < 12 {
            continue;
        }
        let row = d.fidx.len();
        let numbered: usize = parts[0].trim().parse().map_err(|e| format!("{}: {e}", path.display()))?;
        if numbered != row {
            return Err(format!("{}: row {row} is numbered {}", path.display(), parts[0].trim()));
        }
        d.fidx.push(hex32(parts[2])?);
        d.size.push(hex32(parts[4])?);
        d.zsize.push(hex32(parts[5])?);
        d.arch.push(hex32(parts[9])? as u16);
        let name = parts[11].trim();
        if !name.is_empty() {
            let fixed = if name.starts_with('\\') { name.replace('\\', "/") } else { format!("/{}", name.replace('\\', "/")) };
            d.names.insert(row as u32, fixed.into_boxed_str());
        }
    }
    Ok(d)
}

fn write_cache(path: &Path, d: &Dump) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
        if let Some(stem) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.split('-').next()) {
            for old in fs::read_dir(dir)?.flatten() {
                if old.file_name().to_string_lossy().starts_with(&format!("{stem}-")) {
                    let _ = fs::remove_file(old.path());
                }
            }
        }
    }
    let tmp = path.with_extension("part");
    let mut out = std::io::BufWriter::new(fs::File::create(&tmp)?);
    out.write_all(CACHE_MAGIC)?;
    out.write_all(&(d.fidx.len() as u64).to_le_bytes())?;
    for v in [&d.fidx, &d.size, &d.zsize] {
        for x in v.iter() {
            out.write_all(&x.to_le_bytes())?;
        }
    }
    for x in &d.arch {
        out.write_all(&x.to_le_bytes())?;
    }
    let mut rows: Vec<_> = d.names.iter().collect();
    rows.sort_by_key(|(r, _)| **r);
    out.write_all(&(rows.len() as u64).to_le_bytes())?;
    for (row, name) in rows {
        out.write_all(&row.to_le_bytes())?;
        out.write_all(&(name.len() as u32).to_le_bytes())?;
        out.write_all(name.as_bytes())?;
    }
    out.flush()?;
    drop(out);
    fs::rename(&tmp, path)
}

fn read_cache(path: &Path) -> Option<Dump> {
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.read_to_end(&mut bytes).ok()?;
    if bytes.len() < 16 || &bytes[..8] != CACHE_MAGIC {
        return None;
    }
    let mut at = 8usize;
    let mut take = |len: usize| -> Option<&[u8]> {
        let slice = bytes.get(at..at + len)?;
        at += len;
        Some(slice)
    };
    let n = u64::from_le_bytes(take(8)?.try_into().ok()?) as usize;
    let mut read32 = |count: usize| -> Option<Vec<u32>> {
        let raw = take(count * 4)?;
        Some(raw.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
    };
    let fidx = read32(n)?;
    let size = read32(n)?;
    let zsize = read32(n)?;
    let raw = take(n * 2)?;
    let arch: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let count = u64::from_le_bytes(take(8)?.try_into().ok()?) as usize;
    let mut names = HashMap::with_capacity(count);
    for _ in 0..count {
        let row = u32::from_le_bytes(take(4)?.try_into().ok()?);
        let len = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let text = std::str::from_utf8(take(len)?).ok()?;
        names.insert(row, text.into());
    }
    Some(Dump { fidx, size, zsize, arch, names })
}

pub fn load(info: &ArchiveInfo, tool: &Tool, log: &mut dyn FnMut(&str)) -> Result<Archive, String> {
    let cache = info.cache_file().ok_or_else(|| format!("{} is not readable", info.mnf.display()))?;
    let dump = match read_cache(&cache) {
        Some(d) => d,
        None => {
            let d = dump_and_parse(info, tool, log)?;
            let _ = write_cache(&cache, &d);
            d
        }
    };
    Ok(Archive::build(info.clone(), dump))
}

#[cfg(test)]
pub fn load_dump(info: ArchiveInfo, path: &Path) -> Result<Archive, String> {
    Ok(Archive::build(info, parse_dump(path)?))
}

fn dump_and_parse(info: &ArchiveInfo, tool: &Tool, log: &mut dyn FnMut(&str)) -> Result<Dump, String> {
    let tmp = config::cache_dir().join(format!(".table-{}-{}", info.key, std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let out = tmp.join("out");
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mnf_txt = tmp.join("mnf.txt");
    let code = tool.run(
        vec![Arg::Path(info.mnf.clone()), Arg::Path(out), "-k".into(), "-m".into(), Arg::Path(mnf_txt.clone())],
        log,
        None,
    );
    let result = if code != 0 || !mnf_txt.exists() {
        Err(format!("EsoExtractData could not read {} (exit {code})", info.mnf.display()))
    } else {
        parse_dump(&mnf_txt)
    };
    let _ = fs::remove_dir_all(&tmp);
    result
}

impl Archive {
    fn build(info: ArchiveInfo, d: Dump) -> Archive {
        let n = d.fidx.len();
        let mut a = Archive {
            info,
            n,
            fidx: d.fidx,
            size: d.size,
            zsize: d.zsize,
            arch: d.arch,
            names: d.names,
            folders: Vec::new(),
            named: Vec::new(),
            lower: Vec::new(),
            folder_of: vec![0; n],
            unmapped: HashMap::new(),
            fidx_sorted: Vec::new(),
            arch_totals: HashMap::new(),
        };
        a.build_tree();
        a
    }

    fn new_folder(&mut self, name: &str, parent: Option<usize>, kind: Kind, arch: u16) -> usize {
        self.folders.push(Folder { name: name.to_string(), parent, subs: Vec::new(), files: Vec::new(), kind, arch, stats: (0, 0, 0, 0) });
        self.folders.len() - 1
    }

    fn build_tree(&mut self) {
        let root = self.new_folder("", None, Kind::Root, 0);
        let mut children: Vec<HashMap<String, usize>> = vec![HashMap::new()];
        let mut rows: Vec<u32> = self.names.keys().copied().collect();
        rows.sort_unstable();
        for row in rows {
            let name = self.names[&row].clone();
            let parts: Vec<&str> = name.trim_matches('/').split('/').collect();
            let mut f = root;
            for part in &parts[..parts.len().saturating_sub(1)] {
                let found = children[f].get(*part).copied();
                f = match found {
                    Some(sub) => sub,
                    None => {
                        let sub = self.new_folder(part, Some(f), Kind::Dir, 0);
                        children.push(HashMap::new());
                        children[f].insert(part.to_string(), sub);
                        self.folders[f].subs.push(sub);
                        sub
                    }
                };
            }
            self.folders[f].files.push(row);
            self.folder_of[row as usize] = f as u32;
        }
        if self.names.len() < self.n {
            let um = self.new_folder("unmapped", Some(root), Kind::Unmapped, 0);
            self.folders[root].subs.push(um);
            for row in 0..self.n {
                if self.names.contains_key(&(row as u32)) {
                    continue;
                }
                let a = self.arch[row];
                let dat = match self.unmapped.get(&a) {
                    Some(&d) => d,
                    None => {
                        let name = self.dat_name(a);
                        let d = self.new_folder(&name, Some(um), Kind::Dat, a);
                        self.folders[um].subs.push(d);
                        self.unmapped.insert(a, d);
                        d
                    }
                };
                self.folders[dat].files.push(row as u32);
                self.folder_of[row] = dat as u32;
            }
        }
        for i in 0..self.folders.len() {
            let mut subs = std::mem::take(&mut self.folders[i].subs);
            subs.sort_by(|&x, &y| {
                let fx = &self.folders[x];
                let fy = &self.folders[y];
                (fx.kind == Kind::Unmapped, fx.name.to_lowercase()).cmp(&(fy.kind == Kind::Unmapped, fy.name.to_lowercase()))
            });
            self.folders[i].subs = subs;
            if matches!(self.folders[i].kind, Kind::Dir | Kind::Root) && self.folders[i].files.len() > 1 {
                let mut files = std::mem::take(&mut self.folders[i].files);
                files.sort_by_cached_key(|r| self.names[r].to_lowercase());
                self.folders[i].files = files;
            }
        }
        let mut named: Vec<u32> = self.names.keys().copied().collect();
        named.sort_by_cached_key(|r| self.names[r].to_lowercase());
        self.lower = named.iter().map(|r| self.names[r].to_lowercase().into_boxed_str()).collect();
        self.named = named;
        self.fidx_sorted = self.fidx.clone();
        self.fidx_sorted.sort_unstable();
        for row in 0..self.n {
            let t = self.arch_totals.entry(self.arch[row]).or_insert((0, 0));
            t.0 += 1;
            t.1 += self.size[row] as u64;
        }
        self.compute_stats(root);
    }

    fn compute_stats(&mut self, root: usize) {
        let mut order = Vec::with_capacity(self.folders.len());
        let mut stack = vec![root];
        while let Some(f) = stack.pop() {
            order.push(f);
            stack.extend(self.folders[f].subs.iter().copied());
        }
        for &f in order.iter().rev() {
            let mut files = self.folders[f].files.len() as u64;
            let mut folders = 0u64;
            let mut size = 0u64;
            let mut zsize = 0u64;
            for &row in &self.folders[f].files {
                size += self.size[row as usize] as u64;
                zsize += self.zsize[row as usize] as u64;
            }
            for &sub in &self.folders[f].subs {
                let s = self.folders[sub].stats;
                files += s.0;
                folders += s.1 + 1;
                size += s.2;
                zsize += s.3;
            }
            self.folders[f].stats = (files, folders, size, zsize);
        }
    }

    pub fn root(&self) -> usize {
        0
    }

    pub fn name(&self, row: usize) -> Option<&str> {
        self.names.get(&(row as u32)).map(|s| &**s)
    }

    pub fn dat_name(&self, a: u16) -> String {
        format!("{}{a:04}.dat", self.info.dat_prefix)
    }

    pub fn path(&self, row: usize) -> String {
        match self.name(row) {
            Some(name) => name.to_string(),
            None => format!("/unmapped/{}/{row:06}", self.dat_name(self.arch[row])),
        }
    }

    pub fn base_name(&self, row: usize) -> String {
        match self.name(row) {
            Some(name) => name.rsplit('/').next().unwrap_or(name).to_string(),
            None => format!("{row:06}  (file index {})", self.fidx[row]),
        }
    }

    pub fn ext(&self, row: usize) -> String {
        let Some(name) = self.name(row) else { return String::new() };
        let base = name.rsplit('/').next().unwrap_or(name);
        base.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
    }

    pub fn native_name(&self, row: usize) -> Option<String> {
        self.name(row).map(|n| n.replace('/', "\\"))
    }

    pub fn twin_stem(&self, row: usize) -> PathBuf {
        PathBuf::from(format!("{:03}", self.arch[row])).join(format!("{row:06}"))
    }

    pub fn folder_of(&self, row: usize) -> usize {
        self.folder_of[row] as usize
    }

    pub fn fidx_count(&self, value: u32) -> usize {
        let lo = self.fidx_sorted.partition_point(|&x| x < value);
        let hi = self.fidx_sorted.partition_point(|&x| x <= value);
        hi - lo
    }

    pub fn arch_total(&self, a: u16) -> (u64, u64) {
        self.arch_totals.get(&a).copied().unwrap_or((0, 0))
    }

    pub fn stats(&self, folder: usize) -> (u64, u64, u64, u64) {
        self.folders[folder].stats
    }

    pub fn folder_path(&self, folder: usize) -> String {
        let f = &self.folders[folder];
        match f.kind {
            Kind::Root => "/".into(),
            Kind::Unmapped | Kind::Dat => String::new(),
            Kind::Dir => {
                let mut parts = Vec::new();
                let mut cur = Some(folder);
                while let Some(c) = cur {
                    if self.folders[c].kind != Kind::Dir {
                        break;
                    }
                    parts.push(self.folders[c].name.as_str());
                    cur = self.folders[c].parent;
                }
                parts.reverse();
                format!("/{}/", parts.join("/"))
            }
        }
    }

    pub fn label_path(&self, folder: usize) -> String {
        let f = &self.folders[folder];
        match f.kind {
            Kind::Unmapped => "/unmapped/".into(),
            Kind::Dat => format!("/unmapped/{}/", f.name),
            _ => self.folder_path(folder),
        }
    }

    pub fn rows_below(&self, folder: usize) -> Vec<u32> {
        let mut out = Vec::new();
        let mut stack = vec![folder];
        while let Some(f) = stack.pop() {
            out.extend_from_slice(&self.folders[f].files);
            stack.extend(self.folders[f].subs.iter().rev().copied());
        }
        out
    }

    pub fn find_folder(&self, path: &str) -> Option<usize> {
        let parts: Vec<&str> = path.trim_matches('/').split('/').filter(|p| !p.is_empty()).collect();
        let root = self.root();
        if !parts.is_empty() && parts[0].eq_ignore_ascii_case("unmapped") {
            if let Some(&um) = self.folders[root].subs.iter().find(|&&s| self.folders[s].kind == Kind::Unmapped) {
                return match parts.len() {
                    1 => Some(um),
                    2 => self.folders[um].subs.iter().copied().find(|&s| self.folders[s].name == parts[1]),
                    _ => None,
                };
            }
        }
        let mut f = root;
        for part in parts {
            let subs = &self.folders[f].subs;
            f = subs
                .iter()
                .copied()
                .find(|&s| self.folders[s].kind == Kind::Dir && self.folders[s].name == part)
                .or_else(|| subs.iter().copied().find(|&s| self.folders[s].kind == Kind::Dir && self.folders[s].name.eq_ignore_ascii_case(part)))?;
        }
        Some(f)
    }

    pub fn search(&self, query: &str, regex: bool, limit: Option<usize>) -> Result<Vec<u32>, String> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(digits) = q.strip_prefix('#') {
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                let num: u64 = digits.parse().unwrap_or(u64::MAX);
                let mut hits = std::collections::BTreeSet::new();
                if (num as usize) < self.n {
                    hits.insert(num as u32);
                }
                for row in 0..self.n {
                    if self.fidx[row] as u64 == num {
                        hits.insert(row as u32);
                    }
                }
                return Ok(hits.into_iter().collect());
            }
        }
        let mut out = Vec::new();
        if regex {
            let pattern = regex::RegexBuilder::new(&q.replace("\\\\", "/"))
                .case_insensitive(true)
                .build()
                .map_err(|e| e.to_string())?;
            for (row, low) in self.named.iter().zip(self.lower.iter()) {
                if pattern.is_match(low) {
                    out.push(*row);
                    if limit.map(|l| out.len() >= l).unwrap_or(false) {
                        break;
                    }
                }
            }
        } else {
            let mut needle = q.replace('\\', "/").to_lowercase();
            while needle.contains("//") {
                needle = needle.replace("//", "/");
            }
            for (row, low) in self.named.iter().zip(self.lower.iter()) {
                if low.contains(&needle) {
                    out.push(*row);
                    if limit.map(|l| out.len() >= l).unwrap_or(false) {
                        break;
                    }
                }
            }
        }
        Ok(out)
    }
}

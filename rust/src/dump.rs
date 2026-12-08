use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::engine::{self, kind_by_ext, kind_by_top, WineBuild};
use crate::images;
use crate::tool::{Arg, Tool};

pub fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<u64> {
    let mut count = 0;
    let mut stack = vec![(src.to_path_buf(), dst.to_path_buf())];
    while let Some((from, to)) = stack.pop() {
        fs::create_dir_all(&to)?;
        for e in fs::read_dir(&from)?.flatten() {
            let target = to.join(e.file_name());
            if e.file_type()?.is_dir() {
                stack.push((e.path(), target));
            } else {
                fs::copy(e.path(), &target)?;
                count += 1;
            }
        }
    }
    Ok(count)
}

pub fn extract_maps(tool: &Tool, install: &Path, root: &Path, log: &mut dyn FnMut(&str)) -> Result<String, String> {
    let tiles = root.join("MAPS").join("tiles");
    fs::create_dir_all(&tiles).map_err(|e| e.to_string())?;
    let out = root.join("MAPS").join("_extract");
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mnf = install.join("depot").join("eso.mnf");
    let code = tool.run(
        vec![
            Arg::Path(mnf),
            Arg::Path(out.clone()),
            "--matchfilename".into(),
            "\\art\\maps\\".into(),
            "--noparsegr2".into(),
            "--noriffconvert".into(),
        ],
        log,
        None,
    );
    if code != 0 {
        return Err(format!("EsoExtractData stopped with exit code {code}."));
    }
    let maps = out.join("art").join("maps");
    log("Converting the tiles to PNG");
    let (converted, skipped, failed) = images::convert_tree(&maps, false);
    for f in &failed {
        log(&format!("failed: {f}"));
    }
    log(&format!("converted {converted}, already done {skipped}, failed {}", failed.len()));
    let copied = copy_tree(&maps, &tiles).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(&out);
    Ok(format!("Done. {copied} files in {}.", tiles.display()))
}

fn read_table(path: &Path, cols: usize) -> Vec<Vec<String>> {
    let Ok(file) = fs::File::open(path) else { return Vec::new() };
    let mut rows = Vec::new();
    let mut reader = BufReader::new(file);
    let mut raw = Vec::new();
    let mut first = true;
    loop {
        raw.clear();
        match reader.read_until(b'\n', &mut raw) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if first {
            first = false;
            continue;
        }
        let line = String::from_utf8_lossy(&raw);
        let parts: Vec<String> = line.trim_end_matches(['\r', '\n']).split(',').map(|p| p.trim().to_string()).collect();
        if parts.len() >= cols {
            rows.push(parts);
        }
    }
    rows
}

fn kind_for(rel: &str) -> &'static str {
    let top = rel.split('/').next().unwrap_or("").to_lowercase();
    if let Some(k) = kind_by_top(&top) {
        return k;
    }
    if rel.to_lowercase().starts_with("art/maps/") {
        return "MAPS";
    }
    let ext = rel.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    kind_by_ext(&ext)
}

fn size_of(p: &Path) -> Option<u64> {
    fs::metadata(p).ok().map(|m| m.len())
}

pub fn organize(root: &Path, name: &str, dry: bool, log: &mut dyn FnMut(&str)) {
    let raw = root.join("_raw").join(name);
    let mnf = read_table(&root.join("_raw").join(format!("{name}_mnf.txt")), 12);
    let zos = read_table(&root.join("_raw").join(format!("{name}_zosft.txt")), 9);
    let mut zos_name: HashMap<u32, String> = HashMap::new();
    for r in &zos {
        let fname = r[8..].join(",").trim().trim_matches('\'').replace('\\', "/").trim_start_matches('/').to_string();
        if let Ok(idx) = crate::tables::hex32(&r[4]) {
            if !fname.is_empty() {
                zos_name.insert(idx, fname);
            }
        }
    }
    let mut by_index: HashMap<(u32, u64), String> = HashMap::new();
    for r in &mnf {
        let fname = r[11..].join(",").trim().replace('\\', "/").trim_start_matches('/').to_string();
        let (Ok(fidx), Ok(arch), Ok(row)) = (crate::tables::hex32(&r[2]), crate::tables::hex32(&r[9]), r[0].parse::<u64>()) else {
            continue;
        };
        let named = if fname.is_empty() { zos_name.get(&fidx).cloned().unwrap_or_default() } else { fname };
        by_index.insert((arch, row), named);
    }
    let mut stats: BTreeMap<String, u64> = BTreeMap::new();
    let mut moves: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let mut stack = vec![raw.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        let rel_dir = dir.strip_prefix(&raw).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let top = rel_dir.split('/').next().unwrap_or("").to_string();
        let numbered = top.len() == 3 && top.bytes().all(|b| b.is_ascii_digit());
        for e in entries.flatten() {
            let path = e.path();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                stack.push(path);
                continue;
            }
            let fname = e.file_name().to_string_lossy().to_string();
            let rel = if rel_dir.is_empty() { fname.clone() } else { format!("{rel_dir}/{fname}") };
            if numbered {
                let stem = fname.split('.').next().unwrap_or("");
                let ext = fname.rsplit('.').next().unwrap_or("").to_lowercase();
                let key = match (top.parse::<u32>(), stem.parse::<u64>()) {
                    (Ok(a), Ok(r)) => Some((a, r)),
                    _ => None,
                };
                let named = key.and_then(|k| by_index.get(&k).cloned()).unwrap_or_default();
                if !named.is_empty() {
                    let twin = raw.join(&named);
                    if twin.exists() && size_of(&twin) == size_of(&path) {
                        *stats.entry("numbered duplicate removed".into()).or_default() += 1;
                        moves.push((path, None));
                        continue;
                    }
                }
                let kind = if fname.contains('.') { kind_by_ext(&ext) } else { "OTHER" };
                *stats.entry(format!("unnamed {kind}")).or_default() += 1;
                moves.push((path, Some(root.join("UNNAMED").join(kind).join(&top).join(&fname))));
                continue;
            }
            let kind = kind_for(&rel);
            if kind == "MAPS" {
                let sorted_copy = root.join("MAPS").join("tiles").join(&rel["art/maps/".len()..]);
                if sorted_copy.exists() && size_of(&sorted_copy) == size_of(&path) {
                    *stats.entry("map texture already in MAPS".into()).or_default() += 1;
                    moves.push((path, None));
                    continue;
                }
                moves.push((path, Some(sorted_copy)));
            } else {
                moves.push((path, Some(root.join(kind).join(&rel))));
            }
            *stats.entry(format!("named {kind}")).or_default() += 1;
        }
    }
    for (key, n) in &stats {
        log(&format!("{key:<34} {n}"));
    }
    if dry {
        return;
    }
    for (src, dst) in moves {
        let Some(mut dst) = dst else {
            let _ = fs::remove_file(&src);
            continue;
        };
        if let Some(dir) = dst.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if dst.exists() {
            if size_of(&dst) == size_of(&src) {
                let _ = fs::remove_file(&src);
                continue;
            }
            let text = dst.to_string_lossy().to_string();
            dst = match text.rsplit_once('.') {
                Some((base, ext)) => PathBuf::from(format!("{base}.{name}.{ext}")),
                None => PathBuf::from(format!("{text}.{name}")),
            };
        }
        let _ = crate::plan::move_file(&src, &dst);
    }
    remove_empty_dirs(&raw);
    log("done");
}

fn remove_empty_dirs(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else { return false };
    let mut empty = true;
    for e in entries.flatten() {
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            if !remove_empty_dirs(&e.path()) {
                empty = false;
            }
        } else {
            empty = false;
        }
    }
    empty && fs::remove_dir(dir).is_ok()
}

fn stamp(text: &str) {
    let out = Command::new("date").arg("+%F %T").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    println!("[{out}] {text}");
}

fn log_to(path: &Path) -> impl FnMut(&str) {
    let file = fs::OpenOptions::new().create(true).append(true).open(path).ok();
    let file = std::sync::Mutex::new(file);
    move |line: &str| {
        if let Ok(mut f) = file.lock() {
            if let Some(f) = f.as_mut() {
                let _ = writeln!(f, "{line}");
            }
        }
    }
}

fn find_langs(root: &Path) -> Vec<PathBuf> {
    let raw = root.join("_raw");
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if dir == raw {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                stack.push(p);
            } else if p.to_string_lossy().to_lowercase().ends_with(".lang") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

pub fn run_full_dump(tool: &Tool, install: &Path, root: &Path, start: u64) -> i32 {
    let raw = root.join("_raw");
    let _ = fs::create_dir_all(raw.join("game"));
    let _ = fs::create_dir_all(raw.join("depot"));
    if !root.join("UI").is_dir() {
        stamp("game archive");
        let mut log = log_to(&raw.join("game.log"));
        tool.run(
            vec![
                Arg::Path(install.join("game").join("client").join("game.mnf")),
                Arg::Path(raw.join("game")),
                "-z".into(),
                Arg::Path(raw.join("game_zosft.txt")),
                "-m".into(),
                Arg::Path(raw.join("game_mnf.txt")),
            ],
            &mut log,
            None,
        );
        organize(root, "game", false, &mut |l| println!("{l}"));
    }
    stamp(&format!("depot archive from index {start}"));
    let mut args = vec![
        Arg::Path(install.join("depot").join("eso.mnf")),
        Arg::Path(raw.join("depot")),
        "-z".into(),
        Arg::Path(raw.join("depot_zosft.txt")),
        "-m".into(),
        Arg::Path(raw.join("depot_mnf.txt")),
    ];
    if start != 0 {
        args.push("-s".into());
        args.push(Arg::Text(start.to_string()));
    }
    let mut log = log_to(&raw.join("depot.log"));
    let code = tool.run(args, &mut log, None);
    stamp(&format!("depot exit {code}"));
    stamp("sorting");
    organize(root, "depot", false, &mut |l| println!("{l}"));
    stamp("textures to PNG");
    for kind in ["TEXTURES", "UI", "MAPS"] {
        let dir = root.join(kind);
        if dir.is_dir() {
            let (converted, skipped, failed) = images::convert_tree(&dir, false);
            for f in &failed {
                eprintln!("failed: {f}");
            }
            println!("converted {converted}, already done {skipped}, failed {}", failed.len());
        }
    }
    stamp("LANG to CSV");
    for lang in find_langs(root) {
        let csv = PathBuf::from(format!("{}.csv", lang.display()));
        if csv.exists() {
            continue;
        }
        if tool.run(vec!["-l".into(), Arg::Path(lang.clone()), "-o".into(), Arg::Path(csv.clone())], &mut |_| {}, None) == 0 {
            println!("  {}", csv.display());
        }
    }
    stamp("done");
    let _ = std::io::stdout().flush();
    0
}

pub fn launch_full_dump(build: &WineBuild, tool_dir: &Path, install: &Path, root: &Path, start: u64) -> Result<PathBuf, String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let log_path = root.join("extract_all.log");
    let log = fs::OpenOptions::new().create(true).append(true).open(&log_path).map_err(|e| e.to_string())?;
    let err = log.try_clone().map_err(|e| e.to_string())?;
    let exe = std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok()).ok_or("cannot find this program")?;
    let mut cmd = Command::new(exe);
    cmd.arg("--full-dump")
        .arg(install)
        .arg(root)
        .arg(start.to_string())
        .arg(tool_dir)
        .arg(&build.wine)
        .arg(if build.system { "system" } else { "proton" })
        .arg(&build.label)
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(err);
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    crate::engine::spawn_reaped(&mut cmd).map_err(|e| e.to_string())?;
    Ok(log_path)
}

pub fn full_dump_main(args: &[String]) -> i32 {
    if args.len() < 7 {
        eprintln!("--full-dump needs: install root start tool_dir wine system|proton label");
        return 2;
    }
    let install = PathBuf::from(&args[0]);
    let root = PathBuf::from(&args[1]);
    let start: u64 = args[2].parse().unwrap_or(0);
    let build = WineBuild { label: args[6].clone(), wine: PathBuf::from(&args[4]), system: args[5] == "system" };
    let tool = Tool::new(PathBuf::from(&args[3]), Some(build));
    if let Some(problem) = tool.problem() {
        eprintln!("{problem}");
        return 3;
    }
    if !engine::is_executable(&tool.build.as_ref().map(|b| b.wine.clone()).unwrap_or_default()) {
        eprintln!("Wine was not found");
        return 4;
    }
    run_full_dump(&tool, &install, &root, start)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LangMode {
    Lang,
    LangPo,
    LangTxt,
    Csv,
    CsvPo,
    Txt,
    Diff,
}

pub const LANG_MODES: [(LangMode, &str); 7] = [
    (LangMode::Lang, "LANG to CSV"),
    (LangMode::LangPo, "LANG to CSV, PO (Pootle) layout"),
    (LangMode::LangTxt, "LANG to plain text"),
    (LangMode::Csv, "CSV back to LANG"),
    (LangMode::CsvPo, "PO-layout CSV back to LANG"),
    (LangMode::Txt, "Text + ID file back to LANG"),
    (LangMode::Diff, "Compare two LANG/CSV/TXT files"),
];

pub fn lang_args(mode: LangMode, a: &Path, b: &Path, out: &str) -> Vec<Arg> {
    let mut args: Vec<Arg> = match mode {
        LangMode::Lang => vec!["-l".into(), Arg::Path(a.to_path_buf())],
        LangMode::LangPo => vec!["-l".into(), Arg::Path(a.to_path_buf()), "-p".into()],
        LangMode::LangTxt => vec!["-l".into(), Arg::Path(a.to_path_buf()), "-t".into()],
        LangMode::Csv => vec!["-x".into(), Arg::Path(a.to_path_buf())],
        LangMode::CsvPo => vec!["-x".into(), Arg::Path(a.to_path_buf()), "-p".into()],
        LangMode::Txt => vec!["-x".into(), Arg::Path(a.to_path_buf()), "-i".into(), Arg::Path(b.to_path_buf()), "-t".into()],
        LangMode::Diff => return vec!["-d".into(), Arg::Path(a.to_path_buf()), Arg::Path(b.to_path_buf())],
    };
    let out = out.trim();
    if !out.is_empty() {
        args.push("-o".into());
        args.push(Arg::Path(crate::config::expand_user(out)));
    }
    args
}

use std::fs;
use std::path::{Path, PathBuf};

use crate::images;
use crate::plan::{self, Run, RunKind};
use crate::tables::{self, Archive, ArchiveInfo};
use crate::ui::inspector_hexdump;

const HEADER: &str = " Index ,    ID1    , FileIndex ,   Unk1    ,    Size   ,   ZSize   ,    Hash   ,   Offset  , ZTyp, Arch,  Unk2 , Filename\n";
const ROWS: [(usize, u32, u32, u32, u32, &str); 8] = [
    (0, 0x01, 0x400, 0x200, 0, r"\esoui\app\app.txt"),
    (1, 0x02, 0x300, 0x100, 0, r"\esoui\app\globals\globals.lua"),
    (2, 0x03, 0x300, 0x100, 0, r"\esoui\art\auras\aura_mage01.dds"),
    (3, 0x04, 0x300, 0x100, 0, r"\esoui\art\auras\aura_warrior_01.dds"),
    (4, 0x05, 0x10000, 0x8000, 1, r"\art\maps\craglorn\rkundzelft_base_5.dds"),
    (5, 0x06, 0x10, 0x10, 1, ""),
    (6, 0x06, 0x10, 0x10, 1, ""),
    (7, 0x07, 0x20, 0x20, 2, ""),
];

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aph-de-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn make_archive(name: &str) -> Archive {
    let dir = scratch(name);
    let dump = dir.join("mnf.txt");
    let mut text = HEADER.to_string();
    for (row, fidx, size, zsize, arch, file) in ROWS {
        text.push_str(&format!(
            "{row:7}, 0x00000000, 0x{fidx:08X}, 0x00000000, 0x{size:08X}, 0x{zsize:08X}, 0x00000000, 0x00000000, 0x00, 0x{arch:02X}, 0x0004, {file}\n"
        ));
    }
    fs::write(&dump, text).unwrap();
    tables::load_dump(ArchiveInfo::new(&dir, "game/client/game.mnf"), &dump).unwrap()
}

fn covered(runs: &[Run]) -> Vec<u32> {
    let mut out: Vec<u32> = runs.iter().flat_map(|r| r.rows.iter().copied()).collect();
    out.sort_unstable();
    out
}

#[test]
fn parse() {
    let a = make_archive("parse");
    assert_eq!(a.n, 8);
    assert_eq!(a.name(2), Some("/esoui/art/auras/aura_mage01.dds"));
    assert_eq!(a.fidx[4], 5);
    assert_eq!(a.size[4], 0x10000);
    assert_eq!(a.arch[7], 2);
    assert_eq!(a.name(5), None);
}

#[test]
fn tree() {
    let a = make_archive("tree");
    let top: Vec<&str> = a.folders[a.root()].subs.iter().map(|&s| a.folders[s].name.as_str()).collect();
    assert_eq!(top, ["art", "esoui", "unmapped"]);
    let auras = a.find_folder("/esoui/art/auras/").unwrap();
    assert_eq!(a.folders[auras].files, vec![2, 3]);
    assert_eq!(a.folder_path(auras), "/esoui/art/auras/");
    let esoui = a.find_folder("/esoui/").unwrap();
    let (files, folders, size, _) = a.stats(esoui);
    assert_eq!((files, folders), (4, 4));
    assert_eq!(size, 0x400 + 3 * 0x300);
    let um = a.find_folder("/unmapped/").unwrap();
    let dats: Vec<&str> = a.folders[um].subs.iter().map(|&s| a.folders[s].name.as_str()).collect();
    assert_eq!(dats, ["game0001.dat", "game0002.dat"]);
    let mut all = a.rows_below(a.root());
    all.sort_unstable();
    assert_eq!(all, (0..8).collect::<Vec<u32>>());
}

#[test]
fn search() {
    let a = make_archive("search");
    assert_eq!(a.search(".dds", false, None).unwrap(), vec![4, 2, 3]);
    assert_eq!(a.search(r"\ESOUI\ART\\", false, None).unwrap(), vec![2, 3]);
    assert_eq!(a.search("art/auras/", false, None).unwrap(), vec![2, 3]);
    assert_eq!(a.search(r"aura_\w+_01", true, None).unwrap(), vec![3]);
    assert_eq!(a.search("#6", false, None).unwrap(), vec![5, 6]);
    assert!(a.search("", false, None).unwrap().is_empty());
    assert!(a.search("(", true, None).is_err());
}

#[test]
fn names() {
    let a = make_archive("names");
    assert_eq!(a.native_name(2).unwrap(), r"\esoui\art\auras\aura_mage01.dds");
    assert_eq!(a.twin_stem(4), Path::new("001").join("000004"));
    assert_eq!(a.path(7), "/unmapped/game0002.dat/000007");
    assert_eq!(a.fidx_count(6), 2);
}

#[test]
fn single_file_is_one_file_run() {
    let a = make_archive("plan1");
    let runs = plan::plan(&a, &[2]);
    assert_eq!(runs.iter().map(|r| r.kind.clone()).collect::<Vec<_>>(), vec![RunKind::File(3)]);
}

#[test]
fn whole_folder_is_one_match_run() {
    let a = make_archive("plan2");
    let rows = a.rows_below(a.find_folder("/esoui/art/auras/").unwrap());
    let runs = plan::plan(&a, &rows);
    assert_eq!(runs.len(), 1);
    match &runs[0].kind {
        RunKind::Match(v) => assert!(v.starts_with("\\esoui\\")),
        other => panic!("{other:?}"),
    }
    assert_eq!(covered(&runs), vec![2, 3]);
}

#[test]
fn everything_is_one_all_run() {
    let a = make_archive("plan3");
    let all: Vec<u32> = (0..8).collect();
    let runs = plan::plan(&a, &all);
    assert_eq!(runs.iter().map(|r| r.kind.clone()).collect::<Vec<_>>(), vec![RunKind::All]);
    assert_eq!(covered(&runs), all);
}

#[test]
fn shared_file_index_runs_once() {
    let a = make_archive("plan4");
    let runs = plan::plan(&a, &[5, 6]);
    assert_eq!(covered(&runs), vec![5, 6]);
    assert!(runs.iter().all(|r| matches!(r.kind, RunKind::File(_))));
}

#[test]
fn every_row_lands_in_exactly_one_run() {
    let a = make_archive("plan5");
    for sel in [vec![0, 2, 4, 7], vec![1, 3], (0..8).collect(), vec![4, 5]] {
        let runs = plan::plan(&a, &sel);
        let mut want = sel.clone();
        want.sort_unstable();
        assert_eq!(covered(&runs), want, "{sel:?}");
    }
}

#[test]
fn covers() {
    let a = make_archive("plan6");
    let run = Run { kind: RunKind::Match("\\esoui\\art\\".into()), rows: Vec::new(), seconds: 0.0, size: 0 };
    assert!(plan::covers(&a, &run, 2));
    assert!(!plan::covers(&a, &run, 0));
    assert!(!plan::covers(&a, &run, 5));
}

#[test]
fn find_output_named_and_twins() {
    let a = make_archive("output");
    let tmp = scratch("output-tmp");
    let named = tmp.join("esoui/art/auras/aura_mage01.dds");
    fs::create_dir_all(named.parent().unwrap()).unwrap();
    fs::create_dir_all(tmp.join("001")).unwrap();
    fs::write(&named, b"x").unwrap();
    fs::write(tmp.join("001/000005.riff"), b"r").unwrap();
    fs::write(tmp.join("001/000005.wav"), b"w").unwrap();
    let (found, _) = plan::find_output(&tmp, &a, 2);
    assert_eq!(found, vec![named]);
    let (_, twins) = plan::find_output(&tmp, &a, 5);
    let names: Vec<String> = twins.iter().map(|t| t.file_name().unwrap().to_string_lossy().to_string()).collect();
    assert_eq!(names, ["000005.riff", "000005.wav"]);
    assert_eq!(plan::find_other_rows(&tmp, &a), vec![5]);
}

fn dds_header(w: u32, h: u32, flags: u32, fourcc: &[u8; 4], bits: u32, masks: [u32; 4]) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[..4].copy_from_slice(b"DDS ");
    b[4..8].copy_from_slice(&124u32.to_le_bytes());
    b[12..16].copy_from_slice(&h.to_le_bytes());
    b[16..20].copy_from_slice(&w.to_le_bytes());
    b[76..80].copy_from_slice(&32u32.to_le_bytes());
    b[80..84].copy_from_slice(&flags.to_le_bytes());
    b[84..88].copy_from_slice(fourcc);
    b[88..92].copy_from_slice(&bits.to_le_bytes());
    for (i, m) in masks.iter().enumerate() {
        b[92 + i * 4..96 + i * 4].copy_from_slice(&m.to_le_bytes());
    }
    b
}

#[test]
fn dds_uncompressed_bgra() {
    let mut b = dds_header(2, 1, 0x41, b"\0\0\0\0", 32, [0xff_0000, 0xff00, 0xff, 0xff00_0000]);
    b.extend_from_slice(&[0x10, 0x20, 0x30, 0x40, 0xff, 0x00, 0x00, 0x80]);
    let d = images::decode_dds(&b).unwrap();
    assert_eq!((d.width, d.height), (2, 1));
    assert_eq!(d.rgba, vec![0x30, 0x20, 0x10, 0x40, 0x00, 0x00, 0xff, 0x80]);
}

#[test]
fn dds_dxt1_solid_red() {
    let mut b = dds_header(4, 4, 0x4, b"DXT1", 0, [0; 4]);
    b.extend_from_slice(&[0x00, 0xf8, 0x00, 0xf8, 0, 0, 0, 0]);
    let d = images::decode_dds(&b).unwrap();
    assert_eq!(d.rgba.len(), 4 * 4 * 4);
    assert_eq!(&d.rgba[..4], &[255, 0, 0, 255]);
    assert_eq!(d.format, "DDS DXT1");
}

#[test]
fn dds_too_short_is_an_error() {
    let mut b = dds_header(8, 8, 0x4, b"DXT5", 0, [0; 4]);
    b.extend_from_slice(&[0; 16]);
    assert!(images::decode_dds(&b).is_err());
    assert!(images::decode_dds(b"DDS short").is_err());
}

#[test]
fn xv4_wraps_a_dds() {
    let mut b = b"xV4\0header".to_vec();
    b.extend(dds_header(4, 4, 0x4, b"DXT1", 0, [0; 4]));
    b.extend_from_slice(&[0x00, 0xf8, 0x00, 0xf8, 0, 0, 0, 0]);
    let d = images::decode_xv4(&b).unwrap().unwrap();
    assert!(d.format.starts_with("XV4 texture"));
    assert!(images::decode_xv4(b"not xv4").is_none());
}

#[test]
fn png_round_trip() {
    let dir = scratch("png");
    let mut b = dds_header(4, 4, 0x4, b"DXT1", 0, [0; 4]);
    b.extend_from_slice(&[0x00, 0xf8, 0x00, 0xf8, 0, 0, 0, 0]);
    let dds = dir.join("red.dds");
    fs::write(&dds, &b).unwrap();
    let errors = images::convert_many(&[dds.clone()], &mut |_, _| {});
    assert!(errors.is_empty(), "{errors:?}");
    let back = images::decode_path(&dir.join("red.png")).unwrap();
    assert_eq!((back.width, back.height), (4, 4));
    assert_eq!(&back.rgba[..4], &[255, 0, 0, 255]);
    let (done, skipped, failed) = images::convert_tree(&dir, false);
    assert_eq!((done, skipped, failed.len()), (0, 1, 0));
}

#[test]
fn hexdump_layout() {
    let text = inspector_hexdump(b"ABC\x00\x01");
    assert_eq!(text, format!("00000000  {:<47}  ABC..", "41 42 43 00 01"));
}

#[test]
fn icon_has_every_pixel() {
    let px = crate::icon::draw(32, [0x34, 0xd2, 0x7b]);
    assert_eq!(px.len(), 32 * 32 * 4);
    assert_eq!(&px[..4], &[0, 0, 0, 0]);
    let centre = (16 * 32 + 16) * 4;
    assert_eq!(px[centre + 3], 255);
}

#[test]
fn win_paths() {
    assert_eq!(crate::tool::win_path(Path::new("/no/such/file.mnf")), "Z:\\no\\such\\file.mnf");
}

#[test]
fn lang_args_shapes() {
    use crate::dump::{lang_args, LangMode};
    use crate::tool::Arg;
    let words = |args: Vec<Arg>| -> Vec<String> {
        args.into_iter()
            .map(|a| match a {
                Arg::Path(p) => p.display().to_string(),
                Arg::Text(t) => t,
            })
            .collect()
    };
    let a = Path::new("/x/en.lang");
    let b = Path::new("/x/en.csv");
    assert_eq!(words(lang_args(LangMode::LangPo, a, b, "")), ["-l", "/x/en.lang", "-p"]);
    assert_eq!(words(lang_args(LangMode::Txt, a, b, "/x/out.lang")), ["-x", "/x/en.lang", "-i", "/x/en.csv", "-t", "-o", "/x/out.lang"]);
    assert_eq!(words(lang_args(LangMode::Diff, a, b, "/x/ignored")), ["-d", "/x/en.lang", "/x/en.csv"]);
}

#[test]
fn organize_sorts_named_and_numbered() {
    let root = scratch("organize");
    let raw = root.join("_raw");
    fs::create_dir_all(raw.join("game/esoui/app")).unwrap();
    fs::create_dir_all(raw.join("game/art/maps/craglorn")).unwrap();
    fs::create_dir_all(raw.join("game/000")).unwrap();
    fs::write(raw.join("game/esoui/app/app.txt"), b"1234").unwrap();
    fs::write(raw.join("game/art/maps/craglorn/tile.dds"), b"dds").unwrap();
    fs::write(raw.join("game/000/000000.txt"), b"1234").unwrap();
    fs::write(raw.join("game/000/000007.ogg"), b"ogg").unwrap();
    let mut mnf = HEADER.to_string();
    mnf.push_str("      0, 0x00000000, 0x00000001, 0x00000000, 0x00000004, 0x00000004, 0x00000000, 0x00000000, 0x00, 0x00, 0x0004, \\esoui\\app\\app.txt\n");
    fs::write(raw.join("game_mnf.txt"), mnf).unwrap();
    fs::write(raw.join("game_zosft.txt"), "header\n").unwrap();
    crate::dump::organize(&root, "game", false, &mut |_| {});
    assert!(root.join("UI/esoui/app/app.txt").exists());
    assert!(root.join("MAPS/tiles/craglorn/tile.dds").exists());
    assert!(root.join("UNNAMED/SOUNDS/000/000007.ogg").exists());
    assert!(!root.join("UNNAMED/DATA/000/000000.txt").exists());
    assert!(!raw.join("game").exists());
}

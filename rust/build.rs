use std::path::Path;

const ROOT: &str = "aph-data-explorer";

fn locked(lock: &str) -> Vec<String> {
    let mut out = Vec::new();
    for block in lock.split("[[package]]").skip(1) {
        let mut name = None;
        let mut version = None;
        for line in block.lines() {
            if let Some(v) = line.strip_prefix("name = \"") {
                name.get_or_insert_with(|| v.trim_end_matches('"').to_string());
            } else if let Some(v) = line.strip_prefix("version = \"") {
                version.get_or_insert_with(|| v.trim_end_matches('"').to_string());
            }
        }
        if let (Some(n), Some(v)) = (name, version) {
            if n != ROOT {
                out.push(format!("{n} {v}"));
            }
        }
    }
    out.sort();
    out
}

fn main() {
    println!("cargo:rerun-if-changed=../dataexplorer/__init__.py");
    let version = std::fs::read_to_string("../dataexplorer/__init__.py")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|l| l.strip_prefix("__version__ = \"").map(|v| v.trim_end_matches('"').to_string()))
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap_or_default());
    println!("cargo:rustc-env=APP_VERSION={version}");

    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    println!("cargo:rerun-if-changed=../LICENSE.md");
    let license = std::fs::read_to_string("../LICENSE.md").map(|t| t.replace("\r\n", "\n")).unwrap_or_default();
    if license.is_empty() {
        println!("cargo:warning=LICENSE.md was not found next to rust/; the About window will link to it instead");
    }
    std::fs::write(Path::new(&out).join("LICENSE.md"), &license).expect("write LICENSE.md");

    println!("cargo:rerun-if-changed=../README.md");
    let mut testers = String::new();
    if let Ok(text) = std::fs::read_to_string("../README.md") {
        if let (Some(a), Some(b)) = (text.find("<!-- TESTERS:START -->"), text.find("<!-- TESTERS:END -->")) {
            if a < b {
                testers = text[a + "<!-- TESTERS:START -->".len()..b]
                    .lines()
                    .filter_map(|l| l.trim().strip_prefix("- "))
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
            }
        }
    }
    std::fs::write(Path::new(&out).join("testers.txt"), &testers).expect("write testers.txt");

    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let rustc_version = std::process::Command::new(rustc)
        .arg("-V")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    println!("cargo:rustc-env=DE_RUSTC={rustc_version}");
    println!("cargo:rustc-env=DE_TARGET={}", std::env::var("TARGET").unwrap_or_default());
    println!("cargo:rustc-env=DE_PROFILE={}", std::env::var("PROFILE").unwrap_or_default());

    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=assets/third_party.lock");
    let lock = std::fs::read_to_string("Cargo.lock").expect("Cargo.lock");
    let listed: Vec<String> = std::fs::read_to_string("assets/third_party.lock")
        .expect("assets/third_party.lock")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())
        .collect();
    if locked(&lock) != listed {
        panic!("assets/third_party.json no longer matches Cargo.lock. Run: python3 packaging/third_party.py");
    }
}

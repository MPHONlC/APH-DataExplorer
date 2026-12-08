use eframe::egui;
use serde::Deserialize;
use std::sync::OnceLock;

const DATA: &str = include_str!("../assets/third_party.json");
const LICENSE: &str = include_str!(concat!(env!("OUT_DIR"), "/LICENSE.md"));
const TESTERS: &str = include_str!(concat!(env!("OUT_DIR"), "/testers.txt"));
const RUSTC: &str = env!("DE_RUSTC");
const TARGET: &str = env!("DE_TARGET");
const PROFILE: &str = env!("DE_PROFILE");
pub const REPO_URL: &str = "https://github.com/MPHONlC/APH-DataExplorer";

#[derive(Deserialize)]
pub struct Crate {
    pub name: String,
    pub version: String,
    pub license: String,
    pub url: String,
    pub texts: Vec<usize>,
}

#[derive(Deserialize)]
pub struct Text {
    pub file: String,
    pub text: String,
}

#[derive(Deserialize)]
pub struct ThirdParty {
    pub crates: Vec<Crate>,
    pub texts: Vec<Text>,
}

pub struct Outside {
    pub name: &'static str,
    pub by: &'static str,
    pub terms: &'static str,
    pub site: Option<&'static str>,
    pub role: &'static str,
}

pub const OUTSIDE: &[Outside] = &[
    Outside {
        name: "EsoExtractData",
        by: "Dave Humphrey, UESP",
        terms: "UESP's own terms",
        site: Some(crate::engine::UESP_PAGE),
        role: "reads every archive file this app shows; you download it and link its folder in Settings",
    },
    Outside {
        name: "Oodle (oo2core_8_win64.dll)",
        by: "RAD Game Tools, now Epic Games",
        terms: "RAD's own terms",
        site: None,
        role: "the decompressor inside EsoExtractData; it comes in the EsoExtractData download",
    },
    Outside {
        name: "Wine",
        by: "The Wine project",
        terms: "LGPL 2.1 or later",
        site: Some("https://www.winehq.org/"),
        role: "runs EsoExtractData on Linux; installed from your distribution",
    },
    Outside {
        name: "Proton",
        by: "Valve",
        terms: "Proton's own licenses",
        site: Some("https://github.com/ValveSoftware/Proton"),
        role: "runs EsoExtractData on Linux in place of Wine; installed through Steam",
    },
    Outside {
        name: "The Elder Scrolls Online game files",
        by: "ZeniMax Online Studios",
        terms: "ZeniMax's terms",
        site: None,
        role: "read from your own game folder; nothing is copied anywhere unless you extract it",
    },
];

pub fn third_party() -> Result<&'static ThirdParty, &'static str> {
    static CELL: OnceLock<Result<ThirdParty, String>> = OnceLock::new();
    CELL.get_or_init(|| serde_json::from_str(DATA).map_err(|e| e.to_string())).as_ref().map_err(|e| e.as_str())
}

pub fn version_of(data: &ThirdParty, name: &str) -> Option<String> {
    data.crates.iter().find(|c| c.name == name).map(|c| c.version.clone())
}

pub fn testers() -> Vec<&'static str> {
    TESTERS.lines().map(str::trim).filter(|l| !l.is_empty()).collect()
}

pub fn matches(c: &Crate, filter: &str) -> bool {
    let f = filter.trim().to_lowercase();
    f.is_empty() || c.name.to_lowercase().contains(&f) || c.license.to_lowercase().contains(&f)
}

fn row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(egui::RichText::new(label).weak());
    ui.add(egui::Label::new(value).selectable(true).wrap());
    ui.end_row();
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    About,
    Credits,
    Licenses,
    Built,
}

pub struct AboutState {
    pub tab: Tab,
    pub filter: String,
}

impl Default for AboutState {
    fn default() -> Self {
        AboutState { tab: Tab::About, filter: String::new() }
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AboutState) {
    ui.horizontal(|ui| {
        for (tab, label) in [(Tab::About, "About"), (Tab::Credits, "Credits"), (Tab::Licenses, "Licenses"), (Tab::Built, "How it's built")] {
            ui.selectable_value(&mut state.tab, tab, label);
        }
    });
    ui.separator();
    egui::ScrollArea::vertical().id_salt("about_scroll").auto_shrink([false, false]).show(ui, |ui| match state.tab {
        Tab::About => about(ui),
        Tab::Credits => credits(ui),
        Tab::Licenses => licenses(ui, &mut state.filter),
        Tab::Built => how_built(ui),
    });
}

fn about(ui: &mut egui::Ui) {
    ui.heading(format!("{} {}", crate::config::APP_NAME, crate::APP_VERSION));
    ui.add(egui::Label::new("Browse, search, preview and extract the files in The Elder Scrolls Online's game archives on Linux.").wrap());
    ui.add_space(6.0);
    ui.add(
        egui::Label::new(
            "The archives are read by UESP's EsoExtractData, which you download separately and which runs under Wine or \
             Proton. This app does not ship EsoExtractData, its DLLs, Wine or Proton; link the EsoExtractData folder in \
             Menu > Settings.",
        )
        .wrap(),
    );
    ui.add_space(8.0);
    egui::Grid::new("about_created").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        ui.label(egui::RichText::new("Author").weak());
        ui.hyperlink_to("@APHONlC", REPO_URL);
        ui.end_row();
        let t = testers();
        if !t.is_empty() {
            row(ui, "Testers & Suggestions", &t.join(", "));
        }
        ui.label(egui::RichText::new("Source").weak());
        ui.hyperlink_to("GitHub", REPO_URL);
        ui.end_row();
    });
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(
                "This application is not created by, affiliated with, or sponsored by ZeniMax Media Inc. or its affiliates. \
                 The Elder Scrolls and related logos are registered trademarks or trademarks of ZeniMax Media Inc.",
            )
            .small()
            .weak(),
        )
        .wrap(),
    );
}

fn credits(ui: &mut egui::Ui) {
    ui.label(egui::RichText::new("These belong to their authors and keep their own terms. None of them is bundled with this app.").small().weak());
    ui.add_space(4.0);
    for (i, o) in OUTSIDE.iter().enumerate() {
        if i > 0 {
            ui.separator();
        }
        ui.horizontal_wrapped(|ui| {
            match o.site {
                Some(url) => {
                    ui.hyperlink_to(egui::RichText::new(o.name).strong(), url);
                }
                None => {
                    ui.label(egui::RichText::new(o.name).strong());
                }
            }
            ui.label(egui::RichText::new(format!("{}  ·  {}", o.by, o.terms)).weak());
        });
        ui.add(egui::Label::new(o.role).wrap());
    }
    ui.add_space(8.0);
    ui.label(egui::RichText::new("Sound plays through pw-cat (PipeWire), paplay (PulseAudio) or aplay (ALSA), and folder pickers use zenity or kdialog, all from your system when they are installed.").small().weak());
}

fn licenses(ui: &mut egui::Ui, filter: &mut String) {
    ui.label(egui::RichText::new("This app").strong());
    if LICENSE.trim().is_empty() {
        ui.label("This build was made without the license file. Read it on GitHub:");
    } else {
        egui::ScrollArea::vertical().id_salt("about_license").max_height(220.0).show(ui, |ui| {
            ui.add(egui::Label::new(egui::RichText::new(LICENSE.trim()).monospace()).selectable(true).wrap());
        });
    }
    ui.hyperlink_to("LICENSE.md on GitHub", format!("{REPO_URL}/blob/main/LICENSE.md"));
    ui.add_space(10.0);
    ui.label(egui::RichText::new("Rust crates").strong());
    let data = match third_party() {
        Ok(d) => d,
        Err(e) => {
            ui.label(format!("The license list in this build could not be read: {e}"));
            return;
        }
    };
    ui.label(
        egui::RichText::new(format!(
            "{} open-source Rust crates are built into this app. Each keeps its own license; open one to read its license files.",
            data.crates.len()
        ))
        .small()
        .weak(),
    );
    ui.horizontal(|ui| {
        ui.label("Filter:");
        ui.add(egui::TextEdit::singleline(filter).hint_text("crate or license").desired_width(220.0));
    });
    ui.add_space(4.0);
    for c in data.crates.iter().filter(|c| matches(c, filter)) {
        let license = if c.license.is_empty() { "license not stated" } else { c.license.as_str() };
        egui::CollapsingHeader::new(format!("{} {} ({license})", c.name, c.version))
            .id_salt(format!("crate_{}_{}", c.name, c.version))
            .show(ui, |ui| {
                ui.hyperlink_to(&c.url, &c.url);
                if c.texts.is_empty() {
                    ui.label(egui::RichText::new("The published crate ships no license file.").weak());
                }
                for &i in &c.texts {
                    if let Some(t) = data.texts.get(i) {
                        egui::CollapsingHeader::new(&t.file).id_salt(format!("text_{}_{}_{i}", c.name, c.version)).show(ui, |ui| {
                            egui::ScrollArea::vertical().id_salt(format!("scroll_{}_{}_{i}", c.name, c.version)).max_height(240.0).show(ui, |ui| {
                                ui.add(egui::Label::new(egui::RichText::new(&t.text).monospace()).selectable(true).wrap());
                            });
                        });
                    }
                }
            });
    }
}

fn how_built(ui: &mut egui::Ui) {
    let data = third_party().ok();
    let ver = |name: &str| data.and_then(|d| version_of(d, name));
    egui::Grid::new("about_built").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        row(ui, "Version", crate::APP_VERSION);
        if !RUSTC.is_empty() {
            row(ui, "Compiler", RUSTC);
        }
        if !TARGET.is_empty() {
            row(ui, "Target", TARGET);
        }
        if !PROFILE.is_empty() {
            row(ui, "Build", &format!("cargo build --{PROFILE}"));
        }
        if let Some(v) = ver("eframe") {
            row(ui, "Window and widgets", &format!("eframe and egui {v}"));
        }
        if let Some(v) = ver("texture2ddecoder") {
            row(ui, "DDS textures", &format!("texture2ddecoder {v}"));
        }
        if let Some(v) = ver("image") {
            row(ui, "Other images and PNG", &format!("image {v}"));
        }
        if let Some(v) = ver("symphonia") {
            row(ui, "Sound decoding", &format!("symphonia {v}"));
        }
        row(ui, "Engine", "EsoExtractData under Wine or Proton, both outside this app");
        if std::env::var_os("APPIMAGE").is_some() {
            row(ui, "Package", "AppImage, packed with appimagetool");
        }
        if let Some(d) = data {
            row(ui, "Rust crates", &d.crates.len().to_string());
        }
    });
    ui.add_space(6.0);
    ui.label(egui::RichText::new("The script version (Python, PySide6) stays in the same project for anyone who prefers it.").small().weak());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_parses() {
        let d = third_party().expect("third_party.json parses");
        assert!(!d.crates.is_empty());
    }

    #[test]
    fn text_refs_in_range() {
        let d = third_party().unwrap();
        for c in &d.crates {
            for &i in &c.texts {
                assert!(i < d.texts.len(), "{} {} points at text {i}", c.name, c.version);
            }
        }
    }

    #[test]
    fn listed_crates_match_lock() {
        let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/third_party.lock")).unwrap();
        let locked: std::collections::HashSet<&str> = lock.lines().collect();
        for c in &third_party().unwrap().crates {
            let key = format!("{} {}", c.name, c.version);
            assert!(locked.contains(key.as_str()), "{key} is not in Cargo.lock");
        }
    }

    #[test]
    fn outside_links_are_web_links() {
        for o in OUTSIDE {
            if let Some(s) = o.site {
                assert!(s.starts_with("https://"), "{}", o.name);
            }
        }
    }
}

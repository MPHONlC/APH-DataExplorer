use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::config;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub installs: Vec<PathBuf>,
    pub tool_dir: PathBuf,
    pub tool_wine: String,
    pub tool_searched: bool,
    pub extracted: Vec<PathBuf>,
    pub cache_mb: u64,
    pub theme: String,
    pub accent: String,
    pub pins: Vec<String>,
    pub extract_dest: PathBuf,
    pub extract_preserve: bool,
    pub extract_png: bool,
    pub extract_keep_dds: bool,
    pub extract_lang: bool,
    pub extract_numbered: bool,
    pub maps_root: PathBuf,
    pub full_root: PathBuf,
    pub audio_device: String,
    pub audio_volume: u32,
    pub window_size: Option<[f32; 2]>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            installs: Vec::new(),
            tool_dir: PathBuf::new(),
            tool_wine: String::new(),
            tool_searched: false,
            extracted: Vec::new(),
            cache_mb: 2000,
            theme: "dark".into(),
            accent: "green".into(),
            pins: Vec::new(),
            extract_dest: config::home().join("ESO-Extracted"),
            extract_preserve: true,
            extract_png: false,
            extract_keep_dds: true,
            extract_lang: false,
            extract_numbered: false,
            maps_root: PathBuf::new(),
            full_root: PathBuf::new(),
            audio_device: String::new(),
            audio_volume: 80,
            window_size: None,
        }
    }
}

impl Settings {
    fn path() -> PathBuf {
        config::config_dir().join("settings.json")
    }

    pub fn load() -> Settings {
        let mut s: Settings = fs::read(Self::path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        if s.theme != "dark" && s.theme != "light" {
            s.theme = "dark".into();
        }
        if s.accent != "green" && s.accent != "blue" {
            s.accent = "green".into();
        }
        s.cache_mb = s.cache_mb.clamp(100, 100_000);
        s.audio_volume = s.audio_volume.min(100);
        s
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_vec_pretty(self) {
            let tmp = path.with_extension("json.part");
            if fs::write(&tmp, text).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn extracted_roots(&self) -> Vec<PathBuf> {
        let mut roots = self.extracted.clone();
        if !self.extract_dest.as_os_str().is_empty() {
            roots.push(self.extract_dest.clone());
        }
        roots
    }
}

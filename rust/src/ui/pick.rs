use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::{App, Bus, Event};
use crate::config;
use crate::engine;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick {
    SetupTool,
    SetupGame,
    SettingsTool,
    SettingsGame,
    SettingsExtracted,
    QueueDest,
    MapsRoot,
    FullRoot,
    LangFirst,
    LangSecond,
    LangOut,
    SaveImage,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Dir,
    Open,
    Save,
}

fn mode(p: Pick) -> Mode {
    match p {
        Pick::LangFirst | Pick::LangSecond => Mode::Open,
        Pick::LangOut | Pick::SaveImage => Mode::Save,
        _ => Mode::Dir,
    }
}

pub fn available() -> bool {
    engine::which("zenity").is_some() || engine::which("kdialog").is_some()
}

fn run(mode: Mode, title: &str, start: &str) -> Option<PathBuf> {
    let start = if start.trim().is_empty() { config::home() } else { config::expand_user(start) };
    let out = if let Some(z) = engine::which("zenity") {
        let mut c = Command::new(z);
        c.arg("--file-selection").arg(format!("--title={title}"));
        match mode {
            Mode::Dir => {
                c.arg("--directory").arg(format!("--filename={}/", start.display()));
            }
            Mode::Open => {
                c.arg(format!("--filename={}", start.display()));
            }
            Mode::Save => {
                c.arg("--save").arg("--confirm-overwrite").arg(format!("--filename={}", start.display()));
            }
        }
        c.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?
    } else {
        let k = engine::which("kdialog")?;
        let mut c = Command::new(k);
        match mode {
            Mode::Dir => c.arg("--getexistingdirectory"),
            Mode::Open => c.arg("--getopenfilename"),
            Mode::Save => c.arg("--getsavefilename"),
        };
        c.arg(&start).arg("--title").arg(title);
        c.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?
    };
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim_end_matches(['\r', '\n']).to_string();
    if text.is_empty() {
        None
    } else {
        Some(PathBuf::from(text))
    }
}

pub fn spawn(bus: Bus, which: Pick, title: &str, start: &str) {
    let title = title.to_string();
    let start = start.to_string();
    std::thread::spawn(move || {
        let picked = run(mode(which), &title, &start);
        bus.send(Event::Picked(which, picked));
    });
}

pub fn apply(app: &mut App, which: Pick, path: Option<PathBuf>) {
    let Some(path) = path else { return };
    let text = path.to_string_lossy().to_string();
    match which {
        Pick::SetupTool => {
            app.settings.tool_dir = path;
            app.settings.save();
            app.recheck(true);
        }
        Pick::SetupGame => {
            let mut paths: Vec<PathBuf> = app.installs.iter().map(|i| i.path.clone()).collect();
            paths.push(path);
            app.settings.installs = paths.clone();
            app.settings.save();
            app.set_installs(paths);
            app.recheck(true);
        }
        Pick::SettingsTool => {
            if let Some(d) = app.dialogs.settings.as_mut() {
                d.tool_dir = text;
            }
        }
        Pick::SettingsGame => {
            if let Some(d) = app.dialogs.settings.as_mut() {
                d.installs.push(text);
            }
        }
        Pick::SettingsExtracted => {
            if let Some(d) = app.dialogs.settings.as_mut() {
                d.extracted.push(text);
            }
        }
        Pick::QueueDest => app.queue.dest = text,
        Pick::MapsRoot => {
            if let Some(d) = app.dialogs.maps.as_mut() {
                d.root = text;
            }
        }
        Pick::FullRoot => {
            if let Some(d) = app.dialogs.full.as_mut() {
                d.root = text;
            }
        }
        Pick::LangFirst => {
            if let Some(d) = app.dialogs.lang.as_mut() {
                d.first = text;
            }
        }
        Pick::LangSecond => {
            if let Some(d) = app.dialogs.lang.as_mut() {
                d.second = text;
            }
        }
        Pick::LangOut => {
            if let Some(d) = app.dialogs.lang.as_mut() {
                d.out = text;
            }
        }
        Pick::SaveImage => {
            let path = if path.extension().is_none() { path.with_extension("png") } else { path };
            if let Err(e) = app.inspector.save_image(&path) {
                app.dialogs.info("Save image", format!("The image could not be saved: {e}"));
            }
        }
    }
}

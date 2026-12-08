use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, RichText};

use super::{pick, queue, App, Bus, Event};
use crate::about::{self, AboutState};
use crate::config;
use crate::dump::{self, LangMode, LANG_MODES};
use crate::engine;
use crate::previews;
use crate::tables::{human_size, thousands, Archive};
use crate::tool::{Arg, Tool};

pub enum CommandEvent {
    Log(u64, String),
    Finished(u64, String),
}

pub struct SettingsDraft {
    pub installs: Vec<String>,
    sel_install: Option<usize>,
    pub tool_dir: String,
    wine: String,
    pub extracted: Vec<String>,
    sel_extracted: Option<usize>,
    cache_mb: u64,
    cache_text: String,
    searching: bool,
}

pub struct FilterState {
    archive: usize,
    text: String,
    ext: String,
    cached: Option<(usize, String, String, Vec<u32>, Option<String>, u64)>,
}

pub struct MapsState {
    install: usize,
    pub root: String,
}

pub struct FullState {
    install: usize,
    pub root: String,
    start: String,
}

pub struct LangState {
    mode: LangMode,
    pub first: String,
    pub second: String,
    pub out: String,
}

pub struct CommandState {
    id: u64,
    title: String,
    stage: String,
    log: Vec<String>,
    done: bool,
    tool: Tool,
    asking_stop: bool,
}

#[derive(Default)]
pub struct Dialogs {
    pub settings: Option<SettingsDraft>,
    pub filter: Option<FilterState>,
    pub maps: Option<MapsState>,
    pub full: Option<FullState>,
    pub lang: Option<LangState>,
    pub command: Option<CommandState>,
    pub about: Option<AboutState>,
    infos: Vec<(String, String)>,
    next_id: u64,
}

impl Dialogs {
    pub fn info(&mut self, title: &str, text: impl Into<String>) {
        self.infos.push((title.to_string(), text.into()));
    }

    pub fn any_open(&self) -> bool {
        self.settings.is_some()
            || self.filter.is_some()
            || self.maps.is_some()
            || self.full.is_some()
            || self.lang.is_some()
            || self.command.is_some()
            || !self.infos.is_empty()
    }

    pub fn open_filter(&mut self, count: usize) {
        if count > 0 {
            self.filter = Some(FilterState { archive: 0, text: String::new(), ext: String::new(), cached: None });
        }
    }

    pub fn open_lang(&mut self) {
        self.lang = Some(LangState { mode: LangMode::Lang, first: String::new(), second: String::new(), out: String::new() });
    }

    pub fn command_event(&mut self, e: CommandEvent) {
        let Some(c) = self.command.as_mut() else { return };
        match e {
            CommandEvent::Log(id, line) if id == c.id => {
                c.log.push(line);
                if c.log.len() > 5000 {
                    let cut = c.log.len() - 5000;
                    c.log.drain(..cut);
                }
            }
            CommandEvent::Finished(id, text) if id == c.id => {
                c.stage = text;
                c.done = true;
                c.asking_stop = false;
            }
            _ => {}
        }
    }

    fn start_command(&mut self, title: &str, stage: &str, tool: Tool) -> u64 {
        self.next_id += 1;
        self.command = Some(CommandState { id: self.next_id, title: title.into(), stage: stage.into(), log: Vec::new(), done: false, tool, asking_stop: false });
        self.next_id
    }
}

fn cache_text() -> String {
    format!("{}  ({})", previews::cache_root().display(), human_size(previews::cache_size()))
}

pub fn open_settings(app: &mut App) {
    let s = &app.settings;
    app.dialogs.settings = Some(SettingsDraft {
        installs: app.installs.iter().map(|i| i.path.display().to_string()).collect(),
        sel_install: None,
        tool_dir: s.tool_dir.display().to_string(),
        wine: app.build.as_ref().map(|b| b.wine.display().to_string()).unwrap_or_default(),
        extracted: s.extracted.iter().map(|p| p.display().to_string()).collect(),
        sel_extracted: None,
        cache_mb: s.cache_mb,
        cache_text: cache_text(),
        searching: false,
    });
}

pub fn settings_tools_found(app: &mut App, exe_dirs: Vec<PathBuf>, dumps: Vec<PathBuf>) {
    let Some(d) = app.dialogs.settings.as_mut() else { return };
    d.searching = false;
    if let Some(best) = engine::best_tool_folder(&exe_dirs) {
        if engine::exe_problem(&config::expand_user(&d.tool_dir)).is_some() {
            d.tool_dir = best.display().to_string();
        }
    }
    for dump in &dumps {
        let text = dump.display().to_string();
        if !d.extracted.contains(&text) {
            d.extracted.push(text);
        }
    }
    if exe_dirs.is_empty() && dumps.is_empty() {
        app.dialogs.info("Search", "Nothing found. Choose the folders by hand.");
    }
}

pub fn open_maps(app: &mut App) {
    if app.installs.is_empty() || app.engine_missing() {
        return;
    }
    let root = if app.settings.maps_root.as_os_str().is_empty() { config::default_dump_folder(&app.settings.extracted) } else { app.settings.maps_root.clone() };
    app.dialogs.maps = Some(MapsState { install: app.install_idx, root: root.display().to_string() });
}

pub fn open_full(app: &mut App) {
    if app.installs.is_empty() || app.engine_missing() {
        return;
    }
    let root = if app.settings.full_root.as_os_str().is_empty() { config::default_dump_folder(&app.settings.extracted) } else { app.settings.full_root.clone() };
    app.dialogs.full = Some(FullState { install: app.install_idx, root: root.display().to_string(), start: "0".into() });
}

fn window(title: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string()).collapsible(false).resizable(true)
}

fn place(ctx: &egui::Context, w: f32, h: f32) -> egui::Pos2 {
    let c = ctx.screen_rect().center();
    egui::pos2((c.x - w / 2.0).max(8.0), (c.y - h / 2.0).max(8.0))
}

fn path_row(ui: &mut egui::Ui, pickers: bool, bus: &Bus, value: &mut String, which: pick::Pick, title: &str) {
    ui.horizontal(|ui| {
        let w = if pickers { ui.available_width() - 90.0 } else { ui.available_width() };
        ui.add(egui::TextEdit::singleline(value).desired_width(w.max(120.0)));
        if pickers && ui.button("Choose…").clicked() {
            pick::spawn(bus.clone(), which, title, value);
        }
    });
}

fn install_combo(ui: &mut egui::Ui, id: &str, app_installs: &[(String, PathBuf)], idx: &mut usize) {
    let text = app_installs.get(*idx).map(|i| i.0.clone()).unwrap_or_default();
    egui::ComboBox::from_id_salt(id.to_string()).selected_text(text).width(ui.available_width().min(520.0)).show_ui(ui, |ui| {
        for (i, (label, _)) in app_installs.iter().enumerate() {
            ui.selectable_value(idx, i, label);
        }
    });
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let pickers = app.pickers;
    let bus = app.bus.clone();

    if !app.dialogs.infos.is_empty() {
        let (title, text) = app.dialogs.infos[0].clone();
        let mut close = false;
        window(&title).id(egui::Id::new("info")).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.add(egui::Label::new(text).selectable(true).wrap());
            ui.add_space(8.0);
            if ui.add(super::theme::accent_button(&pal, "OK")).clicked() {
                close = true;
            }
        });
        if close {
            app.dialogs.infos.remove(0);
        }
    }

    if app.queue.confirm.is_some() {
        let text = app.queue.confirm.as_ref().map(queue::confirm_text).unwrap_or_default();
        let mut answer = None;
        window("Extract").id(egui::Id::new("confirm")).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.add(egui::Label::new(text).wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(super::theme::accent_button(&pal, "Yes")).clicked() {
                    answer = Some(true);
                }
                if ui.button("No").clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                if let Some(p) = app.queue.confirm.take() {
                    queue::begin(app, p);
                }
            }
            Some(false) => app.queue.confirm = None,
            None => {}
        }
    }

    if app.dialogs.about.is_some() {
        let mut open = true;
        window(&format!("About {}", config::APP_NAME)).id(egui::Id::new("about")).default_size([660.0, 540.0]).default_pos(place(ctx, 660.0, 540.0)).open(&mut open).show(ctx, |ui| {
            if let Some(state) = app.dialogs.about.as_mut() {
                about::show(ui, state);
            }
        });
        if !open {
            app.dialogs.about = None;
        }
    }

    settings_window(app, ctx, pickers, &bus);
    filter_window(app, ctx);
    maps_window(app, ctx, pickers, &bus);
    full_window(app, ctx, pickers, &bus);
    lang_window(app, ctx, pickers, &bus);
    command_window(app, ctx);
}

fn settings_window(app: &mut App, ctx: &egui::Context, pickers: bool, bus: &Bus) {
    if app.dialogs.settings.is_none() {
        return;
    }
    let pal = app.pal;
    let builds = app.builds.clone();
    let mut open = true;
    let mut result: Option<bool> = None;
    let mut search = false;
    window("Settings").id(egui::Id::new("settings")).default_size([820.0, 700.0]).default_pos(place(ctx, 820.0, 700.0)).open(&mut open).show(ctx, |ui| {
        let Some(d) = app.dialogs.settings.as_mut() else { return };
        egui::ScrollArea::vertical().auto_shrink([false, true]).max_height(ctx.screen_rect().height() * 0.75).show(ui, |ui| {
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Game folders").strong());
                egui::ScrollArea::vertical().id_salt("set_installs").max_height(130.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (i, p) in d.installs.iter().enumerate() {
                        if ui.selectable_label(d.sel_install == Some(i), p).clicked() {
                            d.sel_install = Some(i);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if pickers && ui.button("Add…").clicked() {
                        pick::spawn(bus.clone(), pick::Pick::SettingsGame, "Game folder (the one with depot/ and game/)", "");
                    }
                    if ui.add_enabled(d.sel_install.is_some(), egui::Button::new("Remove")).clicked() {
                        if let Some(i) = d.sel_install.take() {
                            if i < d.installs.len() {
                                d.installs.remove(i);
                            }
                        }
                    }
                    if ui.button("Find installs").on_hover_text("Steam libraries on every drive, Wine/Proton prefixes, Lutris, Heroic and Bottles").clicked() {
                        for p in config::detect_installs() {
                            let t = p.display().to_string();
                            if !d.installs.contains(&t) {
                                d.installs.push(t);
                            }
                        }
                    }
                });
                if !pickers {
                    let mut add = String::new();
                    ui.horizontal(|ui| {
                        ui.label("Add by path:");
                        let r = ui.add(egui::TextEdit::singleline(&mut add).hint_text("type a folder and press Enter").desired_width(f32::INFINITY));
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !add.trim().is_empty() {
                            d.installs.push(config::expand_user(&add).display().to_string());
                        }
                    });
                }
            });
            ui.add_space(8.0);
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Engine").strong());
                egui::Grid::new("engine_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    ui.label("EsoExtractData folder");
                    ui.horizontal(|ui| {
                        let extra = if pickers { 180.0 } else { 90.0 };
                        ui.add(egui::TextEdit::singleline(&mut d.tool_dir).desired_width((ui.available_width() - extra).max(160.0)));
                        if pickers && ui.button("Choose…").clicked() {
                            pick::spawn(bus.clone(), pick::Pick::SettingsTool, "EsoExtractData folder", &d.tool_dir);
                        }
                        let label = if d.searching { "Searching…" } else { "Search" };
                        if ui
                            .add_enabled(!d.searching, egui::Button::new(label))
                            .on_hover_text("Look through your home folder and other drives for EsoExtractData and extracted files")
                            .clicked()
                        {
                            d.searching = true;
                            search = true;
                        }
                    });
                    ui.end_row();
                    ui.label("Run it with");
                    let current = builds.iter().find(|b| b.wine.display().to_string() == d.wine).map(|b| format!("{}  ({})", b.label, b.wine.display()));
                    let text = current.unwrap_or_else(|| if builds.is_empty() { "Wine or Proton was not found".into() } else { String::new() });
                    egui::ComboBox::from_id_salt("wine").selected_text(text).width(ui.available_width().min(560.0)).show_ui(ui, |ui| {
                        for b in &builds {
                            ui.selectable_value(&mut d.wine, b.wine.display().to_string(), format!("{}  ({})", b.label, b.wine.display()));
                        }
                    });
                    ui.end_row();
                });
                let problem = engine::exe_problem(&config::expand_user(&d.tool_dir));
                let state = match problem {
                    None => format!("{} EsoExtractData.exe and oo2core_8_win64.dll are in this folder.", "✔"),
                    Some(engine::ExeProblem::MissingFolder) => "Choose the folder you unpacked the EsoExtractData download into.".into(),
                    Some(engine::ExeProblem::MissingExe) => "EsoExtractData.exe is not in this folder.".into(),
                    Some(engine::ExeProblem::MissingOodle) => "oo2core_8_win64.dll is not in this folder; unpack the whole EsoExtractData download there.".into(),
                };
                ui.label(RichText::new(state).color(if problem.is_none() { pal.accent } else { pal.dim }));
                super::theme::hint(
                    ui,
                    &pal,
                    &format!(
                        "Wine uses the prefix {}, Proton builds use esoextract-proton next to it.\nEsoExtractData is downloaded separately from UESP; this app does not ship it.",
                        config::wine_prefix().display()
                    ),
                );
                ui.hyperlink_to("EsoExtractData on UESP", engine::UESP_PAGE);
            });
            ui.add_space(8.0);
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Already-extracted files (previewed at once, without EsoExtractData)").strong());
                egui::ScrollArea::vertical().id_salt("set_extracted").max_height(130.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (i, p) in d.extracted.iter().enumerate() {
                        if ui.selectable_label(d.sel_extracted == Some(i), p).clicked() {
                            d.sel_extracted = Some(i);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if pickers && ui.button("Add…").clicked() {
                        pick::spawn(bus.clone(), pick::Pick::SettingsExtracted, "Folder with extracted game files", "");
                    }
                    if ui.add_enabled(d.sel_extracted.is_some(), egui::Button::new("Remove")).clicked() {
                        if let Some(i) = d.sel_extracted.take() {
                            if i < d.extracted.len() {
                                d.extracted.remove(i);
                            }
                        }
                    }
                });
                if !pickers {
                    let mut add = String::new();
                    ui.horizontal(|ui| {
                        ui.label("Add by path:");
                        let r = ui.add(egui::TextEdit::singleline(&mut add).hint_text("type a folder and press Enter").desired_width(f32::INFINITY));
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !add.trim().is_empty() {
                            d.extracted.push(config::expand_user(&add).display().to_string());
                        }
                    });
                }
                super::theme::hint(
                    ui,
                    &pal,
                    "Folders made by the full sorted dump, or by extracting here with the archive's folder paths kept.\nA file is used only when \
                     it is newer than the archive and its size matches.\nFiles that are in none of these folders are read straight from the \
                     game archives.",
                );
            });
            ui.add_space(8.0);
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Preview cache").strong());
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Label::new(&d.cache_text).selectable(true));
                    ui.label("Keep at most");
                    ui.add(egui::DragValue::new(&mut d.cache_mb).range(100..=100_000).speed(25.0).suffix(" MB"));
                    if ui.button("Clear previews").clicked() {
                        previews::clear_cache();
                        d.cache_text = cache_text();
                    }
                });
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(super::theme::accent_button(&pal, "OK")).clicked() {
                result = Some(true);
            }
            if ui.button("Cancel").clicked() {
                result = Some(false);
            }
        });
    });
    if search {
        app.find_tools(true);
    }
    if !open {
        result = Some(false);
    }
    match result {
        Some(true) => {
            let Some(d) = app.dialogs.settings.take() else { return };
            let s = &mut app.settings;
            s.installs = d.installs.iter().map(|p| config::expand_user(p)).collect();
            s.tool_dir = config::expand_user(&d.tool_dir);
            s.tool_wine = d.wine.clone();
            s.extracted = d.extracted.iter().map(|p| config::expand_user(p)).collect();
            s.cache_mb = d.cache_mb.clamp(100, 100_000);
            s.save();
            let paths = s.installs.clone();
            app.set_installs(paths);
            app.recheck(false);
        }
        Some(false) => app.dialogs.settings = None,
        None => {}
    }
}

fn filter_window(app: &mut App, ctx: &egui::Context) {
    if app.dialogs.filter.is_none() {
        return;
    }
    let pal = app.pal;
    let archives: Vec<Arc<Archive>> = app.loaded_archives();
    if archives.is_empty() {
        app.dialogs.filter = None;
        return;
    }
    let labels: Vec<String> = archives.iter().map(|a| format!("{}  ({})", a.info.label(), config::install_label(&a.info.install))).collect();
    let mut open = true;
    let mut result: Option<bool> = None;
    window("Queue files by name or extension").id(egui::Id::new("filter")).default_width(640.0).default_pos(place(ctx, 640.0, 460.0)).open(&mut open).show(ctx, |ui| {
        let Some(f) = app.dialogs.filter.as_mut() else { return };
        if f.archive >= archives.len() {
            f.archive = 0;
        }
        egui::Grid::new("filter_grid").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
            ui.label("Archive");
            egui::ComboBox::from_id_salt("filter_archive").selected_text(labels[f.archive].clone()).width(460.0).show_ui(ui, |ui| {
                for (i, l) in labels.iter().enumerate() {
                    ui.selectable_value(&mut f.archive, i, l);
                }
            });
            ui.end_row();
            ui.label("Name contains");
            ui.add(egui::TextEdit::singleline(&mut f.text).hint_text(r"\art\maps\   or   art/icons/   or   aura_").desired_width(460.0));
            ui.end_row();
            ui.label("Extensions");
            ui.add(egui::TextEdit::singleline(&mut f.ext).hint_text("dds, lua, xml… (empty: any)").desired_width(460.0));
            ui.end_row();
        });
        let fresh = match &f.cached {
            Some((i, t, e, _, _, _)) => *i != f.archive || *t != f.text || *e != f.ext,
            None => true,
        };
        if fresh {
            let a = &archives[f.archive];
            let (rows, native) = queue::filter_rows(a, &f.text, &f.ext);
            let size = rows.iter().map(|&r| a.size[r as usize] as u64).sum();
            f.cached = Some((f.archive, f.text.clone(), f.ext.clone(), rows, native, size));
        }
        let (n, size) = f.cached.as_ref().map(|c| (c.3.len(), c.5)).unwrap_or((0, 0));
        ui.label(format!("{} files, {}", thousands(n as u64), human_size(size)));
        super::theme::hint(
            ui,
            &pal,
            "Slashes either way work; the archive stores names with backslashes and the match ignores case. The files go into the queue, \
             where you pick where to write them.",
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(n > 0, super::theme::accent_button(&pal, "Add to queue")).clicked() {
                result = Some(true);
            }
            if ui.button("Cancel").clicked() {
                result = Some(false);
            }
        });
    });
    if !open {
        result = Some(false);
    }
    match result {
        Some(true) => {
            let Some(f) = app.dialogs.filter.take() else { return };
            let Some((i, _, _, rows, native, _)) = f.cached else { return };
            let a = archives[i].clone();
            let ext = f.ext.trim().to_string();
            let mut label = match &native {
                Some(n) => format!("names containing {n}"),
                None => "every named file".into(),
            };
            if !ext.is_empty() {
                label.push_str(&format!(" ({ext})"));
            }
            let substring = if ext.is_empty() { native } else { None };
            app.queue.add(&a, rows, label, None, substring);
        }
        Some(false) => app.dialogs.filter = None,
        None => {}
    }
}

fn installs_list(app: &App) -> Vec<(String, PathBuf)> {
    app.installs.iter().map(|i| (i.label.clone(), i.path.clone())).collect()
}

fn maps_window(app: &mut App, ctx: &egui::Context, pickers: bool, bus: &Bus) {
    if app.dialogs.maps.is_none() {
        return;
    }
    let pal = app.pal;
    let installs = installs_list(app);
    let mut open = true;
    let mut result: Option<bool> = None;
    window("Map tiles only").id(egui::Id::new("maps")).default_width(680.0).default_pos(place(ctx, 680.0, 300.0)).open(&mut open).show(ctx, |ui| {
        let Some(m) = app.dialogs.maps.as_mut() else { return };
        egui::Grid::new("maps_grid").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
            ui.label("Game");
            install_combo(ui, "maps_install", &installs, &mut m.install);
            ui.end_row();
            ui.label("EXTRACTED folder");
            ui.allocate_ui(egui::vec2(500.0, 24.0), |ui| path_row(ui, pickers, bus, &mut m.root, pick::Pick::MapsRoot, "EXTRACTED folder"));
            ui.end_row();
        });
        super::theme::hint(
            ui,
            &pal,
            "Every texture under \\art\\maps\\ in depot\\eso.mnf, as DDS and PNG, merged into <EXTRACTED>/MAPS/tiles/<zone>/. Same as \
             esoextractdata-linux.sh --maps; about half a minute plus the PNG step.",
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add(super::theme::accent_button(&pal, "Extract map tiles")).clicked() {
                result = Some(true);
            }
            if ui.button("Cancel").clicked() {
                result = Some(false);
            }
        });
    });
    if !open {
        result = Some(false);
    }
    match result {
        Some(true) => {
            let Some(m) = app.dialogs.maps.take() else { return };
            let Some((_, install)) = installs.get(m.install).cloned() else { return };
            let root = config::expand_user(&m.root);
            app.settings.maps_root = root.clone();
            app.settings.save();
            let tool = app.make_tool();
            let id = app.dialogs.start_command("Map tiles", &format!("Map tiles into {}/MAPS/tiles", root.display()), tool.clone());
            let bus = app.bus.clone();
            std::thread::spawn(move || {
                let mut log = |l: &str| bus.send(Event::Command(CommandEvent::Log(id, l.to_string())));
                let result = dump::extract_maps(&tool, &install, &root, &mut log);
                let text = match result {
                    Ok(t) | Err(t) => t,
                };
                bus.send(Event::Command(CommandEvent::Finished(id, text)));
            });
        }
        Some(false) => app.dialogs.maps = None,
        None => {}
    }
}

fn full_window(app: &mut App, ctx: &egui::Context, pickers: bool, bus: &Bus) {
    if app.dialogs.full.is_none() {
        return;
    }
    let pal = app.pal;
    let installs = installs_list(app);
    let mut open = true;
    let mut result: Option<bool> = None;
    window("Everything, sorted").id(egui::Id::new("full")).default_width(680.0).default_pos(place(ctx, 680.0, 380.0)).open(&mut open).show(ctx, |ui| {
        let Some(m) = app.dialogs.full.as_mut() else { return };
        egui::Grid::new("full_grid").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
            ui.label("Game");
            install_combo(ui, "full_install", &installs, &mut m.install);
            ui.end_row();
            ui.label("EXTRACTED folder");
            ui.allocate_ui(egui::vec2(500.0, 24.0), |ui| path_row(ui, pickers, bus, &mut m.root, pick::Pick::FullRoot, "EXTRACTED folder"));
            ui.end_row();
            ui.label("Resume depot at subfile");
            ui.add(egui::TextEdit::singleline(&mut m.start).desired_width(120.0));
            ui.end_row();
        });
        super::theme::hint(
            ui,
            &pal,
            "Extracts both main archives the way extract_all_linux.sh does: sorted by kind (MAPS, UI, GAMEDATA, TEXTURES, MODELS, SHADERS, \
             DATA, UNNAMED), textures to PNG and LANG files to CSV. It takes a couple of hours and around 500 GB. It runs on its own, so \
             closing this app does not stop it; its log goes to <EXTRACTED>/extract_all.log.",
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add(super::theme::accent_button(&pal, "Start")).clicked() {
                result = Some(true);
            }
            if ui.button("Cancel").clicked() {
                result = Some(false);
            }
        });
    });
    if !open {
        result = Some(false);
    }
    match result {
        Some(true) => {
            let Some(m) = app.dialogs.full.take() else { return };
            let Some((_, install)) = installs.get(m.install).cloned() else { return };
            let root = config::expand_user(&m.root);
            let start: u64 = m.start.trim().parse().unwrap_or(0);
            app.settings.full_root = root.clone();
            let Some(build) = app.build.clone() else {
                app.dialogs.info("Everything, sorted", "Wine or Proton was not found.");
                return;
            };
            match dump::launch_full_dump(&build, &app.settings.tool_dir, &install, &root, start) {
                Ok(log) => {
                    if !app.settings.extracted.contains(&root) {
                        app.settings.extracted.push(root);
                    }
                    app.settings.save();
                    app.recheck(false);
                    app.dialogs.info("Everything, sorted", format!("Started. It keeps running if you close this app.\nLog: {}", log.display()));
                }
                Err(e) => {
                    app.settings.save();
                    app.dialogs.info("Everything, sorted", format!("It could not start: {e}"));
                }
            }
        }
        Some(false) => app.dialogs.full = None,
        None => {}
    }
}

fn lang_window(app: &mut App, ctx: &egui::Context, pickers: bool, bus: &Bus) {
    if app.dialogs.lang.is_none() {
        return;
    }
    let pal = app.pal;
    let mut open = true;
    let mut run = false;
    let mut close = false;
    window("LANG tools").id(egui::Id::new("lang")).default_width(720.0).default_pos(place(ctx, 720.0, 360.0)).open(&mut open).show(ctx, |ui| {
        let Some(l) = app.dialogs.lang.as_mut() else { return };
        let label = LANG_MODES.iter().find(|(m, _)| *m == l.mode).map(|(_, t)| *t).unwrap_or("");
        egui::Grid::new("lang_grid").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
            ui.label("Task");
            egui::ComboBox::from_id_salt("lang_mode").selected_text(label).width(360.0).show_ui(ui, |ui| {
                for (m, t) in LANG_MODES {
                    ui.selectable_value(&mut l.mode, m, t);
                }
            });
            ui.end_row();
            ui.label("Input");
            ui.allocate_ui(egui::vec2(520.0, 24.0), |ui| path_row(ui, pickers, bus, &mut l.first, pick::Pick::LangFirst, "Input file"));
            ui.end_row();
            if matches!(l.mode, LangMode::Txt | LangMode::Diff) {
                ui.label(if l.mode == LangMode::Txt { "ID file" } else { "Compare with" });
                ui.allocate_ui(egui::vec2(520.0, 24.0), |ui| path_row(ui, pickers, bus, &mut l.second, pick::Pick::LangSecond, "Second file"));
                ui.end_row();
            }
            if l.mode != LangMode::Diff {
                ui.label("Output");
                ui.allocate_ui(egui::vec2(520.0, 24.0), |ui| {
                    ui.horizontal(|ui| {
                        let w = if pickers { ui.available_width() - 90.0 } else { ui.available_width() };
                        ui.add(egui::TextEdit::singleline(&mut l.out).hint_text("Output file (empty: next to the input)").desired_width(w.max(120.0)));
                        if pickers && ui.button("Choose…").clicked() {
                            pick::spawn(bus.clone(), pick::Pick::LangOut, "Output file", &l.out);
                        }
                    });
                });
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add(super::theme::accent_button(&pal, "Run")).clicked() {
                run = true;
            }
            if ui.button("Close").clicked() {
                close = true;
            }
        });
    });
    if run {
        let Some(l) = app.dialogs.lang.as_ref() else { return };
        let first = config::expand_user(&l.first);
        if !first.is_file() {
            app.dialogs.info("LANG tools", "Choose an input file.");
        } else {
            let label = LANG_MODES.iter().find(|(m, _)| *m == l.mode).map(|(_, t)| *t).unwrap_or("").to_string();
            let args: Vec<Arg> = dump::lang_args(l.mode, &first, &config::expand_user(&l.second), &l.out);
            let tool = app.make_tool();
            let id = app.dialogs.start_command("LANG tools", &label, tool.clone());
            let bus = app.bus.clone();
            std::thread::spawn(move || {
                let code = tool.run(args, &mut |line| bus.send(Event::Command(CommandEvent::Log(id, line.to_string()))), None);
                let text = if code == 0 { "Done.".to_string() } else { format!("EsoExtractData stopped with exit code {code}.") };
                bus.send(Event::Command(CommandEvent::Finished(id, text)));
            });
        }
    }
    if !open || close {
        app.dialogs.lang = None;
    }
}

fn command_window(app: &mut App, ctx: &egui::Context) {
    let Some(c) = app.dialogs.command.as_mut() else { return };
    let pal = app.pal;
    let mut open = true;
    let mut close = false;
    window(&c.title.clone()).id(egui::Id::new("command")).default_size([780.0, 480.0]).default_pos(place(ctx, 780.0, 480.0)).open(&mut open).show(ctx, |ui| {
        ui.horizontal(|ui| {
            if !c.done {
                ui.add(egui::Spinner::new());
            }
            ui.add(egui::Label::new(&c.stage).wrap());
        });
        ui.add_space(4.0);
        let h = (ui.available_height() - 40.0).max(120.0);
        egui::ScrollArea::vertical().id_salt("command_log").max_height(h).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            for line in &c.log {
                ui.add(egui::Label::new(RichText::new(line).monospace().size(11.5)).wrap());
            }
        });
        ui.add_space(4.0);
        if c.asking_stop {
            ui.horizontal(|ui| {
                ui.label("Stop it?");
                if ui.add(super::theme::accent_button(&pal, "Yes")).clicked() {
                    c.tool.kill(false);
                    close = true;
                }
                if ui.button("No").clicked() {
                    c.asking_stop = false;
                }
            });
        } else if ui.button("Close").clicked() {
            if c.done {
                close = true;
            } else {
                c.asking_stop = true;
            }
        }
    });
    if !open {
        if c.done {
            close = true;
        } else {
            c.asking_stop = true;
        }
    }
    if close {
        app.dialogs.command = None;
    }
}

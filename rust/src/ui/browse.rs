use std::collections::HashSet;
use std::sync::Arc;

use eframe::egui::{self, Align, Layout, RichText, Sense};
use egui_extras::{Column, TableBuilder};

use super::App;
use crate::config;
use crate::tables::{human_size, thousands, Archive, Kind};

const COLUMNS: [&str; 4] = ["Name", "Type", "Size", "Packed"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entry {
    Folder(usize),
    File(u32),
    Hit(usize, u32),
}

pub struct Listing {
    pub archive: Option<Arc<Archive>>,
    pub segs: Vec<Arc<Archive>>,
    pub entries: Vec<Entry>,
    pub search_mode: bool,
    pub sort_col: usize,
    pub sort_asc: bool,
    pub selected: HashSet<usize>,
    pub current: Option<usize>,
    pub anchor: Option<usize>,
    pub scroll_to: Option<usize>,
}

impl Default for Listing {
    fn default() -> Self {
        Listing {
            archive: None,
            segs: Vec::new(),
            entries: Vec::new(),
            search_mode: false,
            sort_col: 0,
            sort_asc: true,
            selected: HashSet::new(),
            current: None,
            anchor: None,
            scroll_to: None,
        }
    }
}

enum Key {
    Text(String),
    Num(u64),
}

impl Listing {
    fn reset_selection(&mut self) {
        self.selected.clear();
        self.current = None;
        self.anchor = None;
        self.scroll_to = Some(0);
    }

    pub fn show_folder(&mut self, a: &Arc<Archive>, f: usize) {
        self.archive = Some(a.clone());
        self.segs.clear();
        self.search_mode = false;
        let folder = &a.folders[f];
        self.entries = folder.subs.iter().map(|&s| Entry::Folder(s)).chain(folder.files.iter().map(|&r| Entry::File(r))).collect();
        self.apply_sort();
        self.reset_selection();
    }

    pub fn show_hits(&mut self, segments: Vec<(Arc<Archive>, Vec<u32>)>) {
        self.search_mode = true;
        if let Some((a, _)) = segments.first() {
            self.archive = Some(a.clone());
        }
        self.segs = segments.iter().map(|(a, _)| a.clone()).collect();
        self.entries = segments.iter().enumerate().flat_map(|(i, (_, rows))| rows.iter().map(move |&r| Entry::Hit(i, r))).collect();
        self.apply_sort();
        self.reset_selection();
    }

    pub fn file_of(&self, e: Entry) -> Option<(Arc<Archive>, usize)> {
        match e {
            Entry::Folder(_) => None,
            Entry::File(r) => self.archive.clone().map(|a| (a, r as usize)),
            Entry::Hit(s, r) => self.segs.get(s).cloned().map(|a| (a, r as usize)),
        }
    }

    pub fn file_items(&self) -> Vec<(Arc<Archive>, usize)> {
        self.entries.iter().filter_map(|&e| self.file_of(e)).collect()
    }

    pub fn select_only(&mut self, i: usize) {
        self.selected.clear();
        self.selected.insert(i);
        self.current = Some(i);
        self.anchor = Some(i);
    }

    fn values(&self, e: Entry) -> (String, String, u64, u64) {
        match e {
            Entry::Folder(f) => {
                let Some(a) = &self.archive else { return Default::default() };
                let folder = &a.folders[f];
                let (files, _, size, zsize) = a.stats(f);
                let name = if folder.kind == Kind::Unmapped { "unmapped".to_string() } else { folder.name.clone() };
                (name, format!("folder · {} files", thousands(files)), size, zsize)
            }
            Entry::File(r) => {
                let Some(a) = &self.archive else { return Default::default() };
                let r = r as usize;
                let ext = a.ext(r);
                (a.base_name(r), if ext.is_empty() { "unnamed".into() } else { ext }, a.size[r] as u64, a.zsize[r] as u64)
            }
            Entry::Hit(s, r) => {
                let Some(a) = self.segs.get(s) else { return Default::default() };
                let r = r as usize;
                let ext = a.ext(r);
                let ext = if ext.is_empty() { "unnamed".to_string() } else { ext };
                (a.path(r), format!("{ext} · {}", a.info.dat_prefix), a.size[r] as u64, a.zsize[r] as u64)
            }
        }
    }

    fn key(&self, e: Entry) -> Key {
        let (name, typ, size, zsize) = self.values(e);
        match self.sort_col {
            0 => Key::Text(name.to_lowercase()),
            1 => Key::Text(typ),
            2 => Key::Num(size),
            _ => Key::Num(zsize),
        }
    }

    pub fn apply_sort(&mut self) {
        if !(self.sort_col != 0 || !self.sort_asc || self.search_mode) {
            let (folders, files): (Vec<Entry>, Vec<Entry>) = self.entries.iter().partition(|e| matches!(e, Entry::Folder(_)));
            self.entries = folders.into_iter().chain(files).collect();
            return;
        }
        let (mut folders, mut files): (Vec<Entry>, Vec<Entry>) = self.entries.iter().partition(|e| matches!(e, Entry::Folder(_)));
        let asc = self.sort_asc;
        for list in [&mut folders, &mut files] {
            let mut keyed: Vec<(Key, Entry)> = list.iter().map(|&e| (self.key(e), e)).collect();
            keyed.sort_by(|(a, _), (b, _)| {
                let o = match (a, b) {
                    (Key::Text(x), Key::Text(y)) => x.cmp(y),
                    (Key::Num(x), Key::Num(y)) => x.cmp(y),
                    _ => std::cmp::Ordering::Equal,
                };
                if asc {
                    o
                } else {
                    o.reverse()
                }
            });
            *list = keyed.into_iter().map(|(_, e)| e).collect();
        }
        self.entries = folders.into_iter().chain(files).collect();
    }

    fn tooltip(&self, e: Entry) -> String {
        match e {
            Entry::Folder(f) => self.archive.as_ref().map(|a| a.label_path(f)).unwrap_or_default(),
            Entry::File(r) => self.archive.as_ref().map(|a| a.path(r as usize)).unwrap_or_default(),
            Entry::Hit(s, r) => self.segs.get(s).map(|a| format!("{}\n{}", a.path(r as usize), a.info.label())).unwrap_or_default(),
        }
    }

    fn copy_text(&self, e: Entry) -> String {
        match e {
            Entry::Folder(f) => self.archive.as_ref().map(|a| a.label_path(f)).unwrap_or_default(),
            _ => self.file_of(e).map(|(a, r)| a.path(r)).unwrap_or_default(),
        }
    }
}

pub fn header(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    egui::TopBottomPanel::top("header")
        .frame(egui::Frame::none().fill(pal.panel).inner_margin(egui::Margin::symmetric(14.0, 10.0)).stroke(egui::Stroke::new(1.0_f32, pal.line)))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Data Explorer").color(pal.accent).strong().size(16.0));
                ui.add_space(16.0);
                let menu_w = 70.0;
                let tail = 150.0 + 70.0 + menu_w + 40.0;
                let width = (ui.available_width() - tail).max(240.0);
                let edit = egui::TextEdit::singleline(&mut app.query)
                    .hint_text("Search names  ·  .dds   art/icons/   aura_   #12345")
                    .desired_width(width)
                    .margin(egui::vec2(12.0, 6.0))
                    .id(egui::Id::new("big_search"));
                let resp = ui.add(edit);
                if app.focus_search {
                    resp.request_focus();
                    app.focus_search = false;
                }
                if resp.changed() {
                    app.search_changed();
                }
                let scope_text = if app.scope_all { "Every archive" } else { "This archive" };
                let before = app.scope_all;
                egui::ComboBox::from_id_salt("scope").selected_text(scope_text).width(130.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut app.scope_all, false, "This archive");
                    ui.selectable_value(&mut app.scope_all, true, "Every archive");
                });
                if before != app.scope_all {
                    app.search_changed();
                }
                if ui.checkbox(&mut app.regex, "Regex").changed() {
                    app.search_changed();
                }
                ui.menu_button(RichText::new("Menu").strong(), |ui| menu(app, ui));
            });
        });
}

fn menu(app: &mut App, ui: &mut egui::Ui) {
    ui.set_min_width(260.0);
    let ready = app.ready();
    if ready && ui.button("Queue files by name or extension…").clicked() {
        ui.close_menu();
        app.dialogs.open_filter(app.loaded_archives().len());
    }
    if ready && ui.button("Map tiles only…").clicked() {
        ui.close_menu();
        super::dialogs::open_maps(app);
    }
    if ready && ui.button("Everything, sorted (hours)…").clicked() {
        ui.close_menu();
        super::dialogs::open_full(app);
    }
    if ready {
        ui.separator();
    }
    if app.make_tool().problem().is_none() && ui.button("LANG tools…").clicked() {
        ui.close_menu();
        app.dialogs.open_lang();
    }
    if !app.installs.is_empty() && ui.button("Read the file tables again").clicked() {
        ui.close_menu();
        app.reload_tables();
    }
    if ui.button("Open the preview cache").clicked() {
        ui.close_menu();
        let root = crate::previews::cache_root();
        let _ = std::fs::create_dir_all(&root);
        App::open_path(&root);
    }
    ui.separator();
    ui.menu_button("Theme", |ui| {
        for (key, label) in [("dark", "Dark"), ("light", "Light")] {
            if ui.radio(app.settings.theme == key, label).clicked() {
                app.set_theme(ui.ctx(), Some(key), None);
                ui.close_menu();
            }
        }
    });
    ui.menu_button("Accent color", |ui| {
        for (key, label) in [("green", "Green"), ("blue", "Blue")] {
            if ui.radio(app.settings.accent == key, label).clicked() {
                app.set_theme(ui.ctx(), None, Some(key));
                ui.close_menu();
            }
        }
    });
    if ui.button("Settings…").clicked() {
        ui.close_menu();
        super::dialogs::open_settings(app);
    }
    if ui.button("About").clicked() {
        ui.close_menu();
        app.dialogs.about = Some(Default::default());
    }
    ui.separator();
    if ui.button("Quit").clicked() {
        ui.close_menu();
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

pub fn strip(app: &mut App, ctx: &egui::Context) {
    if app.installs.is_empty() {
        return;
    }
    let pal = app.pal;
    egui::TopBottomPanel::top("strip")
        .frame(egui::Frame::none().fill(pal.ground).inner_margin(egui::Margin::symmetric(14.0, 6.0)).stroke(egui::Stroke::new(1.0_f32, pal.line)))
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut chosen_install = None;
                let current = app.installs.get(app.install_idx).map(|i| i.label.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("install").selected_text(current).show_ui(ui, |ui| {
                    for (i, inst) in app.installs.iter().enumerate() {
                        if ui.selectable_label(i == app.install_idx, &inst.label).clicked() {
                            chosen_install = Some(i);
                        }
                    }
                });
                ui.add_space(8.0);
                let mut chosen = None;
                if let Some(inst) = app.installs.get(app.install_idx) {
                    for (j, s) in inst.slots.iter().enumerate() {
                        let name = s.info.short();
                        let text = match &s.archive {
                            Some(a) => format!("{name}  ·  {}", thousands(a.n as u64)),
                            None if s.error.is_some() => format!("{name}  ·  !"),
                            None => format!("{name}  ·  …"),
                        };
                        let on = app.cur == Some((app.install_idx, j));
                        let mut resp = ui.add(super::theme::chip(&pal, &text, on));
                        resp = match &s.error {
                            Some(e) => resp.on_hover_text(format!("{}\n{e}", s.info.mnf.display())),
                            None => resp.on_hover_text(s.info.mnf.display().to_string()),
                        };
                        if resp.clicked() {
                            chosen = Some(j);
                        }
                    }
                }
                if let Some(i) = chosen_install {
                    app.choose_install(i);
                } else if let Some(j) = chosen {
                    app.choose_archive(app.install_idx, j);
                }
            });
        });
}

fn outline_node(ui: &mut egui::Ui, a: &Archive, f: usize, current: Option<usize>, chain: &HashSet<usize>, reveal: bool, clicked: &mut Option<usize>) {
    let folder = &a.folders[f];
    let name = if folder.kind == Kind::Unmapped { "unmapped" } else { folder.name.as_str() };
    let label = format!("🗀 {name}");
    let on = current == Some(f);
    if folder.subs.is_empty() {
        let resp = ui.selectable_label(on, label).on_hover_text(a.label_path(f));
        if resp.clicked() {
            *clicked = Some(f);
        }
        if on && reveal {
            resp.scroll_to_me(Some(Align::Center));
        }
        return;
    }
    let id = ui.make_persistent_id(("outline", &a.info.key, f));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    if reveal && chain.contains(&f) && !state.is_open() {
        state.set_open(true);
        state.store(ui.ctx());
    }
    state
        .show_header(ui, |ui| {
            let resp = ui.selectable_label(on, label).on_hover_text(a.label_path(f));
            if resp.clicked() {
                *clicked = Some(f);
            }
            if on && reveal {
                resp.scroll_to_me(Some(Align::Center));
            }
        })
        .body(|ui| {
            for &s in &folder.subs {
                outline_node(ui, a, s, current, chain, reveal, clicked);
            }
        });
}

pub fn folders(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    egui::SidePanel::left("folders")
        .resizable(true)
        .default_width(260.0)
        .width_range(160.0..=600.0)
        .frame(egui::Frame::none().fill(pal.panel).inner_margin(egui::Margin::same(8.0)))
        .show(ctx, |ui| {
            let total = ui.available_height();
            super::theme::section(ui, &pal, "FOLDERS");
            let mut clicked = None;
            egui::ScrollArea::both().id_salt("outline").max_height((total * 0.72).max(120.0)).auto_shrink([false, false]).show(ui, |ui| {
                if let Some(a) = app.current_archive() {
                    let mut chain = HashSet::new();
                    let mut cur = app.folder;
                    while let Some(c) = cur {
                        cur = a.folders[c].parent;
                        if cur.is_some() {
                            chain.insert(c);
                        }
                    }
                    if let Some(f) = app.folder {
                        let mut p = a.folders[f].parent;
                        while let Some(c) = p {
                            chain.insert(c);
                            p = a.folders[c].parent;
                        }
                    }
                    let root = a.root();
                    let reveal = app.reveal;
                    for &s in &a.folders[root].subs {
                        outline_node(ui, &a, s, app.folder, &chain, reveal, &mut clicked);
                    }
                }
            });
            app.reveal = false;
            if let Some(f) = clicked {
                app.open_folder(f, true);
            }
            ui.add_space(6.0);
            super::theme::section(ui, &pal, "PINNED");
            let mut open = None;
            let mut unpin = None;
            egui::ScrollArea::vertical().id_salt("pinned").auto_shrink([false, false]).show(ui, |ui| {
                for key in &app.settings.pins {
                    let (mnf, path) = key.split_once("::").unwrap_or((key.as_str(), ""));
                    let mnf_path = std::path::Path::new(mnf);
                    let name = mnf_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    let pts = if config::is_pts(mnf_path) { "  (PTS)" } else { "" };
                    let resp = ui.selectable_label(false, format!("{name}  {path}{pts}")).on_hover_text(format!("{mnf}\n{path}"));
                    if resp.clicked() {
                        open = Some(key.clone());
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Unpin").clicked() {
                            unpin = Some(key.clone());
                            ui.close_menu();
                        }
                    });
                }
            });
            if let Some(key) = open {
                app.open_pinned(&key);
            }
            if let Some(key) = unpin {
                app.settings.pins.retain(|p| *p != key);
                app.settings.save();
            }
        });
}

pub fn crumbs(app: &mut App, ui: &mut egui::Ui) {
    let pal = app.pal;
    let mut go = None;
    egui::Frame::none().fill(pal.panel).stroke(egui::Stroke::new(1.0_f32, pal.line)).rounding(6.0).inner_margin(egui::Margin::symmetric(8.0, 4.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            if let Some(text) = &app.banner {
                ui.label(RichText::new(text).color(pal.accent).strong());
                return;
            }
            let (Some(a), Some(f)) = (app.current_archive(), app.folder) else {
                ui.label(" ");
                return;
            };
            let mut chain = Vec::new();
            let mut cur = Some(f);
            while let Some(c) = cur {
                chain.push(c);
                cur = a.folders[c].parent;
            }
            for (i, &c) in chain.iter().rev().enumerate() {
                if i > 0 {
                    ui.label(RichText::new("›").color(pal.dim));
                }
                let folder = &a.folders[c];
                let text = if folder.parent.is_none() {
                    a.info.dat_prefix.clone()
                } else if folder.kind == Kind::Unmapped {
                    "unmapped".into()
                } else {
                    folder.name.clone()
                };
                if ui.add(egui::Button::new(text).frame(false)).clicked() {
                    go = Some(c);
                }
            }
        });
    });
    if let Some(f) = go {
        app.open_folder(f, false);
    }
    ui.add_space(4.0);
}

enum Action {
    Click(usize, egui::Modifiers),
    Double(usize),
    Secondary(usize),
    AddSelected,
    AddResults,
    Open(usize),
    Pin(usize),
    Reveal(usize),
    Copy(String),
}

pub fn listing(app: &mut App, ui: &mut egui::Ui) {
    let pal = app.pal;
    let n = app.listing.entries.len();
    let mut actions: Vec<Action> = Vec::new();
    let mut sort_click = None;
    let row_h = 22.0;
    let text_h = ui.text_style_height(&egui::TextStyle::Body);
    let mut table = TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center))
        .column(Column::remainder().at_least(160.0).clip(true))
        .column(Column::initial(150.0).at_least(60.0).clip(true))
        .column(Column::initial(90.0).at_least(50.0).clip(true))
        .column(Column::initial(90.0).at_least(50.0).clip(true))
        .min_scrolled_height(0.0)
        .max_scroll_height(f32::INFINITY);
    if let Some(r) = app.listing.scroll_to.take() {
        if r < n {
            table = table.scroll_to_row(r, Some(Align::Center));
        }
    }
    let listing = &app.listing;
    table
        .header(text_h + 10.0, |mut h| {
            for (i, name) in COLUMNS.iter().enumerate() {
                h.col(|ui| {
                    let arrow = if listing.sort_col == i { if listing.sort_asc { " ⏶" } else { " ⏷" } } else { "" };
                    let layout = if i >= 2 { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
                    ui.with_layout(layout, |ui| {
                        if ui.add(egui::Button::new(RichText::new(format!("{name}{arrow}")).strong()).frame(false)).clicked() {
                            sort_click = Some(i);
                        }
                    });
                });
            }
        })
        .body(|body| {
            body.rows(row_h, n, |mut row| {
                let i = row.index();
                let e = listing.entries[i];
                row.set_selected(listing.selected.contains(&i));
                let (name, typ, size, zsize) = listing.values(e);
                let folder = matches!(e, Entry::Folder(_));
                row.col(|ui| {
                    let icon = if folder { "🗀" } else { "🗋" };
                    ui.label(RichText::new(icon).color(pal.dim));
                    let t = RichText::new(name);
                    ui.add(egui::Label::new(if folder { t.strong() } else { t }).truncate().selectable(false));
                });
                row.col(|ui| {
                    ui.add(egui::Label::new(RichText::new(typ).color(pal.dim)).truncate().selectable(false));
                });
                row.col(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(egui::Label::new(human_size(size)).selectable(false));
                    });
                });
                row.col(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(egui::Label::new(human_size(zsize)).selectable(false));
                    });
                });
                let resp = row.response();
                let resp = resp.on_hover_text_at_pointer(listing.tooltip(e));
                if resp.double_clicked() {
                    actions.push(Action::Double(i));
                } else if resp.clicked() {
                    let mods = resp.ctx.input(|inp| inp.modifiers);
                    actions.push(Action::Click(i, mods));
                }
                if resp.secondary_clicked() {
                    actions.push(Action::Secondary(i));
                }
                resp.context_menu(|ui| {
                    let count = if listing.selected.contains(&i) { listing.selected.len().max(1) } else { 1 };
                    let label = if count > 1 { format!("Add {count} to the queue") } else { "Add to the queue".to_string() };
                    if ui.button(label).clicked() {
                        actions.push(Action::AddSelected);
                        ui.close_menu();
                    }
                    if listing.search_mode && ui.button("Add every result to the queue").clicked() {
                        actions.push(Action::AddResults);
                        ui.close_menu();
                    }
                    if folder {
                        if ui.button("Open").clicked() {
                            actions.push(Action::Open(i));
                            ui.close_menu();
                        }
                        if ui.button("Pin this folder").clicked() {
                            actions.push(Action::Pin(i));
                            ui.close_menu();
                        }
                    } else if ui.button("Show its folder").clicked() {
                        actions.push(Action::Reveal(i));
                        ui.close_menu();
                    }
                    if ui.button("Copy path").clicked() {
                        actions.push(Action::Copy(listing.copy_text(e)));
                        ui.close_menu();
                    }
                });
            });
        });
    if let Some(col) = sort_click {
        if app.listing.sort_col == col {
            app.listing.sort_asc = !app.listing.sort_asc;
        } else {
            app.listing.sort_col = col;
            app.listing.sort_asc = true;
        }
        let keep: Vec<Entry> = app.listing.current.and_then(|c| app.listing.entries.get(c).copied()).into_iter().collect();
        app.listing.apply_sort();
        app.listing.selected.clear();
        app.listing.current = None;
        if let Some(e) = keep.first() {
            if let Some(i) = app.listing.entries.iter().position(|x| x == e) {
                app.listing.select_only(i);
                app.listing.scroll_to = Some(i);
            }
        }
    }
    for action in actions {
        match action {
            Action::Click(i, mods) => {
                let l = &mut app.listing;
                if mods.shift {
                    let anchor = l.anchor.unwrap_or(i);
                    let (lo, hi) = if anchor <= i { (anchor, i) } else { (i, anchor) };
                    if !mods.command {
                        l.selected.clear();
                    }
                    l.selected.extend(lo..=hi);
                    l.current = Some(i);
                } else if mods.command {
                    if !l.selected.remove(&i) {
                        l.selected.insert(i);
                    }
                    l.current = Some(i);
                    l.anchor = Some(i);
                } else {
                    l.select_only(i);
                }
                app.inspect(i);
            }
            Action::Double(i) => {
                app.listing.select_only(i);
                app.activate(i);
            }
            Action::Secondary(i) => {
                if !app.listing.selected.contains(&i) {
                    app.listing.select_only(i);
                    app.inspect(i);
                }
            }
            Action::AddSelected => {
                let mut idx: Vec<usize> = app.listing.selected.iter().copied().collect();
                idx.sort_unstable();
                let entries: Vec<Entry> = idx.iter().filter_map(|&i| app.listing.entries.get(i).copied()).collect();
                add_entries(app, &entries);
            }
            Action::AddResults => {
                let q = app.query.trim().to_string();
                let mut by: Vec<(Arc<Archive>, Vec<u32>)> = Vec::new();
                for (a, r) in app.listing.file_items() {
                    match by.iter_mut().find(|(b, _)| Arc::ptr_eq(b, &a)) {
                        Some((_, rows)) => rows.push(r as u32),
                        None => by.push((a, vec![r as u32])),
                    }
                }
                for (a, rows) in by {
                    app.queue.add(&a, rows, format!("results for “{q}”"), None, None);
                }
            }
            Action::Open(i) => {
                if let Some(Entry::Folder(f)) = app.listing.entries.get(i).copied() {
                    app.open_folder(f, false);
                }
            }
            Action::Pin(i) => {
                if let (Some(Entry::Folder(f)), Some(a)) = (app.listing.entries.get(i).copied(), app.listing.archive.clone()) {
                    app.pin_folder(&a, f);
                }
            }
            Action::Reveal(i) => {
                if let Some((a, r)) = app.listing.entries.get(i).copied().and_then(|e| app.listing.file_of(e)) {
                    app.reveal_row(&a, r);
                }
            }
            Action::Copy(text) => app.bus.ctx.copy_text(text),
        }
    }
}

pub fn add_entries(app: &mut App, entries: &[Entry]) {
    for &e in entries {
        match e {
            Entry::Folder(f) => {
                if let Some(a) = app.listing.archive.clone() {
                    app.queue.add(&a, a.rows_below(f), a.label_path(f), Some(f), None);
                }
            }
            _ => {
                if let Some((a, r)) = app.listing.file_of(e) {
                    let base = a.folder_of(r);
                    app.queue.add(&a, vec![r as u32], a.path(r), Some(base), None);
                }
            }
        }
    }
}

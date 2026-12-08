use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, RichText};
use egui_extras::{Size, StripBuilder};

use super::{pick, App, Bus, Event};
use crate::config;
use crate::plan::{self, Job, Options, Run};
use crate::settings::Settings;
use crate::tables::{human_size, thousands, Archive, Kind};
use crate::tool::Tool;

pub enum QueueEvent {
    Progress(f64, String),
    Log(String),
    Finished(bool, String),
}

pub struct QItem {
    pub archive: Arc<Archive>,
    pub rows: Vec<u32>,
    pub label: String,
    pub base: Option<usize>,
    pub substring: Option<String>,
    pub size: u64,
}

pub struct Pending {
    pub plans: Vec<(Arc<Archive>, Vec<Run>)>,
    pub dest: PathBuf,
    pub tool: Tool,
    pub total: u64,
    pub files: usize,
    pub seconds: f64,
}

pub struct Queue {
    pub open: bool,
    pub items: Vec<QItem>,
    pub selected: HashSet<usize>,
    pub exts: Vec<(String, u64, bool)>,
    pub name_filter: String,
    pub dest: String,
    pub running: bool,
    pub cancel: Option<Arc<AtomicBool>>,
    pub tool: Option<Tool>,
    pub progress: f32,
    pub status: String,
    pub log: Vec<String>,
    pub show_log: bool,
    pub confirm: Option<Pending>,
    cancelled: bool,
}

impl Queue {
    pub fn new(s: &Settings) -> Self {
        Queue {
            open: false,
            items: Vec::new(),
            selected: HashSet::new(),
            exts: Vec::new(),
            name_filter: String::new(),
            dest: s.extract_dest.to_string_lossy().to_string(),
            running: false,
            cancel: None,
            tool: None,
            progress: 0.0,
            status: String::new(),
            log: Vec::new(),
            show_log: false,
            confirm: None,
            cancelled: false,
        }
    }

    pub fn add(&mut self, a: &Arc<Archive>, rows: Vec<u32>, label: String, base: Option<usize>, substring: Option<String>) {
        if rows.is_empty() {
            return;
        }
        let size = rows.iter().map(|&r| a.size[r as usize] as u64).sum();
        self.items.push(QItem { archive: a.clone(), rows, label, base, substring, size });
        self.rebuild_exts();
        self.open = true;
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.selected.clear();
        self.rebuild_exts();
    }

    fn remove_selected(&mut self) {
        let mut idx: Vec<usize> = self.selected.drain().collect();
        idx.sort_unstable_by(|a, b| b.cmp(a));
        for i in idx {
            if i < self.items.len() {
                self.items.remove(i);
            }
        }
        self.rebuild_exts();
    }

    fn rebuild_exts(&mut self) {
        let off: HashSet<String> = self.exts.iter().filter(|(_, _, on)| !on).map(|(e, _, _)| e.clone()).collect();
        let mut counts: HashMap<String, u64> = HashMap::new();
        for item in &self.items {
            for &r in &item.rows {
                let e = item.archive.ext(r as usize);
                *counts.entry(if e.is_empty() { "unnamed".into() } else { e }).or_default() += 1;
            }
        }
        let mut list: Vec<(String, u64, bool)> = counts.into_iter().map(|(e, n)| {
            let on = !off.contains(&e);
            (e, n, on)
        }).collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        self.exts = list;
    }

    pub fn chosen(&self) -> Vec<(Arc<Archive>, Vec<u32>)> {
        let exts: HashSet<&str> = self.exts.iter().filter(|(_, _, on)| *on).map(|(e, _, _)| e.as_str()).collect();
        let needle = self.name_filter.trim().replace('\\', "/").to_lowercase();
        let mut out: Vec<(Arc<Archive>, std::collections::BTreeSet<u32>)> = Vec::new();
        for item in &self.items {
            let a = &item.archive;
            let at = match out.iter().position(|(b, _)| Arc::ptr_eq(a, b)) {
                Some(i) => i,
                None => {
                    out.push((a.clone(), Default::default()));
                    out.len() - 1
                }
            };
            for &r in &item.rows {
                let e = a.ext(r as usize);
                let e = if e.is_empty() { "unnamed".to_string() } else { e };
                if !exts.contains(e.as_str()) {
                    continue;
                }
                if !needle.is_empty() && !a.path(r as usize).to_lowercase().contains(&needle) {
                    continue;
                }
                out[at].1.insert(r);
            }
        }
        out.into_iter().filter(|(_, rows)| !rows.is_empty()).map(|(a, rows)| (a, rows.into_iter().collect())).collect()
    }

    fn summary(&self) -> (usize, u64) {
        let chosen = self.chosen();
        let n = chosen.iter().map(|(_, r)| r.len()).sum();
        let size = chosen.iter().map(|(a, rows)| rows.iter().map(|&r| a.size[r as usize] as u64).sum::<u64>()).sum();
        (n, size)
    }

    fn plans(&self, chosen: &[(Arc<Archive>, Vec<u32>)]) -> Vec<(Arc<Archive>, Vec<Run>)> {
        let mut plans = Vec::new();
        for (a, rows) in chosen {
            let items: Vec<&QItem> = self.items.iter().filter(|i| Arc::ptr_eq(&i.archive, a)).collect();
            let only = if items.len() == 1 { Some(items[0]) } else { None };
            match only {
                Some(item) if item.substring.is_some() && rows.len() == item.rows.len() && self.name_filter.trim().is_empty() => {
                    plans.push((a.clone(), plan::substring_plan(a, item.substring.as_deref().unwrap_or(""), rows)));
                }
                _ => plans.push((a.clone(), plan::plan(a, rows))),
            }
        }
        plans
    }

    pub fn cancel_all(&mut self) {
        if let Some(c) = &self.cancel {
            c.store(true, Ordering::SeqCst);
        }
        if let Some(t) = &self.tool {
            t.kill(false);
        }
    }
}

fn free_space(path: &Path) -> Option<u64> {
    let c = std::ffi::CString::new(path.to_string_lossy().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    Some(s.f_bavail as u64 * s.f_frsize as u64)
}

pub fn start(app: &mut App) {
    let chosen = app.queue.chosen();
    if chosen.is_empty() || app.queue.running {
        return;
    }
    let tool = app.make_tool();
    if let Some(problem) = tool.problem() {
        app.dialogs.info("Extract", problem);
        return;
    }
    let dest = config::expand_user(&app.queue.dest);
    let plans = app.queue.plans(&chosen);
    let seconds: f64 = plans.iter().map(|(_, p)| plan::plan_seconds(p)).sum();
    let total: u64 = chosen.iter().map(|(a, rows)| rows.iter().map(|&r| a.size[r as usize] as u64).sum::<u64>()).sum();
    let peak = plans.iter().flat_map(|(_, p)| p.iter().map(|r| r.size)).max().unwrap_or(0) * 2;
    if let Err(e) = std::fs::create_dir_all(&dest) {
        app.dialogs.info("Extract", format!("{} could not be made: {e}", dest.display()));
        return;
    }
    if let Some(free) = free_space(&dest) {
        if free < total + peak {
            app.dialogs.info(
                "Not enough space",
                format!("This needs about {} while it runs; {} has {} free.", human_size(total + peak), dest.display(), human_size(free)),
            );
            return;
        }
    }
    let files = chosen.iter().map(|(_, r)| r.len()).sum();
    let pending = Pending { plans, dest, tool, total, files, seconds };
    if seconds > 600.0 {
        app.queue.confirm = Some(pending);
    } else {
        begin(app, pending);
    }
}

pub fn begin(app: &mut App, p: Pending) {
    let q = &mut app.queue;
    let s = &mut app.settings;
    s.extract_dest = p.dest.clone();
    s.save();
    q.dest = p.dest.to_string_lossy().to_string();
    let runs: usize = p.plans.iter().map(|(_, r)| r.len()).sum();
    q.running = true;
    q.cancelled = false;
    q.open = true;
    q.progress = 0.0;
    q.status = format!("{} runs, about {}", thousands(runs as u64), plan::fmt_seconds(p.seconds));
    q.log.push(format!("Extracting {} files ({}) to {}", thousands(p.files as u64), human_size(p.total), p.dest.display()));
    let cancel = Arc::new(AtomicBool::new(false));
    q.cancel = Some(cancel.clone());
    q.tool = Some(p.tool.clone());
    let mut bases: HashMap<*const Archive, Vec<Option<usize>>> = HashMap::new();
    for item in &q.items {
        bases.entry(Arc::as_ptr(&item.archive)).or_default().push(item.base);
    }
    let opts_base = |a: &Arc<Archive>| -> String {
        let list: Vec<usize> = bases.get(&Arc::as_ptr(a)).map(|v| v.iter().flatten().copied().collect()).unwrap_or_default();
        if list.len() == 1 && a.folders[list[0]].kind == Kind::Dir {
            a.folder_path(list[0])
        } else {
            "/".into()
        }
    };
    let jobs: Vec<(Arc<Archive>, Vec<Run>, Options)> = p
        .plans
        .into_iter()
        .map(|(a, runs)| {
            let o = Options {
                dest: p.dest.clone(),
                preserve_parents: s.extract_preserve,
                base: opts_base(&a),
                png: s.extract_png,
                keep_dds: s.extract_keep_dds,
                lang_csv: s.extract_lang,
                keep_numbered: s.extract_numbered,
            };
            (a, runs, o)
        })
        .collect();
    let bus = app.bus.clone();
    let tool = p.tool;
    let dest = p.dest;
    std::thread::spawn(move || work(bus, tool, jobs, cancel, dest));
}

fn work(bus: Bus, tool: Tool, jobs: Vec<(Arc<Archive>, Vec<Run>, Options)>, cancel: Arc<AtomicBool>, dest: PathBuf) {
    let send = |e: QueueEvent| bus.send(Event::Queue(e));
    let mut ok = true;
    let mut missing = 0usize;
    let mut written = 0usize;
    let mut last = Instant::now();
    let mut last_text = String::new();
    for (a, runs, opts) in jobs {
        send(QueueEvent::Log(format!("== {}", a.info.label())));
        let mut job = Job::new(tool.clone(), a.clone(), runs, opts, cancel.clone());
        let result = job.execute(
            &mut |f, t| {
                if t != last_text || last.elapsed().as_millis() >= 80 || f >= 1.0 {
                    last = Instant::now();
                    last_text = t.to_string();
                    send(QueueEvent::Progress(f, t.to_string()));
                }
            },
            &mut |l| send(QueueEvent::Log(l.to_string())),
        );
        ok = result && ok;
        missing += job.missing.len();
        written += job.written.len();
        if cancel.load(Ordering::SeqCst) {
            break;
        }
    }
    let mut text = format!("Wrote {} files to {}.", thousands(written as u64), dest.display());
    if missing > 0 {
        text.push_str(&format!(" {} could not be read.", thousands(missing as u64)));
    }
    send(QueueEvent::Finished(ok, text));
}

pub fn handle(app: &mut App, e: QueueEvent) {
    let q = &mut app.queue;
    match e {
        QueueEvent::Progress(f, t) => {
            q.progress = f as f32;
            if !q.cancelled {
                q.status = t;
            }
        }
        QueueEvent::Log(l) => {
            q.log.push(l);
            if q.log.len() > 4000 {
                let cut = q.log.len() - 4000;
                q.log.drain(..cut);
            }
        }
        QueueEvent::Finished(ok, text) => {
            let cancelled = q.cancel.as_ref().map(|c| c.load(Ordering::SeqCst)).unwrap_or(false);
            q.status = format!("{}{text}", if cancelled { "Cancelled. " } else { "" });
            q.log.push(text);
            if ok {
                q.progress = 1.0;
            }
            q.running = false;
            q.cancel = None;
            q.tool = None;
        }
    }
}

pub fn panel(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let open = app.queue.open;
    let mut panel = egui::TopBottomPanel::bottom("queue")
        .frame(egui::Frame::none().fill(pal.panel).stroke(egui::Stroke::new(2.0_f32, pal.accent)))
        .resizable(open)
        .show_separator_line(false);
    if open {
        panel = panel.default_height(330.0).height_range(160.0..=ctx.screen_rect().height() * 0.7);
    }
    let mut do_start = false;
    panel.show(ctx, |ui| {
        egui::Frame::none().fill(pal.raised).inner_margin(egui::Margin::symmetric(14.0, 6.0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let label = RichText::new("Queue").strong().color(if open { pal.accent } else { pal.text });
                if ui.add(egui::Button::new(label).frame(false)).on_hover_text("Show or hide the queue (Ctrl+E)").clicked() {
                    app.queue.open = !app.queue.open;
                }
                let (n, size) = app.queue.summary();
                let text = if app.queue.items.is_empty() {
                    "Empty. Add folders, files or search results to extract them together.".to_string()
                } else {
                    format!("{} item(s)  ·  {} files  ·  {}", app.queue.items.len(), thousands(n as u64), human_size(size))
                };
                ui.label(RichText::new(text).color(pal.dim));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let enabled = n > 0 && !app.queue.running && app.ready();
                    if ui.add_enabled(enabled, super::theme::accent_button(&pal, "Extract")).clicked() {
                        do_start = true;
                    }
                });
            });
        });
        if !open {
            return;
        }
        egui::Frame::none().inner_margin(egui::Margin { left: 14.0, right: 14.0, top: 8.0, bottom: 10.0 }).show(ui, |ui| {
            body(app, ui, &mut do_start);
        });
    });
    if do_start {
        start(app);
    }
}

fn body(app: &mut App, ui: &mut egui::Ui, do_start: &mut bool) {
    let pal = app.pal;
    let pickers = app.pickers;
    let bus = app.bus.clone();
    let ready = app.ready();
    let log_h = if app.queue.show_log { 160.0 } else { 0.0 };
    let height = (ui.available_height() - log_h).max(120.0);
    let q = &mut app.queue;
    let s = &mut app.settings;
    let (n, _) = q.summary();
    ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
        StripBuilder::new(ui).size(Size::relative(0.3)).size(Size::relative(0.3)).size(Size::remainder()).horizontal(|mut strip| {
            strip.cell(|ui| {
                super::theme::section(ui, &pal, "IN THE QUEUE");
                let list_h = (ui.available_height() - 36.0).max(40.0);
                egui::ScrollArea::vertical().id_salt("queue_list").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    let mut toggle = None;
                    for (i, item) in q.items.iter().enumerate() {
                        let text = format!("{}   ·   {} files, {}", item.label, thousands(item.rows.len() as u64), human_size(item.size));
                        let r = ui.selectable_label(q.selected.contains(&i), text).on_hover_text(format!("{}\n{}", item.archive.info.label(), item.label));
                        if r.clicked() {
                            toggle = Some((i, ui.input(|inp| inp.modifiers.command)));
                        }
                    }
                    if let Some((i, multi)) = toggle {
                        if multi {
                            if !q.selected.remove(&i) {
                                q.selected.insert(i);
                            }
                        } else {
                            q.selected.clear();
                            q.selected.insert(i);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(!q.selected.is_empty() && !q.running, egui::Button::new("Remove")).clicked() {
                        q.remove_selected();
                    }
                    if ui.add_enabled(!q.items.is_empty() && !q.running, egui::Button::new("Clear")).clicked() {
                        q.clear();
                    }
                });
            });
            strip.cell(|ui| {
                super::theme::section(ui, &pal, "ONLY THESE KINDS");
                let list_h = (ui.available_height() - 36.0).max(40.0);
                egui::ScrollArea::vertical().id_salt("queue_exts").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (e, count, on) in q.exts.iter_mut() {
                            if ui.add(super::theme::chip(&pal, &format!("{e} {}", thousands(*count)), *on)).clicked() {
                                *on = !*on;
                            }
                        }
                    });
                });
                ui.add(egui::TextEdit::singleline(&mut q.name_filter).hint_text("and names containing… (optional)").desired_width(f32::INFINITY));
            });
            strip.cell(|ui| {
                super::theme::section(ui, &pal, "WRITE TO");
                ui.horizontal(|ui| {
                    let w = if pickers { ui.available_width() - 90.0 } else { ui.available_width() };
                    ui.add(egui::TextEdit::singleline(&mut q.dest).desired_width(w.max(80.0)));
                    if pickers && ui.button("Choose…").clicked() {
                        pick::spawn(bus.clone(), pick::Pick::QueueDest, "Extract to", &q.dest);
                    }
                });
                let changed = [
                    ui.checkbox(&mut s.extract_preserve, "Keep the archive's folder paths").changed(),
                    ui.checkbox(&mut s.extract_png, "Also write PNGs for DDS textures").changed(),
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        ui.add_enabled(s.extract_png, egui::Checkbox::new(&mut s.extract_keep_dds, "Keep the DDS files")).changed()
                    })
                    .inner,
                    ui.checkbox(&mut s.extract_lang, "Also write CSVs for LANG files").changed(),
                    ui.checkbox(&mut s.extract_numbered, "Keep numbered copies (<archive>/<row>.<ext>)").changed(),
                ];
                if changed.iter().any(|c| *c) {
                    s.save();
                }
                ui.add_space(4.0);
                let enabled = n > 0 && !q.running && ready;
                if ui.add_enabled(enabled, super::theme::accent_button(&pal, "Extract the queue").min_size(egui::vec2(ui.available_width(), 32.0))).clicked() {
                    *do_start = true;
                }
                ui.add(egui::ProgressBar::new(q.progress).desired_height(6.0).fill(pal.accent));
                if !q.status.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&q.status).color(pal.dim)).wrap());
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(q.running && !q.cancelled, egui::Button::new("Cancel")).clicked() {
                        q.cancelled = true;
                        q.cancel_all();
                        q.status = "Cancelling…".into();
                    }
                    if ui.button("Open folder").clicked() {
                        let dest = config::expand_user(&q.dest);
                        let _ = std::fs::create_dir_all(&dest);
                        App::open_path(&dest);
                    }
                    ui.toggle_value(&mut q.show_log, "Log");
                });
            });
        });
    });
    if q.show_log {
        egui::ScrollArea::vertical().id_salt("queue_log").max_height(150.0).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
            for line in &q.log {
                ui.add(egui::Label::new(RichText::new(line).monospace().size(11.5)).wrap());
            }
        });
    }
}

pub fn confirm_text(p: &Pending) -> String {
    let runs: usize = p.plans.iter().map(|(_, r)| r.len()).sum();
    format!("{} EsoExtractData runs, about {}, {} written. Start?", thousands(runs as u64), plan::fmt_seconds(p.seconds), human_size(p.total))
}

pub fn filter_rows(a: &Archive, needle: &str, exts: &str) -> (Vec<u32>, Option<String>) {
    let needle = needle.trim();
    let wanted: HashSet<String> = exts.split(',').map(|e| e.trim().trim_start_matches('.').to_lowercase()).filter(|e| !e.is_empty()).collect();
    let mut rows = if needle.is_empty() { a.named.clone() } else { a.search(needle, false, None).unwrap_or_default() };
    if !wanted.is_empty() {
        rows.retain(|&r| wanted.contains(&a.ext(r as usize)));
    }
    let native = if needle.is_empty() { None } else { Some(needle.replace('/', "\\")) };
    (rows, native)
}

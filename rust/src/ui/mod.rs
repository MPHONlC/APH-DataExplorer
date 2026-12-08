mod browse;
mod dialogs;
mod inspector;
mod pick;
mod queue;
mod setup;
pub mod theme;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::config;
use crate::engine::{self, WarmWine, WineBuild};
use crate::previews::{PreviewEvent, PreviewService};
use crate::settings::Settings;
use crate::tables::{self, Archive, ArchiveInfo, Kind};
use crate::tool::Tool;

pub use browse::Listing;
pub use dialogs::Dialogs;
pub use inspector::Inspector;
pub use queue::Queue;

#[cfg(test)]
pub fn inspector_hexdump(data: &[u8]) -> String {
    inspector::hexdump(data)
}

pub enum Event {
    Loaded(PathBuf, Arc<Archive>),
    LoadFailed(PathBuf, String),
    Status(String),
    Preview(PreviewEvent),
    Shown(u64, inspector::Shown),
    ToolsFound(Vec<PathBuf>, Vec<PathBuf>, bool),
    Picked(pick::Pick, Option<PathBuf>),
    Queue(queue::QueueEvent),
    Command(dialogs::CommandEvent),
}

#[derive(Clone)]
pub struct Bus {
    tx: Sender<Event>,
    ctx: egui::Context,
}

impl Bus {
    pub fn send(&self, ev: Event) {
        let _ = self.tx.send(ev);
        self.ctx.request_repaint();
    }
}

pub struct Slot {
    pub info: ArchiveInfo,
    pub archive: Option<Arc<Archive>>,
    pub error: Option<String>,
}

pub struct Install {
    pub path: PathBuf,
    pub label: String,
    pub slots: Vec<Slot>,
}

struct LoaderState {
    queue: VecDeque<ArchiveInfo>,
    tool: Tool,
}

struct Loader {
    shared: Arc<(Mutex<LoaderState>, Condvar)>,
}

impl Loader {
    fn new(tool: Tool, bus: Bus) -> Self {
        let shared = Arc::new((Mutex::new(LoaderState { queue: VecDeque::new(), tool }), Condvar::new()));
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("tables".into())
            .spawn(move || loop {
                let (info, tool) = {
                    let (lock, cv) = &*worker;
                    let Ok(mut s) = lock.lock() else { return };
                    while s.queue.is_empty() || s.tool.problem().is_some() {
                        s = match cv.wait(s) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    let info = s.queue.pop_front().expect("not empty");
                    (info, s.tool.clone())
                };
                bus.send(Event::Status(format!("Reading the file table of {}…", info.label())));
                match tables::load(&info, &tool, &mut |_| {}) {
                    Ok(a) => bus.send(Event::Loaded(info.mnf.clone(), Arc::new(a))),
                    Err(e) => bus.send(Event::LoadFailed(info.mnf.clone(), e)),
                }
            })
            .expect("tables thread");
        Loader { shared }
    }

    fn set_tool(&self, tool: Tool) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut s) = lock.lock() {
            s.tool = tool;
            cv.notify_one();
        }
    }

    fn clear(&self) {
        if let Ok(mut s) = self.shared.0.lock() {
            s.queue.clear();
        }
    }

    fn request(&self, info: &ArchiveInfo, front: bool) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut s) = lock.lock() {
            if let Some(at) = s.queue.iter().position(|q| q.mnf == info.mnf) {
                if front {
                    let item = s.queue.remove(at).expect("present");
                    s.queue.push_front(item);
                }
                return;
            }
            if front {
                s.queue.push_front(info.clone());
            } else {
                s.queue.push_back(info.clone());
            }
            cv.notify_one();
        }
    }
}

pub struct App {
    pub settings: Settings,
    pub pal: theme::Palette,
    bus: Bus,
    rx: Receiver<Event>,
    pub builds: Vec<WineBuild>,
    pub build: Option<WineBuild>,
    pub installs: Vec<Install>,
    pub install_idx: usize,
    pub cur: Option<(usize, usize)>,
    pub folder: Option<usize>,
    loader: Loader,
    pub previews: PreviewService,
    warm: WarmWine,
    pub searching_tools: bool,
    pub query: String,
    pub scope_all: bool,
    pub regex: bool,
    search_due: Option<Instant>,
    pub listing: Listing,
    pub banner: Option<String>,
    pub inspector: Inspector,
    pub queue: Queue,
    status: Option<(String, Instant, Duration)>,
    pub dialogs: Dialogs,
    pub reveal: bool,
    pub focus_search: bool,
    pub pickers: bool,
    window_size: Option<[f32; 2]>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = Settings::load();
        let pal = theme::palette(&settings.theme, &settings.accent);
        theme::apply(&cc.egui_ctx, &pal);
        theme::fonts(&cc.egui_ctx);
        let (tx, rx) = channel();
        let bus = Bus { tx, ctx: cc.egui_ctx.clone() };
        let builds = engine::find_wine_builds();
        let build = engine::pick_wine(&builds, &settings.tool_wine);
        let tool = Tool::new(settings.tool_dir.clone(), build.clone());
        let loader = Loader::new(tool, bus.clone());
        let emit_bus = bus.clone();
        let previews = PreviewService::new(
            settings.tool_dir.clone(),
            build.clone(),
            settings.extracted_roots(),
            settings.cache_mb * 1024 * 1024,
            Arc::new(move |e| emit_bus.send(Event::Preview(e))),
        );
        let paths: Vec<PathBuf> = settings.installs.iter().filter(|p| config::is_install(p)).cloned().collect();
        let paths = if paths.is_empty() { config::detect_installs() } else { paths };
        let inspector = Inspector::new(&settings);
        let queue = Queue::new(&settings);
        let window_size = settings.window_size;
        let mut app = App {
            settings,
            pal,
            bus,
            rx,
            builds,
            build,
            installs: Vec::new(),
            install_idx: 0,
            cur: None,
            folder: None,
            loader,
            previews,
            warm: WarmWine::new(),
            searching_tools: false,
            query: String::new(),
            scope_all: false,
            regex: false,
            search_due: None,
            listing: Listing::default(),
            banner: None,
            inspector,
            queue,
            status: None,
            dialogs: Dialogs::default(),
            reveal: false,
            focus_search: false,
            pickers: pick::available(),
            window_size,
        };
        app.set_installs(paths);
        app.refresh_setup();
        if engine::exe_problem(&app.settings.tool_dir).is_some() || !app.settings.tool_searched {
            app.find_tools(false);
        }
        app
    }

    pub fn bus(&self) -> Bus {
        self.bus.clone()
    }

    pub fn make_tool(&self) -> Tool {
        Tool::new(self.settings.tool_dir.clone(), self.build.clone())
    }

    pub fn set_status(&mut self, text: impl Into<String>, seconds: u64) {
        let text = text.into();
        if text.is_empty() {
            return;
        }
        self.status = Some((text, Instant::now(), Duration::from_secs(seconds)));
    }

    pub fn current_archive(&self) -> Option<Arc<Archive>> {
        let (i, j) = self.cur?;
        self.installs.get(i)?.slots.get(j)?.archive.clone()
    }

    pub fn current_slot(&self) -> Option<&Slot> {
        let (i, j) = self.cur?;
        self.installs.get(i)?.slots.get(j)
    }

    pub fn loaded_archives(&self) -> Vec<Arc<Archive>> {
        self.installs.iter().flat_map(|i| i.slots.iter()).filter_map(|s| s.archive.clone()).collect()
    }

    pub fn set_installs(&mut self, paths: Vec<PathBuf>) {
        self.loader.clear();
        let mut old: Vec<(PathBuf, Arc<Archive>)> = Vec::new();
        for inst in &self.installs {
            for s in &inst.slots {
                if let Some(a) = &s.archive {
                    old.push((s.info.mnf.clone(), a.clone()));
                }
            }
        }
        self.installs = paths
            .into_iter()
            .filter(|p| p.is_dir())
            .map(|p| {
                let slots = config::archives_in(&p)
                    .iter()
                    .map(|rel| {
                        let info = ArchiveInfo::new(&p, rel);
                        let archive = old.iter().find(|(m, _)| *m == info.mnf).map(|(_, a)| a.clone());
                        Slot { info, archive, error: None }
                    })
                    .collect();
                Install { label: config::install_label(&p), path: p, slots }
            })
            .collect();
        let mut order: Vec<&Slot> = self.installs.iter().flat_map(|i| i.slots.iter()).filter(|s| s.archive.is_none()).collect();
        order.sort_by_key(|s| s.info.rel != "game/client/game.mnf");
        for s in order {
            self.loader.request(&s.info, false);
        }
        self.cur = None;
        self.folder = None;
        self.listing = Listing::default();
        self.inspector.show_nothing();
        if !self.installs.is_empty() {
            self.choose_install(0);
        }
    }

    pub fn choose_install(&mut self, index: usize) {
        let Some(inst) = self.installs.get(index) else { return };
        self.install_idx = index;
        let j = inst.slots.iter().position(|s| s.info.rel == "depot/eso.mnf").unwrap_or(0);
        if !inst.slots.is_empty() {
            self.choose_archive(index, j);
        }
    }

    pub fn choose_archive(&mut self, i: usize, j: usize) {
        self.cur = Some((i, j));
        self.install_idx = i;
        let Some(slot) = self.installs.get(i).and_then(|inst| inst.slots.get(j)) else { return };
        match slot.archive.clone() {
            None => {
                let info = slot.info.clone();
                self.loader.request(&info, true);
                self.listing = Listing::default();
                self.folder = None;
                self.banner = Some(format!("Reading the file table of {}…", info.label()));
                self.inspector.show_nothing();
            }
            Some(a) => {
                let root = a.root();
                self.open_folder(root, false);
            }
        }
    }

    fn archive_loaded(&mut self, mnf: PathBuf, a: Arc<Archive>) {
        let mut label = String::new();
        let mut is_current = false;
        for (i, inst) in self.installs.iter_mut().enumerate() {
            for (j, s) in inst.slots.iter_mut().enumerate() {
                if s.info.mnf == mnf {
                    s.archive = Some(a.clone());
                    s.error = None;
                    label = s.info.label();
                    is_current = self.cur == Some((i, j));
                }
            }
        }
        if label.is_empty() {
            return;
        }
        if is_current {
            let (i, j) = self.cur.expect("current");
            self.choose_archive(i, j);
        }
        if !self.query.trim().is_empty() {
            self.run_search();
        }
        let pending = self.installs.iter().flat_map(|i| i.slots.iter()).filter(|s| s.archive.is_none() && s.error.is_none()).count();
        let mut text = format!("{label}: {} files", tables::thousands(a.n as u64));
        if pending > 0 {
            text.push_str(&format!("  ·  {pending} still loading"));
        }
        self.set_status(text, 6);
    }

    fn archive_failed(&mut self, mnf: PathBuf, err: String) {
        for inst in self.installs.iter_mut() {
            for s in inst.slots.iter_mut() {
                if s.info.mnf == mnf {
                    s.error = Some(err.clone());
                    let text = format!("{}: {err}", s.info.label());
                    self.status = Some((text, Instant::now(), Duration::from_secs(30)));
                }
            }
        }
        if self.current_slot().map(|s| s.info.mnf == mnf).unwrap_or(false) {
            self.banner = Some(err);
        }
    }

    pub fn open_folder(&mut self, f: usize, from_outline: bool) {
        let Some(a) = self.current_archive() else { return };
        if !self.query.is_empty() {
            self.query.clear();
            self.search_due = None;
        }
        self.folder = Some(f);
        self.listing.show_folder(&a, f);
        self.banner = None;
        self.inspector.show_folder(&a, f);
        if !from_outline {
            self.reveal = true;
        }
        self.previews.prefetch_folder(&a, f);
    }

    pub fn go_up(&mut self) {
        if !self.query.is_empty() {
            self.query.clear();
            self.run_search();
            return;
        }
        let (Some(a), Some(f)) = (self.current_archive(), self.folder) else { return };
        if let Some(parent) = a.folders[f].parent {
            self.open_folder(parent, false);
            if let Some(i) = self.listing.entries.iter().position(|e| *e == browse::Entry::Folder(f)) {
                self.listing.select_only(i);
                self.listing.scroll_to = Some(i);
            }
        }
    }

    pub fn activate(&mut self, i: usize) {
        match self.listing.entries.get(i).copied() {
            Some(browse::Entry::Folder(f)) => self.open_folder(f, false),
            Some(_) => self.inspect(i),
            None => {}
        }
    }

    pub fn inspect(&mut self, i: usize) {
        let Some(entry) = self.listing.entries.get(i).copied() else { return };
        if let browse::Entry::Folder(f) = entry {
            if let Some(a) = self.listing.archive.clone() {
                self.inspector.show_folder(&a, f);
            }
            return;
        }
        let Some((a, row)) = self.listing.file_of(entry) else { return };
        self.inspector.show_file(&a, row);
        let problem = self.make_tool().problem();
        if problem.is_some() && self.previews.lookup(&a, row).is_none() {
            self.inspector.failed(&a.info.key, row, problem.unwrap_or_default());
            return;
        }
        if let Some((files, source)) = self.previews.request(&a, row, false) {
            self.inspector.ready(&self.bus, &a.info.key, row, files, source);
        }
        let mut neighbours = Vec::new();
        for step in 1..=6 {
            if let Some(e) = self.listing.entries.get(i + step).copied() {
                if let Some((b, r)) = self.listing.file_of(e) {
                    if Arc::ptr_eq(&a, &b) {
                        neighbours.push(r as u32);
                    }
                }
            }
        }
        if !neighbours.is_empty() {
            self.previews.prefetch_rows(&a, neighbours);
        }
    }

    pub fn lang_csv(&mut self, a: &Arc<Archive>, row: usize) {
        self.inspector.message("Converting to CSV…");
        if let Some((files, source)) = self.previews.request(a, row, true) {
            self.inspector.ready(&self.bus, &a.info.key, row, files, source);
        }
    }

    pub fn search_changed(&mut self) {
        self.search_due = Some(Instant::now() + Duration::from_millis(220));
    }

    pub fn run_search(&mut self) {
        self.search_due = None;
        let q = self.query.trim().to_string();
        if q.is_empty() {
            if let (Some(f), Some(_)) = (self.folder, self.current_archive()) {
                self.open_folder(f, true);
            }
            return;
        }
        let archives: Vec<Arc<Archive>> = if self.scope_all { self.loaded_archives() } else { self.current_archive().into_iter().collect() };
        let start = Instant::now();
        let mut segments = Vec::new();
        for a in archives {
            match a.search(&q, self.regex, None) {
                Ok(rows) => segments.push((a, rows)),
                Err(err) => {
                    self.banner = Some(format!("That pattern does not work: {err}"));
                    return;
                }
            }
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        self.listing.show_hits(segments);
        let n = self.listing.entries.len();
        let where_ = if !self.scope_all {
            self.current_slot().map(|s| s.info.label()).unwrap_or_else(|| "this archive".into())
        } else {
            "every archive".into()
        };
        self.banner = Some(format!("{} results for “{q}” in {where_}  ·  {ms:.0} ms  ·  Backspace to go back", tables::thousands(n as u64)));
    }

    pub fn reveal_row(&mut self, a: &Arc<Archive>, row: usize) {
        let current = self.current_archive();
        if !current.map(|c| Arc::ptr_eq(&c, a)).unwrap_or(false) {
            let found = self.installs.iter().enumerate().find_map(|(i, inst)| {
                inst.slots.iter().position(|s| s.info.mnf == a.info.mnf).map(|j| (i, j))
            });
            if let Some((i, j)) = found {
                self.choose_archive(i, j);
            }
        }
        let f = a.folder_of(row);
        self.open_folder(f, false);
        if let Some(i) = self.listing.entries.iter().position(|e| *e == browse::Entry::File(row as u32)) {
            self.listing.select_only(i);
            self.listing.scroll_to = Some(i);
            self.inspect(i);
        }
    }

    pub fn pin_folder(&mut self, a: &Arc<Archive>, f: usize) {
        if a.folders[f].kind == Kind::Root {
            self.set_status("The archive itself is already one click away in the chips at the top.", 6);
            return;
        }
        let key = format!("{}::{}", a.info.mnf.display(), a.label_path(f));
        if self.settings.pins.contains(&key) {
            self.set_status(format!("{} is already pinned.", a.label_path(f)), 6);
            return;
        }
        self.settings.pins.push(key);
        self.settings.save();
    }

    pub fn open_pinned(&mut self, key: &str) {
        let Some((mnf, path)) = key.split_once("::") else { return };
        let found = self.installs.iter().enumerate().find_map(|(i, inst)| {
            inst.slots.iter().position(|s| s.info.mnf.to_string_lossy() == mnf).map(|j| (i, j))
        });
        let Some((i, j)) = found else { return };
        if self.cur != Some((i, j)) {
            self.choose_archive(i, j);
        }
        if let Some(a) = self.current_archive() {
            if let Some(f) = a.find_folder(path) {
                self.open_folder(f, false);
            }
        }
    }

    pub fn find_tools(&mut self, for_settings: bool) {
        if !for_settings {
            if self.searching_tools {
                return;
            }
            self.searching_tools = true;
            self.set_status("Looking for EsoExtractData and extracted game files…", 15);
        }
        let bus = self.bus.clone();
        std::thread::spawn(move || {
            let (exe, dumps) = config::find_tools(Duration::from_secs(10), 7);
            bus.send(Event::ToolsFound(exe, dumps, for_settings));
        });
    }

    fn tools_found(&mut self, exe_dirs: Vec<PathBuf>, dumps: Vec<PathBuf>) {
        self.searching_tools = false;
        self.settings.tool_searched = true;
        let mut found = Vec::new();
        if engine::exe_problem(&self.settings.tool_dir).is_some() {
            if let Some(best) = engine::best_tool_folder(&exe_dirs) {
                if engine::exe_problem(&best).is_none() {
                    found.push(format!("EsoExtractData in {}", best.display()));
                    self.settings.tool_dir = best;
                }
            }
        }
        let new: Vec<PathBuf> = dumps.into_iter().filter(|d| !self.settings.extracted.contains(d)).collect();
        if !new.is_empty() {
            found.push(format!("{} extracted folder(s)", new.len()));
            self.settings.extracted.extend(new);
        }
        self.settings.save();
        if found.is_empty() {
            self.set_status("Search finished; nothing new found.", 8);
        } else {
            self.set_status(format!("Found {}", found.join(" and ")), 8);
        }
        self.recheck(false);
    }

    pub fn recheck(&mut self, search: bool) {
        if search && engine::exe_problem(&self.settings.tool_dir).is_some() {
            self.find_tools(false);
        }
        self.builds = engine::find_wine_builds();
        self.build = engine::pick_wine(&self.builds, &self.settings.tool_wine);
        self.loader.set_tool(self.make_tool());
        self.previews.reconfigure(
            self.settings.tool_dir.clone(),
            self.build.clone(),
            self.settings.extracted_roots(),
            self.settings.cache_mb * 1024 * 1024,
        );
        self.refresh_setup();
    }

    pub fn ready(&self) -> bool {
        self.make_tool().problem().is_none() && !self.installs.is_empty()
    }

    pub fn refresh_setup(&mut self) {
        let ready = self.ready();
        if ready {
            self.warm.start(self.build.as_ref());
            let mut retry = Vec::new();
            for inst in self.installs.iter_mut() {
                for s in inst.slots.iter_mut() {
                    if s.error.is_some() {
                        s.error = None;
                        retry.push(s.info.clone());
                    }
                }
            }
            for info in retry {
                if self.current_slot().is_some_and(|s| s.info.mnf == info.mnf) {
                    self.banner = Some(format!("Reading the file table of {}…", info.label()));
                }
                self.loader.request(&info, false);
            }
        }
    }

    pub fn engine_label(&self) -> String {
        match &self.build {
            Some(b) => format!("Engine: EsoExtractData via {}", b.label),
            None => "Engine: Wine or Proton missing".into(),
        }
    }

    pub fn set_theme(&mut self, ctx: &egui::Context, ground: Option<&str>, accent: Option<&str>) {
        if let Some(g) = ground {
            self.settings.theme = g.into();
        }
        if let Some(a) = accent {
            self.settings.accent = a.into();
        }
        self.settings.save();
        self.pal = theme::palette(&self.settings.theme, &self.settings.accent);
        theme::apply(ctx, &self.pal);
        let accent = theme::icon_accent(&self.settings.accent);
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(egui::IconData {
            rgba: crate::icon::draw(128, accent),
            width: 128,
            height: 128,
        }))));
    }

    pub fn engine_missing(&mut self) -> bool {
        if let Some(problem) = self.make_tool().problem() {
            self.dialogs.info("Engine", format!("{problem}.\n\nOpen Menu > Settings, or see the setup page."));
            return true;
        }
        false
    }

    pub fn open_path(path: &Path) {
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        let _ = engine::spawn_reaped(&mut cmd);
    }

    pub fn reload_tables(&mut self) {
        let _ = std::fs::remove_dir_all(config::cache_dir().join("tables-rs"));
        engine::forget_unnamed();
        for inst in self.installs.iter_mut() {
            for s in inst.slots.iter_mut() {
                s.archive = None;
                s.error = None;
            }
        }
        let paths = self.installs.iter().map(|i| i.path.clone()).collect();
        self.set_installs(paths);
    }

    fn handle(&mut self, ev: Event) {
        match ev {
            Event::Loaded(mnf, a) => self.archive_loaded(mnf, a),
            Event::LoadFailed(mnf, e) => self.archive_failed(mnf, e),
            Event::Status(text) => self.set_status(text, 6),
            Event::Preview(PreviewEvent::Ready { key, row, files, source }) => {
                let bus = self.bus.clone();
                self.inspector.ready(&bus, &key, row, files, source);
            }
            Event::Preview(PreviewEvent::Failed { key, row, message }) => self.inspector.failed(&key, row, message),
            Event::Preview(PreviewEvent::Status(text)) => self.set_status(text, 6),
            Event::Shown(generation, shown) => {
                let ctx = self.bus.ctx.clone();
                self.inspector.shown(&ctx, generation, shown);
            }
            Event::ToolsFound(exe, dumps, true) => dialogs::settings_tools_found(self, exe, dumps),
            Event::ToolsFound(exe, dumps, false) => self.tools_found(exe, dumps),
            Event::Picked(which, path) => pick::apply(self, which, path),
            Event::Queue(q) => queue::handle(self, q),
            Event::Command(c) => self.dialogs.command_event(c),
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.wants_keyboard_input();
        let (find, toggle, back, enter, up, down) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::F),
                i.modifiers.command && i.key_pressed(egui::Key::E),
                i.key_pressed(egui::Key::Backspace),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
            )
        });
        if find {
            self.focus_search = true;
        }
        if toggle {
            self.queue.open = !self.queue.open;
        }
        if typing || self.dialogs.any_open() || !self.ready() {
            return;
        }
        if back {
            self.go_up();
        }
        if enter {
            if let Some(i) = self.listing.current {
                self.activate(i);
            }
        }
        if up || down {
            let n = self.listing.entries.len();
            if n > 0 {
                let i = match self.listing.current {
                    Some(c) if up => c.saturating_sub(1),
                    Some(c) => (c + 1).min(n - 1),
                    None => 0,
                };
                self.listing.select_only(i);
                self.listing.scroll_to = Some(i);
                self.inspect(i);
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(ev) = self.rx.try_recv() {
            self.handle(ev);
        }
        if let Some(due) = self.search_due {
            let now = Instant::now();
            if now >= due {
                self.run_search();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
        if let Some((_, at, keep)) = &self.status {
            let left = keep.saturating_sub(at.elapsed());
            if left.is_zero() {
                self.status = None;
            } else {
                ctx.request_repaint_after(left);
            }
        }
        self.keys(ctx);
        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
            self.window_size = Some([rect.width(), rect.height()]);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.settings.window_size = self.window_size;
            self.settings.save();
            self.queue.cancel_all();
            self.previews.stop();
            self.inspector.player.clear();
            self.warm.stop();
        }

        browse::header(self, ctx);
        browse::strip(self, ctx);
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some((text, _, _)) = &self.status {
                    ui.add(egui::Label::new(egui::RichText::new(text).color(self.pal.dim)).truncate());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(self.engine_label()).color(self.pal.dim));
                });
            });
        });
        queue::panel(self, ctx);
        if self.ready() {
            browse::folders(self, ctx);
            inspector::panel(self, ctx);
            egui::CentralPanel::default().frame(egui::Frame::central_panel(&ctx.style()).fill(self.pal.ground)).show(ctx, |ui| {
                browse::crumbs(self, ui);
                browse::listing(self, ui);
            });
        } else {
            egui::CentralPanel::default().frame(egui::Frame::central_panel(&ctx.style()).fill(self.pal.ground)).show(ctx, |ui| {
                setup::page(self, ui);
            });
        }
        dialogs::show(self, ctx);
        if self.inspector.player.playing() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
}

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Align, Color32, Layout, RichText, TextureHandle, TextureOptions};

use super::{pick, App, Bus, Event};
use crate::audio::{self, Player, Sink};
use crate::images;
use crate::settings::Settings;
use crate::tables::{exact_size, human_size, thousands, Archive, Kind};

const IMAGE_EXT: [&str; 7] = ["dds", "png", "jpg", "jpeg", "tga", "bmp", "gif"];
const TEXT_EXT: [&str; 25] = [
    "lua", "xml", "txt", "lst", "csv", "ini", "json", "fx", "hlsl", "ffx", "fxh", "html", "htm", "cfg", "md", "tsv", "srt", "addon",
    "zosft_txt", "glsl", "vert", "frag", "yaml", "yml", "log",
];
const AUDIO_EXT: [&str; 3] = ["wav", "ogg", "mp3"];
const MAX_TEXT: usize = 2 * 1024 * 1024;
const EDIT_LIMIT: usize = 256 * 1024;

pub enum Shown {
    Image { decoded: images::Decoded, caption: String, open: PathBuf },
    Text { text: String, caption: String, open: PathBuf },
    Audio { path: PathBuf, pcm: Result<audio::Pcm, String>, caption: String },
    Message(String, Option<PathBuf>),
}

enum View {
    Message(String),
    Image { tex: TextureHandle, w: u32, h: u32 },
    Text { text: String, lines: Vec<String> },
    Audio { title: String },
    Folder(String),
}

#[derive(Clone)]
enum Subject {
    Nothing,
    Folder(Arc<Archive>, usize),
    File(Arc<Archive>, usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Queue,
    Extract,
    Open,
    Save,
    Copy,
    Lang,
    Pin,
}

pub struct Inspector {
    subject: Subject,
    view: View,
    title: String,
    caption: String,
    badge: String,
    pending_badge: String,
    open_path: Option<PathBuf>,
    decoded: Option<images::Decoded>,
    generation: u64,
    pub player: Player,
    sinks: Vec<Sink>,
    default_sink: Option<String>,
    sinks_at: Option<Instant>,
    audio_note: String,
    seek_drag: Option<f64>,
    checker: Option<TextureHandle>,
    props: Vec<(String, String)>,
    buttons: Vec<Btn>,
}

fn ext_of(path: &Path) -> String {
    let base = path.file_name().map(|b| b.to_string_lossy().to_string()).unwrap_or_default();
    if base.contains('.') {
        base.rsplit('.').next().unwrap_or("").to_lowercase()
    } else {
        String::new()
    }
}

fn looks_like_text(data: &[u8]) -> bool {
    let sample = &data[..data.len().min(4096)];
    if sample.is_empty() {
        return true;
    }
    if sample.contains(&0) {
        return false;
    }
    std::str::from_utf8(sample).is_ok()
}

pub fn hexdump(data: &[u8]) -> String {
    let mut lines = Vec::new();
    for (i, chunk) in data.chunks(16).enumerate() {
        let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02x}")).collect();
        let text: String = chunk.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '.' }).collect();
        lines.push(format!("{:08x}  {:<47}  {text}", i * 16, hex.join(" ")));
    }
    lines.join("\n")
}

fn image_caption(d: &images::Decoded, size: u64, label: &str) -> String {
    format!("{} × {}  ·  {label}  ·  {}", d.width, d.height, human_size(size))
}

pub fn build(paths: Vec<PathBuf>) -> Shown {
    let Some(path) = paths.first().cloned() else {
        return Shown::Message("EsoExtractData did not write this file.".into(), None);
    };
    let audio_file = paths.iter().find(|p| AUDIO_EXT.contains(&ext_of(p).as_str())).cloned();
    let ext = ext_of(&path);
    let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if IMAGE_EXT.contains(&ext.as_str()) {
        return match images::decode_path(&path) {
            Ok(d) => {
                let caption = image_caption(&d, size, &d.format.clone());
                Shown::Image { decoded: d, caption, open: path }
            }
            Err(e) => Shown::Message(format!("Could not decode this image: {e}"), Some(path)),
        };
    }
    if let Some(a) = audio_file {
        let asize = fs::metadata(&a).map(|m| m.len()).unwrap_or(0);
        let caption = format!("{}  ·  {}", ext_of(&a).to_uppercase(), human_size(asize));
        let pcm = audio::decode(&a);
        return Shown::Audio { path: a, pcm, caption };
    }
    let mut head = Vec::new();
    if let Ok(f) = fs::File::open(&path) {
        let _ = f.take(MAX_TEXT as u64).read_to_end(&mut head);
    }
    if ext == "xv4" || head.starts_with(b"xV4") {
        let bytes = fs::read(&path).unwrap_or_default();
        match images::decode_xv4(&bytes) {
            Some(Ok(d)) => {
                let caption = image_caption(&d, size, &d.format.clone());
                return Shown::Image { decoded: d, caption, open: path };
            }
            Some(Err(e)) => return Shown::Message(format!("Could not decode this texture: {e}"), Some(path)),
            None => {}
        }
    }
    if ext == "gr2" {
        let text = format!(
            "Granny 3D model (.gr2).\n\nGranny is a closed format with no open-source reader, so models cannot be shown here. Extract it \
             and open it with a tool that has a Granny importer.\n\nFirst 4 kB as hex:\n\n{}",
            hexdump(&head[..head.len().min(4096)])
        );
        return Shown::Text { text, caption: format!("GR2  ·  {}", human_size(size)), open: path };
    }
    if TEXT_EXT.contains(&ext.as_str()) || looks_like_text(&head) {
        let mut text = String::from_utf8_lossy(&head).to_string();
        if head.len() == MAX_TEXT {
            text.push_str("\n\n… (first 2 MB only)");
        }
        let kind = if ext.is_empty() { "Text".to_string() } else { ext.to_uppercase() };
        return Shown::Text { text, caption: format!("{kind}  ·  {}", human_size(size)), open: path };
    }
    let mut text = hexdump(&head[..head.len().min(4096)]);
    if size > 4096 {
        text.push_str("\n…");
    }
    let kind = if ext.is_empty() { "Binary".to_string() } else { ext.to_uppercase() };
    Shown::Text { text, caption: format!("{kind}  ·  {}  ·  first 4 kB as hex", human_size(size)), open: path }
}

impl Inspector {
    pub fn new(settings: &Settings) -> Self {
        let mut i = Inspector {
            subject: Subject::Nothing,
            view: View::Message(String::new()),
            title: String::new(),
            caption: String::new(),
            badge: String::new(),
            pending_badge: String::new(),
            open_path: None,
            decoded: None,
            generation: 0,
            player: Player::new(settings.audio_volume, settings.audio_device.clone()),
            sinks: Vec::new(),
            default_sink: None,
            sinks_at: None,
            audio_note: String::new(),
            seek_drag: None,
            checker: None,
            props: Vec::new(),
            buttons: Vec::new(),
        };
        i.show_nothing();
        i
    }

    fn reset(&mut self) {
        self.generation += 1;
        self.player.clear();
        self.decoded = None;
        self.open_path = None;
        self.caption.clear();
        self.badge.clear();
        self.pending_badge.clear();
        self.audio_note.clear();
        self.seek_drag = None;
    }

    pub fn message(&mut self, text: &str) {
        self.reset();
        self.view = View::Message(text.into());
    }

    pub fn show_nothing(&mut self) {
        self.reset();
        self.subject = Subject::Nothing;
        self.title = "Nothing selected".into();
        self.view = View::Message(
            "Pick a folder or a file.\n\nDouble-click a folder to open it, press Backspace to go up.\nAdd folders, files or search results to \
             the queue below, then extract them together."
                .into(),
        );
        self.props.clear();
        self.buttons.clear();
    }

    pub fn show_folder(&mut self, a: &Arc<Archive>, f: usize) {
        self.reset();
        self.subject = Subject::Folder(a.clone(), f);
        let (files, folders, size, zsize) = a.stats(f);
        self.title = if a.folders[f].parent.is_some() { a.label_path(f) } else { a.info.label() };
        self.badge = "folder".into();
        let mut counts: HashMap<String, u64> = HashMap::new();
        if files <= 200_000 {
            for row in a.rows_below(f) {
                let e = a.ext(row as usize);
                *counts.entry(if e.is_empty() { "unnamed".into() } else { e }).or_default() += 1;
            }
        }
        let mut top: Vec<(String, u64)> = counts.into_iter().collect();
        top.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
        top.truncate(10);
        let mut lines = vec![
            format!("{} files in {} folders", thousands(files), thousands(folders)),
            format!("{} unpacked, {} packed", human_size(size), human_size(zsize)),
            String::new(),
        ];
        let width = top.iter().map(|(e, _)| e.chars().count()).max().unwrap_or(4);
        let biggest = top.first().map(|t| t.1).unwrap_or(1).max(1);
        for (e, n) in &top {
            let bar = "█".repeat(((24.0 * *n as f64 / biggest as f64).round() as usize).max(1));
            lines.push(format!("{e:<width$}  {bar} {}", thousands(*n)));
        }
        self.view = View::Folder(lines.join("\n"));
        self.props = vec![("archive".into(), a.info.mnf.display().to_string()), ("path".into(), a.label_path(f))];
        self.buttons = vec![Btn::Queue, Btn::Extract, Btn::Copy, Btn::Pin];
    }

    pub fn show_file(&mut self, a: &Arc<Archive>, row: usize) {
        self.reset();
        self.subject = Subject::File(a.clone(), row);
        self.title = if a.name(row).is_some() { a.base_name(row) } else { format!("#{row:06}") };
        self.badge = "loading".into();
        self.view = View::Message("Loading…".into());
        self.props = vec![
            ("path".into(), a.path(row)),
            ("archive".into(), a.info.mnf.display().to_string()),
            ("file index".into(), format!("{}  ·  row {row}  ·  {}", a.fidx[row], a.dat_name(a.arch[row]))),
            ("size".into(), format!("{}  ·  packed {}", exact_size(a.size[row] as u64), human_size(a.zsize[row] as u64))),
        ];
        self.buttons = vec![Btn::Queue, Btn::Extract, Btn::Copy];
        if a.ext(row) == "lang" {
            self.buttons.push(Btn::Lang);
        }
    }

    fn is_current(&self, key: &str, row: usize) -> bool {
        matches!(&self.subject, Subject::File(a, r) if a.info.key == key && *r == row)
    }

    pub fn ready(&mut self, bus: &Bus, key: &str, row: usize, files: Vec<PathBuf>, source: String) {
        if !self.is_current(key, row) {
            return;
        }
        self.generation += 1;
        self.player.clear();
        self.pending_badge = match source.as_str() {
            "extracted" => "from your extracted files".into(),
            "cache" => "from the preview cache".into(),
            other => other.into(),
        };
        let generation = self.generation;
        let bus = bus.clone();
        std::thread::spawn(move || {
            let shown = build(files);
            bus.send(Event::Shown(generation, shown));
        });
    }

    pub fn failed(&mut self, key: &str, row: usize, message: String) {
        if self.is_current(key, row) {
            self.generation += 1;
            self.view = View::Message(message);
            self.badge.clear();
        }
    }

    pub fn shown(&mut self, ctx: &egui::Context, generation: u64, shown: Shown) {
        if generation != self.generation {
            return;
        }
        self.badge = std::mem::take(&mut self.pending_badge);
        self.decoded = None;
        match shown {
            Shown::Message(text, open) => {
                self.view = View::Message(text);
                self.open_path = open;
                self.caption.clear();
            }
            Shown::Text { text, caption, open } => {
                let lines = if text.len() > EDIT_LIMIT { text.lines().map(str::to_string).collect() } else { Vec::new() };
                self.view = View::Text { text, lines };
                self.caption = caption;
                self.open_path = Some(open);
            }
            Shown::Image { decoded, caption, open } => {
                let max = ctx.input(|i| i.max_texture_side) as u32;
                let (w, h) = (decoded.width, decoded.height);
                let image = if w > max || h > max {
                    let scale = max as f32 / w.max(h) as f32;
                    let nw = ((w as f32 * scale) as u32).max(1);
                    let nh = ((h as f32 * scale) as u32).max(1);
                    let src = image::RgbaImage::from_raw(w, h, decoded.rgba.clone()).unwrap_or_default();
                    let small = image::imageops::resize(&src, nw, nh, image::imageops::FilterType::Triangle);
                    egui::ColorImage::from_rgba_unmultiplied([nw as usize, nh as usize], small.as_raw())
                } else {
                    egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &decoded.rgba)
                };
                let options = if w.max(h) <= 64 { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
                let tex = ctx.load_texture("preview", image, options);
                self.view = View::Image { tex, w, h };
                self.caption = caption;
                self.open_path = Some(open);
                self.decoded = Some(decoded);
            }
            Shown::Audio { path, pcm, caption } => {
                let title = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                match pcm {
                    Ok(p) => self.player.set(path.clone(), p),
                    Err(e) => {
                        self.player.clear();
                        self.audio_note = format!("This sound could not be played: {e}");
                    }
                }
                if !audio::has_player() {
                    self.audio_note = "No PipeWire, PulseAudio or ALSA player was found, so sounds open in your default player instead.".into();
                }
                self.view = View::Audio { title };
                self.caption = caption;
                self.open_path = Some(path);
            }
        }
        let has_image = self.decoded.is_some();
        let has_open = self.open_path.is_some();
        self.buttons.retain(|b| !matches!(b, Btn::Open | Btn::Save));
        let at = self.buttons.iter().position(|b| *b == Btn::Copy).unwrap_or(self.buttons.len());
        let mut extra = Vec::new();
        if has_open {
            extra.push(Btn::Open);
        }
        if has_image {
            extra.push(Btn::Save);
        }
        for (k, b) in extra.into_iter().enumerate() {
            self.buttons.insert(at + k, b);
        }
    }

    pub fn save_image(&self, path: &Path) -> Result<(), String> {
        let d = self.decoded.as_ref().ok_or("no image is shown")?;
        images::save_png(d, path)
    }

    fn refresh_sinks(&mut self) {
        if self.sinks_at.map(|t| t.elapsed().as_secs() < 2).unwrap_or(false) {
            return;
        }
        self.sinks = audio::sinks();
        self.default_sink = audio::default_sink();
        self.sinks_at = Some(Instant::now());
    }
}

fn checker(ctx: &egui::Context, slot: &mut Option<TextureHandle>) -> TextureHandle {
    if let Some(t) = slot {
        return t.clone();
    }
    let a = Color32::from_rgb(0x3a, 0x3a, 0x3a);
    let b = Color32::from_rgb(0x2c, 0x2c, 0x2c);
    let mut pixels = Vec::with_capacity(16 * 16);
    for y in 0..16 {
        for x in 0..16 {
            pixels.push(if (x < 8) == (y < 8) { b } else { a });
        }
    }
    let img = egui::ColorImage { size: [16, 16], pixels };
    let options = TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..TextureOptions::NEAREST };
    let t = ctx.load_texture("checker", img, options);
    *slot = Some(t.clone());
    t
}

enum Act {
    Queue,
    Extract,
    Open,
    Save,
    Copy,
    Lang,
    Pin,
}

pub fn panel(app: &mut App, ctx: &egui::Context) {
    let pal = app.pal;
    let mut act = None;
    egui::SidePanel::right("inspector")
        .resizable(true)
        .default_width(540.0)
        .width_range(300.0..=1100.0)
        .frame(egui::Frame::none().fill(pal.panel).inner_margin(egui::Margin::symmetric(14.0, 12.0)).stroke(egui::Stroke::new(1.0_f32, pal.line)))
        .show(ctx, |ui| {
            let ins = &mut app.inspector;
            egui::TopBottomPanel::top("insp_head").frame(egui::Frame::none().inner_margin(egui::Margin { bottom: 8.0, ..Default::default() })).show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        super::theme::badge(ui, &pal, &ins.badge);
                        ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                            ui.add(egui::Label::new(RichText::new(&ins.title).strong().size(17.0)).wrap());
                        });
                    });
                });
            });
            egui::TopBottomPanel::bottom("insp_foot").frame(egui::Frame::none().inner_margin(egui::Margin { top: 8.0, ..Default::default() })).show_inside(ui, |ui| {
                if !ins.caption.is_empty() {
                    ui.label(RichText::new(&ins.caption).color(pal.dim));
                    ui.add_space(4.0);
                }
                egui::Grid::new("props").num_columns(2).spacing([12.0, 3.0]).show(ui, |ui| {
                    for (k, v) in &ins.props {
                        ui.label(RichText::new(k).color(pal.dim));
                        ui.add(egui::Label::new(RichText::new(v).monospace()).selectable(true).wrap());
                        ui.end_row();
                    }
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    for b in ins.buttons.clone() {
                        let clicked = match b {
                            Btn::Queue => ui.add(super::theme::accent_button(&pal, "Add to queue")).clicked(),
                            Btn::Extract => ui.button("Extract now…").clicked(),
                            Btn::Open => ui.button("Open").clicked(),
                            Btn::Save => ui.button("Save image…").clicked(),
                            Btn::Copy => ui.button("Copy path").clicked(),
                            Btn::Lang => ui.button("LANG → CSV").clicked(),
                            Btn::Pin => ui.button("Pin folder").clicked(),
                        };
                        if clicked {
                            act = Some(match b {
                                Btn::Queue => Act::Queue,
                                Btn::Extract => Act::Extract,
                                Btn::Open => Act::Open,
                                Btn::Save => Act::Save,
                                Btn::Copy => Act::Copy,
                                Btn::Lang => Act::Lang,
                                Btn::Pin => Act::Pin,
                            });
                        }
                    }
                });
            });
            egui::CentralPanel::default().frame(egui::Frame::none().fill(pal.ground).rounding(6.0)).show_inside(ui, |ui| {
                preview(ui, ins, &mut app.settings, &pal);
            });
        });
    if let Some(a) = act {
        apply(app, a);
    }
}

fn preview(ui: &mut egui::Ui, ins: &mut Inspector, settings: &mut Settings, pal: &super::theme::Palette) {
    let rect = ui.available_rect_before_wrap();
    match &ins.view {
        View::Message(text) => {
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect.shrink(16.0)), |ui| {
                ui.centered_and_justified(|ui| {
                    ui.add(egui::Label::new(RichText::new(text).color(pal.dim).size(13.0)).wrap());
                });
            });
        }
        View::Image { tex, w, h } => {
            let avail = rect.shrink(16.0);
            let (w, h) = (*w as f32, *h as f32);
            let scale = (avail.width() / w).min(avail.height() / h).min(4.0).max(0.01);
            let size = egui::vec2((w * scale).max(1.0), (h * scale).max(1.0));
            let at = egui::Rect::from_center_size(rect.center(), size);
            let tile = checker(ui.ctx(), &mut ins.checker);
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(size.x / 16.0, size.y / 16.0));
            let painter = ui.painter_at(rect);
            painter.image(tile.id(), at, uv, Color32::WHITE);
            painter.image(tex.id(), at, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            ui.allocate_rect(rect, egui::Sense::hover());
        }
        View::Text { text, lines } => {
            if lines.is_empty() {
                egui::ScrollArea::both().id_salt("preview_text").auto_shrink([false, false]).show(ui, |ui| {
                    let mut view: &str = text.as_str();
                    ui.add(egui::TextEdit::multiline(&mut view).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).frame(false));
                });
            } else {
                let h = ui.text_style_height(&egui::TextStyle::Monospace);
                egui::ScrollArea::both().id_salt("preview_lines").auto_shrink([false, false]).show_rows(ui, h, lines.len(), |ui, range| {
                    for line in &lines[range] {
                        ui.add(egui::Label::new(RichText::new(line).monospace()).extend());
                    }
                });
            }
        }
        View::Folder(text) => {
            egui::ScrollArea::both().id_salt("preview_folder").auto_shrink([false, false]).show(ui, |ui| {
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(text).monospace()).extend());
            });
        }
        View::Audio { title } => {
            let title = title.clone();
            audio_panel(ui, ins, settings, pal, &title);
        }
    }
}

fn audio_panel(ui: &mut egui::Ui, ins: &mut Inspector, settings: &mut Settings, pal: &super::theme::Palette, title: &str) {
    ui.add_space((ui.available_height() / 2.0 - 90.0).max(8.0));
    ui.vertical_centered(|ui| {
        ui.add(egui::Label::new(RichText::new(title).strong().size(15.0)).wrap());
    });
    ui.add_space(10.0);
    let loaded = ins.player.loaded();
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        if loaded {
            let playing = ins.player.playing();
            let label = if playing { "Pause" } else { "Play" };
            if ui.add_sized([90.0, 26.0], super::theme::accent_button(pal, label)).clicked() {
                if playing {
                    ins.player.pause();
                } else {
                    ins.player.device = settings.audio_device.clone();
                    ins.player.play();
                }
            }
        } else if let Some(path) = ins.open_path.clone() {
            if ui.add_sized([90.0, 26.0], super::theme::accent_button(pal, "Play")).clicked() {
                App::open_path(&path);
            }
        }
        let dur = ins.player.duration();
        let mut pos = ins.seek_drag.unwrap_or_else(|| ins.player.position());
        let time = format!("{} / {}", audio::fmt_time(pos), audio::fmt_time(dur));
        let width = (ui.available_width() - 110.0).max(80.0);
        ui.spacing_mut().slider_width = width;
        let r = ui.add_enabled(loaded, egui::Slider::new(&mut pos, 0.0..=dur.max(0.001)).show_value(false));
        if r.dragged() {
            ins.seek_drag = Some(pos);
        }
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            ins.seek_drag = None;
            ins.player.seek(pos);
        }
        ui.label(RichText::new(time).color(pal.dim).monospace());
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label("Output");
        let current = if settings.audio_device.is_empty() {
            let def = ins.default_sink.clone().unwrap_or_default();
            let desc = ins.sinks.iter().find(|s| s.name == def).map(|s| s.description.clone()).unwrap_or(def);
            if desc.is_empty() {
                "System default".to_string()
            } else {
                format!("System default ({desc})")
            }
        } else {
            ins.sinks.iter().find(|s| s.name == settings.audio_device).map(|s| s.description.clone()).unwrap_or_else(|| settings.audio_device.clone())
        };
        let mut picked: Option<String> = None;
        if ins.sinks_at.is_none() {
            ins.refresh_sinks();
        }
        egui::ComboBox::from_id_salt("audio_out").selected_text(current).width((ui.available_width() - 200.0).max(120.0)).show_ui(ui, |ui| {
            ins.refresh_sinks();
            let def = ins.default_sink.clone().unwrap_or_default();
            let desc = ins.sinks.iter().find(|s| s.name == def).map(|s| s.description.clone()).unwrap_or(def);
            let label = if desc.is_empty() { "System default".to_string() } else { format!("System default ({desc})") };
            if ui.selectable_label(settings.audio_device.is_empty(), label).clicked() {
                picked = Some(String::new());
            }
            for s in &ins.sinks {
                if ui.selectable_label(settings.audio_device == s.name, &s.description).clicked() {
                    picked = Some(s.name.clone());
                }
            }
        });
        if let Some(name) = picked {
            settings.audio_device = name.clone();
            settings.save();
            ins.player.device = name;
            if ins.player.playing() {
                ins.player.pause();
                ins.player.play();
            }
        }
        ui.add_space(10.0);
        ui.label("Volume");
        let mut v = settings.audio_volume;
        ui.spacing_mut().slider_width = 120.0;
        let r = ui.add(egui::Slider::new(&mut v, 0..=100).show_value(false)).on_hover_text("Volume");
        if r.changed() {
            settings.audio_volume = v;
            ins.player.set_volume(v);
        }
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            settings.save();
        }
    });
    let note = ins.player.error().unwrap_or_else(|| ins.audio_note.clone());
    if !note.is_empty() {
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            ui.add(egui::Label::new(RichText::new(note).color(pal.dim)).wrap());
        });
    }
}

fn apply(app: &mut App, act: Act) {
    let subject = app.inspector.subject.clone();
    match act {
        Act::Queue => add_subject(app, &subject),
        Act::Extract => {
            app.queue.clear();
            add_subject(app, &subject);
            super::queue::start(app);
        }
        Act::Open => {
            if let Some(p) = &app.inspector.open_path {
                App::open_path(p);
            }
        }
        Act::Save => {
            if let Subject::File(a, row) = &subject {
                let base = if a.name(*row).is_some() {
                    let b = a.base_name(*row);
                    b.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or(b)
                } else {
                    format!("{row:06}")
                };
                let start = crate::config::home().join(format!("{base}.png"));
                pick::spawn(app.bus(), pick::Pick::SaveImage, "Save image", &start.to_string_lossy());
            }
        }
        Act::Copy => {
            let text = match &subject {
                Subject::Folder(a, f) => a.label_path(*f),
                Subject::File(a, r) => a.path(*r),
                Subject::Nothing => String::new(),
            };
            if !text.is_empty() {
                app.bus.ctx.copy_text(text);
            }
        }
        Act::Lang => {
            if let Subject::File(a, r) = &subject {
                app.lang_csv(a, *r);
            }
        }
        Act::Pin => {
            if let Subject::Folder(a, f) = &subject {
                app.pin_folder(a, *f);
            }
        }
    }
}

fn add_subject(app: &mut App, subject: &Subject) {
    match subject {
        Subject::Folder(a, f) => {
            let label = if a.folders[*f].kind == Kind::Root { a.info.label() } else { a.label_path(*f) };
            app.queue.add(a, a.rows_below(*f), label, Some(*f), None);
        }
        Subject::File(a, r) => {
            app.queue.add(a, vec![*r as u32], a.path(*r), Some(a.folder_of(*r)), None);
        }
        Subject::Nothing => {}
    }
}

use eframe::egui::{self, RichText};

use super::{pick, App};
use crate::engine::{self, ExeProblem};

const OK: &str = "✔ ";
const MISSING: &str = "✖ ";

pub fn page(app: &mut App, ui: &mut egui::Ui) {
    let pal = app.pal;
    let mut choose_exe = false;
    let mut add_game = false;
    let mut again = false;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::none().inner_margin(egui::Margin::symmetric(40.0, 30.0)).show(ui, |ui| {
            ui.set_max_width(900.0);
            ui.label(RichText::new("Before browsing").color(pal.accent).strong().size(22.0));
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    "This app reads the game's archives through UESP's EsoExtractData, a Windows program that runs under Wine or \
                     Steam's Proton. Nothing here is bundled with the app; set up what is missing below.",
                )
                .wrap(),
            );
            ui.add_space(14.0);

            super::theme::card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match &app.build {
                    Some(b) => {
                        ui.label(RichText::new(format!("{OK}Wine or Proton")).strong().size(15.0));
                        let others: Vec<String> = app.builds.iter().filter(|x| *x != b).map(|x| x.label.clone()).collect();
                        let mut text = format!("Using {} ({}).", b.label, b.wine.display());
                        if !others.is_empty() {
                            text.push_str(&format!(" Also found: {}.", others.join(", ")));
                        }
                        ui.add(egui::Label::new(text).selectable(true).wrap());
                    }
                    None => {
                        ui.label(RichText::new(format!("{MISSING}Wine or Proton")).strong().size(15.0));
                        ui.add(
                            egui::Label::new(
                                "Neither Wine nor a Proton build was found. Install one of them, then press Check again:\n  Arch / CachyOS / \
                                 Manjaro:  sudo pacman -S wine\n  Debian / Ubuntu / Mint:  sudo apt install wine\n  Fedora:  sudo dnf install \
                                 wine\n  openSUSE:  sudo zypper install wine\nOr install any Proton version from Steam (Library > Tools); the \
                                 app finds it on its own.",
                            )
                            .selectable(true)
                            .wrap(),
                        );
                    }
                }
            });
            ui.add_space(10.0);

            super::theme::card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let dir = &app.settings.tool_dir;
                match engine::exe_problem(dir) {
                    None => {
                        ui.label(RichText::new(format!("{OK}EsoExtractData")).strong().size(15.0));
                        ui.add(egui::Label::new(format!("Found in {}.", dir.display())).selectable(true).wrap());
                    }
                    Some(_) if app.searching_tools => {
                        ui.label(RichText::new("… EsoExtractData").strong().size(15.0));
                        ui.add(
                            egui::Label::new(
                                "Looking through your home folder and your other drives for EsoExtractData.exe. This takes up to ten seconds.",
                            )
                            .wrap(),
                        );
                    }
                    Some(problem) => {
                        ui.label(RichText::new(format!("{MISSING}EsoExtractData")).strong().size(15.0));
                        let mut text = "Download EsoExtractData from UESP, unpack the whole zip into a folder (EsoExtractData.exe needs the DLLs \
                                        next to it, oo2core_8_win64.dll among them), and choose that folder here."
                            .to_string();
                        if problem != ExeProblem::MissingFolder || !dir.as_os_str().is_empty() {
                            text.push_str(&format!("\nNow set to: {}", dir.display()));
                        }
                        ui.add(egui::Label::new(text).selectable(true).wrap());
                    }
                }
                ui.horizontal(|ui| {
                    if app.pickers && ui.button("Choose the EsoExtractData folder…").clicked() {
                        choose_exe = true;
                    }
                    if ui.button("Open the UESP download page").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(engine::UESP_PAGE));
                    }
                    if !app.pickers {
                        ui.label(RichText::new("or type the folder in Menu > Settings").color(pal.dim));
                    }
                });
            });
            ui.add_space(10.0);

            super::theme::card(&pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if app.installs.is_empty() {
                    ui.label(RichText::new(format!("{MISSING}The Elder Scrolls Online")).strong().size(15.0));
                    ui.add(
                        egui::Label::new(
                            "No game folder found in your Steam libraries, Wine/Proton prefixes, Lutris, Heroic, Bottles or mounted drives. \
                             Add the folder that holds depot/ and game/.",
                        )
                        .wrap(),
                    );
                } else {
                    ui.label(RichText::new(format!("{OK}The Elder Scrolls Online")).strong().size(15.0));
                    let list: Vec<String> = app.installs.iter().map(|i| i.path.display().to_string()).collect();
                    ui.add(egui::Label::new(list.join("\n")).selectable(true).wrap());
                }
                if app.pickers && ui.button("Add a game folder…").clicked() {
                    add_game = true;
                }
            });
            ui.add_space(14.0);
            if ui.add(super::theme::accent_button(&pal, "Check again")).clicked() {
                again = true;
            }
        });
    });
    if choose_exe {
        let start = if app.settings.tool_dir.as_os_str().is_empty() { crate::config::home() } else { app.settings.tool_dir.clone() };
        pick::spawn(app.bus(), pick::Pick::SetupTool, "Folder you unpacked EsoExtractData into", &start.to_string_lossy());
    }
    if add_game {
        pick::spawn(app.bus(), pick::Pick::SetupGame, "Game folder (the one with depot/ and game/)", "");
    }
    if again {
        app.recheck(true);
    }
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src/icon.rs"]
mod icon;
mod setup;

use eframe::egui::{self, Color32, RichText, Rounding, Stroke, Vec2, vec2};
use std::sync::mpsc;

const BG: Color32 = Color32::from_rgb(0x0F, 0x11, 0x17);
const CARD: Color32 = Color32::from_rgb(0x18, 0x1B, 0x25);
const BORDER: Color32 = Color32::from_rgb(0x27, 0x2B, 0x39);
const TEXT: Color32 = Color32::from_rgb(0xE7, 0xE9, 0xF0);
const MUTED: Color32 = Color32::from_rgb(0x8B, 0x91, 0xA5);
const FAINT: Color32 = Color32::from_rgb(0x5A, 0x60, 0x74);
const ACCENT: Color32 = Color32::from_rgb(0x7C, 0x6C, 0xFF);
const TEAL: Color32 = Color32::from_rgb(0x2E, 0xE6, 0xC5);
const DANGER: Color32 = Color32::from_rgb(0xFF, 0x5C, 0x6C);

enum Stage {
    Ready,
    Working(mpsc::Receiver<Msg>, Vec<String>),
    Done(Result<setup::Report, String>),
}

enum Msg {
    Log(String),
    Finished(Result<setup::Report, String>),
}

struct App {
    plan: setup::Plan,
    opts: setup::Options,
    stage: Stage,
    logo: egui::TextureHandle,
    /// Dev aid: render off screen, save a PNG, exit.
    snapshot: Option<(std::path::PathBuf, u32)>,
}

impl App {
    fn snapshot_step(&mut self, ctx: &egui::Context) {
        let Some((path, frame)) = self.snapshot.as_mut() else { return };
        *frame += 1;
        let image = ctx.input(|i| i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        if let Some(img) = image {
            let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            let out = ico::IconImage::from_rgba_data(img.size[0] as u32, img.size[1] as u32, rgba);
            if let Ok(f) = std::fs::File::create(&*path) {
                let _ = out.write_png(f);
            }
            std::process::exit(0);
        }
        if *frame == 12 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        if *frame > 200 {
            std::process::exit(2);
        }
        ctx.request_repaint();
    }
}

fn style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
    if let Ok(d) = std::fs::read(dir.join("segoeui.ttf")) {
        fonts.font_data.insert("segoe".into(), egui::FontData::from_owned(d));
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    if let Ok(d) = std::fs::read(dir.join("seguisb.ttf")) {
        fonts.font_data.insert("segoe-sb".into(), egui::FontData::from_owned(d));
        let mut fam = vec!["segoe-sb".to_string()];
        fam.extend(fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default());
        fonts.families.insert(egui::FontFamily::Name("sb".into()), fam);
    } else {
        let fam = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
        fonts.families.insert(egui::FontFamily::Name("sb".into()), fam);
    }
    ctx.set_fonts(fonts);
    let mut s = (*ctx.style()).clone();
    s.visuals = egui::Visuals::dark();
    s.visuals.panel_fill = BG;
    s.visuals.override_text_color = Some(TEXT);
    s.spacing.item_spacing = vec2(8.0, 8.0);
    s.spacing.button_padding = vec2(14.0, 7.0);
    for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active] {
        w.rounding = Rounding::same(8.0);
    }
    s.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x1F, 0x23, 0x30);
    s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    ctx.set_style(s);
}

fn sb() -> egui::FontFamily {
    egui::FontFamily::Name("sb".into())
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none().fill(CARD).stroke(Stroke::new(1.0_f32, BORDER)).rounding(Rounding::same(12.0)).inner_margin(egui::Margin::same(14.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

fn switch(ui: &mut egui::Ui, on: &mut bool, label: &str, hint: &str) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(label);
            if !hint.is_empty() {
                ui.label(RichText::new(hint).size(12.0).color(MUTED));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(38.0, 22.0), egui::Sense::click());
            if resp.clicked() {
                *on = !*on;
            }
            let t = ui.ctx().animate_bool_responsive(resp.id, *on);
            let bg = if *on { ACCENT } else { Color32::from_rgb(0x33, 0x38, 0x4A) };
            ui.painter().rect_filled(rect, Rounding::same(11.0), bg);
            let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
            ui.painter().circle_filled(egui::pos2(x, rect.center().y), 8.0, Color32::WHITE);
        });
    });
}

fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_string()).color(Color32::WHITE).family(sb()).size(15.0)).fill(ACCENT).stroke(Stroke::NONE).min_size(vec2(140.0, 36.0))
}

impl App {
    fn header(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(48.0)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("Padloom").size(22.0).family(sb()));
                ui.label(RichText::new(format!("Version {} setup", setup::VERSION)).color(MUTED));
            });
        });
        ui.add_space(10.0);
    }

    fn ready(&mut self, ui: &mut egui::Ui) {
        let updating = self.plan.existing.is_some();
        card(ui, |ui| {
            match &self.plan.existing {
                Some(f) => {
                    let what = if f.version.starts_with(setup::VERSION) { "Reinstall" } else { "Update" };
                    ui.label(RichText::new(format!("{what} Padloom {} → {}", f.version, setup::VERSION)).family(sb()));
                    ui.label(RichText::new("Your profiles, macros and settings are kept.").size(12.0).color(MUTED));
                }
                None => {
                    ui.label(RichText::new("Install Padloom for your account").family(sb()));
                    ui.label(RichText::new(format!("Goes to {}. No admin rights needed.", setup::install_dir().display())).size(12.0).color(MUTED));
                }
            }
        });
        if !self.plan.old_copies.is_empty() {
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.label(RichText::new("Older downloads found").family(sb()));
                let home = std::env::var("USERPROFILE").unwrap_or_default();
                for f in &self.plan.old_copies {
                    let full = f.path.display().to_string();
                    let shown = if !home.is_empty() && full.to_lowercase().starts_with(&home.to_lowercase()) { format!("~{}", &full[home.len()..]) } else { full.clone() };
                    ui.horizontal(|ui| {
                        let tag_w = if f.running { 130.0 } else { 70.0 };
                        let w = (ui.available_width() - tag_w).max(80.0);
                        ui.allocate_ui_with_layout(vec2(w, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(shown).size(12.0).color(MUTED)).truncate()).on_hover_text(full);
                        });
                        ui.label(RichText::new(format!("v{}", f.version)).size(12.0).color(FAINT));
                        if f.running {
                            ui.label(RichText::new("running").size(11.0).color(TEAL));
                        }
                    });
                }
                switch(ui, &mut self.opts.remove_old, "Replace them with the installed version", "They're closed and deleted. Profiles live in your user folder and stay.");
            });
        }
        ui.add_space(8.0);
        card(ui, |ui| {
            switch(ui, &mut self.opts.desktop, "Desktop shortcut", "");
            switch(ui, &mut self.opts.startup, "Start with Windows", "Opens minimized to the tray");
            switch(ui, &mut self.opts.launch, "Open Padloom when done", "");
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.add(primary(if updating { "Update" } else { "Install" })).clicked() {
                let (tx, rx) = mpsc::channel();
                let (plan, opts) = (self.plan.clone(), self.opts);
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let mut log = |s: String| {
                        let _ = tx.send(Msg::Log(s));
                        ctx.request_repaint();
                    };
                    let r = setup::install(&plan, opts, &mut log);
                    let _ = tx.send(Msg::Finished(r));
                    ctx.request_repaint();
                });
                self.stage = Stage::Working(rx, Vec::new());
            }
            if ui.button("Cancel").clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG).inner_margin(egui::Margin::same(22.0))).show(ctx, |ui| {
            ui.set_max_width(ui.available_width());
            self.header(ui);
            let mut next = None;
            match &mut self.stage {
                Stage::Ready => {}
                Stage::Working(rx, lines) => {
                    while let Ok(m) = rx.try_recv() {
                        match m {
                            Msg::Log(s) => lines.push(s),
                            Msg::Finished(r) => next = Some(Stage::Done(r)),
                        }
                    }
                    card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(lines.last().cloned().unwrap_or_else(|| "Starting…".into())).family(sb()));
                        });
                        for l in lines.iter().rev().skip(1).take(5) {
                            ui.label(RichText::new(format!("✓ {l}")).size(12.0).color(FAINT));
                        }
                    });
                }
                Stage::Done(r) => {
                    let mut close = false;
                    card(ui, |ui| match r {
                        Ok(rep) => {
                            ui.label(RichText::new(format!("Padloom {} is installed", setup::VERSION)).size(17.0).family(sb()).color(TEAL));
                            ui.label(RichText::new(format!("{}", rep.exe.display())).size(12.0).color(MUTED));
                            ui.label(RichText::new("Find it in the Start menu. Updates install themselves from now on.").color(MUTED));
                            for n in &rep.notes {
                                ui.label(RichText::new(n).size(12.0).color(DANGER));
                            }
                        }
                        Err(e) => {
                            ui.label(RichText::new("Setup couldn't finish").size(17.0).family(sb()).color(DANGER));
                            ui.label(RichText::new(e.as_str()).color(MUTED));
                        }
                    });
                    ui.add_space(12.0);
                    if ui.add(primary("Finish")).clicked() {
                        close = true;
                    }
                    if close {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            if matches!(self.stage, Stage::Ready) {
                self.ready(ui);
            }
            if let Some(n) = next {
                self.stage = n;
            }
        });
        self.snapshot_step(ctx);
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().map(|a| a.to_lowercase()).collect();
    let plan = setup::scan();
    let opts = setup::Options {
        desktop: plan.desktop_exists || plan.existing.is_none(),
        startup: plan.startup_on,
        launch: true,
        remove_old: true,
    };

    if args.iter().any(|a| a == "/s" || a == "--silent") {
        let silent = setup::Options { launch: args.iter().any(|a| a == "--launch"), desktop: plan.desktop_exists, ..opts };
        let code = match setup::install(&plan, silent, &mut |s| println!("{s}")) {
            Ok(r) => {
                for n in r.notes {
                    println!("note: {n}");
                }
                0
            }
            Err(e) => {
                println!("error: {e}");
                1
            }
        };
        std::process::exit(code);
    }
    if args.iter().any(|a| a == "--scan") {
        println!("existing: {:?}", plan.existing);
        for f in &plan.old_copies {
            println!("old: {} v{} running={}", f.path.display(), f.version, f.running);
        }
        println!("startup: {} desktop: {}", plan.startup_on, plan.desktop_exists);
        return Ok(());
    }

    let raw: Vec<String> = std::env::args().collect();
    let snapshot = raw.iter().position(|a| a == "--snapshot").and_then(|i| raw.get(i + 1)).map(|p| (std::path::PathBuf::from(p), 0u32));
    let extra = (plan.old_copies.len().min(4) as f32) * 22.0 + if plan.old_copies.is_empty() { 0.0 } else { 90.0 };
    let mut viewport = egui::ViewportBuilder::default();
    if snapshot.is_some() {
        viewport = viewport.with_position([-6000.0, 100.0]).with_active(false);
    }
    let viewport = viewport
        .with_title("Padloom Setup")
        .with_inner_size([560.0, 440.0 + extra])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_icon(egui::IconData { rgba: icon::render(64), width: 64, height: 64 });
    eframe::run_native(
        "Padloom Setup",
        eframe::NativeOptions { viewport, centered: true, ..Default::default() },
        Box::new(move |cc| {
            style(&cc.egui_ctx);
            let img = egui::ColorImage::from_rgba_unmultiplied([96, 96], &icon::render(96));
            let logo = cc.egui_ctx.load_texture("logo", img, egui::TextureOptions::LINEAR);
            Ok(Box::new(App { plan, opts, stage: Stage::Ready, logo, snapshot }))
        }),
    )
}

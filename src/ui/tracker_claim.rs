//! Claiming a profile as one's own: the button at the top right of a player's page, the sheet it
//! opens, the mark a claimed profile has, and how its owner has it look. What it takes to own one
//! is decided by padloom.app; `claims` has the talking to it, and this only shows how it stands.

use super::marks;
use super::theme::{display, ghost_button, lerp_color, pal, primary_button, rt, ts, tx};
use super::tracker_look::*;
use super::tracker_nav::Place;
use super::tracker_people::portrait;
use super::App;
use super::veil;
use crate::account;
use crate::claims::{self, Awaited, Claiming, Help, Held, Look, Refused, Stands, Step, Way};
use crate::model::{Config, Player};
use crate::siege::cfg::Share;
use crate::tracker;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke};

/// Where Discord has the accounts that are linked to one's own.
const CONNECTIONS: &str = "https://discord.com/channels/@me/settings/connections";
const PRIVACY: &str = "https://padloom.app/privacy";

/// How the sheet stands in this window.
#[derive(Default)]
pub(super) struct Sheet {
    /// It was opened here, and not in Padloom's other window.
    pub open: bool,
    /// How high it came out when it was last drawn.
    high: f32,
    /// What is asked of Discord is spelled out.
    private: bool,
    /// Asking for the profile back: what they write about it, and whether it was sent.
    recover: Option<(String, bool)>,
    /// When the name of the account to add was last copied.
    copied: Option<std::time::Instant>,
}

/// The mark of a profile that somebody has shown to be theirs.
pub(super) fn verified(p: &egui::Painter, at: egui::Pos2, size: f32, colour: Color32) {
    // Eight soft corners, and a tick.
    let r = size / 2.0;
    let round: Vec<egui::Pos2> = (0..48)
        .map(|n| {
            let a = std::f32::consts::TAU * n as f32 / 48.0;
            at + vec2(a.cos(), a.sin()) * r * (0.93 + 0.07 * (a * 8.0).cos())
        })
        .collect();
    p.add(egui::Shape::convex_polygon(round, colour, Stroke::NONE));
    let on = if contrast(colour, Color32::WHITE) >= 2.6 { Color32::WHITE } else { Color32::from_gray(0x14) };
    p.add(egui::Shape::line(vec![at + vec2(-0.40, 0.03) * r, at + vec2(-0.10, 0.33) * r, at + vec2(0.43, -0.31) * r], Stroke::new((size * 0.115).max(1.5), on)));
}

/// The same beside a name, with what it means and what it doesn't.
pub(super) fn verified_mark(ui: &mut egui::Ui, size: f32, colour: Color32) {
    let (r, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    verified(ui.painter(), r.center(), size, colour);
    response.on_hover_text(tx("Claimed by its owner. Padloom checked that, not Ubisoft."));
}

/// The ground of each banner, and what is drawn over it.
fn ground(name: &str) -> Color32 {
    let [r, g, b] = match name {
        "ember" => [0x3A, 0x1C, 0x18],
        "ocean" => [0x14, 0x2B, 0x3A],
        "forest" => [0x18, 0x2E, 0x22],
        "violet" => [0x29, 0x20, 0x40],
        "sand" => [0x3A, 0x31, 0x20],
        "slate" => [0x25, 0x2A, 0x31],
        _ => [0x1C, 0x1E, 0x23],
    };
    Color32::from_rgb(r, g, b)
}

/// Paints one of the banners an owner can choose, with their colour in it.
pub(super) fn banner(p: &egui::Painter, r: Rect, round: Rounding, name: &str, tint: Color32) {
    p.rect_filled(r, round, ground(name));
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    let soft = lerp_color(ground(name), tint, 0.22);
    match name {
        "stripes" => {
            let mut x = r.left() - r.height();
            while x < r.right() {
                p.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], Stroke::new(9.0_f32, soft));
                x += 30.0;
            }
        }
        "dots" => {
            for row in 0..=(r.height() / 18.0) as i32 {
                for col in 0..=(r.width() / 18.0) as i32 {
                    p.circle_filled(r.min + vec2(9.0 + col as f32 * 18.0, 9.0 + row as f32 * 18.0), 1.9, soft);
                }
            }
        }
        "grid" => {
            let thin = Stroke::new(1.0_f32, soft);
            (0..=(r.width() / 26.0) as i32).for_each(|n| { p.vline(r.left() + n as f32 * 26.0, r.y_range(), thin); });
            (0..=(r.height() / 26.0) as i32).for_each(|n| { p.hline(r.x_range(), r.top() + n as f32 * 26.0, thin); });
        }
        "waves" => {
            for n in 0..=(r.height() / 17.0) as i32 {
                let y = r.top() + 8.0 + n as f32 * 17.0;
                let line = (0..=(r.width() / 6.0) as i32).map(|i| { let x = i as f32 * 6.0; pos2(r.left() + x, y + (x / 21.0 + n as f32 * 0.9).sin() * 4.2) }).collect();
                p.add(egui::Shape::line(line, Stroke::new(1.6_f32, soft)));
            }
        }
        // The plain ones have one broad band of their colour, so that they aren't only a dark box.
        _ => {
            let (a, b) = (r.right() - r.width() * 0.34, r.right() - r.width() * 0.16);
            let lit = lerp_color(ground(name), Color32::WHITE, 0.055);
            p.add(egui::Shape::convex_polygon(vec![pos2(a + 40.0, r.top()), pos2(b + 40.0, r.top()), pos2(b - 40.0, r.bottom()), pos2(a - 40.0, r.bottom())], lit, Stroke::NONE));
        }
    }
}

/// How the owner of a profile has it look, as far as the settings go along with it.
pub(super) fn worn(ui: &egui::Ui, cfg: &Config, id: &str) -> Option<Look> {
    let look = claims::owner(ui.ctx(), id)?;
    let p = &cfg.siege.people;
    Some(Look { accent: look.accent.filter(|_| p.accents), banner: look.banner.filter(|_| p.banners), hidden: look.hidden })
}

fn stand_colour(s: Stands) -> Color32 {
    match s {
        Stands::Verified => win(),
        Stands::Connected => gold(),
        Stands::Revoked | Stands::Mismatch => loss(),
        _ => muted(),
    }
}

/// A line with a picture at its left, two lines of text, and something at its right.
fn who_row(ui: &mut egui::Ui, picture: impl FnOnce(&egui::Ui, Rect), top: &str, under: &str, side: impl FnOnce(&mut egui::Ui)) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
    ui.painter().rect(r, Rounding::same(9.0), pal().bg, Stroke::new(1.0_f32, line()));
    picture(ui, Rect::from_center_size(pos2(r.left() + 31.0, r.center().y), vec2(42.0, 42.0)));
    let mut s = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(14.0, 6.0))).layout(Layout::right_to_left(Align::Center)));
    side(&mut s);
    let words = Rect::from_min_max(pos2(r.left() + 64.0, r.top()), pos2(s.min_rect().left() - 8.0, r.bottom()));
    let mut w = ui.new_child(egui::UiBuilder::new().max_rect(words).layout(Layout::left_to_right(Align::Center)));
    w.set_clip_rect(words.intersect(ui.clip_rect()));
    two_lines(&mut w, bold(plain(top)).size(15.0).color(ink()), plain(under).size(12.5).color(muted()));
}

fn platform_name(slug: &str) -> &'static str {
    match slug {
        "playstation" | "psn" => "PlayStation",
        "xbox" | "xbl" => "Xbox",
        _ => "PC",
    }
}

fn target_row(ui: &mut egui::Ui, who: &Player) {
    let under = if who.level > 0 { tf!("{}, level {}", platform_name(&who.platform), who.level) } else { platform_name(&who.platform).to_string() };
    let still = Player { level: 0, ..who.clone() };
    who_row(ui, |ui, r| portrait(ui, r, &still, None), &veil::called(who), &under, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
        marks::platform(ui.painter(), r, muted(), &who.platform);
    });
}

/// Where the sheet is on its way: signing in, their accounts, their word.
fn progress(ui: &mut egui::Ui, step: &Step, by_friend: bool) {
    let at = match step {
        Step::SignIn => 0,
        Step::Ways => 1,
        Step::Confirm(_) | Step::Waiting(_) => 2,
        Step::Done(_) => 3,
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let each = (r.width() - 2.0 * 8.0) / 3.0;
    for (n, name) in (if by_friend { ["Sign in", "This account", "Friend request"] } else { ["Sign in", "Your accounts", "Confirm"] }).iter().enumerate() {
        let x = r.left() + n as f32 * (each + 8.0);
        let colour = if n < at { win() } else if n == at { accent() } else { line() };
        ui.painter().rect_filled(Rect::from_min_size(pos2(x, r.top()), vec2(each, 3.0)), Rounding::same(1.5), colour);
        ui.painter().text(pos2(x, r.bottom()), Align2::LEFT_BOTTOM, ts(name), FontId::proportional(12.0), if n == at { ink() } else { muted() });
    }
}

/// Something that has to be read before going on.
fn notice(ui: &mut egui::Ui, title: Option<&str>, says: &str, colour: Color32) {
    let frame = egui::Frame::none().fill(lerp_color(pal().card, colour, 0.08)).stroke(Stroke::new(1.0_f32, lerp_color(pal().border, colour, 0.45))).rounding(Rounding::same(9.0)).inner_margin(egui::Margin::symmetric(14.0, 11.0));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        if let Some(t) = title {
            ui.label(bold(rt(t)).size(14.0).color(ink()));
        }
        ui.add(egui::Label::new(plain(says).size(13.0).color(ink())).wrap());
    });
}

/// What a choice on the sheet asks for.
enum Asked {
    Nothing,
    Close,
    SignIn,
    Check,
    Confirm,
    Afresh,
    Friend,
    GiveUp(String),
    /// The search box, for another player.
    Other,
    Open(Player),
}

/// Something in the middle of the window, with everything behind it dimmed and out of reach. Says
/// whether it was clicked beside it. `high` is how high it was last time, by which it is put in
/// the middle.
fn in_front(ctx: &egui::Context, room: Rect, [wide, most]: [f32; 2], high: &mut f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    // On a lower level than the sheet: of two on the same one, the one pressed last comes to the
    // front.
    let shade = egui::Area::new(egui::Id::new("claim-shade")).order(egui::Order::Middle).fixed_pos(room.min).show(ctx, |ui| {
        let (r, response) = ui.allocate_exact_size(room.size(), Sense::click());
        ui.painter().rect_filled(r, Rounding::ZERO, Color32::from_black_alpha(150));
        response.clicked()
    });
    let from = room.center() - vec2(wide, high.min(most)) / 2.0;
    let shown = egui::Area::new(egui::Id::new("claim-sheet")).order(egui::Order::Foreground).fixed_pos(from).constrain(false).show(ctx, |ui| {
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(from, vec2(wide, most))));
        add(&mut inner);
        // What it takes up belongs to it, so that a click between two buttons isn't one beside it.
        let r = inner.min_rect();
        ui.allocate_rect(r, Sense::hover());
        r.height()
    });
    if (shown.inner - *high).abs() > 0.5 {
        *high = shown.inner;
        ctx.request_repaint();
    }
    shade.inner
}

impl App {
    /// Draws what there is to say about whose profile this is: "Claim profile", or that it is
    /// yours. `who` is the player whose page it is and `me` whether the tracker takes them for
    /// you. The row is laid out from the right.
    pub(super) fn claim_slot(&mut self, ui: &mut egui::Ui, who: &Player, _me: bool) {
        if who.id.is_empty() {
            return;
        }
        if self.snapshot.is_some() {
            claims::pose(who);
            self.tracker.sheet.open = claims::look().claiming.is_some();
        }
        claims::freshen(ui.ctx());
        let held = claims::look();
        match held.of(&who.id) {
            Some(c) => {
                let (says, hint) = if c.stale { ("Verify again", "It couldn't be shown to be yours the last time it was checked") } else { ("Yours", "Your claimed profiles are in the settings, under Account") };
                if ui.add(ghost_button(says).fill(pal().card)).on_hover_text(tx(hint)).clicked() {
                    self.siege.open_account();
                    self.tracker.next = Some(Place::Settings);
                }
            }
            // One that is somebody's is claimed by nobody else, but they can still say it is theirs.
            None => {
                let waits = held.awaited.as_ref().is_some_and(|a| a.profile.eq_ignore_ascii_case(&who.id) || a.user.eq_ignore_ascii_case(&who.user_id));
                let (says, hint) = if waits { ("Claim is waiting", "Padloom is waiting for your friend request") } else { ("Claim profile", "Show that this profile is yours") };
                if ui.add(ghost_button(says).fill(pal().card)).on_hover_text(tx(hint)).clicked() {
                    self.claim_open(ui.ctx(), who);
                }
            }
        }
    }

    pub(super) fn claim_open(&mut self, ctx: &egui::Context, who: &Player) {
        self.tracker.sheet = Sheet { open: true, ..Default::default() };
        claims::claim(ctx, who);
        // Whether anyone can claim a profile at all is known to somebody signed out as well.
        let _ = claims::owner(ctx, &who.id);
    }

    /// The sheet itself, over the page, in the window it was opened in.
    pub(super) fn claim_sheet(&mut self, ctx: &egui::Context, cfg: &mut Config, room: Rect) {
        if !self.tracker.sheet.open {
            return;
        }
        let held = claims::look();
        let Some(c) = held.claiming.clone() else {
            self.tracker.sheet.open = false;
            return;
        };
        let wide = 470.0_f32.min(room.width() - 32.0);
        let mut asked = Asked::Nothing;
        let sheet = &mut self.tracker.sheet;
        let most = room.height() - 16.0;
        let mut high = sheet.high;
        let beside = in_front(ctx, room, [wide, most], &mut high, |ui| {
            let frame = egui::Frame::none().fill(pal().card).stroke(Stroke::new(1.0_f32, line())).rounding(Rounding::same(12.0)).inner_margin(egui::Margin::same(22.0));
            frame.show(ui, |ui| {
                ui.set_width(wide - 44.0);
                dress(ui);
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.horizontal(|ui| {
                    ui.label(din(rt(if matches!(c.step, Step::Done(_)) { "This profile is yours" } else { "Claim your profile" })).size(24.0).color(ink()));
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                    let x = Rect::from_center_size(pos2(r.right() - 13.0, r.center().y), vec2(28.0, 28.0));
                    let cross = ui.interact(x, ui.id().with("claim-x"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx("Close"));
                    let colour = if cross.hovered() { ink() } else { muted() };
                    for d in [vec2(5.0, 5.0), vec2(5.0, -5.0)] {
                        ui.painter().line_segment([x.center() - d, x.center() + d], Stroke::new(1.6_f32, colour));
                    }
                    ring_focus(ui, &cross, x, 7.0);
                    if cross.clicked() {
                        asked = Asked::Close;
                    }
                });
                egui::ScrollArea::vertical().max_height(most - 100.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    let now = match &c.step {
                        Step::SignIn => first(ui, &held, &c, sheet),
                        Step::Ways => second(ui, &held, &c, sheet),
                        Step::Confirm(way) => third(ui, &held, &c, *way),
                        Step::Waiting(a) => fourth(ui, &c, a, sheet),
                        Step::Done(own) => last(ui, cfg, &own.player, own.way),
                    };
                    if !matches!(now, Asked::Nothing) {
                        asked = now;
                    }
                });
            });
        });
        sheet.high = high;
        // Beside it, or with Escape, it is closed: nothing was given or taken by then.
        if beside || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            asked = Asked::Close;
        }
        match asked {
            Asked::Nothing => {}
            Asked::Close => self.claim_shut(),
            Asked::SignIn => claims::sign_in(ctx),
            Asked::Check => claims::check(ctx),
            Asked::Confirm => claims::confirm(ctx),
            Asked::Friend => claims::ask_friend(ctx),
            Asked::GiveUp(user) => {
                claims::give_up(ctx, &user);
                self.claim_shut();
            }
            Asked::Afresh => {
                self.tracker.sheet.recover = None;
                claims::afresh(ctx);
            }
            Asked::Other => {
                self.claim_shut();
                self.tracker.find.focus = true;
            }
            Asked::Open(who) => {
                self.claim_shut();
                cfg.tracker.unclaim();
                cfg.tracker.claim(&who);
                self.tracker.go(cfg, Place::page_of(who));
            }
        }
        // Waiting for the browser, or for an answer, goes on by itself.
        if c.busy.is_some() || account::look().waiting || ran_soon(&c) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    fn claim_shut(&mut self) {
        self.tracker.sheet = Sheet::default();
        claims::stop();
    }
}

fn ran_soon(c: &Claiming) -> bool {
    matches!(c.step, Step::Ways | Step::Confirm(_))
}

/// The buttons at the foot: what goes on at the right, everything else beside it.
fn foot<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(2.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), super::theme::CTL_H), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        add(ui)
    })
    .inner
}

/// What is being done, for as long as it takes: never only something that turns.
fn doing(ui: &mut egui::Ui, says: &str, since: std::time::Instant) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(14.0));
        ui.label(rt(says).size(13.0).color(ink()));
        if since.elapsed().as_secs() >= 6 {
            ui.label(rt("It takes longer than usual.").size(13.0).color(muted()));
        }
    });
}

/// Nobody can claim anything now, and why that is.
fn closed(ui: &mut egui::Ui) {
    notice(ui, Some("Nobody can claim a profile right now"), &ts("padloom.app has no way to check whose a profile is at the moment. Try again later."), gold());
}

/// Signing in, or that nobody can claim a profile now.
fn first(ui: &mut egui::Ui, held: &Held, c: &Claiming, sheet: &mut Sheet) -> Asked {
    let look = account::look();
    let shut = held.possible() == Some(false);
    if !shut {
        progress(ui, &c.step, !held.by_linked());
    }
    target_row(ui, &c.who);
    if shut {
        closed(ui);
        return foot(ui, |ui| {
            let no = ui.add(primary_button("Close")).clicked();
            ui.add_enabled(false, ghost_button("Continue with Discord")).on_disabled_hover_text(tx("Not possible yet"));
            if no { Asked::Close } else { Asked::Nothing }
        });
    }
    ui.add(egui::Label::new(rt("Sign in with Discord to verify that this Rainbow Six Siege profile belongs to you.").size(14.0).color(ink())).wrap());
    if let Some((says, since)) = c.busy {
        doing(ui, says, since);
        return Asked::Nothing;
    }
    if look.waiting {
        notice(ui, Some("Finish in your browser"), &ts("Padloom opened Discord's page there. This goes on by itself once you are done."), accent());
        return foot(ui, |ui| if ui.add(ghost_button("Cancel")).clicked() { account::cancel(); Asked::Nothing } else { Asked::Nothing });
    }
    if let Some(why) = c.refused.map(|r| r.says().to_string()).or(look.problem.map(|p| ts(&p))) {
        notice(ui, None, &why, gold());
    }
    if link(ui, "Privacy information", 13.0, accent()).clicked() {
        sheet.private = !sheet.private;
    }
    if sheet.private {
        let says = if held.by_linked() {
            "Discord tells padloom.app your Discord name, picture and ID, and which PlayStation and Xbox accounts you have linked there. The linked accounts are used to check this claim and forgotten after ten minutes. Padloom never sees your password, and nobody else is told who you are on Discord."
        } else {
            "Discord tells padloom.app your Discord name, picture and ID, and nothing else. Padloom never sees your password, and no other player is told who you are on Discord."
        };
        ui.add(egui::Label::new(rt(says).size(12.5).color(muted())).wrap());
        if link(ui, "Read the privacy page", 12.5, accent()).clicked() {
            crate::platform::open_url(PRIVACY);
        }
    }
    foot(ui, |ui| {
        let known = held.possible() == Some(true);
        let go = ui.add_enabled(known, primary_button("Continue with Discord")).on_disabled_hover_text(tx("Asking padloom.app whether profiles can be claimed now")).clicked();
        let no = ui.add(ghost_button("Cancel")).clicked();
        if go { Asked::SignIn } else if no { Asked::Close } else { Asked::Nothing }
    })
}

/// Which accounts of theirs could prove it, and what came of trying.
fn second(ui: &mut egui::Ui, held: &Held, c: &Claiming, sheet: &mut Sheet) -> Asked {
    progress(ui, &c.step, !held.by_linked());
    target_row(ui, &c.who);
    if let Some(a) = account::look().account {
        ui.horizontal(|ui| {
            ui.label(plain(if veil::hides(|h| h.discord) { ts("Signed in with Discord") } else { tf!("Signed in with Discord as {}", a.shown) }).size(12.5).color(muted()));
        });
    }
    if c.taken == Some(true) {
        notice(ui, None, &ts("You have claimed this profile already."), win());
        return foot(ui, |ui| if ui.add(primary_button("Open My Profile")).clicked() { Asked::Open(c.who.clone()) } else { Asked::Nothing });
    }
    if !held.by_linked() {
        return by_friend(ui, c, sheet);
    }
    let mut asked = Asked::Nothing;
    egui::Frame::none().stroke(Stroke::new(1.0_f32, line())).rounding(Rounding::same(9.0)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (n, way) in Way::ALL.iter().enumerate() {
            let stands = c.ways.iter().find(|w| w.0 == *way).map_or(Stands::Unknown, |w| w.1);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
            if n > 0 {
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, line()));
            }
            let dim = if stands == Stands::Unavailable { muted().gamma_multiply(0.6) } else { ink() };
            let mark = Rect::from_center_size(pos2(r.left() + 24.0, r.center().y), vec2(18.0, 18.0));
            match way {
                Way::Playstation => marks::platform(ui.painter(), mark, dim, "playstation"),
                Way::Xbox => marks::platform(ui.painter(), mark, dim, "xbox"),
                Way::Ubisoft => drop(ui.painter().circle_stroke(mark.center(), 7.0, Stroke::new(2.0_f32, dim))),
            }
            let name = ui.painter().text(pos2(r.left() + 46.0, r.center().y), Align2::LEFT_CENTER, way.name(), FontId::proportional(14.0), dim);
            if let Some(l) = held.linked.iter().find(|l| l.way == *way).filter(|_| !veil::hides(|h| h.proof)) {
                ui.painter().text(pos2(name.right() + 10.0, r.center().y), Align2::LEFT_CENTER, &l.name, FontId::proportional(12.5), muted());
            }
            let says = if c.busy.is_some() && stands == Stands::Verified { ts("Checking") } else { stands.says().to_string() };
            ui.painter().text(pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, says, FontId::proportional(12.5), stand_colour(stands));
        }
    });
    ui.label(rt("One of them is enough, as long as it is linked to this very Ubisoft account.").size(12.5).color(muted()));
    if let Some((says, since)) = c.busy {
        doing(ui, says, since);
        return asked;
    }
    let out = claims::ran_out(c);
    let refused = if out { Some(Refused::Expired) } else { c.refused };
    let ready = refused.is_none() && c.ways.iter().any(|w| w.1 == Stands::Verified);
    let refused = refused.or((!ready).then_some(Refused::NoConnection));
    if let Some(why) = refused {
        notice(ui, None, why.says(), if why == Refused::NoConnection { gold() } else { loss() });
        ui.horizontal_wrapped(|ui| {
            // The other way takes none of what was missing.
            let friend = c.ways.iter().any(|w| w.1 == Stands::Friend) && !matches!(why, Refused::Claimed | Refused::Busy | Refused::Expired);
            if friend && ui.add(ghost_button("Use a friend request instead")).clicked() {
                asked = Asked::Friend;
            }
            for help in why.help() {
                let (says, does) = match help {
                    Help::Retry => ("Try again", Asked::Check),
                    Help::Reconnect => ("Refresh connections", Asked::SignIn),
                    Help::Connections => ("Open connection settings", Asked::Nothing),
                    Help::Recover => ("Account recovery", Asked::Nothing),
                    Help::Afresh => ("Start again", Asked::Afresh),
                };
                let button = ui.add(ghost_button(says));
                if button.clicked() {
                    match help {
                        Help::Connections => crate::platform::open_url(CONNECTIONS),
                        Help::Recover => sheet.recover = sheet.recover.take().or(Some((String::new(), false))),
                        _ => asked = does,
                    }
                }
            }
        });
        if let Some((text, sent)) = &mut sheet.recover {
            recovery(ui, &c.who, text, sent);
        }
    }
    let more = foot(ui, |ui| {
        let go = ui.add_enabled(ready, primary_button("Check my accounts")).clicked();
        let no = ui.add(ghost_button("Cancel")).clicked();
        let other = quiet(ui, "Another profile").clicked();
        if go { Asked::Check } else if no { Asked::Close } else if other { Asked::Other } else { Asked::Nothing }
    });
    if matches!(more, Asked::Nothing) { asked } else { more }
}

/// Claiming by a friend request, where that is the only way: what it takes, before anything is sent.
fn by_friend(ui: &mut egui::Ui, c: &Claiming, sheet: &mut Sheet) -> Asked {
    if let Some((says, since)) = c.busy {
        doing(ui, says, since);
        return Asked::Nothing;
    }
    let open = c.ways.iter().any(|w| w.1 == Stands::Friend);
    let refused = if claims::ran_out(c) { Some(Refused::Expired) } else { c.refused.or((!open).then_some(Refused::Unsupported)) };
    let Some(why) = refused else {
        ui.add(egui::Label::new(rt("Send a friend request from this Ubisoft account, and Padloom sees that it came from you. Only someone signed in to the account can do that.").size(14.0).color(ink())).wrap());
        ui.add(egui::Label::new(rt("Press Continue before you send it, so that nobody else can use your request.").size(12.5).color(muted())).wrap());
        return foot(ui, |ui| {
            let go = ui.add(primary_button("Continue")).clicked();
            let no = ui.add(ghost_button("Cancel")).clicked();
            let other = quiet(ui, "Another profile").clicked();
            if go { Asked::Friend } else if no { Asked::Close } else if other { Asked::Other } else { Asked::Nothing }
        });
    };
    let says = if why == Refused::Unsupported { ts("Padloom knows no Siege profile on PC for this account, so it can't tell a friend request from it.") } else { why.says().to_string() };
    notice(ui, None, &says, if why == Refused::Unsupported { gold() } else { loss() });
    let mut asked = Asked::Nothing;
    if let Some((text, sent)) = &mut sheet.recover {
        recovery(ui, &c.who, text, sent);
    }
    let more = foot(ui, |ui| {
        let close = ui.add(primary_button("Close")).clicked();
        for help in why.help() {
            let says = match help {
                Help::Recover => "Account recovery",
                Help::Retry => "Try again",
                Help::Afresh | Help::Reconnect | Help::Connections => "Start again",
            };
            if ui.add(ghost_button(says)).clicked() {
                match help {
                    Help::Recover => sheet.recover = sheet.recover.take().or(Some((String::new(), false))),
                    Help::Retry | Help::Afresh => asked = Asked::Afresh,
                    _ => asked = Asked::SignIn,
                }
            }
        }
        if close { Asked::Close } else { Asked::Nothing }
    });
    if matches!(more, Asked::Nothing) { asked } else { more }
}

/// What is left to do in Ubisoft Connect, while Padloom waits for it.
fn fourth(ui: &mut egui::Ui, c: &Claiming, a: &Awaited, sheet: &mut Sheet) -> Asked {
    progress(ui, &c.step, true);
    target_row(ui, &c.who);
    if let Some(why) = c.refused {
        notice(ui, None, why.says(), loss());
        return foot(ui, |ui| if ui.add(primary_button("Start again")).clicked() { Asked::Afresh } else if ui.add(ghost_button("Close")).clicked() { Asked::Close } else { Asked::Nothing });
    }
    let lines = [tf!("Open Ubisoft Connect, signed in as {}.", if veil::hidden(&c.who) { veil::called(&c.who) } else { a.name.clone() }), tf!("Add {} as a friend.", a.friend), ts("The profile is yours a few seconds after the request arrives.")];
    for (n, says) in lines.iter().enumerate() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let at = pos2(r.left() + 13.0, r.center().y);
        ui.painter().circle_filled(at, 12.0, pal().card_hi);
        ui.painter().text(at, Align2::CENTER_CENTER, (n + 1).to_string(), FontId::proportional(13.0), ink());
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.left() + 38.0, r.top()), r.max)).layout(Layout::right_to_left(Align::Center)));
        if n == 1 {
            let done = sheet.copied.is_some_and(|at| at.elapsed().as_secs() < 3);
            if row.add(ghost_button(if done { "Copied" } else { "Copy name" })).clicked() {
                row.output_mut(|o| o.copied_text = a.friend.clone());
                sheet.copied = Some(std::time::Instant::now());
            }
        }
        row.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(plain(says.as_str()).size(14.0).color(ink())).wrap()));
    }
    if a.old {
        notice(ui, None, &ts("This account has sent a request before, or is a friend already. Take that back in Ubisoft Connect, wait a few seconds, then send a new one."), gold());
    }
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(14.0));
        let says = if a.late { ts("Couldn't check just now. Padloom keeps trying.") } else { tf!("Waiting for your friend request until {}", tracker::local_time(a.until as i64)) };
        ui.label(plain(says).size(13.0).color(if a.late { gold() } else { muted() }));
    });
    foot(ui, |ui| {
        let close = ui.add(primary_button("Close")).on_hover_text(tx("Padloom goes on waiting and tells you when it has come")).clicked();
        let no = ui.add(ghost_button("Cancel the claim")).clicked();
        if no { Asked::GiveUp(a.user.clone()) } else if close { Asked::Close } else { Asked::Nothing }
    })
}

/// Asking Padloom's maker to look into whose a profile is.
fn recovery(ui: &mut egui::Ui, who: &Player, text: &mut String, sent: &mut bool) {
    if *sent {
        match claims::look().said {
            Some((says, bad)) => notice(ui, None, &says, if bad { loss() } else { win() }),
            None => drop(ui.label(rt("Sending\u{2026}").size(12.5).color(muted()))),
        }
        return;
    }
    ui.add(egui::Label::new(rt("Say why this profile is yours. Padloom's maker reads it and decides. Nobody gets a profile by asking, and whoever has it now isn't told who you are.").size(12.5).color(muted())).wrap());
    ui.add(egui::TextEdit::multiline(text).desired_rows(3).desired_width(f32::INFINITY).char_limit(300).margin(egui::Margin::symmetric(10.0, 8.0)));
    if ui.add_enabled(text.trim().len() >= 10, ghost_button("Send")).on_disabled_hover_text(tx("Write a sentence first")).clicked() {
        claims::quiet();
        claims::recover(ui.ctx(), &who.id, text.trim());
        *sent = true;
    }
}

/// It was proven. What is about to happen, and to whom.
fn third(ui: &mut egui::Ui, held: &Held, c: &Claiming, way: Way) -> Asked {
    progress(ui, &c.step, false);
    target_row(ui, &c.who);
    if let Some(a) = account::look().account {
        let (shown, under) = if veil::hides(|h| h.discord) { (ts("Your Discord account"), ts("Signed in with Discord")) } else { (a.shown.clone(), tf!("Signed in with Discord as {}", a.name)) };
        who_row(ui, |ui, r| super::admin_page::face(ui, r, &a.id, &a.avatar, &a.shown), &shown, &under, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            marks::discord(ui.painter(), r, muted());
        });
    }
    let account = held.linked.iter().find(|l| l.way == way && l.stands == Stands::Verified).filter(|_| !veil::hides(|h| h.proof)).map_or_else(|| way.name().to_string(), |l| format!("{} ({})", way.name(), l.name));
    notice(ui, None, &tf!("Verified by {}: it is linked to this Ubisoft account.", account), win());
    ui.add(egui::Label::new(rt("In Padloom this profile will be yours, with a mark that says so. Its statistics stay as they are, and it isn't a verification by Ubisoft.").size(12.5).color(muted())).wrap());
    if let Some((says, since)) = c.busy {
        doing(ui, says, since);
        return Asked::Nothing;
    }
    let refused = if claims::ran_out(c) { Some(Refused::Expired) } else { c.refused };
    if let Some(why) = refused {
        notice(ui, None, why.says(), loss());
        return foot(ui, |ui| if ui.add(primary_button("Start again")).clicked() { Asked::Afresh } else { Asked::Nothing });
    }
    foot(ui, |ui| {
        let go = ui.add(primary_button("Claim this profile")).clicked();
        let no = ui.add(ghost_button("Cancel")).clicked();
        if go { Asked::Confirm } else if no { Asked::Close } else { Asked::Nothing }
    })
}

/// It is theirs. Whether others in a match may see that they use Padloom is asked here, once.
fn last(ui: &mut egui::Ui, cfg: &mut Config, who: &Player, way: Option<Way>) -> Asked {
    target_row(ui, who);
    ui.horizontal(|ui| {
        verified_mark(ui, 18.0, accent());
        let by = way.map_or("", |w| w.by());
        ui.label(plain(tf!("Verified in Padloom by {}", by)).size(13.5).color(ink()));
    });
    if cfg.siege.presence.share == Share::Ask {
        egui::Frame::none().stroke(Stroke::new(1.0_f32, line())).rounding(Rounding::same(9.0)).inner_margin(egui::Margin::symmetric(14.0, 12.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold(rt("Show that you use Padloom?")).size(14.0).color(ink()));
            ui.add(egui::Label::new(rt("Players in your match who use it too see the Padloom logo beside your name. Nothing else about you is sent to them, and you can change it in the settings.").size(12.5).color(muted())).wrap());
            ui.horizontal(|ui| {
                if ui.add(ghost_button("Yes, show it")).clicked() {
                    cfg.siege.presence.share = Share::Yes;
                }
                if ui.add(ghost_button("No")).clicked() {
                    cfg.siege.presence.share = Share::No;
                }
            });
        });
    }
    foot(ui, |ui| if ui.add(primary_button("Open My Profile")).clicked() { Asked::Open(who.clone()) } else { Asked::Nothing })
}

/// A swatch of a banner or a colour that can be chosen.
pub(super) fn swatch(ui: &mut egui::Ui, size: egui::Vec2, on: bool, says: &str, paint: impl FnOnce(&egui::Painter, Rect)) -> bool {
    let (r, response) = ui.allocate_exact_size(size, Sense::click());
    paint(ui.painter(), r);
    let edge = if on { Stroke::new(2.0_f32, ink()) } else if response.hovered() { Stroke::new(1.5_f32, muted()) } else { Stroke::new(1.0_f32, line()) };
    ui.painter().rect_stroke(r, Rounding::same(6.0), edge);
    ring_focus(ui, &response, r.expand(2.0), 7.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(says).clicked()
}

/// A letter in a swatch, for the one that takes a choice back.
pub(super) fn none_of(p: &egui::Painter, r: Rect) {
    p.rect_filled(r, Rounding::same(6.0), pal().card_hi);
    p.text(r.center(), Align2::CENTER_CENTER, "\u{2013}", FontId::new(16.0, display()), muted());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window with the sheet in it, a picture at a time: whether its button was pressed, and
    /// whether it was clicked beside.
    struct Desk {
        ctx: egui::Context,
        high: f32,
        time: f64,
    }

    impl Desk {
        fn look(&mut self, events: Vec<egui::Event>) -> [bool; 2] {
            let room = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0));
            self.time += 0.05;
            let (mut pressed, mut beside) = (false, false);
            let high = &mut self.high;
            let _ = self.ctx.run(egui::RawInput { screen_rect: Some(room), time: Some(self.time), events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |_| {});
                beside = in_front(ctx, room, [400.0, 600.0], high, |ui| {
                    // A button at the top, and a good deal of nothing under it.
                    pressed = ui.add_sized([400.0, 40.0], egui::Button::new("Continue")).clicked();
                    ui.add_space(200.0);
                });
            });
            [pressed, beside]
        }

        fn click(&mut self, at: egui::Pos2) -> [bool; 2] {
            let button = |pressed: bool| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            let told = [self.look(vec![egui::Event::PointerMoved(at)]), self.look(vec![button(true)]), self.look(vec![button(false)]), self.look(vec![])];
            [0, 1].map(|n| told.iter().any(|t| t[n]))
        }

        fn front(&self, at: egui::Pos2) -> Option<egui::Id> {
            self.ctx.layer_id_at(at).map(|l| l.id)
        }
    }

    #[test]
    fn the_sheet_stays_in_front_of_what_it_dims_however_often_it_is_pressed() {
        let mut d = Desk { ctx: egui::Context::default(), high: 300.0, time: 0.0 };
        for _ in 0..3 {
            d.look(vec![]);
        }
        let top = 350.0 - d.high / 2.0;
        assert!((d.high - 240.0).abs() < 8.0, "{}", d.high);
        let (button, empty, beside) = (pos2(500.0, top + 20.0), pos2(500.0, top + 150.0), pos2(60.0, 60.0));
        let (sheet, shade) = (egui::Id::new("claim-sheet"), egui::Id::new("claim-shade"));
        for _ in 0..3 {
            assert_eq!(d.click(button), [true, false]);
            // Between two buttons nothing is pressed, and it isn't beside the sheet either.
            assert_eq!(d.click(empty), [false, false]);
            assert_eq!((d.front(button), d.front(empty), d.front(beside)), (Some(sheet), Some(sheet), Some(shade)));
        }
        assert_eq!(d.click(beside), [false, true]);
        // And once more, after what is behind was pressed.
        assert_eq!((d.click(button), d.front(button)), ([true, false], Some(sheet)));
    }
}

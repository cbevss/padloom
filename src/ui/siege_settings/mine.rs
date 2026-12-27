//! The profiles that whoever is signed in has claimed: how each was verified, which one comes
//! first, how it looks to others, and giving it up again.

use super::super::theme::*;
use super::super::tracker_claim as claim;
use super::super::tracker_look::*;
use super::super::tracker_people::portrait;
use super::super::veil;
use super::super::App;
use super::controls::{headed, sheet};
use super::GAP;
use crate::account;
use crate::claims::{self, Do, Held, Owned, Refused, Stands, Way};
use crate::model::Config;
use eframe::egui::{self, Align, Layout, Rounding, Sense, vec2};

/// The colours an owner can give their profile. All of them can be read on the app's grounds.
const COLOURS: [[u8; 3]; 9] = [[0x8B, 0x7C, 0xFF], [0x4F, 0x9D, 0xE8], [0x35, 0xB8, 0xB0], [0x5D, 0xB8, 0x5C], [0xD9, 0xA5, 0x3A], [0xE0, 0x8A, 0x4B], [0xE0, 0x5A, 0x5A], [0xD8, 0x6B, 0xA8], [0xA8, 0xB0, 0xBC]];

#[derive(Default)]
pub(super) struct State {
    /// Whose look is open, and who was asked about once before being given up.
    look: Option<String>,
    sure: Option<String>,
}

impl App {
    pub(super) fn mine_part(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        let me = cfg.tracker.me();
        if let Some(p) = &me {
            if self.snapshot.is_some() {
                claims::pose(p);
            }
            // Says whether anyone can claim a profile, to somebody signed out as well.
            let _ = claims::owner(ui.ctx(), &p.id);
        }
        claims::freshen(ui.ctx());
        if veil::hides(|h| h.proof) {
            headed(ui, "Your profiles", |_| {});
            return note(ui, "Streamer mode hides linked accounts and claims.", muted());
        }
        let held = claims::look();
        let signed_in = account::look().account.is_some();
        headed(ui, "Your profiles", |ui| {
            if signed_in && !held.claims.is_empty() && ui.add(ghost_button("Refresh")).clicked() {
                claims::refresh(ui.ctx(), true);
            }
        });
        for c in &held.claims {
            self.owned_card(ui, cfg, &held, c);
            ui.add_space(8.0);
        }
        if held.claims.is_empty() {
            sheet(ui, |ui| {
                let says = match held.possible() {
                    _ if held.awaited.is_some() => "Padloom is waiting for your friend request.",
                    Some(false) => "Nobody can claim a profile right now: padloom.app has no way to check whose a profile is at the moment.",
                    _ => "Show that a profile is yours. It gets a mark, and you choose how it looks to others.",
                };
                ui.add_space(4.0);
                setting_row(ui, "Claim the profile you play with", says, |ui| match &me {
                    Some(p) => {
                        let button = ui.add_enabled(held.possible() != Some(false), ghost_button(if held.awaited.is_some() { "Claim is waiting" } else { "Claim profile" }));
                        if button.on_disabled_hover_text(tx("Not possible yet")).clicked() {
                            self.claim_open(ui.ctx(), p);
                        }
                    }
                    None => {
                        ui.label(rt("Say who you are on the tracker's home first.").size(12.5).color(muted()));
                    }
                });
                ui.add_space(4.0);
            });
        }
        if let Some((says, bad)) = &held.said {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(plain(says.as_str()).size(12.5).color(if *bad { gold() } else { win() }));
                // What needs a fresh sign-in is only a press away from one.
                if [Refused::Again, Refused::SignIn, Refused::Permission].iter().any(|r| r.says() == says) && ui.add(ghost_button("Sign in again")).clicked() {
                    claims::quiet();
                    claims::sign_in(ui.ctx());
                }
            });
        }
        if signed_in {
            self.linked_part(ui, &held);
        }
        ui.add_space(GAP);
    }

    /// The PlayStation and Xbox accounts Discord named, for as long as that holds.
    fn linked_part(&mut self, ui: &mut egui::Ui, held: &Held) {
        if !held.by_linked() {
            return;
        }
        ui.add_space(GAP);
        headed(ui, "Accounts linked to your Discord", |ui| {
            if ui.add(ghost_button("Refresh connections")).on_hover_text(tx("Opens Discord's page in your browser. What it says holds for ten minutes and is forgotten then.")).clicked() {
                claims::sign_in(ui.ctx());
            }
        });
        sheet(ui, |ui| {
            if held.linked.is_empty() {
                ui.add_space(8.0);
                ui.label(rt("Not known now. Discord is only asked when you claim or check a profile.").size(12.5).color(muted()));
                ui.add_space(8.0);
            }
            for l in &held.linked {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.label(plain(format!("{}  {}", l.way.name(), l.name)).size(13.5).color(ink()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(plain(l.stands.says()).size(12.5).color(if l.stands == Stands::Verified { win() } else { gold() })));
                });
            }
        });
    }

    fn owned_card(&mut self, ui: &mut egui::Ui, cfg: &mut Config, held: &Held, c: &Owned) {
        let busy = held.busy.as_deref() == Some(c.user.as_str());
        sheet(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::hover());
                portrait(ui, r, &c.player, None);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        ui.label(bold(plain(veil::called(&c.player))).size(15.5).color(ink()));
                        if c.stale {
                            chip(ui, ts("Verify again"), gold());
                        } else {
                            claim::verified_mark(ui, 16.0, c.look.accent.map_or_else(accent, rgb));
                        }
                        if c.main && held.claims.len() > 1 {
                            chip(ui, ts("Default"), accent());
                        }
                    });
                    let by = c.way.map_or("", |w| w.by());
                    ui.label(plain(tf!("Verified by {} on {}", by, day(c.verified_at))).size(12.5).color(muted())).on_hover_text(tf!("Claimed on {}, last checked on {}", day(c.claimed_at), day(c.checked_at)));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if busy {
                        ui.add(egui::Spinner::new().size(14.0));
                    }
                });
            });
            ui.add_space(8.0);
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let mine = cfg.tracker.me().is_some_and(|me| me.id.eq_ignore_ascii_case(&c.player.id));
                    if (!c.main || !mine) && ui.add(ghost_button("Make default")).on_hover_text(tx("The tracker opens on it, and it is the one you are in Padloom")).clicked() {
                        cfg.tracker.unclaim();
                        cfg.tracker.claim(&c.player);
                        if !c.main {
                            claims::act(ui.ctx(), &c.user, Do::Main);
                        }
                    }
                    // A friend request comes once, and is gone after that: there is nothing to ask about.
                    if c.way != Some(Way::Ubisoft) && ui.add(ghost_button(if c.stale { "Verify again" } else { "Check again" })).on_hover_text(tx("Asks once more whether your account is still linked to it")).clicked() {
                        claims::act(ui.ctx(), &c.user, Do::Recheck);
                    }
                    let open = self.siege.mine.look.as_deref() == Some(c.user.as_str());
                    if ui.add_enabled(!c.stale, ghost_button("How it looks")).on_disabled_hover_text(tx("Verify it again first")).clicked() {
                        self.siege.mine.look = (!open).then(|| c.user.clone());
                    }
                    let sure = self.siege.mine.sure.as_deref() == Some(c.user.as_str());
                    if ui.add(ghost_button(if sure { "Press again to give it up" } else { "Remove" })).on_hover_text(tx("It is nobody's in Padloom then, and can be claimed again")).clicked() {
                        self.siege.mine.sure = (!sure).then(|| c.user.clone());
                        if sure {
                            claims::act(ui.ctx(), &c.user, Do::Remove);
                        }
                    }
                });
                if self.siege.mine.look.as_deref() == Some(c.user.as_str()) && !c.stale {
                    looks(ui, c);
                }
            });
            ui.add_space(4.0);
        });
    }
}

/// The colour and the banner of a profile, and whether others see that it was claimed.
fn looks(ui: &mut egui::Ui, c: &Owned) {
    let mut to = c.look.clone();
    let tint = c.look.accent.map_or_else(accent, rgb);
    ui.add_space(10.0);
    ui.label(rt("Colour").size(12.5).color(muted()));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(7.0, 7.0);
        if claim::swatch(ui, vec2(30.0, 30.0), to.accent.is_none(), tr("None"), claim::none_of) {
            to.accent = None;
        }
        for colour in COLOURS {
            if claim::swatch(ui, vec2(30.0, 30.0), to.accent == Some(colour), "", |p, r| { p.rect_filled(r, Rounding::same(6.0), rgb(colour)); }) {
                to.accent = Some(colour);
            }
        }
    });
    ui.add_space(6.0);
    ui.label(rt("Banner").size(12.5).color(muted()));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(7.0, 7.0);
        if claim::swatch(ui, vec2(84.0, 36.0), to.banner.is_none(), tr("Their picture"), claim::none_of) {
            to.banner = None;
        }
        for name in claims::BANNERS {
            if claim::swatch(ui, vec2(84.0, 36.0), to.banner.as_deref() == Some(name), "", |p, r| claim::banner(p, r, Rounding::same(6.0), name, tint)) {
                to.banner = Some(name.into());
            }
        }
    });
    ui.add_space(6.0);
    let mut shown = !to.hidden;
    setting_row(ui, "Let others see the mark", "Turned off, nobody else sees that the profile was claimed, nor how you have it look.", |ui| toggle(ui, &mut shown));
    to.hidden = !shown;
    ui.label(rt("Only how the profile looks can be changed. Ranks, matches and every other figure come from the game.").size(12.0).color(muted()));
    if to != c.look {
        claims::act(ui.ctx(), &c.user, Do::Look(to));
    }
}

/// A day as the rest of the tracker writes it.
fn day(at: u64) -> String {
    crate::tracker::long_day(&crate::tracker::local_day(at as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_can_be_read_where_it_shows() {
        for c in COLOURS {
            assert!(contrast(rgb(c), Palette::DEFAULT.card) >= 3.0, "{c:?}");
        }
    }
}

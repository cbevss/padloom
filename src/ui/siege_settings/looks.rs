//! The picture beside the settings that shows what they do, and the ready looks to begin from.
//! Both are the real panel, drawn from made-up rounds by `siege::preview`.

use super::super::theme::*;
use super::super::tracker_look::*;
use super::Ui;
use super::controls::{cut, heading, link, ring};
use crate::siege::cfg::{BoardTab, Cfg, Looks, Preset, Which};
use crate::siege::preview::{self, Pose};
use crate::siege::table::Part;
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke, TextureHandle, Vec2, pos2, vec2};
use std::time::{Duration, Instant};

/// From this width on there is room for the picture beside the settings.
pub(super) const BESIDE: f32 = 740.0;
/// A picture is drawn anew this often at most, however fast a slider is moved.
const AGAIN: Duration = Duration::from_millis(100);
/// What is left around the panel of the clear edge its shadow falls on.
const AROUND: f32 = 14.0;

/// Whether a section has a picture.
pub(super) fn shows(part: Part) -> bool {
    first_pose(part).is_some()
}

/// Whether the picture has room beside the settings, where the page is that wide. The scoreboard
/// and the application overlay are too large for that, and stand above them when asked for.
pub(super) fn beside(part: Part) -> bool {
    first_pose(part).is_some_and(|p| p.of() == Which::Report)
}

/// The picture a section begins with.
fn first_pose(part: Part) -> Option<Pose> {
    match part {
        Part::Report | Part::Looks | Part::Hide => Some(Pose::Fights),
        Part::Detail => Some(Pose::Fight),
        Part::Board | Part::Columns | Part::Rounds | Part::People => Some(Pose::Match),
        Part::App => Some(Pose::Home),
        Part::Live => Some(Pose::Live),
        _ => None,
    }
}

/// Whether something is to be seen at all, as it is set: a player's details only where a click on
/// them doesn't open their profile.
fn seen(c: &Cfg, pose: Pose) -> bool {
    pose != Pose::Details || c.board.details && !c.app.on
}

/// The pictures there are to a section, with their names.
fn poses(part: Part) -> Vec<(Pose, &'static str)> {
    let some = |which: Which, of: &[Pose]| Pose::list(which).iter().filter(|p| of.contains(&p.0)).copied().collect::<Vec<_>>();
    match part {
        Part::Live => some(Which::App, &[Pose::Live]),
        Part::Board | Part::Columns | Part::Rounds | Part::People => Pose::list(Which::Board).to_vec(),
        Part::App => Pose::list(Which::App).to_vec(),
        // What goes for all of them shows on all of them.
        Part::Looks | Part::Hide => [some(Which::Report, &[Pose::Fights, Pose::Lobby, Pose::Round, Pose::Fight, Pose::Player]), some(Which::Board, &[Pose::Match, Pose::Career, Pose::History, Pose::Details]), Pose::list(Which::App).to_vec()].concat(),
        _ => Pose::list(Which::Report).to_vec(),
    }
}

/// The picture as it was drawn last, and what it was drawn from.
#[derive(Default)]
pub(super) struct Film {
    texture: Option<TextureHandle>,
    of: Option<(Pose, Cfg, crate::lang::Lang, [u32; 2])>,
    at: Option<Instant>,
}

/// The settings a picture depends on, without all the sets that are kept along with them.
fn bare(c: &Cfg) -> Cfg {
    Cfg {
        looks: c.looks.clone(),
        report: c.report.clone(),
        detail: c.detail.clone(),
        hide: c.hide.clone(),
        presence: c.presence.clone(),
        speed: c.speed.clone(),
        keys: c.keys.clone(),
        touch: c.touch.clone(),
        board: c.board.clone(),
        columns: c.columns.clone(),
        rounds: c.rounds.clone(),
        live: c.live.clone(),
        app: c.app.clone(),
        ..Default::default()
    }
}

/// How wide a panel is in its own measure, how high where that never changes, and how large.
fn stands(c: &Cfg, pose: Pose) -> ([f32; 2], f32) {
    let look = c.look(pose.of()).scale;
    match pose.of() {
        Which::Board => ([1218.0, 764.0], look),
        Which::App => ([c.app.wide, c.app.high], 1.0),
        Which::Report if pose.beside() => ([c.detail.wide, 0.0], look * c.detail.scale),
        Which::Report => ([c.looks.report_wide, 0.0], look),
    }
}

impl Film {
    /// Draws the picture if anything it shows has changed, and not too often.
    fn catch_up(&mut self, ctx: &egui::Context, pose: Pose, c: &Cfg, scale: f32, room: f32) {
        let now = (pose, bare(c), crate::lang::now(), [(scale * 1000.0) as u32, room as u32]);
        if self.of.as_ref() == Some(&now) {
            return;
        }
        if let Some(left) = self.at.and_then(|at| AGAIN.checked_sub(at.elapsed())).filter(|_| self.texture.is_some()) {
            ctx.request_repaint_after(left);
            return;
        }
        let picture = match pose.of() {
            Which::Report => preview::report(pose, &now.1, scale, room),
            Which::Board => preview::board(pose, &now.1, scale),
            Which::App => preview::app(pose, &now.1, scale),
        };
        self.at = Some(Instant::now());
        self.of = Some(now);
        self.texture = picture.map(|p| texture(ctx, "siege-preview", p));
    }
}

fn texture(ctx: &egui::Context, name: &str, (w, h, dots): preview::Picture) -> TextureHandle {
    ctx.load_texture(name, egui::ColorImage::from_rgba_premultiplied([w, h], &dots), egui::TextureOptions::LINEAR)
}

/// The picture with its own line above it: which page of the report, and that nobody on it is
/// real.
pub(super) fn preview(ui: &mut egui::Ui, part: Part, c: &Cfg, st: &mut Ui, room: Vec2) {
    let Some(first) = first_pose(part) else { return };
    let mut pose = st.pose.filter(|p| p.0 == part && seen(c, p.1)).map_or(first, |p| p.1);
    // The columns are those of one page or the other: that one is shown.
    let career = part == Part::Columns && st.columns == BoardTab::Career;
    if part == Part::Columns {
        pose = if career { Pose::Career } else { Pose::Match };
    }
    ui.spacing_mut().interact_size.y = CTL_H - 6.0;
    ui.horizontal(|ui| {
        ui.label(bold(plain(tr("Preview"))).size(13.5).color(ink()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let all: Vec<_> = poses(part).into_iter().filter(|p| seen(c, p.0)).collect();
            if part == Part::Columns || all.len() < 2 {
                return;
            }
            let shown = all.iter().find(|p| p.0 == pose).map_or("", |p| p.1);
            egui::ComboBox::from_id_salt("siege-preview-page").width(130.0).height(320.0).selected_text(ts(shown)).show_ui(ui, |ui| {
                for (p, name) in all {
                    ui.selectable_value(&mut pose, p, ts(name));
                }
            });
        });
    });
    st.pose = Some((part, pose));
    ui.add_space(4.0);
    let foot = 24.0;
    let high = (room.y - (CTL_H - 6.0) - 20.0 - foot).max(120.0);
    let (stage, _) = ui.allocate_exact_size(vec2(room.x, high), Sense::hover());
    let ([own, tall], look) = stands(c, pose);
    let mut fit = (stage.width() / ((own + 2.0 * AROUND) * look)).min(1.0);
    if tall > 0.0 {
        fit = fit.min(stage.height() / ((tall + 2.0 * AROUND) * look));
    }
    let zoom = look * fit;
    let dot = ui.ctx().pixels_per_point();
    let edge = preview::edge(c, pose);
    // A clear edge narrower than what is left around is made up for by the wall behind it.
    let short = (AROUND - edge).max(0.0) * zoom;
    st.film.catch_up(ui.ctx(), pose, c, zoom * dot, (stage.height() / zoom + 2.0 * (edge - AROUND)).floor());
    let Some(t) = &st.film.texture else {
        note(ui, tr("There is nothing to draw with these settings."), muted());
        return;
    };
    // The picture may still be the last one: it is shown as large as it was made.
    let cut_off = (edge - AROUND).max(0.0) * zoom;
    let whole = t.size_vec2() / dot;
    let size = (whole - Vec2::splat(2.0 * cut_off)).max(Vec2::splat(1.0));
    let top = if tall > 0.0 { short } else { 0.0 };
    let r = Rect::from_min_size(pos2(stage.left() + ((stage.width() - size.x) / 2.0).max(0.0), stage.top() + top), size.min(stage.size()));
    let behind = Rect::from_min_max(stage.min, pos2(stage.right(), r.bottom() + top));
    wall(ui, behind);
    let uv = Rect::from_min_size((Vec2::splat(cut_off) / whole).to_pos2(), r.size() / whole);
    ui.painter().image(t.id(), r, uv, Color32::WHITE);
    let says = if fit < 0.995 { crate::tf!("Made-up players. Shown at {} % of its size.", (fit * 100.0).round()) } else { tr("Made-up players, at the size it has on a screen 1080 high.").to_string() };
    let foot = Rect::from_min_size(pos2(stage.left(), behind.bottom() + 5.0), vec2(stage.width(), 20.0));
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(Layout::right_to_left(Align::Center)));
    // Where it had to be made that much smaller there is the game's own screen to see it on.
    if fit < 0.8 && link(&mut line, "See it at its full size") {
        crate::siege::editor::open_on(pose);
    }
    let left = line.available_rect_before_wrap();
    cut(ui, pos2(stage.left(), foot.center().y), Align2::LEFT_CENTER, says, FontId::proportional(12.0), faint(), left.width() - 12.0);
    ui.advance_cursor_after_rect(foot);
}

/// The defuser's warning as it was drawn last, and what it was drawn from.
#[derive(Default)]
pub(super) struct Warning(Option<(TextureHandle, Vec2, WarningOf)>);

type WarningOf = (Cfg, crate::siege::cfg::DropSize, crate::lang::Lang, f32);

/// The warning about the defuser as it looks over the game, and what it can be told from.
pub(super) fn warning(ui: &mut egui::Ui, c: &Cfg, st: &mut Ui) {
    let dot = ui.ctx().pixels_per_point();
    let of = (bare(c), c.defuser.size, crate::lang::now(), dot);
    if st.warning.0.as_ref().is_none_or(|w| w.2 != of) {
        let s = crate::siege::defuser::draw(c, crate::siege::defuser::scale(c, dot));
        // The dots of a panel are blue first.
        let dots: Vec<u8> = s.dots.chunks_exact(4).flat_map(|d| [d[2], d[1], d[0], d[3]]).collect();
        let size = vec2(s.w as f32, s.h as f32) / dot;
        st.warning.0 = Some((texture(ui.ctx(), "siege-defuser", (s.w as usize, s.h as usize, dots)), size, of));
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
    wall(ui, r);
    if let Some((t, size, _)) = &st.warning.0 {
        let much = if c.defuser.on { 1.0 } else { 0.35 };
        ui.painter().image(t.id(), Rect::from_center_size(r.center(), *size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(much));
    }
    ui.add_space(6.0);
    note(ui, tr("At the size it has on a screen 1080 high. It needs a match that can be followed live on this PC: from Siege's own replays Padloom only learns of a dropped defuser once the round is over."), muted());
    ui.add_space(GAP);
}

/// Something behind the panel, to see how much it lets through: a wall with a window in it, in
/// the flat colours of the game.
fn wall(ui: &egui::Ui, r: Rect) {
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, Rounding::same(8.0), Color32::from_rgb(0x4A, 0x42, 0x3B));
    let floor = Rect::from_min_max(pos2(r.left(), r.bottom() - r.height() * 0.22), r.max);
    p.rect_filled(floor, Rounding { nw: 0.0, ne: 0.0, sw: 8.0, se: 8.0 }, Color32::from_rgb(0x33, 0x2E, 0x2A));
    let light = Rect::from_min_size(r.min + vec2(r.width() * 0.58, r.height() * 0.10), vec2(r.width() * 0.30, r.height() * 0.36));
    p.rect_filled(light, Rounding::same(2.0), Color32::from_rgb(0x8E, 0x99, 0x9C));
    p.vline(light.center().x, light.y_range(), Stroke::new(4.0_f32, Color32::from_rgb(0x3A, 0x34, 0x2F)));
}

/// The ready looks, each with a small picture of its own.
#[derive(Default)]
pub(super) struct Presets {
    pictures: Vec<TextureHandle>,
    dot: f32,
    /// The look before the last one was chosen, to go back to it.
    before: Option<Looks>,
}

fn with(preset: Preset) -> Cfg {
    let mut c = Cfg::default();
    preset.put(&mut c);
    c
}

/// Which of the ready looks these settings are, if they are one.
fn chosen(looks: &Looks) -> Option<Preset> {
    Preset::ALL.iter().copied().find(|p| with(*p).looks == *looks)
}

const TILE: f32 = 78.0;

pub(super) fn presets(ui: &mut egui::Ui, c: &mut Cfg, st: &mut Ui) {
    let dot = ui.ctx().pixels_per_point();
    if st.presets.dot != dot {
        (st.presets.dot, st.presets.pictures) = (dot, Vec::new());
    }
    // One a frame, so that opening the page doesn't wait for all of them.
    if let Some(next) = Preset::ALL.get(st.presets.pictures.len()) {
        if let Some(p) = preview::picture(Which::Report, &with(*next), SMALL * dot) {
            st.presets.pictures.push(texture(ui.ctx(), &format!("siege-preset-{}", next.place()), p));
        }
        ui.ctx().request_repaint();
    }
    heading(ui, "Presets");
    let now = chosen(&c.looks);
    let across = if ui.available_width() >= 330.0 { 3 } else { 2 };
    let gap = 8.0;
    let wide = (ui.available_width() - gap * (across - 1) as f32) / across as f32;
    let mut pick = None;
    egui::Grid::new("siege-presets").spacing(vec2(gap, gap)).show(ui, |ui| {
        for (n, preset) in Preset::ALL.iter().enumerate() {
            let picture = st.presets.pictures.get(n);
            if tile(ui, wide, *preset, picture, now == Some(*preset)) {
                pick = Some(*preset);
            }
            if n % across == across - 1 {
                ui.end_row();
            }
        }
    });
    if let Some(preset) = pick.filter(|p| now != Some(*p)) {
        // A look that is one of the ready ones needs no way back.
        st.presets.before = now.is_none().then(|| c.looks.clone()).or(st.presets.before.take());
        preset.put(c);
    }
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        note(ui, tr(if now.is_some() { "Everything below can be changed from there." } else { "A look of your own. A preset puts its sizes and colours in place of these." }), muted());
        if let Some(before) = st.presets.before.clone()
            && before != c.looks
            && link(ui, "Back to your own look")
        {
            c.looks = before;
            st.presets.before = None;
        }
    });
    ui.add_space(GAP);
}

/// How much of its size the panel has on a tile.
const SMALL: f32 = 0.5;

/// One ready look: the top of the panel as it would be, and its name.
fn tile(ui: &mut egui::Ui, wide: f32, preset: Preset, picture: Option<&TextureHandle>, on: bool) -> bool {
    let p = pal();
    let (r, response) = ui.allocate_exact_size(vec2(wide, TILE + 26.0), Sense::click());
    let round = Rounding::same(8.0);
    ui.painter().rect_filled(r, round, p.card);
    let top = Rect::from_min_size(r.min, vec2(wide, TILE));
    ui.painter().rect_filled(top, Rounding { nw: 8.0, ne: 8.0, sw: 0.0, se: 0.0 }, Color32::from_rgb(0x4A, 0x42, 0x3B));
    if let Some(t) = picture {
        let paint = ui.painter().with_clip_rect(top.intersect(ui.clip_rect()));
        let size = t.size_vec2() / ui.ctx().pixels_per_point();
        let edge = preview::edge(&with(preset), Pose::Fights) * SMALL * with(preset).looks.report.scale;
        paint.image(t.id(), Rect::from_min_size(top.min + vec2(12.0 - edge, 10.0 - edge), size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    let edge = if on { p.accent } else if response.hovered() { p.hover_stroke } else { p.border };
    ui.painter().rect_stroke(r, round, Stroke::new(if on { 1.5_f32 } else { 1.0 }, edge));
    ring(ui, &response, 10.0);
    cut(ui, pos2(r.left() + 10.0, r.bottom() - 13.0), Align2::LEFT_CENTER, tr(Preset::NAMES[preset.place()]).to_string(), FontId::proportional(12.5), if on { ink() } else { muted() }, wide - 18.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ready_look_is_known_again_and_a_changed_one_isnt() {
        for p in Preset::ALL {
            let mut c = with(*p);
            assert_eq!(chosen(&c.looks), Some(*p));
            c.looks.report.scale += 0.01;
            assert_eq!(chosen(&c.looks), None);
        }
    }

    #[test]
    fn the_picture_follows_what_it_shows_and_nothing_else() {
        let mut c = Cfg::default();
        let was = bare(&c);
        c.add("Mine");
        c.notes.stay = 9.0;
        assert!(bare(&c) == was);
        c.detail.compact = true;
        assert!(bare(&c) != was);
    }

    #[test]
    fn every_section_with_a_picture_begins_with_one_it_has() {
        for part in Part::ALL.iter().copied().filter(|p| shows(*p)) {
            let all = poses(part);
            assert!(all.iter().any(|p| Some(p.0) == first_pose(part)), "{part:?}");
        }
        assert!(beside(Part::Report) && !beside(Part::Board) && shows(Part::Board) && !shows(Part::Sets));
    }
}

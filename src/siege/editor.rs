//! Arranging the panels where they stand: over the game, or over the desk when no game is on.
//! What is dragged about are the real drawings of made-up rounds. Nothing counts before it is
//! saved, and nothing of a match is looked at or changed. What happens to the layout is in
//! `Edit`, which knows no windows; the windows are at the end.

use super::cfg::{Cfg, Place, Which};
use super::health::screen_name;
use super::ink::{At, Colour, Face, Ink, set};
use super::kit::{self, Area, Pal, Sheet, Way, inside, mix};
use super::preview::{self, Pose, Scene};
use super::spot::{self, Guide, Screen};
use super::windows::{Panel, pointer, primary_down};
use super::show;
use crate::lang::tr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const ALL: [Which; 3] = [Which::Report, Which::Board, Which::App];

fn name(which: Which) -> &'static str {
    tr(match which {
        Which::Report => "Damage report",
        Which::Board => "Scoreboard",
        Which::App => "Application overlay",
    })
}

/// Everything of the settings that is arranged here, and nothing else of them.
#[derive(Clone, PartialEq, Debug)]
pub struct Layout {
    place: Place,
    monitor: String,
    scale: [f32; 3],
    report: f32,
    app: [f32; 2],
}

impl Layout {
    pub fn of(c: &Cfg) -> Layout {
        Layout { place: c.place.clone(), monitor: c.general.monitor.clone(), scale: [c.looks.report.scale, c.looks.board.scale, c.looks.app.scale], report: c.looks.report_wide, app: [c.app.wide, c.app.high] }
    }

    pub fn put(&self, c: &mut Cfg) {
        (c.place, c.general.monitor) = (self.place.clone(), self.monitor.clone());
        [c.looks.report.scale, c.looks.board.scale, c.looks.app.scale] = self.scale;
        c.looks.report_wide = self.report;
        [c.app.wide, c.app.high] = self.app;
    }
}

/// What there is on the bar.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hot {
    /// By anything else on it, it is dragged.
    Bar,
    Pick(Which),
    Show(Which),
    Page(bool),
    Size(bool),
    Monitor(bool),
    Undo,
    Reset,
    ResetAll,
    Cancel,
    Save,
}

#[derive(Clone, PartialEq, Debug)]
enum Grab {
    /// By where on it: the bar, or a panel.
    Bar([i32; 2]),
    Panel([i32; 2]),
    /// An edge or a corner: which way it is, how it was then, and where the pointer was.
    Edge { side: [i32; 2], from: Area, was: Layout, at: [i32; 2] },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    Cancel,
    Save,
}

pub struct Edit {
    pub cfg: Cfg,
    pub screens: Vec<Screen>,
    pub screen: Screen,
    pub which: Which,
    pub shown: [bool; 3],
    page: [usize; 3],
    scenes: [Option<(String, Scene)>; 3],
    undo: Vec<Layout>,
    /// As it was before what is being dragged was taken hold of.
    before: Option<Layout>,
    grab: Option<Grab>,
    guides: Vec<Guide>,
    /// Where the bar was dragged to.
    bar: Option<[i32; 2]>,
    bar_size: [i32; 2],
    over: Option<Hot>,
    nudged: Option<Instant>,
}

/// How many steps back there are.
const STEPS: usize = 60;
/// How near to an edge or a corner takes hold of it, in the panels' measure.
const NEAR: f32 = 9.0;

impl Edit {
    pub fn new(cfg: &Cfg, screens: Vec<Screen>, screen: Screen) -> Edit {
        let mut e = Edit { cfg: cfg.clone(), screens, screen, which: Which::Report, shown: [true, true, false], page: [0; 3], scenes: [None, None, None], undo: Vec::new(), before: None, grab: None, guides: Vec::new(), bar: None, bar_size: [0; 2], over: None, nudged: None };
        e.draw();
        e
    }

    pub fn unit(&self) -> f32 {
        spot::unit(&self.cfg, &self.screen)
    }

    pub fn pose(&self, which: Which) -> Pose {
        Pose::list(which)[self.page[which as usize]].0
    }

    /// Draws what is shown and isn't drawn yet as it now is.
    fn draw(&mut self) {
        for which in ALL.into_iter().filter(|w| self.shown[*w as usize]) {
            let n = which as usize;
            let l = Layout::of(&self.cfg);
            let own = match which {
                Which::Report => format!("{} {}", l.scale[0], l.report),
                Which::Board => format!("{} {}", l.scale[1], l.scale[0]),
                Which::App => format!("{} {} {:?}", l.scale[2], l.scale[0], l.app),
            };
            let key = format!("{own} {:?} {:?} {}", self.pose(which), self.screen.area, self.unit());
            if self.scenes[n].as_ref().is_none_or(|s| s.0 != key) {
                self.scenes[n] = preview::scene(self.pose(which), &self.cfg, self.screen.area, self.unit()).map(|s| (key, s));
            }
        }
    }

    pub fn scene(&self, which: Which) -> Option<&Scene> {
        self.scenes[which as usize].as_ref().map(|s| &s.1).filter(|_| self.shown[which as usize])
    }

    fn size(&self, which: Which) -> [f32; 2] {
        self.scenes[which as usize].as_ref().map_or([1.0; 2], |s| s.1.size().map(|v| v as f32))
    }

    /// Where a panel stands.
    pub fn area(&self, which: Which) -> Area {
        let size = self.size(which);
        let [x, y] = spot::stand(&spot::of(&spot::spots(&self.cfg.place, &self.screen), which), self.screen.area, size, self.unit(), self.cfg.place.inside);
        [x, y, x + size[0] as i32, y + size[1] as i32]
    }

    fn set_down(&mut self, which: Which, corner: [i32; 2]) {
        let (size, unit) = (self.size(which), self.unit());
        let mut spots = spot::spots(&self.cfg.place, &self.screen);
        let one = spot::of_mut(&mut spots, which);
        *one = spot::settled(spot::dropped(one, self.screen.area, size, corner), self.screen.area, size, unit, self.cfg.place.inside);
        spot::set_spots(&mut self.cfg.place, &self.screen, spots);
    }

    // ---- the mouse ----

    /// The handles of the panel in hand: which way each is, and its middle.
    pub fn handles(&self) -> Vec<([i32; 2], [i32; 2])> {
        if !self.shown[self.which as usize] {
            return Vec::new();
        }
        let a = self.area(self.which);
        let at = |s: i32, from: i32, to: i32| match s {
            -1 => from,
            0 => (from + to) / 2,
            _ => to,
        };
        let edges = |s: &[i32; 2]| match self.which {
            _ if *s == [0, 0] => false,
            // Its height is as much as there is in it, and the scoreboard keeps its shape.
            Which::Report => s[0] != 0,
            Which::Board => s[0] != 0 && s[1] != 0,
            Which::App => true,
        };
        (-1..=1).flat_map(|y| (-1..=1).map(move |x| [x, y])).filter(edges).map(|s| (s, [at(s[0], a[0], a[2]), at(s[1], a[1], a[3])])).collect()
    }

    fn handle_at(&self, at: [i32; 2]) -> Option<[i32; 2]> {
        let near = NEAR * self.unit().max(0.8);
        self.handles().into_iter().find(|(_, h)| (h[0] - at[0]).abs() as f32 <= near && (h[1] - at[1]).abs() as f32 <= near).map(|h| h.0)
    }

    /// Where the bar stands: below in the middle until it is dragged.
    pub fn bar_at(&self) -> [i32; 2] {
        let (a, [w, h]) = (self.screen.area, self.bar_size);
        let edge = (20.0 * self.unit()) as i32;
        let [x, y] = self.bar.unwrap_or([(a[0] + a[2] - w) / 2, a[3] - h - edge]);
        [x.min(a[2] - w).max(a[0]), y.min(a[3] - h).max(a[1])]
    }

    pub fn press(&mut self, at: [i32; 2], bar: &Sheet<Hot>) -> Option<End> {
        let from = self.bar_at();
        if let Some(hot) = bar.under((at[0] - from[0], at[1] - from[1])) {
            if hot == Hot::Bar {
                self.grab = Some(Grab::Bar([at[0] - from[0], at[1] - from[1]]));
                return None;
            }
            return self.click(hot);
        }
        self.before = Some(Layout::of(&self.cfg));
        if let Some(side) = self.handle_at(at) {
            self.grab = Some(Grab::Edge { side, from: self.area(self.which), was: Layout::of(&self.cfg), at });
            return None;
        }
        // The one in hand lies over the others.
        let order = [self.which].into_iter().chain(ALL.into_iter().filter(|w| *w != self.which));
        let hit = order.filter(|w| self.shown[*w as usize]).find(|w| inside(&self.area(*w), (at[0], at[1])));
        if let Some(which) = hit {
            self.which = which;
            let a = self.area(which);
            self.grab = Some(Grab::Panel([at[0] - a[0], at[1] - a[1]]));
        }
        None
    }

    /// The pointer is there with the button down. `free` has nothing snap.
    pub fn drag(&mut self, at: [i32; 2], free: bool) {
        match self.grab.clone() {
            Some(Grab::Bar(by)) => {
                self.bar = Some([at[0] - by[0], at[1] - by[1]]);
                self.bar = Some(self.bar_at());
            }
            Some(Grab::Panel(by)) => {
                let (which, size, unit) = (self.which, self.size(self.which), self.unit());
                let corner = [at[0] - by[0], at[1] - by[1]];
                let others: Vec<Area> = ALL.into_iter().filter(|w| *w != which && self.shown[*w as usize]).map(|w| self.area(w)).collect();
                let margin = spot::of(&spot::spots(&self.cfg.place, &self.screen), which).margin;
                let (to, guides) = if free { (corner, Vec::new()) } else { spot::snap(&self.cfg.place, self.screen.area, size, corner, unit, margin, &others) };
                self.guides = if self.cfg.place.guides { guides } else { Vec::new() };
                self.set_down(which, to);
            }
            Some(Grab::Edge { side, from, was, at: start }) => self.stretch(side, from, &was, [at[0] - start[0], at[1] - start[1]]),
            None => {}
        }
    }

    /// An edge or a corner was pulled so far. The one across from it stays where it is.
    fn stretch(&mut self, side: [i32; 2], from: Area, was: &Layout, by: [i32; 2]) {
        let (w, h) = ((from[2] - from[0]) as f32, (from[3] - from[1]) as f32);
        let (nw, nh) = (w + (by[0] * side[0]) as f32, h + (by[1] * side[1]) as f32);
        // How far along the diagonal a corner went.
        let both = ((w * nw + h * nh) / (w * w + h * h)).max(0.05);
        let corner = side[0] != 0 && side[1] != 0;
        let mut l = Layout { place: self.cfg.place.clone(), ..was.clone() };
        let n = self.which as usize;
        match self.which {
            Which::Report if !corner => l.report = was.report * nw / w,
            Which::App if was.place.aspect => {
                let much = if corner { both } else if side[0] != 0 { nw / w } else { nh / h };
                l.app = was.app.map(|v| v * much.max(0.05));
            }
            Which::App => l.app = [was.app[0] * (nw / w).max(0.05), was.app[1] * (nh / h).max(0.05)],
            // One look for all of them has one size for all of them.
            _ if self.cfg.looks.linked => l.scale[0] = was.scale[0] * both,
            _ => l.scale[n] = was.scale[n] * both,
        }
        l.put(&mut self.cfg);
        self.cfg.check();
        self.draw();
        let size = self.size(self.which).map(|v| v as i32);
        let at = [if side[0] < 0 { from[2] - size[0] } else { from[0] }, if side[1] < 0 { from[3] - size[1] } else { from[1] }];
        self.set_down(self.which, at);
    }

    pub fn release(&mut self) {
        self.grab = None;
        self.guides.clear();
        self.done_with();
    }

    /// Keeps the way back to before, if anything came of it.
    fn done_with(&mut self) {
        if let Some(before) = self.before.take().filter(|b| *b != Layout::of(&self.cfg)) {
            self.undo.push(before);
            let much = self.undo.len().saturating_sub(STEPS);
            self.undo.drain(..much);
        }
    }

    pub fn holds(&self) -> bool {
        self.grab.is_some()
    }

    fn changed(&mut self, f: impl FnOnce(&mut Self)) {
        self.before = Some(Layout::of(&self.cfg));
        f(self);
        self.cfg.check();
        self.draw();
        self.done_with();
    }

    /// Only that panel, as that.
    fn turn_to(&mut self, pose: Pose) {
        self.which = pose.of();
        self.shown = ALL.map(|w| w == self.which);
        self.page[self.which as usize] = Pose::list(self.which).iter().position(|p| p.0 == pose).unwrap_or(0);
        self.draw();
    }

    fn click(&mut self, hot: Hot) -> Option<End> {
        let which = self.which;
        match hot {
            Hot::Bar => {}
            Hot::Pick(w) => {
                (self.which, self.shown[w as usize]) = (w, true);
                self.draw();
            }
            Hot::Show(w) => {
                self.shown[w as usize] ^= true;
                if self.shown[w as usize] {
                    self.which = w;
                } else if let Some(other) = ALL.into_iter().find(|o| w == self.which && self.shown[*o as usize]) {
                    self.which = other;
                }
                self.draw();
            }
            Hot::Page(on) => {
                let many = Pose::list(which).len();
                let n = &mut self.page[which as usize];
                *n = (*n + if on { 1 } else { many - 1 }) % many;
                self.shown[which as usize] = true;
                self.draw();
            }
            Hot::Size(up) => self.changed(|e| {
                let n = if e.cfg.looks.linked { 0 } else { which as usize };
                let mut l = Layout::of(&e.cfg);
                l.scale[n] = ((l.scale[n] * 20.0).round() + if up { 1.0 } else { -1.0 }) / 20.0;
                l.put(&mut e.cfg);
            }),
            Hot::Monitor(on) => {
                // First the game's own, whichever that is, then each there is.
                let names: Vec<String> = std::iter::once(String::new()).chain(self.screens.iter().map(|s| s.name.clone())).collect();
                let now = names.iter().position(|n| *n == self.cfg.general.monitor).unwrap_or(0);
                let to = names[(now + if on { 1 } else { names.len() - 1 }) % names.len()].clone();
                self.changed(|e| e.cfg.general.monitor = to);
                self.bar = None;
            }
            Hot::Undo => {
                if let Some(l) = self.undo.pop() {
                    l.put(&mut self.cfg);
                    self.draw();
                }
            }
            Hot::Reset => self.changed(|e| e.reset(which)),
            Hot::ResetAll => self.changed(|e| ALL.into_iter().for_each(|w| e.reset(w))),
            Hot::Cancel => return Some(End::Cancel),
            Hot::Save => return Some(End::Save),
        }
        None
    }

    /// A panel as every Padloom has it to begin with.
    fn reset(&mut self, which: Which) {
        let (first, mut l) = (Layout::of(&Cfg::default()), Layout::of(&self.cfg));
        let mut spots = spot::spots(&l.place, &self.screen);
        *spot::of_mut(&mut spots, which) = spot::of(&first.place.spots, which);
        spot::set_spots(&mut l.place, &self.screen, spots);
        l.scale[which as usize] = first.scale[which as usize];
        match which {
            Which::Report => l.report = first.report,
            Which::App => l.app = first.app,
            Which::Board => {}
        }
        l.put(&mut self.cfg);
    }

    /// The arrow keys: so many dots across and down. A row of them is one step back.
    pub fn nudge(&mut self, by: [i32; 2], now: Instant) {
        if self.grab.is_some() || !self.shown[self.which as usize] {
            return;
        }
        let a = self.area(self.which);
        let goes_on = self.nudged.is_some_and(|t| now.duration_since(t) < Duration::from_millis(900));
        self.nudged = Some(now);
        self.before = (!goes_on).then(|| Layout::of(&self.cfg));
        self.set_down(self.which, [a[0] + by[0], a[1] + by[1]]);
        self.done_with();
    }

    /// The settings were changed elsewhere meanwhile: all but the layout is taken over.
    pub fn told(&mut self, cfg: &Cfg) {
        let mine = Layout::of(&self.cfg);
        self.cfg = cfg.clone();
        mine.put(&mut self.cfg);
        self.scenes = [None, None, None];
        self.draw();
    }

    // ---- the drawing ----

    /// What is behind the panels: the game, darker, with the lines things line up with.
    pub fn backdrop(&self) -> Vec<u8> {
        let a = self.screen.area;
        let (w, h) = ((a[2] - a[0]) as usize, (a[3] - a[1]) as usize);
        let mut dots = [0u8, 0, 0, 0x96].repeat(w * h);
        let mut line = |g: &Guide, colour: Colour, much: f32| {
            let own = [colour[2], colour[1], colour[0]].map(|v| (v as f32 * much) as u8);
            let paint = [own[0], own[1], own[2], ((1.0 - (1.0 - much) * (1.0 - 0x96 as f32 / 255.0)) * 255.0) as u8];
            let at = (g.at - if g.upright { a[0] } else { a[1] }).clamp(0, if g.upright { w } else { h } as i32 - 1) as usize;
            if g.upright {
                (0..h).for_each(|y| dots[(y * w + at) * 4..][..4].copy_from_slice(&paint));
            } else {
                dots[at * w * 4..(at + 1) * w * 4].chunks_exact_mut(4).for_each(|d| d.copy_from_slice(&paint));
            }
        };
        if self.cfg.place.guides {
            for g in [Guide { upright: true, at: (a[0] + a[2]) / 2 }, Guide { upright: false, at: (a[1] + a[3]) / 2 }] {
                line(&g, [255; 3], 0.22);
            }
            for g in &self.guides {
                line(g, self.cfg.looks.accent, 0.95);
            }
        }
        dots
    }

    /// A panel where it stands, with an edge around it when it is in hand.
    pub fn picture(&self, which: Which) -> Option<kit::Merged> {
        let s = self.scene(which)?;
        let a = self.area(which);
        let mut all = s.laid(&self.cfg, self.screen.area, self.unit(), [a[0], a[1]]);
        if which != self.which {
            return Some(all);
        }
        // Room for the handles, which stand half outside.
        let half = (4.0 * self.unit().max(0.8)).round() as i32;
        let clear = kit::Piece { dots: &[0, 0, 0, 0], w: 1, h: 1, at: [a[0] - half - 1, a[1] - half - 1], seen: 0.0 };
        let last = kit::Piece { at: [a[2] + half, a[3] + half], ..kit::Piece { dots: &[0, 0, 0, 0], w: 1, h: 1, at: [0; 2], seen: 0.0 } };
        let own = kit::Piece { dots: &all.dots, w: all.size[0], h: all.size[1], at: all.at, seen: 1.0 };
        all = kit::merge(&[own, clear, last]);
        let ([ox, oy], [w, h]) = (all.at, all.size);
        let mut fill = |r: Area, colour: Colour| {
            for y in (r[1] - oy).max(0)..(r[3] - oy).min(h) {
                for x in (r[0] - ox).max(0)..(r[2] - ox).min(w) {
                    all.dots[((y * w + x) * 4) as usize..][..4].copy_from_slice(&[colour[2], colour[1], colour[0], 255]);
                }
            }
        };
        let (accent, thick) = (self.cfg.looks.accent, (1.5 * self.unit()).round().max(1.0) as i32);
        for r in [[a[0], a[1], a[2], a[1] + thick], [a[0], a[3] - thick, a[2], a[3]], [a[0], a[1], a[0] + thick, a[3]], [a[2] - thick, a[1], a[2], a[3]]] {
            fill(r, accent);
        }
        for (_, [x, y]) in self.handles() {
            fill([x - half - 1, y - half - 1, x + half + 1, y + half + 1], [0x16, 0x17, 0x1A]);
            fill([x - half, y - half, x + half, y + half], accent);
        }
        Some(all)
    }

    /// The bar everything else is done with.
    pub fn draw_bar(&mut self) -> Sheet<Hot> {
        let p = Pal::of(&self.cfg, Which::Report);
        let unit = self.unit().max(0.62);
        let mut b = Bar { c: p.ink(WIDE, HIGH, unit), hots: vec![([0, 0, (WIDE * unit) as i32, (HIGH * unit) as i32], Hot::Bar)], p, over: self.over };
        let whole = [0.0, 0.0, WIDE, HIGH];
        b.c.clear(whole, 10.0);
        b.c.tint(whole, 10.0, b.p.panel, 0.98);
        b.c.frame(whole, 10.0, 1.0, mix(b.p.hair, [255; 3], 0.18), 1.0);
        // ---- which panel, and the end of it ----
        let mut x = 14.0;
        for w in ALL {
            x += b.panel(x, w, self.which == w, self.shown[w as usize]) + 6.0;
        }
        let save = b.button(WIDE - 14.0, 12.0, tr("Save"), Hot::Save, true, true);
        b.button(WIDE - 22.0 - save, 12.0, tr("Cancel"), Hot::Cancel, false, true);
        b.c.hair(0.0, 52.0, WIDE, b.p.hair);
        // ---- the one in hand ----
        let page = Pose::list(self.which)[self.page[self.which as usize]].1;
        b.turner(14.0, 196.0, tr(page), Hot::Page);
        let l = Layout::of(&self.cfg);
        let look = l.scale[if self.cfg.looks.linked { 0 } else { self.which as usize }];
        b.turner(222.0, 104.0, &format!("{} %", (look * 100.0).round()), Hot::Size);
        let shown = match self.screens.iter().find(|s| s.name == self.cfg.general.monitor) {
            Some(s) => screen_name(&s.name),
            None => tr("The game's own").to_string(),
        };
        b.turner(338.0, 156.0, &shown, Hot::Monitor);
        let all = b.button(WIDE - 14.0, 62.0, tr("Reset all"), Hot::ResetAll, false, true);
        let one = b.button(WIDE - 22.0 - all, 62.0, tr("Reset"), Hot::Reset, false, true);
        b.button(WIDE - 30.0 - all - one, 62.0, tr("Undo"), Hot::Undo, false, !self.undo.is_empty());
        // ---- where it stands, and how this is done ----
        let (a, from) = (self.area(self.which), self.screen.area);
        let facts = format!("X {}   Y {}   {} × {}", a[0] - from[0], a[1] - from[1], a[2] - a[0], a[3] - a[1]);
        let wide = b.c.words(set(Face::Strong, 12.0, b.p.text), &facts, 16.0, 114.0, At::Left, 300.0);
        let how = tr("Drag a panel to move it and its corners to size it. The arrow keys move it by a dot, with Shift by ten. Ctrl keeps it from snapping. The players are made up.");
        let ink = set(Face::Plain, 12.0, b.p.soft);
        for (n, line) in kit::wrap(&b.c, ink, how, WIDE - wide - 50.0).iter().take(2).enumerate() {
            b.c.words(ink, line, 34.0 + wide, 114.0 + n as f32 * 17.0, At::Left, WIDE - wide - 48.0);
        }
        let sheet = Sheet::of(b.c, whole, b.hots);
        self.bar_size = [sheet.w, sheet.h];
        sheet
    }

    /// What of the bar is under the pointer, so that it lights up. Says whether that changed.
    pub fn point(&mut self, at: [i32; 2], bar: &Sheet<Hot>) -> bool {
        let from = self.bar_at();
        let over = bar.under((at[0] - from[0], at[1] - from[1])).filter(|h| *h != Hot::Bar && self.grab.is_none());
        std::mem::replace(&mut self.over, over) != over
    }
}

const WIDE: f32 = 900.0;
const HIGH: f32 = 144.0;

struct Bar {
    c: Ink,
    p: Pal,
    hots: Vec<(Area, Hot)>,
    over: Option<Hot>,
}

impl Bar {
    fn hot(&mut self, [x, y, w, h]: [f32; 4], hot: Hot) {
        let s = self.c.scale;
        self.hots.push(([x, y, x + w, y + h].map(|v| (v * s).round() as i32), hot));
    }

    /// A panel's own button, with a box that says whether it is shown. Says how wide it came out.
    fn panel(&mut self, x: f32, which: Which, on: bool, shown: bool) -> f32 {
        let ink = set(Face::Strong, 13.0, if on { self.p.text } else { self.p.soft });
        let wide = self.c.wide(ink, name(which)).min(180.0) + 46.0;
        let lit = [Hot::Pick(which), Hot::Show(which)].map(|h| self.over == Some(h));
        if on || lit[0] {
            self.c.rect([x, 12.0, wide, 28.0], 6.0, if on { self.p.lit } else { self.p.raised });
        }
        let edge = if lit[1] { self.p.text } else if shown { self.p.accent } else { self.p.soft };
        self.c.frame([x + 10.0, 19.0, 14.0, 14.0], 3.0, 1.2, edge, 1.0);
        if shown {
            self.c.stroke(&[[x + 13.4, 26.4], [x + 16.2, 29.2], [x + 21.0, 23.2]], 1.7, edge);
        }
        self.c.words(ink, name(which), x + 32.0, 30.5, At::Left, wide - 42.0);
        self.hot([x, 12.0, wide, 28.0], Hot::Pick(which));
        self.hot([x, 12.0, 30.0, 28.0], Hot::Show(which));
        wide
    }

    /// A button that ends there. Says how wide it came out.
    fn button(&mut self, right: f32, y: f32, says: &str, hot: Hot, first: bool, can: bool) -> f32 {
        let lit = self.over == Some(hot) && can;
        let ground = match (first, lit) {
            (true, false) => self.p.accent,
            (true, true) => mix(self.p.accent, [255; 3], 0.18),
            (false, true) => self.p.lit,
            _ => self.p.raised,
        };
        let colour = if first { if kit::contrast([0x14; 3], ground) >= 4.5 { [0x14; 3] } else { [255; 3] } } else if can { self.p.text } else { mix(self.p.soft, self.p.panel, 0.55) };
        let ink = set(Face::Strong, 13.0, colour);
        let wide = self.c.wide(ink, says) + 26.0;
        self.c.rect([right - wide, y, wide, 28.0], 6.0, ground);
        self.c.words(ink, says, right - wide / 2.0, y + 18.5, At::Middle, wide);
        if can {
            self.hot([right - wide, y, wide, 28.0], hot);
        }
        wide
    }

    /// Something to turn to the one before or the one after.
    fn turner(&mut self, x: f32, wide: f32, says: &str, hot: fn(bool) -> Hot) {
        self.c.rect([x, 62.0, wide, 28.0], 6.0, self.p.raised);
        for (on, at) in [(false, x), (true, x + wide - 24.0)] {
            let lit = self.over == Some(hot(on));
            if lit {
                self.c.rect([at, 62.0, 24.0, 28.0], 6.0, self.p.lit);
            }
            kit::bracket(&mut self.c, at + 12.0, 76.0, if on { Way::Right } else { Way::Left }, if lit { self.p.text } else { self.p.soft });
            self.hot([at, 62.0, 24.0, 28.0], hot(on));
        }
        self.c.words(set(Face::Strong, 12.5, self.p.text), says, x + wide / 2.0, 80.5, At::Middle, wide - 50.0);
    }
}

// ---- the windows ----

/// It was opened from the application overlay, which comes back afterwards.
static BACK: AtomicBool = AtomicBool::new(false);

/// What it is to begin with, where that was asked for.
static FIRST: std::sync::Mutex<Option<Pose>> = std::sync::Mutex::new(None);

/// Opens it with that panel in hand and nothing else, to see it at its own size.
pub fn open_on(pose: Pose) {
    *FIRST.lock().unwrap_or_else(|e| e.into_inner()) = Some(pose);
    open();
}

/// Opens it, from the settings page of either window.
pub fn open() {
    start();
    BACK.store(show::app_open(), Ordering::Relaxed);
    show::set_editing(true);
}

pub fn start() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-arrange".into()).spawn(|| {
            loop {
                if show::up().editor {
                    session();
                    show::set_editing(false);
                    if BACK.swap(false, Ordering::Relaxed) {
                        show::set_app(true);
                    }
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        });
    });
}

fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}

/// The keys it knows: Escape, the arrows, and Ctrl with Z.
#[derive(Default)]
struct Keys {
    was: [bool; 6],
    since: Option<Instant>,
}

const ESCAPE: u16 = 0x1B;
const SHIFT: u16 = 0x10;
const CTRL: u16 = 0x11;

impl Keys {
    /// Which of them were pressed since the last look; an arrow that is held goes on after a
    /// moment.
    fn look(&mut self, now: Instant) -> [bool; 6] {
        let is = [ESCAPE, 0x5A, 0x25, 0x26, 0x27, 0x28].map(down);
        let arrow = is[2..].iter().any(|k| *k);
        let fresh = (2..6).any(|n| is[n] && !self.was[n]);
        if fresh || !arrow {
            self.since = arrow.then_some(now);
        }
        let again = self.since.is_some_and(|s| now.duration_since(s) > Duration::from_millis(380));
        let out = std::array::from_fn(|n| is[n] && (!self.was[n] || n >= 2 && again));
        self.was = is;
        out
    }
}

fn in_front() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

/// Whether the player went on to something that is neither the game nor Padloom, nor what they
/// were at as they opened it.
fn elsewhere(first: isize) -> bool {
    let window = in_front();
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(window as _, &mut owner) };
    window != 0 && window != first && spot::game() != Some(window) && owner != std::process::id()
}

/// From opening it to its end.
fn session() {
    let mut told = super::now();
    let screen = spot::screen(&told);
    let mut e = Edit::new(&told, spot::screens(), screen);
    if let Some(pose) = FIRST.lock().unwrap_or_else(|e| e.into_inner()).take() {
        e.turn_to(pose);
    }
    let Some(mut all) = (0..5).map(Panel::arranging).collect::<Option<Vec<_>>>() else { return };
    let mut keys = Keys { was: [true; 6], since: None };
    let (mut behind, mut order, mut bar_of) = (None, None, String::new());
    let mut bar = e.draw_bar();
    let first_in_front = in_front();
    loop {
        // Closed from elsewhere: with its key, or by opening the application overlay.
        if !show::up().editor {
            return;
        }
        // Over another program it would only be in the way. It waits there as it was left.
        if elsewhere(first_in_front) {
            if e.holds() {
                e.release();
            }
            all.iter_mut().for_each(|p| {
                p.look();
                p.hide();
            });
            (keys.was, keys.since, behind, order) = ([true; 6], None, None, None);
            std::thread::sleep(Duration::from_millis(60));
            continue;
        }
        let (now, at) = (Instant::now(), pointer());
        let cfg = super::now();
        if !Arc::ptr_eq(&cfg, &told) {
            e.told(&cfg);
            told = cfg;
        }
        let mice: Vec<_> = all.iter_mut().map(|p| p.look()).collect();
        let mut end = None;
        if mice.iter().any(|m| m.pressed.is_some()) && !e.holds() {
            end = e.press(at, &bar);
        }
        if e.holds() {
            e.drag(at, down(CTRL));
            if !primary_down() {
                e.release();
            }
        }
        let k = keys.look(now);
        if k[0] {
            end = Some(End::Cancel);
        }
        if k[1] && down(CTRL) {
            e.click(Hot::Undo);
        }
        let far = if down(SHIFT) { 10 } else { 1 };
        let by = [(k[4] as i32 - k[2] as i32) * far, (k[5] as i32 - k[3] as i32) * far];
        if by != [0; 2] {
            e.nudge(by, now);
        }
        match end {
            Some(End::Save) => {
                let l = Layout::of(&e.cfg);
                super::change(true, move |c| l.put(c));
                return;
            }
            Some(End::Cancel) => return,
            None => {}
        }
        let to = spot::screen(&e.cfg);
        if to != e.screen {
            e.screen = to;
            e.draw();
        }
        e.point(at, &bar);

        // What is behind, the panels, the one in hand over them, and over all of it the bar.
        let first = order.is_none();
        let ground = (e.screen.clone(), e.guides.clone(), e.cfg.looks.accent, e.cfg.place.guides);
        if behind.as_ref() != Some(&ground) {
            let (a, dots) = (e.screen.area, e.backdrop());
            let size = [a[2] - a[0], a[3] - a[1]];
            if first { all[0].put([a[0], a[1]], size, &dots, 1.0, true) } else { all[0].renew([a[0], a[1]], size, &dots) }
            behind = Some(ground);
        }
        let stands = (e.which, e.shown);
        let again = order.replace(stands) != Some(stands);
        for which in ALL.into_iter().filter(|w| *w != e.which).chain([e.which]) {
            let panel = &mut all[1 + which as usize];
            match e.picture(which) {
                None => panel.hide(),
                Some(p) if again => panel.put(p.at, p.size, &p.dots, 1.0, true),
                Some(p) if which == e.which => panel.renew(p.at, p.size, &p.dots),
                Some(_) => {}
            }
        }
        let facts = format!("{:?} {:?} {:?} {:?} {:?} {:?} {}", e.which, e.shown, e.page, e.over, Layout::of(&e.cfg), e.area(e.which), e.undo.len());
        if again || facts != bar_of {
            bar = e.draw_bar();
            bar_of = facts;
        }
        let to = e.bar_at();
        all[4].put(to, [bar.w, bar.h], &bar.dots, 1.0, true);
        for p in &mut all {
            p.let_through(false);
        }
        std::thread::sleep(Duration::from_millis(12));
    }
}

/// Dev aid: all of it as one picture, on a screen so large. `look` is which panel is in hand,
/// which of its pages, and which panels are shown: "board 3 101".
pub fn save(look: &str, wide: i32, high: i32, out: &std::path::Path) -> String {
    let mut c = (*super::now()).clone();
    c.place = Place::default();
    let mut e = Edit::new(&c, vec![Screen { name: "\\\\.\\DISPLAY1".into(), main: true, area: [0, 0, wide, high] }], Screen { name: "\\\\.\\DISPLAY1".into(), main: true, area: [0, 0, wide, high] });
    let words: Vec<&str> = look.split_whitespace().collect();
    e.which = match words.first() {
        Some(&"board") => Which::Board,
        Some(&"app") => Which::App,
        _ => Which::Report,
    };
    e.page[e.which as usize] = words.get(1).and_then(|n| n.parse().ok()).unwrap_or(0) % Pose::list(e.which).len();
    let shown: Vec<bool> = words.get(2).unwrap_or(&"110").chars().map(|c| c == '1').collect();
    e.shown = std::array::from_fn(|n| shown.get(n).copied().unwrap_or(false));
    e.shown[e.which as usize] = true;
    e.draw();
    let bar = e.draw_bar();
    let game = [0x58, 0x66, 0x70, 0xFF].repeat((wide * high) as usize);
    let behind = e.backdrop();
    let pictures: Vec<_> = ALL.into_iter().filter(|w| *w != e.which).chain([e.which]).filter_map(|w| e.picture(w)).collect();
    let mut pieces = vec![kit::Piece { dots: &game, w: wide, h: high, at: [0; 2], seen: 1.0 }, kit::Piece { dots: &behind, w: wide, h: high, at: [0; 2], seen: 1.0 }];
    pieces.extend(pictures.iter().map(|p| kit::Piece { dots: &p.dots, w: p.size[0], h: p.size[1], at: p.at, seen: 1.0 }));
    pieces.push(kit::Piece::of(&bar, e.bar_at(), 1.0));
    let all = kit::merge(&pieces);
    let dots: Vec<u8> = all.dots.chunks_exact(4).flat_map(|d| [d[2], d[1], d[0]]).collect();
    match image::save_buffer(out, &dots, all.size[0] as u32, all.size[1] as u32, image::ExtendedColorType::Rgb8) {
        Ok(()) => format!("{:?} {:?}", all.size, e.area(e.which)),
        Err(e) => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::cfg::Nine;
    use super::*;

    fn at(area: Area) -> Screen {
        Screen { name: "one".into(), main: true, area }
    }

    fn edit(area: Area) -> Edit {
        // No game is on, so there is nothing to look for either.
        Edit::new(&Cfg::default(), vec![at(area)], at(area))
    }

    fn spot_of(e: &Edit, w: Which) -> super::super::cfg::Spot {
        spot::of(&e.cfg.place.spots, w)
    }

    #[test]
    fn a_panel_is_dragged_from_anywhere_on_it_and_undone() {
        let mut e = edit([0, 0, 1280, 720]);
        let bar = e.draw_bar();
        let was = e.area(Which::Report);
        assert_eq!(spot_of(&e, Which::Report).at, Nine::Right);
        let hold = [was[0] + 40, was[1] + 60];
        assert_eq!(e.press(hold, &bar), None);
        e.drag([hold[0] - 303, hold[1] - 97], true);
        e.release();
        let is = e.area(Which::Report);
        assert!((is[0] - (was[0] - 303)).abs() <= 1 && (is[1] - (was[1] - 97)).abs() <= 1, "{was:?} {is:?}");
        assert_eq!((e.which, spot_of(&e, Which::Report).at), (Which::Report, Nine::Custom));
        e.click(Hot::Undo);
        assert_eq!((e.area(Which::Report), spot_of(&e, Which::Report).at), (was, Nine::Right));
        // There is nothing further back, and pressing without dragging adds nothing.
        e.press(hold, &bar);
        e.release();
        assert!(e.undo.is_empty());
    }

    #[test]
    fn it_snaps_to_the_middle_and_says_where_unless_ctrl_is_held() {
        let mut e = edit([-1280, -100, 0, 620]);
        let bar = e.draw_bar();
        e.shown = [true, false, false];
        let a = e.area(Which::Report);
        let (w, h) = (a[2] - a[0], a[3] - a[1]);
        e.press([a[0] + 5 + NEAR as i32, a[1] + 30], &bar);
        let by = [5 + NEAR as i32, 30];
        let middle = [(-1280 - w) / 2, -100 + (720 - h) / 2];
        e.drag([middle[0] + 4 + by[0], middle[1] - 3 + by[1]], false);
        assert_eq!(e.guides.len(), 2);
        assert_eq!(spot_of(&e, Which::Report).at, Nine::Centre);
        e.drag([middle[0] + 4 + by[0], middle[1] - 3 + by[1]], true);
        assert!(e.guides.is_empty() && spot_of(&e, Which::Report).at == Nine::Custom);
        e.release();
    }

    #[test]
    fn a_corner_changes_the_size_and_the_one_across_stays() {
        let mut e = edit([0, 0, 1920, 1080]);
        let bar = e.draw_bar();
        let a = e.area(Which::Report);
        // Its upper left corner, pulled out.
        e.press([a[0], a[1]], &bar);
        e.drag([a[0] - 60, a[1] - 60], false);
        e.release();
        let b = e.area(Which::Report);
        assert!(e.cfg.looks.report.scale > 1.05, "{}", e.cfg.looks.report.scale);
        assert!((b[2] - a[2]).abs() <= 2 && (b[3] - a[3]).abs() <= 2 && b[0] < a[0], "{a:?} {b:?}");
        // Its left edge alone makes it wider, not larger.
        let (scale, wide) = (e.cfg.looks.report.scale, e.cfg.looks.report_wide);
        e.press([b[0], (b[1] + b[3]) / 2], &bar);
        e.drag([b[0] - 30, (b[1] + b[3]) / 2], false);
        e.release();
        assert!(e.cfg.looks.report_wide > wide + 10.0 && e.cfg.looks.report.scale == scale);
        assert_eq!(e.undo.len(), 2);
        // However far it is pulled, it stays within what the settings allow.
        let c = e.area(Which::Report);
        e.press([c[0], c[1]], &bar);
        e.drag([c[0] + 5000, c[1] + 5000], false);
        e.release();
        let mut checked = e.cfg.clone();
        checked.check();
        assert_eq!(checked.looks.report.scale, e.cfg.looks.report.scale);
    }

    #[test]
    fn the_application_keeps_its_shape_when_it_is_told_to() {
        let mut e = edit([0, 0, 1920, 1080]);
        let bar = e.draw_bar();
        e.click(Hot::Pick(Which::App));
        assert!(e.shown[2] && e.which == Which::App && e.handles().len() == 8);
        for keeps in [false, true] {
            e.cfg.place.aspect = keeps;
            let (a, was) = (e.area(Which::App), e.cfg.app.wide / e.cfg.app.high);
            e.press([a[2], (a[1] + a[3]) / 2], &bar);
            e.drag([a[2] - 120, (a[1] + a[3]) / 2], false);
            e.release();
            let is = e.cfg.app.wide / e.cfg.app.high;
            assert_eq!((is - was).abs() < 0.01, keeps, "{was} {is}");
        }
    }

    #[test]
    fn a_reset_is_about_the_one_in_hand_and_the_rest_of_the_settings_stays() {
        let mut c = Cfg::default();
        (c.looks.report.scale, c.looks.board.scale, c.looks.text) = (1.3, 0.8, [1, 2, 3]);
        c.place.spots.report = super::super::cfg::spot(Nine::Left);
        c.place.spots.board = super::super::cfg::spot(Nine::Top);
        let mut e = Edit::new(&c, vec![at([0, 0, 1280, 720])], at([0, 0, 1280, 720]));
        e.click(Hot::Reset);
        assert_eq!((e.cfg.looks.report.scale, spot_of(&e, Which::Report).at), (1.0, Nine::Right));
        assert_eq!((e.cfg.looks.board.scale, spot_of(&e, Which::Board).at), (0.8, Nine::Top));
        e.click(Hot::ResetAll);
        assert_eq!((e.cfg.looks.board.scale, spot_of(&e, Which::Board).at, e.cfg.looks.text), (1.0, Nine::Centre, [1, 2, 3]));
        e.click(Hot::Undo);
        e.click(Hot::Undo);
        assert!(e.cfg == c);
        // What is changed elsewhere meanwhile isn't lost, nor is what was arranged here.
        e.click(Hot::Size(true));
        let mut other = c.clone();
        other.looks.text = [9, 9, 9];
        e.told(&other);
        assert_eq!((e.cfg.looks.text, e.cfg.looks.report.scale), ([9, 9, 9], 1.35));
        assert_eq!(e.click(Hot::Save), Some(End::Save));
        assert_eq!(e.click(Hot::Cancel), Some(End::Cancel));
    }

    #[test]
    fn arrows_move_it_dot_by_dot_as_one_step_back() {
        let mut e = edit([0, 0, 1920, 1080]);
        let (a, now) = (e.area(Which::Report), Instant::now());
        for n in 0..7 {
            e.nudge([-10, 1], now + Duration::from_millis(50 * n));
        }
        let b = e.area(Which::Report);
        assert!((b[0] - (a[0] - 70)).abs() <= 1 && (b[1] - (a[1] + 7)).abs() <= 2, "{a:?} {b:?}");
        assert_eq!(e.undo.len(), 1);
        e.click(Hot::Undo);
        assert_eq!(e.area(Which::Report), a);
    }

    #[test]
    fn everything_there_is_to_show_is_drawn_on_its_screen() {
        let mut e = edit([0, 0, 1280, 720]);
        let live = (crate::fights::rounds().len(), crate::fights::turn());
        for which in ALL {
            e.click(Hot::Pick(which));
            let mut seen = Vec::new();
            for _ in Pose::list(which) {
                let p = e.picture(which).unwrap();
                assert_eq!(p.dots.len() as i32, p.size[0] * p.size[1] * 4);
                assert!(!seen.contains(&p.dots), "{:?}", e.pose(which));
                seen.push(p.dots);
                e.click(Hot::Page(true));
            }
            assert_eq!(e.page[which as usize], 0);
            let a = e.area(which);
            assert!(a[0] >= 0 && a[1] >= 0 && a[2] <= 1280 && a[3] <= 720, "{which:?} {a:?}");
        }
        assert_eq!((crate::fights::rounds().len(), crate::fights::turn()), live);
        e.turn_to(Pose::Overtime);
        assert_eq!((e.which, e.shown, e.pose(Which::Board)), (Which::Board, [false, true, false], Pose::Overtime));
        assert_eq!(e.backdrop().len(), 1280 * 720 * 4);
    }

    #[test]
    fn whatever_is_on_the_bar_can_be_pressed_and_the_bar_dragged() {
        let mut e = edit([0, 0, 1920, 1080]);
        let bar = e.draw_bar();
        let from = e.bar_at();
        assert!(from[1] > 900 && (from[0] + bar.w / 2 - 960).abs() <= 1);
        for h in [Hot::Pick(Which::App), Hot::Show(Which::Board), Hot::Page(true), Hot::Size(false), Hot::Monitor(true), Hot::Reset, Hot::ResetAll, Hot::Save, Hot::Cancel] {
            let a = bar.place(|o| *o == h).unwrap_or_else(|| panic!("{h:?}"));
            assert_eq!(bar.under(((a[0] + a[2]) / 2, (a[1] + a[3]) / 2)), Some(h));
        }
        // With nothing to take back there is nothing to press for it.
        assert!(bar.place(|o| *o == Hot::Undo).is_none());
        let a = bar.place(|o| *o == Hot::Save).unwrap();
        assert_eq!(e.press([from[0] + a[0] + 4, from[1] + a[1] + 4], &bar), Some(End::Save));
        e.press([from[0] + 400, from[1] + bar.h - 20], &bar);
        e.drag([-500, -500], false);
        e.release();
        assert_eq!(e.bar_at(), [0, 0]);
        assert!(e.undo.is_empty());
    }
}

//! Pure mapping logic: stick math, binding state machines and set switching.
//! Output goes through the `Sink` trait so all of this runs in unit tests without Windows input.

use crate::model::*;
use std::collections::HashMap;

mod steps;

pub trait Sink {
    fn key(&mut self, vk: u16, down: bool);
    fn wheel(&mut self, dir: WheelDir, notches: i32);
    fn mouse_move(&mut self, dx: i32, dy: i32);
    /// Absolute cursor position as a pixel offset from the primary monitor's center.
    fn mouse_abs(&mut self, dx: f32, dy: f32);
    fn text(&mut self, text: &str);
    fn run(&mut self, command: &str);
    fn run_macro(&mut self, steps: &[MacroStep]);
    fn run_macro_ref(&mut self, name: &str);
    /// Changes to the profile of that name.
    fn load_profile(&mut self, _name: &str) {}
    /// Opens or shuts the on-screen keyboard.
    fn keyboard(&mut self) {}
    /// The input that started a saved macro was released (ends hold-to-repeat sections).
    fn release_macro_ref(&mut self, _name: &str) {}
}

/// Reference-counted output layer so two inputs mapped to the same key never release it early.
pub struct Mux<S: Sink> {
    pub sink: S,
    keys: HashMap<u16, u32>,
    wheels: [u32; 4],
    wheel_t: [f32; 4],
    /// Mouse movement held by steps, in pixels a second, and what is left of a whole pixel.
    drift: [f32; 2],
    drift_left: [f32; 2],
    /// How fast the mouse goes now, and as the steps being held have it so far this time round.
    speed: f32,
    speed_next: f32,
}

fn wheel_idx(d: WheelDir) -> usize {
    match d {
        WheelDir::Up => 0,
        WheelDir::Down => 1,
        WheelDir::Left => 2,
        WheelDir::Right => 3,
    }
}

const WHEEL_DIRS: [WheelDir; 4] = [WheelDir::Up, WheelDir::Down, WheelDir::Left, WheelDir::Right];

impl<S: Sink> Mux<S> {
    pub fn new(sink: S) -> Self {
        Self { sink, keys: HashMap::new(), wheels: [0; 4], wheel_t: [0.0; 4], drift: [0.0; 2], drift_left: [0.0; 2], speed: 1.0, speed_next: 1.0 }
    }

    pub fn press(&mut self, vk: u16) {
        let c = self.keys.entry(vk).or_insert(0);
        *c += 1;
        if *c == 1 {
            self.sink.key(vk, true);
        }
    }

    pub fn release(&mut self, vk: u16) {
        if let Some(c) = self.keys.get_mut(&vk) {
            *c = c.saturating_sub(1);
            if *c == 0 {
                self.keys.remove(&vk);
                self.sink.key(vk, false);
            }
        }
    }

    pub fn wheel_hold(&mut self, dir: WheelDir, on: bool) {
        let i = wheel_idx(dir);
        if on {
            self.wheels[i] += 1;
            if self.wheels[i] == 1 {
                self.sink.wheel(dir, 1);
                self.wheel_t[i] = 0.0;
            }
        } else {
            self.wheels[i] = self.wheels[i].saturating_sub(1);
        }
    }

    pub fn tick_wheel(&mut self, dt: f32, rate: f32) {
        let period = 1.0 / rate.max(1.0);
        for (i, dir) in WHEEL_DIRS.into_iter().enumerate() {
            if self.wheels[i] == 0 {
                continue;
            }
            self.wheel_t[i] += dt;
            let mut n = 0;
            while self.wheel_t[i] >= period && n < 8 {
                self.wheel_t[i] -= period;
                n += 1;
            }
            if n > 0 {
                self.sink.wheel(dir, n);
            }
        }
    }

    /// Moves the mouse as the steps being held have it. Once every time round, after the rebinds.
    pub fn tick_mouse(&mut self, dt: f32) {
        self.speed = std::mem::replace(&mut self.speed_next, 1.0);
        let by = std::mem::take(&mut self.drift);
        let mut whole = [0; 2];
        for i in 0..2 {
            let to = if by[i] == 0.0 { 0.0 } else { self.drift_left[i] + by[i] * self.speed * dt };
            whole[i] = to.trunc() as i32;
            self.drift_left[i] = to - to.trunc();
        }
        if whole != [0; 2] {
            self.sink.mouse_move(whole[0], whole[1]);
        }
    }

    pub fn release_all(&mut self) {
        let held: Vec<u16> = self.keys.keys().copied().collect();
        for vk in held {
            self.sink.key(vk, false);
        }
        self.keys.clear();
        self.wheels = [0; 4];
        (self.drift, self.drift_left, self.speed, self.speed_next) = ([0.0; 2], [0.0; 2], 1.0, 1.0);
    }

    #[cfg(test)]
    pub fn held_keys(&self) -> usize {
        self.keys.len()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SetEffect {
    Push(u8),
    Pop(u8),
    Toggle(u8),
    Switch(u8),
}

struct Ctx<'a, S: Sink> {
    mux: &'a mut Mux<S>,
    fx: &'a mut Vec<SetEffect>,
    /// The set in use.
    set: u8,
}

fn fire_once<S: Sink>(a: &Action, ctx: &mut Ctx<S>) {
    match a {
        Action::MouseMove { dx, dy } => ctx.mux.sink.mouse_move(*dx, *dy),
        Action::Text { text } => ctx.mux.sink.text(text),
        Action::Run { command } => ctx.mux.sink.run(command),
        Action::Macro { steps } => ctx.mux.sink.run_macro(steps),
        Action::Discord { what } => ctx.mux.sink.run_macro(&what.steps()),
        Action::MacroRef { name } => ctx.mux.sink.run_macro_ref(name),
        Action::Keyboard => ctx.mux.sink.keyboard(),
        Action::Set { index, mode: SetMode::Toggle } => ctx.fx.push(SetEffect::Toggle(*index)),
        Action::Set { index, mode: SetMode::Switch } => ctx.fx.push(SetEffect::Switch(*index)),
        _ => {}
    }
}

fn pulse_down<S: Sink>(actions: &[Action], ctx: &mut Ctx<S>, include_sets: bool) {
    for a in actions {
        match a {
            Action::Key { vk } => ctx.mux.press(*vk),
            Action::Wheel { dir } => ctx.mux.wheel_hold(*dir, true),
            Action::Set { index, mode: SetMode::Hold } => {
                if include_sets {
                    ctx.fx.push(SetEffect::Push(*index))
                }
            }
            Action::Set { .. } => {
                if include_sets {
                    fire_once(a, ctx)
                }
            }
            _ => fire_once(a, ctx),
        }
    }
}

fn pulse_up<S: Sink>(actions: &[Action], ctx: &mut Ctx<S>) {
    for a in actions.iter().rev() {
        match a {
            Action::Key { vk } => ctx.mux.release(*vk),
            Action::Wheel { dir } => ctx.mux.wheel_hold(*dir, false),
            Action::MacroRef { name } => ctx.mux.sink.release_macro_ref(name),
            _ => {}
        }
    }
}

fn pop_sets<S: Sink>(actions: &[Action], ctx: &mut Ctx<S>) {
    for a in actions {
        if let Action::Set { index, mode: SetMode::Hold } = a {
            ctx.fx.push(SetEffect::Pop(*index));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Phase {
    #[default]
    Idle,
    Pending,
    Active { hold: bool },
    /// Let go after one short press, waiting to see whether a second follows.
    WaitDouble,
    ActiveDouble,
}

/// One digital input (a button, a trigger stage or a stick direction) driving one binding.
#[derive(Default)]
pub struct VInput {
    pressed: bool,
    since: f64,
    bound: Option<Binding>,
    phase: Phase,
    toggled: bool,
    turbo_down: bool,
    turbo_t: f64,
    turbo_since: f64,
    turbo_clicks: u32,
    tap_release_at: Option<f64>,
    tap_actions: Vec<Action>,
    double_until: f64,
    /// An advanced rebind's steps, while it is one of those that is pressed.
    steps: Option<Box<steps::Run>>,
    stepping: bool,
    reach: f32,
    /// The set a step of it went to, to come back from with the next press.
    way_back: Option<u8>,
}

const TAP_LENGTH: f64 = 0.04;

impl VInput {
    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// The same input in another profile: still down if it is, and doing nothing until it has
    /// been let go of.
    fn kept(&self) -> VInput {
        VInput { pressed: self.pressed, ..Default::default() }
    }

    fn engaged_actions(&self) -> &[Action] {
        match (self.phase, &self.bound) {
            (Phase::Active { hold: true }, Some(b)) => &b.hold_actions,
            (Phase::Active { hold: false }, Some(b)) => &b.actions,
            (Phase::ActiveDouble, Some(b)) => &b.double_actions,
            _ => &[],
        }
    }

    fn flush_tap<S: Sink>(&mut self, ctx: &mut Ctx<S>) {
        if self.tap_release_at.take().is_some() {
            let acts = std::mem::take(&mut self.tap_actions);
            pulse_up(&acts, ctx);
            pop_sets(&acts, ctx);
        }
    }

    fn activate<S: Sink>(&mut self, hold: bool, now: f64, ctx: &mut Ctx<S>) {
        self.phase = Phase::Active { hold };
        self.turbo_down = true;
        self.turbo_t = now;
        self.turbo_since = now;
        self.turbo_clicks = 1;
        let acts = self.engaged_actions().to_vec();
        pulse_down(&acts, ctx, true);
    }

    fn deactivate<S: Sink>(&mut self, ctx: &mut Ctx<S>) {
        let acts = self.engaged_actions().to_vec();
        if self.turbo_down {
            pulse_up(&acts, ctx);
        }
        pop_sets(&acts, ctx);
        self.phase = Phase::Idle;
        self.turbo_down = false;
    }

    /// Whether turbo has it down. How long for and how often can go with how far it is pushed.
    fn repeats(&mut self, b: &Binding, now: f64) -> bool {
        let start = if b.turbo_start { b.turbo_start_ms.min(60_000) as f64 / 1000.0 } else { 0.0 };
        if now - self.turbo_since < start {
            return self.turbo_down;
        }
        let gap = if b.turbo_gap { b.turbo_gap_ms.clamp(2, 60_000) as f64 / 1000.0 } else { 0.0 };
        let reach = self.reach.clamp(0.05, 1.0) as f64;
        let (down, up) = match b.adv.pace {
            Pace::Steady => (gap / 2.0, gap / 2.0),
            Pace::Longer => (gap * reach, gap * (1.0 - reach)),
            Pace::Faster => (gap / 2.0, gap / 2.0 / reach),
        };
        // Pushed all the way there is no letting go in between.
        let stays = b.adv.pace == Pace::Longer && reach > 0.99 && self.turbo_down;
        let done = b.turbo_limit && self.turbo_clicks >= b.turbo_count.max(1) && !self.turbo_down;
        if !stays && !done && now > self.turbo_t && now - self.turbo_t >= if self.turbo_down { down } else { up } {
            self.turbo_t = now;
            self.turbo_down = !self.turbo_down;
            self.turbo_clicks += self.turbo_down as u32;
        }
        self.turbo_down
    }

    /// An advanced rebind: the list is played, with toggle and turbo deciding when it is pressed.
    fn play<S: Sink>(&mut self, pressed: bool, reach: f32, now: f64, ctx: &mut Ctx<S>) {
        let Some(b) = self.bound.take() else { return };
        let was = if b.toggle { self.toggled } else { self.pressed };
        if pressed && !self.pressed {
            self.toggled = b.toggle && !self.toggled;
            self.reach = reach;
        } else if pressed {
            // One that stays on keeps the farthest it was pushed.
            self.reach = if b.toggle { self.reach.max(reach) } else { reach };
        }
        self.pressed = pressed;
        let on = if b.toggle { self.toggled } else { pressed };
        if on && !was {
            (self.turbo_down, self.turbo_t, self.turbo_since, self.turbo_clicks) = (true, now, now, 1);
        }
        let held = on && (!b.turbo || self.repeats(&b, now));
        let run = self.steps.get_or_insert_default();
        run.look(&b.adv, held, self.reach, self.turbo_clicks <= 1, now, ctx);
        if let Some(set) = run.went.take() {
            self.way_back = Some(set);
        }
        self.bound = Some(b);
    }

    /// `reach` is how far the input is pushed past where it counts as pressed; 1 for a button.
    fn update<S: Sink>(&mut self, pressed: bool, reach: f32, binding: Option<&Binding>, now: f64, ctx: &mut Ctx<S>) {
        if pressed && !self.pressed && !self.toggled {
            // Pressed again in the set it went to, where nothing else is on it: back again.
            if binding.is_none() && self.way_back.take() == Some(ctx.set) {
                if let Some(run) = &mut self.steps {
                    run.stop(ctx);
                }
                // This press was for that alone, so there it isn't one more of the steps.
                (self.pressed, self.stepping, self.bound) = (true, false, None);
                ctx.fx.push(SetEffect::Toggle(ctx.set));
                return;
            }
            let steps = binding.filter(|b| b.adv.on && !b.adv.steps.is_empty());
            if self.stepping && steps.is_none() {
                if let Some(run) = &mut self.steps {
                    run.stop(ctx);
                }
                self.bound = None;
            }
            if let (false, Some(_)) = (self.stepping, steps) {
                self.flush_tap(ctx);
                self.phase = Phase::Idle;
            }
            self.stepping = steps.is_some();
            if let Some(b) = steps {
                self.bound = Some(b.clone());
            }
        }
        if self.stepping {
            return self.play(pressed, reach, now, ctx);
        }
        if let Some(t) = self.tap_release_at {
            if now >= t {
                self.flush_tap(ctx);
            }
        }

        // No second press came: the first one was a tap after all.
        if self.phase == Phase::WaitDouble && !pressed && now > self.double_until {
            let acts = self.bound.as_ref().map(|b| b.actions.clone()).unwrap_or_default();
            pulse_down(&acts, ctx, true);
            self.tap_actions = acts;
            self.tap_release_at = Some(now + TAP_LENGTH);
            self.phase = Phase::Idle;
        }

        if pressed && !self.pressed {
            self.pressed = true;
            self.since = now;
            self.flush_tap(ctx);
            if self.phase == Phase::WaitDouble {
                // The second press of a double-tap: its own actions, held for as long as it is.
                self.phase = Phase::ActiveDouble;
                self.turbo_down = true;
                let acts = self.engaged_actions().to_vec();
                pulse_down(&acts, ctx, true);
            } else if self.toggled {
                self.deactivate(ctx);
                self.toggled = false;
                self.bound = None;
            } else if let Some(b) = binding {
                let mut b = b.clone();
                if b.adv.on {
                    // No steps yet: what it did before isn't what it does now.
                    (b.actions, b.hold_actions, b.double_actions) = Default::default();
                }
                self.bound = Some(b.clone());
                if b.toggle {
                    self.activate(false, now, ctx);
                    self.toggled = true;
                } else if !b.hold_actions.is_empty() || !b.double_actions.is_empty() {
                    self.phase = Phase::Pending;
                } else {
                    self.activate(false, now, ctx);
                }
            }
        } else if !pressed && self.pressed {
            self.pressed = false;
            match self.phase {
                Phase::Pending if self.bound.as_ref().is_some_and(|b| !b.double_actions.is_empty()) => {
                    self.phase = Phase::WaitDouble;
                    self.double_until = now + self.bound.as_ref().map_or(250, |b| b.double_ms.clamp(80, 1000)) as f64 / 1000.0;
                }
                Phase::Pending => {
                    let acts = self.bound.as_ref().map(|b| b.actions.clone()).unwrap_or_default();
                    pulse_down(&acts, ctx, true);
                    self.tap_actions = acts;
                    self.tap_release_at = Some(now + TAP_LENGTH);
                    self.phase = Phase::Idle;
                }
                Phase::Active { .. } | Phase::ActiveDouble if !self.toggled => self.deactivate(ctx),
                _ => {}
            }
        } else if pressed && self.phase == Phase::Pending {
            // With a hold action, holding past its time fires it. With only a double-tap action,
            // holding past the double-tap's time is an ordinary press, so held keys still hold.
            let has_hold = self.bound.as_ref().is_some_and(|b| !b.hold_actions.is_empty());
            let wait = self.bound.as_ref().map(|b| if has_hold { b.hold_ms } else { b.double_ms.clamp(80, 1000) }).unwrap_or(350) as f64 / 1000.0;
            if now - self.since >= wait {
                self.activate(has_hold, now, ctx);
            }
        }

        if let (Phase::Active { .. }, Some(b)) = (self.phase, &self.bound) {
            let start = if b.turbo_start { b.turbo_start_ms.min(60_000) as f64 / 1000.0 } else { 0.0 };
            if b.turbo && now - self.turbo_since >= start {
                // Like Steam: the gap is from one click to the next, so the button is down for half of it.
                let half = if b.turbo_gap { b.turbo_gap_ms.clamp(2, 60_000) as f64 / 2000.0 } else { 0.0 };
                let done = b.turbo_limit && self.turbo_clicks >= b.turbo_count.max(1) && !self.turbo_down;
                if !done && now - self.turbo_t >= half && now > self.turbo_t {
                    self.turbo_t = now;
                    let acts = self.engaged_actions().to_vec();
                    if self.turbo_down {
                        pulse_up(&acts, ctx);
                    } else {
                        pulse_down(&acts, ctx, false);
                        self.turbo_clicks += 1;
                    }
                    self.turbo_down = !self.turbo_down;
                }
            }
        }
    }

    fn force_release<S: Sink>(&mut self, ctx: &mut Ctx<S>) {
        self.flush_tap(ctx);
        if matches!(self.phase, Phase::Active { .. } | Phase::ActiveDouble) {
            self.deactivate(ctx);
        }
        if let Some(run) = &mut self.steps {
            run.stop(ctx);
        }
        *self = VInput::default();
    }
}

#[derive(Default, Debug, Clone)]
pub struct SetState {
    base: u8,
    toggled: Option<u8>,
    held: Vec<u8>,
}

impl SetState {
    /// Forgets sets that are only on for now (held, or toggled on), leaving the one switched to.
    pub fn drop_temporary(&mut self) {
        self.held.clear();
        self.toggled = None;
    }

    pub fn current(&self) -> usize {
        let s = self.held.last().copied().or(self.toggled).unwrap_or(self.base);
        (s as usize).min(SET_COUNT - 1)
    }

    pub fn apply(&mut self, fx: SetEffect) {
        let clamp = |i: u8| i.min(SET_COUNT as u8 - 1);
        match fx {
            SetEffect::Push(i) => self.held.push(clamp(i)),
            SetEffect::Pop(i) => {
                if let Some(p) = self.held.iter().rposition(|x| *x == clamp(i)) {
                    self.held.remove(p);
                }
            }
            SetEffect::Toggle(i) => {
                self.toggled = if self.toggled == Some(clamp(i)) { None } else { Some(clamp(i)) }
            }
            SetEffect::Switch(i) => {
                self.base = clamp(i);
                self.toggled = None;
            }
        }
    }
}

/// Radial dead zone. Returns the unit direction and the rescaled magnitude in 0..=1.
pub fn radial(x: f32, y: f32, deadzone: f32, outer: f32) -> (f32, f32, f32) {
    if !x.is_finite() || !y.is_finite() {
        return (0.0, 0.0, 0.0);
    }
    let mag = (x * x + y * y).sqrt();
    if mag <= deadzone || mag <= 1e-6 {
        return (0.0, 0.0, 0.0);
    }
    let span = (outer - deadzone).max(0.01);
    let n = ((mag - deadzone) / span).clamp(0.0, 1.0);
    (x / mag, y / mag, n)
}

fn rescale(v: f32, lo: f32, hi: f32) -> f32 {
    if v <= lo {
        0.0
    } else {
        ((v - lo) / (hi - lo).max(0.01)).clamp(0.0, 1.0)
    }
}

/// Anti-deadzone: inputs up to the buffer send nothing, anything past it starts at the floor.
fn anti(n: f32, a: &AdvStick) -> f32 {
    if n <= 0.0 {
        return 0.0;
    }
    let b = a.anti_deadzone_buffer.clamp(0.0, 0.95);
    if n <= b {
        return 0.0;
    }
    let floor = a.anti_deadzone.clamp(0.0, 0.95);
    floor + (1.0 - floor) * (n - b) / (1.0 - b)
}

fn response(a: &AdvStick, n: f32) -> f32 {
    let p = match a.curve {
        ResponseCurve::Linear => 1.0,
        ResponseCurve::Aggressive => 0.6,
        ResponseCurve::Relaxed => 1.5,
        ResponseCurve::Wide => 2.0,
        ResponseCurve::ExtraWide => 3.0,
        ResponseCurve::Custom => a.custom_curve.clamp(10, 1000) as f32 / 100.0,
    };
    n.clamp(0.0, 1.0).powf(p)
}

/// Advanced stick processing: dead zone shape, inner/outer, anti-deadzone, response curve,
/// scales, inversion and output axis. Returns (x, y) in -1..=1 plus the post-deadzone distance
/// used by the outer ring.
pub fn adv_process(x: f32, y: f32, a: &AdvStick) -> (f32, f32, f32) {
    let (x, y) = (if x.is_finite() { x } else { 0.0 }, if y.is_finite() { y } else { 0.0 });
    let (lo, hi) = (a.inner.clamp(0.0, 0.9), a.outer.clamp(0.05, 1.0).max(a.inner + 0.05));
    let per_axis = |v: f32| v.signum() * response(a, anti(rescale(v.abs(), lo, hi), a));
    let (mut ox, mut oy, dist) = match a.shape {
        DeadzoneShape::Cross => {
            // Each axis has its own dead band, so small drift on one axis never leaks into the other.
            let (nx, ny) = (rescale(x.abs(), lo, hi), rescale(y.abs(), lo, hi));
            let dist = nx.hypot(ny).min(1.0);
            if a.axis_style == AxisStyle::PerAxis {
                (per_axis(x), per_axis(y), dist)
            } else {
                let m = dist;
                let k = if m > 0.0 { response(a, anti(m, a)) / m } else { 0.0 };
                (x.signum() * nx * k, y.signum() * ny * k, dist)
            }
        }
        DeadzoneShape::Circle | DeadzoneShape::Square => {
            let m = if a.shape == DeadzoneShape::Circle { x.hypot(y) } else { x.abs().max(y.abs()) };
            let n = rescale(m, lo, hi);
            if n <= 0.0 {
                (0.0, 0.0, 0.0)
            } else if a.axis_style == AxisStyle::PerAxis {
                let (ux, uy) = (x / m, y / m);
                (ux.signum() * response(a, anti(ux.abs() * n, a)), uy.signum() * response(a, anti(uy.abs() * n, a)), n)
            } else {
                let k = response(a, anti(n, a)) / m;
                (x * k, y * k, n)
            }
        }
    };
    ox *= a.h_scale.clamp(0.0, 3.0);
    oy *= a.v_scale.clamp(0.0, 3.0);
    if a.invert_x {
        ox = -ox;
    }
    if a.invert_y {
        oy = -oy;
    }
    match a.output_axis {
        OutputAxis::Both => {}
        OutputAxis::Horizontal => oy = 0.0,
        OutputAxis::Vertical => ox = 0.0,
    }
    (ox.clamp(-1.0, 1.0), oy.clamp(-1.0, 1.0), dist)
}

pub fn curve(c: Curve, n: f32) -> f32 {
    let n = n.clamp(0.0, 1.0);
    match c {
        Curve::Linear => n,
        Curve::Quadratic => n * n,
        Curve::Cubic => n * n * n,
        Curve::EaseInOut => n * n * (3.0 - 2.0 * n),
        Curve::Precision => {
            if n < 0.6 {
                n * 0.4
            } else {
                0.24 + (n - 0.6) / 0.4 * 0.76
            }
        }
    }
}

/// Stick to directions. Axis convention: +x right, +y up. Output order: up, down, left, right.
pub fn stick_dirs(x: f32, y: f32, cfg: &StickCfg) -> [bool; 4] {
    let (dx, dy, n) = radial(x, y, cfg.deadzone, cfg.outer);
    if n <= 0.0 {
        return [false; 4];
    }
    let angle = dy.atan2(dx).to_degrees();
    if !cfg.eight_way {
        let sector = (((angle + 405.0) % 360.0) / 90.0) as usize;
        return match sector {
            0 => [false, false, false, true],
            1 => [true, false, false, false],
            2 => [false, false, true, false],
            _ => [false, true, false, false],
        };
    }
    let half = 45.0 + cfg.diagonal.clamp(0.0, 90.0) / 2.0;
    let near = |target: f32| {
        let mut d = (angle - target).abs() % 360.0;
        if d > 180.0 {
            d = 360.0 - d;
        }
        d < half
    };
    [near(90.0), near(-90.0), near(180.0), near(0.0)]
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct PadSnapshot {
    pub buttons: [bool; BTN_COUNT],
    pub triggers: [f32; 2],
    /// [x, y] per stick, +y up.
    pub sticks: [[f32; 2]; 2],
    /// How far the controller itself turned since the last look, in degrees: aiming up, turning
    /// right, and rolling to the right. Zero for controllers with no motion sensor.
    pub gyro: [f32; 3],
}

/// Keyboard and mouse rebinding: each bound key runs through the same press logic as a controller
/// button. A key with turbo and no action repeats itself.
#[derive(Default)]
pub struct KbmRuntime {
    keys: std::collections::BTreeMap<u16, VInput>,
    pub sets: SetState,
    fx: Vec<SetEffect>,
}

impl KbmRuntime {
    /// Keys bound in the current set (to tell the hooks what to hide).
    pub fn bound(&self, profile: &Profile) -> Vec<u16> {
        let set = profile.sets.get(self.sets.current().min(profile.sets.len().saturating_sub(1)));
        set.map(|s| s.keys.iter().filter(|(k, b)| (!b.is_empty() || b.turbo) && !s.key_pad.contains_key(k)).map(|(k, _)| *k).chain(s.key_pad.keys().copied()).chain(self.still_ours().copied()).collect()).unwrap_or_default()
    }

    /// The keys that bring back the set they went from, and those that are down since before.
    fn still_ours(&self) -> impl Iterator<Item = &u16> {
        let set = self.sets.current() as u8;
        self.keys.iter().filter(move |(_, v)| v.pressed || v.way_back == Some(set)).map(|(k, _)| k)
    }

    #[cfg(test)]
    fn is_down(&self, vk: u16) -> bool {
        self.keys.get(&vk).is_some_and(|v| v.pressed)
    }

    /// For another profile: the keys that are down do nothing there until they are let go of.
    pub fn kept(&self) -> Self {
        KbmRuntime { keys: self.keys.iter().filter(|(_, v)| v.pressed).map(|(k, v)| (*k, v.kept())).collect(), ..Default::default() }
    }

    /// Does the current set have any key that presses a controller input?
    pub fn has_pad_keys(&self, profile: &Profile) -> bool {
        let set = profile.sets.get(self.sets.current().min(profile.sets.len().saturating_sub(1)));
        set.is_some_and(|s| !s.key_pad.is_empty())
    }

    /// Presses the controller inputs of every held key that stands in for one.
    pub fn press_pad_keys(&self, pressed: impl Fn(u16) -> bool, profile: &Profile, snap: &mut PadSnapshot) {
        let Some(set) = profile.sets.get(self.sets.current().min(profile.sets.len().saturating_sub(1))) else { return };
        for (vk, target) in &set.key_pad {
            if pressed(*vk) {
                match target {
                    PadTarget::Button(b) => snap.buttons[b.index()] = true,
                    PadTarget::LeftTrigger => snap.triggers[0] = 1.0,
                    PadTarget::RightTrigger => snap.triggers[1] = 1.0,
                }
            }
        }
    }

    pub fn tick<S: Sink>(&mut self, pressed: impl Fn(u16) -> bool, profile: &Profile, now: f64, mux: &mut Mux<S>) {
        let set_idx = self.sets.current().min(profile.sets.len().saturating_sub(1));
        let Some(set) = profile.sets.get(set_idx) else { return };
        let mut fx = std::mem::take(&mut self.fx);
        {
            let mut ctx = Ctx { mux: &mut *mux, fx: &mut fx, set: set_idx as u8 };
            for (vk, b) in &set.keys {
                // A key that stands in for a controller input is handled as that input instead.
                if (b.is_empty() && !b.turbo) || set.key_pad.contains_key(vk) {
                    continue;
                }
                let own;
                let bind = if b.adv.on && b.adv.steps.is_empty() {
                    own = Binding { adv: Advanced { steps: vec![Step::Do { actions: vec![Action::Key { vk: *vk }] }], ..b.adv.clone() }, ..b.clone() };
                    &own
                } else if !b.adv.on && b.actions.is_empty() && b.hold_actions.is_empty() {
                    own = Binding { actions: vec![Action::Key { vk: *vk }], ..b.clone() };
                    &own
                } else {
                    b
                };
                self.keys.entry(*vk).or_default().update(pressed(*vk), 1.0, Some(bind), now, &mut ctx);
            }
            // Keys with nothing on them in this set. One that went down in another goes on with
            // what it does there until it is let go of, like a controller's button: the one that
            // switches to this set for as long as it is held is such a key.
            for (vk, v) in self.keys.iter_mut() {
                if !set.keys.get(vk).is_some_and(|b| !b.is_empty() || b.turbo) || set.key_pad.contains_key(vk) {
                    let goes_on = (v.pressed || v.way_back == Some(ctx.set)) && !set.key_pad.contains_key(vk);
                    v.update(goes_on && pressed(*vk), 1.0, None, now, &mut ctx);
                }
            }
        }
        for e in fx.drain(..) {
            self.sets.apply(e);
        }
        self.fx = fx;
    }

    pub fn release_all<S: Sink>(&mut self, mux: &mut Mux<S>) {
        let mut fx = Vec::new();
        let mut ctx = Ctx { mux, fx: &mut fx, set: 0 };
        for v in self.keys.values_mut() {
            v.force_release(&mut ctx);
        }
        self.sets.drop_temporary();
    }
}

#[derive(Default)]
pub struct PadRuntime {
    buttons: [VInput; BTN_COUNT],
    triggers: [[VInput; 2]; 2],
    dirs: [[VInput; 4]; 2],
    rings: [VInput; 2],
    ring_was: [bool; 2],
    /// Rumble strength requested this tick (outer ring haptics), for the engine to play.
    pub rumble: Option<f32>,
    pub sets: SetState,
    mouse_acc: [f32; 2],
    scroll_acc: [[f32; 2]; 2],
    ramp: [f32; 2],
    spring_active: [bool; 2],
    /// Flick stick: where the stick pointed last (radians clockwise from up) while out at its
    /// edge, and the turn still owed to the view with the time left to give it in.
    flick_at: [Option<f32>; 2],
    flick_owed: [(f32, f32); 2],
    /// Radial: the slot each stick points at, and the slot being fired with when its press ends.
    radial_at: [Option<usize>; 2],
    radial_fire: [Option<(usize, f64)>; 2],
    radials: [VInput; 2],
    /// One-handed play and buttons that stay down: worked out before anything reaches `tick`.
    pub easy: crate::easy::State,
    /// The radial slot a stick points at right now, for the on-screen note: (stick, slot).
    pub radial_shown: Option<(usize, usize)>,
    fx: Vec<SetEffect>,
    /// Ignore stick dead zones (Settings → raw sticks).
    pub raw_sticks: bool,
    /// What the virtual controller should show this tick: inputs with nothing bound pass through,
    /// and unbound buttons with turbo on pulse.
    pub virt: PadSnapshot,
    /// Chords: one input per chord in the set, and whether each is down.
    chords: Vec<VInput>,
    chord_on: Vec<bool>,
    /// Per button in a chord: when it went down while it may still become part of one, whether a
    /// chord has taken it, a tap owed because it was let go while waiting, and whether it was down.
    chord_wait: [Option<f64>; BTN_COUNT],
    chord_taken: [bool; BTN_COUNT],
    chord_owed: [bool; BTN_COUNT],
    chord_was: [bool; BTN_COUNT],
}

/// How long a button in a chord waits for its partner before it counts as pressed alone, in seconds.
pub const CHORD_WINDOW: f64 = 0.05;

const TRIGGER_HYSTERESIS: f32 = 0.03;

impl PadRuntime {
    pub fn current_set(&self) -> usize {
        self.sets.current()
    }

    /// For another profile: what is down does nothing there until it is let go of.
    pub fn kept(&self) -> Self {
        PadRuntime {
            buttons: std::array::from_fn(|i| self.buttons[i].kept()),
            triggers: std::array::from_fn(|s| std::array::from_fn(|i| self.triggers[s][i].kept())),
            dirs: std::array::from_fn(|s| std::array::from_fn(|i| self.dirs[s][i].kept())),
            rings: std::array::from_fn(|s| self.rings[s].kept()),
            ..Default::default()
        }
    }

    fn stick_cfg(&self, c: &StickCfg) -> StickCfg {
        let mut c = c.clone();
        if self.raw_sticks || c.adv.enabled {
            c.deadzone = 0.0;
        }
        if c.adv.enabled {
            // Advanced processing already shaped the input; the mode just uses it as is.
            c.outer = 1.0;
            c.curve = Curve::Linear;
            c.invert_y = false;
        }
        c
    }

    pub fn tick<S: Sink>(&mut self, snap: &PadSnapshot, profile: &Profile, now: f64, dt: f32, mux: &mut Mux<S>) {
        let set_idx = self.sets.current().min(profile.sets.len().saturating_sub(1));
        let Some(set) = profile.sets.get(set_idx) else { return };
        let mut snap = *snap;
        let snap = &mut snap;
        let mut ring_on = [false; 2];
        for side in 0..2 {
            let a = &set.sticks[side].adv;
            if a.enabled {
                let [x, y] = snap.sticks[side];
                let (ox, oy, dist) = adv_process(x, y, a);
                snap.sticks[side] = [ox, oy];
                ring_on[side] = if a.ring_invert { dist < a.ring_radius } else { dist >= a.ring_radius && dist > 0.0 };
                if ring_on[side] && !self.ring_was[side] && a.haptics != Haptics::Off {
                    self.rumble = Some(match a.haptics {
                        Haptics::Low => 0.25,
                        Haptics::Medium => 0.55,
                        _ => 1.0,
                    });
                }
            }
            self.ring_was[side] = ring_on[side];
        }
        let snap = &*snap;
        let mut fx = std::mem::take(&mut self.fx);
        // Each button as pressed on its own: not while a chord has it.
        let mut alone = snap.buttons;
        {
            let mut ctx = Ctx { mux: &mut *mux, fx: &mut fx, set: set_idx as u8 };

            // Chords first: a button a chord has taken, or that is still waiting to see whether
            // its partner follows, isn't pressed on its own.
            let chords: Vec<&Chord> = set.chords.iter().filter(|c| c.a != c.b && !c.binding.is_empty()).take(MAX_CHORDS).collect();
            if self.chords.len() != chords.len() {
                for v in self.chords.iter_mut() {
                    v.force_release(&mut ctx);
                }
                self.chords.clear();
                self.chords.resize_with(chords.len(), VInput::default);
                self.chord_on = vec![false; chords.len()];
            }
            for i in 0..BTN_COUNT {
                let down = snap.buttons[i];
                if !chords.iter().any(|c| c.a.index() == i || c.b.index() == i) {
                    (self.chord_wait[i], self.chord_taken[i], self.chord_owed[i]) = (None, false, false);
                } else if down {
                    if !self.chord_was[i] {
                        self.chord_wait[i] = Some(now);
                    } else if self.chord_wait[i].is_some_and(|t| now - t >= CHORD_WINDOW) {
                        self.chord_wait[i] = None;
                    }
                } else {
                    // Let go before the wait was over: it was a quick press of the button alone.
                    self.chord_owed[i] = self.chord_wait[i].take().is_some();
                    self.chord_taken[i] = false;
                }
                self.chord_was[i] = down;
            }
            for (n, c) in chords.iter().enumerate() {
                let (a, b) = (c.a.index(), c.b.index());
                // It starts when the second button arrives, however long the first has been held.
                let fresh = self.chord_wait[a].is_some() || self.chord_wait[b].is_some();
                let on = snap.buttons[a] && snap.buttons[b] && (self.chord_on[n] || fresh);
                if on && !self.chord_on[n] {
                    for i in [a, b] {
                        if self.chord_wait[i].take().is_some() {
                            self.chord_taken[i] = true;
                        }
                    }
                }
                self.chord_on[n] = on;
                self.chords[n].update(on, 1.0, Some(&c.binding), now, &mut ctx);
            }
            for i in 0..BTN_COUNT {
                alone[i] = (snap.buttons[i] && !self.chord_taken[i] && self.chord_wait[i].is_none()) || std::mem::take(&mut self.chord_owed[i]);
            }

            for (i, b) in Btn::ALL.into_iter().enumerate() {
                // An unbound button with turbo still runs, so it can pulse the virtual controller.
                let bind = set.buttons.get(&b).filter(|x| !x.is_empty() || x.turbo);
                self.buttons[i].update(alone[i], 1.0, bind, now, &mut ctx);
            }

            for side in 0..2 {
                let a = &set.sticks[side].adv;
                let b = Some(&a.ring).filter(|b| a.enabled && !b.is_empty());
                self.rings[side].update(ring_on[side] && b.is_some(), 1.0, b, now, &mut ctx);
            }

            for side in 0..2 {
                let cfg = &set.triggers[side];
                let v = if snap.triggers[side].is_finite() { snap.triggers[side] } else { 0.0 };
                let stages = [(cfg.threshold, &cfg.binding), (cfg.full_threshold, &cfg.full_binding)];
                for (stage, (th, bind)) in stages.into_iter().enumerate() {
                    let vi = &mut self.triggers[side][stage];
                    let pressed = if vi.is_pressed() { v >= th - TRIGGER_HYSTERESIS } else { v >= th };
                    let b = Some(bind).filter(|b| !b.is_empty());
                    vi.update(pressed, rescale(v, th, 1.0), b, now, &mut ctx);
                }
            }

            for side in 0..2 {
                let cfg = &self.stick_cfg(&set.sticks[side]);
                let [x, y] = snap.sticks[side];
                let dirs = if cfg.mode == StickMode::Keys { stick_dirs(x, y, cfg) } else { [false; 4] };
                let far = radial(x, y, cfg.deadzone, cfg.outer).2;
                let binds = [&cfg.up, &cfg.down, &cfg.left, &cfg.right];
                for d in 0..4 {
                    let b = Some(binds[d]).filter(|b| !b.is_empty());
                    self.dirs[side][d].update(dirs[d], far, b, now, &mut ctx);
                }
                // Radial: pushing the stick out picks the slot it points at; letting it spring
                // back fires that slot, as one short press.
                if cfg.mode == StickMode::Radial {
                    let (ux, uy, n) = radial(x, y, cfg.deadzone.max(0.3), cfg.outer);
                    if n > 0.0 {
                        let turn = ux.atan2(uy).rem_euclid(std::f32::consts::TAU);
                        self.radial_at[side] = Some(((turn / (std::f32::consts::TAU / 8.0)).round() as usize) % 8);
                    } else if let Some(slot) = self.radial_at[side].take() {
                        self.radial_fire[side] = Some((slot, now + TAP_LENGTH));
                    }
                } else {
                    self.radial_at[side] = None;
                }
                let firing = self.radial_fire[side].filter(|f| now < f.1);
                if firing.is_none() {
                    self.radial_fire[side] = None;
                }
                let bind = firing.map(|f| &cfg.radial[f.0]).filter(|b| !b.is_empty());
                self.radials[side].update(bind.is_some(), 1.0, bind, now, &mut ctx);
            }
        }
        self.radial_shown = (0..2).find_map(|side| self.radial_at[side].map(|slot| (side, slot)));

        let mut move_x = 0.0f32;
        let mut move_y = 0.0f32;
        for side in 0..2 {
            let cfg = &self.stick_cfg(&set.sticks[side]);
            let [x, y] = snap.sticks[side];
            let (ux, uy, n) = radial(x, y, cfg.deadzone, cfg.outer);
            let k = curve(cfg.curve, n);
            let inv = if cfg.invert_y { -1.0 } else { 1.0 };
            match cfg.mode {
                StickMode::Mouse => {
                    if n >= 0.95 {
                        self.ramp[side] = (self.ramp[side] + dt).min(1.0);
                    } else {
                        self.ramp[side] = 0.0;
                    }
                    let speed = k * cfg.sensitivity.clamp(10.0, 20000.0) * (1.0 + cfg.accel.max(0.0) * self.ramp[side]);
                    move_x += ux * speed * dt;
                    move_y += -uy * inv * speed * dt;
                }
                StickMode::Scroll => {
                    let rate = k * cfg.scroll_speed.clamp(0.5, 120.0);
                    let acc = &mut self.scroll_acc[side];
                    acc[0] += ux * rate * dt;
                    acc[1] += uy * inv * rate * dt;
                    let h = acc[0].trunc() as i32;
                    let v = acc[1].trunc() as i32;
                    acc[0] -= h as f32;
                    acc[1] -= v as f32;
                    if n <= 0.0 {
                        *acc = [0.0; 2];
                    }
                    if v > 0 {
                        mux.sink.wheel(WheelDir::Up, v);
                    } else if v < 0 {
                        mux.sink.wheel(WheelDir::Down, -v);
                    }
                    if h > 0 {
                        mux.sink.wheel(WheelDir::Right, h);
                    } else if h < 0 {
                        mux.sink.wheel(WheelDir::Left, -h);
                    }
                }
                StickMode::Spring => {
                    let r = cfg.spring_radius.clamp(10.0, 4000.0);
                    if n > 0.0 {
                        mux.sink.mouse_abs(ux * k * r, -uy * inv * k * r);
                        self.spring_active[side] = true;
                    } else if self.spring_active[side] {
                        mux.sink.mouse_abs(0.0, 0.0);
                        self.spring_active[side] = false;
                    }
                }
                StickMode::Flick => {
                    use std::f32::consts::{PI, TAU};
                    // The stick counts as pushed from 85% out, and as let go under 70%.
                    let raw = (x * x + y * y).sqrt();
                    let out = if self.flick_at[side].is_some() { raw > 0.7 } else { raw > 0.85 };
                    let turn_counts = cfg.flick_turn.clamp(200.0, 200_000.0);
                    if out {
                        let at = x.atan2(y);
                        match self.flick_at[side] {
                            // The flick itself: the whole way round to where the stick points, given over a tenth of a second.
                            None => self.flick_owed[side] = (self.flick_owed[side].0 + at / TAU * turn_counts, 0.1),
                            // Turning the stick round its edge turns the view by as much.
                            Some(was) => {
                                let d = (at - was + PI).rem_euclid(TAU) - PI;
                                move_x += d / TAU * turn_counts;
                            }
                        }
                        self.flick_at[side] = Some(at);
                    } else {
                        self.flick_at[side] = None;
                    }
                    let (owed, left) = self.flick_owed[side];
                    if left > 0.0 {
                        let step = owed * (dt / left).min(1.0);
                        move_x += step;
                        self.flick_owed[side] = (owed - step, (left - dt).max(0.0));
                    }
                }
                StickMode::Off | StickMode::Keys | StickMode::Radial => {}
            }
        }
        // Motion aiming: the controller's own turning moves the mouse.
        let g = &set.gyro;
        if g.enabled {
            let held = match g.key {
                GyroKey::LeftTrigger => snap.triggers[0] > 0.15,
                GyroKey::RightTrigger => snap.triggers[1] > 0.15,
                GyroKey::Button(b) => snap.buttons[b.index()],
            };
            let on = match g.when {
                GyroWhen::Always => true,
                GyroWhen::WhileHeld => held,
                GyroWhen::UnlessHeld => !held,
            };
            if on && dt > 0.0 {
                let [up, right, roll] = snap.gyro;
                let side = match g.turn {
                    GyroTurn::Yaw => right,
                    GyroTurn::Roll => roll,
                    GyroTurn::Both => right + roll,
                };
                // Slow turning is mostly shaky hands: it is damped, the more the slower it is.
                let speed = (side * side + up * up).sqrt() / dt;
                let steady = g.steady.clamp(0.0, 10.0);
                let keep = if steady > 0.0 && speed < steady { speed / steady } else { 1.0 };
                let k = g.sensitivity.clamp(1.0, 500.0) * keep;
                move_x += side * k * if g.invert_x { -1.0 } else { 1.0 };
                move_y += -up * k * g.vertical.clamp(0.0, 3.0) * if g.invert_y { -1.0 } else { 1.0 };
            }
        }
        self.mouse_acc[0] += move_x * mux.speed;
        self.mouse_acc[1] += move_y * mux.speed;
        let mx = self.mouse_acc[0].trunc() as i32;
        let my = self.mouse_acc[1].trunc() as i32;
        self.mouse_acc[0] -= mx as f32;
        self.mouse_acc[1] -= my as f32;
        if mx != 0 || my != 0 {
            mux.sink.mouse_move(mx, my);
        }

        self.virt = PadSnapshot::default();
        for (i, b) in Btn::ALL.into_iter().enumerate() {
            self.virt.buttons[i] = match set.buttons.get(&b) {
                Some(x) if !x.is_empty() => x.pass && alone[i],
                Some(x) if x.turbo => {
                    let v = &self.buttons[i];
                    matches!(v.phase, Phase::Active { .. }) && v.turbo_down
                }
                _ => alone[i],
            };
        }
        for side in 0..2 {
            let t = &set.triggers[side];
            if [&t.binding, &t.full_binding].iter().all(|b| b.is_empty() || b.pass) {
                self.virt.triggers[side] = snap.triggers[side];
            }
            let c = &set.sticks[side];
            let unbound = match c.mode {
                StickMode::Off => true,
                StickMode::Keys => [&c.up, &c.down, &c.left, &c.right].iter().all(|b| b.is_empty() || b.pass),
                StickMode::Radial => c.radial.iter().all(|b| b.is_empty() || b.pass),
                _ => false,
            };
            if unbound {
                self.virt.sticks[side] = snap.sticks[side];
            }
        }

        for e in fx.drain(..) {
            self.sets.apply(e);
        }
        self.fx = fx;
    }

    pub fn release_all<S: Sink>(&mut self, mux: &mut Mux<S>) {
        let mut fx = Vec::new();
        let mut ctx = Ctx { mux, fx: &mut fx, set: 0 };
        for v in self.buttons.iter_mut() {
            v.force_release(&mut ctx);
        }
        for side in self.triggers.iter_mut() {
            for v in side.iter_mut() {
                v.force_release(&mut ctx);
            }
        }
        for side in self.dirs.iter_mut() {
            for v in side.iter_mut() {
                v.force_release(&mut ctx);
            }
        }
        for v in self.radials.iter_mut().chain(&mut self.rings) {
            v.force_release(&mut ctx);
        }
        for v in self.chords.iter_mut() {
            v.force_release(&mut ctx);
        }
        self.chord_on.iter_mut().for_each(|on| *on = false);
        (self.chord_wait, self.chord_taken, self.chord_owed) = Default::default();
        (self.radial_at, self.radial_fire, self.flick_at, self.flick_owed) = Default::default();
        self.sets.drop_temporary();
        self.mouse_acc = [0.0; 2];
        self.scroll_acc = [[0.0; 2]; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Rec {
        log: Vec<String>,
    }

    impl Sink for Rec {
        fn key(&mut self, vk: u16, down: bool) {
            self.log.push(format!("{}{vk}", if down { "+" } else { "-" }));
        }
        fn wheel(&mut self, dir: WheelDir, n: i32) {
            self.log.push(format!("w{dir:?}{n}"));
        }
        fn mouse_move(&mut self, dx: i32, dy: i32) {
            self.log.push(format!("m{dx},{dy}"));
        }
        fn mouse_abs(&mut self, dx: f32, dy: f32) {
            self.log.push(format!("a{},{}", dx.round(), dy.round()));
        }
        fn text(&mut self, t: &str) {
            self.log.push(format!("t{t}"));
        }
        fn run(&mut self, c: &str) {
            self.log.push(format!("r{c}"));
        }
        fn run_macro(&mut self, s: &[MacroStep]) {
            self.log.push(format!("macro{}", s.len()));
        }
        fn run_macro_ref(&mut self, n: &str) {
            self.log.push(format!("ref{n}"));
        }
    }

    fn key(vk: u16) -> Binding {
        Binding { actions: vec![Action::Key { vk }], ..Default::default() }
    }

    fn profile_with(b: Btn, bind: Binding) -> Profile {
        let mut p = Profile::default();
        p.sets[0].buttons.insert(b, bind);
        p
    }

    fn snap_btn(b: Btn, down: bool) -> PadSnapshot {
        let mut s = PadSnapshot::default();
        s.buttons[b.index()] = down;
        s
    }

    fn run(p: &Profile, seq: &[(f64, PadSnapshot)]) -> Vec<String> {
        let mut mux = Mux::new(Rec::default());
        let mut rt = PadRuntime::default();
        for (t, s) in seq {
            rt.tick(s, p, *t, 0.004, &mut mux);
        }
        mux.sink.log
    }

    fn both(a: Btn, b: Btn) -> PadSnapshot {
        let mut s = snap_btn(a, true);
        s.buttons[b.index()] = true;
        s
    }

    fn chord_profile() -> Profile {
        let mut p = profile_with(Btn::A, key(0x41));
        p.sets[0].buttons.insert(Btn::LB, key(0x4C));
        p.sets[0].chords.push(Chord { a: Btn::LB, b: Btn::A, binding: key(0x43) });
        p
    }

    #[test]
    fn a_chord_fires_in_place_of_its_two_buttons() {
        let p = chord_profile();
        let none = PadSnapshot::default();
        // Together: only the chord's key.
        let log = run(&p, &[(0.0, both(Btn::LB, Btn::A)), (0.2, both(Btn::LB, Btn::A)), (0.3, none), (0.4, none)]);
        assert_eq!(log, vec!["+67", "-67"]);
        // One a moment after the other, inside the wait.
        let log = run(&p, &[(0.0, snap_btn(Btn::LB, true)), (0.03, both(Btn::LB, Btn::A)), (0.3, none), (0.4, none)]);
        assert_eq!(log, vec!["+67", "-67"]);
    }

    #[test]
    fn a_chord_button_alone_still_works_after_the_wait() {
        let p = chord_profile();
        let none = PadSnapshot::default();
        // Held alone: its own key, once the wait is over.
        let log = run(&p, &[(0.0, snap_btn(Btn::A, true)), (0.02, snap_btn(Btn::A, true)), (0.06, snap_btn(Btn::A, true)), (0.2, none)]);
        assert_eq!(log, vec!["+65", "-65"]);
        // A press shorter than the wait is still a press.
        let log = run(&p, &[(0.0, snap_btn(Btn::A, true)), (0.02, none), (0.03, none)]);
        assert_eq!(log, vec!["+65", "-65"]);
        // Held first, then its partner: the first keeps its own key and the chord joins it.
        let log = run(&p, &[(0.0, snap_btn(Btn::LB, true)), (0.1, snap_btn(Btn::LB, true)), (0.5, both(Btn::LB, Btn::A)), (0.6, snap_btn(Btn::LB, true)), (0.7, none)]);
        assert_eq!(log, vec!["+76", "+67", "-67", "-76"]);
    }

    #[test]
    fn a_chord_keeps_its_buttons_from_the_virtual_controller() {
        let mut p = Profile::default();
        p.sets[0].chords.push(Chord { a: Btn::X, b: Btn::Y, binding: key(0x43) });
        let mut mux = Mux::new(Rec::default());
        let mut rt = PadRuntime::default();
        rt.tick(&both(Btn::X, Btn::Y), &p, 0.0, 0.004, &mut mux);
        assert!(!rt.virt.buttons[Btn::X.index()] && !rt.virt.buttons[Btn::Y.index()]);
        // Alone, an unbound chord button reaches the virtual controller after the wait.
        let mut rt = PadRuntime::default();
        rt.tick(&snap_btn(Btn::X, true), &p, 0.0, 0.004, &mut mux);
        assert!(!rt.virt.buttons[Btn::X.index()]);
        rt.tick(&snap_btn(Btn::X, true), &p, 0.06, 0.004, &mut mux);
        assert!(rt.virt.buttons[Btn::X.index()]);
    }

    #[test]
    fn press_and_release() {
        let p = profile_with(Btn::A, key(0x41));
        let log = run(&p, &[(0.0, snap_btn(Btn::A, true)), (0.1, snap_btn(Btn::A, false))]);
        assert_eq!(log, vec!["+65", "-65"]);
    }

    #[test]
    fn toggle_holds_until_second_press() {
        let p = profile_with(Btn::A, Binding { toggle: true, ..key(0x41) });
        let up = snap_btn(Btn::A, false);
        let dn = snap_btn(Btn::A, true);
        let log = run(&p, &[(0.0, dn), (0.1, up), (0.5, dn), (0.6, up)]);
        assert_eq!(log, vec!["+65", "-65"]);
    }

    #[test]
    fn tap_vs_hold() {
        let b = Binding { hold_actions: vec![Action::Key { vk: 0x42 }], hold_ms: 300, ..key(0x41) };
        let p = profile_with(Btn::A, b);
        let dn = snap_btn(Btn::A, true);
        let up = snap_btn(Btn::A, false);
        let tap = run(&p, &[(0.0, dn), (0.1, up), (0.2, up)]);
        assert_eq!(tap, vec!["+65", "-65"]);
        let hold = run(&p, &[(0.0, dn), (0.2, dn), (0.31, dn), (0.5, up)]);
        assert_eq!(hold, vec!["+66", "-66"]);
    }

    #[test]
    fn turbo_gap_is_click_to_click_like_steam() {
        // 80 ms means a new click every 80 ms (down 40, up 40), not 80 down and 80 up.
        let p = profile_with(Btn::A, Binding { turbo: true, turbo_gap_ms: 80, ..key(0x41) });
        let dn = snap_btn(Btn::A, true);
        let seq: Vec<(f64, PadSnapshot)> = (0..=200).map(|i| (i as f64 * 0.001, dn)).collect();
        let presses = run(&p, &seq).iter().filter(|e| e.starts_with('+')).count();
        assert_eq!(presses, 3, "clicks at 0, 80 and 160 ms");
    }

    #[test]
    fn key_combo_presses_in_order_and_releases_in_reverse() {
        let p = profile_with(Btn::A, Binding { actions: vec![Action::Key { vk: 0x11 }, Action::Key { vk: 0x56 }], ..Binding::default() });
        let log = run(&p, &[(0.0, snap_btn(Btn::A, true)), (0.05, PadSnapshot::default())]);
        assert_eq!(log, vec!["+17", "+86", "-86", "-17"], "Ctrl + V");
    }

    #[test]
    fn a_discord_action_plays_its_shortcut_once_per_press() {
        let p = profile_with(Btn::A, Binding { actions: vec![Action::Discord { what: DiscordKey::Mute }], ..Binding::default() });
        let log = run(&p, &[(0.0, snap_btn(Btn::A, true)), (0.05, snap_btn(Btn::A, true)), (0.1, PadSnapshot::default())]);
        assert_eq!(log, vec!["macro7"], "Ctrl and Shift down, M tapped, both up; nothing more while held");
        assert_eq!(DiscordKey::Deafen.keys(), [0x11, 0x10, 0x44]);
    }

    #[test]
    fn turbo_pulses() {
        let p = profile_with(Btn::A, Binding { turbo: true, turbo_gap_ms: 100, ..key(0x41) });
        let dn = snap_btn(Btn::A, true);
        let seq: Vec<(f64, PadSnapshot)> = (0..=55).map(|i| (i as f64 * 0.004, dn)).collect();
        let log = run(&p, &seq);
        assert!((4..=6).contains(&log.len()), "{log:?}");
        for (i, e) in log.iter().enumerate() {
            assert_eq!(e, if i % 2 == 0 { "+65" } else { "-65" });
        }
    }

    #[test]
    fn turbo_fastest_and_start_delay() {
        let dn = snap_btn(Btn::A, true);
        let seq: Vec<(f64, PadSnapshot)> = (0..10).map(|i| (i as f64 * 0.001, dn)).collect();
        let fast = profile_with(Btn::A, Binding { turbo: true, turbo_gap: false, ..key(0x41) });
        assert_eq!(run(&fast, &seq).len(), 10, "one change per poll");
        let late = profile_with(Btn::A, Binding { turbo: true, turbo_gap: false, turbo_start: true, turbo_start_ms: 100, ..key(0x41) });
        let seq: Vec<(f64, PadSnapshot)> = (0..=110).map(|i| (i as f64 * 0.001, dn)).collect();
        let log = run(&late, &seq);
        assert_eq!(log[0], "+65");
        assert!((10..=12).contains(&log.len()), "held until 100 ms, then clicks: {log:?}");
    }

    #[test]
    fn turbo_toggle_keeps_clicking_after_release() {
        let p = profile_with(Btn::A, Binding { turbo: true, toggle: true, turbo_gap_ms: 10, ..key(0x41) });
        let (dn, up) = (snap_btn(Btn::A, true), snap_btn(Btn::A, false));
        let mut seq = vec![(0.0, dn), (0.005, up)];
        seq.extend((1..=10).map(|i| (0.005 + i as f64 * 0.01, up)));
        let n = run(&p, &seq).len();
        assert!(n >= 9, "kept clicking: {n}");
        seq.push((0.2, dn));
        seq.push((0.21, up));
        seq.push((0.5, up));
        let log = run(&p, &seq);
        assert!(log.last().unwrap().starts_with('-'), "second press stops and releases");
    }

    #[test]
    fn adv_deadzone_shapes() {
        let mut a = AdvStick { enabled: true, inner: 0.2, outer: 1.0, ..Default::default() };
        assert_eq!(adv_process(0.13, 0.13, &a).0, 0.0, "circle: 0.18 from centre is inside 0.2");
        a.shape = DeadzoneShape::Square;
        assert_eq!(adv_process(0.19, 0.19, &a).0, 0.0, "square hides the diagonal corner");
        a.shape = DeadzoneShape::Cross;
        let (x, y, _) = adv_process(0.6, 0.1, &a);
        assert!(x > 0.4 && y == 0.0, "cross kills drift on the other axis");
        a.shape = DeadzoneShape::Circle;
        a.anti_deadzone = 0.3;
        let (x, _, _) = adv_process(0.25, 0.0, &a);
        assert!(x >= 0.3, "anti-deadzone floor: {x}");
        a.anti_deadzone_buffer = 0.1;
        assert_eq!(adv_process(0.25, 0.0, &a).0, 0.0, "inside the buffer sends nothing");
        a = AdvStick { enabled: true, inner: 0.0, h_scale: 0.5, invert_y: true, output_axis: OutputAxis::Both, ..Default::default() };
        let (x, y, _) = adv_process(1.0, 0.0, &a);
        assert!((x - 0.5).abs() < 0.06 && y == 0.0);
        let (_, y, _) = adv_process(0.0, 0.9, &a);
        assert!(y < 0.0);
    }

    #[test]
    fn outer_ring_fires() {
        let mut p = profile_with(Btn::A, key(0x41));
        let a = &mut p.sets[0].sticks[0].adv;
        a.enabled = true;
        a.ring = key(0x10);
        a.ring_radius = 0.8;
        let mut far = PadSnapshot::default();
        far.sticks[0] = [1.0, 0.0];
        let log = run(&p, &[(0.0, PadSnapshot::default()), (0.01, far), (0.02, PadSnapshot::default())]);
        assert_eq!(log, vec!["+16", "-16"]);
    }

    #[test]
    fn keys_press_controller_inputs() {
        // F presses A, which is bound to the Q key; G presses the right trigger, which has nothing bound.
        let mut p = profile_with(Btn::A, key(0x51));
        p.sets[0].key_pad.insert(0x46, PadTarget::Button(Btn::A));
        p.sets[0].key_pad.insert(0x47, PadTarget::RightTrigger);
        // F also has an ordinary bind, which the controller bind replaces.
        p.sets[0].keys.insert(0x46, key(0x5A));
        let kbm = KbmRuntime::default();
        assert!(kbm.has_pad_keys(&p));
        let mut bound = kbm.bound(&p);
        bound.sort_unstable();
        assert_eq!(bound, vec![0x46, 0x47], "both keys are hidden from games");

        let mut rt = PadRuntime::default();
        let mut krt = KbmRuntime::default();
        let mut mux = Mux::new(Rec::default());
        for (t, held) in [(0.0, false), (0.01, true), (0.02, true), (0.03, false)] {
            let down = |vk: u16| held && (vk == 0x46 || vk == 0x47);
            let mut snap = PadSnapshot::default();
            krt.press_pad_keys(down, &p, &mut snap);
            assert_eq!(snap.buttons[Btn::A.index()], held);
            assert_eq!(snap.triggers[1], if held { 1.0 } else { 0.0 });
            rt.tick(&snap, &p, t, 0.01, &mut mux);
            krt.tick(down, &p, t, &mut mux);
            if held {
                assert!(!rt.virt.buttons[Btn::A.index()], "A is bound, so the virtual pad doesn't see it");
                assert_eq!(rt.virt.triggers[1], 1.0, "the unbound trigger is pressed on the virtual pad");
            }
        }
        assert_eq!(mux.sink.log, vec!["+81", "-81"], "F did A's bind (Q) and not its own (Z)");
    }

    #[test]
    fn virtual_pad_turbo_and_passthrough() {
        let mut p = profile_with(Btn::A, Binding { turbo: true, turbo_gap_ms: 10, ..Binding::default() });
        p.sets[0].buttons.insert(Btn::B, key(0x42));
        let mut rt = PadRuntime::default();
        let mut mux = Mux::new(Rec::default());
        let mut s = PadSnapshot::default();
        s.buttons[0] = true;
        s.buttons[1] = true;
        s.buttons[2] = true;
        let mut seen = Vec::new();
        for i in 0..20 {
            rt.tick(&s, &p, i as f64 * 0.006, 0.006, &mut mux);
            seen.push(rt.virt.buttons[0]);
            assert!(!rt.virt.buttons[1], "a bound button is kept from the virtual pad");
            assert!(rt.virt.buttons[2], "an unbound button passes through");
        }
        assert!(seen.iter().any(|x| *x) && seen.iter().any(|x| !*x), "unbound turbo pulses: {seen:?}");
        assert!(mux.sink.log.iter().all(|e| e.ends_with("66")), "turbo with no action sends no keys: {:?}", mux.sink.log);
    }

    #[test]
    fn a_rebind_can_send_its_own_button_too() {
        let mut p = profile_with(Btn::A, Binding { pass: true, ..key(0x4F) });
        p.sets[0].buttons.insert(Btn::B, key(0x42));
        p.sets[0].triggers[0].binding = Binding { pass: true, ..key(0x51) };
        p.sets[0].triggers[1].binding = key(0x45);
        let mut rt = PadRuntime::default();
        let mut mux = Mux::new(Rec::default());
        let mut s = PadSnapshot::default();
        s.buttons[0] = true;
        s.buttons[1] = true;
        s.triggers = [1.0, 1.0];
        rt.tick(&s, &p, 0.0, 0.004, &mut mux);
        assert!(rt.virt.buttons[0], "the button is still pressed on the virtual pad");
        assert!(!rt.virt.buttons[1], "a rebind without the setting keeps its button back");
        assert_eq!(rt.virt.triggers, [1.0, 0.0], "the same for triggers");
        assert!(mux.sink.log.contains(&"+79".to_string()), "and the key is pressed as well: {:?}", mux.sink.log);
        s.buttons[0] = false;
        rt.tick(&s, &p, 0.01, 0.004, &mut mux);
        assert!(!rt.virt.buttons[0], "let go, it lets go");
    }

    #[test]
    fn l3_turbo_starts_at_once_and_stops_on_release() {
        let p = profile_with(Btn::LStick, Binding { turbo: true, turbo_gap_ms: 10, ..Binding::default() });
        let i = Btn::LStick.index();
        let mut rt = PadRuntime::default();
        let mut mux = Mux::new(Rec::default());
        let mut held = PadSnapshot::default();
        held.buttons[i] = true;
        rt.tick(&held, &p, 0.0, 0.004, &mut mux);
        assert!(rt.virt.buttons[i], "pressed straight away");
        let mut seen = Vec::new();
        for k in 1..30 {
            rt.tick(&held, &p, k as f64 * 0.004, 0.004, &mut mux);
            seen.push(rt.virt.buttons[i]);
        }
        assert!(seen.iter().any(|x| !*x) && seen.iter().any(|x| *x), "pulses while held: {seen:?}");
        for k in 30..40 {
            rt.tick(&PadSnapshot::default(), &p, k as f64 * 0.004, 0.004, &mut mux);
            assert!(!rt.virt.buttons[i], "stops on release");
        }
    }

    #[test]
    fn turbo_click_limit() {
        let p = profile_with(Btn::A, Binding { turbo: true, turbo_gap: false, turbo_limit: true, turbo_count: 3, ..key(0x41) });
        let dn = snap_btn(Btn::A, true);
        let seq: Vec<(f64, PadSnapshot)> = (0..40).map(|i| (i as f64 * 0.001, dn)).collect();
        assert_eq!(run(&p, &seq), vec!["+65", "-65", "+65", "-65", "+65", "-65"]);
    }

    #[test]
    fn shared_key_refcount() {
        let mut p = profile_with(Btn::A, key(0x41));
        p.sets[0].buttons.insert(Btn::B, key(0x41));
        let mut both = PadSnapshot::default();
        both.buttons[Btn::A.index()] = true;
        both.buttons[Btn::B.index()] = true;
        let log = run(&p, &[(0.0, both), (0.1, snap_btn(Btn::B, true)), (0.2, PadSnapshot::default())]);
        assert_eq!(log, vec!["+65", "-65"]);
    }

    #[test]
    fn hold_set_shift_and_return() {
        let mut p = profile_with(Btn::LB, Binding { actions: vec![Action::Set { index: 1, mode: SetMode::Hold }], ..Default::default() });
        p.sets[0].buttons.insert(Btn::A, key(0x41));
        p.sets[1].buttons.insert(Btn::A, key(0x42));
        let mut lb_a = snap_btn(Btn::LB, true);
        lb_a.buttons[Btn::A.index()] = true;
        let log = run(
            &p,
            &[
                (0.0, snap_btn(Btn::LB, true)),
                (0.1, lb_a),
                (0.2, snap_btn(Btn::LB, true)),
                (0.3, PadSnapshot::default()),
                (0.4, snap_btn(Btn::A, true)),
                (0.5, PadSnapshot::default()),
            ],
        );
        assert_eq!(log, vec!["+66", "-66", "+65", "-65"]);
    }

    #[test]
    fn dirs_four_and_eight_way() {
        let mut c = StickCfg { deadzone: 0.1, outer: 1.0, ..Default::default() };
        let d = 0.7071;
        assert_eq!(stick_dirs(d, d, &c), [true, false, false, true]);
        assert_eq!(stick_dirs(0.0, -1.0, &c), [false, true, false, false]);
        assert_eq!(stick_dirs(0.05, 0.05, &c), [false; 4]);
        c.eight_way = false;
        assert_eq!(stick_dirs(1.0, 0.3, &c), [false, false, false, true]);
        assert_eq!(stick_dirs(-0.2, 1.0, &c), [true, false, false, false]);
    }

    #[test]
    fn deadzone_rescales() {
        let (_, _, n) = radial(0.1, 0.0, 0.15, 0.95);
        assert_eq!(n, 0.0);
        let (ux, _, n) = radial(0.55, 0.0, 0.15, 0.95);
        assert!((n - 0.5).abs() < 1e-4 && (ux - 1.0).abs() < 1e-6);
        assert_eq!(radial(f32::NAN, 0.0, 0.1, 1.0).2, 0.0);
    }

    #[test]
    fn stick_mouse_moves_right() {
        let mut p = Profile::default();
        p.sets[0].sticks[0].mode = StickMode::Mouse;
        p.sets[0].sticks[0].curve = Curve::Linear;
        p.sets[0].sticks[0].sensitivity = 1000.0;
        let mut s = PadSnapshot::default();
        s.sticks[0] = [1.0, 0.0];
        let mut mux = Mux::new(Rec::default());
        let mut rt = PadRuntime::default();
        for i in 0..250 {
            rt.tick(&s, &p, i as f64 * 0.004, 0.004, &mut mux);
        }
        let total: i32 = mux.sink.log.iter().filter_map(|l| l.strip_prefix('m')).map(|v| v.split(',').next().unwrap().parse::<i32>().unwrap()).sum();
        assert!((995..=1001).contains(&total), "moved {total}");
    }

    #[test]
    fn release_all_clears_keys() {
        let p = profile_with(Btn::A, key(0x41));
        let mut mux = Mux::new(Rec::default());
        let mut rt = PadRuntime::default();
        rt.tick(&snap_btn(Btn::A, true), &p, 0.0, 0.004, &mut mux);
        rt.release_all(&mut mux);
        assert_eq!(mux.held_keys(), 0);
        assert_eq!(mux.sink.log, vec!["+65", "-65"]);
    }

    #[test]
    fn a_double_tap_has_its_own_action_and_one_tap_still_taps() {
        let mut bind = key(65);
        bind.double_actions = vec![Action::Key { vk: 66 }];
        let p = profile_with(Btn::A, bind);
        let (down, up) = (snap_btn(Btn::A, true), snap_btn(Btn::A, false));
        // One short press: nothing until the wait for a second press runs out, then a tap.
        let log = run(&p, &[(0.0, down), (0.05, up), (0.2, up), (0.31, up), (0.4, up)]);
        assert_eq!(log, ["+65", "-65"]);
        // Two short presses: the double-tap's key, down for as long as the second press is.
        let log = run(&p, &[(0.0, down), (0.05, up), (0.15, down), (0.3, down), (0.35, up)]);
        assert_eq!(log, ["+66", "-66"]);
        // Held: it is the ordinary key, down until let go.
        let log = run(&p, &[(0.0, down), (0.3, down), (0.5, down), (0.6, up)]);
        assert_eq!(log, ["+65", "-65"]);
    }

    #[test]
    fn a_flick_turns_to_where_the_stick_points_and_follows_it_round() {
        let mut p = Profile::default();
        p.sets[0].sticks[1].mode = StickMode::Flick;
        p.sets[0].sticks[1].flick_turn = 8000.0;
        let at = |x: f32, y: f32| PadSnapshot { sticks: [[0.0, 0.0], [x, y]], ..Default::default() };
        let moved = |log: &[String]| log.iter().filter_map(|l| l.strip_prefix('m')).map(|l| l.split(',').next().unwrap().parse::<i32>().unwrap()).sum::<i32>();
        // Straight right is a quarter turn: 2000 counts, given over the next tenth of a second.
        let mut seq = vec![(0.0, at(0.0, 0.0))];
        seq.extend((1..=40).map(|i| (i as f64 * 0.004, at(1.0, 0.0))));
        let log = run(&p, &seq);
        assert!((moved(&log) - 2000).abs() <= 2, "{}", moved(&log));
        // Then round to straight down is another quarter turn, as the stick moves.
        seq.extend((41..=80).map(|i| {
            let a = std::f32::consts::FRAC_PI_2 * (1.0 + (i - 40) as f32 / 40.0);
            (i as f64 * 0.004, at(a.sin(), a.cos()))
        }));
        let log = run(&p, &seq);
        assert!((moved(&log) - 4000).abs() <= 3, "{}", moved(&log));
        // Up is where you already look: no turn at all.
        let log = run(&p, &[(0.0, at(0.0, 0.0)), (0.004, at(0.0, 1.0)), (0.2, at(0.0, 1.0))]);
        assert_eq!(moved(&log), 0);
    }

    #[test]
    fn motion_aims_only_while_its_button_is_held() {
        let mut p = Profile::default();
        p.sets[0].gyro = GyroCfg { enabled: true, sensitivity: 10.0, vertical: 0.5, steady: 0.0, ..Default::default() };
        // A tenth of a degree a pass to the right and up, with and without the left trigger.
        let turn = |lt: f32| PadSnapshot { triggers: [lt, 0.0], gyro: [0.1, 0.1, 0.0], ..Default::default() };
        let seq: Vec<(f64, PadSnapshot)> = (0..100).map(|i| (i as f64 * 0.004, turn(1.0))).collect();
        let log = run(&p, &seq);
        let sum = |k: usize| log.iter().filter_map(|l| l.strip_prefix('m')).map(|l| l.split(',').nth(k).unwrap().parse::<i32>().unwrap()).sum::<i32>();
        // Ten degrees right at ten counts a degree, and half that upwards (up is minus on screen).
        assert!((sum(0) - 100).abs() <= 1 && (sum(1) + 50).abs() <= 1, "{} {}", sum(0), sum(1));
        let seq: Vec<(f64, PadSnapshot)> = (0..100).map(|i| (i as f64 * 0.004, turn(0.0))).collect();
        assert!(run(&p, &seq).is_empty());
    }

    #[test]
    fn a_radial_menu_fires_what_the_stick_pointed_at_when_it_is_let_go() {
        let mut p = Profile::default();
        p.sets[0].sticks[0].mode = StickMode::Radial;
        p.sets[0].sticks[0].radial[2] = key(70);
        p.sets[0].sticks[0].radial[5] = key(71);
        let at = |x: f32, y: f32| PadSnapshot { sticks: [[x, y], [0.0, 0.0]], ..Default::default() };
        // Out to the right (slot 2) and back: one press of its key. Nothing while it is still out.
        assert!(run(&p, &[(0.0, at(1.0, 0.0)), (0.1, at(1.0, 0.0))]).is_empty());
        let log = run(&p, &[(0.0, at(1.0, 0.0)), (0.1, at(0.0, 0.0)), (0.2, at(0.0, 0.0))]);
        assert_eq!(log, ["+70", "-70"]);
        // Down and to the left is slot 5.
        let log = run(&p, &[(0.0, at(-0.7, -0.7)), (0.1, at(0.0, 0.0)), (0.2, at(0.0, 0.0))]);
        assert_eq!(log, ["+71", "-71"]);
    }
}

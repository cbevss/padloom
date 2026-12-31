//! Profile data model. Serialized as JSON in %APPDATA%\Padloom\profiles.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SET_COUNT: usize = 8;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Btn {
    A,
    B,
    X,
    Y,
    LB,
    RB,
    Back,
    Start,
    Guide,
    LStick,
    RStick,
    DUp,
    DDown,
    DLeft,
    DRight,
    Touchpad,
    Misc1,
}

pub const BTN_COUNT: usize = 17;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ControllerKind {
    #[default]
    Xbox,
    /// DualSense (PS5).
    PlayStation,
    /// DualShock 4 (PS4).
    PlayStation4,
    Nintendo,
}

/// Sony USB product IDs for the DualShock 4 (v1, v2, wireless adapter).
const DS4_PIDS: [u16; 3] = [0x05C4, 0x09CC, 0x0BA0];

impl ControllerKind {
    pub fn detect(vendor: Option<u16>, product: Option<u16>, name: &str) -> Self {
        let n = name.to_lowercase();
        let ps4_name = n.contains("dualshock") || n.contains("ps4");
        match vendor {
            Some(0x054C) if product.is_some_and(|p| DS4_PIDS.contains(&p)) || ps4_name => ControllerKind::PlayStation4,
            Some(0x054C) => ControllerKind::PlayStation,
            Some(0x057E) => ControllerKind::Nintendo,
            _ if ps4_name => ControllerKind::PlayStation4,
            _ if n.contains("dualsense") || n.contains("ps5") || n.contains("playstation") => ControllerKind::PlayStation,
            _ if n.contains("switch") || n.contains("joy-con") || n.contains("nintendo") => ControllerKind::Nintendo,
            _ => ControllerKind::Xbox,
        }
    }

    /// DualSense Edge (Sony 054C:0DF2). It reports as a DualSense otherwise.
    pub fn is_edge(vendor: Option<u16>, product: Option<u16>, name: &str) -> bool {
        (vendor == Some(0x054C) && product == Some(0x0DF2)) || name.to_lowercase().contains("edge")
    }

    pub fn is_playstation(self) -> bool {
        matches!(self, ControllerKind::PlayStation | ControllerKind::PlayStation4)
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ControllerKind::Xbox => "Xbox controller",
            ControllerKind::PlayStation => "DualSense (PS5)",
            ControllerKind::PlayStation4 => "DualShock 4 (PS4)",
            ControllerKind::Nintendo => "Switch Pro controller",
        }
    }

    /// Button names as printed on this family of controller. Positions follow the Xbox layout
    /// (A = bottom face button), which is how the controller library reports them.
    pub fn label(self, b: Btn) -> &'static str {
        use ControllerKind::*;
        match (self, b) {
            (PlayStation4, Btn::Back) => "Share",
            (PlayStation4, Btn::Misc1) => "Extra button",
            (PlayStation4, _) => PlayStation.label(b),
            (PlayStation, Btn::A) => "Cross",
            (PlayStation, Btn::B) => "Circle",
            (PlayStation, Btn::X) => "Square",
            (PlayStation, Btn::Y) => "Triangle",
            (PlayStation, Btn::LB) => "L1",
            (PlayStation, Btn::RB) => "R1",
            (PlayStation, Btn::Back) => "Create",
            (PlayStation, Btn::Start) => "Options",
            (PlayStation, Btn::Guide) => "PS button",
            (PlayStation, Btn::LStick) => "L3",
            (PlayStation, Btn::RStick) => "R3",
            (PlayStation, Btn::Misc1) => "Mute",
            (Nintendo, Btn::A) => "B",
            (Nintendo, Btn::B) => "A",
            (Nintendo, Btn::X) => "Y",
            (Nintendo, Btn::Y) => "X",
            (Nintendo, Btn::LB) => "L",
            (Nintendo, Btn::RB) => "R",
            (Nintendo, Btn::Back) => "Minus",
            (Nintendo, Btn::Start) => "Plus",
            (Nintendo, Btn::Guide) => "Home",
            (Nintendo, Btn::Misc1) => "Capture",
            (Xbox, Btn::Misc1) => "Share",
            _ => b.label(),
        }
    }

    pub fn trigger_label(self, s: Side) -> &'static str {
        match (self, s) {
            (ControllerKind::PlayStation | ControllerKind::PlayStation4, Side::Left) => "L2",
            (ControllerKind::PlayStation | ControllerKind::PlayStation4, Side::Right) => "R2",
            (ControllerKind::Nintendo, Side::Left) => "ZL",
            (ControllerKind::Nintendo, Side::Right) => "ZR",
            (_, Side::Left) => "Left trigger",
            (_, Side::Right) => "Right trigger",
        }
    }

    pub fn has_touchpad(self) -> bool {
        self.is_playstation()
    }
}

impl Btn {
    /// Buttons the controller library reports by name; Touchpad and Misc1 are learned per controller.
    pub fn needs_learning(self) -> bool {
        matches!(self, Btn::Touchpad | Btn::Misc1)
    }

    pub fn key(self) -> &'static str {
        match self {
            Btn::Touchpad => "Touchpad",
            Btn::Misc1 => "Misc1",
            _ => "",
        }
    }

    pub const ALL: [Btn; BTN_COUNT] = [
        Btn::A,
        Btn::B,
        Btn::X,
        Btn::Y,
        Btn::LB,
        Btn::RB,
        Btn::Back,
        Btn::Start,
        Btn::Guide,
        Btn::LStick,
        Btn::RStick,
        Btn::DUp,
        Btn::DDown,
        Btn::DLeft,
        Btn::DRight,
        Btn::Touchpad,
        Btn::Misc1,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|b| *b == self).unwrap_or(0)
    }

    pub fn label(self) -> &'static str {
        match self {
            Btn::A => "A",
            Btn::B => "B",
            Btn::X => "X",
            Btn::Y => "Y",
            Btn::LB => "Left bumper",
            Btn::RB => "Right bumper",
            Btn::Back => "Back / View",
            Btn::Start => "Start / Menu",
            Btn::Guide => "Guide",
            Btn::LStick => "Left stick click",
            Btn::RStick => "Right stick click",
            Btn::DUp => "D-pad up",
            Btn::DDown => "D-pad down",
            Btn::DLeft => "D-pad left",
            Btn::DRight => "D-pad right",
            Btn::Touchpad => "Touchpad",
            Btn::Misc1 => "Extra button",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn idx(self) -> usize {
        match self {
            Side::Left => 0,
            Side::Right => 1,
        }
    }
}

/// A selectable element of the controller in the UI.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Element {
    Button(Btn),
    Trigger(Side),
    Stick(Side),
}

impl Element {
    pub fn label(self, kind: ControllerKind) -> String {
        match self {
            Element::Button(b) => kind.label(b).to_string(),
            Element::Trigger(s) => kind.trigger_label(s).to_string(),
            Element::Stick(Side::Left) => "Left stick".into(),
            Element::Stick(Side::Right) => "Right stick".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum WheelDir {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetMode {
    /// Active only while the input is held.
    Hold,
    /// Press once to enter, press again to return.
    Toggle,
    /// Switch permanently.
    Switch,
}

/// Virtual-key codes are standard Windows VK_* values. 1, 2, 4, 5 and 6 are mouse buttons.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "type")]
pub enum Action {
    Key { vk: u16 },
    Wheel { dir: WheelDir },
    MouseMove { dx: i32, dy: i32 },
    Text { text: String },
    Run { command: String },
    Macro { steps: Vec<MacroStep> },
    /// Runs a macro from the shared macro library by name.
    MacroRef { name: String },
    Set { index: u8, mode: SetMode },
    /// Presses one of Discord's shortcuts once: mute or deafen.
    Discord { what: DiscordKey },
    /// Opens the on-screen keyboard, or shuts it.
    Keyboard,
}

/// What a Discord action does.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum DiscordKey {
    Mute,
    Deafen,
}

impl DiscordKey {
    /// Discord's own shortcut for it: Ctrl+Shift+M or Ctrl+Shift+D.
    pub fn keys(self) -> [u16; 3] {
        [0x11, 0x10, if self == DiscordKey::Mute { 0x4D } else { 0x44 }]
    }

    pub fn label(self) -> &'static str {
        if self == DiscordKey::Mute { "Discord: toggle mute" } else { "Discord: toggle deafen" }
    }

    /// The shortcut as key presses: the modifiers go down first and stay down around a tap of
    /// the letter. Pressed all at the same instant, Discord doesn't see it as the shortcut.
    pub fn steps(self) -> Vec<MacroStep> {
        use MacroStep::*;
        let [a, b, c] = self.keys();
        vec![Down { vk: a }, Down { vk: b }, Wait { ms: 30 }, Tap { vk: c }, Wait { ms: 30 }, Up { vk: b }, Up { vk: a }]
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct MacroDef {
    pub name: String,
    pub steps: Vec<MacroStep>,
    /// How many times the steps play per trigger.
    pub repeat: u32,
    /// Keyboard or mouse key that plays this macro from anywhere (when mapping is on).
    pub hotkey: Option<u16>,
}

impl Default for MacroDef {
    fn default() -> Self {
        Self { name: "New macro".into(), steps: Vec::new(), repeat: 1, hotkey: None }
    }
}

impl MacroDef {
    /// Approximate play time in milliseconds (taps hold for 15 ms). Hold-to-repeat sections count once.
    pub fn duration_ms(&self) -> u64 {
        let mut stack: Vec<(u64, u64)> = vec![(0, 1)]; // (time so far, multiplier)
        for s in &self.steps {
            match s {
                MacroStep::Wait { ms } => stack.last_mut().unwrap().0 += *ms as u64,
                MacroStep::Tap { .. } => stack.last_mut().unwrap().0 += 15,
                MacroStep::RepeatStart { times } => stack.push((0, if *times == REPEAT_UNTIL_STOPPED { 1 } else { (*times).max(1) as u64 })),
                MacroStep::RepeatEnd if stack.len() > 1 => {
                    let (t, n) = stack.pop().unwrap();
                    stack.last_mut().unwrap().0 += t * n;
                }
                _ => {}
            }
        }
        while stack.len() > 1 {
            let (t, n) = stack.pop().unwrap();
            stack.last_mut().unwrap().0 += t * n;
        }
        stack[0].0 * self.repeat.max(1) as u64
    }

    /// Whether any section repeats while the trigger is held.
    pub fn repeats_while_held(&self) -> bool {
        self.steps.iter().any(|s| matches!(s, MacroStep::RepeatStart { times: 0 }))
    }
}

impl Action {
    /// Held actions stay down while the input is engaged; the rest fire once on engage.
    pub fn is_held(&self) -> bool {
        matches!(
            self,
            Action::Key { .. } | Action::Wheel { .. } | Action::Set { mode: SetMode::Hold, .. }
        )
    }
}

/// Most steps an unrolled macro may grow to; past this, fixed repeats are written once.
pub const UNROLL_LIMIT: usize = 2000;

/// Expands fixed-count repeat sections into plain steps, for exports without repeats and the timeline.
/// Sections that repeat while held or until stopped stay as one pass; the flag reports them.
pub fn unroll_steps(steps: &[MacroStep]) -> (Vec<MacroStep>, bool) {
    fn walk(steps: &[MacroStep], i: &mut usize, out: &mut Vec<MacroStep>, open_ended: &mut bool) {
        while *i < steps.len() {
            let s = &steps[*i];
            *i += 1;
            match s {
                MacroStep::RepeatStart { times } => {
                    let mut body = Vec::new();
                    walk(steps, i, &mut body, open_ended);
                    let n = match *times {
                        0 | REPEAT_UNTIL_STOPPED => {
                            *open_ended = true;
                            1
                        }
                        n => n as usize,
                    };
                    let n = if out.len() + body.len() * n > UNROLL_LIMIT { 1 } else { n };
                    for _ in 0..n {
                        out.extend(body.iter().cloned());
                    }
                }
                MacroStep::RepeatEnd => return,
                other => out.push(other.clone()),
            }
        }
    }
    let mut out = Vec::new();
    let mut open_ended = false;
    let mut i = 0;
    walk(steps, &mut i, &mut out, &mut open_ended);
    (out, open_ended)
}

/// One key or mouse button held for a stretch of a macro, in milliseconds from the start.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HoldBar {
    pub vk: u16,
    pub start: u64,
    pub end: u64,
}

/// When each key and mouse button is down during one play of `steps`, with fixed repeats expanded
/// (open-ended ones once). Taps last 15 ms, as when playing. Returns the bars and the total length.
pub fn timeline(steps: &[MacroStep]) -> (Vec<HoldBar>, u64) {
    let (flat, _) = unroll_steps(steps);
    let mut t = 0u64;
    let mut open: Vec<(u16, u64)> = Vec::new();
    let mut bars = Vec::new();
    for s in &flat {
        match s {
            MacroStep::Tap { vk } => {
                bars.push(HoldBar { vk: *vk, start: t, end: t + 15 });
                t += 15;
            }
            MacroStep::Down { vk } => {
                if !open.iter().any(|(v, _)| v == vk) {
                    open.push((*vk, t));
                }
            }
            MacroStep::Up { vk } => {
                if let Some(pos) = open.iter().position(|(v, _)| v == vk) {
                    let (v, start) = open.remove(pos);
                    bars.push(HoldBar { vk: v, start, end: t });
                }
            }
            MacroStep::Wait { ms } => t += (*ms).min(60_000) as u64,
            _ => {}
        }
    }
    // Anything still held is released when the macro ends.
    for (vk, start) in open {
        bars.push(HoldBar { vk, start, end: t });
    }
    (bars, t)
}

/// `RepeatStart` value for a section that repeats until the macro is stopped.
pub const REPEAT_UNTIL_STOPPED: u32 = u32::MAX;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "type")]
pub enum MacroStep {
    Tap { vk: u16 },
    Down { vk: u16 },
    Up { vk: u16 },
    Wheel { dir: WheelDir, notches: u32 },
    Move { dx: i32, dy: i32 },
    Wait { ms: u32 },
    Text { text: String },
    /// Start of a repeated section. `times`: 0 = while the trigger is held,
    /// [`REPEAT_UNTIL_STOPPED`] = until the macro is stopped, otherwise that many passes.
    RepeatStart { times: u32 },
    /// End of the innermost repeated section.
    RepeatEnd,
    /// A label in the step list. Does nothing when the macro plays.
    Note { text: String },
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Binding {
    pub actions: Vec<Action>,
    /// Fired instead of `actions` when the input is held longer than `hold_ms`.
    pub hold_actions: Vec<Action>,
    pub hold_ms: u32,
    /// Fired instead of `actions` when the input is pressed twice within `double_ms`.
    pub double_actions: Vec<Action>,
    pub double_ms: u32,
    pub toggle: bool,
    /// Turbo: keeps pressing and releasing the actions while held (or while toggled on).
    pub turbo: bool,
    /// Wait between clicks is on; off = as fast as the engine runs (one poll on, one off).
    pub turbo_gap: bool,
    /// Time each press and each release lasts, in ms.
    pub turbo_gap_ms: u32,
    /// Wait before clicking starts is on (the first press is held until then).
    pub turbo_start: bool,
    pub turbo_start_ms: u32,
    /// Stop after a number of clicks (until the button is pressed again).
    pub turbo_limit: bool,
    pub turbo_count: u32,
    /// A key that switches this rebind on and off while Padloom runs. With one set, the rebind
    /// is off until the key is pressed, unless `on_at_start`.
    pub enable_key: Option<crate::scripts::Hotkey>,
    pub on_at_start: bool,
    /// A key that switches this rebind's turbo on and off.
    pub turbo_key: Option<crate::scripts::Hotkey>,
    /// The virtual controller still shows the input itself, alongside what the rebind sends.
    pub pass: bool,
    /// The list of steps the rebind plays in place of its actions, while that is on.
    pub adv: Advanced,
}

/// A rebind made on the Advanced tab: a list of steps played in order, with waits, parts for a
/// longer press, for letting go and for how far a trigger or stick is pushed, and parts that take
/// turns from one press to the next.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Advanced {
    /// The steps are what counts, not the actions. The other is kept either way.
    pub on: bool,
    /// Said in place of what the rebind does, if it was given one.
    pub name: String,
    pub steps: Vec<Step>,
    /// How long something is pressed that is let go of by itself.
    pub press_ms: u32,
    /// Start again with the first part when nothing was pressed for a while.
    pub reset: bool,
    pub reset_ms: u32,
    pub pace: Pace,
}

impl Default for Advanced {
    fn default() -> Self {
        Self { on: false, name: String::new(), steps: Vec::new(), press_ms: 100, reset: false, reset_ms: 5000, pace: Pace::Steady }
    }
}

/// How turbo goes with how far a trigger or stick is pushed. A key or button counts as pushed
/// all the way.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pace {
    #[default]
    Steady,
    /// As often, but pressed for longer each time the farther it is pushed.
    Longer,
    /// More often the farther it is pushed.
    Faster,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum MoveDir {
    Up,
    Down,
    Left,
    Right,
}

/// One step of an advanced rebind.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "type")]
pub enum Step {
    /// Presses these together. What can be held stays held until the input is let go of.
    Do { actions: Vec<Action> },
    /// Keeps moving the mouse, so many pixels a second.
    Move { dir: MoveDir, speed: u32 },
    /// All the mouse movement Padloom makes goes at so many hundredths of its speed meanwhile.
    MouseSpeed { percent: u32 },
    /// Lets go of everything and changes to another profile.
    Profile { name: String },
    /// Waits, with what is pressed still pressed. Letting go of the input ends the list here.
    Delay { ms: u32 },
    /// Lets go of what is pressed, waits, and goes on even if the input was let go of.
    Pause { ms: u32 },
    /// The steps after it are pressed for this long and then let go of.
    PressTime { ms: u32 },
    /// What follows waits for the input to have been held this long.
    Hold { ms: u32 },
    /// What follows is for letting go, after the input was held at least this long.
    Release { ms: u32 },
    /// What follows is for when the trigger or stick is pushed this much farther.
    Distance { percent: u32 },
    /// What follows is for the next press.
    Cycle,
}

impl Advanced {
    /// Steps that do what a rebind did so far, to go on from.
    pub fn from_basic(b: &Binding) -> Vec<Step> {
        let mut steps = Vec::new();
        if !b.actions.is_empty() {
            steps.push(Step::Do { actions: b.actions.clone() });
        }
        if !b.hold_actions.is_empty() {
            steps.extend([Step::Hold { ms: b.hold_ms }, Step::Do { actions: b.hold_actions.clone() }]);
        }
        steps
    }
}

impl Default for Binding {
    fn default() -> Self {
        Self {
            actions: Vec::new(),
            hold_actions: Vec::new(),
            hold_ms: 350,
            double_actions: Vec::new(),
            double_ms: 250,
            toggle: false,
            turbo: false,
            turbo_gap: true,
            turbo_gap_ms: 100,
            turbo_start: false,
            turbo_start_ms: 300,
            turbo_limit: false,
            turbo_count: 10,
            enable_key: None,
            on_at_start: false,
            turbo_key: None,
            pass: false,
            adv: Advanced::default(),
        }
    }
}

impl Binding {
    pub fn is_empty(&self) -> bool {
        if self.adv.on { self.adv.steps.is_empty() } else { self.actions.is_empty() && self.hold_actions.is_empty() && self.double_actions.is_empty() }
    }

    /// Nothing chosen on either tab, so there is nothing to keep of it.
    pub fn is_blank(&self) -> bool {
        self.is_empty() && !self.toggle && !self.turbo && !self.adv.on && self.adv.steps.is_empty()
    }

    /// Goes over to the steps, which begin with what it did so far, or back to its actions.
    pub fn set_advanced(&mut self, on: bool) {
        if on && self.adv.steps.is_empty() {
            self.adv.steps = Advanced::from_basic(self);
        }
        self.adv.on = on;
    }

    /// Everything it can do, the steps' and the part that isn't in use included.
    pub fn every_action(&self) -> impl Iterator<Item = &Action> {
        let steps = self.adv.steps.iter().flat_map(|s| if let Step::Do { actions } = s { actions.as_slice() } else { &[] });
        self.actions.iter().chain(&self.hold_actions).chain(&self.double_actions).chain(steps)
    }

    pub fn every_action_mut(&mut self) -> impl Iterator<Item = &mut Action> {
        let steps = self.adv.steps.iter_mut().flat_map(|s| if let Step::Do { actions } = s { actions.as_mut_slice() } else { &mut [] });
        self.actions.iter_mut().chain(&mut self.hold_actions).chain(&mut self.double_actions).chain(steps)
    }

    /// Takes out what `gone` says, and the steps it leaves with nothing to do.
    pub fn drop_actions(&mut self, gone: impl Fn(&Action) -> bool) {
        for list in [&mut self.actions, &mut self.hold_actions, &mut self.double_actions] {
            list.retain(|a| !gone(a));
        }
        self.adv.steps.retain_mut(|s| match s {
            Step::Do { actions } if actions.iter().any(&gone) => {
                actions.retain(|a| !gone(a));
                !actions.is_empty()
            }
            _ => true,
        });
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum StickMode {
    Off,
    Keys,
    Mouse,
    Scroll,
    Spring,
    /// Flick stick: pointing the stick turns the view to face that way, and turning the stick
    /// round its edge turns the view with it.
    Flick,
    /// A wheel of up to eight actions: point at one and let go.
    Radial,
}

/// When motion aiming moves the mouse.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum GyroWhen {
    Always,
    /// Only while the button is held (aim down sights, say).
    WhileHeld,
    /// Always, except while the button is held (to re-centre your hands).
    UnlessHeld,
}

/// The button that switches motion aiming on or off while held.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum GyroKey {
    LeftTrigger,
    RightTrigger,
    Button(Btn),
}

impl GyroKey {
    pub fn all() -> Vec<GyroKey> {
        [GyroKey::LeftTrigger, GyroKey::RightTrigger].into_iter().chain(Btn::ALL.into_iter().map(GyroKey::Button)).collect()
    }
    pub fn label(self, kind: ControllerKind) -> String {
        match self {
            GyroKey::LeftTrigger => Element::Trigger(Side::Left).label(kind).to_string(),
            GyroKey::RightTrigger => Element::Trigger(Side::Right).label(kind).to_string(),
            GyroKey::Button(b) => kind.label(b).to_string(),
        }
    }
}

/// Which way you turn the controller to look left and right.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum GyroTurn {
    /// Turning it like a steering wheel lying flat: the natural one when held level.
    Yaw,
    /// Tilting it like a steering wheel held upright.
    Roll,
    Both,
}

/// Motion aiming: the controller's own turning moves the mouse. PlayStation controllers only.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct GyroCfg {
    pub enabled: bool,
    /// Mouse counts for each degree the controller turns.
    pub sensitivity: f32,
    /// Up and down, as a share of side to side.
    pub vertical: f32,
    pub when: GyroWhen,
    pub key: GyroKey,
    pub turn: GyroTurn,
    pub invert_x: bool,
    pub invert_y: bool,
    /// Turning slower than this many degrees a second is taken for shaky hands and damped.
    pub steady: f32,
}

impl Default for GyroCfg {
    fn default() -> Self {
        Self { enabled: false, sensitivity: 30.0, vertical: 0.7, when: GyroWhen::WhileHeld, key: GyroKey::LeftTrigger, turn: GyroTurn::Yaw, invert_x: false, invert_y: false, steady: 1.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Curve {
    Linear,
    Quadratic,
    Cubic,
    EaseInOut,
    Precision,
}

impl Curve {
    pub const ALL: [Curve; 5] = [Curve::Linear, Curve::Quadratic, Curve::Cubic, Curve::EaseInOut, Curve::Precision];
    pub fn label(self) -> &'static str {
        match self {
            Curve::Linear => "Linear",
            Curve::Quadratic => "Quadratic",
            Curve::Cubic => "Cubic",
            Curve::EaseInOut => "Ease in-out",
            Curve::Precision => "Precision",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct StickCfg {
    pub mode: StickMode,
    pub deadzone: f32,
    pub outer: f32,
    pub eight_way: bool,
    /// Width in degrees of the zone around each diagonal where two directions are held.
    pub diagonal: f32,
    pub up: Binding,
    pub down: Binding,
    pub left: Binding,
    pub right: Binding,
    /// Cursor speed in pixels per second at full deflection.
    pub sensitivity: f32,
    pub curve: Curve,
    /// Extra speed multiplier reached after holding full deflection for one second.
    pub accel: f32,
    pub invert_y: bool,
    /// Wheel notches per second at full deflection.
    pub scroll_speed: f32,
    pub spring_radius: f32,
    /// Flick stick: the mouse counts that turn your view once right round in the game.
    pub flick_turn: f32,
    /// Radial: what each of the eight directions does, clockwise from up, and what each is called.
    pub radial: [Binding; 8],
    pub radial_names: [String; 8],
    /// Advanced stick processing. Kept when switched off, so turning it back on restores it.
    pub adv: AdvStick,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeadzoneShape {
    Circle,
    Square,
    Cross,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ResponseCurve {
    Linear,
    Aggressive,
    Relaxed,
    Wide,
    ExtraWide,
    Custom,
}

impl ResponseCurve {
    pub const ALL: [ResponseCurve; 6] = [Self::Linear, Self::Aggressive, Self::Relaxed, Self::Wide, Self::ExtraWide, Self::Custom];
    pub fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear (default)",
            Self::Aggressive => "Aggressive",
            Self::Relaxed => "Relaxed",
            Self::Wide => "Wide",
            Self::ExtraWide => "Extra wide",
            Self::Custom => "Custom curve",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum AxisStyle {
    Circular,
    PerAxis,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum OutputAxis {
    Both,
    Horizontal,
    Vertical,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Haptics {
    Off,
    Low,
    Medium,
    High,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct AdvStick {
    pub enabled: bool,
    // Sensitivity
    pub h_scale: f32,
    pub v_scale: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    pub curve: ResponseCurve,
    /// Custom curve exponent x100 (100 = linear).
    pub custom_curve: u32,
    pub axis_style: AxisStyle,
    // Output
    pub output_axis: OutputAxis,
    // Deadzones
    pub shape: DeadzoneShape,
    pub inner: f32,
    pub outer: f32,
    pub anti_deadzone: f32,
    pub anti_deadzone_buffer: f32,
    // Outer ring
    pub ring: Binding,
    pub ring_radius: f32,
    pub ring_invert: bool,
    // Haptics
    pub haptics: Haptics,
}

impl Default for AdvStick {
    fn default() -> Self {
        Self {
            enabled: false,
            h_scale: 1.0,
            v_scale: 1.0,
            invert_x: false,
            invert_y: false,
            curve: ResponseCurve::Linear,
            custom_curve: 100,
            axis_style: AxisStyle::Circular,
            output_axis: OutputAxis::Both,
            shape: DeadzoneShape::Circle,
            inner: 0.1,
            outer: 0.95,
            anti_deadzone: 0.0,
            anti_deadzone_buffer: 0.0,
            ring: Binding::default(),
            ring_radius: 0.9,
            ring_invert: false,
            haptics: Haptics::Off,
        }
    }
}

impl Default for StickCfg {
    fn default() -> Self {
        Self {
            mode: StickMode::Off,
            deadzone: 0.15,
            outer: 0.95,
            eight_way: true,
            diagonal: 45.0,
            up: Binding::default(),
            down: Binding::default(),
            left: Binding::default(),
            right: Binding::default(),
            sensitivity: 1400.0,
            curve: Curve::Quadratic,
            accel: 0.0,
            invert_y: false,
            scroll_speed: 18.0,
            spring_radius: 300.0,
            flick_turn: 8000.0,
            radial: Default::default(),
            radial_names: Default::default(),
            adv: AdvStick::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct TriggerCfg {
    pub threshold: f32,
    pub binding: Binding,
    /// Second stage, engaged in addition to the first when pulled past `full_threshold`.
    pub full_threshold: f32,
    pub full_binding: Binding,
}

impl Default for TriggerCfg {
    fn default() -> Self {
        Self { threshold: 0.35, binding: Binding::default(), full_threshold: 0.95, full_binding: Binding::default() }
    }
}

/// What a light bar does with its colour.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LightMode {
    #[default]
    Solid,
    Breathing,
    Heartbeat,
    Strobe,
    Rainbow,
    Shift,
    Swap,
    Disco,
    Candle,
    Fire,
    Police,
    Sparkle,
    Storm,
    Aurora,
    Ocean,
    Sunset,
    Reactive,
    Triggers,
    Stick,
    Music,
    Screen,
    Battery,
}

impl LightMode {
    pub const ALL: [LightMode; 22] = [
        LightMode::Solid,
        LightMode::Breathing,
        LightMode::Heartbeat,
        LightMode::Strobe,
        LightMode::Rainbow,
        LightMode::Shift,
        LightMode::Swap,
        LightMode::Disco,
        LightMode::Candle,
        LightMode::Fire,
        LightMode::Police,
        LightMode::Sparkle,
        LightMode::Storm,
        LightMode::Aurora,
        LightMode::Ocean,
        LightMode::Sunset,
        LightMode::Reactive,
        LightMode::Triggers,
        LightMode::Stick,
        LightMode::Music,
        LightMode::Screen,
        LightMode::Battery,
    ];

    pub fn name(self) -> &'static str {
        match self {
            LightMode::Solid => "Solid",
            LightMode::Breathing => "Breathing",
            LightMode::Heartbeat => "Heartbeat",
            LightMode::Strobe => "Strobe",
            LightMode::Rainbow => "Rainbow",
            LightMode::Shift => "Colour shift",
            LightMode::Swap => "Swap",
            LightMode::Disco => "Disco",
            LightMode::Candle => "Candle",
            LightMode::Fire => "Fire",
            LightMode::Police => "Police",
            LightMode::Sparkle => "Sparkle",
            LightMode::Storm => "Storm",
            LightMode::Aurora => "Aurora",
            LightMode::Ocean => "Ocean",
            LightMode::Sunset => "Sunset",
            LightMode::Reactive => "Reactive",
            LightMode::Triggers => "Triggers",
            LightMode::Stick => "Stick",
            LightMode::Music => "Music",
            LightMode::Screen => "Screen",
            LightMode::Battery => "Battery level",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            LightMode::Solid => "One colour that stays put",
            LightMode::Breathing => "Fades the colour in and out",
            LightMode::Heartbeat => "Two quick beats, then a rest",
            LightMode::Strobe => "Flashes the colour on and off, never more than three times a second",
            LightMode::Rainbow => "Runs through every colour",
            LightMode::Shift => "Drifts between the two colours",
            LightMode::Swap => "Jumps between the two colours",
            LightMode::Disco => "Jumps to a new colour on every beat",
            LightMode::Candle => "Flickers like a flame in the colour you picked",
            LightMode::Fire => "Reds, oranges and yellows that flicker",
            LightMode::Police => "Red and blue flashes",
            LightMode::Sparkle => "The colour, dimmed, with sparks of the second colour",
            LightMode::Storm => "The colour, dimmed, with lightning now and then",
            LightMode::Aurora => "Slow greens, blues and violets",
            LightMode::Ocean => "Deep blue to aqua, like waves",
            LightMode::Sunset => "Orange through pink to purple",
            LightMode::Reactive => "Flashes the second colour whenever you press a button, then fades back",
            LightMode::Triggers => "Moves towards the second colour the further you pull a trigger",
            LightMode::Stick => "Point the left stick and the light takes the colour of that direction",
            LightMode::Music => "Gets brighter with the sound your PC is playing",
            LightMode::Screen => "Follows the colour of what is on your screen. Some games in exclusive fullscreen show as black",
            LightMode::Battery => "Green when the controller is full, through yellow, to red when it is nearly empty",
        }
    }

    /// Whether this one uses the second colour.
    pub fn two_colours(self) -> bool {
        matches!(self, LightMode::Shift | LightMode::Swap | LightMode::Sparkle | LightMode::Reactive | LightMode::Triggers)
    }

    /// Whether this one ignores the colour picked and brings its own.
    pub fn own_colours(self) -> bool {
        matches!(self, LightMode::Rainbow | LightMode::Disco | LightMode::Fire | LightMode::Police | LightMode::Aurora | LightMode::Ocean | LightMode::Sunset | LightMode::Screen | LightMode::Battery)
    }

    /// Whether speed means anything to it.
    pub fn has_speed(self) -> bool {
        !matches!(self, LightMode::Solid | LightMode::Triggers | LightMode::Stick | LightMode::Music | LightMode::Screen | LightMode::Battery)
    }
}

/// A light bar effect: what it does, its second colour, how fast and how bright.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct LightFx {
    pub mode: LightMode,
    pub second: [u8; 3],
    /// 1 (slowest) to 10.
    pub speed: u8,
    /// Per cent, 10 to 100.
    pub brightness: u8,
    /// The DualSense's five player lights fill up and empty with the effect.
    pub player_lights: bool,
}

impl Default for LightFx {
    fn default() -> Self {
        Self { mode: LightMode::Solid, second: [0xFF, 0x4D, 0xC4], speed: 5, brightness: 100, player_lights: false }
    }
}

impl LightFx {
    /// How many times faster than usual it runs: a quarter at speed 1, nearly six times at 10.
    pub fn rate(&self) -> f32 {
        2f32.powf((self.speed.clamp(1, 10) as f32 - 5.0) / 2.0)
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Set {
    /// The name given to this set on the controller's row; empty shows "Configuration 1" and so on.
    pub name: String,
    /// The same on the keyboard and mouse's row, which is named apart.
    pub kbm_name: String,
    pub buttons: BTreeMap<Btn, Binding>,
    pub triggers: [TriggerCfg; 2],
    pub sticks: [StickCfg; 2],
    /// Keyboard keys and mouse buttons (by virtual-key code) rebound in this set.
    pub keys: BTreeMap<u16, Binding>,
    /// Keys and mouse buttons that press a controller input: the key then does whatever that
    /// input is bound to in this set, or presses it on the virtual controller if nothing is.
    pub key_pad: BTreeMap<u16, PadTarget>,
    /// Motion aiming in this set.
    pub gyro: GyroCfg,
    /// The light bar's colour while this set is in use (PlayStation controllers). None leaves it alone.
    pub light: Option<[u8; 3]>,
    /// What the light bar does with that colour.
    pub light_fx: LightFx,
    /// DualSense trigger effects for this set, [L2, R2], in place of the ones on the Options tab.
    pub trigger_fx: Option<[TriggerFx; 2]>,
    /// Chords: two buttons pressed together do something of their own.
    pub chords: Vec<Chord>,
}

/// Two buttons that, pressed together, fire `binding` in place of what each does alone.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Chord {
    pub a: Btn,
    pub b: Btn,
    pub binding: Binding,
}

impl Default for Chord {
    fn default() -> Self {
        Self { a: Btn::LB, b: Btn::A, binding: Binding::default() }
    }
}

/// Most chords a set can have.
pub const MAX_CHORDS: usize = 12;

/// A controller input a key can stand in for.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum PadTarget {
    Button(Btn),
    LeftTrigger,
    RightTrigger,
}

impl PadTarget {
    pub fn all() -> Vec<PadTarget> {
        let mut v: Vec<PadTarget> = Btn::ALL.iter().filter(|b| **b != Btn::Misc1).map(|b| PadTarget::Button(*b)).collect();
        v.insert(6, PadTarget::LeftTrigger);
        v.insert(7, PadTarget::RightTrigger);
        v
    }

    /// The input's name as printed on this family of controller.
    pub fn label(self, kind: ControllerKind) -> String {
        match self {
            PadTarget::Button(b) => kind.label(b).to_string(),
            PadTarget::LeftTrigger => kind.trigger_label(Side::Left).to_string(),
            PadTarget::RightTrigger => kind.trigger_label(Side::Right).to_string(),
        }
    }
}

/// What a set is called until it is given a name: "Configuration 1", "Configuration 2"…
pub fn set_title(name: &str, index: usize) -> String {
    if name.trim().is_empty() { tf!("Configuration {}", index + 1) } else { name.trim().to_string() }
}

impl Default for Set {
    fn default() -> Self {
        Self {
            name: String::new(),
            kbm_name: String::new(),
            buttons: BTreeMap::new(),
            triggers: [TriggerCfg::default(), TriggerCfg::default()],
            sticks: [StickCfg::default(), StickCfg::default()],
            keys: BTreeMap::new(),
            key_pad: BTreeMap::new(),
            gyro: GyroCfg::default(),
            light: None,
            light_fx: LightFx::default(),
            chords: Vec::new(),
            trigger_fx: None,
        }
    }
}

impl Set {
    pub fn button(&self, b: Btn) -> Option<&Binding> {
        self.buttons.get(&b).filter(|x| !x.is_empty())
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub sets: Vec<Set>,
    /// How many sets the profile has: you start with one and add more with the plus button.
    /// A set with something in it always counts, so a profile saved before sets could be added
    /// (0 here) keeps every set it used.
    #[serde(default)]
    pub set_count: u8,
    /// The same for the keyboard and mouse, which have their own row of sets.
    #[serde(default)]
    pub kbm_set_count: u8,
    /// Wheel notches per second while a wheel action is held.
    pub wheel_rate: f32,
    /// One-handed play, and pressing once in place of holding.
    #[serde(default, skip_serializing_if = "Easy::is_off")]
    pub easy: Easy,
}

/// Changes to what the controller's inputs stand for, in one profile, that make it easier to
/// play: everything within reach of one hand, and buttons that stay down by themselves.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Easy {
    /// The hand that plays, if only one does. Clicking its stick swaps its inputs for the other
    /// side's, and clicking it again swaps them back.
    pub hand: Option<Side>,
    /// That hand's stick walks and turns at once: forward and back moves, to the sides turns.
    pub steer: bool,
    /// Inputs that are pressed once to go down and once more to come up.
    pub latch: Vec<PadTarget>,
    /// Those also come up by themselves after the next button.
    pub sticky: bool,
}

impl Easy {
    pub fn is_off(&self) -> bool {
        self.hand.is_none() && self.latch.is_empty()
    }
}

impl Default for Profile {
    fn default() -> Self {
        Self { name: "Default".into(), sets: (0..SET_COUNT).map(|_| Set::default()).collect(), set_count: 1, kbm_set_count: 1, wheel_rate: 12.0, easy: Easy::default() }
    }
}

impl Set {
    /// Whether the controller's side of this set has anything in it.
    pub fn pad_used(&self) -> bool {
        let d = Set::default();
        !self.name.is_empty() || !self.buttons.is_empty() || self.triggers != d.triggers || self.sticks != d.sticks || self.gyro != d.gyro || self.light.is_some() || self.trigger_fx.is_some() || !self.chords.is_empty()
    }

    /// Whether the keyboard and mouse's side has.
    pub fn kbm_used(&self) -> bool {
        !self.keys.is_empty() || !self.key_pad.is_empty()
    }
}

impl Profile {
    /// How many sets to show and cycle through, from 1 to SET_COUNT.
    pub fn shown_sets(&self) -> usize {
        let used = self.sets.iter().rposition(Set::pad_used).map_or(0, |i| i + 1);
        used.max(self.set_count as usize).clamp(1, SET_COUNT)
    }

    /// How many sets the keyboard and mouse have. Their row is its own: adding or removing a
    /// controller set leaves it alone, and the other way round.
    pub fn shown_kbm_sets(&self) -> usize {
        let used = self.sets.iter().rposition(Set::kbm_used).map_or(0, |i| i + 1);
        used.max(self.kbm_set_count as usize).clamp(1, SET_COUNT)
    }

    pub fn add_kbm_set(&mut self) -> Option<usize> {
        let n = self.shown_kbm_sets();
        (n < SET_COUNT).then(|| {
            self.kbm_set_count = n as u8 + 1;
            n
        })
    }

    /// Takes the keyboard and mouse's last set away, emptying its keys. The first always stays.
    pub fn remove_last_kbm_set(&mut self) {
        let n = self.shown_kbm_sets();
        if n > 1 {
            if let Some(s) = self.sets.get_mut(n - 1) {
                s.keys.clear();
                s.key_pad.clear();
                s.kbm_name.clear();
            }
            self.kbm_set_count = n as u8 - 1;
        }
    }

    /// Adds a set at the end and says which one it is, or None when all of them are in use.
    pub fn add_set(&mut self) -> Option<usize> {
        let n = self.shown_sets();
        (n < SET_COUNT).then(|| {
            self.set_count = n as u8 + 1;
            n
        })
    }

    /// Takes the last set away, emptying it. The first set always stays.
    pub fn remove_last_set(&mut self) {
        let n = self.shown_sets();
        if n > 1 {
            if let Some(s) = self.sets.get_mut(n - 1) {
                // Only the controller's side: keys bound in the keyboard's set of this number stay.
                *s = Set { keys: std::mem::take(&mut s.keys), key_pad: std::mem::take(&mut s.key_pad), ..Set::default() };
            }
            self.set_count = n as u8 - 1;
        }
    }

    /// The set after `current`, going back to the first after the last.
    pub fn next_set(&self, current: usize) -> u8 {
        ((current + 1) % self.shown_sets()) as u8
    }

    pub fn normalize(&mut self) {
        self.sets.resize_with(SET_COUNT, Set::default);
        self.sets.truncate(SET_COUNT);
        self.set_count = self.shown_sets() as u8;
        self.kbm_set_count = self.shown_kbm_sets() as u8;
        self.wheel_rate = self.wheel_rate.clamp(1.0, 60.0);
        for set in &mut self.sets {
            for s in &mut set.sticks {
                s.deadzone = s.deadzone.clamp(0.0, 0.9);
                s.outer = s.outer.clamp(s.deadzone + 0.05, 1.0);
                s.diagonal = s.diagonal.clamp(0.0, 90.0);
            }
            for t in &mut set.triggers {
                t.threshold = t.threshold.clamp(0.02, 0.98);
                t.full_threshold = t.full_threshold.clamp(t.threshold, 1.0);
            }
        }
    }

    /// A ready-to-use desktop layout so a fresh install does something useful.
    pub fn desktop_preset() -> Self {
        let mut p = Profile { name: "Desktop".into(), ..Default::default() };
        let set = &mut p.sets[0];
        let key = |vk: u16| Binding { actions: vec![Action::Key { vk }], ..Default::default() };
        set.buttons.insert(Btn::A, key(0x01));
        set.buttons.insert(Btn::B, key(0x02));
        set.buttons.insert(Btn::X, key(0x04));
        set.buttons.insert(Btn::Y, key(0x0D));
        set.buttons.insert(Btn::LB, key(0xA6));
        set.buttons.insert(Btn::RB, key(0xA7));
        set.buttons.insert(Btn::Back, key(0x1B));
        set.buttons.insert(Btn::Start, key(0x5B));
        set.buttons.insert(Btn::LStick, Binding { actions: vec![Action::Keyboard], ..Default::default() });
        set.buttons.insert(Btn::DUp, key(0x26));
        set.buttons.insert(Btn::DDown, key(0x28));
        set.buttons.insert(Btn::DLeft, key(0x25));
        set.buttons.insert(Btn::DRight, key(0x27));
        set.sticks[0].mode = StickMode::Mouse;
        set.sticks[1].mode = StickMode::Scroll;
        set.triggers[0].binding = key(0x10);
        set.triggers[1].binding = key(0x11);
        p
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct AutoRule {
    /// Executable file name, matched case-insensitively (e.g. "game.exe").
    pub exe: String,
    pub profile: String,
}

/// A game that has its own set: the set comes on while the game is in front.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct GameSet {
    /// The game's program, as in "game.exe".
    pub exe: String,
    pub set: u8,
}

/// Options for one row of sets (the controller's, or the keyboard and mouse's).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct RowCfg {
    /// Moves on to the next set, back to the first after the last.
    pub cycle: Option<crate::scripts::Hotkey>,
    /// Pauses this row's rebinds, letting go of everything; pressed again, they come back.
    pub pause: Option<crate::scripts::Hotkey>,
    /// Lets go of held keys, toggles and turbo whenever a different app comes to the front.
    pub release_on_tab_out: bool,
    /// Goes back to the first set whenever a different app comes to the front.
    pub first_on_tab_out: bool,
    pub games: Vec<GameSet>,
}

impl RowCfg {
    /// The set to switch to now that `front` is the app in front, if any. `memory` is the game
    /// whose set is on and the set to go back to; the caller keeps it between calls.
    pub fn game_switch(&self, front: Option<&str>, current: usize, memory: &mut Option<(String, u8)>) -> Option<u8> {
        // Nothing known, or Padloom itself (you came to look at the settings): leave things be.
        let front = front.filter(|f| !f.eq_ignore_ascii_case("padloom.exe"))?;
        match self.games.iter().find(|g| g.exe.trim().eq_ignore_ascii_case(front)) {
            // Still in the same game: it stays on whatever set you have moved to since.
            Some(g) if memory.as_ref().is_some_and(|m| m.0.eq_ignore_ascii_case(&g.exe)) => None,
            Some(g) => {
                // Straight from one game to another, the set to go back to is still the first one's.
                let back = memory.take().map_or(current as u8, |m| m.1);
                *memory = Some((g.exe.clone(), back));
                Some(g.set)
            }
            None => memory.take().map(|m| m.1),
        }
    }
}

impl Config {
    /// Remembers games seen in front (newest first), so they can be picked later without being
    /// open. Says whether anything changed.
    pub fn learn_games(&mut self, seen: &[(String, String)]) -> bool {
        let before = self.known_games.clone();
        for g in seen.iter().rev() {
            self.known_games.retain(|k| !k.0.eq_ignore_ascii_case(&g.0));
            self.known_games.insert(0, g.clone());
        }
        self.known_games.truncate(40);
        self.known_games != before
    }

    /// Brings settings saved by an older version up to date.
    pub fn migrate(&mut self) {
        // 1.28.0 had one next-set key that moved both rows on.
        if let Some(hk) = self.set_cycle.take() {
            self.pad_row.cycle.get_or_insert(hk.clone());
            self.kbm_row.cycle.get_or_insert(hk);
        }
        // The Christmas theme comes on once, with this update. After that the theme picked in
        // Settings stays, Christmas or not.
        if !self.christmas_given {
            self.christmas_given = true;
            self.theme = ThemeMode::Christmas;
        }
        self.discord.score_areas.iter_mut().for_each(ScoreAreas::mend);
        self.siege.bring_over(self.match_card.damage.take());
    }
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub active_profile: String,
    /// The guided start has been seen or skipped. A settings file from before there was one
    /// counts as seen: only a fresh install is walked through.
    #[serde(default = "yes")]
    pub welcomed: bool,
    /// Options for the controller's row of sets, and for the keyboard and mouse's.
    pub pad_row: RowCfg,
    pub kbm_row: RowCfg,
    /// How 1.28.0 saved its one next-set key. Read, moved into the rows, never written.
    #[serde(skip_serializing)]
    pub(crate) set_cycle: Option<crate::scripts::Hotkey>,
    pub enabled: bool,
    pub auto_switch: bool,
    pub rules: Vec<AutoRule>,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub minimize_to_tray: bool,
    pub launch_at_startup: bool,
    pub poll_hz: u32,
    /// Last controller family seen, so the diagram matches it when no controller is connected.
    pub last_kind: ControllerKind,
    /// Last controller was a DualSense Edge.
    pub last_edge: bool,
    /// The name of the controller last connected, when it is one with a picture of its own.
    #[serde(default)]
    pub last_pad_name: String,
    /// Most passes a repeated macro section makes; 0 = no limit.
    pub macro_max_passes: u32,
    /// Longest a macro run lasts, in seconds; 0 = no limit.
    pub macro_max_secs: u32,
    /// Raw button codes learned for buttons the controller library can't name (Touchpad, Misc1).
    pub extra_codes: BTreeMap<String, u32>,
    pub check_updates: bool,
    pub overlay: OverlayCfg,
    /// How much keyboard the Keyboard & mouse page shows.
    pub kbm_view: KbmSize,
    /// How the connected keyboard is shown on the Keyboard & mouse page; the overlay copies its keycaps.
    pub keyboard_look: crate::keyboards::KeyboardLook,
    /// The keyboard picture picked by hand (its slug); empty shows the connected keyboard's.
    pub keyboard_pic: String,
    pub battery: BatteryCfg,
    /// The sections of the side bar that are shut, by name.
    pub nav_shut: Vec<String>,
    /// Notes on screen while you play: a clip saved, a configuration switched to.
    pub notes: bool,
    pub clips: ClipsCfg,
    pub discord: DiscordCfg,
    pub tracker: TrackerCfg,
    pub match_card: MatchCardCfg,
    /// Everything about what Padloom shows over Rainbow Six Siege.
    #[serde(deserialize_with = "crate::siege::cfg::lenient")]
    pub siege: crate::siege::cfg::Cfg,
    /// The language the app is shown in.
    pub language: crate::lang::Lang,
    /// App look: the original dark blue, neutral dark, or light.
    pub theme: ThemeMode,
    /// The Christmas theme has been put on once already, so the theme is the user's choice again.
    pub christmas_given: bool,
    /// Games Padloom has seen you play, newest first, for picking from: program and name.
    pub known_games: Vec<(String, String)>,
    /// The controller design from the Designer tab, and whether it is shown.
    pub design_on: bool,
    pub design: crate::design::PadDesign,
    pub saved_designs: Vec<crate::design::PadDesign>,
    /// Colour that replaces the purple across the app.
    pub accent: AccentColour,
    /// Colour pressed inputs light up in on the Controller tab.
    pub input_glow: InputGlow,
    /// What opens the on-screen keyboard, in any profile.
    pub keyboard_key: Option<crate::scripts::Hotkey>,
    /// Skip Padloom's own stick dead zones (and the controller library's filter): sticks are read raw.
    pub raw_sticks: bool,
    /// Rebinds, macros hotkeys and scripts only work while a game is the window in front.
    pub only_in_game: bool,
    /// Send a virtual Xbox controller (needs the ViGEmBus driver) so turbo works on unbound buttons.
    pub virtual_pad: bool,
    /// PlayStation controllers show up as a virtual PS4 controller instead of an Xbox one.
    pub virtual_ps4: bool,
    /// Vibration and trigger effects on PlayStation controllers.
    pub haptics: PadHaptics,
    /// The version whose "what's new" has been shown. Empty before any has.
    pub seen_version: String,
    /// A folder profiles are also kept in, so a synced folder carries them to another PC. Empty for none.
    pub sync_folder: String,
    /// Count presses and time played, on this PC only.
    pub usage_stats: bool,
    /// The controller overlay served to streaming software as a web page.
    pub stream: StreamCfg,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct StreamCfg {
    pub on: bool,
    /// The port on this PC the page is served from.
    pub port: u16,
    /// Show what games receive after rebinds, not what the controller itself sends.
    pub sent: bool,
}

impl Default for StreamCfg {
    fn default() -> Self {
        Self { on: false, port: 47821, sent: false }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct PadHaptics {
    /// How strongly a game's vibration is passed on from the virtual controller.
    pub vibration: Level,
    /// DualSense trigger effects: [L2, R2].
    pub triggers: [TriggerFx; 2],
    pub trigger_level: Level,
    /// Pulse the light bar red while the controller's battery is low.
    pub low_pulse: bool,
}

impl Default for PadHaptics {
    fn default() -> Self {
        Self { vibration: Level::Strong, triggers: [TriggerFx::Off; 2], trigger_level: Level::Medium, low_pulse: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Off,
    Weak,
    Medium,
    Strong,
}

impl Level {
    pub fn scale(self) -> f32 {
        match self {
            Level::Off => 0.0,
            Level::Weak => 0.4,
            Level::Medium => 0.7,
            Level::Strong => 1.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TriggerFx {
    #[default]
    Off,
    /// Steady push back.
    Resistance,
    /// Firm, then gives way, like a gun trigger.
    Click,
    /// Shakes while pulled.
    Buzz,
    /// Shakes along with the game's vibration.
    Game,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ThemeMode {
    /// The original look.
    #[default]
    Default,
    Dark,
    Light,
    /// Pine green, red and gold, with a string of lights.
    Christmas,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 4] = [ThemeMode::Christmas, ThemeMode::Default, ThemeMode::Dark, ThemeMode::Light];
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Default => "Graphite",
            ThemeMode::Dark => "Black",
            ThemeMode::Light => "Light",
            ThemeMode::Christmas => "Christmas",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AccentColour {
    #[default]
    Violet,
    Blue,
    Cyan,
    Green,
    Amber,
    Orange,
    Red,
    Pink,
}

impl AccentColour {
    pub const ALL: [AccentColour; 8] = [
        AccentColour::Violet,
        AccentColour::Blue,
        AccentColour::Cyan,
        AccentColour::Green,
        AccentColour::Amber,
        AccentColour::Orange,
        AccentColour::Red,
        AccentColour::Pink,
    ];
    pub fn label(self) -> &'static str {
        match self {
            AccentColour::Violet => "Violet",
            AccentColour::Blue => "Blue",
            AccentColour::Cyan => "Cyan",
            AccentColour::Green => "Green",
            AccentColour::Amber => "Amber",
            AccentColour::Orange => "Orange",
            AccentColour::Red => "Red",
            AccentColour::Pink => "Pink",
        }
    }
    /// Colour on dark backgrounds, or a deeper shade that reads on light ones.
    pub fn rgb(self, light: bool) -> [u8; 3] {
        match (self, light) {
            (AccentColour::Violet, false) => [0x7C, 0x6C, 0xFF],
            (AccentColour::Violet, true) => [0x6A, 0x58, 0xF0],
            (AccentColour::Blue, false) => [0x4C, 0x8D, 0xFF],
            (AccentColour::Blue, true) => [0x2F, 0x6F, 0xE0],
            (AccentColour::Cyan, false) => [0x22, 0xC7, 0xE8],
            (AccentColour::Cyan, true) => [0x0A, 0x8F, 0xAE],
            (AccentColour::Green, false) => [0x3D, 0xD6, 0x8C],
            (AccentColour::Green, true) => [0x1E, 0x9E, 0x5E],
            (AccentColour::Amber, false) => [0xFF, 0xB0, 0x20],
            (AccentColour::Amber, true) => [0xB8, 0x74, 0x00],
            (AccentColour::Orange, false) => [0xFF, 0x7A, 0x3D],
            (AccentColour::Orange, true) => [0xD9, 0x58, 0x1C],
            (AccentColour::Red, false) => [0xFF, 0x4D, 0x6A],
            (AccentColour::Red, true) => [0xD6, 0x30, 0x50],
            (AccentColour::Pink, false) => [0xF0, 0x62, 0xC0],
            (AccentColour::Pink, true) => [0xC9, 0x3C, 0x98],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum InputGlow {
    /// Same colour as the app accent.
    #[default]
    MatchAccent,
    Colour(AccentColour),
    White,
}

impl InputGlow {
    pub fn label(self) -> &'static str {
        match self {
            InputGlow::MatchAccent => "Match accent",
            InputGlow::Colour(c) => c.label(),
            InputGlow::White => "White",
        }
    }
    pub fn all() -> Vec<InputGlow> {
        let mut v = vec![InputGlow::MatchAccent];
        v.extend(AccentColour::ALL.iter().map(|c| InputGlow::Colour(*c)));
        v.push(InputGlow::White);
        v
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum OverlayModel {
    /// Follow the connected controller.
    Auto,
    DualSense,
    DualSenseEdge,
    DualShock4,
    Xbox,
    SwitchPro,
}

impl OverlayModel {
    pub const ALL: [OverlayModel; 6] = [OverlayModel::Auto, OverlayModel::DualSense, OverlayModel::DualSenseEdge, OverlayModel::DualShock4, OverlayModel::Xbox, OverlayModel::SwitchPro];
    pub fn label(self) -> &'static str {
        match self {
            OverlayModel::Auto => "Auto (connected controller)",
            OverlayModel::DualSense => "DualSense (PS5)",
            OverlayModel::DualSenseEdge => "DualSense Edge",
            OverlayModel::DualShock4 => "DualShock 4 (PS4)",
            OverlayModel::Xbox => "Xbox",
            OverlayModel::SwitchPro => "Switch Pro",
        }
    }
    /// Whether this choice shows the Edge (Auto follows the connected controller).
    pub fn edge(self, detected_edge: bool) -> bool {
        match self {
            OverlayModel::Auto => detected_edge,
            OverlayModel::DualSenseEdge => true,
            _ => false,
        }
    }

    pub fn kind(self, detected: ControllerKind) -> ControllerKind {
        match self {
            OverlayModel::Auto => detected,
            OverlayModel::DualSense | OverlayModel::DualSenseEdge => ControllerKind::PlayStation,
            OverlayModel::DualShock4 => ControllerKind::PlayStation4,
            OverlayModel::Xbox => ControllerKind::Xbox,
            OverlayModel::SwitchPro => ControllerKind::Nintendo,
        }
    }
}

/// Battery levels of wireless devices, and the dock that shows them at the screen edge.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct BatteryCfg {
    pub enabled: bool,
    /// Never ask a device anything: only show what devices and Windows report by themselves.
    pub listen_only: bool,
    /// Brands (USB vendor IDs) that may be asked for their battery level.
    pub allowed: Vec<u16>,
    /// The small dock at the side of the screen.
    pub dock: bool,
    /// The dock tucks away to a thin bar at the screen's edge until pointed at.
    pub dock_autohide: bool,
    /// At or under this percentage a battery counts as low.
    pub low_at: u8,
    pub low_alert: bool,
}

/// A team's colour in a game that has them.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TeamColour {
    #[default]
    None,
    Blue,
    Red,
    Orange,
    Green,
    Yellow,
    Purple,
}

impl TeamColour {
    pub const ALL: [(TeamColour, &'static str); 7] =
        [(TeamColour::None, "None"), (TeamColour::Blue, "Blue"), (TeamColour::Red, "Red"), (TeamColour::Orange, "Orange"), (TeamColour::Green, "Green"), (TeamColour::Yellow, "Yellow"), (TeamColour::Purple, "Purple")];

    /// The coloured square Discord draws for it.
    pub fn square(self) -> Option<&'static str> {
        Some(match self {
            TeamColour::None => return None,
            TeamColour::Blue => "\u{1F7E6}",
            TeamColour::Red => "\u{1F7E5}",
            TeamColour::Orange => "\u{1F7E7}",
            TeamColour::Green => "\u{1F7E9}",
            TeamColour::Yellow => "\u{1F7E8}",
            TeamColour::Purple => "\u{1F7EA}",
        })
    }
}

/// What a Discord status is about.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PresenceMode {
    /// The game being played, with its score.
    #[default]
    Game,
    /// A status made up by the user.
    Custom,
}

/// The word Discord puts before the title.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ActivityKind {
    #[default]
    Playing,
    Listening,
    Watching,
    Competing,
}

impl ActivityKind {
    /// Discord's number for it.
    pub fn code(self) -> u8 {
        match self {
            ActivityKind::Playing => 0,
            ActivityKind::Listening => 2,
            ActivityKind::Watching => 3,
            ActivityKind::Competing => 5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ActivityKind::Playing => "Playing",
            ActivityKind::Listening => "Listening to",
            ActivityKind::Watching => "Watching",
            ActivityKind::Competing => "Competing in",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct PresenceButton {
    pub label: String,
    pub url: String,
}

/// A Discord status of the user's own making.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct CustomPresence {
    pub kind: ActivityKind,
    pub details: String,
    pub state: String,
    /// A link to a picture, or the name of one uploaded to the Discord application.
    pub large_image: String,
    pub large_text: String,
    pub small_image: String,
    pub small_text: String,
    pub show_time: bool,
    pub buttons: [PresenceButton; 2],
}

impl Default for CustomPresence {
    fn default() -> Self {
        Self { kind: ActivityKind::Playing, details: String::new(), state: String::new(), large_image: String::new(), large_text: String::new(), small_image: String::new(), small_text: String::new(), show_time: true, buttons: Default::default() }
    }
}

/// How good a clip looks, against how big its file is.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ClipQuality {
    Low,
    #[default]
    Medium,
    High,
}

/// When the strip of figures shows during a match.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum During {
    Off,
    /// For a moment, after each goal or round.
    #[default]
    Moments,
    Always,
}

/// The card after a match, for every game but Siege, which has its own (see `matches`).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct MatchCardCfg {
    pub on: bool,
    pub during: During,
    /// Read a game's scoreboard off the screen when the game gives out no figures itself.
    pub boards: bool,
    /// What you are called in games, with commas between, to find your row of a scoreboard.
    pub names: String,
    /// Where 2.18 kept whether the damage report is on; it is one of `siege`'s settings now.
    #[serde(skip_serializing)]
    pub damage: Option<bool>,
}

impl Default for MatchCardCfg {
    fn default() -> Self {
        Self { on: true, during: During::default(), boards: true, names: String::new(), damage: None }
    }
}

/// One Siege player: enough to look them up again, and to show who they are before stats.cc answers.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Player {
    /// "pc", "playstation" or "xbox".
    pub platform: String,
    pub username: String,
    /// stats.cc's id for them, which stays when the name changes; empty until it is known.
    pub id: String,
    /// Their Ubisoft account, which their picture goes with.
    pub user_id: String,
    pub level: u32,
}

impl Player {
    /// Whether two are the same player, however each was found.
    pub fn is(&self, other: &Player) -> bool {
        if !self.id.is_empty() && !other.id.is_empty() {
            return self.id == other.id;
        }
        self.platform == other.platform && self.username.eq_ignore_ascii_case(&other.username)
    }
}

/// The Siege tracker: which player is you, and who was looked at lately.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct TrackerCfg {
    /// Your Ubisoft name; empty until you give it.
    pub username: String,
    /// "pc", "playstation" or "xbox".
    pub platform: String,
    /// The rest of what is known of you, as in [`Player`]; filled in once stats.cc has answered.
    pub id: String,
    pub user_id: String,
    pub level: u32,
    /// The players opened last, newest first.
    pub recent: Vec<Player>,
    /// A card on screen after each match, while Siege is running.
    pub card: bool,
}

impl TrackerCfg {
    /// How many looked-at players are remembered.
    const RECENT: usize = 8;

    /// The player claimed as you. There is one at most.
    pub fn me(&self) -> Option<Player> {
        (!self.username.is_empty()).then(|| Player { platform: self.platform.clone(), username: self.username.clone(), id: self.id.clone(), user_id: self.user_id.clone(), level: self.level })
    }

    /// Claims a player as you, when nobody is claimed yet or it is the same one, better known.
    /// Another has to be let go first.
    pub fn claim(&mut self, p: &Player) -> bool {
        if self.me().is_some_and(|me| !me.is(p)) || p.username.is_empty() {
            return false;
        }
        (self.platform, self.username, self.id, self.user_id, self.level) = (p.platform.clone(), p.username.clone(), p.id.clone(), p.user_id.clone(), p.level);
        self.recent.retain(|r| !r.is(p));
        true
    }

    /// What stats.cc says of the claimed player now, whose name may have changed since.
    pub fn know(&mut self, p: &Player) {
        if !self.username.is_empty() {
            (self.platform, self.username, self.id, self.user_id, self.level) = (p.platform.clone(), p.username.clone(), p.id.clone(), p.user_id.clone(), p.level);
        }
    }

    pub fn unclaim(&mut self) {
        (self.username, self.id, self.user_id, self.level) = (String::new(), String::new(), String::new(), 0);
    }

    /// Remembers a player who was opened, at the front of the list.
    pub fn looked_at(&mut self, p: &Player) {
        if p.username.is_empty() || self.me().is_some_and(|me| me.is(p)) || self.recent.first() == Some(p) {
            return;
        }
        self.recent.retain(|r| !r.is(p));
        self.recent.insert(0, p.clone());
        self.recent.truncate(Self::RECENT);
    }
}

impl Default for TrackerCfg {
    fn default() -> Self {
        TrackerCfg { username: String::new(), platform: String::new(), id: String::new(), user_id: String::new(), level: 0, recent: Vec::new(), card: true }
    }
}

/// Clips: the game recorded as it is played, with the last stretch saved at a key press.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct ClipsCfg {
    pub enabled: bool,
    /// How much of the game a clip holds, in seconds.
    pub seconds: u32,
    pub fps: u32,
    /// The tallest a clip is made, in dots; 0 keeps the screen's own size.
    pub max_height: u32,
    pub quality: ClipQuality,
    /// Record what the PC plays, with the picture.
    pub sound: bool,
    /// Play Windows' sound when a clip is saved.
    pub beep: bool,
    pub save_key: Option<crate::scripts::Hotkey>,
    /// Starts a recording of everything from then on, and ends it.
    pub record_key: Option<crate::scripts::Hotkey>,
    /// Save a clip by itself when your side of the score goes up.
    pub on_score: bool,
    /// Record your microphone too, as a sound track of its own.
    pub mic: bool,
    /// Keep what is held on the controller, or the keyboard and mouse, to show over the clip.
    pub overlay: bool,
    /// The keyboard layout whose keys are kept with a clip; no others are.
    pub overlay_keys: KbmSize,
    /// Where the overlay was put last: it starts there on the next clip.
    pub overlay_look: crate::clips::inputs::Overlay,
    /// Write what is said in the microphone over a clip opened in the editor.
    pub captions: bool,
    pub caption_model: crate::clips::hear::Model,
    /// How the captions looked last.
    pub caption_look: crate::clips::captions::Style,
}

impl Default for ClipsCfg {
    fn default() -> Self {
        Self { enabled: false, seconds: 30, fps: 60, max_height: 1080, on_score: false, mic: false, quality: ClipQuality::Medium, sound: true, beep: true, save_key: None, record_key: None, overlay: true, overlay_keys: KbmSize::Gaming, overlay_look: Default::default(), captions: true, caption_model: Default::default(), caption_look: Default::default() }
    }
}

/// A part of the screen, as shares of its width and height, so it holds at any size of screen.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    /// A box counts once it has some size: a slip of the mouse draws a speck, not a box.
    pub fn is_set(&self) -> bool {
        self.w > 0.004 && self.h > 0.004
    }
}

/// One place on screen where a game shows the two scores, its clock, or both.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(default)]
pub struct ScorePlace {
    pub mine: Area,
    pub theirs: Area,
    pub clock: Area,
}

impl ScorePlace {
    /// Both teams' boxes are drawn: one number alone is no score.
    pub fn has_score(&self) -> bool {
        self.mine.is_set() && self.theirs.is_set()
    }

    /// The boxes in the order the page shows them: your score, theirs, the clock.
    pub fn boxes(&self) -> [Area; 3] {
        [self.mine, self.theirs, self.clock]
    }

    pub fn box_mut(&mut self, which: usize) -> &mut Area {
        match which {
            0 => &mut self.mine,
            1 => &mut self.theirs,
            _ => &mut self.clock,
        }
    }
}

/// Where one game shows the two scores on screen: one place, or several looked at in turn.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct ScoreAreas {
    pub game: String,
    /// The first place, kept as it was before a game could have more than one.
    pub mine: Area,
    pub theirs: Area,
    /// Where the game's clock is, when it is to be read too.
    pub clock: Area,
    /// The places after the first, in the order they are looked at.
    pub more: Vec<ScorePlace>,
    /// How many seconds pass between looks at the screen for this game.
    pub every_secs: f32,
    /// Watched the whole time instead, so a change is seen as it happens.
    pub live: bool,
}

impl ScoreAreas {
    /// The quickest and slowest it may be set to look, in seconds.
    pub const EVERY: std::ops::RangeInclusive<f32> = 1.5..=600.0;
    /// How many places one game may have: each is one more thing to read at every look.
    pub const PLACES: usize = 6;

    /// Where a game Padloom already knows puts its score and clock, so nobody has to draw the
    /// boxes: shares of a 16:9 screen with the game's own interface size.
    pub fn built_in(game: &str) -> Option<ScoreAreas> {
        let area = |x: f32, y: f32, w: f32, h: f32| Area { x: x / 1920.0, y: y / 1080.0, w: w / 1920.0, h: h / 1080.0 };
        match game {
            // The scoreboard at the top: your team's number left of the clock, theirs right of
            // it. The boxes fit the game's own scoreboard and the wider custom ones alike, and
            // the clock's takes in an overtime clock that runs on to the right.
            "Rocket League" => Some(ScoreAreas { game: game.into(), mine: area(812.0, 8.0, 54.0, 58.0), theirs: area(1058.0, 8.0, 50.0, 58.0), clock: area(886.0, 8.0, 164.0, 58.0), more: Vec::new(), every_secs: 1.5, live: false }),
            _ => None,
        }
    }

    /// Every place, in the order they are looked at. There is always a first one.
    pub fn places(&self) -> Vec<ScorePlace> {
        std::iter::once(ScorePlace { mine: self.mine, theirs: self.theirs, clock: self.clock }).chain(self.more.iter().copied().take(Self::PLACES - 1)).collect()
    }

    pub fn set_places(&mut self, places: &[ScorePlace]) {
        let first = places.first().copied().unwrap_or_default();
        (self.mine, self.theirs, self.clock) = (first.mine, first.theirs, first.clock);
        self.more = places.iter().skip(1).copied().collect();
    }

    /// Up to 2.14.0 a slip of the mouse on the picture put a speck where a drawn box had been.
    /// Such a speck becomes the box Padloom knows for the game, or no box at all.
    pub fn mend(&mut self) {
        let known = Self::built_in(&self.game).map(|k| k.places()[0]);
        let mut places = self.places();
        for (n, place) in places.iter_mut().enumerate() {
            for which in 0..3 {
                let spot = place.box_mut(which);
                if !spot.is_set() && *spot != Area::default() {
                    *spot = known.filter(|_| n == 0).map_or(Area::default(), |k| k.boxes()[which]);
                }
            }
        }
        if places != self.places() {
            self.set_places(&places);
        }
    }

    /// Has any box been drawn?
    pub fn any_set(&self) -> bool {
        self.places().iter().any(|p| p.boxes().iter().any(Area::is_set))
    }

    /// Is the score to be read anywhere?
    pub fn reads_score(&self) -> bool {
        self.places().iter().any(ScorePlace::has_score)
    }

    /// Is there anything to read at all: a whole score, or a clock?
    pub fn is_ready(&self) -> bool {
        self.places().iter().any(|p| p.has_score() || p.clock.is_set())
    }

    /// The boxes to read for a game: the ones drawn for it, or the ones Padloom knows.
    pub fn for_game(drawn: &[ScoreAreas], game: &str) -> Option<ScoreAreas> {
        drawn.iter().find(|a| a.game == game && a.is_ready()).cloned().or_else(|| Self::built_in(game))
    }
}

impl Default for ScoreAreas {
    fn default() -> Self {
        Self { game: String::new(), mine: Area::default(), theirs: Area::default(), clock: Area::default(), more: Vec::new(), every_secs: 1.5, live: false }
    }
}

/// What shows on Discord while one game is open, or while none is.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct StatusCfg {
    /// The game it is for, by the name Padloom has for it. Empty is while no game is open.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub game: String,
    pub mode: PresenceMode,
    /// The Discord application whose name shows as the title.
    pub app_id: String,
    pub show_score: bool,
    /// Take the score from the game itself where it offers one (see `livescore`).
    pub live_score: bool,
    /// Each team's colour, for a score read off the screen: shown as a coloured square beside its number.
    pub my_colour: TeamColour,
    pub their_colour: TeamColour,
    /// Show nothing unless a game is running: only means something while none is.
    pub only_in_game: bool,
    pub show_time: bool,
    /// Show the game's own clock, read off the screen, beside the score.
    pub show_game_clock: bool,
    pub custom: CustomPresence,
}

impl Default for StatusCfg {
    fn default() -> Self {
        Self { game: String::new(), mode: PresenceMode::Game, app_id: String::new(), show_score: true, live_score: false, my_colour: TeamColour::None, their_colour: TeamColour::None, only_in_game: true, show_time: true, show_game_clock: false, custom: CustomPresence::default() }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct DiscordCfg {
    pub enabled: bool,
    /// What a game shows until it has settings of its own. Up to 2.16.0 there was only this one,
    /// for every game, so what was set then is what each game starts from.
    #[serde(flatten)]
    pub start: StatusCfg,
    /// The games with settings of their own, and those for while no game is open.
    pub games: Vec<StatusCfg>,
    /// Games seen running, newest first: the name and the program's path, in lower case.
    pub seen: Vec<(String, String)>,
    /// Where each game shows its score on screen, for Padloom to read it there (see `screenscore`).
    pub score_areas: Vec<ScoreAreas>,
}

impl DiscordCfg {
    /// The settings for a game, or with None those for while no game is open.
    pub fn of(&self, game: Option<&str>) -> &StatusCfg {
        let name = game.unwrap_or("");
        self.games.iter().find(|s| s.game.eq_ignore_ascii_case(name)).unwrap_or(&self.start)
    }

    /// The same, to change: from here on they are that game's alone.
    pub fn of_mut(&mut self, game: Option<&str>) -> &mut StatusCfg {
        let name = game.unwrap_or("");
        let at = self.games.iter().position(|s| s.game.eq_ignore_ascii_case(name)).unwrap_or_else(|| {
            self.games.push(StatusCfg { game: name.to_string(), ..self.start.clone() });
            self.games.len() - 1
        });
        &mut self.games[at]
    }

    /// Whether every game that gives its figures itself is asked for them.
    pub fn asks_games(&self) -> bool {
        crate::livescore::Game::ALL.iter().all(|g| self.of(Some(g.name())).live_score)
    }

    pub fn ask_games(&mut self, on: bool) {
        for g in crate::livescore::Game::ALL {
            self.of_mut(Some(g.name())).live_score = on;
        }
    }

    /// Remembers a game that has just been opened. `was` is what it was called by its program
    /// alone: what an older version kept under that name moves to the one it has now.
    pub fn saw(&mut self, name: &str, was: Option<&str>, path: &str) {
        let drawn = |all: &[ScoreAreas], n: &str| all.iter().any(|a| a.game == n && a.any_set());
        if let Some(was) = was.filter(|w| *w != name && drawn(&self.score_areas, w) && !drawn(&self.score_areas, name)) {
            self.score_areas.retain(|a| a.game != name);
            self.score_areas.iter_mut().filter(|a| a.game == was).for_each(|a| a.game = name.to_string());
        }
        let path = path.to_lowercase().replace('/', "\\");
        self.seen.retain(|s| s.1 != path && !s.0.eq_ignore_ascii_case(name));
        self.seen.insert(0, (name.to_string(), path));
        self.seen.truncate(60);
    }
}

impl Default for BatteryCfg {
    fn default() -> Self {
        Self { enabled: true, listen_only: false, allowed: Vec::new(), dock: false, dock_autohide: true, low_at: 20, low_alert: true }
    }
}

/// How much keyboard the keyboard & mouse overlay shows.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum KbmSize {
    /// The main block with its F row: every key but the navigation keys and number pad.
    #[default]
    Full,
    /// A full-size keyboard: main block, navigation keys, arrows and number pad.
    Complete,
    /// The left half: Esc to 5, Tab to T, down to the space bar.
    Gaming,
    /// Just Q W E, Shift A S D, Ctrl and Space.
    Small,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum OverlayBackground {
    Transparent,
    Dark,
    /// Chroma-key green for OBS.
    Green,
    /// Chroma-key magenta for OBS.
    Magenta,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlowColour {
    /// Same as the app's input light-up colour.
    MatchApp,
    Violet,
    Blue,
    Cyan,
    Teal,
    Green,
    Amber,
    Orange,
    Red,
    Pink,
    White,
}

impl GlowColour {
    pub const ALL: [GlowColour; 11] = [
        GlowColour::MatchApp,
        GlowColour::Violet,
        GlowColour::Blue,
        GlowColour::Cyan,
        GlowColour::Teal,
        GlowColour::Green,
        GlowColour::Amber,
        GlowColour::Orange,
        GlowColour::Red,
        GlowColour::Pink,
        GlowColour::White,
    ];
    /// Fixed colour; `None` for [`GlowColour::MatchApp`], which follows the app setting.
    pub fn rgb(self) -> Option<[u8; 3]> {
        Some(match self {
            GlowColour::MatchApp => return None,
            GlowColour::Violet => AccentColour::Violet.rgb(false),
            GlowColour::Blue => AccentColour::Blue.rgb(false),
            GlowColour::Cyan => AccentColour::Cyan.rgb(false),
            GlowColour::Teal => [0x2E, 0xE6, 0xC5],
            GlowColour::Green => AccentColour::Green.rgb(false),
            GlowColour::Amber => AccentColour::Amber.rgb(false),
            GlowColour::Orange => AccentColour::Orange.rgb(false),
            GlowColour::Red => [0xFF, 0x4D, 0x5E],
            GlowColour::Pink => AccentColour::Pink.rgb(false),
            GlowColour::White => [0xFF, 0xFF, 0xFF],
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            GlowColour::MatchApp => "Match the app's input light-up colour",
            GlowColour::Violet => "Violet",
            GlowColour::Blue => "Blue",
            GlowColour::Cyan => "Cyan",
            GlowColour::Teal => "Teal",
            GlowColour::Green => "Green",
            GlowColour::Amber => "Amber",
            GlowColour::Orange => "Orange",
            GlowColour::Red => "Red",
            GlowColour::Pink => "Pink",
            GlowColour::White => "White",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct OverlayCfg {
    pub enabled: bool,
    pub model: OverlayModel,
    pub opacity: f32,
    pub background: OverlayBackground,
    pub always_on_top: bool,
    pub move_sticks: bool,
    pub glow: GlowColour,
    /// Show the controller picture without its plain backdrop.
    pub remove_picture_bg: bool,
    /// Bumped by "Reset position" in the app; the overlay recentres when it changes.
    pub reset_token: u32,
    /// Show a keyboard and mouse instead of the controller.
    pub kbm: bool,
    pub kbm_size: KbmSize,
    /// Show whichever of the two is being used, switching by itself.
    pub auto_switch: bool,
}

impl Default for OverlayCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            model: OverlayModel::Auto,
            opacity: 1.0,
            background: OverlayBackground::Transparent,
            always_on_top: true,
            move_sticks: true,
            remove_picture_bg: true,
            glow: GlowColour::MatchApp,
            reset_token: 0,
            kbm: false,
            kbm_size: KbmSize::Full,
            auto_switch: false,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            active_profile: "Default".into(),
            welcomed: false,
            pad_row: RowCfg::default(),
            keyboard_key: None,
            kbm_row: RowCfg::default(),
            set_cycle: None,
            enabled: true,
            auto_switch: true,
            rules: Vec::new(),
            start_minimized: false,
            close_to_tray: true,
            minimize_to_tray: false,
            launch_at_startup: false,
            poll_hz: 250,
            last_kind: ControllerKind::Xbox,
            last_edge: false,
            last_pad_name: String::new(),
            macro_max_passes: 10_000,
            macro_max_secs: 600,
            raw_sticks: false,
            only_in_game: false,
            virtual_pad: false,
            virtual_ps4: true,
            haptics: PadHaptics::default(),
            extra_codes: BTreeMap::new(),
            check_updates: true,
            overlay: OverlayCfg::default(),
            kbm_view: KbmSize::Complete,
            keyboard_look: Default::default(),
            keyboard_pic: String::new(),
            battery: BatteryCfg::default(),
            nav_shut: Vec::new(),
            notes: true,
            clips: ClipsCfg::default(),
            discord: DiscordCfg::default(),
            tracker: TrackerCfg::default(),
            match_card: MatchCardCfg::default(),
            siege: Default::default(),
            language: crate::lang::Lang::System,
            theme: ThemeMode::Default,
            christmas_given: false,
            known_games: Vec::new(),
            design_on: false,
            design: crate::design::PadDesign::default(),
            saved_designs: Vec::new(),
            accent: AccentColour::Violet,
            input_glow: InputGlow::MatchAccent,
            seen_version: String::new(),
            sync_folder: String::new(),
            usage_stats: true,
            stream: StreamCfg::default(),
        }
    }
}

#[cfg(test)]
mod set_tests {
    use super::*;

    #[test]
    fn sets_are_added_removed_and_cycled() {
        let mut p = Profile::default();
        assert_eq!((p.shown_sets(), p.next_set(0)), (1, 0));
        assert_eq!([p.add_set(), p.add_set()], [Some(1), Some(2)]);
        assert_eq!([p.next_set(0), p.next_set(1), p.next_set(2)], [1, 2, 0]);
        // Removing takes the last one and empties it; the first always stays.
        p.sets[2].name = "Driving".into();
        p.remove_last_set();
        assert_eq!((p.shown_sets(), p.sets[2].clone()), (2, Set::default()));
        p.remove_last_set();
        p.remove_last_set();
        assert_eq!(p.shown_sets(), 1);
        // No more than there is room for.
        while p.add_set().is_some() {}
        assert_eq!((p.shown_sets(), p.add_set()), (SET_COUNT, None));
        // The count is saved and comes back.
        let mut q = Profile::default();
        q.add_set();
        let back: Profile = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        assert_eq!(back.shown_sets(), 2);
    }

    #[test]
    fn the_controller_and_the_keyboard_have_their_own_sets() {
        let mut p = Profile::default();
        assert_eq!([p.add_set(), p.add_set(), p.add_kbm_set()], [Some(1), Some(2), Some(1)]);
        assert_eq!((p.shown_sets(), p.shown_kbm_sets()), (3, 2));
        // Something bound on each side of set 2.
        p.sets[1].name = "Driving".into();
        p.sets[1].keys.insert(0x41, Binding::default());
        // Removing controller sets leaves the keyboard's sets, and their keys, alone.
        p.remove_last_set();
        p.remove_last_set();
        assert_eq!((p.shown_sets(), p.shown_kbm_sets()), (1, 2));
        assert!(p.sets[1].name.is_empty() && p.sets[1].keys.contains_key(&0x41));
        // And the other way round.
        p.add_set();
        p.sets[1].name = "Menus".into();
        p.remove_last_kbm_set();
        assert_eq!((p.shown_sets(), p.shown_kbm_sets()), (2, 1));
        assert!(p.sets[1].keys.is_empty() && p.sets[1].name == "Menus");
        // Both counts are saved and come back.
        p.add_kbm_set();
        p.add_kbm_set();
        let back: Profile = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!((back.shown_sets(), back.shown_kbm_sets()), (2, 3));
    }

    #[test]
    fn older_profiles_keep_every_set_they_used() {
        // Saved before sets could be added: eight sets, the first and the fourth in use.
        let mut old = Profile::default();
        old.sets[3].name = "Menus".into();
        let mut v = serde_json::to_value(&old).unwrap();
        v.as_object_mut().unwrap().remove("set_count");
        let mut p: Profile = serde_json::from_value(v).unwrap();
        assert_eq!(p.set_count, 0);
        assert_eq!(p.shown_sets(), 4);
        p.normalize();
        assert_eq!((p.set_count, p.sets.len()), (4, SET_COUNT));
        // Never used beyond the first: just the one.
        let mut v = serde_json::to_value(Profile::default()).unwrap();
        v.as_object_mut().unwrap().remove("set_count");
        assert_eq!(serde_json::from_value::<Profile>(v).unwrap().shown_sets(), 1);
    }

    #[test]
    fn the_cycle_key_is_saved() {
        let key = |vk| crate::scripts::Hotkey { mods: vec![0x12], input: crate::scripts::HotInput::Key(vk) };
        let mut c = Config::default();
        c.pad_row = RowCfg { cycle: Some(key(0x78)), pause: Some(key(0x79)), release_on_tab_out: true, first_on_tab_out: true, games: vec![GameSet { exe: "game.exe".into(), set: 2 }] };
        c.kbm_row.cycle = Some(key(0x7A));
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!((&back.pad_row, &back.kbm_row), (&c.pad_row, &c.kbm_row));
        // 1.28.0's single key moves both rows on, as it did, and is not written again.
        let mut old: Config = serde_json::from_str(r#"{"set_cycle":{"mods":[18],"input":{"Key":120}}}"#).unwrap();
        old.migrate();
        assert_eq!([old.pad_row.cycle.clone(), old.kbm_row.cycle.clone()], [Some(key(0x78)), Some(key(0x78))]);
        assert!(!serde_json::to_string(&old).unwrap().contains("set_cycle"));
    }

    #[test]
    fn games_seen_are_remembered_newest_first() {
        let g = |exe: &str, name: &str| (exe.to_string(), name.to_string());
        let mut c = Config::default();
        assert!(c.learn_games(&[g("hades.exe", "Hades"), g("rocketleague.exe", "Rocket League")]));
        // Seen again: no change. A game played since moves to the top, without a second entry.
        assert!(!c.learn_games(&[g("hades.exe", "Hades"), g("rocketleague.exe", "Rocket League")]));
        assert!(c.learn_games(&[g("RocketLeague.exe", "Rocket League"), g("hades.exe", "Hades")]));
        assert_eq!(c.known_games.iter().map(|k| k.1.as_str()).collect::<Vec<_>>(), ["Rocket League", "Hades"]);
        // Never more than there is room to list.
        let many: Vec<_> = (0..60).map(|i| g(&format!("g{i}.exe"), "G")).collect();
        c.learn_games(&many);
        assert_eq!(c.known_games.len(), 40);
    }

    #[test]
    fn christmas_comes_on_once_and_can_be_changed_back() {
        // Settings from before this update, on any theme: Christmas the first time they are loaded.
        let mut c: Config = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        c.migrate();
        assert_eq!(c.theme, ThemeMode::Christmas);
        // Changed back in Settings and saved: it stays changed on every later start.
        c.theme = ThemeMode::Dark;
        let mut again: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        again.migrate();
        assert_eq!(again.theme, ThemeMode::Dark);
    }

    #[test]
    fn a_game_brings_its_set_and_gives_the_old_one_back() {
        let row = RowCfg { games: vec![GameSet { exe: "Game.exe".into(), set: 2 }, GameSet { exe: "other.exe".into(), set: 3 }], ..Default::default() };
        let mut mem = None;
        // Nothing to do in an app without a set.
        assert_eq!(row.game_switch(Some("explorer.exe"), 0, &mut mem), None);
        // The game comes to the front: its set. While it stays there, nothing more, even after cycling.
        assert_eq!(row.game_switch(Some("game.exe"), 0, &mut mem), Some(2));
        assert_eq!(row.game_switch(Some("game.exe"), 2, &mut mem), None);
        assert_eq!(row.game_switch(Some("game.exe"), 1, &mut mem), None);
        // Looking at Padloom, or not knowing what is in front, changes nothing.
        assert_eq!(row.game_switch(Some("padloom.exe"), 1, &mut mem), None);
        assert_eq!(row.game_switch(None, 1, &mut mem), None);
        // Straight into another game, then out: back to the set from before the first game.
        assert_eq!(row.game_switch(Some("other.exe"), 1, &mut mem), Some(3));
        assert_eq!(row.game_switch(Some("explorer.exe"), 3, &mut mem), Some(0));
        assert_eq!(row.game_switch(Some("explorer.exe"), 0, &mut mem), None);
    }

    #[test]
    fn every_game_has_discord_settings_of_its_own() {
        // Settings from 2.16.0, when there was one lot for every game: each game starts from them.
        let mut d: DiscordCfg = serde_json::from_str(r#"{"enabled":true,"mode":"Custom","app_id":"123456789012345678","show_score":false,"live_score":true,"my_colour":"Blue","only_in_game":false,"show_time":false,"show_game_clock":true,"custom":{"details":"Ranked"},"score_areas":[{"game":"Halo","mine":{"x":0.1,"y":0.1,"w":0.05,"h":0.05},"theirs":{"x":0.2,"y":0.1,"w":0.05,"h":0.05},"every_secs":9.0}]}"#).unwrap();
        assert!(d.enabled && d.score_areas[0].is_ready() && d.games.is_empty());
        for game in [None, Some("Halo"), Some("Rust")] {
            let s = d.of(game);
            assert_eq!((s.mode, s.app_id.as_str(), s.custom.details.as_str(), s.my_colour), (PresenceMode::Custom, "123456789012345678", "Ranked", TeamColour::Blue), "{game:?}");
            assert_eq!((s.show_score, s.live_score, s.only_in_game, s.show_time, s.show_game_clock), (false, true, false, false, true), "{game:?}");
        }
        // One game's are changed: no other's are, nor those for while no game is open.
        let halo = d.of_mut(Some("Halo"));
        (halo.mode, halo.show_time, halo.custom.details) = (PresenceMode::Game, true, "Halo only".into());
        d.of_mut(None).only_in_game = true;
        assert_eq!((d.of(Some("halo")).mode, d.of(Some("Halo")).custom.details.as_str(), d.of(Some("Halo")).only_in_game), (PresenceMode::Game, "Halo only", false));
        assert_eq!((d.of(Some("Rust")).mode, d.of(Some("Rust")).show_time, d.of(Some("Rust")).only_in_game), (PresenceMode::Custom, false, false));
        assert_eq!((d.of(None).mode, d.of(None).only_in_game), (PresenceMode::Custom, true));
        // Changing one again changes the same one, and all of it is kept in the file.
        d.of_mut(Some("Halo")).show_score = true;
        assert_eq!(d.games.len(), 2);
        assert_eq!(serde_json::from_str::<DiscordCfg>(&serde_json::to_string(&d).unwrap()).unwrap(), d);
        // The match card's switch is for the four games that give their figures.
        assert!(d.asks_games());
        d.of_mut(Some("Dota 2")).live_score = false;
        assert!(!d.asks_games() && d.of(Some("Rocket League")).live_score);
        d.ask_games(true);
        assert!(d.asks_games() && !d.of(Some("Dota 2")).show_score);
        // A fresh start: nothing shows on Discord, and no game's folder is written to.
        let fresh = DiscordCfg::default();
        assert!(!fresh.enabled && fresh.of(None).only_in_game && !fresh.of(Some("Rocket League")).live_score);
    }

    #[test]
    fn a_game_opened_is_remembered_and_keeps_its_boxes_under_a_new_name() {
        let spot = |x: f32| Area { x, y: 0.1, w: 0.05, h: 0.05 };
        let drawn = |game: &str, x: f32| ScoreAreas { game: game.into(), mine: spot(x), theirs: spot(x + 0.2), ..Default::default() };
        let mut d = DiscordCfg { score_areas: vec![drawn("Gtav Enhanced", 0.1), ScoreAreas { game: "Grand Theft Auto V".into(), ..Default::default() }, drawn("Hd64", 0.3), drawn("Hollow Deep", 0.4)], ..Default::default() };
        d.saw("Grand Theft Auto V", Some("Gtav Enhanced"), "C:/Epic Games/GTAV/GTAV_Enhanced.exe");
        assert_eq!(d.score_areas.iter().filter(|a| a.game == "Grand Theft Auto V").map(|a| a.mine.x).collect::<Vec<_>>(), [0.1]);
        // Boxes already drawn under the new name stay as they are.
        d.saw("Hollow Deep", Some("Hd64"), "C:/Riot Games/Hollow Deep/hd64.exe");
        assert_eq!(d.score_areas.iter().map(|a| (a.game.as_str(), a.mine.x)).collect::<Vec<_>>(), [("Grand Theft Auto V", 0.1), ("Hd64", 0.3), ("Hollow Deep", 0.4)]);
        d.saw("Grand Theft Auto V", None, "c:\\epic games\\gtav\\gtav_enhanced.exe");
        assert_eq!(d.seen, [("Grand Theft Auto V".to_string(), "c:\\epic games\\gtav\\gtav_enhanced.exe".to_string()), ("Hollow Deep".to_string(), "c:\\riot games\\hollow deep\\hd64.exe".to_string())]);
    }

    #[test]
    fn a_game_can_show_its_score_in_several_places() {
        let spot = |x: f32| Area { x, y: 0.1, w: 0.05, h: 0.05 };
        // Settings from before there could be more than one: the boxes are the first place.
        let old: ScoreAreas = serde_json::from_str(r#"{"game":"Halo","mine":{"x":0.1,"y":0.1,"w":0.05,"h":0.05},"theirs":{"x":0.2,"y":0.1,"w":0.05,"h":0.05},"clock":{},"every_secs":9.0}"#).unwrap();
        assert_eq!(old.places(), [ScorePlace { mine: spot(0.1), theirs: spot(0.2), clock: Area::default() }]);
        // They were looked at every so often, and still are until live is picked.
        assert!(old.reads_score() && old.every_secs == 9.0 && !old.live);
        // More of them are kept in order, through the settings file and back.
        let mut a = old.clone();
        let mut places = a.places();
        places.push(ScorePlace { mine: spot(0.5), theirs: spot(0.6), clock: spot(0.7) });
        places.push(ScorePlace::default());
        a.set_places(&places);
        assert_eq!(a.places(), places);
        assert_eq!(serde_json::from_str::<ScoreAreas>(&serde_json::to_string(&a).unwrap()).unwrap(), a);
        // The first taken away, the next stands in its place.
        places.remove(0);
        a.set_places(&places);
        assert_eq!((a.mine, a.more.len()), (spot(0.5), 1));
        // A game is read when any of its places is drawn, not only the first.
        a.set_places(&[ScorePlace { mine: spot(0.1), ..Default::default() }, places[0]]);
        assert!(a.reads_score() && ScoreAreas::for_game(std::slice::from_ref(&a), "Halo").is_some());
        a.set_places(&[ScorePlace { mine: spot(0.1), ..Default::default() }]);
        assert!(a.any_set() && !a.is_ready() && ScoreAreas::for_game(&[a], "Halo").is_none());
        // A speck left by a slip of the mouse gives way to the box Padloom knows, or to none.
        let speck = Area { x: 0.56, y: 0.024, w: 0.002, h: 0.0018 };
        for (game, theirs) in [("Rocket League", ScoreAreas::built_in("Rocket League").unwrap().theirs), ("Halo", Area::default())] {
            let mut c = Config::default();
            c.discord.score_areas = vec![ScoreAreas { game: game.into(), mine: spot(0.1), theirs: speck, more: vec![ScorePlace { mine: speck, theirs: spot(0.3), clock: Area::default() }], ..Default::default() }];
            c.migrate();
            assert_eq!(c.discord.score_areas[0].places(), [ScorePlace { mine: spot(0.1), theirs, clock: Area::default() }, ScorePlace { theirs: spot(0.3), ..Default::default() }], "{game}");
        }
        // A game Padloom knows keeps its own boxes until some are drawn for it.
        let blank = ScoreAreas { game: "Rocket League".into(), more: vec![ScorePlace::default()], ..Default::default() };
        assert_eq!(ScoreAreas::for_game(&[blank], "Rocket League"), ScoreAreas::built_in("Rocket League"));
    }
}

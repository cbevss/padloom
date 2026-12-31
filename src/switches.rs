//! Switch keys: a rebind can have a key that switches it on and off, and one that switches its
//! turbo on and off, while Padloom runs. The engine maps with the profile this hands back, in
//! which a rebind that is switched off has nothing in it.

use crate::model::{Binding, Btn, Profile};
use crate::scripts::{Hotkey, Inputs};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum What {
    Rebind,
    Turbo,
}

/// A switch that was just pressed: which rebind, what was switched, and whether it is now on.
#[derive(Clone, PartialEq, Debug)]
pub struct Flip {
    pub name: String,
    pub what: What,
    pub on: bool,
}

impl Flip {
    /// How it reads in a note: "Set 1 · A: turbo on".
    pub fn label(&self) -> String {
        format!("{}: {} {}", self.name, if self.what == What::Turbo { "turbo" } else { "rebind" }, if self.on { "on" } else { "off" })
    }
}

/// Every rebind of a profile, with a name that says where it is ("Set 2 · Left stick up").
pub fn visit(profile: &mut Profile, f: &mut dyn FnMut(String, &mut Binding)) {
    for (i, set) in profile.sets.iter_mut().enumerate() {
        let at = |what: String| format!("Set {} · {what}", i + 1);
        for (b, bind) in set.buttons.iter_mut() {
            f(at(button_name(*b)), bind);
        }
        for (side, t) in set.triggers.iter_mut().enumerate() {
            let name = if side == 0 { "Left trigger" } else { "Right trigger" };
            f(at(name.to_string()), &mut t.binding);
            f(at(format!("{name} full pull")), &mut t.full_binding);
        }
        for (side, s) in set.sticks.iter_mut().enumerate() {
            let name = if side == 0 { "Left stick" } else { "Right stick" };
            f(at(format!("{name} up")), &mut s.up);
            f(at(format!("{name} down")), &mut s.down);
            f(at(format!("{name} left")), &mut s.left);
            f(at(format!("{name} right")), &mut s.right);
            f(at(format!("{name} outer ring")), &mut s.adv.ring);
        }
        for (vk, bind) in set.keys.iter_mut() {
            f(at(crate::keys::name(*vk)), bind);
        }
    }
}

fn button_name(b: Btn) -> String {
    crate::model::ControllerKind::Xbox.label(b).to_string()
}

/// A rebind as the engine should see it, given whether it and its turbo are switched on.
fn switched(b: &mut Binding, on: bool, turbo: bool) {
    b.turbo = turbo;
    if !on {
        b.actions.clear();
        b.hold_actions.clear();
        b.adv.steps.clear();
        b.turbo = false;
    }
}

#[derive(Default)]
pub struct Switches {
    source: Option<Arc<Profile>>,
    /// The switch keys of the profile in use.
    keys: Vec<(String, What, Hotkey)>,
    /// Switches pressed an odd number of times: these are the other way from how they start.
    flipped: HashMap<(String, What), bool>,
    was: HashMap<(String, What), Option<bool>>,
    out: Option<Arc<Profile>>,
}

impl Switches {
    /// Whether the profile in use has any switch key at all.
    pub fn any(&self) -> bool {
        !self.keys.is_empty()
    }

    /// Looks at the switch keys, and gives back the profile to map with and what was switched
    /// just now. `quiet` (Padloom is in front) presses nothing.
    pub fn apply(&mut self, profile: Option<Arc<Profile>>, inp: &Inputs, quiet: bool) -> (Option<Arc<Profile>>, Vec<Flip>) {
        let Some(profile) = profile else {
            *self = Switches::default();
            return (None, Vec::new());
        };
        let mut rebuild = false;
        if !self.source.as_ref().is_some_and(|s| Arc::ptr_eq(s, &profile)) {
            // A different profile, or this one was edited. A switch that is still there keeps
            // the way it was left.
            let same_profile = self.source.as_ref().is_some_and(|s| s.name == profile.name);
            self.keys.clear();
            let mut copy = (*profile).clone();
            visit(&mut copy, &mut |name, b| {
                if let Some(k) = &b.enable_key {
                    self.keys.push((name.clone(), What::Rebind, k.clone()));
                }
                if let Some(k) = &b.turbo_key {
                    self.keys.push((name, What::Turbo, k.clone()));
                }
            });
            let keys = &self.keys;
            let kept = |id: &(String, What)| same_profile && keys.iter().any(|k| k.0 == id.0 && k.1 == id.1);
            self.flipped.retain(|id, _| kept(id));
            self.was.retain(|id, _| kept(id));
            self.source = Some(profile.clone());
            rebuild = true;
        }
        if self.keys.is_empty() {
            self.out = None;
            return (Some(profile), Vec::new());
        }
        let mut pressed = Vec::new();
        for (name, what, key) in &self.keys {
            let id = (name.clone(), *what);
            if crate::scripts::just_pressed(key, inp, quiet, self.was.entry(id.clone()).or_default()) {
                let f = self.flipped.entry(id).or_default();
                *f = !*f;
                pressed.push((name.clone(), *what));
            }
        }
        let mut flips = Vec::new();
        if rebuild || !pressed.is_empty() || self.out.is_none() {
            let mut out = (*profile).clone();
            let flipped = &self.flipped;
            visit(&mut out, &mut |name, b| {
                if b.enable_key.is_none() && b.turbo_key.is_none() {
                    return;
                }
                let is = |what: What| flipped.get(&(name.clone(), what)).copied().unwrap_or(false);
                let on = b.enable_key.is_none() || (b.on_at_start ^ is(What::Rebind));
                let turbo = if b.turbo_key.is_some() { b.turbo ^ is(What::Turbo) } else { b.turbo };
                for (n, what) in &pressed {
                    if n == &name {
                        flips.push(Flip { name: name.clone(), what: *what, on: if *what == What::Rebind { on } else { turbo } });
                    }
                }
                switched(b, on, turbo);
            });
            self.out = Some(Arc::new(out));
        }
        (self.out.clone(), flips)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Action, Set};
    use crate::scripts::HotInput;

    fn hot(vk: u16) -> Option<Hotkey> {
        Some(Hotkey { mods: Vec::new(), input: HotInput::Key(vk) })
    }

    fn profile(b: Binding) -> Arc<Profile> {
        let mut set = Set::default();
        set.buttons.insert(Btn::A, b);
        Arc::new(Profile { name: "Test".into(), sets: vec![set], ..Default::default() })
    }

    fn look(s: &mut Switches, p: &Arc<Profile>, down: &[u16]) -> (Binding, Vec<Flip>) {
        let key = |vk: u16| down.contains(&vk);
        let (out, flips) = s.apply(Some(p.clone()), &Inputs { key: &key, pad: None }, false);
        (out.unwrap().sets[0].buttons[&Btn::A].clone(), flips)
    }

    fn key_a() -> Binding {
        Binding { actions: vec![Action::Key { vk: 0x41 }], ..Default::default() }
    }

    #[test]
    fn a_rebind_with_a_switch_key_is_off_until_the_key_is_pressed() {
        let p = profile(Binding { enable_key: hot(0x78), ..key_a() });
        let mut s = Switches::default();
        assert!(look(&mut s, &p, &[]).0.is_empty());
        let (b, flips) = look(&mut s, &p, &[0x78]);
        assert!(!b.is_empty());
        assert_eq!(flips, vec![Flip { name: "Set 1 · A".into(), what: What::Rebind, on: true }]);
        // Held, it switches once.
        assert!(look(&mut s, &p, &[0x78]).1.is_empty());
        assert!(!look(&mut s, &p, &[]).0.is_empty());
        // Pressed again, it is off again.
        let (b, flips) = look(&mut s, &p, &[0x78]);
        assert!(b.is_empty() && !flips[0].on);
    }

    #[test]
    fn it_can_start_switched_on() {
        let p = profile(Binding { enable_key: hot(0x78), on_at_start: true, ..key_a() });
        let mut s = Switches::default();
        assert!(!look(&mut s, &p, &[]).0.is_empty());
        assert!(look(&mut s, &p, &[0x78]).0.is_empty());
    }

    #[test]
    fn a_turbo_key_switches_turbo_from_how_it_was_saved() {
        let p = profile(Binding { turbo_key: hot(0x79), ..key_a() });
        let mut s = Switches::default();
        assert!(!look(&mut s, &p, &[]).0.turbo);
        let (b, flips) = look(&mut s, &p, &[0x79]);
        assert!(b.turbo && !b.is_empty());
        assert_eq!(flips[0].label(), "Set 1 · A: turbo on");
        look(&mut s, &p, &[]);
        assert!(!look(&mut s, &p, &[0x79]).0.turbo);
    }

    #[test]
    fn a_rebind_switched_off_has_no_turbo_either() {
        let p = profile(Binding { enable_key: hot(0x78), turbo: true, ..key_a() });
        let mut s = Switches::default();
        let b = look(&mut s, &p, &[]).0;
        assert!(b.is_empty() && !b.turbo);
    }

    #[test]
    fn a_profile_without_switch_keys_is_handed_back_as_it_is() {
        let p = profile(key_a());
        let mut s = Switches::default();
        let key = |_: u16| false;
        let (out, _) = s.apply(Some(p.clone()), &Inputs { key: &key, pad: None }, false);
        assert!(Arc::ptr_eq(&out.unwrap(), &p) && !s.any());
    }

    #[test]
    fn editing_the_profile_keeps_a_switch_the_way_it_was_left() {
        let p = profile(Binding { enable_key: hot(0x78), ..key_a() });
        let mut s = Switches::default();
        look(&mut s, &p, &[]);
        look(&mut s, &p, &[0x78]);
        look(&mut s, &p, &[]);
        // The same rebind, saved again with another action.
        let edited = profile(Binding { enable_key: hot(0x78), actions: vec![Action::Key { vk: 0x42 }], ..Default::default() });
        assert!(!look(&mut s, &edited, &[]).0.is_empty());
    }

    #[test]
    fn nothing_switches_while_padloom_is_in_front() {
        let p = profile(Binding { enable_key: hot(0x78), ..key_a() });
        let mut s = Switches::default();
        let none = |_: u16| false;
        s.apply(Some(p.clone()), &Inputs { key: &none, pad: None }, true);
        let held = |vk: u16| vk == 0x78;
        let (out, flips) = s.apply(Some(p.clone()), &Inputs { key: &held, pad: None }, true);
        assert!(flips.is_empty() && out.unwrap().sets[0].buttons[&Btn::A].is_empty());
    }
}

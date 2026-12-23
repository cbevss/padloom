//! Importing a DS4Windows profile (its .xml file): keys and mouse buttons bound to buttons,
//! triggers and stick directions, toggles, and the stick dead zones. What Padloom has no match
//! for (macros, controller-to-controller remaps, touchpad swipes, gyro) is counted and reported.

use crate::amgp::ImportResult;
use crate::model::*;

/// A DS4Windows control name as the place its binding goes in a set.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    Button(Btn),
    Trigger(usize),
    /// Stick and direction: 0 up, 1 down, 2 left, 3 right.
    Stick(usize, usize),
}

fn place(control: &str) -> Option<Place> {
    use Place::*;
    Some(match control {
        "Cross" => Button(Btn::A),
        "Circle" => Button(Btn::B),
        "Square" => Button(Btn::X),
        "Triangle" => Button(Btn::Y),
        "L1" => Button(Btn::LB),
        "R1" => Button(Btn::RB),
        "L3" => Button(Btn::LStick),
        "R3" => Button(Btn::RStick),
        "Options" => Button(Btn::Start),
        "Share" => Button(Btn::Back),
        "PS" => Button(Btn::Guide),
        "TouchButton" => Button(Btn::Touchpad),
        "Mute" => Button(Btn::Misc1),
        "DpadUp" => Button(Btn::DUp),
        "DpadDown" => Button(Btn::DDown),
        "DpadLeft" => Button(Btn::DLeft),
        "DpadRight" => Button(Btn::DRight),
        "L2" => Trigger(0),
        "R2" => Trigger(1),
        "LYNeg" => Stick(0, 0),
        "LYPos" => Stick(0, 1),
        "LXNeg" => Stick(0, 2),
        "LXPos" => Stick(0, 3),
        "RYNeg" => Stick(1, 0),
        "RYPos" => Stick(1, 1),
        "RXNeg" => Stick(1, 2),
        "RXPos" => Stick(1, 3),
        _ => return None,
    })
}

/// What DS4Windows calls a mouse action, as a Padloom one.
fn mouse_action(text: &str) -> Option<Action> {
    Some(match text {
        "Left Mouse Button" => Action::Key { vk: 0x01 },
        "Right Mouse Button" => Action::Key { vk: 0x02 },
        "Middle Mouse Button" => Action::Key { vk: 0x04 },
        "4th Mouse Button" => Action::Key { vk: 0x05 },
        "5th Mouse Button" => Action::Key { vk: 0x06 },
        "Wheel Up" => Action::Wheel { dir: WheelDir::Up },
        "Wheel Down" => Action::Wheel { dir: WheelDir::Down },
        _ => return None,
    })
}

fn slot(set: &mut Set, at: Place) -> &mut Binding {
    match at {
        Place::Button(b) => set.buttons.entry(b).or_default(),
        Place::Trigger(side) => &mut set.triggers[side].binding,
        Place::Stick(side, dir) => {
            let s = &mut set.sticks[side];
            s.mode = StickMode::Keys;
            match dir {
                0 => &mut s.up,
                1 => &mut s.down,
                2 => &mut s.left,
                _ => &mut s.right,
            }
        }
    }
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, tag: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(tag))
}

/// Whether the text is a DS4Windows profile.
pub fn looks_like(text: &str) -> bool {
    text.contains("<DS4Windows")
}

pub fn import(xml: &str, name: &str) -> Result<ImportResult, String> {
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).map_err(|e| format!("Not a DS4Windows profile: {e}"))?;
    let root = doc.root_element();
    if !root.has_tag_name("DS4Windows") {
        return Err("Not a DS4Windows profile".into());
    }
    let mut profile = Profile { name: name.to_string(), ..Default::default() };
    let set = &mut profile.sets[0];
    let (mut bound, mut skipped) = (0usize, 0usize);
    if let Some(control) = child(root, "Control") {
        for key in child(control, "Key").into_iter().flat_map(|k| k.children().filter(|c| c.is_element())) {
            let vk = key.text().and_then(|t| t.trim().parse::<u16>().ok()).filter(|v| (1..=0xFE).contains(v));
            match (place(key.tag_name().name()), vk) {
                (Some(at), Some(vk)) => {
                    slot(set, at).actions = vec![Action::Key { vk }];
                    bound += 1;
                }
                _ => skipped += 1,
            }
        }
        for b in child(control, "Button").into_iter().flat_map(|k| k.children().filter(|c| c.is_element())) {
            match (place(b.tag_name().name()), b.text().map(str::trim).and_then(mouse_action)) {
                (Some(at), Some(action)) => {
                    slot(set, at).actions = vec![action];
                    bound += 1;
                }
                // Another controller button, "Unbound" or a mouse movement: nothing here matches it.
                _ => skipped += 1,
            }
        }
        for t in child(control, "KeyType").into_iter().flat_map(|k| k.children().filter(|c| c.is_element())) {
            if let Some(at) = place(t.tag_name().name()).filter(|_| t.text().is_some_and(|x| x.contains("Toggle"))) {
                let b = slot(set, at);
                b.toggle = !b.is_empty();
            }
        }
        for tag in ["Macro", "Extras"] {
            skipped += child(control, tag).map_or(0, |k| k.children().filter(|c| c.is_element() && (tag == "Macro" || c.text().is_some_and(|t| t.split(',').any(|v| v.trim() != "0")))).count());
        }
    }
    // Dead zones are out of 127 there.
    for (side, tag) in ["LSDeadZone", "RSDeadZone"].into_iter().enumerate() {
        if let Some(v) = child(root, tag).and_then(|n| n.text()).and_then(|t| t.trim().parse::<f32>().ok()).filter(|v| (0.0..=127.0).contains(v)) {
            set.sticks[side].deadzone = (v / 127.0).min(0.9);
        }
    }
    let shift = child(root, "ShiftControl").map_or(0, |s| s.descendants().filter(|n| n.is_element() && n.children().all(|c| !c.is_element()) && n.text().is_some_and(|t| !t.trim().is_empty())).count());
    profile.normalize();
    let mut warnings = Vec::new();
    if bound == 0 {
        warnings.push("no key or mouse bindings were found in it".to_string());
    }
    if skipped > 0 {
        warnings.push(format!("{skipped} binding(s) that Padloom has no match for were left out (macros, controller-to-controller remaps, mouse movement)"));
    }
    if shift > 0 {
        warnings.push(format!("{shift} shift-modifier binding(s) were left out: use a second configuration or a chord for those"));
    }
    Ok(ImportResult { profile, controller_name: None, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<DS4Windows app_version="3.3.3" config_version="5">
  <LSDeadZone>13</LSDeadZone>
  <RSDeadZone>0</RSDeadZone>
  <Control>
    <Key><Cross>32</Cross><L1>69</L1><LYNeg>87</LYNeg><LXPos>68</LXPos></Key>
    <Button><R2>Left Mouse Button</R2><Square>Triangle</Square><DpadUp>Wheel Up</DpadUp><Circle>Unbound</Circle></Button>
    <Macro><Triangle>65/66/65/66</Triangle></Macro>
    <KeyType><L1>Toggle</L1><Cross>None</Cross></KeyType>
  </Control>
  <ShiftControl><Key><Cross>70</Cross></Key></ShiftControl>
</DS4Windows>"#;

    #[test]
    fn keys_mouse_buttons_toggles_and_dead_zones_come_across() {
        assert!(looks_like(SAMPLE));
        let r = import(SAMPLE, "From DS4Windows").unwrap();
        let set = &r.profile.sets[0];
        assert_eq!(r.profile.name, "From DS4Windows");
        assert_eq!(set.buttons[&Btn::A].actions, vec![Action::Key { vk: 32 }]);
        assert!(!set.buttons[&Btn::A].toggle);
        assert_eq!(set.buttons[&Btn::LB].actions, vec![Action::Key { vk: 69 }]);
        assert!(set.buttons[&Btn::LB].toggle);
        assert_eq!(set.buttons[&Btn::DUp].actions, vec![Action::Wheel { dir: WheelDir::Up }]);
        assert_eq!(set.triggers[1].binding.actions, vec![Action::Key { vk: 0x01 }]);
        assert_eq!((set.sticks[0].mode, set.sticks[0].up.actions.clone(), set.sticks[0].right.actions.clone()), (StickMode::Keys, vec![Action::Key { vk: 87 }], vec![Action::Key { vk: 68 }]));
        assert!((set.sticks[0].deadzone - 13.0 / 127.0).abs() < 1e-6);
        assert!(!set.buttons.contains_key(&Btn::X) && !set.buttons.contains_key(&Btn::B));
        // Square to Triangle, Circle unbound and the macro; and the one shift binding.
        assert_eq!(r.warnings.len(), 2);
        assert!(r.warnings[0].starts_with("3 binding(s)") && r.warnings[1].starts_with("1 shift"));
    }

    #[test]
    fn other_files_are_refused() {
        assert!(import("<gamecontroller/>", "x").is_err());
        assert!(import("not xml", "x").is_err());
        assert!(!looks_like("<gamecontroller/>"));
    }
}

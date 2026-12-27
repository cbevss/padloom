//! The body hits land on: a man facing the viewer, in the seventeen parts the game tells apart.
//! His own left is on the viewer's right.

use super::ink::{Colour, Ink};
use super::kit::{Pal, mix};

/// The parts of a body a hit can land on, as finely as the game tells them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Zone {
    Head,
    Neck,
    Chest,
    Belly,
    Pelvis,
    RightUpperArm,
    LeftUpperArm,
    RightForearm,
    LeftForearm,
    RightHand,
    LeftHand,
    RightThigh,
    LeftThigh,
    RightCalf,
    LeftCalf,
    RightFoot,
    LeftFoot,
}

use Zone::*;

/// Every part, from the top down, with its name, a shorter one for narrow places, and what the
/// game calls it.
pub const ZONES: [(Zone, &str, &str, &str); 17] = [
    (Head, "Head", "Head", "head"),
    (Neck, "Neck", "Neck", "neck"),
    (Chest, "Upper torso", "Upper torso", "upper_torso"),
    (Belly, "Lower torso", "Lower torso", "lower_torso"),
    (Pelvis, "Pelvis", "Pelvis", "crotch"),
    (LeftUpperArm, "Left upper arm", "L upper arm", "left_upper_arm"),
    (RightUpperArm, "Right upper arm", "R upper arm", "right_upper_arm"),
    (LeftForearm, "Left forearm", "L forearm", "left_forearm"),
    (RightForearm, "Right forearm", "R forearm", "right_forearm"),
    (LeftHand, "Left hand", "L hand", "left_hand"),
    (RightHand, "Right hand", "R hand", "right_hand"),
    (LeftThigh, "Left thigh", "L thigh", "left_thigh"),
    (RightThigh, "Right thigh", "R thigh", "right_thigh"),
    (LeftCalf, "Left lower leg", "L lower leg", "left_calf"),
    (RightCalf, "Right lower leg", "R lower leg", "right_calf"),
    (LeftFoot, "Left foot", "L foot", "left_foot"),
    (RightFoot, "Right foot", "R foot", "right_foot"),
];

impl Zone {
    /// The part by the game's name for it. A hit on clothing says nothing about where.
    pub fn of(raw: &str) -> Option<Zone> {
        ZONES.iter().find(|z| z.3 == raw).map(|z| z.0)
    }

    pub fn name(self) -> &'static str {
        ZONES.iter().find(|z| z.0 == self).map_or("", |z| z.1)
    }

    pub fn short(self) -> &'static str {
        ZONES.iter().find(|z| z.0 == self).map_or("", |z| z.2)
    }

    /// Head and neck, the trunk and both arms, or the legs: how high up it is, for narrow places.
    pub fn third(self) -> usize {
        match self {
            Head | Neck => 0,
            Chest | Belly | Pelvis | RightUpperArm | LeftUpperArm | RightForearm | LeftForearm | RightHand | LeftHand => 1,
            _ => 2,
        }
    }
}

/// How large the body is in its own measure.
pub const FIELD: [f32; 2] = [96.0, 200.0];

type Outline = &'static [[f32; 3]];

/// The outlines on that field, each corner `[x, y, how round]`: the middle ones, and those of
/// the left side, which the right side mirrors.
const MIDDLE: [(Zone, Outline); 5] = [
    (
        Head,
        &[
            [37.0, 14.0, 2.0], [38.0, 6.0, 5.0], [42.0, 2.0, 4.0], [48.0, 1.0, 4.0], [54.0, 2.0, 4.0], [58.0, 6.0, 5.0], [59.0, 14.0, 2.0], [60.0, 15.0, 1.0], [59.0, 21.0, 1.0], [57.0, 22.0, 1.0], [55.0, 25.0, 1.0],
            [51.0, 27.5, 1.0], [45.0, 27.5, 1.0], [41.0, 25.0, 1.0], [39.0, 22.0, 1.0], [37.0, 21.0, 1.0], [36.0, 15.0, 1.0],
        ],
    ),
    (Neck, &[[41.0, 27.3, 0.6], [44.6, 29.4, 1.0], [51.4, 29.4, 1.0], [55.0, 27.3, 0.6], [55.4, 32.0, 1.6], [58.6, 34.4, 0.8], [37.4, 34.4, 0.8], [40.6, 32.0, 1.6]]),
    (Chest, &[[36.0, 36.0, 1.0], [60.0, 36.0, 1.0], [66.0, 37.8, 2.0], [68.0, 50.0, 1.0], [65.3, 62.6, 2.0], [30.7, 62.6, 2.0], [28.0, 50.0, 1.0], [30.0, 37.8, 2.0]]),
    (Belly, &[[31.0, 64.4, 2.0], [65.0, 64.4, 2.0], [63.0, 72.0, 2.0], [65.0, 81.0, 1.0], [64.0, 87.0, 1.0], [32.0, 87.0, 1.0], [31.0, 81.0, 1.0], [33.0, 72.0, 2.0]]),
    (Pelvis, &[[31.0, 89.0, 1.0], [65.0, 89.0, 1.0], [68.0, 98.0, 1.0], [56.0, 102.0, 1.0], [51.0, 108.0, 1.0], [45.0, 108.0, 1.0], [40.0, 102.0, 1.0], [28.0, 98.0, 1.0]]),
];
const LEFT: [(Zone, Zone, Outline); 6] = [
    (LeftUpperArm, RightUpperArm, &[[68.0, 37.0, 1.0], [74.0, 39.0, 4.0], [78.0, 44.0, 4.0], [80.0, 55.0, 1.0], [82.0, 60.0, 1.0], [81.0, 69.0, 1.0], [72.0, 72.0, 1.0], [68.0, 60.0, 1.0], [70.0, 51.0, 3.0]]),
    (LeftForearm, RightForearm, &[[72.5, 74.0, 1.0], [82.0, 71.0, 1.0], [86.0, 80.0, 3.0], [88.0, 93.4, 0.8], [79.8, 94.8, 0.8], [74.0, 84.0, 3.0]]),
    (
        LeftHand,
        RightHand,
        &[[79.6, 96.8, 0.8], [88.6, 95.3, 0.8], [91.0, 99.0, 1.0], [90.0, 108.0, 1.0], [87.0, 113.0, 1.0], [83.0, 113.0, 1.0], [82.0, 106.0, 1.0], [81.0, 103.0, 1.0], [80.0, 108.0, 1.0], [78.0, 107.0, 1.0], [78.0, 99.5, 1.0]],
    ),
    (LeftThigh, RightThigh, &[[49.0, 110.0, 1.0], [55.0, 104.0, 1.0], [68.0, 100.0, 1.0], [70.0, 108.0, 1.0], [70.0, 124.0, 6.0], [68.0, 144.0, 1.0], [56.0, 145.0, 1.0], [54.0, 137.0, 1.0], [52.0, 129.0, 1.0]]),
    (LeftCalf, RightCalf, &[[56.0, 147.0, 1.0], [68.0, 146.0, 1.0], [71.0, 157.0, 4.0], [69.0, 178.0, 1.0], [69.7, 186.0, 0.8], [58.9, 186.0, 0.8], [58.0, 178.0, 1.0], [55.0, 163.0, 5.0]]),
    (LeftFoot, RightFoot, &[[58.7, 188.0, 0.8], [69.9, 188.0, 0.8], [75.0, 194.0, 1.5], [75.0, 199.0, 1.0], [59.0, 199.0, 1.0], [58.0, 194.0, 1.0]]),
];

fn mirrored(o: Outline) -> Vec<[f32; 3]> {
    o.iter().map(|c| [FIELD[0] - c[0], c[1], c[2]]).collect()
}

fn outlines() -> &'static [(Zone, Vec<[f32; 3]>)] {
    static ALL: std::sync::OnceLock<Vec<(Zone, Vec<[f32; 3]>)>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let sides = LEFT.iter().flat_map(|(l, r, o)| [(*l, o.to_vec()), (*r, mirrored(o))]);
        MIDDLE.iter().map(|(z, o)| (*z, o.to_vec())).chain(sides).collect()
    })
}

/// What landed where, for one of the two in a fight.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Landed {
    pub hits: u32,
    pub lost: u32,
}

/// What is to be seen on a body: each part with its hits, by its place in `Zone`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Marks {
    pub parts: [Landed; 17],
    /// Where the hit landed that put an end to it.
    pub fatal: Option<Zone>,
}

impl Marks {
    pub fn of(&self, z: Zone) -> Landed {
        self.parts[z as usize]
    }

    /// The parts that were hit, from the top down.
    pub fn there(&self) -> Vec<(Zone, Landed)> {
        ZONES.iter().map(|z| (z.0, self.of(z.0))).filter(|z| z.1.hits > 0).collect()
    }
}

/// Draws a body so high, its corner at a place. `shade` makes a part the stronger the more it
/// was hit; `over` is the part the pointer is on.
pub fn draw(c: &mut Ink, pal: &Pal, marks: &Marks, [x, y]: [f32; 2], high: f32, tint: Colour, shade: bool, over: Option<Zone>) {
    let zoom = high / FIELD[1];
    for (zone, outline) in outlines() {
        let hit = marks.of(*zone);
        let mut colour = match () {
            _ if hit.hits == 0 => pal.whole,
            _ if shade => mix(pal.whole, tint, 0.35 + 0.65 * (hit.lost as f32 / 90.0).min(1.0)),
            _ => tint,
        };
        if marks.fatal == Some(*zone) {
            colour = mix(colour, pal.text, 0.55);
        }
        if over == Some(*zone) {
            colour = mix(colour, pal.text, 0.35);
        }
        c.shape(outline, x, y, zoom, colour);
    }
    // Large enough to tell, the last hit has a mark of its own, for those who can't see it by
    // its colour.
    if let Some(z) = marks.fatal.filter(|_| high >= 70.0) {
        let [mx, my] = middle(z);
        let (mx, my) = (x + mx * zoom, y + my * zoom);
        for (dx, dy) in [(1.0, 1.0), (1.0, -1.0)] {
            c.stroke(&[[mx - dx * 2.0, my - dy * 2.0], [mx + dx * 2.0, my + dy * 2.0]], 1.4, pal.panel);
        }
    }
}

/// The middle of a part, on the body's own field.
pub fn middle(z: Zone) -> [f32; 2] {
    let Some((_, o)) = outlines().iter().find(|o| o.0 == z) else { return [48.0, 100.0] };
    let end = |k: usize, f: fn(f32, f32) -> f32| o.iter().map(|c| c[k]).fold(o[0][k], f);
    [(end(0, f32::min) + end(0, f32::max)) / 2.0, (end(1, f32::min) + end(1, f32::max)) / 2.0]
}

/// The part at a place on a body so high; the seams between two count to the nearer.
#[cfg(test)]
pub fn zone_at(high: f32, [x, y]: [f32; 2]) -> Option<Zone> {
    let zoom = high / FIELD[1];
    let p = [x / zoom, y / zoom];
    if p[0] < 0.0 || p[1] < 0.0 || p[0] > FIELD[0] || p[1] > FIELD[1] {
        return None;
    }
    let far = |o: &[[f32; 3]]| {
        let (mut inside, mut least) = (false, f32::MAX);
        for (n, a) in o.iter().enumerate() {
            let b = o[(n + 1) % o.len()];
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let along = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
            least = least.min((p[0] - a[0] - dx * along).hypot(p[1] - a[1] - dy * along));
        }
        if inside { 0.0 } else { least }
    };
    // A small body's parts are thin: about two dots beside one still is that one.
    let near = 2.0 / zoom;
    outlines().iter().map(|(z, o)| (*z, far(o))).filter(|z| z.1 <= near.min(5.0)).min_by(|a, b| a.1.total_cmp(&b.1)).map(|z| z.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_is_found_at_its_middle_on_its_own_side() {
        assert_eq!(outlines().len(), 17);
        for (z, _, _, raw) in ZONES {
            assert_eq!(Zone::of(raw), Some(z));
            let [x, y] = middle(z);
            for high in [42.0, 90.0, 200.0] {
                let zoom = high / FIELD[1];
                assert_eq!(zone_at(high, [x * zoom, y * zoom]), Some(z), "{z:?} at {high}");
            }
            // His left is on the viewer's right.
            if raw.starts_with("left") {
                assert!(x > 48.0, "{raw}");
            } else if raw.starts_with("right") {
                assert!(x < 48.0, "{raw}");
            }
        }
        assert_eq!((Zone::of("clothing"), Zone::of("invalid"), zone_at(90.0, [1.0, 1.0]), zone_at(90.0, [-4.0, 20.0])), (None, None, None, None));
    }

    #[test]
    fn only_what_was_hit_is_coloured() {
        let pal = Pal::of(&Default::default(), super::super::cfg::Which::Report);
        let mut marks = Marks::default();
        marks.parts[LeftHand as usize] = Landed { hits: 2, lost: 40 };
        for scale in [1.0, 1.5, 3.0] {
            let mut c = Ink::new(120.0, 210.0, scale);
            draw(&mut c, &pal, &marks, [0.0, 0.0], 200.0, [255, 0, 0], false, None);
            for (z, ..) in ZONES {
                let [x, y] = middle(z);
                let d = c.at((x * scale) as i32, (y * scale) as i32);
                let red = d[0] > 0.9 && d[1] < 0.1;
                // The middle of a hand is between its thumb and its fingers.
                assert!(red == (z == LeftHand), "{z:?} {d:?}");
            }
        }
    }
}

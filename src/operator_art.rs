//! The operators' own icons, built in: one small PNG each, under the name stats.cc gives the
//! operator. The art is Ubisoft's, from Rainbow Six Siege.

macro_rules! art {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../assets/operators/", $name, ".png")) as &[u8])),*]
    };
}

/// Every operator that has an icon, by name.
pub static ART: &[(&str, &[u8])] = art![
    "ace",
    "alibi",
    "amaru",
    "aruni",
    "ash",
    "azami",
    "bandit",
    "blackbeard",
    "blitz",
    "brava",
    "buck",
    "capitao",
    "castle",
    "caveira",
    "clash",
    "deimos",
    "denari",
    "doc",
    "dokkaebi",
    "echo",
    "ela",
    "fenrir",
    "finka",
    "flores",
    "frost",
    "fuze",
    "glaz",
    "goyo",
    "gridlock",
    "grim",
    "hibana",
    "iana",
    "iq",
    "jackal",
    "jager",
    "kaid",
    "kali",
    "kapkan",
    "lesion",
    "lion",
    "maestro",
    "maverick",
    "melusi",
    "mira",
    "montagne",
    "mozzie",
    "mute",
    "nokk",
    "nomad",
    "noor",
    "oryx",
    "osa",
    "pulse",
    "ram",
    "rauora",
    "rook",
    "sens",
    "sentry",
    "skopos",
    "sledge",
    "smoke",
    "solid-snake",
    "solis",
    "striker",
    "tachanka",
    "thatcher",
    "thermite",
    "thorn",
    "thunderbird",
    "tubarao",
    "twitch",
    "valkyrie",
    "vigil",
    "wamai",
    "warden",
    "ying",
    "zero",
    "zofia",
];

/// An operator's icon as a PNG, with the name it is kept under.
pub fn art(slug: &str) -> Option<(&'static str, &'static [u8])> {
    ART.iter().find(|a| a.0 == slug).copied()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_icon_is_a_square_png() {
        assert_eq!(super::ART.len(), 78);
        for (name, png) in super::ART {
            let art = crate::toast::Art::of(png).unwrap_or_else(|| panic!("{name} is not a picture"));
            assert!(art.side >= 64, "{name}");
        }
        assert!(super::art("solid-snake").is_some() && super::art("recruit").is_none());
    }
}

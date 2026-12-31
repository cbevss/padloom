//! Siege's guns from the side, in white, built in: one small PNG each, under the gun's name. The
//! art is Ubisoft's, from the operators' pages of its Siege site (`examples/gun_art.rs`).

macro_rules! art {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../assets/guns/", $name, ".png")) as &[u8])),*]
    };
}

/// Every gun that has a picture, by name.
pub static ART: &[(&str, &[u8])] = art![
    "1911-tacops",
    "416-c-carbine",
    "417",
    "44-mag-semi-auto",
    "44-vendetta",
    "5-7-usg",
    "552-commando",
    "556xi",
    "6p41",
    "9mm-c1",
    "9x19vsn",
    "acs12",
    "ak-12",
    "ak-74m",
    "alda-5-56",
    "ar-15-50",
    "ar33",
    "arx200",
    "aug-a2",
    "aug-a3",
    "bailiff-410",
    "bearing-9",
    "bosg-12-2",
    "c75-auto",
    "c7e",
    "c8-sfw",
    "camrs",
    "commando-9",
    "csrx-300",
    "d-50",
    "dp27",
    "f2",
    "f90",
    "fmg-9",
    "fo-12",
    "g36c",
    "g8a1",
    "glaive-12",
    "gonne-6",
    "gsh-18",
    "ita12l",
    "ita12s",
    "k1a",
    "keratos-357",
    "l85a2",
    "lfp586",
    "lmg-e",
    "luison",
    "m1014",
    "m12",
    "m249",
    "m249-saw",
    "m4",
    "m45-meusoc",
    "m590a1",
    "m762",
    "m870",
    "mbz-19",
    "mk-14-ebr",
    "mk1-9mm",
    "mk17-cqb",
    "mp5",
    "mp5k",
    "mp5sd",
    "mp7",
    "mpx",
    "mx4-storm",
    "ots-03",
    "p-10c",
    "p10-roni",
    "p12",
    "p226-mk-25",
    "p229",
    "p9",
    "p90",
    "para-308",
    "pcx-33",
    "pdw9",
    "pmm",
    "pmr90a2",
    "pof9",
    "prb92",
    "q-929",
    "r4-c",
    "reaper-mk2",
    "rg15",
    "sasg-12",
    "sc3000k",
    "scorpion-evo-3-a1",
    "sdp-9mm",
    "sg-cqb",
    "six12",
    "six12-sd",
    "smg-11",
    "smg-12",
    "spas-12",
    "spas-15",
    "spear-308",
    "spsmg9",
    "sr-25",
    "super-90",
    "super-shorty",
    "supernova",
    "t-5-smg",
    "t-95-lsw",
    "tacit-45",
    "tcsg12",
    "type-89",
    "ump45",
    "usp40",
    "uzk50gi",
    "v308",
    "vector-45-acp",
    "xk23",
];

/// A gun's picture as a PNG, with the name it is kept under. However the name is written:
/// "POF-9" and "POF9", "SPEAR .308" and "Spear .308" are the same gun.
pub fn art(gun: &str) -> Option<(&'static str, &'static [u8])> {
    fn bare(name: &str) -> impl Iterator<Item = char> {
        name.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase())
    }
    ART.iter().find(|a| bare(a.0).eq(bare(gun))).copied()
}

/// How wide and how high a picture is, out of its first bytes.
pub fn size(png: &[u8]) -> [u32; 2] {
    [16, 20].map(|at| png.get(at..at + 4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]])))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every gun as the game's log writes it, from a week of matches, and the few on Ubisoft's
    /// pages nobody had with them.
    const WRITTEN: [&str; 114] = [
        ".44 Mag Semi-Auto", ".44 Vendetta", "1911 TACOPS", "416-C CARBINE", "417", "5.7 USG", "552 COMMANDO",
        "556XI", "6P41", "9mm C1", "9x19VSN", "ACS12", "AK-12", "AK-74M", "ALDA 5.56", "AR-15.50", "AR33", "ARX200",
        "AUG A2", "AUG A3", "BEARING 9", "BOSG.12.2", "Bailiff 410", "C75 Auto", "C7E", "C8-SFW", "CAMRS",
        "COMMANDO 9", "CSRX 300", "D-50", "DP27", "F2", "F90", "FMG-9", "FO-12", "G36C", "G8A1", "GONNE-6", "GSH-18",
        "Glaive-12", "ITA12L", "ITA12S", "K1A", "KERATOS .357", "L85A2", "LFP586", "LMG-E", "M1014", "M12", "M249",
        "M249 SAW", "M4", "M45 MEUSOC", "M590A1", "M762", "M870", "MBZ-19", "MK1 9mm", "MP5", "MP5K", "MP5SD", "MP7",
        "MPX", "Mk 14 EBR", "Mx4 Storm", "OTs-03", "P-10C", "P10 RONI", "P12", "P226 MK 25", "P229", "P9", "P90",
        "PARA-308", "PCX-33", "PDW9", "PMM", "PMR90A2", "POF-9", "PRB92", "Q-929", "R4-C", "RG15", "Reaper MK2",
        "SASG-12", "SC3000K", "SCORPION EVO 3 A1", "SDP 9mm", "SG-CQB", "SIX12", "SIX12 SD", "SMG-11", "SMG-12",
        "SPAS-12", "SPAS-15", "SPEAR .308", "SUPER SHORTY", "SUPERNOVA", "T-5 SMG", "T-95 LSW", "TACIT .45",
        "TCSG12", "TYPE-89", "UMP45", "USP40", "UZK50GI", "V308", "VECTOR .45 ACP", "Luison", "Mk17 CQB", "SPSMG9",
        "SR-25", "Super 90", "XK23",
    ];

    #[test]
    fn every_gun_has_a_picture_of_its_own() {
        let found: std::collections::BTreeSet<&str> = WRITTEN.iter().map(|g| art(g).unwrap_or_else(|| panic!("{g} has no picture")).0).collect();
        assert_eq!((found.len(), ART.len()), (114, 114));
        let pictures: std::collections::HashSet<&[u8]> = ART.iter().map(|a| a.1).collect();
        assert_eq!(pictures.len(), 114, "two guns share a picture");
        for (name, png) in ART {
            let picture = image::load_from_memory(png).unwrap_or_else(|e| panic!("{name}: {e}")).to_luma_alpha8();
            assert_eq!(size(png), [picture.width(), picture.height()], "{name}");
            // Seen from the side; only the Reaper is about as high, with its long magazine.
            assert!((picture.width() > picture.height() || *name == "reaper-mk2") && picture.height() > 30, "{name}");
            assert!(picture.pixels().all(|p| p.0[0] == 255) && picture.pixels().any(|p| p.0[1] == 255), "{name} is not white");
        }
    }

    #[test]
    fn a_name_finds_its_gun_and_no_other() {
        let of = |name: &str| art(name).map(|a| a.0);
        assert_eq!((of("POF-9"), of("POF9")), (Some("pof9"), Some("pof9")));
        assert_eq!((of("MP5"), of("MP5K"), of("MP5SD")), (Some("mp5"), Some("mp5k"), Some("mp5sd")));
        assert_eq!((of("SIX12"), of("SIX12 SD"), of("M249"), of("M249 SAW")), (Some("six12"), Some("six12-sd"), Some("m249"), Some("m249-saw")));
        assert_eq!((of("417"), of("416-C Carbine"), of("P-10C"), of("P10 RONI")), (Some("417"), Some("416-c-carbine"), Some("p-10c"), Some("p10-roni")));
        for other in ["", "Melee", "Nitro Cell", "Headshot", "Ballistic Shield", "P10", "MP"] {
            assert_eq!(of(other), None, "{other}");
        }
    }
}

//! Padloom's display lettering: DIN, the letterform of machine labels and road signs, a little
//! narrow and set heavy. Windows has it as Bahnschrift, one file that holds every weight and
//! width. The window's text drawing can only use a font as it comes out of the file, so the
//! weight and width wanted are cut from it here into a plain font, in memory, each time the
//! app starts. Without the file the app's own semibold stands in.

use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};

/// One outline as its closed loops of points; `true` marks a point on the curve.
#[derive(Default)]
struct Loops {
    done: Vec<Vec<(i16, i16, bool)>>,
    open: Vec<(i16, i16, bool)>,
}

fn unit(v: f32) -> i16 {
    v.round().clamp(-32768.0, 32767.0) as i16
}

impl OutlineBuilder for Loops {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.open.push((unit(x), unit(y), true));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.open.push((unit(x), unit(y), true));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.open.push((unit(x1), unit(y1), false));
        self.open.push((unit(x), unit(y), true));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        // These files hold no curves of this kind; one through the middle would do if they did.
        self.quad_to((x1 + x2) / 2.0, (y1 + y2) / 2.0, x, y);
    }
    fn close(&mut self) {
        let mut points = std::mem::take(&mut self.open);
        // The last point is the first again.
        if points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        if points.len() > 1 {
            self.done.push(points);
        }
    }
}

struct Bytes(Vec<u8>);

impl Bytes {
    fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn i16(&mut self, v: i16) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
}

/// A plain font holding the letters, figures and marks of `file` at one weight and width, with
/// every figure given the same room when `even` is asked for. None when the file isn't a font
/// that can be cut that way.
pub fn cut(file: &[u8], weight: f32, width: f32, even: bool) -> Option<Vec<u8>> {
    let mut face = Face::parse(file, 0).ok()?;
    face.set_variation(Tag::from_bytes(b"wght"), weight)?;
    face.set_variation(Tag::from_bytes(b"wdth"), width)?;

    // Every character up to the arrows and shapes, each with the glyph that draws it.
    let mut wanted = std::collections::BTreeMap::<u32, GlyphId>::new();
    for table in face.tables().cmap?.subtables.into_iter().filter(|t| t.is_unicode()) {
        table.codepoints(|c| {
            if c < 0x2600 {
                if let Some(g) = table.glyph_index(c) {
                    wanted.entry(c).or_insert(g);
                }
            }
        });
    }
    if !wanted.contains_key(&('A' as u32)) {
        return None;
    }
    let mut glyphs = vec![GlyphId(0)];
    let mut place = std::collections::HashMap::from([(GlyphId(0), 0u16)]);
    for g in wanted.values() {
        if !place.contains_key(g) {
            place.insert(*g, glyphs.len() as u16);
            glyphs.push(*g);
        }
    }

    let digits: Vec<GlyphId> = if even { ('0'..='9').filter_map(|c| wanted.get(&(c as u32)).copied()).collect() } else { Vec::new() };
    let room = digits.iter().filter_map(|g| face.glyph_hor_advance(*g)).max().unwrap_or(0);

    let (mut glyf, mut loca, mut hmtx) = (Bytes(Vec::new()), Bytes(Vec::new()), Bytes(Vec::new()));
    let (mut lo, mut hi, mut widest) = ((0i16, 0i16), (0i16, 0i16), 0u16);
    for g in &glyphs {
        loca.u32(glyf.0.len() as u32);
        let mut loops = Loops::default();
        face.outline_glyph(*g, &mut loops);
        loops.close();
        let mut advance = face.glyph_hor_advance(*g).unwrap_or(0);
        if digits.contains(g) {
            // Set in the middle of the room the widest figure takes.
            let shift = ((room - advance) / 2) as i16;
            loops.done.iter_mut().flatten().for_each(|p| p.0 += shift);
            advance = room;
        }
        widest = widest.max(advance);
        let points: Vec<(i16, i16, bool)> = loops.done.iter().flatten().copied().collect();
        let (min_x, max_x) = (points.iter().map(|p| p.0).min().unwrap_or(0), points.iter().map(|p| p.0).max().unwrap_or(0));
        let (min_y, max_y) = (points.iter().map(|p| p.1).min().unwrap_or(0), points.iter().map(|p| p.1).max().unwrap_or(0));
        hmtx.u16(advance).i16(min_x);
        if points.is_empty() {
            continue;
        }
        (lo, hi) = ((lo.0.min(min_x), lo.1.min(min_y)), (hi.0.max(max_x), hi.1.max(max_y)));
        glyf.i16(loops.done.len() as i16).i16(min_x).i16(min_y).i16(max_x).i16(max_y);
        let mut end = 0u16;
        for l in &loops.done {
            end += l.len() as u16;
            glyf.u16(end - 1);
        }
        glyf.u16(0);
        glyf.0.extend(points.iter().map(|p| p.2 as u8));
        for axis in 0..2 {
            let mut at = 0i16;
            for p in &points {
                let v = if axis == 0 { p.0 } else { p.1 };
                glyf.i16(v.wrapping_sub(at));
                at = v;
            }
        }
        while glyf.0.len() % 4 != 0 {
            glyf.0.push(0);
        }
    }
    loca.u32(glyf.0.len() as u32);

    let mut cmap = Bytes(Vec::new());
    cmap.u16(0).u16(1).u16(3).u16(10).u32(12);
    cmap.u16(12).u16(0).u32(16 + 12 * wanted.len() as u32).u32(0).u32(wanted.len() as u32);
    for (c, g) in &wanted {
        cmap.u32(*c).u32(*c).u32(place[g] as u32);
    }

    let mut head = Bytes(Vec::new());
    head.u32(0x0001_0000).u32(0x0001_0000).u32(0).u32(0x5F0F_3CF5).u16(0).u16(face.units_per_em());
    head.u32(0).u32(0).u32(0).u32(0);
    head.i16(lo.0).i16(lo.1).i16(hi.0).i16(hi.1).u16(0).u16(6).i16(2).i16(1).i16(0);
    let mut hhea = Bytes(Vec::new());
    hhea.u32(0x0001_0000).i16(face.ascender()).i16(face.descender()).i16(face.line_gap()).u16(widest).i16(lo.0).i16(0).i16(hi.0).i16(1).i16(0).i16(0);
    hhea.i16(0).i16(0).i16(0).i16(0).i16(0).u16(glyphs.len() as u16);
    let mut maxp = Bytes(Vec::new());
    maxp.u32(0x0001_0000).u16(glyphs.len() as u16);
    for _ in 0..13 {
        maxp.u16(0);
    }

    // The tables one after another, behind a list of where each is, in the order of their names.
    let tables: [(&[u8; 4], Vec<u8>); 7] = [(b"cmap", cmap.0), (b"glyf", glyf.0), (b"head", head.0), (b"hhea", hhea.0), (b"hmtx", hmtx.0), (b"loca", loca.0), (b"maxp", maxp.0)];
    let mut out = Bytes(Vec::new());
    out.u32(0x0001_0000).u16(tables.len() as u16).u16(64).u16(2).u16(48);
    let mut at = 12 + 16 * tables.len();
    for (name, table) in &tables {
        out.0.extend_from_slice(*name);
        out.u32(0).u32(at as u32).u32(table.len() as u32);
        at += table.len().next_multiple_of(4);
    }
    for (_, table) in &tables {
        out.0.extend_from_slice(table);
        while out.0.len() % 4 != 0 {
            out.0.push(0);
        }
    }
    Some(out.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::{Font, FontRef, ScaleFont};

    #[test]
    fn a_cut_font_reads_as_one_and_is_as_wide_as_asked() {
        // Every Windows from 10 on has the file; a build machine without it has nothing to check.
        let Some(file) = std::env::var_os("WINDIR").and_then(|w| std::fs::read(std::path::Path::new(&w).join("Fonts/bahnschrift.ttf")).ok()) else { return };
        let (narrow, wide) = (cut(&file, 600.0, 75.0, true).unwrap(), cut(&file, 600.0, 100.0, true).unwrap());
        let (narrow, wide) = (FontRef::try_from_slice(&narrow).unwrap(), FontRef::try_from_slice(&wide).unwrap());
        let long = |f: &FontRef, text: &str| text.chars().map(|c| f.as_scaled(100.0).h_advance(f.glyph_id(c))).sum::<f32>();
        assert!(long(&narrow, "Rainbow Six 0123456789") < long(&wide, "Rainbow Six 0123456789") * 0.95);
        // Letters are drawn, a space isn't, and figures all take the same room.
        for f in [&narrow, &wide] {
            assert!(f.outline(f.glyph_id('R')).is_some_and(|o| !o.curves.is_empty()));
            assert!(f.outline(f.glyph_id(' ')).is_none_or(|o| o.curves.is_empty()));
            assert_ne!(f.glyph_id('\u{0416}').0, 0, "Russian letters");
            let one = f.as_scaled(100.0).h_advance(f.glyph_id('1'));
            assert!("0123456789".chars().all(|c| (f.as_scaled(100.0).h_advance(f.glyph_id(c)) - one).abs() < 0.5));
        }
    }

    #[test]
    fn something_that_is_no_font_is_left_alone() {
        assert!(cut(b"not a font", 600.0, 85.0, false).is_none());
    }
}

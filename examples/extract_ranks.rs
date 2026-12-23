//! Cuts the Siege rank icons out of the four reference sheets, each onto its own clear PNG.
//!
//!     cargo run --example extract_ranks -- <sheets folder> <assets/ranks> <preview folder>
//!
//! The sheets folder holds R6-Ranked-1.0.jpg, R6-Ranked-2.0.jpg, R6-Ranked-3.0-Launch.jpg and
//! R6-Y11S4-Ranks.jpg. Nothing is drawn or made up here: every dot of an icon comes from its
//! sheet. The sheet's own background is taken away by filling inwards from the edge of each
//! icon's cell, so dark parts inside a badge stay.

use image::{Rgb, RgbImage, Rgba, RgbaImage};
use std::collections::VecDeque;
use std::path::Path;

const TIERS: [&str; 8] = ["copper", "bronze", "silver", "gold", "platinum", "emerald", "diamond", "champion"];

struct Sheet {
    file: &'static str,
    /// Each row of the grid: its tier and its divisions, left to right.
    rows: Vec<(&'static str, Vec<u8>)>,
    /// The bottom strip: what each run of marks across it is, icons named and words not.
    bottom: Vec<Option<&'static str>>,
    /// How far a dot may be from the background and still count as background showing through:
    /// small for the flat old badges, larger for the new ones with their soft shadow.
    soft: f32,
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn at(img: &RgbImage, x: u32, y: u32) -> [f32; 3] {
    let p = img.get_pixel(x, y).0;
    [p[0] as f32, p[1] as f32, p[2] as f32]
}

/// A dot that is plainly drawn on: bright, or strongly coloured.
fn ink(p: [f32; 3]) -> bool {
    let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
    hi > 95.0 || hi - lo > 55.0
}

/// Stretches of a profile that have marks, joined across gaps no longer than `gap`.
fn runs(profile: &[u32], least: u32, gap: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, n) in profile.iter().enumerate() {
        if *n < least {
            continue;
        }
        match out.last_mut() {
            Some(last) if i - last.1 <= gap + 1 => last.1 = i,
            _ => out.push((i, i)),
        }
    }
    out
}

struct Icon {
    name: String,
    /// The cut-out, the size of its cell, and the box its solid part fills.
    art: RgbaImage,
    solid: (u32, u32, u32, u32),
    notes: Vec<String>,
}

/// Cuts one icon out of its cell.
fn cut(img: &RgbImage, name: &str, (x0, y0, x1, y1): (u32, u32, u32, u32), soft: f32) -> Icon {
    const NOISE: f32 = 10.0;
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let px = |x: usize, y: usize| at(img, x0 + x as u32, y0 + y as u32);
    // The background here: the middle value of the cell's edge.
    let mut edge: Vec<[f32; 3]> = Vec::new();
    for x in 0..w {
        edge.push(px(x, 0));
        edge.push(px(x, h - 1));
    }
    for y in 0..h {
        edge.push(px(0, y));
        edge.push(px(w - 1, y));
    }
    let mid = |k: usize| {
        let mut v: Vec<f32> = edge.iter().map(|p| p[k]).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    let back = [mid(0), mid(1), mid(2)];
    let far: Vec<f32> = (0..w * h).map(|i| dist(px(i % w, i / w), back)).collect();

    // Fill inwards from the edge through everything that is still mostly background.
    let mut open = vec![false; w * h];
    let mut queue = VecDeque::new();
    let start = |i: usize, open: &mut Vec<bool>, queue: &mut VecDeque<usize>| {
        if !open[i] && far[i] < soft {
            open[i] = true;
            queue.push_back(i);
        }
    };
    for x in 0..w {
        start(x, &mut open, &mut queue);
        start((h - 1) * w + x, &mut open, &mut queue);
    }
    for y in 0..h {
        start(y * w, &mut open, &mut queue);
        start(y * w + w - 1, &mut open, &mut queue);
    }
    let around = |i: usize| {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().filter_map(move |(dx, dy)| {
            let (nx, ny) = (x + dx, y + dy);
            (nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h).then(|| ny as usize * w + nx as usize)
        })
    };
    while let Some(i) = queue.pop_front() {
        for n in around(i) {
            if !open[n] && far[n] < soft {
                open[n] = true;
                queue.push_back(n);
            }
        }
    }
    // Background shut inside a badge's outline (between a frame and the banner, say) is
    // background too: any closed patch of dots that are the background's colour to within noise.
    let mut seen = open.clone();
    let mut holes = 0;
    for i in 0..w * h {
        if seen[i] || far[i] >= NOISE {
            continue;
        }
        let mut patch = vec![i];
        seen[i] = true;
        let mut k = 0;
        while k < patch.len() {
            for n in around(patch[k]) {
                if !seen[n] && far[n] < NOISE {
                    seen[n] = true;
                    patch.push(n);
                }
            }
            k += 1;
        }
        if patch.len() >= 14 {
            holes += 1;
            for p in patch {
                open[p] = true;
            }
        }
    }

    // Beside a bright outline the sheet's JPEG leaves a ring of off-colour background dots.
    // Up to four dots in from the open area, anything still near the background's colour and
    // close to something bright is that ring, and is opened as well.
    const RING: f32 = 46.0;
    let bright_near: Vec<bool> = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            (-4..=4_i32).any(|dy| (-4..=4_i32).any(|dx| {
                let (nx, ny) = (x + dx, y + dy);
                nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h && far[ny as usize * w + nx as usize] > 120.0
            }))
        })
        .collect();
    let mut ring = vec![false; w * h];
    let mut front: Vec<usize> = (0..w * h).filter(|i| open[*i]).collect();
    for _ in 0..4 {
        let mut next = Vec::new();
        for i in &front {
            for n in around(*i) {
                if !open[n] && !ring[n] && far[n] < RING && bright_near[n] {
                    ring[n] = true;
                    next.push(n);
                }
            }
        }
        front = next;
    }
    let reach = soft.max(RING);
    for i in 0..w * h {
        open[i] |= ring[i];
    }

    // How solid each dot is. Open dots fade with their distance from the background (a shadow
    // stays a shadow); the rest are solid.
    let mut alpha: Vec<f32> = (0..w * h).map(|i| if ring[i] { ((far[i] - NOISE) / (reach - NOISE)).clamp(0.0, 1.0).powi(2) } else if open[i] { ((far[i] - NOISE) / (soft - NOISE).max(1.0)).clamp(0.0, 1.0) } else { 1.0 }).collect();
    let mut colour: Vec<[f32; 3]> = (0..w * h).map(|i| px(i % w, i / w)).collect();
    // A solid dot on the rim is a blend of the badge and the background. Where it sits on the
    // line between the background and the badge's colour just inside, it is given that colour
    // and its true share; elsewhere it is left as it is.
    for i in 0..w * h {
        if open[i] {
            // An open dot shows the badge's colour thinned by the background: undo the thinning.
            if alpha[i] > 0.02 {
                for k in 0..3 {
                    colour[i][k] = (back[k] + (colour[i][k] - back[k]) / alpha[i]).clamp(0.0, 255.0);
                }
            }
            continue;
        }
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        let mut near_open = false;
        let mut inner = (far[i], colour[i]);
        for dy in -2..=2_i32 {
            for dx in -2..=2_i32 {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h {
                    continue;
                }
                let n = ny as usize * w + nx as usize;
                if open[n] {
                    near_open |= dx.abs() <= 1 && dy.abs() <= 1;
                } else if far[n] > inner.0 {
                    inner = (far[n], px(nx as usize, ny as usize));
                }
            }
        }
        if !near_open || inner.0 <= far[i] + 6.0 {
            continue;
        }
        let (p, f) = (px(x as usize, y as usize), inner.1);
        let line: f32 = (0..3).map(|k| (f[k] - back[k]).powi(2)).sum();
        let share = ((0..3).map(|k| (p[k] - back[k]) * (f[k] - back[k])).sum::<f32>() / line).clamp(0.0, 1.0);
        let off = dist(p, [0, 1, 2].map(|k| back[k] + share * (f[k] - back[k])));
        if off < 22.0 {
            alpha[i] = share;
            colour[i] = f;
        }
    }

    // Anything solid that reaches the cell's edge is not this icon (a label, a neighbour).
    let mut notes = Vec::new();
    let mut mark = vec![false; w * h];
    let mut dropped = 0;
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        if mark[i] || alpha[i] < 0.5 || !(x == 0 || y == 0 || x == w - 1 || y == h - 1) {
            continue;
        }
        let mut patch = vec![i];
        mark[i] = true;
        let mut k = 0;
        while k < patch.len() {
            for n in around(patch[k]) {
                if !mark[n] && alpha[n] >= 0.5 {
                    mark[n] = true;
                    patch.push(n);
                }
            }
            k += 1;
        }
        dropped += patch.len();
        for p in patch {
            alpha[p] = 0.0;
        }
    }
    if dropped > 0 {
        notes.push(format!("{dropped} solid dots reached the cell's edge and were left out"));
    }
    if holes > 0 {
        notes.push(format!("{holes} closed patches of background cleared"));
    }

    let mut art = RgbaImage::new(w as u32, h as u32);
    let (mut bx0, mut by0, mut bx1, mut by1) = (w as u32, h as u32, 0, 0);
    for i in 0..w * h {
        let (x, y) = ((i % w) as u32, (i / w) as u32);
        let a = (alpha[i] * 255.0).round() as u8;
        art.put_pixel(x, y, Rgba([colour[i][0].round() as u8, colour[i][1].round() as u8, colour[i][2].round() as u8, a]));
        if a > 200 {
            (bx0, by0, bx1, by1) = (bx0.min(x), by0.min(y), bx1.max(x + 1), by1.max(y + 1));
        }
    }
    Icon { name: name.to_string(), art, solid: (bx0, by0, bx1, by1), notes }
}

/// Finds every icon on a sheet and cuts it out.
fn read(dir: &Path, sheet: &Sheet) -> Vec<Icon> {
    let img = image::open(dir.join(sheet.file)).unwrap_or_else(|e| panic!("{}: {e}", sheet.file)).to_rgb8();
    let (w, h) = img.dimensions();
    // The grid sits between the coloured bar down the left and the right margin.
    let (left, right) = ((w as f32 * 0.052) as u32, (w as f32 * 0.975) as u32);
    let rows: Vec<u32> = (0..h).map(|y| (left..right).filter(|x| ink(at(&img, *x, y))).count() as u32).collect();
    let all = runs(&rows, 3, 8);
    // Icon rows are the tall runs below the heading; the short ones are labels and rules.
    let tall: Vec<usize> = (0..all.len()).filter(|i| all[*i].0 as f32 > h as f32 * 0.055 && all[*i].1 - all[*i].0 >= 60).collect();
    assert_eq!(tall.len(), sheet.rows.len() + 1, "{}: rows found {:?}", sheet.file, tall.iter().map(|i| all[*i]).collect::<Vec<_>>());
    let mut out = Vec::new();
    for (n, i) in tall.iter().enumerate() {
        let (top, bottom) = all[*i];
        let last = n == sheet.rows.len();
        let cols: Vec<u32> = (left..right).map(|x| (top..=bottom).filter(|y| ink(at(&img, x, *y as u32))).count() as u32).collect();
        let found = runs(&cols, 2, if last { 18 } else { 10 });
        let names: Vec<Option<String>> = if last { sheet.bottom.iter().map(|n| n.map(str::to_string)).collect() } else { sheet.rows[n].1.iter().map(|d| Some(format!("{}-{d}", sheet.rows[n].0))).collect() };
        assert_eq!(found.len(), names.len(), "{}: row {n} has runs {found:?}", sheet.file);
        // A cell reaches out from the marks by a margin, but never more than half-way to the
        // next thing: the row above, the label below, the icon beside.
        let above = if *i > 0 { top - all[*i - 1].1 } else { top };
        let below = if *i + 1 < all.len() { all[*i + 1].0 - bottom } else { h as usize - bottom };
        let (up, down) = (30.min(above / 2), 30.min(below / 2));
        for (k, name) in names.iter().enumerate() {
            let Some(name) = name else { continue };
            let (a, b) = found[k];
            let before = if k > 0 { a - found[k - 1].1 } else { a + left as usize - (w as f32 * 0.04) as usize };
            let after = if k + 1 < found.len() { found[k + 1].0 - b } else { 60 };
            let cell = ((left as usize + a - 30.min(before / 2)) as u32, (top - up) as u32, ((left as usize + b + 30.min(after / 2)).min(w as usize - 1)) as u32, ((bottom + down).min(h as usize - 1)) as u32);
            out.push(cut(&img, name, cell, sheet.soft));
        }
    }
    out
}

/// Sets an icon in the middle of a square canvas, by the middle of its solid part.
fn frame(icon: &Icon, side: u32) -> RgbaImage {
    let mut out = RgbaImage::new(side, side);
    let (x0, y0, x1, y1) = icon.solid;
    let (ox, oy) = (side as i32 / 2 - (x0 + x1) as i32 / 2, side as i32 / 2 - (y0 + y1) as i32 / 2);
    for (x, y, p) in icon.art.enumerate_pixels() {
        let (tx, ty) = (x as i32 + ox, y as i32 + oy);
        if tx >= 0 && ty >= 0 && (tx as u32) < side && (ty as u32) < side {
            out.put_pixel(tx as u32, ty as u32, *p);
        }
    }
    out
}

fn largest(icons: &[Icon]) -> u32 {
    icons.iter().map(|i| (i.solid.2 - i.solid.0).max(i.solid.3 - i.solid.1)).max().unwrap_or(0)
}

/// Every icon over white, black, dark grey and a checkerboard, to look over.
fn preview(path: &Path, icons: &[(String, RgbaImage)]) {
    let side = icons.iter().map(|i| i.1.width()).max().unwrap_or(1) + 8;
    let per_row = 10;
    let lines = icons.len().div_ceil(per_row) as u32;
    let mut out = RgbImage::new(side * per_row as u32, side * lines * 4);
    for band in 0..4 {
        for (n, (_, art)) in icons.iter().enumerate() {
            let (cx, cy) = ((n % per_row) as u32 * side, band * lines * side + (n / per_row) as u32 * side);
            for y in 0..side {
                for x in 0..side {
                    let under = match band {
                        0 => [255.0; 3],
                        1 => [0.0; 3],
                        2 => [48.0; 3],
                        _ => if (x / 8 + y / 8) % 2 == 0 { [205.0; 3] } else { [150.0; 3] },
                    };
                    let (ax, ay) = (x as i32 - (side - art.width()) as i32 / 2, y as i32 - (side - art.height()) as i32 / 2);
                    let p = if ax >= 0 && ay >= 0 && (ax as u32) < art.width() && (ay as u32) < art.height() { art.get_pixel(ax as u32, ay as u32).0 } else { [0; 4] };
                    let a = p[3] as f32 / 255.0;
                    out.put_pixel(cx + x, cy + y, Rgb([0, 1, 2].map(|k| (under[k] + (p[k] as f32 - under[k]) * a).round() as u8)));
                }
            }
        }
    }
    out.save(path).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (sheets, assets, previews) = (Path::new(&args[1]), Path::new(&args[2]), Path::new(&args[3]));
    let five = || vec![5, 4, 3, 2, 1];
    let three = || vec![3, 2, 1];
    let grid = |tiers: &[&'static str]| tiers.iter().map(|t| (*t, five())).collect::<Vec<_>>();
    let one = Sheet { file: "R6-Ranked-1.0.jpg", rows: vec![("copper", five()), ("bronze", five()), ("silver", five()), ("gold", three()), ("platinum", three()), ("diamond", three())], bottom: vec![Some("unranked"), None, Some("champion"), None], soft: 16.0 };
    let two = Sheet { file: "R6-Ranked-2.0.jpg", rows: grid(&TIERS[..7]), bottom: vec![Some("unranked"), None, Some("champion"), None], soft: 16.0 };
    let three_launch = Sheet { file: "R6-Ranked-3.0-Launch.jpg", rows: grid(&TIERS), bottom: vec![Some("unranked"), None, None], soft: 38.0 };
    let four = Sheet { file: "R6-Y11S4-Ranks.jpg", rows: grid(&TIERS), bottom: vec![Some("unranked"), None, Some("legend"), None], soft: 38.0 };

    let (first, second, launch, now) = (read(sheets, &one), read(sheets, &two), read(sheets, &three_launch), read(sheets, &four));
    let mut manifest = Vec::new();
    let mut shown: Vec<(String, RgbaImage)> = Vec::new();
    let mut save = |folder: &str, icon: &Icon, side: u32, from: &str, shown: &mut Vec<(String, RgbaImage)>| {
        let art = frame(icon, side);
        let file = format!("{folder}/{}.png", icon.name);
        std::fs::create_dir_all(assets.join(folder)).unwrap();
        art.save(assets.join(&file)).unwrap();
        for note in &icon.notes {
            println!("{file}: {note}");
        }
        manifest.push(format!("    {{ \"id\": \"{folder}/{}\", \"file\": \"{file}\", \"source\": \"{from}\", \"size\": {side} }}", icon.name));
        shown.push((file, art));
    };

    // The old badges: sheet 1 is drawn a little larger, so its icons are used where it has
    // them, and sheet 2 gives the divisions only it has. Each keeps its own sheet's scale; the
    // canvases are in the same proportion, so the two sets sit alike when shown at one size.
    let tall = |icons: &[Icon]| icons.iter().find(|i| i.name == "champion").map(|i| (i.solid.3 - i.solid.1) as f32).unwrap();
    let side_two = largest(&second) + 12;
    let side_one = ((side_two as f32 * tall(&first) / tall(&second)).round() as u32).max(largest(&first) + 8);
    for icon in &first {
        save("legacy", icon, side_one, one.file, &mut shown);
    }
    for icon in second.iter().filter(|i| !first.iter().any(|f| f.name == i.name)) {
        save("legacy", icon, side_two, two.file, &mut shown);
    }
    // The new badges are the same on the launch sheet and the current one: said here, in numbers.
    let side_new = largest(&now) + 16;
    let mut apart = 0.0_f64;
    for icon in &launch {
        let twin = now.iter().find(|n| n.name == icon.name).unwrap();
        let (a, b) = (frame(icon, side_new), frame(twin, side_new));
        let this = a.pixels().zip(b.pixels()).map(|(p, q)| (0..4).map(|k| (p.0[k] as f64 - q.0[k] as f64).abs()).sum::<f64>()).sum::<f64>() / (side_new * side_new * 4) as f64;
        if this > 3.0 {
            println!("  {} differs by {this:.1}: solid box {:?} against {:?}", icon.name, icon.solid, twin.solid);
        }
        apart = apart.max(a.pixels().zip(b.pixels()).map(|(p, q)| (0..4).map(|k| (p.0[k] as f64 - q.0[k] as f64).abs()).sum::<f64>()).sum::<f64>() / (side_new * side_new * 4) as f64);
    }
    println!("launch sheet against current sheet: the least alike pair differs by {apart:.2} of 255 a dot");
    for icon in now.iter().filter(|i| i.name != "legend") {
        save("ranked-3", icon, side_new, four.file, &mut shown);
    }
    let legend = now.iter().find(|i| i.name == "legend").unwrap();
    save("legend", legend, side_new.max(largest(std::slice::from_ref(legend)) + 16), four.file, &mut shown);

    std::fs::write(assets.join("manifest.json"), format!("{{\n  \"icons\": [\n{}\n  ]\n}}\n", manifest.join(",\n"))).unwrap();
    std::fs::create_dir_all(previews).unwrap();
    for (name, from) in [("legacy", "legacy/"), ("ranked-3", "ranked-3/"), ("legend", "legend/")] {
        let set: Vec<(String, RgbaImage)> = shown.iter().filter(|s| s.0.starts_with(from)).cloned().collect();
        preview(&previews.join(format!("ranks-{name}.png")), &set);
    }
    for set in [&first, &second, &now] {
        let mut sizes: Vec<(u32, u32, &str)> = set.iter().map(|i| (i.solid.2 - i.solid.0, i.solid.3 - i.solid.1, i.name.as_str())).collect();
        sizes.sort();
        println!("smallest {:?}, largest {:?}", sizes[0], sizes[sizes.len() - 1]);
        sizes.sort_by_key(|s| s.1);
        println!("shortest {:?}, tallest {:?}", sizes[0], sizes[sizes.len() - 1]);
    }
    println!("{} icons; canvases: sheet 1 {side_one}, sheet 2 {side_two}, new {side_new}", shown.len());
}

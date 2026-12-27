//! The page as a whole: that everything of the list can be found, changed and put back, that sets
//! travel without anything of an account, and that its controls do what they show. The pages are
//! drawn without a window, and pressed with made-up clicks.

use super::controls::{colour_of, hex_of, only_here, value};
use super::*;
use crate::lang::Lang;
use crate::scripts::{HotInput, Hotkey};
use crate::siege::cfg::{Columns, Preset, STARTERS, read};
use crate::siege::table::Kind;

/// Turns a setting to another value it can have.
fn turn(s: &Setting, c: &mut Cfg) {
    match s.kind {
        Kind::Switch(of) => *of(c) ^= true,
        Kind::Number(of, [from, to, _], _) | Kind::Share(of, [from, to]) => *of(c) = if (*of(c) - from).abs() > 1e-4 { from } else { to },
        Kind::Pick(get, set, _) => set(c, usize::from(get(c) == 0)),
        Kind::Colour(of) => *of(c) = [1, 2, 3],
        Kind::Key(of) => *of(c) = Some(Hotkey { mods: vec![], input: HotInput::Key(0x7B) }),
    }
}

/// The settings of a set with nothing of what set it is.
fn plain_set(c: &Cfg) -> String {
    let mut v: serde_json::Value = serde_json::from_str(&c.export()).unwrap();
    v["set"].take().to_string()
}

#[test]
fn every_setting_is_found_by_its_name_its_heading_and_its_section() {
    crate::lang::set(Lang::English);
    for s in table::all() {
        let by = |words: &str| search(words).0.iter().any(|f| std::ptr::eq(*f, s));
        assert!(by(s.name) && by(&s.name.to_uppercase()), "{}", s.name);
        assert!(by(&format!("{} {}", s.under, Part::NAMES[s.part.place()])), "{}", s.name);
        assert!(s.about.is_empty() || by(s.about), "{}", s.name);
    }
    for (part, name, _) in ELSEWHERE {
        assert!(search(name).1.iter().any(|o| (o.0, o.1) == (part, name)), "{name}");
    }
    assert!(search("").0.is_empty() && search("  ").1.is_empty() && search("qwxyz").0.is_empty() && search("qwxyz").1.is_empty());
}

#[test]
fn changing_any_setting_changes_the_settings_and_each_goes_back_alone() {
    crate::lang::set(Lang::English);
    for name in STARTERS {
        let (mut c, mut first) = (starter(name), starter(name));
        for s in table::all() {
            assert!(as_it_was(s, &mut c, &mut first), "{name}: {}", s.name);
            let was = value(&s.kind, &mut c);
            turn(s, &mut c);
            assert!(c != first && !as_it_was(s, &mut c, &mut first) && value(&s.kind, &mut c) != was, "{name}: {}", s.name);
            assert!(changed(s.part, &mut c, &mut first), "{name}: {}", s.name);
            s.reset(&mut c, &first);
            assert!(c == first, "{name}: {}", s.name);
        }
    }
}

#[test]
fn a_section_goes_back_without_the_others() {
    let mut first = starter("Default");
    let mut all = first.clone();
    table::all().iter().for_each(|s| turn(s, &mut all));
    all.columns = Columns::compact();
    all.place.spots.board.x = 40.0;
    all.general.monitor = r"\\.\DISPLAY2".into();
    for &part in Part::ALL {
        let mut c = all.clone();
        let some = changed(part, &mut c, &mut first);
        assert_eq!(some, !matches!(part, Part::Account | Part::Sets | Part::Advanced | Part::Health), "{part:?}");
        put_back(part, &mut c, &first);
        assert!(!changed(part, &mut c, &mut first), "{part:?}");
        for &other in Part::ALL.iter().filter(|o| **o != part) {
            assert_eq!(changed(other, &mut c, &mut first), changed(other, &mut all.clone(), &mut first), "{part:?} {other:?}");
        }
    }
    all.reset();
    all.general.monitor.clear();
    assert!(Part::ALL.iter().all(|p| !changed(*p, &mut all, &mut first)));
}

#[test]
fn sets_and_presets_travel_without_anything_of_an_account() {
    let mut mine = Cfg::default();
    mine.app.searched = vec!["Nordwind".into(), "Kestrel".into()];
    mine.app.last = "Vesper".into();
    mine.general.monitor = r"\\.\DISPLAY7".into();
    mine.add("Rook1's evenings");
    mine.switch("Default");
    let mut theirs = Cfg::default();
    let mut sent = 0;
    let mut send = |c: &Cfg| {
        let words = c.export();
        for private in ["Nordwind", "Kestrel", "Vesper", "DISPLAY7", "Rook1", "searched", "saved", "token", "username", "user_id"] {
            assert!(!words.contains(private), "{private}");
        }
        let was = theirs.names().len();
        theirs.import(&words).unwrap();
        assert_eq!((theirs.names().len(), plain_set(&theirs)), (was + 1, plain_set(c)));
        sent += 1;
    };
    for p in Preset::ALL {
        let mut c = mine.clone();
        p.put(&mut c);
        send(&c);
    }
    for name in STARTERS {
        let mut c = mine.clone();
        c.switch(name);
        c.reset();
        assert_eq!(plain_set(&c), plain_set(&starter(name)), "{name}");
        send(&c);
    }
    let mut c = mine.clone();
    table::all().iter().for_each(|s| turn(s, &mut c));
    c.columns = Columns::detailed();
    send(&c);
    assert_eq!(sent, Preset::ALL.len() + STARTERS.len() + 1);
}

#[test]
fn colours_are_read_as_people_write_them() {
    for (text, is) in [("#2E6B52", Some([0x2E, 0x6B, 0x52])), (" 2e6b52 ", Some([0x2E, 0x6B, 0x52])), ("#fff", Some([255; 3])), ("a0", None), ("", None), ("#12345g", None), ("#ééé", None), ("+12345", None)] {
        assert_eq!(colour_of(text), is, "{text}");
    }
    for c in [[0, 0, 0], [255, 1, 16], [0x57, 0xA6, 0xF0]] {
        assert_eq!(colour_of(&hex_of(c)), Some(c));
    }
}

#[test]
fn a_key_used_twice_can_be_kept_in_one_place() {
    let mut c = Cfg::default();
    assert!(table::clashes(&c).is_empty());
    c.keys.live = c.keys.app.clone();
    let (one, other, _) = table::clashes(&c)[0].clone();
    assert_ne!(one, other);
    only_here(&mut c, other);
    assert!(table::clashes(&c).is_empty() && c.keys.live.is_some() != c.keys.app.is_some());
}

#[test]
fn every_section_has_something_in_it_and_stands_in_the_list_once() {
    let list: Vec<Part> = TOGETHER.iter().copied().flatten().chain(LAST).copied().collect();
    assert!(Part::ALL.iter().all(|p| list.iter().filter(|l| *l == p).count() == 1) && list.len() == Part::ALL.len());
    for &p in Part::ALL {
        assert!(!about(p).is_empty() && (!of_part(p).is_empty() || ELSEWHERE.iter().any(|o| o.0 == p)), "{p:?}");
        let groups = by_heading(&of_part(p));
        assert_eq!(groups.iter().map(Vec::len).sum::<usize>(), of_part(p).len());
        let mut heads: Vec<&str> = groups.iter().map(|g| g[0].under).collect();
        heads.sort_unstable();
        heads.dedup();
        assert_eq!(heads.len(), groups.len(), "{p:?}");
    }
}

/// A page without a window: what is on it, and a mouse and keys of its own.
struct Desk {
    ctx: egui::Context,
    size: Vec2,
    cfg: Cfg,
    st: Ui,
    time: f64,
}

impl Desk {
    fn new(part: Part, size: [f32; 2]) -> Self {
        crate::lang::set(Lang::English);
        let ctx = egui::Context::default();
        super::super::theme::apply(&ctx);
        Self { ctx, size: size.into(), cfg: Cfg::default(), st: Ui { part, ..Default::default() }, time: 0.0 }
    }

    /// One picture of the page, with what happened since the last. Gives every text on it and
    /// where it stands.
    fn draw(&mut self, events: Vec<egui::Event>) -> Vec<(String, Rect)> {
        self.time += 0.05;
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)), time: Some(self.time), focused: true, events, ..Default::default() };
        let (c, st, mut first) = (&mut self.cfg, &mut self.st, starter("Default"));
        let columns = c.columns.clone();
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.columns(2, |cols| {
                    sections(&mut cols[0], c, &mut first, st);
                    let ui = &mut cols[1];
                    header(ui, c, &mut first, st);
                    page_scroll(ui, |ui| Self::body(ui, c, &mut first, st));
                });
            });
        });
        columns::follow(&columns, &mut self.cfg.columns);
        let mut all = Vec::new();
        for s in out.shapes {
            texts(&s.shape, s.clip_rect, &mut all);
        }
        all
    }

    fn body(ui: &mut egui::Ui, c: &mut Cfg, first: &mut Cfg, st: &mut Ui) {
        if st.seeking() {
            return found(ui, c, first, st);
        }
        if looks::shows(st.part) {
            looks::preview(ui, st.part, c, st, vec2(ui.available_width(), 300.0));
        }
        match st.part {
            Part::Columns => return columns::show(ui, c, first, st),
            Part::Place => return layout::show(ui, c, first, st),
            Part::Looks => looks::presets(ui, c, st),
            Part::Sets => sets::show(ui, c, st, 0),
            Part::Advanced => advanced(ui, c, first, st),
            Part::Health => facts::show(ui, c, st, vec!["Nordwind".into()], true),
            _ => {}
        }
        for list in by_heading(&of_part(st.part)) {
            controls::group(ui, &list, c, first, st);
        }
    }

    /// Where a text stands, after a few pictures to let everything settle.
    fn at(&mut self, text: &str) -> Rect {
        self.draw(vec![]);
        let all = self.draw(vec![]);
        all.iter().find(|t| t.0 == text).unwrap_or_else(|| panic!("no {text:?} on the page: {:?}", all.iter().map(|t| &t.0).collect::<Vec<_>>())).1
    }

    fn press(&mut self, at: egui::Pos2, down: bool) {
        self.draw(vec![egui::Event::PointerMoved(at)]);
        self.draw(vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: down, modifiers: Default::default() }]);
    }

    fn click(&mut self, at: egui::Pos2) {
        self.press(at, true);
        self.press(at, false);
        self.draw(vec![]);
    }

    fn key(&mut self, key: egui::Key) {
        for pressed in [true, false] {
            self.draw(vec![egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() }]);
        }
    }

    /// The right end of the line a text stands on, where its control is.
    fn end(&mut self, text: &str, from_right: f32) -> egui::Pos2 {
        pos2(self.size.x - from_right, self.at(text).center().y)
    }
}

fn texts(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
    match s {
        egui::Shape::Text(t) => {
            let r = t.galley.rect.translate(t.pos.to_vec2());
            if clip.intersects(r) {
                out.push((t.galley.text().to_string(), r));
            }
        }
        egui::Shape::Vec(all) => all.iter().for_each(|s| texts(s, clip, out)),
        _ => {}
    }
}

#[test]
fn every_section_can_be_drawn_in_any_room() {
    for &part in Part::ALL {
        for size in [[2400.0, 900.0], [1100.0, 700.0], [560.0, 420.0], [300.0, 200.0]] {
            let mut d = Desk::new(part, size);
            let before = d.cfg.clone();
            d.st.every = true;
            for _ in 0..3 {
                d.draw(vec![]);
            }
            // Being looked at changes nothing.
            assert!(d.cfg == before, "{part:?} {size:?}");
        }
    }
}

#[test]
fn a_switch_is_turned_with_the_mouse_and_put_back_beside_it() {
    let mut d = Desk::new(Part::Report, [1700.0, 1400.0]);
    let at = d.end("When a round ends", 45.0);
    let was = d.cfg.clone();
    d.click(at);
    let s = *of_part(Part::Report).iter().find(|s| s.name == "When a round ends").unwrap();
    assert!(d.cfg != was && !as_it_was(s, &mut d.cfg, &mut was.clone()), "nothing was turned at {at:?}");
    // The way back stands before the switch, and is gone when it was used.
    d.click(at - vec2(40.0, 0.0));
    assert!(d.cfg == was);
    d.click(at - vec2(40.0, 0.0));
    assert!(d.cfg == was);
}

#[test]
fn the_page_can_be_used_without_a_mouse() {
    let mut d = Desk::new(Part::Speed, [1700.0, 900.0]);
    d.draw(vec![]);
    let was = d.cfg.clone();
    // On with the tabulator, over the search and all the sections, to the first switch.
    let on_a_switch = |d: &Desk| d.ctx.memory(|m| m.focused()).and_then(|id| d.ctx.read_response(id)).is_some_and(|r| r.rect.width() == 36.0);
    let steps = (0..80).position(|_| {
        d.key(egui::Key::Tab);
        on_a_switch(&d)
    });
    assert!(steps.is_some_and(|n| n >= Part::ALL.len()), "{steps:?}");
    d.key(egui::Key::Space);
    assert!(d.cfg != was && d.st.part == Part::Speed);
}

#[test]
fn a_search_is_written_and_enter_goes_there() {
    let mut d = Desk::new(Part::General, [1700.0, 900.0]);
    let field = d.at("Search settings").center();
    d.click(field);
    d.draw(vec![egui::Event::Text("crosshair zzz".into())]);
    assert!(d.st.seeking());
    d.at("Nothing here is called that. Try another word, like “size”, “key” or “name”.");
    d.st.query = "monitor".into();
    d.at("Which screen the panels are shown on.");
    d.key(egui::Key::Enter);
    assert!(!d.st.seeking());
    assert_eq!(d.st.part, Part::Place);
}

#[test]
fn a_set_is_made_with_a_name() {
    let mut d = Desk::new(Part::Sets, [1900.0, 1200.0]);
    let at = d.at("New set from these settings").center();
    d.click(at);
    d.draw(vec![egui::Event::Text("Evenings".into())]);
    d.at("Evenings");
    let create = d.at("Create").center();
    d.click(create);
    assert_eq!((d.cfg.active.as_str(), d.st.naming.clone()), ("Evenings", None));
    // Deleting asks first.
    let at = d.at("Delete").center();
    d.click(at);
    assert_eq!((d.st.sure.clone(), d.cfg.active.as_str()), (Some(Sure::Set("Evenings".into())), "Evenings"));
}

#[test]
fn a_column_is_moved_turned_off_and_made_wider() {
    let mut d = Desk::new(Part::Columns, [1900.0, 1400.0]);
    let whats = |d: &Desk| d.cfg.columns.career.iter().map(|c| c.what).collect::<Vec<_>>();
    let was = whats(&d);
    let line = |d: &mut Desk, text: &str| {
        d.draw(vec![]);
        let all = d.draw(vec![]);
        // The name stands in the head of the table as well, higher up.
        all.into_iter().filter(|t| t.0 == text).map(|t| t.1).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap()
    };
    let (from, to) = (line(&mut d, "Matches"), line(&mut d, "Level"));
    let handle = pos2(from.left() - 68.0, from.center().y);
    d.press(handle, true);
    d.draw(vec![egui::Event::PointerMoved(pos2(handle.x, from.center().y - 12.0))]);
    d.draw(vec![egui::Event::PointerMoved(pos2(handle.x, to.center().y))]);
    d.draw(vec![]);
    d.press(pos2(handle.x, to.center().y), false);
    let now = whats(&d);
    let place = |l: &[crate::siege::cfg::Col], n: &str| l.iter().position(|w| crate::siege::cfg::Col::NAMES[w.place()] == n).unwrap();
    assert_eq!((place(&was, "Matches"), place(&now, "Matches")), (place(&was, "Level") + 1, place(&was, "Level")));
    assert!(now.len() == was.len() && was.iter().all(|w| now.contains(w)) && d.st.lifted.is_none());
    // Off with the switch before its name.
    let r = line(&mut d, "Win rate");
    d.click(pos2(r.left() - 30.0, r.center().y));
    assert!(d.cfg.columns.career.iter().any(|c| c.what == crate::siege::cfg::Col::Wr && !c.on));
    assert!(changed(Part::Columns, &mut d.cfg.clone(), &mut starter("Default")));
}

#[test]
fn a_panel_is_dragged_in_the_drawing() {
    let mut d = Desk::new(Part::Place, [1900.0, 1400.0]);
    d.draw(vec![]);
    let was = d.cfg.place.spots;
    let all = d.draw(vec![]);
    // Its name stands in the drawing, in the list beside it and under them: the first is the drawing's.
    let r = all.iter().filter(|t| t.0 == "Damage report").map(|t| t.1).min_by(|a, b| a.left().total_cmp(&b.left()).then(a.top().total_cmp(&b.top()))).unwrap();
    let r = all.iter().filter(|t| t.0 == "Damage report" && t.1.top() < r.top() + 1.0).map(|t| t.1).next().unwrap_or(r);
    let at = r.center() + vec2(0.0, 20.0);
    d.press(at, true);
    for n in 1..=6 {
        d.draw(vec![egui::Event::PointerMoved(at - vec2(20.0 * n as f32, 4.0 * n as f32))]);
    }
    d.press(at - vec2(120.0, 24.0), false);
    assert!(d.cfg.place.spots.report != was.report, "it didn't move");
    assert_eq!((d.cfg.place.spots.board, d.cfg.place.spots.app), (was.board, was.app));
    assert!(read(&serde_json::to_value(&d.cfg).unwrap()) == d.cfg);
}

#[test]
fn a_preset_is_put_on_and_taken_off_again() {
    let mut d = Desk::new(Part::Looks, [1900.0, 2400.0]);
    d.cfg.looks.report.scale = 1.17;
    let own = d.cfg.looks.clone();
    let at = d.at("High contrast").center();
    d.click(at);
    let mut c = Cfg::default();
    Preset::Contrast.put(&mut c);
    assert!(d.cfg.looks == c.looks);
    let back = d.at("Back to your own look").center();
    d.click(back);
    assert!(d.cfg.looks == own);
}

#[test]
fn what_is_dragged_is_only_written_down_when_it_is_let_go() {
    let mut st = Ui { held: true, ..Default::default() };
    assert!(!st.let_go() && st.let_go());
    st.say("Rook1", true);
    st.turn_to(Part::Keys);
    assert!(st.said.is_some() && st.part == Part::Keys);
}

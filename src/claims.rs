//! Owning a Siege profile in Padloom: a mark and a look on it, and being seen as someone who uses
//! Padloom in a match. It is optional, and changes nothing of what anyone's statistics say.
//!
//! padloom.app decides all of it (worker/claims.js says how). Padloom only says which profile it
//! is about and shows what the answer was: nothing here can make a profile somebody's, and no
//! setting or file of Padloom's has a say in it.

use crate::account;
use crate::lang::tr;
use crate::model::Player;
use crate::siege::notes::{self, About};
use eframe::egui;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How an account can be proven to be one's own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    Playstation,
    Xbox,
    Ubisoft,
}

impl Way {
    pub const ALL: [Way; 3] = [Way::Playstation, Way::Xbox, Way::Ubisoft];

    fn of(slug: &str) -> Option<Way> {
        Self::ALL.into_iter().find(|w| w.slug() == slug)
    }

    fn slug(self) -> &'static str {
        match self {
            Way::Playstation => "playstation",
            Way::Xbox => "xbox",
            Way::Ubisoft => "ubisoft",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Way::Playstation => "PlayStation Network",
            Way::Xbox => "Xbox",
            Way::Ubisoft => "Ubisoft",
        }
    }

    /// What a claim was verified by. It was never Ubisoft that did so.
    pub fn by(self) -> &'static str {
        match self {
            Way::Ubisoft => tr("a friend request"),
            other => other.name(),
        }
    }
}

/// How far one of those ways is for whoever is signed in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stands {
    Verified,
    Connected,
    Missing,
    Revoked,
    Mismatch,
    Unavailable,
    Denied,
    /// By a friend request, for whoever wants to send one.
    Friend,
    Unknown,
}

impl Stands {
    fn of(slug: &str) -> Stands {
        match slug {
            "verified" => Stands::Verified,
            "connected" => Stands::Connected,
            "missing" => Stands::Missing,
            "revoked" => Stands::Revoked,
            "unavailable" => Stands::Unavailable,
            "denied" => Stands::Denied,
            "friend" => Stands::Friend,
            _ => Stands::Unknown,
        }
    }

    pub fn says(self) -> &'static str {
        tr(match self {
            Stands::Verified => "Verified",
            Stands::Connected => "Connected",
            Stands::Missing => "Not connected",
            Stands::Revoked => "Connection revoked",
            Stands::Mismatch => "Account mismatch",
            Stands::Unavailable => "Verification unavailable",
            Stands::Friend => "By a friend request",
            Stands::Denied | Stands::Unknown => "Not known",
        })
    }
}

/// Why something about a claim didn't work.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    SignIn,
    Permission,
    /// What Discord said was too long ago, or the sign-in was.
    Again,
    Gone,
    NoConnection,
    Mismatch,
    Unverified,
    Revoked,
    Claimed,
    /// Somebody else has asked for the same account and is waited for.
    Busy,
    /// Somebody else asked for it meanwhile, and a request that came can't be told apart.
    Contested,
    /// Asked for the same one over and over.
    Tomorrow,
    /// No friend request came while it was waited for.
    Unseen,
    Expired,
    Often,
    Unsupported,
    Provider,
    Offline,
}

/// What helps against it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Help {
    Retry,
    Reconnect,
    /// Discord's own page of connections.
    Connections,
    Recover,
    Afresh,
}

impl Refused {
    fn of(status: u16, kind: &str) -> Refused {
        match (kind, status) {
            ("signin", _) | (_, 401) => Refused::SignIn,
            ("permission", _) => Refused::Permission,
            ("reauth", _) => Refused::Again,
            ("no_connection", _) => Refused::NoConnection,
            ("mismatch", _) => Refused::Mismatch,
            ("unverified", _) => Refused::Unverified,
            ("revoked", _) => Refused::Revoked,
            ("claimed", _) => Refused::Claimed,
            ("busy", _) => Refused::Busy,
            ("contested", _) => Refused::Contested,
            ("tomorrow", _) => Refused::Tomorrow,
            ("expired", _) => Refused::Expired,
            ("limited", _) | (_, 429) => Refused::Often,
            ("unsupported", _) => Refused::Unsupported,
            ("not_found", _) => Refused::Gone,
            (_, 0) => Refused::Offline,
            _ => Refused::Provider,
        }
    }

    pub fn says(self) -> &'static str {
        tr(match self {
            Refused::SignIn => "Sign in with Discord to claim this profile.",
            Refused::Permission => "Padloom requires permission to check your linked accounts before you can claim this profile.",
            Refused::Again => "Sign in with Discord again to go on: what it says of your accounts only holds for ten minutes.",
            Refused::Gone => "This profile isn't there any more, or doesn't want to be shown in Padloom.",
            Refused::NoConnection => "Connect the PlayStation or Xbox account associated with this Ubisoft profile to Discord, then try again.",
            Refused::Mismatch => "Your connected account does not match the selected Ubisoft profile.",
            Refused::Unverified | Refused::Revoked => "Your Discord connection could not be verified. Reconnect the account and try again.",
            Refused::Claimed => "This profile is already claimed. If you believe it belongs to you, use account recovery.",
            Refused::Busy => "Somebody else is claiming this profile right now. Don't send a friend request: it could be counted as theirs. Try again in a quarter of an hour, or use account recovery.",
            Refused::Contested => "Somebody else asked for this profile at the same time, so the friend request counted for neither of you. Start again and send another one.",
            Refused::Tomorrow => "You have asked for this profile too often today. Try again tomorrow, or use account recovery.",
            Refused::Unseen => "No friend request came from this account in time. Start again when you are ready to send one.",
            Refused::Expired => "Your verification session expired. Start verification again.",
            Refused::Often => "Too many at once. Try again in a minute.",
            Refused::Unsupported => "This verification method is currently unavailable. Use another eligible linked account.",
            Refused::Provider => "We could not verify ownership right now. Please try again later.",
            Refused::Offline => "Couldn't reach padloom.app. Check the internet connection.",
        })
    }

    pub fn help(self) -> &'static [Help] {
        match self {
            Refused::SignIn | Refused::Permission | Refused::Again => &[Help::Reconnect],
            Refused::NoConnection | Refused::Unverified | Refused::Revoked => &[Help::Connections, Help::Reconnect],
            Refused::Mismatch => &[Help::Connections, Help::Reconnect, Help::Recover],
            Refused::Claimed | Refused::Tomorrow => &[Help::Recover],
            Refused::Busy | Refused::Contested => &[Help::Afresh, Help::Recover],
            Refused::Expired | Refused::Unseen => &[Help::Afresh],
            Refused::Often | Refused::Provider | Refused::Offline => &[Help::Retry],
            Refused::Unsupported | Refused::Gone => &[],
        }
    }
}

/// How an owner has their profile look. Nothing of how anyone plays is in it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Look {
    pub accent: Option<[u8; 3]>,
    pub banner: Option<String>,
    pub hidden: bool,
}

/// The banners there are, which Padloom draws itself.
pub const BANNERS: [&str; 10] = ["slate", "ember", "ocean", "forest", "violet", "sand", "stripes", "dots", "grid", "waves"];

/// "#A79CFF" as a colour.
fn rgb_of(text: &str) -> Option<[u8; 3]> {
    let h = text.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let part = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

fn read_look(v: &Value) -> Look {
    Look {
        accent: v["accent"].as_str().and_then(rgb_of),
        banner: v["banner"].as_str().filter(|b| BANNERS.contains(b)).map(String::from),
        hidden: v["hidden"].as_bool() == Some(true),
    }
}

/// A profile that whoever is signed in owns.
#[derive(Clone, PartialEq, Debug)]
pub struct Owned {
    /// The Ubisoft account, which the claim is on.
    pub user: String,
    /// The profile it was claimed by, and all that the account has: id, platform and name.
    pub player: Player,
    pub profiles: Vec<Player>,
    pub way: Option<Way>,
    /// It couldn't be shown to be theirs the last time it was checked.
    pub stale: bool,
    /// When it was claimed, last proven, and last checked, in seconds since 1970.
    pub claimed_at: u64,
    pub verified_at: u64,
    pub checked_at: u64,
    pub main: bool,
    pub look: Look,
}

fn read_owned(v: &Value) -> Option<Owned> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let user = text(&v["user"]);
    let player = |id: &Value, platform: &Value, name: &Value| Player { platform: text(platform), username: text(name), id: text(id).to_lowercase(), user_id: user.clone(), level: 0 };
    let own = player(&v["profile"], &v["platform"], &v["name"]);
    let at = |k: &str| (crate::tracker::n(&v[k]) / 1000.0) as u64;
    (!user.is_empty() && !own.id.is_empty()).then(|| Owned {
        profiles: v["profiles"].as_array().into_iter().flatten().map(|p| player(&p["id"], &p["platform"], &p["name"])).collect(),
        player: own,
        way: v["method"].as_str().and_then(Way::of),
        stale: v["status"].as_str() != Some("verified"),
        claimed_at: at("claimed_at"),
        verified_at: at("verified_at"),
        checked_at: at("checked_at"),
        main: v["main"].as_bool() == Some(true),
        look: read_look(&v["look"]),
        user: user.clone(),
    })
}

/// One account Discord says is theirs. Its stable id stays with padloom.app.
#[derive(Clone, PartialEq, Debug)]
pub struct Linked {
    pub way: Way,
    pub name: String,
    pub stands: Stands,
}

/// A friend request that is waited for, and until when.
#[derive(Clone, PartialEq, Debug)]
pub struct Awaited {
    pub user: String,
    pub profile: String,
    /// The name the account has in Ubisoft Connect, and that of the account to send it to.
    pub name: String,
    pub friend: String,
    pub until: u64,
    /// One from before is still there. It has to go away before a new one counts.
    pub old: bool,
    /// It couldn't be looked for the last time.
    pub late: bool,
}

fn read_awaited(v: &Value) -> Option<Awaited> {
    let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let a = Awaited { user: text("user"), profile: text("profile").to_lowercase(), name: text("name"), friend: text("friend"), until: (crate::tracker::n(&v["until"]) / 1000.0) as u64, old: v["state"].as_str() == Some("old"), late: false };
    (!a.user.is_empty() && !a.friend.is_empty()).then_some(a)
}

/// Where somebody is on the way to a claim.
#[derive(Clone, PartialEq, Debug)]
pub enum Step {
    /// Signed out, or not signed in for this.
    SignIn,
    /// Which profile it is, and how each way stands.
    Ways,
    /// It is theirs, as was just shown, and only their word is missing.
    Confirm(Way),
    /// Their friend request is waited for.
    Waiting(Awaited),
    Done(Box<Owned>),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Claiming {
    pub who: Player,
    pub step: Step,
    /// The claim under way at padloom.app, and until when it holds.
    id: String,
    until: Option<Instant>,
    pub ways: Vec<(Way, Stands)>,
    /// Whose it is already: you, or somebody else.
    pub taken: Option<bool>,
    pub refused: Option<Refused>,
    /// What is being waited for, in words, since when.
    pub busy: Option<(&'static str, Instant)>,
}

#[derive(Clone, Default)]
pub struct Held {
    /// The ways that are open to anyone at all. Not known until padloom.app was asked.
    pub open: Option<Vec<Way>>,
    pub linked: Vec<Linked>,
    pub claims: Vec<Owned>,
    /// The friend request that is waited for, and which of the threads that look for one counts.
    pub awaited: Option<Awaited>,
    watch: u32,
    /// Whose this is, and when it was asked for.
    account: String,
    asked: Option<Instant>,
    pub known: bool,
    pub refused: Option<Refused>,
    /// The claim something is being done about.
    pub busy: Option<String>,
    /// What came of the last thing done, and whether that is bad.
    pub said: Option<(String, bool)>,
    pub claiming: Option<Claiming>,
    /// Goes up with each new claim under way, so that a late answer to an earlier one is dropped.
    turn: u32,
}

impl Held {
    /// Whether anyone can claim a profile now. None while that isn't known.
    pub fn possible(&self) -> Option<bool> {
        self.open.as_ref().map(|o| !o.is_empty())
    }

    /// Whether a way that takes what Discord says of someone's accounts is open.
    pub fn by_linked(&self) -> bool {
        self.open.iter().flatten().any(|w| *w != Way::Ubisoft)
    }

    /// Whether a claim can begin without going to Discord first.
    fn ready(&self) -> bool {
        self.known && self.open.iter().flatten().any(|w| *w == Way::Ubisoft || !self.linked.is_empty())
    }

    /// The claim that takes in a profile.
    pub fn of(&self, profile: &str) -> Option<&Owned> {
        self.claims.iter().find(|c| c.player.id.eq_ignore_ascii_case(profile) || c.profiles.iter().any(|p| p.id.eq_ignore_ascii_case(profile)))
    }
}

/// What is known of a profile's owner, for anyone who looks at it: when it was asked, and how
/// the owner has it look when there is one.
type Seen = HashMap<String, (Instant, Option<Look>)>;

static HELD: Mutex<Option<Held>> = Mutex::new(None);
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// How long what was heard is gone by, and how many profiles are remembered. That nobody can claim
/// a profile is asked again sooner: it can be over any moment.
const HOLDS: Duration = Duration::from_secs(10 * 60);
const SHUT_HOLDS: Duration = Duration::from_secs(45);
const REMEMBERED: usize = 200;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn with<T>(f: impl FnOnce(&mut Held) -> T) -> T {
    f(lock(&HELD).get_or_insert_with(Held::default))
}

pub fn look() -> Held {
    with(|h| h.clone())
}

fn spawn(ctx: &egui::Context, work: impl FnOnce() + Send + 'static) {
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("padloom-claims".into()).spawn(move || {
        work();
        crate::ui::wake(&ctx);
    });
}

fn call(path: &str, body: Option<Value>) -> Result<Value, Refused> {
    account::call(&format!("/api/claims{path}"), body).map_err(|(status, kind)| {
        // Padloom's session has ended, which the account page has to know of too.
        Refused::of(status, &kind)
    })
}

fn read_ways(v: &Value) -> Vec<Way> {
    Way::ALL.into_iter().filter(|w| v[w.slug()].as_bool() == Some(true)).collect()
}

fn take_in(h: &mut Held, v: &Value) {
    h.awaited = v["asked"].as_array().into_iter().flatten().find_map(read_awaited);
    h.open = Some(read_ways(&v["routes"]));
    h.claims = v["claims"].as_array().into_iter().flatten().filter_map(read_owned).collect();
    h.linked = v["connections"]["list"].as_array().into_iter().flatten().filter_map(|c| Some(Linked { way: Way::of(c["type"].as_str()?)?, name: c["name"].as_str().unwrap_or("").into(), stands: Stands::of(c["state"].as_str().unwrap_or("")) })).collect();
    (h.known, h.refused) = (true, None);
}

/// Takes in what padloom.app said of a friend request that is waited for, and says whether to go
/// on looking for it.
fn arrived(h: &mut Held, user: &str, said: Result<Value, Refused>) -> bool {
    let Some(mut a) = h.awaited.clone().filter(|a| a.user == user) else { return false };
    let own = said.as_ref().ok().and_then(|v| read_owned(&v["claim"]));
    let why = match &said {
        Err(e @ (Refused::Offline | Refused::Often | Refused::Provider)) => Some(*e),
        Err(Refused::Expired) => Some(Refused::Unseen),
        Err(e) => Some(*e),
        Ok(_) => None,
    };
    // The sheet goes on by itself when it is the one that waits for this.
    let sheet = h.claiming.as_mut().filter(|c| matches!(&c.step, Step::Waiting(w) if w.user == user));
    if let Some(own) = own {
        h.awaited = None;
        h.claims.retain(|c| c.user != own.user);
        notes::tell(About::Proved, tr("The profile is yours"), crate::siege::names::on_page(&crate::siege::now(), &own.player.username, true));
        if let Some(c) = sheet {
            c.step = Step::Done(Box::new(own.clone()));
        }
        h.claims.push(own);
        return false;
    }
    match why {
        None | Some(Refused::Offline | Refused::Often | Refused::Provider) => {
            match said.ok() {
                Some(v) => {
                    a = read_awaited(&v["asked"]).unwrap_or(a);
                    a.late = v["late"].as_bool() == Some(true);
                }
                None => a.late = true,
            }
            if let Some(c) = sheet {
                c.step = Step::Waiting(a.clone());
            }
            h.awaited = Some(a);
            true
        }
        Some(why) => {
            h.awaited = None;
            notes::tell(About::Refused, tr("The profile wasn't claimed"), why.says());
            if let Some(c) = sheet {
                c.refused = Some(why);
            }
            false
        }
    }
}

/// Looks every few seconds whether the friend request that is waited for has come. It goes on when
/// the sheet is closed: whoever sends one is in Ubisoft Connect meanwhile.
fn watch(ctx: &egui::Context) {
    let Some((turn, user)) = with(|h| {
        h.watch += 1;
        h.awaited.as_ref().map(|a| (h.watch, a.user.clone()))
    }) else { return };
    spawn(ctx, {
        let ctx = ctx.clone();
        move || loop {
            std::thread::sleep(Duration::from_secs(5));
            if with(|h| h.watch != turn || h.awaited.as_ref().is_none_or(|a| a.user != user)) {
                return;
            }
            let said = call("/arrived", Some(json!({ "user": user })));
            let more = with(|h| h.watch == turn && arrived(h, &user, said));
            crate::ui::wake(&ctx);
            if !more {
                return;
            }
        }
    });
}

fn signed_in() -> Option<String> {
    account::look().account.map(|a| a.id)
}

/// Asks for one's own claims again when that was a while ago, or someone else signed in.
pub fn freshen(ctx: &egui::Context) {
    refresh(ctx, false);
}

pub fn refresh(ctx: &egui::Context, now: bool) {
    if posing() {
        return;
    }
    let who = signed_in().unwrap_or_default();
    let go = with(|h| {
        if h.account != who {
            // Nothing of one account is left to see for the next.
            *h = Held { open: h.open.take(), claiming: h.claiming.take(), account: who.clone(), turn: h.turn, watch: h.watch + 1, ..Held::default() };
        }
        let holds = if !h.known { Duration::from_secs(60) } else if h.possible() == Some(false) { SHUT_HOLDS } else { HOLDS };
        let due = now || h.asked.is_none_or(|at| at.elapsed() > holds);
        if due && !who.is_empty() {
            h.asked = Some(Instant::now());
        }
        due && !who.is_empty()
    });
    if go {
        let after = ctx.clone();
        spawn(ctx, move || {
            let said = call("", None);
            let go = with(|h| {
                if h.account != who {
                    return (None, false);
                }
                let was = h.awaited.is_some();
                match said {
                    Ok(v) => take_in(h, &v),
                    Err(e) => h.refused = Some(e),
                }
                // Somebody who is signed in already has nothing to do first for a friend request.
                let first = h.claiming.as_ref().is_some_and(|c| c.step == Step::SignIn && c.busy.is_none() && c.refused.is_none());
                ((first && h.ready()).then_some(h.turn), !was && h.awaited.is_some())
            });
            // One from before Padloom was started, or that was asked for on another PC.
            if go.1 {
                watch(&after);
            }
            if let Some(turn) = go.0 {
                begin(&after, turn);
            }
        });
    }
}

/// Whether profiles can be claimed has just changed, or may have: what was heard of it before
/// doesn't count any more.
pub fn anew(ctx: &egui::Context) {
    if posing() {
        return;
    }
    with(|h| h.open = None);
    *lock(&SEEN) = None;
    refresh(ctx, true);
}

/// How the owner of a profile has it look, when it has one who lets that be seen. Asked for once
/// in a while; None until it is known as well.
pub fn owner(ctx: &egui::Context, profile: &str) -> Option<Look> {
    if posing() {
        return with(|h| h.of(profile).filter(|c| !c.stale).map(|c| c.look.clone()));
    }
    // One's own is known better than anyone could say.
    if let Some(own) = with(|h| h.of(profile).map(|c| (!c.stale).then(|| c.look.clone()))) {
        return own;
    }
    let id = profile.to_lowercase();
    if id.len() != 36 {
        return None;
    }
    let holds = if with(|h| h.possible()) == Some(false) { SHUT_HOLDS } else { HOLDS };
    let mut seen = lock(&SEEN);
    let all = seen.get_or_insert_with(HashMap::new);
    let was = all.get(&id).map(|(at, look)| (at.elapsed() < holds, look.clone()));
    if !matches!(was, Some((true, _))) {
        let kept = was.as_ref().and_then(|w| w.1.clone());
        if all.len() >= REMEMBERED {
            all.retain(|_, (at, _)| at.elapsed() < HOLDS);
        }
        all.insert(id.clone(), (Instant::now(), kept));
        drop(seen);
        spawn(ctx, move || {
            let v = match account::ask_openly(&format!("/api/claims/public?ids={id}")) {
                Ok(v) => v,
                // A padloom.app that has never heard of claims takes none.
                Err((404, _)) => return with(|h| h.open = Some(vec![])),
                Err(_) => return,
            };
            with(|h| h.open = Some(read_ways(&v["routes"])));
            let look = &v["owned"][id.as_str()];
            let look = (look["verified"].as_bool() == Some(true)).then(|| read_look(&look["look"]));
            if let Some(all) = lock(&SEEN).as_mut() {
                all.insert(id, (Instant::now(), look));
            }
        });
    }
    was.and_then(|w| w.1)
}

/// The claim under way, while it is still the one with this number.
fn under(turn: u32, f: impl FnOnce(&mut Claiming)) {
    with(|h| {
        if h.turn == turn {
            if let Some(c) = &mut h.claiming {
                f(c);
            }
        }
    });
}

/// Begins to claim a profile: with Discord first, when it hasn't just said which accounts are
/// theirs, and otherwise with what each way says.
pub fn claim(ctx: &egui::Context, who: &Player) {
    let turn = with(|h| {
        h.turn += 1;
        h.claiming = Some(Claiming { who: who.clone(), step: Step::SignIn, id: String::new(), until: None, ways: vec![], taken: None, refused: None, busy: None });
        h.turn
    });
    // Whoever wants to claim one isn't sent away for what was so a while ago.
    if with(|h| h.possible()) == Some(false) {
        return anew(ctx);
    }
    refresh(ctx, false);
    if signed_in().is_some() && with(|h| h.ready()) {
        begin(ctx, turn);
    }
}

pub fn stop() {
    with(|h| {
        h.turn += 1;
        h.claiming = None;
    });
    if account::look().waiting {
        account::cancel();
    }
}

/// Opens Discord's page, and goes on when it comes back.
pub fn sign_in(ctx: &egui::Context) {
    let (turn, linked) = with(|h| {
        if let Some(c) = &mut h.claiming {
            (c.refused, c.step) = (None, Step::SignIn);
        }
        (h.turn, h.by_linked())
    });
    let after = ctx.clone();
    account::sign_in_to_claim(ctx, linked, move |done| {
        if done {
            refresh(&after, true);
            if with(|h| h.claiming.is_some()) {
                begin(&after, turn);
            }
        }
    });
}

/// Does one step at padloom.app and takes in what came of it.
fn step(ctx: &egui::Context, turn: u32, doing: &'static str, path: &'static str, ask: impl FnOnce(&Claiming) -> Value, then: impl FnOnce(&mut Claiming, Value) + Send + 'static) {
    let mut body = None;
    under(turn, |c| {
        if c.busy.is_none() {
            body = Some(ask(c));
            (c.busy, c.refused) = (Some((doing, Instant::now())), None);
        }
    });
    let Some(body) = body else { return };
    spawn(ctx, move || {
        let said = call(path, Some(body));
        under(turn, |c| {
            c.busy = None;
            match said {
                Ok(v) => then(c, v),
                Err(e) => {
                    c.refused = Some(e);
                    match e {
                        Refused::SignIn | Refused::Again | Refused::Permission => c.step = Step::SignIn,
                        Refused::Mismatch => c.ways.iter_mut().filter(|w| w.1 == Stands::Verified).for_each(|w| w.1 = Stands::Mismatch),
                        Refused::Claimed => c.taken = Some(false),
                        _ => {}
                    }
                    if matches!(e, Refused::Busy | Refused::Tomorrow | Refused::Mismatch | Refused::NoConnection | Refused::Unverified | Refused::Revoked | Refused::Claimed) {
                        notes::tell(About::Refused, tr("The profile wasn't claimed"), e.says());
                    }
                }
            }
        });
    });
}

fn begin(ctx: &egui::Context, turn: u32) {
    step(ctx, turn, "Looking up the profile\u{2026}", "/begin", |c| json!({ "profile": c.who.id }), |c, v| {
        c.id = v["id"].as_str().unwrap_or("").to_string();
        let left = (crate::tracker::n(&v["until"]) / 1000.0 - since_1970() as f64).clamp(0.0, 600.0);
        c.until = Some(Instant::now() + Duration::from_secs_f64(left));
        c.ways = v["routes"].as_array().into_iter().flatten().filter_map(|r| Some((Way::of(r["type"].as_str()?)?, Stands::of(r["state"].as_str().unwrap_or(""))))).collect();
        // Whose name and platform it is, as padloom.app has them.
        let target = &v["target"];
        if let (Some(name), Some(platform)) = (target["name"].as_str().filter(|n| !n.is_empty()), target["platform"].as_str()) {
            (c.who.username, c.who.platform) = (name.into(), platform.into());
        }
        c.taken = match v["claimed"].as_str() {
            Some("you") => Some(true),
            Some(_) => Some(false),
            None => None,
        };
        c.refused = (c.taken == Some(false)).then_some(Refused::Claimed);
        // One that is waited for already goes on from there.
        c.step = match read_awaited(&v["friend"]["asked"]) {
            Some(a) if c.taken.is_none() => Step::Waiting(a),
            _ => Step::Ways,
        };
    });
}

/// Says that a friend request will come from the account of the claim under way. From then on
/// nobody else can say so, which is why it comes before sending one.
pub fn ask_friend(ctx: &egui::Context) {
    let turn = with(|h| h.turn);
    let after = ctx.clone();
    step(ctx, turn, "Asking padloom.app\u{2026}", "/ask", |c| json!({ "id": c.id }), move |c, v| match read_awaited(&v["asked"]) {
        Some(a) => {
            c.step = Step::Waiting(a.clone());
            // Only once the claim under way has been let go of again.
            spawn(&after.clone(), move || {
                with(|h| h.awaited = Some(a));
                watch(&after);
            });
        }
        None => c.refused = Some(Refused::Provider),
    });
}

/// Doesn't wait for a friend request any more.
pub fn give_up(ctx: &egui::Context, user: &str) {
    let (user, after) = (user.to_string(), ctx.clone());
    with(|h| h.awaited = None);
    spawn(ctx, move || {
        let _ = call("/unask", Some(json!({ "user": user })));
        refresh(&after, true);
    });
}

/// The claim under way has run out.
pub fn ran_out(c: &Claiming) -> bool {
    matches!(c.step, Step::Ways | Step::Confirm(_)) && c.until.is_some_and(|u| u <= Instant::now())
}

/// Starts the claim under way over, with what Discord said if that still holds.
pub fn afresh(ctx: &egui::Context) {
    if let Some(who) = with(|h| h.claiming.as_ref().map(|c| c.who.clone())) {
        claim(ctx, &who);
    }
}

/// Has padloom.app look whether one of their accounts is linked to this one.
pub fn check(ctx: &egui::Context) {
    let turn = with(|h| h.turn);
    step(ctx, turn, "Comparing your accounts with this profile\u{2026}", "/check", |c| json!({ "id": c.id }), |c, v| match v["method"].as_str().and_then(Way::of).filter(|_| v["state"].as_str() == Some("match")) {
        Some(way) => c.step = Step::Confirm(way),
        None => c.refused = Some(Refused::Provider),
    });
}

/// Their word that it is to be theirs. It is proven once more there before it is.
pub fn confirm(ctx: &egui::Context) {
    let turn = with(|h| h.turn);
    let after = ctx.clone();
    step(ctx, turn, "Claiming the profile\u{2026}", "/confirm", |c| json!({ "id": c.id }), move |c, v| match read_owned(&v["claim"]) {
        Some(o) => {
            notes::tell(About::Proved, tr("The profile is yours"), crate::siege::names::on_page(&crate::siege::now(), &o.player.username, true));
            c.step = Step::Done(Box::new(o));
            // What is held of one's claims is asked for from outside the lock.
            spawn(&after.clone(), move || refresh(&after, true));
        }
        None => c.refused = Some(Refused::Provider),
    });
}

/// Something done about a claim that is one's own already.
#[derive(Clone, PartialEq, Debug)]
pub enum Do {
    Main,
    Recheck,
    Look(Look),
    Remove,
}

pub fn act(ctx: &egui::Context, user: &str, what: Do) {
    let user = user.to_string();
    let free = with(|h| {
        let free = h.busy.is_none();
        if free {
            (h.busy, h.said) = (Some(user.clone()), None);
        }
        free
    });
    if !free {
        return;
    }
    spawn(ctx, move || {
        let (path, body) = match &what {
            Do::Main => ("/main", json!({ "user": user })),
            Do::Recheck => ("/recheck", json!({ "user": user })),
            Do::Look(l) => ("/look", json!({ "user": user, "accent": l.accent.map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}")), "banner": l.banner, "hidden": l.hidden })),
            Do::Remove => ("/remove", json!({ "user": user })),
        };
        let said = call(path, Some(body));
        with(|h| {
            h.busy = None;
            match said {
                Ok(v) => {
                    if what == Do::Remove {
                        h.claims.retain(|c| c.user != user);
                    } else if let Some(now) = read_owned(&v["claim"]) {
                        if what == Do::Main {
                            h.claims.iter_mut().for_each(|c| c.main = c.user == user);
                        }
                        if let Some(c) = h.claims.iter_mut().find(|c| c.user == user) {
                            *c = now;
                        }
                    }
                    h.said = match (&what, v["why"].as_str()) {
                        (Do::Recheck, Some(why)) => {
                            let why = Refused::of(409, why).says();
                            notes::tell(About::Stale, tr("A profile has to be verified again"), why);
                            Some((why.to_string(), true))
                        }
                        (Do::Recheck, None) => Some((tr("It is still yours: verified just now.").into(), false)),
                        (Do::Remove, _) => Some((tr("The profile isn't yours in Padloom any more.").into(), false)),
                        _ => None,
                    };
                }
                Err(e) => h.said = Some((e.says().to_string(), true)),
            }
        });
    });
}

/// Asks Padloom's maker to look into whose a profile is. It gives nobody anything by itself.
pub fn recover(ctx: &egui::Context, profile: &str, note: &str) {
    let body = json!({ "profile": profile, "note": note.chars().take(300).collect::<String>() });
    spawn(ctx, move || {
        let said = call("/recover", Some(body));
        with(|h| h.said = Some(match said {
            Ok(_) => (tr("Sent. Padloom's maker looks into it, and nothing changes until then.").into(), false),
            Err(e) => (e.says().to_string(), true),
        }));
    });
}

pub fn quiet() {
    with(|h| h.said = None);
}

fn since_1970() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

static POSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn posing() -> bool {
    POSED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Dev aid: PADLOOM_SNAPSHOT_CLAIM poses a snapshot at one step of claiming `who`, or as owning
/// them: "shut", "signin", "ways", "confirm", "done", "taken", "mismatch", "none", "yours", "stale",
/// and by a friend request "friend", "waiting", "old", "unseen", "busy", "befriended".
pub fn pose(who: &Player) {
    let Ok(pose) = std::env::var("PADLOOM_SNAPSHOT_CLAIM") else { return };
    if POSED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let look = if pose == "yours" { Look { accent: Some([0xE0, 0x8A, 0x4B]), banner: Some("waves".into()), hidden: false } } else { Look::default() };
    let own = Owned { user: "u".into(), player: who.clone(), profiles: vec![who.clone()], way: Some(Way::Xbox), stale: pose == "stale", claimed_at: 1_782_000_000, verified_at: 1_782_900_000, checked_at: 1_782_900_000, main: true, look };
    let own = Owned { way: Some(if pose == "befriended" { Way::Ubisoft } else { Way::Xbox }), ..own };
    let friendly = matches!(pose.as_str(), "friend" | "waiting" | "old" | "unseen" | "busy" | "befriended");
    let ways = |xbox| vec![(Way::Playstation, if friendly { Stands::Unavailable } else { Stands::Missing }), (Way::Xbox, if friendly { Stands::Unavailable } else { xbox }), (Way::Ubisoft, if friendly { Stands::Friend } else { Stands::Unavailable })];
    let awaited = |old| Awaited { user: "u".into(), profile: who.id.clone(), name: who.username.clone(), friend: "Padloom-Claims".into(), until: since_1970() + 14 * 60, old, late: false };
    let (step, ways, taken, refused) = match pose.as_str() {
        "shut" | "signin" => (Some(Step::SignIn), vec![], None, None),
        "ways" => (Some(Step::Ways), ways(Stands::Verified), None, None),
        "none" => (Some(Step::Ways), ways(Stands::Missing), None, Some(Refused::NoConnection)),
        "mismatch" => (Some(Step::Ways), ways(Stands::Mismatch), None, Some(Refused::Mismatch)),
        "taken" => (Some(Step::Ways), ways(Stands::Verified), Some(false), Some(Refused::Claimed)),
        "confirm" => (Some(Step::Confirm(Way::Xbox)), ways(Stands::Verified), None, None),
        "done" | "befriended" => (Some(Step::Done(Box::new(own.clone()))), vec![], None, None),
        "friend" => (Some(Step::Ways), ways(Stands::Missing), None, None),
        "busy" => (Some(Step::Ways), ways(Stands::Missing), None, Some(Refused::Busy)),
        "waiting" | "old" => (Some(Step::Waiting(awaited(pose == "old"))), vec![], None, None),
        "unseen" => (Some(Step::Waiting(awaited(false))), vec![], None, Some(Refused::Unseen)),
        _ => (None, vec![], None, None),
    };
    with(|h| {
        h.open = Some(if pose == "shut" { vec![] } else if friendly { vec![Way::Ubisoft] } else { vec![Way::Playstation, Way::Xbox] });
        h.known = true;
        h.claims = if matches!(pose.as_str(), "yours" | "stale" | "done" | "befriended") { vec![own] } else { vec![] };
        h.linked = if pose == "none" || friendly { vec![] } else { vec![Linked { way: Way::Xbox, name: "Nordwind GT".into(), stands: Stands::Verified }] };
        h.claiming = step.map(|step| Claiming { who: who.clone(), step, id: String::new(), until: None, ways, taken, refused, busy: None });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told() -> Value {
        json!({ "ok": true, "routes": { "ubisoft": false, "playstation": true, "xbox": true },
            "connections": { "state": "ready", "until": 1, "list": [{ "type": "xbox", "name": "Nordwind GT", "state": "verified" }, { "type": "steam", "name": "x", "state": "verified" }] },
            "claims": [{ "user": "u1", "profile": "P1", "profiles": [{ "id": "P1", "platform": "pc", "name": "Nordwind" }, { "id": "p2", "platform": "xbox", "name": "Nordwind GT" }], "name": "Nordwind", "platform": "pc",
                "method": "xbox", "status": "verified", "claimed_at": 1_782_000_000_000u64, "verified_at": 1_782_000_000_000u64, "checked_at": 1_782_000_000_000u64, "main": true, "look": { "accent": "#A79CFF", "banner": "grid", "hidden": false } }] })
    }

    #[test]
    fn what_the_site_holds_is_read() {
        let mut h = Held::default();
        assert_eq!(h.possible(), None);
        take_in(&mut h, &told());
        assert_eq!((h.possible(), h.linked.len(), h.claims.len()), (Some(true), 1, 1));
        let c = h.of("P2").unwrap();
        assert_eq!((c.player.username.as_str(), c.way, c.stale, c.main, c.claimed_at), ("Nordwind", Some(Way::Xbox), false, true, 1_782_000_000));
        assert_eq!(c.look, Look { accent: Some([0xA7, 0x9C, 0xFF]), banner: Some("grid".into()), hidden: false });
        assert!(h.of("p3").is_none());
        // Without a way that is open nobody can claim anything, whatever else is said.
        take_in(&mut h, &json!({ "routes": { "ubisoft": false, "playstation": false, "xbox": false }, "connections": null, "claims": [] }));
        assert_eq!((h.possible(), h.linked.len(), h.claims.len()), (Some(false), 0, 0));
    }

    #[test]
    fn a_claim_that_says_too_little_is_no_claim() {
        let mut v = told()["claims"][0].clone();
        assert!(read_owned(&v).is_some());
        v["status"] = json!("whatever");
        assert!(read_owned(&v).unwrap().stale, "only what is said to be verified is");
        v["look"] = json!({ "accent": "red", "banner": "https://example.com/x.png", "hidden": "no" });
        assert_eq!(read_owned(&v).unwrap().look, Look::default());
        v["user"] = json!("");
        assert!(read_owned(&v).is_none());
        assert!(read_owned(&json!({ "user": "u1", "name": "Nordwind" })).is_none());
    }

    #[test]
    fn every_refusal_has_its_words_and_a_way_on() {
        let all = [(401, "signin", Refused::SignIn), (403, "permission", Refused::Permission), (403, "reauth", Refused::Again), (404, "not_found", Refused::Gone), (409, "no_connection", Refused::NoConnection), (409, "mismatch", Refused::Mismatch), (409, "unverified", Refused::Unverified), (409, "revoked", Refused::Revoked), (409, "claimed", Refused::Claimed), (409, "busy", Refused::Busy), (409, "contested", Refused::Contested), (429, "tomorrow", Refused::Tomorrow), (410, "expired", Refused::Expired), (429, "limited", Refused::Often), (501, "unsupported", Refused::Unsupported), (502, "provider", Refused::Provider), (0, "", Refused::Offline), (500, "", Refused::Provider)];
        for (status, kind, is) in all {
            assert_eq!(Refused::of(status, kind), is, "{kind}");
            assert!(!is.says().is_empty());
            assert!(!is.help().is_empty() || matches!(is, Refused::Unsupported | Refused::Gone));
        }
        // Whoever has a profile already is never given a way that takes it from them.
        assert_eq!(Refused::Claimed.help(), [Help::Recover]);
    }

    #[test]
    fn a_friend_request_is_waited_for_until_it_comes() {
        let mut said = told();
        (said["claims"], said["connections"]) = (json!([]), Value::Null);
        said["routes"] = json!({ "ubisoft": true, "playstation": false, "xbox": false });
        let asked = json!({ "user": "u1", "profile": "P1", "name": "Nordwind", "friend": "Padloom-Claims", "state": "old", "at": 1, "until": 1_782_000_000_000u64 });
        said["asked"] = json!([{ "user": "u2" }, asked]);
        let mut h = Held::default();
        assert!(!h.ready());
        take_in(&mut h, &said);
        // It takes nothing of Discord's but who somebody is.
        assert!(h.ready() && !h.by_linked() && h.possible() == Some(true));
        let a = Awaited { user: "u1".into(), profile: "p1".into(), name: "Nordwind".into(), friend: "Padloom-Claims".into(), until: 1_782_000_000, old: true, late: false };
        assert_eq!(h.awaited.as_ref(), Some(&a));
        let who = Player { platform: "pc".into(), username: "Nordwind".into(), id: "p1".into(), user_id: "u1".into(), level: 1 };
        h.claiming = Some(Claiming { who, step: Step::Waiting(a), id: String::new(), until: None, ways: vec![], taken: None, refused: None, busy: None });
        let now = |h: &Held| match &h.claiming.as_ref().unwrap().step { Step::Waiting(a) => (a.old, a.late), other => panic!("{other:?}") };
        let mut next = asked.clone();
        next["state"] = json!("waiting");
        assert!(arrived(&mut h, "u1", Ok(json!({ "ok": true, "asked": next }))) && now(&h) == (false, false));
        // What can't be told for a moment isn't given up, whoever couldn't tell it.
        assert!(arrived(&mut h, "u1", Ok(json!({ "ok": true, "asked": next, "late": true }))) && now(&h) == (false, true));
        for why in [Refused::Offline, Refused::Often, Refused::Provider] {
            assert!(arrived(&mut h, "u1", Err(why)) && now(&h) == (false, true));
        }
        assert!(!arrived(&mut h.clone(), "u9", Ok(json!({ "ok": true, "claim": told()["claims"][0] }))), "somebody else's answer changes nothing");
        // It never came.
        let mut no = h.clone();
        assert!(!arrived(&mut no, "u1", Err(Refused::Expired)));
        assert!(no.awaited.is_none() && no.claims.is_empty() && no.claiming.unwrap().refused == Some(Refused::Unseen));
        // It did.
        let mut claim = told()["claims"][0].clone();
        claim["method"] = json!("ubisoft");
        assert!(!arrived(&mut h, "u1", Ok(json!({ "ok": true, "claim": claim }))));
        assert!(h.awaited.is_none() && h.claims.len() == 1 && h.of("p1").is_some());
        assert!(matches!(&h.claiming.unwrap().step, Step::Done(o) if o.way == Some(Way::Ubisoft)));
        assert_ne!(Way::Ubisoft.by(), "Ubisoft", "Ubisoft has verified nothing");
    }

    /// All of it, against padloom.app's own code with a pretend Ubisoft and Discord behind it:
    /// node worker/tests/serve.mjs 8812, then
    /// PADLOOM_ACCOUNT_SITE=http://127.0.0.1:8812 APPDATA=... padloom claims_by_a_friend -- --ignored
    #[test]
    #[ignore]
    fn claims_by_a_friend_request_for_real() {
        let site = std::env::var("PADLOOM_ACCOUNT_SITE").unwrap();
        assert!(site.starts_with("http://127.0.0.1:") && std::env::var("APPDATA").unwrap().contains("scratchpad"));
        let ask = |path: &str| ureq::get(&format!("{site}{path}")).call().unwrap().into_json::<Value>().unwrap();
        let start = ask("/test/start");
        let text = |v: &Value| v.as_str().unwrap().to_string();
        let ctx = egui::Context::default();
        let until = |what: &str, is: &dyn Fn(&Held) -> bool| {
            let since = Instant::now();
            while !is(&look()) {
                assert!(since.elapsed() < Duration::from_secs(20), "{what}: {:?}", look().claiming);
                std::thread::sleep(Duration::from_millis(30));
            }
        };
        let step = |h: &Held| h.claiming.as_ref().map(|c| c.step.clone());
        let refused = |h: &Held| h.claiming.as_ref().and_then(|c| c.refused);
        let who = Player { platform: "pc".into(), username: "Nordwind".into(), id: text(&start["profile"]), user_id: text(&start["profile"]), level: 1 };

        // Before the maker has signed in to Ubisoft there is no way to.
        account::enter(&text(&start["birch"]["id"]), &text(&start["birch"]["token"]));
        claim(&ctx, &who);
        until("shut", &|h| h.possible() == Some(false));
        stop();
        // They do so once, and padloom.app has it from then on.
        let given = json!({ "do": "ubisoft", "remember": "the-makers-own-lasting-ticket" });
        assert_eq!(call_status(&given), 403, "nobody else can put an account in");
        account::enter(&text(&start["boss"]["id"]), &text(&start["boss"]["token"]));
        let said = account::call("/api/admin/claims", Some(given)).unwrap();
        assert_eq!((said["on"].as_bool(), said["name"].as_str()), (Some(true), Some("Padloom-Claims")));

        // Somebody with a request from long ago: it has to be sent anew.
        account::enter(&text(&start["birch"]["id"]), &text(&start["birch"]["token"]));
        ask("/test/friend?state=PendingReceivedInvite");
        // Padloom still takes it that nobody can claim one, until somebody wants to.
        assert_eq!(look().possible(), Some(false));
        claim(&ctx, &who);
        until("ways", &|h| matches!(step(h), Some(Step::Ways)) && h.claiming.as_ref().unwrap().ways.contains(&(Way::Ubisoft, Stands::Friend)));
        ask_friend(&ctx);
        until("old", &|h| matches!(step(h), Some(Step::Waiting(a)) if a.old && a.friend == "Padloom-Claims" && a.name == "Nordwind"));
        ask("/test/friend");
        until("taken back", &|h| matches!(step(h), Some(Step::Waiting(a)) if !a.old));
        assert!(look().claims.is_empty() && refused(&look()).is_none());
        // It comes while the sheet is closed, and Padloom hears of it all the same.
        stop();
        ask("/test/friend?state=PendingReceivedInvite");
        until("yours", &|h| h.of(&who.id).is_some_and(|o| o.way == Some(Way::Ubisoft) && !o.stale));
        assert!(look().awaited.is_none());
        with(|h| h.claims.clear());
        refresh(&ctx, true);
        until("still yours", &|h| h.of(&who.id).is_some());
    }

    /// How padloom.app refuses something of the admin's.
    fn call_status(body: &Value) -> u16 {
        account::call("/api/admin/claims", Some(body.clone())).map_or_else(|e| if e.0 == 404 { 403 } else { e.0 }, |_| 200)
    }

    #[test]
    fn a_late_answer_to_an_earlier_claim_changes_nothing() {
        let who = Player { platform: "pc".into(), username: "Nordwind".into(), id: "p1".into(), user_id: "u1".into(), level: 1 };
        let fresh = |h: &mut Held| {
            h.turn += 1;
            h.claiming = Some(Claiming { who: who.clone(), step: Step::Ways, id: "x".into(), until: Some(Instant::now()), ways: vec![], taken: None, refused: None, busy: None });
            h.turn
        };
        let (first, second) = with(|h| (fresh(h), fresh(h)));
        under(first, |c| c.step = Step::Confirm(Way::Xbox));
        assert_eq!(look().claiming.unwrap().step, Step::Ways);
        under(second, |c| c.step = Step::Confirm(Way::Xbox));
        let c = look().claiming.unwrap();
        assert!(c.step == Step::Confirm(Way::Xbox) && ran_out(&c));
        stop();
        under(second, |_| panic!("it was given up"));
        assert!(look().claiming.is_none());
    }
}

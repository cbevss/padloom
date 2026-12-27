//! Who of the players in this match is using Padloom right now, as Padloom's own server says it
//! (`presence` asks). Only that is kept here: profiles, never anything else of them.

use super::cfg::Presence;
use std::sync::{Arc, RwLock};
use std::time::Instant;

static HERE: RwLock<Option<Arc<Vec<String>>>> = RwLock::new(None);

/// Their profiles.
pub fn now() -> Arc<Vec<String>> {
    HERE.read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

pub fn set(ids: Vec<String>) {
    let mut h = HERE.write().unwrap_or_else(|e| e.into_inner());
    if h.as_deref() != Some(&ids) {
        *h = Some(Arc::new(ids));
    }
}

/// How high the fire behind the sign burns, from 0 to 1: up and down, and never quite the same
/// way twice in a row. In steps, so that a panel isn't drawn anew
/// for what nobody could see.
pub fn beat(p: &Presence, now: Instant, moves: bool) -> f32 {
    if !p.breathe || !moves || now_empty() {
        return 1.0;
    }
    static FROM: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let t = now.duration_since(*FROM.get_or_init(|| now)).as_secs_f32();
    let turn = t * p.breathe_speed * std::f32::consts::TAU / 3.2;
    let wave = 0.65 * turn.cos() + 0.35 * (turn * 2.7 + 1.0).cos();
    ((0.7 + 0.3 * wave) * 20.0).round() / 20.0
}

fn now_empty() -> bool {
    HERE.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|h| h.is_empty())
}

//! Who of the players in this match is using Padloom right now, as Padloom's own server says it
//! (`presence` asks). Only that is kept here: profiles, never anything else of them.

use std::sync::{Arc, RwLock};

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

//! Comparing the contents of the two panes.

use std::collections::HashMap;
use std::time::Duration;

use eframe::egui::Color32;

use crate::fsutil::Entry;
use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CmpState {
    Same,
    OnlyHere,
    NewerHere,
    OlderHere,
    /// Same timestamp but different size, or a file in one pane and a folder in the other.
    Differs,
}

impl CmpState {
    pub fn color(self) -> Color32 {
        let c = theme::pal();
        match self {
            CmpState::Same => c.text,
            CmpState::OnlyHere => c.cmp_only,
            CmpState::NewerHere => c.cmp_newer,
            CmpState::OlderHere => c.cmp_older,
            CmpState::Differs => c.cmp_differs,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CmpState::Same => "identical",
            CmpState::OnlyHere => "only here",
            CmpState::NewerHere => "newer",
            CmpState::OlderHere => "older",
            CmpState::Differs => "different",
        }
    }
}

pub type CmpMap = HashMap<String, CmpState>;

fn key(e: &Entry) -> String {
    e.name.to_lowercase()
}

fn one_side(a: &Entry, b: &Entry) -> CmpState {
    if a.is_dir != b.is_dir {
        return CmpState::Differs;
    }
    if a.is_dir {
        return CmpState::Same;
    }
    // FAT file systems store times with 2 second precision.
    let tolerance = Duration::from_secs(2);
    let time = match (a.modified, b.modified) {
        (Some(ta), Some(tb)) => {
            if ta > tb + tolerance {
                Some(CmpState::NewerHere)
            } else if tb > ta + tolerance {
                Some(CmpState::OlderHere)
            } else {
                None
            }
        }
        _ => None,
    };
    match time {
        Some(t) => t,
        None if a.size != b.size => CmpState::Differs,
        None => CmpState::Same,
    }
}

/// Compare two listings by name, returning a state per (lower-cased) name for each side.
pub fn compare(a: &[Entry], b: &[Entry]) -> (CmpMap, CmpMap) {
    let bm: HashMap<String, &Entry> =
        b.iter().filter(|e| !e.is_parent).map(|e| (key(e), e)).collect();
    let am: HashMap<String, &Entry> =
        a.iter().filter(|e| !e.is_parent).map(|e| (key(e), e)).collect();
    let mut ra = CmpMap::new();
    let mut rb = CmpMap::new();
    for (k, ea) in &am {
        match bm.get(k) {
            Some(eb) => {
                ra.insert(k.clone(), one_side(ea, eb));
                rb.insert(k.clone(), one_side(eb, ea));
            }
            None => {
                ra.insert(k.clone(), CmpState::OnlyHere);
            }
        }
    }
    for k in bm.keys() {
        if !am.contains_key(k) {
            rb.insert(k.clone(), CmpState::OnlyHere);
        }
    }
    (ra, rb)
}

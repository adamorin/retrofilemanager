//! Folders pinned above the tree. One list, shared by both panes.

use std::path::{Path, PathBuf};

use crate::fsutil::{display_name, is_within, same_path};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pins {
    list: Vec<PathBuf>,
    /// Whether the section is expanded.
    pub open: bool,
}

impl Default for Pins {
    fn default() -> Self {
        Self { list: Vec::new(), open: true }
    }
}

impl Pins {
    pub fn list(&self) -> &[PathBuf] {
        &self.list
    }

    pub fn contains(&self, p: &Path) -> bool {
        self.list.iter().any(|q| same_path(p, q))
    }

    /// Append a folder. Returns false if it was already pinned.
    pub fn add(&mut self, p: PathBuf) -> bool {
        if self.contains(&p) {
            return false;
        }
        self.list.push(p);
        true
    }

    pub fn remove(&mut self, p: &Path) {
        self.list.retain(|q| !same_path(p, q));
    }

    /// Swap a pin with its neighbour. Does nothing at the ends of the list.
    pub fn shift(&mut self, p: &Path, up: bool) {
        let Some(i) = self.list.iter().position(|q| same_path(p, q)) else { return };
        let j = if up { i.checked_sub(1) } else { Some(i + 1) };
        if let Some(j) = j.filter(|&j| j < self.list.len()) {
            self.list.swap(i, j);
        }
    }

    /// A folder was renamed: follow it, including pins somewhere below it.
    /// Returns true if any pin changed.
    pub fn renamed(&mut self, from: &Path, to: &Path) -> bool {
        let depth = from.components().count();
        let mut changed = false;
        for q in &mut self.list {
            if is_within(q, from) {
                let mut new = to.to_path_buf();
                new.extend(q.components().skip(depth));
                *q = new;
                changed = true;
            }
        }
        changed
    }

    /// Display names. Pins that share a name also show their parent folder.
    pub fn labels(&self) -> Vec<String> {
        let names: Vec<String> = self.list.iter().map(|p| display_name(p)).collect();
        names
            .iter()
            .zip(&self.list)
            .map(|(n, p)| {
                let twins = names.iter().filter(|m| m.to_lowercase() == n.to_lowercase()).count();
                match p.parent() {
                    Some(parent) if twins > 1 => format!("{n} ({})", display_name(parent)),
                    _ => n.clone(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pins(paths: &[&str]) -> Pins {
        let mut p = Pins::default();
        for s in paths {
            p.add(PathBuf::from(s));
        }
        p
    }

    fn list(p: &Pins) -> Vec<String> {
        p.list().iter().map(|p| p.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn duplicates_are_ignored_regardless_of_case_or_trailing_slash() {
        let mut p = pins(&[r"C:\Work"]);
        assert!(!p.add(PathBuf::from(r"c:\work\")));
        assert_eq!(p.list().len(), 1);
    }

    #[test]
    fn shift_stops_at_the_ends() {
        let mut p = pins(&[r"C:\a", r"C:\b", r"C:\c"]);
        p.shift(Path::new(r"C:\a"), true);
        p.shift(Path::new(r"C:\c"), false);
        assert_eq!(list(&p), [r"C:\a", r"C:\b", r"C:\c"]);
        p.shift(Path::new(r"C:\c"), true);
        assert_eq!(list(&p), [r"C:\a", r"C:\c", r"C:\b"]);
    }

    #[test]
    fn renaming_a_folder_updates_it_and_pins_below_it_only() {
        let mut p = pins(&[r"C:\old", r"C:\old\sub\x", r"C:\older"]);
        assert!(p.renamed(Path::new(r"C:\old"), Path::new(r"C:\new")));
        assert_eq!(list(&p), [r"C:\new", r"C:\new\sub\x", r"C:\older"]);
        assert!(!p.renamed(Path::new(r"C:\nothing"), Path::new(r"C:\z")));
    }

    #[test]
    fn same_named_pins_show_their_parent() {
        let p = pins(&[r"C:\one\src", r"C:\two\src", r"C:\docs", r"D:\"]);
        assert_eq!(p.labels(), ["src (one)", "src (two)", "docs", r"D:\"]);
    }
}

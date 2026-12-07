//! File operations that run on a background thread with progress reporting.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::fsutil::{is_within, same_path, unique_copy_name};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpKind {
    Copy,
    Move,
    Delete { permanent: bool },
}

impl OpKind {
    pub fn verb(self) -> &'static str {
        match self {
            OpKind::Copy => "Copying",
            OpKind::Move => "Moving",
            OpKind::Delete { .. } => "Deleting",
        }
    }
}

/// What to do when the destination already has an item with the same name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Conflict {
    Overwrite,
    Skip,
}

#[derive(Default)]
pub struct Progress {
    pub current: String,
    pub items_done: u64,
    pub bytes_done: u64,
    pub finished: bool,
    pub errors: Vec<String>,
}

pub struct Job {
    pub kind: OpKind,
    pub dest: Option<PathBuf>,
    pub progress: Arc<Mutex<Progress>>,
    pub cancel: Arc<AtomicBool>,
}

impl Job {
    pub fn is_finished(&self) -> bool {
        self.progress.lock().map(|p| p.finished).unwrap_or(true)
    }
}

struct Worker {
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    policy: Conflict,
    ctx: eframe::egui::Context,
}

impl Worker {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn status(&self, s: &Path) {
        if let Ok(mut p) = self.progress.lock() {
            p.current = s.to_string_lossy().into_owned();
        }
        self.ctx.request_repaint();
    }

    fn done_item(&self, bytes: u64) {
        if let Ok(mut p) = self.progress.lock() {
            p.items_done += 1;
            p.bytes_done += bytes;
        }
    }

    fn error(&self, msg: String) {
        if let Ok(mut p) = self.progress.lock() {
            p.errors.push(msg);
        }
    }

    /// Copy a file or folder tree. Returns true if everything was copied.
    fn copy_tree(&self, src: &Path, dst: &Path) -> bool {
        if self.cancelled() {
            return false;
        }
        self.status(src);
        let meta = match fs::metadata(src) {
            Ok(m) => m,
            Err(e) => {
                self.error(format!("{}: {e}", src.display()));
                return false;
            }
        };
        if meta.is_dir() {
            if let Err(e) = fs::create_dir_all(dst) {
                self.error(format!("{}: {e}", dst.display()));
                return false;
            }
            let mut ok = true;
            match fs::read_dir(src) {
                Ok(rd) => {
                    for de in rd.flatten() {
                        if !self.copy_tree(&de.path(), &dst.join(de.file_name())) {
                            ok = false;
                        }
                        if self.cancelled() {
                            return false;
                        }
                    }
                }
                Err(e) => {
                    self.error(format!("{}: {e}", src.display()));
                    ok = false;
                }
            }
            self.done_item(0);
            ok
        } else {
            if dst.exists() {
                if self.policy == Conflict::Skip {
                    return true;
                }
                clear_readonly(dst);
            }
            match fs::copy(src, dst) {
                Ok(n) => {
                    self.done_item(n);
                    true
                }
                Err(e) => {
                    self.error(format!("{}: {e}", src.display()));
                    false
                }
            }
        }
    }

    fn remove_tree(&self, p: &Path) -> io::Result<()> {
        let meta = fs::symlink_metadata(p)?;
        if meta.is_dir() {
            fs::remove_dir_all(p)
        } else {
            clear_readonly(p);
            fs::remove_file(p)
        }
    }

    fn copy_or_move(&self, sources: &[PathBuf], dest: &Path, is_move: bool) {
        for src in sources {
            if self.cancelled() {
                break;
            }
            let Some(name) = src.file_name() else {
                self.error(format!("Cannot {} a drive root: {}", if is_move { "move" } else { "copy" }, src.display()));
                continue;
            };
            let parent_is_dest = src.parent().is_some_and(|p| same_path(p, dest));
            if src.is_dir() && is_within(dest, src) && !parent_is_dest {
                self.error(format!("Cannot put {} inside itself.", src.display()));
                continue;
            }
            let mut target = dest.join(name);
            if parent_is_dest {
                if is_move {
                    continue; // moving onto itself: nothing to do
                }
                target = unique_copy_name(dest, &name.to_string_lossy());
            }

            if is_move {
                self.status(src);
                if target.exists() {
                    if self.policy == Conflict::Skip {
                        continue;
                    }
                    if !(src.is_dir() && target.is_dir()) {
                        if let Err(e) = self.remove_tree(&target) {
                            self.error(format!("{}: {e}", target.display()));
                            continue;
                        }
                    }
                }
                if !target.exists() && fs::rename(src, &target).is_ok() {
                    self.done_item(0);
                    continue;
                }
                // Different volume, or merging into an existing folder: copy, then delete.
                if self.copy_tree(src, &target) && !self.cancelled() {
                    if let Err(e) = self.remove_tree(src) {
                        self.error(format!("{}: {e}", src.display()));
                    }
                }
            } else {
                self.copy_tree(src, &target);
            }
        }
    }

    fn delete(&self, sources: &[PathBuf], permanent: bool) {
        if permanent {
            for s in sources {
                if self.cancelled() {
                    break;
                }
                self.status(s);
                match self.remove_tree(s) {
                    Ok(()) => self.done_item(0),
                    Err(e) => self.error(format!("{}: {e}", s.display())),
                }
            }
        } else {
            if let Some(first) = sources.first() {
                self.status(first);
            }
            if let Err(e) = trash::delete_all(sources) {
                self.error(format!("Could not move to the Recycle Bin: {e}"));
            } else if let Ok(mut p) = self.progress.lock() {
                p.items_done += sources.len() as u64;
            }
        }
    }
}

fn clear_readonly(p: &Path) {
    if let Ok(meta) = fs::metadata(p) {
        let mut perm = meta.permissions();
        if perm.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            let _ = fs::set_permissions(p, perm);
        }
    }
}

pub fn start(
    kind: OpKind,
    sources: Vec<PathBuf>,
    dest: Option<PathBuf>,
    policy: Conflict,
    ctx: eframe::egui::Context,
) -> Job {
    let progress = Arc::new(Mutex::new(Progress::default()));
    let cancel = Arc::new(AtomicBool::new(false));
    let worker = Worker { progress: progress.clone(), cancel: cancel.clone(), policy, ctx };
    let d = dest.clone();
    std::thread::spawn(move || {
        match kind {
            OpKind::Copy => worker.copy_or_move(&sources, d.as_deref().unwrap(), false),
            OpKind::Move => worker.copy_or_move(&sources, d.as_deref().unwrap(), true),
            OpKind::Delete { permanent } => worker.delete(&sources, permanent),
        }
        if let Ok(mut p) = worker.progress.lock() {
            p.finished = true;
        }
        worker.ctx.request_repaint();
    });
    Job { kind, dest, progress, cancel }
}

/// Names in `sources` that already exist in `dest` (excluding items already in `dest`).
pub fn conflicts(sources: &[PathBuf], dest: &Path) -> Vec<String> {
    sources
        .iter()
        .filter(|s| !s.parent().is_some_and(|p| same_path(p, dest)))
        .filter_map(|s| s.file_name())
        .filter(|n| dest.join(n).exists())
        .map(|n| n.to_string_lossy().into_owned())
        .collect()
}

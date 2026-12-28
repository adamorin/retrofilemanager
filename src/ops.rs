//! File operations that run on a background thread with progress reporting.

use std::collections::HashSet;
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
            // An entry that cannot be read fails the whole folder. Leaving it out would let a
            // move delete something that was never copied.
            let entries = match fs::read_dir(src).and_then(|rd| rd.collect::<io::Result<Vec<_>>>()) {
                Ok(v) => v,
                Err(e) => {
                    self.error(format!("{}: {e}", src.display()));
                    return false;
                }
            };
            let mut ok = true;
            for de in entries {
                if !self.copy_tree(&de.path(), &dst.join(de.file_name())) {
                    ok = false;
                }
                if self.cancelled() {
                    return false;
                }
            }
            self.done_item(0);
            ok
        } else {
            if self.policy == Conflict::Skip && occupied(dst) {
                return false; // not copied, so a move must keep the source
            }
            match copy_file(src, dst) {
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
        let verb = if is_move { "move" } else { "copy" };
        let mut names = HashSet::new();
        for src in sources {
            if self.cancelled() {
                break;
            }
            let Some(name) = src.file_name() else {
                self.error(format!("Cannot {verb} a drive root: {}", src.display()));
                continue;
            };
            let parent_is_dest = src.parent().is_some_and(|p| same_path(p, dest));
            if parent_is_dest && is_move {
                continue; // moving onto itself: nothing to do
            }
            if src.is_dir() && (is_within(dest, src) || is_within(&real_path(dest), &real_path(src))) {
                self.error(format!("Cannot put {} inside itself.", src.display()));
                continue;
            }
            let target = if parent_is_dest {
                unique_copy_name(dest, &name.to_string_lossy())
            } else {
                dest.join(name)
            };
            // Two sources with one name: the second must not replace the first.
            if !parent_is_dest && !names.insert(name.to_string_lossy().to_lowercase()) {
                self.error(format!(
                    "Did not {verb} {}: another item with the same name was just put there.",
                    src.display()
                ));
                continue;
            }
            if occupied(&target) && self.policy == Conflict::Overwrite {
                // Also true when both are one item reached by two paths, such as through a junction.
                let (s, t) = (real_path(src), real_path(&target));
                if is_within(&s, &t) || is_within(&t, &s) {
                    self.error(format!(
                        "Cannot {verb} {} onto {}: they are the same item, or one contains the other.",
                        src.display(),
                        target.display()
                    ));
                    continue;
                }
            }
            if is_move {
                self.move_item(src, &target);
            } else {
                self.copy_tree(src, &target);
            }
        }
    }

    /// Move one item. An item it replaces is set aside first and deleted only when the new one is
    /// completely in place; if the move fails or is cancelled, it is put back.
    fn move_item(&self, src: &Path, target: &Path) {
        self.status(src);
        let exists = occupied(target);
        if exists && self.policy == Conflict::Skip {
            return;
        }
        let merge = exists && src.is_dir() && target.is_dir();
        let mut aside = None;
        if exists && !merge {
            let spare = spare_name(target);
            if let Err(e) = fs::rename(target, &spare) {
                self.error(format!("{}: {e}", target.display()));
                return;
            }
            aside = Some(spare);
        }

        let renamed = !merge && fs::rename(src, target).is_ok();
        // Different volume, or merging into an existing folder: copy, then delete.
        let moved = renamed || (self.copy_tree(src, target) && !self.cancelled());

        if let Some(spare) = aside {
            if moved {
                if let Err(e) = self.remove_tree(&spare) {
                    self.error(format!("The replaced item could not be deleted. It is now {}: {e}", spare.display()));
                }
            } else {
                // Whatever is at the target now is our own incomplete copy; the source is intact.
                let cleared = if occupied(target) { self.remove_tree(target) } else { Ok(()) };
                if let Err(e) = cleared.and_then(|()| fs::rename(&spare, target)) {
                    self.error(format!(
                        "{} could not be put back. It is now {}: {e}",
                        target.display(),
                        spare.display()
                    ));
                }
            }
        }
        if renamed {
            self.done_item(0);
        } else if moved {
            if let Err(e) = self.remove_tree(src) {
                self.error(format!("{}: {e}", src.display()));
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

/// True if something has this name, including a link whose target is missing.
fn occupied(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// The path with links and short names resolved, or the path itself if that is not possible.
fn real_path(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// An unused name in the same folder as `p`, for something that is only there for a moment.
fn spare_name(p: &Path) -> PathBuf {
    let mut n = 0;
    loop {
        let c = p.with_file_name(format!("~winfile-{}-{n}.tmp", std::process::id()));
        if !occupied(&c) {
            return c;
        }
        n += 1;
    }
}

/// Copy a file under a temporary name, then swap it in. A copy that fails halfway leaves neither
/// a damaged file nor the loss of the one it was to replace.
fn copy_file(src: &Path, dst: &Path) -> io::Result<u64> {
    if dst.is_dir() {
        return Err(io::Error::other("a folder with the same name is in the way"));
    }
    let tmp = spare_name(dst);
    let result = fs::copy(src, &tmp).and_then(|n| {
        let old = fs::metadata(dst).map(|m| m.permissions()).ok();
        clear_readonly(dst);
        fs::rename(&tmp, dst).map(|()| n).inspect_err(|_| {
            if let Some(perm) = old {
                let _ = fs::set_permissions(dst, perm);
            }
        })
    });
    if result.is_err() && occupied(&tmp) {
        clear_readonly(&tmp);
        let _ = fs::remove_file(&tmp);
    }
    result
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
        .filter(|n| occupied(&dest.join(n)))
        .map(|n| n.to_string_lossy().into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    /// A temporary folder that is removed when the test ends.
    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("winfile-rs-test-{}-{n}", std::process::id()));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }

        /// Create a file, and the folders above it.
        fn file(&self, rel: &str, text: &str) -> PathBuf {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, text).unwrap();
            p
        }

        /// Every file below the folder as "path=content", sorted.
        fn files(&self) -> Vec<String> {
            fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
                for e in fs::read_dir(dir).unwrap() {
                    let p = e.unwrap().path();
                    if p.is_dir() {
                        walk(root, &p, out);
                    } else {
                        let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                        out.push(format!("{rel}={}", fs::read_to_string(&p).unwrap()));
                    }
                }
            }
            let mut out = Vec::new();
            walk(&self.0, &self.0, &mut out);
            out.sort();
            out
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Open a file so that nobody else can read, move or delete it.
    #[cfg(windows)]
    fn lock(p: &Path) -> fs::File {
        open_shared(p, 0)
    }

    /// Open a file with a Windows share mode: 1 lets others read it, but not move or delete it.
    #[cfg(windows)]
    fn open_shared(p: &Path, mode: u32) -> fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new().read(true).share_mode(mode).open(p).unwrap()
    }

    /// Run an operation to its end and return the errors it reported.
    fn run(src: &Path, dest: &Path, is_move: bool, policy: Conflict) -> Vec<String> {
        run_all(&[src.to_path_buf()], dest, is_move, policy)
    }

    fn run_all(sources: &[PathBuf], dest: &Path, is_move: bool, policy: Conflict) -> Vec<String> {
        let w = Worker {
            progress: Default::default(),
            cancel: Default::default(),
            policy,
            ctx: Default::default(),
        };
        w.copy_or_move(sources, dest, is_move);
        let p = w.progress.lock().unwrap();
        p.errors.clone()
    }

    #[test]
    fn move_replaces_an_existing_file() {
        let t = Temp::new();
        let src = t.file("a/f.txt", "new");
        t.file("b/f.txt", "old");
        assert!(run(&src, &t.0.join("b"), true, Conflict::Overwrite).is_empty());
        assert_eq!(t.files(), ["b/f.txt=new"]);
    }

    #[test]
    fn copy_replaces_an_existing_read_only_file() {
        let t = Temp::new();
        let src = t.file("a/f.txt", "new");
        let old = t.file("b/f.txt", "old");
        let mut perm = fs::metadata(&old).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(&old, perm).unwrap();
        assert!(run(&src, &t.0.join("b"), false, Conflict::Overwrite).is_empty());
        assert_eq!(t.files(), ["a/f.txt=new", "b/f.txt=new"]);
    }

    #[test]
    #[cfg(windows)]
    fn failed_move_keeps_both_files() {
        let t = Temp::new();
        let src = t.file("a/f.txt", "new");
        t.file("b/f.txt", "old");
        let held = lock(&src);
        assert_eq!(run(&src, &t.0.join("b"), true, Conflict::Overwrite).len(), 1);
        drop(held);
        assert_eq!(t.files(), ["a/f.txt=new", "b/f.txt=old"]);
    }

    #[test]
    #[cfg(windows)]
    fn failed_move_over_a_folder_restores_the_folder() {
        let t = Temp::new();
        let src = t.file("a/x", "file");
        t.file("b/x/inner.txt", "precious");
        let held = lock(&src);
        assert!(!run(&src, &t.0.join("b"), true, Conflict::Overwrite).is_empty());
        drop(held);
        assert_eq!(t.files(), ["a/x=file", "b/x/inner.txt=precious"]);
    }

    #[test]
    #[cfg(windows)]
    fn folder_that_cannot_be_copied_completely_is_not_deleted() {
        let t = Temp::new();
        t.file("a/dir/1.txt", "1");
        let locked = t.file("a/dir/2.txt", "2");
        t.file("b/dir/0.txt", "0"); // exists, so the move merges by copying
        let held = lock(&locked);
        assert!(!run(&t.0.join("a/dir"), &t.0.join("b"), true, Conflict::Overwrite).is_empty());
        drop(held);
        assert_eq!(t.files(), ["a/dir/1.txt=1", "a/dir/2.txt=2", "b/dir/0.txt=0", "b/dir/1.txt=1"]);
    }

    #[test]
    fn file_inside_a_folder_of_the_same_name_cannot_replace_it() {
        let t = Temp::new();
        let src = t.file("foo/foo", "me");
        t.file("foo/other.txt", "other");
        assert_eq!(run(&src, &t.0, true, Conflict::Overwrite).len(), 1);
        assert_eq!(t.files(), ["foo/foo=me", "foo/other.txt=other"]);
    }

    #[test]
    fn folder_inside_a_folder_of_the_same_name_cannot_replace_it() {
        let t = Temp::new();
        t.file("foo/foo/foo/deep.txt", "deep");
        assert_eq!(run(&t.0.join("foo/foo"), &t.0, true, Conflict::Overwrite).len(), 1);
        assert_eq!(t.files(), ["foo/foo/foo/deep.txt=deep"]);
    }

    #[test]
    fn skip_existing_leaves_both_files() {
        for is_move in [false, true] {
            let t = Temp::new();
            let src = t.file("a/f.txt", "new");
            t.file("b/f.txt", "old");
            assert!(run(&src, &t.0.join("b"), is_move, Conflict::Skip).is_empty());
            assert_eq!(t.files(), ["a/f.txt=new", "b/f.txt=old"]);
        }
    }

    #[test]
    fn moving_a_folder_merges_it_into_an_existing_one() {
        let t = Temp::new();
        t.file("a/dir/both.txt", "new");
        t.file("a/dir/sub/n.txt", "n");
        t.file("b/dir/both.txt", "old");
        t.file("b/dir/kept.txt", "kept");
        assert!(run(&t.0.join("a/dir"), &t.0.join("b"), true, Conflict::Overwrite).is_empty());
        assert_eq!(t.files(), ["b/dir/both.txt=new", "b/dir/kept.txt=kept", "b/dir/sub/n.txt=n"]);
    }

    #[test]
    fn a_folder_cannot_be_moved_into_itself() {
        let t = Temp::new();
        t.file("d/sub/f.txt", "f");
        assert_eq!(run(&t.0.join("d"), &t.0.join("d/sub"), true, Conflict::Overwrite).len(), 1);
        assert_eq!(t.files(), ["d/sub/f.txt=f"]);
    }

    #[test]
    #[cfg(windows)]
    fn failed_copy_keeps_the_old_file_and_leaves_no_temporary_file() {
        let t = Temp::new();
        let src = t.file("a/f.txt", "new");
        let old = t.file("b/f.txt", "old");
        // The copy is made, but the old file cannot be replaced while it is open.
        let held = open_shared(&old, 1);
        assert_eq!(run(&src, &t.0.join("b"), false, Conflict::Overwrite).len(), 1);
        drop(held);
        assert_eq!(t.files(), ["a/f.txt=new", "b/f.txt=old"]);
    }

    #[test]
    #[cfg(windows)]
    fn move_that_has_to_copy_replaces_the_old_file() {
        let t = Temp::new();
        let src = t.file("a/f.txt", "new");
        t.file("b/f.txt", "old");
        // Renaming and deleting the source fail, copying works: like a move between drives.
        let held = open_shared(&src, 1);
        assert_eq!(run(&src, &t.0.join("b"), true, Conflict::Overwrite).len(), 1);
        drop(held);
        assert_eq!(t.files(), ["a/f.txt=new", "b/f.txt=new"]);
    }

    #[test]
    #[cfg(windows)]
    fn moving_onto_itself_through_a_junction_changes_nothing() {
        let t = Temp::new();
        t.file("a/f.txt", "f");
        t.file("a/dir/g.txt", "g");
        let link = t.0.join("link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&link, &t.0.join("a")])
            .output()
            .unwrap();
        assert!(made.status.success());
        for name in ["f.txt", "dir"] {
            for is_move in [true, false] {
                assert_eq!(run(&link.join(name), &t.0.join("a"), is_move, Conflict::Overwrite).len(), 1);
            }
        }
        fs::remove_dir(&link).unwrap();
        assert_eq!(t.files(), ["a/dir/g.txt=g", "a/f.txt=f"]);
    }

    #[test]
    fn two_sources_with_one_name_do_not_replace_each_other() {
        let t = Temp::new();
        let both = [t.file("a/f.txt", "1"), t.file("b/F.txt", "2")];
        fs::create_dir(t.0.join("c")).unwrap();
        assert_eq!(run_all(&both, &t.0.join("c"), true, Conflict::Overwrite).len(), 1);
        assert_eq!(t.files(), ["b/F.txt=2", "c/f.txt=1"]);
    }
}

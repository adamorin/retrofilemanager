//! One directory window: caption, drive bar, path bar, folder tree and contents list.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{
    self, Align, Align2, CentralPanel, Id, Key, Modifiers, Rect,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::compare::{CmpMap, CmpState};
use crate::fsutil::{self, DriveInfo, Entry, path_key, same_path};
use crate::pins::Pins;
use crate::splitter::Splitter;
use crate::theme::{self, pal};

/// What is carried while dragging files with the mouse.
#[derive(Clone, Debug)]
pub struct DragPayload {
    pub sources: Vec<PathBuf>,
}

impl DragPayload {
    /// Can these items be dropped into `dest`?
    pub fn can_drop_on(&self, dest: &Path) -> bool {
        if self.sources.is_empty() {
            return false;
        }
        // Not into one of the dragged folders (or below them).
        if self.sources.iter().any(|s| fsutil::is_within(dest, s)) {
            return false;
        }
        // Not back into the folder they already live in.
        !self.sources.iter().all(|s| s.parent().is_some_and(|p| same_path(p, dest)))
    }
}

/// Requests a pane makes to the application.
#[derive(Debug)]
pub enum Cmd {
    Drop { sources: Vec<PathBuf>, dest: PathBuf },
    Open(PathBuf),
    OpenInOther(PathBuf),
    CopyToOther(Vec<PathBuf>),
    MoveToOther(Vec<PathBuf>),
    Rename(PathBuf),
    Delete(Vec<PathBuf>),
    NewFolder(PathBuf),
    Properties(PathBuf),
    CopyPath(Vec<PathBuf>),
    ClipCopy(Vec<PathBuf>),
    ClipCut(Vec<PathBuf>),
    Paste(PathBuf),
    ClosePane(usize),
    Pin(PathBuf),
    Unpin(PathBuf),
    /// Move a pin one place up (true) or down (false).
    ShiftPin(PathBuf, bool),
    TogglePins,
    Message(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortKey {
    Name,
    Type,
    Size,
    Date,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewMode {
    TreeAndDir,
    TreeOnly,
    DirOnly,
}

pub struct FrameIn<'a> {
    pub active: bool,
    pub drives: &'a [DriveInfo],
    pub cmp: Option<&'a CmpMap>,
    pub can_close: bool,
    pub clipboard: bool,
    pub pins: &'a Pins,
}

#[derive(Default)]
pub struct FrameOut {
    pub cmds: Vec<Cmd>,
    /// The folder a dragged payload is currently hovering over (for the drag cursor/label).
    pub hover_dest: Option<PathBuf>,
    /// A folder is being dragged over the "Pinned" header: dropping it there pins it.
    pub hover_pin: bool,
}

// ------------------------------------------------------------------ tree

pub struct TreeNode {
    pub name: String,
    pub path: PathBuf,
    pub children: Option<Vec<TreeNode>>,
    pub expanded: bool,
    pub has_children: bool,
}

impl TreeNode {
    fn new(name: String, path: PathBuf, show_hidden: bool) -> Self {
        let has_children = fsutil::has_subdirs(&path, show_hidden);
        Self { name, path, children: None, expanded: false, has_children }
    }

    fn root(path: PathBuf, show_hidden: bool) -> Self {
        let name = path.to_string_lossy().into_owned();
        let mut n = Self::new(name, path, show_hidden);
        n.has_children = true;
        n.expanded = true;
        n
    }

    fn load(&mut self, show_hidden: bool) {
        if self.children.is_none() {
            let kids: Vec<TreeNode> = fsutil::list_subdirs(&self.path, show_hidden)
                .into_iter()
                .map(|(n, p)| TreeNode::new(n, p, show_hidden))
                .collect();
            self.has_children = !kids.is_empty();
            self.children = Some(kids);
        }
    }

    /// Re-read the sub folders, keeping the state of the ones that still exist.
    fn refresh(&mut self, show_hidden: bool, recursive: bool) {
        match self.children.take() {
            Some(old) => {
                let mut old: HashMap<String, TreeNode> =
                    old.into_iter().map(|n| (path_key(&n.path), n)).collect();
                let kids: Vec<TreeNode> = fsutil::list_subdirs(&self.path, show_hidden)
                    .into_iter()
                    .map(|(n, p)| match old.remove(&path_key(&p)) {
                        Some(mut node) => {
                            node.name = n;
                            if recursive || node.children.is_none() {
                                node.refresh(show_hidden, recursive);
                            }
                            node
                        }
                        None => TreeNode::new(n, p, show_hidden),
                    })
                    .collect();
                self.has_children = !kids.is_empty();
                self.children = Some(kids);
            }
            None => self.has_children = fsutil::has_subdirs(&self.path, show_hidden),
        }
    }

    fn find_mut(&mut self, key: &str) -> Option<&mut TreeNode> {
        let k = path_key(&self.path);
        if k == key {
            return Some(self);
        }
        if !key.starts_with(&format!("{k}\\")) {
            return None;
        }
        for c in self.children.as_mut()?.iter_mut() {
            if let Some(f) = c.find_mut(key) {
                return Some(f);
            }
        }
        None
    }

    /// Expand every folder between this node and `target`.
    fn expand_to(&mut self, target: &Path, show_hidden: bool) {
        let key = path_key(target);
        let mut node = self;
        loop {
            if path_key(&node.path) == key {
                return;
            }
            node.load(show_hidden);
            node.expanded = true;
            let kids = node.children.as_mut().unwrap();
            let next = kids.iter().position(|c| {
                let ck = path_key(&c.path);
                key == ck || key.starts_with(&format!("{ck}\\"))
            });
            match next {
                Some(i) => node = &mut kids[i],
                None => return,
            }
        }
    }

    /// Expand the whole branch, visiting at most `budget` folders.
    fn expand_all(&mut self, show_hidden: bool, budget: &mut usize) {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        self.load(show_hidden);
        self.expanded = true;
        if let Some(kids) = self.children.as_mut() {
            for k in kids {
                k.expand_all(show_hidden, budget);
            }
        }
    }

    fn collapse_all(&mut self) {
        self.expanded = false;
        if let Some(kids) = self.children.as_mut() {
            for k in kids {
                k.collapse_all();
            }
        }
    }
}

enum TreeAct {
    Select(PathBuf),
    Toggle(PathBuf),
}

struct TreeCtx<'a> {
    current_key: String,
    show_hidden: bool,
    highlight_active: bool,
    scroll_to_current: bool,
    visible: Vec<PathBuf>,
    acts: Vec<TreeAct>,
    out: &'a mut FrameOut,
    clipboard: bool,
    pins: &'a Pins,
}

const INDENT: f32 = 16.0;

fn tree_rows(ui: &mut Ui, node: &mut TreeNode, depth: usize, lines: &mut Vec<bool>, last: bool, tc: &mut TreeCtx) {
    let modern = pal().skin == theme::Skin::Modern;
    let is_current = path_key(&node.path) == tc.current_key;
    let text_color = if is_current && tc.highlight_active { pal().sel_text } else { pal().text };
    let galley = ui.painter().layout_no_wrap(node.name.clone(), theme::font(), text_color);
    let base_x = 4.0;
    let cx = |d: usize| base_x + d as f32 * INDENT + 6.0;
    let icon_x = base_x + depth as f32 * INDENT + 13.0;
    let text_x = icon_x + 20.0;
    let width = (text_x + galley.size().x + 8.0).max(ui.available_width());
    let (rect, resp) = ui.allocate_exact_size(vec2(width, pal().row_h), Sense::click());
    tc.visible.push(node.path.clone());
    if is_current && tc.scroll_to_current {
        ui.scroll_to_rect(rect, Some(Align::Center));
    }

    // Drag and drop onto a folder in the tree.
    let mut drop_hover = false;
    if let Some(pl) = resp.dnd_hover_payload::<DragPayload>()
        && pl.can_drop_on(&node.path)
    {
        drop_hover = true;
        tc.out.hover_dest = Some(node.path.clone());
        if let Some(pl) = resp.dnd_release_payload::<DragPayload>() {
            tc.out.cmds.push(Cmd::Drop { sources: pl.sources.clone(), dest: node.path.clone() });
        }
    }

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let o = rect.min;
        let cy = rect.center().y;
        // The Modern skin has no branch lines.
        let line = if modern { Stroke::NONE } else { Stroke::new(1.0, pal().line) };
        if modern {
            theme::row_background(p, rect, is_current, tc.highlight_active, resp.hovered());
        }
        for (j, &anc_last) in lines.iter().enumerate() {
            if !anc_last {
                let x = o.x + cx(j);
                p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], line);
            }
        }
        if depth > 0 {
            let x = o.x + cx(depth - 1);
            p.line_segment([pos2(x, rect.top()), pos2(x, if last { cy } else { rect.bottom() })], line);
            p.line_segment([pos2(x, cy), pos2(o.x + icon_x, cy)], line);
        }
        if node.has_children {
            if node.expanded {
                let x = o.x + cx(depth);
                p.line_segment([pos2(x, cy), pos2(x, rect.bottom())], line);
            }
            theme::expander(p, pos2(o.x + cx(depth), cy), node.expanded);
        }
        let icon = Rect::from_min_size(pos2(o.x + icon_x, cy - 8.0), vec2(16.0, 16.0));
        theme::folder_icon(p, icon, is_current);
        let text_y = cy - galley.size().y / 2.0;
        let trect = Rect::from_min_size(pos2(o.x + text_x - 2.0, text_y - 1.0), galley.size() + vec2(4.0, 2.0));
        if is_current && !modern {
            p.rect_filled(trect, 0.0, if tc.highlight_active { pal().sel_bg } else { pal().face });
        }
        if drop_hover {
            theme::drop_outline(p, trect.expand(1.0));
        }
        p.galley(pos2(o.x + text_x, text_y), galley, text_color);
    }

    let on_expander = resp
        .interact_pointer_pos()
        .is_some_and(|pp| (pp.x - (rect.min.x + cx(depth))).abs() <= 6.0);
    if resp.clicked() {
        if on_expander && node.has_children {
            tc.acts.push(TreeAct::Toggle(node.path.clone()));
        } else {
            tc.acts.push(TreeAct::Select(node.path.clone()));
        }
    }
    if resp.double_clicked() && !on_expander {
        tc.acts.push(TreeAct::Toggle(node.path.clone()));
    }
    if resp.secondary_clicked() {
        tc.acts.push(TreeAct::Select(node.path.clone()));
    }
    let path = node.path.clone();
    let is_root = depth == 0;
    let clip = tc.clipboard;
    let pins = tc.pins;
    let out = &mut *tc.out;
    resp.context_menu(|ui| {
        folder_menu(ui, &path, is_root, clip, pins, out);
    });

    if node.expanded {
        node.load(tc.show_hidden);
        if depth > 0 {
            lines.push(last);
        }
        if let Some(kids) = node.children.as_mut() {
            let n = kids.len();
            for (i, c) in kids.iter_mut().enumerate() {
                tree_rows(ui, c, depth + 1, lines, i + 1 == n, tc);
            }
        }
        if depth > 0 {
            lines.pop();
        }
    }
}

/// "Pin" or "Unpin", whichever applies to `path`.
fn pin_item(ui: &mut Ui, path: &Path, pins: &Pins, out: &mut FrameOut) {
    if pins.contains(path) {
        if ui.button("Unpin from Top of Tree").clicked() {
            out.cmds.push(Cmd::Unpin(path.to_path_buf()));
        }
    } else if ui.button("Pin to Top of Tree").clicked() {
        out.cmds.push(Cmd::Pin(path.to_path_buf()));
    }
}

fn folder_menu(ui: &mut Ui, path: &Path, is_root: bool, clipboard: bool, pins: &Pins, out: &mut FrameOut) {
    if ui.button("Open in Other Pane").clicked() {
        out.cmds.push(Cmd::OpenInOther(path.to_path_buf()));
    }
    if ui.button("Open with Shell").clicked() {
        out.cmds.push(Cmd::Open(path.to_path_buf()));
    }
    pin_item(ui, path, pins, out);
    ui.separator();
    if !is_root {
        if ui.button("Copy to Other Pane").clicked() {
            out.cmds.push(Cmd::CopyToOther(vec![path.to_path_buf()]));
        }
        if ui.button("Move to Other Pane").clicked() {
            out.cmds.push(Cmd::MoveToOther(vec![path.to_path_buf()]));
        }
        ui.separator();
        if ui.button("Copy").clicked() {
            out.cmds.push(Cmd::ClipCopy(vec![path.to_path_buf()]));
        }
        if ui.button("Cut").clicked() {
            out.cmds.push(Cmd::ClipCut(vec![path.to_path_buf()]));
        }
    }
    if ui.add_enabled(clipboard, egui::Button::new("Paste")).clicked() {
        out.cmds.push(Cmd::Paste(path.to_path_buf()));
    }
    ui.separator();
    if ui.button("Create Directory...").clicked() {
        out.cmds.push(Cmd::NewFolder(path.to_path_buf()));
    }
    if !is_root {
        if ui.button("Rename...").clicked() {
            out.cmds.push(Cmd::Rename(path.to_path_buf()));
        }
        if ui.button("Delete").clicked() {
            out.cmds.push(Cmd::Delete(vec![path.to_path_buf()]));
        }
    }
    ui.separator();
    if ui.button("Copy Path").clicked() {
        out.cmds.push(Cmd::CopyPath(vec![path.to_path_buf()]));
    }
    if ui.button("Properties").clicked() {
        out.cmds.push(Cmd::Properties(path.to_path_buf()));
    }
}

// ------------------------------------------------------------------ panel

enum RowEv {
    Click(usize, Modifiers),
    Double(usize),
    Secondary(usize),
    DragStart(usize),
}

pub struct DirPanel {
    pub index: usize,
    pub tree: TreeNode,
    pub current: PathBuf,
    pub entries: Vec<Entry>,
    pub error: Option<String>,
    pub selected: HashSet<String>,
    pub focus: Option<usize>,
    anchor: Option<usize>,
    pub sort: SortKey,
    pub sort_desc: bool,
    pub view: ViewMode,
    pub show_hidden: bool,
    /// Bumped whenever `entries` changes (used to cache comparisons).
    pub generation: u64,
    /// The tree's share of the width.
    pub tree_share: f32,
    /// Where the tree was drawn, for the layout tests.
    #[cfg(test)]
    pub tree_rect: Rect,
    /// Keyboard focus is in the tree (true) or in the contents list (false).
    pub tree_focused: bool,
    pub disk: Option<(u64, u64)>,
    dir_mtime: Option<SystemTime>,
    last_check: Instant,
    path_text: String,
    scroll_to_focus: bool,
    tree_scroll_to_current: bool,
    tree_visible: Vec<PathBuf>,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    last_dir_on_drive: HashMap<char, PathBuf>,
    type_ahead: (String, Instant),
    list_scroll: (f32, f32),
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn drive_letter(p: &Path) -> Option<char> {
    let s = p.to_string_lossy();
    let mut c = s.chars();
    match (c.next(), c.next()) {
        (Some(l), Some(':')) => Some(l.to_ascii_uppercase()),
        _ => None,
    }
}

fn normalize(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy().to_string();
    // "C:" means the current dir on C: to Windows; we always want the root.
    if s.len() == 2 && s.ends_with(':') {
        return PathBuf::from(format!("{s}\\"));
    }
    p
}

impl DirPanel {
    pub fn new(index: usize, path: PathBuf, show_hidden: bool) -> Self {
        let path = normalize(path);
        let root = fsutil::root_of(&path);
        let mut p = Self {
            index,
            tree: TreeNode::root(root, show_hidden),
            current: path.clone(),
            entries: Vec::new(),
            error: None,
            selected: HashSet::new(),
            focus: None,
            anchor: None,
            sort: SortKey::Name,
            sort_desc: false,
            view: ViewMode::TreeAndDir,
            show_hidden,
            generation: 0,
            tree_share: 0.36,
            #[cfg(test)]
            tree_rect: Rect::ZERO,
            tree_focused: false,
            disk: None,
            dir_mtime: None,
            last_check: Instant::now(),
            path_text: String::new(),
            scroll_to_focus: false,
            tree_scroll_to_current: true,
            tree_visible: Vec::new(),
            back: Vec::new(),
            forward: Vec::new(),
            last_dir_on_drive: HashMap::new(),
            type_ahead: (String::new(), Instant::now()),
            list_scroll: (0.0, 0.0),
        };
        p.go(path, false);
        p
    }

    pub fn navigate(&mut self, path: PathBuf) {
        self.go(path, true);
    }

    fn go(&mut self, path: PathBuf, record: bool) {
        let path = normalize(path);
        if record && !same_path(&path, &self.current) {
            self.back.push(self.current.clone());
            self.forward.clear();
        }
        let old = std::mem::replace(&mut self.current, path.clone());
        let root = fsutil::root_of(&path);
        if !same_path(&root, &self.tree.path) {
            self.tree = TreeNode::root(root, self.show_hidden);
        }
        self.tree.expand_to(&path, self.show_hidden);
        self.tree_scroll_to_current = true;
        self.read_entries();
        self.selected.clear();
        self.anchor = None;
        // Coming up from a sub folder: put the cursor on it.
        self.focus = self
            .entries
            .iter()
            .position(|e| !e.is_parent && same_path(&e.path, &old))
            .or(if self.entries.is_empty() { None } else { Some(0) });
        if let Some(f) = self.focus
            && !self.entries[f].is_parent
            && old.parent().is_some_and(|p| same_path(p, &path))
        {
            self.selected.insert(self.entries[f].name.clone());
            self.anchor = Some(f);
        }
        self.scroll_to_focus = true;
        if let Some(l) = drive_letter(&path) {
            self.last_dir_on_drive.insert(l, path.clone());
        }
        self.disk = fsutil::disk_space(&path);
    }

    fn read_entries(&mut self) {
        match fsutil::read_dir(&self.current, self.show_hidden) {
            Ok(e) => {
                self.entries = e;
                self.error = None;
            }
            Err(err) => {
                self.entries = self
                    .current
                    .parent()
                    .map(|p| Entry {
                        name: "..".into(),
                        path: p.to_path_buf(),
                        is_dir: true,
                        size: 0,
                        modified: None,
                        attrs: 0,
                        is_parent: true,
                    })
                    .into_iter()
                    .collect();
                self.error = Some(err.to_string());
            }
        }
        self.sort_entries();
        self.path_text = self.current.to_string_lossy().into_owned();
        self.dir_mtime = mtime(&self.current);
        self.last_check = Instant::now();
        self.generation += 1;
    }

    /// Re-read the folder, keeping the selection.
    pub fn reload(&mut self) {
        if !self.current.exists() {
            // The folder vanished: walk up to the nearest existing parent.
            let mut p = self.current.clone();
            while !p.exists() {
                match p.parent() {
                    Some(pp) => p = pp.to_path_buf(),
                    None => break,
                }
            }
            self.go(p, false);
            self.tree.refresh(self.show_hidden, true);
            return;
        }
        let focus_name = self.focus.and_then(|f| self.entries.get(f)).map(|e| e.name.clone());
        self.read_entries();
        let names: HashSet<&str> = self.entries.iter().map(|e| e.name.as_str()).collect();
        self.selected.retain(|n| names.contains(n.as_str()));
        self.focus = focus_name
            .and_then(|n| self.entries.iter().position(|e| e.name == n))
            .or(self.focus.map(|f| f.min(self.entries.len().saturating_sub(1))));
        self.disk = fsutil::disk_space(&self.current);
    }

    /// Reload contents and the whole tree.
    pub fn refresh_all(&mut self) {
        self.reload();
        self.tree.refresh(self.show_hidden, true);
    }

    pub fn set_show_hidden(&mut self, show: bool) {
        if self.show_hidden != show {
            self.show_hidden = show;
            self.refresh_all();
        }
    }

    /// Called every frame: reload if the folder changed on disk.
    pub fn poll_changes(&mut self) {
        if self.last_check.elapsed() < Duration::from_millis(1000) {
            return;
        }
        self.last_check = Instant::now();
        let m = mtime(&self.current);
        if m != self.dir_mtime || m.is_none() {
            self.reload();
            let key = path_key(&self.current);
            let sh = self.show_hidden;
            if let Some(n) = self.tree.find_mut(&key) {
                n.refresh(sh, false);
            }
        }
    }

    pub fn sort_entries(&mut self) {
        let key = self.sort;
        let desc = self.sort_desc;
        self.entries.sort_by(|a, b| {
            use std::cmp::Ordering::*;
            if a.is_parent != b.is_parent {
                return if a.is_parent { Less } else { Greater };
            }
            if a.is_dir != b.is_dir {
                return if a.is_dir { Less } else { Greater };
            }
            let o = match key {
                SortKey::Name => fsutil::cmp_names(&a.name, &b.name),
                SortKey::Type => a.ext_lower().cmp(&b.ext_lower()).then_with(|| fsutil::cmp_names(&a.name, &b.name)),
                SortKey::Size => b.size.cmp(&a.size).then_with(|| fsutil::cmp_names(&a.name, &b.name)),
                SortKey::Date => b.modified.cmp(&a.modified).then_with(|| fsutil::cmp_names(&a.name, &b.name)),
            };
            if desc { o.reverse() } else { o }
        });
    }

    pub fn set_sort(&mut self, key: SortKey) {
        if self.sort == key {
            self.sort_desc = !self.sort_desc;
        } else {
            self.sort = key;
            self.sort_desc = false;
        }
        let focus_name = self.focus.and_then(|f| self.entries.get(f)).map(|e| e.name.clone());
        self.sort_entries();
        self.focus = focus_name.and_then(|n| self.entries.iter().position(|e| e.name == n));
        self.generation += 1;
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|e| !e.is_parent && self.selected.contains(&e.name))
            .map(|e| e.path.clone())
            .collect()
    }

    /// What file commands act on: the selected items, or the current folder if the tree has focus.
    pub fn targets(&self) -> Vec<PathBuf> {
        if self.tree_focused {
            if self.current.parent().is_some() { vec![self.current.clone()] } else { vec![] }
        } else {
            self.selected_paths()
        }
    }

    pub fn select_all(&mut self) {
        self.selected = self.entries.iter().filter(|e| !e.is_parent).map(|e| e.name.clone()).collect();
        self.tree_focused = false;
    }

    pub fn select_names<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) {
        let want: HashSet<String> = names.into_iter().map(|s| s.to_lowercase()).collect();
        self.selected = self
            .entries
            .iter()
            .filter(|e| !e.is_parent && want.contains(&e.name.to_lowercase()))
            .map(|e| e.name.clone())
            .collect();
        self.focus = self.entries.iter().position(|e| self.selected.contains(&e.name)).or(self.focus);
        self.scroll_to_focus = true;
        self.tree_focused = false;
    }

    pub fn go_up(&mut self) {
        if let Some(p) = self.current.parent() {
            self.navigate(p.to_path_buf());
        }
    }

    pub fn go_back(&mut self) {
        if let Some(p) = self.back.pop() {
            self.forward.push(self.current.clone());
            self.go(p, false);
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(p) = self.forward.pop() {
            self.back.push(self.current.clone());
            self.go(p, false);
        }
    }

    // ---- tree commands (Tree menu)

    pub fn expand_one_level(&mut self) {
        let key = path_key(&self.current);
        let sh = self.show_hidden;
        if let Some(n) = self.tree.find_mut(&key) {
            n.load(sh);
            n.expanded = true;
        }
    }

    pub fn expand_branch(&mut self) {
        let key = path_key(&self.current);
        let sh = self.show_hidden;
        if let Some(n) = self.tree.find_mut(&key) {
            let mut budget = 2000;
            n.expand_all(sh, &mut budget);
        }
    }

    pub fn expand_all(&mut self) {
        let mut budget = 2000;
        self.tree.expand_all(self.show_hidden, &mut budget);
        self.tree_scroll_to_current = true;
    }

    pub fn collapse_branch(&mut self) {
        let key = path_key(&self.current);
        if let Some(n) = self.tree.find_mut(&key) {
            n.collapse_all();
            if n.path.parent().is_none() {
                n.expanded = true; // keep the root open
            }
        }
    }

    fn toggle_node(&mut self, path: &Path) {
        let key = path_key(path);
        let sh = self.show_hidden;
        let mut collapsed = false;
        if let Some(n) = self.tree.find_mut(&key) {
            if n.expanded && n.path.parent().is_some() {
                n.expanded = false;
                collapsed = true;
            } else {
                n.load(sh);
                n.expanded = true;
            }
        }
        // Collapsing a branch that contains the current folder selects the branch itself.
        if collapsed && fsutil::is_within(&self.current, path) && !same_path(&self.current, path) {
            self.navigate(path.to_path_buf());
        }
    }

    // ---- keyboard

    pub fn handle_keys(&mut self, ctx: &egui::Context, out: &mut FrameOut) {
        if self.tree_focused {
            self.tree_keys(ctx);
        } else {
            self.list_keys(ctx, out);
        }
        let back = ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Backspace) || i.consume_key(Modifiers::ALT, Key::ArrowUp)
        });
        if back {
            self.go_up();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowLeft)) {
            self.go_back();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowRight)) {
            self.go_forward();
        }
    }

    fn tree_keys(&mut self, ctx: &egui::Context) {
        let pos = self.tree_visible.iter().position(|p| same_path(p, &self.current));
        let (up, down, left, right, home, end, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowLeft),
                i.consume_key(Modifiers::NONE, Key::ArrowRight),
                i.consume_key(Modifiers::NONE, Key::Home),
                i.consume_key(Modifiers::NONE, Key::End),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        let Some(pos) = pos else { return };
        let n = self.tree_visible.len();
        let target = if up && pos > 0 {
            Some(pos - 1)
        } else if down && pos + 1 < n {
            Some(pos + 1)
        } else if home {
            Some(0)
        } else if end {
            Some(n - 1)
        } else {
            None
        };
        if let Some(t) = target {
            let p = self.tree_visible[t].clone();
            self.navigate(p);
            return;
        }
        let key = path_key(&self.current);
        let sh = self.show_hidden;
        if right {
            if let Some(node) = self.tree.find_mut(&key) {
                if node.expanded {
                    if let Some(first) = node.children.as_ref().and_then(|c| c.first()) {
                        let p = first.path.clone();
                        self.navigate(p);
                    }
                } else {
                    node.load(sh);
                    node.expanded = true;
                }
            }
        }
        if left {
            let expanded = self.tree.find_mut(&key).map(|n| n.expanded && n.path.parent().is_some());
            if expanded == Some(true) {
                let cur = self.current.clone();
                self.toggle_node(&cur);
            } else {
                self.go_up();
            }
        }
        if enter {
            let cur = self.current.clone();
            self.toggle_node(&cur);
        }
    }

    fn move_focus(&mut self, to: usize, extend: bool) {
        if self.entries.is_empty() {
            return;
        }
        let to = to.min(self.entries.len() - 1);
        self.focus = Some(to);
        if extend {
            let a = self.anchor.unwrap_or(to);
            let (lo, hi) = if a <= to { (a, to) } else { (to, a) };
            self.selected = self.entries[lo..=hi].iter().filter(|e| !e.is_parent).map(|e| e.name.clone()).collect();
        } else {
            self.anchor = Some(to);
            self.selected.clear();
            if !self.entries[to].is_parent {
                self.selected.insert(self.entries[to].name.clone());
            }
        }
        self.scroll_to_focus = true;
    }

    fn page_rows(&self) -> usize {
        ((self.list_scroll.1 / pal().row_h) as usize).saturating_sub(1).max(1)
    }

    fn list_keys(&mut self, ctx: &egui::Context, out: &mut FrameOut) {
        let n = self.entries.len();
        if n == 0 {
            return;
        }
        let cur = self.focus.unwrap_or(0);
        let page = self.page_rows();
        for (extend, mods) in [(false, Modifiers::NONE), (true, Modifiers::SHIFT)] {
            let (up, down, pgup, pgdn, home, end) = ctx.input_mut(|i| {
                (
                    i.consume_key(mods, Key::ArrowUp),
                    i.consume_key(mods, Key::ArrowDown),
                    i.consume_key(mods, Key::PageUp),
                    i.consume_key(mods, Key::PageDown),
                    i.consume_key(mods, Key::Home),
                    i.consume_key(mods, Key::End),
                )
            });
            let start = if self.focus.is_none() { Some(0) } else { None };
            let target = if up {
                Some(start.unwrap_or(cur.saturating_sub(1)))
            } else if down {
                Some(start.unwrap_or(cur + 1))
            } else if pgup {
                Some(cur.saturating_sub(page))
            } else if pgdn {
                Some(cur + page)
            } else if home {
                Some(0)
            } else if end {
                Some(n - 1)
            } else {
                None
            };
            if let Some(t) = target {
                self.move_focus(t, extend);
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space))
            && let Some(f) = self.focus
            && let Some(e) = self.entries.get(f)
            && !e.is_parent
        {
            let name = e.name.clone();
            if !self.selected.remove(&name) {
                self.selected.insert(name);
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            && let Some(f) = self.focus
        {
            self.activate(f, out);
        }
        // Type-ahead: jump to the first item starting with the typed letters.
        let typed: String = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(t) => Some(t.clone()),
                    _ => None,
                })
                .collect()
        });
        let typed: String = typed.chars().filter(|c| !c.is_control() && *c != ' ').collect();
        if !typed.is_empty() {
            if self.type_ahead.1.elapsed() > Duration::from_millis(900) {
                self.type_ahead.0.clear();
            }
            self.type_ahead.0.push_str(&typed.to_lowercase());
            self.type_ahead.1 = Instant::now();
            let prefix = self.type_ahead.0.clone();
            if let Some(i) = self
                .entries
                .iter()
                .position(|e| !e.is_parent && e.name.to_lowercase().starts_with(&prefix))
            {
                self.move_focus(i, false);
            }
        }
    }

    fn activate(&mut self, i: usize, out: &mut FrameOut) {
        let Some(e) = self.entries.get(i) else { return };
        if e.is_dir {
            let p = e.path.clone();
            self.navigate(p);
        } else {
            out.cmds.push(Cmd::Open(e.path.clone()));
        }
    }

    // ---- drawing

    pub fn ui(&mut self, ui: &mut Ui, fin: &FrameIn, out: &mut FrameOut) {
        theme::pane_frame().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let title = theme::folder_title(&self.current.to_string_lossy());
            let cap = theme::caption(ui, &title, fin.active);
            if fin.can_close
                && theme::close_box(ui, cap, Id::unique(("close-pane", self.index)))
                    .on_hover_text("Close this pane")
                    .clicked()
            {
                out.cmds.push(Cmd::ClosePane(self.index));
            }
            ui.add_space(3.0);
            self.drive_bar(ui, fin, out);
            ui.add_space(3.0);
            self.path_bar(ui, out);
            ui.add_space(3.0);

            match self.view {
                ViewMode::TreeAndDir => {
                    let splitter = Splitter {
                        id: Id::unique(("tree-split", self.index)),
                        side_by_side: true,
                        gap: 3.0,
                        min: [60.0, 80.0],
                    };
                    let mut share = self.tree_share;
                    splitter.show(ui, &mut share, |ui, i| match i {
                        0 => self.tree_ui(ui, fin, out),
                        _ => self.contents_ui(ui, fin, out),
                    });
                    self.tree_share = share;
                }
                ViewMode::TreeOnly => {
                    CentralPanel::no_frame().show(ui, |ui| self.tree_ui(ui, fin, out));
                }
                ViewMode::DirOnly => {
                    CentralPanel::no_frame().show(ui, |ui| self.contents_ui(ui, fin, out));
                }
            }
        });
    }

    fn drive_bar(&mut self, ui: &mut Ui, fin: &FrameIn, out: &mut FrameOut) {
        let cur_letter = drive_letter(&self.current);
        let mut goto: Option<PathBuf> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            for d in fin.drives {
                let (rect, resp) = ui.allocate_exact_size(vec2(38.0, 20.0), Sense::click());
                let selected = cur_letter == Some(d.letter);
                let dest = self.last_dir_on_drive.get(&d.letter).cloned().unwrap_or_else(|| d.root());
                let mut hover = false;
                if let Some(pl) = resp.dnd_hover_payload::<DragPayload>()
                    && pl.can_drop_on(&dest)
                {
                    hover = true;
                    out.hover_dest = Some(dest.clone());
                    if let Some(pl) = resp.dnd_release_payload::<DragPayload>() {
                        out.cmds.push(Cmd::Drop { sources: pl.sources.clone(), dest: dest.clone() });
                    }
                }
                let p = ui.painter();
                if selected || hover {
                    theme::drive_highlight(p, rect);
                }
                theme::drive_icon(p, Rect::from_min_size(rect.min + vec2(1.0, 3.0), vec2(22.0, 14.0)), d.kind);
                p.text(
                    pos2(rect.min.x + 29.0, rect.center().y),
                    Align2::CENTER_CENTER,
                    d.letter.to_ascii_lowercase(),
                    theme::font(),
                    pal().text,
                );
                let tip = if d.label.is_empty() { format!("{}:", d.letter) } else { format!("{}: [{}]", d.letter, d.label) };
                if resp.on_hover_text(tip).clicked() {
                    goto = Some(if selected { d.root() } else { dest });
                }
            }
            if let Some(d) = fin.drives.iter().find(|d| Some(d.letter) == cur_letter) {
                ui.add_space(8.0);
                let label = if d.label.is_empty() { format!("{}:", d.letter) } else { format!("{}: [{}]", d.letter, d.label.to_uppercase()) };
                ui.add(egui::Label::new(label).selectable(false));
            }
        });
        if let Some(p) = goto {
            self.navigate(p);
        }
    }

    fn path_bar(&mut self, ui: &mut Ui, out: &mut FrameOut) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
            if theme::button_sized(ui, "<", Some(22.0), false).on_hover_text("Back (Alt+Left)").clicked() {
                self.go_back();
            }
            if theme::button_sized(ui, ">", Some(22.0), false).on_hover_text("Forward (Alt+Right)").clicked() {
                self.go_forward();
            }
            if theme::button_sized(ui, "Up", Some(28.0), false).on_hover_text("Parent folder (Backspace)").clicked() {
                self.go_up();
            }
            ui.add_space(4.0);
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.path_text)
                    .desired_width(ui.available_width())
                    .margin(vec2(4.0, 3.0)),
            );
            if resp.lost_focus() {
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    let p = PathBuf::from(self.path_text.trim());
                    if p.is_dir() {
                        self.navigate(p);
                    } else if p.is_file() {
                        out.cmds.push(Cmd::Open(p));
                        self.path_text = self.current.to_string_lossy().into_owned();
                    } else {
                        out.cmds.push(Cmd::Message(format!("Cannot find \"{}\".", self.path_text.trim())));
                        self.path_text = self.current.to_string_lossy().into_owned();
                    }
                } else {
                    self.path_text = self.current.to_string_lossy().into_owned();
                }
            }
        });
    }

    fn tree_ui(&mut self, ui: &mut Ui, fin: &FrameIn, out: &mut FrameOut) {
        #[cfg(test)]
        {
            self.tree_rect = ui.max_rect();
        }
        theme::content_frame().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            if ui.rect_contains_pointer(ui.max_rect()) && ui.input(|i| i.pointer.any_pressed()) {
                self.tree_focused = true;
            }
            self.pins_ui(ui, fin, out);
            let mut tc = TreeCtx {
                current_key: path_key(&self.current),
                show_hidden: self.show_hidden,
                highlight_active: fin.active && self.tree_focused,
                scroll_to_current: std::mem::take(&mut self.tree_scroll_to_current),
                visible: Vec::new(),
                acts: Vec::new(),
                out,
                clipboard: fin.clipboard,
                pins: fin.pins,
            };
            ScrollArea::both()
                .id_salt(("tree-scroll", self.index))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let mut lines = Vec::new();
                    tree_rows(ui, &mut self.tree, 0, &mut lines, true, &mut tc);
                });
            self.tree_visible = tc.visible;
            for a in tc.acts {
                match a {
                    TreeAct::Select(p) => {
                        self.tree_focused = true;
                        if !same_path(&p, &self.current) {
                            self.navigate(p);
                        }
                    }
                    TreeAct::Toggle(p) => self.toggle_node(&p),
                }
            }
        });
    }

    /// The "Pinned" section above the tree. It does not scroll with the tree, so
    /// pins stay in reach however deep the current folder is.
    fn pins_ui(&mut self, ui: &mut Ui, fin: &FrameIn, out: &mut FrameOut) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let c = pal();
        let row = c.row_h;
        let mut goto: Option<PathBuf> = None;

        // Header: click to fold, drop folders to pin them.
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
        let mut target = resp.clone();
        let p = ui.painter();
        theme::row_background(p, rect, false, false, resp.hovered());
        let cy = rect.center().y;
        theme::expander(p, pos2(rect.min.x + 10.0, cy), fin.pins.open);
        theme::pin_icon(p, Rect::from_center_size(pos2(rect.min.x + 25.0, cy), vec2(12.0, 12.0)), c.pin);
        p.text(pos2(rect.min.x + 37.0, cy), Align2::LEFT_CENTER, "Pinned", theme::font(), c.text);
        if resp.clicked() {
            out.cmds.push(Cmd::TogglePins);
        }

        if fin.pins.open && fin.pins.list().is_empty() {
            let (hint, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::hover());
            ui.painter().with_clip_rect(hint.intersect(ui.clip_rect())).text(
                pos2(hint.min.x + 37.0, hint.center().y),
                Align2::LEFT_CENTER,
                "Drag a folder here to pin it",
                theme::font(),
                c.text_dim,
            );
            target = target.union(resp);
        }
        if let Some(pl) = target.dnd_hover_payload::<DragPayload>() {
            let folders: Vec<PathBuf> = pl.sources.iter().filter(|s| s.is_dir()).cloned().collect();
            if !folders.is_empty() {
                out.hover_pin = true;
                theme::drop_outline(ui.painter(), target.rect);
                if target.dnd_release_payload::<DragPayload>().is_some() {
                    out.cmds.extend(folders.into_iter().map(Cmd::Pin));
                }
            }
        }

        if fin.pins.open && !fin.pins.list().is_empty() {
            // Never let the pins crowd out the tree.
            let max = (ui.available_height() * 0.45).max(row);
            ScrollArea::vertical()
                .id_salt(("pins-scroll", self.index))
                .auto_shrink([false, true])
                .max_height(max)
                .show(ui, |ui| {
                    let labels = fin.pins.labels();
                    let n = labels.len();
                    for (i, (path, label)) in fin.pins.list().iter().zip(&labels).enumerate() {
                        self.pin_row(ui, path, label, (i > 0, i + 1 < n), out, &mut goto);
                    }
                });
        }
        ui.add_space(2.0);
        let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(sep, 0.0, c.line);
        ui.add_space(2.0);

        if let Some(p) = goto {
            // Checked only on click: probing a sleeping network drive every frame would stall the UI.
            if p.is_dir() {
                self.navigate(p);
                // Hand the keyboard to the list, so that Del never targets the pinned folder itself.
                self.tree_focused = self.view == ViewMode::TreeOnly;
            } else {
                out.cmds.push(Cmd::Message(format!(
                    "Cannot open the pinned folder {}.\n\nIt may have been moved or deleted, or its drive is not connected. To remove the pin, right-click it and choose Unpin.",
                    p.display()
                )));
            }
        }
    }

    fn pin_row(
        &self,
        ui: &mut Ui,
        path: &Path,
        label: &str,
        (can_up, can_down): (bool, bool),
        out: &mut FrameOut,
        goto: &mut Option<PathBuf>,
    ) {
        let c = pal();
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), c.row_h), Sense::click());
        let cy = rect.center().y;
        let tack = Rect::from_center_size(pos2(rect.max.x - 12.0, cy), vec2(18.0, c.row_h - 2.0));
        let tack_resp = ui.interact(tack, resp.id.with("unpin"), Sense::click());

        // Dropping on a pin copies or moves into that folder, like dropping on the tree.
        let mut drop_hover = false;
        if let Some(pl) = resp.dnd_hover_payload::<DragPayload>()
            && pl.can_drop_on(path)
        {
            drop_hover = true;
            out.hover_dest = Some(path.to_path_buf());
            if let Some(pl) = resp.dnd_release_payload::<DragPayload>() {
                out.cmds.push(Cmd::Drop { sources: pl.sources.clone(), dest: path.to_path_buf() });
            }
        }

        let p = ui.painter();
        theme::row_background(p, rect, false, false, resp.hovered() || tack_resp.hovered());
        let icon = Rect::from_min_size(pos2(rect.min.x + 17.0, cy - 8.0), vec2(16.0, 16.0));
        theme::folder_icon(p, icon, same_path(path, &self.current));
        let text_area = Rect::from_min_max(rect.min, pos2(tack.min.x - 2.0, rect.max.y));
        p.with_clip_rect(text_area.intersect(ui.clip_rect())).text(
            pos2(rect.min.x + 37.0, cy),
            Align2::LEFT_CENTER,
            label,
            theme::font(),
            c.text,
        );
        let tack_color = if tack_resp.hovered() { c.pin } else { c.text_dim };
        theme::pin_icon(p, Rect::from_center_size(tack.center(), vec2(12.0, 12.0)), tack_color);
        if drop_hover {
            theme::drop_outline(p, rect);
        }

        if tack_resp.on_hover_text("Unpin").clicked() {
            out.cmds.push(Cmd::Unpin(path.to_path_buf()));
        }
        let resp = resp.on_hover_text(path.to_string_lossy());
        if resp.clicked() {
            *goto = Some(path.to_path_buf());
        }
        resp.context_menu(|ui| {
            if ui.button("Open in Other Pane").clicked() {
                out.cmds.push(Cmd::OpenInOther(path.to_path_buf()));
            }
            ui.separator();
            if ui.button("Unpin").clicked() {
                out.cmds.push(Cmd::Unpin(path.to_path_buf()));
            }
            if ui.add_enabled(can_up, egui::Button::new("Move Up")).clicked() {
                out.cmds.push(Cmd::ShiftPin(path.to_path_buf(), true));
            }
            if ui.add_enabled(can_down, egui::Button::new("Move Down")).clicked() {
                out.cmds.push(Cmd::ShiftPin(path.to_path_buf(), false));
            }
            ui.separator();
            if ui.button("Copy Path").clicked() {
                out.cmds.push(Cmd::CopyPath(vec![path.to_path_buf()]));
            }
            if ui.button("Properties").clicked() {
                out.cmds.push(Cmd::Properties(path.to_path_buf()));
            }
        });
    }

    fn contents_ui(&mut self, ui: &mut Ui, fin: &FrameIn, out: &mut FrameOut) {
        theme::content_frame().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if ui.rect_contains_pointer(ui.max_rect()) && ui.input(|i| i.pointer.any_pressed()) {
                self.tree_focused = false;
            }
            let w = ui.available_width();
            let row_h = pal().row_h;
            // Drop the less important columns when the pane gets narrow.
            let min_name = 110.0;
            let mut attr_w = 36.0;
            let mut date_w = 136.0;
            let size_w = 80.0;
            if w - attr_w - date_w - size_w < min_name {
                attr_w = 0.0;
            }
            if w - attr_w - date_w - size_w < min_name {
                date_w = 0.0;
            }
            let name_w = (w - attr_w - date_w - size_w).max(min_name);
            let cols = [
                ("Name", name_w, SortKey::Name),
                ("Size", size_w, SortKey::Size),
                ("Last Modified", date_w, SortKey::Date),
                ("Attr", attr_w, SortKey::Type),
            ];

            // Column headers
            ui.horizontal(|ui| {
                for (label, cw, key) in cols {
                    if cw <= 0.0 {
                        continue;
                    }
                    let (rect, resp) = ui.allocate_exact_size(vec2(cw, row_h + 2.0), Sense::click());
                    let p = ui.painter();
                    theme::header_cell(p, rect, &resp);
                    let label = if key == SortKey::Type { "Attr" } else { label };
                    p.text(rect.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, label, theme::font(), pal().text);
                    if self.sort == key && key != SortKey::Type {
                        let c = pos2(rect.right() - 10.0, rect.center().y);
                        let pts = if self.sort_desc {
                            vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)]
                        } else {
                            vec![c + vec2(-4.0, 2.0), c + vec2(4.0, 2.0), c + vec2(0.0, -3.0)]
                        };
                        p.add(egui::Shape::convex_polygon(pts, pal().text_dim, Stroke::NONE));
                    }
                    if resp.clicked() && key != SortKey::Type {
                        self.set_sort(key);
                    }
                }
            });

            let body = ui.available_rect_before_wrap();
            let bg = ui.interact(body, Id::unique(("contents-bg", self.index)), Sense::click());

            let mut area = ScrollArea::vertical()
                .id_salt(("list-scroll", self.index))
                .auto_shrink([false, false]);
            if std::mem::take(&mut self.scroll_to_focus)
                && let Some(f) = self.focus
            {
                let (off, h) = self.list_scroll;
                let top = f as f32 * row_h;
                if top < off {
                    area = area.vertical_scroll_offset(top);
                } else if h > 0.0 && top + row_h > off + h {
                    area = area.vertical_scroll_offset(top + row_h - h);
                }
            }

            let mut events: Vec<RowEv> = Vec::new();
            let list_active = fin.active && !self.tree_focused;
            let entries = &self.entries;
            let selected = &self.selected;
            let focus = self.focus;
            let sel_paths: Vec<PathBuf> = self.selected_paths();
            let current = self.current.clone();
            let n = entries.len();
            let output = area.show_rows(ui, row_h, n, |ui, range| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for i in range {
                    let e = &entries[i];
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click_and_drag());
                    let is_sel = selected.contains(&e.name);
                    let state = fin.cmp.and_then(|m| m.get(&e.name.to_lowercase())).copied();

                    // Folders (and "..") are drop targets.
                    let mut drop_hover = false;
                    if e.is_dir
                        && let Some(pl) = resp.dnd_hover_payload::<DragPayload>()
                        && pl.can_drop_on(&e.path)
                    {
                        drop_hover = true;
                        out.hover_dest = Some(e.path.clone());
                        if let Some(pl) = resp.dnd_release_payload::<DragPayload>() {
                            out.cmds.push(Cmd::Drop { sources: pl.sources.clone(), dest: e.path.clone() });
                        }
                    }

                    if ui.is_rect_visible(rect) {
                        let p = ui.painter();
                        theme::row_background(p, rect, is_sel, list_active, resp.hovered());
                        let text_color = if is_sel && list_active {
                            pal().sel_text
                        } else {
                            state.map(|s| s.color()).unwrap_or(pal().text)
                        };
                        if let Some(s) = state
                            && s != CmpState::Same
                        {
                            p.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, row_h)), 0.0, s.color());
                        }
                        let y = rect.center().y;
                        theme::entry_icon(p, Rect::from_min_size(pos2(rect.min.x + 5.0, y - 8.0), vec2(16.0, 16.0)), e);
                        let font = theme::font();
                        let name_rect = Rect::from_min_max(rect.min, pos2(rect.min.x + name_w - 4.0, rect.max.y));
                        p.with_clip_rect(name_rect.intersect(ui.clip_rect())).text(
                            pos2(rect.min.x + 26.0, y),
                            Align2::LEFT_CENTER,
                            &e.name,
                            font.clone(),
                            text_color,
                        );
                        let mut x = rect.min.x + name_w;
                        if !e.is_dir {
                            p.text(pos2(x + size_w - 8.0, y), Align2::RIGHT_CENTER, fsutil::group_digits(e.size), font.clone(), text_color);
                        }
                        x += size_w;
                        if date_w > 0.0 {
                            p.text(pos2(x + 6.0, y), Align2::LEFT_CENTER, fsutil::format_time(e.modified), font.clone(), text_color);
                        }
                        x += date_w;
                        if attr_w > 0.0 {
                            p.text(pos2(x + 6.0, y), Align2::LEFT_CENTER, e.attr_string(), font, text_color);
                        }
                        if focus == Some(i) && list_active {
                            theme::focus_rect(p, rect, is_sel);
                        }
                        if drop_hover {
                            theme::drop_outline(p, rect);
                        }
                    }

                    if resp.drag_started() && !e.is_parent {
                        let sources = if is_sel { sel_paths.clone() } else { vec![e.path.clone()] };
                        egui::DragAndDrop::set_payload(ui.ctx(), DragPayload { sources });
                        events.push(RowEv::DragStart(i));
                    }
                    if resp.double_clicked() {
                        events.push(RowEv::Double(i));
                    } else if resp.clicked() {
                        events.push(RowEv::Click(i, ui.input(|inp| inp.modifiers)));
                    }
                    if resp.secondary_clicked() {
                        events.push(RowEv::Secondary(i));
                    }
                    if !e.is_parent {
                        let targets = if is_sel { sel_paths.clone() } else { vec![e.path.clone()] };
                        let e2 = e.clone();
                        resp.context_menu(|ui| {
                            item_menu(ui, &e2, targets, fin.clipboard, fin.pins, out);
                        });
                    }
                }
            });
            self.list_scroll = (output.state.clamped_offset().y, output.inner_rect.height());

            // Background of the list: drop target for the current folder, click to deselect.
            if let Some(pl) = bg.dnd_hover_payload::<DragPayload>()
                && pl.can_drop_on(&current)
            {
                if out.hover_dest.is_none() {
                    out.hover_dest = Some(current.clone());
                    ui.painter().rect_stroke(body, 0.0, Stroke::new(2.0, pal().accent), StrokeKind::Inside);
                }
                if let Some(pl) = bg.dnd_release_payload::<DragPayload>() {
                    out.cmds.push(Cmd::Drop { sources: pl.sources.clone(), dest: current.clone() });
                }
            }
            if bg.clicked() {
                self.selected.clear();
            }
            let clip = fin.clipboard;
            let cur2 = current.clone();
            bg.context_menu(|ui| {
                if ui.add_enabled(clip, egui::Button::new("Paste")).clicked() {
                    out.cmds.push(Cmd::Paste(cur2.clone()));
                }
                if ui.button("Create Directory...").clicked() {
                    out.cmds.push(Cmd::NewFolder(cur2.clone()));
                }
                ui.separator();
                if ui.button("Open in Other Pane").clicked() {
                    out.cmds.push(Cmd::OpenInOther(cur2.clone()));
                }
                pin_item(ui, &cur2, fin.pins, out);
                if ui.button("Copy Path").clicked() {
                    out.cmds.push(Cmd::CopyPath(vec![cur2.clone()]));
                }
                if ui.button("Properties").clicked() {
                    out.cmds.push(Cmd::Properties(cur2.clone()));
                }
            });

            if let Some(err) = &self.error {
                let r = Rect::from_min_size(body.min + vec2(8.0, row_h + 8.0), vec2(body.width() - 16.0, 20.0));
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, err, theme::font(), pal().error);
            } else if n <= 1 {
                let r = body.min + vec2(8.0, if n == 1 { row_h + 8.0 } else { 8.0 });
                ui.painter().text(r, Align2::LEFT_TOP, "No files found.", theme::font(), pal().text_dim);
            }

            for ev in events {
                match ev {
                    RowEv::Click(i, m) => {
                        self.tree_focused = false;
                        if m.command {
                            let name = self.entries[i].name.clone();
                            if !self.entries[i].is_parent && !self.selected.remove(&name) {
                                self.selected.insert(name);
                            }
                            self.focus = Some(i);
                            self.anchor = Some(i);
                        } else if m.shift {
                            self.move_focus(i, true);
                        } else {
                            self.move_focus(i, false);
                        }
                        self.scroll_to_focus = false;
                    }
                    RowEv::Double(i) => self.activate(i, out),
                    RowEv::Secondary(i) | RowEv::DragStart(i) => {
                        self.tree_focused = false;
                        if !self.selected.contains(&self.entries[i].name) {
                            self.move_focus(i, false);
                            self.scroll_to_focus = false;
                        }
                    }
                }
            }
        });
    }
}

fn item_menu(ui: &mut Ui, e: &Entry, targets: Vec<PathBuf>, clipboard: bool, pins: &Pins, out: &mut FrameOut) {
    if ui.button("Open").clicked() {
        out.cmds.push(Cmd::Open(e.path.clone()));
    }
    if e.is_dir {
        if ui.button("Open in Other Pane").clicked() {
            out.cmds.push(Cmd::OpenInOther(e.path.clone()));
        }
        pin_item(ui, &e.path, pins, out);
        if ui.add_enabled(clipboard, egui::Button::new("Paste Into")).clicked() {
            out.cmds.push(Cmd::Paste(e.path.clone()));
        }
    }
    ui.separator();
    if ui.button("Copy to Other Pane").clicked() {
        out.cmds.push(Cmd::CopyToOther(targets.clone()));
    }
    if ui.button("Move to Other Pane").clicked() {
        out.cmds.push(Cmd::MoveToOther(targets.clone()));
    }
    ui.separator();
    if ui.button("Copy").clicked() {
        out.cmds.push(Cmd::ClipCopy(targets.clone()));
    }
    if ui.button("Cut").clicked() {
        out.cmds.push(Cmd::ClipCut(targets.clone()));
    }
    ui.separator();
    if ui.add_enabled(targets.len() == 1, egui::Button::new("Rename...")).clicked() {
        out.cmds.push(Cmd::Rename(e.path.clone()));
    }
    if ui.button("Delete").clicked() {
        out.cmds.push(Cmd::Delete(targets.clone()));
    }
    ui.separator();
    if ui.button("Copy Path").clicked() {
        out.cmds.push(Cmd::CopyPath(targets));
    }
    if ui.button("Properties").clicked() {
        out.cmds.push(Cmd::Properties(e.path.clone()));
    }
}

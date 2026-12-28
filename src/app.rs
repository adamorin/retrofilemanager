//! The File Manager application window: menus, toolbar, split layout, dialogs.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, CentralPanel, Color32, CornerRadius, Frame, Id, Key, Margin, Modifiers,
    Rect, Sense, Stroke, StrokeKind, Ui, vec2,
};

use crate::compare::{self, CmpMap, CmpState};
use crate::fsutil::{self, DriveInfo, same_path};
use crate::ops::{self, Conflict, Job, OpKind};
use crate::panel::{Cmd, DirPanel, DragPayload, FrameIn, FrameOut, SortKey, ViewMode};
use crate::pins::Pins;
use crate::settings::Settings;
use crate::splitter::Splitter;
use crate::theme::{self, Skin, pal};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Split {
    Single,
    Vertical,
    Horizontal,
}

#[derive(Clone, Debug)]
struct PendingOp {
    kind: OpKind,
    sources: Vec<PathBuf>,
    dest: Option<PathBuf>,
}

enum InputFor {
    Rename(PathBuf),
    NewFolder(PathBuf, usize),
    CopyTo(Vec<PathBuf>),
    MoveTo(Vec<PathBuf>),
    GoTo,
}

enum Dialog {
    Confirm { title: String, text: String, op: PendingOp },
    Conflict { names: Vec<String>, op: PendingOp },
    Input { title: String, prompt: String, text: String, purpose: InputFor, focus: bool },
    Message { title: String, text: String },
    About,
}

pub struct App {
    panels: [DirPanel; 2],
    split: Split,
    active: usize,
    compare: bool,
    show_hidden: bool,
    confirm_mouse: bool,
    confirm_delete: bool,
    drives: Vec<DriveInfo>,
    drives_checked: Instant,
    dialog: Option<Dialog>,
    job: Option<Job>,
    clipboard: Option<(Vec<PathBuf>, bool)>,
    cmp_cache: Option<((u64, u64), CmpMap, CmpMap)>,
    /// The first pane's share of the space when split.
    split_share: f32,
    pane_rects: [Option<Rect>; 2],
    drag_hover: Option<PathBuf>,
    /// Modifier keys held during the drag (sampled while dragging, used on drop).
    drag_mods: Modifiers,
    /// A dragged folder is over a "Pinned" header.
    drag_pin: bool,
    title: String,
    skin: Skin,
    pins: Pins,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_settings(&cc.egui_ctx, Settings::load())
    }

    fn with_settings(ctx: &egui::Context, s: Settings) -> Self {
        theme::apply(ctx, s.skin);
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"));
        let pick = |p: &Option<PathBuf>| p.clone().filter(|p| p.is_dir()).unwrap_or_else(|| home.clone());
        let mut left = DirPanel::new(0, pick(&s.left), s.show_hidden);
        let mut right = DirPanel::new(1, pick(&s.right), s.show_hidden);
        left.view = s.view[0];
        right.view = s.view[1];
        Self {
            panels: [left, right],
            split: s.split,
            active: s.active.min(1),
            compare: s.compare,
            show_hidden: s.show_hidden,
            confirm_mouse: s.confirm_mouse,
            confirm_delete: s.confirm_delete,
            drives: fsutil::list_drives(),
            drives_checked: Instant::now(),
            dialog: None,
            job: None,
            clipboard: None,
            cmp_cache: None,
            split_share: 0.5,
            pane_rects: [None, None],
            drag_hover: None,
            drag_mods: Modifiers::NONE,
            drag_pin: false,
            title: String::new(),
            skin: s.skin,
            pins: s.pins,
        }
    }

    fn settings(&self) -> Settings {
        Settings {
            left: Some(self.panels[0].current.clone()),
            right: Some(self.panels[1].current.clone()),
            split: self.split,
            active: self.active,
            compare: self.compare,
            show_hidden: self.show_hidden,
            confirm_mouse: self.confirm_mouse,
            confirm_delete: self.confirm_delete,
            view: [self.panels[0].view, self.panels[1].view],
            skin: self.skin,
            pins: self.pins.clone(),
        }
    }

    fn other(&self) -> usize {
        1 - self.active
    }

    fn is_split(&self) -> bool {
        self.split != Split::Single
    }

    fn set_split(&mut self, s: Split) {
        if self.split != s {
            self.split = s;
            self.split_share = 0.5;
        }
    }

    // ------------------------------------------------------------ operations

    fn auto_kind(sources: &[PathBuf], dest: &Path, mods: Modifiers) -> OpKind {
        if mods.ctrl {
            OpKind::Copy
        } else if mods.shift {
            OpKind::Move
        } else if sources.iter().all(|s| fsutil::same_volume(s, dest)) {
            OpKind::Move
        } else {
            OpKind::Copy
        }
    }

    /// Start a copy/move/delete, asking for confirmation first if configured.
    fn request(&mut self, op: PendingOp, from_mouse: bool) {
        if op.sources.is_empty() {
            return;
        }
        let n = op.sources.len();
        let what = if n == 1 {
            format!("\"{}\"", fsutil::display_name(&op.sources[0]))
        } else {
            format!("these {n} items")
        };
        match op.kind {
            OpKind::Delete { permanent } => {
                if self.confirm_delete {
                    let text = if permanent {
                        format!("Permanently delete {what}?\n\nThis cannot be undone.")
                    } else {
                        format!("Send {what} to the Recycle Bin?")
                    };
                    self.dialog = Some(Dialog::Confirm { title: "Confirm Delete".into(), text, op });
                } else {
                    self.start(op, Conflict::Overwrite);
                }
            }
            OpKind::Copy | OpKind::Move => {
                let dest = op.dest.clone().unwrap();
                if from_mouse && self.confirm_mouse {
                    let verb = if op.kind == OpKind::Copy { "copy" } else { "move" };
                    let text = format!("Are you sure you want to {verb} {what} into\n{}?", dest.display());
                    self.dialog = Some(Dialog::Confirm { title: "Confirm Mouse Operation".into(), text, op });
                } else {
                    self.check_conflicts(op);
                }
            }
        }
    }

    fn check_conflicts(&mut self, op: PendingOp) {
        if let Some(dest) = &op.dest {
            let names = ops::conflicts(&op.sources, dest);
            if !names.is_empty() {
                self.dialog = Some(Dialog::Conflict { names, op });
                return;
            }
        }
        self.start(op, Conflict::Overwrite);
    }

    fn start(&mut self, op: PendingOp, policy: Conflict) {
        if self.job.is_some() {
            return;
        }
        if let Some((clip, true)) = &self.clipboard
            && op.kind == OpKind::Move
            && clip == &op.sources
        {
            self.clipboard = None; // a "cut" has been pasted
        }
        self.job = Some(ops::start(op.kind, op.sources, op.dest, policy, self.ctx_clone()));
    }

    fn ctx_clone(&self) -> egui::Context {
        CTX.with(|c| c.borrow().clone().expect("egui context"))
    }

    fn refresh_everything(&mut self) {
        for p in &mut self.panels {
            p.refresh_all();
        }
        self.cmp_cache = None;
    }

    fn message(&mut self, title: &str, text: impl Into<String>) {
        self.dialog = Some(Dialog::Message { title: title.into(), text: text.into() });
    }

    fn run_cmd(&mut self, cmd: Cmd, from_panel: usize) {
        let other = 1 - from_panel;
        match cmd {
            Cmd::Drop { sources, dest } => {
                let now = self.ctx_clone().input(|i| i.modifiers);
                let mods = Modifiers { ctrl: now.ctrl || self.drag_mods.ctrl, shift: now.shift || self.drag_mods.shift, ..now };
                let kind = Self::auto_kind(&sources, &dest, mods);
                self.request(PendingOp { kind, sources, dest: Some(dest) }, true);
            }
            Cmd::Open(p) => {
                if let Err(e) = open::that_detached(&p) {
                    self.message("File Manager", format!("Cannot open {}:\n{e}", p.display()));
                }
            }
            Cmd::OpenInOther(p) => {
                if !self.is_split() {
                    self.set_split(Split::Vertical);
                }
                self.panels[other].navigate(p);
            }
            Cmd::CopyToOther(sources) | Cmd::MoveToOther(sources) if !self.is_split() => {
                let _ = sources;
                self.message("File Manager", "Split the window first (Window > Split) to copy or move to the other pane.");
            }
            Cmd::CopyToOther(sources) => {
                let dest = self.panels[other].current.clone();
                self.request(PendingOp { kind: OpKind::Copy, sources, dest: Some(dest) }, false);
            }
            Cmd::MoveToOther(sources) => {
                let dest = self.panels[other].current.clone();
                self.request(PendingOp { kind: OpKind::Move, sources, dest: Some(dest) }, false);
            }
            Cmd::Rename(p) => {
                let name = fsutil::display_name(&p);
                self.dialog = Some(Dialog::Input {
                    title: "Rename".into(),
                    prompt: format!("Rename {} to:", p.display()),
                    text: name,
                    purpose: InputFor::Rename(p),
                    focus: true,
                });
            }
            Cmd::Delete(paths) => {
                let permanent = self.ctx_clone().input(|i| i.modifiers.shift);
                self.request(PendingOp { kind: OpKind::Delete { permanent }, sources: paths, dest: None }, false);
            }
            Cmd::NewFolder(parent) => {
                self.dialog = Some(Dialog::Input {
                    title: "Create Directory".into(),
                    prompt: format!("Current directory: {}\n\nName:", parent.display()),
                    text: String::new(),
                    purpose: InputFor::NewFolder(parent, from_panel),
                    focus: true,
                });
            }
            Cmd::Properties(p) => fsutil::show_properties(&p),
            Cmd::CopyPath(paths) => {
                let text = paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\r\n");
                self.ctx_clone().copy_text(text);
            }
            Cmd::ClipCopy(paths) => self.clipboard = Some((paths, false)),
            Cmd::ClipCut(paths) => self.clipboard = Some((paths, true)),
            Cmd::Paste(dest) => {
                if let Some((sources, cut)) = self.clipboard.clone() {
                    let kind = if cut { OpKind::Move } else { OpKind::Copy };
                    self.request(PendingOp { kind, sources, dest: Some(dest) }, false);
                }
            }
            Cmd::ClosePane(i) => {
                self.active = 1 - i;
                self.set_split(Split::Single);
            }
            Cmd::Pin(p) => {
                self.pins.add(p);
                self.pins.open = true;
                self.settings().save();
            }
            Cmd::Unpin(p) => {
                self.pins.remove(&p);
                self.settings().save();
            }
            Cmd::ShiftPin(p, up) => {
                self.pins.shift(&p, up);
                self.settings().save();
            }
            Cmd::TogglePins => self.pins.open = !self.pins.open,
            Cmd::Message(m) => self.message("File Manager", m),
        }
    }

    // ------------------------------------------------------------ menu commands

    fn cmd_copy(&mut self) {
        let t = self.panels[self.active].targets();
        if t.is_empty() {
            return;
        }
        let dest = if self.is_split() { self.panels[self.other()].current.clone() } else { self.panels[self.active].current.clone() };
        self.dialog = Some(Dialog::Input {
            title: "Copy".into(),
            prompt: format!("Copy {} item(s) to:", t.len()),
            text: dest.to_string_lossy().into_owned(),
            purpose: InputFor::CopyTo(t),
            focus: true,
        });
    }

    fn cmd_move(&mut self) {
        let t = self.panels[self.active].targets();
        if t.is_empty() {
            return;
        }
        let dest = if self.is_split() { self.panels[self.other()].current.clone() } else { self.panels[self.active].current.clone() };
        self.dialog = Some(Dialog::Input {
            title: "Move".into(),
            prompt: format!("Move {} item(s) to:", t.len()),
            text: dest.to_string_lossy().into_owned(),
            purpose: InputFor::MoveTo(t),
            focus: true,
        });
    }

    fn cmd_delete(&mut self, permanent: bool) {
        let t = self.panels[self.active].targets();
        self.request(PendingOp { kind: OpKind::Delete { permanent }, sources: t, dest: None }, false);
    }

    fn cmd_rename(&mut self) {
        let t = self.panels[self.active].targets();
        if t.len() == 1 {
            self.run_cmd(Cmd::Rename(t[0].clone()), self.active);
        }
    }

    fn cmd_new_folder(&mut self) {
        let p = self.panels[self.active].current.clone();
        self.run_cmd(Cmd::NewFolder(p), self.active);
    }

    /// Pin the current folder, or unpin it if it is pinned.
    fn cmd_toggle_pin(&mut self) {
        let p = self.panels[self.active].current.clone();
        let cmd = if self.pins.contains(&p) { Cmd::Unpin(p) } else { Cmd::Pin(p) };
        self.run_cmd(cmd, self.active);
    }

    fn cmd_open(&mut self) {
        let a = self.active;
        let panel = &self.panels[a];
        if let Some(f) = panel.focus
            && let Some(e) = panel.entries.get(f)
        {
            if e.is_dir {
                let p = e.path.clone();
                self.panels[a].navigate(p);
            } else {
                self.run_cmd(Cmd::Open(e.path.clone()), a);
            }
        }
    }

    fn select_differences(&mut self) {
        self.update_compare();
        if let Some((_, a, b)) = &self.cmp_cache {
            let na: Vec<String> = a.iter().filter(|(_, s)| **s != CmpState::Same).map(|(k, _)| k.clone()).collect();
            let nb: Vec<String> = b.iter().filter(|(_, s)| **s != CmpState::Same).map(|(k, _)| k.clone()).collect();
            self.panels[0].select_names(na.iter().map(|s| s.as_str()));
            self.panels[1].select_names(nb.iter().map(|s| s.as_str()));
        }
    }

    fn update_compare(&mut self) {
        if !self.compare || !self.is_split() {
            self.cmp_cache = None;
            return;
        }
        let key = (self.panels[0].generation, self.panels[1].generation);
        if self.cmp_cache.as_ref().is_some_and(|c| c.0 == key) {
            return;
        }
        let (a, b) = compare::compare(&self.panels[0].entries, &self.panels[1].entries);
        self.cmp_cache = Some((key, a, b));
    }

    fn swap_panes(&mut self) {
        self.panels.swap(0, 1);
        self.panels[0].index = 0;
        self.panels[1].index = 1;
        self.active = 1 - self.active;
        self.cmp_cache = None;
    }

    // ------------------------------------------------------------ keyboard

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || self.job.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
        if k(Modifiers::NONE, Key::F5) {
            self.refresh_everything();
        }
        if k(Modifiers::NONE, Key::F7) {
            self.cmd_move();
        }
        if k(Modifiers::NONE, Key::F8) {
            self.cmd_copy();
        }
        if k(Modifiers::NONE, Key::F2) {
            self.cmd_rename();
        }
        if k(Modifiers::SHIFT, Key::Delete) {
            self.cmd_delete(true);
        }
        if k(Modifiers::NONE, Key::Delete) {
            self.cmd_delete(false);
        }
        if k(Modifiers::COMMAND | Modifiers::SHIFT, Key::N) {
            self.cmd_new_folder();
        }
        if k(Modifiers::COMMAND, Key::A) {
            self.panels[self.active].select_all();
        }
        if k(Modifiers::COMMAND, Key::C) {
            let t = self.panels[self.active].targets();
            if !t.is_empty() {
                self.clipboard = Some((t, false));
            }
        }
        if k(Modifiers::COMMAND, Key::X) {
            let t = self.panels[self.active].targets();
            if !t.is_empty() {
                self.clipboard = Some((t, true));
            }
        }
        if k(Modifiers::COMMAND, Key::V) {
            let dest = self.panels[self.active].current.clone();
            self.run_cmd(Cmd::Paste(dest), self.active);
        }
        if k(Modifiers::COMMAND, Key::D) {
            self.cmd_toggle_pin();
        }
        if k(Modifiers::COMMAND, Key::L) {
            self.dialog = Some(Dialog::Input {
                title: "Go To".into(),
                prompt: "Folder:".into(),
                text: self.panels[self.active].current.to_string_lossy().into_owned(),
                purpose: InputFor::GoTo,
                focus: true,
            });
        }
        if k(Modifiers::NONE, Key::Tab) {
            // tree -> list -> (other pane) tree -> list
            let split = self.is_split();
            let p = &mut self.panels[self.active];
            if p.tree_focused && p.view == ViewMode::TreeAndDir {
                p.tree_focused = false;
            } else if split {
                self.active = self.other();
                let q = &mut self.panels[self.active];
                q.tree_focused = q.view != ViewMode::DirOnly;
            } else {
                p.tree_focused = p.view != ViewMode::DirOnly && !p.tree_focused;
            }
        }
        let mut out = FrameOut::default();
        self.panels[self.active].handle_keys(ctx, &mut out);
        let a = self.active;
        for c in out.cmds {
            self.run_cmd(c, a);
        }
    }

    // ------------------------------------------------------------ drawing

    fn menu_bar(&mut self, ui: &mut Ui) {
        let a = self.active;
        let has_sel = !self.panels[a].targets().is_empty();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.add(egui::Button::new("Open").shortcut_text("Enter")).clicked() {
                    self.cmd_open();
                }
                if ui.add_enabled(has_sel, egui::Button::new("Move...").shortcut_text("F7")).clicked() {
                    self.cmd_move();
                }
                if ui.add_enabled(has_sel, egui::Button::new("Copy...").shortcut_text("F8")).clicked() {
                    self.cmd_copy();
                }
                if ui.add_enabled(has_sel, egui::Button::new("Delete").shortcut_text("Del")).clicked() {
                    self.cmd_delete(false);
                }
                if ui.add_enabled(has_sel, egui::Button::new("Delete Permanently").shortcut_text("Shift+Del")).clicked() {
                    self.cmd_delete(true);
                }
                if ui.add_enabled(has_sel, egui::Button::new("Rename...").shortcut_text("F2")).clicked() {
                    self.cmd_rename();
                }
                if ui.add_enabled(has_sel, egui::Button::new("Properties...")).clicked()
                    && let Some(p) = self.panels[a].targets().first()
                {
                    fsutil::show_properties(p);
                }
                ui.separator();
                if ui.add(egui::Button::new("Create Directory...").shortcut_text("Ctrl+Shift+N")).clicked() {
                    self.cmd_new_folder();
                }
                if ui.add(egui::Button::new("Go To...").shortcut_text("Ctrl+L")).clicked() {
                    self.dialog = Some(Dialog::Input {
                        title: "Go To".into(),
                        prompt: "Folder:".into(),
                        text: self.panels[a].current.to_string_lossy().into_owned(),
                        purpose: InputFor::GoTo,
                        focus: true,
                    });
                }
                ui.separator();
                if ui.add(egui::Button::new("Select All").shortcut_text("Ctrl+A")).clicked() {
                    self.panels[a].select_all();
                }
                if ui.button("Deselect All").clicked() {
                    self.panels[a].selected.clear();
                }
                ui.separator();
                if ui.add(egui::Button::new("Exit")).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Tree", |ui| {
                if ui.button("Expand One Level").clicked() {
                    self.panels[a].expand_one_level();
                }
                if ui.button("Expand Branch").clicked() {
                    self.panels[a].expand_branch();
                }
                if ui.button("Expand All").clicked() {
                    self.panels[a].expand_all();
                }
                if ui.button("Collapse Branch").clicked() {
                    self.panels[a].collapse_branch();
                }
                ui.separator();
                let pinned = self.pins.contains(&self.panels[a].current);
                let label = if pinned { "Unpin Current Folder" } else { "Pin Current Folder" };
                if ui.add(egui::Button::new(label).shortcut_text("Ctrl+D")).clicked() {
                    self.cmd_toggle_pin();
                }
            });
            ui.menu_button("View", |ui| {
                let v = self.panels[a].view;
                if ui.radio(v == ViewMode::TreeAndDir, "Tree and Directory").clicked() {
                    self.panels[a].view = ViewMode::TreeAndDir;
                }
                if ui.radio(v == ViewMode::TreeOnly, "Tree Only").clicked() {
                    self.panels[a].view = ViewMode::TreeOnly;
                    self.panels[a].tree_focused = true;
                }
                if ui.radio(v == ViewMode::DirOnly, "Directory Only").clicked() {
                    self.panels[a].view = ViewMode::DirOnly;
                    self.panels[a].tree_focused = false;
                }
                ui.separator();
                let s = self.panels[a].sort;
                for (label, key) in [("Sort by Name", SortKey::Name), ("Sort by Type", SortKey::Type), ("Sort by Size", SortKey::Size), ("Sort by Date", SortKey::Date)] {
                    if ui.radio(s == key, label).clicked() {
                        self.panels[a].sort_desc = !self.panels[a].sort_desc;
                        self.panels[a].set_sort(key);
                    }
                }
                ui.separator();
                let mut hidden = self.show_hidden;
                if ui.checkbox(&mut hidden, "Show Hidden/System Files").clicked() {
                    self.show_hidden = hidden;
                    for p in &mut self.panels {
                        p.set_show_hidden(hidden);
                    }
                }
                ui.separator();
                if ui.add(egui::Button::new("Refresh").shortcut_text("F5")).clicked() {
                    self.refresh_everything();
                }
            });
            ui.menu_button("Options", |ui| {
                ui.checkbox(&mut self.confirm_mouse, "Confirm Mouse Operations");
                ui.checkbox(&mut self.confirm_delete, "Confirm Delete");
                ui.separator();
                // Applied at the start of the next frame.
                ui.radio_value(&mut self.skin, Skin::Classic, "Classic Skin");
                ui.radio_value(&mut self.skin, Skin::Modern, "Modern Skin");
            });
            ui.menu_button("Window", |ui| {
                if ui.radio(self.split == Split::Single, "Single Pane").clicked() {
                    self.set_split(Split::Single);
                }
                if ui.radio(self.split == Split::Vertical, "Split Side by Side").clicked() {
                    self.set_split(Split::Vertical);
                }
                if ui.radio(self.split == Split::Horizontal, "Split Top and Bottom").clicked() {
                    self.set_split(Split::Horizontal);
                }
                ui.separator();
                if ui.add_enabled(self.is_split(), egui::Button::new("Equalize Panes")).clicked() {
                    self.split_share = 0.5;
                }
                if ui.add_enabled(self.is_split(), egui::Button::new("Swap Panes")).clicked() {
                    self.swap_panes();
                }
                if ui.add_enabled(self.is_split(), egui::Button::new("Same Folder in Other Pane")).clicked() {
                    let p = self.panels[a].current.clone();
                    self.panels[1 - a].navigate(p);
                }
                ui.separator();
                if ui.add_enabled(self.is_split(), egui::Checkbox::new(&mut self.compare, "Compare Panes")).clicked() {
                    self.cmp_cache = None;
                }
                if ui.add_enabled(self.is_split(), egui::Button::new("Select Differences")).clicked() {
                    self.compare = true;
                    self.select_differences();
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("About File Manager...").clicked() {
                    self.dialog = Some(Dialog::About);
                }
            });
        });
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
            let s = self.split;
            if theme::button_sized(ui, "Single", None, s == Split::Single).on_hover_text("Show one pane").clicked() {
                self.set_split(Split::Single);
            }
            if theme::button_sized(ui, "Split |", None, s == Split::Vertical).on_hover_text("Two panes side by side").clicked() {
                self.set_split(Split::Vertical);
            }
            if theme::button_sized(ui, "Split \u{2014}", None, s == Split::Horizontal).on_hover_text("Two panes, one above the other").clicked() {
                self.set_split(Split::Horizontal);
            }
            ui.add_space(8.0);
            let split = self.is_split();
            ui.add_enabled_ui(split, |ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
                if theme::button(ui, "Swap").on_hover_text("Swap the two panes").clicked() {
                    self.swap_panes();
                }
                if theme::button_sized(ui, "Compare", None, self.compare && split)
                    .on_hover_text("Colour the differences between the two panes")
                    .clicked()
                {
                    self.compare = !self.compare;
                    self.cmp_cache = None;
                }
                if theme::button(ui, "Select Diffs").on_hover_text("Select everything that differs between the panes").clicked() {
                    self.compare = true;
                    self.select_differences();
                }
                ui.add_space(8.0);
                let (copy_l, move_l) = if self.active == 0 || self.split == Split::Horizontal {
                    ("Copy \u{2192}", "Move \u{2192}")
                } else {
                    ("\u{2190} Copy", "\u{2190} Move")
                };
                let has = !self.panels[self.active].targets().is_empty();
                if theme::button(ui, copy_l).on_hover_text("Copy the selection to the other pane").clicked() && has {
                    let t = self.panels[self.active].targets();
                    self.run_cmd(Cmd::CopyToOther(t), self.active);
                }
                if theme::button(ui, move_l).on_hover_text("Move the selection to the other pane").clicked() && has {
                    let t = self.panels[self.active].targets();
                    self.run_cmd(Cmd::MoveToOther(t), self.active);
                }
            });
            ui.add_space(8.0);
            if theme::button(ui, "Delete").on_hover_text("Delete (Del)").clicked() {
                self.cmd_delete(false);
            }
            if theme::button(ui, "New Folder").on_hover_text("Create Directory (Ctrl+Shift+N)").clicked() {
                self.cmd_new_folder();
            }
            if theme::button(ui, "Refresh").on_hover_text("Refresh (F5)").clicked() {
                self.refresh_everything();
            }
        });
    }

    fn status_bar(&self, ui: &mut Ui) {
        let p = &self.panels[self.active];
        let files: Vec<_> = p.entries.iter().filter(|e| !e.is_parent).collect();
        let total: u64 = files.iter().map(|e| e.size).sum();
        let sel: Vec<_> = files.iter().filter(|e| p.selected.contains(&e.name)).collect();
        let sel_size: u64 = sel.iter().map(|e| e.size).sum();
        ui.horizontal(|ui| {
            let left = if p.tree_focused {
                match p.disk {
                    Some((free, tot)) => format!(
                        "{}: {} free, {} total",
                        fsutil::root_of(&p.current).to_string_lossy().trim_end_matches(['\\', ':']),
                        fsutil::human_size(free),
                        fsutil::human_size(tot)
                    ),
                    None => String::new(),
                }
            } else {
                format!("Selected {} file(s) ({})", sel.len(), fsutil::human_size(sel_size))
            };
            status_cell(ui, &left, 300.0);
            let right = format!("Total {} file(s) ({})", files.len(), fsutil::human_size(total));
            status_cell(ui, &right, 240.0);
            if let Some((paths, cut)) = &self.clipboard {
                status_cell(ui, &format!("Clipboard: {} item(s) {}", paths.len(), if *cut { "cut" } else { "copied" }), 180.0);
            }
            if self.compare && self.is_split() {
                ui.add_space(6.0);
                for s in [CmpState::OnlyHere, CmpState::NewerHere, CmpState::OlderHere, CmpState::Differs] {
                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                    ui.painter().rect(r, 0.0, s.color(), theme::edge(), StrokeKind::Inside);
                    ui.add_space(3.0);
                    ui.label(egui::RichText::new(s.label()).color(s.color()));
                    ui.add_space(8.0);
                }
            }
        });
    }

    fn show_panel(&mut self, ui: &mut Ui, i: usize) {
        let rect = ui.max_rect();
        self.pane_rects[i] = Some(rect);
        if ui.rect_contains_pointer(rect) && ui.input(|inp| inp.pointer.any_pressed()) && self.dialog.is_none() {
            self.active = i;
        }
        let cmp = self.cmp_cache.as_ref().map(|c| if i == 0 { &c.1 } else { &c.2 });
        let fin = FrameIn {
            active: self.active == i,
            drives: &self.drives,
            cmp,
            can_close: self.split != Split::Single,
            clipboard: self.clipboard.is_some(),
            pins: &self.pins,
        };
        let mut out = FrameOut::default();
        self.panels[i].ui(ui, &fin, &mut out);
        if out.hover_dest.is_some() {
            self.drag_hover = out.hover_dest;
        }
        self.drag_pin |= out.hover_pin;
        for c in out.cmds {
            self.run_cmd(c, i);
        }
    }

    fn drag_overlay(&mut self, ctx: &egui::Context) {
        let Some(pl) = egui::DragAndDrop::payload::<DragPayload>(ctx) else { return };
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        let mods = ctx.input(|i| i.modifiers);
        self.drag_mods = mods;
        let (text, cursor) = match &self.drag_hover {
            _ if self.drag_pin => ("Pin to top of tree".to_string(), egui::CursorIcon::Alias),
            Some(dest) => {
                let kind = Self::auto_kind(&pl.sources, dest, mods);
                let verb = if kind == OpKind::Copy { "Copy" } else { "Move" };
                (
                    format!("{verb} {} to {}", items(pl.sources.len()), fsutil::display_name(dest)),
                    if kind == OpKind::Copy { egui::CursorIcon::Copy } else { egui::CursorIcon::Grabbing },
                )
            }
            None => (items(pl.sources.len()), egui::CursorIcon::NoDrop),
        };
        ctx.set_cursor_icon(cursor);
        egui::Area::new(Id::unique("drag-overlay"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos + vec2(16.0, 14.0))
            .interactable(false)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal().tooltip)
                    .stroke(theme::edge())
                    .corner_radius(CornerRadius::same(pal().radius))
                    .inner_margin(Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                            if pl.sources.len() > 1 {
                                let r2 = r.translate(vec2(3.0, -3.0));
                                theme::file_icon(ui.painter(), r2, &dummy_entry());
                            }
                            if pl.sources.first().is_some_and(|p| p.is_dir()) {
                                theme::folder_icon(ui.painter(), r, false);
                            } else {
                                theme::file_icon(ui.painter(), r, &dummy_entry());
                            }
                            ui.add_space(4.0);
                            ui.label(text);
                        });
                    });
            });
    }

    /// Files dropped onto the window from Explorer or another program.
    fn handle_external_drop(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if dropped.is_empty() || self.job.is_some() {
            return;
        }
        let pos = ctx.input(|i| i.pointer.latest_pos());
        let target = (0..2)
            .find(|&i| {
                (self.is_split() || i == self.active)
                    && pos.is_some_and(|p| self.pane_rects[i].is_some_and(|r| r.contains(p)))
            })
            .unwrap_or(self.active);
        let dest = self.panels[target].current.clone();
        let sources: Vec<PathBuf> = dropped.into_iter().filter(|p| !p.parent().is_some_and(|pp| same_path(pp, &dest))).collect();
        if sources.is_empty() {
            return;
        }
        let kind = Self::auto_kind(&sources, &dest, ctx.input(|i| i.modifiers));
        self.active = target;
        self.request(PendingOp { kind, sources, dest: Some(dest) }, true);
    }

    fn job_ui(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        if job.is_finished() {
            let job = self.job.take().unwrap();
            let errors = job.progress.lock().map(|p| p.errors.clone()).unwrap_or_default();
            self.refresh_everything();
            if !errors.is_empty() {
                let mut text = errors.iter().take(12).cloned().collect::<Vec<_>>().join("\n");
                if errors.len() > 12 {
                    text.push_str(&format!("\n... and {} more", errors.len() - 12));
                }
                self.message("File Manager - Errors", text);
            }
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let (current, done, bytes) = job
            .progress
            .lock()
            .map(|p| (p.current.clone(), p.items_done, p.bytes_done))
            .unwrap_or_default();
        let kind = job.kind;
        let dest = job.dest.clone();
        let cancel = job.cancel.clone();
        dialog_window(ctx, "job", kind.verb().trim_end_matches("ing").to_string() + "...", |ui| {
            ui.label(format!("{}:", kind.verb()));
            ui.add(egui::Label::new(egui::RichText::new(&current).strong()).truncate());
            if let Some(d) = &dest {
                ui.add_space(4.0);
                ui.label("To:");
                ui.add(egui::Label::new(egui::RichText::new(d.to_string_lossy()).strong()).truncate());
            }
            ui.add_space(6.0);
            ui.label(format!("{done} item(s), {}", fsutil::human_size(bytes)));
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                if theme::button_sized(ui, "Cancel", Some(80.0), false).clicked() {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
        });
    }

    fn dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.dialog.take() else { return };
        let esc = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let mut close = esc;
        let mut next: Option<Box<dyn FnOnce(&mut App)>> = None;
        match &mut dlg {
            Dialog::Confirm { title, text, op } => {
                let op = op.clone();
                dialog_window(ctx, "confirm", title.clone(), |ui| {
                    ui.horizontal(|ui| {
                        theme::dialog_symbol(ui, "?");
                        ui.add_space(10.0);
                        ui.add(egui::Label::new(text.as_str()).wrap());
                    });
                    ui.add_space(12.0);
                    let (yes, no) = button_row(ui, &["Yes", "No"]);
                    if yes || enter {
                        close = true;
                        let op = op.clone();
                        next = Some(Box::new(move |app: &mut App| match op.kind {
                            OpKind::Delete { .. } => app.start(op, Conflict::Overwrite),
                            _ => app.check_conflicts(op),
                        }));
                    }
                    if no {
                        close = true;
                    }
                });
            }
            Dialog::Conflict { names, op } => {
                let op = op.clone();
                let dest = op.dest.clone().unwrap_or_default();
                dialog_window(ctx, "conflict", "Confirm File Replace".into(), |ui| {
                    ui.horizontal(|ui| {
                        theme::dialog_symbol(ui, "?");
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(format!("{} already exist(s) in {}:", items(names.len()), dest.display())).wrap());
                            ui.add_space(4.0);
                            for n in names.iter().take(8) {
                                ui.label(egui::RichText::new(format!("   {n}")).strong());
                            }
                            if names.len() > 8 {
                                ui.label(format!("   ... and {} more", names.len() - 8));
                            }
                            ui.add_space(4.0);
                            ui.label("Replace the existing items?");
                        });
                    });
                    ui.add_space(12.0);
                    let r = button_row3(ui, &["Replace All", "Skip Existing", "Cancel"]);
                    if r[0] || enter {
                        close = true;
                        let op = op.clone();
                        next = Some(Box::new(move |app: &mut App| app.start(op, Conflict::Overwrite)));
                    }
                    if r[1] {
                        close = true;
                        let op = op.clone();
                        next = Some(Box::new(move |app: &mut App| app.start(op, Conflict::Skip)));
                    }
                    if r[2] {
                        close = true;
                    }
                });
            }
            Dialog::Input { title, prompt, text, purpose, focus } => {
                let mut ok = false;
                dialog_window(ctx, "input", title.clone(), |ui| {
                    ui.label(prompt.as_str());
                    ui.add_space(4.0);
                    let resp = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY).margin(vec2(4.0, 3.0)));
                    if *focus {
                        resp.request_focus();
                        *focus = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        ok = true;
                    }
                    ui.add_space(12.0);
                    let (o, c) = button_row(ui, &["OK", "Cancel"]);
                    ok |= o || enter;
                    if c {
                        close = true;
                    }
                });
                if ok && !text.trim().is_empty() {
                    close = true;
                    let text = text.trim().to_string();
                    let purpose = std::mem::replace(purpose, InputFor::GoTo);
                    next = Some(Box::new(move |app: &mut App| app.finish_input(purpose, text)));
                }
            }
            Dialog::Message { title, text } => {
                dialog_window(ctx, "message", title.clone(), |ui| {
                    ui.horizontal(|ui| {
                        theme::dialog_symbol(ui, "i");
                        ui.add_space(10.0);
                        ui.add(egui::Label::new(text.as_str()).wrap());
                    });
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| {
                        if theme::button_sized(ui, "OK", Some(80.0), false).clicked() || enter {
                            close = true;
                        }
                    });
                });
            }
            Dialog::About => {
                dialog_window(ctx, "about", "About File Manager".into(), |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                        theme::folder_icon(ui.painter(), Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(16.0, 16.0)), true);
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new("File Manager").heading());
                            ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                            ui.add_space(6.0);
                            ui.label("A Windows 3.11 style file manager, written in Rust,");
                            ui.label("with a split view for side-by-side folders.");
                        });
                    });
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| {
                        if theme::button_sized(ui, "OK", Some(80.0), false).clicked() || enter {
                            close = true;
                        }
                    });
                });
            }
        }
        if !close {
            self.dialog = Some(dlg);
        }
        if let Some(f) = next {
            f(self);
        }
    }

    fn finish_input(&mut self, purpose: InputFor, text: String) {
        let base = self.panels[self.active].current.clone();
        let resolve = |t: &str| {
            let p = PathBuf::from(t);
            if p.is_absolute() { p } else { base.join(p) }
        };
        match purpose {
            InputFor::Rename(p) => {
                if text.contains(['\\', '/']) {
                    self.message("Rename", "The new name cannot contain \\ or /.");
                    return;
                }
                let target = p.parent().map(|d| d.join(&text)).unwrap_or_else(|| PathBuf::from(&text));
                if same_path(&target, &p) && target.as_os_str() == p.as_os_str() {
                    return;
                }
                // fs::rename would silently replace an existing file. A change of case only
                // ("a.txt" to "A.txt") is the same file and is fine.
                if !same_path(&target, &p) && target.exists() {
                    self.message("Rename", format!("\"{text}\" already exists in this folder. Choose another name."));
                    return;
                }
                match std::fs::rename(&p, &target) {
                    Ok(()) => {
                        if self.pins.renamed(&p, &target) {
                            self.settings().save();
                        }
                        self.refresh_everything();
                        let a = self.active;
                        self.panels[a].select_names([text.as_str()]);
                    }
                    Err(e) => self.message("Rename", format!("Cannot rename {}:\n{e}", p.display())),
                }
            }
            InputFor::NewFolder(parent, pane) => {
                let target = parent.join(&text);
                match std::fs::create_dir(&target) {
                    Ok(()) => {
                        self.refresh_everything();
                        if same_path(&self.panels[pane].current, &parent) {
                            self.panels[pane].select_names([text.as_str()]);
                        }
                    }
                    Err(e) => self.message("Create Directory", format!("Cannot create {}:\n{e}", target.display())),
                }
            }
            InputFor::CopyTo(sources) | InputFor::MoveTo(sources) if !resolve(&text).is_dir() => {
                let _ = sources;
                self.message("File Manager", format!("The folder \"{text}\" does not exist."));
            }
            InputFor::CopyTo(sources) => {
                self.check_conflicts(PendingOp { kind: OpKind::Copy, sources, dest: Some(resolve(&text)) });
            }
            InputFor::MoveTo(sources) => {
                self.check_conflicts(PendingOp { kind: OpKind::Move, sources, dest: Some(resolve(&text)) });
            }
            InputFor::GoTo => {
                let p = resolve(&text);
                if p.is_dir() {
                    let a = self.active;
                    self.panels[a].navigate(p);
                } else {
                    self.message("Go To", format!("Cannot find \"{text}\"."));
                }
            }
        }
    }
}

thread_local! {
    static CTX: std::cell::RefCell<Option<egui::Context>> = const { std::cell::RefCell::new(None) };
}

fn items(n: usize) -> String {
    if n == 1 { "1 item".into() } else { format!("{n} items") }
}

fn dummy_entry() -> fsutil::Entry {
    fsutil::Entry {
        name: "file".into(),
        path: PathBuf::new(),
        is_dir: false,
        size: 0,
        modified: None,
        attrs: 0,
        is_parent: false,
    }
}

fn status_cell(ui: &mut Ui, text: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    theme::bevel(ui.painter(), rect, false);
    ui.painter().with_clip_rect(rect.shrink(2.0)).text(
        rect.left_center() + vec2(5.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        theme::font(),
        pal().text,
    );
    ui.add_space(4.0);
}

fn button_row(ui: &mut Ui, labels: &[&str; 2]) -> (bool, bool) {
    let r = button_row_n(ui, labels);
    (r[0], r[1])
}

fn button_row3(ui: &mut Ui, labels: &[&str; 3]) -> Vec<bool> {
    button_row_n(ui, labels)
}

fn button_row_n(ui: &mut Ui, labels: &[&str]) -> Vec<bool> {
    let bw = 96.0;
    let gap = 10.0;
    let total = labels.len() as f32 * bw + (labels.len() - 1) as f32 * gap;
    let mut res = Vec::new();
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
        ui.spacing_mut().item_spacing.x = gap;
        for l in labels {
            res.push(theme::button_sized(ui, l, Some(bw), false).clicked());
        }
    });
    res
}

/// A modal dialog box in the current skin.
fn dialog_window(ctx: &egui::Context, id: &str, title: String, body: impl FnOnce(&mut Ui)) {
    egui::Modal::new(Id::unique(("dialog", id)))
        .backdrop_color(Color32::from_black_alpha(40))
        .frame(
            Frame::new()
                .fill(pal().face)
                .stroke(theme::edge())
                .inner_margin(Margin::same(3))
                .corner_radius(CornerRadius::same(pal().radius * 2)),
        )
        .show(ctx, |ui| {
            ui.set_width(420.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            theme::caption(ui, &title, true);
            Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                body(ui);
            });
        });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self) {
        self.settings().save();
    }
}

impl App {
    fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));

        if self.skin != pal().skin {
            theme::apply(&ctx, self.skin);
            self.settings().save();
        }

        // Buttons should not keep keyboard focus: the keyboard drives the file lists.
        if !ctx.egui_wants_keyboard_input() {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }

        // Background housekeeping.
        if self.drives_checked.elapsed() > Duration::from_secs(5) {
            self.drives = fsutil::list_drives();
            self.drives_checked = Instant::now();
        }
        if self.job.is_none() {
            let visible: Vec<usize> = if self.is_split() { vec![0, 1] } else { vec![self.active] };
            for i in visible {
                self.panels[i].poll_changes();
            }
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        self.update_compare();
        self.handle_keys(&ctx);
        self.handle_external_drop(&ctx);
        self.drag_hover = None;
        self.drag_pin = false;

        let title = format!("File Manager - [{}]", self.panels[self.active].current.display());
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        let menu_edge = if self.skin == Skin::Classic { theme::edge() } else { Stroke::NONE };
        egui::Panel::top("menubar")
            .frame(Frame::new().fill(pal().menu_bar).inner_margin(Margin::symmetric(2, 1)).stroke(menu_edge))
            .show_separator_line(false)
            .show(ui, |ui| self.menu_bar(ui));
        egui::Panel::top("toolbar")
            .frame(Frame::new().fill(pal().face).inner_margin(Margin::symmetric(4, 3)))
            .show_separator_line(false)
            .show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("status")
            .frame(Frame::new().fill(pal().face).inner_margin(Margin::symmetric(3, 2)))
            .show_separator_line(false)
            .show(ui, |ui| self.status_bar(ui));

        CentralPanel::default()
            .frame(Frame::new().fill(pal().workspace).inner_margin(Margin::same(4)))
            .show(ui, |ui| {
                self.pane_rects = [None, None];
                match self.split {
                    Split::Single => {
                        let a = self.active;
                        self.show_panel(ui, a);
                    }
                    Split::Vertical | Split::Horizontal => {
                        let side_by_side = self.split == Split::Vertical;
                        let splitter = Splitter {
                            id: Id::unique("pane-split"),
                            side_by_side,
                            gap: 4.0,
                            min: if side_by_side { [220.0; 2] } else { [160.0; 2] },
                        };
                        let mut share = self.split_share;
                        splitter.show(ui, &mut share, |ui, i| self.show_panel(ui, i));
                        self.split_share = share;
                    }
                }
            });

        self.drag_overlay(&ctx);
        self.job_ui(&ctx);
        self.dialog_ui(&ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the whole UI without a window.
    struct Sim {
        ctx: egui::Context,
        app: App,
        size: egui::Vec2,
        time: f64,
    }

    impl Sim {
        fn new(skin: Skin, split: Split, size: egui::Vec2, scale: f32) -> Self {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(scale);
            let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            let s = Settings { left: Some(dir.join("src")), right: Some(dir), split, skin, ..Default::default() };
            let app = App::with_settings(&ctx, s);
            let mut sim = Self { ctx, app, size, time: 0.0 };
            sim.frame(vec![]); // the display scale takes effect after the first frame
            sim
        }

        /// Draw one frame. Returns the width and height of the first pane and the width of each tree.
        fn frame(&mut self, events: Vec<egui::Event>) -> [f32; 4] {
            self.time += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            self.ctx.run_ui(input, |ui| app.draw(ui)).textures_delta.clear();
            let r = self.app.pane_rects[0].unwrap();
            [r.width(), r.height(), self.app.panels[0].tree_rect.width(), self.app.panels[1].tree_rect.width()]
        }
    }

    fn button(at: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    /// Sizes that changed while the pointer wandered over the window with no button pressed.
    fn idle_changes(skin: Skin, split: Split) -> Vec<String> {
        let mut moved = Vec::new();
        for (size, scale) in [
            (vec2(1200.0, 760.0), 1.0),
            (vec2(1013.3, 655.7), 1.25),
            (vec2(640.0, 400.0), 1.0),
            (vec2(640.0, 400.0), 1.5),
        ] {
            let mut sim = Sim::new(skin, split, size, scale);
            for share in [0.5, 0.0, 1.0] {
                sim.app.split_share = share;
                sim.app.panels[0].tree_share = share;
                sim.app.panels[1].tree_share = share;
                let first = sim.frame(vec![]);
                for i in 0..25 {
                    let at = egui::pos2((i * 37 % 100) as f32 * size.x / 100.0, (i * 61 % 100) as f32 * size.y / 100.0);
                    let now = sim.frame(vec![egui::Event::PointerMoved(at)]);
                    if now != first {
                        moved.push(format!("{skin:?} {split:?} {size:?} x{scale} at {share}: {first:?} -> {now:?}"));
                        break;
                    }
                }
            }
        }
        moved
    }

    #[test]
    fn panes_keep_their_size_while_nothing_is_pressed() {
        let moved: Vec<String> = std::thread::scope(|s| {
            let runs: Vec<_> = [Skin::Classic, Skin::Modern]
                .into_iter()
                .flat_map(|k| [Split::Single, Split::Vertical, Split::Horizontal].map(|p| (k, p)))
                .map(|(k, p)| s.spawn(move || idle_changes(k, p)))
                .collect();
            runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
        });
        assert!(moved.is_empty(), "{} cases:\n{}", moved.len(), moved.join("\n"));
    }

    #[test]
    fn only_dragging_moves_the_divider() {
        let mut sim = Sim::new(Skin::Classic, Split::Vertical, vec2(1200.0, 760.0), 1.0);
        let start = sim.frame(vec![])[0];
        let divider = sim.app.pane_rects[0].unwrap().right_center() + vec2(3.0, 0.0);
        sim.frame(vec![egui::Event::PointerMoved(divider)]);
        sim.frame(vec![button(divider, true)]);
        sim.frame(vec![button(divider, false)]);
        assert_eq!(sim.frame(vec![])[0], start, "a click without movement");

        let to = divider - vec2(200.0, 0.0);
        let there = egui::Event::PointerMoved(to);
        // Slowly, and so fast that the last movement and the release fall into one frame.
        for (name, events) in [
            ("slow", vec![vec![button(divider, true)], vec![there.clone()], vec![button(to, false)]]),
            ("fast", vec![vec![button(divider, true)], vec![there.clone(), button(to, false)]]),
        ] {
            sim.app.split_share = 0.5;
            sim.frame(vec![egui::Event::PointerMoved(divider)]);
            for e in events {
                sim.frame(e);
            }
            assert_eq!(sim.frame(vec![])[0], start - 200.0, "{name}");
            sim.frame(vec![egui::Event::PointerMoved(divider)]);
            assert_eq!(sim.frame(vec![])[0], start - 200.0, "after letting go");
        }
    }

    #[test]
    fn sizes_come_back_after_the_window_was_small() {
        let size = vec2(1200.0, 760.0);
        let mut sim = Sim::new(Skin::Modern, Split::Horizontal, size, 1.0);
        let before = sim.frame(vec![]);
        for small in [vec2(300.0, 200.0), vec2(0.0, 0.0)] {
            sim.size = small;
            sim.frame(vec![]);
            sim.frame(vec![]);
        }
        sim.size = size;
        sim.frame(vec![]);
        assert_eq!(sim.frame(vec![]), before);
    }
}

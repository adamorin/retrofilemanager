//! Tiny key=value settings file in %APPDATA%\winfile-rs\settings.ini

use std::path::PathBuf;

use crate::app::Split;
use crate::panel::ViewMode;

pub struct Settings {
    pub left: Option<PathBuf>,
    pub right: Option<PathBuf>,
    pub split: Split,
    pub active: usize,
    pub compare: bool,
    pub show_hidden: bool,
    pub confirm_mouse: bool,
    pub confirm_delete: bool,
    pub view: [ViewMode; 2],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            left: None,
            right: None,
            split: Split::Vertical,
            active: 0,
            compare: false,
            show_hidden: false,
            confirm_mouse: true,
            confirm_delete: true,
            view: [ViewMode::TreeAndDir; 2],
        }
    }
}

fn file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("winfile-rs").join("settings.ini"))
}

fn view_str(v: ViewMode) -> &'static str {
    match v {
        ViewMode::TreeAndDir => "both",
        ViewMode::TreeOnly => "tree",
        ViewMode::DirOnly => "dir",
    }
}

fn parse_view(s: &str) -> ViewMode {
    match s {
        "tree" => ViewMode::TreeOnly,
        "dir" => ViewMode::DirOnly,
        _ => ViewMode::TreeAndDir,
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut s = Settings::default();
        let Some(text) = file().and_then(|f| std::fs::read_to_string(f).ok()) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            let b = v == "1";
            match k.trim() {
                "left" => s.left = Some(PathBuf::from(v)),
                "right" => s.right = Some(PathBuf::from(v)),
                "split" => {
                    s.split = match v {
                        "single" => Split::Single,
                        "horizontal" => Split::Horizontal,
                        _ => Split::Vertical,
                    }
                }
                "active" => s.active = v.parse().unwrap_or(0),
                "compare" => s.compare = b,
                "show_hidden" => s.show_hidden = b,
                "confirm_mouse" => s.confirm_mouse = b,
                "confirm_delete" => s.confirm_delete = b,
                "view_left" => s.view[0] = parse_view(v),
                "view_right" => s.view[1] = parse_view(v),
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) {
        let Some(f) = file() else { return };
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let opt = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let split = match self.split {
            Split::Single => "single",
            Split::Vertical => "vertical",
            Split::Horizontal => "horizontal",
        };
        let b = |v: bool| if v { "1" } else { "0" };
        let text = format!(
            "left={}\nright={}\nsplit={split}\nactive={}\ncompare={}\nshow_hidden={}\nconfirm_mouse={}\nconfirm_delete={}\nview_left={}\nview_right={}\n",
            opt(&self.left),
            opt(&self.right),
            self.active,
            b(self.compare),
            b(self.show_hidden),
            b(self.confirm_mouse),
            b(self.confirm_delete),
            view_str(self.view[0]),
            view_str(self.view[1]),
        );
        let _ = std::fs::write(f, text);
    }
}

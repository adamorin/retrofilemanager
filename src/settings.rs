//! Tiny key=value settings file in %APPDATA%\winfile-rs\settings.ini

use std::path::PathBuf;

use crate::app::Split;
use crate::panel::ViewMode;
use crate::pins::Pins;
use crate::theme::Skin;

#[derive(Debug, PartialEq)]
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
    pub skin: Skin,
    pub pins: Pins,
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
            skin: Skin::Classic,
            pins: Pins::default(),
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
        file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    /// Unknown keys and malformed lines are ignored, so older and newer versions
    /// can read each other's files.
    fn parse(text: &str) -> Self {
        let mut s = Settings::default();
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
                "skin" => s.skin = if v == "modern" { Skin::Modern } else { Skin::Classic },
                "pins_open" => s.pins.open = b,
                // One line per pinned folder, in display order.
                "pin" if !v.is_empty() => {
                    s.pins.add(PathBuf::from(v));
                }
                _ => {}
            }
        }
        s
    }

    fn to_text(&self) -> String {
        let opt = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let split = match self.split {
            Split::Single => "single",
            Split::Vertical => "vertical",
            Split::Horizontal => "horizontal",
        };
        let skin = match self.skin {
            Skin::Classic => "classic",
            Skin::Modern => "modern",
        };
        let b = |v: bool| if v { "1" } else { "0" };
        let mut text = format!(
            "left={}\nright={}\nsplit={split}\nactive={}\ncompare={}\nshow_hidden={}\nconfirm_mouse={}\nconfirm_delete={}\nview_left={}\nview_right={}\nskin={skin}\npins_open={}\n",
            opt(&self.left),
            opt(&self.right),
            self.active,
            b(self.compare),
            b(self.show_hidden),
            b(self.confirm_mouse),
            b(self.confirm_delete),
            view_str(self.view[0]),
            view_str(self.view[1]),
            b(self.pins.open),
        );
        for p in self.pins.list() {
            text.push_str(&format!("pin={}\n", p.to_string_lossy()));
        }
        text
    }

    /// Write to a temporary file and swap it in, so a crash cannot leave a
    /// half-written file behind.
    pub fn save(&self) {
        let Some(f) = file() else { return };
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = f.with_extension("tmp");
        if std::fs::write(&tmp, self.to_text()).is_ok() {
            let _ = std::fs::rename(&tmp, &f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_everything() {
        let mut s = Settings {
            left: Some(PathBuf::from(r"C:\a=b")),
            right: Some(PathBuf::from(r"D:\")),
            split: Split::Horizontal,
            active: 1,
            compare: true,
            confirm_mouse: false,
            view: [ViewMode::DirOnly, ViewMode::TreeOnly],
            skin: Skin::Modern,
            ..Default::default()
        };
        s.pins.add(PathBuf::from(r"C:\z=1"));
        s.pins.add(PathBuf::from(r"C:\a"));
        s.pins.open = false;
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn files_from_before_skins_and_pins_still_load() {
        let s = Settings::parse("left=C:\\x\nsplit=single\nconfirm_delete=0\n");
        assert_eq!(s.split, Split::Single);
        assert!(!s.confirm_delete);
        assert_eq!(s.skin, Skin::Classic);
        assert!(s.pins.list().is_empty() && s.pins.open);
    }

    #[test]
    fn junk_is_ignored() {
        assert_eq!(Settings::parse("???\n=\npin=\nfuture_key=7\n"), Settings::default());
    }
}

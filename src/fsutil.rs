//! File system helpers: drives, directory listings, formatting.

use std::cmp::Ordering;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DriveKind {
    Removable,
    Fixed,
    Network,
    CdRom,
    RamDisk,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct DriveInfo {
    pub letter: char,
    pub kind: DriveKind,
    pub label: String,
}

impl DriveInfo {
    pub fn root(&self) -> PathBuf {
        PathBuf::from(format!("{}:\\", self.letter))
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Enumerate the logical drives of the machine.
pub fn list_drives() -> Vec<DriveInfo> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::{
            GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        };
        let mut out = Vec::new();
        let mask = unsafe { GetLogicalDrives() };
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root = wide(&format!("{letter}:\\"));
            let kind = match unsafe { GetDriveTypeW(root.as_ptr()) } {
                2 => DriveKind::Removable,
                3 => DriveKind::Fixed,
                4 => DriveKind::Network,
                5 => DriveKind::CdRom,
                6 => DriveKind::RamDisk,
                _ => DriveKind::Unknown,
            };
            let mut label = String::new();
            // Only query labels of local fixed disks: removable/network/cd drives can be slow.
            if matches!(kind, DriveKind::Fixed | DriveKind::RamDisk) {
                let mut buf = [0u16; 261];
                let ok = unsafe {
                    GetVolumeInformationW(
                        root.as_ptr(),
                        buf.as_mut_ptr(),
                        buf.len() as u32,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        0,
                    )
                };
                if ok != 0 {
                    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
                    label = String::from_utf16_lossy(&buf[..len]);
                }
            }
            out.push(DriveInfo { letter, kind, label });
        }
        out
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Free and total bytes of the volume containing `path`.
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let p = wide(&path.to_string_lossy());
        let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
        let ok = unsafe { GetDiskFreeSpaceExW(p.as_ptr(), &mut avail, &mut total, &mut free) };
        if ok != 0 { Some((avail, total)) } else { None }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Show the shell "Properties" sheet for a file or folder.
pub fn show_properties(path: &Path) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{
            SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW, ShellExecuteExW,
        };
        let verb = wide("properties");
        let file = wide(&path.to_string_lossy());
        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_INVOKEIDLIST;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.nShow = 5; // SW_SHOW
        unsafe {
            ShellExecuteExW(&mut info);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

pub const ATTR_READONLY: u32 = 0x1;
pub const ATTR_HIDDEN: u32 = 0x2;
pub const ATTR_SYSTEM: u32 = 0x4;
pub const ATTR_ARCHIVE: u32 = 0x20;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub attrs: u32,
    /// The ".." entry that leads to the parent folder.
    pub is_parent: bool,
}

impl Entry {
    pub fn ext_lower(&self) -> String {
        if self.is_dir {
            return String::new();
        }
        Path::new(&self.name)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    }

    pub fn attr_string(&self) -> String {
        let mut s = String::new();
        if self.attrs & ATTR_READONLY != 0 {
            s.push('r');
        }
        if self.attrs & ATTR_HIDDEN != 0 {
            s.push('h');
        }
        if self.attrs & ATTR_SYSTEM != 0 {
            s.push('s');
        }
        if self.attrs & ATTR_ARCHIVE != 0 {
            s.push('a');
        }
        s
    }

    pub fn is_program(&self) -> bool {
        matches!(
            self.ext_lower().as_str(),
            "exe" | "com" | "bat" | "cmd" | "pif" | "msi" | "lnk" | "ps1"
        )
    }

    pub fn is_document(&self) -> bool {
        matches!(
            self.ext_lower().as_str(),
            "txt" | "md" | "doc" | "docx" | "rtf" | "pdf" | "ini" | "log" | "csv" | "xls"
                | "xlsx" | "wri" | "rs" | "toml" | "json" | "xml" | "html" | "htm" | "c"
                | "h" | "cpp" | "py" | "js" | "ts" | "cfg" | "yaml" | "yml"
        )
    }
}

fn attrs_of(meta: &fs::Metadata) -> u32 {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes()
    }
    #[cfg(not(windows))]
    {
        if meta.permissions().readonly() { ATTR_READONLY } else { 0 }
    }
}

/// Read the contents of a folder.
pub fn read_dir(path: &Path, show_hidden: bool) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    if let Some(parent) = path.parent() {
        out.push(Entry {
            name: "..".into(),
            path: parent.to_path_buf(),
            is_dir: true,
            size: 0,
            modified: None,
            attrs: 0,
            is_parent: true,
        });
    }
    for de in fs::read_dir(path)? {
        let Ok(de) = de else { continue };
        let Ok(mut meta) = de.metadata() else { continue };
        if meta.file_type().is_symlink()
            && let Ok(m) = fs::metadata(de.path())
        {
            // Follow symlinks/junctions so they behave like the thing they point to,
            // but keep the link's own attributes for hidden/system filtering.
            let attrs = attrs_of(&meta);
            meta = m;
            if !show_hidden && attrs & (ATTR_HIDDEN | ATTR_SYSTEM) != 0 {
                continue;
            }
        }
        let attrs = attrs_of(&meta);
        if !show_hidden && attrs & (ATTR_HIDDEN | ATTR_SYSTEM) != 0 {
            continue;
        }
        out.push(Entry {
            name: de.file_name().to_string_lossy().into_owned(),
            path: de.path(),
            is_dir: meta.is_dir(),
            size: if meta.is_dir() { 0 } else { meta.len() },
            modified: meta.modified().ok(),
            attrs,
            is_parent: false,
        });
    }
    Ok(out)
}

/// The sub folders of a folder, sorted by name.
pub fn list_subdirs(path: &Path, show_hidden: bool) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(path) {
        for de in rd.flatten() {
            if is_listable_dir(&de, show_hidden) {
                out.push((de.file_name().to_string_lossy().into_owned(), de.path()));
            }
        }
    }
    out.sort_by(|a, b| cmp_names(&a.0, &b.0));
    out
}

fn is_listable_dir(de: &fs::DirEntry, show_hidden: bool) -> bool {
    let Ok(meta) = de.metadata() else { return false };
    let attrs = attrs_of(&meta);
    if !show_hidden && attrs & (ATTR_HIDDEN | ATTR_SYSTEM) != 0 {
        return false;
    }
    if meta.is_dir() {
        return true;
    }
    meta.file_type().is_symlink() && fs::metadata(de.path()).map(|m| m.is_dir()).unwrap_or(false)
}

/// Whether a folder has at least one sub folder (for the +/- markers in the tree).
pub fn has_subdirs(path: &Path, show_hidden: bool) -> bool {
    match fs::read_dir(path) {
        Ok(rd) => rd.flatten().any(|de| is_listable_dir(&de, show_hidden)),
        Err(_) => false,
    }
}

pub fn cmp_names(a: &str, b: &str) -> Ordering {
    let la = a.to_lowercase();
    let lb = b.to_lowercase();
    la.cmp(&lb).then_with(|| a.cmp(b))
}

/// A normalised, case-insensitive key for a path.
pub fn path_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    s.trim_end_matches('\\').to_lowercase()
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

/// True if `inner` is `outer` or lies somewhere below it.
pub fn is_within(inner: &Path, outer: &Path) -> bool {
    let i = path_key(inner);
    let o = path_key(outer);
    i == o || i.starts_with(&format!("{o}\\"))
}

/// The drive/volume root of a path, e.g. `C:\`.
pub fn root_of(p: &Path) -> PathBuf {
    p.ancestors().last().unwrap_or(p).to_path_buf()
}

pub fn same_volume(a: &Path, b: &Path) -> bool {
    same_path(&root_of(a), &root_of(b))
}

pub fn display_name(p: &Path) -> String {
    match p.file_name() {
        Some(n) => n.to_string_lossy().into_owned(),
        None => p.to_string_lossy().into_owned(),
    }
}

/// `1234567` -> `1,234,567`
pub fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn human_size(n: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    if n < 1024 {
        return format!("{} bytes", group_digits(n));
    }
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    format!("{v:.1} {}", UNITS[u])
}

pub fn format_time(t: Option<SystemTime>) -> String {
    match t {
        Some(t) => {
            let dt: chrono::DateTime<chrono::Local> = t.into();
            dt.format("%m/%d/%Y  %I:%M %p").to_string()
        }
        None => String::new(),
    }
}

/// A free name like `report - Copy.txt` / `report - Copy (2).txt` inside `dir`.
pub fn unique_copy_name(dir: &Path, name: &str) -> PathBuf {
    let p = Path::new(name);
    let (stem, ext) = match (p.file_stem(), p.extension()) {
        (Some(s), Some(e)) => (s.to_string_lossy().into_owned(), format!(".{}", e.to_string_lossy())),
        _ => (name.to_string(), String::new()),
    };
    let mut n = 1;
    loop {
        let candidate = if n == 1 {
            format!("{stem} - Copy{ext}")
        } else {
            format!("{stem} - Copy ({n}){ext}")
        };
        let path = dir.join(candidate);
        if !path.exists() {
            return path;
        }
        n += 1;
    }
}

//! Directory listing, entry metadata, sorting and formatting helpers.
//! Everything here is UI-free so it can run on background threads and be unit tested.

use std::{
    cmp::Ordering,
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortKey {
    Name,
    Size,
    Type,
    Modified,
}

impl SortKey {
    pub const ALL: [SortKey; 4] = [
        SortKey::Name,
        SortKey::Size,
        SortKey::Type,
        SortKey::Modified,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SortKey::Name => "Name",
            SortKey::Size => "Size",
            SortKey::Type => "Type",
            SortKey::Modified => "Date modified",
        }
    }
}

/// Coarse file category, used for icon colours and preview decisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Folder,
    Image,
    Text,
    Code,
    Document,
    Audio,
    Video,
    Archive,
    Executable,
    Other,
}

impl FileKind {
    pub fn from_extension(ext: &str) -> Self {
        match ext {
            "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" | "ico" | "svg" | "tif" | "tiff"
            | "heic" => FileKind::Image,
            "txt" | "md" | "log" | "csv" | "ini" | "cfg" | "conf" | "json" | "toml" | "yaml"
            | "yml" | "xml" => FileKind::Text,
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "hpp" | "cs"
            | "java" | "go" | "html" | "css" | "sh" | "bat" | "ps1" | "lua" | "kt" | "swift"
            | "sql" => FileKind::Code,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "rtf"
            | "epub" => FileKind::Document,
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma" | "opus" => FileKind::Audio,
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "flv" | "m4v" => FileKind::Video,
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" | "cab" => FileKind::Archive,
            "exe" | "msi" | "dll" | "com" | "scr" | "jar" => FileKind::Executable,
            _ => FileKind::Other,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    /// Lower-cased name, computed once at load time so sorting/filtering never allocates.
    pub name_lower: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// Lower-case extension without the dot (empty for folders and extension-less files).
    pub ext: String,
    pub hidden: bool,
}

impl Entry {
    pub fn kind(&self) -> FileKind {
        if self.is_dir {
            FileKind::Folder
        } else {
            FileKind::from_extension(&self.ext)
        }
    }

    /// Human-readable type, e.g. "Folder", "PNG file", "File".
    pub fn type_label(&self) -> String {
        if self.is_dir {
            "Folder".to_owned()
        } else if self.ext.is_empty() {
            "File".to_owned()
        } else {
            format!("{} file", self.ext.to_uppercase())
        }
    }

    /// Builds an entry from a path by reading its metadata (follows symlinks).
    pub fn from_path(path: &Path) -> Option<Entry> {
        let meta = fs::metadata(path).ok()?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            // Roots such as "C:\" have no file name; show the full path instead.
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        Some(Self::from_parts(name, path.to_path_buf(), &meta))
    }

    pub fn from_parts(name: String, path: PathBuf, meta: &fs::Metadata) -> Entry {
        let is_dir = meta.is_dir();
        let ext = if is_dir {
            String::new()
        } else {
            path.extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        };
        Entry {
            name_lower: name.to_lowercase(),
            hidden: is_hidden(&name, meta),
            size: if is_dir { 0 } else { meta.len() },
            modified: meta.modified().ok(),
            name,
            path,
            is_dir,
            ext,
        }
    }
}

#[cfg(windows)]
fn is_hidden(_name: &str, meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
}

#[cfg(not(windows))]
fn is_hidden(name: &str, _meta: &fs::Metadata) -> bool {
    name.starts_with('.')
}

/// Used to prune hidden *folders* while walking (files are checked when they match).
pub fn walk_entry_is_hidden(entry: &walkdir::DirEntry) -> bool {
    if !entry.file_type().is_dir() {
        return false;
    }
    match fs::symlink_metadata(entry.path()) {
        Ok(meta) => is_hidden(&entry.file_name().to_string_lossy(), &meta),
        Err(_) => false,
    }
}

pub struct DirListing {
    pub entries: Vec<Entry>,
    /// Entries that could not be read (permissions, vanished mid-listing, ...).
    pub skipped: usize,
}

/// Turns an I/O error into a short message that explains what the user can do.
pub fn friendly_error(err: &io::Error, path: &Path) -> String {
    let shown = path.display();
    match err.kind() {
        io::ErrorKind::PermissionDenied => {
            format!("Access denied: you don't have permission to open \"{shown}\".")
        }
        io::ErrorKind::NotFound => format!("\"{shown}\" no longer exists or the path is invalid."),
        io::ErrorKind::AlreadyExists => format!("\"{shown}\" already exists."),
        _ => format!("{err} (\"{shown}\")"),
    }
}

/// Lists one directory. Never recurses.
pub fn read_dir(path: &Path, show_hidden: bool) -> Result<DirListing, String> {
    let reader = fs::read_dir(path).map_err(|e| friendly_error(&e, path))?;
    let mut entries = Vec::new();
    let mut skipped = 0usize;
    for item in reader {
        let Ok(item) = item else {
            skipped += 1;
            continue;
        };
        // `DirEntry::metadata` does not follow symlinks; resolve links so that a
        // link to a folder behaves like a folder, and fall back to the link itself if broken.
        let meta = match item.metadata() {
            Ok(m) if m.file_type().is_symlink() => {
                fs::metadata(item.path()).or(Ok::<_, io::Error>(m))
            }
            other => other,
        };
        let Ok(meta) = meta else {
            skipped += 1;
            continue;
        };
        let entry = Entry::from_parts(
            item.file_name().to_string_lossy().into_owned(),
            item.path(),
            &meta,
        );
        if show_hidden || !entry.hidden {
            entries.push(entry);
        }
    }
    Ok(DirListing { entries, skipped })
}

/// Case-insensitive "natural" comparison: `file2` sorts before `file10`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut xn = String::new();
                while let Some(c) = ai.next_if(|c| c.is_ascii_digit()) {
                    xn.push(c);
                }
                let mut yn = String::new();
                while let Some(c) = bi.next_if(|c| c.is_ascii_digit()) {
                    yn.push(c);
                }
                let xt = xn.trim_start_matches('0');
                let yt = yn.trim_start_matches('0');
                // Longer digit run (after stripping zeros) is the larger number.
                let ord = xt.len().cmp(&yt.len()).then_with(|| xt.cmp(yt));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                ai.next();
                bi.next();
            }
        }
    }
}

/// Returns indices into `entries` that match `filter`, ordered by the requested sort.
/// Folders always come first, like in Windows Explorer.
pub fn visible_indices(
    entries: &[Entry],
    filter: &str,
    key: SortKey,
    ascending: bool,
) -> Vec<usize> {
    let needle = filter.trim().to_lowercase();
    let mut indices: Vec<usize> = (0..entries.len())
        .filter(|&i| needle.is_empty() || entries[i].name_lower.contains(&needle))
        .collect();

    indices.sort_by(|&ia, &ib| {
        let (a, b) = (&entries[ia], &entries[ib]);
        if a.is_dir != b.is_dir {
            return if a.is_dir {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        let primary = match key {
            SortKey::Name => natural_cmp(&a.name_lower, &b.name_lower),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Type => a.ext.cmp(&b.ext),
            SortKey::Modified => a.modified.cmp(&b.modified),
        };
        let primary = if ascending {
            primary
        } else {
            primary.reverse()
        };
        // Stable, predictable tie-break by name regardless of direction.
        primary.then_with(|| natural_cmp(&a.name_lower, &b.name_lower))
    });
    indices
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn format_time(time: Option<SystemTime>) -> String {
    match time {
        Some(t) => chrono::DateTime::<chrono::Local>::from(t)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        None => "—".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool, size: u64) -> Entry {
        Entry {
            name: name.to_owned(),
            name_lower: name.to_lowercase(),
            path: PathBuf::from(name),
            is_dir,
            size,
            modified: None,
            ext: Path::new(name)
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
            hidden: false,
        }
    }

    #[test]
    fn natural_order() {
        assert_eq!(natural_cmp("file2", "file10"), Ordering::Less);
        assert_eq!(natural_cmp("file010", "file10"), Ordering::Equal);
        assert_eq!(natural_cmp("a1b", "a1c"), Ordering::Less);
        assert_eq!(natural_cmp("", "a"), Ordering::Less);
    }

    #[test]
    fn folders_first_and_filtering() {
        let entries = vec![
            entry("b.txt", false, 5),
            entry("A_dir", true, 0),
            entry("a.txt", false, 9),
            entry("zdir", true, 0),
        ];
        let order = visible_indices(&entries, "", SortKey::Name, true);
        let names: Vec<_> = order.iter().map(|&i| entries[i].name.as_str()).collect();
        assert_eq!(names, ["A_dir", "zdir", "a.txt", "b.txt"]);

        // Descending still keeps folders on top.
        let order = visible_indices(&entries, "", SortKey::Size, false);
        assert!(entries[order[0]].is_dir);
        assert_eq!(entries[order[2]].name, "a.txt");

        let order = visible_indices(&entries, "  DIR ", SortKey::Name, true);
        assert_eq!(order.len(), 2);
    }

    #[test]
    fn size_formatting() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(5 * 1024 * 1024 * 1024), "5.0 GB");
    }

    #[test]
    fn lists_a_real_directory() {
        let dir = std::env::temp_dir().join(format!("rx_fs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("one.txt"), b"hello").unwrap();
        fs::write(dir.join(".hidden"), b"x").unwrap();

        let listing = read_dir(&dir, false).unwrap();
        assert_eq!(listing.entries.len(), if cfg!(windows) { 3 } else { 2 });
        let all = read_dir(&dir, true).unwrap();
        assert_eq!(all.entries.len(), 3);
        let one = all.entries.iter().find(|e| e.name == "one.txt").unwrap();
        assert_eq!(one.size, 5);
        assert_eq!(one.type_label(), "TXT file");

        assert!(read_dir(&dir.join("missing"), true).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}

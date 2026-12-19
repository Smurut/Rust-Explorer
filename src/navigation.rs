//! Locations a tab can show, per-tab back/forward history, and breadcrumb splitting.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Something a tab can display. Besides real folders there are a few virtual pages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Location {
    Dir(PathBuf),
    /// Drive overview / storage analyzer.
    ThisPc,
    Favorites,
    Recent,
}

impl Location {
    /// Short name for tab titles and window text.
    pub fn title(&self) -> String {
        match self {
            Location::Dir(path) => dir_display_name(path),
            Location::ThisPc => "This PC".to_owned(),
            Location::Favorites => "Favorites".to_owned(),
            Location::Recent => "Recent Files".to_owned(),
        }
    }

    pub fn as_dir(&self) -> Option<&Path> {
        match self {
            Location::Dir(p) => Some(p),
            _ => None,
        }
    }

    /// The location one level up. The parent of a drive root is "This PC".
    pub fn parent(&self) -> Option<Location> {
        match self {
            Location::Dir(path) => match path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => {
                    Some(Location::Dir(parent.to_path_buf()))
                }
                _ => Some(Location::ThisPc),
            },
            _ => None,
        }
    }
}

pub fn dir_display_name(path: &Path) -> String {
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        // "C:\" or "/" have no file name.
        None => path
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_owned()
            .or_root(path),
    }
}

trait OrRoot {
    fn or_root(self, path: &Path) -> String;
}
impl OrRoot for String {
    fn or_root(self, path: &Path) -> String {
        if self.is_empty() {
            path.to_string_lossy().into_owned()
        } else {
            self
        }
    }
}

const MAX_HISTORY: usize = 100;

/// Linear back/forward history, one per tab.
#[derive(Clone, Debug)]
pub struct History {
    back: Vec<Location>,
    forward: Vec<Location>,
    current: Location,
}

impl History {
    pub fn new(start: Location) -> Self {
        Self {
            back: Vec::new(),
            forward: Vec::new(),
            current: start,
        }
    }

    pub fn current(&self) -> &Location {
        &self.current
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Navigates somewhere new; clears the forward stack. Returns false if already there.
    pub fn push(&mut self, location: Location) -> bool {
        if location == self.current {
            return false;
        }
        let previous = std::mem::replace(&mut self.current, location);
        self.back.push(previous);
        if self.back.len() > MAX_HISTORY {
            self.back.remove(0);
        }
        self.forward.clear();
        true
    }

    pub fn go_back(&mut self) -> bool {
        match self.back.pop() {
            Some(prev) => {
                let cur = std::mem::replace(&mut self.current, prev);
                self.forward.push(cur);
                true
            }
            None => false,
        }
    }

    pub fn go_forward(&mut self) -> bool {
        match self.forward.pop() {
            Some(next) => {
                let cur = std::mem::replace(&mut self.current, next);
                self.back.push(cur);
                true
            }
            None => false,
        }
    }
}

/// Splits a path into clickable breadcrumb segments `(label, full path)`.
/// A Windows drive becomes a single segment labelled `C:` that points at `C:\`.
pub fn breadcrumb_segments(path: &Path) -> Vec<(String, PathBuf)> {
    let mut segments = Vec::new();
    let mut current = PathBuf::new();
    let mut prefix_label: Option<String> = None;
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                current.push(prefix.as_os_str());
                prefix_label = Some(prefix.as_os_str().to_string_lossy().into_owned());
            }
            Component::RootDir => {
                current.push(component.as_os_str());
                segments.push((
                    prefix_label.take().unwrap_or_else(|| "/".to_owned()),
                    current.clone(),
                ));
            }
            Component::Normal(name) => {
                current.push(name);
                segments.push((name.to_string_lossy().into_owned(), current.clone()));
            }
            Component::CurDir | Component::ParentDir => {}
        }
    }
    // A bare prefix such as "C:" (no root) still needs a usable segment.
    if segments.is_empty() {
        if let Some(label) = prefix_label {
            segments.push((label, current));
        }
    }
    segments
}

/// Turns text typed in the address bar into a path. Returns None for empty input.
pub fn parse_typed_path(input: &str) -> Option<PathBuf> {
    let trimmed = input.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    // "D:" alone means "current directory on D:" to Windows; the user wants the drive root.
    let bytes = trimmed.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Some(PathBuf::from(format!("{trimmed}\\")));
    }
    if let Some(rest) = trimmed.strip_prefix('~') {
        if rest.is_empty() || rest.starts_with(['/', '\\']) {
            let home = dirs::home_dir()?;
            return Some(home.join(rest.trim_start_matches(['/', '\\'])));
        }
    }
    Some(PathBuf::from(trimmed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_back_forward() {
        let a = Location::Dir("/a".into());
        let b = Location::Dir("/b".into());
        let c = Location::Dir("/c".into());
        let mut h = History::new(a.clone());
        assert!(!h.push(a.clone()));
        assert!(h.push(b.clone()));
        assert!(h.push(c.clone()));
        assert!(h.go_back());
        assert_eq!(h.current(), &b);
        assert!(h.can_go_forward());
        assert!(h.push(Location::ThisPc));
        assert!(!h.can_go_forward(), "navigating clears forward history");
        assert!(h.go_back() && h.go_back());
        assert_eq!(h.current(), &a);
        assert!(!h.go_back());
    }

    #[test]
    fn parent_of_root_is_this_pc() {
        #[cfg(not(windows))]
        {
            assert_eq!(Location::Dir("/".into()).parent(), Some(Location::ThisPc));
            assert_eq!(
                Location::Dir("/usr".into()).parent(),
                Some(Location::Dir("/".into()))
            );
        }
        #[cfg(windows)]
        {
            assert_eq!(
                Location::Dir("C:\\".into()).parent(),
                Some(Location::ThisPc)
            );
            assert_eq!(
                Location::Dir("C:\\Users".into()).parent(),
                Some(Location::Dir("C:\\".into()))
            );
        }
        assert_eq!(Location::ThisPc.parent(), None);
    }

    #[test]
    #[cfg(not(windows))]
    fn breadcrumbs_unix() {
        let segs = breadcrumb_segments(Path::new("/home/user/docs"));
        let labels: Vec<_> = segs.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(labels, ["/", "home", "user", "docs"]);
        assert_eq!(segs[2].1, PathBuf::from("/home/user"));
    }

    #[test]
    #[cfg(windows)]
    fn breadcrumbs_windows() {
        let segs = breadcrumb_segments(Path::new("C:\\Users\\me"));
        let labels: Vec<_> = segs.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(labels, ["C:", "Users", "me"]);
        assert_eq!(segs[0].1, PathBuf::from("C:\\"));
    }

    #[test]
    fn typed_paths() {
        assert_eq!(parse_typed_path("   "), None);
        assert_eq!(parse_typed_path("D:"), Some(PathBuf::from("D:\\")));
        assert_eq!(
            parse_typed_path("\"/tmp/x\""),
            Some(PathBuf::from("/tmp/x"))
        );
    }
}

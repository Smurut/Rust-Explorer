//! Persistent user preferences, stored as JSON in the OS config directory.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::filesystem::SortKey;
use crate::navigation::Location;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewMode {
    Grid,
    List,
}

/// Maximum number of entries kept in the "Recent Files" list.
pub const MAX_RECENT: usize = 40;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub sidebar_collapsed: bool,
    pub show_preview: bool,
    pub show_hidden: bool,
    pub view_mode: ViewMode,
    pub sort_key: SortKey,
    pub sort_ascending: bool,
    pub favorites: Vec<PathBuf>,
    pub recent: Vec<PathBuf>,
    pub open_tabs: Vec<Location>,
    pub active_tab: usize,
    pub window_size: [f32; 2],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sidebar_collapsed: false,
            show_preview: false,
            show_hidden: false,
            view_mode: ViewMode::Grid,
            sort_key: SortKey::Name,
            sort_ascending: true,
            favorites: Vec::new(),
            recent: Vec::new(),
            open_tabs: Vec::new(),
            active_tab: 0,
            window_size: [1280.0, 780.0],
        }
    }
}

impl Settings {
    fn config_path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("RustExplorer").join("settings.json"))
    }

    /// Loads settings; any problem (missing file, corrupt JSON) falls back to defaults.
    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(text) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut settings: Self = serde_json::from_str(&text).unwrap_or_default();
        settings.sanitize();
        settings
    }

    /// Keeps values coming from a hand-edited or older file within sane bounds.
    fn sanitize(&mut self) {
        let [w, h] = self.window_size;
        if !(w.is_finite() && h.is_finite())
            || w < 640.0
            || h < 420.0
            || w > 10_000.0
            || h > 10_000.0
        {
            self.window_size = Self::default().window_size;
        }
        self.recent.truncate(MAX_RECENT);
        self.open_tabs.truncate(24);
    }

    /// Writes atomically (temp file + rename) so a crash cannot leave a half-written file.
    pub fn save(&self) -> io::Result<()> {
        let Some(path) = Self::config_path() else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no config directory",
            ));
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &path)
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.iter().any(|p| p == path)
    }

    pub fn toggle_favorite(&mut self, path: &Path) {
        if let Some(pos) = self.favorites.iter().position(|p| p == path) {
            self.favorites.remove(pos);
        } else {
            self.favorites.push(path.to_path_buf());
        }
    }

    /// Moves `path` to the front of the recent list.
    pub fn push_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(MAX_RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_list_is_deduplicated_and_capped() {
        let mut s = Settings::default();
        for i in 0..100 {
            s.push_recent(Path::new(&format!("/tmp/file{i}")));
        }
        s.push_recent(Path::new("/tmp/file50"));
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], Path::new("/tmp/file50"));
        assert_eq!(
            s.recent
                .iter()
                .filter(|p| *p == Path::new("/tmp/file50"))
                .count(),
            1
        );
    }

    #[test]
    fn favorites_toggle() {
        let mut s = Settings::default();
        let p = Path::new("/tmp/fav");
        s.toggle_favorite(p);
        assert!(s.is_favorite(p));
        s.toggle_favorite(p);
        assert!(!s.is_favorite(p));
    }

    #[test]
    fn corrupt_json_falls_back_to_default() {
        let parsed: Settings = serde_json::from_str("{not json").unwrap_or_default();
        assert_eq!(parsed, Settings::default());
    }

    #[test]
    fn partial_json_keeps_defaults_for_missing_fields() {
        let parsed: Settings = serde_json::from_str(r#"{"show_hidden": true}"#).unwrap_or_default();
        assert!(parsed.show_hidden);
        assert_eq!(parsed.view_mode, ViewMode::Grid);
    }
}

//! One browser tab: its location, history, loaded entries, selection and search state.
//!
//! Directory reads happen on a worker thread. Each request carries an id so a slow,
//! outdated listing can never overwrite a newer one.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use walkdir::WalkDir;

use crate::{
    filesystem::{self, Entry, SortKey},
    navigation::{History, Location},
    settings::Settings,
};

/// Upper bounds that keep a deep search from running away on huge drives.
const DEEP_MAX_RESULTS: usize = 2000;
const DEEP_MAX_VISITED: usize = 400_000;

pub struct RenameState {
    pub path: PathBuf,
    pub text: String,
    /// True on the first frame so the editor can grab focus and pre-select the name.
    pub fresh: bool,
}

enum DeepMsg {
    Batch(Vec<Entry>),
    Done { truncated: bool },
}

pub struct DeepSearch {
    pub query: String,
    pub done: bool,
    pub truncated: bool,
    rx: Receiver<DeepMsg>,
    cancel: Arc<AtomicBool>,
}

struct Loaded {
    entries: Vec<Entry>,
    skipped: usize,
    mtime: Option<SystemTime>,
}

pub struct Tab {
    pub id: u64,
    pub history: History,
    pub entries: Vec<Entry>,
    /// Indices into `entries`, filtered and sorted. Rebuilt lazily by `refresh_visible`.
    pub visible: Vec<usize>,
    visible_stamp: Option<(String, SortKey, bool, u64)>,
    entries_version: u64,

    pub selection: HashSet<PathBuf>,
    pub cursor: Option<PathBuf>,
    pub anchor: Option<PathBuf>,

    pub search: String,
    pub rename: Option<RenameState>,
    pub deep: Option<DeepSearch>,

    pub error: Option<String>,
    pub skipped: usize,
    pub loading: bool,
    load_id: u64,
    load_rx: Option<Receiver<(u64, Result<Loaded, String>)>>,
    dir_mtime: Option<SystemTime>,

    /// Applied once the next listing arrives (select pasted items, start renaming a new folder).
    pub pending_select: Vec<PathBuf>,
    pub pending_rename: bool,

    // Scroll bookkeeping reported by the file view so keyboard navigation can keep the cursor visible.
    pub scroll_y: f32,
    pub view_h: f32,
    pub grid_cols: usize,
    pub scroll_to_row: Option<usize>,
    /// Set after navigation so the file view jumps back to the top.
    pub reset_scroll: bool,
}

impl Tab {
    pub fn new(id: u64, location: Location, ctx: &egui::Context, settings: &Settings) -> Self {
        let mut tab = Tab {
            id,
            history: History::new(location),
            entries: Vec::new(),
            visible: Vec::new(),
            visible_stamp: None,
            entries_version: 0,
            selection: HashSet::new(),
            cursor: None,
            anchor: None,
            search: String::new(),
            rename: None,
            deep: None,
            error: None,
            skipped: 0,
            loading: false,
            load_id: 0,
            load_rx: None,
            dir_mtime: None,
            pending_select: Vec::new(),
            pending_rename: false,
            scroll_y: 0.0,
            view_h: 0.0,
            grid_cols: 1,
            scroll_to_row: None,
            reset_scroll: false,
        };
        tab.reload(ctx, settings);
        tab
    }

    pub fn location(&self) -> &Location {
        self.history.current()
    }

    pub fn title(&self) -> String {
        self.location().title()
    }

    // ---------------------------------------------------------------- navigation

    pub fn navigate(&mut self, location: Location, ctx: &egui::Context, settings: &Settings) {
        if self.history.push(location) {
            self.after_location_change(ctx, settings);
        }
    }

    pub fn go_back(&mut self, ctx: &egui::Context, settings: &Settings) {
        if self.history.go_back() {
            self.after_location_change(ctx, settings);
        }
    }

    pub fn go_forward(&mut self, ctx: &egui::Context, settings: &Settings) {
        if self.history.go_forward() {
            self.after_location_change(ctx, settings);
        }
    }

    pub fn go_up(&mut self, ctx: &egui::Context, settings: &Settings) {
        if let Some(parent) = self.location().parent() {
            self.navigate(parent, ctx, settings);
        }
    }

    fn after_location_change(&mut self, ctx: &egui::Context, settings: &Settings) {
        self.cancel_deep_search();
        self.selection.clear();
        self.cursor = None;
        self.anchor = None;
        self.search.clear();
        self.rename = None;
        self.pending_select.clear();
        self.pending_rename = false;
        self.scroll_y = 0.0;
        self.reset_scroll = true;
        self.reload(ctx, settings);
    }

    // ------------------------------------------------------------------- loading

    /// (Re)reads the current location on a worker thread. Selection is kept where possible.
    pub fn reload(&mut self, ctx: &egui::Context, settings: &Settings) {
        self.cancel_deep_search();
        self.load_id += 1;
        let request_id = self.load_id;
        let (tx, rx) = mpsc::channel();
        self.load_rx = Some(rx); // dropping the previous receiver orphans any older request
        self.loading = true;
        self.error = None;

        let location = self.location().clone();
        let show_hidden = settings.show_hidden;
        let virtual_list = match &location {
            Location::Favorites => Some(settings.favorites.clone()),
            Location::Recent => Some(settings.recent.clone()),
            _ => None,
        };
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = match (&location, virtual_list) {
                (Location::Dir(path), _) => {
                    filesystem::read_dir(path, show_hidden).map(|listing| Loaded {
                        entries: listing.entries,
                        skipped: listing.skipped,
                        mtime: std::fs::metadata(path).and_then(|m| m.modified()).ok(),
                    })
                }
                (_, Some(paths)) => Ok(Loaded {
                    entries: paths.iter().filter_map(|p| Entry::from_path(p)).collect(),
                    skipped: 0,
                    mtime: None,
                }),
                _ => Ok(Loaded {
                    entries: Vec::new(),
                    skipped: 0,
                    mtime: None,
                }),
            };
            let _ = tx.send((request_id, result));
            ctx.request_repaint();
        });
    }

    /// Reloads only if the folder's modification time changed (used when the window regains focus).
    pub fn reload_if_changed(&mut self, ctx: &egui::Context, settings: &Settings) {
        if self.loading || self.deep.is_some() {
            return;
        }
        if let Location::Dir(path) = self.location() {
            let current = std::fs::metadata(path).and_then(|m| m.modified()).ok();
            if current != self.dir_mtime {
                self.reload(ctx, settings);
            }
        }
    }

    /// Collects finished background work. Returns true when something changed.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let mut changed = false;

        if let Some(rx) = &self.load_rx {
            match rx.try_recv() {
                Ok((id, result)) if id == self.load_id => {
                    self.load_rx = None;
                    self.loading = false;
                    self.apply_load(result);
                    changed = true;
                }
                Ok(_) => {} // stale answer
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.load_rx = None;
                    self.loading = false;
                    changed = true;
                }
            }
        }

        if let Some(deep) = &mut self.deep {
            let mut new_entries = Vec::new();
            loop {
                match deep.rx.try_recv() {
                    Ok(DeepMsg::Batch(batch)) => new_entries.extend(batch),
                    Ok(DeepMsg::Done { truncated }) => {
                        deep.done = true;
                        deep.truncated = truncated;
                        changed = true;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        deep.done = true;
                        break;
                    }
                }
            }
            if !new_entries.is_empty() {
                self.entries.extend(new_entries);
                self.entries_version += 1;
                changed = true;
            }
        }
        if changed {
            ctx.request_repaint();
        }
        changed
    }

    fn apply_load(&mut self, result: Result<Loaded, String>) {
        match result {
            Ok(loaded) => {
                self.entries = loaded.entries;
                self.skipped = loaded.skipped;
                self.dir_mtime = loaded.mtime;
                self.error = None;
            }
            Err(message) => {
                self.entries.clear();
                self.skipped = 0;
                self.error = Some(message);
            }
        }
        self.entries_version += 1;

        // Drop selection of items that no longer exist.
        let existing: HashSet<&PathBuf> = self.entries.iter().map(|e| &e.path).collect();
        self.selection.retain(|p| existing.contains(p));
        if self.cursor.as_ref().is_some_and(|c| !existing.contains(c)) {
            self.cursor = None;
        }
        if self.anchor.as_ref().is_some_and(|c| !existing.contains(c)) {
            self.anchor = None;
        }

        if !self.pending_select.is_empty() {
            let wanted: HashSet<PathBuf> = std::mem::take(&mut self.pending_select)
                .into_iter()
                .collect();
            let found: Vec<PathBuf> = self
                .entries
                .iter()
                .filter(|e| wanted.contains(&e.path))
                .map(|e| e.path.clone())
                .collect();
            if !found.is_empty() {
                self.selection = found.iter().cloned().collect();
                self.cursor = found.first().cloned();
                self.anchor = self.cursor.clone();
                if self.pending_rename && found.len() == 1 {
                    let name = self
                        .entries
                        .iter()
                        .find(|e| e.path == found[0])
                        .map(|e| e.name.clone())
                        .unwrap_or_default();
                    self.rename = Some(RenameState {
                        path: found[0].clone(),
                        text: name,
                        fresh: true,
                    });
                }
                // Row lookup happens after the visible list is rebuilt.
                self.scroll_to_row = Some(usize::MAX);
            }
        }
        self.pending_rename = false;
    }

    // --------------------------------------------------------------- deep search

    pub fn start_deep_search(&mut self, ctx: &egui::Context, show_hidden: bool) {
        let query = self.search.trim().to_lowercase();
        let Location::Dir(root) = self.location().clone() else {
            return;
        };
        if query.is_empty() {
            return;
        }
        self.cancel_deep_search();
        self.load_rx = None; // ignore any listing still in flight
        self.loading = false;
        self.entries.clear();
        self.entries_version += 1;
        self.selection.clear();
        self.cursor = None;
        self.anchor = None;
        self.error = None;

        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        self.deep = Some(DeepSearch {
            query: query.clone(),
            done: false,
            truncated: false,
            rx,
            cancel: cancel.clone(),
        });

        let ctx = ctx.clone();
        thread::spawn(move || {
            let mut batch: Vec<Entry> = Vec::new();
            let mut found = 0usize;
            let mut visited = 0usize;
            let mut truncated = false;
            let mut last_flush = Instant::now();

            let walker = WalkDir::new(&root)
                .min_depth(1)
                .follow_links(false)
                .into_iter()
                .filter_entry(|e| show_hidden || !filesystem::walk_entry_is_hidden(e));

            for item in walker {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(item) = item else { continue };
                visited += 1;
                if visited > DEEP_MAX_VISITED {
                    truncated = true;
                    break;
                }
                let name = item.file_name().to_string_lossy();
                if name.to_lowercase().contains(&query) {
                    if let Ok(meta) = std::fs::symlink_metadata(item.path()) {
                        let entry =
                            Entry::from_parts(name.into_owned(), item.path().to_path_buf(), &meta);
                        if show_hidden || !entry.hidden {
                            batch.push(entry);
                            found += 1;
                        }
                    }
                    if found >= DEEP_MAX_RESULTS {
                        truncated = true;
                        break;
                    }
                }
                if batch.len() >= 100
                    || (!batch.is_empty() && last_flush.elapsed() > Duration::from_millis(200))
                {
                    if tx.send(DeepMsg::Batch(std::mem::take(&mut batch))).is_err() {
                        return; // tab no longer listening
                    }
                    last_flush = Instant::now();
                    ctx.request_repaint();
                }
            }
            if !batch.is_empty() {
                let _ = tx.send(DeepMsg::Batch(batch));
            }
            let _ = tx.send(DeepMsg::Done { truncated });
            ctx.request_repaint();
        });
    }

    pub fn cancel_deep_search(&mut self) {
        if let Some(deep) = self.deep.take() {
            deep.cancel.store(true, Ordering::Relaxed);
        }
    }

    // ------------------------------------------------------------ visible list

    /// Rebuilds `visible` when the entries, filter or sort changed since the last call.
    pub fn refresh_visible(&mut self, settings: &Settings) {
        let filter = if self.deep.is_some() {
            String::new()
        } else {
            self.search.clone()
        };
        let stamp = (
            filter,
            settings.sort_key,
            settings.sort_ascending,
            self.entries_version,
        );
        if self.visible_stamp.as_ref() == Some(&stamp) {
            return;
        }
        self.visible = filesystem::visible_indices(&self.entries, &stamp.0, stamp.1, stamp.2);
        self.visible_stamp = Some(stamp);

        // Keep the selection limited to what is still visible.
        let visible_paths: HashSet<&PathBuf> = self
            .visible
            .iter()
            .map(|&i| &self.entries[i].path)
            .collect();
        self.selection.retain(|p| visible_paths.contains(p));

        if self.scroll_to_row == Some(usize::MAX) {
            self.scroll_to_row = self.cursor.as_ref().and_then(|c| self.row_of(c));
        }
    }

    pub fn entry_at_row(&self, row: usize) -> Option<&Entry> {
        self.visible.get(row).and_then(|&i| self.entries.get(i))
    }

    pub fn row_of(&self, path: &PathBuf) -> Option<usize> {
        self.visible
            .iter()
            .position(|&i| &self.entries[i].path == path)
    }

    // --------------------------------------------------------------- selection

    pub fn select_only(&mut self, path: &Path) {
        self.selection.clear();
        self.selection.insert(path.to_path_buf());
        self.cursor = Some(path.to_path_buf());
        self.anchor = self.cursor.clone();
    }

    pub fn toggle_selected(&mut self, path: &PathBuf) {
        if !self.selection.remove(path) {
            self.selection.insert(path.clone());
        }
        self.cursor = Some(path.clone());
        self.anchor = Some(path.clone());
    }

    /// Shift-click / Shift-arrow: select everything between the anchor and `row`.
    pub fn select_range_to(&mut self, row: usize) {
        let Some(target) = self.entry_at_row(row).map(|e| e.path.clone()) else {
            return;
        };
        let anchor_row = self
            .anchor
            .as_ref()
            .and_then(|a| self.row_of(a))
            .unwrap_or(row);
        let (lo, hi) = (anchor_row.min(row), anchor_row.max(row));
        self.selection = (lo..=hi)
            .filter_map(|r| self.entry_at_row(r).map(|e| e.path.clone()))
            .collect();
        self.cursor = Some(target);
        if self.anchor.is_none() {
            self.anchor = self.cursor.clone();
        }
    }

    pub fn select_all(&mut self) {
        self.selection = self
            .visible
            .iter()
            .map(|&i| self.entries[i].path.clone())
            .collect();
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    /// Moves the keyboard cursor to `row` (clamped), optionally extending the selection.
    pub fn move_cursor_to(&mut self, row: usize, extend: bool) {
        if self.visible.is_empty() {
            return;
        }
        let row = row.min(self.visible.len() - 1);
        if extend {
            self.select_range_to(row);
        } else if let Some(path) = self.entry_at_row(row).map(|e| e.path.clone()) {
            self.select_only(&path);
        }
        self.scroll_to_row = Some(row);
    }

    /// Cursor row, or None when nothing is focused.
    pub fn cursor_row(&self) -> Option<usize> {
        self.cursor.as_ref().and_then(|c| self.row_of(c))
    }

    /// Selected paths in on-screen order.
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.visible
            .iter()
            .map(|&i| &self.entries[i])
            .filter(|e| self.selection.contains(&e.path))
            .map(|e| e.path.clone())
            .collect()
    }

    pub fn selected_entries(&self) -> Vec<&Entry> {
        self.visible
            .iter()
            .map(|&i| &self.entries[i])
            .filter(|e| self.selection.contains(&e.path))
            .collect()
    }

    /// The folder new items are created/pasted into (None on virtual pages).
    pub fn current_dir(&self) -> Option<PathBuf> {
        self.location().as_dir().map(|p| p.to_path_buf())
    }

    pub fn start_rename(&mut self, path: &PathBuf) {
        if let Some(entry) = self.entries.iter().find(|e| &e.path == path) {
            self.rename = Some(RenameState {
                path: path.clone(),
                text: entry.name.clone(),
                fresh: true,
            });
        }
    }
}

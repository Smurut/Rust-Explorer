//! Application state and the per-frame loop: layout, keyboard shortcuts, and the
//! single place where UI `Action`s are turned into state changes and file operations.

use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use egui::{Event, Id, Key, Margin, Modifiers, Panel, RichText, Ui};

use crate::{
    file_operations::{self, ClipboardState, OpOutcome},
    filesystem,
    navigation::{parse_typed_path, Location},
    preview::PreviewManager,
    settings::Settings,
    storage::{self, DriveInfo},
    tabs::Tab,
    ui::{
        self, file_view, icons,
        preview_panel::{self, Subject},
        sidebar::{self, QuickLink, SidebarData},
        statusbar::{self, Status, StatusBarData, StatusKind},
        storage_view::{self, StorageData},
        theme,
        toolbar::{self, CommandState, TabInfo},
        Action,
    },
};

/// Opening more files than this in one go is almost certainly a mistake.
const MAX_OPEN_AT_ONCE: usize = 10;
const STATUS_LIFETIME: Duration = Duration::from_secs(8);

/// A destructive operation waiting for the user's confirmation.
struct PendingDelete {
    paths: Vec<PathBuf>,
    permanent: bool,
}

/// A paste/delete running on a worker thread.
struct BusyOp {
    label: String,
    rx: Receiver<OpOutcome>,
    /// A cut-paste empties the clipboard when it succeeds.
    clears_clipboard: bool,
    /// Folder the items were pasted into (selected afterwards).
    select_in: Option<PathBuf>,
}

pub struct RustExplorerApp {
    settings: Settings,
    tabs: Vec<Tab>,
    active: usize,
    next_tab_id: u64,

    clipboard: Option<ClipboardState>,
    quick_links: Vec<QuickLink>,
    drives: Vec<DriveInfo>,
    drives_rx: Option<Receiver<Vec<DriveInfo>>>,
    /// Result of the native folder picker (None inside = dialog cancelled).
    folder_pick_rx: Option<Receiver<Option<PathBuf>>>,

    preview: PreviewManager,
    status: Option<(Status, Instant)>,
    busy: Option<BusyOp>,
    pending_delete: Option<PendingDelete>,
    address_edit: Option<String>,

    window_size: [f32; 2],
    was_focused: bool,
    last_title: String,
}

impl RustExplorerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: Settings) -> Self {
        theme::apply(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();

        let mut app = Self {
            window_size: settings.window_size,
            settings,
            tabs: Vec::new(),
            active: 0,
            next_tab_id: 1,
            clipboard: None,
            quick_links: quick_links(),
            drives: Vec::new(),
            drives_rx: None,
            folder_pick_rx: None,
            preview: PreviewManager::new(),
            status: None,
            busy: None,
            pending_delete: None,
            address_edit: None,
            was_focused: true,
            last_title: String::new(),
        };

        // Restore tabs from the last session; folders that vanished fall back to the home folder.
        let saved: Vec<Location> = app.settings.open_tabs.clone();
        for location in saved {
            let location = match location {
                Location::Dir(path) if !path.is_dir() => default_location(),
                other => other,
            };
            app.push_tab(location, &ctx);
        }
        if app.tabs.is_empty() {
            app.push_tab(default_location(), &ctx);
        }
        app.active = app.settings.active_tab.min(app.tabs.len() - 1);
        app.refresh_drives(&ctx);
        app
    }

    // ------------------------------------------------------------------ helpers

    fn push_tab(&mut self, location: Location, ctx: &egui::Context) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab::new(id, location, ctx, &self.settings));
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    fn set_status(&mut self, text: impl Into<String>, kind: StatusKind) {
        self.status = Some((
            Status {
                text: text.into(),
                kind,
            },
            Instant::now(),
        ));
    }

    fn refresh_drives(&mut self, ctx: &egui::Context) {
        if self.drives_rx.is_some() {
            return; // a query is already running
        }
        let (tx, rx) = mpsc::channel();
        self.drives_rx = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(storage::query_drives());
            ctx.request_repaint();
        });
    }

    fn reload_all_tabs(&mut self, ctx: &egui::Context) {
        let settings = &self.settings;
        for tab in &mut self.tabs {
            tab.reload(ctx, settings);
        }
    }

    fn save_settings(&mut self) {
        self.settings.open_tabs = self.tabs.iter().map(|t| t.location().clone()).collect();
        self.settings.active_tab = self.active;
        self.settings.window_size = self.window_size;
        if let Err(err) = self.settings.save() {
            eprintln!("Could not save settings: {err}");
        }
    }

    fn start_op(
        &mut self,
        label: &str,
        clears_clipboard: bool,
        select_in: Option<PathBuf>,
        job: impl FnOnce() -> OpOutcome + Send + 'static,
        ctx: &egui::Context,
    ) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
        self.busy = Some(BusyOp {
            label: label.to_owned(),
            rx,
            clears_clipboard,
            select_in,
        });
    }

    // --------------------------------------------------------------- background work

    fn poll_background(&mut self, ctx: &egui::Context) {
        for tab in &mut self.tabs {
            tab.poll(ctx);
        }

        if let Some(rx) = &self.drives_rx {
            match rx.try_recv() {
                Ok(drives) => {
                    self.drives = drives;
                    self.drives_rx = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.drives_rx = None,
            }
        }

        if let Some(rx) = &self.folder_pick_rx {
            match rx.try_recv() {
                Ok(picked) => {
                    self.folder_pick_rx = None;
                    if let Some(path) = picked {
                        if !self.settings.is_favorite(&path) {
                            self.apply(Action::ToggleFavorite(path), ctx);
                        }
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.folder_pick_rx = None,
            }
        }

        let finished = match &self.busy {
            Some(op) => match op.rx.try_recv() {
                Ok(outcome) => Some(Some(outcome)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(None),
            },
            None => None,
        };
        if let Some(outcome) = finished {
            if let Some(op) = self.busy.take() {
                match outcome {
                    Some(outcome) => self.finish_op(op, outcome, ctx),
                    None => {
                        self.set_status("The operation stopped unexpectedly.", StatusKind::Error)
                    }
                }
            }
        }

        if let Some((_, since)) = &self.status {
            if since.elapsed() >= STATUS_LIFETIME {
                self.status = None;
            } else {
                ctx.request_repaint_after(STATUS_LIFETIME - since.elapsed());
            }
        }
    }

    fn finish_op(&mut self, op: BusyOp, outcome: OpOutcome, ctx: &egui::Context) {
        // Every tab showing an affected folder must reload.
        let settings = &self.settings;
        for tab in &mut self.tabs {
            let affected = tab
                .location()
                .as_dir()
                .is_some_and(|dir| outcome.affected_dirs.contains(dir));
            if affected || matches!(tab.location(), Location::Recent | Location::Favorites) {
                tab.reload(ctx, settings);
            }
        }
        if let Some(folder) = &op.select_in {
            let active_dir = self.tab().current_dir();
            if active_dir.as_ref() == Some(folder) && !outcome.resulting_paths.is_empty() {
                self.tab_mut().pending_select = outcome.resulting_paths.clone();
            }
        }
        if op.clears_clipboard && !outcome.is_failure() {
            self.clipboard = None;
        }

        if outcome.is_failure() {
            let first = outcome.errors.first().cloned().unwrap_or_default();
            let more = outcome.errors.len().saturating_sub(1);
            let suffix = if more > 0 {
                format!(
                    " (+{more} more problem{})",
                    if more == 1 { "" } else { "s" }
                )
            } else {
                String::new()
            };
            self.set_status(
                format!("{} {first}{suffix}", outcome.message),
                StatusKind::Error,
            );
        } else {
            self.set_status(outcome.message, StatusKind::Success);
        }
        self.refresh_drives(ctx);
    }

    // ---------------------------------------------------------------------- actions

    fn apply(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            // ---- navigation
            Action::Navigate(location) => self.navigate(location, ctx),
            Action::NavigateNewTab(location) => {
                self.push_tab(location, ctx);
                self.active = self.tabs.len() - 1;
            }
            Action::NavigateTyped(text) => self.navigate_typed(&text, ctx),
            Action::Open(path) => self.open_path(path, ctx),
            Action::RevealInFolder(path) => {
                if let Some(parent) = path.parent() {
                    let settings = &self.settings;
                    let tab = &mut self.tabs[self.active];
                    tab.navigate(Location::Dir(parent.to_path_buf()), ctx, settings);
                    tab.pending_select = vec![path];
                }
            }
            Action::Back => self.nav_with(ctx, |tab, ctx, s| tab.go_back(ctx, s)),
            Action::Forward => self.nav_with(ctx, |tab, ctx, s| tab.go_forward(ctx, s)),
            Action::Up => self.nav_with(ctx, |tab, ctx, s| tab.go_up(ctx, s)),
            Action::Refresh => {
                let settings = &self.settings;
                self.tabs[self.active].reload(ctx, settings);
                if *self.tabs[self.active].location() == Location::ThisPc {
                    self.refresh_drives(ctx);
                }
            }
            Action::RefreshDrives => self.refresh_drives(ctx),
            Action::OpenSelection => self.open_selection(ctx),
            Action::EscapePressed => self.on_escape(ctx),
            Action::EditAddress => {
                let text = match self.tab().location() {
                    Location::Dir(path) => path.to_string_lossy().into_owned(),
                    _ => String::new(),
                };
                self.address_edit = Some(text);
            }

            // ---- tabs
            Action::NewTab => {
                let location = match self.tab().location() {
                    Location::Dir(path) => Location::Dir(path.clone()),
                    _ => default_location(),
                };
                self.push_tab(location, ctx);
                self.active = self.tabs.len() - 1;
            }
            Action::CloseTab(index) => self.close_tab(index),
            Action::SwitchTab(index) => {
                if index < self.tabs.len() && index != self.active {
                    self.switch_tab(index, ctx);
                }
            }
            Action::NextTab => {
                let next = (self.active + 1) % self.tabs.len();
                self.switch_tab(next, ctx);
            }
            Action::PrevTab => {
                let prev = (self.active + self.tabs.len() - 1) % self.tabs.len();
                self.switch_tab(prev, ctx);
            }

            // ---- file operations
            Action::NewFolder => self.new_folder(ctx),
            Action::Cut => self.copy_or_cut(true, ctx),
            Action::Copy => self.copy_or_cut(false, ctx),
            Action::Paste => self.paste(ctx),
            Action::StartRename => {
                let selected = self.tab().selected_paths();
                if selected.len() == 1 {
                    self.tab_mut().start_rename(&selected[0]);
                }
            }
            Action::CommitRename { path, new_name } => self.commit_rename(path, new_name, ctx),
            Action::CancelRename => self.tab_mut().rename = None,
            Action::RequestDelete { permanent } => {
                let paths = self.tab().selected_paths();
                if !paths.is_empty() && self.busy.is_none() {
                    self.pending_delete = Some(PendingDelete { paths, permanent });
                }
            }
            Action::SelectAll => self.tab_mut().select_all(),
            Action::SelectNone => self.tab_mut().clear_selection(),
            Action::CopyPath(path) => {
                ctx.copy_text(path.to_string_lossy().into_owned());
                self.set_status("Path copied to the clipboard.", StatusKind::Info);
            }
            Action::ToggleFavorite(path) => {
                self.settings.toggle_favorite(&path);
                let added = self.settings.is_favorite(&path);
                self.set_status(
                    if added {
                        "Added to Favorites."
                    } else {
                        "Removed from Favorites."
                    },
                    StatusKind::Info,
                );
                let settings = &self.settings;
                for tab in &mut self.tabs {
                    if *tab.location() == Location::Favorites {
                        tab.reload(ctx, settings);
                    }
                }
                self.save_settings();
            }
            Action::AddFavoriteFolder => {
                if self.folder_pick_rx.is_none() {
                    let (tx, rx) = mpsc::channel();
                    self.folder_pick_rx = Some(rx);
                    let ctx = ctx.clone();
                    // The native dialog blocks until closed, so it gets its own thread.
                    thread::spawn(move || {
                        let picked = rfd::FileDialog::new()
                            .set_title("Choose a folder to add to Favorites")
                            .pick_folder();
                        let _ = tx.send(picked);
                        ctx.request_repaint();
                    });
                }
            }
            Action::ClearRecent => {
                self.settings.recent.clear();
                let settings = &self.settings;
                for tab in &mut self.tabs {
                    if *tab.location() == Location::Recent {
                        tab.reload(ctx, settings);
                    }
                }
            }

            // ---- search
            Action::FocusSearch => {
                ctx.memory_mut(|m| m.request_focus(Id::unique(ui::SEARCH_BOX_ID)))
            }
            Action::SearchChanged => {
                // Editing the query leaves deep-search mode and goes back to plain filtering.
                if self.tab().deep.is_some() {
                    let settings = &self.settings;
                    self.tabs[self.active].reload(ctx, settings);
                }
            }
            Action::DeepSearch => {
                let show_hidden = self.settings.show_hidden;
                self.tab_mut().start_deep_search(ctx, show_hidden);
            }
            Action::ClearSearch => {
                let settings = &self.settings;
                let tab = &mut self.tabs[self.active];
                let was_deep = tab.deep.is_some();
                tab.search.clear();
                if was_deep {
                    tab.reload(ctx, settings);
                }
            }

            // ---- view
            Action::SetViewMode(mode) => {
                self.settings.view_mode = mode;
                self.save_settings();
            }
            Action::SortBy(key) => {
                if self.settings.sort_key == key {
                    self.settings.sort_ascending = !self.settings.sort_ascending;
                } else {
                    self.settings.sort_key = key;
                    self.settings.sort_ascending = true;
                }
                self.save_settings();
            }
            Action::ToggleSortDirection => {
                self.settings.sort_ascending = !self.settings.sort_ascending;
                self.save_settings();
            }
            Action::TogglePreview => {
                self.settings.show_preview = !self.settings.show_preview;
                if !self.settings.show_preview {
                    self.preview.clear();
                }
                self.save_settings();
            }
            Action::ToggleSidebar => {
                self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
                self.save_settings();
            }
            Action::ToggleHidden => {
                self.settings.show_hidden = !self.settings.show_hidden;
                self.reload_all_tabs(ctx);
                self.save_settings();
            }
        }
    }

    fn nav_with(
        &mut self,
        ctx: &egui::Context,
        f: impl FnOnce(&mut Tab, &egui::Context, &Settings),
    ) {
        let settings = &self.settings;
        f(&mut self.tabs[self.active], ctx, settings);
        if *self.tabs[self.active].location() == Location::ThisPc {
            self.refresh_drives(ctx);
        }
    }

    fn navigate(&mut self, location: Location, ctx: &egui::Context) {
        if location == Location::ThisPc {
            self.refresh_drives(ctx);
        }
        let settings = &self.settings;
        self.tabs[self.active].navigate(location, ctx, settings);
    }

    fn switch_tab(&mut self, index: usize, ctx: &egui::Context) {
        self.active = index;
        self.address_edit = None;
        let settings = &self.settings;
        // The folder may have changed while another tab was in front.
        self.tabs[index].reload_if_changed(ctx, settings);
    }

    fn close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return;
        }
        // Dropping the tab drops its channels; running workers notice and stop.
        self.tabs[index].cancel_deep_search();
        self.tabs.remove(index);
        if index < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.address_edit = None;
    }

    fn navigate_typed(&mut self, text: &str, ctx: &egui::Context) {
        let Some(path) = parse_typed_path(text) else {
            return;
        };
        if path.is_dir() {
            self.navigate(Location::Dir(path), ctx);
        } else if path.is_file() {
            // A file path: show its folder and select it, like Explorer.
            self.apply(Action::RevealInFolder(path), ctx);
        } else {
            self.set_status(
                format!(
                    "Windows can't find \"{}\". Check the spelling and try again.",
                    path.display()
                ),
                StatusKind::Error,
            );
        }
    }

    fn open_path(&mut self, path: PathBuf, ctx: &egui::Context) {
        match std::fs::metadata(&path) {
            Ok(meta) if meta.is_dir() => self.navigate(Location::Dir(path), ctx),
            Ok(_) => match open::that_detached(&path) {
                Ok(()) => {
                    self.settings.push_recent(&path);
                    self.set_status(
                        format!("Opened \"{}\".", display_name(&path)),
                        StatusKind::Info,
                    );
                }
                Err(err) => self.set_status(
                    format!("Couldn't open \"{}\": {err}", display_name(&path)),
                    StatusKind::Error,
                ),
            },
            Err(err) => self.set_status(filesystem::friendly_error(&err, &path), StatusKind::Error),
        }
    }

    fn open_selection(&mut self, ctx: &egui::Context) {
        let selected = self
            .tab()
            .selected_entries()
            .into_iter()
            .map(|e| (e.path.clone(), e.is_dir))
            .collect::<Vec<_>>();
        match selected.as_slice() {
            [] => {}
            [(path, _)] => self.open_path(path.clone(), ctx),
            many => {
                let files: Vec<PathBuf> = many
                    .iter()
                    .filter(|(_, is_dir)| !is_dir)
                    .map(|(p, _)| p.clone())
                    .collect();
                if files.len() > MAX_OPEN_AT_ONCE {
                    self.set_status(
                        format!("Select {MAX_OPEN_AT_ONCE} or fewer files to open them at once."),
                        StatusKind::Error,
                    );
                } else {
                    for file in files {
                        self.open_path(file, ctx);
                    }
                }
            }
        }
    }

    fn new_folder(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.tab().current_dir() else {
            return;
        };
        if self.tab().deep.is_some() {
            return;
        }
        match file_operations::create_folder(&dir) {
            Ok(path) => {
                // Reload, then select the new folder and drop straight into rename mode.
                let settings = &self.settings;
                let tab = &mut self.tabs[self.active];
                tab.search.clear();
                tab.pending_select = vec![path];
                tab.pending_rename = true;
                tab.reload(ctx, settings);
            }
            Err(message) => self.set_status(message, StatusKind::Error),
        }
    }

    fn copy_or_cut(&mut self, cut: bool, ctx: &egui::Context) {
        let paths = self.tab().selected_paths();
        if paths.is_empty() {
            return;
        }
        let count = paths.len();
        // egui only reports Ctrl+V as a Paste event when the system clipboard holds text, so
        // mirror the paths there. (It also lets users paste a path into other applications.)
        let as_text = paths
            .iter()
            .map(|p| p.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n");
        ctx.copy_text(as_text);
        self.clipboard = Some(ClipboardState { paths, cut });
        self.set_status(
            format!(
                "{} item{} {}.",
                count,
                if count == 1 { "" } else { "s" },
                if cut {
                    "cut — paste to move"
                } else {
                    "copied"
                }
            ),
            StatusKind::Info,
        );
    }

    fn paste(&mut self, ctx: &egui::Context) {
        if self.busy.is_some() {
            return;
        }
        let Some(dest) = self.tab().current_dir() else {
            self.set_status("Open a folder to paste into.", StatusKind::Error);
            return;
        };
        let Some(clip) = self.clipboard.clone() else {
            return;
        };
        let label = if clip.cut { "Moving…" } else { "Copying…" };
        let cut = clip.cut;
        let dest_for_job = dest.clone();
        self.start_op(
            label,
            cut,
            Some(dest),
            move || file_operations::paste(&clip.paths, &dest_for_job, cut),
            ctx,
        );
    }

    fn commit_rename(&mut self, path: PathBuf, new_name: String, ctx: &egui::Context) {
        self.tab_mut().rename = None;
        let unchanged = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy() == new_name.trim());
        if unchanged {
            return;
        }
        match file_operations::rename_item(&path, &new_name) {
            Ok(new_path) => {
                let settings = &self.settings;
                let tab = &mut self.tabs[self.active];
                tab.pending_select = vec![new_path];
                tab.reload(ctx, settings);
                self.set_status("Renamed.", StatusKind::Success);
            }
            Err(message) => self.set_status(message, StatusKind::Error),
        }
    }

    fn confirm_delete(&mut self, pending: PendingDelete, ctx: &egui::Context) {
        let PendingDelete { paths, permanent } = pending;
        let label = if permanent {
            "Deleting…"
        } else {
            "Moving to Recycle Bin…"
        };
        self.start_op(
            label,
            false,
            None,
            move || file_operations::delete_items(&paths, permanent),
            ctx,
        );
    }

    // ------------------------------------------------------------------- keyboard

    fn handle_keys(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        // While a text field has focus (search, rename, address bar) typing must not trigger shortcuts.
        if ctx.egui_wants_keyboard_input() || self.pending_delete.is_some() {
            return;
        }
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        // egui-winit turns Ctrl+C/X/V into Copy/Cut/Paste events and never reports the raw key.
        // On Windows it also maps Shift+Delete to Cut; that combination must mean
        // "delete permanently", so tell the two apart by the modifiers that are held.
        let (copy, cut, paste, shift_delete) = ctx.input(|i| {
            let has = |f: fn(&Event) -> bool| i.events.iter().any(f);
            let shift_only = i.modifiers.shift && !i.modifiers.command && !i.modifiers.alt;
            let cut_event = has(|e| matches!(e, Event::Cut));
            (
                has(|e| matches!(e, Event::Copy)),
                cut_event && !shift_only,
                has(|e| matches!(e, Event::Paste(_))),
                cut_event && shift_only,
            )
        });

        ctx.input_mut(|i| {
            if i.consume_key(cmd_shift, Key::N) {
                actions.push(Action::NewFolder);
            }
            if i.consume_key(cmd_shift, Key::Tab) {
                actions.push(Action::PrevTab);
            }
            if i.consume_key(cmd, Key::Tab) {
                actions.push(Action::NextTab);
            }
            if i.consume_key(cmd, Key::N) || i.consume_key(cmd, Key::T) {
                actions.push(Action::NewTab);
            }
            if i.consume_key(cmd, Key::W) {
                actions.push(Action::CloseTab(self.active));
            }
            // Event::Copy/Cut/Paste are how egui reports Ctrl+C/X/V; also accept the raw key.
            if i.consume_key(cmd, Key::C) || copy {
                actions.push(Action::Copy);
            }
            if i.consume_key(cmd, Key::X) || cut {
                actions.push(Action::Cut);
            }
            if i.consume_key(cmd, Key::V) || paste {
                actions.push(Action::Paste);
            }
            if i.consume_key(cmd, Key::A) {
                actions.push(Action::SelectAll);
            }
            if i.consume_key(cmd, Key::F) {
                actions.push(Action::FocusSearch);
            }
            if i.consume_key(cmd, Key::L) {
                actions.push(Action::EditAddress);
            }
            if i.consume_key(cmd, Key::B) {
                actions.push(Action::ToggleSidebar);
            }
            if i.consume_key(cmd, Key::P) {
                actions.push(Action::TogglePreview);
            }
            if i.consume_key(cmd, Key::H) {
                actions.push(Action::ToggleHidden);
            }
            if i.consume_key(Modifiers::NONE, Key::F2) {
                actions.push(Action::StartRename);
            }
            if i.consume_key(Modifiers::NONE, Key::F5) || i.consume_key(cmd, Key::R) {
                actions.push(Action::Refresh);
            }
            if i.consume_key(Modifiers::SHIFT, Key::Delete) || shift_delete {
                actions.push(Action::RequestDelete { permanent: true });
            }
            if i.consume_key(Modifiers::NONE, Key::Delete) {
                actions.push(Action::RequestDelete { permanent: false });
            }
            if i.consume_key(Modifiers::ALT, Key::ArrowLeft)
                || i.consume_key(Modifiers::NONE, Key::Backspace)
            {
                actions.push(Action::Back);
            }
            if i.consume_key(Modifiers::ALT, Key::ArrowRight) {
                actions.push(Action::Forward);
            }
            if i.consume_key(Modifiers::ALT, Key::ArrowUp) {
                actions.push(Action::Up);
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                actions.push(Action::EscapePressed);
            }
        });

        self.handle_cursor_keys(ctx, actions);
    }

    /// Arrow/Home/End/PageUp/PageDown move the focus cursor; Shift extends the selection.
    fn handle_cursor_keys(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let tab = &mut self.tabs[self.active];
        if tab.visible.is_empty() || tab.rename.is_some() {
            return;
        }
        let cols = tab.grid_cols.max(1) as isize;
        let page_rows =
            ((tab.view_h / if cols > 1 { 140.0 } else { 34.0 }).floor() as isize).max(1);
        let last = tab.visible.len() as isize - 1;

        let (delta, to_start, to_end, extend, enter) = ctx.input_mut(|i| {
            let extend = i.modifiers.shift;
            let mut delta = 0isize;
            let mut start = false;
            let mut end = false;
            let mut pressed = |key: Key| {
                i.consume_key(Modifiers::NONE, key) || i.consume_key(Modifiers::SHIFT, key)
            };
            if pressed(Key::ArrowDown) {
                delta = cols;
            } else if pressed(Key::ArrowUp) {
                delta = -cols;
            } else if cols > 1 && pressed(Key::ArrowRight) {
                delta = 1;
            } else if cols > 1 && pressed(Key::ArrowLeft) {
                delta = -1;
            } else if pressed(Key::PageDown) {
                delta = page_rows * cols;
            } else if pressed(Key::PageUp) {
                delta = -page_rows * cols;
            } else if pressed(Key::Home) {
                start = true;
            } else if pressed(Key::End) {
                end = true;
            }
            let enter = i.consume_key(Modifiers::NONE, Key::Enter);
            (delta, start, end, extend, enter)
        });

        if to_start {
            tab.move_cursor_to(0, extend);
        } else if to_end {
            tab.move_cursor_to(last as usize, extend);
        } else if delta != 0 {
            let target = match tab.cursor_row() {
                Some(row) => (row as isize + delta).clamp(0, last),
                // Nothing focused yet: start from the first (or last) item.
                None if delta > 0 => 0,
                None => last,
            };
            tab.move_cursor_to(target as usize, extend);
        }
        if enter {
            actions.push(Action::OpenSelection);
        }
    }

    // ----------------------------------------------------------------------- dialogs

    fn delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(pending) = &self.pending_delete else {
            return;
        };
        let count = pending.paths.len();
        let permanent = pending.permanent;
        let first_name = pending
            .paths
            .first()
            .map(|p| display_name(p))
            .unwrap_or_default();

        let mut decision: Option<bool> = None;
        let response = egui::Modal::new(Id::unique("delete_dialog")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new(if permanent {
                    "Delete permanently?"
                } else {
                    "Move to Recycle Bin?"
                })
                .size(18.0)
                .strong(),
            );
            ui.add_space(8.0);
            let what = if count == 1 {
                format!("“{first_name}”")
            } else {
                format!("these {count} items")
            };
            if permanent {
                ui.label(format!(
                    "{what} will be deleted permanently. This can't be undone."
                ));
            } else {
                ui.label(format!(
                    "{what} will be moved to the Recycle Bin. You can restore it from there."
                ));
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let label = if permanent {
                    "Delete permanently"
                } else {
                    "Move to Recycle Bin"
                };
                let confirm = egui::Button::new(RichText::new(label).color(egui::Color32::WHITE))
                    .fill(if permanent {
                        theme::DANGER.gamma_multiply(0.7)
                    } else {
                        theme::accent(150)
                    });
                if ui.add(confirm).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                    decision = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    decision = Some(false);
                }
            });
        });
        if response.should_close() && decision.is_none() {
            decision = Some(false); // Esc or click outside
        }
        match decision {
            Some(true) => {
                if let Some(pending) = self.pending_delete.take() {
                    self.confirm_delete(pending, ctx);
                }
            }
            Some(false) => self.pending_delete = None,
            None => {}
        }
    }
}

// ------------------------------------------------------------------------ eframe glue

impl eframe::App for RustExplorerApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background(ctx);

        // Re-check the folder when the window regains focus (files may have changed meanwhile).
        let (focused, inner) = ctx.input(|i| {
            (
                i.viewport().focused.unwrap_or(true),
                i.viewport().inner_rect,
            )
        });
        if focused && !self.was_focused {
            let settings = &self.settings;
            self.tabs[self.active].reload_if_changed(ctx, settings);
            if *self.tabs[self.active].location() == Location::ThisPc {
                self.refresh_drives(ctx);
            }
        }
        self.was_focused = focused;
        if let Some(rect) = inner {
            if rect.width() >= 640.0 && rect.height() >= 420.0 {
                self.window_size = [rect.width(), rect.height()];
            }
        }

        let title = format!("{} — Rust Explorer", self.tab().title());
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let mut actions: Vec<Action> = Vec::new();

        theme::paint_backdrop(ui.painter(), ui.max_rect());
        self.handle_keys(&ctx, &mut actions);

        // Prepare the active tab (sorted/filtered list) before anything draws it.
        {
            let settings = &self.settings;
            self.tabs[self.active].refresh_visible(settings);
        }

        self.draw_sidebar(ui, &mut actions);
        self.draw_toolbar(ui, &mut actions);
        self.draw_statusbar(ui);
        if self.settings.show_preview {
            self.draw_preview(ui, &ctx, &mut actions);
        }
        self.draw_central(ui, &mut actions);
        self.delete_dialog(&ctx);

        for action in actions {
            self.apply(action, &ctx);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = theme::BACKDROP;
        [
            c.r() as f32 / 255.0,
            c.g() as f32 / 255.0,
            c.b() as f32 / 255.0,
            1.0,
        ]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_settings();
    }
}

impl RustExplorerApp {
    fn on_escape(&mut self, ctx: &egui::Context) {
        let settings = &self.settings;
        let tab = &mut self.tabs[self.active];
        if tab.deep.is_some() {
            tab.search.clear();
            tab.reload(ctx, settings);
        } else if !tab.search.is_empty() {
            tab.search.clear();
        } else {
            tab.clear_selection();
        }
    }

    fn draw_sidebar(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let collapsed = self.settings.sidebar_collapsed;
        let width = if collapsed {
            sidebar::COLLAPSED_WIDTH
        } else {
            sidebar::EXPANDED_WIDTH
        };
        let data = SidebarData {
            collapsed,
            quick_links: &self.quick_links,
            drives: &self.drives,
            favorites: &self.settings.favorites,
            current: self.tabs[self.active].location(),
        };
        Panel::left("sidebar")
            .exact_size(width)
            .resizable(false)
            .show_separator_line(false)
            .frame(theme::panel_gap(10, 0, 10, 10))
            .show(ui, |ui| {
                theme::card_frame()
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        sidebar::show(ui, &data, actions);
                    });
            });
    }

    fn draw_toolbar(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let infos: Vec<TabInfo> = self
            .tabs
            .iter()
            .map(|t| TabInfo {
                icon: icons::for_location(t.location()),
                title: t.title(),
            })
            .collect();
        let active = self.active;
        let in_folder =
            self.tabs[active].current_dir().is_some() && self.tabs[active].deep.is_none();
        let selection = self.tabs[active].selection.len();
        let command_state = CommandState {
            in_folder,
            has_selection: selection > 0,
            single_selection: selection == 1,
            can_paste: self.clipboard.is_some() && in_folder && self.busy.is_none(),
        };
        let settings = &self.settings;
        let tab = &mut self.tabs[active];
        let address_edit = &mut self.address_edit;

        Panel::top("toolbar")
            .resizable(false)
            .show_separator_line(false)
            .frame(theme::panel_gap(10, 10, 10, 0))
            .show(ui, |ui| {
                theme::bar_frame().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    toolbar::tab_bar(ui, &infos, active, actions);
                    toolbar::nav_row(ui, tab, address_edit, actions);
                    toolbar::command_row(ui, settings, &command_state, actions);
                });
            });
    }

    fn draw_statusbar(&mut self, ui: &mut Ui) {
        let tab = &self.tabs[self.active];
        let selected_bytes: u64 = tab
            .selected_entries()
            .iter()
            .filter(|e| !e.is_dir)
            .map(|e| e.size)
            .sum();
        let label = match tab.location() {
            Location::Dir(path) => path.to_string_lossy().into_owned(),
            Location::ThisPc => format!(
                "{} drive{}",
                self.drives.len(),
                if self.drives.len() == 1 { "" } else { "s" }
            ),
            other => other.title(),
        };
        let data = StatusBarData {
            visible_items: tab.visible.len(),
            total_items: tab.entries.len(),
            selected_count: tab.selection.len(),
            selected_bytes,
            location_label: &label,
            busy: self
                .busy
                .as_ref()
                .map(|b| b.label.as_str())
                .or(tab.loading.then_some("Loading…")),
            status: self.status.as_ref().map(|(s, _)| s),
        };
        Panel::bottom("statusbar")
            .resizable(false)
            .show_separator_line(false)
            .frame(theme::panel_gap(10, 10, 10, 10))
            .show(ui, |ui| {
                theme::bar_frame()
                    .inner_margin(Margin::symmetric(14, 5))
                    .show(ui, |ui| {
                        ui.set_height(20.0);
                        statusbar::show(ui, &data);
                    });
            });
    }

    fn draw_preview(&mut self, ui: &mut Ui, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let tab = &self.tabs[self.active];
        let selected = tab.selected_entries();
        let single = (selected.len() == 1).then(|| selected[0]);
        self.preview.set_target(single, ctx);
        self.preview.update(ctx);

        let subject = match (selected.len(), single) {
            (0, _) => Subject::None,
            (_, Some(entry)) => Subject::One(entry),
            (n, None) => Subject::Multiple(n),
        };
        let manager = &self.preview;
        Panel::right("preview")
            .exact_size(preview_panel::WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(theme::panel_gap(0, 10, 10, 0))
            .show(ui, |ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    preview_panel::show(ui, subject, manager, actions);
                });
            });
    }

    fn draw_central(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let settings = &self.settings;
        let clipboard = &self.clipboard;
        let drives = &self.drives;
        let loading_drives = self.drives_rx.is_some();
        let tab = &mut self.tabs[self.active];

        egui::CentralPanel::default()
            .frame(theme::panel_gap(10, 10, 10, 0))
            .show(ui, |ui| {
                theme::card_frame().show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    if *tab.location() == Location::ThisPc {
                        storage_view::show(
                            ui,
                            &StorageData {
                                drives,
                                loading: loading_drives,
                            },
                            actions,
                        );
                    } else {
                        file_view::show(ui, tab, settings, clipboard, actions);
                    }
                });
            });
    }
}

// ---------------------------------------------------------------------------- free fns

fn display_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn default_location() -> Location {
    match dirs::home_dir() {
        Some(home) if home.is_dir() => Location::Dir(home),
        _ => Location::ThisPc,
    }
}

fn quick_links() -> Vec<QuickLink> {
    use icons::Icon;
    let candidates: [(Icon, &'static str, Option<PathBuf>); 7] = [
        (Icon::Home, "Home", dirs::home_dir()),
        (Icon::Desktop, "Desktop", dirs::desktop_dir()),
        (Icon::Download, "Downloads", dirs::download_dir()),
        (Icon::Documents, "Documents", dirs::document_dir()),
        (Icon::Pictures, "Pictures", dirs::picture_dir()),
        (Icon::Music, "Music", dirs::audio_dir()),
        (Icon::Videos, "Videos", dirs::video_dir()),
    ];
    candidates
        .into_iter()
        .filter_map(|(icon, label, path)| {
            path.filter(|p| p.is_dir())
                .map(|path| QuickLink { icon, label, path })
        })
        .collect()
}

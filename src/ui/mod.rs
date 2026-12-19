//! All egui drawing code. Widgets never mutate application state directly; they push
//! `Action`s which `app.rs` applies after the frame has been drawn.

pub mod file_view;
pub mod icons;
pub mod preview_panel;
pub mod sidebar;
pub mod statusbar;
pub mod storage_view;
pub mod theme;
pub mod toolbar;
pub mod widgets;

use std::path::PathBuf;

use crate::{filesystem::SortKey, navigation::Location, settings::ViewMode};

/// Id of the search box, so shortcuts can focus it from anywhere.
pub const SEARCH_BOX_ID: &str = "rx_search_box";

#[derive(Clone, Debug)]
pub enum Action {
    // Navigation
    Navigate(Location),
    NavigateNewTab(Location),
    NavigateTyped(String),
    /// Folders open in place, files open with the default app.
    Open(PathBuf),
    /// Jump to the folder containing this item and select it.
    RevealInFolder(PathBuf),
    Back,
    Forward,
    Up,
    Refresh,
    RefreshDrives,
    EditAddress,
    /// Enter pressed with items selected.
    OpenSelection,
    EscapePressed,

    // Tabs
    NewTab,
    CloseTab(usize),
    SwitchTab(usize),
    NextTab,
    PrevTab,

    // File operations
    NewFolder,
    Cut,
    Copy,
    Paste,
    StartRename,
    CommitRename {
        path: PathBuf,
        new_name: String,
    },
    CancelRename,
    RequestDelete {
        permanent: bool,
    },
    SelectAll,
    SelectNone,
    CopyPath(PathBuf),
    ToggleFavorite(PathBuf),
    /// Opens the native folder picker and adds the chosen folder to Favorites.
    AddFavoriteFolder,
    ClearRecent,

    // Search
    FocusSearch,
    SearchChanged,
    DeepSearch,
    ClearSearch,

    // View
    SetViewMode(ViewMode),
    SortBy(SortKey),
    ToggleSortDirection,
    TogglePreview,
    ToggleSidebar,
    ToggleHidden,
}

# Rust Explorer

A lightweight, glass-styled file manager for Windows 10/11, written in Rust with `eframe`/`egui`.

## Build and run (Windows)

Requirements: Rust (stable, 1.95 or newer) with the default **MSVC** toolchain. Install from https://rustup.rs
and let it install the "Desktop development with C++" build tools when it asks.

```powershell
cargo check                 # type-check only
cargo test                  # 24 unit tests (filesystem, operations, history, preview, ...)
cargo run --release         # build and start
cargo build --release       # produces target\release\RustExplorer.exe
```

`target\release\RustExplorer.exe` is a single self-contained file (about 9 MB). Copy it anywhere.
It needs OpenGL 2.0+, which every Intel Iris Xe driver provides.

Settings (view mode, sort, favorites, recent files, open tabs, window size) are stored in
`%APPDATA%\RustExplorer\settings.json`. Delete that file to reset everything.

## Features

* **Browsing**: sidebar (quick access, Favorites, Recent Files, This PC, every drive), clickable
  breadcrumbs, click the address bar (or `Ctrl+L`) to type a path, back/forward/up/refresh.
* **Views**: grid cards and detailed list (Name, Type, Size, Date modified). Click a column header
  to sort. Both views are virtualised, so a 50 000-item folder costs the same per frame as a small one.
* **Tabs**: open, close, switch, middle-click to close; each tab has its own history. Tabs are restored on start.
* **File operations**: new folder, rename (inline), copy, cut, paste, delete. Multi-select with
  Ctrl/Shift-click, rubber-free keyboard selection, Select all.
* **Safety**: nothing is ever overwritten (name clashes become "name - Copy"); folders can't be pasted
  into themselves; delete asks for confirmation and uses the Recycle Bin (Shift+Delete = permanent,
  with its own warning); invalid names and reserved names (`CON`, `NUL`, ...) are rejected; permission
  errors, vanished files and bad paths produce plain-language messages instead of crashes.
* **Search**: typing filters the current folder instantly; press Enter to search all subfolders
  (runs in the background, cancellable, capped so it can't run away on a huge drive).
* **Preview panel** (`Ctrl+P`): PNG/JPG/BMP/WebP (decoded in the background, downscaled, 40 MB limit),
  text/code (first 64 KB / 500 lines only), folder summary, or file info for anything else.
* **Storage analyzer**: *This PC* shows every drive with capacity, used, free, percentage and a
  colour-coded bar. It uses the OS volume APIs, never a file scan.
* **Favorites**: right-click a folder, or right-click *Favorites* > *Add folder…* (native picker).

## Keyboard shortcuts

| Keys | Action | Keys | Action |
|---|---|---|---|
| `Ctrl+N` / `Ctrl+T` | New tab | `F2` | Rename |
| `Ctrl+W` | Close tab | `Delete` | Delete (Recycle Bin) |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab | `Shift+Delete` | Delete permanently |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / Cut / Paste | `Ctrl+Shift+N` | New folder |
| `Ctrl+A` | Select all | `Alt+Left` / `Backspace` | Back |
| `Ctrl+F` | Search | `Alt+Right` | Forward |
| `Ctrl+L` | Edit address | `Alt+Up` | Up one level |
| `Ctrl+B` | Collapse sidebar | `F5` | Refresh |
| `Ctrl+H` | Show hidden items | `Enter` | Open |
| `Ctrl+P` | Preview panel | Arrows, `Home`, `End`, `PageUp/Down` | Move (hold `Shift` to extend selection) |
| `Esc` | Clear search, then selection | | |

## Performance design

* Only the folder you are looking at is read; nothing scans drives at startup.
* Directory reads, deep search, previews, drive queries, paste and delete all run on worker threads;
  stale results are discarded by request id, so quickly clicking around can never show the wrong folder.
* Rows are virtualised; names are lower-cased once at load time; the sorted list is rebuilt only when
  the data, filter or sort actually changes.
* The app is event driven: with nothing happening it uses 0% CPU (no polling, steady text caret).
* Glass look = translucent fills, thin borders and three small radial-gradient meshes. No blur pass.
* One preview texture alive at a time; it is freed when the selection changes or the panel closes.
* The image crate is built with only the PNG/JPEG/BMP/WebP decoders.

## Project layout

```
src/main.rs            window + eframe startup
src/app.rs             state, frame loop, keyboard shortcuts, the single Action dispatcher
src/tabs.rs            per-tab state: history, async loading, selection, deep search
src/navigation.rs      locations, back/forward history, breadcrumb splitting, typed paths
src/filesystem.rs      directory listing, entries, natural sort, size/date formatting
src/file_operations.rs copy / move / delete / rename / new folder with the safety rules
src/preview.rs         debounced, size-limited background preview loader
src/storage.rs         drive capacity
src/settings.rs        JSON settings, atomic save
src/ui/                theme, vector icons, sidebar, toolbar, file view, preview panel,
                       status bar, storage view, shared widgets
```

All icons are drawn as vectors in `src/ui/icons.rs`, so `assets/icons/` holds no image files.

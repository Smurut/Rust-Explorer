//! The main file area: list and grid views, selection, inline rename and context menus.
//!
//! Both views are virtualised: only rows that are on screen are laid out and painted, so a
//! folder with 100 000 files costs the same per frame as one with 100.

use std::{collections::HashSet, path::PathBuf};

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, Key, Margin, Modifiers, Rect,
    Response, RichText, ScrollArea, Sense, TextEdit, Ui, UiBuilder,
};

use super::{
    icons::{self, Icon},
    theme,
    widgets::{self, paint_truncated, truncated_galley},
    Action,
};
use crate::{
    file_operations::ClipboardState,
    filesystem::{format_size, format_time, Entry, SortKey},
    navigation::Location,
    settings::{Settings, ViewMode},
    tabs::{RenameState, Tab},
};

const LIST_ROW_HEIGHT: f32 = 32.0;
const HEADER_HEIGHT: f32 = 30.0;
const CARD_W: f32 = 118.0;
const CARD_H: f32 = 132.0;
const CARD_GAP: f32 = 8.0;

#[derive(Default)]
struct RowEvents {
    click: Option<(usize, Modifiers)>,
    double_click: Option<PathBuf>,
    secondary: Option<usize>,
}

impl RowEvents {
    fn collect(&mut self, response: &Response, row: usize, entry: &Entry, modifiers: Modifiers) {
        if response.double_clicked() {
            self.double_click = Some(entry.path.clone());
        }
        if response.clicked() {
            self.click = Some((row, modifiers));
        }
        if response.secondary_clicked() {
            self.secondary = Some(row);
        }
    }
}

/// Everything that stays constant for a frame while drawing items.
struct ItemContext<'a> {
    selection_count: usize,
    settings: &'a Settings,
    can_paste: bool,
    in_search_or_virtual: bool,
}

pub fn show(
    ui: &mut Ui,
    tab: &mut Tab,
    settings: &Settings,
    clipboard: &Option<ClipboardState>,
    actions: &mut Vec<Action>,
) {
    if let Some(message) = tab.error.clone() {
        error_state(ui, &message, actions);
        return;
    }
    if tab.loading && tab.entries.is_empty() && tab.deep.is_none() {
        let rect = ui.available_rect_before_wrap();
        ui.painter().text(
            rect.center() + vec2(0.0, 30.0),
            Align2::CENTER_CENTER,
            "Loading…",
            FontId::proportional(14.0),
            theme::TEXT_DIM,
        );
        ui.put(
            Rect::from_center_size(rect.center() - vec2(0.0, 6.0), vec2(28.0, 28.0)),
            egui::Spinner::new(),
        );
        return;
    }

    search_banner(ui, tab, actions);

    if tab.visible.is_empty() {
        empty_state(ui, tab);
        return;
    }

    let area_rect = ui.available_rect_before_wrap();
    // Registered before the items so item clicks win; only clicks on empty space land here.
    let background = ui.interact(
        area_rect,
        ui.scope_id().with("file_area_bg"),
        Sense::click(),
    );
    if background.clicked() {
        actions.push(Action::SelectNone);
    }
    let can_paste = clipboard.is_some() && tab.current_dir().is_some();
    let in_folder = tab.current_dir().is_some() && tab.deep.is_none();
    background.context_menu(|ui| {
        if menu_item(ui, "New folder", "Ctrl+Shift+N", in_folder) {
            actions.push(Action::NewFolder);
        }
        if menu_item(ui, "Paste", "Ctrl+V", can_paste) {
            actions.push(Action::Paste);
        }
        ui.separator();
        if menu_item(ui, "Select all", "Ctrl+A", true) {
            actions.push(Action::SelectAll);
        }
        if menu_item(ui, "Refresh", "F5", true) {
            actions.push(Action::Refresh);
        }
        if *tab.location() == Location::Favorites
            && menu_item(ui, "Add folder to Favorites…", "", true)
        {
            actions.push(Action::AddFavoriteFolder);
        }
        if *tab.location() == Location::Recent && menu_item(ui, "Clear recent files", "", true) {
            actions.push(Action::ClearRecent);
        }
    });

    let item_context = ItemContext {
        selection_count: tab.selection.len(),
        settings,
        can_paste,
        in_search_or_virtual: tab.deep.is_some() || tab.location().as_dir().is_none(),
    };
    let cut_paths: Option<HashSet<&PathBuf>> = clipboard
        .as_ref()
        .filter(|c| c.cut)
        .map(|c| c.paths.iter().collect());

    match settings.view_mode {
        ViewMode::List => list_view(
            ui,
            tab,
            settings,
            &item_context,
            cut_paths.as_ref(),
            actions,
        ),
        ViewMode::Grid => grid_view(ui, tab, &item_context, cut_paths.as_ref(), actions),
    }
}

// ------------------------------------------------------------------------------ states

fn error_state(ui: &mut Ui, message: &str, actions: &mut Vec<Action>) {
    let rect = ui.available_rect_before_wrap();
    ui.scope_builder(
        UiBuilder::new().max_rect(Rect::from_center_size(
            rect.center(),
            vec2(rect.width().min(460.0), 220.0),
        )),
        |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Can't open this location")
                        .size(18.0)
                        .color(theme::TEXT),
                );
                ui.add_space(6.0);
                ui.label(RichText::new(message).color(theme::TEXT_DIM));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - 210.0) / 2.0).max(0.0));
                    if ui.button("Try again").clicked() {
                        actions.push(Action::Refresh);
                    }
                    if ui.button("Go back").clicked() {
                        actions.push(Action::Back);
                    }
                    if ui.button("Up one level").clicked() {
                        actions.push(Action::Up);
                    }
                });
            });
        },
    );
    ui.allocate_rect(rect, Sense::hover());
}

fn empty_state(ui: &mut Ui, tab: &Tab) {
    let (icon, title, hint): (Icon, String, String) = if let Some(deep) = &tab.deep {
        if deep.done {
            (
                Icon::Search,
                "No results".into(),
                format!("Nothing under {} matches “{}”.", tab.title(), deep.query),
            )
        } else {
            (
                Icon::Search,
                "Searching…".into(),
                "Results appear here as they are found.".into(),
            )
        }
    } else if !tab.search.trim().is_empty() {
        (
            Icon::Search,
            "No matches".into(),
            format!(
                "Nothing here matches “{}”. Press Enter to search subfolders.",
                tab.search.trim()
            ),
        )
    } else {
        match tab.location() {
            Location::Favorites => (
                Icon::Star,
                "No favorites yet".into(),
                "Right-click a folder and choose “Add to Favorites”.".into(),
            ),
            Location::Recent => (
                Icon::Clock,
                "No recent files".into(),
                "Files you open from Rust Explorer show up here.".into(),
            ),
            _ => (
                Icon::Folder,
                "This folder is empty".into(),
                "Use “New folder” or paste items here.".into(),
            ),
        }
    };
    widgets::empty_state(ui, icon, &title, &hint);
}

/// Slim bar above the listing for deep-search progress and skipped-item notices.
fn search_banner(ui: &mut Ui, tab: &Tab, actions: &mut Vec<Action>) {
    let message = if let Some(deep) = &tab.deep {
        let mut text = format!(
            "{} result{} for “{}” in {}",
            tab.entries.len(),
            if tab.entries.len() == 1 { "" } else { "s" },
            deep.query,
            tab.title()
        );
        if deep.truncated {
            text.push_str(" (showing the first matches only)");
        }
        Some((text, !deep.done, true))
    } else if tab.skipped > 0 {
        Some((
            format!(
                "{} item{} couldn't be read and {} hidden.",
                tab.skipped,
                if tab.skipped == 1 { "" } else { "s" },
                if tab.skipped == 1 { "is" } else { "are" }
            ),
            false,
            false,
        ))
    } else {
        None
    };
    let Some((text, busy, closable)) = message else {
        return;
    };
    ui.horizontal(|ui| {
        if busy {
            ui.add(egui::Spinner::new().size(14.0));
        }
        ui.label(RichText::new(text).size(13.0).color(theme::TEXT_DIM));
        if closable {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("Back to folder").clicked() {
                    actions.push(Action::ClearSearch);
                }
            });
        }
    });
    ui.add_space(4.0);
}

// ------------------------------------------------------------------------------- list

struct Columns {
    name_x: f32,
    name_w: f32,
    type_x: Option<f32>,
    type_w: f32,
    size_right: f32,
    size_w: f32,
    date_x: f32,
}

fn columns(rect: Rect) -> Columns {
    let date_w = 138.0;
    let size_w = 78.0;
    let show_type = rect.width() > 640.0;
    let type_w = if show_type { 118.0 } else { 0.0 };
    let date_x = rect.right() - 14.0 - date_w;
    let size_right = date_x - 12.0;
    let size_left = size_right - size_w;
    let type_x = show_type.then_some(size_left - 12.0 - type_w);
    let name_x = rect.left() + 46.0;
    let name_end = type_x.unwrap_or(size_left) - 12.0;
    Columns {
        name_x,
        name_w: (name_end - name_x).max(60.0),
        type_x,
        type_w,
        size_right,
        size_w,
        date_x,
    }
}

fn list_view(
    ui: &mut Ui,
    tab: &mut Tab,
    settings: &Settings,
    item_context: &ItemContext,
    cut_paths: Option<&HashSet<&PathBuf>>,
    actions: &mut Vec<Action>,
) {
    let width = ui.available_width();
    tab.grid_cols = 1;
    list_header(ui, settings, width, actions);

    let row_total = tab.visible.len();
    let step = LIST_ROW_HEIGHT + 2.0;
    let mut area = ScrollArea::vertical()
        .id_salt(("file_list", tab.id))
        .auto_shrink([false, false]);
    area = apply_scroll_request(area, tab, step, LIST_ROW_HEIGHT);

    let mut rename = tab.rename.take();
    let mut events = RowEvents::default();
    let modifiers = ui.input(|i| i.modifiers);
    let deep = tab.deep.is_some();

    let output = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            area.show_rows(ui, LIST_ROW_HEIGHT, row_total, |ui, range| {
                for row in range {
                    let Some(entry) = tab.entry_at_row(row) else {
                        continue;
                    };
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(ui.available_width(), LIST_ROW_HEIGHT),
                        Sense::click(),
                    );
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let selected = tab.selection.contains(&entry.path);
                    let focused = tab.cursor.as_ref() == Some(&entry.path);
                    let dimmed = cut_paths.is_some_and(|set| set.contains(&entry.path));
                    paint_row_background(ui, rect, selected, focused, response.hovered());

                    let cols = columns(rect);
                    let alpha = if dimmed { 0.45 } else { 1.0 };
                    icons::paint_entry(
                        ui.painter(),
                        Rect::from_center_size(
                            pos2(rect.left() + 26.0, rect.center().y),
                            vec2(22.0, 22.0),
                        ),
                        entry,
                        alpha,
                    );

                    let renaming_here = rename.as_ref().is_some_and(|r| r.path == entry.path);
                    if renaming_here {
                        if let Some(state) = rename.as_mut() {
                            let edit_rect = Rect::from_min_size(
                                pos2(cols.name_x - 6.0, rect.top() + 3.0),
                                vec2(cols.name_w + 6.0, LIST_ROW_HEIGHT - 6.0),
                            );
                            rename_editor(ui, edit_rect, state, entry.is_dir, actions);
                        }
                    } else {
                        let text_color = if dimmed {
                            theme::TEXT_FAINT
                        } else {
                            theme::TEXT
                        };
                        let name_width = if deep {
                            cols.name_w * 0.55
                        } else {
                            cols.name_w
                        };
                        let galley = truncated_galley(
                            ui.painter(),
                            &entry.name,
                            FontId::proportional(14.0),
                            text_color,
                            name_width,
                        );
                        let galley_width = galley.size().x;
                        let y = rect.center().y - galley.size().y / 2.0;
                        ui.painter()
                            .galley(pos2(cols.name_x, y), galley, text_color);
                        if deep {
                            if let Some(parent) = entry.path.parent() {
                                let x = cols.name_x + galley_width + 10.0;
                                paint_truncated(
                                    ui.painter(),
                                    pos2(x, rect.center().y),
                                    &parent.to_string_lossy(),
                                    FontId::proportional(12.0),
                                    theme::TEXT_FAINT,
                                    (cols.name_x + cols.name_w - x).max(0.0),
                                );
                            }
                        }
                    }

                    if let Some(type_x) = cols.type_x {
                        paint_truncated(
                            ui.painter(),
                            pos2(type_x, rect.center().y),
                            &entry.type_label(),
                            FontId::proportional(13.0),
                            theme::TEXT_DIM,
                            cols.type_w,
                        );
                    }
                    if !entry.is_dir {
                        ui.painter().text(
                            pos2(cols.size_right, rect.center().y),
                            Align2::RIGHT_CENTER,
                            format_size(entry.size),
                            FontId::proportional(13.0),
                            theme::TEXT_DIM,
                        );
                    }
                    let _ = cols.size_w;
                    ui.painter().text(
                        pos2(cols.date_x, rect.center().y),
                        Align2::LEFT_CENTER,
                        format_time(entry.modified),
                        FontId::proportional(13.0),
                        theme::TEXT_DIM,
                    );

                    events.collect(&response, row, entry, modifiers);
                    item_tooltip_and_menu(&response, entry, selected, item_context, actions);
                }
            })
        })
        .inner;

    tab.scroll_y = output.state.clamped_offset().y;
    tab.view_h = output.inner_rect.height();
    tab.rename = rename;
    apply_events(tab, events, actions);
}

fn list_header(ui: &mut Ui, settings: &Settings, width: f32, actions: &mut Vec<Action>) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEADER_HEIGHT), Sense::hover());
    let cols = columns(rect);
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        egui::Stroke::new(1.0, theme::white(20)),
    );

    let mut header_cell =
        |ui: &mut Ui, label: &str, key: SortKey, x0: f32, x1: f32, right_align: bool| {
            let cell = Rect::from_min_max(
                pos2(x0 - 6.0, rect.top() + 2.0),
                pos2(x1 + 6.0, rect.bottom() - 2.0),
            );
            let response = ui.interact(cell, Id::unique(("list_header", label)), Sense::click());
            if response.hovered() {
                ui.painter()
                    .rect_filled(cell, CornerRadius::same(6), theme::white(14));
            }
            let active = settings.sort_key == key;
            let color = if active {
                theme::ACCENT_BRIGHT
            } else {
                theme::TEXT_DIM
            };
            let (anchor, x) = if right_align {
                (Align2::RIGHT_CENTER, x1 - if active { 16.0 } else { 0.0 })
            } else {
                (Align2::LEFT_CENTER, x0)
            };
            let text_rect = ui.painter().text(
                pos2(x, rect.center().y),
                anchor,
                label,
                FontId::proportional(12.5),
                color,
            );
            if active {
                let icon = if settings.sort_ascending {
                    Icon::SortAsc
                } else {
                    Icon::SortDesc
                };
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(
                        pos2(text_rect.right() + 9.0, rect.center().y),
                        vec2(11.0, 11.0),
                    ),
                    icon,
                    color,
                );
            }
            if response.clicked() {
                actions.push(Action::SortBy(key));
            }
        };
    header_cell(
        ui,
        "Name",
        SortKey::Name,
        cols.name_x,
        cols.name_x + cols.name_w,
        false,
    );
    if let Some(type_x) = cols.type_x {
        header_cell(
            ui,
            "Type",
            SortKey::Type,
            type_x,
            type_x + cols.type_w,
            false,
        );
    }
    header_cell(
        ui,
        "Size",
        SortKey::Size,
        cols.size_right - cols.size_w,
        cols.size_right,
        true,
    );
    header_cell(
        ui,
        "Date modified",
        SortKey::Modified,
        cols.date_x,
        cols.date_x + 138.0,
        false,
    );
}

// ------------------------------------------------------------------------------- grid

fn grid_view(
    ui: &mut Ui,
    tab: &mut Tab,
    item_context: &ItemContext,
    cut_paths: Option<&HashSet<&PathBuf>>,
    actions: &mut Vec<Action>,
) {
    let width = ui.available_width();
    let columns = (((width - CARD_GAP) / (CARD_W + CARD_GAP)).floor() as usize).max(1);
    tab.grid_cols = columns;
    let row_total = tab.visible.len().div_ceil(columns);
    let step = CARD_H + CARD_GAP;

    let mut area = ScrollArea::vertical()
        .id_salt(("file_grid", tab.id))
        .auto_shrink([false, false]);
    // The request is expressed in item rows; convert to grid rows.
    if let Some(item_row) = tab.scroll_to_row {
        if item_row != usize::MAX {
            tab.scroll_to_row = Some(item_row / columns);
        }
    }
    area = apply_scroll_request(area, tab, step, CARD_H);

    let mut rename = tab.rename.take();
    let mut events = RowEvents::default();
    let modifiers = ui.input(|i| i.modifiers);
    let content_width = columns as f32 * (CARD_W + CARD_GAP) + CARD_GAP;
    let left_pad = ((width - content_width) / 2.0).max(0.0);

    let output = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = CARD_GAP;
            area.show_rows(ui, CARD_H, row_total, |ui, range| {
                for grid_row in range {
                    let (row_rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), CARD_H), Sense::hover());
                    for col in 0..columns {
                        let row = grid_row * columns + col;
                        let Some(entry) = tab.entry_at_row(row) else {
                            break;
                        };
                        let card = Rect::from_min_size(
                            pos2(
                                row_rect.left()
                                    + left_pad
                                    + CARD_GAP
                                    + col as f32 * (CARD_W + CARD_GAP),
                                row_rect.top(),
                            ),
                            vec2(CARD_W, CARD_H),
                        );
                        let response =
                            ui.interact(card, Id::unique(("card", &entry.path)), Sense::click());
                        let selected = tab.selection.contains(&entry.path);
                        let focused = tab.cursor.as_ref() == Some(&entry.path);
                        let dimmed = cut_paths.is_some_and(|set| set.contains(&entry.path));
                        paint_card_background(ui, card, selected, focused, response.hovered());

                        let icon_rect = Rect::from_center_size(
                            pos2(card.center().x, card.top() + 14.0 + 30.0),
                            vec2(60.0, 60.0),
                        );
                        icons::paint_entry(
                            ui.painter(),
                            icon_rect,
                            entry,
                            if dimmed { 0.45 } else { 1.0 },
                        );

                        let name_top = card.top() + 14.0 + 60.0 + 6.0;
                        let renaming_here = rename.as_ref().is_some_and(|r| r.path == entry.path);
                        if renaming_here {
                            if let Some(state) = rename.as_mut() {
                                let edit_rect = Rect::from_min_size(
                                    pos2(card.left() + 3.0, name_top - 2.0),
                                    vec2(CARD_W - 6.0, 26.0),
                                );
                                rename_editor(ui, edit_rect, state, entry.is_dir, actions);
                            }
                        } else {
                            paint_card_name(ui, card, name_top, entry, dimmed);
                        }
                        // File type / size caption.
                        let caption = if entry.is_dir {
                            "Folder".to_owned()
                        } else {
                            format!(
                                "{} · {}",
                                if entry.ext.is_empty() {
                                    "FILE".to_owned()
                                } else {
                                    entry.ext.to_uppercase()
                                },
                                format_size(entry.size)
                            )
                        };
                        paint_truncated(
                            ui.painter(),
                            pos2(
                                card.center().x - galley_half(ui, &caption, 11.5, CARD_W - 12.0),
                                card.bottom() - 11.0,
                            ),
                            &caption,
                            FontId::proportional(11.5),
                            theme::TEXT_FAINT,
                            CARD_W - 12.0,
                        );

                        events.collect(&response, row, entry, modifiers);
                        item_tooltip_and_menu(&response, entry, selected, item_context, actions);
                    }
                }
            })
        })
        .inner;

    tab.scroll_y = output.state.clamped_offset().y;
    tab.view_h = output.inner_rect.height();
    tab.rename = rename;
    apply_events(tab, events, actions);
}

/// Half the rendered width of a (possibly truncated) caption, for manual centering.
fn galley_half(ui: &Ui, text: &str, size: f32, max_width: f32) -> f32 {
    truncated_galley(
        ui.painter(),
        text,
        FontId::proportional(size),
        Color32::WHITE,
        max_width,
    )
    .size()
    .x / 2.0
}

/// Two-line centered name with an ellipsis.
fn paint_card_name(ui: &Ui, card: Rect, top: f32, entry: &Entry, dimmed: bool) {
    let color = if dimmed {
        theme::TEXT_FAINT
    } else {
        theme::TEXT
    };
    let mut job = egui::text::LayoutJob::simple(
        entry.name.clone(),
        FontId::proportional(13.0),
        color,
        CARD_W - 14.0,
    );
    job.wrap = egui::text::TextWrapping {
        max_width: CARD_W - 14.0,
        max_rows: 2,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    job.halign = Align::Center;
    let galley = ui.painter().layout_job(job);
    // Center on the card regardless of how the galley's origin is defined.
    let offset = card.center().x - galley.rect.center().x;
    ui.painter().galley(pos2(offset, top), galley, color);
}

// --------------------------------------------------------------------- shared helpers

fn paint_row_background(ui: &Ui, rect: Rect, selected: bool, focused: bool, hovered: bool) {
    let inner = rect.shrink2(vec2(4.0, 0.0));
    let radius = CornerRadius::same(8);
    if selected {
        ui.painter()
            .rect_filled(inner, radius, theme::accent(if hovered { 62 } else { 48 }));
        ui.painter().rect_stroke(
            inner,
            radius,
            egui::Stroke::new(1.0, theme::accent(120)),
            egui::StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter().rect_filled(inner, radius, theme::white(16));
    }
    if focused && !selected {
        ui.painter().rect_stroke(
            inner,
            radius,
            egui::Stroke::new(1.0, theme::accent(150)),
            egui::StrokeKind::Inside,
        );
    }
}

fn paint_card_background(ui: &Ui, rect: Rect, selected: bool, focused: bool, hovered: bool) {
    let radius = CornerRadius::same(12);
    if selected {
        ui.painter()
            .rect_filled(rect, radius, theme::accent(if hovered { 62 } else { 48 }));
        ui.painter().rect_stroke(
            rect,
            radius,
            egui::Stroke::new(1.0, theme::accent(130)),
            egui::StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter().rect_filled(rect, radius, theme::white(15));
        ui.painter().rect_stroke(
            rect,
            radius,
            egui::Stroke::new(1.0, theme::white(22)),
            egui::StrokeKind::Inside,
        );
    }
    if focused && !selected {
        ui.painter().rect_stroke(
            rect,
            radius,
            egui::Stroke::new(1.0, theme::accent(150)),
            egui::StrokeKind::Inside,
        );
    }
}

/// Keyboard navigation asks to scroll a row into view; reset-after-navigation scrolls to top.
fn apply_scroll_request(
    mut area: ScrollArea,
    tab: &mut Tab,
    step: f32,
    item_height: f32,
) -> ScrollArea {
    if tab.reset_scroll {
        tab.reset_scroll = false;
        tab.scroll_to_row = None;
        return area.vertical_scroll_offset(0.0);
    }
    if let Some(row) = tab.scroll_to_row {
        if row != usize::MAX {
            tab.scroll_to_row = None;
            let top = row as f32 * step;
            let bottom = top + item_height;
            if top < tab.scroll_y {
                area = area.vertical_scroll_offset(top);
            } else if bottom > tab.scroll_y + tab.view_h {
                area = area.vertical_scroll_offset((bottom - tab.view_h).max(0.0));
            }
        }
    }
    area
}

fn apply_events(tab: &mut Tab, events: RowEvents, actions: &mut Vec<Action>) {
    if let Some((row, modifiers)) = events.click {
        if let Some(path) = tab.entry_at_row(row).map(|e| e.path.clone()) {
            if modifiers.shift {
                tab.select_range_to(row);
            } else if modifiers.command {
                tab.toggle_selected(&path);
            } else {
                tab.select_only(&path);
            }
        }
    }
    if let Some(row) = events.secondary {
        if let Some(path) = tab.entry_at_row(row).map(|e| e.path.clone()) {
            // Right-clicking something outside the selection selects just that item.
            if !tab.selection.contains(&path) {
                tab.select_only(&path);
            }
        }
    }
    if let Some(path) = events.double_click {
        actions.push(Action::Open(path));
    }
}

fn item_tooltip_and_menu(
    response: &Response,
    entry: &Entry,
    selected: bool,
    ctx: &ItemContext,
    actions: &mut Vec<Action>,
) {
    response.clone().on_hover_ui(|ui| {
        ui.label(RichText::new(&entry.name).strong());
        ui.label(RichText::new(entry.type_label()).color(theme::TEXT_DIM));
        if !entry.is_dir {
            ui.label(format!("Size: {}", format_size(entry.size)));
        }
        ui.label(format!("Modified: {}", format_time(entry.modified)));
        if ctx.in_search_or_virtual {
            if let Some(parent) = entry.path.parent() {
                ui.label(
                    RichText::new(parent.to_string_lossy())
                        .size(12.0)
                        .color(theme::TEXT_FAINT),
                );
            }
        }
    });

    let count = if selected { ctx.selection_count } else { 1 };
    response.context_menu(|ui| {
        if menu_item(ui, "Open", "Enter", true) {
            actions.push(Action::Open(entry.path.clone()));
        }
        if entry.is_dir && menu_item(ui, "Open in new tab", "", true) {
            actions.push(Action::NavigateNewTab(Location::Dir(entry.path.clone())));
        }
        if ctx.in_search_or_virtual && menu_item(ui, "Open file location", "", true) {
            actions.push(Action::RevealInFolder(entry.path.clone()));
        }
        ui.separator();
        if menu_item(ui, "Cut", "Ctrl+X", true) {
            actions.push(Action::Cut);
        }
        if menu_item(ui, "Copy", "Ctrl+C", true) {
            actions.push(Action::Copy);
        }
        if menu_item(ui, "Paste", "Ctrl+V", ctx.can_paste) {
            actions.push(Action::Paste);
        }
        ui.separator();
        if menu_item(ui, "Rename", "F2", count == 1) {
            actions.push(Action::StartRename);
        }
        if menu_item(
            ui,
            if count > 1 {
                "Delete selected items"
            } else {
                "Delete"
            },
            "Del",
            true,
        ) {
            actions.push(Action::RequestDelete { permanent: false });
        }
        ui.separator();
        if entry.is_dir {
            let label = if ctx.settings.is_favorite(&entry.path) {
                "Remove from Favorites"
            } else {
                "Add to Favorites"
            };
            if menu_item(ui, label, "", true) {
                actions.push(Action::ToggleFavorite(entry.path.clone()));
            }
        }
        if menu_item(ui, "Copy path", "", true) {
            actions.push(Action::CopyPath(entry.path.clone()));
        }
    });
}

/// Menu entry with a right-aligned shortcut hint. Returns true when clicked (and closes the menu).
pub fn menu_item(ui: &mut Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
    let mut button = egui::Button::new(label)
        .frame(false)
        .min_size(vec2(190.0, 0.0));
    if !shortcut.is_empty() {
        button = button.shortcut_text(RichText::new(shortcut).color(theme::TEXT_FAINT));
    }
    let clicked = ui.add_enabled(enabled, button).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// In-place text editor for renaming. Enter or clicking away commits, Esc cancels.
fn rename_editor(
    ui: &mut Ui,
    rect: Rect,
    state: &mut RenameState,
    is_dir: bool,
    actions: &mut Vec<Action>,
) {
    let id = Id::unique("rx_rename_edit");
    if state.fresh {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let output = ui
        .scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            TextEdit::singleline(&mut state.text)
                .id(id)
                .desired_width(rect.width())
                .margin(Margin::symmetric(6, 3))
                .show(ui)
        })
        .inner;

    if state.fresh {
        state.fresh = false;
        // Like Explorer: select the name without its extension so typing replaces just the name.
        let selected_chars = if is_dir {
            state.text.chars().count()
        } else {
            match state.text.rfind('.') {
                Some(dot) if dot > 0 => state.text[..dot].chars().count(),
                _ => state.text.chars().count(),
            }
        };
        let mut text_state = output.state;
        text_state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(selected_chars),
            )));
        text_state.store(ui.ctx(), id);
        return;
    }

    let escape = ui.input(|i| i.key_pressed(Key::Escape));
    if escape {
        actions.push(Action::CancelRename);
    } else if output.response.lost_focus() {
        actions.push(Action::CommitRename {
            path: state.path.clone(),
            new_name: state.text.clone(),
        });
    }
}

//! Tab strip, navigation row (history buttons, breadcrumbs, search) and command row.

use egui::{
    vec2, Align, Align2, Color32, ComboBox, CornerRadius, FontId, Id, Key, Layout, Margin, Rect,
    RichText, Sense, TextEdit, Ui, UiBuilder,
};

use super::{
    icons::{self, Icon},
    theme,
    widgets::{icon_button, paint_truncated, pill_button, toolbar_separator},
    Action, SEARCH_BOX_ID,
};
use crate::{
    filesystem::SortKey,
    navigation::{breadcrumb_segments, Location},
    settings::{Settings, ViewMode},
    tabs::Tab,
};

pub struct TabInfo {
    pub icon: Icon,
    pub title: String,
}

// ---------------------------------------------------------------------------- tab strip

pub fn tab_bar(ui: &mut Ui, tabs: &[TabInfo], active: usize, actions: &mut Vec<Action>) {
    const HEIGHT: f32 = 32.0;
    let plus_width = 34.0;
    let gap = 4.0;
    let count = tabs.len().max(1) as f32;
    let available = ui.available_width() - plus_width - gap * (count + 1.0);
    let tab_width = (available / count).clamp(112.0, 220.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (index, tab) in tabs.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(tab_width, HEIGHT), Sense::click());
            let is_active = index == active;
            let painter = ui.painter();
            let radius = CornerRadius {
                nw: 10,
                ne: 10,
                sw: 4,
                se: 4,
            };

            if is_active {
                painter.rect_filled(rect, radius, theme::white(30));
                painter.rect_stroke(rect, radius, theme::border(), egui::StrokeKind::Inside);
                let underline = Rect::from_min_size(
                    rect.left_bottom() + vec2(10.0, -2.0),
                    vec2(rect.width() - 20.0, 2.0),
                );
                painter.rect_filled(underline, CornerRadius::same(1), theme::ACCENT);
            } else if response.hovered() {
                painter.rect_filled(rect, radius, theme::white(14));
            }

            let text_color = if is_active {
                Color32::WHITE
            } else {
                theme::TEXT_DIM
            };
            icons::paint(
                painter,
                Rect::from_center_size(rect.left_center() + vec2(18.0, 0.0), vec2(15.0, 15.0)),
                tab.icon,
                if is_active {
                    theme::ACCENT_BRIGHT
                } else {
                    theme::TEXT_DIM
                },
            );
            let can_close = tabs.len() > 1;
            let right_pad = if can_close { 34.0 } else { 12.0 };
            paint_truncated(
                painter,
                rect.left_center() + vec2(34.0, 0.0),
                &tab.title,
                FontId::proportional(13.5),
                text_color,
                rect.width() - 34.0 - right_pad,
            );

            if response.clicked() {
                actions.push(Action::SwitchTab(index));
            }
            if can_close && response.middle_clicked() {
                actions.push(Action::CloseTab(index));
            }

            if can_close {
                // Registered after the tab so it wins hit-testing where they overlap.
                let close_rect =
                    Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), vec2(20.0, 20.0));
                let close = ui.interact(close_rect, response.id.with("close"), Sense::click());
                if close.hovered() {
                    ui.painter()
                        .rect_filled(close_rect, CornerRadius::same(6), theme::white(34));
                }
                if is_active || response.hovered() || close.hovered() {
                    icons::paint(
                        ui.painter(),
                        close_rect.shrink(5.0),
                        Icon::Close,
                        if close.hovered() {
                            Color32::WHITE
                        } else {
                            theme::TEXT_DIM
                        },
                    );
                }
                if close.clicked() {
                    actions.push(Action::CloseTab(index));
                }
                close.on_hover_text("Close tab (Ctrl+W)");
            }
        }
        if icon_button(ui, Icon::Plus, "New tab (Ctrl+N)", true, false).clicked() {
            actions.push(Action::NewTab);
        }
    });
}

// ------------------------------------------------------------------------ navigation row

pub fn nav_row(
    ui: &mut Ui,
    tab: &mut Tab,
    address_edit: &mut Option<String>,
    actions: &mut Vec<Action>,
) {
    const SEARCH_WIDTH: f32 = 250.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if icon_button(
            ui,
            Icon::Back,
            "Back (Alt+Left)",
            tab.history.can_go_back(),
            false,
        )
        .clicked()
        {
            actions.push(Action::Back);
        }
        if icon_button(
            ui,
            Icon::Forward,
            "Forward (Alt+Right)",
            tab.history.can_go_forward(),
            false,
        )
        .clicked()
        {
            actions.push(Action::Forward);
        }
        let has_parent = tab.location().parent().is_some();
        if icon_button(ui, Icon::Up, "Up one level (Alt+Up)", has_parent, false).clicked() {
            actions.push(Action::Up);
        }
        if icon_button(ui, Icon::Refresh, "Refresh (F5)", true, false).clicked() {
            actions.push(Action::Refresh);
        }
        ui.add_space(4.0);

        let crumb_width =
            (ui.available_width() - SEARCH_WIDTH - ui.spacing().item_spacing.x).max(160.0);
        ui.allocate_ui(vec2(crumb_width, 32.0), |ui| {
            breadcrumb_bar(ui, tab.location(), address_edit, actions)
        });
        search_box(ui, tab, SEARCH_WIDTH, actions);
    });
}

/// Builds the clickable path: `(label, where it leads)`.
fn crumb_list(location: &Location) -> Vec<(String, Location)> {
    match location {
        Location::Dir(path) => {
            let mut crumbs = vec![("This PC".to_owned(), Location::ThisPc)];
            crumbs.extend(
                breadcrumb_segments(path)
                    .into_iter()
                    .map(|(label, p)| (label, Location::Dir(p))),
            );
            crumbs
        }
        other => vec![(other.title(), other.clone())],
    }
}

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE)
        .size()
        .x
}

fn breadcrumb_bar(
    ui: &mut Ui,
    location: &Location,
    edit: &mut Option<String>,
    actions: &mut Vec<Action>,
) {
    let (rect, background) =
        ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let editing = edit.is_some();
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(9),
        theme::white(if editing { 20 } else { 12 }),
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        egui::Stroke::new(
            1.0,
            if editing {
                theme::ACCENT
            } else {
                theme::white(26)
            },
        ),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(vec2(6.0, 2.0));

    if let Some(text) = edit.as_mut() {
        let id = Id::unique("rx_address_edit");
        let output = ui
            .scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                TextEdit::singleline(text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .desired_width(inner.width())
                    .align(Align2::LEFT_CENTER)
                    .hint_text("Type a path and press Enter")
                    .show(ui)
            })
            .inner;
        let response = output.response;
        if !response.has_focus() && !response.lost_focus() {
            response.request_focus();
            let mut state = output.state;
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(text.chars().count()),
                )));
            state.store(ui.ctx(), id);
        }
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if response.lost_focus() && !escape && ui.input(|i| i.key_pressed(Key::Enter)) {
            actions.push(Action::NavigateTyped(text.clone()));
            *edit = None;
        } else if response.lost_focus() || escape {
            *edit = None;
        }
        return;
    }

    if background.clicked() {
        actions.push(Action::EditAddress);
    }
    background.on_hover_text("Click to type a path (Ctrl+L)");

    let crumbs = crumb_list(location);
    let chevron = 16.0;
    let widths: Vec<f32> = crumbs
        .iter()
        .map(|(label, _)| text_width(ui, label, 14.0) + 16.0)
        .collect();

    // Show as many trailing segments as fit; the rest collapse into a "…" menu.
    let budget = inner.width();
    let mut first_visible = 0;
    let total: f32 = widths.iter().sum::<f32>() + chevron * (crumbs.len() as f32 - 1.0);
    if total > budget {
        let reserved = 34.0 + chevron;
        let mut used = reserved;
        first_visible = crumbs.len();
        for index in (0..crumbs.len()).rev() {
            let needed = widths[index]
                + if index + 1 < crumbs.len() {
                    chevron
                } else {
                    0.0
                };
            if used + needed > budget && first_visible < crumbs.len() {
                break;
            }
            used += needed;
            first_visible = index;
        }
        first_visible = first_visible.max(1).min(crumbs.len() - 1);
    }

    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 0.0;
    if first_visible > 0 {
        child.menu_button(RichText::new("…").size(14.0), |ui| {
            for (label, target) in &crumbs[..first_visible] {
                if ui.button(label).clicked() {
                    actions.push(Action::Navigate(target.clone()));
                    ui.close();
                }
            }
        });
        crumb_chevron(&mut child, chevron);
    }
    let last = crumbs.len() - 1;
    for (index, (label, target)) in crumbs.iter().enumerate().skip(first_visible) {
        let is_last = index == last;
        let width = widths[index];
        let (seg_rect, response) = child.allocate_exact_size(vec2(width, 26.0), Sense::click());
        if response.hovered() {
            child.painter().rect_filled(
                seg_rect,
                CornerRadius::same(7),
                theme::white(if is_last { 22 } else { 28 }),
            );
        }
        child.painter().text(
            seg_rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(14.0),
            if is_last {
                Color32::WHITE
            } else {
                theme::TEXT_DIM
            },
        );
        if response.clicked() {
            actions.push(Action::Navigate(target.clone()));
        }
        if response.middle_clicked() {
            actions.push(Action::NavigateNewTab(target.clone()));
        }
        if !is_last {
            crumb_chevron(&mut child, chevron);
        }
    }
}

fn crumb_chevron(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    icons::paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), vec2(11.0, 11.0)),
        Icon::ChevronRight,
        theme::TEXT_FAINT,
    );
}

fn search_box(ui: &mut Ui, tab: &mut Tab, width: f32, actions: &mut Vec<Action>) {
    let id = Id::unique(SEARCH_BOX_ID);
    let hint = match tab.location() {
        Location::Dir(_) => format!("Search {}", tab.title()),
        other => format!("Filter {}", other.title()),
    };
    let output = TextEdit::singleline(&mut tab.search)
        .id(id)
        .hint_text(hint)
        .desired_width(width)
        .margin(Margin {
            left: 30,
            right: 28,
            top: 6,
            bottom: 6,
        })
        .min_size(vec2(width, 32.0))
        .align(Align2::LEFT_CENTER)
        .show(ui);
    let response = output.response.response;
    let rect = response.rect;

    icons::paint(
        ui.painter(),
        Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), vec2(15.0, 15.0)),
        Icon::Search,
        if response.has_focus() {
            theme::ACCENT_BRIGHT
        } else {
            theme::TEXT_DIM
        },
    );

    if !tab.search.is_empty() {
        let clear_rect =
            Rect::from_center_size(rect.right_center() - vec2(15.0, 0.0), vec2(20.0, 20.0));
        let clear = ui.interact(clear_rect, id.with("clear"), Sense::click());
        if clear.hovered() {
            ui.painter()
                .rect_filled(clear_rect, CornerRadius::same(6), theme::white(30));
        }
        icons::paint(
            ui.painter(),
            clear_rect.shrink(5.0),
            Icon::Close,
            theme::TEXT_DIM,
        );
        if clear.on_hover_text("Clear search (Esc)").clicked() {
            actions.push(Action::ClearSearch);
        }
    }

    if response.changed() {
        actions.push(Action::SearchChanged);
    }
    if response.has_focus() || response.lost_focus() {
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if response.lost_focus() && enter {
            actions.push(Action::DeepSearch);
        } else if escape {
            actions.push(Action::ClearSearch);
            response.surrender_focus();
        }
    }
    if tab.location().as_dir().is_some() {
        response.on_hover_text("Type to filter this folder. Press Enter to search subfolders too.");
    }
}

// ---------------------------------------------------------------------------- command row

pub struct CommandState {
    pub in_folder: bool,
    pub has_selection: bool,
    pub single_selection: bool,
    pub can_paste: bool,
}

pub fn command_row(
    ui: &mut Ui,
    settings: &Settings,
    state: &CommandState,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if pill_button(
            ui,
            Icon::FolderPlus,
            "New folder",
            "Create a new folder (Ctrl+Shift+N)",
            state.in_folder,
        )
        .clicked()
        {
            actions.push(Action::NewFolder);
        }
        toolbar_separator(ui);
        if icon_button(ui, Icon::Cut, "Cut (Ctrl+X)", state.has_selection, false).clicked() {
            actions.push(Action::Cut);
        }
        if icon_button(ui, Icon::Copy, "Copy (Ctrl+C)", state.has_selection, false).clicked() {
            actions.push(Action::Copy);
        }
        if icon_button(ui, Icon::Paste, "Paste (Ctrl+V)", state.can_paste, false).clicked() {
            actions.push(Action::Paste);
        }
        if icon_button(
            ui,
            Icon::Rename,
            "Rename (F2)",
            state.single_selection,
            false,
        )
        .clicked()
        {
            actions.push(Action::StartRename);
        }
        if icon_button(
            ui,
            Icon::Trash,
            "Delete (Del) — Shift+Del deletes permanently",
            state.has_selection,
            false,
        )
        .clicked()
        {
            actions.push(Action::RequestDelete { permanent: false });
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if icon_button(
                ui,
                Icon::PanelRight,
                "Preview panel (Ctrl+P)",
                true,
                settings.show_preview,
            )
            .clicked()
            {
                actions.push(Action::TogglePreview);
            }
            let hidden_icon = if settings.show_hidden {
                Icon::Eye
            } else {
                Icon::EyeOff
            };
            if icon_button(
                ui,
                hidden_icon,
                "Show hidden items (Ctrl+H)",
                true,
                settings.show_hidden,
            )
            .clicked()
            {
                actions.push(Action::ToggleHidden);
            }
            toolbar_separator(ui);
            if icon_button(
                ui,
                Icon::List,
                "List view",
                true,
                settings.view_mode == ViewMode::List,
            )
            .clicked()
            {
                actions.push(Action::SetViewMode(ViewMode::List));
            }
            if icon_button(
                ui,
                Icon::Grid,
                "Grid view",
                true,
                settings.view_mode == ViewMode::Grid,
            )
            .clicked()
            {
                actions.push(Action::SetViewMode(ViewMode::Grid));
            }
            toolbar_separator(ui);
            let (dir_icon, dir_tip) = if settings.sort_ascending {
                (Icon::SortAsc, "Ascending — click for descending")
            } else {
                (Icon::SortDesc, "Descending — click for ascending")
            };
            if icon_button(ui, dir_icon, dir_tip, true, false).clicked() {
                actions.push(Action::ToggleSortDirection);
            }
            ComboBox::from_id_salt("sort_combo")
                .selected_text(format!("Sort: {}", settings.sort_key.label()))
                .width(140.0)
                .show_ui(ui, |ui| {
                    for key in SortKey::ALL {
                        if ui
                            .selectable_label(settings.sort_key == key, key.label())
                            .clicked()
                        {
                            actions.push(Action::SortBy(key));
                        }
                    }
                });
        });
    });
}

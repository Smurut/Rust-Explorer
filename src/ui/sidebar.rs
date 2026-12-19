//! Collapsible navigation sidebar.

use std::path::PathBuf;

use egui::{
    vec2, Align, Align2, CornerRadius, FontId, Layout, Rect, RichText, ScrollArea, Sense, Ui,
};

use super::{
    icons::{self, Icon},
    theme,
    widgets::{self, paint_truncated},
    Action,
};
use crate::{filesystem::format_size, navigation::Location, storage::DriveInfo};

pub const EXPANDED_WIDTH: f32 = 232.0;
pub const COLLAPSED_WIDTH: f32 = 60.0;

/// A well-known folder (Desktop, Downloads, ...) resolved once at startup.
pub struct QuickLink {
    pub icon: Icon,
    pub label: &'static str,
    pub path: PathBuf,
}

pub struct SidebarData<'a> {
    pub collapsed: bool,
    pub quick_links: &'a [QuickLink],
    pub drives: &'a [DriveInfo],
    pub favorites: &'a [PathBuf],
    pub current: &'a Location,
}

pub fn show(ui: &mut Ui, data: &SidebarData, actions: &mut Vec<Action>) {
    header(ui, data.collapsed, actions);
    ui.add_space(6.0);

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;

            section_label(ui, data.collapsed, "QUICK ACCESS");
            for link in data.quick_links {
                let target = Location::Dir(link.path.clone());
                let active = *data.current == target;
                let response = nav_row(ui, data.collapsed, link.icon, link.label, active, None);
                if response.clicked() {
                    actions.push(Action::Navigate(target.clone()));
                }
                if response.middle_clicked() {
                    actions.push(Action::NavigateNewTab(target.clone()));
                }
                response.context_menu(|ui| {
                    if ui.button("Open in new tab").clicked() {
                        actions.push(Action::NavigateNewTab(target.clone()));
                        ui.close();
                    }
                });
            }

            section_label(ui, data.collapsed, "LIBRARY");
            for (icon, label, target) in [
                (Icon::Star, "Favorites", Location::Favorites),
                (Icon::Clock, "Recent Files", Location::Recent),
            ] {
                let active = *data.current == target;
                let response = nav_row(ui, data.collapsed, icon, label, active, None);
                if response.clicked() {
                    actions.push(Action::Navigate(target));
                }
                if target_is_favorites(label) {
                    response.context_menu(|ui| {
                        if ui.button("Add folder…").clicked() {
                            actions.push(Action::AddFavoriteFolder);
                            ui.close();
                        }
                    });
                }
                if target_is_favorites(label) && !data.collapsed {
                    for fav in data.favorites {
                        let name = fav
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| fav.to_string_lossy().into_owned());
                        let fav_target = Location::Dir(fav.clone());
                        let active = *data.current == fav_target;
                        let response = nav_row(ui, false, Icon::Folder, &name, active, None)
                            .on_hover_text(fav.to_string_lossy());
                        if response.clicked() {
                            actions.push(Action::Navigate(fav_target.clone()));
                        }
                        response.context_menu(|ui| {
                            if ui.button("Open in new tab").clicked() {
                                actions.push(Action::NavigateNewTab(fav_target.clone()));
                                ui.close();
                            }
                            if ui.button("Remove from Favorites").clicked() {
                                actions.push(Action::ToggleFavorite(fav.clone()));
                                ui.close();
                            }
                        });
                    }
                }
            }

            section_label(ui, data.collapsed, "THIS PC");
            let active = *data.current == Location::ThisPc;
            if nav_row(ui, data.collapsed, Icon::ThisPc, "This PC", active, None).clicked() {
                actions.push(Action::Navigate(Location::ThisPc));
            }
            for drive in data.drives {
                let target = Location::Dir(drive.mount.clone());
                let active = *data.current == target;
                let name = if data.collapsed {
                    drive.letter.clone()
                } else {
                    drive.display_name()
                };
                let response = nav_row(ui, data.collapsed, Icon::Drive, &name, active, Some(drive));
                if response.clicked() {
                    actions.push(Action::Navigate(target.clone()));
                }
                if response.middle_clicked() {
                    actions.push(Action::NavigateNewTab(target.clone()));
                }
                response.context_menu(|ui| {
                    if ui.button("Open in new tab").clicked() {
                        actions.push(Action::NavigateNewTab(target.clone()));
                        ui.close();
                    }
                });
            }
        });
}

fn target_is_favorites(label: &str) -> bool {
    label == "Favorites"
}

fn header(ui: &mut Ui, collapsed: bool, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        if collapsed {
            let pad = ((ui.available_width() - 32.0) / 2.0).max(0.0);
            ui.add_space(pad);
            if widgets::icon_button(ui, Icon::Sidebar, "Expand sidebar (Ctrl+B)", true, false)
                .clicked()
            {
                actions.push(Action::ToggleSidebar);
            }
        } else {
            let (logo, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            ui.painter()
                .rect_filled(logo, CornerRadius::same(8), theme::accent(200));
            icons::paint(
                ui.painter(),
                logo.shrink(6.0),
                Icon::Folder,
                egui::Color32::WHITE,
            );
            ui.label(RichText::new("Rust Explorer").strong().size(15.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, Icon::Sidebar, "Collapse sidebar (Ctrl+B)", true, false)
                    .clicked()
                {
                    actions.push(Action::ToggleSidebar);
                }
            });
        }
    });
}

fn section_label(ui: &mut Ui, collapsed: bool, text: &str) {
    ui.add_space(10.0);
    if collapsed {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
        ui.painter().hline(
            rect.shrink2(vec2(12.0, 0.0)).x_range(),
            rect.center().y,
            egui::Stroke::new(1.0, theme::white(24)),
        );
    } else {
        ui.label(
            RichText::new(text)
                .size(11.0)
                .color(theme::TEXT_FAINT)
                .strong(),
        );
    }
}

/// One clickable sidebar row. Drives get a second line with a usage bar.
fn nav_row(
    ui: &mut Ui,
    collapsed: bool,
    icon: Icon,
    label: &str,
    active: bool,
    drive: Option<&DriveInfo>,
) -> egui::Response {
    let height = if drive.is_some() && !collapsed {
        52.0
    } else {
        34.0
    };
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter();
    let radius = CornerRadius::same(9);
    if active {
        painter.rect_filled(rect, radius, theme::accent(46));
        // Active indicator bar.
        let bar = Rect::from_center_size(
            rect.left_center() + vec2(2.0, 0.0),
            vec2(3.0, (height - 16.0).min(20.0)),
        );
        painter.rect_filled(bar, CornerRadius::same(2), theme::ACCENT);
    } else if response.hovered() {
        painter.rect_filled(rect, radius, theme::white(16));
    }

    let color = if active {
        theme::ACCENT_BRIGHT
    } else {
        theme::TEXT
    };
    let icon_y = if drive.is_some() && !collapsed {
        rect.top() + 17.0
    } else {
        rect.center().y
    };

    if collapsed {
        icons::paint(
            painter,
            Rect::from_center_size(egui::pos2(rect.center().x, icon_y), vec2(18.0, 18.0)),
            icon,
            color,
        );
        if let Some(drive) = drive {
            let bar = Rect::from_center_size(
                rect.center_bottom() - vec2(0.0, 4.0),
                vec2(rect.width() - 22.0, 3.0),
            );
            usage_bar(painter, bar, drive.used_fraction());
        }
        return response.on_hover_text(label);
    }

    icons::paint(
        painter,
        Rect::from_center_size(egui::pos2(rect.left() + 20.0, icon_y), vec2(18.0, 18.0)),
        icon,
        color,
    );
    let text_x = rect.left() + 38.0;
    paint_truncated(
        painter,
        egui::pos2(text_x, icon_y),
        label,
        FontId::proportional(14.0),
        color,
        rect.right() - text_x - 8.0,
    );

    if let Some(drive) = drive {
        let bar = Rect::from_min_size(
            egui::pos2(text_x, rect.top() + 31.0),
            vec2(rect.right() - text_x - 12.0, 4.0),
        );
        usage_bar(painter, bar, drive.used_fraction());
        painter.text(
            egui::pos2(text_x, rect.top() + 43.0),
            Align2::LEFT_CENTER,
            format!(
                "{} free of {}",
                format_size(drive.free),
                format_size(drive.total)
            ),
            FontId::proportional(11.0),
            theme::TEXT_DIM,
        );
    }
    response
}

pub fn usage_color(fraction: f32) -> egui::Color32 {
    if fraction >= 0.9 {
        theme::DANGER
    } else if fraction >= 0.75 {
        theme::WARNING
    } else {
        theme::ACCENT
    }
}

pub fn usage_bar(painter: &egui::Painter, rect: Rect, fraction: f32) {
    let radius = CornerRadius::same((rect.height() / 2.0).ceil() as u8);
    painter.rect_filled(rect, radius, theme::white(26));
    if fraction > 0.0 {
        let mut fill = rect;
        fill.set_width((rect.width() * fraction).max(rect.height()));
        painter.rect_filled(fill, radius, usage_color(fraction));
    }
}

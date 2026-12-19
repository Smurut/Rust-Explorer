//! Right-hand preview panel: image, text, folder summary or basic file information.

use egui::{vec2, Align, CornerRadius, FontId, Layout, RichText, ScrollArea, Sense, Ui};

use super::{
    icons::{self, Icon},
    theme, Action,
};
use crate::{
    filesystem::{format_size, format_time, Entry},
    preview::{PreviewManager, PreviewState},
};

pub const WIDTH: f32 = 320.0;

/// What the panel should describe.
pub enum Subject<'a> {
    None,
    Multiple(usize),
    One(&'a Entry),
}

pub fn show(ui: &mut Ui, subject: Subject, manager: &PreviewManager, actions: &mut Vec<Action>) {
    ui.label(
        RichText::new("Preview")
            .size(12.0)
            .color(theme::TEXT_FAINT)
            .strong(),
    );
    ui.add_space(6.0);

    match subject {
        Subject::None => {
            centered_hint(
                ui,
                Icon::Eye,
                "Nothing selected",
                "Select a file to preview it.",
            );
        }
        Subject::Multiple(count) => {
            centered_hint(
                ui,
                Icon::Copy,
                &format!("{count} items selected"),
                "Select a single item to preview it.",
            );
        }
        Subject::One(entry) => one_item(ui, entry, manager, actions),
    }
}

fn centered_hint(ui: &mut Ui, icon: Icon, title: &str, hint: &str) {
    ui.add_space(ui.available_height() * 0.3);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(14), theme::white(10));
        icons::paint(ui.painter(), rect.shrink(14.0), icon, theme::TEXT_DIM);
        ui.add_space(8.0);
        ui.label(RichText::new(title).size(15.0));
        ui.label(RichText::new(hint).size(12.5).color(theme::TEXT_DIM));
    });
}

fn one_item(ui: &mut Ui, entry: &Entry, manager: &PreviewManager, actions: &mut Vec<Action>) {
    let area_width = ui.available_width();
    // Preview area: fixed-height frame so the info block below doesn't jump around.
    let preview_height = (ui.available_height() * 0.5).clamp(160.0, 340.0);
    let (frame, _) = ui.allocate_exact_size(vec2(area_width, preview_height), Sense::hover());
    ui.painter()
        .rect_filled(frame, CornerRadius::same(10), theme::white(10));
    ui.painter().rect_stroke(
        frame,
        CornerRadius::same(10),
        egui::Stroke::new(1.0, theme::white(18)),
        egui::StrokeKind::Inside,
    );

    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(frame.shrink(8.0)));
    match &manager.state {
        PreviewState::Empty | PreviewState::Loading => {
            let center = frame.center();
            child.put(
                egui::Rect::from_center_size(center, vec2(24.0, 24.0)),
                egui::Spinner::new(),
            );
        }
        PreviewState::Image {
            texture,
            width,
            height,
        } => {
            let available = frame.shrink(8.0).size();
            let scale = (available.x / *width as f32)
                .min(available.y / *height as f32)
                .min(1.0);
            // Fit inside the frame; never upscale small images.
            let size = vec2(*width as f32 * scale, *height as f32 * scale);
            let rect = egui::Rect::from_center_size(frame.center(), size);
            egui::Image::new((texture.id(), size))
                .corner_radius(CornerRadius::same(6))
                .paint_at(&child, rect);
        }
        PreviewState::Text { content, truncated } => {
            ScrollArea::both()
                .id_salt("preview_text")
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(content)
                                .font(FontId::monospace(12.0))
                                .color(theme::TEXT),
                        )
                        .extend(),
                    );
                    if *truncated {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("… preview truncated")
                                .italics()
                                .color(theme::TEXT_FAINT),
                        );
                    }
                });
        }
        PreviewState::Folder { items, capped } => {
            let rect = frame;
            icons::paint_folder(
                ui.painter(),
                egui::Rect::from_center_size(rect.center() - vec2(0.0, 14.0), vec2(72.0, 72.0)),
            );
            ui.painter().text(
                rect.center() + vec2(0.0, 40.0),
                egui::Align2::CENTER_CENTER,
                format!(
                    "{}{} item{}",
                    items,
                    if *capped { "+" } else { "" },
                    if *items == 1 { "" } else { "s" }
                ),
                FontId::proportional(14.0),
                theme::TEXT_DIM,
            );
        }
        PreviewState::Unsupported(reason) | PreviewState::Failed(reason) => {
            let failed = matches!(manager.state, PreviewState::Failed(_));
            icons::paint_entry(
                ui.painter(),
                egui::Rect::from_center_size(frame.center() - vec2(0.0, 22.0), vec2(56.0, 56.0)),
                entry,
                1.0,
            );
            child.scope_builder(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(
                    frame.left_center() + vec2(8.0, 20.0),
                    frame.right_bottom() - vec2(8.0, 6.0),
                )),
                |ui| {
                    ui.with_layout(Layout::top_down(Align::Center), |ui| {
                        ui.label(RichText::new(reason).size(12.5).color(if failed {
                            theme::WARNING
                        } else {
                            theme::TEXT_DIM
                        }));
                    });
                },
            );
        }
    }

    ui.add_space(12.0);
    ui.label(RichText::new(&entry.name).size(15.0).strong());
    ui.add_space(4.0);

    egui::Grid::new("preview_info")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            let row = |ui: &mut Ui, label: &str, value: String| {
                ui.label(RichText::new(label).size(12.5).color(theme::TEXT_FAINT));
                ui.add(egui::Label::new(RichText::new(value).size(12.5).color(theme::TEXT)).wrap());
                ui.end_row();
            };
            row(ui, "Type", entry.type_label());
            if !entry.is_dir {
                row(
                    ui,
                    "Size",
                    format!("{} ({} bytes)", format_size(entry.size), entry.size),
                );
            }
            if let PreviewState::Image { width, height, .. } = &manager.state {
                row(ui, "Dimensions", format!("{width} × {height} px"));
            }
            row(ui, "Modified", format_time(entry.modified));
            if let Some(parent) = entry.path.parent() {
                row(ui, "Location", parent.to_string_lossy().into_owned());
            }
        });

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if ui
            .button(if entry.is_dir { "Open folder" } else { "Open" })
            .clicked()
        {
            actions.push(Action::Open(entry.path.clone()));
        }
        if ui.button("Copy path").clicked() {
            actions.push(Action::CopyPath(entry.path.clone()));
        }
    });
}

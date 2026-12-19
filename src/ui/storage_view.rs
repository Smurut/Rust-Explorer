//! "This PC" page: the storage analyzer. One card per drive with capacity, used/free space,
//! percentage and a usage bar. Data comes from OS volume queries, never from scanning files.

use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, RichText, ScrollArea, Sense, Ui};

use super::{
    icons::{self, Icon},
    sidebar::{usage_bar, usage_color},
    theme, widgets, Action,
};
use crate::{filesystem::format_size, navigation::Location, storage::DriveInfo};

pub struct StorageData<'a> {
    pub drives: &'a [DriveInfo],
    pub loading: bool,
}

pub fn show(ui: &mut Ui, data: &StorageData, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Devices and drives").size(18.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button("Refresh")
                .on_hover_text("Re-read drive capacity")
                .clicked()
            {
                actions.push(Action::RefreshDrives);
            }
            if data.loading {
                ui.add(egui::Spinner::new().size(14.0));
            }
        });
    });
    ui.add_space(4.0);

    if data.drives.is_empty() {
        if data.loading {
            return;
        }
        widgets::empty_state(
            ui,
            Icon::Drive,
            "No drives found",
            "Windows did not report any volumes.",
        );
        return;
    }

    let total: u64 = data.drives.iter().map(|d| d.total).sum();
    let used: u64 = data.drives.iter().map(|d| d.used()).sum();
    ui.label(
        RichText::new(format!(
            "{} drive{}  •  {} used of {} total",
            data.drives.len(),
            if data.drives.len() == 1 { "" } else { "s" },
            format_size(used),
            format_size(total)
        ))
        .size(13.0)
        .color(theme::TEXT_DIM),
    );
    ui.add_space(10.0);

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width();
            let card_w = 340.0f32;
            let gap = 14.0;
            let columns = (((width + gap) / (card_w + gap)).floor() as usize).max(1);
            let card_w =
                ((width - gap * (columns as f32 - 1.0)) / columns as f32).clamp(280.0, 460.0);

            for chunk in data.drives.chunks(columns) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for drive in chunk {
                        drive_card(ui, drive, card_w, actions);
                    }
                });
                ui.add_space(gap - 6.0);
            }
        });
}

fn drive_card(ui: &mut Ui, drive: &DriveInfo, width: f32, actions: &mut Vec<Action>) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 132.0), Sense::click());
    let painter = ui.painter();
    let radius = CornerRadius::same(14);
    painter.rect_filled(
        rect,
        radius,
        theme::white(if response.hovered() { 22 } else { 13 }),
    );
    painter.rect_stroke(
        rect,
        radius,
        egui::Stroke::new(
            1.0,
            if response.hovered() {
                theme::accent(120)
            } else {
                theme::white(24)
            },
        ),
        egui::StrokeKind::Inside,
    );

    let fraction = drive.used_fraction();
    let badge = Rect::from_min_size(rect.min + vec2(16.0, 16.0), vec2(44.0, 44.0));
    painter.rect_filled(badge, CornerRadius::same(12), theme::accent(40));
    icons::paint(
        painter,
        badge.shrink(11.0),
        Icon::Drive,
        theme::ACCENT_BRIGHT,
    );

    let text_x = badge.right() + 12.0;
    widgets::paint_truncated(
        painter,
        pos2(text_x, badge.top() + 12.0),
        &drive.display_name(),
        FontId::proportional(15.0),
        theme::TEXT,
        rect.right() - text_x - 14.0,
    );
    let kind = if drive.removable {
        "Removable"
    } else {
        "Local"
    };
    let fs = if drive.file_system.is_empty() {
        String::new()
    } else {
        format!(" • {}", drive.file_system)
    };
    painter.text(
        pos2(text_x, badge.top() + 32.0),
        Align2::LEFT_CENTER,
        format!("{kind}{fs}"),
        FontId::proportional(12.0),
        theme::TEXT_FAINT,
    );

    let bar = Rect::from_min_size(
        pos2(rect.left() + 16.0, rect.top() + 74.0),
        vec2(rect.width() - 32.0, 9.0),
    );
    usage_bar(painter, bar, fraction);

    let y = rect.top() + 100.0;
    painter.text(
        pos2(rect.left() + 16.0, y),
        Align2::LEFT_CENTER,
        format!(
            "{} free of {}",
            format_size(drive.free),
            format_size(drive.total)
        ),
        FontId::proportional(13.0),
        theme::TEXT,
    );
    painter.text(
        pos2(rect.right() - 16.0, y),
        Align2::RIGHT_CENTER,
        format!("{:.0}% used", fraction * 100.0),
        FontId::proportional(13.0),
        usage_color(fraction),
    );
    painter.text(
        pos2(rect.left() + 16.0, y + 17.0),
        Align2::LEFT_CENTER,
        format!("{} used", format_size(drive.used())),
        FontId::proportional(11.5),
        theme::TEXT_DIM,
    );

    let target = Location::Dir(drive.mount.clone());
    if response
        .on_hover_text("Double-click to open")
        .double_clicked()
    {
        actions.push(Action::Navigate(target));
    }
}

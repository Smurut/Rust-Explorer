//! Bottom status bar: counts, current folder info and the latest operation result.

use egui::{Align, Layout, RichText, Ui};

use super::theme;
use crate::filesystem::format_size;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Error,
}

pub struct Status {
    pub text: String,
    pub kind: StatusKind,
}

pub struct StatusBarData<'a> {
    pub visible_items: usize,
    pub total_items: usize,
    pub selected_count: usize,
    pub selected_bytes: u64,
    pub location_label: &'a str,
    pub busy: Option<&'a str>,
    pub status: Option<&'a Status>,
}

pub fn show(ui: &mut Ui, data: &StatusBarData) {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let dim = |text: String| RichText::new(text).size(12.5).color(theme::TEXT_DIM);

        let items = if data.visible_items == data.total_items {
            format!("{} item{}", data.visible_items, plural(data.visible_items))
        } else {
            format!("{} of {} items", data.visible_items, data.total_items)
        };
        ui.label(dim(items));

        if data.selected_count > 0 {
            separator(ui);
            let mut text = format!("{} selected", data.selected_count);
            if data.selected_bytes > 0 {
                text.push_str(&format!(" ({})", format_size(data.selected_bytes)));
            }
            ui.label(RichText::new(text).size(12.5).color(theme::ACCENT_BRIGHT));
        }

        separator(ui);
        ui.add(egui::Label::new(dim(data.location_label.to_owned())).truncate());

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(busy) = data.busy {
                ui.label(RichText::new(busy).size(12.5).color(theme::ACCENT_BRIGHT));
                ui.add(egui::Spinner::new().size(13.0));
            } else if let Some(status) = data.status {
                let color = match status.kind {
                    StatusKind::Info => theme::TEXT_DIM,
                    StatusKind::Success => theme::SUCCESS,
                    StatusKind::Error => theme::DANGER,
                };
                ui.add(
                    egui::Label::new(RichText::new(&status.text).size(12.5).color(color))
                        .truncate(),
                );
            }
        });
    });
}

fn separator(ui: &mut Ui) {
    ui.label(RichText::new("•").size(10.0).color(theme::TEXT_FAINT));
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

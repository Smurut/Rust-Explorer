//! Small reusable widgets: icon buttons, pill buttons, empty states.

use egui::{vec2, Align2, Color32, CornerRadius, FontId, Rect, Response, Sense, Ui};

use super::{
    icons::{self, Icon},
    theme,
};

/// Square icon-only button with hover/active/selected states and a tooltip.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    tooltip: &str,
    enabled: bool,
    selected: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        vec2(32.0, 30.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = CornerRadius::same(8);
        if selected {
            painter.rect_filled(rect, radius, theme::accent(70));
        } else if enabled && response.is_pointer_button_down_on() {
            painter.rect_filled(rect, radius, theme::white(40));
        } else if enabled && response.hovered() {
            painter.rect_filled(rect, radius, theme::white(24));
        }
        let color = if !enabled {
            theme::TEXT_FAINT
        } else if selected {
            theme::ACCENT_BRIGHT
        } else if response.hovered() {
            Color32::WHITE
        } else {
            theme::TEXT
        };
        icons::paint(
            painter,
            Rect::from_center_size(rect.center(), vec2(17.0, 17.0)),
            icon,
            color,
        );
    }
    response.on_hover_text(tooltip)
}

/// Icon + label button used for the primary action ("New folder").
pub fn pill_button(ui: &mut Ui, icon: Icon, label: &str, tooltip: &str, enabled: bool) -> Response {
    let font = FontId::proportional(14.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, theme::TEXT);
    let size = vec2(14.0 + 17.0 + 7.0 + galley.size().x + 14.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if !enabled {
            theme::white(8)
        } else if response.is_pointer_button_down_on() {
            theme::accent(110)
        } else if response.hovered() {
            theme::accent(86)
        } else {
            theme::accent(58)
        };
        painter.rect_filled(rect, CornerRadius::same(8), fill);
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            egui::Stroke::new(1.0, theme::accent(if enabled { 120 } else { 30 })),
            egui::StrokeKind::Inside,
        );
        let color = if enabled {
            Color32::WHITE
        } else {
            theme::TEXT_FAINT
        };
        icons::paint(
            painter,
            Rect::from_center_size(rect.left_center() + vec2(14.0 + 8.5, 0.0), vec2(17.0, 17.0)),
            icon,
            color,
        );
        painter.text(
            rect.left_center() + vec2(14.0 + 17.0 + 7.0, 0.0),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.0),
            color,
        );
    }
    response.on_hover_text(tooltip)
}

/// Thin vertical divider for toolbars.
pub fn toolbar_separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 30.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.shrink2(vec2(0.0, 6.0)).y_range(),
        egui::Stroke::new(1.0, theme::white(30)),
    );
}

/// Centered placeholder with an icon, a headline and a hint.
pub fn empty_state(ui: &mut Ui, icon: Icon, title: &str, hint: &str) {
    let rect = ui.available_rect_before_wrap();
    let center = rect.center();
    let painter = ui.painter();
    let badge = Rect::from_center_size(center - vec2(0.0, 36.0), vec2(64.0, 64.0));
    painter.rect_filled(badge, CornerRadius::same(18), theme::white(10));
    painter.rect_stroke(
        badge,
        CornerRadius::same(18),
        theme::border(),
        egui::StrokeKind::Inside,
    );
    icons::paint(painter, badge.shrink(17.0), icon, theme::TEXT_DIM);
    painter.text(
        center + vec2(0.0, 22.0),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(17.0),
        theme::TEXT,
    );
    painter.text(
        center + vec2(0.0, 46.0),
        Align2::CENTER_CENTER,
        hint,
        FontId::proportional(13.0),
        theme::TEXT_DIM,
    );
    // Claim the space so parents lay out correctly.
    ui.allocate_rect(rect, Sense::hover());
}

/// Single-line text that ends in "…" instead of overflowing `max_width`.
pub fn truncated_galley(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width.max(8.0));
    painter.layout_job(job)
}

/// Paints single-line truncated text vertically centred on `left_center`.
pub fn paint_truncated(
    painter: &egui::Painter,
    left_center: egui::Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) {
    let galley = truncated_galley(painter, text, font, color, max_width);
    let pos = egui::pos2(left_center.x, left_center.y - galley.size().y / 2.0);
    painter.galley(pos, galley, color);
}

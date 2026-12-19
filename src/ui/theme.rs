//! Glass look: dark surfaces, translucent layered panels, soft borders, blue accent.
//!
//! There is deliberately no real-time blur. The glass impression comes from
//! (1) a cheap backdrop of three radial-gradient meshes, (2) semi-transparent panel fills that
//! let that backdrop tint through, and (3) thin light borders. All of it is a handful of
//! triangles, so it costs almost nothing on integrated graphics.

use std::sync::Arc;

use egui::{
    epaint::{Mesh, Shadow},
    Color32, CornerRadius, Frame, Margin, Painter, Pos2, Rect, Shape, Stroke, TextStyle, Vec2,
};

pub const ACCENT: Color32 = Color32::from_rgb(64, 150, 255);
pub const ACCENT_BRIGHT: Color32 = Color32::from_rgb(120, 182, 255);
pub const TEXT: Color32 = Color32::from_rgb(226, 232, 244);
pub const TEXT_DIM: Color32 = Color32::from_rgb(150, 162, 184);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(104, 116, 138);
pub const BACKDROP: Color32 = Color32::from_rgb(8, 11, 19);
pub const SUCCESS: Color32 = Color32::from_rgb(74, 205, 144);
pub const WARNING: Color32 = Color32::from_rgb(245, 183, 66);
pub const DANGER: Color32 = Color32::from_rgb(255, 99, 99);

pub const CARD_RADIUS: u8 = 14;

pub fn white(alpha: u8) -> Color32 {
    Color32::from_white_alpha(alpha)
}

pub fn accent(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(64, 150, 255, alpha)
}

/// Translucent dark glass.
pub fn glass_fill() -> Color32 {
    Color32::from_rgba_unmultiplied(24, 31, 50, 150)
}

pub fn border() -> Stroke {
    Stroke::new(1.0, white(26))
}

fn soft_shadow() -> Shadow {
    Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(90),
    }
}

/// A floating glass card (sidebar, file area, preview).
pub fn card_frame() -> Frame {
    Frame::new()
        .fill(glass_fill())
        .stroke(border())
        .corner_radius(CornerRadius::same(CARD_RADIUS))
        .inner_margin(Margin::same(10))
        .shadow(soft_shadow())
}

/// A slimmer glass strip (toolbar).
pub fn bar_frame() -> Frame {
    Frame::new()
        .fill(glass_fill())
        .stroke(border())
        .corner_radius(CornerRadius::same(CARD_RADIUS))
        .inner_margin(Margin::symmetric(10, 8))
        .shadow(soft_shadow())
}

/// Spacing around panels so the cards float over the backdrop.
pub fn panel_gap(left: i8, right: i8, top: i8, bottom: i8) -> Frame {
    Frame::NONE.inner_margin(Margin {
        left,
        right,
        top,
        bottom,
    })
}

/// Applies fonts, text sizes and widget visuals once at startup.
pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(egui::Theme::Dark);

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = Color32::from_rgba_unmultiplied(22, 28, 44, 246);
    visuals.window_stroke = Stroke::new(1.0, white(34));
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(130),
    };
    visuals.extreme_bg_color = Color32::from_rgba_unmultiplied(255, 255, 255, 14); // text edit background
    visuals.faint_bg_color = white(8);
    visuals.hyperlink_color = ACCENT_BRIGHT;
    visuals.selection.bg_fill = accent(90);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_BRIGHT);
    visuals.override_text_color = Some(TEXT);
    // A steady caret means a focused text field causes no periodic repaints: the app stays
    // completely idle (0% CPU) until the user does something.
    visuals.text_cursor.blink = false;

    let radius = CornerRadius::same(8);
    let w = &mut visuals.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, white(20));
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    for (state, fill, stroke_alpha) in [
        (&mut w.inactive, 14u8, 24u8),
        (&mut w.hovered, 28, 56),
        (&mut w.active, 44, 80),
    ] {
        state.bg_fill = white(fill);
        state.weak_bg_fill = white(fill);
        state.bg_stroke = Stroke::new(1.0, white(stroke_alpha));
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    w.noninteractive.corner_radius = radius;
    w.open.corner_radius = radius;
    w.open.bg_fill = white(30);
    w.open.weak_bg_fill = white(30);
    w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    w.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    ctx.set_visuals(visuals);

    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = true;
        for (text_style, size) in [
            (TextStyle::Heading, 18.0),
            (TextStyle::Body, 14.0),
            (TextStyle::Button, 14.0),
            (TextStyle::Small, 12.0),
            (TextStyle::Monospace, 13.0),
        ] {
            if let Some(font) = style.text_styles.get_mut(&text_style) {
                font.size = size;
            }
        }
    });
}

/// Uses Segoe UI (the Windows UI font) when present, keeping the bundled fonts as fallback
/// for symbols and scripts it doesn't cover.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    let font_dir = std::path::Path::new(&windir).join("Fonts");
    if let Ok(bytes) = std::fs::read(font_dir.join("segoeui.ttf")) {
        fonts.font_data.insert(
            "segoe-ui".to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            list.insert(0, "segoe-ui".to_owned());
        }
    }
    ctx.set_fonts(fonts);
}

/// Paints the dark backdrop with three soft coloured glows that the glass panels tint through.
pub fn paint_backdrop(painter: &Painter, screen: Rect) {
    painter.rect_filled(screen, 0.0, BACKDROP);
    let w = screen.width();
    let h = screen.height();
    let reach = w.max(h);
    glow(
        painter,
        Pos2::new(screen.left() + w * 0.12, screen.top() + h * 0.08),
        reach * 0.55,
        (46, 110, 255, 70),
    );
    glow(
        painter,
        Pos2::new(screen.left() + w * 0.92, screen.top() + h * 0.95),
        reach * 0.5,
        (124, 70, 255, 52),
    );
    glow(
        painter,
        Pos2::new(screen.left() + w * 0.62, screen.top() + h * 0.30),
        reach * 0.3,
        (30, 190, 220, 26),
    );
}

/// Radial gradient as a small triangle-fan mesh with a smooth falloff (no textures, no blur).
fn glow(painter: &Painter, center: Pos2, radius: f32, (r, g, b, a): (u8, u8, u8, u8)) {
    const SEGMENTS: usize = 40;
    // (distance fraction, alpha fraction): ease-out so the glow fades softly.
    const RINGS: [(f32, f32); 4] = [(0.0, 1.0), (0.4, 0.5), (0.72, 0.16), (1.0, 0.0)];

    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, Color32::from_rgba_unmultiplied(r, g, b, a));
    for &(dist, alpha_frac) in &RINGS[1..] {
        let color = Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * alpha_frac) as u8);
        for i in 0..SEGMENTS {
            let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(center + Vec2::angled(angle) * radius * dist, color);
        }
    }
    let seg = SEGMENTS as u32;
    // Inner fan.
    for i in 0..seg {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % seg);
    }
    // Ring-to-ring strips.
    for ring in 0..(RINGS.len() as u32 - 2) {
        let base_a = 1 + ring * seg;
        let base_b = base_a + seg;
        for i in 0..seg {
            let n = (i + 1) % seg;
            mesh.add_triangle(base_a + i, base_b + i, base_b + n);
            mesh.add_triangle(base_a + i, base_b + n, base_a + n);
        }
    }
    painter.add(Shape::mesh(mesh));
}

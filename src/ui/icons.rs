//! Vector icons drawn with the egui painter. No image assets, crisp at any DPI,
//! and one consistent stroke style across the whole app.

use egui::{
    pos2, vec2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
};

use crate::filesystem::FileKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Back,
    Forward,
    Up,
    Refresh,
    Plus,
    Close,
    ChevronRight,
    Search,
    Home,
    Desktop,
    Download,
    Documents,
    Pictures,
    Music,
    Videos,
    ThisPc,
    Drive,
    Star,
    Clock,
    Folder,
    FolderPlus,
    Grid,
    List,
    SortAsc,
    SortDesc,
    Cut,
    Copy,
    Paste,
    Rename,
    Trash,
    Eye,
    EyeOff,
    PanelRight,
    Sidebar,
}

fn arc_points(center: Pos2, radius: f32, from_deg: f32, to_deg: f32, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|i| {
            let t = from_deg + (to_deg - from_deg) * i as f32 / steps as f32;
            center + Vec2::angled(t.to_radians()) * radius
        })
        .collect()
}

fn rotate(v: Vec2, degrees: f32) -> Vec2 {
    let (s, c) = degrees.to_radians().sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}

/// Paints `icon` centred in `rect` using `color`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let origin = rect.center() - Vec2::splat(s / 2.0);
    let p = |x: f32, y: f32| pos2(origin.x + x * s, origin.y + y * s);
    let stroke = Stroke::new((s / 10.0).clamp(1.2, 2.2), color);
    let line = |points: &[Pos2]| {
        painter.add(Shape::line(points.to_vec(), stroke));
    };
    let outline = |points: &[Pos2]| {
        painter.add(Shape::closed_line(points.to_vec(), stroke));
    };
    let rounded = |x0: f32, y0: f32, x1: f32, y1: f32, r: u8| {
        painter.rect_stroke(
            Rect::from_min_max(p(x0, y0), p(x1, y1)),
            CornerRadius::same(r),
            stroke,
            StrokeKind::Middle,
        );
    };
    let r = |radius_frac: f32| (radius_frac * s).max(1.0);

    match icon {
        Icon::Back => {
            line(&[p(0.82, 0.5), p(0.2, 0.5)]);
            line(&[p(0.46, 0.24), p(0.2, 0.5), p(0.46, 0.76)]);
        }
        Icon::Forward => {
            line(&[p(0.18, 0.5), p(0.8, 0.5)]);
            line(&[p(0.54, 0.24), p(0.8, 0.5), p(0.54, 0.76)]);
        }
        Icon::Up => {
            line(&[p(0.5, 0.82), p(0.5, 0.2)]);
            line(&[p(0.24, 0.46), p(0.5, 0.2), p(0.76, 0.46)]);
        }
        Icon::Refresh => {
            let center = p(0.5, 0.52);
            let radius = 0.3 * s;
            let arc = arc_points(center, radius, 35.0, 320.0, 20);
            let end = *arc.last().unwrap_or(&center);
            painter.add(Shape::line(arc, stroke));
            // Arrow head at the end of the arc, pointing along the direction of travel.
            let tangent = vec2(-(320f32.to_radians().sin()), 320f32.to_radians().cos());
            let head = 0.2 * s;
            painter.add(Shape::line(
                vec![
                    end - rotate(tangent, 38.0) * head,
                    end,
                    end - rotate(tangent, -38.0) * head,
                ],
                stroke,
            ));
        }
        Icon::Plus => {
            line(&[p(0.5, 0.2), p(0.5, 0.8)]);
            line(&[p(0.2, 0.5), p(0.8, 0.5)]);
        }
        Icon::Close => {
            line(&[p(0.25, 0.25), p(0.75, 0.75)]);
            line(&[p(0.75, 0.25), p(0.25, 0.75)]);
        }
        Icon::ChevronRight => line(&[p(0.36, 0.2), p(0.66, 0.5), p(0.36, 0.8)]),
        Icon::Search => {
            painter.circle_stroke(p(0.43, 0.43), r(0.27), stroke);
            line(&[p(0.63, 0.63), p(0.86, 0.86)]);
        }
        Icon::Home => {
            line(&[p(0.1, 0.5), p(0.5, 0.15), p(0.9, 0.5)]);
            line(&[p(0.22, 0.44), p(0.22, 0.85), p(0.78, 0.85), p(0.78, 0.44)]);
            line(&[p(0.42, 0.85), p(0.42, 0.6), p(0.58, 0.6), p(0.58, 0.85)]);
        }
        Icon::Desktop => {
            rounded(0.1, 0.16, 0.9, 0.8, 2);
            line(&[p(0.1, 0.64), p(0.9, 0.64)]);
        }
        Icon::ThisPc => {
            rounded(0.12, 0.16, 0.88, 0.66, 2);
            line(&[p(0.5, 0.66), p(0.5, 0.82)]);
            line(&[p(0.3, 0.84), p(0.7, 0.84)]);
        }
        Icon::Download => {
            line(&[p(0.5, 0.14), p(0.5, 0.64)]);
            line(&[p(0.28, 0.44), p(0.5, 0.66), p(0.72, 0.44)]);
            line(&[p(0.18, 0.86), p(0.82, 0.86)]);
        }
        Icon::Documents => {
            outline(&[
                p(0.2, 0.1),
                p(0.58, 0.1),
                p(0.8, 0.32),
                p(0.8, 0.9),
                p(0.2, 0.9),
            ]);
            line(&[p(0.58, 0.1), p(0.58, 0.32), p(0.8, 0.32)]);
            line(&[p(0.32, 0.54), p(0.68, 0.54)]);
            line(&[p(0.32, 0.72), p(0.6, 0.72)]);
        }
        Icon::Pictures => {
            rounded(0.1, 0.18, 0.9, 0.82, 3);
            painter.circle_stroke(p(0.32, 0.38), r(0.08), stroke);
            line(&[
                p(0.12, 0.74),
                p(0.4, 0.5),
                p(0.58, 0.66),
                p(0.7, 0.56),
                p(0.88, 0.74),
            ]);
        }
        Icon::Music => {
            painter.circle_stroke(p(0.32, 0.74), r(0.13), stroke);
            line(&[p(0.45, 0.72), p(0.45, 0.16), p(0.82, 0.24), p(0.82, 0.62)]);
            painter.circle_stroke(p(0.69, 0.66), r(0.13), stroke);
        }
        Icon::Videos => {
            rounded(0.1, 0.2, 0.9, 0.8, 3);
            painter.add(Shape::convex_polygon(
                vec![p(0.42, 0.36), p(0.66, 0.5), p(0.42, 0.64)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Drive => {
            rounded(0.08, 0.34, 0.92, 0.74, 3);
            line(&[p(0.18, 0.62), p(0.5, 0.62)]);
            painter.circle_filled(p(0.76, 0.54), r(0.04), color);
        }
        Icon::Star => {
            let center = p(0.5, 0.54);
            let points: Vec<Pos2> = (0..10)
                .map(|i| {
                    let radius = if i % 2 == 0 { 0.4 * s } else { 0.17 * s };
                    center + Vec2::angled((-90.0 + i as f32 * 36.0).to_radians()) * radius
                })
                .collect();
            outline(&points);
        }
        Icon::Clock => {
            painter.circle_stroke(p(0.5, 0.5), r(0.36), stroke);
            line(&[p(0.5, 0.28), p(0.5, 0.5), p(0.66, 0.6)]);
        }
        Icon::Folder => {
            outline(&[
                p(0.08, 0.22),
                p(0.38, 0.22),
                p(0.48, 0.32),
                p(0.92, 0.32),
                p(0.92, 0.8),
                p(0.08, 0.8),
            ]);
        }
        Icon::FolderPlus => {
            outline(&[
                p(0.06, 0.2),
                p(0.34, 0.2),
                p(0.44, 0.3),
                p(0.88, 0.3),
                p(0.88, 0.78),
                p(0.06, 0.78),
            ]);
            line(&[p(0.47, 0.44), p(0.47, 0.66)]);
            line(&[p(0.36, 0.55), p(0.58, 0.55)]);
        }
        Icon::Grid => {
            for (x, y) in [(0.14, 0.14), (0.56, 0.14), (0.14, 0.56), (0.56, 0.56)] {
                rounded(x, y, x + 0.3, y + 0.3, 1);
            }
        }
        Icon::List => {
            for y in [0.24, 0.5, 0.76] {
                painter.circle_filled(p(0.16, y), r(0.035), color);
                line(&[p(0.32, y), p(0.88, y)]);
            }
        }
        Icon::SortAsc => {
            line(&[p(0.5, 0.82), p(0.5, 0.2)]);
            line(&[p(0.26, 0.44), p(0.5, 0.2), p(0.74, 0.44)]);
        }
        Icon::SortDesc => {
            line(&[p(0.5, 0.18), p(0.5, 0.8)]);
            line(&[p(0.26, 0.56), p(0.5, 0.8), p(0.74, 0.56)]);
        }
        Icon::Cut => {
            painter.circle_stroke(p(0.28, 0.76), r(0.12), stroke);
            painter.circle_stroke(p(0.72, 0.76), r(0.12), stroke);
            line(&[p(0.34, 0.66), p(0.68, 0.14)]);
            line(&[p(0.66, 0.66), p(0.32, 0.14)]);
        }
        Icon::Copy => {
            rounded(0.34, 0.3, 0.86, 0.88, 2);
            line(&[
                p(0.24, 0.7),
                p(0.14, 0.7),
                p(0.14, 0.12),
                p(0.62, 0.12),
                p(0.62, 0.22),
            ]);
        }
        Icon::Paste => {
            rounded(0.16, 0.18, 0.84, 0.9, 3);
            painter.rect_filled(
                Rect::from_min_max(p(0.34, 0.08), p(0.66, 0.28)),
                CornerRadius::same(2),
                color,
            );
            line(&[p(0.32, 0.54), p(0.68, 0.54)]);
            line(&[p(0.32, 0.72), p(0.56, 0.72)]);
        }
        Icon::Rename => {
            // Pencil.
            outline(&[
                p(0.2, 0.8),
                p(0.24, 0.6),
                p(0.66, 0.18),
                p(0.82, 0.34),
                p(0.4, 0.76),
            ]);
            line(&[p(0.58, 0.26), p(0.74, 0.42)]);
        }
        Icon::Trash => {
            line(&[p(0.14, 0.26), p(0.86, 0.26)]);
            line(&[p(0.38, 0.26), p(0.38, 0.14), p(0.62, 0.14), p(0.62, 0.26)]);
            outline(&[p(0.24, 0.26), p(0.3, 0.88), p(0.7, 0.88), p(0.76, 0.26)]);
            line(&[p(0.42, 0.42), p(0.42, 0.72)]);
            line(&[p(0.58, 0.42), p(0.58, 0.72)]);
        }
        Icon::Eye | Icon::EyeOff => {
            let upper = arc_points(p(0.5, 0.78), 0.4 * s, -145.0, -35.0, 12);
            let lower = arc_points(p(0.5, 0.22), 0.4 * s, 35.0, 145.0, 12);
            let mut eye = upper;
            eye.extend(lower);
            painter.add(Shape::closed_line(eye, stroke));
            painter.circle_stroke(p(0.5, 0.5), r(0.1), stroke);
            if icon == Icon::EyeOff {
                line(&[p(0.16, 0.86), p(0.84, 0.14)]);
            }
        }
        Icon::PanelRight => {
            rounded(0.1, 0.18, 0.9, 0.82, 3);
            line(&[p(0.62, 0.18), p(0.62, 0.82)]);
        }
        Icon::Sidebar => {
            rounded(0.1, 0.18, 0.9, 0.82, 3);
            line(&[p(0.38, 0.18), p(0.38, 0.82)]);
        }
    }
}

/// Icon for a sidebar / tab location.
pub fn for_location(location: &crate::navigation::Location) -> Icon {
    match location {
        crate::navigation::Location::Dir(_) => Icon::Folder,
        crate::navigation::Location::ThisPc => Icon::ThisPc,
        crate::navigation::Location::Favorites => Icon::Star,
        crate::navigation::Location::Recent => Icon::Clock,
    }
}

// ----------------------------------------------------------------------------
// Large filled glyphs for folders and files (grid view and list rows)

pub fn kind_color(kind: FileKind) -> Color32 {
    match kind {
        FileKind::Folder => Color32::from_rgb(250, 190, 70),
        FileKind::Image => Color32::from_rgb(52, 199, 140),
        FileKind::Text => Color32::from_rgb(124, 146, 182),
        FileKind::Code => Color32::from_rgb(70, 190, 230),
        FileKind::Document => Color32::from_rgb(238, 92, 96),
        FileKind::Audio => Color32::from_rgb(236, 104, 176),
        FileKind::Video => Color32::from_rgb(160, 112, 250),
        FileKind::Archive => Color32::from_rgb(240, 152, 52),
        FileKind::Executable => Color32::from_rgb(255, 126, 88),
        FileKind::Other => Color32::from_rgb(140, 152, 176),
    }
}

pub fn paint_folder(painter: &Painter, rect: Rect) {
    let s = rect.width().min(rect.height());
    let origin = rect.center() - Vec2::splat(s / 2.0);
    let p = |x: f32, y: f32| pos2(origin.x + x * s, origin.y + y * s);
    let radius = CornerRadius::same((s * 0.1).round().clamp(2.0, 8.0) as u8);
    let back = Color32::from_rgb(196, 132, 34);
    let front = Color32::from_rgb(250, 190, 70);
    // Back plate with tab.
    painter.rect_filled(
        Rect::from_min_max(p(0.06, 0.14), p(0.44, 0.4)),
        radius,
        back,
    );
    painter.rect_filled(
        Rect::from_min_max(p(0.06, 0.24), p(0.94, 0.84)),
        radius,
        back,
    );
    // Front plate, slightly lighter at the top edge for a glassy highlight.
    painter.rect_filled(
        Rect::from_min_max(p(0.06, 0.34), p(0.94, 0.86)),
        radius,
        front,
    );
    painter.rect_filled(
        Rect::from_min_max(p(0.06, 0.34), p(0.94, 0.4)),
        CornerRadius {
            nw: radius.nw,
            ne: radius.ne,
            sw: 0,
            se: 0,
        },
        Color32::from_rgb(255, 215, 120),
    );
}

pub fn paint_file(painter: &Painter, rect: Rect, kind: FileKind, ext: &str) {
    let s = rect.width().min(rect.height());
    let origin = rect.center() - Vec2::splat(s / 2.0);
    let p = |x: f32, y: f32| pos2(origin.x + x * s, origin.y + y * s);
    let accent = kind_color(kind);
    let page = Color32::from_rgb(228, 234, 246);
    let fold = 0.22;

    painter.add(Shape::convex_polygon(
        vec![
            p(0.2, 0.06),
            p(0.8 - fold, 0.06),
            p(0.8, 0.06 + fold),
            p(0.8, 0.94),
            p(0.2, 0.94),
        ],
        page,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![
            p(0.8 - fold, 0.06),
            p(0.8, 0.06 + fold),
            p(0.8 - fold, 0.06 + fold),
        ],
        Color32::from_rgb(176, 188, 212),
        Stroke::NONE,
    ));

    if s >= 34.0 {
        // Faint text lines and a labelled type badge.
        let line = Stroke::new((s / 28.0).max(1.0), Color32::from_rgb(180, 190, 210));
        painter.line_segment([p(0.3, 0.3), p(0.58, 0.3)], line);
        painter.line_segment([p(0.3, 0.42), p(0.7, 0.42)], line);
        let badge = Rect::from_min_max(p(0.12, 0.58), p(0.88, 0.8));
        painter.rect_filled(badge, CornerRadius::same((s * 0.05).round() as u8), accent);
        let label: String = ext.chars().take(4).collect::<String>().to_uppercase();
        if !label.is_empty() {
            painter.text(
                badge.center(),
                egui::Align2::CENTER_CENTER,
                label,
                FontId::proportional((s * 0.17).clamp(7.0, 13.0)),
                Color32::WHITE,
            );
        }
    } else {
        painter.rect_filled(
            Rect::from_min_max(p(0.2, 0.7), p(0.8, 0.94)),
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: 2,
                se: 2,
            },
            accent,
        );
    }
}

/// Folder or file glyph depending on the entry.
pub fn paint_entry(painter: &Painter, rect: Rect, entry: &crate::filesystem::Entry, alpha: f32) {
    if entry.is_dir {
        paint_folder(painter, rect);
    } else {
        paint_file(painter, rect, entry.kind(), &entry.ext);
    }
    if alpha < 1.0 {
        // Dim "cut" items: overlay with the backdrop colour.
        painter.rect_filled(
            rect.expand(1.0),
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(12, 16, 26, ((1.0 - alpha) * 170.0) as u8),
        );
    }
}

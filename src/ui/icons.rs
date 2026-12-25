//! Crisp custom vector icons and painted country flags drawn directly with `egui::Painter`.
//!
//! Avoids missing OS emoji glyphs and ensures sharp, vibrant visuals on both Windows and Linux.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::i18n::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    AppCamera,
    Heart,
    Refresh,
    FilePlus,
    Folder,
    Trash,
    Play,
    Sun,
    Moon,
    Stop,
    RenameTag,
    ResizeArrows,
    Photo,
    Video,
    Convert,
}

/// Paints a crisp 3:2 vector flag icon for the given language.
pub fn paint_flag(painter: &Painter, rect: Rect, lang: Language) {
    let r = CornerRadius::same(2);
    let w = rect.width();
    let h = rect.height();
    let x = rect.min.x;
    let y = rect.min.y;

    match lang {
        Language::Fr => {
            let sw = w / 3.0;
            painter.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(sw, h)), 0.0, Color32::from_rgb(0, 85, 164));
            painter.rect_filled(Rect::from_min_size(Pos2::new(x + sw, y), Vec2::new(sw, h)), 0.0, Color32::WHITE);
            painter.rect_filled(Rect::from_min_size(Pos2::new(x + sw * 2.0, y), Vec2::new(w - sw * 2.0, h)), 0.0, Color32::from_rgb(239, 65, 53));
        }
        Language::En => {
            // Stylized UK Union Jack (navy field + white & red cross)
            painter.rect_filled(rect, 0.0, Color32::from_rgb(1, 33, 105));
            let cx = rect.center().x;
            let cy = rect.center().y;
            painter.line_segment([rect.left_top(), rect.right_bottom()], Stroke::new(2.0, Color32::WHITE));
            painter.line_segment([rect.right_top(), rect.left_bottom()], Stroke::new(2.0, Color32::WHITE));
            painter.rect_filled(Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(w, h * 0.34)), 0.0, Color32::WHITE);
            painter.rect_filled(Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(w * 0.28, h)), 0.0, Color32::WHITE);
            painter.rect_filled(Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(w, h * 0.18)), 0.0, Color32::from_rgb(200, 16, 46));
            painter.rect_filled(Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(w * 0.16, h)), 0.0, Color32::from_rgb(200, 16, 46));
        }
        Language::Es => {
            let sh = h / 4.0;
            painter.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, sh)), 0.0, Color32::from_rgb(170, 21, 27));
            painter.rect_filled(Rect::from_min_size(Pos2::new(x, y + sh), Vec2::new(w, sh * 2.0)), 0.0, Color32::from_rgb(241, 191, 0));
            painter.rect_filled(Rect::from_min_size(Pos2::new(x, y + sh * 3.0), Vec2::new(w, h - sh * 3.0)), 0.0, Color32::from_rgb(170, 21, 27));
        }
        Language::De => {
            let sh = h / 3.0;
            painter.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, sh)), 0.0, Color32::from_rgb(20, 20, 20));
            painter.rect_filled(Rect::from_min_size(Pos2::new(x, y + sh), Vec2::new(w, sh)), 0.0, Color32::from_rgb(221, 0, 0));
            painter.rect_filled(Rect::from_min_size(Pos2::new(x, y + sh * 2.0), Vec2::new(w, h - sh * 2.0)), 0.0, Color32::from_rgb(255, 206, 0));
        }
        Language::It => {
            let sw = w / 3.0;
            painter.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(sw, h)), 0.0, Color32::from_rgb(0, 146, 70));
            painter.rect_filled(Rect::from_min_size(Pos2::new(x + sw, y), Vec2::new(sw, h)), 0.0, Color32::WHITE);
            painter.rect_filled(Rect::from_min_size(Pos2::new(x + sw * 2.0, y), Vec2::new(w - sw * 2.0, h)), 0.0, Color32::from_rgb(206, 43, 55));
        }
    }

    painter.rect_stroke(
        rect,
        r,
        Stroke::new(0.8, Color32::from_black_alpha(90)),
        StrokeKind::Outside,
    );
}

/// Paints a crisp geometric vector icon inside `rect`.
pub fn paint_icon(painter: &Painter, rect: Rect, kind: IconKind, color: Color32) {
    let c = rect.center();
    let w = rect.width();
    let h = rect.height();
    let s = Stroke::new(1.8, color);

    match kind {
        IconKind::AppCamera => {
            let bg = Color32::from_rgb(37, 99, 235);
            painter.rect_filled(rect, CornerRadius::same(6), bg);
            let body = rect.shrink2(Vec2::new(w * 0.16, h * 0.24));
            painter.rect_stroke(body, CornerRadius::same(3), Stroke::new(1.8, Color32::WHITE), StrokeKind::Inside);
            painter.circle_stroke(c, w * 0.17, Stroke::new(1.8, Color32::from_rgb(125, 211, 252)));
            painter.circle_filled(Pos2::new(body.max.x - 3.5, body.min.y + 3.5), 1.6, Color32::from_rgb(244, 114, 182));
        }
        IconKind::Heart => {
            let r = w * 0.24;
            let left_c = Pos2::new(c.x - r * 0.85, c.y - r * 0.35);
            let right_c = Pos2::new(c.x + r * 0.85, c.y - r * 0.35);
            painter.circle_filled(left_c, r, color);
            painter.circle_filled(right_c, r, color);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(left_c.x - r * 0.92, left_c.y + r * 0.3),
                    Pos2::new(right_c.x + r * 0.92, right_c.y + r * 0.3),
                    Pos2::new(c.x, c.y + h * 0.42),
                ],
                color,
                Stroke::NONE,
            ));
        }
        IconKind::Refresh => {
            let rad = w * 0.36;
            let mut pts = Vec::with_capacity(14);
            for i in 0..=12 {
                let angle = -0.4 + (i as f32 / 12.0) * std::f32::consts::PI * 1.55;
                pts.push(Pos2::new(c.x + rad * angle.cos(), c.y + rad * angle.sin()));
            }
            painter.add(egui::Shape::line(pts, s));
            // Arrow head
            let tip = Pos2::new(c.x + rad * (-0.4f32).cos(), c.y + rad * (-0.4f32).sin());
            painter.line_segment([tip, Pos2::new(tip.x - 4.5, tip.y - 1.0)], s);
            painter.line_segment([tip, Pos2::new(tip.x - 0.5, tip.y - 4.5)], s);
        }
        IconKind::FilePlus => {
            let doc = Rect::from_center_size(c, Vec2::new(w * 0.68, h * 0.82));
            painter.rect_stroke(doc, CornerRadius::same(2), s, StrokeKind::Inside);
            painter.line_segment([Pos2::new(c.x - 3.0, c.y + 1.0), Pos2::new(c.x + 3.0, c.y + 1.0)], s);
            painter.line_segment([Pos2::new(c.x, c.y - 2.0), Pos2::new(c.x, c.y + 4.0)], s);
        }
        IconKind::Folder => {
            let body = Rect::from_min_max(
                Pos2::new(rect.min.x + w * 0.1, rect.min.y + h * 0.28),
                Pos2::new(rect.max.x - w * 0.1, rect.max.y - h * 0.14),
            );
            let tab = Rect::from_min_max(
                Pos2::new(rect.min.x + w * 0.1, rect.min.y + h * 0.16),
                Pos2::new(rect.min.x + w * 0.46, rect.min.y + h * 0.32),
            );
            painter.rect_filled(tab, CornerRadius::same(2), color);
            painter.rect_stroke(body, CornerRadius::same(2), s, StrokeKind::Inside);
        }
        IconKind::Trash => {
            let top_y = rect.min.y + h * 0.26;
            painter.line_segment([Pos2::new(rect.min.x + w * 0.15, top_y), Pos2::new(rect.max.x - w * 0.15, top_y)], s);
            let bin = Rect::from_min_max(
                Pos2::new(rect.min.x + w * 0.24, top_y + 1.5),
                Pos2::new(rect.max.x - w * 0.24, rect.max.y - h * 0.14),
            );
            painter.rect_stroke(bin, CornerRadius::same(1), s, StrokeKind::Inside);
        }
        IconKind::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(rect.min.x + w * 0.26, rect.min.y + h * 0.16),
                    Pos2::new(rect.max.x - w * 0.16, c.y),
                    Pos2::new(rect.min.x + w * 0.26, rect.max.y - h * 0.16),
                ],
                color,
                Stroke::NONE,
            ));
        }
        IconKind::Sun => {
            painter.circle_filled(c, w * 0.22, color);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let p1 = Pos2::new(c.x + w * 0.30 * a.cos(), c.y + h * 0.30 * a.sin());
                let p2 = Pos2::new(c.x + w * 0.44 * a.cos(), c.y + h * 0.44 * a.sin());
                painter.line_segment([p1, p2], Stroke::new(1.6, color));
            }
        }
        IconKind::Moon => {
            painter.circle_filled(c, w * 0.34, color);
            painter.circle_filled(
                Pos2::new(c.x + w * 0.16, c.y - h * 0.12),
                w * 0.28,
                Color32::from_rgb(30, 41, 59),
            );
        }
        IconKind::Stop => {
            painter.rect_filled(rect.shrink(w * 0.24), CornerRadius::same(2), color);
        }
        IconKind::RenameTag => {
            // Stylized label/tag + pencil stroke
            let box_r = Rect::from_center_size(c, Vec2::new(w * 0.82, h * 0.56));
            painter.rect_stroke(box_r, CornerRadius::same(3), s, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(box_r.min.x + 3.5, c.y), Pos2::new(box_r.max.x - 3.5, c.y)],
                s,
            );
        }
        IconKind::ResizeArrows => {
            // Diagonal double-headed resize arrows
            let p1 = Pos2::new(rect.min.x + w * 0.18, rect.max.y - h * 0.18);
            let p2 = Pos2::new(rect.max.x - w * 0.18, rect.min.y + h * 0.18);
            painter.line_segment([p1, p2], s);
            painter.line_segment([p2, Pos2::new(p2.x - 4.5, p2.y)], s);
            painter.line_segment([p2, Pos2::new(p2.x, p2.y + 4.5)], s);
            painter.line_segment([p1, Pos2::new(p1.x + 4.5, p1.y)], s);
            painter.line_segment([p1, Pos2::new(p1.x, p1.y - 4.5)], s);
        }
        IconKind::Photo => {
            // Picture frame with mountain & sun
            let frame = Rect::from_center_size(c, Vec2::new(w * 0.86, h * 0.72));
            painter.rect_stroke(frame, CornerRadius::same(2), Stroke::new(1.5, color), StrokeKind::Inside);
            painter.circle_filled(
                Pos2::new(frame.min.x + frame.width() * 0.28, frame.min.y + frame.height() * 0.32),
                1.6,
                color,
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(frame.min.x + 2.0, frame.max.y - 2.0),
                    Pos2::new(frame.min.x + frame.width() * 0.45, frame.min.y + frame.height() * 0.48),
                    Pos2::new(frame.max.x - 2.0, frame.max.y - 2.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        IconKind::Video => {
            // Camcorder / film body + lens triangle
            let body = Rect::from_min_max(
                Pos2::new(rect.min.x + w * 0.10, rect.min.y + h * 0.22),
                Pos2::new(rect.min.x + w * 0.64, rect.max.y - h * 0.22),
            );
            painter.rect_filled(body, CornerRadius::same(2), color);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(body.max.x + 1.0, c.y),
                    Pos2::new(rect.max.x - w * 0.08, rect.min.y + h * 0.24),
                    Pos2::new(rect.max.x - w * 0.08, rect.max.y - h * 0.24),
                ],
                color,
                Stroke::NONE,
            ));
        }
        IconKind::Convert => {
            // Opposing horizontal arrows (⇄)
            let y1 = c.y - h * 0.20;
            let y2 = c.y + h * 0.20;
            let x1 = rect.min.x + w * 0.14;
            let x2 = rect.max.x - w * 0.14;
            painter.line_segment([Pos2::new(x1, y1), Pos2::new(x2, y1)], s);
            painter.line_segment([Pos2::new(x2, y1), Pos2::new(x2 - 4.0, y1 - 3.5)], s);
            painter.line_segment([Pos2::new(x2, y1), Pos2::new(x2 - 4.0, y1 + 3.5)], s);
            painter.line_segment([Pos2::new(x2, y2), Pos2::new(x1, y2)], s);
            painter.line_segment([Pos2::new(x1, y2), Pos2::new(x1 + 4.0, y2 - 3.5)], s);
            painter.line_segment([Pos2::new(x1, y2), Pos2::new(x1 + 4.0, y2 + 3.5)], s);
        }
    }
}

/// Renders a polished rounded button with a crisp vector icon and bold label.
pub fn icon_button(
    ui: &mut Ui,
    icon: IconKind,
    label: &str,
    fill: Color32,
    text_color: Color32,
    enabled: bool,
) -> Response {
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_string(), font_id, text_color);
    let icon_size = 15.0;
    let pad_x = 11.0;
    let gap = if label.is_empty() { 0.0 } else { 7.0 };
    let desired_size = Vec2::new(
        pad_x * 2.0 + icon_size + gap + galley.size().x,
        30.0,
    );

    let (rect, response) = ui.allocate_exact_size(
        desired_size,
        if enabled { Sense::click() } else { Sense::hover() },
    );

    if ui.is_rect_visible(rect) {
        let bg = if !enabled {
            fill.gamma_multiply(0.45)
        } else if response.is_pointer_button_down_on() {
            fill.gamma_multiply(0.82)
        } else if response.hovered() {
            fill.gamma_multiply(1.12)
        } else {
            fill
        };

        let fg = if enabled {
            text_color
        } else {
            text_color.gamma_multiply(0.6)
        };

        ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.min.x + pad_x + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        );
        paint_icon(ui.painter(), icon_rect, icon, fg);

        if !label.is_empty() {
            let text_pos = Pos2::new(
                icon_rect.max.x + gap,
                rect.center().y - galley.size().y * 0.5,
            );
            ui.painter().galley(text_pos, galley, fg);
        }
    }

    response
}

/// Draws a small rounded pill badge (e.g., `IMG`, `VID`, `EXIF`, `Collision`).
pub fn pill_badge(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) {
    let font_id = egui::FontId::proportional(11.5);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font_id, fg);
    let size = Vec2::new(galley.size().x + 12.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
        let pos = Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(pos, galley, fg);
    }
}

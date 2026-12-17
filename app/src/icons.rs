use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    FolderOpen,
    Save,
    Undo,
    Redo,
    Sun,
    Moon,
    Monitor,
    Leaf,
    Minimize,
    Maximize,
    Close,
    ChevronDown,
    ChevronUp,
    Search,
    Replace,
    Bold,
    Italic,
    Strike,
    CodeTag,
    Superscript,
    Subscript,
    Bullets,
    Numbering,
    IndentDecrease,
    IndentIncrease,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignJustify,
    Quote,
    Link,
    Image,
    Table,
    Workflow,
    Sigma,
    CodeBlock,
    Minus,
    FileText,
    FileCode,
    Columns,
    Eye,
    Rows,
    Settings,
    PanelRight,
    Sync,
    Diff,
    Download,
    Printer,
    ZoomIn,
    ZoomOut,
    FilePlus,
    Plus,
    Info,
    Book,
    Table2,
    ArrowUpLine,
    ArrowDownLine,
    ArrowLeftLine,
    ArrowRightLine,
    Trash,
    Sliders,
    ArrowUp,
    ArrowDown,
    Cursor,
    Check,
    Pencil,
    More,
    Menu,
    Sparkle,
}

fn p(center: Pos2, size: f32, x: f32, y: f32) -> Pos2 {
    pos2(center.x + x * size, center.y + y * size)
}

/// Lucide authors every glyph on a 24×24 grid with the ink filling 20 of those
/// units. Mapping that grid onto the icon box keeps our strokes on exactly the
/// same optical size as the Electron build, instead of the ad-hoc ±0.3 ranges
/// that made the hand-drawn icons read heavy and slightly off-centre.
fn lp(x: f32, y: f32) -> (f32, f32) {
    ((x - 12.0) / 24.0, (y - 12.0) / 24.0)
}

fn lucide_path(painter: &Painter, center: Pos2, size: f32, pts: &[(f32, f32)], stroke: Stroke) {
    let mapped: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| lp(x, y)).collect();
    stroke_path(painter, center, size, &mapped, stroke);
}

/// Samples a circular arc on the 24×24 grid, angles in radians.
fn arc_points(cx: f32, cy: f32, r: f32, a0: f32, a1: f32, steps: usize) -> Vec<(f32, f32)> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = a0 + (a1 - a0) * t;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

fn stroke_path(painter: &Painter, center: Pos2, size: f32, pts: &[(f32, f32)], stroke: Stroke) {
    for pair in pts.windows(2) {
        painter.line_segment(
            [
                p(center, size, pair[0].0, pair[0].1),
                p(center, size, pair[1].0, pair[1].1),
            ],
            stroke,
        );
    }
}

fn cubic(
    painter: &Painter,
    center: Pos2,
    size: f32,
    from: (f32, f32),
    c1: (f32, f32),
    c2: (f32, f32),
    to: (f32, f32),
    stroke: Stroke,
) {
    let mut previous = p(center, size, from.0, from.1);
    for i in 1..=18 {
        let t = i as f32 / 18.0;
        let u = 1.0 - t;
        let x =
            u * u * u * from.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * to.0;
        let y =
            u * u * u * from.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * to.1;
        let next = p(center, size, x, y);
        painter.line_segment([previous, next], stroke);
        previous = next;
    }
}

pub fn paint_icon(
    painter: &Painter,
    center: Pos2,
    size: f32,
    icon: Icon,
    color: Color32,
    width: f32,
) {
    let s = size;
    let st = Stroke::new(width, color);
    let thin = Stroke::new(width.max(1.0) * 0.9, color);
    match icon {
        Icon::FolderOpen => {
            // Lucide "folder-open": back sheet with its tab, then the raised
            // front sheet whose top edge runs to the right rim.
            lucide_path(
                painter,
                center,
                s,
                &[
                    (6.0, 14.0),
                    (6.9, 12.2),
                    (7.8, 11.1),
                    (8.8, 10.3),
                    (9.7, 10.0),
                    (20.0, 10.0),
                    (20.8, 10.4),
                    (21.4, 11.1),
                    (21.8, 11.9),
                    (21.9, 12.5),
                    (21.4, 14.8),
                    (20.9, 17.1),
                    (20.4, 18.4),
                    (19.8, 19.5),
                    (18.9, 20.0),
                    (18.0, 20.0),
                    (4.2, 20.0),
                    (3.4, 19.7),
                    (2.8, 19.2),
                    (2.3, 18.6),
                    (2.1, 18.0),
                    (2.0, 17.0),
                    (2.0, 5.0),
                    (2.1, 4.3),
                    (2.4, 3.6),
                    (3.0, 3.1),
                    (3.7, 2.9),
                    (4.6, 3.0),
                    (7.9, 3.0),
                    (8.6, 3.2),
                    (9.2, 3.6),
                    (9.7, 4.1),
                    (10.4, 5.2),
                    (10.9, 5.7),
                    (11.5, 6.0),
                    (12.2, 6.0),
                    (18.0, 6.0),
                    (18.7, 6.2),
                    (19.4, 6.7),
                    (19.9, 7.3),
                    (20.0, 8.0),
                    (20.0, 10.0),
                ],
                st,
            );
        }
        Icon::Save => {
            // Lucide "save": square body with a clipped top-right corner, the
            // label slot along the top edge and the storage well at the bottom.
            lucide_path(
                painter,
                center,
                s,
                &[
                    (5.0, 3.0),
                    (15.2, 3.0),
                    (16.0, 3.3),
                    (16.6, 3.9),
                    (17.1, 4.5),
                    (20.5, 7.9),
                    (20.9, 8.5),
                    (21.0, 9.1),
                    (21.0, 9.6),
                    (21.0, 19.0),
                    (20.8, 19.8),
                    (20.4, 20.5),
                    (19.7, 20.9),
                    (19.0, 21.0),
                    (5.0, 21.0),
                    (4.2, 20.8),
                    (3.5, 20.4),
                    (3.1, 19.7),
                    (3.0, 19.0),
                    (3.0, 5.0),
                    (3.1, 4.2),
                    (3.5, 3.5),
                    (4.2, 3.1),
                    (5.0, 3.0),
                ],
                st,
            );
            lucide_path(
                painter,
                center,
                s,
                &[
                    (7.0, 21.0),
                    (7.0, 14.0),
                    (7.1, 13.4),
                    (7.5, 13.0),
                    (8.0, 13.0),
                    (16.0, 13.0),
                    (16.6, 13.1),
                    (17.0, 13.5),
                    (17.0, 14.0),
                    (17.0, 21.0),
                ],
                st,
            );
            lucide_path(
                painter,
                center,
                s,
                &[
                    (7.0, 3.0),
                    (7.0, 6.8),
                    (7.2, 7.6),
                    (7.9, 8.0),
                    (15.0, 8.0),
                ],
                st,
            );
        }
        Icon::Undo | Icon::Redo => {
            // Lucide "undo-2"/"redo-2": arrow head on the left, then a half
            // circle sweeping round to the tail.
            let undo = icon == Icon::Undo;
            let mx = |x: f32| if undo { x } else { 24.0 - x };
            let tip = lp(mx(4.0), 9.0);
            stroke_path(
                painter,
                center,
                s,
                &[lp(mx(9.0), 14.0), tip, lp(mx(9.0), 4.0)],
                st,
            );
            let head = lp(mx(14.5), 9.0);
            stroke_path(painter, center, s, &[tip, head], st);
            let tail = lp(mx(14.5), 20.0);
            cubic(
                painter,
                center,
                s,
                head,
                lp(mx(20.2), 9.3),
                lp(mx(20.2), 19.7),
                tail,
                st,
            );
            stroke_path(painter, center, s, &[tail, lp(mx(11.0), 20.0)], st);
        }
        Icon::Sun => {
            painter.circle_stroke(center, s * 0.167, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let from = pos2(center.x + a.cos() * s * 0.334, center.y + a.sin() * s * 0.334);
                let to = pos2(center.x + a.cos() * s * 0.417, center.y + a.sin() * s * 0.417);
                painter.line_segment([from, to], st);
            }
        }
        Icon::Moon => {
            // Crescent: outer edge is a 6 unit arc, inner edge a shallower 3.3
            // unit arc through the same tips, then centred and scaled onto the
            // 24 grid so it sits in its box like the Lucide original.
            let mut pts = arc_points(
                16.23,
                7.77,
                6.375,
                228.4f32.to_radians(),
                41.6f32.to_radians(),
                26,
            );
            pts.extend(arc_points(
                19.67,
                4.33,
                7.79,
                80.2f32.to_radians(),
                189.8f32.to_radians(),
                22,
            ));
            let pts: Vec<(f32, f32)> = pts
                .iter()
                .map(|&(x, y)| (12.0 + (x - 15.45) * 1.45, 12.0 + (y - 7.65) * 1.45))
                .collect();
            lucide_path(painter, center, s, &pts, st);
        }
        Icon::Monitor => {
            // Lucide "monitor": 20×14 screen on the 24 grid plus the stand.
            let r = Rect::from_min_max(
                p(center, s, lp(2.0, 3.0).0, lp(2.0, 3.0).1),
                p(center, s, lp(22.0, 17.0).0, lp(22.0, 17.0).1),
            );
            painter.rect_stroke(r, s * 0.083, st);
            lucide_path(painter, center, s, &[(8.0, 21.0), (16.0, 21.0)], st);
            lucide_path(painter, center, s, &[(12.0, 17.0), (12.0, 21.0)], st);
        }
        Icon::Leaf => {
            let pts: Vec<Pos2> = (0..12)
                .map(|i| {
                    let t = i as f32 / 11.0;
                    let x = -0.30 + 0.60 * t;
                    let y = -0.26 + (t * std::f32::consts::PI).sin() * 0.22 + t * 0.10;
                    p(center, s, x, y)
                })
                .collect();
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            painter.line_segment([p(center, s, -0.28, 0.26), p(center, s, 0.20, -0.18)], thin);
        }
        Icon::Minimize => {
            lucide_path(painter, center, s, &[(5.0, 12.0), (19.0, 12.0)], st);
        }
        Icon::Maximize => {
            // Lucide "square": 18 units wide with a 2 unit radius.
            let r = Rect::from_min_max(
                p(center, s, lp(3.0, 3.0).0, lp(3.0, 3.0).1),
                p(center, s, lp(21.0, 21.0).0, lp(21.0, 21.0).1),
            );
            painter.rect_stroke(r, s * 0.083, st);
        }
        Icon::Close => {
            lucide_path(painter, center, s, &[(18.0, 6.0), (6.0, 18.0)], st);
            lucide_path(painter, center, s, &[(6.0, 6.0), (18.0, 18.0)], st);
        }
        Icon::ChevronDown => {
            lucide_path(
                painter,
                center,
                s,
                &[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)],
                st,
            );
        }
        Icon::ChevronUp => {
            lucide_path(
                painter,
                center,
                s,
                &[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)],
                st,
            );
        }
        Icon::Search => {
            painter.circle_stroke(pos2(center.x - s * 0.07, center.y - s * 0.07), s * 0.20, st);
            painter.line_segment([p(center, s, 0.09, 0.09), p(center, s, 0.30, 0.30)], st);
        }
        Icon::Replace => {
            // Lucide "replace": rounded ring top-right, arrow down-left, square bottom-left.
            let k = 0.046;
            cubic(
                painter,
                center,
                s,
                (0.0833, -0.3333),
                (0.0833, -0.3333 - k),
                (0.1667 - k, -0.4167),
                (0.1667, -0.4167),
                st,
            );
            cubic(
                painter,
                center,
                s,
                (0.1667, -0.0833),
                (0.1667 - k, -0.0833),
                (0.0833, -0.1667 + k),
                (0.0833, -0.1667),
                st,
            );
            cubic(
                painter,
                center,
                s,
                (0.3333, -0.4167),
                (0.3333 + k, -0.4167),
                (0.4167, -0.3333 - k),
                (0.4167, -0.3333),
                st,
            );
            cubic(
                painter,
                center,
                s,
                (0.4167, -0.3333),
                (0.4167, -0.3333 + k),
                (0.3333 + k, -0.0833),
                (0.3333, -0.0833),
                st,
            );
            stroke_path(
                painter,
                center,
                s,
                &[(-0.375, -0.2083), (-0.25, -0.0833), (-0.125, -0.2083)],
                st,
            );
            stroke_path(
                painter,
                center,
                s,
                &[(-0.25, -0.0833), (-0.25, -0.2917)],
                st,
            );
            cubic(
                painter,
                center,
                s,
                (-0.25, -0.2917),
                (-0.25, -0.2917 - 0.069),
                (-0.125 - 0.069, -0.4167),
                (-0.125, -0.4167),
                st,
            );
            stroke_path(
                painter,
                center,
                s,
                &[(-0.125, -0.4167), (-0.0833, -0.4167)],
                st,
            );
            painter.rect_stroke(
                Rect::from_min_max(p(center, s, -0.4167, 0.0833), p(center, s, -0.0833, 0.4167)),
                s * 0.0833,
                st,
            );
        }
        Icon::Bold => {
            // Lucide "bold": stem + two right-bulging bowls, drawn as strokes.
            let k = 0.092;
            stroke_path(painter, center, s, &[(-0.25, 0.0), (0.125, 0.0)], st);
            cubic(
                painter,
                center,
                s,
                (0.125, 0.0),
                (0.125 + k, 0.0),
                (0.125 + k, 0.3333),
                (0.125, 0.3333),
                st,
            );
            stroke_path(
                painter,
                center,
                s,
                &[(0.125, 0.3333), (-0.2083, 0.3333)],
                st,
            );
            stroke_path(
                painter,
                center,
                s,
                &[(-0.2083, 0.3333), (-0.25, 0.2917)],
                st,
            );
            stroke_path(painter, center, s, &[(-0.25, 0.2917), (-0.25, -0.2917)], st);
            stroke_path(
                painter,
                center,
                s,
                &[(-0.25, -0.2917), (-0.2083, -0.3333)],
                st,
            );
            stroke_path(
                painter,
                center,
                s,
                &[(-0.2083, -0.3333), (0.0833, -0.3333)],
                st,
            );
            cubic(
                painter,
                center,
                s,
                (0.0833, -0.3333),
                (0.0833 + k, -0.3333),
                (0.0833 + k, 0.0),
                (0.0833, 0.0),
                st,
            );
        }
        Icon::Italic => {
            painter.line_segment([p(center, s, 0.29, -0.33), p(center, s, -0.08, -0.33)], st);
            painter.line_segment([p(center, s, 0.08, 0.33), p(center, s, -0.29, 0.33)], st);
            painter.line_segment([p(center, s, 0.13, -0.33), p(center, s, -0.13, 0.33)], st);
        }
        Icon::Strike => {
            let font = egui::FontId::new(s * 0.82, egui::FontFamily::Name("doc".into()));
            painter.text(center, egui::Align2::CENTER_CENTER, "S", font, color);
            painter.line_segment([p(center, s, -0.24, 0.05), p(center, s, 0.24, 0.05)], thin);
        }
        Icon::CodeTag => {
            stroke_path(
                painter,
                center,
                s,
                &[(0.25, 0.1667), (0.4167, 0.0), (0.25, -0.1667)],
                st,
            );
            stroke_path(
                painter,
                center,
                s,
                &[(-0.25, -0.1667), (-0.4167, 0.0), (-0.25, 0.1667)],
                st,
            );
            painter.line_segment(
                [p(center, s, 0.1042, -0.3333), p(center, s, -0.125, 0.3333)],
                thin,
            );
        }
        Icon::Superscript | Icon::Subscript => {
            let base_y = if icon == Icon::Superscript {
                0.14
            } else {
                -0.08
            };
            let small = egui::FontId::new(s * 0.46, egui::FontFamily::Name("doc".into()));
            let big = egui::FontId::new(s * 0.54, egui::FontFamily::Name("doc".into()));
            painter.text(
                p(center, s, -0.12, base_y),
                egui::Align2::CENTER_CENTER,
                "x",
                big,
                color,
            );
            painter.text(
                p(
                    center,
                    s,
                    0.18,
                    if icon == Icon::Superscript {
                        -0.20
                    } else {
                        0.20
                    },
                ),
                egui::Align2::CENTER_CENTER,
                "2",
                small,
                color,
            );
        }
        Icon::Bullets => {
            for i in 0..3 {
                let y = -0.25 + i as f32 * 0.25;
                painter.circle_filled(p(center, s, -0.36, y), s * 0.05, color);
                painter.line_segment([p(center, s, -0.16, y), p(center, s, 0.375, y)], st);
            }
        }
        Icon::Numbering => {
            let font = egui::FontId::new(s * 0.30, egui::FontFamily::Proportional);
            for (i, label) in ["1", "2", "3"].iter().enumerate() {
                let y = -0.25 + i as f32 * 0.25;
                painter.text(
                    p(center, s, -0.30, y),
                    egui::Align2::CENTER_CENTER,
                    label,
                    font.clone(),
                    color,
                );
                painter.line_segment([p(center, s, -0.14, y), p(center, s, 0.375, y)], st);
            }
        }
        Icon::IndentDecrease | Icon::IndentIncrease => {
            for y in [-0.25, 0.0, 0.25] {
                painter.line_segment([p(center, s, -0.0417, y), p(center, s, 0.375, y)], st);
            }
            if icon == Icon::IndentDecrease {
                stroke_path(
                    painter,
                    center,
                    s,
                    &[(-0.2083, -0.1667), (-0.375, 0.0), (-0.2083, 0.1667)],
                    st,
                );
            } else {
                stroke_path(
                    painter,
                    center,
                    s,
                    &[(-0.375, -0.1667), (-0.2083, 0.0), (-0.375, 0.1667)],
                    st,
                );
            }
        }
        Icon::AlignLeft => {
            for (y, right) in [(-0.25, 0.375), (0.0, 0.125), (0.25, 0.2083)] {
                painter.line_segment([p(center, s, -0.375, y), p(center, s, right, y)], st);
            }
        }
        Icon::AlignCenter => {
            for (y, half) in [(-0.25, 0.375), (0.0, 0.2083), (0.25, 0.2917)] {
                painter.line_segment([p(center, s, -half, y), p(center, s, half, y)], st);
            }
        }
        Icon::AlignRight => {
            for (y, left) in [(-0.25, -0.375), (0.0, -0.125), (0.25, -0.2083)] {
                painter.line_segment([p(center, s, left, y), p(center, s, 0.375, y)], st);
            }
        }
        Icon::AlignJustify => {
            for y in [-0.25, 0.0, 0.25] {
                painter.line_segment([p(center, s, -0.375, y), p(center, s, 0.375, y)], st);
            }
        }
        Icon::Quote => {
            let font = egui::FontId::new(s * 0.98, egui::FontFamily::Name("doc_bold".into()));
            painter.text(
                p(center, s, -0.02, 0.04),
                egui::Align2::CENTER_CENTER,
                "\u{201d}",
                font,
                color,
            );
        }
        Icon::Link => {
            let c1 = pos2(center.x - s * 0.13, center.y - s * 0.10);
            let c2 = pos2(center.x + s * 0.13, center.y + s * 0.10);
            painter.circle_stroke(c1, s * 0.16, st);
            painter.circle_stroke(c2, s * 0.16, st);
            painter.line_segment([p(center, s, -0.12, -0.04), p(center, s, 0.12, 0.04)], st);
        }
        Icon::Image => {
            let r = Rect::from_center_size(center, vec2(s * 0.64, s * 0.52));
            painter.rect_stroke(r, 2.0, st);
            painter.circle_filled(
                pos2(r.left() + s * 0.14, r.top() + s * 0.13),
                s * 0.045,
                color,
            );
            painter.line_segment(
                [
                    pos2(r.left() + s * 0.04, r.bottom() - s * 0.05),
                    pos2(r.center().x, r.center().y),
                ],
                st,
            );
            painter.line_segment(
                [
                    pos2(r.center().x, r.center().y),
                    pos2(r.right() - s * 0.04, r.bottom() - s * 0.05),
                ],
                st,
            );
        }
        Icon::Table | Icon::Table2 => {
            let w = if icon == Icon::Table { 0.66 } else { 0.62 };
            let r = Rect::from_center_size(center, vec2(s * w, s * w));
            painter.rect_stroke(r, 1.0, st);
            for i in 1..3 {
                let x = r.left() + r.width() * i as f32 / 3.0;
                painter.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], thin);
            }
            let y = r.top() + r.height() / 3.0;
            painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], thin);
        }
        Icon::Workflow => {
            painter.rect_stroke(
                Rect::from_center_size(
                    pos2(center.x - s * 0.18, center.y - s * 0.16),
                    vec2(s * 0.24, s * 0.20),
                ),
                1.0,
                st,
            );
            painter.rect_stroke(
                Rect::from_center_size(
                    pos2(center.x + s * 0.18, center.y + s * 0.16),
                    vec2(s * 0.24, s * 0.20),
                ),
                1.0,
                st,
            );
            painter.line_segment([p(center, s, -0.06, -0.05), p(center, s, 0.06, 0.06)], st);
            painter.line_segment([p(center, s, 0.02, 0.06), p(center, s, 0.06, 0.06)], st);
            painter.line_segment([p(center, s, 0.06, 0.06), p(center, s, 0.06, 0.02)], st);
        }
        Icon::Sigma => {
            let font = egui::FontId::new(s * 0.82, egui::FontFamily::Name("doc".into()));
            painter.text(center, egui::Align2::CENTER_CENTER, "\u{03a3}", font, color);
        }
        Icon::CodeBlock => {
            let r = Rect::from_center_size(center, vec2(s * 0.66, s * 0.58));
            painter.rect_stroke(r, 2.0, thin);
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                "</>",
                egui::FontId::monospace(s * 0.30),
                color,
            );
        }
        Icon::Minus => {
            lucide_path(painter, center, s, &[(5.0, 12.0), (19.0, 12.0)], st);
        }
        Icon::FileText | Icon::FileCode | Icon::FilePlus => {
            // Lucide "file-text": 16×20 page with the folded top-right corner and
            // three rules; the page box is what made the old 0.44×0.56 page read
            // too small next to the tab titles.
            let r = Rect::from_min_max(
                p(center, s, lp(4.0, 2.0).0, lp(4.0, 2.0).1),
                p(center, s, lp(20.0, 22.0).0, lp(20.0, 22.0).1),
            );
            painter.rect_stroke(r, s * 0.083, st);
            lucide_path(
                painter,
                center,
                s,
                &[(14.0, 2.0), (14.0, 6.9), (14.5, 7.4), (14.6, 7.6), (20.0, 7.6)],
                st,
            );
            if icon == Icon::FilePlus {
                lucide_path(painter, center, s, &[(12.0, 10.0), (12.0, 16.0)], thin);
                lucide_path(painter, center, s, &[(9.0, 13.0), (15.0, 13.0)], thin);
            } else if icon == Icon::FileCode {
                lucide_path(painter, center, s, &[(10.5, 10.8), (7.5, 14.0), (10.5, 17.2)], thin);
                lucide_path(painter, center, s, &[(13.5, 10.8), (16.5, 14.0), (13.5, 17.2)], thin);
            } else {
                lucide_path(painter, center, s, &[(10.0, 10.0), (8.0, 10.0)], thin);
                lucide_path(painter, center, s, &[(16.0, 14.0), (8.0, 14.0)], thin);
                lucide_path(painter, center, s, &[(16.0, 17.5), (8.0, 17.5)], thin);
            }
        }
        Icon::Columns => {
            let r = Rect::from_center_size(center, vec2(s * 0.58, s * 0.56));
            painter.rect_stroke(r, 1.0, st);
            let x = r.center().x;
            painter.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], st);
        }
        Icon::Eye => {
            let pts: Vec<Pos2> = (-10..=10)
                .map(|i| {
                    let t = i as f32 / 10.0;
                    let x = t * 0.34;
                    let y = -(1.0 - t * t) * 0.20;
                    pos2(center.x + x * s, center.y + y * s)
                })
                .collect();
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
                painter.line_segment(
                    [
                        pos2(
                            center.x + (w[0].x - center.x),
                            center.y - (w[0].y - center.y),
                        ),
                        pos2(
                            center.x + (w[1].x - center.x),
                            center.y - (w[1].y - center.y),
                        ),
                    ],
                    st,
                );
            }
            painter.circle_filled(center, s * 0.09, color);
        }
        Icon::Rows => {
            let r = Rect::from_center_size(center, vec2(s * 0.62, s * 0.58));
            painter.rect_stroke(r, 1.0, st);
            painter.line_segment(
                [
                    pos2(r.left(), r.top() + r.height() / 3.0),
                    pos2(r.right(), r.top() + r.height() / 3.0),
                ],
                thin,
            );
            painter.line_segment(
                [
                    pos2(r.left(), r.top() + r.height() * 2.0 / 3.0),
                    pos2(r.right(), r.top() + r.height() * 2.0 / 3.0),
                ],
                thin,
            );
        }
        Icon::Settings => {
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let from = pos2(center.x + a.cos() * s * 0.24, center.y + a.sin() * s * 0.24);
                let to = pos2(center.x + a.cos() * s * 0.34, center.y + a.sin() * s * 0.34);
                painter.line_segment([from, to], st);
            }
            painter.circle_stroke(center, s * 0.20, st);
            painter.circle_stroke(center, s * 0.07, st);
        }
        Icon::PanelRight => {
            let r = Rect::from_center_size(center, vec2(s * 0.62, s * 0.54));
            painter.rect_stroke(r, 1.5, st);
            painter.line_segment(
                [
                    pos2(r.right() - r.width() * 0.38, r.top()),
                    pos2(r.right() - r.width() * 0.38, r.bottom()),
                ],
                st,
            );
        }
        Icon::Sync => {
            let r = s * 0.24;
            let c1 = pos2(center.x - s * 0.10, center.y + s * 0.10);
            let c2 = pos2(center.x + s * 0.10, center.y - s * 0.10);
            painter.circle_stroke(c1, r, st);
            painter.circle_stroke(c2, r, st);
            painter.line_segment([p(center, s, 0.10, -0.26), p(center, s, 0.24, -0.10)], st);
            painter.line_segment([p(center, s, -0.10, 0.26), p(center, s, -0.24, 0.10)], st);
        }
        Icon::Diff => {
            painter.line_segment([p(center, s, -0.30, -0.20), p(center, s, 0.30, -0.20)], st);
            painter.line_segment([p(center, s, -0.30, 0.20), p(center, s, 0.30, 0.20)], st);
            painter.circle_filled(p(center, s, -0.18, -0.20), s * 0.05, color);
            painter.circle_filled(p(center, s, 0.16, 0.20), s * 0.05, color);
        }
        Icon::Download => {
            painter.line_segment([p(center, s, 0.0, -0.28), p(center, s, 0.0, 0.14)], st);
            painter.line_segment([p(center, s, -0.16, 0.0), p(center, s, 0.0, 0.16)], st);
            painter.line_segment([p(center, s, 0.16, 0.0), p(center, s, 0.0, 0.16)], st);
            painter.line_segment([p(center, s, -0.26, 0.28), p(center, s, 0.26, 0.28)], st);
        }
        Icon::Printer => {
            let body = Rect::from_center_size(
                pos2(center.x, center.y + s * 0.02),
                vec2(s * 0.60, s * 0.34),
            );
            painter.rect_stroke(body, 1.5, st);
            let paper = Rect::from_center_size(
                pos2(center.x, center.y - s * 0.18),
                vec2(s * 0.36, s * 0.30),
            );
            painter.rect_stroke(paper, 1.0, st);
            painter.line_segment([p(center, s, -0.20, 0.32), p(center, s, 0.20, 0.32)], thin);
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            painter.circle_stroke(pos2(center.x - s * 0.05, center.y - s * 0.05), s * 0.20, st);
            painter.line_segment([p(center, s, 0.10, 0.10), p(center, s, 0.30, 0.30)], st);
            painter.line_segment(
                [p(center, s, -0.17, -0.05), p(center, s, 0.07, -0.05)],
                thin,
            );
            if icon == Icon::ZoomIn {
                painter.line_segment(
                    [p(center, s, -0.05, -0.17), p(center, s, -0.05, 0.07)],
                    thin,
                );
            }
        }
        Icon::Plus => {
            lucide_path(painter, center, s, &[(12.0, 5.0), (12.0, 19.0)], st);
            lucide_path(painter, center, s, &[(5.0, 12.0), (19.0, 12.0)], st);
        }
        Icon::Info => {
            painter.circle_stroke(center, s * 0.30, st);
            painter.circle_filled(p(center, s, 0.0, -0.15), s * 0.045, color);
            painter.line_segment([p(center, s, 0.0, -0.04), p(center, s, 0.0, 0.16)], st);
        }
        Icon::Book => {
            let r = Rect::from_center_size(center, vec2(s * 0.56, s * 0.48));
            painter.rect_stroke(r, 1.5, st);
            painter.line_segment(
                [pos2(r.center().x, r.top()), pos2(r.center().x, r.bottom())],
                st,
            );
            painter.line_segment(
                [
                    pos2(r.left() + s * 0.06, r.top() + s * 0.10),
                    pos2(r.center().x - s * 0.04, r.top() + s * 0.10),
                ],
                thin,
            );
            painter.line_segment(
                [
                    pos2(r.center().x + s * 0.04, r.top() + s * 0.10),
                    pos2(r.right() - s * 0.06, r.top() + s * 0.10),
                ],
                thin,
            );
        }
        Icon::ArrowUpLine => {
            painter.line_segment([p(center, s, -0.28, -0.24), p(center, s, 0.28, -0.24)], st);
            painter.line_segment([p(center, s, 0.0, 0.24), p(center, s, 0.0, -0.10)], st);
            painter.line_segment([p(center, s, -0.12, 0.02), p(center, s, 0.0, -0.12)], st);
            painter.line_segment([p(center, s, 0.12, 0.02), p(center, s, 0.0, -0.12)], st);
        }
        Icon::ArrowDownLine => {
            painter.line_segment([p(center, s, -0.28, 0.24), p(center, s, 0.28, 0.24)], st);
            painter.line_segment([p(center, s, 0.0, -0.24), p(center, s, 0.0, 0.10)], st);
            painter.line_segment([p(center, s, -0.12, -0.02), p(center, s, 0.0, 0.12)], st);
            painter.line_segment([p(center, s, 0.12, -0.02), p(center, s, 0.0, 0.12)], st);
        }
        Icon::ArrowLeftLine => {
            painter.line_segment([p(center, s, -0.24, -0.28), p(center, s, -0.24, 0.28)], st);
            painter.line_segment([p(center, s, 0.24, 0.0), p(center, s, -0.10, 0.0)], st);
            painter.line_segment([p(center, s, 0.02, -0.12), p(center, s, -0.12, 0.0)], st);
            painter.line_segment([p(center, s, 0.02, 0.12), p(center, s, -0.12, 0.0)], st);
        }
        Icon::ArrowRightLine => {
            painter.line_segment([p(center, s, 0.24, -0.28), p(center, s, 0.24, 0.28)], st);
            painter.line_segment([p(center, s, -0.24, 0.0), p(center, s, 0.10, 0.0)], st);
            painter.line_segment([p(center, s, -0.02, -0.12), p(center, s, 0.12, 0.0)], st);
            painter.line_segment([p(center, s, -0.02, 0.12), p(center, s, 0.12, 0.0)], st);
        }
        Icon::Trash => {
            painter.line_segment([p(center, s, -0.24, -0.16), p(center, s, 0.24, -0.16)], st);
            painter.line_segment([p(center, s, -0.14, -0.16), p(center, s, -0.14, -0.26)], st);
            painter.line_segment([p(center, s, 0.14, -0.16), p(center, s, 0.14, -0.26)], st);
            painter.line_segment([p(center, s, -0.14, -0.26), p(center, s, 0.14, -0.26)], st);
            painter.line_segment([p(center, s, -0.18, -0.10), p(center, s, -0.13, 0.26)], st);
            painter.line_segment([p(center, s, 0.18, -0.10), p(center, s, 0.13, 0.26)], st);
            painter.line_segment([p(center, s, -0.13, 0.26), p(center, s, 0.13, 0.26)], st);
        }
        Icon::Sliders => {
            painter.line_segment([p(center, s, -0.30, -0.14), p(center, s, 0.30, -0.14)], st);
            painter.circle_filled(p(center, s, -0.08, -0.14), s * 0.06, color);
            painter.line_segment([p(center, s, -0.30, 0.12), p(center, s, 0.30, 0.12)], st);
            painter.circle_filled(p(center, s, 0.12, 0.12), s * 0.06, color);
        }
        Icon::ArrowUp => {
            painter.line_segment([p(center, s, 0.0, 0.28), p(center, s, 0.0, -0.26)], st);
            painter.line_segment([p(center, s, -0.14, -0.10), p(center, s, 0.0, -0.26)], st);
            painter.line_segment([p(center, s, 0.14, -0.10), p(center, s, 0.0, -0.26)], st);
        }
        Icon::ArrowDown => {
            painter.line_segment([p(center, s, 0.0, -0.28), p(center, s, 0.0, 0.26)], st);
            painter.line_segment([p(center, s, -0.14, 0.10), p(center, s, 0.0, 0.26)], st);
            painter.line_segment([p(center, s, 0.14, 0.10), p(center, s, 0.0, 0.26)], st);
        }
        Icon::Cursor => {
            let pts = [(0.0, -0.28), (0.22, 0.22), (0.02, 0.10), (-0.04, 0.30)];
            let points: Vec<Pos2> = pts.iter().map(|(x, y)| p(center, s, *x, *y)).collect();
            painter.add(Shape::convex_polygon(
                points,
                Color32::TRANSPARENT,
                Stroke::new(width * 1.2, color),
            ));
        }
        Icon::Check => {
            painter.line_segment([p(center, s, -0.24, 0.02), p(center, s, -0.06, 0.22)], st);
            painter.line_segment([p(center, s, -0.06, 0.22), p(center, s, 0.26, -0.20)], st);
        }
        Icon::Pencil => {
            painter.line_segment([p(center, s, -0.24, 0.24), p(center, s, -0.16, 0.02)], st);
            painter.line_segment([p(center, s, -0.16, 0.02), p(center, s, 0.16, -0.26)], st);
            painter.line_segment([p(center, s, 0.16, -0.26), p(center, s, 0.24, -0.18)], st);
            painter.line_segment([p(center, s, 0.24, -0.18), p(center, s, -0.06, 0.14)], st);
        }
        Icon::More => {
            for i in -1..=1 {
                painter.circle_filled(p(center, s, i as f32 * 0.18, 0.0), s * 0.05, color);
            }
        }
        Icon::Menu => {
            // Lucide "menu" (the reference draws this at 2.4 stroke on a 15 box).
            for y in [6.0, 12.0, 18.0] {
                lucide_path(painter, center, s, &[(3.0, y), (21.0, y)], st);
            }
        }
        Icon::Sparkle => {
            let font = egui::FontId::new(s * 0.6, egui::FontFamily::Name("doc".into()));
            painter.text(center, egui::Align2::CENTER_CENTER, "\u{2726}", font, color);
        }
    }
}

//! Mermaid fenced code blocks rendered natively with `mermaid-rust`.
//!
//! The document keeps the fenced code block; the editor calls us to measure
//! and draw it as a diagram whenever `BlockRenderer` is registered for the
//! `mermaid` language. Clicking the rendered block lets the user edit its
//! source (the editor's own behaviour).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use frust_markdown_editor::extension::{
    BlockRenderer, Font, Frame, Path, RenderRequest, Stroke, Text, TextAlign, TextBaseline,
};
use frust_markdown_editor::geometry::{Color, Point, Rectangle, Size, Vector};
use mermaid::core::{
    Color as MColor, PathCommand, Paint, Primitive, Rect as MRect, Scene, SceneElement, Stroke as
    MStroke, TextPrimitive,
};

/// `BlockRenderer` that turns ```` ```mermaid ```` blocks into diagrams.
pub struct MermaidRenderer {
    cache: Mutex<HashMap<String, Option<Arc<Scene>>>>,
}

impl Default for MermaidRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl MermaidRenderer {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
        }
    }

    fn scene(&self, code: &str) -> Option<Arc<Scene>> {
        if let Ok(map) = self.cache.lock()
            && let Some(hit) = map.get(code)
        {
            return hit.clone();
        }
        let parsed = match mermaid::render_scene(code) {
            Ok(out) => Some(Arc::new(out.layout.scene)),
            Err(_) => None,
        };
        if let Ok(mut map) = self.cache.lock() {
            if map.len() > 64 {
                map.clear();
            }
            map.insert(code.to_string(), parsed.clone());
        }
        parsed
    }

    fn scale_for(bounds: &MRect, request: &RenderRequest<'_>) -> f32 {
        let zoom = request.zoom.max(0.05);
        let fit = if request.width.is_finite() && request.width > 0.0 {
            request.width / bounds.width
        } else {
            f32::INFINITY
        };
        zoom.min(fit).max(0.05)
    }
}

fn to_color(c: MColor, opacity: f32) -> Color {
    let a = (c.a as f32 / 255.0) * opacity.clamp(0.0, 1.0);
    Color::from_rgba(
        c.r as f32 / 255.0,
        c.g as f32 / 255.0,
        c.b as f32 / 255.0,
        a,
    )
}

fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn ellipse_path(rect: &MRect) -> Path {
    const K: f32 = 0.552_284_75;
    let cx = rect.x + rect.width / 2.0;
    let cy = rect.y + rect.height / 2.0;
    let rx = rect.width / 2.0;
    let ry = rect.height / 2.0;
    Path::new(|pb| {
        pb.move_to(point(cx + rx, cy));
        pb.bezier_curve_to(
            point(cx + rx, cy + ry * K),
            point(cx + rx * K, cy + ry),
            point(cx, cy + ry),
        );
        pb.bezier_curve_to(
            point(cx - rx * K, cy + ry),
            point(cx - rx, cy + ry * K),
            point(cx - rx, cy),
        );
        pb.bezier_curve_to(
            point(cx - rx, cy - ry * K),
            point(cx - rx * K, cy - ry),
            point(cx, cy - ry),
        );
        pb.bezier_curve_to(
            point(cx + rx * K, cy - ry),
            point(cx + rx, cy - ry * K),
            point(cx + rx, cy),
        );
        pb.close();
    })
}

fn paint_path(frame: &mut Frame, path: &Path, paint: &Paint) {
    if let Some(fill) = paint.fill {
        frame.fill(path, to_color(fill, paint.opacity));
    }
    if let Some(stroke) = &paint.stroke {
        frame.stroke(path, to_stroke(stroke, paint.opacity));
    }
}

fn to_stroke(stroke: &MStroke, opacity: f32) -> Stroke {
    Stroke {
        width: stroke.width.max(0.1),
        color: to_color(stroke.color, opacity),
    }
}

fn draw_text(frame: &mut Frame, t: &TextPrimitive) {
    let color = to_color(t.color, 1.0);
    for line in &t.lines {
        if line.text.trim().is_empty() {
            continue;
        }
        let style = line.style(&t.style);
        let size = style.font_size.max(1.0);
        let font = Font::select(style.font_weight >= 600, style.italic, false);
        let ascent = if line.metrics.ascent > 0.0 {
            line.metrics.ascent
        } else {
            size * 0.8
        };
        let descent = if line.metrics.descent > 0.0 {
            line.metrics.descent
        } else {
            size * 0.2
        };
        frame.fill_text(Text {
            content: line.text.clone(),
            position: point(line.baseline.x, line.baseline.y - ascent),
            color,
            size,
            line_height: Some(ascent + descent),
            font,
            align_x: TextAlign::Left,
            align_y: TextBaseline::Top,
        });
    }
}

fn draw_element(frame: &mut Frame, element: &SceneElement) {
    match &element.primitive {
        Primitive::Rect(r) => {
            let rect = &r.rect;
            let radius = r
                .corner_radius
                .clamp(0.0, rect.width.min(rect.height) / 2.0);
            let path = if radius > 0.5 {
                Path::rounded_rectangle(
                    point(rect.x, rect.y),
                    Size {
                        width: rect.width,
                        height: rect.height,
                    },
                    radius,
                )
            } else {
                Path::rectangle(
                    point(rect.x, rect.y),
                    Size {
                        width: rect.width,
                        height: rect.height,
                    },
                )
            };
            paint_path(frame, &path, &r.paint);
        }
        Primitive::Ellipse(e) => {
            let path = ellipse_path(&e.rect);
            paint_path(frame, &path, &e.paint);
        }
        Primitive::Path(p) => {
            let path = Path::new(|pb| {
                for cmd in &p.commands {
                    match cmd {
                        PathCommand::MoveTo(pt) => pb.move_to(point(pt.x, pt.y)),
                        PathCommand::LineTo(pt) => pb.line_to(point(pt.x, pt.y)),
                        PathCommand::QuadraticTo { control, to } => {
                            pb.quadratic_curve_to(point(control.x, control.y), point(to.x, to.y))
                        }
                        PathCommand::CubicTo {
                            control1,
                            control2,
                            to,
                        } => pb.bezier_curve_to(
                            point(control1.x, control1.y),
                            point(control2.x, control2.y),
                            point(to.x, to.y),
                        ),
                        PathCommand::Close => pb.close(),
                    }
                }
            });
            paint_path(frame, &path, &p.paint);
        }
        Primitive::Text(t) => draw_text(frame, t),
    }
}

/// Whether `code` renders to a non-empty Mermaid scene (used by the live
/// preview border of the diagram editor popup).
pub fn mermaid_valid(code: &str) -> bool {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return false;
    }
    mermaid::render_scene(trimmed).is_ok_and(|out| {
        let b = out.layout.scene.bounds;
        b.width > 0.0 && b.height > 0.0
    })
}

/// Draws a Mermaid scene fitted and centred inside `bounds` for the live
/// preview in the diagram editor popup.
pub fn draw_preview(frame: &mut Frame, bounds: Rectangle, code: &str) -> bool {
    let trimmed = code.trim();
    let Ok(out) = mermaid::render_scene(trimmed) else {
        return false;
    };
    let scene = &out.layout.scene;
    let b = scene.bounds;
    if !(b.width > 0.0 && b.height > 0.0) {
        return false;
    }
    let s = (bounds.width / b.width)
        .min(bounds.height / b.height)
        .min(1.0)
        .max(0.05);
    frame.with_save(|f| {
        f.translate(Vector {
            x: bounds.x - b.x * s + (bounds.width - b.width * s) / 2.0,
            y: bounds.y - b.y * s + (bounds.height - b.height * s) / 2.0,
        });
        f.scale(s);
        for element in &scene.elements {
            draw_element(f, element);
        }
    });
    true
}

impl BlockRenderer for MermaidRenderer {
    fn languages(&self) -> Vec<String> {
        vec!["mermaid".to_string()]
    }

    fn measure(&self, request: &RenderRequest<'_>) -> Option<Size> {
        let Some(scene) = self.scene(request.code) else {
            // 0.47 shows a red card for invalid Mermaid sources.
            return Some(crate::renderers::error_card_size(request, 12.0));
        };
        let b = scene.bounds;
        if !(b.width > 0.0 && b.height > 0.0) {
            return Some(crate::renderers::error_card_size(request, 12.0));
        }
        let s = Self::scale_for(&b, request);
        Some(Size {
            width: b.width * s,
            height: b.height * s,
        })
    }

    fn draw(&self, frame: &mut Frame, bounds: Rectangle, request: &RenderRequest<'_>) {
        let Some(scene) = self.scene(request.code) else {
            crate::renderers::draw_error_card(
                frame,
                bounds,
                request,
                "Mermaid 语法错误，点击修正",
            );
            return;
        };
        let b = scene.bounds;
        if !(b.width > 0.0 && b.height > 0.0) {
            crate::renderers::draw_error_card(
                frame,
                bounds,
                request,
                "Mermaid 语法错误，点击修正",
            );
            return;
        }
        let s = Self::scale_for(&b, request);
        frame.with_save(|f| {
            f.translate(Vector {
                x: bounds.x - b.x * s,
                y: bounds.y - b.y * s,
            });
            f.scale(s);
            for element in &scene.elements {
                draw_element(f, element);
            }
        });
    }
}
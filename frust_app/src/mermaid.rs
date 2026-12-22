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
use frust_markdown_editor::style::Palette;
use mermaid::core::{
    ApproximateTextMeasurer, Color as MColor, DiagramInstanceId, NeverCancel, Paint, PathCommand,
    PreviewCompleteness, Primitive, Rect as MRect, Scene, SceneElement, SceneMetadata, SemanticId,
    SemanticRole, SourceRevision, Stroke as MStroke, TextMeasurer, TextPrimitive, Theme,
};

/// Colours that couple a Mermaid scene to the editor's current page theme.
///
/// `page` is used for the canvas / edge-label background, `ink` for labels and
/// `accent` as the hue source for borders and connectors in dark/tinted themes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MermaidThemeSpec {
    pub page: Color,
    pub ink: Color,
    pub accent: Color,
}

impl Default for MermaidThemeSpec {
    fn default() -> Self {
        Self {
            page: Color::WHITE,
            ink: Color::from_rgb8(24, 35, 52),
            accent: Color::from_rgb8(64, 84, 120),
        }
    }
}

impl MermaidThemeSpec {
    pub fn from_editor_palette(palette: &Palette) -> Self {
        Self {
            page: palette.page,
            ink: palette.ink,
            accent: palette.accent,
        }
    }

    pub fn from_colors(page: Color, ink: Color, accent: Color) -> Self {
        Self { page, ink, accent }
    }

    fn key(&self) -> [u8; 9] {
        let [pr, pg, pb, _] = self.page.into_rgba8();
        let [ir, ig, ib, _] = self.ink.into_rgba8();
        let [ar, ag, ab, _] = self.accent.into_rgba8();
        [pr, pg, pb, ir, ig, ib, ar, ag, ab]
    }

    fn theme(&self) -> Theme {
        let page = opaque(self.page);
        let ink = opaque(self.ink);
        let accent = opaque(self.accent);
        let [pr, pg, pb] = rgb8(page);
        let luminance = (0.2126 * pr as f32 + 0.7152 * pg as f32 + 0.0722 * pb as f32) / 255.0;
        let chroma = (pr.max(pg).max(pb) - pr.min(pg).min(pb)) as f32 / 255.0;
        if luminance < 0.45 {
            // Dark page: blue-slate nodes, soft blue borders/connectors and
            // light labels; edge-label backgrounds use the page colour.
            let surface = mix_color(page, accent, 0.13);
            let stroke = mix_color(page, accent, 0.68);
            Theme {
                background: to_mcolor(page),
                surface: to_mcolor(surface),
                foreground: to_mcolor(ink),
                stroke: to_mcolor(stroke),
                text: Theme::dark().text,
            }
        } else if chroma > 0.045 {
            // Tinted paper (eye-care green): pale paper-tinted node fill and
            // a matching deep green outline instead of the blue light theme.
            let surface = mix_color(page, Color::WHITE, 0.30);
            let stroke = Color::from_rgb8(0x4a, 0x72, 0x56);
            Theme {
                background: to_mcolor(page),
                surface: to_mcolor(surface),
                foreground: to_mcolor(ink),
                stroke: to_mcolor(stroke),
                text: Theme::light().text,
            }
        } else {
            Theme {
                background: to_mcolor(page),
                ..Theme::light()
            }
        }
    }
}

fn rgb8(c: Color) -> [u8; 3] {
    let [r, g, b, _] = c.into_rgba8();
    [r, g, b]
}

fn opaque(c: Color) -> Color {
    let [r, g, b, _] = c.into_rgba8();
    Color::from_rgba8(r, g, b, 1.0)
}

fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_rgb(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
    )
}

fn to_mcolor(c: Color) -> MColor {
    let [r, g, b, _] = c.into_rgba8();
    MColor::rgb(r, g, b)
}

fn render_scene_themed(code: &str, spec: MermaidThemeSpec) -> Option<Arc<Scene>> {
    let theme = spec.theme();
    let options = mermaid::layout::LayoutOptions::default();
    let limits = mermaid::core::Limits::default();
    let measurer = ApproximateTextMeasurer;
    let context = mermaid::layout::LayoutContext {
        measurer: &measurer,
        theme: &theme,
        options: &options,
        limits: &limits,
        cancellation: &NeverCancel,
        metadata: SceneMetadata {
            document: Default::default(),
            instance_id: DiagramInstanceId(0),
            source_revision: SourceRevision(0),
            config_revision: 0,
            text_environment: measurer.environment_key(),
            completeness: PreviewCompleteness::Complete,
        },
    };
    mermaid::render_scene_with(code, &mermaid::parser::ParseOptions::default(), &context)
        .ok()
        .map(|out| Arc::new(out.layout.scene))
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct SceneKey {
    code: String,
    theme: [u8; 9],
}

/// `BlockRenderer` that turns ```` ```mermaid ```` blocks into diagrams.
pub struct MermaidRenderer {
    cache: Mutex<HashMap<SceneKey, Option<Arc<Scene>>>>,
    /// Export mode: omit page-coloured background rectangles (edge-label
    /// backings and similar) so the exported figure is truly transparent.
    hide_page_background: bool,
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
            hide_page_background: false,
        }
    }

    /// Renderer used by rich exports (HTML/DOCX/RTF): page-coloured label
    /// backings are skipped while node fills and strokes stay intact.
    pub fn export() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
            hide_page_background: true,
        }
    }

    fn scene(&self, code: &str, spec: MermaidThemeSpec) -> Option<Arc<Scene>> {
        let key = SceneKey {
            code: code.to_string(),
            theme: spec.key(),
        };
        if let Ok(map) = self.cache.lock()
            && let Some(hit) = map.get(&key)
        {
            return hit.clone();
        }
        let parsed = render_scene_themed(code, spec);
        if let Ok(mut map) = self.cache.lock() {
            if map.len() > 96 {
                map.clear();
            }
            map.insert(key, parsed.clone());
        }
        parsed
    }

    fn scale_for(bounds: &MRect, request: &RenderRequest<'_>) -> f32 {
        let zoom = request.zoom.max(0.05) * request.scale.clamp(0.5, 2.5);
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

/// Draws a text block centred on `center` (the parent shape's centre when
/// available, otherwise the centre derived from the layout metrics). Both the
/// horizontal and vertical positions use the host renderer's real font
/// advances/metrics so labels are optically centred inside shapes.
fn draw_text(frame: &mut Frame, t: &TextPrimitive, center: Point) {
    if t.lines.is_empty() {
        return;
    }
    // Group runs that share a baseline into visual rows.
    let mut rows: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < t.lines.len() {
        let y = t.lines[i].baseline.y;
        let mut j = i + 1;
        while j < t.lines.len() && (t.lines[j].baseline.y - y).abs() < 0.01 {
            j += 1;
        }
        rows.push((i, j));
        i = j;
    }
    let row_heights: Vec<f32> = rows
        .iter()
        .map(|&(a, b)| {
            t.lines[a..b]
                .iter()
                .map(|line| {
                    let style = line.style(&t.style);
                    let size = style.font_size.max(1.0);
                    size * style.line_height.max(1.0)
                })
                .fold(0.0_f32, f32::max)
        })
        .collect();
    let total_h: f32 = row_heights.iter().sum();
    let color = to_color(t.color, 1.0);
    let mut cursor_y = center.y - total_h / 2.0;
    for (row_index, &(a, b)) in rows.iter().enumerate() {
        let row_h = row_heights[row_index];
        let row_center_y = cursor_y + row_h / 2.0;
        cursor_y += row_h;
        let mut runs: Vec<(f32, Font, f32)> = Vec::with_capacity(b - a);
        let mut total_w = 0.0_f32;
        for line in &t.lines[a..b] {
            let style = line.style(&t.style);
            let size = style.font_size.max(1.0);
            let font = Font::select(style.font_weight >= 600, style.italic, false);
            let width = frame.measure_text(&line.text, font, size);
            total_w += width;
            runs.push((width, font, size));
        }
        let mut pen_x = center.x - total_w / 2.0;
        for (offset, line) in t.lines[a..b].iter().enumerate() {
            let (width, font, size) = runs[offset];
            if !line.text.trim().is_empty() {
                frame.fill_text(Text {
                    content: line.text.clone(),
                    position: point(pen_x, row_center_y),
                    color,
                    size,
                    line_height: Some(row_h.max(size)),
                    font,
                    align_x: TextAlign::Left,
                    align_y: TextBaseline::Middle,
                });
            }
            pen_x += width;
        }
    }
}

/// The centre of the text block as laid out by Mermaid, used when a label has
/// no single enclosing body/background shape (titles, sequence diagrams, ...).
fn laid_out_text_center(t: &TextPrimitive) -> Point {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for line in &t.lines {
        let left = line.metrics.ink_bounds.x.min(0.0);
        let right = (line.metrics.ink_bounds.x + line.metrics.ink_bounds.width)
            .max(line.metrics.advance_width);
        min_x = min_x.min(line.baseline.x + left);
        max_x = max_x.max(line.baseline.x + right);
        let style = line.style(&t.style);
        let size = style.font_size.max(1.0);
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
        min_y = min_y.min(line.baseline.y - ascent);
        max_y = max_y.max(line.baseline.y + descent);
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return Point::ORIGIN;
    }
    point((min_x + max_x) / 2.0, (min_y + max_y) / 2.0)
}

fn draw_shape(frame: &mut Frame, element: &SceneElement) {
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
        Primitive::Text(_) => {}
    }
}

fn draw_scene(frame: &mut Frame, scene: &Scene, hide_page_background: Option<MColor>) {
    let mut shapes: HashMap<SemanticId, (MRect, SemanticRole)> = HashMap::new();
    let mut label_counts: HashMap<SemanticId, usize> = HashMap::new();
    for element in &scene.elements {
        if element.id.role == SemanticRole::Label
            && matches!(&element.primitive, Primitive::Text(_))
        {
            *label_counts.entry(element.id.semantic.clone()).or_insert(0) += 1;
        }
    }
    for element in &scene.elements {
        if let Some(page_bg) = hide_page_background
            && element.id.role == SemanticRole::Background
            && let Primitive::Rect(rect) = &element.primitive
            && let Some(fill) = rect.paint.fill
            && fill.r == page_bg.r
            && fill.g == page_bg.g
            && fill.b == page_bg.b
        {
            continue;
        }
        if let Primitive::Text(t) = &element.primitive {
            let single_label = label_counts
                .get(&element.id.semantic)
                .copied()
                .unwrap_or(0)
                == 1;
            let shape_center = if single_label {
                shapes.get(&element.id.semantic).and_then(|(bounds, role)| {
                    let usable = *role == SemanticRole::Body
                        || (*role == SemanticRole::Background
                            && bounds.width <= element.bounds.width + 40.0
                            && bounds.height <= element.bounds.height + 24.0);
                    usable.then(|| {
                        point(
                            bounds.x + bounds.width / 2.0,
                            bounds.y + bounds.height / 2.0,
                        )
                    })
                })
            } else {
                None
            };
            let center = shape_center.unwrap_or_else(|| laid_out_text_center(t));
            draw_text(frame, t, center);
        } else {
            draw_shape(frame, element);
            if matches!(
                element.id.role,
                SemanticRole::Body | SemanticRole::Background
            ) {
                shapes.insert(element.id.semantic.clone(), (element.bounds, element.id.role));
            }
        }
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
pub fn draw_preview(
    frame: &mut Frame,
    bounds: Rectangle,
    code: &str,
    spec: MermaidThemeSpec,
    scale: f32,
) -> bool {
    let trimmed = code.trim();
    let Some(scene) = render_scene_themed(trimmed, spec) else {
        return false;
    };
    let b = scene.bounds;
    if !(b.width > 0.0 && b.height > 0.0) {
        return false;
    }
    let fit = (bounds.width / b.width)
        .min(bounds.height / b.height)
        .min(1.0)
        .max(0.05);
    let s = (fit * scale.clamp(0.5, 2.5)).clamp(0.05, 4.0);
    frame.with_save(|f| {
        f.translate(Vector {
            x: bounds.x - b.x * s + (bounds.width - b.width * s) / 2.0,
            y: bounds.y - b.y * s + (bounds.height - b.height * s) / 2.0,
        });
        f.scale(s);
        draw_scene(f, &scene, None);
    });
    true
}

impl BlockRenderer for MermaidRenderer {
    fn languages(&self) -> Vec<String> {
        vec!["mermaid".to_string()]
    }

    fn measure(&self, request: &RenderRequest<'_>) -> Option<Size> {
        let spec = MermaidThemeSpec::from_editor_palette(&request.style.palette);
        let Some(scene) = self.scene(request.code, spec) else {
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
        let spec = MermaidThemeSpec::from_editor_palette(&request.style.palette);
        let Some(scene) = self.scene(request.code, spec) else {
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
            let hide_bg = self.hide_page_background.then(|| spec.theme().background);
            draw_scene(f, &scene, hide_bg);
        });
    }
}
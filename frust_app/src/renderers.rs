//! Fenced-block renderers installed into every editor: Mermaid diagrams and
//! LaTeX formulas.

use std::sync::Arc;

use frust_markdown_editor::BlockRenderer;

use crate::formula::FormulaRenderer;
use crate::mermaid::MermaidRenderer;

pub fn all() -> Vec<Arc<dyn BlockRenderer>> {
    // Inline `$...$` formulas use the same LaTeX renderer as math blocks.
    frust_markdown_editor::extension::set_inline_math_renderer(Arc::new(FormulaRenderer::new()));
    vec![Arc::new(MermaidRenderer::new()), Arc::new(FormulaRenderer::new())]
}

/// Size of the "syntax error" card shown for invalid Mermaid / formula
/// sources (`request` is the block's render request).
pub(crate) fn error_card_size(
    request: &frust_markdown_editor::RenderRequest<'_>,
    text_width_em: f32,
) -> frust_markdown_editor::geometry::Size {
    let z = request.zoom.max(0.1);
    let want = (text_width_em + 2.4) * 14.0 * z;
    let width = if request.width.is_finite() && request.width > 0.0 {
        want.min(request.width)
    } else {
        want
    };
    frust_markdown_editor::geometry::Size {
        width,
        height: 46.0 * z,
    }
}

/// Draws the red "syntax error, click to fix" card of 0.47.
pub(crate) fn draw_error_card(
    frame: &mut frust_markdown_editor::extension::Frame,
    bounds: frust_markdown_editor::geometry::Rectangle,
    request: &frust_markdown_editor::RenderRequest<'_>,
    message: &str,
) {
    use frust_markdown_editor::extension::{
        Color, Font, Path, Point, Size, Stroke, Text, TextAlign, TextBaseline,
    };
    let z = request.zoom.max(0.1);
    let radius = 6.0 * z;
    let rect = Path::rounded_rectangle(
        Point {
            x: bounds.x,
            y: bounds.y,
        },
        Size {
            width: bounds.width,
            height: bounds.height,
        },
        radius,
    );
    let dark = request.style.palette.page.r < 0.5;
    let (bg, border, fg) = if dark {
        (
            Color::from_rgb8(0x3a, 0x22, 0x24),
            Color::from_rgb8(0xf8, 0x71, 0x71),
            Color::from_rgb8(0xfc, 0xa5, 0xa5),
        )
    } else {
        (
            Color::from_rgb8(0xff, 0xf5, 0xf5),
            Color::from_rgb8(0xdc, 0x26, 0x26),
            Color::from_rgb8(0xdc, 0x26, 0x26),
        )
    };
    frame.fill(&rect, bg);
    frame.stroke(
        &rect,
        Stroke {
            width: 1.0 * z,
            color: border,
        },
    );
    let size = 13.0 * z;
    frame.fill_text(Text {
        content: message.to_string(),
        position: Point {
            x: bounds.x + 12.0 * z,
            y: bounds.y + (bounds.height - size * 1.4) / 2.0,
        },
        color: fg,
        size,
        line_height: Some(size * 1.4),
        font: Font::select(false, false, false),
        align_x: TextAlign::Left,
        align_y: TextBaseline::Top,
    });
}
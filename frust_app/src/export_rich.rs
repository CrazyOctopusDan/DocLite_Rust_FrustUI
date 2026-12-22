//! Format-preserving exporters that target DocLite's rendered document.
//!
//! The editor renders Markdown with a fixed 0.47 typography scale (Microsoft
//! YaHei Light body 15.5 px / 1.72, headings 30/23/19 px, code 12.5 px / 20 px,
//! 30 px list indent, 18 px quote indent, equal-width tables, centred formula
//! and Mermaid blocks).  HTML/PDF, DOCX and RTF/DOC/WPS output mirrors those
//! tokens so exported files look like the rendered page instead of a stripped
//! Markdown dump.  Local images are embedded, formulas and Mermaid diagrams
//! are rendered through the same block renderers used on screen (inline SVG
//! for HTML/PDF and 2x rasterized PNG for DOCX/RTF).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use frust_markdown_editor::extension::{
    BlockRenderer, InlineMathRenderer, RenderRequest,
};
use frust_markdown_editor::geometry::{Color, Point, Rectangle, Size};
use frust_markdown_editor::style::EditorStyle;
use markdown_editor_core::fonts::Face;
use markdown_editor_core::{Op, Path as FPath, PathSegment};

use crate::formula::FormulaRenderer;
use crate::markdown::{Align, Block, BlockKind, Document, ListItem, Run, TableBlock};
use crate::mermaid::MermaidRenderer;
use crate::model::PageSetup;
use crate::theme::Appearance;

// ---------------------------------------------------------------------------
// Rendered typography tokens (mirror theme.rs + markdown-editor-core layout)
// ---------------------------------------------------------------------------

const BODY_PX: f32 = 15.5;
const BODY_LINE_PX: f32 = 15.5 * 1.72;
const BODY_AFTER_PX: f32 = 13.0;
const CODE_PX: f32 = 12.5;
const CODE_LINE_PX: f32 = 20.0;
const CODE_AFTER_PX: f32 = 15.0;
const CODE_PAD_PX: f32 = 10.0;
const LIST_INDENT_PX: f32 = 30.0;
const QUOTE_INDENT_PX: f32 = 18.0;
const TABLE_PAD_X_PX: f32 = 10.0;
const TABLE_PAD_Y_PX: f32 = 7.0;

const HEADING_PX: [f32; 3] = [30.0, 23.0, 19.0];

const INK_HEX: &str = "1f2328";
const ACCENT_HEX: &str = "2b579a";
const GRID_HEX: &str = "e2e8f0";
const RULE_HEX: &str = "dfe3e8";
const TABLE_HEAD_HEX: &str = "f1f4f9";
const CODE_BG_HEX: &str = "f6f8fa";
const MUTED_HEX: &str = "5f6b7a";
const LINK_HEX: &str = "1a5fb4";

const SANS_FAMILY: &str = "Microsoft YaHei Light";
const SANS_FALLBACK: &str = "Microsoft YaHei";
const MONO_FAMILY: &str = "SimHei";
const MATH_FAMILY: &str = "Cambria Math";

fn export_highlight_spans(
    language: &str,
    code: &str,
) -> Vec<frust_markdown_editor::HighlightSpan> {
    let background = Color::from_rgb8(0xf6, 0xf8, 0xfa);
    crate::renderers::highlight_spans(language, code, background, false)
}

fn rgb_hex(color: Color) -> String {
    let [r, g, b, _] = color.into_rgba8();
    format!("{r:02x}{g:02x}{b:02x}")
}

fn color_rgb8(color: Color) -> [u8; 3] {
    let [r, g, b, _] = color.into_rgba8();
    [r, g, b]
}

/// Splits a code block into syntax-coloured pieces. With no highlighter
/// spans (plain/unknown languages) the whole block is returned uncoloured.
fn code_segments(language: &str, text: &str) -> Vec<(String, Option<Color>)> {
    let chars: Vec<char> = text.chars().collect();
    let spans = export_highlight_spans(language, text);
    if spans.is_empty() {
        return vec![(text.to_string(), None)];
    }
    let mut out: Vec<(String, Option<Color>)> = Vec::new();
    let mut push = |piece: String, color: Option<Color>| {
        if piece.is_empty() {
            return;
        }
        if let Some(last) = out.last_mut()
            && last.1.map(color_rgb8) == color.map(color_rgb8)
        {
            last.0.push_str(&piece);
        } else {
            out.push((piece, color));
        }
    };
    let mut pos = 0usize;
    for span in spans {
        let start = span.range.start.min(chars.len());
        let end = span.range.end.min(chars.len());
        if start > pos {
            push(chars[pos..start].iter().collect(), None);
        }
        if end > start {
            push(chars[start..end].iter().collect(), Some(span.color));
        }
        pos = pos.max(end);
    }
    if pos < chars.len() {
        push(chars[pos..].iter().collect(), None);
    }
    out
}

fn html_code_block(language: &str, text: &str) -> String {
    let mut out = String::new();
    for (piece, color) in code_segments(language, text) {
        let escaped = esc_html(&piece);
        match color {
            Some(color) => out.push_str(&format!(
                "<span style=\"color:#{}\">{escaped}</span>",
                rgb_hex(color)
            )),
            None => out.push_str(&escaped),
        }
    }
    out
}

fn heading_block(level: u8) -> (usize, f32, f32, f32) {
    // Mirrors markdown_editor_core::layout::metrics: levels 4-6 clamp to 3.
    let idx = (level.clamp(1, 3) - 1) as usize;
    let size = HEADING_PX[idx];
    let line = (size * 1.3).ceil();
    let before = size * 0.5;
    let after = size * 0.35;
    (idx, size, line, before + after * 0.01) // caller uses explicit before/after below
}

fn heading_metrics(level: u8) -> (usize, f32, f32, f32, f32) {
    let (idx, size, line, _) = heading_block(level);
    (idx, size, line, size * 0.5, size * 0.35)
}

fn esc_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn esc_html(text: &str) -> String {
    esc_xml(text)
}

fn tw(px: f32) -> i32 {
    (px * 15.0).round() as i32
}

fn half_pt(px: f32) -> i32 {
    (px * 1.5).round() as i32
}

fn emu(px: f32) -> i64 {
    (px * 9525.0).round() as i64
}

fn fmt_num(v: f32) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn align_css(a: Align) -> &'static str {
    match a {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
        Align::Justify => "justify",
    }
}

fn align_docx(a: Align) -> &'static str {
    match a {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
        Align::Justify => "both",
    }
}

fn align_rtf(a: Align) -> &'static str {
    match a {
        Align::Left => "\\ql",
        Align::Center => "\\qc",
        Align::Right => "\\qr",
        Align::Justify => "\\qj",
    }
}

// ---------------------------------------------------------------------------
// Media: resolve markdown image src to bytes, dimensions and data URI
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct ImageAsset {
    bytes: Vec<u8>,
    ext: String,
    mime: String,
    w: u32,
    h: u32,
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn sniff_image(bytes: &[u8]) -> Option<(String, String, u32, u32)> {
    if bytes.len() >= 24 && bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            return Some(("png".into(), "image/png".into(), w, h));
        }
    }
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        if w > 0 && h > 0 {
            return Some(("gif".into(), "image/gif".into(), w, h));
        }
    }
    if bytes.len() >= 26 && bytes.starts_with(b"BM") {
        let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
        let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
        if w > 0 && h > 0 {
            return Some(("bmp".into(), "image/bmp".into(), w, h));
        }
    }
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if matches!(marker, 0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF) {
                let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                if w > 0 && h > 0 {
                    return Some(("jpeg".into(), "image/jpeg".into(), w, h));
                }
            }
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            if len < 2 {
                break;
            }
            i += 2 + len;
        }
    }
    None
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| -> Option<u8> {
                match b {
                    b'0'..=b'9' => Some(b - b'0'),
                    b'a'..=b'f' => Some(b - b'a' + 10),
                    b'A'..=b'F' => Some(b - b'A' + 10),
                    _ => None,
                }
            };
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn clean_image_src(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.starts_with('<') {
        if let Some(end) = s.find('>') {
            s = s[1..end].to_string();
        }
    } else if let Some(pos) = s.find(|c: char| c.is_whitespace()) {
        // Drop an optional markdown title: ![](path "title")
        s = s[..pos].to_string();
    }
    s
}

fn resolve_image(raw: &str, base_dir: Option<&Path>) -> Option<ImageAsset> {
    let src = clean_image_src(raw);
    if src.is_empty() {
        return None;
    }
    let bytes = if src.starts_with("data:") {
        let (meta, data) = src.split_once(',')?;
        if !meta.contains(";base64") {
            return None;
        }
        base64_decode(data)?
    } else {
        let mut path_part = src.as_str();
        if let Some(rest) = path_part.strip_prefix("file:///") {
            path_part = rest;
        } else if let Some(rest) = path_part.strip_prefix("file://") {
            path_part = rest;
        } else if path_part.starts_with("http://") || path_part.starts_with("https://") {
            return None;
        }
        let decoded = percent_decode(path_part);
        let p = PathBuf::from(&decoded);
        let full = if p.is_absolute() {
            p
        } else if let Some(base) = base_dir {
            base.join(p)
        } else {
            p
        };
        std::fs::read(full).ok()?
    };
    let (ext, mime, w, h) = sniff_image(&bytes)?;
    Some(ImageAsset { bytes, ext, mime, w, h })
}

// ---------------------------------------------------------------------------
// Figures: same block renderers as the editor + SVG serialisation + GDI PNG
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Figure {
    width: f32,
    height: f32,
    ops: Vec<Op>,
    svg: String,
    cache_key: String,
}

fn style_light() -> EditorStyle {
    crate::theme::editor_style(Appearance::Light)
}

fn renderer_figure(
    renderer: &dyn BlockRenderer,
    language: &str,
    code: &str,
    content_w: f32,
    scale: f32,
) -> Option<Figure> {
    let style = style_light();
    let scale = scale.clamp(0.5, 2.5);
    let request = RenderRequest {
        language,
        info: language,
        code,
        width: content_w.max(80.0),
        max_height: 100_000.0,
        zoom: 1.0,
        scale,
        style: &style,
    };
    let size = renderer.measure(&request)?;
    if !(size.width.is_finite() && size.height.is_finite()) || size.width <= 0.0 || size.height <= 0.0 {
        return None;
    }
    let mut frame = frust_markdown_editor::preview_frame(size);
    renderer.draw(
        &mut frame,
        Rectangle::new(Point::ORIGIN, size),
        &request,
    );
    let ops = frame.into_ops();
    let svg = ops_to_svg(&ops, size.width, size.height);
    Some(Figure {
        width: size.width,
        height: size.height,
        ops,
        svg,
        cache_key: format!("{language}\u{1}{code}\u{1}{scale:.3}"),
    })
}

fn figure_for_block(block: &BlockKind, scale: f32, content_w: f32) -> Option<Figure> {
    match block {
        BlockKind::Math { latex, .. } => renderer_figure(
            &FormulaRenderer::new(),
            "math",
            latex.trim(),
            content_w,
            scale,
        ),
        BlockKind::Mermaid { code } => renderer_figure(
            &MermaidRenderer::export(),
            "mermaid",
            code,
            content_w,
            scale,
        ),
        BlockKind::Code { lang, text } => {
            let first = lang
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(first.as_str(), "math" | "latex" | "formula") {
                renderer_figure(&FormulaRenderer::new(), "math", text, content_w, scale)
            } else if first == "mermaid" {
                renderer_figure(&MermaidRenderer::new(), "mermaid", text, content_w, scale)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn inline_math_ops(tex: &str, size: f32) -> Option<(Vec<Op>, f32, f32, f32)> {
    let renderer = FormulaRenderer::new();
    let metrics = <FormulaRenderer as InlineMathRenderer>::measure(&renderer, tex, size)?;
    let w = metrics.width.max(1.0);
    let asc = metrics.ascent.max(1.0);
    let desc = metrics.descent.max(0.0);
    let h = (asc + desc).max(1.0);
    let mut frame = frust_markdown_editor::preview_frame(Size::new(w, h));
    <FormulaRenderer as InlineMathRenderer>::draw(
        &renderer,
        &mut frame,
        Point::ORIGIN.x,
        asc,
        tex,
        size,
        Color::from_rgb8(0x1f, 0x23, 0x28),
    );
    Some((frame.into_ops(), w, h, desc))
}

fn inline_math_figure(tex: &str, size: f32) -> Option<(String, f32, f32, f32)> {
    let (ops, w, h, desc) = inline_math_ops(tex, size)?;
    let svg = ops_to_svg(&ops, w, h);
    Some((svg, w, h - desc, desc))
}

fn inline_math_png(tex: &str, size: f32) -> Option<(Vec<u8>, f32, f32, f32)> {
    let (ops, w, h, desc) = inline_math_ops(tex, size)?;
    run_ops_png(&ops, w, h).map(|png| (png, w, h, desc))
}

fn inline_math_line_height(tex: &str, size: f32) -> Option<f32> {
    let renderer = FormulaRenderer::new();
    let metrics = <FormulaRenderer as InlineMathRenderer>::measure(&renderer, tex, size)?;
    Some(metrics.ascent + metrics.descent)
}

fn runs_line_px(runs: &[Run], base_line: f32, size_px: f32) -> f32 {
    let mut line = base_line;
    for run in runs {
        if run.style.math {
            if let Some(h) = inline_math_line_height(&run.text, size_px) {
                line = line.max(h + 4.0);
            }
        }
    }
    line
}

fn svg_color(c: Color) -> (String, f32) {
    let [r, g, b, a] = c.into_rgba8();
    (format!("#{r:02x}{g:02x}{b:02x}"), a as f32 / 255.0)
}

fn svg_path_d(path: &FPath) -> String {
    let mut d = String::new();
    for seg in path.segments() {
        match *seg {
            PathSegment::MoveTo(p) => {
                d.push_str(&format!("M{} {} ", fmt_num(p.x), fmt_num(p.y)));
            }
            PathSegment::LineTo(p) => {
                d.push_str(&format!("L{} {} ", fmt_num(p.x), fmt_num(p.y)));
            }
            PathSegment::QuadTo(a, b) => {
                d.push_str(&format!(
                    "Q{} {} {} {} ",
                    fmt_num(a.x),
                    fmt_num(a.y),
                    fmt_num(b.x),
                    fmt_num(b.y)
                ));
            }
            PathSegment::CubicTo(a, b, c) => {
                d.push_str(&format!(
                    "C{} {} {} {} {} {} ",
                    fmt_num(a.x),
                    fmt_num(a.y),
                    fmt_num(b.x),
                    fmt_num(b.y),
                    fmt_num(c.x),
                    fmt_num(c.y)
                ));
            }
            PathSegment::Close => d.push_str("Z "),
        }
    }
    d.trim_end().to_string()
}

fn svg_ops_into(out: &mut String, ops: &[Op]) {
    for op in ops {
        match op {
            Op::Rect { rect, color } => {
                let (hex, a) = svg_color(*color);
                out.push_str(&format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"",
                    fmt_num(rect.x),
                    fmt_num(rect.y),
                    fmt_num(rect.width),
                    fmt_num(rect.height),
                    hex
                ));
                if a < 0.999 {
                    out.push_str(&format!(" fill-opacity=\"{}\"", fmt_num(a)));
                }
                out.push_str("/>");
            }
            Op::Fill { path, color, .. } => {
                let (hex, a) = svg_color(*color);
                out.push_str(&format!(
                    "<path d=\"{}\" fill=\"{}\"",
                    svg_path_d(path),
                    hex
                ));
                if a < 0.999 {
                    out.push_str(&format!(" fill-opacity=\"{}\"", fmt_num(a)));
                }
                out.push_str("/>");
            }
            Op::Stroke {
                path,
                width,
                color,
                ..
            } => {
                let (hex, a) = svg_color(*color);
                out.push_str(&format!(
                    "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"",
                    svg_path_d(path),
                    hex,
                    fmt_num(*width)
                ));
                if a < 0.999 {
                    out.push_str(&format!(" stroke-opacity=\"{}\"", fmt_num(a)));
                }
                out.push_str("/>");
            }
            Op::Text { run, .. } => {
                let (hex, a) = svg_color(run.color);
                let (family, weight, italic) = match run.face {
                    Face::Mono | Face::MonoBold => (
                        "'SimHei','Consolas',monospace",
                        if run.face == Face::MonoBold { "700" } else { "400" },
                        false,
                    ),
                    Face::Math | Face::MathBig => {
                        ("'Cambria Math','Times New Roman',serif", "400", false)
                    }
                    Face::MathItalic => {
                        ("'Cambria Math','Times New Roman',serif", "400", true)
                    }
                    Face::SansBold | Face::SansBoldItalic => (
                        "'Microsoft YaHei Light','Microsoft YaHei',sans-serif",
                        "700",
                        run.face == Face::SansBoldItalic,
                    ),
                    Face::SansItalic => (
                        "'Microsoft YaHei Light','Microsoft YaHei',sans-serif",
                        "400",
                        true,
                    ),
                    Face::Sans => (
                        "'Microsoft YaHei Light','Microsoft YaHei',sans-serif",
                        "400",
                        false,
                    ),
                };
                let baseline = run
                    .glyphs
                    .first()
                    .map(|g| g.y)
                    .unwrap_or(run.origin.y + run.line_height * 0.8);
                out.push_str(&format!(
                    "<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\" font-weight=\"{}\" fill=\"{}\"",
                    fmt_num(run.origin.x),
                    fmt_num(baseline),
                    family,
                    fmt_num(run.size),
                    weight,
                    hex
                ));
                if italic {
                    out.push_str(" font-style=\"italic\"");
                }
                if a < 0.999 {
                    out.push_str(&format!(" fill-opacity=\"{}\"", fmt_num(a)));
                }
                out.push_str(" xml:space=\"preserve\">");
                out.push_str(&esc_xml(&run.content));
                out.push_str("</text>");
            }
            Op::Transformed { transform, op } => {
                out.push_str(&format!(
                    "<g transform=\"matrix({} {} {} {} {} {})\">",
                    fmt_num(transform.a),
                    fmt_num(transform.b),
                    fmt_num(transform.c),
                    fmt_num(transform.d),
                    fmt_num(transform.e),
                    fmt_num(transform.f)
                ));
                svg_ops_into(out, std::slice::from_ref(op.as_ref()));
                out.push_str("</g>");
            }
            Op::Clip { ops, .. } => {
                out.push_str("<g>");
                svg_ops_into(out, ops);
                out.push_str("</g>");
            }
            Op::Group { ops, .. } => {
                out.push_str("<g>");
                svg_ops_into(out, ops);
                out.push_str("</g>");
            }
            Op::Image { .. } => {}
        }
    }
}

fn ops_to_svg(ops: &[Op], width: f32, height: f32) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\" role=\"img\">",
        fmt_num(width),
        fmt_num(height),
        fmt_num(width),
        fmt_num(height)
    ));
    svg_ops_into(&mut out, ops);
    out.push_str("</svg>");
    out
}

#[cfg(windows)]
mod gdi_raster {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::c_void;

    type Hdc = isize;
    type Handle = isize;

    #[repr(C)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        x_pels: i32,
        y_pels: i32,
        clr_used: u32,
        clr_important: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Pt {
        x: i32,
        y: i32,
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
        fn DeleteDC(hdc: Hdc) -> i32;
        fn CreateDIBSection(
            hdc: Hdc,
            header: *const BitmapInfoHeader,
            usage: u32,
            bits: *mut *mut c_void,
            section: Handle,
            offset: u32,
        ) -> Handle;
        fn SelectObject(hdc: Hdc, obj: Handle) -> Handle;
        fn DeleteObject(obj: Handle) -> i32;
        fn CreateSolidBrush(color: u32) -> Handle;
        fn CreatePen(style: i32, width: i32, color: u32) -> Handle;
        fn CreateFontW(
            height: i32,
            width: i32,
            escapement: i32,
            orientation: i32,
            weight: i32,
            italic: u32,
            underline: u32,
            strike: u32,
            charset: u32,
            out_precision: u32,
            clip_precision: u32,
            quality: u32,
            pitch: u32,
            face: *const u16,
        ) -> Handle;
        fn SetTextColor(hdc: Hdc, color: u32) -> u32;
        fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
        fn SetTextAlign(hdc: Hdc, align: u32) -> u32;
        fn ExtTextOutW(
            hdc: Hdc,
            x: i32,
            y: i32,
            options: u32,
            rect: *const c_void,
            text: *const u16,
            count: u32,
            dx: *const i32,
        ) -> i32;
        fn BeginPath(hdc: Hdc) -> i32;
        fn EndPath(hdc: Hdc) -> i32;
        fn MoveToEx(hdc: Hdc, x: i32, y: i32, old: *mut c_void) -> i32;
        fn LineTo(hdc: Hdc, x: i32, y: i32) -> i32;
        fn PolyBezierTo(hdc: Hdc, pts: *const Pt, count: u32) -> i32;
        fn CloseFigure(hdc: Hdc) -> i32;
        fn FillPath(hdc: Hdc) -> i32;
        fn StrokePath(hdc: Hdc) -> i32;
        fn PatBlt(hdc: Hdc, x: i32, y: i32, w: i32, h: i32, rop: u32) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDC(hwnd: isize) -> Hdc;
        fn ReleaseDC(hwnd: isize, hdc: Hdc) -> i32;
    }

    const BI_RGB: u32 = 0;
    const DIB_RGB_COLORS: u32 = 0;
    const WHITENESS: u32 = 0x00FF_0062;
    const BLACKNESS: u32 = 0x0000_0042;
    const TRANSPARENT: i32 = 1;
    const TA_BASELINE: u32 = 24;
    const PS_SOLID: i32 = 0;

    #[derive(Clone, Copy)]
    struct Xf {
        a: f32,
        b: f32,
        c: f32,
        d: f32,
        e: f32,
        f: f32,
    }

    impl Xf {
        const ID: Xf = Xf {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 0.0,
            f: 0.0,
        };
        fn then(self, other: Xf) -> Xf {
            Xf {
                a: self.a * other.a + self.c * other.b,
                b: self.b * other.a + self.d * other.b,
                c: self.a * other.c + self.c * other.d,
                d: self.b * other.c + self.d * other.d,
                e: self.a * other.e + self.c * other.f + self.e,
                f: self.b * other.e + self.d * other.f + self.f,
            }
        }
        fn apply(self, x: f32, y: f32) -> (f32, f32) {
            (
                self.a * x + self.c * y + self.e,
                self.b * x + self.d * y + self.f,
            )
        }
        fn scale(self) -> f32 {
            (self.a * self.d - self.b * self.c).abs().sqrt().max(0.01)
        }
        fn from_core(t: markdown_editor_core::draw::Transform) -> Xf {
            Xf {
                a: t.a,
                b: t.b,
                c: t.c,
                d: t.d,
                e: t.e,
                f: t.f,
            }
        }
    }

    enum Prim {
        Rect {
            x: f32,
            y: f32,
            w: f32,
            h: f32,
            color: [u8; 4],
        },
        Fill {
            segs: Vec<PathSegment>,
            color: [u8; 4],
        },
        Stroke {
            segs: Vec<PathSegment>,
            width: f32,
            color: [u8; 4],
        },
        Text {
            x: f32,
            y: f32,
            size: f32,
            color: [u8; 4],
            face: Face,
            content: String,
        },
    }

    fn transform_path(path: &FPath, xf: Xf) -> Vec<PathSegment> {
        path.segments()
            .iter()
            .map(|seg| match *seg {
                PathSegment::MoveTo(p) => {
                    let (x, y) = xf.apply(p.x, p.y);
                    PathSegment::MoveTo(Point::new(x, y))
                }
                PathSegment::LineTo(p) => {
                    let (x, y) = xf.apply(p.x, p.y);
                    PathSegment::LineTo(Point::new(x, y))
                }
                PathSegment::QuadTo(a, b) => {
                    let (ax, ay) = xf.apply(a.x, a.y);
                    let (bx, by) = xf.apply(b.x, b.y);
                    PathSegment::QuadTo(Point::new(ax, ay), Point::new(bx, by))
                }
                PathSegment::CubicTo(a, b, c) => {
                    let (ax, ay) = xf.apply(a.x, a.y);
                    let (bx, by) = xf.apply(b.x, b.y);
                    let (cx, cy) = xf.apply(c.x, c.y);
                    PathSegment::CubicTo(Point::new(ax, ay), Point::new(bx, by), Point::new(cx, cy))
                }
                PathSegment::Close => PathSegment::Close,
            })
            .collect()
    }

    fn flatten(ops: &[Op], xf: Xf, out: &mut Vec<Prim>) {
        for op in ops {
            match op {
                Op::Rect { rect, color } => {
                    let pts = [
                        xf.apply(rect.x, rect.y),
                        xf.apply(rect.x + rect.width, rect.y),
                        xf.apply(rect.x, rect.y + rect.height),
                        xf.apply(rect.x + rect.width, rect.y + rect.height),
                    ];
                    let minx = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
                    let maxx = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
                    let miny = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
                    let maxy = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
                    out.push(Prim::Rect {
                        x: minx,
                        y: miny,
                        w: maxx - minx,
                        h: maxy - miny,
                        color: color.into_rgba8(),
                    });
                }
                Op::Fill { path, color, .. } => out.push(Prim::Fill {
                    segs: transform_path(path, xf),
                    color: color.into_rgba8(),
                }),
                Op::Stroke {
                    path,
                    width,
                    color,
                    ..
                } => out.push(Prim::Stroke {
                    segs: transform_path(path, xf),
                    width: (*width * xf.scale()).max(0.6),
                    color: color.into_rgba8(),
                }),
                Op::Text { run, .. } => {
                    let baseline = run
                        .glyphs
                        .first()
                        .map(|g| g.y)
                        .unwrap_or(run.origin.y + run.line_height * 0.8);
                    let (x, y) = xf.apply(run.origin.x, baseline);
                    out.push(Prim::Text {
                        x,
                        y,
                        size: run.size * xf.scale(),
                        color: run.color.into_rgba8(),
                        face: run.face,
                        content: run.content.clone(),
                    });
                }
                Op::Transformed { transform, op } => {
                    let child = Xf::from_core(*transform);
                    flatten(std::slice::from_ref(op.as_ref()), xf.then(child), out);
                }
                Op::Clip { transform, ops, .. } => {
                    let child = Xf::from_core(*transform);
                    flatten(ops, xf.then(child), out);
                }
                Op::Group { ops, .. } => flatten(ops, xf, out),
                Op::Image { .. } => {}
            }
        }
    }

    fn color_ref(c: [u8; 4], over_white: bool) -> u32 {
        let a = c[3] as u32;
        let blend = |v: u8| -> u8 {
            if over_white {
                ((v as u32 * a + 255 * (255 - a)) / 255) as u8
            } else {
                ((v as u32 * a) / 255) as u8
            }
        };
        let r = blend(c[0]);
        let g = blend(c[1]);
        let b = blend(c[2]);
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    fn build_path(hdc: Hdc, segs: &[PathSegment], scale: f32) -> bool {
        unsafe {
            if BeginPath(hdc) == 0 {
                return false;
            }
        }
        let mut cur = (0.0f32, 0.0f32);
        for seg in segs {
            match *seg {
                PathSegment::MoveTo(p) => {
                    cur = (p.x, p.y);
                    unsafe {
                        MoveToEx(hdc, (p.x * scale).round() as i32, (p.y * scale).round() as i32, std::ptr::null_mut());
                    }
                }
                PathSegment::LineTo(p) => {
                    cur = (p.x, p.y);
                    unsafe {
                        LineTo(hdc, (p.x * scale).round() as i32, (p.y * scale).round() as i32);
                    }
                }
                PathSegment::QuadTo(q, p) => {
                    let c1 = (
                        cur.0 + 2.0 / 3.0 * (q.x - cur.0),
                        cur.1 + 2.0 / 3.0 * (q.y - cur.1),
                    );
                    let c2 = (
                        p.x + 2.0 / 3.0 * (q.x - p.x),
                        p.y + 2.0 / 3.0 * (q.y - p.y),
                    );
                    let pts = [
                        Pt { x: (c1.0 * scale).round() as i32, y: (c1.1 * scale).round() as i32 },
                        Pt { x: (c2.0 * scale).round() as i32, y: (c2.1 * scale).round() as i32 },
                        Pt { x: (p.x * scale).round() as i32, y: (p.y * scale).round() as i32 },
                    ];
                    unsafe {
                        PolyBezierTo(hdc, pts.as_ptr(), 3);
                    }
                    cur = (p.x, p.y);
                }
                PathSegment::CubicTo(c1, c2, p) => {
                    let pts = [
                        Pt { x: (c1.x * scale).round() as i32, y: (c1.y * scale).round() as i32 },
                        Pt { x: (c2.x * scale).round() as i32, y: (c2.y * scale).round() as i32 },
                        Pt { x: (p.x * scale).round() as i32, y: (p.y * scale).round() as i32 },
                    ];
                    unsafe {
                        PolyBezierTo(hdc, pts.as_ptr(), 3);
                    }
                    cur = (p.x, p.y);
                }
                PathSegment::Close => unsafe {
                    CloseFigure(hdc);
                },
            }
        }
        unsafe { EndPath(hdc) != 0 }
    }

    fn face_font(face: Face) -> (&'static str, i32, bool) {
        match face {
            Face::Mono | Face::MonoBold => (MONO_FAMILY, 400, false),
            Face::Math | Face::MathBig => (MATH_FAMILY, 400, false),
            Face::MathItalic => ("Times New Roman", 400, true),
            Face::SansBold | Face::SansBoldItalic => (SANS_FALLBACK, 700, matches!(face, Face::SansBoldItalic)),
            Face::SansItalic => (SANS_FAMILY, 400, true),
            Face::Sans => (SANS_FAMILY, 400, false),
        }
    }

    /// Draws one pass onto a 32-bit DIB filled with white (Opaque mask) or
    /// black (colour pass), returning the RGB bytes in RGBA channel order.
    fn render_pass(
        mem: Hdc,
        prims: &[Prim],
        header: &BitmapInfoHeader,
        w: i32,
        h: i32,
        scale: f32,
        over_white: bool,
    ) -> Option<Vec<u8>> {
        unsafe {
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(mem, header, DIB_RGB_COLORS, &mut bits, 0, 0);
        if bmp == 0 || bits.is_null() {
            return None;
        }
        let old_bmp = SelectObject(mem, bmp);
        PatBlt(
            mem,
            0,
            0,
            w,
            h,
            if over_white { WHITENESS } else { BLACKNESS },
        );
        SetBkMode(mem, TRANSPARENT);
        SetTextAlign(mem, TA_BASELINE);

        let mut font_cache: HashMap<(u8, i32, u8, u8), Handle> = HashMap::new();
        for prim in prims {
            match prim {
                Prim::Rect { x, y, w: rw, h: rh, color } => {
                    let brush = CreateSolidBrush(color_ref(*color, over_white));
                    if brush != 0 {
                        let x0 = (*x * scale).round() as i32;
                        let y0 = (*y * scale).round() as i32;
                        let x1 = ((*x + *rw) * scale).round() as i32;
                        let y1 = ((*y + *rh) * scale).round() as i32;
                        // PatBlt with a brush selected avoids the Rect struct ABI.
                        let old_brush = SelectObject(mem, brush);
                        PatBlt(mem, x0, y0, (x1 - x0).max(1), (y1 - y0).max(1), 0x00F0_0021);
                        SelectObject(mem, old_brush);
                        DeleteObject(brush);
                    }
                }
                Prim::Fill { segs, color } => {
                    let brush = CreateSolidBrush(color_ref(*color, over_white));
                    if brush != 0 && build_path(mem, segs, scale) {
                        let old_brush = SelectObject(mem, brush);
                        FillPath(mem);
                        SelectObject(mem, old_brush);
                        DeleteObject(brush);
                    }
                }
                Prim::Stroke { segs, width, color } => {
                    let pen = CreatePen(
                        PS_SOLID,
                        ((*width * scale).round() as i32).max(1),
                        color_ref(*color, over_white),
                    );
                    if pen != 0 && build_path(mem, segs, scale) {
                        let old_pen = SelectObject(mem, pen);
                        StrokePath(mem);
                        SelectObject(mem, old_pen);
                        DeleteObject(pen);
                    }
                }
                Prim::Text { x, y, size, color, face, content } => {
                    let (family, weight, italic) = face_font(*face);
                    let pixel_h = ((*size * scale).round() as i32).max(1);
                    let key = (*face as u8, pixel_h, weight as u8, italic as u8);
                    let font = *font_cache.entry(key).or_insert_with(|| {
                        let face_w: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
                        CreateFontW(
                            -pixel_h,
                            0,
                            0,
                            0,
                            weight,
                            if italic { 1 } else { 0 },
                            0,
                            0,
                            1, // DEFAULT_CHARSET
                            0,
                            0,
                            4, // ANTIALIASED_QUALITY (grayscale coverage, no subpixels)
                            0,
                            face_w.as_ptr(),
                        )
                    });
                    if font != 0 {
                        let old = SelectObject(mem, font);
                        SetTextColor(mem, color_ref(*color, over_white));
                        let wide: Vec<u16> = content.encode_utf16().collect();
                        ExtTextOutW(
                            mem,
                            (*x * scale).round() as i32,
                            (*y * scale).round() as i32,
                            0,
                            std::ptr::null(),
                            wide.as_ptr(),
                            wide.len() as u32,
                            std::ptr::null(),
                        );
                        SelectObject(mem, old);
                    }
                }
            }
        }
        for (_, font) in font_cache.drain() {
            DeleteObject(font);
        }
        SelectObject(mem, old_bmp);
        let count = (w as usize) * (h as usize) * 4;
        let bgra = std::slice::from_raw_parts(bits as *const u8, count);
        let mut rgb = vec![0u8; (w as usize) * (h as usize) * 3];
        for i in 0..(w as usize * h as usize) {
            rgb[i * 3] = bgra[i * 4 + 2];
            rgb[i * 3 + 1] = bgra[i * 4 + 1];
            rgb[i * 3 + 2] = bgra[i * 4];
        }
        DeleteObject(bmp);
        Some(rgb)
        }
    }

    /// Rasterizes vector ops into a transparent-background PNG. Two passes
    /// (over white and over black) recover per-pixel alpha so formulas and
    /// Mermaid diagrams carry no opaque background box into DOCX/RTF/WPS.
    pub fn rasterize_png(ops: &[Op], width: f32, height: f32, supersample: f32) -> Option<Vec<u8>> {
        let scale = supersample.clamp(1.0, 4.0);
        let w = ((width * scale).ceil() as i32).clamp(1, 12000);
        let h = ((height * scale).ceil() as i32).clamp(1, 12000);
        let mut prims = Vec::new();
        flatten(ops, Xf::ID, &mut prims);

        unsafe {
            let screen = GetDC(0);
            if screen == 0 {
                return None;
            }
            let mem = CreateCompatibleDC(screen);
            if mem == 0 {
                ReleaseDC(0, screen);
                return None;
            }
            let header = BitmapInfoHeader {
                size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                width: w,
                height: -h,
                planes: 1,
                bit_count: 32,
                compression: BI_RGB,
                size_image: 0,
                x_pels: 0,
                y_pels: 0,
                clr_used: 0,
                clr_important: 0,
            };
            let white = render_pass(mem, &prims, &header, w, h, scale, true);
            let black = render_pass(mem, &prims, &header, w, h, scale, false);
            DeleteDC(mem);
            ReleaseDC(0, screen);
            let (white, black) = match (white, black) {
                (Some(white), Some(black)) => (white, black),
                _ => return None,
            };

            let pixels = (w as usize) * (h as usize);
            let mut rgba = vec![0u8; pixels * 4];
            for i in 0..pixels {
                let wr = white[i * 3] as i32;
                let wg = white[i * 3 + 1] as i32;
                let wb = white[i * 3 + 2] as i32;
                let br = black[i * 3] as i32;
                let bg = black[i * 3 + 1] as i32;
                let bb = black[i * 3 + 2] as i32;
                // W - B is the background contribution: 255 for fully
                // transparent pixels, 0 for fully opaque ones.
                let diff = (wr - br).max(wg - bg).max(wb - bb).clamp(0, 255);
                let alpha = (255 - diff) as u32;
                if alpha == 0 {
                    continue;
                }
                let unpremultiply = |channel: i32| -> u8 {
                    ((channel as u32 * 255 + alpha / 2) / alpha).min(255) as u8
                };
                rgba[i * 4] = unpremultiply(br);
                rgba[i * 4 + 1] = unpremultiply(bg);
                rgba[i * 4 + 2] = unpremultiply(bb);
                rgba[i * 4 + 3] = alpha as u8;
            }

            let img = image::RgbaImage::from_raw(w as u32, h as u32, rgba)?;
            let mut cursor = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut cursor, image::ImageFormat::Png)
                .ok()?;
            Some(cursor.into_inner())
        }
    }
}

#[cfg(windows)]
fn run_ops_png(ops: &[Op], width: f32, height: f32) -> Option<Vec<u8>> {
    gdi_raster::rasterize_png(ops, width, height, 2.0)
}

#[cfg(not(windows))]
fn run_ops_png(_ops: &[Op], _width: f32, _height: f32) -> Option<Vec<u8>> {
    None
}

fn figure_png(fig: &Figure) -> Option<Vec<u8>> {
    run_ops_png(&fig.ops, fig.width, fig.height)
}

// ---------------------------------------------------------------------------
// HTML / print HTML (also feeds PDF via Edge)
// ---------------------------------------------------------------------------

fn css_font_stack() -> &'static str {
    "'Microsoft YaHei Light','Microsoft YaHei','Segoe UI',sans-serif"
}

fn html_runs(runs: &[Run], _base_dir: Option<&Path>) -> String {
    let mut out = String::new();
    for run in runs {
        if run.style.math {
            if let Some((svg, w, asc, desc)) = inline_math_figure(&run.text, BODY_PX) {
                out.push_str(&format!(
                    "<span class=\"math-inline\" style=\"display:inline-block;width:{}px;height:{}px;vertical-align:-{}px\">{}</span>",
                    fmt_num(w),
                    fmt_num(asc + desc),
                    fmt_num(desc * 0.75),
                    svg
                ));
            } else {
                let plain = crate::print::latex_plain(&run.text);
                out.push_str(&format!("<span class=\"math-inline\">{}</span>", esc_html(&plain)));
            }
            continue;
        }
        let mut text = esc_html(&run.text).replace('\n', "<br>");
        if run.style.code {
            text = format!("<code>{}</code>", text);
        }
        if run.style.bold {
            text = format!("<strong>{}</strong>", text);
        }
        if run.style.italic {
            text = format!("<em>{}</em>", text);
        }
        if run.style.strike {
            text = format!("<s>{}</s>", text);
        }
        if run.style.sup {
            text = format!("<sup>{}</sup>", text);
        }
        if run.style.sub {
            text = format!("<sub>{}</sub>", text);
        }
        if run.style.link {
            text = format!("<span class=\"link\">{}</span>", text);
        }
        out.push_str(&text);
    }
    out
}

fn html_li_marker(item: &ListItem, ordered: bool, index: usize, start: u64) -> String {
    if ordered {
        format!("{}.", item.number.unwrap_or(start.saturating_add(index as u64)))
    } else {
        const BULLETS: [&str; 3] = ["\u{2022}", "\u{25CB}", "\u{25A0}"];
        BULLETS[item.level % BULLETS.len()].to_string()
    }
}

fn html_blocks(doc: &Document, base_dir: Option<&Path>, content_w: f32) -> String {
    let mut out = String::new();
    for block in &doc.blocks {
        let align = block.align;
        match &block.kind {
            BlockKind::Heading { level, runs } => {
                let lv = (*level).clamp(1, 6);
                out.push_str(&format!(
                    "<h{lv} class=\"h{}\" style=\"text-align:{}\">{}</h{lv}>\n",
                    lv.min(4),
                    align_css(align),
                    html_runs(runs, base_dir)
                ));
            }
            BlockKind::Paragraph { runs } => {
                out.push_str(&format!(
                    "<p style=\"text-align:{}\">{}</p>\n",
                    align_css(align),
                    html_runs(runs, base_dir)
                ));
            }
            BlockKind::Quote { runs } => {
                out.push_str(&format!(
                    "<blockquote style=\"text-align:{}\">{}</blockquote>\n",
                    align_css(align),
                    html_runs(runs, base_dir)
                ));
            }
            BlockKind::List { ordered, start, items } => {
                for (index, item) in items.iter().enumerate() {
                    let left = (item.level + 1) as f32 * LIST_INDENT_PX;
                    let marker = html_li_marker(item, *ordered, index, *start);
                    out.push_str(&format!(
                        "<div class=\"li\" style=\"margin-left:{}px;\"><span class=\"li-mark\">{}</span>{}</div>\n",
                        fmt_num(left),
                        esc_html(&marker),
                        html_runs(&item.runs, base_dir)
                    ));
                }
            }
            BlockKind::Table(table) => {
                out.push_str(&html_table(table));
            }
            BlockKind::Rule => {
                out.push_str("<div class=\"rule\"></div>\n");
            }
            BlockKind::Image { src, alt } => {
                if let Some(img) = resolve_image(src, base_dir) {
                    let disp_w = img.w as f32;
                    let disp_h = img.h as f32;
                    let uri = format!("data:{};base64,{}", img.mime, base64_encode(&img.bytes));
                    out.push_str(&format!(
                        "<div class=\"figure\" style=\"text-align:{}\"><img src=\"{}\" alt=\"{}\" width=\"{}\" height=\"{}\"></div>\n",
                        align_css(align),
                        uri,
                        esc_html(alt),
                        img.w,
                        img.h
                    ));
                    let _ = (disp_w, disp_h);
                } else if !alt.trim().is_empty() {
                    out.push_str(&format!(
                        "<p class=\"image-missing\" style=\"text-align:{}\">[图片] {}</p>\n",
                        align_css(align),
                        esc_html(alt)
                    ));
                }
            }
            other => {
                if let Some(fig) = figure_for_block(other, block.scale, content_w) {
                    out.push_str(&format!("<div class=\"figure\">{}</div>\n", fig.svg));
                } else {
                    match other {
                        BlockKind::Code { lang, text } => {
                            out.push_str(&format!(
                                "<pre class=\"code\"><code>{}</code></pre>\n",
                                html_code_block(lang, text)
                            ));
                        }
                        BlockKind::RawHtml { html } => {
                            out.push_str(&format!(
                                "<pre class=\"raw-html\">{}</pre>\n",
                                esc_html(html)
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    out
}

fn html_table(table: &TableBlock) -> String {
    let cols = table
        .header
        .len()
        .max(table.rows.iter().map(|r| r.len()).max().unwrap_or(0))
        .max(1);
    let mut out = String::new();
    out.push_str("<table>");
    if !table.header.is_empty() {
        out.push_str("<thead><tr>");
        for col in 0..cols {
            let cell = table.header.get(col).cloned().unwrap_or_default();
            let a = table.aligns.get(col).copied().unwrap_or(Align::Left);
            out.push_str(&format!(
                "<th style=\"text-align:{}\">{}</th>",
                align_css(a),
                html_runs(&cell, None)
            ));
        }
        out.push_str("</tr></thead>");
    }
    out.push_str("<tbody>");
    for row in &table.rows {
        out.push_str("<tr>");
        for col in 0..cols {
            let cell = row.get(col).cloned().unwrap_or_default();
            let a = table.aligns.get(col).copied().unwrap_or(Align::Left);
            out.push_str(&format!(
                "<td style=\"text-align:{}\">{}</td>",
                align_css(a),
                html_runs(&cell, None)
            ));
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table>\n");
    out
}

/// Render HTML matching the editor's rendered page. `for_print` emits the
/// `@page` rule used by Edge→PDF and removes screen chrome.
pub fn html(
    doc: &Document,
    title: &str,
    page: &PageSetup,
    base_dir: Option<&Path>,
    for_print: bool,
) -> String {
    frust_markdown_editor::register_system_fonts();
    let m = page.metrics();
    let content_w = m.content_width_px.max(80.0);
    let body = html_blocks(doc, base_dir, content_w);
    let mh = |px: f32| px * 25.4 / 96.0;
    let page_rule = format!(
        "@page{{size:{:.2}mm {:.2}mm;margin:{:.2}mm {:.2}mm {:.2}mm {:.2}mm;}}",
        m.width_mm,
        m.height_mm,
        mh(m.margin_top_px),
        mh(m.margin_right_px),
        mh(m.margin_bottom_px),
        mh(m.margin_left_px)
    );
    let sheet_css = if for_print {
        ".sheet{width:auto;max-width:none;margin:0;padding:0;background:#fff;box-shadow:none;border-radius:0;}"
            .to_string()
    } else {
        format!(
            ".sheet{{width:{:.2}mm;min-height:{:.2}mm;box-sizing:border-box;margin:24px auto;padding:{:.2}px {:.2}px {:.2}px {:.2}px;background:#fff;box-shadow:0 2px 14px rgba(15,23,42,.12);border-radius:2px;}}",
            m.width_mm,
            m.height_mm,
            m.margin_top_px,
            m.margin_right_px,
            m.margin_bottom_px,
            m.margin_left_px
        )
    };
    let print_sheet = if for_print {
        ""
    } else {
        "@media print{.sheet{width:auto;max-width:none;margin:0;padding:0;box-shadow:none;border-radius:0;}}"
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN"><head><meta charset="utf-8"><title>{title}</title>
<style>
html,body{{margin:0;padding:0;background:{bg};color:#{ink};}}
body{{font-family:{sans};font-size:{body_px}px;line-height:{body_line}px;color:#{ink};-webkit-print-color-adjust:exact;print-color-adjust:exact;}}
.sheet{{color:#{ink};font-family:{sans};font-size:{body_px}px;line-height:{body_line}px;}}
{sheet_css}
p{{margin:0 0 {body_after}px;line-height:{body_line}px;}}
h1,h2,h3,h4,h5,h6{{font-weight:700;color:#{ink};font-family:{sans};}}
.h1{{font-size:30px;line-height:39px;margin:{h1_before}px 0 {h1_after}px;}}
.h2{{font-size:23px;line-height:30px;margin:{h2_before}px 0 {h2_after}px;}}
.h3,.h4{{font-size:19px;line-height:25px;margin:{h3_before}px 0 {h3_after}px;}}
blockquote{{margin:0 0 {body_after}px;padding:0 0 0 {quote_pad}px;border-left:3px solid #{accent};color:#{ink};line-height:{body_line}px;}}
blockquote p{{margin:0;}}
ul,ol{{margin:0 0 {body_after}px;padding-left:{list_indent}px;}}
li{{margin:0 0 {body_after}px;line-height:{body_line}px;}}
.li{{margin-bottom:{body_after}px;line-height:{body_line}px;}}
.li-mark{{display:inline-block;width:24px;margin-left:-32px;margin-right:8px;text-align:right;}}
code{{font-family:'SimHei','Consolas',monospace;font-size:1em;background:#{code_bg};padding:0 2px;}}
pre.code,pre.raw-html{{margin:0 0 {code_after}px;padding:{code_pad}px;background:#{code_bg};color:#{ink};font-family:'SimHei','Consolas',monospace;font-size:{code_px}px;line-height:{code_line}px;white-space:pre-wrap;word-break:break-word;overflow-wrap:anywhere;border:0;border-radius:0;}}
pre.raw-html{{color:#{muted};}}
strong{{font-weight:700;}}
em{{font-style:italic;}}
s{{text-decoration:line-through;}}
sup{{font-size:.72em;vertical-align:super;line-height:0;}}
sub{{font-size:.72em;vertical-align:sub;line-height:0;}}
.link{{color:#{link};}}
.math-inline{{font-style:normal;}}
.math-inline svg{{display:block;}}
.figure{{display:block;text-align:center;margin:0 0 {body_after}px;line-height:0;}}
.figure svg{{max-width:100%;height:auto;display:inline-block;}}
.figure img{{max-width:100%;height:auto;display:inline-block;}}
.image-missing{{color:#{muted};font-size:12.5px;text-align:center;}}
table{{border-collapse:collapse;table-layout:fixed;width:100%;margin:0 0 {body_after}px;font-size:{body_px}px;line-height:{body_line}px;}}
th,td{{border:1px solid #{grid};padding:{cell_pad_y}px {cell_pad_x}px;vertical-align:top;line-height:{body_line}px;word-wrap:break-word;overflow-wrap:anywhere;}}
th{{background:#{thead};font-weight:700;}}
.rule{{height:26px;margin:0 0 {body_after}px;position:relative;}}
.rule::after{{content:"";position:absolute;left:0;right:0;top:13px;border-top:1px solid #{rule};}}
{page_rule}
@media print{{
html,body{{background:#fff;}}
{print_sheet}
thead{{display:table-header-group;}}
tr,.figure,pre.code,table,.li{{break-inside:avoid;page-break-inside:avoid;}}
h1,h2,h3,h4,h5,h6{{break-after:avoid;page-break-after:avoid;}}
p{{orphans:2;widows:2;}}
}}
</style></head><body><div class="sheet">
{body}</div></body></html>"#,
        bg = if for_print { "#fff" } else { "#eef1f5" },
        ink = INK_HEX,
        accent = ACCENT_HEX,
        grid = GRID_HEX,
        rule = RULE_HEX,
        thead = TABLE_HEAD_HEX,
        code_bg = CODE_BG_HEX,
        muted = MUTED_HEX,
        link = LINK_HEX,
        sans = css_font_stack(),
        body_px = fmt_num(BODY_PX),
        body_line = fmt_num(BODY_LINE_PX),
        body_after = fmt_num(BODY_AFTER_PX),
        h1_before = fmt_num(30.0 * 0.5),
        h1_after = fmt_num(30.0 * 0.35),
        h2_before = fmt_num(23.0 * 0.5),
        h2_after = fmt_num(23.0 * 0.35),
        h3_before = fmt_num(19.0 * 0.5),
        h3_after = fmt_num(19.0 * 0.35),
        quote_pad = fmt_num(QUOTE_INDENT_PX - 3.0),
        list_indent = fmt_num(LIST_INDENT_PX),
        code_after = fmt_num(CODE_AFTER_PX),
        code_pad = fmt_num(CODE_PAD_PX),
        code_px = fmt_num(CODE_PX),
        code_line = fmt_num(CODE_LINE_PX),
        cell_pad_x = fmt_num(TABLE_PAD_X_PX),
        cell_pad_y = fmt_num(TABLE_PAD_Y_PX),
        title = esc_html(title),
    )
}

// ---------------------------------------------------------------------------
// DOCX (OOXML) with real fonts, spacing, images, figures and tables
// ---------------------------------------------------------------------------

struct DocxMedia {
    rel_id: String,
    name: String,
    ext: String,
    mime: String,
    bytes: Vec<u8>,
}

struct DocxBuilder<'a> {
    base_dir: Option<&'a Path>,
    content_w: f32,
    media: Vec<DocxMedia>,
    next_pic: u32,
    figure_cache: HashMap<String, Option<(Vec<u8>, f32, f32)>>,
}

fn docx_fonts(font: &str) -> String {
    format!(
        "<w:rFonts w:ascii=\"{font}\" w:hAnsi=\"{font}\" w:eastAsia=\"{font}\" w:cs=\"{font}\"/>"
    )
}

fn docx_escape_text(text: &str) -> String {
    let mut out = String::new();
    for (i, part) in text.split('\n').enumerate() {
        if i > 0 {
            out.push_str("<w:br/>");
        }
        for (j, chunk) in part.split('\t').enumerate() {
            if j > 0 {
                out.push_str("<w:tab/>");
            }
            out.push_str(&esc_xml(chunk));
        }
    }
    out
}

fn docx_code_runs(language: &str, text: &str) -> String {
    let mut out = String::new();
    for (piece, color) in code_segments(language, text) {
        let hex = color
            .map(rgb_hex)
            .unwrap_or_else(|| INK_HEX.to_string());
        let mut body = String::new();
        for (line_index, line) in piece.split('\n').enumerate() {
            if line_index > 0 {
                body.push_str("<w:br/>");
            }
            for (tab_index, chunk) in line.split('\t').enumerate() {
                if tab_index > 0 {
                    body.push_str("<w:tab/>");
                }
                if !chunk.is_empty() {
                    body.push_str(&format!(
                        "<w:t xml:space=\"preserve\">{}</w:t>",
                        esc_xml(chunk)
                    ));
                }
            }
        }
        if body.is_empty() {
            body.push_str("<w:t xml:space=\"preserve\"></w:t>");
        }
        out.push_str(&format!(
            "<w:r><w:rPr>{}<w:color w:val=\"{hex}\"/><w:sz w:val=\"{}\"/><w:szCs w:val=\"{}\"/></w:rPr>{body}</w:r>",
            docx_fonts(MONO_FAMILY),
            half_pt(CODE_PX),
            half_pt(CODE_PX)
        ));
    }
    out
}

fn docx_runs_styled(
    runs: &[Run],
    size_px: f32,
    default_font: &str,
    force_bold: bool,
    force_italic: bool,
) -> String {
    let mut out = String::new();
    for run in runs {
        let font = if run.style.math {
            MATH_FAMILY
        } else if run.style.code {
            MONO_FAMILY
        } else {
            default_font
        };
        let mut props = String::new();
        props.push_str(&docx_fonts(font));
        if force_bold || run.style.bold {
            props.push_str("<w:b/>");
        }
        if force_italic || run.style.italic || run.style.math {
            props.push_str("<w:i/>");
        }
        if run.style.strike {
            props.push_str("<w:strike/>");
        }
        if run.style.sup {
            props.push_str("<w:vertAlign w:val=\"superscript\"/>");
        }
        if run.style.sub {
            props.push_str("<w:vertAlign w:val=\"subscript\"/>");
        }
        let color = if run.style.link { LINK_HEX } else { INK_HEX };
        props.push_str(&format!("<w:color w:val=\"{color}\"/>"));
        if run.style.link {
            props.push_str("<w:u w:val=\"single\"/>");
        }
        if run.style.code {
            props.push_str(&format!(
                "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{CODE_BG_HEX}\"/>"
            ));
        }
        props.push_str(&format!(
            "<w:sz w:val=\"{}\"/><w:szCs w:val=\"{}\"/>",
            half_pt(size_px),
            half_pt(size_px)
        ));
        let text = if run.style.math {
            crate::print::latex_plain(&run.text)
        } else {
            run.text.clone()
        };
        out.push_str(&format!(
            "<w:r><w:rPr>{props}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>",
            docx_escape_text(&text)
        ));
    }
    out
}

fn docx_para_props(
    align: Align,
    before_px: f32,
    after_px: f32,
    line_px: f32,
    left_twips: i32,
    hanging_twips: i32,
    include_shading: Option<&str>,
    border_left: bool,
) -> String {
    let mut p = String::new();
    if border_left {
        p.push_str(&format!(
            "<w:pBdr><w:left w:val=\"single\" w:sz=\"18\" w:space=\"8\" w:color=\"{ACCENT_HEX}\"/></w:pBdr>"
        ));
    }
    if let Some(fill) = include_shading {
        p.push_str(&format!(
            "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{fill}\"/>"
        ));
    }
    p.push_str(&format!(
        "<w:spacing w:before=\"{}\" w:after=\"{}\" w:line=\"{}\" w:lineRule=\"exact\"/>",
        tw(before_px),
        tw(after_px),
        tw(line_px)
    ));
    if left_twips > 0 || hanging_twips > 0 {
        p.push_str(&format!(
            "<w:ind w:left=\"{}\" w:hanging=\"{}\"/>",
            left_twips, hanging_twips
        ));
        if hanging_twips > 0 {
            p.push_str(&format!(
                "<w:tabs><w:tab w:val=\"left\" w:pos=\"{}\"/></w:tabs>",
                left_twips
            ));
        }
    }
    p.push_str(&format!("<w:jc w:val=\"{}\"/>", align_docx(align)));
    p
}

impl<'a> DocxBuilder<'a> {
    fn new(base_dir: Option<&'a Path>, content_w: f32) -> Self {
        Self {
            base_dir,
            content_w,
            media: Vec::new(),
            next_pic: 0,
            figure_cache: HashMap::new(),
        }
    }

    fn add_media(&mut self, bytes: Vec<u8>, ext: &str) -> String {
        let id = self.media.len() + 1;
        let rel_id = format!("rIdImg{id}");
        let mime = match ext {
            "png" => "image/png",
            "jpeg" | "jpg" => "image/jpeg",
            "gif" => "image/gif",
            "bmp" => "image/bmp",
            _ => "application/octet-stream",
        }
        .to_string();
        let name = format!("media/image{id}.{ext}");
        self.media.push(DocxMedia {
            rel_id: rel_id.clone(),
            name,
            ext: ext.to_string(),
            mime,
            bytes,
        });
        rel_id
    }

    fn image_xml(&mut self, rel_id: &str, disp_w: f32, disp_h: f32, lower_px: f32) -> String {
        self.next_pic += 1;
        let id = self.next_pic;
        let cx = emu(disp_w);
        let cy = emu(disp_h);
        let rpr = if lower_px > 0.01 {
            format!("<w:rPr><w:position w:val=\"{}\"/></w:rPr>", -half_pt(lower_px))
        } else {
            String::new()
        };
        format!(
            "<w:r>{rpr}<w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/><wp:docPr id=\"{id}\" name=\"DocLite Image {id}\"/><wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" noChangeAspect=\"1\"/></wp:cNvGraphicFramePr><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"image{id}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{rel_id}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
        )
    }

    fn runs_xml(
        &mut self,
        runs: &[Run],
        size_px: f32,
        default_font: &str,
        force_bold: bool,
        force_italic: bool,
    ) -> String {
        let mut out = String::new();
        let mut buf: Vec<Run> = Vec::new();
        let flush = |out: &mut String, buf: &mut Vec<Run>| {
            if !buf.is_empty() {
                out.push_str(&docx_runs_styled(buf, size_px, default_font, force_bold, force_italic));
                buf.clear();
            }
        };
        for run in runs {
            if run.style.math {
                if let Some((png, w, h, desc)) = inline_math_png(&run.text, size_px) {
                    flush(&mut out, &mut buf);
                    let rel = self.add_media(png, "png");
                    out.push_str(&self.image_xml(&rel, w, h, desc));
                    continue;
                }
            }
            buf.push(run.clone());
        }
        flush(&mut out, &mut buf);
        out
    }

    fn figure_asset(&mut self, block: &BlockKind, scale: f32) -> Option<(String, f32, f32)> {
        let key = match block {
            BlockKind::Math { latex, .. } => format!("math\u{1}{latex}\u{1}{scale:.3}"),
            BlockKind::Mermaid { code } => format!("mermaid\u{1}{code}\u{1}{scale:.3}"),
            BlockKind::Code { lang, text } => format!("{lang}\u{1}{text}\u{1}{scale:.3}"),
            _ => return None,
        };
        if let Some(hit) = self.figure_cache.get(&key).cloned() {
            let (png, w, h) = hit?;
            let rel = self.add_media(png, "png");
            return Some((rel, w, h));
        }
        let fig = figure_for_block(block, scale, self.content_w)?;
        let rendered = figure_png(&fig).map(|png| (png, fig.width, fig.height));
        self.figure_cache.insert(key, rendered.clone());
        let (png, w, h) = rendered?;
        let rel = self.add_media(png, "png");
        Some((rel, w, h))
    }

    fn figure_paragraph(&mut self, block: &Block) -> Option<String> {
        let (rel, w, h) = self.figure_asset(&block.kind, block.scale)?;
        let drawing = self.image_xml(&rel, w, h, 0.0);
        Some(format!(
            "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"{}\" w:line=\"240\" w:lineRule=\"auto\"/><w:jc w:val=\"center\"/></w:pPr>{drawing}</w:p>",
            tw(CODE_AFTER_PX)
        ))
    }

    fn paragraph_with_drawing(&mut self, rel: &str, w: f32, h: f32, align: Align) -> String {
        let drawing = self.image_xml(rel, w, h, 0.0);
        format!(
            "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"{}\" w:line=\"240\" w:lineRule=\"auto\"/><w:jc w:val=\"{}\"/></w:pPr>{drawing}</w:p>",
            tw(BODY_AFTER_PX),
            align_docx(align)
        )
    }

    fn image_paragraph(&mut self, src: &str, alt: &str, align: Align) -> String {
        if let Some(img) = resolve_image(src, self.base_dir) {
            let max_w = self.content_w;
            let scale = (max_w / img.w as f32).min(1.0);
            let w = img.w as f32 * scale;
            let h = img.h as f32 * scale;
            let rel = self.add_media(img.bytes, &img.ext);
            return self.paragraph_with_drawing(&rel, w, h, align);
        }
        if alt.trim().is_empty() {
            return String::new();
        }
        format!(
            "<w:p><w:pPr>{}</w:pPr><w:r><w:rPr>{}<w:color w:val=\"{MUTED_HEX}\"/><w:sz w:val=\"{}\"/></w:rPr><w:t>[图片] {}</w:t></w:r></w:p>",
            docx_para_props(align, 0.0, BODY_AFTER_PX, BODY_LINE_PX, 0, 0, None, false),
            docx_fonts(SANS_FAMILY),
            half_pt(CODE_PX),
            esc_xml(alt)
        )
    }

    fn list_item_paragraph(&mut self, item: &ListItem, ordered: bool, index: usize, start: u64) -> String {
        let marker = if ordered {
            format!("{}.", item.number.unwrap_or(start.saturating_add(index as u64)))
        } else {
            const BULLETS: [&str; 3] = ["\u{2022}", "\u{25CB}", "\u{25A0}"];
            BULLETS[item.level % BULLETS.len()].to_string()
        };
        let left = tw((item.level + 1) as f32 * LIST_INDENT_PX);
        let hanging = tw(22.0);
        let line = runs_line_px(&item.runs, BODY_LINE_PX, BODY_PX);
        let p = docx_para_props(Align::Left, 0.0, BODY_AFTER_PX, line, left, hanging, None, false);
        let runs_xml = self.runs_xml(&item.runs, BODY_PX, SANS_FAMILY, false, false);
        format!(
            "<w:p><w:pPr>{p}</w:pPr><w:r><w:rPr>{}<w:b/><w:color w:val=\"{INK_HEX}\"/><w:sz w:val=\"{}\"/><w:szCs w:val=\"{}\"/></w:rPr><w:t>{}</w:t><w:tab/></w:r>{}</w:p>",
            docx_fonts(SANS_FAMILY),
            half_pt(BODY_PX),
            half_pt(BODY_PX),
            esc_xml(&marker),
            runs_xml
        )
    }

    fn table_xml(&mut self, table: &TableBlock) -> String {
        let cols = table
            .header
            .len()
            .max(table.rows.iter().map(|r| r.len()).max().unwrap_or(0))
            .max(1);
        let total_tw = tw(self.content_w);
        let col_tw = (total_tw / cols as i32).max(200);
        let mut out = String::new();
        out.push_str("<w:tbl><w:tblPr>");
        out.push_str(&format!(
            "<w:tblW w:w=\"{total_tw}\" w:type=\"dxa\"/><w:jc w:val=\"left\"/>"
        ));
        out.push_str("<w:tblBorders>");
        for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
            out.push_str(&format!(
                "<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"{GRID_HEX}\"/>"
            ));
        }
        out.push_str("</w:tblBorders>");
        out.push_str("<w:tblLayout w:type=\"fixed\"/>");
        out.push_str(&format!(
            "<w:tblCellMar><w:top w:w=\"{}\" w:type=\"dxa\"/><w:left w:w=\"{}\" w:type=\"dxa\"/><w:bottom w:w=\"{}\" w:type=\"dxa\"/><w:right w:w=\"{}\" w:type=\"dxa\"/></w:tblCellMar>",
            tw(TABLE_PAD_Y_PX),
            tw(TABLE_PAD_X_PX),
            tw(TABLE_PAD_Y_PX),
            tw(TABLE_PAD_X_PX)
        ));
        out.push_str("</w:tblPr><w:tblGrid>");
        for _ in 0..cols {
            out.push_str(&format!("<w:gridCol w:w=\"{col_tw}\"/>"));
        }
        out.push_str("</w:tblGrid>");

        let mut rows: Vec<(&Vec<Vec<Run>>, bool)> = Vec::new();
        if !table.header.is_empty() {
            rows.push((&table.header, true));
        }
        for row in &table.rows {
            rows.push((row, false));
        }
        for (row, header) in rows {
            out.push_str("<w:tr><w:trPr><w:cantSplit/>");
            if header {
                out.push_str("<w:tblHeader/>");
            }
            out.push_str("</w:trPr>");
            for col in 0..cols {
                let cell = row.get(col).cloned().unwrap_or_default();
                let a = table.aligns.get(col).copied().unwrap_or(Align::Left);
                out.push_str("<w:tc><w:tcPr>");
                out.push_str(&format!("<w:tcW w:w=\"{col_tw}\" w:type=\"dxa\"/>"));
                if header {
                    out.push_str(&format!(
                        "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{TABLE_HEAD_HEX}\"/>"
                    ));
                }
                out.push_str("</w:tcPr><w:p><w:pPr>");
                let line = runs_line_px(&cell, BODY_LINE_PX, BODY_PX);
                out.push_str(&docx_para_props(a, 0.0, 0.0, line, 0, 0, None, false));
                out.push_str("</w:pPr>");
                out.push_str(&self.runs_xml(&cell, BODY_PX, SANS_FAMILY, header, false));
                out.push_str("</w:p></w:tc>");
            }
            out.push_str("</w:tr>");
        }
        out.push_str("</w:tbl>");
        out.push_str("<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"1\" w:lineRule=\"exact\"/></w:pPr></w:p>");
        out
    }

    fn block_xml(&mut self, block: &Block) -> String {
        let align = block.align;
        match &block.kind {
            BlockKind::Heading { level, runs } => {
                let (_idx, size, line, before, after) = heading_metrics(*level);
                let line = runs_line_px(runs, line, size);
                let p = docx_para_props(align, before, after, line, 0, 0, None, false);
                let heading_font = SANS_FALLBACK;
                let runs_xml = self.runs_xml(runs, size, heading_font, true, false);
                format!("<w:p><w:pPr>{p}</w:pPr>{runs_xml}</w:p>")
            }
            BlockKind::Paragraph { runs } => {
                let line = runs_line_px(runs, BODY_LINE_PX, BODY_PX);
                let p = docx_para_props(align, 0.0, BODY_AFTER_PX, line, 0, 0, None, false);
                let runs_xml = self.runs_xml(runs, BODY_PX, SANS_FAMILY, false, false);
                format!("<w:p><w:pPr>{p}</w:pPr>{runs_xml}</w:p>")
            }
            BlockKind::Quote { runs } => {
                let left = tw(QUOTE_INDENT_PX);
                let line = runs_line_px(runs, BODY_LINE_PX, BODY_PX);
                let p = docx_para_props(align, 0.0, BODY_AFTER_PX, line, left, 0, None, true);
                let runs_xml = self.runs_xml(runs, BODY_PX, SANS_FAMILY, false, false);
                format!("<w:p><w:pPr>{p}</w:pPr>{runs_xml}</w:p>")
            }
            BlockKind::List { ordered, start, items } => {
                let mut out = String::new();
                for (i, item) in items.iter().enumerate() {
                    out.push_str(&self.list_item_paragraph(item, *ordered, i, *start));
                }
                out
            }
            BlockKind::Table(table) => self.table_xml(table),
            BlockKind::Rule => format!(
                "<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"8\" w:space=\"1\" w:color=\"{RULE_HEX}\"/></w:pBdr><w:spacing w:before=\"{}\" w:after=\"{}\" w:line=\"20\" w:lineRule=\"exact\"/></w:pPr></w:p>",
                tw(12.0),
                tw(BODY_AFTER_PX)
            ),
            BlockKind::Image { src, alt } => self.image_paragraph(src, alt, align),
            BlockKind::Math { .. } | BlockKind::Mermaid { .. } => {
                if let Some(p) = self.figure_paragraph(block) {
                    return p;
                }
                fallback_paragraph(&block.kind)
            }
            BlockKind::Code { lang, text } => {
                if let Some(p) = self.figure_paragraph(block) {
                    return p;
                }
                let _ = lang;
                let p = format!(
                    "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{CODE_BG_HEX}\"/><w:spacing w:before=\"{}\" w:after=\"{}\" w:line=\"{}\" w:lineRule=\"exact\"/><w:ind w:left=\"{}\" w:right=\"{}\"/>",
                    tw(CODE_PAD_PX),
                    tw(CODE_AFTER_PX),
                    tw(CODE_LINE_PX),
                    tw(CODE_PAD_PX),
                    tw(CODE_PAD_PX)
                );
                format!(
                    "<w:p><w:pPr>{p}</w:pPr>{}</w:p>",
                    docx_code_runs(lang, text)
                )
            }
            BlockKind::RawHtml { html } => {
                let p = format!(
                    "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{CODE_BG_HEX}\"/><w:spacing w:before=\"{}\" w:after=\"{}\" w:line=\"{}\" w:lineRule=\"exact\"/><w:ind w:left=\"{}\" w:right=\"{}\"/>",
                    tw(CODE_PAD_PX),
                    tw(CODE_AFTER_PX),
                    tw(CODE_LINE_PX),
                    tw(CODE_PAD_PX),
                    tw(CODE_PAD_PX)
                );
                format!(
                    "<w:p><w:pPr>{p}</w:pPr><w:r><w:rPr>{}<w:color w:val=\"{MUTED_HEX}\"/><w:sz w:val=\"{}\"/><w:szCs w:val=\"{}\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                    docx_fonts(MONO_FAMILY),
                    half_pt(CODE_PX),
                    half_pt(CODE_PX),
                    docx_escape_text(html)
                )
            }
        }
    }

    fn into_files(mut self, mut document: String) -> Vec<u8> {
        if let Some(m) = document.strip_suffix("</w:body></w:document>") {
            let _ = m;
        }
        // Ensure media relationships + content types.
        let mut exts = std::collections::BTreeSet::new();
        for med in &self.media {
            exts.insert((med.ext.clone(), med.mime.clone()));
        }
        let mut content_types = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>",
        );
        for (ext, mime) in exts {
            content_types.push_str(&format!(
                "<Default Extension=\"{}\" ContentType=\"{}\"/>",
                esc_xml(&ext),
                esc_xml(&mime)
            ));
        }
        content_types.push_str("<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>");
        let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
        let mut files: Vec<(String, Vec<u8>)> = vec![
            ("[Content_Types].xml".to_string(), content_types.into_bytes()),
            ("_rels/.rels".to_string(), rels.as_bytes().to_vec()),
        ];
        if !self.media.is_empty() {
            let mut doc_rels = String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
            );
            for med in &self.media {
                doc_rels.push_str(&format!(
                    "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{}\"/>",
                    esc_xml(&med.rel_id),
                    esc_xml(&med.name)
                ));
            }
            doc_rels.push_str("</Relationships>");
            files.push((
                "word/_rels/document.xml.rels".to_string(),
                doc_rels.into_bytes(),
            ));
            for med in self.media.drain(..) {
                files.push((format!("word/{}", med.name), med.bytes));
            }
        }
        files.push(("word/document.xml".to_string(), document.into_bytes()));
        crate::export::zip_store_local(&files)
    }
}

fn fallback_paragraph(kind: &BlockKind) -> String {
    let (text, mono) = match kind {
        BlockKind::Math { latex, .. } => (crate::print::latex_plain(latex.trim()), true),
        BlockKind::Mermaid { code } => (code.clone(), true),
        BlockKind::Code { text, .. } => (text.clone(), true),
        _ => (String::new(), false),
    };
    if text.is_empty() {
        return String::new();
    }
    if mono {
        format!(
            "<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"{}\" w:line=\"{}\" w:lineRule=\"exact\"/></w:pPr><w:r><w:rPr>{}<w:color w:val=\"{INK_HEX}\"/><w:sz w:val=\"{}\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            tw(CODE_AFTER_PX),
            tw(CODE_LINE_PX),
            docx_fonts(MONO_FAMILY),
            half_pt(CODE_PX),
            docx_escape_text(&text)
        )
    } else {
        String::new()
    }
}

fn sect_pr(page: &PageSetup) -> String {
    let m = page.metrics();
    let w = tw(m.width_mm / 25.4 * 96.0);
    let h = tw(m.height_mm / 25.4 * 96.0);
    let orient = if page.landscape { " w:orient=\"landscape\"" } else { "" };
    format!(
        "<w:sectPr><w:pgSz w:w=\"{w}\" w:h=\"{h}\"{orient}/><w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr>",
        tw(m.margin_top_px),
        tw(m.margin_right_px),
        tw(m.margin_bottom_px),
        tw(m.margin_left_px)
    )
}

/// Build a DOCX package matching the rendered page.
pub fn docx(doc: &Document, page: &PageSetup, base_dir: Option<&Path>) -> Vec<u8> {
    frust_markdown_editor::register_system_fonts();
    let m = page.metrics();
    let content_w = m.content_width_px.max(80.0);
    let mut builder = DocxBuilder::new(base_dir, content_w);
    let mut body = String::new();
    for block in &doc.blocks {
        body.push_str(&builder.block_xml(block));
    }
    body.push_str(&sect_pr(page));
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><w:body>{body}</w:body></w:document>"
    );
    builder.into_files(document)
}

// ---------------------------------------------------------------------------
// RTF (used for .doc, .rtf and WPS-compatible .wps exports)
// ---------------------------------------------------------------------------

fn rtf_escape(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\n' => out.push_str("\\line "),
            '\t' => out.push_str("\\tab "),
            c if (c as u32) < 128 => out.push(c),
            c => {
                let code = c as u32;
                if code <= 0xffff {
                    let signed = if code > 0x7fff { code as i32 - 0x10000 } else { code as i32 };
                    out.push_str(&format!("\\u{signed}?"));
                } else {
                    let v = code - 0x10000;
                    let hi = 0xd800 + (v >> 10);
                    let lo = 0xdc00 + (v & 0x3ff);
                    let his = hi as i32 - 0x10000;
                    let los = lo as i32 - 0x10000;
                    out.push_str(&format!("\\u{his}?\\u{los}?"));
                }
            }
        }
    }
    out
}

fn rtf_runs_styled(
    runs: &[Run],
    size_px: f32,
    force_bold: bool,
    force_italic: bool,
) -> String {
    let mut out = String::new();
    for run in runs {
        let mut open = String::new();
        let mut close = String::new();
        if run.style.math {
            open.push_str("{\\f2\\i ");
            close.insert_str(0, "}");
        }
        if run.style.code {
            open.push_str("{\\f1\\highlight5 ");
            close.insert_str(0, "}");
        }
        if run.style.link {
            open.push_str("{\\cf7\\ul ");
            close.insert_str(0, "}");
        }
        if force_bold || run.style.bold {
            open.push_str("\\b ");
            close.push_str("\\b0 ");
        }
        if force_italic || run.style.italic {
            open.push_str("\\i ");
            close.push_str("\\i0 ");
        }
        if run.style.strike {
            open.push_str("\\strike ");
            close.push_str("\\strike0 ");
        }
        if run.style.sup {
            open.push_str("{\\super ");
            close.insert_str(0, "}");
        }
        if run.style.sub {
            open.push_str("{\\sub ");
            close.insert_str(0, "}");
        }
        let text = if run.style.math {
            crate::print::latex_plain(&run.text)
        } else {
            run.text.clone()
        };
        let _ = size_px;
        out.push_str(&open);
        out.push_str(&rtf_escape(&text));
        out.push_str(&close);
    }
    out
}

fn rtf_image(asset: &ImageAsset, max_w: f32) -> Option<String> {
    let blip = match asset.ext.as_str() {
        "png" => "\\pngblip",
        "jpeg" | "jpg" => "\\jpegblip",
        _ => return None,
    };
    let scale = (max_w / asset.w as f32).min(1.0);
    let goal_w = tw(asset.w as f32 * scale);
    let goal_h = tw(asset.h as f32 * scale);
    let mut hex = String::with_capacity(asset.bytes.len() * 2);
    for b in &asset.bytes {
        hex.push_str(&format!("{b:02x}"));
    }
    Some(format!(
        "{{\\pict{blip}\\picw{}\\pich{}\\picwgoal{goal_w}\\pichgoal{goal_h} {hex}}}",
        asset.w, asset.h
    ))
}

struct RtfBuilder<'a> {
    base_dir: Option<&'a Path>,
    content_w: f32,
    figure_png_cache: HashMap<String, Option<(Vec<u8>, f32, f32)>>,
    syntax_colors: HashMap<[u8; 3], usize>,
    syntax_palette: Vec<[u8; 3]>,
}

impl<'a> RtfBuilder<'a> {
    fn new(base_dir: Option<&'a Path>, content_w: f32) -> Self {
        Self {
            base_dir,
            content_w,
            figure_png_cache: HashMap::new(),
            syntax_colors: HashMap::new(),
            syntax_palette: Vec::new(),
        }
    }

    /// Pre-registers every syntax colour used in code blocks so the RTF
    /// header's colour table can carry them (indices start after the 7 fixed
    /// theme colours).
    fn prepare_syntax_colors(&mut self, doc: &Document) {
        for block in &doc.blocks {
            let BlockKind::Code { lang, text } = &block.kind else {
                continue;
            };
            let first = lang.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            if matches!(first.as_str(), "math" | "latex" | "formula" | "mermaid") {
                continue;
            }
            for span in export_highlight_spans(lang, text) {
                let rgb = color_rgb8(span.color);
                if !self.syntax_colors.contains_key(&rgb) {
                    let index = 8 + self.syntax_palette.len();
                    self.syntax_colors.insert(rgb, index);
                    self.syntax_palette.push(rgb);
                }
            }
        }
    }

    fn rtf_code_runs(&self, language: &str, text: &str) -> String {
        let segments = code_segments(language, text);
        if segments.len() == 1 && segments[0].1.is_none() {
            return rtf_escape(text);
        }
        let mut out = String::new();
        for (piece, color) in segments {
            let index = color
                .and_then(|color| self.syntax_colors.get(&color_rgb8(color)).copied())
                .unwrap_or(1);
            out.push_str(&format!("{{\\cf{index} {}}}", rtf_escape(&piece)));
        }
        out
    }

    fn figure_pict(&mut self, block: &BlockKind, scale: f32) -> Option<(Vec<u8>, u32, u32, f32, f32)> {
        let key = match block {
            BlockKind::Math { latex, .. } => format!("math\u{1}{latex}\u{1}{scale:.3}"),
            BlockKind::Mermaid { code } => format!("mermaid\u{1}{code}\u{1}{scale:.3}"),
            BlockKind::Code { lang, text } => format!("{lang}\u{1}{text}\u{1}{scale:.3}"),
            _ => return None,
        };
        if let Some(hit) = self.figure_png_cache.get(&key) {
            return hit.as_ref().map(|(png, w, h)| (png.clone(), 0, 0, *w, *h));
        }
        let fig = figure_for_block(block, scale, self.content_w)?;
        let rendered = figure_png(&fig).map(|png| (png, fig.width, fig.height));
        self.figure_png_cache.insert(key, rendered.clone());
        let (png, w, h) = rendered?;
        Some((png, 0, 0, w, h))
    }

    fn figure_block(&mut self, block: &Block) -> Option<String> {
        let (png, _, _, w, h) = self.figure_pict(&block.kind, block.scale)?;
        let goal_w = tw(w);
        let goal_h = tw(h);
        let mut hex = String::with_capacity(png.len() * 2);
        for b in &png {
            hex.push_str(&format!("{b:02x}"));
        }
        Some(format!(
            "\\pard\\qc\\f0\\fs23\\cf1\\sb0\\sa{}\\sl240\\slmult1 {{\\pict\\pngblip\\picw{}\\pich{}\\picwgoal{goal_w}\\pichgoal{goal_h} {hex}}}\\par\r\n",
            tw(CODE_AFTER_PX),
            (w * 2.0).round() as i32,
            (h * 2.0).round() as i32
        ))
    }

    fn runs_rtf(&mut self, runs: &[Run], size_px: f32, force_bold: bool, force_italic: bool) -> String {
        let mut out = String::new();
        let mut buf: Vec<Run> = Vec::new();
        let flush = |out: &mut String, buf: &mut Vec<Run>| {
            if !buf.is_empty() {
                out.push_str(&rtf_runs_styled(buf, size_px, force_bold, force_italic));
                buf.clear();
            }
        };
        for run in runs {
            if run.style.math {
                if let Some((png, w, h, _desc)) = inline_math_png(&run.text, size_px) {
                    flush(&mut out, &mut buf);
                    let mut hex = String::with_capacity(png.len() * 2);
                    for b in &png {
                        hex.push_str(&format!("{b:02x}"));
                    }
                    out.push_str(&format!(
                        "{{\\pict\\pngblip\\picw{}\\pich{}\\picwgoal{}\\pichgoal{} {hex}}}",
                        (w * 2.0).round() as i32,
                        (h * 2.0).round() as i32,
                        tw(w),
                        tw(h)
                    ));
                    continue;
                }
            }
            buf.push(run.clone());
        }
        flush(&mut out, &mut buf);
        out
    }

    fn table_rtf(&mut self, table: &TableBlock) -> String {
        let cols = table
            .header
            .len()
            .max(table.rows.iter().map(|r| r.len()).max().unwrap_or(0))
            .max(1);
        let total_tw = tw(self.content_w);
        let col_tw = (total_tw / cols as i32).max(200);
        let mut out = String::new();
        let mut rows: Vec<(&Vec<Vec<Run>>, bool)> = Vec::new();
        if !table.header.is_empty() {
            rows.push((&table.header, true));
        }
        for row in &table.rows {
            rows.push((row, false));
        }
        for (row, header) in rows {
            out.push_str("\\trowd\\trgaph150\\trleft0\\trqc\\trpaddt105\\trpaddft3\\trpaddb105\\trpaddfb3\\trpaddl150\\trpaddfl3\\trpaddr150\\trpaddfr3");
            for c in 0..cols {
                out.push_str("\\clbrdrt\\brdrs\\brdrw8\\brdrcf3\\clbrdrl\\brdrs\\brdrw8\\brdrcf3\\clbrdrb\\brdrs\\brdrw8\\brdrcf3\\clbrdrr\\brdrs\\brdrw8\\brdrcf3");
                if header {
                    out.push_str("\\clcbpat4");
                }
                out.push_str(&format!("\\cellx{}", col_tw * (c as i32 + 1)));
            }
            out.push('\n');
            for col in 0..cols {
                let cell = row.get(col).cloned().unwrap_or_default();
                let a = table.aligns.get(col).copied().unwrap_or(Align::Left);
                let line = runs_line_px(&cell, BODY_LINE_PX, BODY_PX);
                out.push_str(&format!(
                    "\\pard\\intbl{}\\f0\\fs{}\\cf1\\sl-{}\\slmult0\\sb0\\sa0\\li0\\ri0\\fi0 ",
                    align_rtf(a),
                    half_pt(BODY_PX),
                    tw(line)
                ));
                if header {
                    out.push_str("\\b ");
                }
                let cell_rtf = self.runs_rtf(&cell, BODY_PX, header, false);
                out.push_str(&cell_rtf);
                if header {
                    out.push_str("\\b0 ");
                }
                out.push_str("\\cell ");
            }
            out.push_str("\\row\n");
        }
        out.push_str(&format!("\\pard\\sa{}\\par\r\n", tw(BODY_AFTER_PX)));
        out
    }

    fn block_rtf(&mut self, block: &Block) -> String {
        let align = align_rtf(block.align);
        match &block.kind {
            BlockKind::Heading { level, runs } => {
                let (_, size, line, before, after) = heading_metrics(*level);
                let line = runs_line_px(runs, line, size);
                let runs_rtf = self.runs_rtf(runs, size, true, false);
                format!(
                    "\\pard{align}\\f0\\fs{}\\cf1\\sb{}\\sa{}\\sl-{}\\slmult0\\li0\\ri0\\fi0 \\b {}\\b0\\par\r\n",
                    half_pt(size),
                    tw(before),
                    tw(after),
                    tw(line),
                    runs_rtf
                )
            }
            BlockKind::Paragraph { runs } => {
                let line = runs_line_px(runs, BODY_LINE_PX, BODY_PX);
                let runs_rtf = self.runs_rtf(runs, BODY_PX, false, false);
                format!(
                    "\\pard{align}\\f0\\fs{}\\cf1\\sb0\\sa{}\\sl-{}\\slmult0\\li0\\ri0\\fi0 {}\\par\r\n",
                    half_pt(BODY_PX),
                    tw(BODY_AFTER_PX),
                    tw(line),
                    runs_rtf
                )
            }
            BlockKind::Quote { runs } => {
                let line = runs_line_px(runs, BODY_LINE_PX, BODY_PX);
                let runs_rtf = self.runs_rtf(runs, BODY_PX, false, false);
                format!(
                    "\\pard{align}\\f0\\fs{}\\cf1\\sb0\\sa{}\\sl-{}\\slmult0\\li{}\\ri0\\fi0\\brdrl\\brdrs\\brdrw30\\brdrcf2\\brsp80 {}\\par\r\n",
                    half_pt(BODY_PX),
                    tw(BODY_AFTER_PX),
                    tw(line),
                    tw(QUOTE_INDENT_PX),
                    runs_rtf
                )
            }
            BlockKind::List { ordered, start, items } => {
                let mut out = String::new();
                for (i, item) in items.iter().enumerate() {
                    let marker = if *ordered {
                        format!("{}.", item.number.unwrap_or(start.saturating_add(i as u64)))
                    } else {
                        const BULLETS: [&str; 3] = ["\u{2022}", "\u{25CB}", "\u{25A0}"];
                        BULLETS[item.level % BULLETS.len()].to_string()
                    };
                    let left = tw((item.level + 1) as f32 * LIST_INDENT_PX);
                    let hanging = tw(22.0);
                    let line = runs_line_px(&item.runs, BODY_LINE_PX, BODY_PX);
                    let runs_rtf = self.runs_rtf(&item.runs, BODY_PX, false, false);
                    out.push_str(&format!(
                        "\\pard\\ql\\f0\\fs{}\\cf1\\sb0\\sa{}\\sl-{}\\slmult0\\li{left}\\fi-{hanging}\\tx{left} {}\\tab {}\\par\r\n",
                        half_pt(BODY_PX),
                        tw(BODY_AFTER_PX),
                        tw(line),
                        rtf_escape(&marker),
                        runs_rtf
                    ));
                }
                out
            }
            BlockKind::Table(table) => self.table_rtf(table),
            BlockKind::Rule => format!(
                "\\pard\\brdrb\\brdrs\\brdrw10\\brdrcf3\\sb{}\\sa{}\\sl-20\\slmult0\\par\r\n",
                tw(12.0),
                tw(BODY_AFTER_PX)
            ),
            BlockKind::Image { src, alt } => {
                if let Some(img) = resolve_image(src, self.base_dir) {
                    if let Some(pict) = rtf_image(&img, self.content_w) {
                        return format!(
                            "\\pard{align}\\sb0\\sa{}\\sl240\\slmult1 {pict}\\par\r\n",
                            tw(BODY_AFTER_PX)
                        );
                    }
                }
                if alt.trim().is_empty() {
                    String::new()
                } else {
                    format!(
                        "\\pard{align}\\f0\\fs{}\\cf6\\sb0\\sa{}\\sl-{}\\slmult0 [图片] {}\\par\r\n",
                        half_pt(CODE_PX),
                        tw(BODY_AFTER_PX),
                        tw(CODE_LINE_PX),
                        rtf_escape(alt)
                    )
                }
            }
            BlockKind::Math { .. } | BlockKind::Mermaid { .. } => {
                if let Some(rtf) = self.figure_block(block) {
                    return rtf;
                }
                fallback_rtf(&block.kind)
            }
            BlockKind::Code { lang, text } => {
                if let Some(rtf) = self.figure_block(block) {
                    return rtf;
                }
                let body = self.rtf_code_runs(lang, text);
                format!(
                    "\\pard\\ql\\f1\\fs{}\\cf1\\sb{}\\sa{}\\sl-{}\\slmult0\\li{}\\ri{}\\cbpat5 {}\\par\r\n",
                    half_pt(CODE_PX),
                    tw(CODE_PAD_PX),
                    tw(CODE_AFTER_PX),
                    tw(CODE_LINE_PX),
                    tw(CODE_PAD_PX),
                    tw(CODE_PAD_PX),
                    body
                )
            }
            BlockKind::RawHtml { html } => format!(
                "\\pard\\ql\\f1\\fs{}\\cf6\\sb{}\\sa{}\\sl-{}\\slmult0\\li{}\\ri{}\\cbpat5 {}\\par\r\n",
                half_pt(CODE_PX),
                tw(CODE_PAD_PX),
                tw(CODE_AFTER_PX),
                tw(CODE_LINE_PX),
                tw(CODE_PAD_PX),
                tw(CODE_PAD_PX),
                rtf_escape(html)
            ),
        }
    }
}

fn fallback_rtf(kind: &BlockKind) -> String {
    let (text, _) = match kind {
        BlockKind::Math { latex, .. } => (crate::print::latex_plain(latex.trim()), true),
        BlockKind::Mermaid { code } => (code.clone(), true),
        BlockKind::Code { text, .. } => (text.clone(), true),
        _ => return String::new(),
    };
    format!(
        "\\pard\\qc\\f1\\fs{}\\cf1\\sb0\\sa{}\\sl-{}\\slmult0 {}\\par\r\n",
        half_pt(CODE_PX),
        tw(CODE_AFTER_PX),
        tw(CODE_LINE_PX),
        rtf_escape(&text)
    )
}

/// Build an RTF document matching the rendered page. Also used as the
/// Word 97-2003 (.doc) and WPS-readable (.wps) payload.
pub fn rtf(doc: &Document, page: &PageSetup, base_dir: Option<&Path>) -> String {
    frust_markdown_editor::register_system_fonts();
    let m = page.metrics();
    let content_w = m.content_width_px.max(80.0);
    let mut builder = RtfBuilder::new(base_dir, content_w);
    builder.prepare_syntax_colors(doc);
    let mut body = String::new();
    for block in &doc.blocks {
        body.push_str(&builder.block_rtf(block));
    }
    let mut out = String::new();
    let paper_w = tw(m.width_mm / 25.4 * 96.0);
    let paper_h = tw(m.height_mm / 25.4 * 96.0);
    out.push_str(&format!(
        "{{\\rtf1\\ansi\\ansicpg936\\deff0{{\\fonttbl{{\\f0\\fnil\\fcharset134 {SANS_FAMILY};}}{{\\f1\\fmodern\\fcharset134 {MONO_FAMILY};}}{{\\f2\\froman\\fcharset0 {MATH_FAMILY};}}}}\\viewkind4\\uc1\n"
    ));
    let mut colors = String::from(
        "{\\colortbl;\\red31\\green35\\blue40;\\red43\\green87\\blue154;\\red226\\green232\\blue240;\\red241\\green244\\blue249;\\red246\\green248\\blue250;\\red95\\green107\\blue122;\\red26\\green95\\blue180;",
    );
    for rgb in &builder.syntax_palette {
        colors.push_str(&format!(
            "\\red{} \\green{} \\blue{};",
            rgb[0], rgb[1], rgb[2]
        ));
    }
    colors.push_str("}\n");
    out.push_str(&colors);
    out.push_str(&format!(
        "\\paperw{paper_w}\\paperh{paper_h}{}\\margl{}\\margr{}\\margt{}\\margb{}\\widowctrl\n",
        if page.landscape { "\\landscape" } else { "" },
        tw(m.margin_left_px),
        tw(m.margin_right_px),
        tw(m.margin_top_px),
        tw(m.margin_bottom_px)
    ));
    out.push_str(&body);
    out.push('}');
    out
}
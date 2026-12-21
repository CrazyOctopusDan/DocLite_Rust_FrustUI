//! Drawing pages, text, images, selection and caret into a [`Frame`].
//!
//! All functions draw in document coordinates; the editor translates by the
//! scroll offset when it replays the frame.

use crate::doc::{Document, Leaf, OBJ, SOFT, Selection};
use crate::draw::{Frame, Path, PlacedGlyph, Stroke, TextRun};
use crate::fonts::{Face, Fonts};
use crate::geometry::{Color, Point, Rectangle, Size};
use crate::layout::{Decor, Layout, Line, face_for};
use crate::style::Palette;
use std::sync::Arc;

/// Per-character colours of a highlighted code block, by block index.
pub type CodeColors<'a> = &'a dyn Fn(usize) -> Option<Arc<Vec<Color>>>;

/// Draws a block of an extension (block index, area, room it was measured for).
pub type CustomDraw<'a> = &'a dyn Fn(&mut Frame, usize, Rectangle, Size);

/// Baseline of text of `face` in a line.
fn baseline(fonts: &Fonts, face: Face, line: &Line) -> f32 {
    line.y + fonts.baseline_offset(face, line.size, line.height)
}

fn outline(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, color: Color) {
    let path = Path::rectangle(Point::new(x, y), Size::new(w, h));
    frame.stroke(&path, Stroke::default().with_width(1.0).with_color(color));
}

/// Task list checkbox: empty frame, or filled with a check mark.
fn checkbox(frame: &mut Frame, x: f32, y: f32, size: f32, checked: bool, palette: &Palette) {
    let stroke = (size / 12.0).max(1.0);
    let rect = Path::rectangle(Point::new(x, y), Size::new(size, size));
    if checked {
        frame.fill(&rect, palette.accent);
        let check = Path::new(|path| {
            path.move_to(Point::new(x + size * 0.22, y + size * 0.52));
            path.line_to(Point::new(x + size * 0.42, y + size * 0.72));
            path.line_to(Point::new(x + size * 0.78, y + size * 0.30));
        });
        frame.stroke(
            &check,
            Stroke::default()
                .with_width(stroke * 1.6)
                .with_color(palette.page),
        );
    } else {
        frame.fill(&rect, palette.page);
        frame.stroke(
            &rect,
            Stroke::default()
                .with_width(stroke)
                .with_color(palette.marker),
        );
    }
}

/// Draws a loaded image (needs the `images` feature).
#[cfg(feature = "images")]
fn image(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, image: &crate::images::LoadedImage) {
    frame.draw_image(
        Rectangle::new(Point::new(x, y), Size::new(w, h)),
        &image.image,
    );
}

#[cfg(not(feature = "images"))]
fn image(_: &mut Frame, _: f32, _: f32, _: f32, _: f32, _: &crate::images::LoadedImage) {}

/// The area behind the pages (in widget coordinates, not scrolled).
pub fn draw_desk(frame: &mut Frame, layout: &Layout, palette: &Palette, size: Size) {
    let color = if layout.fill {
        palette.page
    } else {
        palette.background
    };
    frame.fill_rectangle(Point::ORIGIN, size, color);
}

/// The sheets of paper.
pub fn draw_pages(frame: &mut Frame, layout: &Layout, palette: &Palette) {
    if layout.fill {
        return;
    }
    if layout.continuous && !layout.pages.is_empty() {
        // One unbroken sheet: no gap, no seam between the virtual pages.
        let first = layout.pages[0];
        let last = layout.pages[layout.pages.len() - 1];
        let x = first.x;
        let y = first.y;
        let w = first.width;
        let h = (last.y + last.height) - y;
        frame.fill_rectangle(
            Point::new(x + 2.0, y + 3.0),
            Size::new(w, h),
            palette.page_shadow,
        );
        frame.fill_rectangle(
            Point::new(x - 1.0, y - 1.0),
            Size::new(w + 2.0, h + 2.0),
            palette.page_border,
        );
        frame.fill_rectangle(Point::new(x, y), Size::new(w, h), palette.page);
    } else {
        for page in &layout.pages {
            frame.fill_rectangle(
                Point::new(page.x + 2.0, page.y + 3.0),
                Size::new(page.width, page.height),
                palette.page_shadow,
            );
            frame.fill_rectangle(
                Point::new(page.x - 1.0, page.y - 1.0),
                Size::new(page.width + 2.0, page.height + 2.0),
                palette.page_border,
            );
            frame.fill_rectangle(
                Point::new(page.x, page.y),
                Size::new(page.width, page.height),
                palette.page,
            );
        }
    }
    // Margin guides belong to distinct pages only: the continuous-sheet mode
    // (pagination off) and fill layouts (Markdown source mode) hide them.
    if !layout.continuous && !layout.source_mode {
        draw_margin_marks(frame, layout, palette);
    }
}

/// L-shaped margin guides at the four content corners of every page
/// (0.47 `PageMarginMarks`: accent mixed 58 % with muted, opacity .78).
fn draw_margin_marks(frame: &mut Frame, layout: &Layout, palette: &Palette) {
    let mix = 0.58;
    let color = Color::from_rgba(
        palette.accent.r * (1.0 - mix) + palette.muted.r * mix,
        palette.accent.g * (1.0 - mix) + palette.muted.g * mix,
        palette.accent.b * (1.0 - mix) + palette.muted.b * mix,
        0.78,
    );
    let arm = 9.0 * layout.zoom.max(0.05);
    for page in &layout.pages {
        let left = page.x + layout.margin_left;
        let right = page.x + page.width - layout.margin_right;
        let top = page.y + layout.margin_top;
        let bottom = page.y
            + (page.height - layout.margin_bottom)
                .min(page.height)
                .max(layout.margin_top);
        let corners = [
            (left, top, -1.0, -1.0),
            (right, top, 1.0, -1.0),
            (left, bottom, -1.0, 1.0),
            (right, bottom, 1.0, 1.0),
        ];
        for (x, y, dx, dy) in corners {
            let hx = if dx > 0.0 { x } else { x - arm };
            frame.fill_rectangle(Point::new(hx, y - 0.5), Size::new(arm, 1.0), color);
            let vy = if dy > 0.0 { y } else { y - arm };
            frame.fill_rectangle(Point::new(x - 0.5, vy), Size::new(1.0, arm), color);
        }
    }
}

/// Characters `j..k` of a line: the text, and each glyph at its measured x.
fn text_run(
    fonts: &Fonts,
    chars: &[char],
    line: &Line,
    (j, k): (usize, usize),
    face: Face,
    color: Color,
    script: i8,
) -> TextRun {
    let size = if script != 0 {
        line.size * 0.68
    } else {
        line.size
    };
    let base = baseline(fonts, face, line)
        + match script {
            -1 => -line.size * 0.34,
            1 => line.size * 0.16,
            _ => 0.0,
        };
    let glyphs = (j..k)
        .filter(|&i| {
            let c = chars[i];
            !(c.is_whitespace() || c == SOFT)
        })
        .map(|i| PlacedGlyph {
            id: fonts.glyph_id(face, chars[i]),
            x: line.xs[i - line.start],
            y: base,
        })
        .collect();
    let mut content = String::with_capacity(k - j);
    for &c in &chars[j..k] {
        match c {
            SOFT => content.push(' '),
            '\t' => content.push_str("    "),
            c => content.push(c),
        }
    }
    TextRun {
        content,
        origin: Point::new(line.xs[j - line.start], line.y),
        line_height: line.height,
        face,
        size,
        color,
        glyphs,
    }
}

/// Per-character styling of a Markdown source line.
#[derive(Clone, Copy)]
struct SourceCell {
    color: Color,
    /// Inline `code` span: draw a background behind it.
    bg: bool,
    bold: bool,
}

/// Source-mode syntax colour for the 0.47 scheme.
fn source_syntax(kind: &str, dark: bool) -> Color {
    if dark {
        Color::from_rgb8(0x7f, 0xb3, 0xff)
    } else if kind == "link" {
        Color::from_rgb8(0x0f, 0x76, 0x6e)
    } else {
        Color::from_rgb8(0x2b, 0x57, 0x9a)
    }
}

fn paint_source(
    cells: &mut [SourceCell],
    start: usize,
    end: usize,
    color: Color,
    bg: bool,
    bold: bool,
) {
    let end = end.min(cells.len());
    for cell in cells.iter_mut().take(end).skip(start) {
        cell.color = color;
        cell.bg |= bg;
        cell.bold |= bold;
    }
}

/// Colours inline Markdown markers inside `chars` / `cells`.
fn source_inline(chars: &[char], cells: &mut [SourceCell], palette: &Palette, dark: bool) {
    let n = chars.len();
    let mut i = 0usize;
    while i < n {
        let c = chars[i];
        if c == '`' {
            if let Some(rel) = chars[i + 1..].iter().position(|&ch| ch == '`') {
                let end = i + 1 + rel;
                paint_source(
                    cells,
                    i,
                    end + 1,
                    source_syntax("code", dark),
                    true,
                    false,
                );
                i = end + 1;
                continue;
            }
        }
        if c == '$' {
            if let Some(rel) = chars[i + 1..].iter().position(|&ch| ch == '$') {
                let end = i + 1 + rel;
                let math = if dark {
                    Color::from_rgb8(0xd2, 0xa8, 0xff)
                } else {
                    Color::from_rgb8(0x8a, 0x3d, 0x9e)
                };
                paint_source(cells, i, end + 1, math, false, false);
                i = end + 1;
                continue;
            }
        }
        if (c == '*' && chars.get(i + 1) == Some(&'*'))
            || (c == '~' && chars.get(i + 1) == Some(&'~'))
        {
            paint_source(cells, i, i + 2, source_syntax("mark", dark), false, false);
            i += 2;
            continue;
        }
        if c == '*' || c == '_' {
            paint_source(cells, i, i + 1, source_syntax("mark", dark), false, false);
            i += 1;
            continue;
        }
        if c == '[' {
            if let Some(close_rel) = chars[i + 1..].iter().position(|&ch| ch == ']') {
                let close = i + 1 + close_rel;
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(rp_rel) = chars[close + 2..].iter().position(|&ch| ch == ')') {
                        let rp = close + 2 + rp_rel;
                        let link = source_syntax("link", dark);
                        paint_source(cells, i, close + 1, link, false, false);
                        paint_source(cells, close + 2, rp, link, false, false);
                        i = rp + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    let _ = palette;
}

/// Colours one Markdown source line (0.47 `source_layout_job` scheme).
fn source_cells(
    chars: &[char],
    palette: &Palette,
    dark: bool,
    in_fence: &mut bool,
) -> Vec<SourceCell> {
    let blank = SourceCell {
        color: palette.ink,
        bg: false,
        bold: false,
    };
    let mut cells = vec![blank; chars.len()];
    let lead = chars.iter().take_while(|c| c.is_whitespace()).count();
    if lead == chars.len() {
        return cells;
    }
    let trimmed: String = chars[lead..].iter().collect();

    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        *in_fence = !*in_fence;
        paint_source(
            &mut cells,
            0,
            chars.len(),
            source_syntax("fence", dark),
            false,
            false,
        );
        return cells;
    }
    if *in_fence {
        paint_source(
            &mut cells,
            0,
            chars.len(),
            if dark {
                Color::from_rgb8(0xa8, 0xb6, 0xc4)
            } else {
                Color::from_rgb8(0x7a, 0x8a, 0x9a)
            },
            false,
            false,
        );
        return cells;
    }
    if trimmed.starts_with('#') {
        paint_source(
            &mut cells,
            0,
            chars.len(),
            source_syntax("heading", dark),
            false,
            true,
        );
        return cells;
    }
    if trimmed.starts_with('>') {
        paint_source(
            &mut cells,
            0,
            lead + 1,
            source_syntax("mark", dark),
            false,
            false,
        );
        paint_source(&mut cells, lead + 1, chars.len(), palette.muted, false, false);
        return cells;
    }
    if trimmed.starts_with("<!--") {
        paint_source(
            &mut cells,
            0,
            chars.len(),
            if dark {
                Color::from_rgb8(0x9f, 0xb0, 0xc2)
            } else {
                Color::from_rgb8(0x84, 0x96, 0xa8)
            },
            false,
            false,
        );
        return cells;
    }
    if trimmed.starts_with('|') {
        paint_source(
            &mut cells,
            0,
            chars.len(),
            if dark {
                Color::from_rgb8(0x9c, 0xdc, 0xfe)
            } else {
                Color::from_rgb8(0x3f, 0x68, 0x9b)
            },
            false,
            false,
        );
        return cells;
    }
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        paint_source(
            &mut cells,
            lead,
            lead + 1,
            source_syntax("mark", dark),
            false,
            false,
        );
        source_inline(&chars[lead + 1..], &mut cells[lead + 1..], palette, dark);
        return cells;
    }
    let digits = chars[lead..]
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .count();
    if digits > 0 && digits <= 9 {
        let punct = lead + digits;
        if matches!(chars.get(punct), Some(c) if *c == '.' || *c == ')')
            && matches!(chars.get(punct + 1), Some(c) if *c == ' ' || *c == '\t')
        {
            paint_source(
                &mut cells,
                lead,
                punct + 1,
                source_syntax("mark", dark),
                false,
                false,
            );
            source_inline(&chars[punct + 1..], &mut cells[punct + 1..], palette, dark);
            return cells;
        }
    }
    if trimmed.starts_with("$$") {
        paint_source(
            &mut cells,
            0,
            chars.len(),
            if dark {
                Color::from_rgb8(0xd2, 0xa8, 0xff)
            } else {
                Color::from_rgb8(0x8a, 0x3d, 0x9e)
            },
            false,
            false,
        );
        return cells;
    }
    source_inline(chars, &mut cells, palette, dark);
    cells
}

/// Colours for every Markdown source block of the document (`None` for
/// other block kinds). Fence state runs across the document's lines.
fn source_document(doc: &Document, palette: &Palette) -> Vec<Option<Vec<SourceCell>>> {
    let dark = crate::style::luminance(palette.page) < 0.5;
    let mut in_fence = false;
    doc.blocks
        .iter()
        .map(|block| {
            if block.leaf != Leaf::Line {
                return None;
            }
            Some(source_cells(&block.chars, palette, dark, &mut in_fence))
        })
        .collect()
}

/// Text, decorations and images of the whole document.
pub fn draw_document(
    frame: &mut Frame,
    doc: &Document,
    layout: &Layout,
    palette: &Palette,
    code_colors: CodeColors<'_>,
    custom: CustomDraw<'_>,
) {
    for decor in &layout.decor {
        if let Decor::Rect { x, y, w, h, color } = decor {
            frame.fill_rectangle(Point::new(*x, *y), Size::new(*w, *h), *color);
        }
    }

    // Markdown source mode: per-line marker / level colours.
    let source = source_document(doc, palette);

    for line in &layout.lines {
        let block = &doc.blocks[line.block];

        // Inline code backgrounds.
        if !block.leaf.is_raw() {
            let mut j = line.start;
            while j < line.end {
                if !block.styles[j].code || block.chars[j] == '\n' {
                    j += 1;
                    continue;
                }
                let mut k = j + 1;
                while k < line.end && block.styles[k].code && block.chars[k] != '\n' {
                    k += 1;
                }
                let x0 = line.xs[j - line.start];
                let x1 = line.xs[k - line.start];
                let pad = line.height * 0.09;
                frame.fill_rectangle(
                    Point::new(x0 - 2.0, line.y + pad),
                    Size::new(x1 - x0 + 4.0, line.height - 2.0 * pad),
                    palette.inline_code_background,
                );
                j = k;
            }
        }

        let source_cells = source.get(line.block).and_then(|cells| cells.as_deref());
        let cell_at = |i: usize| source_cells.and_then(|cells| cells.get(i));
        let colors = if block.leaf == Leaf::Code {
            code_colors(line.block)
        } else {
            None
        };
        let highlight = |i: usize| {
            if let Some(cells) = source_cells {
                cells.get(i).map(|cell| cell.color)
            } else {
                colors.as_ref().and_then(|colors| colors.get(i).copied())
            }
        };
        let mut j = line.start;

        while j < line.end {
            if let Some(&(_, end)) = line.images.iter().find(|(s, e)| j >= *s && j < *e) {
                j = end;
                continue;
            }

            let c = block.chars[j];
            if c == '\n' {
                j += 1;
                continue;
            }
            let style = &block.styles[j];

            // Inline LaTeX formula: draw the rendered box instead of the source.
            if style.math {
                let mut k = j;
                while k < line.end && block.styles[k].math {
                    k += 1;
                }
                let raw: String = block.chars[j..k].iter().collect();
                let tex = raw
                    .strip_prefix('$')
                    .and_then(|s| s.strip_suffix('$'))
                    .unwrap_or(&raw);
                let size = line.size * 0.98;
                if let Some(renderer) = crate::extension::inline_math_renderer()
                    && renderer.measure(tex, size).is_some()
                {
                    let fonts = frame.fonts().clone();
                    let base = baseline(&fonts, Face::Sans, line);
                    let x0 = line.xs[j - line.start];
                    let color = if style.link.is_some() {
                        palette.link
                    } else {
                        line.color
                    };
                    renderer.draw(frame, x0, base, tex, size, color);
                    j = k;
                    continue;
                }
            }

            if c == OBJ {
                let x0 = line.xs[j - line.start];
                let x1 = line.xs[j + 1 - line.start];
                let inset = line.height * 0.22;
                let color = if style.link.is_some() {
                    palette.link
                } else {
                    palette.muted
                };
                outline(
                    frame,
                    x0 + 1.0,
                    line.y + inset,
                    x1 - x0 - 2.0,
                    line.height - 2.0 * inset,
                    color,
                );
                j += 1;
                continue;
            }

            let run_color = highlight(j);
            let run_bg = cell_at(j).is_some_and(|cell| cell.bg);
            let run_bold = cell_at(j).is_some_and(|cell| cell.bold);
            let mut k = j + 1;
            while k < line.end
                && !matches!(block.chars[k], '\n' | OBJ)
                && block.styles[k] == *style
                && highlight(k) == run_color
                && cell_at(k).is_some_and(|cell| cell.bg) == run_bg
                && cell_at(k).is_some_and(|cell| cell.bold) == run_bold
                && !line.images.iter().any(|(s, _)| *s == k)
            {
                k += 1;
            }

            let x0 = line.xs[j - line.start];
            let x1 = line.xs[k - line.start];
            let color = if style.link.is_some() {
                palette.link
            } else if style.image.is_some() || style.html {
                palette.muted
            } else {
                run_color.unwrap_or(line.color)
            };

            let mut face = face_for(block.leaf, style);
            if run_bold {
                face = Face::select(true, style.italic, block.leaf.is_plain() || style.code || style.html);
            }
            let script = if style.superscript {
                -1
            } else if style.subscript {
                1
            } else {
                0
            };
            let fonts = frame.fonts().clone();
            if run_bg {
                let pad = line.height * 0.08;
                frame.fill_rectangle(
                    Point::new(x0 - 1.0, line.y + pad),
                    Size::new((x1 - x0).max(line.size) + 2.0, line.height - 2.0 * pad),
                    palette.code_background,
                );
            }
            let run = text_run(&fonts, &block.chars, line, (j, k), face, color, script);
            if !run.glyphs.is_empty() {
                let bounds = if script != 0 {
                    Rectangle::new(
                        Point::new(x0, line.y - line.size * 0.30),
                        Size::new(
                            (x1 - x0).max(line.size),
                            line.height + line.size * 0.42,
                        ),
                    )
                } else {
                    Rectangle::new(
                        Point::new(x0, line.y),
                        Size::new((x1 - x0).max(line.size), line.height),
                    )
                };
                frame.draw_run(run, bounds);
            }

            let base = baseline(&fonts, face, line);
            let thickness = (line.size / 14.0).max(1.0);
            if style.link.is_some() {
                frame.fill_rectangle(
                    Point::new(x0, base + line.size * 0.12),
                    Size::new(x1 - x0, thickness),
                    palette.link,
                );
            }
            if style.strike {
                frame.fill_rectangle(
                    Point::new(x0, base - line.size * 0.3),
                    Size::new(x1 - x0, thickness),
                    color,
                );
            }
            if style.image.is_some() {
                let inset = line.height * 0.08;
                outline(
                    frame,
                    x0 - 2.0,
                    line.y + inset,
                    x1 - x0 + 4.0,
                    line.height - 2.0 * inset,
                    palette.muted,
                );
            }

            j = k;
        }
    }

    for decor in &layout.decor {
        match decor {
            Decor::Marker {
                text,
                x,
                y,
                size,
                height,
                color,
            } => {
                frame.fill_text(crate::draw::Text {
                    content: text.clone(),
                    position: Point::new(*x, *y),
                    color: *color,
                    size: *size,
                    line_height: Some(*height),
                    font: Face::Sans,
                    ..crate::draw::Text::default()
                });
            }
            Decor::Checkbox {
                x,
                y,
                size,
                checked,
            } => checkbox(frame, *x, *y, *size, *checked, palette),
            Decor::Image {
                x,
                y,
                w,
                h,
                image: loaded,
            } => image(frame, *x, *y, *w, *h, loaded),
            Decor::Custom {
                block,
                x,
                y,
                w,
                h,
                available,
            } => {
                let bounds = Rectangle::new(Point::new(*x, *y), Size::new(*w, *h));
                // Transforms of the renderer stay local; the group is culled
                // as a whole.
                frame.group(bounds, |frame| {
                    frame.with_save(|frame| custom(frame, *block, bounds, *available));
                });
            }
            Decor::Rect { .. } => {}
        }
    }
}

/// Selection highlight.
pub fn draw_selection(frame: &mut Frame, layout: &Layout, selection: Selection, palette: &Palette) {
    if selection.is_collapsed() {
        return;
    }
    let (a, b) = selection.range();

    for line in &layout.lines {
        if line.block < a.block || line.block > b.block {
            continue;
        }
        let start = if line.block == a.block {
            a.offset.max(line.start)
        } else {
            line.start
        };
        let end = if line.block == b.block {
            b.offset.min(line.end)
        } else {
            line.end
        };
        if start > end {
            continue;
        }
        if line.block == a.block && a.offset >= line.end && !line.last {
            continue;
        }

        let continues =
            line.block < b.block || b.offset > line.end || (b.offset == line.end && !line.last);
        let x0 = line.xs[start - line.start];
        let x1 = line.xs[end - line.start];
        let extra = if continues { line.size * 0.4 } else { 0.0 };
        let width = x1 - x0 + extra;

        if width > 0.5 {
            frame.fill_rectangle(
                Point::new(x0, line.y),
                Size::new(width, line.height),
                palette.selection,
            );
        }
    }
}

/// The caret.
pub fn draw_caret(frame: &mut Frame, layout: &Layout, selection: Selection, palette: &Palette) {
    if !selection.is_collapsed() {
        return;
    }
    if let Some((x, y, height)) = layout.caret(selection.head) {
        let inset = height * 0.1;
        frame.fill_rectangle(
            Point::new(x - 0.5, y + inset),
            Size::new(1.5, height - 2.0 * inset),
            palette.caret,
        );
    }
}

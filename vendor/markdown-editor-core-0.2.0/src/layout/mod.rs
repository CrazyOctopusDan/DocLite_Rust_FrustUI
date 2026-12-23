//! Page layout: pagination, line wrapping, nested containers, tables,
//! images, caret geometry and hit-testing.
//!
//! Everything is computed in document coordinates at the current zoom. The
//! view translates them by the scroll offset.
//!
//! * `table`: GFM tables.
//! * `custom`: code blocks drawn by a [`BlockRenderer`](crate::BlockRenderer).
//! * `images`: images inside text.
//! * `hit`: caret geometry and hit-testing.

mod custom;
mod hit;
mod images;
mod table;

use crate::doc::{Block, Container, Document, Leaf, OBJ, SOFT, Style, TextAlign};
use crate::fonts::{Face, Fonts};
use crate::geometry::{Color, Size};
use crate::images::LoadedImage;
use crate::page::{Measure, Paper};
use crate::style::EditorStyle;
use std::collections::HashMap;

use images::{block_images, place_images, row_height};

const CODE_PAD: f32 = 10.0;
const RULE_HEIGHT: f32 = 26.0;
const MIN_TEXT_WIDTH: f32 = 80.0;
const IMAGE_GAP: f32 = 4.0;
/// Paper kept visible on each side of the content when the page gap is
/// collapsed: 3 mm below the previous page's bottom margin and 3 mm above
/// the next page's top margin.
const HIDDEN_MARGIN_KEEP_MM: f32 = 3.0;
// DengXian (the system UI font) has no U+25E6 / U+25AA glyphs, so the
// deeper levels use the outline and filled shapes it does ship.
const BULLETS: [&str; 3] = ["\u{2022}", "\u{25CB}", "\u{25A0}"];

/// Looks up a displayable image by URL.
pub type ImageLookup<'a> = &'a dyn Fn(&str) -> Option<LoadedImage>;

/// Size of a block drawn by an extension: `(block, width, max height)`;
/// `None` lays the block out as text.
pub type CustomLookup<'a> = &'a dyn Fn(usize, f32, f32) -> Option<Size>;

/// Content the layout asks the editor for.
#[derive(Clone, Copy)]
pub struct Lookups<'a> {
    pub images: ImageLookup<'a>,
    pub custom: CustomLookup<'a>,
}

#[derive(Debug, Clone, Copy)]
pub struct BlockMetrics {
    pub size: f32,
    pub line_height: f32,
    pub space_before: f32,
    pub space_after: f32,
    pub color: Color,
}

pub fn metrics(leaf: Leaf, style: &EditorStyle, zoom: f32) -> BlockMetrics {
    let t = &style.typography;
    let p = &style.palette;
    let z = zoom;
    let base = BlockMetrics {
        size: t.body_size * z,
        line_height: t.body_line_height * z,
        space_before: 0.0,
        space_after: t.paragraph_spacing * z,
        color: p.ink,
    };

    match leaf {
        Leaf::Paragraph | Leaf::Rule | Leaf::Cell(_) => base,
        Leaf::Heading(level) => {
            let index = (level.clamp(1, 3) - 1) as usize;
            let size = t.heading_sizes[index] * z;
            BlockMetrics {
                size,
                line_height: (size * 1.3).ceil(),
                space_before: size * 0.5,
                space_after: size * 0.35,
                color: p.heading,
            }
        }
        // Markdown source: monospace lines without paragraph spacing.
        Leaf::Line => BlockMetrics {
            size: t.code_size * z,
            line_height: t.code_line_height * z,
            space_after: 0.0,
            ..base
        },
        Leaf::Code | Leaf::Html => BlockMetrics {
            size: t.code_size * z,
            line_height: t.code_line_height * z,
            space_after: (t.paragraph_spacing + 2.0) * z,
            color: if leaf == Leaf::Html { p.muted } else { p.code },
            ..base
        },
    }
}

/// The font face used for a character.
pub fn face_for(leaf: Leaf, style: &Style) -> Face {
    let header = leaf.cell().is_some_and(|cell| cell.header);
    let bold = matches!(leaf, Leaf::Heading(_)) || header || style.bold;
    let italic = style.italic || style.image.is_some();
    let mono = leaf.is_plain() || style.code || style.html;
    Face::select(bold, italic, mono)
}

/// Width of a character in the layout.
pub fn advance(fonts: &Fonts, leaf: Leaf, style: &Style, c: char, size: f32) -> f32 {
    let face = face_for(leaf, style);
    let size = if style.superscript || style.subscript {
        size * 0.68
    } else {
        size
    };
    match c {
        '\n' => 0.0,
        SOFT => fonts.advance(face, ' ', size),
        '\t' => 4.0 * fonts.advance(face, ' ', size),
        OBJ => size * 0.9,
        c => fonts.advance(face, c, size),
    }
}

/// One visual line of text.
#[derive(Debug, Clone)]
pub struct Line {
    pub block: usize,
    /// First character (inclusive).
    pub start: usize,
    /// Last character (exclusive).
    pub end: usize,
    /// x of every caret position `start..=end`.
    pub xs: Vec<f32>,
    pub y: f32,
    pub height: f32,
    pub size: f32,
    pub color: Color,
    /// Whether this is the last line of its block.
    pub last: bool,
    /// Page index (0-based).
    pub page: usize,
    /// Character ranges drawn as images instead of text.
    pub images: Vec<(usize, usize)>,
    /// The table cell showing this line.
    pub cell: Option<CellBox>,
}

/// Area of a table cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellBox {
    /// Table row, counted through the whole document.
    pub row: usize,
    pub x: f32,
    pub width: f32,
    pub top: f32,
    pub bottom: f32,
}

impl CellBox {
    /// Horizontal distance from `x` to the cell (0 inside).
    fn distance(&self, x: f32) -> f32 {
        if x < self.x {
            self.x - x
        } else if x > self.x + self.width {
            x - self.x - self.width
        } else {
            0.0
        }
    }
}

/// Non-text decorations.
#[derive(Debug, Clone)]
pub enum Decor {
    Marker {
        text: String,
        x: f32,
        y: f32,
        size: f32,
        height: f32,
        color: Color,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Color,
    },
    Checkbox {
        x: f32,
        y: f32,
        size: f32,
        checked: bool,
    },
    Image {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        image: LoadedImage,
    },
    /// A block drawn by an extension, with the room it was measured for.
    Custom {
        block: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        available: Size,
    },
}

/// Clickable checkbox of a task list item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TaskBox {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    /// First block of the item and the container depth of the item.
    pub block: usize,
    pub depth: usize,
}

impl TaskBox {
    /// Hit test with a little tolerance around the box.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let pad = self.size * 0.3;
        x >= self.x - pad
            && x <= self.x + self.size + pad
            && y >= self.y - pad
            && y <= self.y + self.size + pad
    }
}

/// A rendered formula in document coordinates (for hover and click-to-edit).
#[derive(Debug, Clone)]
pub struct FormulaHit {
    pub block: usize,
    /// Source character range inside `block` (exclusive end).
    pub start: usize,
    pub end: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// `true` for `$$ … $$` display blocks, `false` for inline `$…$`.
    pub display: bool,
    pub tex: String,
}

/// A rendered Mermaid diagram in document coordinates (for hover and
/// click-to-edit, mirroring [`FormulaHit`]).
#[derive(Debug, Clone)]
pub struct DiagramHit {
    pub block: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub code: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Layout {
    pub lines: Vec<Line>,
    pub decor: Vec<Decor>,
    pub tasks: Vec<TaskBox>,
    /// Rendered formulas: display blocks and inline `$…$` runs.
    pub formulas: Vec<FormulaHit>,
    /// Rendered Mermaid diagrams.
    pub diagrams: Vec<DiagramHit>,
    pub pages: Vec<PageRect>,
    /// Size of the whole document area (can exceed the viewport).
    pub width: f32,
    pub height: f32,
    /// Height the content needs, without stretching to the viewport: in
    /// full-width mode `height` is at least the viewport height, this is
    /// not. Equal to `height` with paper.
    pub content_height: f32,
    /// Full-width mode: no sheet, no page breaks.
    pub fill: bool,
    /// Continuous paper: fixed sheets touching each other with no gap.
    pub continuous: bool,
    /// Paginated paper with the inter-page gap collapsed (WPS-style
    /// double-click on the whitespace between two pages).
    pub gap_hidden: bool,
    /// Markdown source mode: page margin guides are hidden.
    pub source_mode: bool,
    /// Zoom factor the layout was computed at.
    pub zoom: f32,
    /// Content margins inside a page (zoomed, after shrinking to fit).
    pub margin_left: f32,
    pub margin_right: f32,
    pub margin_top: f32,
    pub margin_bottom: f32,
}

impl Layout {
    /// Index of the formula under `(x, y)` in document coordinates.
    pub fn formula_at(&self, x: f32, y: f32) -> Option<usize> {
        self.formulas.iter().position(|f| {
            let (px, py) = if f.display { (0.0, 0.0) } else { (5.0, 3.0) };
            x >= f.x - px && x <= f.x + f.w + px && y >= f.y - py && y <= f.y + f.h + py
        })
    }

    /// Index of the Mermaid diagram under `(x, y)` in document coordinates.
    pub fn diagram_at(&self, x: f32, y: f32) -> Option<usize> {
        self.diagrams
            .iter()
            .position(|d| x >= d.x && x <= d.x + d.w && y >= d.y && y <= d.y + d.h)
    }

    /// Whether `block` is a rendered formula / Mermaid block that is edited
    /// only through its popup.
    pub fn is_render_only_block(&self, block: usize) -> bool {
        self.diagrams.iter().any(|d| d.block == block)
            || self
                .formulas
                .iter()
                .any(|f| f.display && f.block == block)
    }

    /// Index of the page boundary whose inter-page blank strip contains
    /// `(x, y)`, in document coordinates.
    ///
    /// With the gap visible the whole strip between two consecutive sheets
    /// counts (the same horizontal extent as the paper). Once collapsed only
    /// a narrow band around the shared seam remains as the target for
    /// double-clicking the blank back open.
    pub fn page_gap_at(&self, x: f32, y: f32) -> Option<usize> {
        if self.fill || self.continuous || self.pages.len() < 2 {
            return None;
        }
        for index in 0..self.pages.len() - 1 {
            let current = self.pages[index];
            let next = self.pages[index + 1];
            if x < current.x - 1.0 || x > current.x + current.width + 1.0 {
                continue;
            }
            let bottom = current.y + current.height;
            if self.gap_hidden {
                // Pages touch at `bottom`; the seam line itself is drawn
                // around `next.y - 1 .. next.y`.
                let seam = (bottom + next.y) * 0.5;
                if (y - seam).abs() <= 5.0 {
                    return Some(index);
                }
            } else if y >= bottom - 0.5 && y <= next.y + 0.5 && next.y > bottom + 0.5 {
                return Some(index);
            }
        }
        None
    }
}

/// Vertical flow with page breaks.
struct Flow {
    y: f32,
    page: usize,
    gap: f32,
    page_height: f32,
    top: f32,
    bottom: f32,
    paged: bool,
}

impl Flow {
    fn page_top(&self, page: usize) -> f32 {
        if page == 0 {
            self.gap
        } else {
            self.gap + page as f32 * (self.page_height + self.gap)
        }
    }

    fn content_top(&self) -> f32 {
        self.page_top(self.page) + self.top
    }

    fn at_page_top(&self) -> bool {
        (self.y - self.content_top()).abs() < 0.5
    }

    fn space(&mut self, amount: f32) {
        if !self.at_page_top() {
            self.y += amount;
        }
    }

    fn fit(&mut self, height: f32) {
        if !self.paged || self.at_page_top() {
            return;
        }
        let limit = self.page_top(self.page) + self.page_height - self.bottom;
        if self.y + height > limit {
            self.page += 1;
            self.y = self.content_top();
        }
    }

    fn usable_height(&self) -> f32 {
        if self.paged {
            (self.page_height - self.top - self.bottom).max(1.0)
        } else {
            f32::INFINITY
        }
    }
}

/// Indentation of each container level.
fn indents(containers: &[Container], style: &EditorStyle, zoom: f32) -> Vec<f32> {
    let t = &style.typography;
    let mut x = 0.0;
    let mut out = vec![0.0];
    for container in containers {
        x += match container {
            Container::Quote { .. } => t.quote_indent * zoom,
            Container::Item { .. } => t.list_indent * zoom,
        };
        out.push(x);
    }
    out
}

/// Whether `block` is the first block of its container at `depth`.
fn starts_container(doc: &Document, index: usize, depth: usize) -> bool {
    let container = doc.blocks[index].containers[depth];
    index == 0
        || !doc.blocks[index - 1]
            .containers
            .get(depth)
            .is_some_and(|other| other.same(&container))
}

/// Shared state while laying out the blocks.
struct Pass<'a> {
    doc: &'a Document,
    fonts: &'a Fonts,
    style: &'a EditorStyle,
    z: f32,
    text_x: f32,
    layout: Layout,
    flow: Flow,
    numbers: HashMap<u64, u64>,
    bars: HashMap<u64, (usize, f32)>,
    rows: usize,
}

impl Pass<'_> {
    /// Bars of the block quotes around one visual row of `block`.
    fn quote_bars(&mut self, block: &Block, indent: &[f32], first: bool, top: f32, bottom: f32) {
        let z = self.z;
        for (depth, container) in block.containers.iter().enumerate() {
            let Container::Quote { id } = container else {
                continue;
            };
            let x = self.text_x + indent[depth] + 2.0 * z;
            let from = match self.bars.get(id) {
                Some((page, end)) if *page == self.flow.page && first => *end,
                _ => top,
            };
            self.layout.decor.push(Decor::Rect {
                x,
                y: from,
                w: 3.0 * z,
                h: bottom - from,
                color: self.style.palette.quote_bar,
            });
            self.bars.insert(*id, (self.flow.page, bottom));
        }
    }

    /// Bullets, numbers and checkboxes of the list items starting at `index`.
    fn markers(&mut self, index: usize, indent: &[f32], m: &BlockMetrics, marker_y: f32) {
        let t = &self.style.typography;
        let p = &self.style.palette;
        let z = self.z;
        let doc = self.doc;
        let mut level = 0;
        for (depth, container) in doc.blocks[index].containers.iter().enumerate() {
            let Container::Item { list, task, .. } = container else {
                continue;
            };
            if starts_container(doc, index, depth) {
                let right = self.text_x + indent[depth + 1];
                let marker_size = m.size.min(t.body_size * z);
                let marker_height = m.line_height;
                if let Some(checked) = task {
                    let size = (marker_size * 0.95).round();
                    let x = right - 10.0 * z - size;
                    let y = marker_y + ((marker_height - size) / 2.0).max(0.0);
                    self.layout.decor.push(Decor::Checkbox {
                        x,
                        y,
                        size,
                        checked: *checked,
                    });
                    self.layout.tasks.push(TaskBox {
                        x,
                        y,
                        size,
                        block: index,
                        depth,
                    });
                    if list.ordered {
                        let number = *self.numbers.get(&list.id).unwrap_or(&list.start);
                        self.numbers.insert(list.id, number + 1);
                    }
                } else {
                    let text = if list.ordered {
                        let number = *self.numbers.get(&list.id).unwrap_or(&list.start);
                        self.numbers.insert(list.id, number + 1);
                        format!("{number}.")
                    } else {
                        BULLETS[level % BULLETS.len()].to_string()
                    };
                    let text_width = self.fonts.width(Face::Sans, &text, marker_size);
                    let offset = if list.ordered { 8.0 } else { 12.0 } * z;
                    self.layout.decor.push(Decor::Marker {
                        text,
                        x: right - offset - text_width,
                        y: marker_y,
                        size: marker_size,
                        height: marker_height,
                        color: p.marker,
                    });
                }
            }
            level += 1;
        }
    }
}

pub fn compute(
    doc: &Document,
    fonts: &Fonts,
    style: &EditorStyle,
    paper: &Paper,
    viewport: Size,
    zoom: f32,
    gap_hidden: bool,
    lookups: Lookups<'_>,
) -> Layout {
    let images = lookups.images;
    let t = &style.typography;
    let p = &style.palette;
    let z = zoom.max(0.05);
    let fill = paper.is_fill() || paper.size_px().is_none();
    let continuous = paper.is_continuous() && !fill;
    let gap_hidden = gap_hidden && !fill && !continuous;
    let gap = if fill || continuous || gap_hidden {
        0.0
    } else {
        t.page_gap
    };

    let (page_w, full_page_h) = match paper.size_px() {
        Some((w, h)) if !fill => (w * z, h * z),
        _ => (viewport.width.max(1.0), f32::INFINITY),
    };
    let width = if fill {
        page_w
    } else {
        (page_w + 2.0 * gap).max(viewport.width)
    };
    let page_x = if fill {
        0.0
    } else {
        ((width - page_w) / 2.0).max(gap)
    };

    let (mut margin_left, mut margin_right, raw_margin_top, raw_margin_bottom) = if fill {
        let pad = t.fill_padding;
        (pad, pad, pad, pad)
    } else {
        let margins = &paper.margins;
        (
            margins.left.to_px() * z,
            margins.right.to_px() * z,
            margins.top.to_px() * z,
            margins.bottom.to_px() * z,
        )
    };
    // Hiding the page gap crops the top and bottom margin whitespace while
    // keeping the same pagination capacity (H - top - bottom). Each visible
    // sheet keeps 3 mm of paper beyond its content edge so consecutive pages
    // meet at a thin seam with a small breathing gap on both sides.
    let (page_h, margin_top, margin_bottom) = if gap_hidden {
        let keep = (Measure::mm(HIDDEN_MARGIN_KEEP_MM).to_px() * z).max(0.0);
        let top_keep = keep.min(raw_margin_top);
        let bottom_keep = keep.min(raw_margin_bottom);
        let visible_h = (full_page_h - raw_margin_top - raw_margin_bottom + top_keep + bottom_keep)
            .max(top_keep + bottom_keep + 1.0);
        (visible_h, top_keep, bottom_keep)
    } else {
        (full_page_h, raw_margin_top, raw_margin_bottom)
    };
    let min_text = MIN_TEXT_WIDTH.min(page_w * 0.5);
    if page_w - margin_left - margin_right < min_text {
        let room = (page_w - min_text).max(0.0);
        let scale = room / (margin_left + margin_right).max(1.0);
        margin_left *= scale;
        margin_right *= scale;
    }
    let text_x = page_x + margin_left;
    let text_w = (page_w - margin_left - margin_right).max(1.0);

    let mut pass = Pass {
        doc,
        fonts,
        style,
        z,
        text_x,
        layout: Layout {
            fill,
            continuous,
            gap_hidden,
            zoom: z,
            margin_left,
            margin_right,
            margin_top,
            margin_bottom,
            ..Layout::default()
        },
        flow: Flow {
            y: gap + margin_top,
            page: 0,
            gap,
            page_height: page_h,
            top: margin_top,
            bottom: margin_bottom,
            paged: !fill,
        },
        numbers: HashMap::new(),
        bars: HashMap::new(),
        rows: 0,
    };

    let mut index = 0;
    while index < doc.blocks.len() {
        let block = &doc.blocks[index];
        let table = doc.table_range(index);
        let end = table.map(|(_, end)| end).unwrap_or(index + 1);
        let m = metrics(block.leaf, style, z);
        let indent = indents(&block.containers, style, z);
        let left = text_x + indent[block.containers.len()];
        let width = (text_w - indent[block.containers.len()]).max(MIN_TEXT_WIDTH.min(text_w));

        if index > 0 {
            pass.flow.space(m.space_before);
        }

        let next = doc.blocks.get(end);
        let tight = match block.inner() {
            Some(Container::Item { list, .. }) => {
                list.tight
                    && next.is_some_and(|next| {
                        next.containers
                            .iter()
                            .any(|c| c.list().is_some_and(|other| other.id == list.id))
                    })
            }
            _ => false,
        };
        let space_after = if tight {
            (t.paragraph_spacing * 0.3).max(1.0) * z
        } else {
            m.space_after
        };

        if let Some(table) = table {
            pass.table(table, &indent, left, width, images);
            pass.flow.y += space_after;
            index = end;
            continue;
        }

        if block.leaf == Leaf::Code
            && let Some(size) = (lookups.custom)(index, width, pass.flow.usable_height())
        {
            let available = Size::new(width, pass.flow.usable_height());
            pass.custom(index, &indent, left, available, size);
            pass.flow.y += space_after;
            index += 1;
            continue;
        }

        let raw = block.leaf.is_raw();
        let pad = if raw { CODE_PAD * z } else { 0.0 };
        let (image_sizes, image_runs) = block_images(
            block,
            images,
            z,
            width,
            pass.flow.usable_height() - m.line_height,
        );
        let rows = if block.leaf == Leaf::Rule {
            vec![(0, 0, vec![0.0])]
        } else {
            let inner = if raw { width - 2.0 * pad } else { width };
            wrap(block, fonts, &m, inner.max(1.0), &image_sizes)
        };
        let count = rows.len();

        for (row, (start, end, mut xs)) in rows.into_iter().enumerate() {
            let first = row == 0;
            let last = row + 1 == count;

            // Paragraph / heading alignment (DocLite 0.47 `textAlign`).
            if matches!(block.leaf, Leaf::Paragraph | Leaf::Heading(_)) {
                let row_w = xs.last().copied().unwrap_or(0.0);
                let extra = (width - row_w).max(0.0);
                match block.align {
                    TextAlign::Center => {
                        let dx = extra / 2.0;
                        for x in &mut xs {
                            *x += dx;
                        }
                    }
                    TextAlign::Right => {
                        for x in &mut xs {
                            *x += extra;
                        }
                    }
                    TextAlign::Justify if !last => {
                        let spaces = block.chars[start..end]
                            .iter()
                            .filter(|c| **c == ' ' || **c == SOFT)
                            .count();
                        if spaces > 0 && extra > 0.0 {
                            let mut seen = 0usize;
                            for k in 0..end - start {
                                xs[k] += extra * seen as f32 / spaces as f32;
                                if matches!(block.chars[start + k], ' ' | SOFT) {
                                    seen += 1;
                                }
                            }
                            xs[end - start] += extra;
                        }
                    }
                    _ => {}
                }
            }
            let top_pad = if first { pad } else { 0.0 };
            let bottom_pad = if last { pad } else { 0.0 };

            let (row_height, image_height) = if block.leaf == Leaf::Rule {
                (RULE_HEIGHT * z, 0.0)
            } else {
                row_height(&image_sizes, start, end, &m, z)
            };

            pass.flow.fit(top_pad + row_height + bottom_pad);
            let y = pass.flow.y + top_pad;
            let row_top = pass.flow.y;
            let row_bottom = y + row_height + bottom_pad;

            pass.quote_bars(block, &indent, first, row_top, row_bottom);

            if raw {
                pass.layout.decor.push(Decor::Rect {
                    x: left,
                    y: row_top,
                    w: width,
                    h: top_pad + row_height + bottom_pad,
                    color: p.code_background,
                });
            }

            if block.leaf == Leaf::Rule {
                pass.layout.decor.push(Decor::Rect {
                    x: left,
                    y: y + row_height / 2.0,
                    w: width,
                    h: z.max(1.0),
                    color: p.rule,
                });
            }

            let marker_y = y + row_height
                - m.line_height
                - if image_height > 0.0 {
                    IMAGE_GAP * z
                } else {
                    0.0
                };
            if first {
                pass.markers(index, &indent, &m, marker_y);
            }

            let x0 = left + if raw { pad } else { 0.0 };
            let line_images = place_images(
                &mut pass.layout,
                &image_runs,
                (start, end),
                &xs,
                x0,
                y + row_height - IMAGE_GAP * z,
            );

            pass.layout.lines.push(Line {
                block: index,
                start,
                end,
                xs: xs.into_iter().map(|x| x + x0).collect(),
                y,
                height: row_height,
                size: m.size,
                color: m.color,
                last,
                page: pass.flow.page,
                images: line_images,
                cell: None,
            });

            pass.flow.y = y + row_height + bottom_pad;
        }

        pass.flow.y += space_after;
        index += 1;
    }

    let Pass {
        mut layout, flow, ..
    } = pass;

    if fill {
        let content_height = flow.y + margin_bottom;
        let height = content_height.max(viewport.height);
        layout.pages.push(PageRect {
            x: 0.0,
            y: 0.0,
            width: page_w,
            height,
        });
        layout.width = page_w;
        layout.height = height;
        layout.content_height = content_height;
    } else {
        let count = flow.page + 1;
        for page in 0..count {
            layout.pages.push(PageRect {
                x: page_x,
                y: flow.page_top(page),
                width: page_w,
                height: page_h,
            });
        }
        layout.width = width;
        layout.height = flow.page_top(count);
        layout.content_height = layout.height;
    }

    // Inline `$…$` formulas, for hover / click-to-edit in the widget.
    let mut inline_hits: Vec<FormulaHit> = Vec::new();
    for line in &layout.lines {
        let Some(block) = doc.blocks.get(line.block) else {
            continue;
        };
        let mut i = line.start;
        while i < line.end {
            if !block.styles.get(i).is_some_and(|s| s.math) {
                i += 1;
                continue;
            }
            let start = i;
            while i < line.end && block.styles.get(i).is_some_and(|s| s.math) {
                i += 1;
            }
            let end = i;
            let raw: String = block.chars[start..end].iter().collect();
            let tex = raw
                .strip_prefix('$')
                .and_then(|s| s.strip_suffix('$'))
                .unwrap_or(&raw)
                .to_string();
            let x0 = line.xs.get(start - line.start).copied().unwrap_or(0.0);
            let x1 = line.xs.get(end - line.start).copied().unwrap_or(x0);
            inline_hits.push(FormulaHit {
                block: line.block,
                start,
                end,
                x: x0,
                y: line.y,
                w: (x1 - x0).max(1.0),
                h: line.height,
                display: false,
                tex,
            });
        }
    }
    layout.formulas.extend(inline_hits);

    layout
}

/// A wrapped line: `(start, end, xs)`.
type Row = (usize, usize, Vec<f32>);

/// Breaks a block into lines with x positions relative to the line start.
fn wrap(
    block: &Block,
    fonts: &Fonts,
    m: &BlockMetrics,
    width: f32,
    images: &[Option<(f32, f32)>],
) -> Vec<Row> {
    let chars = &block.chars;
    let len = chars.len();
    let mut used: Vec<f32> = (0..len)
        .map(|i| match images.get(i).copied().flatten() {
            Some((w, _)) => w,
            None => advance(fonts, block.leaf, &block.styles[i], chars[i], m.size),
        })
        .collect();
    // Inline formulas are atomic: every source character shares the measured
    // width so the caret keeps a sensible position inside the formula.
    if let Some(renderer) = crate::extension::inline_math_renderer() {
        let mut i = 0usize;
        while i < len {
            if !block.styles[i].math {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < len && block.styles[j].math {
                j += 1;
            }
            let raw: String = chars[i..j].iter().collect();
            let tex = raw
                .strip_prefix('$')
                .and_then(|s| s.strip_suffix('$'))
                .unwrap_or(&raw);
            if let Some(measured) = renderer.measure(tex, m.size * 0.98) {
                let total = (measured.width + m.size * 0.06).max(0.0);
                let each = total / (j - i).max(1) as f32;
                for slot in &mut used[i..j] {
                    *slot = each;
                }
            }
            i = j;
        }
    }
    let advance_at = |i: usize| -> f32 { used[i] };
    let breakable = |i: usize| {
        !block.styles[i].math
            && (chars[i] == ' ' || chars[i] == SOFT)
            && images.get(i).copied().flatten().is_none()
    };

    let mut rows = Vec::new();
    let mut start = 0usize;
    let mut x = 0.0f32;
    let mut xs = vec![0.0f32];
    let mut last_space: Option<usize> = None;
    let mut i = 0usize;

    while i < len {
        let c = chars[i];

        if c == '\n' {
            xs.push(x);
            rows.push((start, i + 1, std::mem::replace(&mut xs, vec![0.0])));
            start = i + 1;
            x = 0.0;
            last_space = None;
            i += 1;
            continue;
        }

        let w = advance_at(i);

        if !breakable(i)
            && i > start
            && w > 0.0
            && x + w > width
            && !(block.styles[i].math && i > 0 && block.styles[i - 1].math)
        {
            let brk = match last_space {
                Some(space) => space + 1,
                None => i,
            };
            xs.truncate(brk - start + 1);
            rows.push((start, brk, std::mem::replace(&mut xs, vec![0.0])));
            start = brk;
            x = 0.0;
            last_space = None;
            for j in start..i {
                x += advance_at(j);
                xs.push(x);
            }
            continue;
        }

        x += w;
        xs.push(x);
        if breakable(i) {
            last_space = Some(i);
        }
        i += 1;
    }

    rows.push((start, len, xs));
    rows
}

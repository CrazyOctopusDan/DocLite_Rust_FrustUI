use std::sync::Arc;

use egui::{
    pos2, vec2, Align as EAlign, Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, Stroke,
    TextFormat, Ui,
};

use crate::i18n::Lang;
use crate::markdown::{Align, Block, BlockKind, Run, Style, TableStyle, TableWidth};
use crate::theme::Theme;

// ---------------------------------------------------------------------------
// Page setup
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SizeKey {
    A4,
    A5,
    Letter,
}

#[derive(Clone, Copy, Debug)]
pub struct PageSetup {
    pub size: SizeKey,
    pub landscape: bool,
    pub margin_top: f32,
    pub margin_right: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            size: SizeKey::A4,
            landscape: false,
            margin_top: 25.4,
            margin_right: 25.4,
            margin_bottom: 25.4,
            margin_left: 25.4,
        }
    }
}

const MM_TO_PX: f32 = 96.0 / 25.4;

pub struct PageMetrics {
    pub width_mm: f32,
    pub height_mm: f32,
    pub width_px: f32,
    pub height_px: f32,
    pub margin_top_px: f32,
    pub margin_right_px: f32,
    pub margin_bottom_px: f32,
    pub margin_left_px: f32,
    pub content_width_px: f32,
    pub content_height_px: f32,
}

impl PageSetup {
    pub fn metrics(&self) -> PageMetrics {
        let (mut width, mut height) = match self.size {
            SizeKey::A4 => (210.0, 297.0),
            SizeKey::A5 => (148.0, 210.0),
            SizeKey::Letter => (215.9, 279.4),
        };
        if self.landscape {
            std::mem::swap(&mut width, &mut height);
        }
        let mt = self.margin_top * MM_TO_PX;
        let mr = self.margin_right * MM_TO_PX;
        let mb = self.margin_bottom * MM_TO_PX;
        let ml = self.margin_left * MM_TO_PX;
        PageMetrics {
            width_mm: width,
            height_mm: height,
            width_px: width * MM_TO_PX,
            height_px: height * MM_TO_PX,
            margin_top_px: mt,
            margin_right_px: mr,
            margin_bottom_px: mb,
            margin_left_px: ml,
            content_width_px: width * MM_TO_PX - ml - mr,
            content_height_px: height * MM_TO_PX - mt - mb,
        }
    }

    pub fn label(&self, lang: Lang) -> String {
        let orientation = match (lang.is_en(), self.landscape) {
            (false, false) => "纵向",
            (false, true) => "横向",
            (true, false) => "Portrait",
            (true, true) => "Landscape",
        };
        let size = match self.size {
            SizeKey::A4 => "A4",
            SizeKey::A5 => "A5",
            SizeKey::Letter => "Letter",
        };
        format!("{} {}", size, orientation)
    }

    pub fn size_label(&self) -> &'static str {
        match self.size {
            SizeKey::A4 => "A4",
            SizeKey::A5 => "A5",
            SizeKey::Letter => "Letter",
        }
    }

    pub fn normalized(mut self) -> Self {
        // Shipped `_o()`: clamp 0…60 and round to one decimal (dist/assets/index-BNBj8Eod.js @1297810).
        let round = |v: f32| ((v.clamp(0.0, 60.0) * 10.0).round()) / 10.0;
        self.margin_top = round(self.margin_top);
        self.margin_right = round(self.margin_right);
        self.margin_bottom = round(self.margin_bottom);
        self.margin_left = round(self.margin_left);
        self
    }
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

pub const FONT_UI: &str = "ui";
pub const FONT_UI_BOLD: &str = "ui_bold";
pub const FONT_MONO: &str = "mono";
pub const FONT_DOC: &str = "doc";
pub const FONT_DOC_BOLD: &str = "doc_bold";
pub const FONT_MATH: &str = "math";
pub const FONT_MATH_SYM: &str = "math_sym";

pub fn ui_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn ui_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_UI_BOLD.into()))
}

pub fn mono_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn doc_font(size: f32, bold: bool) -> FontId {
    if bold {
        FontId::new(size, FontFamily::Name(FONT_DOC_BOLD.into()))
    } else {
        FontId::new(size, FontFamily::Name(FONT_DOC.into()))
    }
}

pub fn math_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_MATH.into()))
}

/// Symbols (the display integral) come from Cambria Math when the machine has
/// it: its glyph is drawn thin and tall, unlike the heavy integral a text face
/// carries.
pub fn math_sym_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_MATH_SYM.into()))
}

// ---------------------------------------------------------------------------
// Math approximation
// ---------------------------------------------------------------------------

fn superscript_char(c: char) -> Option<char> {
    Some(match c {
        '0' => '\u{2070}',
        '1' => '\u{00b1}',
        '2' => '\u{00b2}',
        '3' => '\u{00b3}',
        '4' => '\u{2074}',
        '5' => '\u{2075}',
        '6' => '\u{2076}',
        '7' => '\u{2077}',
        '8' => '\u{2078}',
        '9' => '\u{2079}',
        'a' => '\u{1d43}',
        'b' => '\u{1d47}',
        'c' => '\u{1d9c}',
        'n' => '\u{207f}',
        'x' => '\u{02e3}',
        _ => return None,
    })
}

fn subscript_char(c: char) -> Option<char> {
    Some(match c {
        '0' => '\u{2080}',
        '1' => '\u{2081}',
        '2' => '\u{2082}',
        '3' => '\u{2083}',
        '4' => '\u{2084}',
        '5' => '\u{2085}',
        '6' => '\u{2086}',
        '7' => '\u{2087}',
        '8' => '\u{2088}',
        '9' => '\u{2089}',
        _ => return None,
    })
}

fn greek(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "phi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Omega" => "Ω",
        "Sigma" => "Σ",
        "Delta" => "Δ",
        "Pi" => "Π",
        _ => return None,
    })
}

pub fn math_plain(latex: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = latex.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            let mut name = String::new();
            i += 1;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                name.push(chars[i]);
                i += 1;
            }
            if name.is_empty() {
                if i < chars.len() {
                    if chars[i] == ',' || chars[i] == ';' || chars[i] == ':' || chars[i] == '!' {
                        out.push(' ');
                    } else {
                        out.push(chars[i]);
                    }
                    i += 1;
                }
                continue;
            }
            let symbol = match name.as_str() {
                "int" => "∫",
                "sum" => "∑",
                "prod" => "∏",
                "sqrt" => "√",
                "cdot" => "·",
                "times" => "×",
                "div" => "÷",
                "pm" => "±",
                "le" | "leq" => "≤",
                "ge" | "geq" => "≥",
                "ne" | "neq" => "≠",
                "infty" => "∞",
                "to" | "rightarrow" => "→",
                "leftarrow" => "←",
                "approx" => "≈",
                "partial" => "∂",
                "ldots" | "dots" => "…",
                "quad" | "qquad" | "," => " ",
                "frac" => "",
                "text" | "mathrm" => "",
                "left" | "right" | "big" | "Big" => "",
                "displaystyle" => "",
                other => greek(other).unwrap_or(""),
            };
            out.push_str(symbol);
            continue;
        }
        if c == '^' || c == '_' {
            let sup = c == '^';
            i += 1;
            let mut argument = String::new();
            if i < chars.len() && chars[i] == '{' {
                i += 1;
                while i < chars.len() && chars[i] != '}' {
                    argument.push(chars[i]);
                    i += 1;
                }
                if i < chars.len() {
                    i += 1;
                }
            } else if i < chars.len() {
                argument.push(chars[i]);
                i += 1;
            }
            for ch in argument.chars() {
                if let Some(mapped) = if sup {
                    superscript_char(ch)
                } else {
                    subscript_char(ch)
                } {
                    out.push(mapped);
                } else {
                    if sup {
                        out.push('^');
                    } else {
                        out.push('_');
                    }
                    out.push(ch);
                }
            }
            continue;
        }
        if c == '{' || c == '}' {
            i += 1;
            continue;
        }
        if c == '&' {
            out.push(' ');
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out.replace("  ", " ").trim().to_string()
}

fn is_math_italic(ch: char) -> bool {
    ch.is_ascii_alphabetic()
}

// ---------------------------------------------------------------------------
// Layout job helpers
// ---------------------------------------------------------------------------

struct JobCtx<'a> {
    theme: &'a Theme,
    quote: bool,
    base_size: f32,
    line_height: f32,
}

fn push_section(job: &mut egui::text::LayoutJob, text: &str, format: TextFormat) {
    if text.is_empty() {
        return;
    }
    job.append(text, 0.0, format);
}

fn format_for(ctx: &JobCtx, style: Style, size: f32) -> TextFormat {
    let mut size = size;
    let color = if ctx.quote {
        ctx.theme.muted
    } else if style.link {
        ctx.theme.link
    } else {
        ctx.theme.text
    };
    let mut format = TextFormat {
        color,
        line_height: Some(ctx.line_height * (size / ctx.base_size)),
        ..Default::default()
    };
    if style.code {
        format.font_id = mono_font(size * 0.87);
        format.background = ctx.theme.code_bg;
    } else if style.math {
        format.font_id = math_font(size);
        format.italics = true;
    } else {
        format.font_id = doc_font(size, style.bold);
        format.italics = style.italic;
    }
    if style.sup || style.sub {
        size *= 0.72;
        if style.sup {
            format.valign = EAlign::TOP;
        } else {
            format.valign = EAlign::BOTTOM;
        }
        format.font_id = if style.math {
            math_font(size)
        } else {
            doc_font(size, style.bold)
        };
        format.line_height = Some(ctx.line_height * (size / ctx.base_size));
    }
    if style.strike {
        format.strikethrough = Stroke::new(1.0, color);
    }
    if style.link {
        format.underline = Stroke::new(1.0, color);
    }
    format
}

fn build_runs_job(runs: &[Run], ctx: &JobCtx, size: f32, wrap: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    job.break_on_newline = true;
    for run in runs {
        if run.style.math {
            let text = math_plain(&run.text);
            let mut format = format_for(ctx, run.style, size);
            format.italics = true;
            push_section(&mut job, &text, format);
        } else {
            let mut format = format_for(ctx, run.style, size);
            if run.style.code {
                format.background = ctx.theme.code_bg;
                format.font_id = mono_font(size * 0.87);
                push_section(&mut job, "\u{2009}", format.clone());
                push_section(&mut job, &run.text, format.clone());
                push_section(&mut job, "\u{2009}", format);
            } else {
                if run.style.sup || run.style.sub {
                    format.font_id = doc_font(size * 0.72, run.style.bold);
                    format.line_height = Some(ctx.line_height * 0.72);
                }
                push_section(&mut job, &run.text, format);
            }
        }
    }
    if job.sections.is_empty() {
        job.append(" ", 0.0, format_for(ctx, Style::default(), size));
    }
    job
}

fn layout_job(ui: &Ui, job: egui::text::LayoutJob) -> Arc<Galley> {
    ui.ctx().fonts(|fonts| fonts.layout_job(job))
}

// ---------------------------------------------------------------------------
// Row kinds
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub enum RowKind {
    Galley {
        galley: Arc<Galley>,
        x: f32,
        width: f32,
        align: Align,
        quote: bool,
        decor: Decor,
    },
    CodeLine {
        galley: Arc<Galley>,
        line_index: usize,
    },
    TableRow {
        cells: Vec<Arc<Galley>>,
        col_x: Vec<f32>,
        col_w: Vec<f32>,
        aligns: Vec<Align>,
        is_header: bool,
        row_index: usize,
        body_index: usize,
        style: TableStyle,
        table_width: f32,
        table_x: f32,
        focus_col: Option<usize>,
        /// Ink centre of a reference line in this row's face, so every cell in
        /// a row shares one baseline no matter which glyphs it holds.
        ink_ref: f32,
    },
    Marker {
        // A list item: marker plus wrapped text.
        marker: String,
        marker_color: Color32,
        galley: Arc<Galley>,
        indent: f32,
        /// Index of this item inside its list block, so a single item can be
        /// handed over to the inline editor while the rest stays drawn.
        item_index: usize,
    },
    Mermaid {
        layout: MermaidLayout,
    },
    DisplayMath {
        latex: String,
        height: f32,
    },
    Image {
        alt: String,
        src: String,
    },
    Rule,
    RawHtml {
        galley: Arc<Galley>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decor {
    Plain,
    Quote,
}

impl Row {
    fn kind_name(&self) -> &'static str {
        match &self.kind {
            RowKind::Galley { .. } => "galley",
            RowKind::CodeLine { .. } => "code",
            RowKind::TableRow { .. } => "table",
            RowKind::Marker { .. } => "list",
            RowKind::Mermaid { .. } => "mermaid",
            RowKind::DisplayMath { .. } => "math",
            RowKind::Image { .. } => "image",
            RowKind::Rule => "rule",
            RowKind::RawHtml { .. } => "raw",
        }
    }
}

#[derive(Clone)]
pub struct Row {
    pub kind: RowKind,
    pub height: f32,
    pub width: f32,
}

pub struct PackedRow {
    pub block: usize,
    pub page: usize,
    pub y: f32,
    pub row: Row,
}

pub struct PlacedRow {
    pub block: usize,
    pub page: usize,
    pub rect: Rect,
    pub kind: RowKind,
    pub x: f32,
    pub width: f32,
}

// ---------------------------------------------------------------------------
// Mermaid flowcharts
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct MermaidLayout {
    pub nodes: Vec<MermaidNode>,
    pub edges: Vec<MermaidEdge>,
    pub width: f32,
    pub height: f32,
    pub parsing_ok: bool,
    pub raw: String,
}

#[derive(Clone)]
pub struct MermaidNode {
    pub label: String,
    pub rect: Rect,
    pub diamond: bool,
    pub index: usize,
}

#[derive(Clone)]
pub struct MermaidEdge {
    pub from: usize,
    pub to: usize,
    pub label: Option<String>,
}

pub fn parse_mermaid(code: &str, avail_width: f32, scale: f32) -> MermaidLayout {
    let mut nodes: Vec<(String, String, bool)> = Vec::new(); // id,label,diamond
    let mut edges: Vec<MermaidEdge> = Vec::new();
    let mut after_graph = false;
    let mut ok = false;

    let node_index =
        |nodes: &Vec<(String, String, bool)>, id: &str| nodes.iter().position(|n| n.0 == id);

    for raw in code.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        let lower = line.to_lowercase();
        if lower.starts_with("graph") || lower.starts_with("flowchart") {
            after_graph = true;
            ok = true;
            continue;
        }
        if !after_graph {
            continue;
        }
        if lower.starts_with("subgraph")
            || lower == "end"
            || lower.starts_with("style ")
            || lower.starts_with("classdef")
        {
            continue;
        }
        // Parse a chain like A[text] -->|label| B{text}
        let mut rest = line;
        let mut prev_index: Option<usize> = None;
        let mut pending_label: Option<String> = None;
        loop {
            let rest_trim = rest.trim_start();
            if rest_trim.is_empty() {
                break;
            }
            // Parse the node at the start of the remaining text.
            let mut id_end = 0usize;
            let mut stop = false;
            for (pos, c) in rest_trim.char_indices() {
                if c.is_whitespace()
                    || c == '['
                    || c == '('
                    || c == '{'
                    || c == ':'
                    || c == '-'
                    || c == '|'
                {
                    id_end = pos;
                    stop = true;
                    break;
                }
                id_end = pos + c.len_utf8();
            }
            if !stop {
                id_end = rest_trim.len();
            }
            if id_end == 0 {
                break;
            }
            let id = rest_trim[..id_end].trim().to_string();
            if id.is_empty() {
                break;
            }
            let mut shape_rest = rest_trim[id_end..].trim_start();
            let (label, diamond, consumed) = if shape_rest.starts_with('[') {
                if let Some(end) = shape_rest.find(']') {
                    (
                        shape_rest[1..end].trim().trim_matches('"').to_string(),
                        false,
                        end + 1,
                    )
                } else {
                    (id.clone(), false, 0)
                }
            } else if shape_rest.starts_with('{') {
                if let Some(end) = shape_rest.find('}') {
                    (shape_rest[1..end].trim().to_string(), true, end + 1)
                } else {
                    (id.clone(), true, 0)
                }
            } else if shape_rest.starts_with('(') {
                if let Some(end) = shape_rest.find(')') {
                    (shape_rest[1..end].trim().to_string(), false, end + 1)
                } else {
                    (id.clone(), false, 0)
                }
            } else {
                (id.clone(), false, 0)
            };
            let idx = match node_index(&nodes, &id) {
                Some(i) => i,
                None => {
                    nodes.push((id.clone(), label, diamond));
                    nodes.len() - 1
                }
            };
            if let Some(p) = prev_index {
                edges.push(MermaidEdge {
                    from: p,
                    to: idx,
                    label: pending_label.take(),
                });
            }
            prev_index = Some(idx);
            if consumed > 0 {
                shape_rest = &shape_rest[consumed..];
            }
            shape_rest = shape_rest.trim_start();
            let arrow = shape_rest
                .find("-->")
                .or_else(|| shape_rest.find("---"))
                .or_else(|| shape_rest.find("==>"));
            let Some(arrow_pos) = arrow else {
                break;
            };
            rest = &shape_rest[arrow_pos + 3..];
            let trimmed = rest.trim_start();
            if trimmed.starts_with('|') {
                if let Some(rel) = trimmed[1..].find('|') {
                    let end = 1 + rel;
                    pending_label = Some(trimmed[1..end].trim().to_string());
                    rest = &trimmed[end + 1..];
                } else {
                    pending_label = None;
                    rest = trimmed;
                }
            } else {
                pending_label = None;
                rest = trimmed;
            }
        }
    }

    if nodes.is_empty() {
        return MermaidLayout {
            nodes: Vec::new(),
            edges: Vec::new(),
            width: avail_width,
            height: 70.0 * scale,
            parsing_ok: false,
            raw: code.to_string(),
        };
    }

    // Assign levels by longest path from roots.
    let mut levels = vec![0usize; nodes.len()];
    for _ in 0..nodes.len() {
        let mut changed = false;
        for edge in &edges {
            if levels[edge.to] < levels[edge.from] + 1 {
                levels[edge.to] = levels[edge.from] + 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let level_count = levels.iter().copied().max().unwrap_or(0) + 1;
    let node_height = 46.0 * scale;
    let v_gap = 32.0 * scale;
    let mut level_nodes: Vec<Vec<usize>> = vec![Vec::new(); level_count];
    for (index, level) in levels.iter().enumerate() {
        level_nodes[*level].push(index);
    }

    let label_font = 15.0 * scale;
    let measure =
        |text: &str| (text.chars().count() as f32 * label_font * 0.95).min(avail_width * 0.6);

    let max_per_level = level_nodes.iter().map(|v| v.len()).max().unwrap_or(1);
    let mut width = 0f32;
    for level in level_nodes.iter() {
        let mut row_width = 0f32;
        for index in level {
            let node = &nodes[*index];
            let w = if node.2 {
                (measure(&node.1) + 64.0 * scale).max(120.0 * scale)
            } else {
                (measure(&node.1) + 44.0 * scale).max(112.0 * scale)
            };
            row_width += w;
        }
        row_width += 32.0 * scale * (level.len().saturating_sub(1) as f32);
        width = width.max(row_width);
    }
    width = width.min(avail_width).max(180.0 * scale);
    let mut y = 10.0 * scale;
    let mut node_rects: Vec<Rect> = vec![Rect::NOTHING; nodes.len()];
    for (level, indices) in level_nodes.iter().enumerate() {
        let mut row_width = 0f32;
        let mut widths = Vec::new();
        for index in indices {
            let node = &nodes[*index];
            let w = if node.2 {
                (measure(&node.1) + 64.0 * scale).max(120.0 * scale)
            } else {
                (measure(&node.1) + 44.0 * scale).max(112.0 * scale)
            };
            widths.push(w);
            row_width += w;
        }
        row_width += 32.0 * scale * (indices.len().saturating_sub(1) as f32);
        let mut x = (width - row_width) / 2.0;
        let mut level_height = node_height;
        for (k, index) in indices.iter().enumerate() {
            let h = if nodes[*index].2 {
                node_height * 1.7
            } else {
                node_height
            };
            level_height = level_height.max(h);
            node_rects[*index] = Rect::from_min_size(pos2(x, y), vec2(widths[k], h));
            x += widths[k] + 32.0 * scale;
        }
        y += level_height + v_gap;
    }
    let height = y + 4.0 * scale;

    let mermaid_nodes: Vec<MermaidNode> = nodes
        .iter()
        .enumerate()
        .map(|(index, (_, label, diamond))| MermaidNode {
            label: label.clone(),
            rect: node_rects[index],
            diamond: *diamond,
            index,
        })
        .collect();

    MermaidLayout {
        nodes: mermaid_nodes,
        edges,
        width,
        height,
        parsing_ok: ok,
        raw: code.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Building rows for a block
// ---------------------------------------------------------------------------

fn block_margins(block: &Block) -> (f32, f32) {
    match &block.kind {
        BlockKind::Heading { level, .. } => match level {
            1 => (4.0, 16.0),
            2 => (24.0, 12.0),
            3 => (20.0, 10.0),
            _ => (16.0, 8.0),
        },
        BlockKind::Paragraph { .. } => (0.0, 13.0),
        BlockKind::Quote { .. } => (4.0, 16.0),
        BlockKind::List { .. } => (0.0, 14.0),
        BlockKind::Code { .. } => (4.0, 16.0),
        BlockKind::Table(_) => (6.0, 18.0),
        BlockKind::Rule => (20.0, 20.0),
        BlockKind::Math { display, .. } => {
            if *display {
                (10.0, 16.0)
            } else {
                (0.0, 8.0)
            }
        }
        BlockKind::Image { .. } => (12.0, 12.0),
        BlockKind::Mermaid { .. } => (10.0, 18.0),
        BlockKind::RawHtml { .. } => (0.0, 18.0),
    }
}

struct BuildParams<'a> {
    theme: &'a Theme,
    lang: Lang,
    scale: f32,
    width: f32,
    abs_math: bool,
    render_mermaid_label: bool,
}

fn text_row(
    ui: &Ui,
    runs: &[Run],
    bp: &BuildParams,
    size: f32,
    width: f32,
    align: Align,
    quote: bool,
    before: f32,
    after: f32,
) -> Row {
    let scale = bp.scale;
    let lh = size * if quote { 1.65 } else { 1.72 };
    let ctx = JobCtx {
        theme: bp.theme,
        quote,
        base_size: size,
        line_height: lh,
    };
    let inner_width = if quote { width - 35.0 * scale } else { width };
    let job = build_runs_job(runs, &ctx, size, inner_width.max(40.0));
    let galley = layout_job(ui, job);
    let h = galley.size().y;
    let x = if quote {
        3.0 * scale + 16.0 * scale
    } else {
        0.0
    };
    Row {
        kind: RowKind::Galley {
            galley,
            x,
            width: inner_width,
            align,
            quote,
            decor: if quote { Decor::Quote } else { Decor::Plain },
        },
        height: h + before + after,
        width,
    }
}

fn build_rows(ui: &Ui, block: &Block, bp: &BuildParams) -> Vec<Row> {
    let scale = bp.scale;
    let width = bp.width;
    match &block.kind {
        BlockKind::Heading { level, runs } => {
            let size = match level {
                1 => 30.0,
                2 => 23.0,
                3 => 19.0,
                _ => 16.0,
            } * scale;
            let lh = size
                * match level {
                    1 => 1.35,
                    2 | 3 => 1.4,
                    _ => 1.45,
                };
            let ctx = JobCtx {
                theme: bp.theme,
                quote: false,
                base_size: size,
                line_height: lh,
            };
            let bold_runs: Vec<Run> = runs
                .iter()
                .map(|run| {
                    let mut run = run.clone();
                    run.style.bold = true;
                    run
                })
                .collect();
            let job = build_runs_job(&bold_runs, &ctx, size, width);
            let galley = layout_job(ui, job);
            vec![Row {
                kind: RowKind::Galley {
                    galley: galley.clone(),
                    x: 0.0,
                    width,
                    align: block.align,
                    quote: false,
                    decor: Decor::Plain,
                },
                height: galley.size().y,
                width,
            }]
        }
        BlockKind::Paragraph { runs } => {
            let size = 15.5 * scale;
            vec![text_row(
                ui,
                runs,
                bp,
                size,
                width,
                block.align,
                false,
                0.0,
                0.0,
            )]
        }
        BlockKind::Quote { runs } => {
            let size = 15.5 * scale;
            let mut row = text_row(
                ui,
                runs,
                bp,
                size,
                width,
                block.align,
                true,
                9.0 * scale,
                9.0 * scale,
            );
            row.height = row.height;
            vec![row]
        }
        BlockKind::List {
            ordered,
            start,
            items,
        } => {
            let size = 15.5 * scale;
            let lh = size * 1.72;
            let mut rows = Vec::new();
            for (index, item) in items.iter().enumerate() {
                let indent = 30.0 * scale * (item.level as f32 + 1.0);
                let item_width = (width - indent).max(60.0);
                let ctx = JobCtx {
                    theme: bp.theme,
                    quote: false,
                    base_size: size,
                    line_height: lh,
                };
                let job = build_runs_job(&item.runs, &ctx, size, item_width);
                let galley = layout_job(ui, job);
                let marker = if *ordered {
                    let n = item.number.unwrap_or(*start + index as u64);
                    format!("{}.", n)
                } else if item.level == 0 {
                    "•".to_string()
                } else if item.level == 1 {
                    "◦".to_string()
                } else {
                    "▪".to_string()
                };
                let is_last = index + 1 == items.len();
                rows.push(Row {
                    kind: RowKind::Marker {
                        marker,
                        marker_color: bp.theme.accent,
                        galley: galley.clone(),
                        indent,
                        item_index: index,
                    },
                    height: galley.size().y + if is_last { 5.0 * scale } else { 5.0 * scale },
                    width,
                });
            }
            rows
        }
        BlockKind::Code { text, lang: _ } => {
            let size = 12.5 * scale;
            let lh = 20.0 * scale;
            let pad_x = 15.0 * scale;
            let pad_top = 13.0 * scale;
            let pad_bottom = 13.0 * scale;
            let mut rows = Vec::new();
            let lines: Vec<&str> = if text.is_empty() {
                vec![""]
            } else {
                text.split('\n').collect()
            };
            for (index, line) in lines.iter().enumerate() {
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = f32::INFINITY;
                let format = TextFormat {
                    font_id: mono_font(size),
                    color: bp.theme.text,
                    line_height: Some(lh),
                    ..Default::default()
                };
                job.append(if line.is_empty() { " " } else { line }, 0.0, format);
                let galley = layout_job(ui, job);
                let first = index == 0;
                let last = index + 1 == lines.len();
                rows.push(Row {
                    kind: RowKind::CodeLine {
                        galley,
                        line_index: index,
                    },
                    height: lh
                        + if first { pad_top } else { 0.0 }
                        + if last { pad_bottom } else { 0.0 },
                    width,
                });
                let _ = pad_x;
            }
            rows
        }
        BlockKind::Table(table) => build_table_rows(ui, table, bp, block),
        BlockKind::Rule => {
            vec![Row {
                kind: RowKind::Rule,
                height: 1.0 * scale,
                width,
            }]
        }
        BlockKind::Math { latex, display } => {
            if *display {
                let height = if latex.contains("\\int") { 50.0 } else { 42.0 } * scale;
                let (before, after) = block_margins(block);
                vec![Row {
                    kind: RowKind::DisplayMath {
                        latex: latex.clone(),
                        height,
                    },
                    height,
                    width,
                }]
            } else {
                let runs = parse_math_runs(latex);
                let size = 15.5 * scale;
                vec![text_row(
                    ui,
                    &runs,
                    bp,
                    size,
                    width,
                    block.align,
                    false,
                    0.0,
                    0.0,
                )]
            }
        }
        BlockKind::Image { src, alt } => {
            vec![Row {
                kind: RowKind::Image {
                    alt: alt.clone(),
                    src: src.clone(),
                },
                height: 100.0 * scale,
                width,
            }]
        }
        BlockKind::Mermaid { code } => {
            let inner_width = width - 20.0 * scale - 16.0 * scale;
            let mut layout = parse_mermaid(code, inner_width.max(100.0), scale);
            layout.height = layout.height.min(650.0 * scale);
            let label_h = 20.0 * scale;
            let height = layout.height + label_h + 36.0 * scale;
            vec![Row {
                kind: RowKind::Mermaid { layout },
                height,
                width,
            }]
        }
        BlockKind::RawHtml { html } => {
            let ctx = JobCtx {
                theme: bp.theme,
                quote: true,
                base_size: 12.0 * scale,
                line_height: 12.0 * scale * 1.6,
            };
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = width - 30.0 * scale;
            job.append(
                html,
                0.0,
                TextFormat {
                    font_id: mono_font(12.0 * scale),
                    color: bp.theme.muted,
                    line_height: Some(12.0 * scale * 1.6),
                    ..Default::default()
                },
            );
            let galley = layout_job(ui, job);
            vec![Row {
                kind: RowKind::RawHtml {
                    galley: galley.clone(),
                },
                height: galley.size().y + 26.0 * scale,
                width,
            }]
        }
    }
}

fn parse_math_runs(latex: &str) -> Vec<Run> {
    vec![Run {
        text: latex.to_string(),
        style: Style {
            math: true,
            ..Default::default()
        },
    }]
}

fn build_table_rows(
    ui: &Ui,
    table: &crate::markdown::TableBlock,
    bp: &BuildParams,
    block: &Block,
) -> Vec<Row> {
    let scale = bp.scale;
    let compact = table.style == TableStyle::Compact;
    let font_size = if compact { 12.5 } else { 14.0 } * scale;
    let lh = if compact {
        font_size * 1.45
    } else {
        font_size * 1.72
    };
    let pad_x = if compact { 6.0 } else { 10.0 } * scale;
    let pad_y = if compact { 3.0 } else { 7.0 } * scale;
    let border = 1.0;

    let col_count = table.header.len().max(1);
    let mut col_w = vec![bp.width / col_count as f32; col_count];
    if table.width == TableWidth::Auto {
        let ctx = JobCtx {
            theme: bp.theme,
            quote: false,
            base_size: font_size,
            line_height: lh,
        };
        let mut desired = vec![0f32; col_count];
        for (col, cell) in table.header.iter().enumerate() {
            let job = build_runs_job(cell, &ctx, font_size, f32::INFINITY);
            let galley = layout_job(ui, job);
            desired[col] = desired[col].max(galley.size().x + pad_x * 2.0 + border);
        }
        for row in &table.rows {
            for (col, cell) in row.iter().enumerate() {
                if col >= col_count {
                    continue;
                }
                let job = build_runs_job(cell, &ctx, font_size, f32::INFINITY);
                let galley = layout_job(ui, job);
                desired[col] = desired[col].max(galley.size().x + pad_x * 2.0 + border);
            }
        }
        let mut total: f32 = desired.iter().sum();
        if total < bp.width {
            let extra = (bp.width - total) / col_count as f32;
            for w in &mut desired {
                *w += extra;
            }
        } else {
            let scale_down = bp.width / total;
            for w in &mut desired {
                *w *= scale_down;
            }
        }
        total = desired.iter().sum();
        col_w = desired;
        if total > bp.width {
            let scale_down = bp.width / total;
            for w in &mut col_w {
                *w *= scale_down;
            }
        }
    }

    let total_w: f32 = col_w.iter().sum();
    let table_x = match table.table_align {
        Align::Center => (bp.width - total_w) / 2.0,
        Align::Right => bp.width - total_w,
        _ => 0.0,
    };

    let ctx = JobCtx {
        theme: bp.theme,
        quote: false,
        base_size: font_size,
        line_height: lh,
    };

    let make_row = |cells: &[Vec<Run>], is_header: bool, body_index: usize| -> Row {
        let mut galleys = Vec::new();
        let mut heights = Vec::new();
        for col in 0..col_count {
            let empty = Vec::new();
            let runs = cells.get(col).unwrap_or(&empty);
            let style_runs: Vec<Run> = runs
                .iter()
                .map(|r| {
                    let mut run = r.clone();
                    if is_header {
                        run.style.bold = true;
                    }
                    run
                })
                .collect();
            let job = build_runs_job(
                &style_runs,
                &ctx,
                font_size,
                (col_w[col] - pad_x * 2.0).max(20.0),
            );
            let galley = layout_job(ui, job);
            heights.push(galley.size().y);
            galleys.push(galley);
        }
        let content_h = heights.iter().copied().fold(0.0f32, f32::max);
        // One shared ink reference per row: every cell keeps the baseline its
        // neighbours sit on, and the row's text block as a whole is what ends
        // up centred, so a cell holding a descender cannot tilt the line.
        let mut ink_union: Option<Rect> = None;
        for galley in &galleys {
            if galley.job.text.trim().is_empty() {
                continue;
            }
            let ink = galley_ink(galley);
            ink_union = Some(match ink_union {
                Some(union) => union.union(ink),
                None => ink,
            });
        }
        let ink_ref = ink_union.map(|union| union.center().y).unwrap_or(0.0);
        let mut col_x = Vec::new();
        let mut x = 0.0;
        for w in &col_w {
            col_x.push(x);
            x += *w;
        }
        let _ = &heights;
        Row {
            kind: RowKind::TableRow {
                cells: galleys,
                col_x,
                col_w: col_w.clone(),
                aligns: table.aligns.clone(),
                is_header,
                row_index: if is_header { 0 } else { body_index + 1 },
                body_index,
                style: table.style,
                table_width: total_w,
                table_x,
                focus_col: None,
                ink_ref,
            },
            height: content_h + pad_y * 2.0 + border * 2.0,
            width: bp.width,
        }
    };

    let mut rows = Vec::new();
    rows.push(make_row(&table.header, true, 0));
    for (index, row) in table.rows.iter().enumerate() {
        rows.push(make_row(row, false, index));
    }
    rows
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

pub struct RendererParams<'a> {
    pub blocks: &'a [Block],
    pub theme: &'a Theme,
    pub lang: Lang,
    pub page_setup: PageSetup,
    pub pagination: bool,
    pub gap_hidden: bool,
    pub zoom: f32,
    pub min_height: f32,
    pub focus_table: Option<(usize, usize, usize)>, // block, row(0=header), col
    pub labels: bool,                               // page labels in paginated output
    pub reading: bool,
    pub highlights: &'a [(usize, Color32)],
    /// A block that is being edited inline is left blank while the editor owns its area.
    pub hide_block: Option<usize>,
    /// One list item being edited inline: its text is blanked, but the bullet and
    /// all the other items keep their nested indentation on the sheet.
    pub hide_list_item: Option<(usize, usize)>,
    /// A table cell being typed into is left blank for the same reason.
    pub hide_cell: Option<(usize, usize, usize)>,
}

#[derive(Clone)]
pub struct PageGeom {
    pub top: f32,
    pub height: f32,
    pub content_top: f32,
    pub content_bottom: f32,
    pub number: usize,
}

pub struct DocLayout {
    pub page_width: f32,
    pub width: f32,
    pub height: f32,
    pub pages: Vec<PageGeom>,
    pub rows: Vec<PlacedRow>,
    pub continuous: bool,
    pub content_x: f32,
    pub content_width: f32,
    pub gap_hidden: bool,
    pub scale: f32,
    pub label_y: Vec<f32>,
}

impl DocLayout {
    pub fn block_rect(&self, block: usize) -> Option<Rect> {
        let mut rect: Option<Rect> = None;
        for row in &self.rows {
            if row.block == block {
                rect = Some(match rect {
                    None => row.rect,
                    Some(r) => r.union(row.rect),
                });
            }
        }
        rect
    }
}

pub fn layout_document(ui: &Ui, p: &RendererParams) -> DocLayout {
    let scale = p.zoom.max(0.1);
    let metrics = p.page_setup.metrics();

    let (page_width, content_width, content_x, content_top, content_height, gap) = if p.pagination {
        let page_width = metrics.width_px * scale;
        (
            page_width,
            metrics.content_width_px * scale,
            metrics.margin_left_px * scale,
            metrics.margin_top_px * scale,
            metrics.content_height_px * scale,
            (if p.gap_hidden { 8.0 } else { 22.0 }) * scale,
        )
    } else {
        let page_width = 820.0 * scale;
        let content_width = (820.0 - 176.0) * scale;
        (
            page_width,
            content_width,
            88.0 * scale,
            72.0 * scale,
            f32::INFINITY,
            (if p.gap_hidden { 8.0 } else { 22.0 }) * scale,
        )
    };

    let bp = BuildParams {
        theme: p.theme,
        lang: p.lang,
        scale,
        width: content_width,
        abs_math: true,
        render_mermaid_label: !p.reading,
    };

    // Build sub-rows for each block.
    let mut block_rows: Vec<(usize, Vec<Row>)> = Vec::new();
    for (index, block) in p.blocks.iter().enumerate() {
        let rows = build_rows(ui, block, &bp);
        if !rows.is_empty() {
            block_rows.push((index, rows));
        }
    }

    let mut packed: Vec<PackedRow> = Vec::new();
    let mut page = 0usize;
    let mut y = 0f32;
    let mut prev_after = 0f32;

    let content_h = if p.pagination {
        content_height
    } else {
        f32::INFINITY
    };

    for (block_index, rows) in block_rows {
        let total_rows = rows.len();
        let (before_margin, after_margin) = block_margins(&p.blocks[block_index]);
        let before = before_margin * scale;
        let after = after_margin * scale;
        let header_row: Option<Row> = if matches!(p.blocks[block_index].kind, BlockKind::Table(_)) {
            rows.first().cloned()
        } else {
            None
        };
        let mut header_pending = false;
        for row_index in 0..rows.len() {
            let mut row = rows[row_index].clone();
            if let Some((focus_block, focus_row, focus_col)) = p.focus_table {
                if focus_block == block_index {
                    if let RowKind::TableRow {
                        focus_col: current,
                        row_index: tr_index,
                        ..
                    } = &mut row.kind
                    {
                        if focus_row == *tr_index {
                            *current = Some(focus_col);
                        }
                    }
                }
            }
            let is_last = row_index + 1 == total_rows;
            if row_index == 0 {
                let mut gap = if y > 0.01 {
                    prev_after.max(before)
                } else {
                    0.0
                };
                if p.pagination && y > 0.01 && y + gap + row.height > content_h + 0.5 {
                    page += 1;
                    y = 0.0;
                    gap = 0.0;
                    prev_after = 0.0;
                    header_pending = row_index > 0 && header_row.is_some();
                }
                y += gap;
            } else if p.pagination && y > 0.01 && y + row.height > content_h + 0.5 {
                page += 1;
                y = 0.0;
                prev_after = 0.0;
                header_pending = row_index > 0 && header_row.is_some();
            }
            if header_pending {
                if let Some(header) = &header_row {
                    let hh = header.height;
                    packed.push(PackedRow {
                        block: block_index,
                        page,
                        y,
                        row: header.clone(),
                    });
                    y += hh;
                }
                header_pending = false;
            }
            packed.push(PackedRow {
                block: block_index,
                page,
                y,
                row,
            });
            y += packed.last().map(|r| r.row.height).unwrap_or(0.0);
            if is_last {
                prev_after = after;
            }
        }
    }

    // Build page geometry.
    let page_count = if p.pagination {
        packed.iter().map(|r| r.page + 1).max().unwrap_or(1)
    } else {
        1
    };
    let pages: Vec<PageGeom> = if p.pagination {
        build_page_layouts(&metrics, page_count, p.gap_hidden, scale, gap)
    } else {
        let rows_end = packed
            .iter()
            .map(|r| r.y + r.row.height)
            .fold(0.0f32, f32::max);
        let height = (content_top + rows_end + 88.0 * scale)
            .max(p.min_height)
            .max(content_top + 200.0 * scale);
        vec![PageGeom {
            top: 0.0,
            height,
            content_top,
            content_bottom: content_top + rows_end.max(0.0),
            number: 1,
        }]
    };

    let mut placed: Vec<PlacedRow> = Vec::new();
    for item in packed {
        let Some(geom) = pages.get(item.page.min(pages.len().saturating_sub(1))) else {
            continue;
        };
        let x = content_x;
        let y_abs = geom.top + geom.content_top + item.y;
        let height = item.row.height;
        placed.push(PlacedRow {
            block: item.block,
            page: item.page,
            rect: Rect::from_min_size(pos2(x, y_abs), vec2(item.row.width, height)),
            kind: item.row.kind,
            x: content_x,
            width: item.row.width,
        });
    }

    let total_height = pages
        .iter()
        .map(|pg| pg.top + pg.height)
        .fold(0.0f32, f32::max);
    let total_width = page_width;

    let label_y: Vec<f32> = pages
        .iter()
        .map(|pg| pg.top + pg.height - (if p.gap_hidden { 12.0 } else { 30.0 }) * scale)
        .collect();

    DocLayout {
        page_width,
        width: total_width,
        height: total_height,
        pages,
        rows: placed,
        continuous: !p.pagination,
        content_x,
        content_width,
        gap_hidden: p.gap_hidden,
        scale,
        label_y,
    }
}

fn build_page_layouts(
    metrics: &PageMetrics,
    count: usize,
    gap_hidden: bool,
    scale: f32,
    gap: f32,
) -> Vec<PageGeom> {
    let height = metrics.height_px * scale;
    let mt = metrics.margin_top_px * scale;
    let mb = metrics.margin_bottom_px * scale;
    let content_h = metrics.content_height_px * scale;
    let band = 3.0 * MM_TO_PX * scale;

    if !gap_hidden || count <= 1 {
        return (0..count)
            .map(|index| PageGeom {
                top: index as f32 * (height + gap),
                height,
                content_top: mt,
                content_bottom: mt + content_h,
                number: index + 1,
            })
            .collect();
    }

    let band_top = band.min(mt);
    let band_bottom = band.min(mb);
    let mut top = 0f32;
    let mut out = Vec::new();
    for index in 0..count {
        let (h, ct) = if index == 0 {
            (height - mb + band_bottom, mt)
        } else if index < count - 1 {
            (content_h + band_top + band_bottom, band_top)
        } else {
            (content_h + band_top + mb, band_top)
        };
        out.push(PageGeom {
            top,
            height: h,
            content_top: ct,
            content_bottom: ct + content_h,
            number: index + 1,
        });
        top += h + gap;
    }
    out
}

// ---------------------------------------------------------------------------
// Painting
// ---------------------------------------------------------------------------

pub struct PaintHits {
    pub blocks: Vec<(usize, Rect)>,
    /// Cell rects in screen space, plus the row's ink reference so an in-place
    /// editor can put the caret line exactly where the drawn text sits.
    pub cells: Vec<(usize, usize, usize, Rect, f32)>,
    pub tables: Vec<(usize, Rect)>,
    pub mermaid: Vec<(usize, Rect)>,
    pub math: Vec<(usize, Rect)>,
    pub gaps: Vec<Rect>,
    pub list_items: Vec<(usize, Rect)>,
}

impl PaintHits {
    pub fn block_at(&self, pos: Pos2) -> Option<usize> {
        for (block, rect) in self.blocks.iter().rev() {
            if rect.contains(pos) {
                return Some(*block);
            }
        }
        None
    }

    pub fn cell_at(&self, pos: Pos2) -> Option<(usize, usize, usize)> {
        for (block, row, col, rect, _) in self.cells.iter().rev() {
            if rect.contains(pos) {
                return Some((*block, *row, *col));
            }
        }
        None
    }

    pub fn table_at(&self, pos: Pos2) -> Option<usize> {
        for (block, rect) in self.tables.iter().rev() {
            if rect.contains(pos) {
                return Some(*block);
            }
        }
        None
    }

    /// Which item of `block`'s list the pointer landed on, counted from the
    /// top of that block.
    pub fn list_item_at(&self, pos: Pos2, block: usize) -> Option<usize> {
        self.list_items
            .iter()
            .filter(|(b, _)| *b == block)
            .position(|(_, rect)| rect.contains(pos))
    }

    pub fn mermaid_at(&self, pos: Pos2) -> Option<usize> {
        self.mermaid
            .iter()
            .rev()
            .find(|(_, r)| r.contains(pos))
            .map(|(b, _)| *b)
    }

    pub fn math_at(&self, pos: Pos2) -> Option<usize> {
        self.math
            .iter()
            .rev()
            .find(|(_, r)| r.contains(pos))
            .map(|(b, _)| *b)
    }

    /// Same as [`Self::math_at`], but keeps the rect: the formula popup opens
    /// beside the formula, not at a fixed corner of the window.
    pub fn math_hit(&self, pos: Pos2) -> Option<(usize, Rect)> {
        self.math
            .iter()
            .rev()
            .find(|(_, r)| r.contains(pos))
            .copied()
    }

    pub fn mermaid_hit(&self, pos: Pos2) -> Option<(usize, Rect)> {
        self.mermaid
            .iter()
            .rev()
            .find(|(_, r)| r.contains(pos))
            .copied()
    }

    pub fn gap_at(&self, pos: Pos2) -> Option<usize> {
        self.gaps.iter().position(|r| r.contains(pos))
    }
}

pub fn paint_document(
    ui: &Ui,
    painter: &Painter,
    origin: Pos2,
    layout: &DocLayout,
    p: &RendererParams,
    label_text: bool,
) -> PaintHits {
    let theme = p.theme;
    let mut hits = PaintHits {
        blocks: Vec::new(),
        cells: Vec::new(),
        tables: Vec::new(),
        mermaid: Vec::new(),
        math: Vec::new(),
        gaps: Vec::new(),
        list_items: Vec::new(),
    };

    // Page backgrounds.
    for (index, page) in layout.pages.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(origin.x, origin.y + page.top),
            vec2(layout.page_width, page.height),
        );
        if layout.continuous {
            painter.rect_filled(
                rect.expand(1.0).translate(vec2(0.0, 2.0)),
                2.0,
                Color32::from_rgba_premultiplied(15, 23, 42, 8),
            );
            painter.rect_filled(
                rect.translate(vec2(0.0, 3.0)),
                2.0,
                Color32::from_rgba_premultiplied(15, 23, 42, 20),
            );
            painter.rect(
                rect,
                2.0,
                theme.paper,
                Stroke::new(0.0, Color32::TRANSPARENT),
            );
        } else {
            // Shadow
            painter.rect_filled(
                rect.translate(vec2(0.0, 3.0)),
                2.0,
                Color32::from_rgba_premultiplied(15, 23, 42, 26),
            );
            painter.rect(
                rect,
                2.0,
                theme.paper,
                Stroke::new(0.0, Color32::TRANSPARENT),
            );
            if layout.gap_hidden {
                painter.rect_stroke(rect.shrink(0.5), 0.0, Stroke::new(1.0, theme.border));
            }
        }

        // The Electron editor only shows margin corner marks on paginated pages.
        if !layout.continuous {
            let content_rect = Rect::from_min_max(
                pos2(
                    rect.left() + layout.content_x,
                    rect.top() + page.content_top,
                ),
                pos2(
                    rect.left() + layout.content_x + layout.content_width,
                    rect.top() + page.content_bottom.min(page.height),
                ),
            );
            let mark_color = mix(theme.accent, theme.muted, 0.58);
            let arm = 9.0 * layout.scale;
            let st = Stroke::new(1.0, mark_color.gamma_multiply(0.78));
            let corners = [
                (content_rect.left_top(), 1.0f32, 1.0f32),
                (content_rect.right_top(), -1.0f32, 1.0f32),
                (content_rect.left_bottom(), 1.0f32, -1.0f32),
                (content_rect.right_bottom(), -1.0f32, -1.0f32),
            ];
            for (corner, dx, dy) in corners {
                painter.line_segment([corner, pos2(corner.x + dx * arm, corner.y)], st);
                painter.line_segment([corner, pos2(corner.x, corner.y + dy * arm)], st);
            }
        }

        // Page labels.
        if label_text
            && !layout.continuous
            && (!layout.gap_hidden || index + 1 == layout.pages.len())
        {
            let y = layout
                .label_y
                .get(index)
                .copied()
                .unwrap_or(rect.bottom() - 20.0);
            let text = p.lang.page_label(index + 1);
            let galley = layout_simple(ui, &text, 12.0 * layout.scale, theme.muted, false);
            let pos = pos2(
                rect.center().x - galley.size().x / 2.0,
                origin.y + y - galley.size().y,
            );
            let bg = rect_for_galley(pos, &galley).expand(2.0);
            painter.rect_filled(bg, 3.0, theme.paper.gamma_multiply(0.92));
            painter.galley(pos, galley, theme.muted);
        }

        // Gap click zone + rule when hidden.
        if !layout.continuous {
            if let Some(next) = layout.pages.get(index + 1) {
                let gap_top = rect.bottom();
                let gap_h = next.top - page.top - page.height;
                if gap_h > 0.5 {
                    let gap_rect =
                        Rect::from_min_size(pos2(rect.left(), gap_top), vec2(rect.width(), gap_h));
                    hits.gaps.push(gap_rect);
                    if layout.gap_hidden {
                        painter.rect_filled(gap_rect, 0.0, theme.paper);
                        let cy = gap_rect.center().y;
                        painter.line_segment(
                            [pos2(gap_rect.left(), cy), pos2(gap_rect.right(), cy)],
                            Stroke::new(3.0 * layout.scale, theme.page_break),
                        );
                        // Page number sits on the rule, centred.
                        let text = p.lang.page_label(index + 1);
                        let galley =
                            layout_simple(ui, &text, 12.0 * layout.scale, theme.muted, false);
                        let pos = pos2(
                            gap_rect.center().x - galley.size().x / 2.0,
                            cy - galley.size().y / 2.0,
                        );
                        let bg = rect_for_galley(pos, &galley).expand2(vec2(6.0, 1.0));
                        painter.rect_filled(bg, 2.0, theme.paper);
                        painter.galley(pos, galley, theme.muted);
                    }
                }
            }
        }
    }

    // Rows.
    for row in &layout.rows {
        if p.hide_block == Some(row.block) {
            continue;
        }
        let rect = Rect::from_min_size(
            pos2(origin.x + row.rect.left(), origin.y + row.rect.top()),
            row.rect.size(),
        );
        if let Some((_, color)) = p.highlights.iter().find(|(b, _)| *b == row.block) {
            painter.rect_filled(rect, 2.0, *color);
        }
        match &row.kind {
            RowKind::Galley {
                galley,
                x,
                width,
                align,
                quote,
                decor,
            } => {
                let mut text_rect = Rect::from_min_size(rect.min, vec2(*width, galley.size().y));
                if *quote {
                    let pad_x = 16.0 * layout.scale;
                    let pad_y = 9.0 * layout.scale;
                    let bg = Rect::from_min_max(
                        pos2(rect.left(), rect.top()),
                        pos2(
                            rect.left() + *width + 3.0 * layout.scale + 2.0 * pad_x,
                            rect.bottom(),
                        ),
                    );
                    painter.rect_filled(bg, 0.0, theme.quote_bg);
                    painter.rect_filled(
                        Rect::from_min_size(bg.min, vec2(3.0 * layout.scale, bg.height())),
                        egui::Rounding {
                            nw: 0.0,
                            ne: 0.0,
                            sw: 3.0,
                            se: 3.0,
                        },
                        theme.accent,
                    );
                    text_rect = Rect::from_min_size(
                        pos2(rect.left() + 3.0 * layout.scale + pad_x, rect.top() + pad_y),
                        vec2(*width, galley.size().y),
                    );
                }
                let offset = match align {
                    Align::Center => (text_rect.width() - galley.size().x) / 2.0,
                    Align::Right => text_rect.width() - galley.size().x,
                    _ => 0.0,
                };
                let pos = pos2(text_rect.left() + offset.max(0.0), text_rect.top());
                painter.galley(pos, galley.clone(), theme.text);
                if p.reading {
                    hits.blocks
                        .push((row.block, rect_for_galley(pos, galley).expand(2.0)));
                } else {
                    hits.blocks.push((row.block, rect));
                }
            }
            RowKind::CodeLine { galley, .. } => {
                // Individual line; the container is painted per page below.
                let pos = pos2(rect.left() + 15.0 * layout.scale, rect.top());
                painter.galley(pos, galley.clone(), theme.text);
                hits.blocks.push((row.block, rect));
            }
            RowKind::TableRow {
                cells,
                col_x,
                col_w,
                aligns,
                is_header,
                row_index,
                body_index,
                style,
                table_width,
                table_x,
                focus_col,
                ink_ref,
            } => {
                let pad_x = if *style == TableStyle::Compact {
                    6.0
                } else {
                    10.0
                } * layout.scale;
                let hide_cell = p.hide_cell;
                let tx = rect.left() + *table_x;
                let ty = rect.top();
                let table_rect =
                    Rect::from_min_size(pos2(tx, ty), vec2(*table_width, rect.height()));
                hits.tables.push((row.block, table_rect));
                if *style == TableStyle::Striped && !*is_header && body_index % 2 == 1 {
                    let striped = mix(theme.accent, theme.paper, 0.07);
                    painter.rect_filled(table_rect, 0.0, striped);
                }
                if *is_header {
                    painter.rect_filled(table_rect, 0.0, theme.table_head);
                }
                for (col, galley) in cells.iter().enumerate() {
                    let cx = tx + col_x.get(col).copied().unwrap_or(0.0);
                    let cw = col_w.get(col).copied().unwrap_or(40.0);
                    let cell_rect = Rect::from_min_size(pos2(cx, ty), vec2(cw, rect.height()));
                    let inner_w = (cw - pad_x * 2.0).max(10.0);
                    let off = match aligns.get(col).copied().unwrap_or(Align::Left) {
                        Align::Center => (inner_w - galley.size().x) / 2.0,
                        Align::Right => inner_w - galley.size().x,
                        _ => 0.0,
                    };
                    let pos = pos2(
                        cx + pad_x + off.max(0.0),
                        cell_rect.center().y - ink_ref,
                    );
                    let focused = focus_col.map_or(false, |fc| fc == col);
                    if focused {
                        painter.rect_filled(
                            cell_rect,
                            0.0,
                            theme.selection.gamma_multiply(0.5),
                        );
                    }
                    if hide_cell != Some((row.block, *row_index, col)) {
                        painter.galley(pos, galley.clone(), theme.text);
                    }
                    hits.cells
                        .push((row.block, *row_index, col, cell_rect, *ink_ref));
                    let border_color = theme.border;
                    match style {
                        TableStyle::ThreeLine => {
                            painter.line_segment(
                                [cell_rect.left_bottom(), cell_rect.right_bottom()],
                                Stroke::new(1.0, border_color),
                            );
                            if *is_header {
                                painter.line_segment(
                                    [cell_rect.left_bottom(), cell_rect.right_bottom()],
                                    Stroke::new(1.5, theme.text),
                                );
                            }
                        }
                        _ => {
                            painter.rect_stroke(cell_rect, 0.0, Stroke::new(1.0, border_color));
                        }
                    }
                    if focused {
                        painter.rect_stroke(cell_rect, 0.0, Stroke::new(1.5, theme.accent));
                    }
                }
                if *style == TableStyle::ThreeLine {
                    painter.line_segment(
                        [table_rect.left_top(), table_rect.right_top()],
                        Stroke::new(2.0, theme.text),
                    );
                    painter.line_segment(
                        [table_rect.left_bottom(), table_rect.right_bottom()],
                        Stroke::new(2.0, theme.text),
                    );
                }
                hits.blocks.push((row.block, table_rect));
            }
            RowKind::Marker {
                marker,
                marker_color,
                galley,
                indent,
                item_index,
            } => {
                let text_x = rect.left() + *indent;
                let lh = galley.rows.first().map(|r| r.height()).unwrap_or(20.0);
                let marker_galley = layout_simple(
                    ui,
                    marker,
                    if marker.ends_with('.') {
                        14.0 * layout.scale
                    } else {
                        15.5 * layout.scale
                    },
                    *marker_color,
                    true,
                );
                let mpos = pos2(
                    text_x - 10.0 * layout.scale - marker_galley.size().x,
                    rect.top() + (lh - marker_galley.size().y) / 2.0,
                );
                painter.galley(mpos, marker_galley, *marker_color);
                let pos = pos2(text_x, rect.top());
                if p.hide_list_item != Some((row.block, *item_index)) {
                    painter.galley(pos, galley.clone(), theme.text);
                }
                hits.blocks.push((row.block, rect));
                hits.list_items.push((row.block, rect));
            }
            RowKind::Mermaid { layout: mermaid } => {
                let card = rect;
                painter.rect(
                    card,
                    egui::Rounding::same(8.0),
                    theme.code_bg,
                    Stroke::new(1.0, theme.code_border),
                );
                let label = if p.reading {
                    p.lang.t("Mermaid 图", "Mermaid diagram")
                } else {
                    p.lang.t(
                        "Mermaid 图 · 点击图形编辑",
                        "Mermaid diagram · click to edit",
                    )
                };
                let galley = layout_simple(ui, &label, 11.5 * layout.scale, theme.muted, true);
                painter.galley(
                    pos2(
                        card.left() + 12.0 * layout.scale,
                        card.top() + 10.0 * layout.scale,
                    ),
                    galley,
                    theme.muted,
                );
                let canvas = Rect::from_min_max(
                    pos2(
                        card.left() + 10.0 * layout.scale,
                        card.top() + 32.0 * layout.scale,
                    ),
                    pos2(
                        card.right() - 10.0 * layout.scale,
                        card.bottom() - 10.0 * layout.scale,
                    ),
                );
                painter.rect_filled(canvas, 6.0, theme.paper);
                if !mermaid.parsing_ok {
                    let err = p.lang.t(
                        "【Mermaid 语法错误，点击修正】",
                        "[Mermaid syntax error — click to fix]",
                    );
                    let galley = layout_simple(
                        ui,
                        &err,
                        12.0 * layout.scale,
                        Color32::from_rgb(0xdc, 0x26, 0x26),
                        true,
                    );
                    let pos = pos2(
                        canvas.center().x - galley.size().x / 2.0,
                        canvas.center().y - galley.size().y / 2.0,
                    );
                    painter.galley(pos, galley, Color32::from_rgb(0xdc, 0x26, 0x26));
                    hits.mermaid.push((row.block, card));
                } else {
                    paint_mermaid(ui, painter, canvas, mermaid, layout.scale, theme);
                    hits.mermaid.push((row.block, card));
                }
                hits.blocks.push((row.block, card));
            }
            RowKind::DisplayMath { latex, height } => {
                if latex.contains("\\int") {
                    paint_integral(ui, painter, rect, latex, layout.scale, theme);
                } else {
                    let text = spaced_math_text(&math_plain(latex));
                    let galley = layout_simple_math(ui, &text, 17.0 * layout.scale, theme.text);
                    let pos = pos2(
                        rect.center().x - galley.size().x / 2.0,
                        rect.top() + (*height - galley.size().y) / 2.0,
                    );
                    painter.galley(pos, galley, theme.text);
                }
                hits.math.push((row.block, rect));
                hits.blocks.push((row.block, rect));
            }
            RowKind::Image { alt, src } => {
                let frame = rect.shrink2(vec2(0.0, 12.0 * layout.scale));
                let gray = mix(theme.text, theme.paper, 0.18);
                painter.rect_stroke(frame, 4.0, Stroke::new(1.0, theme.border));
                let label = if alt.is_empty() {
                    p.lang.t("图片", "Image")
                } else {
                    alt.clone()
                };
                let sub = src.clone();
                let galley = layout_simple(ui, &label, 12.0 * layout.scale, gray, false);
                let pos = pos2(
                    frame.center().x - galley.size().x / 2.0,
                    frame.center().y - galley.size().y,
                );
                painter.galley(pos, galley, gray);
                let sub_galley = layout_simple(ui, &sub, 10.0 * layout.scale, theme.muted, false);
                let sub_pos = pos2(
                    frame.center().x - sub_galley.size().x / 2.0,
                    frame.center().y + 4.0,
                );
                painter.galley(sub_pos, sub_galley, theme.muted);
                hits.blocks.push((row.block, frame));
            }
            RowKind::Rule => {
                let y = rect.top() + 20.0 * layout.scale;
                painter.line_segment(
                    [pos2(rect.left(), y), pos2(rect.right(), y)],
                    Stroke::new(1.0, theme.border),
                );
                hits.blocks.push((row.block, rect));
            }
            RowKind::RawHtml { galley } => {
                painter.rect(
                    rect,
                    egui::Rounding::same(6.0),
                    theme.code_bg,
                    Stroke::new(1.0, theme.code_border),
                );
                painter.galley(
                    pos2(rect.left() + 14.0, rect.top() + 10.0),
                    galley.clone(),
                    theme.muted,
                );
                hits.blocks.push((row.block, rect));
            }
        }
    }

    // Code block containers, grouped per block/page so split blocks look continuous.
    for block_index in 0..p.blocks.len() {
        if p.hide_block == Some(block_index) {
            continue;
        }
        let code_rows: Vec<&PlacedRow> = layout
            .rows
            .iter()
            .filter(|r| r.block == block_index && matches!(r.kind, RowKind::CodeLine { .. }))
            .collect();
        if code_rows.is_empty() {
            continue;
        }
        let mut per_page: Vec<(usize, Vec<&PlacedRow>)> = Vec::new();
        for row in code_rows {
            match per_page.last_mut() {
                Some((page, list)) if *page == row.page => list.push(row),
                _ => per_page.push((row.page, vec![row])),
            }
        }
        for (_, rows) in per_page {
            let first = rows.first().unwrap();
            let last = rows.last().unwrap();
            let top = origin.y
                + first.rect.top()
                + if first.rect.height() > 0.0 {
                    // first line's own top already includes padding when first in chunk
                    13.0 * layout.scale
                } else {
                    0.0
                };
            let bottom = origin.y + last.rect.top() + last.rect.height() - 13.0 * layout.scale;
            let rect = Rect::from_min_max(
                pos2(origin.x + layout.content_x, top - 13.0 * layout.scale),
                pos2(
                    origin.x + layout.content_x + layout.content_width,
                    bottom + 13.0 * layout.scale,
                ),
            );
            painter.rect(
                rect,
                egui::Rounding::same(6.0),
                theme.code_bg,
                Stroke::new(1.0, theme.code_border),
            );
            // Re-draw lines on top of the background.
            for row in rows {
                if let RowKind::CodeLine { galley, .. } = &row.kind {
                    painter.galley(
                        pos2(
                            origin.x + layout.content_x + 15.0 * layout.scale,
                            origin.y + row.rect.top(),
                        ),
                        galley.clone(),
                        theme.text,
                    );
                }
            }
        }
    }

    // Out-of-flow page border for continuous mode.
    if layout.continuous {
        // Subtle ring like CSS box-shadow.
        let page_rect = Rect::from_min_size(origin, vec2(layout.page_width, layout.height));
        painter.rect_stroke(
            page_rect.shrink(0.5),
            2.0,
            Stroke::new(1.0, theme.border.gamma_multiply(0.6)),
        );
    }

    hits
}

fn paint_mermaid(
    ui: &Ui,
    painter: &Painter,
    canvas: Rect,
    mermaid: &MermaidLayout,
    scale: f32,
    theme: &Theme,
) {
    let ox = canvas.left() + (canvas.width() - mermaid.width) / 2.0;
    let oy = canvas.top() + 6.0 * scale;
    let stroke_color = Color32::from_rgb(0x5a, 0x6e, 0x64);
    let node_fill = theme.paper;
    for node in &mermaid.nodes {
        let rect = Rect::from_min_size(
            pos2(ox + node.rect.left(), oy + node.rect.top()),
            node.rect.size(),
        );
        if node.diamond {
            let c = rect.center();
            let pts = vec![
                pos2(c.x, rect.top()),
                pos2(rect.right(), c.y),
                pos2(c.x, rect.bottom()),
                pos2(rect.left(), c.y),
            ];
            painter.add(egui::Shape::convex_polygon(
                pts,
                node_fill,
                Stroke::new(1.0 * scale, stroke_color),
            ));
        } else {
            painter.rect(rect, 0.0, node_fill, Stroke::new(1.0 * scale, stroke_color));
        }
        let galley = layout_simple(ui, &node.label, 15.0 * scale, theme.text, false);
        let pos = pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        );
        painter.galley(pos, galley, theme.text);
    }
    for edge in &mermaid.edges {
        let Some(from) = mermaid.nodes.get(edge.from) else {
            continue;
        };
        let Some(to) = mermaid.nodes.get(edge.to) else {
            continue;
        };
        let fr = Rect::from_min_size(
            pos2(ox + from.rect.left(), oy + from.rect.top()),
            from.rect.size(),
        );
        let tr = Rect::from_min_size(
            pos2(ox + to.rect.left(), oy + to.rect.top()),
            to.rect.size(),
        );
        let start = pos2(fr.center().x, fr.bottom());
        let end = pos2(tr.center().x, tr.top());
        let mid_y = (start.y + end.y) / 2.0;
        painter.line_segment(
            [start, pos2(start.x, mid_y)],
            Stroke::new(1.0 * scale, stroke_color),
        );
        painter.line_segment(
            [pos2(start.x, mid_y), pos2(end.x, mid_y)],
            Stroke::new(1.0 * scale, stroke_color),
        );
        painter.line_segment(
            [pos2(end.x, mid_y), end],
            Stroke::new(1.0 * scale, stroke_color),
        );
        // Arrow head.
        let head = vec![
            end,
            pos2(end.x - 4.0 * scale, end.y - 7.0 * scale),
            pos2(end.x + 4.0 * scale, end.y - 7.0 * scale),
        ];
        painter.add(egui::Shape::convex_polygon(
            head,
            stroke_color,
            Stroke::NONE,
        ));
        if let Some(label) = &edge.label {
            let galley = layout_simple(ui, label, 12.0 * scale, theme.text, false);
            let pos = pos2(end.x + 8.0 * scale, mid_y - galley.size().y / 2.0);
            let bg = rect_for_galley(pos, &galley).expand(2.0);
            painter.rect_filled(bg, 2.0, theme.paper);
            painter.galley(pos, galley, theme.text);
        }
    }
}

pub(crate) fn paint_integral(ui: &Ui, painter: &Painter, rect: Rect, latex: &str, scale: f32, theme: &Theme) {
    // Handle the common \int_{a}^{b} form faithfully enough to read like KaTeX.
    let mut lower = String::new();
    let mut upper = String::new();
    let mut rest = latex.to_string();
    if let Some(pos) = latex.find("\\int") {
        rest = latex[pos + 4..].to_string();
        let mut chars = rest.chars().peekable();
        let mut collect = |chars: &mut std::iter::Peekable<std::str::Chars>,
                           target: &mut String| {
            if chars.peek() == Some(&'_') || chars.peek() == Some(&'^') {
                chars.next();
            }
            if chars.peek() == Some(&'{') {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '}' {
                        break;
                    }
                    target.push(c);
                }
            } else if let Some(c) = chars.next() {
                target.push(c);
            }
        };
        if rest.trim_start().starts_with('_') {
            let trimmed = rest.trim_start().to_string();
            let mut cs = trimmed.chars().peekable();
            collect(&mut cs, &mut lower);
            rest = cs.collect::<String>();
        }
        let trimmed = rest.trim_start().to_string();
        if trimmed.starts_with('^') {
            let mut cs = trimmed.chars().peekable();
            collect(&mut cs, &mut upper);
            rest = cs.collect::<String>();
        }
    }
    let center = rect.center();
    let body = math_plain(
        rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '_' | '^' | '{' | '}')),
    );
    let galley = layout_simple_math(ui, &spaced_math_text(&body), 17.0 * scale, theme.text);
    // The integral sign comes from Cambria Math: it is drawn thin and tall
    // with real thick/thin contrast, unlike the heavy integral a text face
    // carries. On a machine without that face the hand-drawn curve below is
    // used instead (DOCLITE_INTDRAW=1 forces it, for comparisons).
    let want_h = 43.0 * scale;
    let integral = if std::env::var("DOCLITE_INTDRAW").is_ok() {
        None
    } else {
        Some(integral_glyph(ui, want_h, theme))
    };
    // Everything below is expressed against the sign's ink box, so the limits
    // sit the same way whether the glyph came from a font or from the curve.
    let (sig_w, sig_h) = match &integral {
        Some((_, ink)) => (ink.width().max(1.0), ink.height().max(1.0)),
        None => (want_h / 2.5, want_h),
    };
    let gap = 10.0 * scale;
    let total = sig_w + gap + galley.size().x;
    let start_x = center.x - total / 2.0;
    let top = center.y - sig_h / 2.0;
    let at = |fx: f32, fy: f32| pos2(start_x + fx * sig_w, top + fy * sig_h);
    if let Some((sig, ink)) = integral {
        // Line the glyph up by its ink, not by its advance box.
        painter.galley(
            pos2(start_x - ink.left(), center.y - ink.center().y),
            sig,
            theme.text,
        );
    } else {
        let mut points: Vec<Pos2> = Vec::new();
        let mut curve = |p0: [f32; 2], c1: [f32; 2], c2: [f32; 2], p1: [f32; 2]| {
            for step in 0..=12 {
                if step == 0 && !points.is_empty() {
                    continue;
                }
                let t = step as f32 / 12.0;
                let u = 1.0 - t;
                let x = u * u * u * p0[0] + 3.0 * u * u * t * c1[0] + 3.0 * u * t * t * c2[0]
                    + t * t * t * p1[0];
                let y = u * u * u * p0[1] + 3.0 * u * u * t * c1[1] + 3.0 * u * t * t * c2[1]
                    + t * t * t * p1[1];
                points.push(at(x, y));
            }
        };
        // Top curl (tip to the right, apex on top) → upright stem → bottom curl
        // (tip to the left, dip below it), the way a math face draws it.
        curve([0.90, 0.065], [0.80, 0.005], [0.61, 0.005], [0.565, 0.160]);
        curve([0.565, 0.160], [0.515, 0.420], [0.445, 0.640], [0.395, 0.855]);
        curve([0.395, 0.855], [0.350, 0.995], [0.180, 1.005], [0.020, 0.895]);
        // Three passes of growing width give the sign its thick middle and its
        // hairline curls; a single uniform stroke reads as a slash at this size.
        let last = points.len() - 1;
        let slice = |from: f32, to: f32| -> Vec<Pos2> {
            let a = (from * last as f32).round() as usize;
            let b = (to * last as f32).round() as usize;
            points[a..=b.min(last)].to_vec()
        };
        let stroke = |pts: Vec<Pos2>, width: f32| {
            painter.add(egui::Shape::line(
                pts,
                Stroke::new((width * scale).max(0.7), theme.text),
            ));
        };
        stroke(points.clone(), 1.05);
        stroke(slice(0.10, 0.90), 1.90);
        stroke(slice(0.24, 0.76), 2.60);
    }
    let limit_size = 14.0 * scale;
    if !upper.is_empty() {
        let g = layout_simple_math(ui, &math_plain(&upper), limit_size, theme.text);
        // Beside the top curl, its middle level with the apex.
        let y = top - sig_h * 0.005 - g.size().y * 0.5;
        painter.galley(pos2(at(1.0, 0.0).x - 0.8 * scale, y), g, theme.text);
    }
    if !lower.is_empty() {
        let g = layout_simple_math(ui, &math_plain(&lower), limit_size, theme.text);
        // Under the lower stem, clear of the bottom curl, its foot level with
        // the bottom of the sign.
        painter.galley(at(0.46, 0.0) + vec2(0.0, sig_h * 0.73), g, theme.text);
    }
    painter.galley(
        pos2(start_x + sig_w + gap, center.y - galley.size().y / 2.0),
        galley,
        theme.text,
    );
}

/// The display integral sign, scaled so its ink is exactly `want_h` points
/// tall, plus that ink box in galley coordinates. Measuring the real glyph
/// keeps the limits glued to the sign no matter which face supplied it.
fn integral_glyph(ui: &Ui, want_h: f32, theme: &Theme) -> (Arc<Galley>, Rect) {
    let build = |size: f32| -> (Arc<Galley>, Rect) {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        job.append(
            "\u{222b}",
            0.0,
            TextFormat {
                font_id: math_sym_font(size),
                color: theme.text,
                line_height: Some(size * 1.5),
                ..Default::default()
            },
        );
        let galley = ui.ctx().fonts(|fonts| fonts.layout_job(job));
        let ink = galley
            .rows
            .first()
            .and_then(|row| row.glyphs.first())
            .filter(|glyph| glyph.uv_rect.size.y > 0.0)
            .map(|glyph| Rect::from_min_size(glyph.pos + glyph.uv_rect.offset, glyph.uv_rect.size))
            .unwrap_or_else(|| Rect::from_min_size(Pos2::ZERO, galley.size()));
        (galley, ink)
    };
    // The ink scales linearly with the font size, so one probe is enough.
    let (_, probe) = build(10.0);
    let size = if probe.height() > 0.5 {
        10.0 * want_h / probe.height()
    } else {
        want_h / 1.34
    };
    build(size)
}

/// Math spacing for the plain-text approximation: `=`/`−`/`+` breathe like
/// relations instead of being glued to their neighbours, and `-` becomes a
/// real minus sign. A source that already had single spaces around an operator
/// still ends up with the same width, because runs of spaces collapse to two.
fn spaced_math_text(plain: &str) -> String {
    let mut out = String::new();
    for c in plain.chars() {
        match c {
            '=' => out.push_str(" = "),
            '-' | '\u{2212}' => out.push_str(" \u{2212} "),
            '+' => out.push_str(" + "),
            '<' => out.push_str(" < "),
            '>' => out.push_str(" > "),
            '\u{00d7}' => out.push_str(" \u{00d7} "),
            '\u{00b1}' => out.push_str(" \u{00b1} "),
            '\u{2264}' | '\u{2265}' | '\u{2260}' | '\u{2248}' => {
                out.push(' ');
                out.push(c);
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    // One space on every side of an operator, then a second one so relations
    // read airy rather than cramped.
    let mut widened = String::with_capacity(out.len() * 2);
    for c in out.chars() {
        widened.push(c);
        if c == ' ' {
            widened.push(' ');
        }
    }
    while widened.contains("   ") {
        widened = widened.replace("   ", "  ");
    }
    widened.trim().to_string()
}

// ---------------------------------------------------------------------------
// Small text helpers
// ---------------------------------------------------------------------------

pub fn layout_simple(ui: &Ui, text: &str, size: f32, color: Color32, bold: bool) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: if bold { ui_bold(size) } else { ui_font(size) },
            color,
            line_height: Some(size * 1.35),
            ..Default::default()
        },
    );
    ui.ctx().fonts(|fonts| fonts.layout_job(job))
}

pub fn layout_simple_doc(
    ui: &Ui,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: doc_font(size, bold),
            color,
            line_height: Some(size * 1.35),
            ..Default::default()
        },
    );
    ui.ctx().fonts(|fonts| fonts.layout_job(job))
}

pub(crate) fn layout_simple_math(ui: &Ui, text: &str, size: f32, color: Color32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: math_font(size),
            color,
            italics: true,
            line_height: Some(size * 1.2),
            ..Default::default()
        },
    );
    ui.ctx().fonts(|fonts| fonts.layout_job(job))
}

pub fn rect_for_galley(pos: Pos2, galley: &Arc<Galley>) -> Rect {
    Rect::from_min_size(pos, galley.size())
}

/// The box the ink of `galley` actually covers, in galley coordinates.
///
/// A galley's size is its advance box: line height plus the font's full
/// ascent/descent, which leaves a different amount of air above and below
/// depending on the face. Anything that has to sit optically centred inside
/// another box (table cells, limit signs) needs the ink box instead.
pub fn galley_ink(galley: &Galley) -> Rect {
    let mut ink: Option<Rect> = None;
    for row in &galley.rows {
        for glyph in &row.glyphs {
            if glyph.uv_rect.is_nothing() {
                continue;
            }
            let r = Rect::from_min_size(glyph.pos + glyph.uv_rect.offset, glyph.uv_rect.size);
            ink = Some(match ink {
                None => r,
                Some(u) => u.union(r),
            });
        }
    }
    ink.unwrap_or_else(|| Rect::from_min_size(Pos2::ZERO, galley.size()))
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied(
        (a.r() as f32 * t + b.r() as f32 * (1.0 - t)) as u8,
        (a.g() as f32 * t + b.g() as f32 * (1.0 - t)) as u8,
        (a.b() as f32 * t + b.b() as f32 * (1.0 - t)) as u8,
        255,
    )
}

pub fn short_number(n: usize) -> String {
    if n >= 10000 {
        format!("{:.1}w", n as f32 / 10000.0)
    } else {
        n.to_string()
    }
}

pub fn is_ascii_word(ch: char) -> bool {
    is_math_italic(ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a4_metrics_match_original_page_setup() {
        let setup = PageSetup::default();
        let metrics = setup.metrics();
        assert!((metrics.width_px - 793.7008).abs() < 0.01);
        assert!((metrics.height_px - 1122.5197).abs() < 0.01);
        assert!((metrics.margin_top_px - 96.0).abs() < 0.01);
        assert!((metrics.content_width_px - 601.7008).abs() < 0.01);
        assert!((metrics.content_height_px - 930.5197).abs() < 0.01);
    }

    #[test]
    fn page_setup_normalizes_to_one_tenth_mm() {
        let mut setup = PageSetup::default();
        setup.margin_top = 12.34;
        setup.margin_right = 99.0;
        setup.margin_bottom = -3.0;
        setup.margin_left = 25.46;
        let normalized = setup.normalized();
        assert!((normalized.margin_top - 12.3).abs() < 1e-6);
        assert!((normalized.margin_right - 60.0).abs() < 1e-6);
        assert!((normalized.margin_bottom - 0.0).abs() < 1e-6);
        assert!((normalized.margin_left - 25.5).abs() < 1e-6);
    }

    #[test]
    fn page_layouts_follow_gap_and_hidden_band_rules() {
        let metrics = PageSetup::default().metrics();
        let full = build_page_layouts(&metrics, 2, false, 1.0, 22.0);
        assert_eq!(full.len(), 2);
        assert!((full[1].top - (metrics.height_px + 22.0)).abs() < 0.01);
        assert!((full[0].content_top - metrics.margin_top_px).abs() < 0.01);

        let hidden = build_page_layouts(&metrics, 3, true, 1.0, 8.0);
        let band = 3.0 * MM_TO_PX;
        assert_eq!(hidden.len(), 3);
        assert!(
            (hidden[0].height - (metrics.height_px - metrics.margin_bottom_px + band)).abs() < 0.01
        );
        assert!((hidden[1].height - (metrics.content_height_px + band * 2.0)).abs() < 0.01);
        assert!(
            (hidden[2].height - (metrics.content_height_px + band + metrics.margin_bottom_px))
                .abs()
                < 0.01
        );
        assert!((hidden[1].content_top - band).abs() < 0.01);
    }
}

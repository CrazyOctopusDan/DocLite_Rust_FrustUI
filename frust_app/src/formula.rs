//! LaTeX formula fenced blocks (```` ```math ````) rendered with the
//! editor's `Frame` primitives: fractions, roots, scripts, big operators,
//! Greek letters and the common symbol set. Invalid sources show 0.47's red
//! "公式语法错误，点击修正" card.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use frust_markdown_editor::extension::{
    BlockRenderer, Font, Frame, InlineMathBox, InlineMathRenderer, Path, Point, RenderRequest, Size,
    Stroke, Text, TextAlign, TextBaseline,
};
use frust_markdown_editor::geometry::{Color, Rectangle};

pub struct FormulaRenderer {
    cache: Mutex<HashMap<String, Arc<Result<Node, ()>>>>,
}

/// Whether `code` parses as a formula (used by the live preview border).
pub fn formula_valid(code: &str) -> bool {
    let trimmed = code.trim();
    !trimmed.is_empty() && parse_latex(trimmed).is_ok()
}

impl Default for FormulaRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl FormulaRenderer {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
        }
    }

    fn parsed(&self, code: &str) -> Arc<Result<Node, ()>> {
        if let Ok(map) = self.cache.lock()
            && let Some(hit) = map.get(code)
        {
            return hit.clone();
        }
        let trimmed = code.trim();
        let parsed = Arc::new(if trimmed.is_empty() {
            Err(())
        } else {
            parse_latex(trimmed)
        });
        if let Ok(mut map) = self.cache.lock() {
            if map.len() > 64 {
                map.clear();
            }
            map.insert(code.to_string(), parsed.clone());
        }
        parsed
    }
}

impl BlockRenderer for FormulaRenderer {
    fn languages(&self) -> Vec<String> {
        vec![
            "math".to_string(),
            "latex".to_string(),
            "formula".to_string(),
        ]
    }

    fn measure(&self, request: &RenderRequest<'_>) -> Option<Size> {
        let z = request.zoom.max(0.1) * request.scale.clamp(0.5, 2.5);
        match &*self.parsed(request.code) {
            Err(()) => Some(crate::renderers::error_card_size(request, 12.0)),
            Ok(node) => {
                let size = 19.0 * z;
                let dim = node.dim(size);
                let pad_x = 16.0 * z;
                let pad_y = 12.0 * z;
                let want = dim.w + 2.0 * pad_x;
                // Tight width: the layout centres the block on the page so
                // the hover frame hugs the formula itself, not the full line.
                Some(Size {
                    width: want,
                    height: dim.asc + dim.desc + 2.0 * pad_y,
                })
            }
        }
    }

    fn draw(&self, frame: &mut Frame, bounds: Rectangle, request: &RenderRequest<'_>) {
        let z = request.zoom.max(0.1) * request.scale.clamp(0.5, 2.5);
        let node = match &*self.parsed(request.code) {
            Err(()) => {
                crate::renderers::draw_error_card(
                    frame,
                    bounds,
                    request,
                    "公式语法错误，点击修正",
                );
                return;
            }
            Ok(node) => node.clone(),
        };
        let size = 19.0 * z;
        let dim = node.dim(size);
        let pad_y = 12.0 * z;
        let baseline = bounds.y + pad_y + dim.asc;
        let x = bounds.x + ((bounds.width - dim.w) / 2.0).max(0.0);
        let color = request.style.palette.ink;
        draw_node(&node, frame, x, baseline, size, color, 1.0);
    }
}

/// Inline `$...$` formulas inside the editable paper, sharing the same
    /// LaTeX tree and drawing code as fenced `math` blocks.
impl InlineMathRenderer for FormulaRenderer {
    fn measure(&self, tex: &str, size: f32) -> Option<InlineMathBox> {
        let parsed = self.parsed(tex);
        let node = match &*parsed {
            Ok(node) => node,
            Err(()) => return None,
        };
        let dim = node.dim(size.max(1.0));
        Some(InlineMathBox {
            width: dim.w,
            ascent: dim.asc,
            descent: dim.desc,
        })
    }

    fn draw(&self, frame: &mut Frame, x: f32, baseline: f32, tex: &str, size: f32, color: Color) {
        let node = match &*self.parsed(tex) {
            Ok(node) => node.clone(),
            Err(()) => return,
        };
        draw_node(&node, frame, x, baseline, size, color, 1.0);
    }
}

// ---------------------------------------------------------------------------
// Tree
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Node {
    Row(Vec<Node>),
    Text(String, bool),
    Frac(Box<Node>, Box<Node>),
    Sqrt(Box<Node>),
    Script {
        base: Box<Node>,
        sup: Option<Box<Node>>,
        sub: Option<Box<Node>>,
    },
    BigOp {
        ch: String,
        limits: bool,
        lower: Option<Box<Node>>,
        upper: Option<Box<Node>>,
    },
    Space(f32),
    Rule(f32),
}

#[derive(Clone, Copy)]
struct Dim {
    w: f32,
    asc: f32,
    desc: f32,
}

const SCRIPT_SCALE: f32 = 0.68;

fn text_width(text: &str, size: f32, italic: bool) -> f32 {
    let mut w = 0.0f32;
    for ch in text.chars() {
        if (ch as u32) >= 0x2E80 {
            w += size;
        } else {
            w += frust_markdown_editor::math_advance(ch, size, italic);
        }
    }
    w
}

fn bigop_is_symbol(ch: &str) -> bool {
    !ch.chars().any(|c| c.is_ascii_alphabetic())
}

/// `(op_size, op_width, ascent, descent)` of a big operator in logical px.
fn bigop_metrics(ch: &str, size: f32, _limits: bool) -> (f32, f32, f32, f32) {
    if bigop_is_symbol(ch) {
        // Computer Modern Size2 glyphs (tall integral, display sum).
        let op_size = size * 0.95;
        let first = ch.chars().next().unwrap_or('∫');
        let op_w = frust_markdown_editor::math_big_advance(first, op_size) + 0.06 * size;
        (op_size, op_w, 1.36 * op_size, 0.862 * op_size)
    } else {
        let op_size = size;
        let op_w = text_width(ch, op_size, false) + 0.08 * size;
        (op_size, op_w, 0.86 * op_size, 0.28 * op_size)
    }
}

/// `(sup_x, sub_x, sup_shift, sub_shift)` for a nolimits big operator.
fn bigop_script_positions(ch: &str, size: f32, op_w: f32) -> (f32, f32, f32, f32) {
    if bigop_is_symbol(ch) {
        // Keep one script-character width between the integral glyph and its
        // limits so the tall curve never overlaps `b` / `a`.
        let shift = 0.34 * size;
        (
            op_w - 0.02 * size + shift,
            ((op_w - 0.34 * size).max(0.0) + shift).max(0.0),
            0.76 * size,
            0.66 * size,
        )
    } else {
        (op_w, op_w, 0.5 * size, 0.1 * size)
    }
}

impl Node {
    fn is_empty(&self) -> bool {
        match self {
            Node::Row(v) => v.iter().all(Node::is_empty),
            Node::Text(s, _) => s.is_empty(),
            Node::Space(_) => false,
            _ => false,
        }
    }

    fn dim(&self, size: f32) -> Dim {
        match self {
            Node::Row(items) => {
                let mut w = 0.0;
                let mut asc: f32 = 0.0;
                let mut desc: f32 = 0.0;
                for it in items {
                    let d = it.dim(size);
                    w += d.w;
                    asc = asc.max(d.asc);
                    desc = desc.max(d.desc);
                }
                if asc == 0.0 && desc == 0.0 {
                    asc = 0.72 * size;
                    desc = 0.2 * size;
                }
                Dim { w, asc, desc }
            }
            Node::Text(s, italic) => {
                let cjk = s.chars().any(|c| (c as u32) >= 0x2E80);
                Dim {
                    w: text_width(s, size, *italic),
                    asc: (if cjk {
                        0.92
                    } else if *italic {
                        0.72
                    } else {
                        0.75
                    }) * size,
                    desc: (if cjk { 0.26 } else { 0.23 }) * size,
                }
            }
            Node::Frac(num, den) => {
                let inner = size * 0.86;
                let n = num.dim(inner);
                let d = den.dim(inner);
                let axis = 0.29 * size;
                let gap = 0.15 * size;
                Dim {
                    w: n.w.max(d.w) + 0.36 * size,
                    asc: axis + gap + n.asc + n.desc,
                    desc: d.asc + d.desc + gap - axis + 0.08 * size,
                }
            }
            Node::Sqrt(body) => {
                let b = body.dim(size);
                Dim {
                    w: 0.62 * size + b.w + 0.14 * size,
                    asc: b.asc + 0.34 * size,
                    desc: b.desc + 0.1 * size,
                }
            }
            Node::Script { base, sup, sub } => {
                let b = base.dim(size);
                let ss = size * SCRIPT_SCALE;
                let up = sup.as_ref().map(|n| n.dim(ss));
                let down = sub.as_ref().map(|n| n.dim(ss));
                let both = up.is_some() && down.is_some();
                let sup_shift = if both { 0.52 } else { 0.42 } * size;
                let sub_shift = if both { 0.24 } else { 0.2 } * size;
                let asc = b
                    .asc
                    .max(up.map(|d| sup_shift + d.asc).unwrap_or(0.0));
                let desc = b
                    .desc
                    .max(down.map(|d| sub_shift + d.desc).unwrap_or(0.0));
                let sw = up
                    .map(|d| d.w)
                    .unwrap_or(0.0)
                    .max(down.map(|d| d.w).unwrap_or(0.0));
                Dim {
                    w: b.w + sw + 0.04 * size,
                    asc,
                    desc,
                }
            }
            Node::BigOp {
                ch,
                limits,
                lower,
                upper,
            } => {
                let (_op_size, op_w, op_asc, op_desc) = bigop_metrics(ch, size, *limits);
                let ss = size * SCRIPT_SCALE;
                let up = upper.as_ref().map(|n| n.dim(ss));
                let low = lower.as_ref().map(|n| n.dim(ss));
                if *limits {
                    let up_h = up.map(|d| d.asc + d.desc + 0.06 * size).unwrap_or(0.0);
                    let low_h = low.map(|d| d.asc + d.desc + 0.06 * size).unwrap_or(0.0);
                    Dim {
                        w: op_w
                            .max(up.map(|d| d.w).unwrap_or(0.0))
                            .max(low.map(|d| d.w).unwrap_or(0.0)),
                        asc: op_asc + up_h,
                        desc: op_desc + low_h,
                    }
                } else {
                    let (sup_x, sub_x, sup_shift, sub_shift) =
                        bigop_script_positions(ch, size, op_w);
                    let right = op_w
                        .max(up.map(|d| sup_x + d.w).unwrap_or(0.0))
                        .max(low.map(|d| sub_x + d.w).unwrap_or(0.0));
                    Dim {
                        w: right + 0.06 * size,
                        asc: op_asc.max(up.map(|d| sup_shift + d.asc).unwrap_or(0.0)),
                        desc: op_desc.max(low.map(|d| sub_shift + d.desc).unwrap_or(0.0)),
                    }
                }
            }
            Node::Space(em) => Dim {
                w: (em * size).max(0.0),
                asc: 0.5 * size,
                desc: 0.1 * size,
            },
            Node::Rule(em) => Dim {
                w: em * size,
                asc: 0.32 * size,
                desc: 0.1 * size,
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

fn draw_node(node: &Node, frame: &mut Frame, x: f32, baseline: f32, size: f32, color: Color, alpha: f32) {
    match node {
        Node::Row(items) => {
            let mut cx = x;
            for it in items {
                let d = it.dim(size);
                draw_node(it, frame, cx, baseline, size, color, alpha);
                cx += d.w;
            }
        }
        Node::Text(s, italic) => {
            if s.is_empty() {
                return;
            }
            let cjk = s.chars().any(|c| (c as u32) >= 0x2E80);
            // Distance from the top of a 1.25em line box to the baseline for
            // Computer Modern (KaTeX Main / Math-Italic) metrics.
            let asc = (if cjk {
                0.94
            } else if *italic {
                0.8745
            } else {
                0.9405
            }) * size;
            frame.fill_text(Text {
                content: s.clone(),
                position: Point {
                    x,
                    y: baseline - asc,
                },
                color,
                size,
                line_height: Some(size * 1.25),
                font: if *italic { Font::MathItalic } else { Font::Math },
                align_x: TextAlign::Left,
                align_y: TextBaseline::Top,
            });
        }
        Node::Frac(num, den) => {
            let d = node.dim(size);
            let inner = size * 0.86;
            let n = num.dim(inner);
            let de = den.dim(inner);
            let axis = 0.29 * size;
            let gap = 0.15 * size;
            let nx = x + (d.w - n.w) / 2.0;
            draw_node(num, frame, nx, baseline - axis - gap - n.desc, inner, color, alpha);
            let line_y = baseline - axis;
            let path = Path::line(
                Point {
                    x: x + 0.06 * size,
                    y: line_y,
                },
                Point {
                    x: x + d.w - 0.06 * size,
                    y: line_y,
                },
            );
            frame.stroke(
                &path,
                Stroke {
                    width: (size * 0.055).max(1.0),
                    color,
                },
            );
            let dx = x + (d.w - de.w) / 2.0;
            draw_node(den, frame, dx, baseline - axis + gap + de.asc, inner, color, alpha);
        }
        Node::Sqrt(body) => {
            let b = body.dim(size);
            let lead = 0.62 * size;
            let top = baseline - (b.asc + 0.3 * size);
            let path = Path::new(|pb| {
                pb.move_to(Point {
                    x: x + 0.02 * size,
                    y: baseline - 0.3 * size,
                });
                pb.line_to(Point {
                    x: x + 0.16 * size,
                    y: baseline - 0.38 * size,
                });
                pb.line_to(Point {
                    x: x + 0.36 * size,
                    y: baseline + b.desc + 0.06 * size,
                });
                pb.line_to(Point {
                    x: x + 0.58 * size,
                    y: top,
                });
                pb.line_to(Point {
                    x: x + lead + b.w + 0.14 * size,
                    y: top,
                });
            });
            frame.stroke(
                &path,
                Stroke {
                    width: (size * 0.06).max(1.0),
                    color,
                },
            );
            draw_node(body, frame, x + lead, baseline, size, color, alpha);
        }
        Node::Script { base, sup, sub } => {
            let b = base.dim(size);
            let ss = size * SCRIPT_SCALE;
            draw_node(base, frame, x, baseline, size, color, alpha);
            let sx = x + b.w + 0.04 * size;
            let both = sup.is_some() && sub.is_some();
            let sup_shift = if both { 0.52 } else { 0.42 } * size;
            let sub_shift = if both { 0.24 } else { 0.2 } * size;
            if let Some(n) = sup {
                draw_node(n, frame, sx, baseline - sup_shift, ss, color, alpha);
            }
            if let Some(n) = sub {
                draw_node(n, frame, sx, baseline + sub_shift, ss, color, alpha);
            }
        }
        Node::BigOp {
            ch,
            limits,
            lower,
            upper,
        } => {
            let d = node.dim(size);
            let (op_size, op_w, op_asc, op_desc) = bigop_metrics(ch, size, *limits);
            let symbol = bigop_is_symbol(ch);
            let font = if symbol { Font::MathBig } else { Font::Math };
            // Baseline offset inside a 1.25em line box: Size2 metrics for
            // large operators, Main-Regular metrics for upright names.
            let base_frac = if symbol { 0.874 } else { 0.9405 };
            let glyph_top = baseline - base_frac * op_size;
            let ss = size * SCRIPT_SCALE;
            if *limits {
                let ox = x + (d.w - op_w) / 2.0;
                frame.fill_text(Text {
                    content: ch.clone(),
                    position: Point { x: ox, y: glyph_top },
                    color,
                    size: op_size,
                    line_height: Some(op_size * 1.25),
                    font,
                    align_x: TextAlign::Left,
                    align_y: TextBaseline::Top,
                });
                if let Some(n) = upper {
                    let up = n.dim(ss);
                    let ux = x + (d.w - up.w) / 2.0;
                    draw_node(
                        n,
                        frame,
                        ux,
                        baseline - op_asc - 0.06 * size - up.desc,
                        ss,
                        color,
                        alpha,
                    );
                }
                if let Some(n) = lower {
                    let low = n.dim(ss);
                    let lx = x + (d.w - low.w) / 2.0;
                    draw_node(
                        n,
                        frame,
                        lx,
                        baseline + op_desc + 0.06 * size + low.asc,
                        ss,
                        color,
                        alpha,
                    );
                }
            } else {
                frame.fill_text(Text {
                    content: ch.clone(),
                    position: Point { x, y: glyph_top },
                    color,
                    size: op_size,
                    line_height: Some(op_size * 1.25),
                    font,
                    align_x: TextAlign::Left,
                    align_y: TextBaseline::Top,
                });
                let (sup_x, sub_x, sup_shift, sub_shift) =
                    bigop_script_positions(ch, size, op_w);
                if let Some(n) = upper {
                    draw_node(n, frame, x + sup_x, baseline - sup_shift, ss, color, alpha);
                }
                if let Some(n) = lower {
                    draw_node(n, frame, x + sub_x, baseline + sub_shift, ss, color, alpha);
                }
            }
        }
        Node::Space(_) => {}
        Node::Rule(em) => {
            let path = Path::line(
                Point {
                    x,
                    y: baseline - 0.28 * size,
                },
                Point {
                    x: x + em * size,
                    y: baseline - 0.28 * size,
                },
            );
            frame.stroke(
                &path,
                Stroke {
                    width: (size * 0.055).max(1.0),
                    color,
                },
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

fn parse_latex(src: &str) -> Result<Node, ()> {
    let mut p = Parser {
        cs: src.chars().collect(),
        i: 0,
    };
    let node = p.parse_seq(false)?;
    p.skip_ws();
    if p.i < p.cs.len() {
        return Err(());
    }
    if node.is_empty() {
        return Err(());
    }
    Ok(node)
}

struct Parser {
    cs: Vec<char>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.cs.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.i += 1;
        }
    }

    fn read_cmd(&mut self) -> String {
        let mut name = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphabetic() {
                name.push(c);
                self.i += 1;
            } else {
                break;
            }
        }
        if name.is_empty() {
            if let Some(c) = self.peek() {
                name.push(c);
                self.i += 1;
            }
        }
        name
    }

    fn raw_group(&mut self) -> Result<String, ()> {
        // Called after `\text`-like commands; a `{...}` group (or one token).
        self.skip_ws();
        if self.peek() != Some('{') {
            return match self.peek() {
                Some(c) => {
                    self.i += 1;
                    Ok(c.to_string())
                }
                None => Ok(String::new()),
            };
        }
        self.i += 1;
        let mut depth = 1usize;
        let mut out = String::new();
        while let Some(c) = self.peek() {
            self.i += 1;
            match c {
                '{' => {
                    depth += 1;
                    out.push('{');
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(out);
                    }
                    out.push('}');
                }
                '\\' => {
                    let cmd = self.read_cmd();
                    match cmd.as_str() {
                        "{" | "}" | "%" | "_" | "&" | "#" | "$" => out.push_str(&cmd),
                        "," | ";" | ":" | " " => out.push(' '),
                        "quad" | "qquad" => out.push(' '),
                        other => out.push_str(other),
                    }
                }
                _ => out.push(c),
            }
        }
        Err(())
    }

    fn parse_seq(&mut self, in_group: bool) -> Result<Node, ()> {
        let mut items: Vec<Node> = Vec::new();
        let mut buf = String::new();
        let flush = |buf: &mut String, items: &mut Vec<Node>| {
            if !buf.is_empty() {
                let s = std::mem::take(buf);
                items.push(text_node(s));
            }
        };
        while let Some(c) = self.peek() {
            match c {
                '}' => {
                    if in_group {
                        break;
                    }
                    return Err(());
                }
                '{' => {
                    flush(&mut buf, &mut items);
                    self.i += 1;
                    let inner = self.parse_seq(true)?;
                    if self.peek() != Some('}') {
                        return Err(());
                    }
                    self.i += 1;
                    items.push(inner);
                }
                '^' | '_' => {
                    flush(&mut buf, &mut items);
                    self.i += 1;
                    let arg = self.parse_arg()?;
                    attach_script(&mut items, c == '^', arg);
                }
                '\\' => {
                    flush(&mut buf, &mut items);
                    self.i += 1;
                    let cmd = self.read_cmd();
                    if let Some(node) = self.command(&cmd)? {
                        items.push(node);
                    }
                }
                '$' => {
                    self.i += 1;
                }
                c if c.is_whitespace() => {
                    self.i += 1;
                }
                c if c == '&' => {
                    flush(&mut buf, &mut items);
                    self.i += 1;
                    items.push(Node::Space(0.6));
                }
                '=' | '+' | '-' | '<' | '>' => {
                    // KaTeX-style thin padding around binary relations.
                    flush(&mut buf, &mut items);
                    self.i += 1;
                    items.push(Node::Space(0.22));
                    items.push(char_node(c));
                    items.push(Node::Space(0.22));
                }
                ',' => {
                    flush(&mut buf, &mut items);
                    self.i += 1;
                    items.push(Node::Text(",".into(), false));
                    items.push(Node::Space(0.16));
                }
                c if c == '~' => {
                    self.i += 1;
                    buf.push('\u{00A0}');
                }
                _ => {
                    buf.push(c);
                    self.i += 1;
                }
            }
        }
        flush(&mut buf, &mut items);
        Ok(Node::Row(items))
    }

    fn parse_arg(&mut self) -> Result<Node, ()> {
        self.skip_ws();
        match self.peek() {
            Some('{') => {
                self.i += 1;
                let inner = self.parse_seq(true)?;
                if self.peek() != Some('}') {
                    return Err(());
                }
                self.i += 1;
                Ok(inner)
            }
            Some('\\') => {
                self.i += 1;
                let cmd = self.read_cmd();
                match self.command(&cmd)? {
                    Some(n) => Ok(n),
                    None => Ok(Node::Row(vec![])),
                }
            }
            Some('}') | None => Err(()),
            Some(c) => {
                self.i += 1;
                Ok(char_node(c))
            }
        }
    }

    /// Returns `Ok(None)` for commands that produce no node (styles, \left…).
    fn command(&mut self, cmd: &str) -> Result<Option<Node>, ()> {
        Ok(Some(match cmd {
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let a = self.parse_arg()?;
                let b = self.parse_arg()?;
                Node::Frac(Box::new(a), Box::new(b))
            }
            "sqrt" => {
                self.skip_ws();
                if self.peek() == Some('[') {
                    // optional root index: skipped
                    while let Some(c) = self.peek() {
                        self.i += 1;
                        if c == ']' {
                            break;
                        }
                    }
                }
                let a = self.parse_arg()?;
                Node::Sqrt(Box::new(a))
            }
            "text" | "textrm" | "mathrm" | "operatorname" | "mbox" | "textbf" | "mathbf"
            | "mathit" | "mathsf" | "mathtt" | "textnormal" | "textit" => {
                let s = self.raw_group()?;
                Node::Text(s, false)
            }
            "mathbb" => {
                let s = self.raw_group()?;
                let mapped: String = s
                    .chars()
                    .map(|c| match c {
                        'R' => '\u{211D}',
                        'N' => '\u{2115}',
                        'Z' => '\u{2124}',
                        'Q' => '\u{211A}',
                        'C' => '\u{2102}',
                        'P' => '\u{2119}',
                        other => other,
                    })
                    .collect();
                Node::Text(mapped, false)
            }
            "mathcal" | "mathscr" | "mathfrak" => {
                let s = self.raw_group()?;
                Node::Text(s, false)
            }
            "displaystyle" | "textstyle" | "scriptstyle" | "scriptscriptstyle" | "limits"
            | "nolimits" | "left" | "right" | "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr"
            | "Bigl" | "Bigr" | "biggl" | "biggr" => {
                self.skip_ws();
                if self.peek() == Some('.') {
                    self.i += 1;
                }
                return Ok(None);
            }
            "sum" => Node::BigOp {
                ch: "∑".into(),
                limits: true,
                lower: None,
                upper: None,
            },
            "prod" => Node::BigOp {
                ch: "∏".into(),
                limits: true,
                lower: None,
                upper: None,
            },
            "coprod" => Node::BigOp {
                ch: "∐".into(),
                limits: true,
                lower: None,
                upper: None,
            },
            "int" => Node::BigOp {
                ch: "∫".into(),
                limits: false,
                lower: None,
                upper: None,
            },
            "oint" => Node::BigOp {
                ch: "∮".into(),
                limits: false,
                lower: None,
                upper: None,
            },
            "iint" => Node::BigOp {
                ch: "∬".into(),
                limits: false,
                lower: None,
                upper: None,
            },
            "iiint" => Node::BigOp {
                ch: "∭".into(),
                limits: false,
                lower: None,
                upper: None,
            },
            "bigcup" => Node::BigOp {
                ch: "⋃".into(),
                limits: true,
                lower: None,
                upper: None,
            },
            "bigcap" => Node::BigOp {
                ch: "⋂".into(),
                limits: true,
                lower: None,
                upper: None,
            },
            "lim" => Node::BigOp {
                ch: "lim".into(),
                limits: true,
                lower: None,
                upper: None,
            },
            "max" | "min" | "sup" | "inf" => Node::BigOp {
                ch: cmd.to_string(),
                limits: true,
                lower: None,
                upper: None,
            },
            "quad" => Node::Space(1.0),
            "qquad" => Node::Space(2.0),
            "," => Node::Space(0.17),
            ":" | ">" => Node::Space(0.22),
            ";" => Node::Space(0.28),
            "!" => return Ok(None),
            " " => Node::Space(0.3),
            "\\" => Node::Space(0.6),
            "{" => Node::Text("{".into(), false),
            "}" => Node::Text("}".into(), false),
            "%" => Node::Text("%".into(), false),
            "_" => Node::Text("_".into(), false),
            "&" => Node::Text("&".into(), false),
            "#" => Node::Text("#".into(), false),
            "$" => Node::Text("$".into(), false),
            "|" => Node::Text("‖".into(), false),
            "cdot" => Node::Text("·".into(), false),
            "cdots" => Node::Text("⋯".into(), false),
            "ldots" | "dots" => Node::Text("…".into(), false),
            "times" => Node::Text("×".into(), false),
            "div" => Node::Text("÷".into(), false),
            "pm" => Node::Text("±".into(), false),
            "mp" => Node::Text("∓".into(), false),
            "le" | "leq" => Node::Text("≤".into(), false),
            "ge" | "geq" => Node::Text("≥".into(), false),
            "ne" | "neq" => Node::Text("≠".into(), false),
            "approx" => Node::Text("≈".into(), false),
            "equiv" => Node::Text("≡".into(), false),
            "sim" => Node::Text("∼".into(), false),
            "infty" => Node::Text("∞".into(), false),
            "to" | "rightarrow" => Node::Text("→".into(), false),
            "leftarrow" => Node::Text("←".into(), false),
            "Rightarrow" => Node::Text("⇒".into(), false),
            "Leftarrow" => Node::Text("⇐".into(), false),
            "leftrightarrow" => Node::Text("↔".into(), false),
            "partial" => Node::Text("∂".into(), false),
            "nabla" => Node::Text("∇".into(), false),
            "forall" => Node::Text("∀".into(), false),
            "exists" => Node::Text("∃".into(), false),
            "in" => Node::Text("∈".into(), false),
            "notin" => Node::Text("∉".into(), false),
            "subset" => Node::Text("⊂".into(), false),
            "subseteq" => Node::Text("⊆".into(), false),
            "cup" => Node::Text("∪".into(), false),
            "cap" => Node::Text("∩".into(), false),
            "angle" => Node::Text("∠".into(), false),
            "circ" => Node::Text("∘".into(), false),
            "degree" => Node::Text("°".into(), false),
            "prime" => Node::Text("′".into(), false),
            "hbar" => Node::Text("ℏ".into(), false),
            "ell" => Node::Text("ℓ".into(), true),
            "langle" => Node::Text("⟨".into(), false),
            "rangle" => Node::Text("⟩".into(), false),
            "lfloor" => Node::Text("⌊".into(), false),
            "rfloor" => Node::Text("⌋".into(), false),
            "lceil" => Node::Text("⌈".into(), false),
            "rceil" => Node::Text("⌉".into(), false),
            "alpha" => Node::Text("α".into(), true),
            "beta" => Node::Text("β".into(), true),
            "gamma" => Node::Text("γ".into(), true),
            "delta" => Node::Text("δ".into(), true),
            "epsilon" | "varepsilon" => Node::Text("ε".into(), true),
            "zeta" => Node::Text("ζ".into(), true),
            "eta" => Node::Text("η".into(), true),
            "theta" | "vartheta" => Node::Text("θ".into(), true),
            "iota" => Node::Text("ι".into(), true),
            "kappa" => Node::Text("κ".into(), true),
            "lambda" => Node::Text("λ".into(), true),
            "mu" => Node::Text("μ".into(), true),
            "nu" => Node::Text("ν".into(), true),
            "xi" => Node::Text("ξ".into(), true),
            "pi" => Node::Text("π".into(), true),
            "rho" => Node::Text("ρ".into(), true),
            "sigma" => Node::Text("σ".into(), true),
            "tau" => Node::Text("τ".into(), true),
            "upsilon" => Node::Text("υ".into(), true),
            "phi" | "varphi" => Node::Text("φ".into(), true),
            "chi" => Node::Text("χ".into(), true),
            "psi" => Node::Text("ψ".into(), true),
            "omega" => Node::Text("ω".into(), true),
            "Gamma" => Node::Text("Γ".into(), false),
            "Delta" => Node::Text("Δ".into(), false),
            "Theta" => Node::Text("Θ".into(), false),
            "Lambda" => Node::Text("Λ".into(), false),
            "Xi" => Node::Text("Ξ".into(), false),
            "Pi" => Node::Text("Π".into(), false),
            "Sigma" => Node::Text("Σ".into(), false),
            "Phi" => Node::Text("Φ".into(), false),
            "Psi" => Node::Text("Ψ".into(), false),
            "Omega" => Node::Text("Ω".into(), false),
            "begin" | "end" => {
                let _ = self.raw_group()?;
                return Ok(None);
            }
            "hline" | "vdots" | "ddots" => {
                return Ok(Some(Node::Space(0.4)));
            }
            other => {
                // Unknown alphabetic macro: italic letters; symbols stay upright.
                let italic = other.chars().all(|c| c.is_ascii_alphabetic());
                Node::Text(other.to_string(), italic)
            }
        }))
    }
}

fn char_node(c: char) -> Node {
    if c == '-' {
        Node::Text("−".into(), false)
    } else if c == '*' {
        Node::Text("∗".into(), false)
    } else if c.is_ascii_alphabetic() {
        // Every letter (upper or lower case) is italic; operators stay upright.
        Node::Text(c.to_string(), true)
    } else {
        Node::Text(c.to_string(), false)
    }
}

fn text_node(s: String) -> Node {
    // Split a run into italic letter runs and upright operator/punctuation
    // runs: `f(x)` becomes italic `f`, upright `(`, italic `x`, upright `)`.
    let mut items: Vec<Node> = Vec::new();
    let mut buf = String::new();
    let mut italic_run: Option<bool> = None;
    for c in s.chars() {
        let italic = c.is_alphabetic() && (c as u32) < 0x2E80;
        if let Some(prev) = italic_run {
            if prev != italic {
                items.push(Node::Text(std::mem::take(&mut buf), prev));
            }
        }
        italic_run = Some(italic);
        buf.push(c);
    }
    if let Some(prev) = italic_run {
        items.push(Node::Text(buf, prev));
    }
    match items.len() {
        0 => Node::Text(String::new(), false),
        1 => items.pop().unwrap(),
        _ => Node::Row(items),
    }
}

fn attach_script(items: &mut Vec<Node>, is_sup: bool, arg: Node) {
    let last = items.pop().unwrap_or(Node::Text(String::new(), true));
    let boxed = Box::new(arg);
    let node = match last {
        Node::BigOp {
            ch,
            limits,
            lower,
            upper,
        } => {
            if is_sup {
                Node::BigOp {
                    ch,
                    limits,
                    lower,
                    upper: Some(boxed),
                }
            } else {
                Node::BigOp {
                    ch,
                    limits,
                    lower: Some(boxed),
                    upper,
                }
            }
        }
        Node::Script { base, sup, sub } => {
            if is_sup {
                Node::Script {
                    base,
                    sup: Some(boxed),
                    sub,
                }
            } else {
                Node::Script {
                    base,
                    sup,
                    sub: Some(boxed),
                }
            }
        }
        other => {
            if is_sup {
                Node::Script {
                    base: Box::new(other),
                    sup: Some(boxed),
                    sub: None,
                }
            } else {
                Node::Script {
                    base: Box::new(other),
                    sup: None,
                    sub: Some(boxed),
                }
            }
        }
    };
    items.push(node);
}
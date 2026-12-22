use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

impl Align {
    pub fn css(self) -> &'static str {
        match self {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
            Align::Justify => "justify",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub sup: bool,
    pub sub: bool,
    pub link: bool,
    pub math: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

impl Run {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: Style::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TableStyle {
    Grid,
    ThreeLine,
    Striped,
    Compact,
}

impl TableStyle {
    pub fn key(self) -> &'static str {
        match self {
            TableStyle::Grid => "grid",
            TableStyle::ThreeLine => "three-line",
            TableStyle::Striped => "striped",
            TableStyle::Compact => "compact",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TableWidth {
    Full,
    Auto,
}

#[derive(Clone)]
pub struct TableBlock {
    pub header: Vec<Vec<Run>>,
    pub rows: Vec<Vec<Vec<Run>>>,
    pub aligns: Vec<Align>,
    pub style: TableStyle,
    pub table_align: Align,
    pub width: TableWidth,
}

#[derive(Clone)]
pub struct ListItem {
    pub level: usize,
    pub number: Option<u64>,
    pub runs: Vec<Run>,
}

#[derive(Clone)]
pub enum BlockKind {
    Heading {
        level: u8,
        runs: Vec<Run>,
    },
    Paragraph {
        runs: Vec<Run>,
    },
    Quote {
        runs: Vec<Run>,
    },
    Code {
        lang: String,
        text: String,
    },
    List {
        ordered: bool,
        start: u64,
        items: Vec<ListItem>,
    },
    Table(TableBlock),
    Rule,
    Math {
        latex: String,
        display: bool,
    },
    Image {
        src: String,
        alt: String,
    },
    Mermaid {
        code: String,
    },
    RawHtml {
        html: String,
    },
}

impl BlockKind {
    pub fn kind_name(&self) -> &'static str {
        match self {
            BlockKind::Heading { .. } => "h",
            BlockKind::Paragraph { .. } => "p",
            BlockKind::Quote { .. } => "quote",
            BlockKind::Code { .. } => "code",
            BlockKind::List { .. } => "list",
            BlockKind::Table(_) => "table",
            BlockKind::Rule => "rule",
            BlockKind::Math { .. } => "math",
            BlockKind::Image { .. } => "image",
            BlockKind::Mermaid { .. } => "mermaid",
            BlockKind::RawHtml { .. } => "html",
        }
    }
}

#[derive(Clone)]
pub struct Block {
    pub kind: BlockKind,
    pub align: Align,
    /// Display scale of math / Mermaid blocks (1.0 = 100 %).
    pub scale: f32,
    pub src_start: usize,
    pub src_end: usize,
}

#[derive(Clone, Default)]
pub struct Document {
    pub blocks: Vec<Block>,
    pub source: String,
}

impl Document {
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for block in &self.blocks {
            match &block.kind {
                BlockKind::Heading { runs, .. }
                | BlockKind::Paragraph { runs }
                | BlockKind::Quote { runs } => {
                    for run in runs {
                        // The reference editor serializes math leaves as newlines.
                        if run.style.math {
                            out.push('\n');
                            continue;
                        }
                        out.push_str(&run.text);
                    }
                    out.push('\n');
                }
                BlockKind::List { items, .. } => {
                    for item in items {
                        for run in &item.runs {
                            if run.style.math {
                                continue;
                            }
                            out.push_str(&run.text);
                        }
                        out.push('\n');
                    }
                }
                BlockKind::Table(table) => {
                    for cell in &table.header {
                        for run in cell {
                            if run.style.math {
                                continue;
                            }
                            out.push_str(&run.text);
                        }
                        out.push('\t');
                    }
                    out.push('\n');
                    for row in &table.rows {
                        for cell in row {
                            for run in cell {
                                out.push_str(&run.text);
                            }
                            out.push('\t');
                        }
                        out.push('\n');
                    }
                }
                BlockKind::Code { text, .. } => {
                    out.push_str(text);
                    out.push('\n');
                }
                // Math and image nodes are leaves in ProseMirror. textBetween is
                // called with "\n" as leafText, which affects word boundaries only.
                BlockKind::Math { .. } => out.push('\n'),
                BlockKind::Image { .. } => {}
                // Mermaid remains a code_block in the reference schema, so its source counts.
                BlockKind::Mermaid { code } => {
                    out.push_str(code);
                    out.push('\n');
                }
                BlockKind::RawHtml { .. } | BlockKind::Rule => {}
            }
        }
        out
    }

    pub fn source_for_block(&self, index: usize) -> Option<String> {
        let block = self.blocks.get(index)?;
        Some(
            self.source
                .lines()
                .skip(block.src_start)
                .take(block.src_end.saturating_sub(block.src_start))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }
}

// ---------------------------------------------------------------------------
// Inline parsing
// ---------------------------------------------------------------------------

fn push_run(out: &mut Vec<Run>, text: String, style: Style) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.style == style {
            last.text.push_str(&text);
            return;
        }
    }
    out.push(Run { text, style });
}

fn find_unescaped(text: &str, needle: &str, from: usize) -> Option<usize> {
    if from >= text.len() {
        return None;
    }
    let bytes = text.as_bytes();
    let mut index = from;
    while index + needle.len() <= text.len() {
        if text[index..].starts_with(needle) {
            let mut slashes = 0;
            let mut back = index;
            while back > 0 && bytes[back - 1] == b'\\' {
                slashes += 1;
                back -= 1;
            }
            if slashes % 2 == 0 {
                return Some(index);
            }
        }
        let step = text[index..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(1);
        index += step;
    }
    None
}

pub fn parse_inline(text: &str) -> Vec<Run> {
    let mut out = Vec::new();
    parse_inline_into(text, Style::default(), &mut out, 0);
    out
}

fn parse_inline_into(text: &str, base: Style, out: &mut Vec<Run>, depth: usize) {
    if depth > 6 {
        push_run(out, text.to_string(), base);
        return;
    }
    let mut buf = String::new();
    let mut index = 0;
    while index < text.len() {
        let rest = &text[index..];
        if rest.starts_with('\\') {
            if let Some(next) = text[index + 1..].chars().next() {
                buf.push(next);
                index += 1 + next.len_utf8();
                continue;
            }
        }
        // Images and links.
        if rest.starts_with("![") {
            if let Some(close) = find_unescaped(text, "]", index + 2) {
                if let Some(rparen) = find_unescaped(text, ")", close + 1) {
                    if text[close + 1..].starts_with('(') {
                        let alt = &text[index + 2..close];
                        let mut link_style = base;
                        link_style.link = true;
                        push_run(out, buf.clone(), base);
                        buf.clear();
                        push_run(out, alt.to_string(), link_style);
                        index = rparen + 1;
                        continue;
                    }
                }
            }
        }
        if rest.starts_with('[') {
            if let Some(close) = find_unescaped(text, "]", index + 1) {
                if text[close + 1..].starts_with('(') {
                    if let Some(rparen) = find_unescaped(text, ")", close + 2) {
                        push_run(out, buf.clone(), base);
                        buf.clear();
                        let inner = &text[index + 1..close];
                        let mut link_style = base;
                        link_style.link = true;
                        parse_inline_into(inner, link_style, out, depth + 1);
                        index = rparen + 1;
                        continue;
                    }
                }
            }
        }
        let marker_pairs: [(&str, fn(&mut Style)); 3] = [
            ("**", |s| s.bold = !s.bold),
            ("~~", |s| s.strike = !s.strike),
            ("__", |s| s.bold = !s.bold),
        ];
        let mut handled = false;
        for (marker, apply) in marker_pairs {
            if rest.starts_with(marker) {
                if let Some(close) = find_unescaped(text, marker, index + marker.len()) {
                    push_run(out, buf.clone(), base);
                    buf.clear();
                    let mut inner = base;
                    apply(&mut inner);
                    parse_inline_into(&text[index + marker.len()..close], inner, out, depth + 1);
                    index = close + marker.len();
                    handled = true;
                    break;
                }
            }
        }
        if handled {
            continue;
        }
        if rest.starts_with('`') {
            if let Some(close) = find_unescaped(text, "`", index + 1) {
                push_run(out, buf.clone(), base);
                buf.clear();
                let mut code = base;
                code.code = true;
                push_run(out, text[index + 1..close].to_string(), code);
                index = close + 1;
                continue;
            }
        }
        if rest.starts_with('$') {
            if let Some(close) = find_unescaped(text, "$", index + 1) {
                if close > index + 1 {
                    push_run(out, buf.clone(), base);
                    buf.clear();
                    let mut math = base;
                    math.math = true;
                    push_run(out, text[index + 1..close].to_string(), math);
                    index = close + 1;
                    continue;
                }
            }
        }
        if rest.starts_with("^") {
            if let Some(close) = find_unescaped(text, "^", index + 1) {
                if close > index + 1 {
                    push_run(out, buf.clone(), base);
                    buf.clear();
                    let mut sup = base;
                    sup.sup = true;
                    push_run(out, text[index + 1..close].to_string(), sup);
                    index = close + 1;
                    continue;
                }
            }
        }
        if rest.starts_with('~') {
            if let Some(close) = find_unescaped(text, "~", index + 1) {
                if close > index + 1 {
                    push_run(out, buf.clone(), base);
                    buf.clear();
                    let mut sub = base;
                    sub.sub = true;
                    push_run(out, text[index + 1..close].to_string(), sub);
                    index = close + 1;
                    continue;
                }
            }
        }
        if rest.starts_with('*') || rest.starts_with('_') {
            let marker = if rest.starts_with('*') { "*" } else { "_" };
            if let Some(close) = find_unescaped(text, marker, index + 1) {
                if close > index + 1 {
                    push_run(out, buf.clone(), base);
                    buf.clear();
                    let mut italic = base;
                    italic.italic = !italic.italic;
                    parse_inline_into(&text[index + 1..close], italic, out, depth + 1);
                    index = close + 1;
                    continue;
                }
            }
        }
        if rest.starts_with('<') {
            if let Some(close) = rest.find('>') {
                buf.push_str(&rest[..=close]);
                index += close + 1;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        buf.push(ch);
        index += ch.len_utf8();
    }
    push_run(out, buf, base);
}

// ---------------------------------------------------------------------------
// Block parsing
// ---------------------------------------------------------------------------

fn is_hr(line: &str) -> bool {
    let t = line.trim();
    if t.len() < 3 {
        return false;
    }
    let first = t.chars().next().unwrap();
    if !matches!(first, '-' | '*' | '_') {
        return false;
    }
    t.chars().all(|c| c == first)
}

fn split_table_cells(line: &str) -> Vec<String> {
    let mut t = line.trim();
    if t.starts_with('|') {
        t = &t[1..];
    }
    if t.ends_with('|') {
        t = &t[..t.len() - 1];
    }
    let mut cells = Vec::new();
    let mut buf = String::new();
    let mut escaped = false;
    for ch in t.chars() {
        if escaped {
            buf.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            buf.push(ch);
            continue;
        }
        if ch == '|' {
            cells.push(buf.trim().to_string());
            buf.clear();
        } else {
            buf.push(ch);
        }
    }
    cells.push(buf.trim().to_string());
    cells
}

fn table_separator_aligns(line: &str) -> Option<Vec<Align>> {
    let cells = split_table_cells(line);
    if cells.is_empty() {
        return None;
    }
    let mut aligns = Vec::new();
    for cell in &cells {
        let c = cell.trim();
        if c.is_empty() {
            return None;
        }
        let core = c.trim_matches(':');
        if core.is_empty() || !core.chars().all(|ch| ch == '-') {
            return None;
        }
        let left = c.starts_with(':');
        let right = c.ends_with(':');
        aligns.push(match (left, right) {
            (true, true) => Align::Center,
            (false, true) => Align::Right,
            _ => Align::Left,
        });
    }
    Some(aligns)
}

fn parse_meta_comment(
    line: &str,
) -> Option<(
    Option<Align>,
    Option<TableStyle>,
    Option<Align>,
    Option<TableWidth>,
    Option<f32>,
)> {
    let t = line.trim();
    if !t.starts_with("<!--") {
        return None;
    }
    let lower = t.to_lowercase();
    if let Some(rest) = lower.strip_prefix("<!-- align:") {
        let value = rest.trim_end_matches("-->").trim();
        let align = match value {
            "center" => Some(Align::Center),
            "right" => Some(Align::Right),
            "justify" => Some(Align::Justify),
            "left" => Some(Align::Left),
            _ => None,
        };
        return align.map(|a| (Some(a), None, None, None, None));
    }
    if let Some(rest) = lower.strip_prefix("<!-- scale:") {
        let value = rest
            .trim_end_matches("-->")
            .trim()
            .trim_end_matches('%')
            .trim();
        if let Ok(pct) = value.parse::<f32>()
            && (50.0..=250.0).contains(&pct)
        {
            return Some((None, None, None, None, Some(pct / 100.0)));
        }
        return None;
    }
    if let Some(rest) = lower.strip_prefix("<!-- doclite-table:") {
        let value = rest.trim_end_matches("-->").trim();
        let mut style = None;
        let mut align = None;
        let mut width = None;
        for part in value.split([';', ',']) {
            let mut kv = part.splitn(2, '=');
            let key = kv.next().unwrap_or("").trim().replace('-', "");
            let val = kv.next().unwrap_or("").trim().to_lowercase();
            if key == "style" || key == "tablestyle" {
                style = match val.as_str() {
                    "grid" => Some(TableStyle::Grid),
                    "three-line" | "threeline" => Some(TableStyle::ThreeLine),
                    "striped" => Some(TableStyle::Striped),
                    "compact" => Some(TableStyle::Compact),
                    _ => None,
                };
            }
            if key == "align" || key == "tablealign" {
                align = match val.as_str() {
                    "center" => Some(Align::Center),
                    "right" => Some(Align::Right),
                    _ => Some(Align::Left),
                };
            }
            if key == "width" || key == "tablewidth" {
                width = match val.as_str() {
                    "auto" => Some(TableWidth::Auto),
                    _ => Some(TableWidth::Full),
                };
            }
        }
        return Some((None, style, align, width, None));
    }
    None
}

fn is_block_starter(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with('#')
        || t.starts_with("```")
        || t.starts_with("~~~")
        || t.starts_with('>')
        || is_hr(t)
        || t.starts_with("$$")
        || t.starts_with("<!--")
        || (t.starts_with('|') && t.len() > 1)
}

pub fn parse(source: &str) -> Document {
    let source = source.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = source.split('\n').collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut i = 0usize;
    let mut pending_align = Align::Left;
    let mut pending_scale = 1.0_f32;
    let mut pending_style = TableStyle::Grid;
    let mut pending_table_align = Align::Left;
    let mut pending_table_width = TableWidth::Full;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        if trimmed.starts_with("<!--") {
            if let Some((align, style, talign, twidth, scale)) = parse_meta_comment(line) {
                if let Some(a) = align {
                    pending_align = a;
                }
                if let Some(s) = scale {
                    pending_scale = s;
                }
                if let Some(s) = style {
                    pending_style = s;
                }
                if let Some(a) = talign {
                    pending_table_align = a;
                }
                if let Some(w) = twidth {
                    pending_table_width = w;
                }
                i += 1;
                continue;
            }
        }

        // Fenced code block.
        let fence_char = if trimmed.starts_with("```") {
            Some('`')
        } else if trimmed.starts_with("~~~") {
            Some('~')
        } else {
            None
        };
        if let Some(fc) = fence_char {
            let fence_len = trimmed.chars().take_while(|c| *c == fc).count();
            let lang = trimmed[fence_len..].trim().to_string();
            let start = i;
            i += 1;
            let mut body = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if t.len() >= fence_len && t.chars().take_while(|c| *c == fc).count() >= fence_len {
                    i += 1;
                    break;
                }
                body.push(lines[i]);
                i += 1;
            }
            let text = body.join("\n");
            if lang.eq_ignore_ascii_case("mermaid") {
                blocks.push(Block {
                    kind: BlockKind::Mermaid { code: text },
                    align: Align::Left,
                    scale: pending_scale,
                    src_start: start,
                    src_end: i,
                });
            } else {
                blocks.push(Block {
                    kind: BlockKind::Code { lang, text },
                    align: Align::Left,
                    scale: 1.0,
                    src_start: start,
                    src_end: i,
                });
            }
            pending_scale = 1.0;
            continue;
        }

        // Display math block.
        if trimmed.starts_with("$$") {
            let start = i;
            let mut latex = trimmed
                .trim_start_matches("$$")
                .trim_end_matches("$$")
                .to_string();
            i += 1;
            if trimmed == "$$"
                || latex.is_empty() && trimmed.starts_with("$$") && trimmed.len() <= 2
            {
                latex.clear();
                while i < lines.len() {
                    if lines[i].trim().starts_with("$$") {
                        i += 1;
                        break;
                    }
                    if !latex.is_empty() {
                        latex.push('\n');
                    }
                    latex.push_str(lines[i].trim_end());
                    i += 1;
                }
            }
            blocks.push(Block {
                kind: BlockKind::Math {
                    latex: latex.trim().to_string(),
                    display: true,
                },
                align: Align::Left,
                scale: pending_scale,
                src_start: start,
                src_end: i,
            });
            pending_scale = 1.0;
            continue;
        }

        // Heading.
        if trimmed.starts_with('#') {
            let level = trimmed.chars().take_while(|c| *c == '#').count();
            let rest = trimmed[level..].trim_start();
            if level <= 6 && (trimmed.len() == level || rest.len() < trimmed.len() - level + 1) {
                if !rest.is_empty() || trimmed.len() > level {
                    let text = rest.trim_end_matches(['#', ' ']);
                    let start = i;
                    blocks.push(Block {
                        kind: BlockKind::Heading {
                            level: level as u8,
                            runs: parse_inline(text),
                        },
                        align: pending_align,
                        scale: 1.0,
                        src_start: start,
                        src_end: start + 1,
                    });
                    pending_align = Align::Left;
                    pending_scale = 1.0;
                    i += 1;
                    continue;
                }
            }
        }

        // Rule.
        if is_hr(trimmed) {
            let start = i;
            blocks.push(Block {
                kind: BlockKind::Rule,
                align: Align::Left,
                scale: 1.0,
                src_start: start,
                src_end: start + 1,
            });
            pending_scale = 1.0;
            i += 1;
            continue;
        }

        // Quote block.
        if trimmed.starts_with('>') {
            let start = i;
            let mut text_lines = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim_start();
                if !t.starts_with('>') {
                    break;
                }
                let mut content = &t[1..];
                if content.starts_with(' ') {
                    content = &content[1..];
                }
                text_lines.push(content.trim_end());
                i += 1;
            }
            blocks.push(Block {
                kind: BlockKind::Quote {
                    runs: parse_inline(&text_lines.join("\n")),
                },
                align: pending_align,
                scale: 1.0,
                src_start: start,
                src_end: i,
            });
            pending_align = Align::Left;
            pending_scale = 1.0;
            continue;
        }

        // Table.
        if trimmed.starts_with('|')
            || split_table_cells(line).len() > 1
                && i + 1 < lines.len()
                && table_separator_aligns(lines[i + 1].trim()).is_some()
        {
            let next_is_sep =
                i + 1 < lines.len() && table_separator_aligns(lines[i + 1].trim()).is_some();
            let has_pipe =
                line.contains('|') || lines.get(i + 1).map(|l| l.contains('|')).unwrap_or(false);
            if next_is_sep && has_pipe {
                let start = i;
                let aligns = table_separator_aligns(lines[i + 1].trim()).unwrap();
                let header: Vec<Vec<Run>> = split_table_cells(line)
                    .iter()
                    .map(|cell| parse_inline(cell))
                    .collect();
                i += 2;
                let mut rows: Vec<Vec<Vec<Run>>> = Vec::new();
                while i < lines.len() {
                    let t = lines[i].trim();
                    if t.is_empty() || !t.contains('|') {
                        break;
                    }
                    if table_separator_aligns(t).is_some() {
                        i += 1;
                        continue;
                    }
                    let mut cells: Vec<Vec<Run>> = split_table_cells(lines[i])
                        .iter()
                        .map(|cell| parse_inline(cell))
                        .collect();
                    while cells.len() < header.len() {
                        cells.push(Vec::new());
                    }
                    cells.truncate(header.len());
                    rows.push(cells);
                    i += 1;
                }
                blocks.push(Block {
                    kind: BlockKind::Table(TableBlock {
                        header,
                        rows,
                        aligns,
                        style: pending_style,
                        table_align: pending_table_align,
                        width: pending_table_width,
                    }),
                    align: pending_align,
                    scale: 1.0,
                    src_start: start,
                    src_end: i,
                });
                pending_align = Align::Left;
                pending_scale = 1.0;
                pending_style = TableStyle::Grid;
                pending_table_align = Align::Left;
                pending_table_width = TableWidth::Full;
                continue;
            }
        }

        // List block.
        let is_list_line = |l: &str| -> bool {
            let t = l.trim_start();
            if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
                return true;
            }
            let mut chars = t.chars();
            let mut digits = 0;
            while let Some(c) = chars.next() {
                if c.is_ascii_digit() {
                    digits += 1;
                } else {
                    return digits > 0 && c == '.';
                }
            }
            false
        };
        if is_list_line(line) {
            let start = i;
            let mut items: Vec<ListItem> = Vec::new();
            let mut ordered = false;
            let mut start_number = 1u64;
            while i < lines.len() {
                let l = lines[i];
                let t = l.trim_start();
                if t.is_empty() {
                    // A blank line ends a list unless the next line continues it
                    // with the same marker kind (ordered stays ordered, bullets
                    // stay bullets) — a new list with the other kind starts a
                    // fresh block.
                    if i + 1 < lines.len() && is_list_line(lines[i + 1]) {
                        let next_ordered = lines[i + 1]
                            .trim_start()
                            .chars()
                            .next()
                            .map(|c| c.is_ascii_digit())
                            .unwrap_or(false);
                        let cur_ordered = items
                            .first()
                            .map(|item| item.number.is_some())
                            .unwrap_or(false);
                        if next_ordered == cur_ordered {
                            i += 1;
                            continue;
                        }
                    }
                    break;
                }
                if !is_list_line(l) {
                    break;
                }
                let indent = l.chars().take_while(|c| *c == ' ' || *c == '\t').count();
                let level = (indent / 2).min(4);
                let mut number = None;
                let content: String;
                let mut chars = t.chars();
                let first = chars.next().unwrap_or(' ');
                if first.is_ascii_digit() {
                    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
                    number = digits.parse::<u64>().ok();
                    let after = t[digits.len()..].trim_start_matches(['.', ' ']);
                    content = after.to_string();
                    if items.is_empty() {
                        ordered = true;
                        start_number = number.unwrap_or(1);
                    }
                } else {
                    content = t[1..].trim_start().to_string();
                }
                items.push(ListItem {
                    level,
                    number,
                    runs: parse_inline(&content),
                });
                i += 1;
            }
            blocks.push(Block {
                kind: BlockKind::List {
                    ordered,
                    start: start_number,
                    items,
                },
                align: pending_align,
                scale: 1.0,
                src_start: start,
                src_end: i,
            });
            pending_align = Align::Left;
            pending_scale = 1.0;
            continue;
        }

        // Standalone image.
        if trimmed.starts_with("![") {
            if let Some(close) = trimmed.find(']') {
                if trimmed[close + 1..].starts_with('(') {
                    if let Some(end) = trimmed[close + 2..].find(')') {
                        let alt = trimmed[2..close].to_string();
                        let src = trimmed[close + 2..close + 2 + end].to_string();
                        let start = i;
                        blocks.push(Block {
                            kind: BlockKind::Image { src, alt },
                            align: pending_align,
                            scale: 1.0,
                            src_start: start,
                            src_end: start + 1,
                        });
                        pending_align = Align::Left;
                        pending_scale = 1.0;
                        i += 1;
                        continue;
                    }
                }
            }
        }

        // Paragraph (until blank or a new block starter).
        let start = i;
        let mut para_lines = Vec::new();
        while i < lines.len() {
            let l = lines[i];
            let t = l.trim();
            if t.is_empty() {
                break;
            }
            if i > start && is_block_starter(l) {
                break;
            }
            if i > start && is_list_line(l) {
                break;
            }
            // A table separator following text means a table starts here.
            if i + 1 < lines.len() && table_separator_aligns(lines[i + 1].trim()).is_some() {
                break;
            }
            para_lines.push(t.to_string());
            i += 1;
        }
        if para_lines.is_empty() {
            i += 1;
            continue;
        }
        let text = join_paragraph(&para_lines);
        blocks.push(Block {
            kind: BlockKind::Paragraph {
                runs: parse_inline(&text),
            },
            align: pending_align,
            scale: 1.0,
            src_start: start,
            src_end: i,
        });
        pending_align = Align::Left;
        pending_scale = 1.0;
    }

    Document { blocks, source }
}

fn join_paragraph(lines: &[String]) -> String {
    let mut out = String::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            let prev = out.chars().last().unwrap_or(' ');
            let next = line.chars().next().unwrap_or(' ');
            let cjk_prev = is_cjk(prev);
            let cjk_next = is_cjk(next);
            if !(cjk_prev && cjk_next) {
                out.push(' ');
            }
        }
        out.push_str(line);
    }
    out
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x3000..=0x303f)
}

// ---------------------------------------------------------------------------
// Serialisation helpers used by the exporters
// ---------------------------------------------------------------------------

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn runs_html(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        let mut text = escape_html(&run.text).replace('\n', "<br>");
        if run.style.math {
            text = format!("<span class=\"math-inline\">{}</span>", text);
        }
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

pub fn document_html_blocks(doc: &Document) -> String {
    let mut out = String::new();
    for block in &doc.blocks {
        let align = block.align;
        let style_attr = if align != Align::Left {
            format!(" style=\"text-align:{}\"", align.css())
        } else {
            String::new()
        };
        match &block.kind {
            BlockKind::Heading { level, runs } => {
                out.push_str(&format!(
                    "<h{level}{style_attr}>{}</h{level}>\n",
                    runs_html(runs),
                    level = level
                ));
            }
            BlockKind::Paragraph { runs } => {
                out.push_str(&format!("<p{style_attr}>{}</p>\n", runs_html(runs)));
            }
            BlockKind::Quote { runs } => {
                out.push_str(&format!("<blockquote>{}</blockquote>\n", runs_html(runs)));
            }
            BlockKind::List { items, .. } => {
                out.push_str("<ul>\n");
                for item in items {
                    out.push_str(&format!(
                        "<li style=\"margin-left:{}px\">{}</li>\n",
                        item.level * 24,
                        runs_html(&item.runs)
                    ));
                }
                out.push_str("</ul>\n");
            }
            BlockKind::Code { lang, text } => {
                out.push_str(&format!(
                    "<pre class=\"code\" data-language=\"{}\"><code>{}</code></pre>\n",
                    escape_html(lang),
                    escape_html(text)
                ));
            }
            BlockKind::Table(table) => {
                out.push_str("<table>\n<thead><tr>");
                for (col, cell) in table.header.iter().enumerate() {
                    let a = table.aligns.get(col).copied().unwrap_or(Align::Left);
                    out.push_str(&format!(
                        "<th style=\"text-align:{}\">{}</th>",
                        a.css(),
                        runs_html(cell)
                    ));
                }
                out.push_str("</tr></thead>\n<tbody>\n");
                for row in &table.rows {
                    out.push_str("<tr>");
                    for (col, cell) in row.iter().enumerate() {
                        let a = table.aligns.get(col).copied().unwrap_or(Align::Left);
                        out.push_str(&format!(
                            "<td style=\"text-align:{}\">{}</td>",
                            a.css(),
                            runs_html(cell)
                        ));
                    }
                    out.push_str("</tr>\n");
                }
                out.push_str("</tbody></table>\n");
            }
            BlockKind::Rule => out.push_str("<hr>\n"),
            BlockKind::Math { latex, display } => {
                out.push_str(&format!(
                    "<div class=\"math{}\">{}</div>\n",
                    if *display {
                        " math-block"
                    } else {
                        " math-inline"
                    },
                    escape_html(latex)
                ));
            }
            BlockKind::Image { src, alt } => {
                out.push_str(&format!(
                    "<p><span class=\"image-placeholder\">{} · {}</span></p>\n",
                    escape_html(alt),
                    escape_html(src)
                ));
            }
            BlockKind::Mermaid { code } => {
                out.push_str(&format!(
                    "<div class=\"mermaid-block\"><div class=\"mermaid-label\">Mermaid 图</div><pre class=\"mermaid-raw\"><code>{}</code></pre></div>\n",
                    escape_html(code)
                ));
            }
            BlockKind::RawHtml { html } => {
                out.push_str(html);
                out.push('\n');
            }
        }
    }
    out
}

pub fn document_plain(doc: &Document) -> String {
    doc.plain_text()
}

pub fn word_stats(text: &str) -> (usize, usize) {
    let mut cjk = 0usize;
    let mut rest = String::with_capacity(text.len());
    for ch in text.chars() {
        let cp = ch as u32;
        if matches!(cp, 0x3400..=0x4dbf | 0x4e00..=0x9fff) {
            cjk += 1;
            rest.push(' ');
        } else {
            rest.push(ch);
        }
    }
    let words = rest.split_whitespace().count();
    let chars = text.chars().filter(|c| !c.is_whitespace()).count();
    (cjk + words, chars)
}

// ---------------------------------------------------------------------------
// Table text rebuilding (used by the table tools)
// ---------------------------------------------------------------------------

pub fn rebuild_table_source(table: &TableBlock) -> String {
    let mut out = String::new();
    if table.style != TableStyle::Grid
        || table.table_align != Align::Left
        || table.width != TableWidth::Full
    {
        out.push_str("<!-- doclite-table: ");
        let mut parts = Vec::new();
        if table.style != TableStyle::Grid {
            parts.push(format!("style={}", table.style.key()));
        }
        if table.table_align != Align::Left {
            parts.push(format!("align={}", table.table_align.css()));
        }
        if table.width != TableWidth::Full {
            parts.push("width=auto".to_string());
        }
        out.push_str(&parts.join("; "));
        out.push_str(" -->\n");
    }
    out.push('|');
    for cell in &table.header {
        out.push(' ');
        out.push_str(runs_to_markdown(cell).trim());
        out.push_str(" |");
    }
    out.push('\n');
    out.push('|');
    for (index, align) in table.aligns.iter().enumerate() {
        let cell = match align {
            Align::Center => ":---:",
            Align::Right => "---:",
            _ => "---",
        };
        out.push(' ');
        out.push_str(cell);
        out.push_str(" |");
        if index + 1 == table.aligns.len() {
            // continue
        }
    }
    out.push('\n');
    for row in &table.rows {
        out.push('|');
        for cell in row {
            out.push(' ');
            out.push_str(runs_to_markdown(cell).trim());
            out.push_str(" |");
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

pub fn runs_to_markdown(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        let mut text = run.text.clone();
        if run.style.code {
            text = format!("`{}`", text);
        }
        if run.style.math {
            text = format!("${}$", text);
        }
        if run.style.bold {
            text = format!("**{}**", text);
        }
        if run.style.italic {
            text = format!("*{}*", text);
        }
        if run.style.strike {
            text = format!("~~{}~~", text);
        }
        if run.style.sup {
            text = format!("^{}^", text);
        }
        if run.style.sub {
            text = format!("~{}~", text);
        }
        out.push_str(&text);
    }
    out
}

pub fn runs_plain_text(runs: &[Run]) -> String {
    runs.iter()
        .map(|r| r.text.as_str())
        .collect::<Vec<_>>()
        .join("")
}

pub fn escape_rtf_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\n' => out.push_str("\\line "),
            c if (c as u32) < 128 => out.push(c),
            c => out.push_str(&format!("\\u{}{}", c as u32 as i32, "?")),
        }
    }
    out
}

pub fn find_matches(text: &str, query: &str, case_sensitive: bool, whole_word: bool) -> Vec<usize> {
    if query.is_empty() {
        return Vec::new();
    }
    let haystack: String = if case_sensitive {
        text.to_string()
    } else {
        text.to_lowercase()
    };
    let needle: String = if case_sensitive {
        query.to_string()
    } else {
        query.to_lowercase()
    };
    let mut matches = Vec::new();
    let mut from = 0;
    while matches.len() < 5000 {
        let Some(index) = haystack[from..].find(&needle) else {
            break;
        };
        let pos = from + index;
        let ok = !whole_word || {
            let before = haystack[..pos].chars().last();
            let after = haystack[pos + needle.len()..].chars().next();
            let word =
                |c: Option<char>| c.map(|c| c.is_alphanumeric() || c == '_').unwrap_or(false);
            !word(before) && !word(after)
        };
        if ok {
            matches.push(pos);
        }
        from = pos + needle.len().max(1);
        if !haystack.is_char_boundary(from) {
            from += 1;
            while from < haystack.len() && !haystack.is_char_boundary(from) {
                from += 1;
            }
        }
    }
    let _unused: HashSet<u8> = HashSet::new();
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_stats_follow_cjk_rule() {
        let (words, chars) = word_stats("中文 abc def");
        assert_eq!(words, 4);
        assert_eq!(chars, 8);
    }

    #[test]
    fn plain_text_matches_atom_and_mermaid_rules() {
        let doc = parse(
            "before $x^2$ **bold**\n\n```mermaid\ngraph LR\nA --> B\n```\n\n$$\ny=1\n$$\n\nafter\n",
        );
        let plain = document_plain(&doc);
        assert!(plain.contains("before"));
        assert!(plain.contains("bold"));
        assert!(plain.contains("after"));
        assert!(plain.contains("graph LR"));
        assert!(plain.contains("A --> B"));
        assert!(!plain.contains("x^2"));
        assert!(!plain.contains("y=1"));
    }

    #[test]
    fn find_matches_allows_case_and_whole_word() {
        let matches = find_matches("abc ABC abc", "abc", false, false);
        assert_eq!(matches.len(), 3);
        let whole = find_matches("cat catalog cat", "cat", false, true);
        assert_eq!(whole.len(), 2);
        let case = find_matches("abc ABC", "abc", true, false);
        assert_eq!(case.len(), 1);
    }

    #[test]
    fn table_source_roundtrip_keeps_alignment_and_rows() {
        let doc = parse("| A | B |\n| --- | :---: |\n| 1 | 2 |\n");
        let BlockKind::Table(table) = &doc.blocks[0].kind else {
            panic!("expected table");
        };
        let rebuilt = rebuild_table_source(table);
        let reparsed = parse(&rebuilt);
        let BlockKind::Table(table2) = &reparsed.blocks[0].kind else {
            panic!("expected table");
        };
        assert_eq!(table2.header.len(), 2);
        assert_eq!(table2.rows.len(), 1);
        assert_eq!(table2.aligns[1], Align::Center);
    }
}

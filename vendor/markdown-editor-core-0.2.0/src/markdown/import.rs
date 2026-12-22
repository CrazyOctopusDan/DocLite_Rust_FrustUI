//! Import: CommonMark events from `pulldown-cmark` into a document.

use super::{flag_bit, flag_tag, html_flag, is_break, options};
use crate::doc::{
    Block, Cell, ColumnAlign, Container, Document, Flag, Leaf, Link, ListInfo, OBJ, SOFT, Style,
    TextAlign, next_id,
};
use crate::features::Features;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, LinkType, Parser, Tag};
use std::sync::Arc;

enum Ctx {
    Paragraph,
    Heading,
    Quote,
    List,
    Item,
    Code,
    Html,
    Emphasis,
    Strong,
    Strike,
    Superscript,
    Subscript,
    Link,
    Image,
    Table,
    TableCell,
    Other,
}

/// The table being read.
struct TableState {
    id: u64,
    aligns: Vec<ColumnAlign>,
    row: u64,
    header: bool,
    column: usize,
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    current: Option<Block>,
    stack: Vec<Ctx>,
    containers: Vec<Container>,
    lists: Vec<(ListInfo, usize)>,
    starts: Vec<usize>,
    bold: u32,
    italic: u32,
    strike: u32,
    superscript: u32,
    subscript: u32,
    pending_align: Option<TextAlign>,
    pending_scale: Option<f32>,
    /// Formatting from inline HTML tags: (flag, start index in the block).
    html_open: Vec<(Flag, usize)>,
    /// Per character of the current block: flags provided by HTML tags.
    html_bits: Vec<u8>,
    /// Open links: (target, start index).
    links: Vec<(Arc<Link>, usize)>,
    /// Open image: (target, start index).
    image: Option<(Arc<Link>, usize)>,
    table: Option<TableState>,
    features: Features,
    /// Inside `<x-math>…</x-math>` produced by `preprocess_math`.
    math_open: bool,
}

impl Builder {
    fn html_has(&self, flag: Flag) -> bool {
        self.html_open.iter().any(|(open, _)| *open == flag)
    }

    fn style(&self, code: bool) -> Style {
        Style {
            bold: self.bold > 0 || self.html_has(Flag::Bold),
            italic: self.italic > 0 || self.html_has(Flag::Italic),
            strike: self.strike > 0 || self.html_has(Flag::Strike),
            superscript: self.superscript > 0 || self.html_has(Flag::Superscript),
            subscript: self.subscript > 0 || self.html_has(Flag::Subscript),
            code,
            link: self.links.last().map(|(link, _)| link.clone()),
            image: self.image.as_ref().map(|(link, _)| link.clone()),
            html: false,
            math: false,
        }
    }

    fn len(&self) -> usize {
        self.current.as_ref().map(Block::len).unwrap_or(0)
    }

    /// A fresh block that also receives pending `<!-- align:x -->` /
    /// `<!-- scale:n -->` markers.
    fn new_block(&mut self, leaf: Leaf) -> Block {
        let mut block = Block::new(self.containers.clone(), leaf);
        let pending = self.pending_align.take();
        if let Some(align) = pending {
            block.align = align;
            block.align_explicit = true;
        }
        if let Some(scale) = self.pending_scale.take() {
            block.scale = scale;
        }
        block
    }

    /// The leaf block receiving inline content. Tight list items have no
    /// paragraph events, so a paragraph is created implicitly.
    fn ensure(&mut self) -> &mut Block {
        if self.current.is_none() {
            let block = self.new_block(Leaf::Paragraph);
            self.current = Some(block);
            self.html_bits.clear();
        }
        self.current.as_mut().expect("current block")
    }

    fn push_styled(&mut self, text: &str, style: Style) {
        let bits = self
            .html_open
            .iter()
            .fold(0u8, |bits, (flag, _)| bits | flag_bit(*flag));
        let block = self.ensure();
        let mut count = 0;
        for c in text.chars() {
            block.push(c, style.clone());
            count += 1;
        }
        self.html_bits.extend(std::iter::repeat(bits).take(count));
    }

    fn push_text(&mut self, text: &str, code: bool) {
        if self.math_open {
            if let Some(tex) = decode_hex(text) {
                let mut source = String::with_capacity(tex.len() + 2);
                source.push('$');
                source.push_str(&tex);
                source.push('$');
                let style = Style {
                    math: true,
                    ..Style::default()
                };
                let count = source.chars().count();
                let block = self.ensure();
                for c in source.chars() {
                    block.push(c, style.clone());
                }
                self.html_bits.extend(std::iter::repeat(0).take(count));
            }
            return;
        }
        if let Some(block) = self.current.as_mut() {
            if block.leaf.is_raw() {
                for c in text.chars() {
                    if c != '\r' {
                        block.push(c, Style::default());
                    }
                }
                return;
            }
        }
        let style = self.style(code);
        if self.image.is_some() {
            let text: String = text
                .chars()
                .map(|c| if is_break(c) { ' ' } else { c })
                .collect();
            self.push_styled(&text, style);
        } else {
            let text: String = text
                .chars()
                .map(|c| if c == '\n' { SOFT } else { c })
                .collect();
            self.push_styled(&text, style);
        }
    }

    fn push_break(&mut self, c: char) {
        if self.image.is_some() {
            self.push_styled(" ", self.style(false));
        } else {
            let style = self.style(false);
            self.push_styled(&c.to_string(), style);
        }
    }

    /// `[ ]` / `[x]` at the start of a list item.
    fn task(&mut self, checked: bool) {
        let Some(depth) = self
            .containers
            .iter()
            .rposition(|c| matches!(c, Container::Item { .. }))
        else {
            return;
        };
        if let Container::Item { task, .. } = &mut self.containers[depth] {
            *task = Some(checked);
        }
        if let Some(block) = self.current.as_mut() {
            if let Some(Container::Item { task, .. }) = block.containers.get_mut(depth) {
                *task = Some(checked);
            }
        }
    }

    fn inline_html(&mut self, tag: &str) {
        if self.image.is_some() {
            return;
        }
        if tag.trim() == "<x-math>" {
            self.ensure();
            self.math_open = true;
            return;
        }
        if tag.trim() == "</x-math>" {
            self.math_open = false;
            return;
        }
        // Without strikethrough, `<del>` stays raw HTML.
        let flag =
            html_flag(tag).filter(|(flag, _)| *flag != Flag::Strike || self.features.strikethrough);
        match flag {
            Some((flag, false)) => {
                let start = self.len();
                self.ensure();
                self.html_open.push((flag, start));
            }
            Some((flag, true)) if self.html_has(flag) => {
                if let Some(index) = self.html_open.iter().rposition(|(open, _)| *open == flag) {
                    self.html_open.remove(index);
                }
            }
            _ => {
                let raw: String = tag
                    .chars()
                    .map(|c| if c == '\n' { SOFT } else { c })
                    .collect();
                let style = Style {
                    html: true,
                    link: self.links.last().map(|(link, _)| link.clone()),
                    ..Style::default()
                };
                self.push_styled(&raw, style);
            }
        }
    }

    fn flush(&mut self) {
        let Some(mut block) = self.current.take() else {
            return;
        };

        // `<!-- align:center -->` / `<!-- scale:120 -->` mark the next block
        // (DocLite 0.47+ serialisation).
        if block.leaf == Leaf::Html {
            if let Some((align, scale)) = block_markers(&block.text()) {
                if let Some(align) = align {
                    self.pending_align = Some(align);
                }
                if let Some(scale) = scale {
                    self.pending_scale = Some(scale);
                }
                self.html_bits.clear();
                return;
            }
        }

        // Unmatched formatting tags become raw HTML again.
        for (flag, start) in std::mem::take(&mut self.html_open).into_iter().rev() {
            let bit = flag_bit(flag);
            for j in start..block.len() {
                if self.html_bits.get(j).is_some_and(|bits| bits & bit != 0) {
                    self.html_bits[j] &= !bit;
                    block.styles[j].set(flag, false);
                }
            }
            let tag = flag_tag(flag, false);
            let count = tag.chars().count();
            let raw = Style {
                html: true,
                ..Style::default()
            };
            block.chars.splice(start..start, tag.chars());
            block
                .styles
                .splice(start..start, std::iter::repeat(raw).take(count));
            self.html_bits
                .splice(start..start, std::iter::repeat(0).take(count));
        }
        self.html_bits.clear();

        match block.leaf {
            Leaf::Code => {
                if block.chars.last() == Some(&'\n') {
                    block.chars.pop();
                    block.styles.pop();
                }
            }
            Leaf::Html => {
                while block.chars.last() == Some(&'\n') {
                    block.chars.pop();
                    block.styles.pop();
                }
            }
            _ => {}
        }
        self.blocks.push(block);
    }

    fn begin(&mut self, leaf: Leaf) {
        self.flush();
        let block = self.new_block(leaf);
        self.current = Some(block);
        self.html_bits.clear();
    }

    fn start(&mut self, tag: Tag<'_>) {
        if self.image.is_some() {
            // Inside an image description only the text matters.
            self.stack.push(Ctx::Other);
            return;
        }
        match tag {
            Tag::Paragraph => {
                if matches!(self.containers.last(), Some(Container::Item { .. })) {
                    if let Some((list, _)) = self.lists.last_mut() {
                        list.tight = false;
                    }
                }
                self.begin(Leaf::Paragraph);
                self.stack.push(Ctx::Paragraph);
            }
            Tag::Heading { level, .. } => {
                let level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                self.begin(Leaf::Heading(level));
                self.stack.push(Ctx::Heading);
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.containers.push(Container::quote());
                self.starts.push(self.blocks.len());
                self.stack.push(Ctx::Quote);
            }
            Tag::CodeBlock(kind) => {
                self.begin(Leaf::Code);
                if let CodeBlockKind::Fenced(info) = kind {
                    let info = info.trim();
                    if !info.is_empty() {
                        if let Some(block) = self.current.as_mut() {
                            block.info = Some(Arc::from(info));
                        }
                    }
                }
                // Rendered formulas and Mermaid diagrams default to centred
                // unless the Markdown carried an explicit alignment marker.
                if let Some(block) = self.current.as_mut() {
                    if block.is_render_only_block() && !block.align_explicit {
                        block.align = TextAlign::Center;
                    }
                }
                self.stack.push(Ctx::Code);
            }
            Tag::HtmlBlock => {
                self.begin(Leaf::Html);
                self.stack.push(Ctx::Html);
            }
            Tag::List(start) => {
                self.flush();
                let list = ListInfo::new(start.is_some(), start.unwrap_or(1));
                self.lists.push((list, self.blocks.len()));
                self.stack.push(Ctx::List);
            }
            Tag::Item => {
                self.flush();
                let list = self
                    .lists
                    .last()
                    .map(|(list, _)| *list)
                    .unwrap_or(ListInfo::new(false, 1));
                self.containers.push(Container::item(list));
                self.starts.push(self.blocks.len());
                self.stack.push(Ctx::Item);
            }
            Tag::Emphasis => {
                self.italic += 1;
                self.stack.push(Ctx::Emphasis);
            }
            Tag::Strong => {
                self.bold += 1;
                self.stack.push(Ctx::Strong);
            }
            Tag::Strikethrough => {
                self.strike += 1;
                self.stack.push(Ctx::Strike);
            }
            Tag::Superscript => {
                self.superscript += 1;
                self.stack.push(Ctx::Superscript);
            }
            Tag::Subscript => {
                self.subscript += 1;
                self.stack.push(Ctx::Subscript);
            }
            Tag::Link {
                link_type,
                dest_url,
                title,
                ..
            } => {
                let url = if link_type == LinkType::Email {
                    format!("mailto:{dest_url}")
                } else {
                    dest_url.to_string()
                };
                let start = self.len();
                self.ensure();
                self.links
                    .push((Link::new(url, Some(title.to_string())), start));
                self.stack.push(Ctx::Link);
            }
            Tag::Table(aligns) => {
                self.flush();
                self.table = Some(TableState {
                    id: next_id(),
                    aligns: aligns
                        .iter()
                        .map(|align| match align {
                            Alignment::None => ColumnAlign::None,
                            Alignment::Left => ColumnAlign::Left,
                            Alignment::Center => ColumnAlign::Center,
                            Alignment::Right => ColumnAlign::Right,
                        })
                        .collect(),
                    row: 0,
                    header: false,
                    column: 0,
                });
                self.stack.push(Ctx::Table);
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = self.table.as_mut() {
                    table.row = next_id();
                    table.header = matches!(tag, Tag::TableHead);
                    table.column = 0;
                }
                self.stack.push(Ctx::Other);
            }
            Tag::TableCell => {
                let cell = self.table.as_mut().map(|table| {
                    let align = table.aligns.get(table.column).copied().unwrap_or_default();
                    table.column += 1;
                    Cell {
                        table: table.id,
                        row: table.row,
                        header: table.header,
                        align,
                    }
                });
                self.begin(cell.map(Leaf::Cell).unwrap_or(Leaf::Paragraph));
                self.stack.push(Ctx::TableCell);
            }
            Tag::Image {
                dest_url, title, ..
            } => {
                let start = self.len();
                self.ensure();
                self.image = Some((
                    Link::new(dest_url.to_string(), Some(title.to_string())),
                    start,
                ));
                self.stack.push(Ctx::Image);
            }
            _ => self.stack.push(Ctx::Other),
        }
    }

    fn end(&mut self) {
        match self.stack.pop() {
            Some(Ctx::Paragraph) | Some(Ctx::Heading) | Some(Ctx::Code) | Some(Ctx::Html)
            | Some(Ctx::TableCell) => self.flush(),
            Some(Ctx::Table) => {
                self.flush();
                self.table = None;
            }
            Some(Ctx::Quote) | Some(Ctx::Item) => {
                self.flush();
                let start = self.starts.pop().unwrap_or(0);
                if self.blocks.len() == start {
                    // Empty block quote / empty list item.
                    self.blocks
                        .push(Block::new(self.containers.clone(), Leaf::Paragraph));
                }
                self.containers.pop();
            }
            Some(Ctx::List) => {
                self.flush();
                if let Some((list, first)) = self.lists.pop() {
                    if !list.tight {
                        for block in &mut self.blocks[first..] {
                            for container in &mut block.containers {
                                if let Container::Item { list: info, .. } = container {
                                    if info.id == list.id {
                                        info.tight = false;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Some(Ctx::Emphasis) => self.italic = self.italic.saturating_sub(1),
            Some(Ctx::Strong) => self.bold = self.bold.saturating_sub(1),
            Some(Ctx::Strike) => self.strike = self.strike.saturating_sub(1),
            Some(Ctx::Superscript) => self.superscript = self.superscript.saturating_sub(1),
            Some(Ctx::Subscript) => self.subscript = self.subscript.saturating_sub(1),
            Some(Ctx::Link) => {
                if let Some((link, start)) = self.links.last().cloned() {
                    if self.len() == start {
                        // Empty link text keeps a placeholder.
                        let style = self.style(false);
                        self.push_styled(
                            &OBJ.to_string(),
                            Style {
                                link: Some(link),
                                ..style
                            },
                        );
                    }
                }
                self.links.pop();
            }
            Some(Ctx::Image) => {
                if let Some((_, start)) = self.image.clone() {
                    if self.len() == start {
                        let style = self.style(false);
                        self.push_styled(&OBJ.to_string(), style);
                    }
                }
                self.image = None;
            }
            Some(Ctx::Other) | None => {}
        }
    }
}

/// Recognises the `<!-- scale:120 -->` block marker (percent, 50–250).
fn scale_marker(line: &str) -> Option<f32> {
    let text = line.trim();
    let inner = text.strip_prefix("<!--")?.strip_suffix("-->")?;
    let lower = inner.trim().to_ascii_lowercase();
    let value = lower.strip_prefix("scale")?.trim_start().strip_prefix(':')?.trim();
    let value = value.strip_suffix('%').unwrap_or(value).trim();
    let pct: f32 = value.parse().ok()?;
    (50.0..=250.0).contains(&pct).then(|| pct / 100.0)
}

/// Parses one or more DocLite block metadata markers in an HTML block.
fn block_markers(text: &str) -> Option<(Option<TextAlign>, Option<f32>)> {
    let mut align = None;
    let mut scale = None;
    let mut seen = false;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(value) = align_marker(line) {
            align = Some(value);
            seen = true;
        } else if let Some(value) = scale_marker(line) {
            scale = Some(value);
            seen = true;
        } else {
            return None;
        }
    }
    seen.then_some((align, scale))
}

/// Recognises the `<!-- align:center -->` block marker used by DocLite 0.47.
fn align_marker(text: &str) -> Option<TextAlign> {
    let text = text.trim();
    if text.lines().count() > 1 {
        return None;
    }
    let inner = text.strip_prefix("<!--")?.strip_suffix("-->")?;
    let lower = inner.trim().to_ascii_lowercase();
    let rest = lower.strip_prefix("align")?.trim_start();
    let value = rest.strip_prefix(':')?.trim();
    match value {
        "left" => Some(TextAlign::Left),
        "center" => Some(TextAlign::Center),
        "right" => Some(TextAlign::Right),
        "justify" => Some(TextAlign::Justify),
        _ => None,
    }
}

fn hex_encode(text: &str) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(text.len() * 2);
    for b in text.as_bytes() {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 15) as usize] as char);
    }
    out
}

fn decode_hex(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
        i += 2;
    }
    String::from_utf8(out).ok()
}

/// Rewrites `$...$` inline math into `<x-math>hex</x-math>` and
/// `$$ … $$` display blocks into a `math display` fenced block, so that
/// pulldown-cmark does not interpret `^`, `_`, `~` or `*` inside formulas.
fn preprocess_math(source: &str) -> String {
    let mut out = String::with_capacity(source.len() + 16);
    let mut fence: Option<(u8, usize)> = None;
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let content = line.trim_end_matches(['\r', '\n']);
        let trimmed = content.trim_start();
        if let Some((ch, n)) = fence {
            out.push_str(line);
            let run = trimmed.bytes().take_while(|b| *b == ch).count();
            if run >= n && trimmed[run..].trim().is_empty() {
                fence = None;
            }
            i += 1;
            continue;
        }
        let bytes = trimmed.as_bytes();
        let first = bytes.first().copied();
        if matches!(first, Some(b'`') | Some(b'~')) {
            let ch = first.unwrap();
            let run = bytes.iter().take_while(|b| **b == ch).count();
            if run >= 3 {
                fence = Some((ch, run));
                out.push_str(line);
                i += 1;
                continue;
            }
        }
        if trimmed == "$$" {
            let mut j = i + 1;
            let mut body = String::new();
            let mut found = false;
            while j < lines.len() {
                let inner = lines[j].trim_end_matches(['\r', '\n']);
                if inner.trim() == "$$" {
                    found = true;
                    break;
                }
                body.push_str(lines[j]);
                j += 1;
            }
            if found {
                out.push_str("```math display\n");
                out.push_str(&body);
                if !body.is_empty() && !body.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str("```\n");
                i = j + 1;
                continue;
            }
        }
        // Single-line display math: `$$ … $$`.
        if trimmed.starts_with("$$")
            && trimmed.len() > 4
            && trimmed.ends_with("$$")
            && !trimmed[2..].starts_with('$')
        {
            let inner = trimmed[2..trimmed.len() - 2].trim();
            if !inner.is_empty() {
                out.push_str("```math display\n");
                out.push_str(inner);
                out.push_str("\n```\n");
                i += 1;
                continue;
            }
        }
        rewrite_inline_math(line, &mut out);
        i += 1;
    }
    out
}

fn rewrite_inline_math(line: &str, out: &mut String) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        let b = bytes[i];
        if b == b'\\' && i + 1 < len {
            out.push('\\');
            i += 1;
            let ch = line[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if b == b'`' {
            let run = bytes[i..].iter().take_while(|x| **x == b'`').count();
            let mut j = i + run;
            let mut close = None;
            while j < len {
                if bytes[j] == b'`' {
                    let r = bytes[j..].iter().take_while(|x| **x == b'`').count();
                    if r == run {
                        close = Some(j + r);
                        break;
                    }
                    j += r;
                } else {
                    let ch = line[j..].chars().next().unwrap();
                    j += ch.len_utf8();
                }
            }
            let end = close.unwrap_or(i + run);
            out.push_str(&line[i..end]);
            i = end;
            continue;
        }
        if b == b'$' {
            if i + 1 < len && bytes[i + 1] == b'$' {
                out.push_str("$$");
                i += 2;
                continue;
            }
            let next = line[i + 1..].chars().next();
            if next.is_some_and(|c| !c.is_whitespace()) {
                let mut j = i + 1;
                let mut close = None;
                while j < len {
                    let c = bytes[j];
                    if c == b'\\' && j + 1 < len {
                        let ch = line[j + 1..].chars().next().unwrap();
                        j += 1 + ch.len_utf8();
                        continue;
                    }
                    if c == b'$' {
                        let prev = line[..j].chars().next_back().unwrap_or(' ');
                        if !prev.is_whitespace() {
                            close = Some(j);
                        }
                        break;
                    }
                    let ch = line[j..].chars().next().unwrap();
                    j += ch.len_utf8();
                }
                if let Some(j) = close {
                    let tex = &line[i + 1..j];
                    out.push_str("<x-math>");
                    out.push_str(&hex_encode(tex));
                    out.push_str("</x-math>");
                    i = j + 1;
                    continue;
                }
            }
            out.push('$');
            i += 1;
            continue;
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
}

/// Rewrites DocLite script syntax (`x^2^`, `H~2~O`) into inline HTML so that
/// intraword scripts work even where pulldown-cmark's CommonMark delimiter
/// rules would refuse to open a script run (e.g. directly after a letter).
fn preprocess_scripts(source: &str) -> String {
    let mut out = String::with_capacity(source.len() + 16);
    let mut fence: Option<(u8, usize)> = None;

    for line in source.split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        let trimmed = content.trim_start();
        if let Some((ch, n)) = fence {
            out.push_str(line);
            let run = trimmed.bytes().take_while(|b| *b == ch).count();
            if run >= n && trimmed[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        let bytes = trimmed.as_bytes();
        let first = bytes.first().copied();
        if matches!(first, Some(b'`') | Some(b'~')) {
            let ch = first.unwrap();
            let run = bytes.iter().take_while(|b| **b == ch).count();
            if run >= 3 {
                fence = Some((ch, run));
                out.push_str(line);
                continue;
            }
        }
        rewrite_inline_scripts(line, &mut out);
    }
    out
}

fn rewrite_inline_scripts(line: &str, out: &mut String) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        let b = bytes[i];
        if b == b'\\' && i + 1 < len {
            out.push('\\');
            i += 1;
            let ch = line[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if b == b'`' {
            let run = bytes[i..].iter().take_while(|x| **x == b'`').count();
            let mut j = i + run;
            let mut close = None;
            while j < len {
                if bytes[j] == b'`' {
                    let r = bytes[j..].iter().take_while(|x| **x == b'`').count();
                    if r == run {
                        close = Some(j + r);
                        break;
                    }
                    j += r;
                } else {
                    let ch = line[j..].chars().next().unwrap();
                    j += ch.len_utf8();
                }
            }
            let end = close.unwrap_or(i + run);
            out.push_str(&line[i..end]);
            i = end;
            continue;
        }
        if b == b'^' || b == b'~' {
            if i + 1 < len && bytes[i + 1] == b {
                out.push(b as char);
                out.push(b as char);
                i += 2;
                continue;
            }
            let mut j = i + 1;
            let mut close = None;
            while j < len {
                let c = bytes[j];
                if c == b'\\' && j + 1 < len {
                    j += 1;
                    let ch = line[j..].chars().next().unwrap();
                    j += ch.len_utf8();
                    continue;
                }
                if c == b'^' || c == b'~' {
                    if c == b {
                        if b == b'~' && j + 1 < len && bytes[j + 1] == b'~' {
                            j += 2;
                            continue;
                        }
                        close = Some(j);
                        break;
                    }
                }
                let ch = line[j..].chars().next().unwrap();
                j += ch.len_utf8();
            }
            if let Some(j) = close {
                let content = &line[i + 1..j];
                if !content.trim().is_empty() {
                    let tag = if b == b'^' { "sup" } else { "sub" };
                    out.push('<');
                    out.push_str(tag);
                    out.push('>');
                    out.push_str(content);
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                    i = j + 1;
                    continue;
                }
            }
            out.push(b as char);
            i += 1;
            continue;
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
}

/// Parses CommonMark with all GFM extensions (strikethrough, task lists,
/// tables).
pub fn parse(source: &str) -> Document {
    parse_with(source, Features::ALL)
}

/// Parses CommonMark with the GFM extensions enabled in `features`.
pub fn parse_with(source: &str, features: Features) -> Document {
    let mut builder = Builder {
        features,
        ..Builder::default()
    };

    let source = preprocess_math(source);
    let source = preprocess_scripts(&source);
    for event in Parser::new_ext(&source, options(features)) {
        match event {
            Event::Start(tag) => builder.start(tag),
            Event::End(_) => builder.end(),
            Event::Text(text) => builder.push_text(&text, false),
            Event::Code(text) => {
                if builder.image.is_some() {
                    builder.push_text(&text, false);
                } else {
                    builder.push_text(&text, true);
                }
            }
            Event::Html(text) => {
                if !matches!(builder.current.as_ref().map(|b| b.leaf), Some(Leaf::Html)) {
                    builder.begin(Leaf::Html);
                }
                builder.push_text(&text, false);
            }
            Event::InlineHtml(text) => builder.inline_html(&text),
            Event::SoftBreak => builder.push_break(SOFT),
            Event::HardBreak => builder.push_break('\n'),
            Event::TaskListMarker(checked) => builder.task(checked),
            Event::Rule => {
                builder.flush();
                builder.pending_align = None;
                builder.pending_scale = None;
                builder
                    .blocks
                    .push(Block::new(builder.containers.clone(), Leaf::Rule));
            }
            _ => {}
        }
    }

    builder.flush();

    if builder.blocks.is_empty() {
        builder.blocks.push(Block::new(Vec::new(), Leaf::Paragraph));
    }

    Document {
        blocks: builder.blocks,
    }
}

//! A small, dependency-free HTML → Markdown converter for the clipboard's
//! `HTML Format` payload (the 0.47 "保留格式 / Keep formatting" paste mode).
//!
//! It covers what web pages and Word put on the clipboard in practice:
//! paragraphs, line breaks, headings, bold / italic / strikethrough, inline
//! code and `<pre>` blocks, links, images, bullet and numbered lists, block
//! quotes, horizontal rules and simple tables. Unknown tags are ignored and
//! their text is kept.

pub fn html_to_markdown(html: &str) -> String {
    let mut c = Conv::new();
    c.run(html);
    c.finish()
}

struct ListState {
    ordered: bool,
    next: u64,
}

struct Conv {
    out: String,
    cur: String,
    li_prefix: Option<String>,
    heading: Option<u8>,
    quote: u32,
    bold: u32,
    italic: u32,
    strike: u32,
    code: u32,
    open_bold: bool,
    open_italic: bool,
    open_strike: bool,
    span_marks: Vec<(bool, bool)>,
    link: Option<String>,
    link_buf: String,
    pre_depth: u32,
    pre_buf: String,
    pre_lang: Option<String>,
    skip_depth: u32,
    skip_tag: String,
    lists: Vec<ListState>,
    table_rows: Vec<Vec<String>>,
    table_row: Vec<String>,
    capture_cell: bool,
}

impl Conv {
    fn new() -> Self {
        Self {
            out: String::new(),
            cur: String::new(),
            li_prefix: None,
            heading: None,
            quote: 0,
            bold: 0,
            italic: 0,
            strike: 0,
            code: 0,
            open_bold: false,
            open_italic: false,
            open_strike: false,
            span_marks: Vec::new(),
            link: None,
            link_buf: String::new(),
            pre_depth: 0,
            pre_buf: String::new(),
            pre_lang: None,
            skip_depth: 0,
            skip_tag: String::new(),
            lists: Vec::new(),
            table_rows: Vec::new(),
            table_row: Vec::new(),
            capture_cell: false,
        }
    }

    fn finish(mut self) -> String {
        self.flush_inline();
        // Collapse runs of blank lines to one and end with a single newline.
        let mut out = String::with_capacity(self.out.len());
        let mut newlines = 0;
        for ch in self.out.chars() {
            if ch == '\n' {
                newlines += 1;
                if newlines > 2 {
                    continue;
                }
            } else {
                newlines = 0;
            }
            out.push(ch);
        }
        let trimmed = out.trim();
        if trimmed.is_empty() {
            String::new()
        } else {
            format!("{trimmed}\n")
        }
    }

    fn run(&mut self, html: &str) {
        let bytes = html.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'<' {
                if html[i..].starts_with("<!--") {
                    if let Some(end) = html[i + 4..].find("-->") {
                        i += 4 + end + 3;
                        continue;
                    }
                    break;
                }
                if let Some(rel) = html[i..].find('>') {
                    let tag = html[i + 1..i + rel].to_string();
                    i += rel + 1;
                    self.tag(&tag);
                    continue;
                }
                break;
            }
            let start = i;
            while i < bytes.len() && bytes[i] != b'<' {
                i += 1;
            }
            let text = html[start..i].to_string();
            self.text(&text);
        }
    }

    // ---- tags ----------------------------------------------------------

    fn tag(&mut self, raw: &str) {
        let mut s = raw.trim();
        if s.is_empty() || s.starts_with('!') || s.starts_with('?') {
            return;
        }
        let closing = s.starts_with('/');
        if closing {
            s = s[1..].trim_start();
        }
        let self_closing = s.ends_with('/');
        if self_closing {
            s = s[..s.len() - 1].trim_end();
        }
        let name_end = s
            .find(|c: char| c.is_whitespace())
            .unwrap_or(s.len());
        let name = s[..name_end].to_ascii_lowercase();
        let attrs = s[name_end..].trim();

        if self.skip_depth > 0 {
            if closing && name == self.skip_tag {
                self.skip_depth -= 1;
            } else if !closing && (name == "script" || name == "style" || name == "head") {
                self.skip_depth += 1;
            }
            return;
        }
        if !closing && (name == "script" || name == "style" || name == "head") {
            self.skip_depth = 1;
            self.skip_tag = name;
            return;
        }

        match name.as_str() {
            "b" | "strong" => self.inc(Decr::Bold, closing),
            "i" | "em" => self.inc(Decr::Italic, closing),
            "s" | "strike" | "del" => self.inc(Decr::Strike, closing),
            "span" | "font" => {
                if closing {
                    if let Some((b, i)) = self.span_marks.pop() {
                        if b {
                            self.bold = self.bold.saturating_sub(1);
                        }
                        if i {
                            self.italic = self.italic.saturating_sub(1);
                        }
                    }
                } else if !self_closing {
                    let style = attr(attrs, "style").unwrap_or_default().to_ascii_lowercase();
                    let b = style.contains("font-weight")
                        && (style.contains("bold")
                            || style.contains("600")
                            || style.contains("700")
                            || style.contains("800")
                            || style.contains("900"));
                    let it = (style.contains("font-style") && style.contains("italic"))
                        || style.contains("oblique");
                    self.span_marks.push((b, it));
                    if b {
                        self.bold += 1;
                    }
                    if it {
                        self.italic += 1;
                    }
                }
            }
            "code" => {
                if self.pre_depth > 0 {
                    // `<pre><code class="language-x">`: the language lives
                    // on the inner `<code>` element.
                    if !closing && !self_closing && self.pre_lang.is_none() {
                        self.pre_lang = attr(attrs, "class").and_then(|c| {
                            c.split_whitespace()
                                .find_map(|w| w.strip_prefix("language-").map(str::to_string))
                        });
                    }
                } else if closing {
                    self.code = self.code.saturating_sub(1);
                } else if !self_closing {
                    self.code += 1;
                }
            }
            "pre" => {
                if closing {
                    self.pre_depth = self.pre_depth.saturating_sub(1);
                    if self.pre_depth == 0 {
                        let lang = self.pre_lang.take().unwrap_or_default();
                        let body = self.pre_buf.trim_end_matches(['\n', '\r']);
                        self.out.push_str(&format!("```{lang}\n{body}\n```\n\n"));
                        self.pre_buf.clear();
                    }
                } else if !self_closing {
                    self.flush_inline();
                    self.pre_depth += 1;
                    self.pre_buf.clear();
                    self.pre_lang = attr(attrs, "class").and_then(|c| {
                        c.split_whitespace()
                            .find_map(|w| w.strip_prefix("language-").map(str::to_string))
                    });
                }
            }
            "a" => {
                if closing {
                    if let Some(url) = self.link.take() {
                        let text = normalize_space(&self.link_buf);
                        self.link_buf.clear();
                        if !url.is_empty() && !text.is_empty() {
                            self.append_inline(&format!("[{text}]({url})"));
                        } else if !text.is_empty() {
                            self.append_inline(&text);
                        }
                    }
                } else if !self_closing {
                    let href = attr(attrs, "href").unwrap_or_default().trim().to_string();
                    self.link = Some(href);
                    self.link_buf.clear();
                }
            }
            "img" => {
                let src = attr(attrs, "src").unwrap_or_default();
                let alt = attr(attrs, "alt").unwrap_or_default();
                if !src.is_empty() {
                    self.append_inline(&format!("![{}]({})", normalize_space(&alt), src.trim()));
                }
            }
            "br" => {
                if self.capture_cell {
                    self.cur.push(' ');
                } else {
                    self.cur.push_str("  \n");
                }
            }
            "hr" => {
                self.flush_inline();
                self.out.push_str("---\n\n");
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if closing {
                    self.flush_inline();
                    self.heading = None;
                } else if !self_closing {
                    self.flush_inline();
                    self.heading = name[1..].parse::<u8>().ok();
                }
            }
            "blockquote" => {
                if closing {
                    self.flush_inline();
                    self.quote = self.quote.saturating_sub(1);
                } else if !self_closing {
                    self.flush_inline();
                    self.quote += 1;
                }
            }
            "ul" | "ol" => {
                if closing {
                    self.flush_inline();
                    self.lists.pop();
                } else if !self_closing {
                    self.flush_inline();
                    let next = if name == "ol" {
                        attr(attrs, "start")
                            .and_then(|v| v.trim().parse::<u64>().ok())
                            .unwrap_or(1)
                    } else {
                        1
                    };
                    self.lists.push(ListState {
                        ordered: name == "ol",
                        next,
                    });
                }
            }
            "li" => {
                if closing {
                    self.flush_inline();
                    self.li_prefix = None;
                } else if !self_closing {
                    self.flush_inline();
                    let depth = self.lists.len().max(1);
                    let indent = "  ".repeat(depth.saturating_sub(1));
                    let marker = match self.lists.last_mut() {
                        Some(list) if list.ordered => {
                            let n = list.next;
                            list.next += 1;
                            format!("{n}. ")
                        }
                        _ => "- ".to_string(),
                    };
                    self.li_prefix = Some(format!("{indent}{marker}"));
                }
            }
            "table" => {
                if closing {
                    self.flush_inline();
                    self.emit_table();
                } else if !self_closing {
                    self.flush_inline();
                    self.table_rows.clear();
                }
            }
            "tr" => {
                if closing {
                    let row = std::mem::take(&mut self.table_row);
                    if !row.is_empty() {
                        self.table_rows.push(row);
                    }
                } else if !self_closing {
                    self.table_row.clear();
                }
            }
            "td" | "th" => {
                if closing {
                    self.capture_cell = false;
                    let cell = normalize_space(&self.cur);
                    self.cur.clear();
                    self.table_row.push(cell);
                } else if !self_closing {
                    self.capture_cell = true;
                    self.cur.clear();
                }
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "aside"
            | "figure" | "figcaption" | "dl" | "dt" | "dd" => {
                if closing || !self_closing {
                    if self.capture_cell {
                        if !self.cur.is_empty() {
                            self.cur.push(' ');
                        }
                    } else {
                        self.flush_inline();
                    }
                }
            }
            _ => {}
        }
    }

    fn inc(&mut self, which: Decr, closing: bool) {
        let field = match which {
            Decr::Bold => &mut self.bold,
            Decr::Italic => &mut self.italic,
            Decr::Strike => &mut self.strike,
        };
        if closing {
            *field = field.saturating_sub(1);
        } else {
            *field += 1;
        }
    }

    fn emit_table(&mut self) {
        let rows = std::mem::take(&mut self.table_rows);
        let Some(header) = rows.first() else { return };
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return;
        }
        let line = |row: &Vec<String>| -> String {
            let mut s = String::new();
            for i in 0..cols {
                s.push_str("| ");
                s.push_str(row.get(i).map(String::as_str).unwrap_or(""));
                s.push(' ');
            }
            s.push('|');
            s
        };
        self.out.push_str(&line(header));
        self.out.push('\n');
        let mut sep = String::new();
        for _ in 0..cols {
            sep.push_str("| --- ");
        }
        sep.push('|');
        self.out.push_str(&sep);
        self.out.push('\n');
        for row in rows.iter().skip(1) {
            self.out.push_str(&line(row));
            self.out.push('\n');
        }
        self.out.push('\n');
    }

    // ---- text ----------------------------------------------------------

    fn text(&mut self, raw: &str) {
        if self.skip_depth > 0 {
            return;
        }
        if self.pre_depth > 0 {
            self.pre_buf.push_str(&decode_entities(raw));
            return;
        }
        let decoded = decode_entities(raw);
        // Collapse whitespace runs to a single space.
        let mut s = String::new();
        let mut ws = false;
        for ch in decoded.chars() {
            if ch.is_whitespace() {
                ws = true;
                continue;
            }
            if ws && !s.is_empty() {
                s.push(' ');
            }
            ws = false;
            s.push(ch);
        }
        if ws {
            s.push(' ');
        }
        if s.is_empty() {
            return;
        }
        if self.code > 0 {
            self.append_inline(&format!("`{}`", s.trim()));
            if s.ends_with(' ') {
                self.cur.push(' ');
            }
            return;
        }
        if self.link.is_some() {
            self.link_buf.push_str(&s);
            return;
        }
        self.sync_marks();
        self.append_inline(&s);
    }

    fn append_inline(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        let cur_ends_space = self
            .cur
            .chars()
            .last()
            .is_none_or(|c| c.is_whitespace());
        if cur_ends_space && s.starts_with(' ') {
            self.cur.push_str(&s[1..]);
        } else {
            self.cur.push_str(s);
        }
    }

    fn sync_marks(&mut self) {
        let want_bold = self.bold > 0 && self.pre_depth == 0;
        let want_italic = self.italic > 0 && self.pre_depth == 0;
        let want_strike = self.strike > 0 && self.pre_depth == 0;
        if self.open_strike && !want_strike {
            self.cur.push_str("~~");
            self.open_strike = false;
        }
        if self.open_italic && !want_italic {
            self.cur.push('*');
            self.open_italic = false;
        }
        if self.open_bold && !want_bold {
            self.cur.push_str("**");
            self.open_bold = false;
        }
        if want_bold && !self.open_bold {
            self.cur.push_str("**");
            self.open_bold = true;
        }
        if want_italic && !self.open_italic {
            self.cur.push('*');
            self.open_italic = true;
        }
        if want_strike && !self.open_strike {
            self.cur.push_str("~~");
            self.open_strike = true;
        }
    }

    fn flush_inline(&mut self) {
        if self.capture_cell {
            if !self.cur.is_empty() {
                self.cur.push(' ');
            }
            return;
        }
        if self.open_strike {
            self.cur.push_str("~~");
            self.open_strike = false;
        }
        if self.open_italic {
            self.cur.push('*');
            self.open_italic = false;
        }
        if self.open_bold {
            self.cur.push_str("**");
            self.open_bold = false;
        }
        let raw = std::mem::take(&mut self.cur);
        let text = raw.trim();
        if text.is_empty() {
            return;
        }
        let mut block = String::new();
        if let Some(prefix) = self.li_prefix.take() {
            let mut first = true;
            for line in text.lines() {
                if first {
                    block.push_str(&prefix);
                    first = false;
                } else {
                    block.push_str("  ");
                }
                block.push_str(line.trim_end());
                block.push('\n');
            }
        } else if let Some(level) = self.heading {
            block.push_str(&"#".repeat(level as usize));
            block.push(' ');
            block.push_str(&text.replace('\n', " "));
            block.push_str("\n\n");
        } else if self.quote > 0 {
            let q = "> ".repeat(self.quote as usize);
            for line in text.lines() {
                block.push_str(&q);
                block.push_str(line.trim_end());
                block.push('\n');
            }
            block.push('\n');
        } else {
            block.push_str(text);
            block.push_str("\n\n");
        }
        self.out.push_str(&block);
    }
}

enum Decr {
    Bold,
    Italic,
    Strike,
}
// (Decr is passed by value to Conv::inc.)

fn normalize_space(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && !bytes[i].is_ascii_alphanumeric() && bytes[i] != b'-' {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
            i += 1;
        }
        if start == i {
            break;
        }
        let key = &lower[start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let (val_start, val_end);
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            val_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            val_end = i;
            if i < bytes.len() {
                i += 1;
            }
        } else {
            val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            val_end = i;
        }
        if key == name {
            return Some(decode_entities(&attrs[val_start..val_end]));
        }
    }
    None
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let Some(semi) = after.find(';').filter(|&p| p <= 10) else {
            out.push('&');
            rest = after;
            continue;
        };
        let entity = &after[..semi];
        let decoded: Option<char> = match entity {
            "nbsp" | "ensp" | "emsp" | "thinsp" => Some(' '),
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "hellip" => Some('…'),
            "copy" => Some('©'),
            "reg" => Some('®'),
            "trade" => Some('™'),
            "times" => Some('×'),
            "divide" => Some('÷'),
            "middot" => Some('·'),
            "bull" => Some('•'),
            "ldquo" => Some('“'),
            "rdquo" => Some('”'),
            "lsquo" => Some('‘'),
            "rsquo" => Some('’'),
            s if s.starts_with("#x") || s.starts_with("#X") => {
                u32::from_str_radix(&s[2..], 16).ok().and_then(char::from_u32)
            }
            s if s.starts_with('#') => s[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(ch) => {
                out.push(ch);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_basic_rich_text() {
        let md = html_to_markdown(
            "<h2>标题</h2><p>Hello <b>bold</b> and <i>it</i> with <a href=\"https://x.test\">link</a>.</p><ul><li>一</li><li>二</li></ul>",
        );
        assert!(md.contains("## 标题"));
        assert!(md.contains("**bold**"));
        assert!(md.contains("*it*"));
        assert!(md.contains("[link](https://x.test)"));
        assert!(md.contains("- 一"));
        assert!(md.contains("- 二"));
    }

    #[test]
    fn converts_table_and_pre() {
        let md = html_to_markdown(
            "<table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table><pre><code class=\"language-rust\">fn main() {}</code></pre>",
        );
        assert!(md.contains("| A | B |"));
        assert!(md.contains("| 1 | 2 |"));
        assert!(md.contains("```rust"));
        assert!(md.contains("fn main() {}"));
    }
}
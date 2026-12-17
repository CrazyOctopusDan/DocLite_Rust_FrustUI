use egui::{text::LayoutJob, Color32, FontFamily, FontId, TextFormat};

use crate::theme::Theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SourceFont {
    Mono,
    Yahei,
    Song,
    Kai,
}

impl SourceFont {
    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (SourceFont::Mono, false) => "等宽 Consolas",
            (SourceFont::Mono, true) => "Monospace (Consolas)",
            (SourceFont::Yahei, false) => "微软雅黑",
            (SourceFont::Yahei, true) => "Microsoft YaHei",
            (SourceFont::Song, false) => "宋体",
            (SourceFont::Song, true) => "SimSun",
            (SourceFont::Kai, false) => "楷体",
            (SourceFont::Kai, true) => "Kai",
        }
    }

    pub fn family(self) -> FontFamily {
        match self {
            SourceFont::Mono => FontFamily::Monospace,
            SourceFont::Yahei => FontFamily::Name("doc".into()),
            SourceFont::Song => FontFamily::Name("song".into()),
            SourceFont::Kai => FontFamily::Name("kai".into()),
        }
    }
}

fn syntax_color(ch: &str, dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0x7f, 0xb3, 0xff)
    } else if ch == "link" {
        Color32::from_rgb(0x0f, 0x76, 0x6e)
    } else {
        Color32::from_rgb(0x2b, 0x57, 0x9a)
    }
}

fn push(job: &mut LayoutJob, text: &str, font: &FontId, color: Color32, lh: f32, bold: bool) {
    if text.is_empty() {
        return;
    }
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: if bold {
                FontId::new(font.size, FontFamily::Name("doc_bold".into()))
            } else {
                font.clone()
            },
            color,
            line_height: Some(lh),
            ..Default::default()
        },
    );
}

fn inline_colored(
    job: &mut LayoutJob,
    text: &str,
    font: &FontId,
    theme: &Theme,
    dark: bool,
    lh: f32,
) {
    let mut buf = String::new();
    let mut index = 0;
    let bytes = text.as_bytes();
    while index < text.len() {
        let rest = &text[index..];
        if rest.starts_with('`') {
            if let Some(end) = rest[1..].find('`') {
                push(job, &buf, font, theme.text, lh, false);
                buf.clear();
                let inner = format!("`{}`", &rest[1..1 + end]);
                job.append(
                    &inner,
                    0.0,
                    TextFormat {
                        font_id: font.clone(),
                        color: syntax_color("code", dark),
                        background: theme.code_bg,
                        line_height: Some(lh),
                        ..Default::default()
                    },
                );
                index += 1 + end + 1;
                continue;
            }
        }
        if rest.starts_with('$') {
            if let Some(end) = rest[1..].find('$') {
                push(job, &buf, font, theme.text, lh, false);
                buf.clear();
                push(
                    job,
                    &rest[..1 + end + 1],
                    font,
                    Color32::from_rgb(0x8a, 0x3d, 0x9e),
                    lh,
                    false,
                );
                index += 1 + end + 1;
                continue;
            }
        }
        if rest.starts_with("**")
            || rest.starts_with("~~")
            || rest.starts_with('*')
            || rest.starts_with('_')
        {
            let marker = if rest.starts_with("**") {
                "**"
            } else if rest.starts_with("~~") {
                "~~"
            } else if rest.starts_with('*') {
                "*"
            } else {
                "_"
            };
            push(job, &buf, font, theme.text, lh, false);
            buf.clear();
            push(job, marker, font, syntax_color("mark", dark), lh, false);
            index += marker.len();
            continue;
        }
        if rest.starts_with('[') {
            if let Some(close) = rest.find(']') {
                if rest[close + 1..].starts_with('(') {
                    if let Some(rp) = rest[close + 1..].find(')') {
                        push(job, &buf, font, theme.text, lh, false);
                        buf.clear();
                        push(
                            job,
                            &rest[..close + 1],
                            font,
                            syntax_color("link", dark),
                            lh,
                            false,
                        );
                        push(
                            job,
                            &rest[close + 2..close + 1 + rp + 1],
                            font,
                            syntax_color("link", dark),
                            lh,
                            false,
                        );
                        index += close + 1 + rp + 1;
                        continue;
                    }
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        buf.push(ch);
        index += ch.len_utf8();
        let _ = bytes;
    }
    push(job, &buf, font, theme.text, lh, false);
}

pub fn source_layout_job(
    text: &str,
    width: f32,
    font: SourceFont,
    size: f32,
    theme: &Theme,
    dark: bool,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.break_on_newline = true;
    let family = font.family();
    let font_id = FontId::new(size, family.clone());
    let lh = size * 1.65;
    let mut in_fence = false;
    let lines: Vec<&str> = text.split('\n').collect();
    for (line_index, line) in lines.iter().enumerate() {
        if line_index > 0 {
            job.append(
                "\n",
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    color: theme.text,
                    line_height: Some(lh),
                    ..Default::default()
                },
            );
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            push(
                &mut job,
                line,
                &font_id,
                syntax_color("fence", dark),
                lh,
                false,
            );
            continue;
        }
        if in_fence {
            push(
                &mut job,
                line,
                &font_id,
                Color32::from_rgb(0x7a, 0x8a, 0x9a),
                lh,
                false,
            );
            continue;
        }
        if trimmed.starts_with('#') {
            push(
                &mut job,
                line,
                &font_id,
                syntax_color("heading", dark),
                lh,
                true,
            );
            continue;
        }
        if trimmed.starts_with('>') {
            let marker = &line[..line.len() - trimmed.len() + 1.min(trimmed.len())];
            push(
                &mut job,
                marker,
                &font_id,
                syntax_color("mark", dark),
                lh,
                false,
            );
            push(
                &mut job,
                &trimmed[marker.len()..],
                &font_id,
                theme.muted,
                lh,
                false,
            );
            continue;
        }
        if trimmed.starts_with("<!--") {
            push(
                &mut job,
                line,
                &font_id,
                Color32::from_rgb(0x84, 0x96, 0xa8),
                lh,
                false,
            );
            continue;
        }
        if trimmed.starts_with('|') {
            push(
                &mut job,
                line,
                &font_id,
                Color32::from_rgb(0x3f, 0x68, 0x9b),
                lh,
                false,
            );
            continue;
        }
        if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
            let indent_len = line.len() - trimmed.len();
            push(
                &mut job,
                &line[..indent_len],
                &font_id,
                theme.text,
                lh,
                false,
            );
            push(
                &mut job,
                &line[indent_len..indent_len + 1],
                &font_id,
                syntax_color("mark", dark),
                lh,
                false,
            );
            inline_colored(&mut job, &line[indent_len + 1..], &font_id, theme, dark, lh);
            continue;
        }
        if trimmed.starts_with("$$") {
            push(
                &mut job,
                line,
                &font_id,
                Color32::from_rgb(0x8a, 0x3d, 0x9e),
                lh,
                false,
            );
            continue;
        }
        inline_colored(&mut job, line, &font_id, theme, dark, lh);
    }
    job
}

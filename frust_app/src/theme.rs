//! DocLite 0.47 appearance: light / dark / eye-care / system, plus the
//! mapping onto `frust-markdown-editor`'s [`EditorStyle`].
//!
//! Chrome colours follow the tokens recovered from the Electron 0.47 build
//! (`styles.css:1-64`, see `MECHANICS.md`).

use frust::Color;
use frust_markdown_editor::style::{EditorStyle, Palette as EditorPalette};
use frust_markdown_editor::style::Typography;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    Light,
    Dark,
    Eye,
    System,
}

impl Appearance {
    pub const ORDER: [Appearance; 4] = [
        Appearance::Light,
        Appearance::Dark,
        Appearance::Eye,
        Appearance::System,
    ];

    /// Resolves `System` to light or dark (the eye-care look never follows
    /// the system; only the quick title-bar cycle does).
    pub fn resolved(self) -> Appearance {
        match self {
            Appearance::System => {
                if system_prefers_dark() {
                    Appearance::Dark
                } else {
                    Appearance::Light
                }
            }
            other => other,
        }
    }

    pub fn is_dark(self) -> bool {
        self.resolved() == Appearance::Dark
    }
}

/// Reads the Windows "app mode" preference (`AppsUseLightTheme`). Any failure
/// falls back to the light appearance.
pub fn system_prefers_dark() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "/v",
                "AppsUseLightTheme",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(pos) = text.find("AppsUseLightTheme") {
                let tail = &text[pos..];
                if let Some(idx) = tail.find("0x") {
                    let digits: String = tail[idx + 2..]
                        .chars()
                        .take_while(|c| c.is_ascii_hexdigit())
                        .collect();
                    if let Ok(v) = u32::from_str_radix(&digits, 16) {
                        return v == 0;
                    }
                }
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn c(hex: u32) -> Color {
    Color::from_rgb8(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

fn ca(hex: u32, a: u8) -> Color {
    Color::from_rgba8(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
        a,
    )
}

#[derive(Clone, Copy)]
pub struct Palette {
    /// Workspace behind the pages.
    pub bg: Color,
    /// Panels (title bar, ribbon, status bar).
    pub panel: Color,
    /// Sheet colour.
    pub paper: Color,
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    pub hover: Color,
    pub accent: Color,
    pub accent_weak: Color,
    pub code_bg: Color,
    pub table_head: Color,
    pub page_break: Color,
    pub accent_fg: Color,
    pub close_hover: Color,
    pub danger: Color,
    pub danger_bg: Color,
    pub scrim: Color,
    pub dirty: Color,
    pub hover_strong: Color,
    pub editor_bg: Color,
    /// 0.47 `.style-card.active` outline (#b5bcc7 light, #667085 dark).
    pub style_active_border: Color,
}

pub fn palette(appearance: Appearance) -> Palette {
    match appearance.resolved() {
        Appearance::Dark => Palette {
            bg: c(0x1c1f24),
            panel: c(0x25292f),
            paper: c(0x2a2f36),
            text: c(0xe6e8eb),
            muted: c(0xa3acb8),
            border: c(0x3a4049),
            hover: c(0x323842),
            accent: c(0x6ea8fe),
            accent_weak: c(0x2f3b4e),
            code_bg: c(0x1f2329),
            table_head: c(0x313843),
            page_break: c(0xa6afbc),
            accent_fg: c(0x0d1b2e),
            close_hover: c(0xd13438),
            danger: c(0xf87171),
            danger_bg: c(0x3a2224),
            scrim: ca(0x000000, 0x99),
            dirty: c(0xd9884a),
            hover_strong: ca(0xffffff, 0x1f),
            editor_bg: c(0x1c1f24),
            style_active_border: c(0x667085),
        },
        Appearance::Eye => Palette {
            bg: c(0xc6dcc8),
            panel: c(0xffffff),
            paper: c(0xcfe8cc),
            text: c(0x1f2328),
            muted: c(0x5f6b7a),
            border: c(0xdfe3e8),
            hover: c(0xf2f4f7),
            accent: c(0x2b579a),
            accent_weak: c(0xe8f0fe),
            code_bg: c(0xf6f8fa),
            table_head: c(0xf1f4f9),
            page_break: c(0x7b8492),
            accent_fg: c(0xffffff),
            close_hover: c(0xd13438),
            danger: c(0xdc2626),
            danger_bg: c(0xfff5f5),
            scrim: ca(0x000000, 0x66),
            dirty: c(0xc26b2b),
            hover_strong: ca(0x000000, 0x1a),
            editor_bg: c(0xc6dcc8),
            style_active_border: c(0xb5bcc7),
        },
        _ => Palette {
            bg: c(0xeef1f5),
            panel: c(0xffffff),
            paper: c(0xffffff),
            text: c(0x1f2328),
            muted: c(0x5f6b79),
            border: c(0xdfe3e8),
            hover: c(0xf2f4f7),
            accent: c(0x2d5898),
            accent_weak: c(0xe8f0fd),
            code_bg: c(0xf6f8fa),
            table_head: c(0xf1f4f9),
            page_break: c(0x7b8492),
            accent_fg: c(0xffffff),
            close_hover: c(0xd13438),
            danger: c(0xdc2626),
            danger_bg: c(0xfff5f5),
            scrim: ca(0x000000, 0x66),
            dirty: c(0xc26b2b),
            hover_strong: ca(0x000000, 0x1a),
            editor_bg: c(0xeef1f5),
            style_active_border: c(0xb5bcc7),
        },
    }
}

fn ec(hex: u32) -> frust_markdown_editor::geometry::Color {
    frust_markdown_editor::geometry::Color::from_rgb8(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

/// The editor style for an appearance: the 0.47 tokens mapped onto the
/// editor's palette plus the 0.47 typography scale.
pub fn editor_style(appearance: Appearance) -> EditorStyle {
    let base = match appearance.resolved() {
        Appearance::Dark => EditorStyle::dark(),
        _ => EditorStyle::light(),
    };
    let mut p: EditorPalette = base.palette;
    match appearance.resolved() {
        Appearance::Dark => {
            p.background = ec(0x1c1f24);
            p.page = ec(0x2a2f36);
            p.page_border = ec(0x3a4049);
            p.ink = ec(0xe6e8eb);
            p.heading = ec(0xf0f2f4);
            p.quote = ec(0xa3acb8);
            p.quote_bar = ec(0x6ea8fe);
            p.code = ec(0xe6e8eb);
            p.code_background = ec(0x1f2329);
            p.inline_code_background = ec(0x1f2329);
            p.link = ec(0x7fb3ff);
            p.marker = ec(0x6ea8fe);
            p.rule = ec(0x3a4049);
            p.caret = ec(0xe6e8eb);
            p.accent = ec(0x6ea8fe);
            p.muted = ec(0xa3acb8);
            p.toolbar_background = ec(0x25292f);
            p.toolbar_border = ec(0x3a4049);
            p.toolbar_text = ec(0xe6e8eb);
            p.toolbar_hover = ec(0x323842);
            p.toolbar_active = ec(0x2f3b4e);
        }
        Appearance::Eye => {
            p.background = ec(0xc6dcc8);
            p.page = ec(0xcfe8cc);
            p.page_border = ec(0xb7cfb9);
            p.ink = ec(0x1f2328);
            p.heading = ec(0x1f2328);
            p.quote = ec(0x5f6b7a);
            p.quote_bar = ec(0x2b579a);
            p.code = ec(0x1f2328);
            p.code_background = ec(0xf6f8fa);
            p.inline_code_background = ec(0xf6f8fa);
            p.link = ec(0x1a5fb4);
            p.marker = ec(0x2b579a);
            p.rule = ec(0x9eb8a0);
            p.caret = ec(0x1f2328);
            p.accent = ec(0x2b579a);
            p.muted = ec(0x5f6b7a);
            p.toolbar_background = ec(0xffffff);
            p.toolbar_border = ec(0xdfe3e8);
            p.toolbar_text = ec(0x1f2328);
            p.toolbar_hover = ec(0xf2f4f7);
            p.toolbar_active = ec(0xe8f0fe);
        }
        _ => {
            p.background = ec(0xeef1f5);
            p.page = ec(0xffffff);
            p.page_border = ec(0xdfe3e8);
            p.page_shadow = frust_markdown_editor::geometry::Color::from_rgba(15.0 / 255.0, 23.0 / 255.0, 42.0 / 255.0, 0.12);
            p.ink = ec(0x1f2328);
            p.heading = ec(0x1f2328);
            p.quote = ec(0x5f6b7a);
            p.quote_bar = ec(0x2b579a);
            p.code = ec(0x1f2328);
            p.code_background = ec(0xf6f8fa);
            p.inline_code_background = ec(0xf6f8fa);
            p.link = ec(0x1a5fb4);
            p.marker = ec(0x2b579a);
            p.rule = ec(0xdfe3e8);
            p.caret = ec(0x1f2328);
            p.accent = ec(0x2b579a);
            p.muted = ec(0x5f6b7a);
            p.toolbar_background = ec(0xffffff);
            p.toolbar_border = ec(0xdfe3e8);
            p.toolbar_text = ec(0x1f2328);
            p.toolbar_hover = ec(0xf2f4f7);
            p.toolbar_active = ec(0xe8f0fe);
        }
    }
    let mut t: Typography = base.typography;
    // 0.47 typography: body 15.5 px / 1.72, h1 30 / 1.35, h2 23, h3 19.
    t.body_size = 15.5;
    t.body_line_height = 15.5 * 1.72;
    t.paragraph_spacing = 13.0;
    t.heading_sizes = [30.0, 23.0, 19.0];
    t.code_size = 12.5;
    t.code_line_height = 20.0;
    t.list_indent = 30.0;
    t.quote_indent = 18.0;
    t.page_gap = 22.0;
    t.fill_padding = 88.0;
    EditorStyle { palette: p, typography: t }
}
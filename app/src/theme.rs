use egui::Color32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    Light,
    Dark,
    Eye,
    System,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EffectiveTheme {
    Light,
    Dark,
    Eye,
}

impl EffectiveTheme {
    pub fn is_dark(self) -> bool {
        matches!(self, EffectiveTheme::Dark)
    }
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: Color32,
    pub panel: Color32,
    pub paper: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_weak: Color32,
    pub on_accent: Color32,
    pub code_bg: Color32,
    pub code_border: Color32,
    pub quote_bg: Color32,
    pub table_head: Color32,
    pub warning: Color32,
    pub page_break: Color32,
    pub link: Color32,
    pub selection: Color32,
}

fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

impl Theme {
    pub fn light() -> Self {
        Self {
            bg: c(0xee, 0xf1, 0xf5),
            panel: c(0xff, 0xff, 0xff),
            paper: c(0xff, 0xff, 0xff),
            text: c(0x1f, 0x23, 0x28),
            muted: c(0x5f, 0x6b, 0x7a),
            border: c(0xdf, 0xe3, 0xe8),
            hover: c(0xf2, 0xf4, 0xf7),
            accent: c(0x2b, 0x57, 0x9a),
            accent_hover: c(0x1e, 0x4a, 0x8a),
            accent_weak: c(0xe8, 0xf0, 0xfe),
            on_accent: c(0xff, 0xff, 0xff),
            code_bg: c(0xf6, 0xf8, 0xfa),
            code_border: c(0xe3, 0xe6, 0xea),
            quote_bg: c(0xfa, 0xfb, 0xfc),
            table_head: c(0xf1, 0xf4, 0xf9),
            warning: c(0xb4, 0x53, 0x09),
            page_break: c(0x7b, 0x84, 0x92),
            link: c(0x1a, 0x5f, 0xb4),
            selection: Color32::from_rgba_premultiplied(43, 87, 154, 56),
        }
    }

    pub fn dark() -> Self {
        Self {
            bg: c(0x1c, 0x1f, 0x24),
            panel: c(0x25, 0x29, 0x2f),
            paper: c(0x2a, 0x2f, 0x36),
            text: c(0xe6, 0xe8, 0xeb),
            muted: c(0xa3, 0xac, 0xb8),
            border: c(0x3a, 0x40, 0x49),
            hover: c(0x32, 0x38, 0x42),
            accent: c(0x6e, 0xa8, 0xfe),
            accent_hover: c(0x89, 0xb8, 0xff),
            accent_weak: c(0x2f, 0x3b, 0x4e),
            on_accent: c(0x10, 0x18, 0x26),
            code_bg: c(0x1f, 0x23, 0x29),
            code_border: c(0x39, 0x40, 0x4a),
            quote_bg: c(0x25, 0x2a, 0x31),
            table_head: c(0x31, 0x38, 0x43),
            warning: c(0xf0, 0xb3, 0x6b),
            page_break: c(0xa6, 0xaf, 0xbc),
            link: c(0x7f, 0xb3, 0xff),
            selection: Color32::from_rgba_premultiplied(110, 168, 254, 76),
        }
    }

    /// Eye-care keeps the warm green page of the Electron build but drops the
    /// bright blue accent for a low-saturation green, as the ribbon design
    /// asks: link, selection and quote edges follow the same hue.
    pub fn eye() -> Self {
        let mut theme = Self::light();
        theme.bg = c(0xc6, 0xdc, 0xc8);
        theme.paper = c(0xcf, 0xe8, 0xcc);
        theme.panel = c(0xf7, 0xfb, 0xf4);
        theme.border = c(0xd3, 0xe2, 0xcf);
        theme.hover = c(0xe9, 0xf2, 0xe6);
        theme.accent = c(0x4f, 0x7d, 0x57);
        theme.accent_hover = c(0x3f, 0x6b, 0x47);
        theme.accent_weak = c(0xe3, 0xef, 0xdf);
        theme.link = c(0x3f, 0x70, 0x48);
        theme.selection = Color32::from_rgba_premultiplied(79, 125, 87, 64);
        theme.quote_bg = c(0xe9, 0xf2, 0xe6);
        theme.code_bg = c(0xe6, 0xf1, 0xe3);
        theme.code_border = c(0xcf, 0xe2, 0xcb);
        theme.table_head = c(0xe4, 0xef, 0xe1);
        theme
    }

    pub fn for_theme(effective: EffectiveTheme) -> Self {
        match effective {
            EffectiveTheme::Light => Self::light(),
            EffectiveTheme::Dark => Self::dark(),
            EffectiveTheme::Eye => Self::eye(),
        }
    }

    pub fn shadow_color(&self) -> Color32 {
        if self.paper == Theme::dark().paper {
            Color32::from_black_alpha(120)
        } else {
            Color32::from_rgba_premultiplied(15, 23, 42, 32)
        }
    }
}

pub fn effective_theme(mode: ThemeMode, system_dark: bool) -> EffectiveTheme {
    match mode {
        ThemeMode::Light => EffectiveTheme::Light,
        ThemeMode::Dark => EffectiveTheme::Dark,
        ThemeMode::Eye => EffectiveTheme::Eye,
        ThemeMode::System => {
            if system_dark {
                EffectiveTheme::Dark
            } else {
                EffectiveTheme::Light
            }
        }
    }
}

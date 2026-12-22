//! In-app printing for DocLite.
//!
//! DocLite does not hand PDFs to an external office suite any more: the
//! document is laid out by a small 96-dpi paginator and drawn straight to the
//! selected Windows printer through GDI.  The print settings dialog owns the
//! printer selection, copies and page range; this module enumerates printers,
//! paginates the Markdown blocks and sends the job to the spooler.

use crate::markdown::{Document, Run};
use crate::model::PageSetup;

/// Source markup kept as plain text; formulas get a few common LaTeX
/// commands converted so printed math stays readable.
pub fn latex_plain(src: &str) -> String {
    let mut s = src.to_string();
    for (from, to) in [
        ("\\[", ""),
        ("\\]", ""),
        ("\\(", ""),
        ("\\)", ""),
        ("\\left", ""),
        ("\\right", ""),
        ("\\,", " "),
        ("\\;", " "),
        ("\\!", ""),
        ("\\int", "∫"),
        ("\\sum", "∑"),
        ("\\prod", "∏"),
        ("\\infty", "∞"),
        ("\\alpha", "α"),
        ("\\beta", "β"),
        ("\\gamma", "γ"),
        ("\\delta", "δ"),
        ("\\theta", "θ"),
        ("\\lambda", "λ"),
        ("\\mu", "μ"),
        ("\\pi", "π"),
        ("\\sigma", "σ"),
        ("\\phi", "φ"),
        ("\\omega", "ω"),
        ("\\Delta", "Δ"),
        ("\\cdot", "·"),
        ("\\times", "×"),
        ("\\div", "÷"),
        ("\\pm", "±"),
        ("\\le", "≤"),
        ("\\ge", "≥"),
        ("\\neq", "≠"),
        ("\\approx", "≈"),
        ("\\rightarrow", "→"),
        ("\\Rightarrow", "⇒"),
        ("\\_", "_"),
    ] {
        s = s.replace(from, to);
    }
    s
}

fn runs_plain(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        if run.style.math {
            out.push_str(&latex_plain(&run.text));
        } else {
            out.push_str(&run.text);
        }
    }
    out
}

fn strip_html(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
}

// ---------------------------------------------------------------------------
// Public API (platform independent surface, Windows implementation below)
// ---------------------------------------------------------------------------

#[cfg(windows)]
pub fn list_printers() -> (Vec<String>, String) {
    imp::list_printers()
}

#[cfg(not(windows))]
pub fn list_printers() -> (Vec<String>, String) {
    (Vec::new(), String::new())
}

#[cfg(windows)]
pub fn page_count(doc: &Document, page: &PageSetup) -> usize {
    imp::page_count(doc, page)
}

#[cfg(not(windows))]
pub fn page_count(_doc: &Document, _page: &PageSetup) -> usize {
    1
}

/// Parse a 1-based page range ("1-3, 5"). An empty string means all pages.
pub fn parse_page_range(spec: &str, total: usize) -> Result<Vec<usize>, String> {
    let s = spec.trim();
    if s.is_empty() || s == "全部" || s.eq_ignore_ascii_case("all") {
        return Ok((0..total).collect());
    }
    let mut pages: Vec<usize> = Vec::new();
    for part in s.replace('，', ",").split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (from, to) = if let Some((a, b)) = part.split_once('-') {
            let a: usize = a.trim().parse().map_err(|_| "页码范围无效".to_string())?;
            let b: usize = b.trim().parse().map_err(|_| "页码范围无效".to_string())?;
            if a == 0 || b < a {
                return Err("页码范围无效".to_string());
            }
            (a, b)
        } else {
            let n: usize = part.parse().map_err(|_| "页码范围无效".to_string())?;
            if n == 0 {
                return Err("页码范围无效".to_string());
            }
            (n, n)
        };
        if to > total {
            return Err(format!("页码范围超出文档总页数（共 {} 页）", total));
        }
        for n in from..=to {
            if !pages.contains(&(n - 1)) {
                pages.push(n - 1);
            }
        }
    }
    if pages.is_empty() {
        return Err("页码范围无效".to_string());
    }
    pages.sort_unstable();
    Ok(pages)
}

#[cfg(windows)]
pub fn print_document(
    doc: &Document,
    title: &str,
    page: &PageSetup,
    printer: &str,
    copies: u32,
    range: &str,
    output_path: Option<&std::path::Path>,
) -> Result<usize, String> {
    imp::print_document(doc, title, page, printer, copies, range, output_path)
}

#[cfg(not(windows))]
pub fn print_document(
    _doc: &Document,
    _title: &str,
    _page: &PageSetup,
    _printer: &str,
    _copies: u32,
    _range: &str,
    _output_path: Option<&std::path::Path>,
) -> Result<usize, String> {
    Err("当前系统不支持直接打印".to_string())
}

// ---------------------------------------------------------------------------
// Windows GDI implementation
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod imp {
    use super::{parse_page_range, runs_plain, strip_html, latex_plain};
    use crate::markdown::{Align, Block, BlockKind, Document, Run, TableBlock};
    use crate::model::{PageMetrics, PageSetup, SizeKey};
    use std::ffi::c_void;
    use std::path::Path;

    type Handle = isize;
    type Hdc = isize;
    type Hfont = isize;
    type Bool = i32;

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct Size {
        cx: i32,
        cy: i32,
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct DocInfoW {
        cb_size: i32,
        doc_name: *const u16,
        output: *const u16,
        datatype: *const u16,
        fw_type: u32,
    }

    #[repr(C)]
    struct PrinterInfo4W {
        printer_name: *mut u16,
        server_name: *mut u16,
        attributes: u32,
    }

    const TRANSPARENT: i32 = 1;
    const TT_NOPREFIX: u32 = 0x0000_0800;
    const DT_LEFT: u32 = 0x0000_0000;
    const DT_CENTER: u32 = 0x0000_0001;
    const DT_RIGHT: u32 = 0x0000_0002;
    const DT_WORDBREAK: u32 = 0x0000_0010;
    const DT_SINGLELINE: u32 = 0x0000_0020;
    const DT_CALCRECT: u32 = 0x0000_0400;

    const HORZRES: i32 = 8;
    const VERRES: i32 = 10;
    const PHYSICALWIDTH: i32 = 110;
    const PHYSICALHEIGHT: i32 = 111;
    const PHYSICALOFFSETX: i32 = 112;
    const PHYSICALOFFSETY: i32 = 113;

    const MM_ANISOTROPIC: i32 = 8;

    const DM_OUT_BUFFER: u32 = 2;
    const DM_ORIENTATION: u32 = 0x0000_0001;
    const DM_PAPERSIZE: u32 = 0x0000_0002;

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
        fn DeleteDC(hdc: Hdc) -> Bool;
        fn CreateDCW(
            driver: *const u16,
            device: *const u16,
            output: *const u16,
            init_data: *const c_void,
        ) -> Hdc;
        fn StartDocW(hdc: Hdc, di: *const DocInfoW) -> i32;
        fn EndDoc(hdc: Hdc) -> i32;
        fn StartPage(hdc: Hdc) -> i32;
        fn EndPage(hdc: Hdc) -> i32;
        fn AbortDoc(hdc: Hdc) -> i32;
        fn GetDeviceCaps(hdc: Hdc, index: i32) -> i32;
        fn CreateFontW(
            height: i32,
            width: i32,
            escapement: i32,
            orientation: i32,
            weight: i32,
            italic: u32,
            underline: u32,
            strike_out: u32,
            charset: u32,
            out_precision: u32,
            clip_precision: u32,
            quality: u32,
            pitch_and_family: u32,
            face: *const u16,
        ) -> Hfont;
        fn SelectObject(hdc: Hdc, obj: Handle) -> Handle;
        fn DeleteObject(obj: Handle) -> Bool;
        fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
        fn SetTextColor(hdc: Hdc, color: u32) -> u32;
        fn DrawTextW(
            hdc: Hdc,
            text: *const u16,
            count: i32,
            rect: *mut Rect,
            format: u32,
        ) -> i32;
        fn FillRect(hdc: Hdc, rect: *const Rect, brush: Handle) -> i32;
        fn CreateSolidBrush(color: u32) -> Handle;
        fn GetTextExtentPoint32W(
            hdc: Hdc,
            text: *const u16,
            count: i32,
            size: *mut Size,
        ) -> Bool;
        fn SetMapMode(hdc: Hdc, mode: i32) -> i32;
        fn SetWindowExtEx(hdc: Hdc, x: i32, y: i32, old: *mut Point) -> Bool;
        fn SetViewportExtEx(hdc: Hdc, x: i32, y: i32, old: *mut Point) -> Bool;
        fn SetViewportOrgEx(hdc: Hdc, x: i32, y: i32, old: *mut Point) -> Bool;
    }

    #[link(name = "winspool")]
    unsafe extern "system" {
        fn EnumPrintersW(
            flags: u32,
            name: *const u16,
            level: u32,
            printer_enum: *mut u8,
            cb_buf: u32,
            needed: *mut u32,
            returned: *mut u32,
        ) -> Bool;
        fn GetDefaultPrinterW(buffer: *mut u16, size: *mut u32) -> Bool;
        fn DocumentPropertiesW(
            hwnd: isize,
            device: *const u16,
            output: *const u16,
            dev_mode_out: *mut u8,
            dev_mode_in: *const u8,
            mode: u32,
        ) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn wide_len(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn from_wide_ptr(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        unsafe {
            while *ptr.add(len) != 0 {
                len += 1;
                if len > 4096 {
                    break;
                }
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
        }
    }

    const fn rgb(r: u32, g: u32, b: u32) -> u32 {
        (r & 0xff) | ((g & 0xff) << 8) | ((b & 0xff) << 16)
    }

    const C_TEXT: u32 = rgb(31, 35, 40);
    const C_MUTED: u32 = rgb(105, 115, 125);
    const C_RULE: u32 = rgb(210, 216, 224);
    const C_CODE_TEXT: u32 = rgb(36, 41, 47);
    const C_CODE_BG: u32 = rgb(244, 247, 250);
    const C_CODE_BORDER: u32 = rgb(214, 220, 228);
    const C_QUOTE_BG: u32 = rgb(244, 247, 250);
    const C_QUOTE_BAR: u32 = rgb(150, 168, 190);
    const C_TABLE_HEAD: u32 = rgb(238, 242, 247);
    const C_TABLE_STRIPE: u32 = rgb(249, 250, 252);
    const C_TABLE_BORDER: u32 = rgb(212, 218, 226);

    // Font roles.
    const F_BODY: usize = 0;
    const F_BOLD: usize = 1;
    const F_H1: usize = 2;
    const F_H2: usize = 3;
    const F_H3: usize = 4;
    const F_H4: usize = 5;
    const F_SMALL: usize = 6;
    const F_CODE: usize = 7;
    const F_FOOTER: usize = 8;
    const F_MATH: usize = 9;
    const FONT_COUNT: usize = 10;

    const FONT_SPECS: [(&str, f64, i32, bool); FONT_COUNT] = [
        ("Microsoft YaHei", 10.5, 400, false),
        ("Microsoft YaHei", 10.5, 700, false),
        ("Microsoft YaHei", 19.0, 700, false),
        ("Microsoft YaHei", 14.5, 700, false),
        ("Microsoft YaHei", 12.0, 700, false),
        ("Microsoft YaHei", 11.0, 700, false),
        ("Microsoft YaHei", 9.0, 400, false),
        ("Consolas", 9.0, 400, false),
        ("Microsoft YaHei", 8.0, 400, false),
        ("Cambria Math", 11.0, 400, true),
    ];

    fn create_fonts() -> [Hfont; FONT_COUNT] {
        let mut fonts = [0isize; FONT_COUNT];
        for (i, (face, pt, weight, italic)) in FONT_SPECS.iter().enumerate() {
            let height = -((*pt * 96.0 / 72.0).round() as i32).max(1);
            let face_w = wide(face);
            fonts[i] = unsafe {
                CreateFontW(
                    height,
                    0,
                    0,
                    0,
                    *weight,
                    if *italic { 1 } else { 0 },
                    0,
                    0,
                    1, // DEFAULT_CHARSET
                    0,
                    0,
                    0,
                    0,
                    face_w.as_ptr(),
                )
            };
        }
        fonts
    }

    fn delete_fonts(fonts: &[Hfont; FONT_COUNT]) {
        for f in fonts {
            if *f != 0 {
                unsafe {
                    DeleteObject(*f);
                }
            }
        }
    }

    fn line_height(hdc: Hdc, font: Hfont) -> i32 {
        let old = unsafe { SelectObject(hdc, font) };
        let sample = wide("Ag中");
        let mut size = Size { cx: 0, cy: 0 };
        unsafe {
            GetTextExtentPoint32W(hdc, sample.as_ptr(), (sample.len() - 1) as i32, &mut size);
            SelectObject(hdc, old);
        }
        size.cy.max(10)
    }

    fn line_heights(hdc: Hdc, fonts: &[Hfont; FONT_COUNT]) -> [i32; FONT_COUNT] {
        let mut out = [12i32; FONT_COUNT];
        for i in 0..FONT_COUNT {
            out[i] = line_height(hdc, fonts[i]);
        }
        out
    }

    fn measure_text(hdc: Hdc, font: Hfont, text: &str, width: f64, wrap: bool) -> i32 {
        if text.is_empty() {
            return line_height(hdc, font);
        }
        let old = unsafe { SelectObject(hdc, font) };
        let w = wide_len(text);
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: width.round().max(1.0) as i32,
            bottom: 0,
        };
        let flags = DT_CALCRECT | TT_NOPREFIX | if wrap { DT_WORDBREAK } else { DT_SINGLELINE };
        // NOTE: DT_EXPANDTABS makes DrawTextW skip word wrapping for
        // DT_CALCRECT (it reports a single line), so measurement deliberately
        // leaves it out.
        let measured = unsafe {
            let ret = DrawTextW(hdc, w.as_ptr(), w.len() as i32, &mut rect, flags);
            SelectObject(hdc, old);
            if ret > 0 {
                ret
            } else {
                rect.bottom - rect.top
            }
        };
        measured.max(line_height(hdc, font))
    }

    fn align_flags(align: Align) -> u32 {
        match align {
            Align::Center => DT_CENTER,
            Align::Right => DT_RIGHT,
            _ => DT_LEFT,
        }
    }

    fn sp(v: i32) -> i32 {
        v
    }

    // -----------------------------------------------------------------------
    // Printer enumeration
    // -----------------------------------------------------------------------

    pub fn list_printers() -> (Vec<String>, String) {
        let mut default = String::new();
        let mut size: u32 = 0;
        unsafe {
            GetDefaultPrinterW(std::ptr::null_mut(), &mut size);
        }
        if size > 1 {
            let mut buf = vec![0u16; size as usize];
            let ok = unsafe { GetDefaultPrinterW(buf.as_mut_ptr(), &mut size) };
            if ok != 0 {
                default = from_wide_ptr(buf.as_ptr());
            }
        }

        let mut names: Vec<String> = Vec::new();
        let flags = 0x2 | 0x4; // PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS
        let mut needed: u32 = 0;
        let mut returned: u32 = 0;
        unsafe {
            EnumPrintersW(
                flags,
                std::ptr::null(),
                4,
                std::ptr::null_mut(),
                0,
                &mut needed,
                &mut returned,
            );
        }
        if needed > 0 {
            let mut buf = vec![0u8; needed as usize];
            let ok = unsafe {
                EnumPrintersW(
                    flags,
                    std::ptr::null(),
                    4,
                    buf.as_mut_ptr(),
                    needed,
                    &mut needed,
                    &mut returned,
                )
            };
            if ok != 0 {
                let stride = std::mem::size_of::<PrinterInfo4W>();
                for i in 0..returned as usize {
                    let off = i * stride;
                    if off + stride > buf.len() {
                        break;
                    }
                    let info = unsafe {
                        std::ptr::read_unaligned(buf.as_ptr().add(off) as *const PrinterInfo4W)
                    };
                    let name = from_wide_ptr(info.printer_name);
                    if !name.is_empty() && !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
        }

        let mut out = Vec::new();
        if !default.is_empty() {
            out.push(default.clone());
        }
        for name in names {
            if !out.contains(&name) {
                out.push(name);
            }
        }
        (out, default)
    }

    // -----------------------------------------------------------------------
    // Paginator (96-dpi logical coordinates)
    // -----------------------------------------------------------------------

    #[derive(Clone)]
    struct PRect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
    }

    #[derive(Clone)]
    struct PText {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        text: String,
        font: usize,
        color: u32,
        align: u32,
        wrap: bool,
    }

    #[derive(Default)]
    struct PageOps {
        rects: Vec<PRect>,
        texts: Vec<PText>,
    }

    struct Layout {
        pages: Vec<PageOps>,
        line_h: [i32; FONT_COUNT],
        metrics: PageMetrics,
    }

    struct Layouter<'a> {
        hdc: Hdc,
        fonts: &'a [Hfont; FONT_COUNT],
        line_h: [i32; FONT_COUNT],
        metrics: PageMetrics,
        pages: Vec<PageOps>,
        y: i32,
        content_w: i32,
        content_h: i32,
    }

    impl<'a> Layouter<'a> {
        fn new(hdc: Hdc, fonts: &'a [Hfont; FONT_COUNT], page: &PageSetup) -> Self {
            let metrics = page.metrics();
            let line_h = line_heights(hdc, fonts);
            let content_w = metrics.content_width_px.round().max(80.0) as i32;
            let content_h = metrics.content_height_px.round().max(80.0) as i32;
            Self {
                hdc,
                fonts,
                line_h,
                metrics,
                pages: vec![PageOps::default()],
                y: 0,
                content_w,
                content_h,
            }
        }

        fn new_page(&mut self) {
            if self.y > 0 || !self.pages.last().map(|p| p.texts.is_empty() && p.rects.is_empty()).unwrap_or(true) {
                self.pages.push(PageOps::default());
            }
            self.y = 0;
        }

        fn ensure(&mut self, h: i32) {
            if self.y > 0 && self.y + h > self.content_h {
                self.new_page();
            }
        }

        fn add_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
            if w <= 0 || h <= 0 {
                return;
            }
            if let Some(page) = self.pages.last_mut() {
                page.rects.push(PRect { x, y, w, h, color });
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn add_text(
            &mut self,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            text: impl Into<String>,
            font: usize,
            color: u32,
            align: u32,
            wrap: bool,
        ) {
            if let Some(page) = self.pages.last_mut() {
                page.texts.push(PText {
                    x,
                    y,
                    w: w.max(1),
                    h: h.max(1),
                    text: text.into(),
                    font,
                    color,
                    align,
                    wrap,
                });
            }
        }

        fn measure(&self, font: usize, text: &str, width: i32, wrap: bool) -> i32 {
            measure_text(self.hdc, self.fonts[font], text, width.max(1) as f64, wrap)
        }

        fn layout_block(&mut self, block: &Block) {
            match &block.kind {
                BlockKind::Heading { level, runs } => {
                    let text = runs_plain(runs);
                    if text.trim().is_empty() {
                        return;
                    }
                    let (font, before, after) = match *level {
                        1 => (F_H1, 10, 8),
                        2 => (F_H2, 14, 6),
                        3 => (F_H3, 12, 5),
                        4 => (F_H4, 10, 4),
                        _ => (F_BOLD, 8, 3),
                    };
                    if self.y > 0 {
                        self.y += before;
                    }
                    let h = self.measure(font, &text, self.content_w, true).max(self.line_h[font]);
                    self.ensure(h);
                    let align = align_flags(block.align);
                    self.add_text(0, self.y, self.content_w, h, text, font, C_TEXT, align, true);
                    self.y += h + after;
                }
                BlockKind::Paragraph { runs } => {
                    let text = runs_plain(runs);
                    if text.trim().is_empty() {
                        return;
                    }
                    let h = self.measure(F_BODY, &text, self.content_w, true).max(self.line_h[F_BODY]);
                    self.ensure(h);
                    let align = align_flags(block.align);
                    self.add_text(0, self.y, self.content_w, h, text, F_BODY, C_TEXT, align, true);
                    self.y += h + sp(8);
                }
                BlockKind::Quote { runs } => {
                    let text = runs_plain(runs);
                    if text.trim().is_empty() {
                        return;
                    }
                    let box_x = 4;
                    let box_w = (self.content_w - box_x).max(40);
                    let pad_x = 12;
                    let pad_y = 8;
                    let inner_w = (box_w - pad_x - 12).max(20);
                    let th = self.measure(F_BODY, &text, inner_w, true).max(self.line_h[F_BODY]);
                    let box_h = th + pad_y * 2;
                    self.ensure(box_h);
                    let top = self.y;
                    self.add_rect(box_x, top, box_w, box_h, C_QUOTE_BG);
                    self.add_rect(box_x, top, 3, box_h, C_QUOTE_BAR);
                    self.add_text(
                        box_x + pad_x,
                        top + pad_y,
                        inner_w,
                        th,
                        text,
                        F_BODY,
                        C_TEXT,
                        DT_LEFT,
                        true,
                    );
                    self.y = top + box_h + sp(8);
                }
                BlockKind::Code { lang, text } => {
                    let mut rows: Vec<(String, usize, u32)> = Vec::new();
                    if !lang.trim().is_empty() {
                        rows.push((format!("代码 · {}", lang.trim()), F_SMALL, C_MUTED));
                    }
                    for line in text.split('\n') {
                        rows.push((line.trim_end_matches('\r').to_string(), F_CODE, C_CODE_TEXT));
                    }
                    self.layout_code_rows(rows);
                }
                BlockKind::Mermaid { code } => {
                    let mut rows: Vec<(String, usize, u32)> =
                        vec![("Mermaid 图".to_string(), F_SMALL, C_MUTED)];
                    for line in code.split('\n') {
                        rows.push((line.trim_end_matches('\r').to_string(), F_CODE, C_CODE_TEXT));
                    }
                    self.layout_code_rows(rows);
                }
                BlockKind::List { ordered, start, items } => {
                    for (idx, item) in items.iter().enumerate() {
                        let text = runs_plain(&item.runs);
                        let indent = 10 + item.level.min(6) as i32 * 18;
                        let marker = if *ordered {
                            format!("{}. ", item.number.unwrap_or(start.saturating_add(idx as u64)))
                        } else {
                            "• ".to_string()
                        };
                        let mh = self.measure(F_BOLD, &marker, 60, false);
                        let marker_w = self.text_width(F_BOLD, &marker).max(14);
                        let text_x = (indent + marker_w + 4).min(self.content_w - 30);
                        let tw = (self.content_w - text_x).max(30);
                        let th = if text.trim().is_empty() {
                            self.line_h[F_BODY]
                        } else {
                            self.measure(F_BODY, &text, tw, true).max(self.line_h[F_BODY])
                        };
                        let row_h = th.max(self.line_h[F_BOLD]).max(mh.min(self.line_h[F_BOLD]));
                        self.ensure(row_h + 3);
                        let top = self.y;
                        self.add_text(indent, top, marker_w + 4, self.line_h[F_BOLD], marker, F_BOLD, C_TEXT, DT_LEFT, false);
                        if !text.trim().is_empty() {
                            self.add_text(text_x, top, tw, th, text, F_BODY, C_TEXT, DT_LEFT, true);
                        }
                        self.y = top + row_h + 3;
                    }
                    self.y += 5;
                }
                BlockKind::Table(table) => self.layout_table(table),
                BlockKind::Rule => {
                    self.ensure(18);
                    let top = self.y;
                    self.y += 7;
                    self.add_rect(0, top + 7, self.content_w, 1, C_RULE);
                    self.y = top + 16;
                }
                BlockKind::Math { latex, .. } => {
                    let text = latex_plain(latex.trim());
                    if text.trim().is_empty() {
                        return;
                    }
                    let h = self.measure(F_MATH, &text, self.content_w, true).max(self.line_h[F_MATH]);
                    self.ensure(h + 8);
                    self.add_text(0, self.y, self.content_w, h, text, F_MATH, C_TEXT, DT_CENTER, true);
                    self.y += h + 10;
                }
                BlockKind::Image { alt, .. } => {
                    let label = if alt.trim().is_empty() {
                        "[图片]".to_string()
                    } else {
                        format!("[图片] {}", alt.trim())
                    };
                    let h = self.measure(F_SMALL, &label, self.content_w, true).max(self.line_h[F_SMALL]);
                    self.ensure(h + 6);
                    self.add_text(0, self.y + 3, self.content_w, h, label, F_SMALL, C_MUTED, DT_CENTER, true);
                    self.y += h + 10;
                }
                BlockKind::RawHtml { html } => {
                    let text = strip_html(html);
                    let text = text.trim();
                    if text.is_empty() {
                        return;
                    }
                    let h = self.measure(F_BODY, text, self.content_w, true).max(self.line_h[F_BODY]);
                    self.ensure(h);
                    self.add_text(0, self.y, self.content_w, h, text, F_BODY, C_TEXT, DT_LEFT, true);
                    self.y += h + 8;
                }
            }
        }

        fn text_width(&self, font: usize, text: &str) -> i32 {
            let old = unsafe { SelectObject(self.hdc, self.fonts[font]) };
            let w = wide_len(text);
            let mut size = Size { cx: 0, cy: 0 };
            unsafe {
                GetTextExtentPoint32W(self.hdc, w.as_ptr(), w.len() as i32, &mut size);
                SelectObject(self.hdc, old);
            }
            size.cx.max(1)
        }

        fn layout_code_rows(&mut self, rows: Vec<(String, usize, u32)>) {
            if rows.is_empty() {
                return;
            }
            let pad = 10;
            let inner_w = (self.content_w - pad * 2).max(30);
            let mut idx = 0usize;
            while idx < rows.len() {
                if self.y > 0 && self.y + pad * 2 + self.line_h[F_CODE] > self.content_h {
                    self.new_page();
                }
                let box_top = self.y;
                let mut cursor = box_top + pad;
                let mut drew = false;
                while idx < rows.len() {
                    let (line, font, color) = &rows[idx];
                    let probe = if line.is_empty() { " " } else { line.as_str() };
                    let h = self
                        .measure(*font, probe, inner_w, true)
                        .max(self.line_h[*font]);
                    if drew && cursor + h + pad > self.content_h {
                        break;
                    }
                    if line.is_empty() {
                        cursor += h;
                    } else {
                        self.add_text(pad, cursor, inner_w, h, line.clone(), *font, *color, DT_LEFT, true);
                        cursor += h;
                    }
                    idx += 1;
                    drew = true;
                    if cursor + pad > self.content_h {
                        break;
                    }
                }
                let box_h = (cursor + pad - box_top).max(pad * 2 + self.line_h[F_CODE]);
                self.add_rect(0, box_top, self.content_w, box_h, C_CODE_BG);
                self.add_rect(0, box_top, self.content_w, 1, C_CODE_BORDER);
                self.add_rect(0, box_top + box_h - 1, self.content_w, 1, C_CODE_BORDER);
                self.add_rect(0, box_top, 1, box_h, C_CODE_BORDER);
                self.add_rect(self.content_w - 1, box_top, 1, box_h, C_CODE_BORDER);
                self.y = box_top + box_h + 8;
                if idx < rows.len() {
                    self.new_page();
                }
            }
        }

        fn table_col_widths(&self, table: &TableBlock, cols: usize) -> Vec<i32> {
            let mut weights = vec![3.0f64; cols];
            let mut scan = |runs: &Vec<Vec<Run>>| {
                for (i, cell) in runs.iter().enumerate() {
                    if i >= cols {
                        break;
                    }
                    let txt = runs_plain(cell);
                    let w: f64 = txt
                        .chars()
                        .map(|c| if c.is_ascii() { 0.58 } else { 1.0 })
                        .sum::<f64>()
                        .clamp(2.0, 26.0);
                    if w > weights[i] {
                        weights[i] = w;
                    }
                }
            };
            scan(&table.header);
            for row in &table.rows {
                scan(row);
            }
            let sum: f64 = weights.iter().sum::<f64>().max(0.1);
            let mut widths: Vec<i32> = weights
                .iter()
                .map(|w| ((self.content_w as f64 * w / sum).floor() as i32).max(28))
                .collect();
            let mut used: i32 = widths.iter().sum();
            if let Some(last) = widths.last_mut() {
                *last = (*last + (self.content_w - used)).max(28);
            }
            used = widths.iter().sum();
            if used > self.content_w {
                let extra = used - self.content_w;
                if let Some(last) = widths.last_mut() {
                    *last = (*last - extra).max(28);
                }
            }
            widths
        }

        fn table_row_height(&self, cells: &[Vec<Run>], widths: &[i32], header: bool) -> i32 {
            let font = if header { F_BOLD } else { F_BODY };
            let mut max_h = self.line_h[font];
            for (i, width) in widths.iter().enumerate() {
                let text = cells.get(i).map(|c| runs_plain(c)).unwrap_or_default();
                let probe = if text.is_empty() { " " } else { text.as_str() };
                let h = self.measure(font, probe, (*width - 12).max(10), true);
                if h > max_h {
                    max_h = h;
                }
            }
            max_h + 12
        }

        fn draw_table_row(
            &mut self,
            cells: &[Vec<Run>],
            widths: &[i32],
            aligns: &[Align],
            header: bool,
            stripe: bool,
        ) -> i32 {
            let row_h = self.table_row_height(cells, widths, header);
            let top = self.y;
            if header || stripe {
                self.add_rect(
                    0,
                    top,
                    self.content_w,
                    row_h,
                    if header { C_TABLE_HEAD } else { C_TABLE_STRIPE },
                );
            }
            let mut x = 0;
            for (i, width) in widths.iter().enumerate() {
                let text = cells.get(i).map(|c| runs_plain(c)).unwrap_or_default();
                let align = align_flags(*aligns.get(i).unwrap_or(&Align::Left));
                let font = if header { F_BOLD } else { F_BODY };
                if !text.is_empty() {
                    let th = self.measure(font, &text, (*width - 12).max(10), true);
                    self.add_text(x + 6, top + 6, (*width - 12).max(10), th, text, font, C_TEXT, align, true);
                }
                x += *width;
            }
            // Grid lines: horizontal top/bottom + vertical separators.
            self.add_rect(0, top, self.content_w, 1, C_TABLE_BORDER);
            self.add_rect(0, top + row_h - 1, self.content_w, 1, C_TABLE_BORDER);
            let mut vx = 0;
            for (i, width) in widths.iter().enumerate() {
                if i > 0 {
                    self.add_rect(vx, top, 1, row_h, C_TABLE_BORDER);
                }
                vx += *width;
            }
            self.add_rect(self.content_w - 1, top, 1, row_h, C_TABLE_BORDER);
            self.y = top + row_h;
            row_h
        }

        fn layout_table(&mut self, table: &TableBlock) {
            let cols = table
                .header
                .len()
                .max(table.rows.iter().map(|r| r.len()).max().unwrap_or(0))
                .max(1);
            if table.header.is_empty() && table.rows.is_empty() {
                return;
            }
            let widths = self.table_col_widths(table, cols);
            let mut aligns = table.aligns.clone();
            while aligns.len() < cols {
                aligns.push(Align::Left);
            }

            if !table.header.is_empty() {
                let hh = self.table_row_height(&table.header, &widths, true);
                self.ensure(hh);
                self.draw_table_row(&table.header, &widths, &aligns, true, false);
            }
            for (ri, row) in table.rows.iter().enumerate() {
                let rh = self.table_row_height(row, &widths, false);
                if self.y > 0 && self.y + rh > self.content_h {
                    self.new_page();
                    if !table.header.is_empty() {
                        self.draw_table_row(&table.header, &widths, &aligns, true, false);
                    }
                }
                self.draw_table_row(row, &widths, &aligns, false, ri % 2 == 1);
            }
            self.y += 8;
        }
    }

    fn layout_document(hdc: Hdc, fonts: &[Hfont; FONT_COUNT], doc: &Document, page: &PageSetup) -> Layout {
        let mut lay = Layouter::new(hdc, fonts, page);
        for block in &doc.blocks {
            lay.layout_block(block);
        }
        Layout {
            pages: lay.pages,
            line_h: lay.line_h,
            metrics: lay.metrics,
        }
    }

    fn footer_y(metrics: &PageMetrics, footer_h: i32) -> i32 {
        let content_bottom = metrics.margin_top_px + metrics.content_height_px;
        let centered = content_bottom + (metrics.margin_bottom_px - footer_h as f32) / 2.0;
        let max_y = metrics.height_px - footer_h as f32 - 4.0;
        centered
            .max(content_bottom + 4.0)
            .min(max_y)
            .round()
            .max(0.0) as i32
    }

    // -----------------------------------------------------------------------
    // Drawing
    // -----------------------------------------------------------------------

    fn draw_page(
        hdc: Hdc,
        fonts: &[Hfont; FONT_COUNT],
        line_h: &[i32; FONT_COUNT],
        page: &PageOps,
        metrics: &PageMetrics,
        page_no: usize,
        total_pages: usize,
    ) {
        let ox = metrics.margin_left_px.round() as i32;
        let oy = metrics.margin_top_px.round() as i32;
        unsafe {
            SetBkMode(hdc, TRANSPARENT);
        }
        for rect in &page.rects {
            let r = Rect {
                left: ox + rect.x,
                top: oy + rect.y,
                right: ox + rect.x + rect.w,
                bottom: oy + rect.y + rect.h,
            };
            let brush = unsafe { CreateSolidBrush(rect.color) };
            if brush != 0 {
                unsafe {
                    FillRect(hdc, &r, brush);
                    DeleteObject(brush);
                }
            }
        }
        for txt in &page.texts {
            let font = fonts[txt.font];
            let old = unsafe { SelectObject(hdc, font) };
            unsafe {
                SetTextColor(hdc, txt.color);
            }
            let mut r = Rect {
                left: ox + txt.x,
                top: oy + txt.y,
                right: ox + txt.x + txt.w,
                bottom: oy + txt.y + txt.h,
            };
            let w = wide_len(&txt.text);
            let flags = TT_NOPREFIX
                | txt.align
                | if txt.wrap { DT_WORDBREAK } else { DT_SINGLELINE };
            unsafe {
                DrawTextW(hdc, w.as_ptr(), w.len() as i32, &mut r, flags);
                SelectObject(hdc, old);
            }
        }
        // Footer page number inside the bottom margin.
        let footer = format!("第 {} / {} 页", page_no + 1, total_pages);
        let fh = line_h[F_FOOTER];
        let fy = footer_y(metrics, fh);
        let old = unsafe { SelectObject(hdc, fonts[F_FOOTER]) };
        unsafe {
            SetTextColor(hdc, C_MUTED);
        }
        let mut r = Rect {
            left: ox,
            top: fy,
            right: ox + metrics.content_width_px.round() as i32,
            bottom: fy + fh,
        };
        let w = wide_len(&footer);
        unsafe {
            DrawTextW(
                hdc,
                w.as_ptr(),
                w.len() as i32,
                &mut r,
                TT_NOPREFIX | DT_CENTER | DT_SINGLELINE,
            );
            SelectObject(hdc, old);
        }
    }

    // -----------------------------------------------------------------------
    // Printer DC creation and job execution
    // -----------------------------------------------------------------------

    fn paper_code(size: SizeKey) -> i16 {
        match size {
            SizeKey::A4 => 9,
            SizeKey::Letter => 1,
            SizeKey::A5 => 11,
        }
    }

    /// Creates a printer DC configured with the document's paper size and
    /// orientation.  Returns the DC plus the DEVMODE buffer keeping it alive
    /// (the buffer only needs to outlive CreateDCW).
    fn create_printer_dc(printer: &str, page: &PageSetup) -> Result<Hdc, String> {
        let device = wide(printer);
        let mut devmode: Vec<u8> = Vec::new();
        let mut dm_ptr: *const u8 = std::ptr::null();
        let needed = unsafe {
            DocumentPropertiesW(
                0,
                device.as_ptr(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
            )
        };
        if needed > 0 {
            devmode = vec![0u8; needed as usize];
            let got = unsafe {
                DocumentPropertiesW(
                    0,
                    device.as_ptr(),
                    std::ptr::null(),
                    devmode.as_mut_ptr(),
                    std::ptr::null(),
                    DM_OUT_BUFFER,
                )
            };
            if got >= 0 && devmode.len() >= 92 {
                unsafe {
                    let fields = devmode.as_mut_ptr().add(72) as *mut u32;
                    *fields |= DM_ORIENTATION | DM_PAPERSIZE;
                    *(devmode.as_mut_ptr().add(76) as *mut i16) =
                        if page.landscape { 2 } else { 1 };
                    *(devmode.as_mut_ptr().add(78) as *mut i16) = paper_code(page.size);
                }
                dm_ptr = devmode.as_ptr();
            }
        }
        let driver = wide("WINSPOOL");
        let mut hdc = unsafe {
            CreateDCW(
                driver.as_ptr(),
                device.as_ptr(),
                std::ptr::null(),
                dm_ptr as *const c_void,
            )
        };
        if hdc == 0 {
            hdc = unsafe {
                CreateDCW(driver.as_ptr(), device.as_ptr(), std::ptr::null(), std::ptr::null())
            };
        }
        if hdc == 0 {
            Err(format!("无法打开打印机“{}”，请检查打印机是否可用", printer))
        } else {
            Ok(hdc)
        }
    }

    fn setup_mapping(hdc: Hdc, metrics: &PageMetrics) {
        let mut phys_w = unsafe { GetDeviceCaps(hdc, PHYSICALWIDTH) };
        let mut phys_h = unsafe { GetDeviceCaps(hdc, PHYSICALHEIGHT) };
        if phys_w <= 0 || phys_h <= 0 {
            phys_w = unsafe { GetDeviceCaps(hdc, HORZRES) }.max(1);
            phys_h = unsafe { GetDeviceCaps(hdc, VERRES) }.max(1);
        }
        let off_x = unsafe { GetDeviceCaps(hdc, PHYSICALOFFSETX) }.max(0);
        let off_y = unsafe { GetDeviceCaps(hdc, PHYSICALOFFSETY) }.max(0);
        unsafe {
            SetMapMode(hdc, MM_ANISOTROPIC);
            SetWindowExtEx(
                hdc,
                metrics.width_px.round().max(1.0) as i32,
                metrics.height_px.round().max(1.0) as i32,
                std::ptr::null_mut(),
            );
            SetViewportExtEx(hdc, phys_w, phys_h, std::ptr::null_mut());
            SetViewportOrgEx(hdc, -off_x, -off_y, std::ptr::null_mut());
        }
    }

    pub fn page_count(doc: &Document, page: &PageSetup) -> usize {
        let hdc = unsafe { CreateCompatibleDC(0) };
        if hdc == 0 {
            return 1;
        }
        let fonts = create_fonts();
        let layout = layout_document(hdc, &fonts, doc, page);
        let count = layout.pages.len().max(1);
        delete_fonts(&fonts);
        unsafe {
            DeleteDC(hdc);
        }
        count
    }

    pub fn print_document(
        doc: &Document,
        title: &str,
        page: &PageSetup,
        printer: &str,
        copies: u32,
        range: &str,
        output_path: Option<&Path>,
    ) -> Result<usize, String> {
        let printer = printer.trim();
        if printer.is_empty() {
            return Err("未找到打印机，请先在系统中安装或连接打印机".to_string());
        }
        if copies == 0 || copies > 99 {
            return Err("份数应为 1–99".to_string());
        }

        // Paginate with a 96-dpi memory DC so layout is independent of the
        // printer driver's DPI.
        let mem = unsafe { CreateCompatibleDC(0) };
        if mem == 0 {
            return Err("无法初始化打印排版".to_string());
        }
        let measure_fonts = create_fonts();
        let layout = layout_document(mem, &measure_fonts, doc, page);
        delete_fonts(&measure_fonts);
        unsafe {
            DeleteDC(mem);
        }
        let total_pages = layout.pages.len().max(1);
        let selected = parse_page_range(range, total_pages)?;
        if selected.is_empty() {
            return Err("页码范围无效".to_string());
        }

        let hdc = create_printer_dc(printer, page)?;
        setup_mapping(hdc, &layout.metrics);
        let fonts = create_fonts();

        let doc_name_w = wide(if title.trim().is_empty() { "DocLite 文档" } else { title });
        let output_w = output_path.map(|p| wide(&p.to_string_lossy()));
        let di = DocInfoW {
            cb_size: std::mem::size_of::<DocInfoW>() as i32,
            doc_name: doc_name_w.as_ptr(),
            output: output_w.as_ref().map(|w| w.as_ptr()).unwrap_or(std::ptr::null()),
            datatype: std::ptr::null(),
            fw_type: 0,
        };
        let job = unsafe { StartDocW(hdc, &di) };
        if job <= 0 {
            delete_fonts(&fonts);
            unsafe {
                DeleteDC(hdc);
            }
            return Err(format!("无法启动打印任务（打印机：{}）", printer));
        }

        let mut result: Result<usize, String> = Ok(selected.len() * copies as usize);
        'copies: for _ in 0..copies {
            for &page_idx in &selected {
                let started = unsafe { StartPage(hdc) };
                if started <= 0 {
                    result = Err("打印失败：无法开始页面".to_string());
                    break 'copies;
                }
                draw_page(
                    hdc,
                    &fonts,
                    &layout.line_h,
                    &layout.pages[page_idx],
                    &layout.metrics,
                    page_idx,
                    total_pages,
                );
                let ended = unsafe { EndPage(hdc) };
                if ended <= 0 {
                    result = Err("打印失败：页面提交失败".to_string());
                    break 'copies;
                }
            }
        }

        if result.is_ok() {
            let ended = unsafe { EndDoc(hdc) };
            if ended <= 0 {
                result = Err("打印失败：打印任务提交失败".to_string());
            }
        } else {
            unsafe {
                AbortDoc(hdc);
            }
        }

        delete_fonts(&fonts);
        unsafe {
            DeleteDC(hdc);
        }
        result
    }
}
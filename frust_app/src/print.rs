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

// ---------------------------------------------------------------------------
// Print options & printer details (mirrors the classic print dialog)
// ---------------------------------------------------------------------------

/// Detailed information shown under the printer selector.
#[derive(Clone, Default)]
pub struct PrinterDetails {
    pub status: String,
    pub driver: String,
    pub port: String,
    pub location: String,
    pub comment: String,
    /// Paper sources as `(name, DEVMODE dmDefaultSource id)`.
    pub paper_sources: Vec<(String, u16)>,
    pub duplex_capable: bool,
}

/// Full set of controls exposed by the print settings dialog.
#[derive(Clone, Debug)]
pub struct PrintOptions<'a> {
    pub copies: u32,
    pub range: &'a str,
    pub collate: bool,
    pub pages_per_sheet: usize,
    /// 0 = left to right, 1 = top to bottom, 2 = repeat each page.
    pub page_order: u8,
    pub separator: bool,
    pub mirror: bool,
    pub duplex: bool,
    /// DEVMODE `dmDefaultSource` paper-source id; 0 keeps the driver default.
    pub paper_source: u16,
    /// 0 = all pages in range, 1 = odd pages, 2 = even pages.
    pub odd_even: u8,
    pub fit_to_page: bool,
    pub output_path: Option<&'a std::path::Path>,
}

impl<'a> PrintOptions<'a> {
    pub fn new(range: &'a str) -> Self {
        Self {
            copies: 1,
            range,
            collate: true,
            pages_per_sheet: 1,
            page_order: 0,
            separator: false,
            mirror: false,
            duplex: false,
            paper_source: 0,
            odd_even: 0,
            fit_to_page: false,
            output_path: None,
        }
    }
}

/// Parses one 1-based page token: `3`, `p3`, `s1p3`, or `s2p1` (section is
/// accepted leniently; DocLite documents have a single section).
fn parse_page_token(tok: &str) -> Result<usize, String> {
    let t = tok.trim();
    let low = t.to_ascii_lowercase();
    if let Some(rest) = low.strip_prefix('p') {
        return rest
            .parse::<usize>()
            .map_err(|_| "页码范围无效".to_string());
    }
    if let Some(rest) = low.strip_prefix('s') {
        if let Some((_sec, page)) = rest.split_once('p') {
            return page
                .parse::<usize>()
                .map_err(|_| "页码范围无效".to_string());
        }
        return Err("页码范围无效".to_string());
    }
    t.parse::<usize>().map_err(|_| "页码范围无效".to_string())
}

/// Parse a 1-based page range ("1-3, 5"; also accepts `s2p1` tokens). An empty
/// string means all pages.
pub fn parse_page_range(spec: &str, total: usize) -> Result<Vec<usize>, String> {
    let s = spec.trim();
    if s.is_empty() || s == "全部" || s.eq_ignore_ascii_case("all") {
        return Ok((0..total).collect());
    }
    let normalized = s
        .replace('，', ",")
        .replace('；', ",")
        .replace(';', ",");
    let mut pages: Vec<usize> = Vec::new();
    for part in normalized.split(|c| c == ',' || c == ' ' || c == '\t' || c == '\n') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (from, to) = if let Some((a, b)) = part.split_once('-') {
            let a = parse_page_token(a)?;
            let b = parse_page_token(b)?;
            if a == 0 || b < a {
                return Err("页码范围无效".to_string());
            }
            (a, b)
        } else {
            let n = parse_page_token(part)?;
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
pub fn printer_details(printer: &str) -> PrinterDetails {
    imp::printer_details(printer)
}

#[cfg(not(windows))]
pub fn printer_details(_printer: &str) -> PrinterDetails {
    PrinterDetails::default()
}

#[cfg(windows)]
pub fn show_printer_properties(printer: &str) {
    imp::show_printer_properties(printer);
}

#[cfg(not(windows))]
pub fn show_printer_properties(_printer: &str) {}

#[cfg(windows)]
pub fn print_document_with(
    doc: &Document,
    title: &str,
    page: &PageSetup,
    printer: &str,
    opts: &PrintOptions<'_>,
) -> Result<usize, String> {
    imp::print_document_with(doc, title, page, printer, opts)
}

#[cfg(not(windows))]
pub fn print_document_with(
    _doc: &Document,
    _title: &str,
    _page: &PageSetup,
    _printer: &str,
    _opts: &PrintOptions<'_>,
) -> Result<usize, String> {
    Err("当前系统不支持直接打印".to_string())
}

/// Convenience wrapper used by the CLI helper: simple copies + range + file.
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
    let mut opts = PrintOptions::new(range);
    opts.copies = copies;
    opts.output_path = output_path;
    imp::print_document_with(doc, title, page, printer, &opts)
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
    use super::{parse_page_range, runs_plain, strip_html, latex_plain, PrintOptions, PrinterDetails};
    use crate::markdown::{Align, Block, BlockKind, Document, Run, TableBlock};
    use crate::model::{PageMetrics, PageSetup, SizeKey};
    use std::ffi::c_void;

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

    #[repr(C)]
    struct PrinterInfo2W {
        server_name: *mut u16,
        printer_name: *mut u16,
        share_name: *mut u16,
        port_name: *mut u16,
        driver_name: *mut u16,
        comment: *mut u16,
        location: *mut u16,
        dev_mode: *mut c_void,
        sep_file: *mut u16,
        print_processor: *mut u16,
        datatype: *mut u16,
        parameters: *mut u16,
        security_descriptor: *mut c_void,
        attributes: u32,
        priority: u32,
        default_priority: u32,
        start_time: u32,
        until_time: u32,
        status: u32,
        c_jobs: u32,
        average_ppm: u32,
    }

    #[repr(C)]
    struct Xform {
        e_m11: f32,
        e_m12: f32,
        e_m21: f32,
        e_m22: f32,
        e_dx: f32,
        e_dy: f32,
    }

    const DC_PAPERSOURCE: u16 = 1;
    const DC_PAPERNAMES: u16 = 16;
    const DC_DUPLEX: u16 = 7;
    const DM_IN_BUFFER: u32 = 8;
    const DM_IN_PROMPT: u32 = 4;
    const DM_DEFAULTSOURCE: u32 = 0x0000_0200;
    const DM_DUPLEX: u32 = 0x0000_1000;
    const GM_ADVANCED: i32 = 2;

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
        fn SetGraphicsMode(hdc: Hdc, mode: i32) -> i32;
        fn SetWorldTransform(hdc: Hdc, xform: *const Xform) -> Bool;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> isize;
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
            printer: Handle,
            device: *const u16,
            dev_mode_out: *mut u8,
            dev_mode_in: *const u8,
            mode: u32,
        ) -> i32;
        fn OpenPrinterW(
            name: *const u16,
            printer: *mut Handle,
            defaults: *const c_void,
        ) -> Bool;
        fn ClosePrinter(printer: Handle) -> Bool;
        fn GetPrinterW(
            printer: Handle,
            level: u32,
            buffer: *mut u8,
            cb_buf: u32,
            needed: *mut u32,
        ) -> Bool;
        fn DeviceCapabilitiesW(
            device: *const u16,
            port: *const u16,
            capability: u16,
            output: *mut u16,
            dev_mode: *const c_void,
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

    fn status_text(status: u32) -> String {
        if status == 0 {
            return "空闲".to_string();
        }
        let flags: [(u32, &str); 21] = [
            (0x0000_0001, "已暂停"),
            (0x0000_0002, "错误"),
            (0x0000_0004, "正在删除"),
            (0x0000_0008, "卡纸"),
            (0x0000_0010, "缺纸"),
            (0x0000_0020, "需要手动进纸"),
            (0x0000_0040, "纸张问题"),
            (0x0000_0080, "脱机"),
            (0x0000_0100, "I/O 活动"),
            (0x0000_0200, "忙碌"),
            (0x0000_0400, "正在打印"),
            (0x0000_0800, "输出纸盒已满"),
            (0x0000_1000, "不可用"),
            (0x0000_2000, "正在处理"),
            (0x0000_4000, "正在初始化"),
            (0x0000_8000, "正在预热"),
            (0x0001_0000, "墨粉不足"),
            (0x0002_0000, "墨粉耗尽"),
            (0x0004_0000, "页面输出错误"),
            (0x0008_0000, "需要用户干预"),
            (0x0100_0000, "内存不足"),
        ];
        let mut parts = Vec::new();
        for (bit, label) in flags {
            if status & bit != 0 {
                parts.push(label.to_string());
            }
        }
        if parts.is_empty() {
            "空闲".to_string()
        } else {
            parts.join(" / ")
        }
    }

    fn printer_paper_sources(device: &str, port: &str) -> Vec<(String, u16)> {
        let dev_w = wide(device);
        let port_w = wide(port);
        let mut out = Vec::new();
        let count = unsafe {
            DeviceCapabilitiesW(
                dev_w.as_ptr(),
                port_w.as_ptr(),
                DC_PAPERSOURCE,
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if count > 0 && count < 512 {
            let mut ids = vec![0u16; count as usize];
            let got = unsafe {
                DeviceCapabilitiesW(
                    dev_w.as_ptr(),
                    port_w.as_ptr(),
                    DC_PAPERSOURCE,
                    ids.as_mut_ptr(),
                    std::ptr::null(),
                )
            };
            if got > 0 {
                let name_count = unsafe {
                    DeviceCapabilitiesW(
                        dev_w.as_ptr(),
                        port_w.as_ptr(),
                        DC_PAPERNAMES,
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    )
                };
                let mut names: Vec<String> = Vec::new();
                if name_count > 0 && name_count < 512 {
                    let mut buf = vec![0u16; (name_count as usize) * 64];
                    let ngot = unsafe {
                        DeviceCapabilitiesW(
                            dev_w.as_ptr(),
                            port_w.as_ptr(),
                            DC_PAPERNAMES,
                            buf.as_mut_ptr(),
                            std::ptr::null(),
                        )
                    };
                    if ngot > 0 {
                        for i in 0..name_count as usize {
                            let start = i * 64;
                            if start + 64 > buf.len() {
                                break;
                            }
                            let slice = &buf[start..start + 64];
                            let len = slice.iter().position(|&c| c == 0).unwrap_or(64);
                            names.push(String::from_utf16_lossy(&slice[..len]).trim().to_string());
                        }
                    }
                }
                for (i, &id) in ids.iter().take(got as usize).enumerate() {
                    let name = names
                        .get(i)
                        .filter(|n| !n.is_empty())
                        .cloned()
                        .unwrap_or_else(|| format!("纸盒 {}", i + 1));
                    if !out.iter().any(|(n, _)| n == &name) {
                        out.push((name, id));
                    }
                }
            }
        }
        out
    }

    pub fn printer_details(printer: &str) -> PrinterDetails {
        let mut details = PrinterDetails::default();
        details.status = "未知".to_string();
        if printer.trim().is_empty() {
            details.status = "—".to_string();
            return details;
        }
        let name_w = wide(printer);
        let mut handle: Handle = 0;
        let ok = unsafe { OpenPrinterW(name_w.as_ptr(), &mut handle, std::ptr::null()) };
        if ok != 0 && handle != 0 {
            let mut needed: u32 = 0;
            unsafe {
                GetPrinterW(handle, 2, std::ptr::null_mut(), 0, &mut needed);
            }
            if needed > 0 {
                let mut buf = vec![0u8; needed as usize];
                let got = unsafe {
                    GetPrinterW(handle, 2, buf.as_mut_ptr(), needed, &mut needed)
                };
                if got != 0 {
                    let info = unsafe {
                        std::ptr::read_unaligned(buf.as_ptr() as *const PrinterInfo2W)
                    };
                    details.driver = from_wide_ptr(info.driver_name);
                    details.port = from_wide_ptr(info.port_name);
                    details.location = from_wide_ptr(info.location);
                    details.comment = from_wide_ptr(info.comment);
                    details.status = status_text(info.status);
                }
            }
            unsafe {
                ClosePrinter(handle);
            }
        }
        if details.status.is_empty() {
            details.status = "空闲".to_string();
        }
        let dev_w = wide(printer);
        let port_w = wide(&details.port);
        let dup = unsafe {
            DeviceCapabilitiesW(
                dev_w.as_ptr(),
                port_w.as_ptr(),
                DC_DUPLEX,
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        details.duplex_capable = dup > 0;
        details.paper_sources = printer_paper_sources(printer, &details.port);
        details
    }

    pub fn show_printer_properties(printer: &str) {
        if printer.trim().is_empty() {
            return;
        }
        let device = wide(printer);
        let mut handle: Handle = 0;
        let opened = unsafe { OpenPrinterW(device.as_ptr(), &mut handle, std::ptr::null()) != 0 && handle != 0 };
        let hprinter = if opened { handle } else { 0 };
        let needed = unsafe {
            DocumentPropertiesW(
                0,
                hprinter,
                device.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
            )
        };
        if needed <= 0 {
            if opened {
                unsafe { ClosePrinter(handle) };
            }
            return;
        }
        let mut dm = vec![0u8; needed as usize];
        let got = unsafe {
            DocumentPropertiesW(
                0,
                hprinter,
                device.as_ptr(),
                dm.as_mut_ptr(),
                std::ptr::null(),
                DM_OUT_BUFFER,
            )
        };
        if got < 0 {
            if opened {
                unsafe { ClosePrinter(handle) };
            }
            return;
        }
        let hwnd = unsafe { GetForegroundWindow() };
        let mut out = vec![0u8; needed as usize];
        // DM_IN_PROMPT displays the selected printer driver's own Print Setup
        // property sheet; DM_IN_BUFFER seeds it with the current DEVMODE and
        // DM_OUT_BUFFER writes the user's choices back into `out`.
        unsafe {
            DocumentPropertiesW(
                hwnd,
                hprinter,
                device.as_ptr(),
                out.as_mut_ptr(),
                dm.as_ptr(),
                DM_IN_PROMPT | DM_IN_BUFFER | DM_OUT_BUFFER,
            );
        }
        if opened {
            unsafe { ClosePrinter(handle) };
        }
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
    #[allow(unused_assignments)]
    fn create_printer_dc(printer: &str, page: &PageSetup, opts: &PrintOptions<'_>) -> Result<Hdc, String> {
        let device = wide(printer);
        let mut devmode: Vec<u8> = Vec::new();
        let mut dm_ptr: *const u8 = std::ptr::null();
        let needed = unsafe {
            DocumentPropertiesW(
                0,
                0,
                device.as_ptr(),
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
                    0,
                    device.as_ptr(),
                    devmode.as_mut_ptr(),
                    std::ptr::null(),
                    DM_OUT_BUFFER,
                )
            };
            if got >= 0 && devmode.len() >= 96 {
                unsafe {
                    let fields = devmode.as_mut_ptr().add(72) as *mut u32;
                    *fields |= DM_ORIENTATION | DM_PAPERSIZE;
                    *(devmode.as_mut_ptr().add(76) as *mut i16) =
                        if page.landscape { 2 } else { 1 };
                    *(devmode.as_mut_ptr().add(78) as *mut i16) = paper_code(page.size);
                    if opts.duplex {
                        *fields |= DM_DUPLEX;
                        *(devmode.as_mut_ptr().add(94) as *mut i16) = 2;
                    }
                    if opts.paper_source > 0 {
                        *fields |= DM_DEFAULTSOURCE;
                        *(devmode.as_mut_ptr().add(88) as *mut i16) = opts.paper_source as i16;
                    }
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

    #[derive(Clone, Copy)]
    struct PhysMetrics {
        w: i32,
        h: i32,
        off_x: i32,
        off_y: i32,
    }

    fn setup_mapping(hdc: Hdc, metrics: &PageMetrics) -> PhysMetrics {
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
        PhysMetrics {
            w: phys_w,
            h: phys_h,
            off_x,
            off_y,
        }
    }

    fn tile_grid(n: usize) -> (usize, usize) {
        match n {
            2 => (1, 2),
            4 => (2, 2),
            6 => (2, 3),
            8 => (2, 4),
            16 => (4, 4),
            _ => (1, 1),
        }
    }

    fn slot_position(k: usize, cols: usize, rows: usize, order: u8) -> (usize, usize) {
        if order == 1 {
            (k % rows.max(1), k / rows.max(1))
        } else {
            (k / cols.max(1), k % cols.max(1))
        }
    }

    fn apply_tile_mapping(
        hdc: Hdc,
        metrics: &PageMetrics,
        phys: &PhysMetrics,
        cols: usize,
        rows: usize,
        row: usize,
        col: usize,
        mirror: bool,
    ) {
        let mw = metrics.width_px.round().max(1.0) as i32;
        let mh = metrics.height_px.round().max(1.0) as i32;
        let tile_w = (phys.w as f64 / cols.max(1) as f64).max(1.0);
        let tile_h = (phys.h as f64 / rows.max(1) as f64).max(1.0);
        let x0 = (col as f64 * tile_w).round() as i32;
        let y0 = (row as f64 * tile_h).round() as i32;
        let x1 = (((col + 1) as f64 * tile_w).round() as i32).min(phys.w);
        let y1 = (((row + 1) as f64 * tile_h).round() as i32).min(phys.h);
        let vw = (x1 - x0).max(1);
        let vh = (y1 - y0).max(1);
        unsafe {
            SetWindowExtEx(hdc, mw, mh, std::ptr::null_mut());
            SetViewportExtEx(hdc, vw, vh, std::ptr::null_mut());
            SetViewportOrgEx(hdc, x0 - phys.off_x, y0 - phys.off_y, std::ptr::null_mut());
            if mirror {
                SetGraphicsMode(hdc, GM_ADVANCED);
                let xf = Xform {
                    e_m11: -1.0,
                    e_m12: 0.0,
                    e_m21: 0.0,
                    e_m22: 1.0,
                    e_dx: mw as f32,
                    e_dy: 0.0,
                };
                SetWorldTransform(hdc, &xf);
            }
        }
    }

    fn print_sheet(
        hdc: Hdc,
        fonts: &[Hfont; FONT_COUNT],
        layout: &Layout,
        _page: &PageSetup,
        phys: &PhysMetrics,
        opts: &PrintOptions<'_>,
        total_pages: usize,
        sheet: &[usize],
        cols: usize,
        rows: usize,
        per_sheet: usize,
    ) -> Result<(), String> {
        let started = unsafe { StartPage(hdc) };
        if started <= 0 {
            return Err("打印失败：无法开始页面".to_string());
        }
        for k in 0..per_sheet {
            let page_idx = sheet.get(k).copied().unwrap_or(usize::MAX);
            if page_idx == usize::MAX || page_idx >= layout.pages.len() {
                continue;
            }
            let (row, col) = slot_position(k, cols, rows, opts.page_order);
            apply_tile_mapping(hdc, &layout.metrics, phys, cols, rows, row, col, opts.mirror);
            draw_page(
                hdc,
                fonts,
                &layout.line_h,
                &layout.pages[page_idx],
                &layout.metrics,
                page_idx,
                total_pages,
            );
        }
        if opts.separator && per_sheet > 1 {
            let pw = layout.metrics.width_px.round().max(1.0) as i32;
            let ph = layout.metrics.height_px.round().max(1.0) as i32;
            unsafe {
                SetWindowExtEx(hdc, pw, ph, std::ptr::null_mut());
                SetViewportExtEx(hdc, phys.w, phys.h, std::ptr::null_mut());
                SetViewportOrgEx(hdc, -phys.off_x, -phys.off_y, std::ptr::null_mut());
                if opts.mirror {
                    let xf = Xform {
                        e_m11: 1.0,
                        e_m12: 0.0,
                        e_m21: 0.0,
                        e_m22: 1.0,
                        e_dx: 0.0,
                        e_dy: 0.0,
                    };
                    SetWorldTransform(hdc, &xf);
                }
                let brush = CreateSolidBrush(rgb(176, 184, 194));
                for i in 1..cols {
                    let x = pw * i as i32 / cols as i32;
                    let rect = Rect {
                        left: x,
                        top: 0,
                        right: x + 1,
                        bottom: ph,
                    };
                    FillRect(hdc, &rect, brush);
                }
                for i in 1..rows {
                    let y = ph * i as i32 / rows as i32;
                    let rect = Rect {
                        left: 0,
                        top: y,
                        right: pw,
                        bottom: y + 1,
                    };
                    FillRect(hdc, &rect, brush);
                }
                DeleteObject(brush);
            }
        }
        let ended = unsafe { EndPage(hdc) };
        if ended <= 0 {
            return Err("打印失败：页面提交失败".to_string());
        }
        Ok(())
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

    pub fn print_document_with(
        doc: &Document,
        title: &str,
        page: &PageSetup,
        printer: &str,
        opts: &PrintOptions<'_>,
    ) -> Result<usize, String> {
        let printer = printer.trim();
        if printer.is_empty() {
            return Err("未找到打印机，请先在系统中安装或连接打印机".to_string());
        }
        if opts.copies == 0 || opts.copies > 99 {
            return Err("份数应为 1–99".to_string());
        }
        let copies = opts.copies;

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
        let mut selected = parse_page_range(opts.range, total_pages)?;
        match opts.odd_even {
            1 => selected.retain(|idx| idx % 2 == 0),
            2 => selected.retain(|idx| idx % 2 == 1),
            _ => {}
        }
        if selected.is_empty() {
            return Err("所选页码范围中没有可打印的页面".to_string());
        }

        let per_sheet = if matches!(opts.pages_per_sheet, 2 | 4 | 6 | 8 | 16) {
            opts.pages_per_sheet
        } else {
            1
        };
        let (cols, rows) = tile_grid(per_sheet);
        let mut sheets: Vec<Vec<usize>> = Vec::new();
        if per_sheet == 1 {
            for &p in &selected {
                sheets.push(vec![p]);
            }
        } else if opts.page_order == 2 {
            // "Repeat": every page is repeated across all slots on its own sheet.
            for &p in &selected {
                sheets.push(vec![p; per_sheet]);
            }
        } else {
            for chunk in selected.chunks(per_sheet) {
                let mut sheet = chunk.to_vec();
                sheet.resize(per_sheet, usize::MAX);
                sheets.push(sheet);
            }
        }
        if sheets.is_empty() {
            return Err("页码范围无效".to_string());
        }

        let hdc = create_printer_dc(printer, page, opts)?;
        let phys = setup_mapping(hdc, &layout.metrics);
        let fonts = create_fonts();

        let doc_name_w = wide(if title.trim().is_empty() { "DocLite 文档" } else { title });
        let output_w = opts.output_path.map(|p| wide(&p.to_string_lossy()));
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

        let total_sheets = sheets.len() * copies as usize;
        let mut printed_sheets = 0usize;
        let mut failure: Option<String> = None;
        if opts.collate {
            'collated: for _ in 0..copies {
                for sheet in &sheets {
                    if let Err(e) = print_sheet(
                        hdc,
                        &fonts,
                        &layout,
                        page,
                        &phys,
                        opts,
                        total_pages,
                        sheet,
                        cols,
                        rows,
                        per_sheet,
                    ) {
                        failure = Some(e);
                        break 'collated;
                    }
                    printed_sheets += 1;
                }
            }
        } else {
            'grouped: for sheet in &sheets {
                for _ in 0..copies {
                    if let Err(e) = print_sheet(
                        hdc,
                        &fonts,
                        &layout,
                        page,
                        &phys,
                        opts,
                        total_pages,
                        sheet,
                        cols,
                        rows,
                        per_sheet,
                    ) {
                        failure = Some(e);
                        break 'grouped;
                    }
                    printed_sheets += 1;
                }
            }
        }

        let result: Result<usize, String> = if let Some(e) = failure {
            unsafe {
                AbortDoc(hdc);
            }
            Err(e)
        } else {
            let ended = unsafe { EndDoc(hdc) };
            if ended <= 0 {
                Err("打印失败：打印任务提交失败".to_string())
            } else {
                let _ = total_sheets;
                Ok(printed_sheets)
            }
        };

        delete_fonts(&fonts);
        unsafe {
            DeleteDC(hdc);
        }
        result
    }
}
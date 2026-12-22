//! Line icons for the ribbon, title bar and panels. Every glyph is the
//! exact Lucide SVG source used by DocLite 0.47 (`lucide-react` 0.468.0;
//! 24-unit box, round caps/joins; ribbon buttons stroke 1.8, title bar and
//! menu chrome stroke 2.0, the 文件 hamburger 2.4 — see `ui.rs`).

use frust::{IconElement, IconShape as S, StrokedIconSource};

const fn path(d: &'static str) -> IconElement {
    IconElement::stroke(S::Path(d))
}

const fn circle(cx: f64, cy: f64, r: f64) -> IconElement {
    IconElement::stroke(S::Circle { cx, cy, r })
}

const fn rect(x: f64, y: f64, w: f64, h: f64, rx: f64) -> IconElement {
    IconElement::stroke(S::Rect { x, y, w, h, rx })
}

const fn src(elements: &'static [IconElement]) -> StrokedIconSource {
    StrokedIconSource {
        elements,
        design: 24.0,
        stroke_width: 1.8,
    }
}

pub const FOLDER_OPEN: StrokedIconSource = src(&[
    path("m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"),
]);
pub const SAVE: StrokedIconSource = src(&[
    path("M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"),
    path("M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7"),
    path("M7 3v4a1 1 0 0 0 1 1h7"),
]);
pub const UNDO: StrokedIconSource = src(&[
    path("M9 14 4 9l5-5"),
    path("M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11"),
]);
pub const REDO: StrokedIconSource = src(&[
    path("m15 14 5-5-5-5"),
    path("M20 9H9.5A5.5 5.5 0 0 0 4 14.5A5.5 5.5 0 0 0 9.5 20H13"),
]);
pub const MOON: StrokedIconSource = src(&[
    path("M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"),
]);
pub const SUN: StrokedIconSource = src(&[
    circle(12.0, 12.0, 4.0),
    path("M12 2v2"),
    path("M12 20v2"),
    path("m4.93 4.93 1.41 1.41"),
    path("m17.66 17.66 1.41 1.41"),
    path("M2 12h2"),
    path("M20 12h2"),
    path("m6.34 17.66-1.41 1.41"),
    path("m19.07 4.93-1.41 1.41"),
]);
pub const MONITOR: StrokedIconSource = src(&[
    rect(2.0, 3.0, 20.0, 14.0, 2.0),
    path("M8 21L16 21"),
    path("M12 17L12 21"),
]);
pub const EYE: StrokedIconSource = src(&[
    path("M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"),
    circle(12.0, 12.0, 3.0),
]);
pub const EYE_CARE: StrokedIconSource = src(&[
    path("M11 20A7 7 0 0 1 9.8 6.1C15.5 5 17 4.48 19 2c1 2 2 4.18 2 8 0 5.5-4.78 10-10 10Z"),
    path("M2 21c0-3 1.85-5.36 5.08-6C9.5 14.52 12 13 13 12"),
]);
pub const BOOK_OPEN: StrokedIconSource = src(&[
    path("M12 7v14"),
    path("M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z"),
]);
pub const FILE_TEXT: StrokedIconSource = src(&[
    path("M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"),
    path("M14 2v4a2 2 0 0 0 2 2h4"),
    path("M10 9H8"),
    path("M16 13H8"),
    path("M16 17H8"),
]);
pub const FILE_CODE: StrokedIconSource = src(&[
    path("M4 22h14a2 2 0 0 0 2-2V7l-5-5H6a2 2 0 0 0-2 2v4"),
    path("M14 2v4a2 2 0 0 0 2 2h4"),
    path("m5 12-3 3 3 3"),
    path("m9 18 3-3-3-3"),
]);
pub const CODE: StrokedIconSource = src(&[
    path("m18 16 4-4-4-4"),
    path("m6 8-4 4 4 4"),
    path("m14.5 4-5 16"),
]);
pub const COLUMNS: StrokedIconSource = src(&[
    rect(3.0, 3.0, 18.0, 18.0, 2.0),
    path("M12 3v18"),
]);
pub const ROWS: StrokedIconSource = src(&[
    rect(3.0, 3.0, 18.0, 18.0, 2.0),
    path("M3 12h18"),
]);
pub const SETTINGS2: StrokedIconSource = src(&[
    path("M20 7h-9"),
    path("M14 17H5"),
    circle(17.0, 17.0, 3.0),
    circle(7.0, 7.0, 3.0),
]);
pub const PANEL_RIGHT: StrokedIconSource = src(&[
    rect(3.0, 3.0, 18.0, 18.0, 2.0),
    path("M15 3v18"),
]);
pub const REFRESH_CW: StrokedIconSource = src(&[
    path("M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"),
    path("M21 3v5h-5"),
    path("M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"),
    path("M8 16H3v5"),
]);
pub const DIFF: StrokedIconSource = src(&[
    path("M12 3v14"),
    path("M5 10h14"),
    path("M5 21h14"),
]);
pub const DOWNLOAD: StrokedIconSource = src(&[
    path("M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"),
    path("M7 10 L12 15 L17 10"),
    path("M12 15L12 3"),
]);
pub const PRINTER: StrokedIconSource = src(&[
    path("M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"),
    path("M6 9V3a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v6"),
    rect(6.0, 14.0, 12.0, 8.0, 1.0),
]);
pub const ZOOM_IN: StrokedIconSource = src(&[
    circle(11.0, 11.0, 8.0),
    path("M21 21L16.65 16.65"),
    path("M11 8L11 14"),
    path("M8 11L14 11"),
]);
pub const ZOOM_OUT: StrokedIconSource = src(&[
    circle(11.0, 11.0, 8.0),
    path("M21 21L16.65 16.65"),
    path("M8 11L14 11"),
]);
pub const SEARCH: StrokedIconSource = src(&[
    circle(11.0, 11.0, 8.0),
    path("m21 21-4.3-4.3"),
]);
pub const REPLACE: StrokedIconSource = src(&[
    path("M14 4a2 2 0 0 1 2-2"),
    path("M16 10a2 2 0 0 1-2-2"),
    path("M20 2a2 2 0 0 1 2 2"),
    path("M22 8a2 2 0 0 1-2 2"),
    path("m3 7 3 3 3-3"),
    path("M6 10V5a3 3 0 0 1 3-3h1"),
    rect(2.0, 14.0, 8.0, 8.0, 2.0),
]);
pub const BOLD: StrokedIconSource = src(&[
    path("M6 12h9a4 4 0 0 1 0 8H7a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h7a4 4 0 0 1 0 8"),
]);
pub const ITALIC: StrokedIconSource = src(&[
    path("M19 4L10 4"),
    path("M14 20L5 20"),
    path("M15 4L9 20"),
]);
pub const STRIKE: StrokedIconSource = src(&[
    path("M16 4H9a3 3 0 0 0-2.83 4"),
    path("M14 12a4 4 0 0 1 0 8H6"),
    path("M4 12L20 12"),
]);
pub const CODE_INLINE: StrokedIconSource = src(&[
    path("m18 16 4-4-4-4"),
    path("m6 8-4 4 4 4"),
    path("m14.5 4-5 16"),
]);
pub const SUPERSCRIPT: StrokedIconSource = src(&[
    path("m4 19 8-8"),
    path("m12 19-8-8"),
    path("M20 12h-4c0-1.5.442-2 1.5-2.5S20 8.334 20 7.002c0-.472-.17-.93-.484-1.29a2.105 2.105 0 0 0-2.617-.436c-.42.239-.738.614-.899 1.06"),
]);
pub const SUBSCRIPT: StrokedIconSource = src(&[
    path("m4 5 8 8"),
    path("m12 5-8 8"),
    path("M20 19h-4c0-1.5.44-2 1.5-2.5S20 15.33 20 14c0-.47-.17-.93-.48-1.29a2.11 2.11 0 0 0-2.62-.44c-.42.24-.74.62-.9 1.07"),
]);
pub const BULLET_LIST: StrokedIconSource = src(&[
    path("M3 12h.01"),
    path("M3 18h.01"),
    path("M3 6h.01"),
    path("M8 12h13"),
    path("M8 18h13"),
    path("M8 6h13"),
]);
pub const ORDERED_LIST: StrokedIconSource = src(&[
    path("M10 12h11"),
    path("M10 18h11"),
    path("M10 6h11"),
    path("M4 10h2"),
    path("M4 6h1v4"),
    path("M6 18H4c0-1 2-2 2-3s-1-1.5-2-1"),
]);
pub const INDENT_DECREASE: StrokedIconSource = src(&[
    path("M21 12H11"),
    path("M21 18H11"),
    path("M21 6H11"),
    path("m7 8-4 4 4 4"),
]);
pub const INDENT_INCREASE: StrokedIconSource = src(&[
    path("M21 12H11"),
    path("M21 18H11"),
    path("M21 6H11"),
    path("m3 8 4 4-4 4"),
]);
pub const QUOTE: StrokedIconSource = src(&[
    path("M16 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z"),
    path("M5 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z"),
]);
pub const LINK: StrokedIconSource = src(&[
    path("M9 17H7A5 5 0 0 1 7 7h2"),
    path("M15 7h2a5 5 0 1 1 0 10h-2"),
    path("M8 12L16 12"),
]);
pub const IMAGE: StrokedIconSource = src(&[
    rect(3.0, 3.0, 18.0, 18.0, 2.0),
    circle(9.0, 9.0, 2.0),
    path("m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"),
]);
pub const TABLE: StrokedIconSource = src(&[
    path("M9 3H5a2 2 0 0 0-2 2v4m6-6h10a2 2 0 0 1 2 2v4M9 3v18m0 0h10a2 2 0 0 0 2-2V9M9 21H5a2 2 0 0 1-2-2V9m0 0h18"),
]);
pub const MERMAID: StrokedIconSource = src(&[
    rect(3.0, 3.0, 8.0, 8.0, 2.0),
    path("M7 11v4a2 2 0 0 0 2 2h4"),
    rect(13.0, 13.0, 8.0, 8.0, 2.0),
]);
pub const SIGMA: StrokedIconSource = src(&[
    path("M18 7V5a1 1 0 0 0-1-1H6.5a.5.5 0 0 0-.4.8l4.5 6a2 2 0 0 1 0 2.4l-4.5 6a.5.5 0 0 0 .4.8H17a1 1 0 0 0 1-1v-2"),
]);
pub const CODE_BLOCK: StrokedIconSource = src(&[
    path("M10 9.5 8 12l2 2.5"),
    path("m14 9.5 2 2.5-2 2.5"),
    rect(3.0, 3.0, 18.0, 18.0, 2.0),
]);
pub const MINUS: StrokedIconSource = src(&[
    path("M5 12h14"),
]);
pub const SQUARE: StrokedIconSource = src(&[
    rect(3.0, 3.0, 18.0, 18.0, 2.0),
]);
pub const X: StrokedIconSource = src(&[
    path("M18 6 6 18"),
    path("m6 6 12 12"),
]);
pub const STAR: StrokedIconSource = src(&[
    path("M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.123 2.123 0 0 0 1.597-1.16z"),
]);
pub const PLUS: StrokedIconSource = src(&[
    path("M5 12h14"),
    path("M12 5v14"),
]);
pub const CHEVRON_DOWN: StrokedIconSource = src(&[
    path("m6 9 6 6 6-6"),
]);
pub const CHEVRON_UP: StrokedIconSource = src(&[
    path("m18 15-6-6-6 6"),
]);
pub const CHECK: StrokedIconSource = src(&[
    path("M20 6 9 17l-5-5"),
]);
pub const ALIGN_LEFT: StrokedIconSource = src(&[
    path("M15 12H3"),
    path("M17 18H3"),
    path("M21 6H3"),
]);
pub const ALIGN_CENTER: StrokedIconSource = src(&[
    path("M17 12H7"),
    path("M19 18H5"),
    path("M21 6H3"),
]);
pub const ALIGN_RIGHT: StrokedIconSource = src(&[
    path("M21 12H9"),
    path("M21 18H7"),
    path("M21 6H3"),
]);
pub const ALIGN_JUSTIFY: StrokedIconSource = src(&[
    path("M3 12h18"),
    path("M3 18h18"),
    path("M3 6h18"),
]);
pub const TRASH: StrokedIconSource = src(&[
    path("M3 6h18"),
    path("M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"),
    path("M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"),
    path("M10 11L10 17"),
    path("M14 11L14 17"),
]);
pub const ARROW_UP_TO_LINE: StrokedIconSource = src(&[
    path("M5 3h14"),
    path("m18 13-6-6-6 6"),
    path("M12 7v14"),
]);
pub const ARROW_DOWN_TO_LINE: StrokedIconSource = src(&[
    path("M12 17V3"),
    path("m6 11 6 6 6-6"),
    path("M19 21H5"),
]);
pub const ARROW_LEFT_TO_LINE: StrokedIconSource = src(&[
    path("M3 19V5"),
    path("m13 6-6 6 6 6"),
    path("M7 12h14"),
]);
pub const ARROW_RIGHT_TO_LINE: StrokedIconSource = src(&[
    path("M17 12H3"),
    path("m11 18 6-6-6-6"),
    path("M21 5v14"),
]);
pub const INFO: StrokedIconSource = src(&[
    circle(12.0, 12.0, 10.0),
    path("M12 16v-4"),
    path("M12 8h.01"),
]);
pub const LINK2: StrokedIconSource = src(&[
    path("M9 17H7A5 5 0 0 1 7 7h2"),
    path("M15 7h2a5 5 0 1 1 0 10h-2"),
    path("M8 12L16 12"),
]);
pub const UNLINK: StrokedIconSource = src(&[
    path("m18.84 12.25 1.72-1.71h-.02a5.004 5.004 0 0 0-.12-7.07 5.006 5.006 0 0 0-6.95 0l-1.72 1.71"),
    path("m5.17 11.75-1.71 1.71a5.004 5.004 0 0 0 .12 7.07 5.006 5.006 0 0 0 6.95 0l1.71-1.71"),
    path("M8 2L8 5"),
    path("M2 8L5 8"),
    path("M16 19L16 22"),
    path("M19 16L22 16"),
]);
pub const MENU: StrokedIconSource = src(&[
    path("M4 12L20 12"),
    path("M4 6L20 6"),
    path("M4 18L20 18"),
]);

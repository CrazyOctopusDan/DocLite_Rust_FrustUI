use std::collections::BTreeMap;
use std::path::PathBuf;

use egui::{
    pos2, vec2, Align2, Area, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame, Id,
    Key, LayerId, Layout, Margin, Order, Pos2, Rect, Response, Rounding, ScrollArea, Sense, Stroke,
    TextEdit, TextFormat, TextStyle, Ui, Vec2,
};

use crate::export;
use crate::i18n::{resolve_language, zoom_label, Lang, LangPref};
use crate::icons::{paint_icon, Icon};
use crate::markdown::{
    self, document_plain, word_stats, Align, Block, BlockKind, Document, Run, Style, TableBlock,
    TableStyle, TableWidth,
};
use crate::render::{
    self, doc_font, layout_simple, math_font, mono_font, paint_document, PageSetup, PaintHits,
    RendererParams, SizeKey,
};
use crate::source::{source_layout_job, SourceFont};
use crate::theme::{effective_theme, EffectiveTheme, Theme, ThemeMode};

const SAMPLE: &str = r#"# 欢迎使用小文 Doc Lite

这是一款 **轻量、专注、Word 风格** 的 Markdown 编辑器。双击文字即可就地修改，选中文字后用功能区排版。

## 快速体验

- 标题：样式库切换 正文 / 标题 1–6
- 列表：项目符号、编号，Tab 多级缩进
- 对齐：左 / 居中 / 右 / 两端
- 表格：插入菜单中选择行列与样式，光标在表格内会出现“表格工具”
- 上下标：选中文字后点“上标 / 下标”，或直接输入 x^2^、H~2~O
- 公式：支持行内 $E = mc^2$，也支持独立成行的公式块
- 绘图：插入 Mermaid 代码块，渲染模式会直接显示图形

> 文字修改只改变内容；Markdown 语法字符会自动转义，未修改的块保持原文不变。

<!-- align:center -->
这一段演示段落居中。

| 功能 | 状态 | 说明 |
| --- | :---: | --- |
| 渲染与改字 | 已完成 | 双击块内编辑 |
| 标题 / 列表 | 已完成 | Word 式入口 |
| 表格 | 已完成 | GFM 表格 |

## 公式与上下标

质能方程：$E = mc^2$。水分子的化学式是 H~2~O，平方可以写成 x^2^。

$$
\int_{a}^{b} f(x)\,dx = F(b) - F(a)
$$

## Mermaid 绘图

~~~mermaid
graph TD
  A[打开文档] --> B{内容是否完成?}
  B -->|是| C[插入 Mermaid]
  B -->|否| D[继续编辑]
  C --> E[阅读 / 导出]
~~~

~~~ts
// 示例代码块
const editor = 'Doc Lite';
~~~
"#;

const TITLEBAR_H: f32 = 38.0;
const RIBBON_TABS_H: f32 = 32.0;
const RIBBON_PANEL_H: f32 = 88.0;
const STATUS_H: f32 = 26.0;
/// Smallest width a ribbon group may be dragged to.
const GROUP_MIN_WIDTH: f32 = 64.0;
/// Frames the print preview waits for the sheet to lay out before a direct
/// print fires (the ribbon "Print" button opens the preview first).
const PRINT_PREVIEW_FRAMES: u8 = 3;
/// Shown in the About dialog and the Help ▸ 版本 group.
const APP_VERSION: &str = "0.48r";
const APP_LICENSE: &str = "MIT";
const APP_STACK: &str = "Rust · egui 0.29 (glow) · Win32";

/// Width of a ribbon group while its right edge is being dragged. `press_width`
/// is the width when the pointer went down, `dx` how far it has travelled.
fn dragged_group_width(press_width: f32, dx: f32) -> f32 {
    (press_width + dx).max(GROUP_MIN_WIDTH)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ViewMode {
    Render,
    Source,
    Compare,
    Reading,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RibbonTab {
    Home,
    Insert,
    View,
    Table,
    Help,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SplitAxis {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PasteMode {
    Rich,
    Plain,
    Markdown,
    Image,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ThemeChoice {
    Light,
    Dark,
    Eye,
    System,
}

impl ThemeChoice {
    fn key(self) -> &'static str {
        match self {
            ThemeChoice::Light => "light",
            ThemeChoice::Dark => "dark",
            ThemeChoice::Eye => "eye",
            ThemeChoice::System => "system",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        match key {
            "light" => Some(ThemeChoice::Light),
            "dark" => Some(ThemeChoice::Dark),
            "eye" => Some(ThemeChoice::Eye),
            "system" => Some(ThemeChoice::System),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DialogKind {
    Link,
    Image,
    Mermaid,
    Math,
    Export,
    Block,
    Cell,
}

#[derive(Clone)]
struct DialogState {
    kind: DialogKind,
    link_url: String,
    image_url: String,
    image_alt: String,
    mermaid: String,
    math: String,
    math_display: bool,
    block: usize,
    cell: Option<(usize, usize, usize)>,
    text: String,
}

#[derive(Clone, Copy)]
enum PendingAction {
    CloseTab(u64),
    CloseWindow,
}

/// What the user picked in the unsaved-documents exit dialog.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ExitChoice {
    SaveAll,
    Discard,
    Cancel,
}

struct AlertState {
    title: String,
    message: String,
    confirm: Option<PendingAction>,
}

/// What to do with an incoming window-close request.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CloseVerdict {
    /// No close pending (or the window is being captured for a screenshot).
    Ignore,
    /// Let the close through.
    AllowOnce,
    /// Swallow the close and show the unsaved-documents prompt.
    Prompt,
}

/// Decides how a close request is handled. `allow_close` is the one-shot pass
/// the exit prompt hands out, so the retried close is not intercepted again —
/// without it the prompt reopened forever and its confirm looked dead.
fn close_verdict(
    close_requested: bool,
    screenshot: bool,
    allow_close: bool,
    any_dirty: bool,
) -> CloseVerdict {
    if !close_requested || screenshot {
        CloseVerdict::Ignore
    } else if allow_close || !any_dirty {
        CloseVerdict::AllowOnce
    } else {
        CloseVerdict::Prompt
    }
}

struct Tab {
    id: u64,
    file: Option<export::FileInfo>,
    untitled: bool,
    untitled_index: u32,
    text: String,
    saved_text: String,
    undo: Vec<String>,
    redo: Vec<String>,
    doc: Document,
    parsed_source: String,
}

impl Tab {
    fn dirty(&self) -> bool {
        self.text != self.saved_text
    }

    fn ensure_doc(&mut self) {
        if self.parsed_source != self.text {
            self.doc = markdown::parse(&self.text);
            self.parsed_source = self.text.clone();
        }
    }

    fn title(&self, lang: Lang) -> String {
        if let Some(file) = &self.file {
            return file.name.clone();
        }
        if self.untitled {
            let n = self.untitled_index;
            return if n > 0 {
                format!("{}{}.md", lang.t("未命名", "Untitled"), n)
            } else {
                format!("{}.md", lang.t("未命名", "Untitled"))
            };
        }
        format!("{}.md", lang.t("示例", "Sample"))
    }
}

struct ZoomState {
    render: f32,
    source: f32,
    compare_source: f32,
    compare_render: f32,
    reading: f32,
}

impl ZoomState {
    fn new() -> Self {
        Self {
            render: 100.0,
            source: 100.0,
            compare_source: 100.0,
            compare_render: 100.0,
            reading: 100.0,
        }
    }
}

struct FindState {
    open: bool,
    replace_open: bool,
    query: String,
    replacement: String,
    case: bool,
    whole: bool,
    target_render: bool,
    index: usize,
}

impl Default for FindState {
    fn default() -> Self {
        Self {
            open: false,
            replace_open: false,
            query: String::new(),
            replacement: String::new(),
            case: false,
            whole: false,
            target_render: false,
            index: 0,
        }
    }
}

/// What a floating code editor is editing: a formula, a diagram, or the whole
/// Markdown source of a table.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SyntaxKind {
    Math,
    Mermaid,
    Table,
}

struct SyntaxState {
    block: usize,
    kind: SyntaxKind,
    value: String,
    /// Where the block sits on the paper, so the popup can open beside it.
    anchor: Option<Rect>,
    /// Panel size, kept here so the corner grip can resize it.
    size: Vec2,
    /// Put the caret in the code box on the first frame, so a popup just
    /// opened from the paper is ready to type in.
    focus_code: bool,
}

/// A table cell being typed into on the sheet. Like the inline editor, it is
/// only live while the cell has focus; leaving it writes the text back.
struct CellEditState {
    block: usize,
    row: usize,
    col: usize,
    buffer: String,
    request_focus: bool,
    /// Where in the cell the click landed, so the caret follows the pointer.
    caret_at: Option<Pos2>,
}

struct InlineEditState {
    block: usize,
    /// Which item of a list block owns the editor. `None` for every other
    /// kind of block, which is edited as a whole.
    item: Option<usize>,
    buffer: String,
    request_focus: bool,
    /// Screen position of the click that opened the editor, so the caret lands
    /// where the paper was clicked instead of at the end of the block.
    caret_at: Option<Pos2>,
    /// Character offset the caret should jump to when the editor opens, used
    /// after a list item splits: the caret continues at the start of the new
    /// sibling instead of at the end of its text.
    caret_char: Option<usize>,
}

/// Decoration the static renderer draws around a block, which has to stay on
/// screen while the block is being edited or the paper would jump.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorDecor {
    None,
    /// Left bar plus tinted background.
    Quote,
    /// One marker (bullet or number) per item.
    List,
}

/// Type settings and box of the inline editor, taken from the same numbers the
/// renderer uses for that block kind, so a block does not change shape the
/// moment a caret lands in it.
struct EditorGeom {
    size: f32,
    bold: bool,
    line_factor: f32,
    color: Color32,
    inset_x: f32,
    inset_y: f32,
    /// Extra space on the right, used by the quote's inner padding.
    inset_right: f32,
    /// Space the renderer puts after every list item.
    line_gap: f32,
    /// Number of list items, used to match the rendered row pitch exactly.
    list_items: usize,
    family: &'static str,
    align: crate::markdown::Align,
    decor: EditorDecor,
}

struct PaperResult {
    act: Option<PaperAct>,
    inline_changed: bool,
    inline_finish: bool,
    /// Enter split a list item: how many items the caret advanced, and the
    /// text the editor has to carry into the new item.
    list_split: Option<(usize, String)>,
    /// Delete pressed on an empty bullet.
    list_delete: bool,
    /// Ctrl+Z pressed while the inline editor had focus.
    inline_undo: bool,
    /// Up/Down/Left/Right walked onto another line of the document: the block,
    /// the bullet inside it (None for a paragraph, heading or quote) and the
    /// character the caret should land on there (None means line end).
    nav: Option<(usize, Option<usize>, Option<usize>)>,
    /// The cell editor lost focus: write the text back.
    cell_finish: bool,
    /// Esc was pressed in the cell editor: leave the cell untouched.
    cell_cancel: bool,
    scroll_max: f32,
    scroll_max_x: f32,
    /// Rect the inline editor was placed at, if it is open.
    editor_rect: Option<Rect>,
}

struct RibbonViewOptions {
    show_labels: bool,
    show_group_labels: bool,
    center: bool,
    auto_hide: bool,
    pinned: bool,
    compact: bool,
    two_row: bool,
    order: usize,
}

impl RibbonViewOptions {
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "showLabels": self.show_labels,
            "showGroupLabels": self.show_group_labels,
            "center": self.center,
            "autoHide": self.auto_hide,
            "pinned": self.pinned,
            "compact": self.compact,
            "twoRow": self.two_row,
            "order": self.order,
        })
    }

    fn from_json(value: &serde_json::Map<String, serde_json::Value>) -> Option<Self> {
        let flag = |key: &str, fallback: bool| {
            value
                .get(key)
                .and_then(|v| v.as_bool())
                .unwrap_or(fallback)
        };
        Some(Self {
            show_labels: flag("showLabels", true),
            show_group_labels: flag("showGroupLabels", true),
            center: flag("center", false),
            auto_hide: flag("autoHide", false),
            pinned: flag("pinned", true),
            compact: flag("compact", false),
            two_row: flag("twoRow", false),
            order: value
                .get("order")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize,
        })
    }
}

pub struct App {
    tabs: Vec<Tab>,
    active: usize,
    tab_seq: u64,
    untitled_seq: u32,

    lang_pref: LangPref,
    lang: Lang,
    lang_menu_open: bool,
    lang_menu_pos: Pos2,

    theme_choice: ThemeChoice,
    system_dark: bool,

    view: ViewMode,
    ribbon_tab: RibbonTab,
    tab_before_table: RibbonTab,
    ribbon_collapsed: bool,
    ribbon_hide_deadline: Option<std::time::Instant>,
    ribbon_options: RibbonViewOptions,
    ribbon_menu_pos: Option<Pos2>,
    file_menu_open: bool,
    tab_menu_open: bool,
    tab_menu_pos: Pos2,
    /// Whether each popup was open last frame, so the click that opens one does
    /// not immediately close it again.
    popup_prev_open: BTreeMap<&'static str, bool>,

    page_setup: PageSetup,
    page_draft: PageSetup,
    pagination: bool,
    gap_hidden: bool,

    split_open: bool,
    split_axis: SplitAxis,
    split_ratio: f32,
    compare_split: f32,
    compare_target: Option<usize>,
    compare_left: Option<usize>,
    sync_scroll: bool,
    diff_mode: bool,
    dragging_split: bool,

    zooms: ZoomState,
    compare_zoom_source: bool,

    paste_mode: PasteMode,
    source_font: SourceFont,

    find: FindState,
    dialog: Option<DialogState>,
    syntax: Option<SyntaxState>,
    alert: Option<AlertState>,
    about_open: bool,
    page_setup_open: bool,
    table_props_open: bool,
    print_open: bool,
    /// True once the exit path has been accepted, so the close request is not
    /// intercepted again (the old dialog looped here and looked like a dead OK).
    allow_close: bool,
    /// The unsaved-documents exit dialog is showing.
    exit_confirm: bool,
    /// Frames still to wait before a queued direct print fires (the preview
    /// needs to lay its sheet out first).
    print_pending: u8,
    /// In-flight print job (PDF build + system print handler), polled each frame.
    print_job: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    table_focus: Option<(usize, usize, usize)>,
    table_selection: Option<(usize, usize, usize)>,
    selected_block: Option<usize>,
    was_in_table: bool,
    paste_menu_open: bool,
    paste_menu_pos: Pos2,
    table_menu_open: bool,
    table_menu_pos: Pos2,
    inline_edit: Option<InlineEditState>,
    cell_edit: Option<CellEditState>,
    insert_menu_open: bool,
    insert_menu_pos: Pos2,
    insert_rows: usize,
    insert_cols: usize,
    insert_style: TableStyle,

    scroll_render: Vec2,
    scroll_source: Vec2,
    scroll_reading: Vec2,
    scroll_compare_left: Vec2,
    scroll_compare_right: Vec2,
    compare_left_max: Vec2,
    compare_right_max: Vec2,
    sync_pending_left: Option<Vec2>,
    sync_pending_right: Option<Vec2>,
    /// Set while the compare panes are being driven from the other side, so the
    /// echo of that write cannot bounce back (re-entrancy lock).
    sync_lock: bool,
    scroll_split_secondary: Vec2,
    scroll_print: Vec2,

    toast: Option<(String, f64)>,
    theme_animation: f32,

    screenshot: Option<PathBuf>,
    frame_count: u32,
    shot_requested: bool,
    shot_saved: bool,
    badge_tex: Option<egui::TextureHandle>,
    /// Screenshot-only harness: text fed in one character per frame, so typing
    /// can be replayed without a keyboard.
    type_queue: Vec<char>,
    trace: Option<PathBuf>,
    /// Screenshot-only harness: capture at these frame numbers instead of once.
    shot_frames: Vec<u32>,
    shot_pending: Option<u32>,
    shot_done: usize,

    prefs: crate::prefs::Store,
    group_widths: std::collections::BTreeMap<String, f32>,
    resizing_group: Option<(String, f32, f32)>,
    ribbon_scroll: f32,
    ribbon_content_w: f32,
    style_scroll: f32,
    style_band: egui::Rect,
    style_band_max: f32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>) -> Self {
        install_fonts(&cc.egui_ctx);
        let screenshot_mode = screenshot.is_some();
        // Screenshot runs start from a clean slate unless asked otherwise, so
        // the reference images stay reproducible on a machine with preferences.
        let prefs = if std::env::var("DOCLITE_NOPREFS").as_deref() == Ok("1") {
            crate::prefs::Store::load_empty()
        } else {
            crate::prefs::Store::load()
        };
        let saved_theme = prefs.get_str(crate::prefs::THEME).and_then(ThemeChoice::from_key);
        let saved_collapsed = prefs.get_flag(crate::prefs::COLLAPSED);
        let saved_language = prefs
            .get_str(crate::prefs::LANGUAGE)
            .and_then(LangPref::from_key);
        let saved_view = prefs.get_object(crate::prefs::RIBBON_VIEW).cloned();
        let group_widths = prefs.group_widths();
        let lang_pref = saved_language.unwrap_or(LangPref::System);
        let lang = if screenshot_mode {
            Lang::Zh
        } else {
            resolve_language(lang_pref)
        };
        // Screenshot hook: start from a given Markdown file instead of the
        // built-in sample, so reference shots can use a real document.
        let opened = std::env::var("DOCLITE_DOC").ok().and_then(|value| {
            let path = PathBuf::from(value);
            std::fs::read_to_string(&path)
                .ok()
                .map(|text| (path, text))
        });
        let (seed, seed_file) = match opened {
            Some((path, text)) => {
                let info = export::FileInfo {
                    name: path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    path: path.to_string_lossy().to_string(),
                    encoding: "UTF-8".to_string(),
                    bom: false,
                    eol: "\n".to_string(),
                };
                (text, Some(info))
            }
            None => (SAMPLE.to_string(), None),
        };
        let doc = markdown::parse(&seed);
        let tab = Tab {
            id: 1,
            file: seed_file,
            untitled: false,
            untitled_index: 0,
            text: seed.clone(),
            saved_text: seed.clone(),
            undo: Vec::new(),
            redo: Vec::new(),
            doc,
            parsed_source: seed,
        };
        let mut app = Self {
            tabs: vec![tab],
            active: 0,
            tab_seq: 1,
            untitled_seq: 0,
            lang_pref,
            lang,
            lang_menu_open: false,
            lang_menu_pos: Pos2::ZERO,
            theme_choice: saved_theme.unwrap_or(ThemeChoice::Light),
            system_dark: false,
            view: ViewMode::Render,
            ribbon_tab: RibbonTab::Home,
            tab_before_table: RibbonTab::Home,
            ribbon_collapsed: saved_collapsed.unwrap_or(false),
            ribbon_hide_deadline: None,
            ribbon_options: RibbonViewOptions {
                show_labels: true,
                show_group_labels: true,
                center: false,
                auto_hide: false,
                pinned: true,
                compact: false,
                two_row: false,
                order: 0,
            },
            ribbon_menu_pos: None,
            file_menu_open: false,
            tab_menu_open: false,
            tab_menu_pos: Pos2::ZERO,
            popup_prev_open: BTreeMap::new(),
            page_setup: PageSetup::default(),
            page_draft: PageSetup::default(),
            pagination: false,
            gap_hidden: false,
            split_open: false,
            split_axis: SplitAxis::Vertical,
            split_ratio: 50.0,
            compare_split: 46.0,
            compare_target: None,
            compare_left: None,
            sync_scroll: true,
            diff_mode: false,
            dragging_split: false,
            zooms: ZoomState::new(),
            compare_zoom_source: false,
            paste_mode: PasteMode::Rich,
            source_font: SourceFont::Mono,
            find: FindState::default(),
            dialog: None,
            syntax: None,
            alert: None,
            about_open: false,
            page_setup_open: false,
            table_props_open: false,
            print_open: false,
            allow_close: false,
            exit_confirm: false,
            print_pending: 0,
            print_job: None,
            table_focus: None,
            table_selection: None,
            selected_block: Some(0),
            was_in_table: false,
            paste_menu_open: false,
            paste_menu_pos: Pos2::ZERO,
            table_menu_open: false,
            table_menu_pos: Pos2::ZERO,
            inline_edit: None,
            cell_edit: None,
            insert_menu_open: false,
            insert_menu_pos: Pos2::ZERO,
            insert_rows: 3,
            insert_cols: 3,
            insert_style: TableStyle::Grid,
            scroll_render: Vec2::ZERO,
            scroll_source: Vec2::ZERO,
            scroll_reading: Vec2::ZERO,
            scroll_compare_left: Vec2::ZERO,
            scroll_compare_right: Vec2::ZERO,
            compare_left_max: Vec2::ZERO,
            compare_right_max: Vec2::ZERO,
            sync_pending_left: None,
            sync_pending_right: None,
            sync_lock: false,
            scroll_split_secondary: Vec2::ZERO,
            scroll_print: Vec2::ZERO,
            toast: None,
            theme_animation: 0.0,
            screenshot,
            frame_count: 0,
            shot_requested: false,
            shot_saved: false,
            badge_tex: None,
            type_queue: std::env::var("DOCLITE_TYPE")
                .map(|text| text.chars().collect())
                .unwrap_or_default(),
            trace: std::env::var("DOCLITE_TRACE").ok().map(PathBuf::from),
            shot_frames: std::env::var("DOCLITE_SHOT_FRAMES")
                .map(|list| list.split(',').filter_map(|v| v.trim().parse().ok()).collect())
                .unwrap_or_default(),
            shot_pending: None,
            shot_done: 0,
            prefs,
            group_widths,
            resizing_group: None,
            ribbon_scroll: 0.0,
            ribbon_content_w: 0.0,
            style_scroll: 0.0,
            style_band: egui::Rect::NOTHING,
            style_band_max: 0.0,
        };
        if screenshot_mode {
            if let Ok(view) = std::env::var("DOCLITE_VIEW") {
                app.view = match view.as_str() {
                    "source" => ViewMode::Source,
                    "reading" => ViewMode::Reading,
                    "compare" => ViewMode::Compare,
                    _ => ViewMode::Render,
                };
                if app.view != ViewMode::Render {
                    app.ribbon_tab = RibbonTab::View;
                }
            }
            if let Ok(theme) = std::env::var("DOCLITE_THEME") {
                app.theme_choice = match theme.as_str() {
                    "dark" => ThemeChoice::Dark,
                    "eye" => ThemeChoice::Eye,
                    "system" => ThemeChoice::System,
                    _ => ThemeChoice::Light,
                };
                if app.theme_choice != ThemeChoice::Light {
                    app.ribbon_tab = RibbonTab::View;
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_PAGINATION") {
                app.pagination = value == "1" || value.eq_ignore_ascii_case("true");
            }
            if let Ok(value) = std::env::var("DOCLITE_GAP") {
                app.gap_hidden = value == "1";
            }
            if let Ok(value) = std::env::var("DOCLITE_RIBBON") {
                app.ribbon_tab = match value.as_str() {
                    "insert" => RibbonTab::Insert,
                    "view" => RibbonTab::View,
                    "help" => RibbonTab::Help,
                    _ => RibbonTab::Home,
                };
            }
            if let Ok(value) = std::env::var("DOCLITE_SPLIT") {
                if value == "1" {
                    app.split_open = true;
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_SPLITAXIS") {
                if value == "horizontal" || value == "h" {
                    app.split_axis = SplitAxis::Horizontal;
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_DIFF") {
                app.diff_mode = value == "1";
            }
            if let Ok(value) = std::env::var("DOCLITE_LANG") {
                if value == "en" {
                    app.set_language_pref(LangPref::En);
                } else if value == "zh" {
                    app.set_language_pref(LangPref::Zh);
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_INLINE") {
                if value == "1" || value == "list" || value == "quote" {
                    let block_index = if value == "list" {
                        app.tabs[0]
                            .doc
                            .blocks
                            .iter()
                            .position(|b| matches!(b.kind, BlockKind::List { .. }))
                    } else if value == "quote" {
                        app.tabs[0]
                            .doc
                            .blocks
                            .iter()
                            .position(|b| matches!(b.kind, BlockKind::Quote { .. }))
                    } else {
                        app.tabs[0]
                            .doc
                            .blocks
                            .iter()
                            .position(|b| matches!(b.kind, BlockKind::Paragraph { .. }))
                    }
                    .unwrap_or(1);
                    let block_index = std::env::var("DOCLITE_INLINE_BLOCK")
                        .ok()
                        .and_then(|value| value.trim().parse::<usize>().ok())
                        .unwrap_or(block_index);
                    // Screenshot hook: pretend the paper was clicked at this
                    // point, so the caret lands under it.
                    let caret = std::env::var("DOCLITE_INLINE_AT").ok().and_then(|value| {
                        let (x, y) = value.split_once(',')?;
                        Some(pos2(x.trim().parse().ok()?, y.trim().parse().ok()?))
                    });
                    // Screenshot hook: which list item owns the editor.
                    let item = std::env::var("DOCLITE_INLINE_ITEM")
                        .ok()
                        .and_then(|value| value.trim().parse::<usize>().ok());
                    app.begin_inline_edit_at(block_index, item, caret);
                    if let Ok(text) = std::env::var("DOCLITE_INLINE_TEXT") {
                        if let Some(state) = app.inline_edit.as_mut() {
                            state.buffer = text;
                        }
                        app.apply_inline_buffer();
                        app.finish_inline_edit();
                    }
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_MATH") {
                if value == "1" || value == "mermaid" {
                    let wanted = value == "mermaid";
                    let found = app.tabs[0].doc.blocks.iter().enumerate().find(|(_, b)| {
                        if wanted {
                            matches!(b.kind, BlockKind::Mermaid { .. })
                        } else {
                            matches!(&b.kind, BlockKind::Math { display, .. } if *display)
                        }
                    });
                    if let Some((index, block)) = found {
                        let text = match &block.kind {
                            BlockKind::Math { latex, .. } => latex.clone(),
                            BlockKind::Mermaid { code } => code.clone(),
                            _ => String::new(),
                        };
                        // Screenshot hook: the anchor is only used for the first
                        // position, so a plausible on-screen rect is enough.
                        let anchor = Rect::from_min_size(pos2(640.0, 300.0), vec2(320.0, 120.0));
                        app.syntax = Some(SyntaxState {
                            block: index,
                            kind: if wanted { SyntaxKind::Mermaid } else { SyntaxKind::Math },
                            value: text,
                            anchor: Some(anchor),
                            size: vec2(360.0, 330.0),
                            focus_code: true,
                        });
                    }
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_TABLE") {
                if value == "1" {
                    if let Some((index, _)) = app.tabs[0]
                        .doc
                        .blocks
                        .iter()
                        .enumerate()
                        .find(|(_, b)| matches!(b.kind, BlockKind::Table(_)))
                    {
                        app.table_focus = Some((index, 1, 0));
                        app.selected_block = Some(index);
                        app.ribbon_tab = RibbonTab::Table;
                    }
                }
            }
            if std::env::var("DOCLITE_TABLECODE").as_deref() == Ok("1") {
                if let Some((index, _)) = app.tabs[0]
                    .doc
                    .blocks
                    .iter()
                    .enumerate()
                    .find(|(_, b)| matches!(b.kind, BlockKind::Table(_)))
                {
                    let source = app.tabs[0].doc.source_for_block(index).unwrap_or_default();
                    let anchor = Rect::from_min_size(pos2(640.0, 300.0), vec2(320.0, 120.0));
                    app.syntax = Some(SyntaxState {
                        block: index,
                        kind: SyntaxKind::Table,
                        value: source,
                        anchor: Some(anchor),
                        size: vec2(430.0, 380.0),
                        focus_code: true,
                    });
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_CELL") {
                let mut parts = value
                    .split(',')
                    .map(|part| part.trim().parse::<usize>().unwrap_or(0));
                let row = parts.next().unwrap_or(0);
                let col = parts.next().unwrap_or(0);
                if let Some((index, _)) = app.tabs[0]
                    .doc
                    .blocks
                    .iter()
                    .enumerate()
                    .find(|(_, b)| matches!(b.kind, BlockKind::Table(_)))
                {
                    app.start_cell_edit(index, row, col, None);
                    app.zooms.render = 150.0;
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_INSERTMENU") {
                if value == "1" {
                    app.insert_menu_open = true;
                    app.insert_menu_pos = pos2(320.0, 230.0);
                    app.ribbon_tab = RibbonTab::Insert;
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_FILEMENU") {
                if value == "1" {
                    app.file_menu_open = true;
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_DIALOG") {
                match value.as_str() {
                    "about" => app.about_open = true,
                    "pagesetup" => {
                        app.page_draft = app.page_setup;
                        app.page_setup_open = true;
                    }
                    "export" => app.open_insert_dialog(DialogKind::Export),
                    "link" => app.open_insert_dialog(DialogKind::Link),
                    "mermaid" => app.open_insert_dialog(DialogKind::Mermaid),
                    "math" => app.open_insert_dialog(DialogKind::Math),
                    "image" => app.open_insert_dialog(DialogKind::Image),
                    "find" => {
                        app.find.open = true;
                        app.find.replace_open = true;
                        app.find.query = "Mermaid".to_string();
                    }
                    "print" => app.print_open = true,
                    "exit" => app.exit_confirm = true,
                    _ => {}
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_RIBBONMENU") {
                if value == "1" {
                    app.ribbon_menu_pos = Some(pos2(320.0, 150.0));
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_GROUPWIDTHS") {
                for pair in value.split(';') {
                    if let Some((key, width)) = pair.split_once(':') {
                        if let Ok(width) = width.trim().parse::<f32>() {
                            app.group_widths.insert(key.trim().to_string(), width);
                        }
                    }
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_RIBBONSCROLL") {
                if let Ok(scroll) = value.parse::<f32>() {
                    app.ribbon_scroll = scroll;
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_STYLESCROLL") {
                if let Ok(scroll) = value.parse::<f32>() {
                    app.style_scroll = scroll;
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_SCROLL") {
                if let Ok(scroll) = value.parse::<f32>() {
                    app.scroll_render = vec2(0.0, scroll);
                    app.scroll_reading = vec2(0.0, scroll);
                    app.scroll_compare_right = vec2(0.0, scroll);
                } else if let Some((x, y)) = value.split_once(',') {
                    if let (Ok(x), Ok(y)) = (x.trim().parse::<f32>(), y.trim().parse::<f32>()) {
                        let offset = vec2(x, y);
                        app.scroll_render = offset;
                        app.scroll_reading = offset;
                        app.scroll_compare_right = offset;
                    }
                }
            }
            if let Ok(value) = std::env::var("DOCLITE_ZOOM") {
                if let Ok(zoom) = value.parse::<f32>() {
                    app.zooms.render = zoom;
                    app.zooms.reading = zoom;
                    app.zooms.source = zoom;
                    app.zooms.compare_render = zoom;
                    app.zooms.compare_source = zoom;
                }
            }
        }
        // Test hook: start with an unsaved change so the close prompt can be
        // exercised end to end without typing into the window.
        if std::env::var("DOCLITE_DIRTY").map_or(false, |v| v == "1") {
            if let Some(tab) = app.tabs.get_mut(app.active) {
                tab.saved_text.push(' ');
            }
        }
        if let Some(view) = saved_view {
            if let Some(options) = RibbonViewOptions::from_json(&view) {
                app.ribbon_options = options;
            }
        }
        app
    }

    /// Writes the design's preference keys back to disk. Cheap when nothing
    /// changed, so it can run every frame.
    fn sync_prefs(&mut self) {
        use crate::prefs as keys;
        self.prefs.set(keys::THEME, self.theme_choice.key().into());
        self.prefs.set_flag(keys::COLLAPSED, self.ribbon_collapsed);
        self.prefs.set(keys::LANGUAGE, self.lang_pref.key().into());
        self.prefs
            .set(keys::GROUP_WIDTHS, self.group_widths_value());
        self.prefs
            .set(keys::RIBBON_VIEW, self.ribbon_options.to_json());
        self.prefs.flush();
    }

    fn group_widths_value(&self) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        for (key, width) in &self.group_widths {
            map.insert(
                key.clone(),
                serde_json::Value::from((*width * 100.0).round() / 100.0),
            );
        }
        serde_json::Value::Object(map)
    }

    /// Starts a ribbon group: returns a painter clipped to the group's slot and
    /// the width saved for that group (if the person ever dragged its edge).
    fn begin_group(
        &self,
        painter: &egui::Painter,
        panel: Rect,
        key: &str,
        start: f32,
        limit: f32,
    ) -> (egui::Painter, Option<f32>) {
        let saved = self
            .group_widths
            .get(key)
            .map(|width| start + width.max(GROUP_MIN_WIDTH));
        let clip = Rect::from_min_max(
            pos2(start, panel.top()),
            pos2(saved.unwrap_or(limit), panel.bottom()),
        );
        (painter.with_clip_rect(clip), saved)
    }

    /// Draws the group's right edge, caption and the 6 px drag handle, then
    /// returns the group's final right edge.
    #[allow(clippy::too_many_arguments)]
    fn finish_group(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        theme: &Theme,
        panel: Rect,
        key: &str,
        caption: &str,
        start: f32,
        content_end: f32,
        saved: Option<f32>,
    ) -> f32 {
        let right = saved.unwrap_or(content_end);
        let separator_top = panel.top() + 3.0;
        let separator_bottom = panel.bottom() - 6.0;
        painter.line_segment(
            [pos2(right, separator_top), pos2(right, separator_bottom)],
            Stroke::new(1.0, theme.border),
        );
        self.group_label(painter, theme, start, right, panel, caption);
        // `.group-resizer` sits astride the right edge: 6 px wide, 3 px on each
        // side, so the pointer never has to hit the line exactly.
        let hot = Rect::from_min_max(
            pos2(right - 3.0, panel.top()),
            pos2(right + 3.0, separator_bottom),
        );
        let response = ui.interact(hot, Id::new(("group_resizer", key)), Sense::drag());
        let dragging_this = self
            .resizing_group
            .as_ref()
            .is_some_and(|(active, _, _)| active == key);
        let engaged = response.hovered() || response.dragged() || dragging_this;
        if engaged {
            painter.rect_filled(
                hot,
                1.0,
                Color32::from_rgba_unmultiplied(
                    theme.accent.r(),
                    theme.accent.g(),
                    theme.accent.b(),
                    89,
                ),
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if (response.dragged() || response.hovered()) && ui.input(|i| i.pointer.primary_down()) {
            match &self.resizing_group {
                Some((active, _, _)) if active == key => {}
                _ => {
                    let press_x = ui
                        .input(|i| i.pointer.press_origin().map(|p| p.x))
                        .unwrap_or(hot.center().x);
                    self.resizing_group = Some((key.to_string(), press_x, right - start));
                }
            }
        }
        if let Some((active, press_x, press_width)) = self.resizing_group.clone() {
            if active == key {
                if let Some(pointer) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                    let width = dragged_group_width(press_width, pointer.x - press_x);
                    self.group_widths.insert(key.to_string(), width);
                    ui.ctx().request_repaint();
                }
                if !ui.input(|i| i.pointer.primary_down()) {
                    self.resizing_group = None;
                }
            }
        }
        right
    }

    fn theme(&self) -> Theme {
        Theme::for_theme(self.effective())
    }

    fn effective(&self) -> EffectiveTheme {
        effective_theme(
            match self.theme_choice {
                ThemeChoice::Light => ThemeMode::Light,
                ThemeChoice::Dark => ThemeMode::Dark,
                ThemeChoice::Eye => ThemeMode::Eye,
                ThemeChoice::System => ThemeMode::System,
            },
            self.system_dark,
        )
    }

    fn dark(&self) -> bool {
        self.effective().is_dark()
    }

    fn t(&self, zh: &str, en: &str) -> String {
        self.lang.t(zh, en)
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    fn tab_title(&self, index: usize) -> String {
        self.tabs
            .get(index)
            .map(|t| t.title(self.lang))
            .unwrap_or_default()
    }

    fn active_doc_mut(&mut self) -> &Document {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.ensure_doc();
        }
        &self.tabs[self.active].doc
    }

    fn active_doc(&self) -> &Document {
        &self.tabs[self.active].doc
    }

    fn set_language_pref(&mut self, pref: LangPref) {
        self.lang_pref = pref;
        self.lang = resolve_language(pref);
    }

    fn cycle_theme(&mut self) {
        self.theme_choice = match self.theme_choice {
            ThemeChoice::Light => ThemeChoice::Dark,
            ThemeChoice::Dark => ThemeChoice::Eye,
            ThemeChoice::Eye => ThemeChoice::System,
            ThemeChoice::System => ThemeChoice::Light,
        };
    }

    fn new_tab(&mut self) {
        self.finish_inline_edit();
        self.tab_seq += 1;
        self.untitled_seq += 1;
        let doc = markdown::parse("");
        self.tabs.push(Tab {
            id: self.tab_seq,
            file: None,
            untitled: true,
            untitled_index: self.untitled_seq,
            text: String::new(),
            saved_text: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            doc,
            parsed_source: String::new(),
        });
        self.active = self.tabs.len() - 1;
        self.file_menu_open = false;
    }

    fn open_files(&mut self) {
        let files = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown", "mdown", "txt"])
            .add_filter("All files", &["*"])
            .pick_files();
        if let Some(paths) = files {
            self.open_paths(paths);
        }
    }

    fn open_paths(&mut self, paths: Vec<PathBuf>) {
        self.finish_inline_edit();
        let first_clean = self.tabs.len() == 1
            && self.tabs[0].file.is_none()
            && !self.tabs[0].untitled
            && !self.tabs[0].dirty();
        let mut replace_index = if first_clean { Some(0usize) } else { None };
        for path in paths {
            let (info, text) = match export::read_document(&path) {
                Ok(value) => value,
                Err(err) => {
                    self.alert = Some(AlertState {
                        title: self.t("打开失败", "Open failed"),
                        message: err,
                        confirm: None,
                    });
                    continue;
                }
            };
            if let Some(existing) = self.tabs.iter().position(|t| {
                t.file
                    .as_ref()
                    .map(|f| same_path(&f.path, &info.path))
                    .unwrap_or(false)
            }) {
                self.active = existing;
                self.file_menu_open = false;
                continue;
            }
            let doc = markdown::parse(&text);
            let tab = Tab {
                id: self.tab_seq + 1,
                file: Some(info),
                untitled: false,
                untitled_index: 0,
                text: text.clone(),
                saved_text: text.clone(),
                undo: Vec::new(),
                redo: Vec::new(),
                doc,
                parsed_source: text,
            };
            self.tab_seq += 1;
            if let Some(index) = replace_index.take() {
                self.tabs[index] = tab;
                self.active = index;
            } else {
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
            }
            self.scroll_render = Vec2::ZERO;
        }
        self.file_menu_open = false;
        self.table_focus = None;
    }

    /// Writes the active tab. Returns false when the user cancels the save-as
    /// dialog or the write fails, so "save all and close" can abort the exit.
    fn save(&mut self, save_as: bool) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let text = tab.text.clone();
        let existing = tab.file.clone();
        let title = tab.title(self.lang);
        let need_dialog = save_as || existing.is_none();
        if need_dialog {
            let mut dialog = rfd::FileDialog::new().set_file_name(&title);
            dialog = dialog.add_filter("Markdown", &["md", "markdown"]);
            let Some(path) = dialog.save_file() else {
                self.file_menu_open = false;
                return false;
            };
            let encoding = existing
                .as_ref()
                .map(|f| f.encoding.clone())
                .unwrap_or_else(|| "utf-8".to_string());
            let bom = existing.as_ref().map(|f| f.bom).unwrap_or(false);
            let eol = existing
                .as_ref()
                .map(|f| f.eol.clone())
                .unwrap_or_else(|| "LF".to_string());
            if let Err(err) = export::write_document(&path, &text, &encoding, bom, &eol) {
                self.alert = Some(AlertState {
                    title: self.t("保存失败", "Save failed"),
                    message: err,
                    confirm: None,
                });
                self.file_menu_open = false;
                return false;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or(title);
            let info = export::FileInfo {
                path: path.to_string_lossy().to_string(),
                name,
                encoding,
                bom,
                eol,
            };
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.file = Some(info);
                tab.untitled = false;
                tab.saved_text = tab.text.clone();
            }
        } else if let Some(info) = existing {
            if let Err(err) = export::write_document(
                std::path::Path::new(&info.path),
                &text,
                &info.encoding,
                info.bom,
                &info.eol,
            ) {
                self.alert = Some(AlertState {
                    title: self.t("保存失败", "Save failed"),
                    message: err,
                    confirm: None,
                });
                self.file_menu_open = false;
                return false;
            } else if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.saved_text = tab.text.clone();
            }
        }
        self.file_menu_open = false;
        true
    }

    /// Saves every dirty tab, leaving the active tab as it was when done.
    fn save_all(&mut self) -> bool {
        let active = self.active;
        let dirty: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.dirty())
            .map(|(index, _)| index)
            .collect();
        for index in dirty {
            self.active = index;
            if !self.save(false) {
                self.active = active;
                return false;
            }
        }
        self.active = active;
        true
    }

    fn confirm_close_tab(&mut self, id: u64) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let title = self.tabs[index].title(self.lang);
        if !self.tabs[index].dirty() {
            self.close_tab(id);
            return;
        }
        let message = match self.lang {
            Lang::Zh => format!(
                "文档“{}”有未保存的更改，关闭将丢失这些更改。确定关闭吗？",
                title
            ),
            Lang::En => format!(
                "\"{}\" has unsaved changes that will be lost. Close it?",
                title
            ),
        };
        self.alert = Some(AlertState {
            title: self.t("有未保存的更改", "Unsaved changes"),
            message,
            confirm: Some(PendingAction::CloseTab(id)),
        });
    }

    fn close_tab(&mut self, id: u64) {
        self.finish_inline_edit();
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.new_tab();
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        } else if self.active > index {
            self.active -= 1;
        }
        self.table_focus = None;
        self.tab_menu_open = false;
    }

    fn insert_markdown(&mut self, snippet: &str) {
        let mut text = self
            .active_tab()
            .map(|t| t.text.clone())
            .unwrap_or_default();
        if let Some((block_index, _, _)) = self.table_focus {
            if let Some(block) = self.tabs[self.active].doc.blocks.get(block_index) {
                let source = self.tabs[self.active].doc.source.clone();
                let lines: Vec<&str> = source.split('\n').collect();
                let at = block.src_end.min(lines.len());
                let mut char_pos = 0;
                for line in lines.iter().take(at) {
                    char_pos += line.len() + 1;
                }
                let mut insertion = String::new();
                insertion.push('\n');
                insertion.push_str(snippet);
                insertion.push('\n');
                text.insert_str(char_pos, &insertion);
            } else {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push('\n');
                text.push_str(snippet);
                text.push('\n');
            }
        } else {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push('\n');
            text.push_str(snippet);
            text.push('\n');
        }
        let before = self.tabs[self.active].text.clone();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.text = text;
            if tab.undo.len() > 200 {
                tab.undo.remove(0);
            }
            tab.undo.push(before);
            tab.redo.clear();
        }
        self.dialog = None;
        self.file_menu_open = false;
        self.table_focus = None;
    }

    fn open_insert_dialog(&mut self, kind: DialogKind) {
        let default_mermaid =
            "graph TD\n  A[开始] --> B{是否发布?}\n  B -->|是| C[导出文档]\n  B -->|否| D[继续编辑]";
        self.dialog = Some(DialogState {
            kind,
            link_url: "https://".to_string(),
            image_url: String::new(),
            image_alt: String::new(),
            mermaid: default_mermaid.to_string(),
            math: "E = mc^2".to_string(),
            math_display: false,
            block: self.table_focus.map(|a| a.0).unwrap_or(0),
            cell: None,
            text: String::new(),
        });
        self.file_menu_open = false;
        self.lang_menu_open = false;
    }

    fn increase_zoom(&mut self, delta: f32) {
        let target = self.zoom_field_mut();
        *target = ((*target + delta) / 5.0).round() * 5.0;
        *target = target.clamp(50.0, 250.0);
    }

    fn zoom_field_mut(&mut self) -> &mut f32 {
        match self.view {
            ViewMode::Render => &mut self.zooms.render,
            ViewMode::Source => &mut self.zooms.source,
            ViewMode::Compare => {
                if self.compare_zoom_source {
                    &mut self.zooms.compare_source
                } else {
                    &mut self.zooms.compare_render
                }
            }
            ViewMode::Reading => &mut self.zooms.reading,
        }
    }

    fn current_zoom(&self) -> f32 {
        match self.view {
            ViewMode::Render => self.zooms.render,
            ViewMode::Source => self.zooms.source,
            ViewMode::Compare => {
                if self.compare_zoom_source {
                    self.zooms.compare_source
                } else {
                    self.zooms.compare_render
                }
            }
            ViewMode::Reading => self.zooms.reading,
        }
    }

    fn switch_view(&mut self, view: ViewMode) {
        self.finish_inline_edit();
        self.view = view;
        self.file_menu_open = false;
        self.lang_menu_open = false;
        self.table_menu_open = false;
    }

    fn show_toast(&mut self, text: String) {
        self.toast = Some((text, 2.6));
    }

    fn page_metrics(&self) -> crate::render::PageMetrics {
        self.page_setup.metrics()
    }
}

fn same_path(a: &str, b: &str) -> bool {
    a.replace('/', "\\").to_lowercase() == b.replace('/', "\\").to_lowercase()
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    let mut present: BTreeMap<&'static str, bool> = BTreeMap::new();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    let fdir = format!("{}\\Fonts\\", windir);
    fn load_font(
        fonts: &mut FontDefinitions,
        present: &mut BTreeMap<&'static str, bool>,
        key: &'static str,
        path: &str,
        index: u32,
    ) {
        if let Ok(bytes) = std::fs::read(path) {
            let data = FontData {
                font: bytes.into(),
                index,
                tweak: Default::default(),
            };
            fonts.font_data.insert(key.to_string(), data);
            present.insert(key, true);
        }
    }
    load_font(
        &mut fonts,
        &mut present,
        "ui",
        &format!("{}segoeui.ttf", fdir),
        0,
    );
    load_font(
        &mut fonts,
        &mut present,
        "ui_bold",
        &format!("{}segoeuib.ttf", fdir),
        0,
    );
    // Light faces for the ribbon captions (button names and group labels), which
    // the reference renders one step lighter than the rest of the chrome.
    load_font(
        &mut fonts,
        &mut present,
        "ui_light",
        &format!("{}segoeuil.ttf", fdir),
        0,
    );
    load_font(
        &mut fonts,
        &mut present,
        "ui_cjk_light",
        &format!("{}msyhl.ttc", fdir),
        0,
    );
    // The Electron build asks for 'Microsoft YaHei' (regular) after Segoe UI, so
    // the CJK fallback here must be msyh.ttc; msyhl is YaHei *Light* and made
    // chrome labels read thinner than the reference next to bold ones.
    load_font(
        &mut fonts,
        &mut present,
        "ui_cjk",
        &format!("{}msyh.ttc", fdir),
        0,
    );
    load_font(
        &mut fonts,
        &mut present,
        "doc",
        &format!("{}msyhl.ttc", fdir),
        0,
    );
    load_font(
        &mut fonts,
        &mut present,
        "doc_bold",
        &format!("{}msyhbd.ttc", fdir),
        0,
    );
    if !present.contains_key("doc") {
        load_font(
            &mut fonts,
            &mut present,
            "doc",
            &format!("{}simhei.ttf", fdir),
            0,
        );
    }
    if !present.contains_key("doc_bold") {
        load_font(
            &mut fonts,
            &mut present,
            "doc_bold",
            &format!("{}simhei.ttf", fdir),
            0,
        );
    }
    load_font(
        &mut fonts,
        &mut present,
        "mono",
        &format!("{}consola.ttf", fdir),
        0,
    );
    load_font(
        &mut fonts,
        &mut present,
        "mono_bold",
        &format!("{}consolab.ttf", fdir),
        0,
    );
    load_font(
        &mut fonts,
        &mut present,
        "song",
        &format!("{}simsun.ttc", fdir),
        0,
    );
    load_font(
        &mut fonts,
        &mut present,
        "kai",
        &format!("{}simkai.ttf", fdir),
        0,
    );
    load_font(
        &mut fonts,
        &mut present,
        "math",
        &format!("{}georgia.ttf", fdir),
        0,
    );
    load_font(
        &mut fonts,
        &mut present,
        "math_it",
        &format!("{}georgiai.ttf", fdir),
        0,
    );
    // Cambria Math (face 1 of the collection) draws the display-size integral
    // the way a math face should: tall, light, with real thick/thin contrast.
    load_font(
        &mut fonts,
        &mut present,
        "math_sym",
        &format!("{}cambria.ttc", fdir),
        1,
    );

    let has = |key: &str| present.get(key).copied().unwrap_or(false);
    let build = |keys: &[&'static str]| -> Vec<String> {
        keys.iter()
            .filter(|k| has(**k))
            .map(|k| k.to_string())
            .collect()
    };

    let proportional = build(&["ui", "ui_cjk", "doc", "song"]);
    if !proportional.is_empty() {
        fonts
            .families
            .insert(FontFamily::Proportional, proportional);
    }
    let monospace = build(&["mono", "mono_bold", "doc", "ui"]);
    if !monospace.is_empty() {
        fonts.families.insert(FontFamily::Monospace, monospace);
    }
    let mut add_family = |name: &str, keys: &[&'static str]| {
        let valid = build(keys);
        if !valid.is_empty() {
            fonts.families.insert(FontFamily::Name(name.into()), valid);
        }
    };
    add_family("ui_bold", &["ui_bold", "doc_bold", "doc", "ui"]);
    add_family("ui_light", &["ui_light", "ui_cjk_light", "ui_cjk", "ui"]);
    add_family("doc", &["doc", "ui"]);
    add_family("doc_bold", &["doc_bold", "doc", "ui_bold", "ui"]);
    add_family("song", &["song", "doc", "ui"]);
    add_family("kai", &["kai", "doc", "ui"]);
    add_family("math", &["math_it", "math", "doc", "ui"]);
    add_family("math_sym", &["math_sym", "math_it", "math", "doc", "ui"]);
    ctx.set_fonts(fonts);
}

fn apply_style(ctx: &egui::Context, theme: &Theme) {
    let mut style = (*ctx.style()).clone();
    let visuals = &mut style.visuals;
    visuals.dark_mode = theme.text == Theme::dark().text;
    visuals.override_text_color = Some(theme.text);
    visuals.panel_fill = theme.panel;
    visuals.window_fill = theme.panel;
    visuals.extreme_bg_color = theme.paper;
    visuals.faint_bg_color = theme.hover;
    visuals.code_bg_color = theme.code_bg;
    visuals.selection.bg_fill = theme.selection;
    visuals.selection.stroke = Stroke::new(1.0, theme.accent);
    visuals.hyperlink_color = theme.link;
    visuals.window_stroke = Stroke::new(1.0, theme.border);
    visuals.window_rounding = Rounding::same(8.0);
    visuals.menu_rounding = Rounding::same(6.0);
    visuals.widgets.noninteractive.bg_fill = theme.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, theme.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, theme.text);
    visuals.widgets.inactive.bg_fill = theme.paper;
    visuals.widgets.inactive.weak_bg_fill = theme.panel;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, theme.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, theme.text);
    visuals.widgets.hovered.bg_fill = theme.hover;
    visuals.widgets.hovered.weak_bg_fill = theme.hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, theme.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, theme.text);
    visuals.widgets.active.bg_fill = theme.accent_weak;
    visuals.widgets.active.weak_bg_fill = theme.accent_weak;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, theme.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, theme.accent);
    // The paper is a light sheet, so the caret has to be dark to be visible at
    // all; egui's default is a pale blue made for dark panels.
    visuals.text_cursor.stroke = Stroke::new(1.5, theme.text);
    // Screenshot runs hold the caret still, so a capture cannot land between
    // two blinks and show nothing.
    visuals.text_cursor.blink = std::env::var("DOCLITE_CARET_STEADY").is_err();
    style.spacing.item_spacing = vec2(6.0, 4.0);
    style.spacing.button_padding = vec2(8.0, 4.0);
    // Electron reserves a 10 px scrollbar and keeps it visible whenever the
    // document overflows; egui's default floating handle fades completely away.
    style.spacing.scroll = egui::style::ScrollStyle {
        floating: true,
        bar_width: 10.0,
        floating_width: 10.0,
        dormant_background_opacity: 1.0,
        dormant_handle_opacity: 1.0,
        foreground_color: true,
        ..egui::style::ScrollStyle::floating()
    };
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(12.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.0, FontFamily::Proportional),
    );
    ctx.set_style(style);
}

// ---------------------------------------------------------------------------
// Small drawing helpers
// ---------------------------------------------------------------------------

fn paint_text(
    painter: &egui::Painter,
    pos: Pos2,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
) -> Rect {
    let font = if bold {
        FontId::new(size, FontFamily::Name("ui_bold".into()))
    } else {
        FontId::new(size, FontFamily::Proportional)
    };
    let galley = painter.layout_no_wrap(text.to_string(), font, color);
    let rect = Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    rect
}

fn ui_font(size: f32, bold: bool) -> FontId {
    if bold {
        FontId::new(size, FontFamily::Name("ui_bold".into()))
    } else {
        FontId::new(size, FontFamily::Proportional)
    }
}

/// Hairline face for chrome labels, the same family the ribbon button names
/// use, so the top row of the ribbon reads as lightly as the buttons below it.
fn ui_light_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("ui_light".into()))
}

/// Single-line layout plus the visible ink box, so chrome text can be centred
/// on the strokes it actually paints rather than on the font's line box (that
/// box carries descender room CJK labels never use, which is what made labels
/// look a pixel low in the titlebar and ribbon).
fn layout_ui_text(
    painter: &egui::Painter,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
) -> (std::sync::Arc<egui::Galley>, Rect) {
    let galley = painter.layout_no_wrap(text.to_string(), ui_font(size, bold), color);
    let ink = crate::render::galley_ink(&galley);
    (galley, ink)
}

/// Draw `text` with `left_x` on the left edge of its ink and `center_y`
/// through the vertical middle of its ink.
fn paint_text_left(
    painter: &egui::Painter,
    left_x: f32,
    center_y: f32,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
) -> Rect {
    let (galley, ink) = layout_ui_text(painter, text, size, color, bold);
    let pos = pos2(left_x - ink.min.x, center_y - ink.center().y);
    painter.galley(pos, galley, color);
    ink.translate(pos.to_vec2())
}

/// Same as `paint_text_left`, drawn in the hairline face.
fn paint_text_left_light(
    painter: &egui::Painter,
    left_x: f32,
    center_y: f32,
    text: &str,
    size: f32,
    color: Color32,
) -> Rect {
    let galley = painter.layout_no_wrap(text.to_string(), ui_light_font(size), color);
    let ink = crate::render::galley_ink(&galley);
    let pos = pos2(left_x - ink.min.x, center_y - ink.center().y);
    painter.galley(pos, galley, color);
    ink.translate(pos.to_vec2())
}

/// Draw `text` centred on `center` by its ink box.
fn paint_text_center(
    painter: &egui::Painter,
    center: Pos2,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
) -> Rect {
    let (galley, ink) = layout_ui_text(painter, text, size, color, bold);
    let pos = pos2(center.x - ink.center().x, center.y - ink.center().y);
    painter.galley(pos, galley, color);
    ink.translate(pos.to_vec2())
}

/// Same as `paint_text_center`, drawn in the hairline face.
fn paint_text_center_light(
    painter: &egui::Painter,
    center: Pos2,
    text: &str,
    size: f32,
    color: Color32,
) -> Rect {
    let galley = painter.layout_no_wrap(text.to_string(), ui_light_font(size), color);
    let ink = crate::render::galley_ink(&galley);
    let pos = pos2(center.x - ink.center().x, center.y - ink.center().y);
    painter.galley(pos, galley, color);
    ink.translate(pos.to_vec2())
}

/// Width of `text` in the face `paint_text_center_light` draws it with, so a
/// tab's hit box matches the glyphs inside it.
fn light_text_width(painter: &egui::Painter, text: &str, size: f32, color: Color32) -> f32 {
    painter
        .layout_no_wrap(text.to_string(), ui_light_font(size), color)
        .size()
        .x
}

fn paint_text_doc(
    painter: &egui::Painter,
    pos: Pos2,
    text: &str,
    size: f32,
    color: Color32,
    bold: bool,
) -> Rect {
    let galley =
        painter.layout_no_wrap(text.to_string(), crate::render::doc_font(size, bold), color);
    let rect = Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    rect
}

fn hit(ui: &Ui, rect: Rect, id: impl std::hash::Hash) -> Response {
    ui.interact(rect, Id::new(("doclite", id)), Sense::click())
}

fn decode_badge_image() -> Option<egui::ColorImage> {
    let bytes = include_bytes!("../assets/doclite-ui.png");
    let decoder = png::Decoder::new(std::io::Cursor::new(&bytes[..]));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..info.buffer_size()];
    let mut pixels = Vec::with_capacity((info.width * info.height) as usize);
    match info.color_type {
        png::ColorType::Rgba => {
            for c in data.chunks_exact(4) {
                pixels.push(Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]));
            }
        }
        png::ColorType::Rgb => {
            for c in data.chunks_exact(3) {
                pixels.push(Color32::from_rgb(c[0], c[1], c[2]));
            }
        }
        _ => return None,
    }
    Some(egui::ColorImage {
        size: [info.width as usize, info.height as usize],
        pixels,
    })
}

fn paint_badge(painter: &egui::Painter, rect: Rect, tex: Option<&egui::TextureHandle>) {
    if let Some(tex) = tex {
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        return;
    }
    let blue = Color32::from_rgb(0x1d, 0x4f, 0xb0);
    painter.rect_filled(rect, 0.0, blue);
    // A broken pale shard, in the spirit of the original paper-shard mark.
    let w = rect.width();
    let h = rect.height();
    let shard = vec![
        pos2(rect.left() + w * 0.16, rect.top() + h * 0.78),
        pos2(rect.left() + w * 0.30, rect.top() + h * 0.34),
        pos2(rect.left() + w * 0.58, rect.top() + h * 0.14),
        pos2(rect.left() + w * 0.84, rect.top() + h * 0.20),
        pos2(rect.left() + w * 0.80, rect.top() + h * 0.62),
        pos2(rect.left() + w * 0.52, rect.top() + h * 0.88),
        pos2(rect.left() + w * 0.26, rect.top() + h * 0.86),
    ];
    painter.add(egui::Shape::convex_polygon(
        shard,
        Color32::from_rgb(0xdd, 0xd6, 0xc2),
        Stroke::NONE,
    ));
    let ink = Color32::from_rgb(0x2b, 0x2a, 0x26);
    let y = rect.top();
    let x = rect.left();
    painter.line_segment(
        [
            pos2(x + w * 0.42, y + h * 0.30),
            pos2(x + w * 0.63, y + h * 0.56),
        ],
        Stroke::new(w * 0.055, ink),
    );
    painter.line_segment(
        [
            pos2(x + w * 0.63, y + h * 0.56),
            pos2(x + w * 0.72, y + h * 0.76),
        ],
        Stroke::new(w * 0.055, ink),
    );
    painter.line_segment(
        [
            pos2(x + w * 0.63, y + h * 0.56),
            pos2(x + w * 0.48, y + h * 0.80),
        ],
        Stroke::new(w * 0.05, ink),
    );
    painter.circle_filled(pos2(x + w * 0.54, y + h * 0.49), w * 0.045, ink);
}

fn update_ribbon_auto_hide(
    auto_hide: bool,
    pinned: bool,
    collapsed: bool,
    menu_open: bool,
    hovered: bool,
    deadline: &mut Option<std::time::Instant>,
    now: std::time::Instant,
) -> bool {
    if hovered {
        *deadline = None;
        return false;
    }
    if !auto_hide || pinned || collapsed || menu_open {
        *deadline = None;
        return false;
    }
    let due = deadline.get_or_insert_with(|| now + std::time::Duration::from_secs(1));
    if now >= *due {
        *deadline = None;
        true
    } else {
        false
    }
}

fn document_scrollbar_style(ui: &mut Ui, theme: &Theme) -> std::sync::Arc<egui::Style> {
    let previous = (*ui.style()).clone();
    let dark = theme.text == Theme::dark().text;
    let thumb = if dark {
        Color32::from_rgb(0x55, 0x5c, 0x66)
    } else {
        Color32::from_rgb(0xc7, 0xcd, 0xd6)
    };
    let thumb_hover = if dark {
        Color32::from_rgb(0x6b, 0x74, 0x80)
    } else {
        Color32::from_rgb(0xaa, 0xb3, 0xc0)
    };
    let visuals = &mut ui.style_mut().visuals;
    visuals.extreme_bg_color = theme.bg;
    visuals.widgets.inactive.fg_stroke.color = thumb;
    visuals.widgets.hovered.fg_stroke.color = thumb_hover;
    visuals.widgets.active.fg_stroke.color = thumb_hover;
    visuals.widgets.inactive.rounding = Rounding::same(5.0);
    visuals.widgets.hovered.rounding = Rounding::same(5.0);
    visuals.widgets.active.rounding = Rounding::same(5.0);
    previous
}

fn paint_scrollbar_arrows(
    ui: &mut Ui,
    viewport: Rect,
    scroll_id: &str,
    scroll: &mut Vec2,
    scroll_max: f32,
    theme: &Theme,
) {
    if scroll_max <= 0.0 {
        return;
    }
    const ARROW_H: f32 = 18.0;
    let track_x = viewport.right() - ui.spacing().scroll.bar_width;
    let up_rect = Rect::from_min_size(
        pos2(track_x, viewport.top()),
        vec2(ui.spacing().scroll.bar_width, ARROW_H),
    );
    let down_rect = Rect::from_min_size(
        pos2(track_x, viewport.bottom() - ARROW_H),
        vec2(ui.spacing().scroll.bar_width, ARROW_H),
    );
    for (rect, direction, key) in [(up_rect, -1.0, "up"), (down_rect, 1.0, "down")] {
        let response = ui.interact(
            rect,
            Id::new((scroll_id, "scrollbar_arrow", key)),
            Sense::click(),
        );
        ui.painter().rect_filled(
            rect,
            0.0,
            if response.hovered() {
                theme.hover
            } else {
                theme.bg
            },
        );
        let center = rect.center();
        let points = if direction < 0.0 {
            vec![
                pos2(center.x, center.y - 3.0),
                pos2(center.x - 4.0, center.y + 2.0),
                pos2(center.x + 4.0, center.y + 2.0),
            ]
        } else {
            vec![
                pos2(center.x, center.y + 3.0),
                pos2(center.x - 4.0, center.y - 2.0),
                pos2(center.x + 4.0, center.y - 2.0),
            ]
        };
        ui.painter().add(egui::Shape::convex_polygon(
            points,
            theme.muted,
            Stroke::NONE,
        ));
        if response.clicked() {
            scroll.y = (scroll.y + direction * 40.0).clamp(0.0, scroll_max);
            ui.ctx().request_repaint();
        }
    }
}

fn rbtn(
    ui: &Ui,
    painter: &egui::Painter,
    round_theme: &Theme,
    rect: Rect,
    icon: Icon,
    label: &str,
    active: bool,
    disabled: bool,
    show_label: bool,
    compact: bool,
    id: impl std::hash::Hash,
) -> Response {
    let response = ui.interact(rect, Id::new(("rbtn", id)), Sense::click());
    let enabled = !disabled;
    if active && enabled {
        painter.rect_filled(rect, 4.0, round_theme.accent_weak);
    } else if response.hovered() && enabled {
        painter.rect_filled(rect, 4.0, round_theme.hover);
    }
    let color = if disabled {
        round_theme.text.gamma_multiply(0.4)
    } else if active {
        round_theme.accent
    } else {
        round_theme.text
    };
    if compact {
        icon_center(
            painter,
            pos2(rect.center().x - 6.0, rect.center().y),
            15.0,
            icon,
            color,
        );
        let galley = painter.layout_no_wrap(
            label.to_string(),
            FontId::new(10.0, FontFamily::Name("ui_light".into())),
            color,
        );
        painter.galley(
            pos2(rect.left() + 22.0, rect.center().y - 7.0),
            galley,
            color,
        );    } else {
        let icon_size = 18.0;
        let icon_y = if show_label {
            rect.top() + 6.5
        } else {
            rect.center().y - icon_size / 2.0
        };
        let stroke = 1.5;
        paint_icon(
            painter,
            pos2(rect.center().x, icon_y + icon_size / 2.0),
            icon_size,
            icon,
            color,
            stroke,
        );
        if show_label {
            let galley = painter.layout_no_wrap(
                label.to_string(),
                FontId::new(10.5, FontFamily::Name("ui_light".into())),
                color,
            );
            let pos = pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 25.0);
            painter.galley(pos, galley, color);
        }
    }
    response
}

fn icon_center(painter: &egui::Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    // Lucide's own ratio is a 2 unit stroke on a 24 unit grid.
    paint_icon(painter, center, size, icon, color, size * 0.085);
}

fn quick_btn(
    ui: &Ui,
    painter: &egui::Painter,
    theme: &Theme,
    rect: Rect,
    icon: Icon,
    id: impl std::hash::Hash,
) -> Response {
    let response = ui.interact(rect, Id::new(("quick", id)), Sense::click());
    if response.hovered() {
        painter.rect_filled(rect, 4.0, theme.hover);
    }
    paint_icon(
        painter,
        rect.center(),
        17.0,
        icon,
        if response.hovered() {
            theme.text
        } else {
            theme.muted
        },
        0.75,
    );
    response
}

fn window_btn(
    ui: &Ui,
    painter: &egui::Painter,
    theme: &Theme,
    rect: Rect,
    icon: Icon,
    id: impl std::hash::Hash,
    close: bool,
) -> Response {
    let response = ui.interact(rect, Id::new(("winbtn", id)), Sense::click());
    if response.hovered() {
        painter.rect_filled(
            rect,
            0.0,
            if close {
                Color32::from_rgb(0xd1, 0x34, 0x38)
            } else {
                theme.hover
            },
        );
    }
    let color = if response.hovered() && close {
        Color32::WHITE
    } else if response.hovered() {
        theme.text
    } else {
        theme.muted
    };
    // Match the reference window controls: Minus 14, Square 12, X 15.
    let (size, width) = match icon {
        Icon::Minimize => (14.0, 0.6),
        Icon::Maximize => (12.0, 0.55),
        Icon::Close => (15.0, 0.65),
        _ => (14.0, 0.6),
    };
    paint_icon(painter, rect.center(), size, icon, color, width);
    response
}

fn menu_item(
    ui: &Ui,
    painter: &egui::Painter,
    theme: &Theme,
    rect: Rect,
    icon: Option<Icon>,
    label: &str,
    id: impl std::hash::Hash,
) -> Response {
    let response = ui.interact(rect, Id::new(("menu", id)), Sense::click());
    if response.hovered() {
        painter.rect_filled(rect, 4.0, theme.hover);
    }
    let mut x = rect.left() + 10.0;
    if let Some(icon) = icon {
        paint_icon(
            painter,
            pos2(x + 8.0, rect.center().y),
            16.0,
            icon,
            theme.text,
            0.85,
        );
        x += 26.0;
    }
    paint_text_left_light(painter, x, rect.center().y, label, 12.5, theme.text);
    response
}

// ---------------------------------------------------------------------------
// Application UI
// ---------------------------------------------------------------------------

/// True when the pointer pressed anywhere outside `rect`: the way a desktop
/// application dismisses an open menu.
fn pressed_outside(ctx: &egui::Context, rect: Rect) -> bool {
    if !ctx.input(|i| i.pointer.any_pressed()) {
        return false;
    }
    ctx.input(|i| i.pointer.interact_pos())
        .map(|pos| !rect.contains(pos))
        .unwrap_or(false)
}

impl App {
    fn save_screenshot_png(path: &std::path::Path, image: &egui::ColorImage) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut encoder = png::Encoder::new(file, image.size[0] as u32, image.size[1] as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        let mut bytes = Vec::with_capacity(image.pixels.len() * 4);
        for pixel in &image.pixels {
            bytes.push(pixel.r());
            bytes.push(pixel.g());
            bytes.push(pixel.b());
            bytes.push(pixel.a());
        }
        writer.write_image_data(&bytes).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let (ctrl, keys) = ctx.input(|i| {
            let mut keys = Vec::new();
            for event in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                {
                    keys.push((*key, modifiers.shift));
                }
            }
            (i.modifiers.command, keys)
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.exit_confirm {
                self.exit_confirm = false;
                return;
            }
            if self.inline_edit.is_some() {
                self.finish_inline_edit();
            }
            self.dialog = None;
            self.find.open = false;
            self.about_open = false;
            self.page_setup_open = false;
            self.print_open = false;
            self.print_pending = 0;
            self.table_props_open = false;
            self.file_menu_open = false;
            self.lang_menu_open = false;
            self.tab_menu_open = false;
            self.ribbon_menu_pos = None;
            self.paste_menu_open = false;
            self.table_menu_open = false;
            self.insert_menu_open = false;
        }
        if !ctrl {
            return;
        }
        for (key, shift_here) in keys {
            if self.inline_edit.is_some() && matches!(key, Key::Z | Key::Y) {
                continue;
            }
            match key {
                Key::S => {
                    if shift_here {
                        let _ = self.save(true);
                    } else if self.tabs[self.active].file.is_some() {
                        let _ = self.save(false);
                    } else {
                        let _ = self.save(true);
                    }
                }
                Key::O => self.open_files(),
                Key::N => self.new_tab(),
                Key::W => {
                    let id = self.tabs[self.active].id;
                    self.confirm_close_tab(id);
                }
                Key::P => self.print_open = true,
                Key::F => {
                    self.find.open = true;
                    self.find.replace_open = false;
                }
                Key::H => {
                    self.find.open = true;
                    self.find.replace_open = true;
                }
                Key::Tab => {
                    if self.tabs.len() > 1 {
                        self.finish_inline_edit();
                        if shift_here {
                            self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
                        } else {
                            self.active = (self.active + 1) % self.tabs.len();
                        }
                        self.table_focus = None;
                    }
                }
                Key::Z => self.undo_edit(),
                Key::Y => self.redo_edit(),
                Key::B => {
                    if !self.format_inline_selection(ctx, "bold") {
                        self.insert_markdown("**文字**");
                    }
                }
                Key::I => {
                    if !self.format_inline_selection(ctx, "italic") {
                        self.insert_markdown("*文字*");
                    }
                }
                Key::Plus | Key::Equals => self.increase_zoom(10.0),
                Key::Minus => self.increase_zoom(-10.0),
                Key::Num0 => {
                    let z = self.zoom_field_mut();
                    *z = 100.0;
                }
                _ => {}
            }
        }
    }

    fn undo_edit(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            if let Some(previous) = tab.undo.pop() {
                tab.redo.push(tab.text.clone());
                tab.text = previous;
            }
        }
    }

    fn redo_edit(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            if let Some(next) = tab.redo.pop() {
                tab.undo.push(tab.text.clone());
                tab.text = next;
            }
        }
    }

    fn badge_texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if self.badge_tex.is_none() {
            if let Some(image) = decode_badge_image() {
                self.badge_tex =
                    Some(ctx.load_texture("doclite_badge", image, egui::TextureOptions::LINEAR));
            }
        }
        self.badge_tex.clone()
    }

    fn draw_titlebar(&mut self, ctx: &egui::Context, theme: &Theme) {
        let mut actions: Vec<Box<dyn FnOnce(&mut App)>> = Vec::new();
        let mut close_window = false;
        egui::TopBottomPanel::top("doclite-titlebar")
            .exact_height(TITLEBAR_H)
            .frame(Frame::none().fill(theme.panel))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter().clone();
                painter.line_segment(
                    [
                        pos2(rect.left(), rect.bottom() - 0.5),
                        pos2(rect.right(), rect.bottom() - 0.5),
                    ],
                    Stroke::new(1.0, theme.border),
                );
                let drag_resp =
                    ui.interact(rect, Id::new("titlebar_drag"), Sense::click_and_drag());
                if drag_resp.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag_resp.double_clicked() {
                    let in_tab_strip = drag_resp.interact_pointer_pos().is_some_and(|pos| {
                        pos.x >= rect.left() + 182.0 && pos.x <= rect.right() - 218.0
                    });
                    if in_tab_strip {
                        actions.push(Box::new(|app| app.new_tab()));
                    } else {
                        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    }
                }
                let mut x = rect.left() + 10.0;
                let badge = Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(30.0, 30.0));
                paint_badge(&painter, badge, self.badge_texture(ctx).as_ref());
                x += 37.0;
                let open_resp = quick_btn(
                    ui,
                    &painter,
                    theme,
                    Rect::from_min_size(pos2(x, rect.top() + 5.0), vec2(28.0, 28.0)),
                    Icon::FolderOpen,
                    "open",
                );
                if open_resp.clicked() {
                    self.open_files();
                }
                x += 30.0;
                let save_resp = quick_btn(
                    ui,
                    &painter,
                    theme,
                    Rect::from_min_size(pos2(x, rect.top() + 5.0), vec2(28.0, 28.0)),
                    Icon::Save,
                    "save",
                );
                if save_resp.clicked() {
                    let _ = self.save(false);
                }
                x += 34.0;
                painter.line_segment(
                    [pos2(x, rect.top() + 10.0), pos2(x, rect.bottom() - 10.0)],
                    Stroke::new(1.0, theme.border),
                );
                x += 7.0;
                let undo_resp = quick_btn(
                    ui,
                    &painter,
                    theme,
                    Rect::from_min_size(pos2(x, rect.top() + 5.0), vec2(28.0, 28.0)),
                    Icon::Undo,
                    "undo",
                );
                if undo_resp.clicked() {
                    self.undo_edit();
                }
                x += 30.0;
                let redo_resp = quick_btn(
                    ui,
                    &painter,
                    theme,
                    Rect::from_min_size(pos2(x, rect.top() + 5.0), vec2(28.0, 28.0)),
                    Icon::Redo,
                    "redo",
                );
                if redo_resp.clicked() {
                    self.redo_edit();
                }
                x += 34.0;

                let right_start = rect.right() - 42.0 * 3.0 - 38.0;
                let mut tab_x = x;
                let tab_area_right = right_start - 54.0;
                let tab_count = self.tabs.len();
                for i in 0..tab_count {
                    let title = self.tabs[i].title(self.lang);
                    let active = i == self.active;
                    let title_width = painter
                        .layout_no_wrap(
                            title.clone(),
                            FontId::new(12.0, FontFamily::Proportional),
                            theme.text,
                        )
                        .size()
                        .x;
                    let width = (title_width + 52.0).clamp(96.0, 218.0);
                    if tab_x + width > tab_area_right {
                        break;
                    }
                    let tab_rect =
                        Rect::from_min_size(pos2(tab_x, rect.top() + 7.33), vec2(width, 30.0));
                    let response =
                        ui.interact(tab_rect, Id::new(("tab", self.tabs[i].id)), Sense::click());
                    if active {
                        painter.rect_filled(
                            tab_rect,
                            Rounding {
                                nw: 6.0,
                                ne: 6.0,
                                sw: 0.0,
                                se: 0.0,
                            },
                            theme.paper,
                        );
                        painter.rect_stroke(
                            tab_rect,
                            Rounding {
                                nw: 6.0,
                                ne: 6.0,
                                sw: 0.0,
                                se: 0.0,
                            },
                            Stroke::new(1.0, theme.border),
                        );
                    } else if response.hovered() {
                        painter.rect_filled(
                            tab_rect,
                            Rounding {
                                nw: 6.0,
                                ne: 6.0,
                                sw: 0.0,
                                se: 0.0,
                            },
                            theme.hover,
                        );
                    }
                    let icon_color = if active { theme.accent } else { theme.muted };
                    paint_icon(
                        &painter,
                        pos2(tab_rect.left() + 15.5, tab_rect.center().y),
                        13.0,
                        Icon::FileText,
                        icon_color,
                        0.55,
                    );
                    let text_color = if active { theme.text } else { theme.muted };
                    paint_text_left(
                        &painter,
                        tab_rect.left() + 28.0,
                        tab_rect.center().y,
                        &title,
                        12.0,
                        text_color,
                        active,
                    );
                    let mut close_x = tab_rect.right() - 15.0;
                    if self.tabs[i].dirty() {
                        painter.circle_filled(
                            pos2(close_x - 12.0, tab_rect.center().y),
                            3.0,
                            Color32::from_rgb(0xc2, 0x6b, 0x2b),
                        );
                        close_x -= 8.0;
                    }
                    let close_rect = Rect::from_center_size(
                        pos2(close_x, tab_rect.center().y),
                        vec2(16.0, 16.0),
                    );
                    let close_resp = ui.interact(
                        close_rect,
                        Id::new(("tabclose", self.tabs[i].id)),
                        Sense::click(),
                    );
                    if close_resp.hovered() {
                        painter.rect_filled(close_rect, 3.0, theme.hover);
                    }
                    paint_icon(
                        &painter,
                        close_rect.center(),
                        12.0,
                        Icon::Close,
                        if close_resp.hovered() {
                            theme.text
                        } else {
                            theme.muted
                        },
                        0.5,
                    );
                    if close_resp.clicked() || response.middle_clicked() {
                        let id = self.tabs[i].id;
                        actions.push(Box::new(move |app: &mut App| app.confirm_close_tab(id)));
                    } else if response.clicked() {
                        self.finish_inline_edit();
                        self.active = i;
                        self.table_focus = None;
                    }
                    tab_x += width + 2.0;
                }
                let plus_rect =
                    Rect::from_min_size(pos2(tab_x + 5.0, rect.top() + 9.33), vec2(48.0, 26.0));
                painter.rect_filled(plus_rect, 6.0, theme.panel);
                painter.rect_stroke(plus_rect, 6.0, Stroke::new(1.0, theme.border));
                let new_part = Rect::from_min_size(plus_rect.min, vec2(28.0, 26.0));
                let plus_click = ui.interact(new_part, Id::new("newtab"), Sense::click());
                if plus_click.hovered() {
                    painter.rect_filled(
                        new_part,
                        Rounding {
                            nw: 5.0,
                            ne: 0.0,
                            sw: 5.0,
                            se: 0.0,
                        },
                        theme.hover,
                    );
                }
                paint_icon(
                    &painter,
                    pos2(plus_rect.left() + 14.0, plus_rect.center().y),
                    15.0,
                    Icon::Plus,
                    theme.muted,
                    0.62,
                );
                if plus_click.clicked() {
                    actions.push(Box::new(|app: &mut App| {
                        app.new_tab();
                        app.table_focus = None;
                    }));
                }
                let caret_rect = Rect::from_min_size(
                    pos2(plus_rect.left() + 28.0, plus_rect.top()),
                    vec2(20.0, 26.0),
                );
                painter.line_segment(
                    [
                        pos2(caret_rect.left(), caret_rect.top() + 1.0),
                        pos2(caret_rect.left(), caret_rect.bottom() - 1.0),
                    ],
                    Stroke::new(1.0, theme.border),
                );
                let caret_click = ui.interact(caret_rect, Id::new("tabcaret"), Sense::click());
                if caret_click.hovered() {
                    painter.rect_filled(
                        caret_rect,
                        Rounding {
                            nw: 0.0,
                            ne: 5.0,
                            sw: 0.0,
                            se: 5.0,
                        },
                        theme.hover,
                    );
                }
                paint_icon(
                    &painter,
                    caret_rect.center(),
                    13.0,
                    Icon::ChevronDown,
                    theme.muted,
                    0.55,
                );
                if caret_click.clicked() {
                    self.tab_menu_open = !self.tab_menu_open;
                    self.tab_menu_pos = pos2(caret_rect.right() + 4.0, rect.bottom() + 2.0);
                }

                let theme_rect =
                    Rect::from_min_size(pos2(right_start, rect.top() + 5.0), vec2(28.0, 28.0));
                let theme_icon = match self.theme_choice {
                    ThemeChoice::Light => Icon::Moon,
                    ThemeChoice::Dark => Icon::Sun,
                    ThemeChoice::Eye => Icon::Leaf,
                    ThemeChoice::System => Icon::Monitor,
                };
                let theme_resp = quick_btn(ui, &painter, theme, theme_rect, theme_icon, "theme");
                if theme_resp.clicked() {
                    self.cycle_theme();
                }
                let mut bx = rect.right() - 126.0;
                let min_resp = window_btn(
                    ui,
                    &painter,
                    theme,
                    Rect::from_min_size(pos2(bx, rect.top()), vec2(42.0, 38.0)),
                    Icon::Minimize,
                    "min",
                    false,
                );
                if min_resp.clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                bx += 42.0;
                let max_resp = window_btn(
                    ui,
                    &painter,
                    theme,
                    Rect::from_min_size(pos2(bx, rect.top()), vec2(42.0, 38.0)),
                    Icon::Maximize,
                    "max",
                    false,
                );
                if max_resp.clicked() {
                    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
                bx += 42.0;
                let close_resp = window_btn(
                    ui,
                    &painter,
                    theme,
                    Rect::from_min_size(pos2(bx, rect.top()), vec2(42.0, 38.0)),
                    Icon::Close,
                    "close",
                    true,
                );
                if close_resp.clicked() {
                    let dirty = self.tabs.iter().any(|t| t.dirty());
                    if dirty {
                        self.allow_close = false;
                        self.exit_confirm = true;
                    } else {
                        self.allow_close = true;
                        close_window = true;
                    }
                }
            });
        for action in actions {
            action(self);
        }
        if close_window {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl App {
    fn draw_ribbon(&mut self, ctx: &egui::Context, theme: &Theme) {
        let hidden = self.ribbon_collapsed;
        let tabs_h = RIBBON_TABS_H;
        let panel_h = if hidden { 0.0 } else { RIBBON_PANEL_H };
        let total_h = tabs_h + panel_h;
        let ribbon_rect = Rect::from_min_size(
            pos2(0.0, TITLEBAR_H),
            vec2(ctx.screen_rect().width(), total_h),
        );
        let mut file_click = false;
        let mut lang_click = false;
        let mut ribbon_double_click = false;
        egui::TopBottomPanel::top("doclite-ribbon")
            .exact_height(total_h)
            .frame(Frame::none().fill(theme.panel))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter().clone();
                painter.line_segment(
                    [
                        pos2(rect.left(), rect.top() + tabs_h - 0.5),
                        pos2(rect.right(), rect.top() + tabs_h - 0.5),
                    ],
                    Stroke::new(1.0, theme.border),
                );
                painter.line_segment(
                    [
                        pos2(rect.left(), rect.bottom() - 0.5),
                        pos2(rect.right(), rect.bottom() - 0.5),
                    ],
                    Stroke::new(1.0, theme.border),
                );
                // File button: transparent until hovered or expanded, like the Electron ribbon.
                let file_rect = Rect::from_min_size(
                    pos2(rect.left() + 8.0, rect.top()),
                    vec2(69.0, tabs_h - 0.67),
                );
                let file_resp = ui.interact(file_rect, Id::new("ftab"), Sense::click());
                let file_active = self.file_menu_open;
                let file_bg = if file_active || file_resp.hovered() {
                    theme.hover
                } else {
                    theme.panel
                };
                let file_fg = theme.text;
                painter.rect_filled(file_rect, 0.0, file_bg);
                // .ftab in the reference: padding-left 10, icon 15, gap 6.
                paint_icon(
                    &painter,
                    pos2(file_rect.left() + 17.5, file_rect.center().y),
                    15.0,
                    Icon::Menu,
                    file_fg,
                    1.0,
                );
                paint_text_left_light(
                    &painter,
                    file_rect.left() + 31.0,
                    file_rect.center().y,
                    &self.t("文件", "File"),
                    12.5,
                    file_fg,
                );
                if file_active {
                    painter.line_segment(
                        [
                            pos2(file_rect.left(), file_rect.bottom() - 1.0),
                            pos2(file_rect.right(), file_rect.bottom() - 1.0),
                        ],
                        Stroke::new(2.0, theme.accent),
                    );
                }
                if file_resp.clicked() {
                    file_click = true;
                }

                let mut x = file_rect.right() + 8.0;
                let tabs: [(RibbonTab, String); 4] = [
                    (RibbonTab::Home, self.t("开始", "Home")),
                    (RibbonTab::Insert, self.t("插入", "Insert")),
                    (RibbonTab::View, self.t("视图", "View")),
                    (RibbonTab::Help, self.t("帮助", "Help")),
                ];
                let mut clicked_tab: Option<RibbonTab> = None;
                for (kind, label) in &tabs {
                    let label_width = light_text_width(&painter, label, 12.5, theme.text);
                    let w = label_width + 30.0;
                    let tab_rect = Rect::from_min_size(pos2(x, rect.top()), vec2(w, tabs_h));
                    let response = ui.interact(
                        tab_rect,
                        Id::new(("ribbon_tab", format!("{:?}", kind))),
                        Sense::click(),
                    );
                    let active = self.ribbon_tab == *kind;
                    if active {
                        painter.line_segment(
                            [
                                pos2(tab_rect.left(), tab_rect.bottom() - 1.0),
                                pos2(tab_rect.right(), tab_rect.bottom() - 1.0),
                            ],
                            Stroke::new(2.0, theme.accent),
                        );
                    } else if response.hovered() {
                        painter.rect_filled(tab_rect, 0.0, theme.hover);
                    }
                    paint_text_center_light(
                        &painter,
                        tab_rect.center(),
                        label,
                        12.5,
                        if active { theme.accent } else { theme.muted },
                    );
                    if response.clicked() {
                        clicked_tab = Some(*kind);
                    }
                    if response.double_clicked() {
                        ribbon_double_click = true;
                    }
                    x += w + 2.0;
                    if *kind == RibbonTab::View {
                        if self.table_focus.is_some() && self.view == ViewMode::Render {
                            let table_label = self.t("表格工具", "Table tools");
                            let table_label_width =
                                light_text_width(&painter, &table_label, 12.5, theme.text);
                            let tw = table_label_width + 30.0;
                            let trect = Rect::from_min_size(pos2(x, rect.top()), vec2(tw, tabs_h));
                            let tresp =
                                ui.interact(trect, Id::new("ribbon_table_tab"), Sense::click());
                            let tactive = self.ribbon_tab == RibbonTab::Table;
                            if tactive {
                                painter.line_segment(
                                    [
                                        pos2(trect.left(), trect.bottom() - 1.0),
                                        pos2(trect.right(), trect.bottom() - 1.0),
                                    ],
                                    Stroke::new(2.0, theme.accent),
                                );
                            }
                            paint_text_center_light(
                                &painter,
                                trect.center(),
                                &table_label,
                                12.5,
                                if tactive { theme.accent } else { theme.muted },
                            );
                            if tresp.clicked() {
                                clicked_tab = Some(RibbonTab::Table);
                            }
                            if tresp.double_clicked() {
                                ribbon_double_click = true;
                            }
                            x += tw + 2.0;
                        }
                    }
                }
                if let Some(kind) = clicked_tab {
                    if kind != RibbonTab::Table {
                        self.tab_before_table = kind;
                        self.table_focus = None;
                    }
                    self.ribbon_tab = kind;
                    self.ribbon_collapsed = false;
                    self.ribbon_hide_deadline = None;
                    self.file_menu_open = false;
                    self.lang_menu_open = false;
                    self.table_menu_open = false;
                    self.insert_menu_open = false;
                }
                if ribbon_double_click {
                    self.ribbon_collapsed = true;
                    self.ribbon_hide_deadline = None;
                }
                // Language picker: the chip names the language you can switch to.
                let lang_label = match self.lang {
                    Lang::En => "语言",
                    Lang::Zh => "Language",
                };
                let lang_text_width = painter
                    .layout_no_wrap(
                        lang_label.to_string(),
                        FontId::new(11.5, FontFamily::Proportional),
                        theme.muted,
                    )
                    .size()
                    .x;
                let lang_width = lang_text_width + 31.0;
                if x + lang_width + 12.0 < rect.right() - 60.0 {
                    let lang_rect = Rect::from_min_size(
                        pos2(x + 6.0, rect.top() + 4.0),
                        vec2(lang_width, 24.0),
                    );
                    let response = ui.interact(lang_rect, Id::new("langtab"), Sense::click());
                    if response.hovered() || self.lang_menu_open {
                        painter.rect_filled(
                            lang_rect,
                            4.0,
                            if self.lang_menu_open {
                                theme.accent_weak
                            } else {
                                theme.hover
                            },
                        );
                    }
                    painter.rect_stroke(
                        lang_rect,
                        4.0,
                        Stroke::new(
                            1.0,
                            if self.lang_menu_open {
                                theme.accent
                            } else {
                                theme.border
                            },
                        ),
                    );
                    paint_text_left(
                        &painter,
                        lang_rect.left() + 8.0,
                        lang_rect.center().y,
                        lang_label,
                        11.5,
                        if self.lang_menu_open {
                            theme.accent
                        } else {
                            theme.muted
                        },
                        false,
                    );
                    paint_icon(
                        &painter,
                        pos2(lang_rect.right() - 10.0, lang_rect.center().y),
                        12.0,
                        Icon::ChevronDown,
                        theme.muted,
                        1.1,
                    );
                    if response.clicked() {
                        lang_click = true;
                        self.lang_menu_pos =
                            pos2(lang_rect.right() - 178.0, rect.top() + tabs_h + 4.0);
                    }
                }
                // Collapse.
                let collapse_rect = Rect::from_min_size(
                    pos2(rect.right() - 36.0, rect.top() + 2.67),
                    vec2(28.0, 26.0),
                );
                let cresp = ui.interact(collapse_rect, Id::new("ribbon_collapse"), Sense::click());
                if cresp.hovered() {
                    painter.rect_filled(collapse_rect, 4.0, theme.hover);
                }
                paint_icon(
                    &painter,
                    collapse_rect.center(),
                    13.0,
                    if self.ribbon_collapsed {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronUp
                    },
                    theme.muted,
                    1.15,
                );
                if cresp.clicked() {
                    self.ribbon_collapsed = !self.ribbon_collapsed;
                }

                if !hidden {
                    let panel = Rect::from_min_size(
                        pos2(rect.left(), rect.top() + tabs_h),
                        vec2(rect.width(), panel_h),
                    );
                    let resp = ui.interact(panel, Id::new("ribbon_panel_bg"), Sense::click());
                    if resp.secondary_clicked() {
                        if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                            if panel.contains(pos) {
                                self.ribbon_menu_pos = Some(pos);
                                self.file_menu_open = false;
                            }
                        }
                    }
                    // The ribbon is wider than the window once every group is
                    // shown; the design keeps the whole strip scrollable.
                    let max_scroll = (self.ribbon_content_w - panel.width() + 16.0).max(0.0);
                    self.ribbon_scroll = self.ribbon_scroll.clamp(0.0, max_scroll);
                    let pointer_over_panel = ui
                        .input(|i| i.pointer.hover_pos())
                        .is_some_and(|pointer| panel.contains(pointer));
                    if pointer_over_panel && max_scroll > 0.0 {
                        let (scroll, shift) = ui.input(|i| (i.smooth_scroll_delta, i.modifiers.shift));
                        // A narrowed style gallery scrolls on its own; do not also
                        // drag the whole strip while the pointer sits on it.
                        let gallery_owns = self.style_band_max > 0.0
                            && ui
                                .input(|i| i.pointer.hover_pos())
                                .is_some_and(|pointer| self.style_band.contains(pointer));
                        let delta = if gallery_owns {
                            0.0
                        } else if shift {
                            scroll.y
                        } else {
                            scroll.x - scroll.y
                        };
                        if delta.abs() > 0.0 {
                            self.ribbon_scroll =
                                (self.ribbon_scroll + delta * 0.5).clamp(0.0, max_scroll);
                        }
                    }
                    let content_painter = painter.with_clip_rect(panel);
                    let scroll = self.ribbon_scroll;
                    // Cleared every frame; only the style gallery sets it again.
                    self.style_band_max = 0.0;
                    let end = match self.ribbon_tab {
                        RibbonTab::Home => self.ribbon_home(ui, &content_painter, theme, panel, scroll),
                        RibbonTab::Insert => {
                            self.ribbon_insert(ui, &content_painter, theme, panel, scroll)
                        }
                        RibbonTab::View => self.ribbon_view(ui, &content_painter, theme, panel, scroll),
                        RibbonTab::Help => self.ribbon_help(ui, &painter, theme, panel),
                        RibbonTab::Table => self.ribbon_table(ui, &painter, theme, panel),
                    };
                    self.ribbon_content_w = end - panel.left() - 8.0 + scroll;
                    if max_scroll > 0.0 && pointer_over_panel {
                        self.paint_ribbon_scrollbar(ui, &painter, theme, panel, max_scroll);
                    }
                }
            });
        if file_click {
            self.file_menu_open = !self.file_menu_open;
            self.ribbon_menu_pos = None;
        }
        if lang_click {
            self.lang_menu_open = !self.lang_menu_open;
            self.file_menu_open = false;
        }

        // Match Electron: selecting a tab reopens the ribbon, hovering it cancels
        // auto-hide, and leaving it collapses the panel after a one-second delay.
        let now = std::time::Instant::now();
        let ribbon_hovered = ctx
            .input(|input| input.pointer.hover_pos())
            .is_some_and(|pointer| ribbon_rect.contains(pointer));
        if update_ribbon_auto_hide(
            self.ribbon_options.auto_hide,
            self.ribbon_options.pinned,
            self.ribbon_collapsed,
            self.ribbon_menu_pos.is_some(),
            ribbon_hovered,
            &mut self.ribbon_hide_deadline,
            now,
        ) {
            self.ribbon_collapsed = true;
            ctx.request_repaint();
        }
        if let Some(deadline) = self.ribbon_hide_deadline {
            ctx.request_repaint_after(deadline.saturating_duration_since(now));
        }
    }

    fn paint_ribbon_scrollbar(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        theme: &Theme,
        panel: Rect,
        max_scroll: f32,
    ) {
        let track = Rect::from_min_max(
            pos2(panel.left() + 4.0, panel.bottom() - 6.0),
            pos2(panel.right() - 4.0, panel.bottom()),
        );
        painter.rect_filled(
            track,
            1.0,
            Color32::from_rgba_unmultiplied(
                theme.border.r(),
                theme.border.g(),
                theme.border.b(),
                160,
            ),
        );
        let visible = self.ribbon_content_w.max(panel.width());
        let handle_w = (track.width() * (panel.width() / visible)).max(48.0);
        let travel = (track.width() - handle_w).max(0.0);
        let t = if max_scroll > 0.0 {
            (self.ribbon_scroll / max_scroll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let handle = Rect::from_min_size(
            pos2(track.left() + travel * t, track.top()),
            vec2(handle_w, track.height()),
        );
        let response = ui.interact(track, Id::new("ribbon_hscroll"), Sense::drag());
        if response.dragged() || response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if response.dragged() && travel > 0.0 {
            if let Some(pointer) = ui.ctx().input(|i| i.pointer.interact_pos()) {
                let ratio = ((pointer.x - track.left() - handle_w / 2.0) / travel).clamp(0.0, 1.0);
                self.ribbon_scroll = ratio * max_scroll;
            }
        }
        let active = response.dragged() || response.hovered();
        painter.rect_filled(
            handle,
            1.0,
            if active {
                theme.accent
            } else {
                theme.muted.gamma_multiply(0.75)
            },
        );
    }

    fn group_label(
        &self,
        painter: &egui::Painter,
        theme: &Theme,
        left: f32,
        end: f32,
        panel: Rect,
        label: &str,
    ) {
        if !self.ribbon_options.show_group_labels {
            return;
        }
        let galley = painter.layout_no_wrap(
            label.to_string(),
            FontId::new(10.5, FontFamily::Name("ui_light".into())),
            theme.muted,
        );
        painter.galley(
            pos2(
                (left + end) / 2.0 - galley.size().x / 2.0,
                panel.bottom() - 25.0,
            ),
            galley,
            theme.muted,
        );
    }

    fn ribbon_home(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        theme: &Theme,
        panel: Rect,
        scroll: f32,
    ) -> f32 {
        let mut x = panel.left() + 8.0 - scroll;
        let top = panel.top() + 3.0;
        let show = self.ribbon_options.show_labels;
        let w = if show {
            if self.lang.is_en() {
                78.0
            } else {
                48.0
            }
        } else {
            40.0
        };
        let limit = panel.right() + scroll;

        // Clipboard
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "clipboard", start, limit);
        {
            let gp = &group;
            x += 7.0;
            paint_text(
                gp,
                pos2(x, top + 3.0),
                &self.t("粘贴模式", "Paste mode"),
                10.0,
                theme.muted,
                false,
            );
            let sel = Rect::from_min_size(pos2(x, top + 17.0), vec2(96.0, 26.0));
            let sresp = ui.interact(sel, Id::new("paste_mode"), Sense::click());
            if sresp.hovered() {
                gp.rect_filled(sel, 4.0, theme.hover);
            }
            gp.rect_filled(sel, 4.0, theme.panel);
            gp.rect_stroke(sel, 4.0, Stroke::new(1.0, theme.border));
            let mode_label = match self.paste_mode {
                PasteMode::Rich => self.t("保留格式", "Keep formatting"),
                PasteMode::Plain => self.t("纯文本", "Plain text"),
                PasteMode::Markdown => "Markdown".to_string(),
                PasteMode::Image => self.t("图片", "Image"),
            };
            paint_text(
                gp,
                pos2(sel.left() + 7.0, sel.center().y - 6.5),
                &mode_label,
                11.0,
                theme.text,
                false,
            );
            paint_icon(
                gp,
                pos2(sel.right() - 10.0, sel.center().y),
                11.0,
                Icon::ChevronDown,
                theme.muted,
                1.5,
            );
            if sresp.clicked() {
                self.paste_menu_open = !self.paste_menu_open;
                self.paste_menu_pos = pos2(sel.left(), sel.bottom() + 4.0);
            }
            x += 96.0;
            x += 7.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "clipboard",
            &self.t("剪贴板", "Clipboard"),
            start,
            x,
            saved,
        ) + 1.0;

        // Edit
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "edit", start, limit);
        {
            let gp = &group;
            let undo_resp = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x + 7.0, top), vec2(w, 52.0)),
                Icon::Undo,
                &self.t("撤销", "Undo"),
                false,
                false,
                show,
                false,
                "undo2",
            );
            if undo_resp.clicked() {
                self.undo_edit();
            }
            x += 7.0 + w + 2.0;
            let redo_resp = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Redo,
                &self.t("重做", "Redo"),
                false,
                false,
                show,
                false,
                "redo2",
            );
            if redo_resp.clicked() {
                self.redo_edit();
            }
            x += w + 7.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "edit",
            &self.t("编辑", "Edit"),
            start,
            x,
            saved,
        ) + 1.0;

        // Find
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "find", start, limit);
        {
            let gp = &group;
            let find_resp = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x + 7.0, top), vec2(w, 52.0)),
                Icon::Search,
                &self.t("查找", "Find"),
                false,
                false,
                show,
                false,
                "find",
            );
            if find_resp.clicked() {
                self.find.open = true;
                self.find.replace_open = false;
            }
            x += 7.0 + w + 2.0;
            let replace_resp = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Replace,
                &self.t("替换", "Replace"),
                false,
                false,
                show,
                false,
                "replace",
            );
            if replace_resp.clicked() {
                self.find.open = true;
                self.find.replace_open = true;
            }
            x += w + 7.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "find",
            &self.t("查找", "Find"),
            start,
            x,
            saved,
        ) + 1.0;

        // Font
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "font", start, limit);
        {
            let gp = &group;
            let font_items = [
                (Icon::Bold, self.t("加粗", "Bold"), "bold"),
                (Icon::Italic, self.t("斜体", "Italic"), "italic"),
                (Icon::Strike, self.t("删除线", "Strikethrough"), "strike"),
                (Icon::CodeTag, self.t("行内代码", "Inline code"), "icode"),
                (Icon::Superscript, self.t("上标", "Superscript"), "sup"),
                (Icon::Subscript, self.t("下标", "Subscript"), "sub"),
            ];
            let mut bx = x + 7.0;
            for (icon, label, key) in font_items {
                let resp = rbtn(
                    ui,
                    gp,
                    theme,
                    Rect::from_min_size(pos2(bx, top), vec2(w, 52.0)),
                    icon,
                    &label,
                    false,
                    false,
                    show,
                    false,
                    key,
                );
                if resp.clicked() {
                    if !self.format_inline_selection(ui.ctx(), key) {
                        let snippet = match key {
                            "bold" => "**文字**",
                            "italic" => "*文字*",
                            "strike" => "~~文字~~",
                            "icode" => "`代码`",
                            "sup" => "^上标^",
                            _ => "~下标~",
                        };
                        self.insert_markdown(snippet);
                    }
                }
                bx += w + 2.0;
            }
            x = bx + 5.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "font",
            &self.t("字体", "Font"),
            start,
            x,
            saved,
        ) + 1.0;

        // Paragraph: one single row of nine buttons, per the design.
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "paragraph", start, limit);
        {
            let gp = &group;
            let para_items = [
                (Icon::Bullets, self.t("项目符号", "Bullets"), "bul"),
                (Icon::Numbering, self.t("编号", "Numbering"), "num"),
                (
                    Icon::IndentDecrease,
                    self.t("减少缩进", "Decrease indent"),
                    "out",
                ),
                (
                    Icon::IndentIncrease,
                    self.t("增加缩进", "Increase indent"),
                    "in",
                ),
                (Icon::AlignLeft, self.t("左对齐", "Align left"), "left"),
                (Icon::AlignCenter, self.t("居中", "Center"), "center"),
                (Icon::AlignRight, self.t("右对齐", "Align right"), "right"),
                (Icon::AlignJustify, self.t("两端对齐", "Justify"), "justify"),
                (Icon::Quote, self.t("引用", "Quote"), "quote"),
            ];
            let mut bx = x + 7.0;
            for (icon, label, key) in para_items {
                let active = match key {
                    "left" => self.selected_block_align() == Some(Align::Left),
                    "center" => self.selected_block_align() == Some(Align::Center),
                    "right" => self.selected_block_align() == Some(Align::Right),
                    "justify" => self.selected_block_align() == Some(Align::Justify),
                    _ => false,
                };
                let resp = rbtn(
                    ui,
                    gp,
                    theme,
                    Rect::from_min_size(pos2(bx, top), vec2(w, 52.0)),
                    icon,
                    &label,
                    active,
                    false,
                    show,
                    false,
                    key,
                );
                if resp.clicked() {
                    match key {
                        "bul" => self.insert_markdown("- 列表项\n- 第二项"),
                        "num" => self.insert_markdown("1. 第一项\n2. 第二项"),
                        "out" | "in" => {
                            self.show_toast("请在源码模式下使用 Tab / Shift+Tab 调整缩进".to_string())
                        }
                        "left" => self.apply_align(Align::Left),
                        "center" => self.apply_align(Align::Center),
                        "right" => self.apply_align(Align::Right),
                        "justify" => self.apply_align(Align::Justify),
                        "quote" => self.insert_markdown("> 引用文字"),
                        _ => {}
                    }
                }
                bx += w + 2.0;
            }
            x = bx + 5.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "paragraph",
            &self.t("段落", "Paragraph"),
            start,
            x,
            saved,
        ) + 1.0;

        // Style gallery: one row of Word-style cards, headings preview their
        // own size and weight without scaling with the document zoom.
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "styles", start, limit);
        {
            let heading = self.selected_block_heading();
            let active_border = if self.dark() {
                Color32::from_rgb(0x66, 0x70, 0x85)
            } else {
                Color32::from_rgb(0xb5, 0xbc, 0xc7)
            };
            let pad = 7.0;
            // Measure the cards first. A group narrowed by its resizer keeps a
            // gallery scrollbar of its own instead of clipping the tail cards.
            let mut widths = [0f32; 7];
            let mut total = 0.0f32;
            for level in 0u8..=6 {
                let label = if level == 0 {
                    self.t("正文", "Normal")
                } else {
                    match self.lang {
                        Lang::Zh => format!("标题 {}", level),
                        Lang::En => format!("Heading {}", level),
                    }
                };
                let font_size = match level {
                    0 => 11.5,
                    1 => 15.0,
                    2 => 14.0,
                    3 => 13.5,
                    4 => 13.0,
                    5 => 12.5,
                    _ => 12.0,
                };
                let family = if level == 0 {
                    FontFamily::Proportional
                } else {
                    FontFamily::Name("ui_bold".into())
                };
                let galley = group.layout_no_wrap(label, FontId::new(font_size, family), theme.text);
                let card_w = (galley.size().x + 16.0).max(54.0);
                widths[level as usize] = card_w;
                total += card_w + if level < 6 { 4.0 } else { 0.0 };
            }
            let avail = saved
                .map(|right| (right - start - pad * 2.0).max(0.0))
                .unwrap_or(total);
            let max_s = (total - avail).max(0.0);
            // The band is taller than the cards so the selection box drawn
            // around the active style keeps its top and bottom edges: a clip
            // flush with the card rect used to cut the bottom stroke off, which
            // made the box read as two loose vertical bars.
            // Two points of slack on each side: the active card's border is
            // stroked half outside its rect, so a clip flush with the card
            // would shave the first card's left edge and the last one's right
            // edge — the plain `正文` box opens the row and lost its left side.
            let band = Rect::from_min_size(
                pos2(start + pad - 2.0, top + 5.0),
                vec2(avail + 4.0, 49.0),
            );
            self.style_band = band;
            self.style_band_max = max_s;
            self.style_scroll = self.style_scroll.clamp(0.0, max_s);
            if max_s > 0.0 && ui.rect_contains_pointer(band) {
                let d = ui.input(|i| i.smooth_scroll_delta);
                let delta = if d.x != 0.0 { d.x } else { -d.y };
                if delta != 0.0 {
                    self.style_scroll = (self.style_scroll + delta * 0.5).clamp(0.0, max_s);
                }
            }
            let gal = group.with_clip_rect(band);
            let mut bx = band.left() + 2.0 - self.style_scroll;
            for level in 0u8..=6 {
                let label = if level == 0 {
                    self.t("正文", "Normal")
                } else {
                    match self.lang {
                        Lang::Zh => format!("标题 {}", level),
                        Lang::En => format!("Heading {}", level),
                    }
                };
                let font_size = match level {
                    0 => 11.5,
                    1 => 15.0,
                    2 => 14.0,
                    3 => 13.5,
                    4 => 13.0,
                    5 => 12.5,
                    _ => 12.0,
                };
                let family = if level == 0 {
                    FontFamily::Proportional
                } else {
                    FontFamily::Name("ui_bold".into())
                };
                let galley = gal.layout_no_wrap(label, FontId::new(font_size, family), theme.text);
                let card_w = widths[level as usize];
                // Snap the card to the pixel grid so the 2 pt border lands on
                // whole pixels: otherwise the bottom edge falls on a fractional
                // row and picks up an extra antialiased row, reading heavier
                // than the other three sides.
                let ppp = ui.ctx().pixels_per_point().max(1.0);
                let snap = |v: f32| (v * ppp).round() / ppp;
                let card = Rect::from_min_max(
                    pos2(snap(bx), snap(top + 8.0)),
                    pos2(snap(bx + card_w), snap(top + 52.0)),
                );
                let active = heading == Some(level);
                let hit = card.intersect(band);
                if hit.width() > 0.5 {
                    let resp = ui.interact(hit, Id::new(("stylecard", level)), Sense::click());
                    if resp.hovered() && !active {
                        gal.rect_filled(card, 3.0, theme.hover);
                    }
                    if active {
                        // Soft drop shadow like `box-shadow: 0 1px 2px`: a faint
                        // band under the card, kept faint enough that the 2 pt
                        // border still reads as one weight on all four sides.
                        gal.rect_filled(
                            Rect::from_min_max(
                                pos2(card.left() + 5.0, card.bottom() + 1.0),
                                pos2(card.right() - 5.0, card.bottom() + 3.0),
                            ),
                            2.0,
                            Color32::from_rgba_unmultiplied(15, 23, 42, 10),
                        );
                        gal.rect_filled(card, 3.0, theme.paper);
                        gal.rect_stroke(card, 3.0, Stroke::new(2.0, active_border));
                    }
                    gal.galley(
                        pos2(
                            card.center().x - galley.size().x / 2.0,
                            card.center().y - galley.size().y / 2.0,
                        ),
                        galley,
                        theme.text,
                    );
                    if resp.clicked() {
                        self.set_block_heading(level);
                    }
                } else {
                    gal.galley(
                        pos2(
                            card.center().x - galley.size().x / 2.0,
                            card.center().y - galley.size().y / 2.0,
                        ),
                        galley,
                        theme.text,
                    );
                }
                bx += card_w + 4.0;
            }
            if max_s > 0.0 {
                let track = Rect::from_min_max(
                    pos2(band.left(), band.bottom() + 2.0),
                    pos2(band.right(), band.bottom() + 6.0),
                );
                gal.rect_filled(
                    track,
                    1.0,
                    Color32::from_rgba_unmultiplied(
                        theme.border.r(),
                        theme.border.g(),
                        theme.border.b(),
                        160,
                    ),
                );
                let handle_w = (track.width() * (avail / total)).max(24.0);
                let travel = (track.width() - handle_w).max(0.0);
                let t = (self.style_scroll / max_s).clamp(0.0, 1.0);
                let handle = Rect::from_min_size(
                    pos2(track.left() + travel * t, track.top()),
                    vec2(handle_w, track.height()),
                );
                let resp = ui.interact(track, Id::new("style_hscroll"), Sense::drag());
                if resp.dragged() && travel > 0.0 {
                    if let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) {
                        let ratio = ((pointer.x - track.left() - handle_w / 2.0) / travel)
                            .clamp(0.0, 1.0);
                        self.style_scroll = ratio * max_s;
                    }
                }
                let active = resp.dragged() || resp.hovered();
                gal.rect_filled(
                    handle,
                    1.0,
                    if active {
                        theme.accent
                    } else {
                        theme.muted.gamma_multiply(0.75)
                    },
                );
            }
            x = start + pad + total + 3.0;
        }
        self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "styles",
            &self.t("样式", "Styles"),
            start,
            x,
            saved,
        )
    }

    fn ribbon_insert(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        theme: &Theme,
        panel: Rect,
        scroll: f32,
    ) -> f32 {
        let mut x = panel.left() + 8.0 - scroll;
        let top = panel.top() + 3.0;
        let show = self.ribbon_options.show_labels;
        let w = if show {
            if self.lang.is_en() {
                78.0
            } else {
                48.0
            }
        } else {
            40.0
        };
        let limit = panel.right() + scroll;
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "insert", start, limit);
        {
            let gp = &group;
            x += 7.0;
            let items = [
                (Icon::Link, self.t("链接", "Link"), "link"),
                (Icon::Image, self.t("图片", "Image"), "image"),
                (Icon::Table, self.t("表格", "Table"), "table"),
                (Icon::Workflow, "Mermaid".to_string(), "mermaid"),
                (Icon::Sigma, self.t("公式", "Formula"), "math"),
                (Icon::CodeBlock, self.t("代码块", "Code block"), "code"),
                (Icon::Minus, self.t("分割线", "Divider"), "rule"),
            ];
            for (icon, label, key) in items {
                let resp = rbtn(
                    ui,
                    gp,
                    theme,
                    Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                    icon,
                    &label,
                    self.insert_menu_open && key == "table",
                    false,
                    show,
                    false,
                    key,
                );
                if key == "table" {
                    paint_icon(
                        gp,
                        pos2(x + w - 8.0, top + 45.0),
                        9.0,
                        Icon::ChevronDown,
                        theme.muted,
                        1.2,
                    );
                }
                if resp.clicked() {
                    match key {
                        "link" => self.open_insert_dialog(DialogKind::Link),
                        "image" => self.open_insert_dialog(DialogKind::Image),
                        "table" => {
                            self.insert_menu_open = !self.insert_menu_open;
                            self.insert_menu_pos = pos2(x, panel.bottom() + 2.0);
                        }
                        "mermaid" => self.open_insert_dialog(DialogKind::Mermaid),
                        "math" => self.open_insert_dialog(DialogKind::Math),
                        "code" => self.insert_markdown("```ts\n// 代码\n```"),
                        "rule" => self.insert_markdown("---"),
                        _ => {}
                    }
                }
                x += w + 2.0;
            }
            x += 5.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "insert",
            &self.t("插入", "Insert"),
            start,
            x,
            saved,
        ) + 1.0;
        let hint = self.t(
            "Mermaid 支持流程 / 时序 / 甘特等图；公式支持行内 $…$ 与公式块 $$…$$，也可从“插入”入口完成。",
            "Mermaid supports flow, sequence and Gantt diagrams. Formulas work inline as $…$ or as blocks $$…$$; both can also be inserted from the Insert tab.",
        );
        let job = egui::text::LayoutJob::simple(
            hint,
            FontId::new(11.5, FontFamily::Proportional),
            theme.muted,
            225.0,
        );
        let galley = ui.ctx().fonts(|f| f.layout_job(job));
        painter.galley(pos2(x + 12.0, panel.top() + 12.0), galley, theme.muted);
        x + 240.0
    }

    fn ribbon_view(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        theme: &Theme,
        panel: Rect,
        scroll: f32,
    ) -> f32 {
        let mut x = panel.left() + 8.0 - scroll;
        let top = panel.top() + 3.0;
        let show = self.ribbon_options.show_labels;
        let w = if show {
            if self.lang.is_en() {
                78.0
            } else {
                48.0
            }
        } else {
            40.0
        };
        let limit = panel.right() + scroll;

        // Mode
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "mode", start, limit);
        {
            let gp = &group;
            let modes = [
                (Icon::FileText, self.t("渲染", "Render"), ViewMode::Render),
                (Icon::FileCode, self.t("源码", "Source"), ViewMode::Source),
                (Icon::Columns, self.t("对照", "Compare"), ViewMode::Compare),
                (Icon::Eye, self.t("阅读", "Reading"), ViewMode::Reading),
            ];
            x += 7.0;
            for (icon, label, mode) in modes {
                let resp = rbtn(
                    ui,
                    gp,
                    theme,
                    Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                    icon,
                    &label,
                    self.view == mode,
                    false,
                    show,
                    false,
                    format!("mode{:?}", mode),
                );
                if resp.clicked() {
                    self.switch_view(mode);
                }
                x += w + 2.0;
            }
            x += 5.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "mode",
            &self.t("模式", "Mode"),
            start,
            x,
            saved,
        ) + 1.0;

        // Page
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "page", start, limit);
        {
            let gp = &group;
            x += 7.0;
            let pag = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Rows,
                &self.t("分页", "Pagination"),
                self.pagination,
                false,
                show,
                false,
                "pagination",
            );
            if pag.clicked() {
                self.pagination = !self.pagination;
            }
            x += w + 2.0;
            let setup = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Settings,
                &self.t("页面设置", "Page setup"),
                false,
                false,
                show,
                false,
                "pagesetup",
            );
            if setup.clicked() {
                self.page_draft = self.page_setup;
                self.page_setup_open = true;
                self.file_menu_open = false;
            }
            x += w + 7.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "page",
            &self.t("页面", "Page"),
            start,
            x,
            saved,
        ) + 1.0;

        // Split
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "split", start, limit);
        {
            let gp = &group;
            x += 7.0;
            let split_visible = self.view == ViewMode::Compare || self.split_open;
            let split = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::PanelRight,
                &self.t("分屏", "Split"),
                split_visible,
                self.view == ViewMode::Compare,
                show,
                false,
                "split",
            );
            if split.clicked() && self.view != ViewMode::Compare {
                self.split_open = !self.split_open;
            }
            x += w + 2.0;
            let vert = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Columns,
                &self.t("垂直", "Vertical"),
                self.split_axis == SplitAxis::Vertical && split_visible,
                false,
                show,
                false,
                "vertsplit",
            );
            if vert.clicked() {
                self.split_axis = SplitAxis::Vertical;
                if self.view != ViewMode::Compare {
                    self.split_open = true;
                }
            }
            x += w + 2.0;
            let horiz = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Rows,
                &self.t("水平", "Horizontal"),
                self.split_axis == SplitAxis::Horizontal && split_visible,
                false,
                show,
                false,
                "horizsplit",
            );
            if horiz.clicked() {
                self.split_axis = SplitAxis::Horizontal;
                if self.view != ViewMode::Compare {
                    self.split_open = true;
                }
            }
            x += w + 2.0;
            let sync = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Sync,
                &self.t("同步", "Sync"),
                self.sync_scroll && self.view == ViewMode::Compare,
                self.view != ViewMode::Compare,
                show,
                false,
                "sync",
            );
            if sync.clicked() {
                self.sync_scroll = !self.sync_scroll;
            }
            x += w + 2.0;
            let diff = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Diff,
                &self.t("差异", "Diff"),
                self.diff_mode && self.view == ViewMode::Compare,
                self.view != ViewMode::Compare,
                show,
                false,
                "diff",
            );
            if diff.clicked() {
                self.diff_mode = !self.diff_mode;
            }
            x += w + 7.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "split",
            &self.t("分屏", "Split"),
            start,
            x,
            saved,
        ) + 1.0;

        // Display
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "appearance", start, limit);
        {
            let gp = &group;
            x += 7.0;
            for (choice, icon, label, key) in [
                (ThemeChoice::Light, Icon::Sun, self.t("浅色", "Light"), "light"),
                (ThemeChoice::Dark, Icon::Moon, self.t("深色", "Dark"), "dark"),
                (
                    ThemeChoice::System,
                    Icon::Monitor,
                    self.t("跟随系统", "System"),
                    "system",
                ),
                (
                    ThemeChoice::Eye,
                    Icon::Leaf,
                    self.t("护眼", "Eye care"),
                    "eye",
                ),
            ] {
                let active = self.theme_choice == choice;
                let resp = rbtn(
                    ui,
                    gp,
                    theme,
                    Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                    icon,
                    &label,
                    active,
                    false,
                    show,
                    false,
                    key,
                );
                if resp.clicked() {
                    self.theme_choice = choice;
                }
                x += w + 2.0;
            }
            x += 5.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "appearance",
            &self.t("显示", "Appearance"),
            start,
            x,
            saved,
        ) + 1.0;

        // Output
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "output", start, limit);
        {
            let gp = &group;
            x += 7.0;
            let ex = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Download,
                &self.t("导出", "Export"),
                false,
                false,
                show,
                false,
                "exportbtn",
            );
            if ex.clicked() {
                self.open_insert_dialog(DialogKind::Export);
            }
            x += w + 2.0;
            let prev = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Printer,
                &self.t("打印预览", "Print preview"),
                false,
                false,
                show,
                false,
                "printpreview",
            );
            if prev.clicked() {
                self.print_open = true;
            }
            x += w + 2.0;
            let print = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::Printer,
                &self.t("打印", "Print"),
                false,
                false,
                show,
                false,
                "printbtn",
            );
            if print.clicked() {
                self.print_open = true;
                self.print_pending = PRINT_PREVIEW_FRAMES;
            }
            x += w + 7.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "output",
            &self.t("输出", "Output"),
            start,
            x,
            saved,
        ) + 1.0;

        // Zoom
        let start = x;
        let (group, saved) = self.begin_group(painter, panel, "zoom", start, limit);
        {
            let gp = &group;
            x += 7.0;
            let out = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::ZoomOut,
                &self.t("缩小", "Zoom out"),
                false,
                false,
                show,
                false,
                "zoomout",
            );
            if out.clicked() {
                self.increase_zoom(-10.0);
            }
            x += w + 2.0;
            let value_rect = Rect::from_min_size(pos2(x, top), vec2(52.0, 52.0));
            paint_text(
                gp,
                pos2(value_rect.center().x - 24.0, value_rect.center().y - 6.0),
                &zoom_label(self.current_zoom()),
                11.5,
                theme.muted,
                false,
            );
            if self.view == ViewMode::Compare {
                paint_text(
                    gp,
                    pos2(value_rect.center().x - 24.0, value_rect.center().y - 24.0),
                    &self.t("渲染", "Render"),
                    9.5,
                    theme.muted,
                    false,
                );
            }
            x += 52.0 + 2.0;
            let zin = rbtn(
                ui,
                gp,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
                Icon::ZoomIn,
                &self.t("放大", "Zoom in"),
                false,
                false,
                show,
                false,
                "zoomin",
            );
            if zin.clicked() {
                self.increase_zoom(10.0);
            }
            x += w + 7.0;
        }
        x = self.finish_group(
            ui,
            painter,
            theme,
            panel,
            "zoom",
            &self.t("缩放", "Zoom"),
            start,
            x,
            saved,
        ) + 1.0;
        let hint = self.t(
            "渲染 / 源码 / 对照 / 阅读均支持缩放；对照模式将鼠标移到某一栏后，可用 Ctrl+滚轮单独缩放该栏。",
            "Render, Source, Compare and Reading all support zoom. In Compare mode, move the pointer over a pane and use Ctrl + wheel to zoom that pane independently.",
        );
        let job = egui::text::LayoutJob::simple(
            hint,
            FontId::new(11.5, FontFamily::Proportional),
            theme.muted,
            225.0,
        );
        let galley = ui.ctx().fonts(|f| f.layout_job(job));
        painter.galley(pos2(x + 14.0, panel.top() + 12.0), galley, theme.muted);
        x + 240.0
    }

    fn ribbon_help(&mut self, ui: &Ui, painter: &egui::Painter, theme: &Theme, panel: Rect) -> f32 {
        let mut x = panel.left() + 8.0;
        let top = panel.top() + 3.0;
        let show = self.ribbon_options.show_labels;
        let w = if show {
            if self.lang.is_en() {
                78.0
            } else {
                48.0
            }
        } else {
            40.0
        };
        let mut group_start = x;
        x += 7.0;
        let shortcuts = rbtn(
            ui,
            painter,
            theme,
            Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
            Icon::Book,
            &self.t("快捷键", "Shortcuts"),
            false,
            false,
            show,
            false,
            "shortcuts",
        );
        if shortcuts.clicked() {
            let text = self.t(
                "快捷键：Ctrl/Cmd+S 保存，Ctrl/Cmd+O 打开，Ctrl/Cmd+F 查找，Ctrl/Cmd+H 替换，Ctrl+B 加粗，Ctrl+I 斜体，Ctrl+Z 撤销，Ctrl+Y 重做；视图内可用 Ctrl+滚轮缩放。",
                "Shortcuts: Ctrl/Cmd+S save, Ctrl/Cmd+O open, Ctrl/Cmd+F find, Ctrl/Cmd+H replace, Ctrl+B bold, Ctrl+I italic, Ctrl+Z undo, Ctrl+Y redo; Ctrl + wheel zooms inside a view.",
            );
            self.alert = Some(AlertState {
                title: self.t("快捷键", "Shortcuts"),
                message: text,
                confirm: None,
            });
        }
        x += w + 7.0;
        painter.line_segment(
            [pos2(x, panel.top() + 3.0), pos2(x, panel.bottom() - 6.0)],
            Stroke::new(1.0, theme.border),
        );
        self.group_label(
            painter,
            theme,
            group_start,
            x,
            panel,
            &self.t("快捷键", "Shortcuts"),
        );
        x += 1.0;

        group_start = x;
        x += 7.0;
        let about = rbtn(
            ui,
            painter,
            theme,
            Rect::from_min_size(pos2(x, top), vec2(w, 52.0)),
            Icon::Info,
            &self.t("关于小文", "About Doc Lite"),
            false,
            false,
            show,
            false,
            "aboutbtn",
        );
        if about.clicked() {
            self.about_open = true;
            self.file_menu_open = false;
        }
        x += w + 7.0;
        painter.line_segment(
            [pos2(x, panel.top() + 3.0), pos2(x, panel.bottom() - 6.0)],
            Stroke::new(1.0, theme.border),
        );
        self.group_label(
            painter,
            theme,
            group_start,
            x,
            panel,
            &self.t("关于小文", "About"),
        );
        x += 1.0;

        group_start = x;
        x += 7.0;
        let icon_rect = Rect::from_min_size(pos2(x, top + 6.0), vec2(38.0, 38.0));
        paint_badge(painter, icon_rect, self.badge_texture(ui.ctx()).as_ref());
        let title = self.t("小文 Doc Lite", "Doc Lite");
        paint_text(
            painter,
            pos2(x + 46.0, top + 6.0),
            &title,
            13.0,
            theme.text,
            true,
        );
        paint_text(
            painter,
            pos2(x + 46.0, top + 26.0),
            &format!(
                "v{} · {}",
                APP_VERSION,
                self.t("多文件版", "Multi-file edition")
            ),
            10.5,
            theme.muted,
            false,
        );
        x += 210.0;
        painter.line_segment(
            [pos2(x, panel.top() + 3.0), pos2(x, panel.bottom() - 6.0)],
            Stroke::new(1.0, theme.border),
        );
        self.group_label(
            painter,
            theme,
            group_start,
            x,
            panel,
            &self.t("版本", "Version"),
        );
        let hint = self.t(
            "Markdown 优先、Word 式操作；支持 Mermaid、公式、上下标与多格式导出。作者信息见“关于小文”。",
            "Markdown-first editing with Word-style commands. Mermaid, formulas, super/subscripts and multiple export formats are supported. See About Doc Lite for author information.",
        );
        let job = egui::text::LayoutJob::simple(
            hint,
            FontId::new(11.5, FontFamily::Proportional),
            theme.muted,
            260.0,
        );
        let galley = ui.ctx().fonts(|f| f.layout_job(job));
        painter.galley(pos2(x + 16.0, panel.top() + 12.0), galley, theme.muted);
        x
    }

    fn selected_block_heading(&self) -> Option<u8> {
        let index = self.selected_block?;
        let block = self.tabs[self.active].doc.blocks.get(index)?;
        match &block.kind {
            BlockKind::Heading { level, .. } => Some(*level),
            _ => Some(0),
        }
    }

    fn selected_block_align(&self) -> Option<Align> {
        let index = self.selected_block?;
        self.tabs[self.active]
            .doc
            .blocks
            .get(index)
            .map(|b| b.align)
    }

    fn set_block_heading(&mut self, level: u8) {
        let Some(index) = self.selected_block else {
            if level == 0 {
                return;
            }
            self.insert_markdown(&format!("{} 标题", "#".repeat(level as usize)));
            return;
        };
        let doc = self.tabs[self.active].doc.clone();
        let Some(block) = doc.blocks.get(index) else {
            return;
        };
        let raw = doc.source_for_block(index).unwrap_or_default();
        let text_content = raw
            .lines()
            .map(|line| {
                let mut t = line.trim_start();
                if t.starts_with('#') {
                    t = t.trim_start_matches('#').trim_start();
                }
                if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("> ") {
                    t = &t[2..];
                }
                t
            })
            .collect::<Vec<_>>()
            .join(" ");
        let new_text = if level == 0 {
            text_content
        } else {
            format!("{} {}", "#".repeat(level as usize), text_content)
        };
        self.replace_block_source(index, &new_text);
    }

    fn apply_align(&mut self, align: Align) {
        let Some(index) = self.selected_block else {
            self.show_toast(
                self.t("请先在文档中点击一个段落", "Click a paragraph first")
                    .to_string(),
            );
            return;
        };
        let doc = self.tabs[self.active].doc.clone();
        let Some(block) = doc.blocks.get(index) else {
            return;
        };
        let raw = doc.source_for_block(index).unwrap_or_default();
        let lines: Vec<String> = self.tabs[self.active]
            .text
            .split('\n')
            .map(|s| s.to_string())
            .collect();
        let mut start_line = block.src_start;
        let has_comment = start_line > 0
            && lines
                .get(start_line - 1)
                .map(|l| l.trim().starts_with("<!-- align:"))
                .unwrap_or(false);
        if has_comment {
            start_line -= 1;
        }
        let mut result: Vec<String> = Vec::new();
        for line in lines.iter().take(start_line) {
            result.push(line.clone());
        }
        if align != Align::Left {
            result.push(format!("<!-- align:{} -->", align.css()));
        }
        for line in raw.split('\n') {
            result.push(line.to_string());
        }
        for line in lines.iter().skip(block.src_end) {
            result.push(line.clone());
        }
        let before = self.tabs[self.active].text.clone();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.undo.push(before);
            tab.redo.clear();
            tab.text = result.join("\n");
            tab.ensure_doc();
        }
    }

    fn replace_block_source(&mut self, index: usize, new_text: &str) {
        let doc = self.tabs[self.active].doc.clone();
        let Some(block) = doc.blocks.get(index) else {
            return;
        };
        let lines: Vec<&str> = self.tabs[self.active].text.split('\n').collect();
        let start = block.src_start.min(lines.len());
        let end = block.src_end.min(lines.len());
        let mut out: Vec<String> = Vec::new();
        for line in lines.iter().take(start) {
            out.push(line.to_string());
        }
        for line in new_text.split('\n') {
            out.push(line.to_string());
        }
        for line in lines.iter().skip(end) {
            out.push(line.to_string());
        }
        let before = self.tabs[self.active].text.clone();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.undo.push(before);
            tab.redo.clear();
            tab.text = out.join("\n");
            tab.ensure_doc();
        }
        self.table_focus = None;
        self.selected_block = None;
    }
}

impl App {
    fn table_context(&self) -> Option<(usize, TableBlock, usize, usize)> {
        let (block_index, row, col) = self.table_focus?;
        let block = self.tabs[self.active].doc.blocks.get(block_index)?;
        match &block.kind {
            BlockKind::Table(table) => Some((block_index, table.clone(), row, col)),
            _ => None,
        }
    }

    fn ribbon_table(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        theme: &Theme,
        panel: Rect,
    ) -> f32 {
        let Some((_, table, focus_row, focus_col)) = self.table_context() else {
            return self.ribbon_home(ui, painter, theme, panel, 0.0);
        };
        let mut x = panel.left() + 8.0;
        let top = panel.top() + 3.0;
        let show = self.ribbon_options.show_labels;
        let bw = if show {
            if self.lang.is_en() {
                84.0
            } else {
                56.0
            }
        } else {
            44.0
        };
        // Table meta
        let group_start = x;
        x += 7.0;
        let card = Rect::from_min_size(pos2(x, top + 2.0), vec2(62.0, 48.0));
        paint_icon(
            painter,
            pos2(card.left() + 13.0, card.top() + 12.0),
            18.0,
            Icon::Table2,
            theme.muted,
            1.7,
        );
        paint_text(
            painter,
            pos2(card.left() + 25.0, card.top() + 4.0),
            &format!("{} × {}", table.rows.len() + 1, table.header.len()),
            13.0,
            theme.text,
            true,
        );
        paint_text(
            painter,
            pos2(card.left() + 4.0, card.top() + 28.0),
            &self.t("当前表格", "Current table"),
            9.0,
            theme.muted,
            false,
        );
        x += 62.0 + 4.0;
        let props = rbtn(
            ui,
            painter,
            theme,
            Rect::from_min_size(pos2(x, top), vec2(bw, 52.0)),
            Icon::Sliders,
            &self.t("表格属性", "Table properties"),
            false,
            false,
            show,
            false,
            "tprops",
        );
        if props.clicked() {
            self.table_props_open = true;
        }
        x += bw + 2.0;
        let del = rbtn(
            ui,
            painter,
            theme,
            Rect::from_min_size(pos2(x, top), vec2(bw, 52.0)),
            Icon::Trash,
            &self.t("删除表格", "Delete table"),
            false,
            false,
            show,
            false,
            "tdeltable",
        );
        if del.clicked() {
            self.table_op("delete_table");
        }
        x += bw + 7.0;
        painter.line_segment(
            [pos2(x, panel.top() + 3.0), pos2(x, panel.bottom() - 6.0)],
            Stroke::new(1.0, theme.border),
        );
        self.group_label(
            painter,
            theme,
            group_start,
            x,
            panel,
            &self.t("表格", "Table"),
        );
        x += 1.0;

        // Rows and columns
        let group_start = x;
        x += 7.0;
        for (icon, zh, en, op, disabled) in [
            (
                Icon::ArrowUpLine,
                "上方行",
                "Row above",
                "row_above",
                focus_row == 0,
            ),
            (
                Icon::ArrowDownLine,
                "下方行",
                "Row below",
                "row_below",
                false,
            ),
            (
                Icon::Trash,
                "删除行",
                "Delete row",
                "row_delete",
                focus_row == 0,
            ),
            (
                Icon::ArrowLeftLine,
                "左侧列",
                "Column left",
                "col_left",
                false,
            ),
            (
                Icon::ArrowRightLine,
                "右侧列",
                "Column right",
                "col_right",
                false,
            ),
            (
                Icon::Trash,
                "删除列",
                "Delete column",
                "col_delete",
                table.header.len() <= 1,
            ),
        ] {
            let resp = rbtn(
                ui,
                painter,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(bw, 52.0)),
                icon,
                &self.t(zh, en),
                false,
                disabled,
                show,
                false,
                op,
            );
            if resp.clicked() && !disabled {
                self.table_op(op);
            }
            x += bw + 2.0;
        }
        x += 5.0;
        painter.line_segment(
            [pos2(x, panel.top() + 3.0), pos2(x, panel.bottom() - 6.0)],
            Stroke::new(1.0, theme.border),
        );
        self.group_label(
            painter,
            theme,
            group_start,
            x,
            panel,
            &self.t("行和列", "Rows & columns"),
        );
        x += 1.0;

        // Alignment
        let group_start = x;
        x += 7.0;
        let current_align = table.aligns.get(focus_col).copied().unwrap_or(Align::Left);
        for (icon, zh, en, align) in [
            (Icon::AlignLeft, "左对齐", "Align left", Align::Left),
            (Icon::AlignCenter, "居中", "Center", Align::Center),
            (Icon::AlignRight, "右对齐", "Align right", Align::Right),
        ] {
            let resp = rbtn(
                ui,
                painter,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(bw, 52.0)),
                icon,
                &self.t(zh, en),
                current_align == align,
                false,
                show,
                false,
                format!("colalign{}", align.css()),
            );
            if resp.clicked() {
                self.table_set_align(align);
            }
            x += bw + 2.0;
        }
        x += 5.0;
        painter.line_segment(
            [pos2(x, panel.top() + 3.0), pos2(x, panel.bottom() - 6.0)],
            Stroke::new(1.0, theme.border),
        );
        self.group_label(
            painter,
            theme,
            group_start,
            x,
            panel,
            &self.t("对齐方式", "Alignment"),
        );
        x += 1.0;

        // Data
        let group_start = x;
        x += 7.0;
        for (icon, zh, en, op) in [
            (Icon::ArrowUp, "升序", "Ascending", "sort_asc"),
            (Icon::ArrowDown, "降序", "Descending", "sort_desc"),
        ] {
            let resp = rbtn(
                ui,
                painter,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(bw, 52.0)),
                icon,
                &self.t(zh, en),
                false,
                false,
                show,
                false,
                op,
            );
            if resp.clicked() {
                self.table_op(op);
            }
            x += bw + 2.0;
        }
        x += 5.0;
        painter.line_segment(
            [pos2(x, panel.top() + 3.0), pos2(x, panel.bottom() - 6.0)],
            Stroke::new(1.0, theme.border),
        );
        self.group_label(
            painter,
            theme,
            group_start,
            x,
            panel,
            &self.t("数据", "Data"),
        );
        x += 1.0;

        // Selection
        let group_start = x;
        x += 7.0;
        for (zh, en, op) in [
            ("选择行", "Select row", "select_row"),
            ("选择列", "Select column", "select_col"),
            ("整张表格", "Whole table", "select_table"),
        ] {
            let resp = rbtn(
                ui,
                painter,
                theme,
                Rect::from_min_size(pos2(x, top), vec2(bw, 52.0)),
                Icon::Cursor,
                &self.t(zh, en),
                false,
                false,
                show,
                false,
                op,
            );
            if resp.clicked() {
                self.table_op(op);
            }
            x += bw + 2.0;
        }
        x += 5.0;
        painter.line_segment(
            [pos2(x, panel.top() + 3.0), pos2(x, panel.bottom() - 6.0)],
            Stroke::new(1.0, theme.border),
        );
        self.group_label(
            painter,
            theme,
            group_start,
            x,
            panel,
            &self.t("选择", "Select"),
        );
        x += 1.0;

        // Styles
        let group_start = x;
        x += 7.0;
        for (style, zh, en) in [
            (TableStyle::Grid, "网格", "Grid"),
            (TableStyle::ThreeLine, "三线表", "Three-line"),
            (TableStyle::Striped, "斑马纹", "Striped"),
            (TableStyle::Compact, "紧凑", "Compact"),
        ] {
            let rect = Rect::from_min_size(pos2(x, top + 2.0), vec2(56.0, 50.0));
            let resp = ui.interact(rect, Id::new(("tstyle", style.key())), Sense::click());
            let active = table.style == style;
            if resp.hovered() || active {
                painter.rect_filled(
                    rect,
                    4.0,
                    if active {
                        theme.accent_weak
                    } else {
                        theme.hover
                    },
                );
            }
            let preview = Rect::from_min_size(pos2(x + 8.0, top + 8.0), vec2(30.0, 16.0));
            painter.rect_stroke(preview, 1.0, Stroke::new(1.0, theme.border));
            match style {
                TableStyle::ThreeLine => {
                    painter.line_segment(
                        [preview.left_top(), preview.right_top()],
                        Stroke::new(2.0, theme.text),
                    );
                    painter.line_segment(
                        [preview.left_bottom(), preview.right_bottom()],
                        Stroke::new(2.0, theme.text),
                    );
                    painter.line_segment(
                        [
                            pos2(preview.left(), preview.center().y),
                            pos2(preview.right(), preview.center().y),
                        ],
                        Stroke::new(1.0, theme.border),
                    );
                }
                TableStyle::Striped => {
                    painter.rect_filled(
                        Rect::from_min_max(
                            preview.left_top(),
                            pos2(preview.right(), preview.center().y),
                        ),
                        0.0,
                        theme.table_head,
                    );
                }
                TableStyle::Compact => {
                    painter.line_segment(
                        [
                            pos2(preview.left(), preview.top() + 5.0),
                            pos2(preview.right(), preview.top() + 5.0),
                        ],
                        Stroke::new(1.0, theme.border),
                    );
                    painter.line_segment(
                        [
                            pos2(preview.left(), preview.bottom() - 5.0),
                            pos2(preview.right(), preview.bottom() - 5.0),
                        ],
                        Stroke::new(1.0, theme.border),
                    );
                }
                TableStyle::Grid => {
                    painter.line_segment(
                        [
                            pos2(preview.center().x, preview.top()),
                            pos2(preview.center().x, preview.bottom()),
                        ],
                        Stroke::new(1.0, theme.border),
                    );
                    painter.line_segment(
                        [
                            pos2(preview.left(), preview.center().y),
                            pos2(preview.right(), preview.center().y),
                        ],
                        Stroke::new(1.0, theme.border),
                    );
                }
            }
            paint_text(
                painter,
                pos2(
                    rect.left() + (rect.width() - 9.0 * zh.chars().count() as f32) / 2.0,
                    rect.bottom() - 16.0,
                ),
                &self.t(zh, en),
                9.0,
                if active { theme.accent } else { theme.text },
                false,
            );
            if resp.clicked() {
                self.table_set_style(style);
            }
            x += 58.0;
        }
        x += 4.0;
        self.group_label(
            painter,
            theme,
            group_start,
            x,
            panel,
            &self.t("表格样式", "Table styles"),
        );
        x
    }

    fn table_set_style(&mut self, style: TableStyle) {
        let Some((index, mut table, _, _)) = self.table_context() else {
            return;
        };
        table.style = style;
        let source = markdown::rebuild_table_source(&table);
        self.replace_block_source_keep_table(index, &source);
    }

    fn table_set_align(&mut self, align: Align) {
        let Some((index, mut table, _, col)) = self.table_context() else {
            return;
        };
        if col < table.aligns.len() {
            table.aligns[col] = align;
            let source = markdown::rebuild_table_source(&table);
            self.replace_block_source_keep_table(index, &source);
        }
    }

    fn replace_block_source_keep_table(&mut self, index: usize, new_text: &str) {
        let doc = self.tabs[self.active].doc.clone();
        let Some(block) = doc.blocks.get(index) else {
            return;
        };
        let lines: Vec<&str> = self.tabs[self.active].text.split('\n').collect();
        let mut out: Vec<String> = Vec::new();
        for line in lines.iter().take(block.src_start) {
            out.push(line.to_string());
        }
        for line in new_text.split('\n') {
            out.push(line.to_string());
        }
        for line in lines.iter().skip(block.src_end) {
            out.push(line.to_string());
        }
        let before = self.tabs[self.active].text.clone();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.undo.push(before);
            tab.redo.clear();
            tab.text = out.join("\n");
            tab.ensure_doc();
        }
    }

    fn table_op(&mut self, op: &str) {
        let Some((index, mut table, row, col)) = self.table_context() else {
            return;
        };
        match op {
            "row_above" => {
                if row > 0 {
                    table
                        .rows
                        .insert(row - 1, vec![Vec::new(); table.header.len()]);
                    self.table_focus = Some((index, row - 1, col));
                }
            }
            "row_below" => {
                let at = if row == 0 { 0 } else { row };
                table.rows.insert(at, vec![Vec::new(); table.header.len()]);
                self.table_focus = Some((index, row + 1, col));
            }
            "row_delete" => {
                if row > 0 && !table.rows.is_empty() {
                    let at = (row - 1).min(table.rows.len() - 1);
                    table.rows.remove(at);
                    let new_row = row.min(table.rows.len());
                    self.table_focus = Some((index, new_row, col));
                }
            }
            "col_left" => {
                insert_column(&mut table, col);
                self.table_focus = Some((index, row, col));
            }
            "col_right" => {
                let at = (col + 1).min(table.header.len());
                insert_column(&mut table, at);
                self.table_focus = Some((index, row, at));
            }
            "col_delete" => {
                if table.header.len() > 1 && col < table.header.len() {
                    table.header.remove(col);
                    for r in &mut table.rows {
                        if col < r.len() {
                            r.remove(col);
                        }
                    }
                    if col < table.aligns.len() {
                        table.aligns.remove(col);
                    }
                    let new_col = col.min(table.header.len().saturating_sub(1));
                    self.table_focus = Some((index, row, new_col));
                }
            }
            "delete_table" => {
                self.replace_block_source(index, "");
                return;
            }
            "sort_asc" | "sort_desc" => {
                let asc = op == "sort_asc";
                table.rows.sort_by(|a, b| {
                    let left = a
                        .get(col)
                        .map(|c| markdown::runs_plain_text(c))
                        .unwrap_or_default();
                    let right = b
                        .get(col)
                        .map(|c| markdown::runs_plain_text(c))
                        .unwrap_or_default();
                    if asc {
                        left.cmp(&right)
                    } else {
                        right.cmp(&left)
                    }
                });
            }
            "select_row" => {
                self.table_selection = Some((index, row, col));
                self.show_toast(self.t("已选择当前行", "Row selected").to_string());
            }
            "select_col" => {
                self.table_selection = Some((index, row, col));
                self.show_toast(self.t("已选择当前列", "Column selected").to_string());
            }
            "select_table" => {
                self.table_selection = Some((index, row, col));
                self.show_toast(self.t("已选择整张表格", "Table selected").to_string());
            }
            _ => return,
        }
        let source = markdown::rebuild_table_source(&table);
        self.replace_block_source_keep_table(index, &source);
    }

    fn apply_table_cell(&mut self, block: usize, row: usize, col: usize, text: &str) {
        let doc = self.tabs[self.active].doc.clone();
        let Some(source_block) = doc.blocks.get(block) else {
            return;
        };
        let BlockKind::Table(table) = &source_block.kind else {
            return;
        };
        let mut table = table.clone();
        let runs = markdown::parse_inline(text);
        if row == 0 {
            if col < table.header.len() {
                table.header[col] = runs;
            }
        } else {
            let body = row - 1;
            if let Some(cells) = table.rows.get_mut(body) {
                while cells.len() < table.header.len() {
                    cells.push(Vec::new());
                }
                if col < cells.len() {
                    cells[col] = runs;
                }
            }
        }
        let new_source = markdown::rebuild_table_source(&table);
        self.replace_block_source_keep_table(block, &new_source);
        self.table_focus = Some((block, row, col));
    }

    fn draw_status(&mut self, ctx: &egui::Context, theme: &Theme) {
        egui::TopBottomPanel::bottom("doclite-status")
            .exact_height(STATUS_H)
            .frame(Frame::none().fill(theme.panel))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter().clone();
                painter.line_segment(
                    [
                        pos2(rect.left(), rect.top() + 0.5),
                        pos2(rect.right(), rect.top() + 0.5),
                    ],
                    Stroke::new(1.0, theme.border),
                );
                let dirty = self.tabs[self.active].dirty();
                let mut x = rect.left() + 13.0;
                let y = rect.center().y - 7.0;
                let status_text = if dirty {
                    self.t("未保存", "Unsaved")
                } else {
                    self.t("就绪", "Ready")
                };
                let status_rect = paint_text(
                    &painter,
                    pos2(x, y),
                    &status_text,
                    11.0,
                    if dirty { theme.warning } else { theme.accent },
                    dirty,
                );
                x = status_rect.right() + 15.0;
                let view_label = match self.view {
                    ViewMode::Render => self.t("编辑中", "Editing"),
                    ViewMode::Source => self.t("源码编辑", "Source editing"),
                    ViewMode::Compare => {
                        if self.diff_mode {
                            self.t("差异对比", "Diff compare")
                        } else {
                            self.t("源码对照", "Source compare")
                        }
                    }
                    ViewMode::Reading => self.t("只读阅读", "Read-only"),
                };
                let galley = painter.layout_no_wrap(
                    view_label,
                    FontId::new(11.0, FontFamily::Proportional),
                    theme.muted,
                );
                painter.galley(pos2(x, y), galley.clone(), theme.muted);
                x += galley.size().x + 15.0;
                let docs = match self.lang {
                    Lang::Zh => format!("{} 个文档", self.tabs.len()),
                    Lang::En => format!(
                        "{} document{}",
                        self.tabs.len(),
                        if self.tabs.len() == 1 { "" } else { "s" }
                    ),
                };
                let g = painter.layout_no_wrap(
                    docs,
                    FontId::new(11.0, FontFamily::Proportional),
                    theme.muted,
                );
                painter.galley(pos2(x, y), g.clone(), theme.muted);
                x += g.size().x + 15.0;
                let split_visible = self.view == ViewMode::Compare || self.split_open;
                if split_visible && self.view != ViewMode::Compare {
                    let text = if self.view == ViewMode::Reading {
                        self.t("分屏 · 阅读预览", "Split · reading preview")
                    } else if self.view == ViewMode::Source {
                        self.t("分屏 · 双栏可编辑", "Split · both panes editable")
                    } else {
                        self.t("分屏 · 双栏可编辑", "Split · both panes editable")
                    };
                    let g = painter.layout_no_wrap(
                        text,
                        FontId::new(11.0, FontFamily::Proportional),
                        theme.muted,
                    );
                    painter.galley(pos2(x, y), g.clone(), theme.muted);
                    x += g.size().x + 15.0;
                }
                let text_plain = document_plain(&self.tabs[self.active].doc);
                let (words, chars) = word_stats(&text_plain);
                for item in [
                    format!("{} {}", self.t("字数", "Words"), words),
                    format!("{} {}", self.t("字符数", "Characters"), chars),
                ] {
                    let g = painter.layout_no_wrap(
                        item,
                        FontId::new(11.0, FontFamily::Proportional),
                        theme.muted,
                    );
                    painter.galley(pos2(x, y), g.clone(), theme.muted);
                    x += g.size().x + 15.0;
                }
                let file = self.tabs[self.active].file.clone();
                for item in [
                    crate::i18n::encoding_label(
                        file.as_ref()
                            .map(|f| f.encoding.as_str())
                            .unwrap_or("utf-8"),
                    ),
                    file.as_ref()
                        .map(|f| f.eol.clone())
                        .unwrap_or_else(|| "LF".to_string()),
                ] {
                    let g = painter.layout_no_wrap(
                        item,
                        FontId::new(11.0, FontFamily::Proportional),
                        theme.muted,
                    );
                    painter.galley(pos2(x, y), g.clone(), theme.muted);
                    x += g.size().x + 15.0;
                }
                // Right aligned group.
                let zoom = self.current_zoom();
                let page_status = format!(
                    "{} · {}",
                    self.page_setup.label(self.lang),
                    if self.pagination {
                        self.t("分页", "Paginated")
                    } else {
                        self.t("连续", "Continuous")
                    }
                );
                let view_status = match self.view {
                    ViewMode::Render => self.t("渲染模式", "Render"),
                    ViewMode::Source => self.t("源码模式", "Source"),
                    ViewMode::Compare => {
                        if self.split_axis == SplitAxis::Vertical {
                            self.t("对照模式 · 垂直", "Compare · vertical")
                        } else {
                            self.t("对照模式 · 水平", "Compare · horizontal")
                        }
                    }
                    ViewMode::Reading => self.t("阅读模式", "Reading"),
                };
                let zoom_status = if self.view == ViewMode::Compare {
                    match self.lang {
                        Lang::Zh => format!(
                            "源码 {} · 渲染 {}",
                            zoom_label(self.zooms.compare_source),
                            zoom_label(self.zooms.compare_render)
                        ),
                        Lang::En => format!(
                            "Source {} · Render {}",
                            zoom_label(self.zooms.compare_source),
                            zoom_label(self.zooms.compare_render)
                        ),
                    }
                } else {
                    zoom_label(zoom)
                };
                let right_items: Vec<(String, bool)> = vec![
                    (page_status, self.pagination),
                    (view_status, false),
                    (zoom_status, false),
                ];

                let mut rx = rect.right() - 13.0;
                for (text, active) in right_items.iter().rev() {
                    let color = if *active { theme.accent } else { theme.muted };
                    let g = painter.layout_no_wrap(
                        text.clone(),
                        FontId::new(11.0, FontFamily::Proportional),
                        color,
                    );
                    rx -= g.size().x;
                    painter.galley(pos2(rx, y), g, color);
                    rx -= 15.0;
                }
            });
    }
}

enum PaperAct {
    EditBlock(usize),
    /// Open the inline editor with the caret at this screen position. The
    /// optional index is the list item under the pointer, so a list is only
    /// uncovered one line at a time.
    EditBlockAt(usize, Option<usize>, Pos2),
    SelectBlock(usize),
    EditCell(usize, usize, usize, Option<Pos2>),
    SelectCell(usize, usize, usize),
    Mermaid(usize, Rect),
    /// Display formula: the code popup opens beside the formula it belongs to.
    Math(usize, Rect),
    /// A table's whole Markdown source, opened as code from a right click.
    TableCode(usize, Rect),
    ToggleGap,
    Clear,
}

/// Proportional scroll sync for the compare panes: each axis is mapped
/// independently, and an axis without scroll room on either side is left where
/// the follower already is (so a non-scrollable axis never drags the other side
/// back to zero).
fn proportional_scroll(from: Vec2, from_max: Vec2, to_max: Vec2, keep: Vec2) -> Vec2 {
    let mut out = keep;
    if from_max.x > 1.0 && to_max.x > 1.0 {
        out.x = (from.x / from_max.x).clamp(0.0, 1.0) * to_max.x;
    }
    if from_max.y > 1.0 && to_max.y > 1.0 {
        out.y = (from.y / from_max.y).clamp(0.0, 1.0) * to_max.y;
    }
    out
}

/// Text one run contributes to the inline edit buffer. A formula enters the
/// buffer as its typeset unicode form (`mc^2` → `mc²`), so it keeps the shape it
/// has on the paper while the block is being edited; the LaTeX is put back on
/// write-back as long as the formula itself was not typed into.
fn run_edit_text(run: &Run) -> String {
    if run.style.math {
        render::math_plain(&run.text)
    } else {
        run.text.clone()
    }
}

/// Buffer text for a run slice, formulas in their typeset form.
fn runs_edit_text(runs: &[Run]) -> String {
    runs.iter().map(run_edit_text).collect()
}

/// Styled runs for the editable copy of a block. The editor works on plain
/// text, so every original styled run is looked up in the buffer again and
/// marked, exactly the way `preserve_run_styles` reinserts the markdown markers
/// when the edit is written back. Drawing and saving therefore agree.
fn editor_runs(source: &[Run], buffer: &str) -> Vec<Run> {
    let mut marks = vec![Style::default(); buffer.len()];
    let mut from = 0usize;
    for run in source {
        if run.text.is_empty() || run.style == Style::default() {
            continue;
        }
        let needle = run_edit_text(run);
        if needle.is_empty() {
            continue;
        }
        let Some(rest) = buffer.get(from..) else {
            break;
        };
        let Some(offset) = rest.find(needle.as_str()) else {
            continue;
        };
        let start = from + offset;
        let end = start + needle.len();
        if end > marks.len() || end <= start {
            continue;
        }
        for slot in &mut marks[start..end] {
            *slot = run.style;
        }
        from = end;
    }
    let mut runs: Vec<Run> = Vec::new();
    let mut index = 0usize;
    while index < buffer.len() {
        let style = marks[index];
        let mut end = index + 1;
        while end < buffer.len() && marks[end] == style {
            end += 1;
        }
        while end < buffer.len() && !buffer.is_char_boundary(end) {
            end += 1;
        }
        runs.push(Run {
            text: buffer[index..end].to_string(),
            style,
        });
        index = end;
    }
    if runs.is_empty() {
        runs.push(Run::plain(""));
    }
    runs
}

/// One layout job for both drawing the inline editor and mapping a click to a
/// caret position, so the two can never disagree about wrapping. The job's text
/// is exactly the buffer, character for character, or the caret would be off.
#[allow(clippy::too_many_arguments)]
fn inline_editor_job(
    runs: &[Run],
    wrap: f32,
    size: f32,
    base_bold: bool,
    line_height: f32,
    color: Color32,
    theme: &Theme,
    mono: bool,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    job.break_on_newline = true;
    for run in runs {
        let mut format = TextFormat {
            color: if run.style.link { theme.link } else { color },
            line_height: Some(line_height),
            ..Default::default()
        };
        if mono {
            format.font_id = mono_font(size);
        } else if run.style.code {
            format.font_id = mono_font(size * 0.87);
            format.background = theme.code_bg;
        } else if run.style.math {
            format.font_id = math_font(size);
            format.italics = true;
        } else if run.style.sup || run.style.sub {
            format.font_id = doc_font(size * 0.72, base_bold || run.style.bold);
            format.line_height = Some(line_height * 0.72);
            // Raised and lowered like the renderer does it, otherwise `x²`
            // would look like `x2` while the block is being edited.
            format.valign = if run.style.sup {
                egui::Align::TOP
            } else {
                egui::Align::BOTTOM
            };
        } else {
            format.font_id = doc_font(size, base_bold || run.style.bold);
            format.italics = run.style.italic;
        }
        if run.style.strike {
            format.strikethrough = Stroke::new(1.0, color);
        }
        if run.style.link {
            format.underline = Stroke::new(1.0, theme.link);
        }
        if !run.text.is_empty() {
            job.append(&run.text, 0.0, format);
        }
    }
    job
}

/// Inline runs a block draws, so the editor can style the buffer the same way.
fn block_inline_runs(block: &Block) -> Vec<Run> {
    match &block.kind {
        BlockKind::Heading { runs, .. } | BlockKind::Paragraph { runs } | BlockKind::Quote { runs } => {
            runs.clone()
        }
        BlockKind::List { items, .. } => items
            .iter()
            .flat_map(|item| item.runs.iter().cloned())
            .collect(),
        _ => Vec::new(),
    }
}

/// Styled runs of one list item, for the editor that owns just that line.
fn list_item_runs(block: &Block, item: usize) -> Vec<Run> {
    match &block.kind {
        BlockKind::List { items, .. } => items
            .get(item)
            .map(|item| item.runs.clone())
            .unwrap_or_default(),
        _ => block_inline_runs(block),
    }
}

/// Character index under `local` (widget-relative point) inside `galley`.
fn caret_ccursor(galley: &egui::epaint::text::Galley, local: Vec2) -> egui::text::CCursor {
    galley.cursor_from_pos(local).ccursor
}

/// Left edge of the caret sitting before `chars` characters of `text`, in
/// points, using the document font — the column an arrow key has to keep.
fn caret_offset_x(ui: &Ui, text: &str, chars: usize, size: f32, bold: bool) -> f32 {
    let prefix: String = text.chars().take(chars).collect();
    if prefix.is_empty() {
        return 0.0;
    }
    render::layout_simple_doc(ui, &prefix, size, Color32::WHITE, bold)
        .size()
        .x
}

/// Character index on `text` whose caret is closest to `x` points; past the
/// end of the line it is the line end, which is what "no such column" means.
fn index_at_offset_x(ui: &Ui, text: &str, x: f32, size: f32, bold: bool) -> usize {
    let galley = render::layout_simple_doc(ui, text, size, Color32::WHITE, bold);
    galley
        .cursor_from_pos(vec2(x, size * 0.35))
        .ccursor
        .index
        .min(text.chars().count())
}

/// Caret of the inline editor in characters, taken from the widget state.
fn editor_caret(ui: &Ui, id: egui::Id, buffer: &str) -> usize {
    TextEdit::load_state(ui.ctx(), id)
        .and_then(|edit_state| edit_state.cursor.char_range())
        .map(|range| range.primary.index)
        .unwrap_or_else(|| buffer.chars().count())
}

/// Text of one list item without its bullet, as the editor shows it.
fn list_body_text(items: &[crate::markdown::ListItem], index: usize) -> String {
    items
        .get(index)
        .map(|item| runs_edit_text(&item.runs))
        .unwrap_or_default()
}

/// Every line the inline editor can move onto, in reading order: a heading,
/// paragraph or quote counts once, a list as many times as it has bullets. The
/// tuple is (block, bullet inside it, text) and matches the editor's own state.
fn editable_lines(doc: &Document) -> Vec<(usize, Option<usize>, String)> {
    let mut out = Vec::new();
    for (index, block) in doc.blocks.iter().enumerate() {
        match &block.kind {
            BlockKind::Heading { runs, .. }
            | BlockKind::Paragraph { runs }
            | BlockKind::Quote { runs } => out.push((index, None, runs_edit_text(runs))),
            BlockKind::List { items, .. } => {
                for (item, entry) in items.iter().enumerate() {
                    out.push((index, Some(item), runs_edit_text(&entry.runs)));
                }
            }
            _ => {}
        }
    }
    out
}

/// Blocks that can be typed into directly on the paper. Everything else (tables,
/// diagrams, math, images, rules) needs its own dialog.
fn inline_editable(doc: &Document, block: usize) -> bool {
    matches!(
        doc.blocks.get(block).map(|b| &b.kind),
        Some(BlockKind::Heading { .. })
            | Some(BlockKind::Paragraph { .. })
            | Some(BlockKind::Quote { .. })
            | Some(BlockKind::List { .. })
            | Some(BlockKind::Code { .. })
    )
}

fn paper_view(
    ui: &mut Ui,
    doc: &Document,
    theme: &Theme,
    lang: Lang,
    page_setup: PageSetup,
    pagination: bool,
    gap_hidden: bool,
    zoom_percent: f32,
    reading: bool,
    focus_table: Option<(usize, usize, usize)>,
    min_height: f32,
    scroll_id: &str,
    scroll: &mut Vec2,
    highlights: &[(usize, Color32)],
    mut inline: Option<&mut InlineEditState>,
    mut cell_edit: Option<&mut CellEditState>,
) -> PaperResult {
    let mut act: Option<PaperAct> = None;
    let mut inline_changed = false;
    let mut inline_finish = false;
    /// Set when Enter split a list item: how many items the caret advanced, and
    /// the text the editor has to carry into the new item.
    let mut list_split: Option<(usize, String)> = None;
    /// Delete pressed on an empty bullet: drop the item instead of ignoring it.
    let mut list_delete = false;
    /// Ctrl+Z inside the editor: leave it and undo at document level.
    let mut inline_undo = false;
    /// Arrow keys moved the caret onto a neighbouring line.
    let mut nav: Option<(usize, Option<usize>, Option<usize>)> = None;
    let mut cell_finish = false;
    let mut cell_cancel = false;
    let mut cell_next: Option<(usize, usize, usize)> = None;
    let zoom = zoom_percent / 100.0;
    let available_width = ui.available_width().max(260.0);
    let hide_block = inline
        .as_ref()
        .and_then(|state| state.item.is_none().then_some(state.block));
    let hide_list_item = inline
        .as_ref()
        .and_then(|state| state.item.map(|item| (state.block, item)));
    let hide_cell = cell_edit
        .as_ref()
        .map(|state| (state.block, state.row, state.col));
    let scroll_track = ui.available_rect_before_wrap();
    let scroll_track = scroll_track
        .with_min_y(scroll_track.top() + 18.0)
        .with_max_y(scroll_track.bottom() - 18.0);
    let previous_style = document_scrollbar_style(ui, theme);
    let mut editor_area: Option<Rect> = None;
    let out = ScrollArea::both()
        .id_salt(scroll_id)
        .scroll_offset(*scroll)
        .scroll_bar_rect(scroll_track)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let params = RendererParams {
                blocks: &doc.blocks,
                theme,
                lang,
                page_setup,
                pagination,
                gap_hidden,
                zoom,
                min_height: (min_height - 26.0 - 52.0).max(200.0),
                focus_table,
                labels: pagination,
                reading,
                highlights,
                hide_block,
                hide_list_item,
                hide_cell,
            };
            let layout = render::layout_document(ui, &params);
            let width = available_width.max(layout.width + 36.0);
            let height = layout.height + 78.0;
            let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
            let painter = ui.painter_at(rect);
            let origin = pos2(
                rect.left() + ((width - layout.width) / 2.0 - 8.3).max(18.0),
                rect.top() + 26.0,
            );
            let hits = paint_document(ui, &painter, origin, &layout, &params, pagination);

            let mut editor_rect: Option<Rect> = None;
            if let Some(state) = inline.as_mut() {
                let mut union: Option<Rect> = None;
                for row in &layout.rows {
                    if row.block == state.block {
                        let r = Rect::from_min_size(
                            pos2(origin.x + row.rect.left(), origin.y + row.rect.top()),
                            row.rect.size(),
                        );
                        union = Some(match union {
                            None => r,
                            Some(u) => u.union(r),
                        });
                    }
                }
                if let (Some(u), Some(block)) = (union, doc.blocks.get(state.block)) {
                    let scale = layout.scale;
                    // A list is edited one item at a time: the editor sits on the
                    // item that was clicked, so every other bullet keeps the
                    // nested indentation it has on the sheet.
                    let item_row = state.item.and_then(|index| {
                        layout
                            .rows
                            .iter()
                            .filter(|row| row.block == state.block)
                            .nth(index)
                    });
                    let item_indent = item_row
                        .and_then(|row| match &row.kind {
                            render::RowKind::Marker { indent, .. } => Some(*indent),
                            _ => None,
                        })
                        .unwrap_or(0.0);
                    let geom: EditorGeom = match &block.kind {                            BlockKind::Heading { level, .. } => {
                                let size = match level {
                                    1 => 30.0,
                                    2 => 23.0,
                                    3 => 19.0,
                                    _ => 16.0,
                                };
                                let lh = match level {
                                    1 => 1.35,
                                    2 | 3 => 1.4,
                                    _ => 1.45,
                                };
                                EditorGeom {
                                    size: size * scale,
                                    bold: true,
                                    line_factor: lh,
                                    color: theme.text,
                                    inset_x: 0.0,
                                    inset_y: 0.0,
                                    inset_right: 0.0,
                                    line_gap: 0.0,
                                    list_items: 0,
                                    family: "doc",
                                    align: block.align,
                                    decor: EditorDecor::None,
                                }
                            }
                            BlockKind::Quote { .. } => EditorGeom {
                                size: 15.5 * scale,
                                bold: false,
                                line_factor: 1.65,
                                color: theme.muted,
                                inset_x: 19.0,
                                inset_y: 9.0,
                                // The bar (3) and its padding (2x16) sit left of
                                // the text and eat into the line width.
                                inset_right: 16.0,
                                line_gap: 0.0,
                                list_items: 0,
                                family: "doc",
                                align: Align::Left,
                                decor: EditorDecor::Quote,
                            },
                            BlockKind::List { .. } if item_row.is_some() => EditorGeom {
                                size: 15.5 * scale,
                                bold: false,
                                line_factor: 1.72,
                                color: theme.text,
                                // Positioned straight from the clicked item's row
                                // below, so no extra inset here.
                                inset_x: 0.0,
                                inset_y: 0.0,
                                inset_right: 0.0,
                                line_gap: 0.0,
                                list_items: 0,
                                family: "doc",
                                align: Align::Left,
                                decor: EditorDecor::None,
                            },
                            BlockKind::List { items, .. } => EditorGeom {
                                size: 15.5 * scale,
                                bold: false,
                                line_factor: 1.72,
                                color: theme.text,
                                inset_x: 30.0
                                    * (items.iter().map(|item| item.level).min().unwrap_or(0) as f32
                                        + 1.0),
                                inset_y: 0.0,
                                inset_right: 0.0,
                                // Every item carries this much space below it.
                                line_gap: 5.0 * scale,
                                list_items: items.len(),
                                family: "doc",
                                align: Align::Left,
                                decor: EditorDecor::List,
                            },
                            BlockKind::Code { .. } => EditorGeom {
                                size: 12.5 * scale,
                                bold: false,
                                line_factor: 1.6,
                                color: theme.text,
                                inset_x: 15.0,
                                inset_y: 13.0,
                                inset_right: 0.0,
                                line_gap: 0.0,
                                list_items: 0,
                                family: "mono",
                                align: Align::Left,
                                decor: EditorDecor::None,
                            },
                            _ => EditorGeom {
                                size: 15.5 * scale,
                                bold: false,
                                line_factor: 1.72,
                                color: theme.text,
                                inset_x: 0.0,
                                inset_y: 0.0,
                                inset_right: 0.0,
                                line_gap: 0.0,
                                list_items: 0,
                                family: "doc",
                                align: block.align,
                                decor: EditorDecor::None,
                            },
                        };
                    let size = geom.size;
                    let bold = geom.bold;
                    let line_factor = geom.line_factor;
                    let color = geom.color;
                    let inset_x = geom.inset_x;
                    let inset_y = geom.inset_y;
                    let family = geom.family;
                    let align = geom.align;
                    let area = match item_row {
                        Some(row) => Rect::from_min_size(
                            pos2(
                                origin.x + row.rect.left() + item_indent,
                                origin.y + row.rect.top(),
                            ),
                            vec2(
                                (row.rect.width() - item_indent).max(120.0),
                                row.rect.height().max(size * line_factor),
                            ),
                        ),
                        None => Rect::from_min_size(
                            pos2(
                                origin.x + layout.content_x + inset_x * scale,
                                u.top() + inset_y * scale,
                            ),
                            vec2(
                                (layout.content_width - (inset_x + geom.inset_right) * scale)
                                    .max(120.0),
                                (u.height() - inset_y * scale).max(size * line_factor),
                            ),
                        ),
                    };
                    // Word leaves the sheet untouched apart from the caret, so
                    // no tint and no marker here: the block's own decoration is
                    // repainted below, exactly where the renderer puts it.
                    if geom.decor == EditorDecor::Quote {
                        let bg = Rect::from_min_max(
                            pos2(u.left(), u.top()),
                            pos2(u.left() + layout.content_width, u.bottom()),
                        );
                        painter.rect_filled(bg, 0.0, theme.quote_bg);
                        painter.rect_filled(
                            Rect::from_min_size(bg.min, vec2(3.0 * scale, bg.height())),
                            egui::Rounding {
                                nw: 0.0,
                                ne: 0.0,
                                sw: 3.0,
                                se: 3.0,
                            },
                            theme.accent,
                        );
                    }
                    editor_rect = Some(area.expand(3.0));
                    editor_area = editor_rect;
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(area)
                            .layout(Layout::top_down(egui::Align::Min)),
                    );
                    let editor_id = Id::new(("inline_editor", state.block, state.item));
                    if state.request_focus {
                        child.memory_mut(|memory| memory.request_focus(editor_id));
                        state.request_focus = false;
                    }
                    let font_id = if family == "mono" {
                        mono_font(size)
                    } else {
                        doc_font(size, bold)
                    };
                    // A list puts 5px below every item, but epaint rounds each
                    // row to whole pixels, so adding 5 to the line height is off
                    // by a fraction per item. When every item is a single line,
                    // the rendered block height divided by the item count is the
                    // pitch exactly, which keeps the block from shrinking.
                    let list_rows = if geom.list_items > 0 {
                        layout
                            .rows
                            .iter()
                            .filter(|row| row.block == state.block)
                            .count()
                    } else {
                        0
                    };
                    let line_height = if state.item.is_some() {
                        // One item at a time: the caret has to hug the text line,
                        // not the item pitch. Stretching it to the pitch left a
                        // tall caret with the glyphs sitting in its upper half,
                        // so the text read as high next to the centred bullet.
                        ui.ctx().fonts(|fonts| fonts.row_height(&font_id))
                    } else if geom.list_items > 0 && list_rows == geom.list_items {
                        u.height() / geom.list_items as f32
                    } else {
                        size * line_factor + geom.line_gap
                    };
                    let mono = family == "mono";
                    // Bold, italic, code and link runs stay styled while the block
                    // is being edited, so the paper does not change appearance the
                    // moment a caret lands in it.
                    let source_runs = match state.item {
                        Some(item) => list_item_runs(block, item),
                        None => block_inline_runs(block),
                    };
                    // The layout must be built from the text the widget hands
                    // over, not from the buffer captured before it ran: a
                    // keystroke arrives between those two points, and a job
                    // built from the older text would drop the run styles for
                    // one frame, making the line reflow on every character.
                    let mut layouter = |ui: &Ui, text: &str, wrap: f32| {
                        let runs = editor_runs(&source_runs, text);
                        let job = inline_editor_job(
                            &runs,
                            wrap,
                            size,
                            bold,
                            line_height,
                            color,
                            theme,
                            mono,
                        );
                        ui.ctx().fonts(|fonts| fonts.layout_job(job))
                    };
                    // Enter inside a list item splits it, the way a word
                    // processor does: the text after the caret becomes a new
                    // sibling item. Growing a multi-line buffer instead left the
                    // editor pointed at a stale item, and the next keystroke
                    // wrote the item a second time — the paper showed the line
                    // twice, right under a stray empty bullet.
                    let mut split_at: Option<usize> = None;
                    // Keys that change the document, not the buffer: undo has to
                    // reach the app history (TextEdit's own undo cannot take
                    // back a split), and Delete on an empty bullet removes the
                    // line instead of doing nothing.
                    let mut undo_inline = false;
                    let mut delete_item = false;
                    if child.memory(|memory| memory.has_focus(editor_id)) {
                        if state.item.is_some()
                            && child.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                            })
                        {
                            split_at = Some(
                                TextEdit::load_state(child.ctx(), editor_id)
                                    .and_then(|edit_state| edit_state.cursor.char_range())
                                    .map(|range| range.primary.index)
                                    .unwrap_or_else(|| state.buffer.chars().count()),
                            );
                        }
                        if state.item.is_some()
                            && state.buffer.is_empty()
                            && child.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                                    || i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                            })
                        {
                            delete_item = true;
                        }
                        if child.input_mut(|i| {
                            i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)
                        }) {
                            undo_inline = true;
                        }
                        // Arrows walk the document, not the one-line widget: Up
                        // and Down land on the neighbouring line (bullet, para-
                        // graph, heading or quote) at the same column, Left and
                        // Right step over line boundaries, and Tab inserts a
                        // tab instead of moving focus.
                        let walks = !state.buffer.contains('\n')
                            && matches!(
                                &block.kind,
                                BlockKind::Heading { .. }
                                    | BlockKind::Paragraph { .. }
                                    | BlockKind::Quote { .. }
                                    | BlockKind::List { .. }
                            );
                        if walks {
                            let caret = editor_caret(&child, editor_id, &state.buffer);
                            let len = state.buffer.chars().count();
                            let lines = editable_lines(doc);
                            let here = lines
                                .iter()
                                .position(|(b, i, _)| *b == state.block && *i == state.item);
                            let (left, right, up, down) = child.input_mut(|i| {
                                (
                                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft),
                                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight),
                                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                                )
                            });
                            let column = caret_offset_x(&child, &state.buffer, caret, size, bold);
                            let mut same_line: Option<usize> = None;
                            if let Some(here) = here {
                                if left {
                                    if caret > 0 {
                                        same_line = Some(caret - 1);
                                    } else if here > 0 {
                                        let (b, i, _) = lines[here - 1].clone();
                                        nav = Some((b, i, None));
                                    }
                                } else if right {
                                    if caret < len {
                                        same_line = Some(caret + 1);
                                    } else if here + 1 < lines.len() {
                                        let (b, i, _) = lines[here + 1].clone();
                                        nav = Some((b, i, Some(0)));
                                    }
                                } else if up {
                                    if here > 0 {
                                        let (b, i, text) = lines[here - 1].clone();
                                        let at =
                                            index_at_offset_x(&child, &text, column, size, bold);
                                        nav = Some((b, i, Some(at)));
                                    }
                                } else if down && here + 1 < lines.len() {
                                    let (b, i, text) = lines[here + 1].clone();
                                    let at = index_at_offset_x(&child, &text, column, size, bold);
                                    nav = Some((b, i, Some(at)));
                                }
                            }

                            if let Some(index) = same_line {
                                if let Some(mut edit_state) =
                                    TextEdit::load_state(child.ctx(), editor_id)
                                {
                                    edit_state.cursor.set_char_range(Some(
                                        egui::text::CCursorRange::one(egui::text::CCursor::new(
                                            index,
                                        )),
                                    ));
                                    edit_state.store(child.ctx(), editor_id);
                                }
                            }
                        }
                        // Tab inserts one tab; Shift+Tab takes one back, and
                        // does nothing when the caret has none in front of it.
                        if child.input_mut(|i| {
                            i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab)
                        }) {
                            let caret = editor_caret(&child, editor_id, &state.buffer);
                            if caret > 0 {
                                let chars: Vec<char> = state.buffer.chars().collect();
                                if chars[caret - 1] == '\t' {
                                    let mut text = String::new();
                                    for (index, ch) in chars.iter().enumerate() {
                                        if index != caret - 1 {
                                            text.push(*ch);
                                        }
                                    }
                                    state.buffer = text;
                                    state.caret_char = Some(caret - 1);
                                    inline_changed = true;
                                }
                            }
                        } else if child.input_mut(|i| {
                            i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)
                        }) {
                            let caret = editor_caret(&child, editor_id, &state.buffer);
                            let chars: Vec<char> = state.buffer.chars().collect();
                            let mut text = String::new();
                            for (index, ch) in chars.iter().enumerate() {
                                if index == caret {
                                    text.push('\t');
                                }
                                text.push(*ch);
                            }
                            if caret >= chars.len() {
                                text.push('\t');
                            }
                            state.buffer = text;
                            state.caret_char = Some(caret + 1);
                            inline_changed = true;
                        }
                    }
                    // A caret handed over by a split or an arrow key has to be
                    // in place before the widget runs, otherwise the first
                    // keystroke of the frame still lands at the old spot.
                    let mut placed_caret: Option<usize> = None;
                    if let Some(index) = state.caret_char.take() {
                        placed_caret = Some(index);
                    }
                    if let Some(click) = state.caret_at.take() {
                        let local = click - area.min;
                        let style_runs = editor_runs(&source_runs, &state.buffer);
                        let index = child.ctx().fonts(|fonts| {
                            let galley = fonts.layout_job(inline_editor_job(
                                &style_runs,
                                area.width(),
                                size,
                                bold,
                                line_height,
                                color,
                                theme,
                                mono,
                            ));
                            caret_ccursor(&galley, local).index
                        });
                        placed_caret = Some(index);
                    }
                    if let Some(index) = placed_caret {
                        let mut edit_state = TextEdit::load_state(child.ctx(), editor_id)
                            .unwrap_or_default();
                        edit_state.cursor.set_char_range(Some(
                            egui::text::CCursorRange::one(egui::text::CCursor::new(index)),
                        ));
                        edit_state.store(child.ctx(), editor_id);
                    }
                    let text_edit = TextEdit::multiline(&mut state.buffer)
                        .id(editor_id)
                        .frame(false)
                        .margin(Margin::ZERO)
                        .desired_width(area.width())
                        .text_color(color)
                        .horizontal_align(match align {
                            Align::Center => egui::Align::Center,
                            Align::Right => egui::Align::RIGHT,
                            _ => egui::Align::LEFT,
                        })
                        .font(font_id.clone())
                        .layouter(&mut layouter);
                    let edit_output = text_edit.show(&mut child);
                    let edit_response = edit_output.response.clone();
                    // Re-state the caret after the widget ran: the frame the
                    // editor takes focus is also the frame egui parks the caret
                    // at the end of the text.
                    if let Some(index) = placed_caret {
                        if let Some(mut edit_state) =
                            TextEdit::load_state(child.ctx(), editor_id)
                        {
                            edit_state.cursor.set_char_range(Some(
                                egui::text::CCursorRange::one(egui::text::CCursor::new(index)),
                            ));
                            edit_state.store(child.ctx(), editor_id);
                        }
                    }
                    if edit_response.changed() {
                        inline_changed = true;
                    }
                    if edit_response.lost_focus() {
                        inline_finish = true;
                    }
                    if let Some(caret) = split_at {
                        let chars: Vec<char> = state.buffer.chars().collect();
                        let at = caret.min(chars.len());
                        let left: String = chars[..at].iter().collect();
                        let right: String = chars[at..].iter().collect();
                        let advance = left.split('\n').count();
                        // One write that turns the item into two, then the
                        // editor moves on to the second one.
                        state.buffer = format!("{left}\n{right}");
                        inline_changed = true;
                        list_split = Some((advance, right));
                    }
                    if delete_item {
                        list_delete = true;
                    }
                    if undo_inline {
                        inline_undo = true;
                    }
                    // The renderer draws one marker per item; keep them on the
                    // paper while the list is open for editing, at the same
                    // place and in the same style.
                    if geom.decor == EditorDecor::List {
                        if let BlockKind::List {
                            ordered,
                            start,
                            items,
                        } = &block.kind
                        {
                            // Which glyph row each character offset starts on,
                            // so a wrapped item still gets its marker on the
                            // first of its lines.
                            let mut rows: Vec<(usize, usize)> = Vec::new();
                            let mut chars_seen = 0usize;
                            for (row_index, row) in edit_output.galley.rows.iter().enumerate() {
                                rows.push((chars_seen, row_index));
                                chars_seen +=
                                    row.glyphs.len() + usize::from(row.ends_with_newline);
                            }
                            let row_start = |offset: usize| {
                                rows.iter()
                                    .rev()
                                    .find(|(start, _)| *start <= offset)
                                    .map(|(_, index)| *index)
                                    .unwrap_or(0)
                            };
                            let mut offset = 0usize;
                            for (index, item) in items.iter().enumerate() {
                                let chars: usize =
                                    item.runs.iter().map(|run| run.text.chars().count()).sum();
                                let line = edit_output
                                    .galley
                                    .rows
                                    .get(row_start(offset))
                                    .map(|row| row.rect)
                                    .unwrap_or(Rect::NOTHING);
                                let marker = if *ordered {
                                    format!(
                                        "{}.",
                                        item.number.unwrap_or(*start + index as u64)
                                    )
                                } else if item.level == 0 {
                                    "•".to_string()
                                } else if item.level == 1 {
                                    "◦".to_string()
                                } else {
                                    "▪".to_string()
                                };
                                let marker_size =
                                    if marker.ends_with('.') { 14.0 } else { 15.5 } * scale;
                                let galley = layout_simple(
                                    ui,
                                    &marker,
                                    marker_size,
                                    theme.accent,
                                    true,
                                );
                                // The renderer centres the marker on the text
                                // line, not on the item pitch it draws (the 5px
                                // below each item is spacing): centring on the
                                // pitch would sink every bullet a few pixels.
                                painter.galley(
                                    pos2(
                                        area.left() - 10.0 * scale - galley.size().x,
                                        edit_output.galley_pos.y
                                            + line.top()
                                            + (size * line_factor - galley.size().y) / 2.0,
                                    ),
                                    galley,
                                    theme.accent,
                                );
                                offset += chars + 1;
                            }
                        }
                    }
                } else {
                    inline_finish = true;
                }
            }

            // A cell being typed into: the renderer leaves that cell's text
            // blank, and a frameless one-line editor sits where the text would
            // be, so keystrokes land on the paper instead of in a dialog.
            if let Some(state) = cell_edit.as_mut() {
                if let Some(cell) = hits
                    .cells
                    .iter()
                    .find(|(b, r, c, _, _)| *b == state.block && *r == state.row && *c == state.col)
                {
                    // The renderer already stores hit rects in screen space.
                    let cell_rect = cell.3;
                    // Same ink reference the row was drawn with, so the line
                    // does not hop when the cell opens or closes.
                    let ink_dy = cell.4;
                    let table = doc.blocks.get(state.block).and_then(|b| match &b.kind {
                        BlockKind::Table(t) => Some(t),
                        _ => None,
                    });
                    let compact = table
                        .map(|t| t.style == TableStyle::Compact)
                        .unwrap_or(false);
                    let header = state.row == 0;
                    let size = if compact { 12.5 } else { 14.0 } * zoom;
                    let pad_x = if compact { 6.0 } else { 10.0 } * zoom;
                    let color = theme.text;
                    let font = doc_font(size, header);
                    let align = table
                        .and_then(|t| t.aligns.get(state.col).copied())
                        .unwrap_or(Align::Left);
                    let inner = cell_rect.shrink2(vec2(pad_x, 0.0));
                    let width = inner.width().max(24.0);
                    let area = Rect::from_min_size(
                        pos2(inner.left(), cell_rect.center().y - ink_dy),
                        vec2(width, size * 1.9),
                    );
                    editor_rect = Some(cell_rect);
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(area)
                            .layout(Layout::top_down(egui::Align::Min)),
                    );
                    let editor_id = Id::new(("cell_editor", state.block, state.row, state.col));
                    let focus_now = state.request_focus;
                    if state.request_focus {
                        child.memory_mut(|memory| memory.request_focus(editor_id));
                        state.request_focus = false;
                    }
                    let edit_output = TextEdit::singleline(&mut state.buffer)
                        .id(editor_id)
                        .frame(false)
                        .margin(Margin::ZERO)
                        .desired_width(width)
                        .text_color(color)
                        .horizontal_align(match align {
                            Align::Center => egui::Align::Center,
                            Align::Right => egui::Align::RIGHT,
                            _ => egui::Align::LEFT,
                        })
                        .font(font.clone())
                        .show(&mut child);
                    let edit_response = edit_output.response.clone();
                    if edit_response.lost_focus() {
                        cell_finish = true;
                    }
                    // Esc leaves the cell as it was.
                    if edit_response.has_focus()
                        && child.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        cell_finish = true;
                        cell_cancel = true;
                    }
                    // Enter and Tab commit the cell and step to the next one,
                    // the way a table is filled in a word processor.
                    if edit_response.has_focus() && !cell_finish {
                        let rows_total = table.map(|t| t.rows.len() + 1).unwrap_or(1);
                        let cols_total = table.map(|t| t.header.len()).unwrap_or(1);
                        if child.input(|i| i.key_pressed(egui::Key::Enter)) {
                            cell_finish = true;
                            let row = state.row + 1;
                            if row < rows_total {
                                cell_next = Some((state.block, row, state.col));
                            }
                        } else if child.input(|i| i.key_pressed(egui::Key::Tab)) {
                            cell_finish = true;
                            let (mut row, mut col) = (state.row, state.col + 1);
                            if col >= cols_total {
                                col = 0;
                                row += 1;
                            }
                            if row < rows_total {
                                cell_next = Some((state.block, row, col));
                            }
                        }
                    }
                    // Put the caret where the cell was clicked; a cell opened
                    // from the keyboard gets the caret after its text.
                    let click = state.caret_at.take();
                    if click.is_some() || focus_now {
                        let index = match click {
                            Some(click) => {
                                let local = click - area.min;
                                child.ctx().fonts(|fonts| {
                                    let mut job = egui::text::LayoutJob::default();
                                    job.wrap.max_width = f32::INFINITY;
                                    job.append(
                                        &state.buffer,
                                        0.0,
                                        TextFormat {
                                            font_id: font.clone(),
                                            color,
                                            ..Default::default()
                                        },
                                    );
                                    let galley = fonts.layout_job(job);
                                    caret_ccursor(&galley, local)
                                })
                            }
                            None => egui::text::CCursor::new(state.buffer.chars().count()),
                        };
                        if let Some(mut edit_state) =
                            TextEdit::load_state(child.ctx(), editor_id)
                        {
                            edit_state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::one(index)));
                            edit_state.store(child.ctx(), editor_id);
                        }
                    }
                }
            }
            if let Some((block, row, col)) = cell_next {
                act = Some(PaperAct::EditCell(block, row, col, None));
            }
            let secondary = ui.input(|i| i.pointer.secondary_clicked());
            if let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) {
                let inside_editor = editor_rect.map(|r| r.contains(pointer)).unwrap_or(false);
                if secondary && !reading {
                    // Right click on a table asks for its code: the whole table
                    // as Markdown, in a floating editor beside it.
                    if let Some(block) = hits
                        .cell_at(pointer)
                        .map(|(b, _, _)| b)
                        .or_else(|| hits.table_at(pointer))
                    {
                        let table_rect = hits
                            .tables
                            .iter()
                            .filter(|(b, _)| *b == block)
                            .map(|(_, r)| *r)
                            .reduce(|a, b| a.union(b))
                            .unwrap_or(Rect::NOTHING);
                        act = Some(PaperAct::TableCode(block, table_rect));
                    }
                } else if inline.is_some() {
                    if (response.clicked() || response.double_clicked()) && !inside_editor {
                        inline_finish = true;
                        // One click on another block moves the caret there, the
                        // way it does in a word processor.
                        if let Some((block, row, col)) = hits.cell_at(pointer) {
                            act = Some(PaperAct::EditCell(block, row, col, Some(pointer)));
                        } else if let Some(block) = hits.block_at(pointer) {
                            if inline_editable(doc, block) {
                                let item = hits.list_item_at(pointer, block);
                                act = Some(PaperAct::EditBlockAt(block, item, pointer));
                            }
                        }
                    }
                } else if cell_edit.is_some() {
                    if (response.clicked() || response.double_clicked()) && !inside_editor {
                        cell_finish = true;
                        if let Some((block, row, col)) = hits.cell_at(pointer) {
                            act = Some(PaperAct::EditCell(block, row, col, Some(pointer)));
                        } else if let Some(block) = hits.block_at(pointer) {
                            if inline_editable(doc, block) {
                                let item = hits.list_item_at(pointer, block);
                                act = Some(PaperAct::EditBlockAt(block, item, pointer));
                            } else {
                                act = Some(PaperAct::SelectBlock(block));
                            }
                        } else {
                            act = Some(PaperAct::Clear);
                        }
                    }
                } else if response.double_clicked() && !reading {
                    if hits.gap_at(pointer).is_some() {
                        act = Some(PaperAct::ToggleGap);
                    } else if let Some((block, rect)) = hits.mermaid_hit(pointer) {
                        act = Some(PaperAct::Mermaid(block, rect));
                    } else if let Some((block, rect)) = hits.math_hit(pointer) {
                        act = Some(PaperAct::Math(block, rect));
                    } else if let Some((block, row, col)) = hits.cell_at(pointer) {
                        act = Some(PaperAct::EditCell(block, row, col, Some(pointer)));
                    } else if let Some(block) = hits.block_at(pointer) {
                        let item = hits.list_item_at(pointer, block);
                        act = Some(PaperAct::EditBlockAt(block, item, pointer));
                    }
                } else if response.double_clicked() && reading {
                    if hits.gap_at(pointer).is_some() {
                        act = Some(PaperAct::ToggleGap);
                    } else if let Some((block, rect)) = hits.mermaid_hit(pointer) {
                        act = Some(PaperAct::Mermaid(block, rect));
                    }
                } else if response.clicked() && !reading && inline.is_none() {
                    if let Some((block, row, col)) = hits.cell_at(pointer) {
                        // A table cell is typed into where it stands.
                        act = Some(PaperAct::EditCell(block, row, col, Some(pointer)));
                    } else if let Some((block, rect)) = hits.math_hit(pointer) {
                        // A formula is not typed into on the sheet: one click
                        // opens its code popup right next to it.
                        act = Some(PaperAct::Math(block, rect));
                    } else if let Some(block) = hits.block_at(pointer) {
                        // The paper is editable: one click drops a caret.
                        if inline_editable(doc, block) {
                            let item = hits.list_item_at(pointer, block);
                            act = Some(PaperAct::EditBlockAt(block, item, pointer));
                        } else {
                            act = Some(PaperAct::SelectBlock(block));
                        }
                    } else {
                        act = Some(PaperAct::Clear);
                    }
                }
            }
        });
    ui.set_style(previous_style);
    *scroll = out.state.offset;
    if std::env::var_os("DOCLITE_TRACE").is_some() {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                Id::new("doclite.trace"),
                (editor_area, out.state.offset, doc.blocks.len(), out.content_size),
            )
        });
    }
    let scroll_max = (out.content_size.y - out.inner_rect.height()).max(0.0);
    let scroll_max_x = (out.content_size.x - out.inner_rect.width()).max(0.0);
    paint_scrollbar_arrows(ui, out.inner_rect, scroll_id, scroll, scroll_max, theme);
    PaperResult {
        act,
        inline_changed,
        inline_finish,
        list_split,
        list_delete,
        inline_undo,
        nav,
        cell_finish,
        cell_cancel,
        scroll_max,
        scroll_max_x,
        editor_rect: editor_area,
    }
}

fn source_editor(
    ui: &mut Ui,
    text: &mut String,
    theme: &Theme,
    dark: bool,
    font: SourceFont,
    size: f32,
    scroll_id: &str,
    scroll: &mut Vec2,
) -> (bool, Vec2) {
    let mut changed = false;
    let scroll_track = ui.available_rect_before_wrap();
    let scroll_track = scroll_track
        .with_min_y(scroll_track.top() + 18.0)
        .with_max_y(scroll_track.bottom() - 18.0);
    let previous_style = document_scrollbar_style(ui, theme);
    let out = ScrollArea::both()
        .id_salt(scroll_id)
        .scroll_offset(*scroll)
        .scroll_bar_rect(scroll_track)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let theme_copy = *theme;
            let mut layouter = |ui: &Ui, text: &str, _wrap: f32| {
                let job = source_layout_job(text, f32::INFINITY, font, size, &theme_copy, dark);
                ui.ctx().fonts(|f| f.layout_job(job))
            };
            let editor = TextEdit::multiline(text)
                .id(Id::new((scroll_id, "edit")))
                .frame(false)
                .desired_width(f32::INFINITY)
                .desired_rows(40)
                .text_color(theme.text)
                .layouter(&mut layouter);
            let inner = Frame::none()
                .inner_margin(egui::Margin::symmetric(16.0, 10.0))
                .show(ui, |ui| ui.add(editor));
            if inner.inner.changed() {
                changed = true;
            }
        });
    ui.set_style(previous_style);
    *scroll = out.state.offset;
    let scroll_max = (out.content_size.y - out.inner_rect.height()).max(0.0);
    let scroll_max_x = (out.content_size.x - out.inner_rect.width()).max(0.0);
    paint_scrollbar_arrows(ui, out.inner_rect, scroll_id, scroll, scroll_max, theme);
    (changed, vec2(scroll_max_x, scroll_max))
}

fn make_table_source(rows: usize, cols: usize, style: TableStyle) -> String {
    let mut out = String::new();
    if style != TableStyle::Grid {
        out.push_str(&format!("<!-- doclite-table: style={} -->\n", style.key()));
    }
    out.push('|');
    for col in 0..cols {
        out.push_str(&format!(" 列 {} |", col + 1));
    }
    out.push('\n');
    out.push('|');
    for _ in 0..cols {
        out.push_str(" --- |");
    }
    out.push('\n');
    for _ in 1..rows {
        out.push('|');
        for _ in 0..cols {
            out.push_str("  |");
        }
        out.push('\n');
    }
    out
}

fn insert_column(table: &mut TableBlock, at: usize) {
    let at = at.min(table.header.len());
    table.header.insert(at, Vec::new());
    for row in &mut table.rows {
        while row.len() < table.header.len() - 1 {
            row.push(Vec::new());
        }
        row.insert(at.min(row.len()), Vec::new());
    }
    let align = table
        .aligns
        .get(at.saturating_sub(1))
        .copied()
        .unwrap_or(Align::Left);
    table.aligns.insert(at.min(table.aligns.len()), align);
}

impl App {
    fn draw_workspace(&mut self, ui: &mut Ui, theme: &Theme) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, theme.bg);
        match self.view {
            ViewMode::Compare => self.draw_compare(ui, theme),
            _ if self.split_open => self.draw_split(ui, theme),
            _ => self.draw_single(ui, theme),
        }
    }

    fn draw_single(&mut self, ui: &mut Ui, theme: &Theme) {
        match self.view {
            ViewMode::Render => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.ensure_doc();
                }
                let min_height = ui.available_height();
                let focus = self.table_focus;
                let pagination = self.pagination;
                let gap_hidden = self.gap_hidden;
                let page_setup = self.page_setup;
                let zoom = self.zooms.render;
                let lang = self.lang;
                let scroll_id = "render_main";
                let result;
                {
                    let doc = &self.tabs[self.active].doc;
                    let mut scroll = self.scroll_render;
                    result = paper_view(
                        ui,
                        doc,
                        theme,
                        lang,
                        page_setup,
                        pagination,
                        gap_hidden,
                        zoom,
                        false,
                        focus,
                        min_height,
                        scroll_id,
                        &mut scroll,
                        &[],
                        self.inline_edit.as_mut(),
                        self.cell_edit.as_mut(),
                    );
                    self.scroll_render = scroll;
                }
                if result.inline_changed {
                    self.apply_inline_buffer();
                }
                if let Some((advance, right)) = result.list_split {
                    self.carry_inline_split(advance, right);
                }
                if let Some((block, item, caret)) = result.nav {
                    self.carry_inline_nav_to(block, item, caret);
                }
                if result.list_delete {
                    self.delete_list_item();
                }
                if result.inline_undo {
                    self.inline_edit = None;
                    self.undo_edit();
                }
                if result.inline_finish {
                    self.finish_inline_edit();
                }
                if result.cell_finish {
                    self.finish_cell_edit(!result.cell_cancel);
                }
                if let Some(act) = result.act {
                    self.handle_paper_act(act);
                }
            }
            ViewMode::Reading => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.ensure_doc();
                }
                let min_height = ui.available_height();
                let pagination = self.pagination;
                let gap_hidden = self.gap_hidden;
                let page_setup = self.page_setup;
                let zoom = self.zooms.reading;
                let lang = self.lang;
                let result;
                {
                    let doc = &self.tabs[self.active].doc;
                    let mut scroll = self.scroll_reading;
                    result = paper_view(
                        ui,
                        doc,
                        theme,
                        lang,
                        page_setup,
                        pagination,
                        gap_hidden,
                        zoom,
                        true,
                        None,
                        min_height,
                        "reading_main",
                        &mut scroll,
                        &[],
                        None,
                        None,
                    );
                    self.scroll_reading = scroll;
                }
                if let Some(act) = result.act {
                    self.handle_paper_act(act);
                }
            }
            ViewMode::Source => {
                self.draw_source_pane(
                    ui,
                    theme,
                    ui.available_rect_before_wrap(),
                    "source_main",
                    false,
                );
            }
            ViewMode::Compare => {}
        }
    }

    fn handle_paper_act(&mut self, act: PaperAct) {
        match act {
            PaperAct::ToggleGap => self.gap_hidden = !self.gap_hidden,
            PaperAct::SelectCell(block, row, col) => {
                if self.table_focus.is_none() {
                    self.tab_before_table = self.ribbon_tab;
                }
                self.table_focus = Some((block, row, col));
                self.selected_block = Some(block);
                self.ribbon_tab = RibbonTab::Table;
            }
            PaperAct::SelectBlock(block) => {
                self.selected_block = Some(block);
                if self.table_focus.is_some() {
                    self.table_focus = None;
                    if self.ribbon_tab == RibbonTab::Table {
                        self.ribbon_tab = self.tab_before_table;
                    }
                }
            }
            PaperAct::Clear => {
                if self.table_focus.is_some() {
                    self.table_focus = None;
                    if self.ribbon_tab == RibbonTab::Table {
                        self.ribbon_tab = self.tab_before_table;
                    }
                }
                self.selected_block = None;
            }
            PaperAct::EditBlockAt(block, item, caret) => {
                if self.begin_inline_edit_at(block, item, Some(caret)) {
                    return;
                }
                let doc = self.tabs[self.active].doc.clone();
                let text = doc.source_for_block(block).unwrap_or_default();
                self.dialog = Some(DialogState {
                    kind: DialogKind::Block,
                    link_url: String::new(),
                    image_url: String::new(),
                    image_alt: String::new(),
                    mermaid: String::new(),
                    math: String::new(),
                    math_display: false,
                    block,
                    cell: None,
                    text,
                });
            }
            PaperAct::EditBlock(block) => {
                if self.begin_inline_edit(block) {
                    return;
                }
                let doc = self.tabs[self.active].doc.clone();
                let text = doc.source_for_block(block).unwrap_or_default();
                self.dialog = Some(DialogState {
                    kind: DialogKind::Block,
                    link_url: String::new(),
                    image_url: String::new(),
                    image_alt: String::new(),
                    mermaid: String::new(),
                    math: String::new(),
                    math_display: false,
                    block,
                    cell: None,
                    text,
                });
            }
            PaperAct::EditCell(block, row, col, caret) => {
                self.start_cell_edit(block, row, col, caret);
            }
            PaperAct::Mermaid(block, rect) => {
                let doc = self.tabs[self.active].doc.clone();
                if let Some(b) = doc.blocks.get(block) {
                    if let BlockKind::Mermaid { code } = &b.kind {
                        self.syntax = Some(SyntaxState {
                            block,
                            kind: SyntaxKind::Mermaid,
                            value: code.clone(),
                            anchor: Some(rect),
                            size: vec2(360.0, 330.0),
                            focus_code: true,
                        });
                    }
                }
            }
            PaperAct::Math(block, rect) => {
                let doc = self.tabs[self.active].doc.clone();
                if let Some(b) = doc.blocks.get(block) {
                    if let BlockKind::Math { latex, .. } = &b.kind {
                        self.syntax = Some(SyntaxState {
                            block,
                            kind: SyntaxKind::Math,
                            value: latex.clone(),
                            anchor: Some(rect),
                            size: vec2(360.0, 330.0),
                            focus_code: true,
                        });
                    }
                }
            }
            PaperAct::TableCode(block, rect) => {
                // Only one editor at a time: a cell that was open commits
                // before the code box takes over, so the code reflects it.
                self.finish_cell_edit(true);
                let doc = self.tabs[self.active].doc.clone();
                if matches!(
                    doc.blocks.get(block).map(|b| &b.kind),
                    Some(BlockKind::Table(_))
                ) {
                    let source = doc.source_for_block(block).unwrap_or_default();
                    self.syntax = Some(SyntaxState {
                        block,
                        kind: SyntaxKind::Table,
                        value: source,
                        anchor: Some(rect),
                        size: vec2(430.0, 380.0),
                        focus_code: true,
                    });
                    self.table_focus = Some((block, 0, 0));
                    self.selected_block = Some(block);
                }
            }
        }
    }

    /// Drop a caret into a table cell on the paper.
    fn start_cell_edit(&mut self, block: usize, row: usize, col: usize, caret: Option<Pos2>) {
        let doc = self.tabs[self.active].doc.clone();
        let Some(source_block) = doc.blocks.get(block) else {
            return;
        };
        let BlockKind::Table(table) = &source_block.kind else {
            return;
        };
        let runs = if row == 0 {
            table.header.get(col).cloned().unwrap_or_default()
        } else {
            table
                .rows
                .get(row - 1)
                .and_then(|r| r.get(col))
                .cloned()
                .unwrap_or_default()
        };
        // Cells are edited as their inline Markdown, so a bold or italic
        // fragment survives a plain round trip through the editor.
        let text = markdown::runs_to_markdown(&runs);
        let same = self
            .cell_edit
            .as_ref()
            .map(|state| (state.block, state.row, state.col))
            == Some((block, row, col));
        // Re-clicking the cell that is already open keeps whatever was typed,
        // and only moves the caret.
        let buffer = if same {
            self.cell_edit
                .as_ref()
                .map(|state| state.buffer.clone())
                .unwrap_or(text)
        } else {
            text
        };
        self.cell_edit = Some(CellEditState {
            block,
            row,
            col,
            buffer,
            request_focus: true,
            caret_at: caret,
        });
        self.inline_edit = None;
        if self.table_focus.is_none() {
            self.tab_before_table = self.ribbon_tab;
        }
        self.table_focus = Some((block, row, col));
        self.selected_block = Some(block);
        self.ribbon_tab = RibbonTab::Table;
    }

    /// Leave the open cell and write its text back into the table.
    fn finish_cell_edit(&mut self, apply: bool) {
        let Some(state) = self.cell_edit.take() else {
            return;
        };
        if !apply {
            return;
        }
        let doc = self.tabs[self.active].doc.clone();
        let unchanged = doc
            .blocks
            .get(state.block)
            .and_then(|b| match &b.kind {
                BlockKind::Table(t) => Some(if state.row == 0 {
                    t.header.get(state.col).cloned().unwrap_or_default()
                } else {
                    t.rows
                        .get(state.row - 1)
                        .and_then(|r| r.get(state.col))
                        .cloned()
                        .unwrap_or_default()
                }),
                _ => None,
            })
            .map(|runs| markdown::runs_to_markdown(&runs))
            .unwrap_or_default();
        if unchanged == state.buffer {
            return;
        }
        self.apply_table_cell(state.block, state.row, state.col, &state.buffer);
    }

    fn inline_style_enabled(style: &Style, key: &str) -> bool {
        match key {
            "bold" => style.bold,
            "italic" => style.italic,
            "strike" => style.strike,
            "icode" => style.code,
            "sup" => style.sup,
            "sub" => style.sub,
            _ => false,
        }
    }

    fn set_inline_style(style: &mut Style, key: &str, enabled: bool) {
        match key {
            "bold" => style.bold = enabled,
            "italic" => style.italic = enabled,
            "strike" => style.strike = enabled,
            "icode" => style.code = enabled,
            "sup" => style.sup = enabled,
            "sub" => style.sub = enabled,
            _ => {}
        }
    }

    fn push_merged_run(out: &mut Vec<Run>, run: Run) {
        if run.text.is_empty() {
            return;
        }
        if let Some(last) = out.last_mut() {
            if last.style == run.style {
                last.text.push_str(&run.text);
                return;
            }
        }
        out.push(run);
    }

    fn format_runs_range(
        runs: &[Run],
        start: usize,
        end: usize,
        key: &str,
        placeholder: &str,
    ) -> Vec<Run> {
        let mut chars: Vec<Run> = runs
            .iter()
            .flat_map(|run| {
                run.text
                    .chars()
                    .map(|ch| Run {
                        text: ch.to_string(),
                        style: run.style,
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        if start == end {
            let mut style = chars
                .get(start)
                .or_else(|| start.checked_sub(1).and_then(|i| chars.get(i)))
                .map(|run| run.style)
                .unwrap_or_default();
            Self::set_inline_style(&mut style, key, true);
            chars.insert(
                start.min(chars.len()),
                Run {
                    text: placeholder.to_string(),
                    style,
                },
            );
        } else {
            let start = start.min(chars.len());
            let end = end.min(chars.len()).max(start);
            let enabled = !chars[start..end]
                .iter()
                .all(|run| Self::inline_style_enabled(&run.style, key));
            for run in &mut chars[start..end] {
                Self::set_inline_style(&mut run.style, key, enabled);
            }
        }
        let mut out = Vec::new();
        for run in chars {
            Self::push_merged_run(&mut out, run);
        }
        out
    }

    fn formatted_block_source(
        block: &Block,
        start: usize,
        end: usize,
        key: &str,
    ) -> Option<String> {
        let placeholder = match key {
            "bold" | "italic" | "strike" => "文字",
            "icode" => "代码",
            "sup" => "上标",
            "sub" => "下标",
            _ => return None,
        };
        match &block.kind {
            BlockKind::Heading { level, runs } => {
                let runs = Self::format_runs_range(runs, start, end, key, placeholder);
                Some(format!(
                    "{} {}",
                    "#".repeat(*level as usize),
                    markdown::runs_to_markdown(&runs)
                ))
            }
            BlockKind::Paragraph { runs } => {
                let runs = Self::format_runs_range(runs, start, end, key, placeholder);
                Some(markdown::runs_to_markdown(&runs))
            }
            BlockKind::Quote { runs } => {
                let runs = Self::format_runs_range(runs, start, end, key, placeholder);
                Some(
                    markdown::runs_to_markdown(&runs)
                        .lines()
                        .map(|line| format!("> {}", line))
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            }
            _ => None,
        }
    }

    fn format_inline_selection(&mut self, ctx: &egui::Context, key: &str) -> bool {
        let Some((block_index, buffer)) = self
            .inline_edit
            .as_ref()
            .map(|state| (state.block, state.buffer.clone()))
        else {
            return false;
        };
        let editor_id = Id::new(("inline_editor", block_index));
        let Some(range) = egui::widgets::text_edit::TextEditState::load(ctx, editor_id)
            .and_then(|state| state.cursor.char_range())
        else {
            return false;
        };
        let [start, end] = range.sorted();
        let length = buffer.chars().count();
        let source = {
            let doc = &self.tabs[self.active].doc;
            let Some(block) = doc.blocks.get(block_index) else {
                return false;
            };
            Self::formatted_block_source(block, start.index.min(length), end.index.min(length), key)
        };
        let Some(source) = source else {
            return false;
        };
        self.inline_edit = None;
        self.replace_block_source(block_index, &source);
        self.selected_block = Some(block_index);
        true
    }

    fn style_has_markdown(style: Style) -> bool {
        style.bold
            || style.italic
            || style.strike
            || style.code
            || style.sup
            || style.sub
            || style.math
    }

    fn preserve_run_styles(runs: &[Run], edited: &str) -> String {
        // Sequential scan, the same walk `editor_runs` does: every styled run is
        // looked up after the previous one ended. A plain `find` would let two
        // runs with the same short text collide — `x^2^` and `H~2~O` both hold a
        // superscript/subscript run reading "2", and the second lookup used to
        // land inside the markers the first one had just written.
        let mut out = String::new();
        let mut from = 0usize;
        for run in runs {
            if run.text.is_empty() || !Self::style_has_markdown(run.style) {
                continue;
            }
            // A formula is looked up in its typeset form, the same text
            // `editor_runs` searched for, and written back as its own LaTeX.
            let needle = run_edit_text(run);
            let marked = markdown::runs_to_markdown(std::slice::from_ref(run));
            if needle.is_empty() {
                // Nothing visible to look for (a spacing-only formula): keep it.
                out.push_str(&marked);
                continue;
            }
            let Some(rest) = edited.get(from..) else {
                break;
            };
            let Some(offset) = rest.find(needle.as_str()) else {
                continue;
            };
            let start = from + offset;
            let end = start + needle.len();
            if end <= start {
                continue;
            }
            out.push_str(&edited[from..start]);
            if marked != needle {
                out.push_str(&marked);
            } else {
                out.push_str(&needle);
            }
            from = end;
        }
        out.push_str(&edited[from.min(edited.len())..]);
        out
    }

    /// Markdown for the block being edited. A list hands over one item (`item`);
    /// every other item is written back exactly as it came in, so editing one
    /// line never renumbers or re-indents its neighbours.
    fn inline_markdown_item(block: &Block, item: Option<usize>, buffer: &str) -> Option<String> {
        match (&block.kind, item) {
            (
                BlockKind::List {
                    ordered,
                    start,
                    items,
                },
                Some(index),
            ) => Self::inline_list_item_markdown(*ordered, *start, items, index, buffer),
            _ => Self::inline_markdown_preserving(block, buffer),
        }
    }

    fn list_line(
        ordered: bool,
        start: u64,
        level: usize,
        number: Option<u64>,
        body: &str,
    ) -> String {
        let indent = "  ".repeat(level);
        if ordered {
            format!("{}{}. {}", indent, number.unwrap_or(start), body)
        } else {
            format!("{}- {}", indent, body)
        }
    }

    fn inline_list_item_markdown(
        ordered: bool,
        start: u64,
        items: &[markdown::ListItem],
        index: usize,
        buffer: &str,
    ) -> Option<String> {
        let edited = items.get(index)?;
        // The first buffer line replaces the item; any other line becomes a new
        // sibling right under it, which is what Enter inside an item does.
        let mut lines: Vec<(usize, String, Option<u64>)> = Vec::new();
        for (offset, item) in items.iter().enumerate() {
            if offset != index {
                let body = Self::preserve_run_styles(&item.runs, &runs_edit_text(&item.runs));
                lines.push((item.level, body, item.number));
                continue;
            }
            // `split('\n')` rather than `lines()`: Enter at the end of an item
            // leaves a trailing newline, and `lines()` would drop the empty
            // item that is supposed to appear under it.
            for (line_no, line) in buffer.split('\n').enumerate() {
                let body = if line_no == 0 {
                    Self::preserve_run_styles(&item.runs, line)
                } else {
                    line.to_string()
                };
                // Only the first line inherits the item's number; the others are
                // counted on by the numbering pass below.
                let seed = if line_no == 0 { item.number } else { None };
                lines.push((item.level, body, seed));
            }
        }
        if lines.is_empty() {
            return None;
        }
        // Ordered lists are numbered per level as they are emitted, so an
        // inserted line pushes the rest down instead of repeating a number.
        let mut next: Vec<u64> = Vec::new();
        let mut out: Vec<String> = Vec::new();
        for (level, body, seed) in lines {
            let number = if ordered {
                if next.len() <= level {
                    next.resize(level + 1, 0);
                }
                next.truncate(level + 1);
                let number = match next[level] {
                    0 => seed.unwrap_or(start),
                    current => current,
                };
                next[level] = number + 1;
                for deeper in next.iter_mut().skip(level + 1) {
                    *deeper = 0;
                }
                Some(number)
            } else {
                None
            };
            out.push(Self::list_line(ordered, start, level, number, &body));
        }
        Some(out.join("\n"))
    }

    fn inline_markdown_preserving(block: &Block, buffer: &str) -> Option<String> {
        match &block.kind {
            BlockKind::Heading { level, runs } => Some(format!(
                "{} {}",
                "#".repeat(*level as usize),
                Self::preserve_run_styles(runs, buffer)
                    .trim()
                    .replace('\n', " ")
            )),
            BlockKind::Paragraph { runs } => {
                let text = Self::preserve_run_styles(runs, buffer);
                let trimmed = text.trim_end();
                if trimmed.is_empty() {
                    Some("\u{200b}".to_string())
                } else {
                    Some(trimmed.to_string())
                }
            }
            BlockKind::Quote { runs } => {
                let body = Self::preserve_run_styles(runs, buffer);
                Some(
                    body.lines()
                        .map(|line| format!("> {}", line))
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            }
            BlockKind::Code { lang, .. } => Some(format!("~~~{}\n{}\n~~~", lang, buffer)),
            BlockKind::List {
                ordered,
                start,
                items,
            } => {
                // One buffer line per item; a line the user added continues
                // the level of the item above it, and ordered lists renumber
                // themselves so the paper cannot show `1. 2. 7.`.
                let mut out: Vec<String> = Vec::new();
                let mut level = items.first().map(|item| item.level).unwrap_or(0);
                for (index, line) in buffer.lines().enumerate() {
                    let item = items.get(index);
                    if let Some(item) = item {
                        level = item.level;
                    }
                    let body = match item {
                        Some(item) => Self::preserve_run_styles(&item.runs, line),
                        None => line.to_string(),
                    };
                    let indent = "  ".repeat(level as usize);
                    if *ordered {
                        let number = item
                            .and_then(|item| item.number)
                            .unwrap_or(*start + index as u64);
                        out.push(format!("{}{}. {}", indent, number, body));
                    } else {
                        out.push(format!("{}- {}", indent, body));
                    }
                }
                if out.is_empty() {
                    None
                } else {
                    Some(out.join("\n"))
                }
            }
            _ => None,
        }
    }

    fn inline_markdown(block: &Block, buffer: &str) -> Option<String> {
        match &block.kind {
            BlockKind::Heading { level, .. } => Some(format!(
                "{} {}",
                "#".repeat(*level as usize),
                buffer.trim().replace('\n', " ")
            )),
            BlockKind::Paragraph { .. } => {
                let text = buffer.trim_end();
                if text.is_empty() {
                    Some("\u{200b}".to_string())
                } else {
                    Some(text.to_string())
                }
            }
            BlockKind::Quote { .. } => Some(
                buffer
                    .lines()
                    .map(|line| format!("> {}", line))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            BlockKind::Code { lang, .. } => Some(format!("~~~{}\n{}\n~~~", lang, buffer)),
            _ => None,
        }
    }

    fn begin_inline_edit(&mut self, block: usize) -> bool {
        self.begin_inline_edit_at(block, None, None)
    }

    /// Opens the inline editor on `block`. `item` picks the list item to edit
    /// (lists are edited one line at a time so the rest keeps its indentation);
    /// `caret_at` is the screen position of the click that started it, which
    /// puts the caret under the pointer.
    fn begin_inline_edit_at(
        &mut self,
        block: usize,
        item: Option<usize>,
        caret_at: Option<Pos2>,
    ) -> bool {
        if self.inline_edit.is_some() {
            self.finish_inline_edit();
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.ensure_doc();
        }
        let doc = self.tabs[self.active].doc.clone();
        let Some(source_block) = doc.blocks.get(block) else {
            return false;
        };
        let buffer = match &source_block.kind {
            BlockKind::Heading { runs, .. }
            | BlockKind::Paragraph { runs }
            | BlockKind::Quote { runs } => runs_edit_text(runs),
            BlockKind::List { items, .. } => {
                let item = item.unwrap_or(0);
                let Some(entry) = items.get(item) else {
                    return false;
                };
                runs_edit_text(&entry.runs)
            }
            BlockKind::Code { text, .. } => text.clone(),
            _ => return false,
        };
        let item = match &source_block.kind {
            BlockKind::List { .. } => Some(item.unwrap_or(0)),
            _ => None,
        };
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.undo.push(tab.text.clone());
            tab.redo.clear();
        }
        self.inline_edit = Some(InlineEditState {
            block,
            item,
            buffer,
            request_focus: true,
            caret_at,
            caret_char: None,
        });
        self.selected_block = Some(block);
        if self.table_focus.take().is_some() && self.ribbon_tab == RibbonTab::Table {
            self.ribbon_tab = self.tab_before_table;
        }
        true
    }

    /// Moves the editor onto the item that Enter just created: the caret keeps
    /// its place (the start of the text that moved down), and the buffer holds
    /// only that item's text, so the next keystroke edits the right line.
    fn carry_inline_split(&mut self, advance: usize, right: String) {
        if let Some(state) = self.inline_edit.as_mut() {
            if let Some(item) = state.item {
                state.item = Some(item + advance);
                state.buffer = right;
                state.request_focus = true;
                state.caret_at = None;
                state.caret_char = Some(0);
            }
        }
    }

    /// Deletes the bullet the editor sits on, which is what Delete (or
    /// Backspace) on an empty item means: the line goes away and the block below
    /// moves up. An empty list collapses into one blank source line.
    fn delete_list_item(&mut self) {
        let Some(state) = self.inline_edit.take() else {
            return;
        };
        let Some(item) = state.item else {
            return;
        };
        let index = state.block;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        tab.ensure_doc();
        let Some(block) = tab.doc.blocks.get(index).cloned() else {
            return;
        };
        let BlockKind::List {
            ordered,
            start,
            items,
        } = &block.kind
        else {
            return;
        };
        if items.get(item).is_none() {
            return;
        }
        let mut lines: Vec<String> = Vec::new();
        let mut number = 0u64;
        for (offset, entry) in items.iter().enumerate() {
            if offset == item {
                continue;
            }
            number += 1;
            let body = Self::preserve_run_styles(&entry.runs, &runs_edit_text(&entry.runs));
            lines.push(Self::list_line(*ordered, *start, entry.level, Some(number), &body));
        }
        let source = if lines.is_empty() {
            String::new()
        } else {
            lines.join("\n")
        };
        let parts: Vec<&str> = tab.text.split('\n').collect();
        let from = block.src_start.min(parts.len());
        let to = block.src_end.min(parts.len());
        let mut out: Vec<String> = parts.iter().take(from).map(|s| s.to_string()).collect();
        out.extend(source.split('\n').map(|s| s.to_string()));
        out.extend(parts.iter().skip(to).map(|s| s.to_string()));
        tab.text = out.join("\n");
        self.selected_block = Some(index);
    }

    /// Moves the editor onto a neighbouring line after Up/Down/Left/Right:
    /// whatever the current line holds is written back first, then the editor
    /// takes over the target line — any bullet, paragraph, heading or quote —
    /// with the caret at the requested character (line end when unknown).
    fn carry_inline_nav_to(&mut self, block: usize, item: Option<usize>, caret: Option<usize>) {
        self.apply_inline_buffer();
        let target = self.tabs[self.active]
            .doc
            .blocks
            .get(block)
            .and_then(|target| match &target.kind {
                BlockKind::Heading { runs, .. }
                | BlockKind::Paragraph { runs }
                | BlockKind::Quote { runs } => Some((None, runs_edit_text(runs))),
                BlockKind::List { items, .. } => {
                    let want = item.unwrap_or(0);
                    items
                        .get(want)
                        .map(|entry| (Some(want), runs_edit_text(&entry.runs)))
                }
                _ => None,
            });
        let Some((item, body)) = target else {
            return;
        };
        let len = body.chars().count();
        if let Some(state) = self.inline_edit.as_mut() {
            state.block = block;
            state.item = item;
            state.buffer = body;
            state.request_focus = true;
            state.caret_at = None;
            state.caret_char = Some(caret.unwrap_or(len).min(len));
        }
        self.selected_block = Some(block);
    }

    fn apply_inline_buffer(&mut self) {
        let Some(state) = &self.inline_edit else {
            return;
        };
        let index = state.block;
        let item = state.item;
        let buffer = state.buffer.clone();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.ensure_doc();
            let target = tab.doc.blocks.get(index).cloned();
            let Some(block) = target else {
                self.inline_edit = None;
                return;
            };
            let Some(source_text) = Self::inline_markdown_item(&block, item, &buffer) else {
                self.inline_edit = None;
                return;
            };
            let lines: Vec<&str> = tab.text.split('\n').collect();
            let start = block.src_start.min(lines.len());
            let end = block.src_end.min(lines.len());
            let mut out: Vec<String> = Vec::new();
            for line in lines.iter().take(start) {
                out.push(line.to_string());
            }
            for line in source_text.split('\n') {
                out.push(line.to_string());
            }
            for line in lines.iter().skip(end) {
                out.push(line.to_string());
            }
            tab.text = out.join("\n");
        }
    }

    fn finish_inline_edit(&mut self) {
        if self.inline_edit.is_none() {
            return;
        }
        self.apply_inline_buffer();
        if let Some(state) = self.inline_edit.take() {
            self.selected_block = Some(state.block);
        }
    }

    fn draw_source_pane(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        rect: Rect,
        id: &str,
        compact: bool,
    ) {
        let painter = ui.painter_at(rect).clone();
        painter.rect_filled(rect, 0.0, theme.panel);
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), 36.0));
        painter.rect_filled(header, 0.0, theme.panel);
        painter.line_segment(
            [
                pos2(header.left(), header.bottom() - 0.5),
                pos2(header.right(), header.bottom() - 0.5),
            ],
            Stroke::new(1.0, theme.border),
        );
        paint_icon(
            &painter,
            pos2(header.left() + 17.0, header.center().y),
            14.0,
            Icon::FileCode,
            theme.muted,
            1.5,
        );
        paint_text(
            &painter,
            pos2(header.left() + 29.0, header.center().y - 7.0),
            &self.t("Markdown 源码", "Markdown source"),
            11.5,
            theme.text,
            true,
        );
        let tab = &self.tabs[self.active];
        let lines = tab.text.split('\n').count();
        let chars = tab.text.chars().count();
        let zoom = self.zooms.source;
        let page_info = self.page_setup.metrics();
        let line_height = 13.0 * zoom / 100.0 * 1.65;
        let lines_per_page = (page_info.content_height_px / line_height).floor().max(1.0) as usize;
        let pages = ((lines + lines_per_page - 1) / lines_per_page).max(1);
        let mut meta = format!(
            "{} {} · {} {}",
            lines,
            self.t("行", "lines"),
            chars,
            self.t("字符", "characters")
        );
        if !compact {
            meta.push_str(" · ");
            meta.push_str(&self.t("直接编辑将同步渲染", "Edits sync to the rendered document"));
        }
        if self.pagination {
            meta.push_str(&format!(
                " · {} · {} {} {}",
                self.page_setup.label(self.lang),
                self.t("约", "about"),
                pages,
                self.t("页", "pages")
            ));
        }
        let mut rx = header.right() - 14.0;
        // Zoom controls.
        let plus = Rect::from_center_size(pos2(rx - 12.0, header.center().y), vec2(24.0, 24.0));
        let plus_resp = ui.interact(plus, Id::new((id, "zoomplus")), Sense::click());
        paint_text(
            &painter,
            pos2(plus.center().x - 4.0, plus.center().y - 7.0),
            "+",
            12.0,
            theme.muted,
            false,
        );
        if plus_resp.clicked() {
            self.zooms.source = (self.zooms.source + 10.0).min(250.0);
        }
        rx -= 30.0;
        paint_text(
            &painter,
            pos2(rx - 18.0, header.center().y - 6.5),
            &zoom_label(zoom),
            11.0,
            theme.muted,
            false,
        );
        rx -= 44.0;
        let minus = Rect::from_center_size(pos2(rx - 10.0, header.center().y), vec2(24.0, 24.0));
        let minus_resp = ui.interact(minus, Id::new((id, "zoomminus")), Sense::click());
        paint_text(
            &painter,
            pos2(minus.center().x - 4.0, minus.center().y - 7.0),
            "−",
            12.0,
            theme.muted,
            false,
        );
        if minus_resp.clicked() {
            self.zooms.source = (self.zooms.source - 10.0).max(50.0);
        }
        rx -= 34.0;
        let meta_galley = painter.layout_no_wrap(
            meta,
            FontId::new(11.0, FontFamily::Proportional),
            theme.muted,
        );
        painter.galley(
            pos2(rx - meta_galley.size().x, header.center().y - 6.5),
            meta_galley.clone(),
            theme.muted,
        );
        rx -= meta_galley.size().x + 12.0;
        // Font picker.
        let font_rect = Rect::from_min_size(
            pos2(rx - 140.0, header.center().y - 12.0),
            vec2(140.0, 24.0),
        );
        let font_resp = ui.interact(font_rect, Id::new((id, "font")), Sense::click());
        if font_resp.hovered() {
            painter.rect_filled(font_rect, 4.0, theme.hover);
        }
        painter.rect_stroke(font_rect, 4.0, Stroke::new(1.0, theme.border));
        paint_text(
            &painter,
            pos2(font_rect.left() + 7.0, font_rect.center().y - 6.5),
            "T",
            12.0,
            theme.muted,
            false,
        );
        paint_text(
            &painter,
            pos2(font_rect.left() + 20.0, font_rect.center().y - 6.5),
            self.source_font.label(self.lang.is_en()),
            11.0,
            theme.text,
            false,
        );
        paint_icon(
            &painter,
            pos2(font_rect.right() - 9.0, font_rect.center().y),
            10.0,
            Icon::ChevronDown,
            theme.muted,
            1.4,
        );
        if font_resp.clicked() {
            self.source_font = match self.source_font {
                SourceFont::Mono => SourceFont::Yahei,
                SourceFont::Yahei => SourceFont::Song,
                SourceFont::Song => SourceFont::Kai,
                SourceFont::Kai => SourceFont::Mono,
            };
        }
        let editor_rect = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
        let mut editor_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(editor_rect)
                .layout(Layout::top_down(egui::Align::Min)),
        );
        let before = self.tabs[self.active].text.clone();
        let mut text = before.clone();
        let (changed, _scroll_max) = source_editor(
            &mut editor_ui,
            &mut text,
            theme,
            self.dark(),
            self.source_font,
            13.0 * self.zooms.source / 100.0,
            id,
            &mut self.scroll_source,
        );
        if changed && text != before {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                if tab.undo.len() > 200 {
                    tab.undo.remove(0);
                }
                tab.undo.push(before);
                tab.redo.clear();
                tab.text = text;
            }
            self.table_focus = None;
            if self.ribbon_tab == RibbonTab::Table {
                self.ribbon_tab = self.tab_before_table;
            }
        }
    }

    fn draw_split(&mut self, ui: &mut Ui, theme: &Theme) {
        let full = ui.available_rect_before_wrap();
        let vertical = self.split_axis == SplitAxis::Vertical;
        let ratio = self.split_ratio.clamp(28.0, 72.0) / 100.0;
        let divider = 6.0;
        let (a, b) = if vertical {
            let w = full.width();
            let left = (w - divider) * ratio;
            (
                Rect::from_min_size(full.min, vec2(left, full.height())),
                Rect::from_min_max(pos2(full.left() + left + divider, full.top()), full.max),
            )
        } else {
            let h = full.height();
            let top = (h - divider) * ratio;
            (
                Rect::from_min_size(full.min, vec2(full.width(), top)),
                Rect::from_min_max(pos2(full.left(), full.top() + top + divider), full.max),
            )
        };
        let divider_rect = if vertical {
            Rect::from_min_max(pos2(a.right(), a.top()), pos2(b.left(), b.bottom()))
        } else {
            Rect::from_min_max(pos2(a.left(), a.bottom()), pos2(b.right(), b.top()))
        };
        ui.painter().rect_filled(divider_rect, 0.0, theme.panel);
        let dresp = ui.interact(divider_rect, Id::new("split_divider"), Sense::drag());
        if dresp.hovered() || dresp.dragged() {
            ui.painter()
                .rect_filled(divider_rect, 0.0, theme.accent.gamma_multiply(0.55));
        }
        if dresp.dragged() {
            let delta = ui.input(|i| i.pointer.delta());
            let size = if vertical {
                full.width()
            } else {
                full.height()
            };
            let change = if vertical { delta.x } else { delta.y } / size.max(1.0) * 100.0;
            self.split_ratio = (self.split_ratio + change).clamp(28.0, 72.0);
        }
        if vertical {
            ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(a)
                    .layout(Layout::top_down(egui::Align::Min)),
            )
            .scope(|ui| self.draw_split_primary(ui, theme));
            ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(b)
                    .layout(Layout::top_down(egui::Align::Min)),
            )
            .scope(|ui| self.draw_split_secondary(ui, theme));
        } else {
            ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(a)
                    .layout(Layout::top_down(egui::Align::Min)),
            )
            .scope(|ui| self.draw_split_primary(ui, theme));
            ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(b)
                    .layout(Layout::top_down(egui::Align::Min)),
            )
            .scope(|ui| self.draw_split_secondary(ui, theme));
        }
    }

    fn draw_pane_title_bar(
        &self,
        ui: &mut Ui,
        theme: &Theme,
        rect: Rect,
        title: &str,
        icon: Icon,
        right_text: Option<&str>,
    ) {
        let painter = ui.painter_at(rect).clone();
        painter.rect_filled(rect, 0.0, theme.panel);
        painter.line_segment(
            [
                pos2(rect.left(), rect.bottom() - 0.5),
                pos2(rect.right(), rect.bottom() - 0.5),
            ],
            Stroke::new(1.0, theme.border),
        );
        paint_icon(
            &painter,
            pos2(rect.left() + 17.0, rect.center().y),
            14.0,
            icon,
            theme.muted,
            1.5,
        );
        paint_text(
            &painter,
            pos2(rect.left() + 29.0, rect.center().y - 7.0),
            title,
            11.5,
            theme.text,
            true,
        );
        if let Some(text) = right_text {
            let g = painter.layout_no_wrap(
                text.to_string(),
                FontId::new(11.0, FontFamily::Proportional),
                theme.muted,
            );
            painter.galley(
                pos2(rect.right() - 14.0 - g.size().x, rect.center().y - 6.5),
                g,
                theme.muted,
            );
        }
    }

    fn draw_split_primary(&mut self, ui: &mut Ui, theme: &Theme) {
        let rect = ui.max_rect();
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), 36.0));
        let title = match self.view {
            ViewMode::Render => self.tab_title(self.active),
            ViewMode::Reading => self.tab_title(self.active),
            _ => self.t("Markdown 源码", "Markdown source"),
        };
        self.draw_pane_title_bar(
            ui,
            theme,
            header,
            &title,
            if self.view == ViewMode::Source {
                Icon::FileCode
            } else {
                Icon::FileText
            },
            Some(&self.t("左侧 · 当前文档", "Left · current document")),
        );
        let body = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
        if self.view == ViewMode::Source {
            self.draw_source_pane_inner(ui, theme, body, "source_split_left");
        } else {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.ensure_doc();
            }
            let reading = self.view == ViewMode::Reading;
            let zoom = if reading {
                self.zooms.reading
            } else {
                self.zooms.render
            };
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(body)
                    .layout(Layout::top_down(egui::Align::Min)),
            );
            let result;
            {
                let doc = &self.tabs[self.active].doc;
                let mut scroll = if reading {
                    self.scroll_reading
                } else {
                    self.scroll_render
                };
                let inline = if reading {
                    None
                } else {
                    self.inline_edit.as_mut()
                };
                let cell = if reading {
                    None
                } else {
                    self.cell_edit.as_mut()
                };
                result = paper_view(
                    &mut child,
                    doc,
                    theme,
                    self.lang,
                    self.page_setup,
                    self.pagination,
                    self.gap_hidden,
                    zoom,
                    reading,
                    if reading { None } else { self.table_focus },
                    body.height(),
                    if reading {
                        "reading_split_left"
                    } else {
                        "render_split_left"
                    },
                    &mut scroll,
                    &[],
                    inline,
                    cell,
                );
                if reading {
                    self.scroll_reading = scroll
                } else {
                    self.scroll_render = scroll
                }
            }
            if result.inline_changed {
                self.apply_inline_buffer();
            }
            if let Some((advance, right)) = result.list_split {
                self.carry_inline_split(advance, right);
            }
            if let Some((block, item, caret)) = result.nav {
                self.carry_inline_nav_to(block, item, caret);
            }
            if result.list_delete {
                self.delete_list_item();
            }
            if result.inline_undo {
                self.inline_edit = None;
                self.undo_edit();
            }
            if result.inline_finish {
                self.finish_inline_edit();
            }
            if result.cell_finish {
                self.finish_cell_edit(!result.cell_cancel);
            }
            if let Some(act) = result.act {
                self.handle_paper_act(act);
            }
        }
    }

    fn draw_split_secondary(&mut self, ui: &mut Ui, theme: &Theme) {
        let rect = ui.max_rect();
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), 36.0));
        let (title, icon, right) = match self.view {
            ViewMode::Source => (
                self.t("Markdown 源码", "Markdown source"),
                Icon::FileCode,
                self.t("同一文件 · 独立滚动", "Same file · independent scrolling"),
            ),
            ViewMode::Reading => (
                self.t("阅读预览", "Reading preview"),
                Icon::Eye,
                self.t("同一文件 · 独立滚动", "Same file · independent scrolling"),
            ),
            _ => (
                self.t("当前文档", "Current document"),
                Icon::FileText,
                self.t(
                    "同一文件 · 左右均可编辑 · 独立滚动",
                    "Same file · both panes editable · independent scrolling",
                ),
            ),
        };
        self.draw_pane_title_bar(ui, theme, header, &title, icon, Some(&right));
        let body = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
        if self.view == ViewMode::Source {
            self.draw_source_pane_inner(ui, theme, body, "source_split_right");
        } else {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.ensure_doc();
            }
            let reading = self.view != ViewMode::Render;
            let zoom = if reading {
                self.zooms.reading
            } else {
                self.zooms.render
            };
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(body)
                    .layout(Layout::top_down(egui::Align::Min)),
            );
            let result;
            {
                let doc = &self.tabs[self.active].doc;
                let mut scroll = self.scroll_split_secondary;
                result = paper_view(
                    &mut child,
                    doc,
                    theme,
                    self.lang,
                    self.page_setup,
                    self.pagination,
                    self.gap_hidden,
                    zoom,
                    reading,
                    None,
                    body.height(),
                    "render_split_secondary",
                    &mut scroll,
                    &[],
                    None,
                    None,
                );
                self.scroll_split_secondary = scroll;
            }
            if let Some(act) = result.act {
                self.handle_paper_act(act);
            }
        }
    }

    fn draw_source_pane_inner(&mut self, ui: &mut Ui, theme: &Theme, rect: Rect, id: &str) {
        let painter = ui.painter_at(rect).clone();
        painter.rect_filled(rect, 0.0, theme.panel);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(0.0, 0.0)))
                .layout(Layout::top_down(egui::Align::Min)),
        );
        let before = self.tabs[self.active].text.clone();
        let mut text = before.clone();
        let (changed, _scroll_max) = source_editor(
            &mut child,
            &mut text,
            theme,
            self.dark(),
            self.source_font,
            13.0 * self.zooms.source / 100.0,
            id,
            &mut self.scroll_source,
        );
        if changed && text != before {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                if tab.undo.len() > 200 {
                    tab.undo.remove(0);
                }
                tab.undo.push(before);
                tab.redo.clear();
                tab.text = text;
            }
        }
    }

    fn block_keys(&self, doc: &Document) -> Vec<String> {
        doc.blocks
            .iter()
            .map(|b| {
                let text = match &b.kind {
                    BlockKind::Heading { runs, .. }
                    | BlockKind::Paragraph { runs }
                    | BlockKind::Quote { runs } => markdown::runs_plain_text(runs),
                    BlockKind::List { items, .. } => items
                        .iter()
                        .map(|i| markdown::runs_plain_text(&i.runs))
                        .collect::<Vec<_>>()
                        .join(" / "),
                    BlockKind::Code { text, .. } => text.clone(),
                    BlockKind::Table(t) => format!("{}x{}", t.header.len(), t.rows.len() + 1),
                    BlockKind::Math { latex, .. } => latex.clone(),
                    BlockKind::Image { alt, .. } => alt.clone(),
                    BlockKind::Mermaid { code } => code.clone(),
                    BlockKind::Rule => "----".to_string(),
                    BlockKind::RawHtml { html } => html.clone(),
                };
                format!("{}:{}", b.kind.kind_name(), text)
            })
            .collect()
    }

    fn diff_blocks(&self, left: &Document, right: &Document) -> (Vec<usize>, Vec<usize>, usize) {
        let a = self.block_keys(left);
        let b = self.block_keys(right);
        let n = a.len();
        let m = b.len();
        let mut left_unmatched = Vec::new();
        let mut right_unmatched = Vec::new();
        if n * m > 1_500_000 {
            return ((0..n).collect(), (0..m).collect(), n + m);
        }
        let mut dp = vec![vec![0u32; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i][j] = if a[i] == b[j] {
                    dp[i + 1][j + 1] + 1
                } else {
                    dp[i + 1][j].max(dp[i][j + 1])
                };
            }
        }
        let (mut i, mut j, mut changes) = (0usize, 0usize, 0usize);
        while i < n && j < m {
            if a[i] == b[j] {
                i += 1;
                j += 1;
            } else if dp[i + 1][j] >= dp[i][j + 1] {
                left_unmatched.push(i);
                changes += 1;
                i += 1;
            } else {
                right_unmatched.push(j);
                changes += 1;
                j += 1;
            }
        }
        while i < n {
            left_unmatched.push(i);
            changes += 1;
            i += 1;
        }
        while j < m {
            right_unmatched.push(j);
            changes += 1;
            j += 1;
        }
        (left_unmatched, right_unmatched, changes)
    }

    fn draw_compare(&mut self, ui: &mut Ui, theme: &Theme) {
        let full = ui.available_rect_before_wrap();
        let ratio = self.compare_split.clamp(28.0, 72.0) / 100.0;
        let divider = 6.0;
        let left_w = (full.width() - divider) * ratio;
        let left = Rect::from_min_size(full.min, vec2(left_w, full.height()));
        let right = Rect::from_min_max(pos2(full.left() + left_w + divider, full.top()), full.max);
        let divider_rect = Rect::from_min_max(
            pos2(left.right(), left.top()),
            pos2(right.left(), right.bottom()),
        );
        ui.painter().rect_filled(divider_rect, 0.0, theme.panel);
        let dresp = ui.interact(divider_rect, Id::new("compare_divider"), Sense::drag());
        if dresp.hovered() || dresp.dragged() {
            ui.painter()
                .rect_filled(divider_rect, 0.0, theme.accent.gamma_multiply(0.55));
        }
        if dresp.dragged() {
            let delta = ui.input(|i| i.pointer.delta());
            self.compare_split =
                (self.compare_split + delta.x / full.width().max(1.0) * 100.0).clamp(28.0, 72.0);
        }

        let left_index = self
            .compare_left
            .unwrap_or(self.active)
            .min(self.tabs.len() - 1);
        let right_index = self
            .compare_target
            .unwrap_or(self.active)
            .min(self.tabs.len() - 1);
        let left_header = Rect::from_min_size(left.min, vec2(left.width(), 36.0));
        let right_header = Rect::from_min_size(right.min, vec2(right.width(), 36.0));
        // Left header
        {
            let painter = ui.painter_at(left_header).clone();
            painter.rect_filled(left_header, 0.0, theme.panel);
            painter.line_segment(
                [
                    pos2(left_header.left(), left_header.bottom() - 0.5),
                    pos2(left_header.right(), left_header.bottom() - 0.5),
                ],
                Stroke::new(1.0, theme.border),
            );
            paint_icon(
                &painter,
                pos2(left_header.left() + 17.0, left_header.center().y),
                14.0,
                Icon::Columns,
                theme.muted,
                1.5,
            );
            paint_text(
                &painter,
                pos2(left_header.left() + 29.0, left_header.center().y - 7.0),
                &self.t("左侧文档", "Left document"),
                11.5,
                theme.text,
                true,
            );
            let controls = Rect::from_min_max(
                pos2(left_header.left() + 120.0, left_header.top() + 6.0),
                pos2(left_header.right() - 8.0, left_header.bottom() - 4.0),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(controls)
                    .layout(Layout::right_to_left(egui::Align::Center)),
            );
            child.label(
                egui::RichText::new(zoom_label(self.zooms.compare_source))
                    .size(11.0)
                    .color(theme.muted),
            );
            if child.button("+").clicked() {
                self.zooms.compare_source = (self.zooms.compare_source + 10.0).min(250.0);
            }
            if child.button("−").clicked() {
                self.zooms.compare_source = (self.zooms.compare_source - 10.0).max(50.0);
            }
            let left_text = self.tabs[left_index].text.clone();
            child.label(
                egui::RichText::new(
                    format!(
                        "{} {} · {} {}",
                        left_text.split('\n').count(),
                        self.t("行", "lines"),
                        left_text.chars().count(),
                        self.t("字符", "characters")
                    )
                    .to_string(),
                )
                .size(11.0)
                .color(theme.muted),
            );
            child.label(egui::RichText::new("T").size(11.0).color(theme.muted));
            egui::ComboBox::from_id_salt("compare_left_doc")
                .selected_text(self.tab_title(left_index))
                .width(140.0)
                .show_ui(&mut child, |ui| {
                    for index in 0..self.tabs.len() {
                        let title = self.tab_title(index);
                        if ui.selectable_label(index == left_index, title).clicked() {
                            self.active = index;
                        }
                    }
                });
        }
        // Right header
        let mut diff_count = 0usize;
        let mut left_highlights: Vec<(usize, Color32)> = Vec::new();
        let mut right_highlights: Vec<(usize, Color32)> = Vec::new();
        if self.diff_mode {
            let left_doc = &self.tabs[left_index].doc;
            let right_doc = &self.tabs[right_index].doc;
            let (l, r, changes) = self.diff_blocks(left_doc, right_doc);
            diff_count = changes;
            for block in l {
                left_highlights.push((block, Color32::from_rgba_premultiplied(160, 32, 32, 40)));
            }
            for block in r {
                right_highlights.push((block, Color32::from_rgba_premultiplied(24, 130, 64, 40)));
            }
        }
        {
            let painter = ui.painter_at(right_header).clone();
            painter.rect_filled(right_header, 0.0, theme.panel);
            painter.line_segment(
                [
                    pos2(right_header.left(), right_header.bottom() - 0.5),
                    pos2(right_header.right(), right_header.bottom() - 0.5),
                ],
                Stroke::new(1.0, theme.border),
            );
            paint_icon(
                &painter,
                pos2(right_header.left() + 17.0, right_header.center().y),
                14.0,
                Icon::FileText,
                theme.muted,
                1.5,
            );
            paint_text(
                &painter,
                pos2(right_header.left() + 29.0, right_header.center().y - 7.0),
                &self.t("右侧文档", "Right document"),
                11.5,
                theme.text,
                true,
            );
            let controls = Rect::from_min_max(
                pos2(right_header.left() + 124.0, right_header.top() + 6.0),
                pos2(right_header.right() - 8.0, right_header.bottom() - 4.0),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(controls)
                    .layout(Layout::right_to_left(egui::Align::Center)),
            );
            child.label(
                egui::RichText::new(zoom_label(self.zooms.compare_render))
                    .size(11.0)
                    .color(theme.muted),
            );
            if child.button("+").clicked() {
                self.zooms.compare_render = (self.zooms.compare_render + 10.0).min(250.0);
            }
            if child.button("−").clicked() {
                self.zooms.compare_render = (self.zooms.compare_render - 10.0).max(50.0);
            }
            if self.diff_mode {
                let text = if diff_count > 0 {
                    match self.lang {
                        Lang::Zh => format!("{} 处差异", diff_count),
                        Lang::En => format!("{} changes", diff_count),
                    }
                } else {
                    self.t("无差异", "No differences")
                };
                child.label(
                    egui::RichText::new(text)
                        .size(11.0)
                        .color(if diff_count > 0 {
                            theme.accent
                        } else {
                            theme.muted
                        }),
                );
            }
            if child
                .button(egui::RichText::new(self.t("同步", "Sync")).size(11.0))
                .clicked()
            {
                self.sync_scroll = !self.sync_scroll;
            }
            if child
                .button(egui::RichText::new(self.t("差异", "Diff")).size(11.0))
                .clicked()
            {
                self.diff_mode = !self.diff_mode;
            }
            egui::ComboBox::from_id_salt("compare_right_doc")
                .selected_text(if self.compare_target.is_none() {
                    self.t("跟随当前文档", "Follow current document")
                } else {
                    self.tab_title(right_index)
                })
                .width(150.0)
                .show_ui(&mut child, |ui| {
                    if ui
                        .selectable_label(
                            self.compare_target.is_none(),
                            self.t("跟随当前文档", "Follow current document"),
                        )
                        .clicked()
                    {
                        self.compare_target = None;
                    }
                    for index in 0..self.tabs.len() {
                        let title = self.tab_title(index);
                        if ui
                            .selectable_label(self.compare_target == Some(index), title)
                            .clicked()
                        {
                            self.compare_target = Some(index);
                        }
                    }
                });
        }

        // Left body
        // Re-entrancy lock: taken at the start of the frame, so a scroll echo
        // written on the previous frame is consumed exactly once.
        let sync_locked = std::mem::take(&mut self.sync_lock);
        let left_before = self.scroll_compare_left;
        let right_before = self.scroll_compare_right;
        let mut left_drove = false;
        let left_body = Rect::from_min_max(pos2(left.left(), left_header.bottom()), left.max);
        let mut left_child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_body)
                .layout(Layout::top_down(egui::Align::Min)),
        );
        if self.diff_mode {
            if let Some(tab) = self.tabs.get_mut(left_index) {
                tab.ensure_doc();
            }
            let doc = self.tabs[left_index].doc.clone();
            let mut scroll = self.scroll_compare_left;
            let result = paper_view(
                &mut left_child,
                &doc,
                theme,
                self.lang,
                self.page_setup,
                self.pagination,
                self.gap_hidden,
                self.zooms.compare_source,
                true,
                None,
                left_body.height(),
                "compare_left_render",
                &mut scroll,
                &left_highlights,
                None,
                None,
            );
            self.scroll_compare_left = scroll;
            self.compare_left_max = vec2(result.scroll_max_x, result.scroll_max);
            if let Some(PaperAct::ToggleGap) = result.act {
                self.gap_hidden = !self.gap_hidden;
            }
        } else {
            let mut text = self.tabs[left_index].text.clone();
            let before = text.clone();
            let (changed, scroll_max) = source_editor(
                &mut left_child,
                &mut text,
                theme,
                self.dark(),
                self.source_font,
                13.0 * self.zooms.compare_source / 100.0,
                "compare_left_source",
                &mut self.scroll_compare_left,
            );
            self.compare_left_max = scroll_max;
            if changed && text != before {
                if let Some(tab) = self.tabs.get_mut(left_index) {
                    tab.undo.push(before);
                    tab.redo.clear();
                    tab.text = text;
                }
                self.table_focus = None;
            }
        }
        let left_after = self.scroll_compare_left;
        let left_max = self.compare_left_max;
        let left_changed = (left_after - left_before).length() > 0.5;
        let left_was_synced = match self.sync_pending_left {
            Some(target) if (left_after - target).length() < 2.0 => {
                self.sync_pending_left = None;
                true
            }
            _ => false,
        };
        if self.sync_scroll && left_changed && !left_was_synced && !sync_locked {
            let target = proportional_scroll(
                left_after,
                left_max,
                self.compare_right_max,
                self.scroll_compare_right,
            );
            if (target - self.scroll_compare_right).length() > 0.5 {
                self.scroll_compare_right = target;
                self.sync_pending_right = Some(target);
                left_drove = true;
                self.sync_lock = true;
            }
        }
        // Right body
        let right_body = Rect::from_min_max(pos2(right.left(), right_header.bottom()), right.max);
        let mut right_child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(right_body)
                .layout(Layout::top_down(egui::Align::Min)),
        );
        // Reparse before painting so an edit typed on the left shows up in the
        // right preview on the very same frame.
        if let Some(tab) = self.tabs.get_mut(right_index) {
            tab.ensure_doc();
        }
        let right_doc = self.tabs[right_index].doc.clone();
        let mut scroll = self.scroll_compare_right;
        let result = paper_view(
            &mut right_child,
            &right_doc,
            theme,
            self.lang,
            self.page_setup,
            self.pagination,
            self.gap_hidden,
            self.zooms.compare_render,
            self.diff_mode,
            None,
            right_body.height(),
            "compare_right_render",
            &mut scroll,
            &right_highlights,
            None,
            None,
        );
        self.scroll_compare_right = scroll;
        self.compare_right_max = vec2(result.scroll_max_x, result.scroll_max);
        let right_after = self.scroll_compare_right;
        let right_changed = (right_after - right_before).length() > 0.5;
        let right_was_synced = match self.sync_pending_right {
            Some(target) if (right_after - target).length() < 2.0 => {
                self.sync_pending_right = None;
                true
            }
            _ => false,
        };
        if self.sync_scroll && !left_drove && right_changed && !right_was_synced && !sync_locked {
            let target = proportional_scroll(
                right_after,
                self.compare_right_max,
                left_max,
                self.scroll_compare_left,
            );
            if (target - self.scroll_compare_left).length() > 0.5 {
                self.scroll_compare_left = target;
                self.sync_pending_left = Some(target);
                self.sync_lock = true;
            }
        }
        if let Some(PaperAct::ToggleGap) = result.act {
            self.gap_hidden = !self.gap_hidden;
        }
    }
}

impl App {
    fn paint_modal_mask(ctx: &egui::Context) {
        let painter = ctx.layer_painter(LayerId::new(Order::Middle, Id::new("modal_mask")));
        painter.rect_filled(ctx.screen_rect(), 0.0, Color32::from_black_alpha(84));
    }

    fn menu_frame(theme: &Theme) -> Frame {
        Frame::none()
            .fill(theme.panel)
            .stroke(Stroke::new(1.0, theme.border))
            .rounding(Rounding::same(6.0))
            .inner_margin(egui::Margin::same(6.0))
            .shadow(egui::epaint::Shadow {
                offset: vec2(0.0, 8.0),
                blur: 24.0,
                spread: 0.0,
                color: Color32::from_black_alpha(48),
            })
    }

    fn draw_menus(&mut self, ctx: &egui::Context, theme: &Theme) {
        // Every popup closes when the pointer presses outside it. The frame it
        // opens on is exempt: the opening click is still the current click.
        let file_was_open = self.popup_prev_open.insert("file", self.file_menu_open).unwrap_or(false);
        let lang_was_open = self.popup_prev_open.insert("lang", self.lang_menu_open).unwrap_or(false);
        let tab_was_open = self.popup_prev_open.insert("tab", self.tab_menu_open).unwrap_or(false);
        let paste_was_open = self
            .popup_prev_open
            .insert("paste", self.paste_menu_open)
            .unwrap_or(false);
        let insert_was_open = self
            .popup_prev_open
            .insert("insert", self.insert_menu_open)
            .unwrap_or(false);
        let ribbon_was_open = self
            .popup_prev_open
            .insert("ribbon", self.ribbon_menu_pos.is_some())
            .unwrap_or(false);
        if self.file_menu_open {
            let pos = pos2(8.0, TITLEBAR_H + RIBBON_TABS_H);
            let mut action: Option<&'static str> = None;
            let shown = Area::new(Id::new("file_menu_area"))
                .fixed_pos(pos)
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    Self::menu_frame(theme).show(ui, |ui| {
                        ui.set_width(196.0);
                        let rows: &[(&str, Icon, &'static str)] = &[
                            ("新建", Icon::FilePlus, "new"),
                            ("打开…", Icon::FolderOpen, "open"),
                            ("保存", Icon::Save, "save"),
                            ("另存为…", Icon::Save, "saveas"),
                            ("sep", Icon::Minus, ""),
                            ("导出…", Icon::Download, "export"),
                            ("打印预览", Icon::Printer, "preview"),
                            ("打印", Icon::Printer, "print"),
                            ("页面设置…", Icon::Settings, "pagesetup"),
                            ("sep", Icon::Minus, ""),
                            ("退出", Icon::Close, "exit"),
                        ];
                        for (index, (zh, icon, key)) in rows.iter().enumerate() {
                            if *zh == "sep" {
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(196.0, 7.0), Sense::hover());
                                ui.painter().line_segment(
                                    [
                                        pos2(rect.left() + 6.0, rect.center().y),
                                        pos2(rect.right() - 6.0, rect.center().y),
                                    ],
                                    Stroke::new(1.0, theme.border),
                                );
                                continue;
                            }
                            let label = match *zh {
                                "新建" => self.t("新建", "New"),
                                "打开…" => format!("{}…", self.t("打开", "Open")),
                                "保存" => self.t("保存", "Save"),
                                "另存为…" => format!("{}…", self.t("另存为", "Save as")),
                                "导出…" => format!("{}…", self.t("导出", "Export")),
                                "打印预览" => self.t("打印预览", "Print preview"),
                                "打印" => self.t("打印", "Print"),
                                "页面设置…" => {
                                    format!("{}…", self.t("页面设置", "Page setup"))
                                }
                                _ => self.t("退出", "Exit"),
                            };
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(196.0, 32.0), Sense::hover());
                            let resp = menu_item(
                                ui,
                                ui.painter(),
                                theme,
                                rect,
                                Some(*icon),
                                &label,
                                ("file", index),
                            );
                            if resp.clicked() {
                                action = Some(*key);
                            }
                        }
                    });
                });
            if file_was_open && pressed_outside(ctx, shown.response.rect) {
                self.file_menu_open = false;
            }
            if let Some(action) = action {
                self.file_menu_open = false;
                match action {
                    "new" => self.new_tab(),
                    "open" => self.open_files(),
                    "save" => {
                        let _ = self.save(false);
                    }
                    "saveas" => {
                        let _ = self.save(true);
                    }
                    "export" => self.open_insert_dialog(DialogKind::Export),
                    "preview" => self.print_open = true,
                    "print" => {
                        self.print_open = true;
                        self.print_pending = PRINT_PREVIEW_FRAMES;
                    }
                    "pagesetup" => {
                        self.page_draft = self.page_setup;
                        self.page_setup_open = true;
                    }
                    "exit" => {
                        let dirty = self.tabs.iter().any(|t| t.dirty());
                        if dirty {
                            self.allow_close = false;
                            self.exit_confirm = true;
                        } else {
                            self.allow_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    _ => {}
                }
            }
        }

        if self.lang_menu_open {
            let pos = self.lang_menu_pos;
            let mut pref: Option<LangPref> = None;
            let shown = Area::new(Id::new("lang_menu_area"))
                .fixed_pos(pos)
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    Self::menu_frame(theme).show(ui, |ui| {
                        ui.set_width(168.0);
                        let items = [
                            (
                                LangPref::Zh,
                                self.t("中文", "中文"),
                                self.lang_pref == LangPref::Zh,
                            ),
                            (
                                LangPref::En,
                                "English".to_string(),
                                self.lang_pref == LangPref::En,
                            ),
                            (
                                LangPref::System,
                                self.t("跟随系统", "Follow system"),
                                self.lang_pref == LangPref::System,
                            ),
                        ];
                        for (index, (choice, label, active)) in items.iter().enumerate() {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(168.0, 28.0), Sense::hover());
                            let resp =
                                ui.interact(rect, Id::new(("langitem", index)), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    4.0,
                                    if *active {
                                        theme.accent_weak
                                    } else {
                                        theme.hover
                                    },
                                );
                            }
                            paint_text(
                                ui.painter(),
                                pos2(rect.left() + 8.0, rect.center().y - 7.0),
                                label,
                                12.0,
                                if *active { theme.accent } else { theme.text },
                                false,
                            );
                            if *active {
                                let check = if *choice == LangPref::System {
                                    format!(
                                        "✓ {}",
                                        if self.lang.is_en() {
                                            "English"
                                        } else {
                                            "中文"
                                        }
                                    )
                                } else {
                                    "✓".to_string()
                                };
                                let g = ui.painter().layout_no_wrap(
                                    check,
                                    FontId::new(11.0, FontFamily::Proportional),
                                    theme.accent,
                                );
                                ui.painter().galley(
                                    pos2(rect.right() - 8.0 - g.size().x, rect.center().y - 6.5),
                                    g,
                                    theme.accent,
                                );
                            }
                            if resp.clicked() {
                                pref = Some(*choice);
                            }
                        }
                    });
                });
            if lang_was_open && pressed_outside(ctx, shown.response.rect) {
                self.lang_menu_open = false;
            }
            if let Some(pref) = pref {
                self.lang_menu_open = false;
                self.set_language_pref(pref);
            }
        }

        if self.tab_menu_open {
            let pos = self.tab_menu_pos;
            let mut action: Option<&'static str> = None;
            let shown = Area::new(Id::new("tab_menu_area"))
                .fixed_pos(pos)
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    Self::menu_frame(theme).show(ui, |ui| {
                        ui.set_width(188.0);
                        for (index, (icon, label, key)) in [
                            (
                                Icon::FilePlus,
                                self.t("新建 Markdown", "New Markdown"),
                                "new",
                            ),
                            (
                                Icon::FolderOpen,
                                format!("{}…", self.t("打开文件", "Open file")),
                                "open",
                            ),
                            (
                                Icon::Close,
                                self.t("关闭当前页签", "Close current tab"),
                                "close",
                            ),
                        ]
                        .iter()
                        .enumerate()
                        {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(188.0, 30.0), Sense::hover());
                            let resp = menu_item(
                                ui,
                                ui.painter(),
                                theme,
                                rect,
                                Some(*icon),
                                label,
                                ("tabmenu", index),
                            );
                            if resp.clicked() {
                                action = Some(*key);
                            }
                            if index == 1 {
                                // separator after the two creation items happens below
                            }
                        }
                    });
                });
            if tab_was_open && pressed_outside(ctx, shown.response.rect) {
                self.tab_menu_open = false;
            }
            if let Some(action) = action {
                self.tab_menu_open = false;
                match action {
                    "new" => self.new_tab(),
                    "open" => self.open_files(),
                    _ => {
                        let id = self.tabs[self.active].id;
                        self.confirm_close_tab(id);
                    }
                }
            }
        }

        if self.paste_menu_open {
            let pos = self.paste_menu_pos;
            let mut chosen: Option<PasteMode> = None;
            let shown = Area::new(Id::new("paste_menu_area"))
                .fixed_pos(pos)
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    Self::menu_frame(theme).show(ui, |ui| {
                        ui.set_width(160.0);
                        for (index, (mode, label)) in [
                            (PasteMode::Rich, self.t("保留格式", "Keep formatting")),
                            (PasteMode::Plain, self.t("纯文本", "Plain text")),
                            (PasteMode::Markdown, "Markdown".to_string()),
                            (PasteMode::Image, self.t("图片", "Image")),
                        ]
                        .iter()
                        .enumerate()
                        {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(160.0, 28.0), Sense::hover());
                            let resp =
                                ui.interact(rect, Id::new(("pasteitem", index)), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, 4.0, theme.hover);
                            }
                            paint_text(
                                ui.painter(),
                                pos2(rect.left() + 8.0, rect.center().y - 7.0),
                                label,
                                12.0,
                                theme.text,
                                false,
                            );
                            if self.paste_mode == *mode {
                                paint_icon(
                                    ui.painter(),
                                    pos2(rect.right() - 14.0, rect.center().y),
                                    11.0,
                                    Icon::Check,
                                    theme.accent,
                                    0.85,
                                );
                            }
                            if resp.clicked() {
                                chosen = Some(*mode);
                            }
                        }
                    });
                });
            if paste_was_open && pressed_outside(ctx, shown.response.rect) {
                self.paste_menu_open = false;
            }
            if let Some(mode) = chosen {
                self.paste_mode = mode;
                self.paste_menu_open = false;
            }
        }

        if self.insert_menu_open {
            let pos = self.insert_menu_pos;
            let shown = Area::new(Id::new("insert_table_area"))
                .fixed_pos(pos)
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    Self::menu_frame(theme).show(ui, |ui| {
                        ui.set_width(286.0);
                        ui.label(
                            egui::RichText::new(self.t("插入表格", "Insert table"))
                                .size(14.0)
                                .strong()
                                .color(theme.text),
                        );
                        ui.label(
                            egui::RichText::new(self.t(
                                "拖动选择行列，单击即可插入",
                                "Drag to choose rows and columns, then click",
                            ))
                            .size(10.5)
                            .color(theme.muted),
                        );
                        ui.add_space(6.0);
                        let cell = 22.0;
                        let gap = 2.0;
                        let mut clicked_grid = false;
                        for row in 0..8 {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = vec2(gap, gap);
                                for col in 0..10 {
                                    let (rect, resp) =
                                        ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                                    let active = row < self.insert_rows && col < self.insert_cols;
                                    ui.painter().rect_filled(
                                        rect,
                                        2.0,
                                        if active {
                                            theme.accent_weak
                                        } else {
                                            theme.paper
                                        },
                                    );
                                    ui.painter().rect_stroke(
                                        rect,
                                        2.0,
                                        Stroke::new(1.0, theme.border),
                                    );
                                    if resp.hovered() {
                                        self.insert_rows = row + 1;
                                        self.insert_cols = col + 1;
                                    }
                                    if resp.clicked() {
                                        self.insert_rows = row + 1;
                                        self.insert_cols = col + 1;
                                        clicked_grid = true;
                                    }
                                }
                            });
                            ui.add_space(gap);
                        }
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "{} × {} {}",
                                self.insert_rows,
                                self.insert_cols,
                                self.t("表格", "table")
                            ))
                            .size(11.5)
                            .color(theme.accent),
                        );
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(self.t("自定义", "Custom"))
                                    .size(11.0)
                                    .color(theme.muted),
                            );
                            ui.label(
                                egui::RichText::new(self.t("行", "Rows"))
                                    .size(11.0)
                                    .color(theme.muted),
                            );
                            ui.add(egui::DragValue::new(&mut self.insert_rows).range(1..=50));
                            ui.label(
                                egui::RichText::new(self.t("列", "Cols"))
                                    .size(11.0)
                                    .color(theme.muted),
                            );
                            ui.add(egui::DragValue::new(&mut self.insert_cols).range(1..=50));
                        });
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(self.t("样式", "Style"))
                                .size(11.0)
                                .color(theme.muted),
                        );
                        ui.horizontal(|ui| {
                            for (style, zh, en) in [
                                (TableStyle::Grid, "网格", "Grid"),
                                (TableStyle::ThreeLine, "三线", "Three-line"),
                                (TableStyle::Striped, "斑马", "Striped"),
                                (TableStyle::Compact, "紧凑", "Compact"),
                            ] {
                                let selected = self.insert_style == style;
                                if ui.selectable_label(selected, self.t(zh, en)).clicked() {
                                    self.insert_style = style;
                                }
                            }
                        });
                        ui.add_space(8.0);
                        let button = egui::Button::new(
                            egui::RichText::new(format!(
                                "{} {} × {}",
                                self.t("插入", "Insert"),
                                self.insert_rows,
                                self.insert_cols
                            ))
                            .size(12.5)
                            .color(Color32::WHITE),
                        )
                        .fill(theme.accent)
                        .min_size(vec2(270.0, 34.0));
                        if ui.add(button).clicked() || clicked_grid {
                            let source = make_table_source(
                                self.insert_rows.max(1),
                                self.insert_cols.max(1),
                                self.insert_style,
                            );
                            self.insert_markdown(&source);
                            self.insert_menu_open = false;
                        }
                    });
                });
            if insert_was_open && pressed_outside(ctx, shown.response.rect) {
                self.insert_menu_open = false;
            }
        }

        if let Some(pos) = self.ribbon_menu_pos {
            let mut close = false;
            let shown = Area::new(Id::new("ribbon_menu_area"))
                .fixed_pos(pos)
                .order(Order::Foreground)
                .show(ctx, |ui| {
                    Frame::none()
                        .fill(theme.panel)
                        .stroke(Stroke::new(1.0, theme.border))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::same(7.0))
                        .shadow(egui::epaint::Shadow {
                            offset: vec2(0.0, 12.0),
                            blur: 32.0,
                            spread: 0.0,
                            color: Color32::from_black_alpha(61),
                        })
                        .show(ui, |ui| {
                        ui.set_width(236.0);
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        let items: &[(bool, String, &'static str)] = &[
                            (!self.ribbon_collapsed, self.t("显示功能区", "Show ribbon"), "toggle_ribbon"),
                            (self.ribbon_options.show_labels, self.t("显示功能区按钮名", "Show command labels"), "labels"),
                            (self.ribbon_options.show_group_labels, self.t("显示功能分组名", "Show group labels"), "grouplabels"),
                            (self.ribbon_options.center, self.t("功能区按钮居中", "Center ribbon commands"), "center"),
                            (self.ribbon_options.auto_hide, self.t("功能区自动折叠", "Auto-hide ribbon"), "autohide"),
                            (self.ribbon_options.pinned, self.t("锁定显示不自动折叠", "Keep ribbon visible (no auto-hide)"), "pinned"),
                        ];
                        for (index, (checked, label, key)) in items.iter().enumerate() {
                            let (rect, _) = ui.allocate_exact_size(vec2(236.0, 29.0), Sense::hover());
                            let resp = ui.interact(rect, Id::new(("ribbonmenu", index)), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, 4.0, theme.hover);
                            }
                            if *checked {
                                paint_icon(ui.painter(), pos2(rect.left() + 14.0, rect.center().y), 11.0, Icon::Check, theme.accent, 0.85);
                            }
                            ui.painter().text(
                                pos2(rect.left() + 27.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                label,
                                ui_light_font(12.0),
                                theme.text,
                            );
                            if resp.clicked() {
                                match *key {
                                    "toggle_ribbon" => self.ribbon_collapsed = !self.ribbon_collapsed,
                                    "labels" => self.ribbon_options.show_labels = !self.ribbon_options.show_labels,
                                    "grouplabels" => self.ribbon_options.show_group_labels = !self.ribbon_options.show_group_labels,
                                    "center" => self.ribbon_options.center = !self.ribbon_options.center,
                                    "autohide" => {
                                        self.ribbon_options.auto_hide = !self.ribbon_options.auto_hide;
                                        if self.ribbon_options.auto_hide { self.ribbon_options.pinned = false; }
                                    }
                                    "pinned" => {
                                        self.ribbon_options.pinned = !self.ribbon_options.pinned;
                                        if self.ribbon_options.pinned { self.ribbon_options.auto_hide = false; }
                                    }
                                    _ => {}
                                }
                                close = true;
                            }
                        }
                        let (sep, _) = ui.allocate_exact_size(vec2(236.0, 13.0), Sense::hover());
                        ui.painter().line_segment(
                            [pos2(sep.left() + 3.0, sep.center().y), pos2(sep.right() - 3.0, sep.center().y)],
                            Stroke::new(1.0, theme.border),
                        );
                        let chip_row = |ui: &mut Ui, heading: &str, labels: &[String], active: usize, tag: &'static str| -> Option<usize> {
                            let (hrect, _) = ui.allocate_exact_size(vec2(236.0, 23.0), Sense::hover());
                            ui.painter().text(
                                pos2(hrect.left() + 7.0, hrect.top() + 10.5),
                                Align2::LEFT_CENTER,
                                heading,
                                ui_light_font(10.5),
                                theme.muted,
                            );
                            let (row, _) = ui.allocate_exact_size(vec2(236.0, 31.0), Sense::hover());
                            let cw = (228.0 - 8.0) / 3.0;
                            let mut picked = None;
                            for (index, label) in labels.iter().enumerate() {
                                let rect = Rect::from_min_size(
                                    pos2(row.left() + 4.0 + index as f32 * (cw + 4.0), row.top()),
                                    vec2(cw, 26.0),
                                );
                                let resp = ui.interact(rect, Id::new((tag, index)), Sense::click());
                                let on = index == active;
                                ui.painter().rect_filled(rect, 4.0, if on { theme.accent_weak } else { theme.paper });
                                ui.painter().rect_stroke(
                                    rect,
                                    4.0,
                                    Stroke::new(1.0, if on { theme.accent } else { theme.border }),
                                );
                                ui.painter().text(
                                    rect.center(),
                                    Align2::CENTER_CENTER,
                                    label,
                                    ui_light_font(11.0),
                                    if on { theme.accent } else { theme.text },
                                );
                                if resp.clicked() {
                                    picked = Some(index);
                                }
                            }
                            picked
                        };
                        let layout_labels = [
                            self.t("标准", "Standard"),
                            self.t("紧凑", "Compact"),
                            self.t("两行", "Two-row"),
                        ];
                        let layout_active = if self.ribbon_options.compact {
                            1
                        } else if self.ribbon_options.two_row {
                            2
                        } else {
                            0
                        };
                        if let Some(pick) = chip_row(ui, &self.t("布局方案", "Layout"), &layout_labels, layout_active, "layoutchip") {
                            self.ribbon_options.compact = pick == 1;
                            self.ribbon_options.two_row = pick == 2;
                        }
                        let order_labels = [
                            self.t("默认", "Default"),
                            self.t("编辑优先", "Edit first"),
                            self.t("样式优先", "Styles first"),
                        ];
                        if let Some(pick) = chip_row(ui, &self.t("分组顺序", "Group order"), &order_labels, self.ribbon_options.order, "orderchip") {
                            self.ribbon_options.order = pick;
                        }
                        let (note, _) = ui.allocate_exact_size(vec2(236.0, 22.0), Sense::hover());
                        ui.painter().text(
                            pos2(note.left() + 7.0, note.top() + 4.0),
                            Align2::LEFT_TOP,
                            self.t("右键功能区可再次打开设置会自动保存", "Right-click the ribbon to reopen this menu. Settings are saved automatically."),
                            ui_light_font(10.0),
                            theme.muted,
                        );
                    });
                });
            if close || (ribbon_was_open && pressed_outside(ctx, shown.response.rect)) {
                self.ribbon_menu_pos = None;
            }
        }
    }

    fn draw_dialog(&mut self, ctx: &egui::Context, theme: &Theme) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        Self::paint_modal_mask(ctx);
        let mut submit = false;
        let mut cancel = false;
        let mut export_choice: Option<&'static str> = None;
        let title = match dialog.kind {
            DialogKind::Link => self.t("插入链接", "Insert link"),
            DialogKind::Image => self.t("插入图片", "Insert image"),
            DialogKind::Mermaid => self.t("插入 Mermaid 图", "Insert Mermaid diagram"),
            DialogKind::Math => self.t("插入公式", "Insert formula"),
            DialogKind::Export => self.t("导出文档", "Export document"),
            DialogKind::Block => self.t("编辑块", "Edit block"),
            DialogKind::Cell => self.t("编辑单元格", "Edit cell"),
        };
        let width = if dialog.kind == DialogKind::Export {
            520.0
        } else if dialog.kind == DialogKind::Mermaid
            || dialog.kind == DialogKind::Math
            || dialog.kind == DialogKind::Block
        {
            470.0
        } else {
            430.0
        };
        egui::Window::new("doclite-dialog")
            .id(Id::new(("dialog", title.as_str())))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(Frame::none().fill(theme.panel).stroke(Stroke::new(1.0, theme.border)).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::same(20.0)))
            .show(ctx, |ui| {
                ui.set_width(width - 40.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&title).size(16.0).strong().color(theme.text));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(egui::RichText::new("×").size(16.0)).frame(false)).clicked() {
                            cancel = true;
                        }
                    });
                });
                ui.add_space(8.0);
                match dialog.kind {
                    DialogKind::Link => {
                        ui.label(egui::RichText::new(self.t("链接地址", "Link address")).size(11.5).color(theme.muted));
                        ui.add(TextEdit::singleline(&mut dialog.link_url).desired_width(f32::INFINITY));
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(self.t("将插入为 [链接文字](地址)", "Inserts as [link text](address)")).size(10.5).color(theme.muted));
                    }
                    DialogKind::Image => {
                        ui.label(egui::RichText::new(self.t("图片地址", "Image address")).size(11.5).color(theme.muted));
                        ui.add(TextEdit::singleline(&mut dialog.image_url).desired_width(f32::INFINITY).hint_text(self.t("https://… 或本地相对路径", "https://… or a local relative path")));
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(self.t("替代文字", "Alt text")).size(11.5).color(theme.muted));
                        ui.add(TextEdit::singleline(&mut dialog.image_alt).desired_width(f32::INFINITY));
                    }
                    DialogKind::Mermaid => {
                        ui.label(egui::RichText::new(self.t("Mermaid 源码", "Mermaid source")).size(11.5).color(theme.muted));
                        ui.add(TextEdit::multiline(&mut dialog.mermaid).desired_width(f32::INFINITY).desired_rows(9).font(FontId::monospace(12.0)));
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(self.t("支持流程图、时序图、甘特图等 Mermaid 语法；插入后可在渲染模式直接看到图形。", "Supports flowcharts, sequence diagrams, Gantt charts and more. After inserting, the diagram appears directly in Render mode.")).size(10.5).color(theme.muted));
                    }
                    DialogKind::Math => {
                        ui.label(egui::RichText::new(self.t("LaTeX 公式", "LaTeX formula")).size(11.5).color(theme.muted));
                        ui.add(TextEdit::multiline(&mut dialog.math).desired_width(f32::INFINITY).desired_rows(4).font(FontId::monospace(12.0)));
                        ui.checkbox(&mut dialog.math_display, self.t("作为独立公式块（否则插入行内公式）", "Insert as a display formula block (otherwise inline)"));
                        ui.label(egui::RichText::new(self.t("示例：E = mc^2、\\frac{a}{b}、\\sum_{i=1}^{n} i。", "Example: E = mc^2, \\frac{a}{b}, \\sum_{i=1}^{n} i.")).size(10.5).color(theme.muted));
                    }
                    DialogKind::Block => {
                        ui.label(egui::RichText::new(self.t("直接编辑此块的 Markdown 原文，应用后重新渲染。", "Edit this block's Markdown source; it re-renders when applied.")).size(10.5).color(theme.muted));
                        ui.add(TextEdit::multiline(&mut dialog.text).desired_width(f32::INFINITY).desired_rows(8).font(FontId::monospace(13.0)));
                    }
                    DialogKind::Cell => {
                        ui.label(egui::RichText::new(self.t("单元格内容（Markdown 行内语法有效）", "Cell content (inline Markdown works)")).size(10.5).color(theme.muted));
                        ui.add(TextEdit::multiline(&mut dialog.text).desired_width(f32::INFINITY).desired_rows(3));
                    }
                    DialogKind::Export => {
                        let formats: &[(&str, &str, &str, &str)] = &[
                            ("docx", "Word 文档（.docx）", "Word document (.docx)", "保留标题、列表、表格与基础样式"),
                            ("doc", "Word 97-2003（.doc）", "Word 97-2003 (.doc)", "RTF 兼容格式，Word / WPS 可直接打开"),
                            ("wps", "WPS 文档（.wps）", "WPS document (.wps)", "RTF 兼容格式，WPS Writer 可直接打开"),
                            ("pdf", "PDF（.pdf）", "PDF (.pdf)", "A4 版式，保留当前排版与图形"),
                            ("html", "HTML 网页（.html）", "HTML page (.html)", "独立网页，保留标题、表格、链接与样式"),
                            ("txt", "纯文本（.txt）", "Plain text (.txt)", "去掉 Markdown 标记后的正文"),
                        ];
                        for (fmt, zh, en, sub) in formats {
                            let label = self.t(zh, en);
                            let subtitle = match *fmt {
                                "docx" => self.t("保留标题、列表、表格与基础样式", "Keeps headings, lists, tables and basic styling"),
                                "doc" | "wps" => self.t("RTF 兼容格式，Word / WPS 可直接打开", "RTF-compatible format; opens directly in Word / WPS"),
                                "pdf" => self.t("A4 版式，保留当前排版与图形", "A4 layout; keeps the current layout and graphics"),
                                "html" => self.t("独立网页，保留标题、表格、链接与样式", "Standalone page; keeps headings, tables, links and styling"),
                                _ => self.t("去掉 Markdown 标记后的正文", "Body text with Markdown markup removed"),
                            };
                            let (rect, _) = ui.allocate_exact_size(vec2(width - 40.0, 54.0), Sense::hover());
                            let resp = ui.interact(rect, Id::new(("exportrow", *fmt)), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, 6.0, theme.hover);
                            }
                            ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, theme.border));
                            paint_text(ui.painter(), pos2(rect.left() + 12.0, rect.top() + 10.0), &label, 12.5, theme.text, true);
                            paint_text(ui.painter(), pos2(rect.left() + 12.0, rect.top() + 30.0), &subtitle, 10.5, theme.muted, false);
                            if resp.clicked() {
                                export_choice = Some(match *fmt {
                                    "docx" => "docx",
                                    "doc" => "doc",
                                    "wps" => "wps",
                                    "pdf" => "pdf",
                                    "html" => "html",
                                    _ => "txt",
                                });
                            }
                        }
                    }
                }
                if dialog.kind != DialogKind::Export {
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        let primary = egui::Button::new(egui::RichText::new(self.t("插入", "Insert")).color(Color32::WHITE))
                            .fill(theme.accent)
                            .min_size(vec2(76.0, 30.0));
                        if ui.add(primary).clicked() {
                            submit = true;
                        }
                        if ui.add(egui::Button::new(self.t("取消", "Cancel")).min_size(vec2(70.0, 30.0))).clicked() {
                            cancel = true;
                        }
                    });
                } else {
                    ui.add_space(8.0);
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(self.t("取消", "Cancel")).min_size(vec2(70.0, 30.0))).clicked() {
                            cancel = true;
                        }
                    });
                }
            });
        if let Some(fmt) = export_choice {
            self.export_document(fmt);
            self.dialog = None;
            return;
        }
        if submit {
            self.apply_insert_dialog(dialog);
        } else if cancel {
            self.dialog = None;
        } else {
            self.dialog = Some(dialog);
        }
    }

    fn apply_insert_dialog(&mut self, dialog: DialogState) {
        match dialog.kind {
            DialogKind::Link => {
                let url = dialog.link_url.trim().to_string();
                let valid = url.starts_with("http://")
                    || url.starts_with("https://")
                    || url.starts_with("mailto:")
                    || url.starts_with('/')
                    || url.starts_with("./")
                    || url.starts_with("../")
                    || url.starts_with('#');
                if !valid || url == "https://" {
                    self.alert = Some(AlertState {
                        title: self.t("链接地址无效", "Invalid link"),
                        message: self.t(
                            "请使用 http、https 或 mailto 开头的地址。",
                            "Use an http://, https:// or mailto: address.",
                        ),
                        confirm: None,
                    });
                    return;
                }
                self.insert_markdown(&format!("[{}]({})", self.t("链接文字", "link text"), url));
            }
            DialogKind::Image => {
                let url = dialog.image_url.trim().to_string();
                if url.is_empty() {
                    self.alert = Some(AlertState {
                        title: self.t("图片地址无效", "Invalid image"),
                        message: self.t(
                            "请填写 http(s) 地址、data:image 或本地相对路径。",
                            "Use an http(s) address, data:image or a local relative path.",
                        ),
                        confirm: None,
                    });
                    return;
                }
                let alt = if dialog.image_alt.is_empty() {
                    self.t("图片", "Image")
                } else {
                    dialog.image_alt
                };
                self.insert_markdown(&format!("![{}]({})", alt, url));
            }
            DialogKind::Mermaid => {
                if dialog.mermaid.trim().is_empty() {
                    self.alert = Some(AlertState {
                        title: self.t("请输入 Mermaid 源码", "Enter Mermaid source"),
                        message: self
                            .t("Mermaid 源码不能为空。", "Mermaid source cannot be empty."),
                        confirm: None,
                    });
                    return;
                }
                self.insert_markdown(&format!("~~~mermaid\n{}\n~~~", dialog.mermaid.trim_end()));
            }
            DialogKind::Math => {
                if dialog.math.trim().is_empty() {
                    self.alert = Some(AlertState {
                        title: self.t("请输入 LaTeX 公式", "Enter LaTeX formula"),
                        message: self.t("LaTeX 公式不能为空。", "LaTeX formula cannot be empty."),
                        confirm: None,
                    });
                    return;
                }
                if dialog.math_display {
                    self.insert_markdown(&format!("$$\n{}\n$$", dialog.math.trim()));
                } else {
                    self.insert_markdown(&format!("${}$", dialog.math.trim()));
                }
            }
            DialogKind::Block => {
                self.replace_block_source(dialog.block, &dialog.text);
                self.dialog = None;
            }
            DialogKind::Cell => {
                if let Some((block, row, col)) = dialog.cell {
                    self.apply_table_cell(block, row, col, &dialog.text);
                }
                self.dialog = None;
            }
            DialogKind::Export => {}
        }
    }
}

fn find_icon_button(
    ui: &mut Ui,
    theme: &Theme,
    icon: Icon,
    id: &'static str,
    enabled: bool,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    let resp = ui.interact(rect, Id::new(("findbtn", id)), Sense::click());
    if resp.hovered() && enabled {
        ui.painter().rect_filled(rect, 4.0, theme.hover);
    }
    paint_icon(
        ui.painter(),
        rect.center(),
        13.0,
        icon,
        if enabled {
            theme.text
        } else {
            theme.muted.gamma_multiply(0.5)
        },
        1.6,
    );
    if !enabled {
        return ui.interact(
            Rect::NOTHING,
            Id::new(("findbtn_disabled", id)),
            Sense::hover(),
        );
    }
    resp
}

impl App {
    fn current_find_text(&self) -> String {
        if self.find.target_render {
            document_plain(&self.tabs[self.active].doc)
        } else {
            self.tabs[self.active].text.clone()
        }
    }

    fn draw_findbar(&mut self, ctx: &egui::Context, theme: &Theme) {
        if !self.find.open {
            return;
        }
        let screen = ctx.screen_rect();
        let width = 540.0_f32.min(screen.width() - 40.0);
        let pos = pos2(
            screen.right() - width - 22.0,
            TITLEBAR_H + RIBBON_TABS_H + RIBBON_PANEL_H + 10.0,
        );
        let text = self.current_find_text();
        let matches =
            markdown::find_matches(&text, &self.find.query, self.find.case, self.find.whole);
        let count = matches.len();
        if count > 0 {
            self.find.index = self.find.index.min(count - 1);
        } else {
            self.find.index = 0;
        }
        let replacement_enabled = !self.find.target_render;
        let mut navigate: i32 = 0;
        let mut replace_current = false;
        let mut replace_all = false;
        let mut close = false;
        Area::new(Id::new("findbar_area"))
            .fixed_pos(pos)
            .order(Order::Foreground)
            .show(ctx, |ui| {
                Frame::none()
                    .fill(theme.panel)
                    .stroke(Stroke::new(1.0, theme.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(10.0))
                    .shadow(egui::epaint::Shadow {
                        offset: vec2(0.0, 10.0),
                        blur: 28.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(40),
                    })
                    .show(ui, |ui| {
                        ui.set_width(width - 20.0);
                        ui.horizontal(|ui| {
                            let _ = find_icon_button(ui, theme, Icon::Search, "findsearch", false);
                            let query_hint = self.t("查找内容", "Find text");
                            ui.add(
                                TextEdit::singleline(&mut self.find.query)
                                    .hint_text(query_hint)
                                    .desired_width(230.0),
                            );
                            let count_text = if count == 0 {
                                "0/0".to_string()
                            } else {
                                format!("{}/{}", self.find.index + 1, count)
                            };
                            ui.label(
                                egui::RichText::new(count_text)
                                    .size(11.0)
                                    .color(theme.muted),
                            );
                            if find_icon_button(ui, theme, Icon::ChevronUp, "findprev", count > 0)
                                .clicked()
                            {
                                navigate = -1;
                            }
                            if find_icon_button(ui, theme, Icon::ChevronDown, "findnext", count > 0)
                                .clicked()
                            {
                                navigate = 1;
                            }
                            if ui
                                .selectable_label(self.find.case, "Aa")
                                .on_hover_text(self.t("区分大小写", "Match case"))
                                .clicked()
                            {
                                self.find.case = !self.find.case;
                            }
                            if ui
                                .selectable_label(self.find.whole, self.t("全词", "Whole word"))
                                .clicked()
                            {
                                self.find.whole = !self.find.whole;
                            }
                            let target_label = if self.view == ViewMode::Compare {
                                if self.find.target_render {
                                    self.t("对照渲染", "Compare preview")
                                } else {
                                    self.t("源码", "Source")
                                }
                            } else if self.find.target_render {
                                self.t("渲染", "Render")
                            } else {
                                self.t("源码", "Source")
                            };
                            if ui.small_button(target_label).clicked() {
                                self.find.target_render = !self.find.target_render;
                            }
                            if find_icon_button(ui, theme, Icon::Replace, "findtoggle", true)
                                .on_hover_text(self.t("替换", "Replace"))
                                .clicked()
                            {
                                self.find.replace_open = !self.find.replace_open;
                            }
                            if find_icon_button(ui, theme, Icon::Close, "findclose", true)
                                .on_hover_text(self.t("关闭查找", "Close find"))
                                .clicked()
                            {
                                close = true;
                            }
                        });
                        if self.find.replace_open {
                            ui.add_space(5.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(self.t("替换为", "Replace with"))
                                        .size(11.0)
                                        .color(theme.muted),
                                );
                                let replacement_hint = if replacement_enabled {
                                    self.t("替换内容", "Replacement text")
                                } else {
                                    self.t("当前预览只读不能替换", "This preview is read-only")
                                };
                                ui.add(
                                    TextEdit::singleline(&mut self.find.replacement)
                                        .hint_text(replacement_hint)
                                        .desired_width(250.0),
                                );
                                if ui
                                    .add_enabled(
                                        replacement_enabled && count > 0,
                                        egui::Button::new(self.t("替换", "Replace")),
                                    )
                                    .clicked()
                                {
                                    replace_current = true;
                                }
                                if ui
                                    .add_enabled(
                                        replacement_enabled && count > 0,
                                        egui::Button::new(self.t("全部替换", "Replace all")),
                                    )
                                    .clicked()
                                {
                                    replace_all = true;
                                }
                                if !replacement_enabled {
                                    ui.label(
                                        egui::RichText::new(
                                            self.t("预览只读", "Preview is read-only"),
                                        )
                                        .size(10.0)
                                        .color(theme.muted),
                                    );
                                }
                            });
                        }
                    });
            });
        if close {
            self.find.open = false;
        }
        if navigate != 0 && count > 0 {
            let current = self.find.index as i32 + navigate;
            let wrapped = ((current % count as i32) + count as i32) % count as i32;
            self.find.index = wrapped as usize;
            if !self.find.target_render {
                let position = matches[self.find.index];
                let line = text[..position.min(text.len())]
                    .chars()
                    .filter(|c| *c == '\n')
                    .count();
                let line_height = 13.0 * self.zooms.source / 100.0 * 1.65;
                self.scroll_source.y = ((line as f32 * line_height) - 90.0).max(0.0);
            }
        }
        if replace_current && replacement_enabled && count > 0 {
            let pos = matches[self.find.index];
            let mut source = self.tabs[self.active].text.clone();
            let needle_len = self.find.query.len();
            if pos + needle_len <= source.len() {
                let before = source.clone();
                source.replace_range(pos..pos + needle_len, &self.find.replacement);
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.undo.push(before);
                    tab.redo.clear();
                    tab.text = source;
                }
            }
        }
        if replace_all && replacement_enabled && !self.find.query.is_empty() {
            let before = self.tabs[self.active].text.clone();
            let mut source = before.clone();
            let mut offset = 0usize;
            loop {
                let remaining = &source[offset..];
                let found = if self.find.case {
                    remaining.find(&self.find.query)
                } else {
                    remaining
                        .to_lowercase()
                        .find(&self.find.query.to_lowercase())
                };
                let Some(rel) = found else {
                    break;
                };
                let abs = offset + rel;
                let ok = !self.find.whole || {
                    let before_ch = source[..abs].chars().last();
                    let after_ch = source[abs + self.find.query.len()..].chars().next();
                    !before_ch.map(|c| c.is_alphanumeric()).unwrap_or(false)
                        && !after_ch.map(|c| c.is_alphanumeric()).unwrap_or(false)
                };
                if ok {
                    source.replace_range(abs..abs + self.find.query.len(), &self.find.replacement);
                    offset = abs + self.find.replacement.len();
                } else {
                    offset = abs + self.find.query.len().max(1);
                }
                if offset > source.len() {
                    break;
                }
            }
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.undo.push(before);
                tab.redo.clear();
                tab.text = source;
            }
        }
    }

    fn apply_syntax(&mut self) {
        let Some(syntax) = &self.syntax else {
            return;
        };
        let block = syntax.block;
        let kind = syntax.kind;
        let value = syntax.value.clone();
        let display = self.tabs[self.active]
            .doc
            .blocks
            .get(block)
            .map(|b| matches!(&b.kind, BlockKind::Math { display, .. } if *display))
            .unwrap_or(false);
        let source = match kind {
            SyntaxKind::Mermaid => format!("~~~mermaid\n{}\n~~~", value.trim_end()),
            // An emptied table would stop being a table at all, so a blank
            // box leaves the document untouched until something is typed.
            SyntaxKind::Table => {
                if value.trim().is_empty() {
                    return;
                }
                value.trim_end().to_string()
            }
            SyntaxKind::Math => {
                if display {
                    format!("$$\n{}\n$$", value)
                } else {
                    format!("${}$", value)
                }
            }
        };
        self.replace_block_source(block, &source);
    }

    fn draw_syntax_editor(&mut self, ctx: &egui::Context, theme: &Theme) {
        // Closing rule for this floating panel: a press anywhere outside closes
        // it. The frame it opens on is exempt, since the click on the formula is
        // still the current click.
        let was_open = self
            .popup_prev_open
            .insert("syntax", self.syntax.is_some())
            .unwrap_or(false);
        let Some(syntax) = self.syntax.as_ref() else {
            return;
        };
        let mut close = false;
        let mut value = syntax.value.clone();
        let kind = syntax.kind;
        let request_code_focus = syntax.focus_code;
        let is_mermaid = kind == SyntaxKind::Mermaid;
        let is_table = kind == SyntaxKind::Table;
        let anchor = syntax.anchor;
        let screen = ctx.screen_rect();
        let default_size = vec2(
            360.0_f32.min(screen.width() - 40.0),
            330.0_f32.min(screen.height() - 90.0),
        );
        // Open right beside the formula instead of at the far corner of the
        // window; only when the formula sits hard against the edge does the
        // popup slide back inside the screen.
        let default_pos = match anchor {
            Some(rect) => {
                let right_x = rect.right() + 14.0;
                let below_y = rect.bottom() + 10.0;
                let fits_right = right_x + default_size.x <= screen.right() - 12.0;
                let fits_below = below_y + default_size.y <= screen.bottom() - 12.0;
                if fits_right {
                    // Beside it, keeping the top edge lined up.
                    let y = rect
                        .top()
                        .min(screen.bottom() - default_size.y - 12.0)
                        .max(TITLEBAR_H + 8.0);
                    pos2(right_x, y)
                } else if is_table && fits_below {
                    // A table is as wide as the page: drop the box under it,
                    // left-aligned, rather than covering the last columns.
                    let x = rect
                        .left()
                        .min(screen.right() - default_size.x - 12.0)
                        .max(screen.left() + 12.0);
                    pos2(x, below_y)
                } else {
                    // Hard against the edge: slide back inside the window.
                    let x = right_x
                        .min(screen.right() - default_size.x - 12.0)
                        .max(screen.left() + 12.0);
                    let y = rect
                        .top()
                        .min(screen.bottom() - default_size.y - 12.0)
                        .max(TITLEBAR_H + 8.0);
                    pos2(x, y)
                }
            }
            None => pos2(
                screen.right() - default_size.x - 18.0,
                TITLEBAR_H + RIBBON_TABS_H + RIBBON_PANEL_H + 16.0,
            ),
        };
        let mut size = syntax.size;
        let mut changed = false;
        // A floating panel: the header drags it, the corner grip resizes it.
        let shown = Area::new(Id::new("syntax_editor_area"))
            .default_pos(default_pos)
            .movable(true)
            .constrain(true)
            .order(Order::Foreground)
            .show(ctx, |ui| {
                let inner_w = (size.x - 24.0).max(160.0);
                let body = (size.y - 98.0).max(96.0);
                let panel = Frame::none()
                    .fill(theme.panel)
                    .stroke(Stroke::new(1.0, theme.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(12.0))
                    .shadow(egui::epaint::Shadow { offset: vec2(0.0, 12.0), blur: 30.0, spread: 0.0, color: Color32::from_black_alpha(48) })
                    .show(ui, |ui| {
                        ui.set_width(inner_w);
                        ui.set_height(size.y - 24.0);
                        ui.horizontal(|ui| {
                            let title = match kind {
                                SyntaxKind::Mermaid => self.t("Mermaid 编辑", "Mermaid editor"),
                                SyntaxKind::Table => self.t("表格代码", "Table code"),
                                SyntaxKind::Math => self.t("公式编辑", "Formula editor"),
                            };
                            ui.label(egui::RichText::new(title).size(13.5).strong().color(theme.text));
                            ui.label(egui::RichText::new(match kind {
                                SyntaxKind::Mermaid => "Mermaid",
                                SyntaxKind::Table => "Markdown",
                                SyntaxKind::Math => "LaTeX",
                            }).size(10.5).color(theme.muted));
                            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add(egui::Button::new("×").frame(false)).clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        // Code only: the formula itself is rendered on the paper,
                        // so the panel stays a plain code box that grows when it
                        // is resized by its corner grip.
                        egui::ScrollArea::vertical()
                            .id_salt("syntax_code_scroll")
                            .max_height(body)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let code_id = Id::new("syntax_code_edit");
                                if request_code_focus {
                                    ui.memory_mut(|memory| memory.request_focus(code_id));
                                }
                                if ui.add(
                                    TextEdit::multiline(&mut value)
                                        .id(code_id)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(14)
                                        .font(FontId::monospace(12.5)),
                                ).changed() {
                                    changed = true;
                                }
                            });
                        ui.add_space(4.0);
                        let note = match kind {
                            SyntaxKind::Mermaid => self.t("修改会实时更新正文中的图形", "Changes update the diagram in the document in real time."),
                            SyntaxKind::Table => self.t("修改会实时更新正文中的表格", "Changes update the table in the document in real time."),
                            SyntaxKind::Math => self.t("输入会实时更新正文中的公式", "Changes update the formula in the document in real time."),
                        };
                        ui.label(egui::RichText::new(note).size(9.5).color(theme.muted));
                    });
                // Corner grip: drag it to resize the panel.
                let rect = panel.response.rect;
                let grip = Rect::from_min_size(rect.max - vec2(15.0, 15.0), vec2(15.0, 15.0));
                let grip_response = ui.interact(grip, Id::new("syntax_editor_grip"), Sense::drag());
                if grip_response.hovered() || grip_response.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                }
                if grip_response.dragged() {
                    let delta = ui.ctx().input(|i| i.pointer.delta());
                    size = vec2(
                        (size.x + delta.x).clamp(300.0, screen.width() - 24.0),
                        (size.y + delta.y).clamp(220.0, screen.height() - 24.0),
                    );
                }
                let painter = ui.painter();
                for step in 0..3 {
                    let offset = 4.0 + step as f32 * 3.5;
                    painter.line_segment(
                        [
                            pos2(grip.right() - offset, grip.bottom() - 2.0),
                            pos2(grip.right() - 2.0, grip.bottom() - offset),
                        ],
                        Stroke::new(1.0, theme.muted),
                    );
                }
            });
        if let Some(state) = self.syntax.as_mut() {
            state.size = size;
            state.focus_code = false;
        }
        if changed {
            if let Some(syntax) = &mut self.syntax {
                syntax.value = value;
            }
            self.apply_syntax();
        }
        if close || (was_open && pressed_outside(ctx, shown.response.rect)) {
            self.syntax = None;
        }
    }

    fn draw_about(&mut self, ctx: &egui::Context, theme: &Theme) {
        if !self.about_open {
            return;
        }
        Self::paint_modal_mask(ctx);
        let mut close = false;
        egui::Window::new("about_dialog")
            .title_bar(false)
            .order(Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(Frame::none().fill(theme.panel).stroke(Stroke::new(1.0, theme.border)).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::same(24.0)))
            .show(ctx, |ui| {
                ui.set_width(430.0);
                ui.horizontal(|ui| {
                    let badge = Rect::from_min_size(ui.cursor().min, vec2(76.0, 76.0));
                    paint_badge(ui.painter(), badge, self.badge_texture(ctx).as_ref());
                    ui.add_space(92.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(self.t("小文 Doc Lite", "Doc Lite")).size(20.0).strong().color(theme.text));
                        ui.label(egui::RichText::new(self.t("轻量、专注、Word 风格的 Markdown 桌面编辑器", "A lightweight, focused, Word-style Markdown desktop editor")).size(12.5).color(theme.muted));
                    });
                });
                ui.add_space(16.0);
                let (rect, _) = ui.allocate_exact_size(vec2(430.0, 5.0), Sense::hover());
                let _ = rect;
                ui.separator();
                for (label, value) in [
                    (self.t("版本", "Version"), APP_VERSION.to_string()),
                    (self.t("作者", "Author"), self.t("王冠", "Wang Guan")),
                    (self.t("技术栈", "Built with"), APP_STACK.to_string()),
                    (self.t("许可", "License"), format!("{} {}", APP_LICENSE, self.t("许可协议", "license"))),
                    (
                        self.t("说明", "Description"),
                        self.t("以 Markdown 为原文，提供接近 Word 的浏览、排版、绘图与打印体验。", "Markdown stays the source, with a browsing, layout, diagramming and printing experience close to Word."),
                    ),
                ] {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(label).size(11.5).color(theme.muted).strong());
                        ui.add_space(18.0);
                        ui.add(egui::Label::new(egui::RichText::new(value).size(11.5).color(theme.text)).wrap());
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new(format!("© 2026 {} · {}", self.t("王冠", "Wang Guan"), self.t("保留作者署名权", "Author attribution reserved"))).size(10.5).color(theme.muted));
                ui.add_space(10.0);
                ui.allocate_ui_with_layout(
                    vec2(430.0, 34.0),
                    Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        let button = egui::Button::new(egui::RichText::new(self.t("知道了", "Got it")).color(Color32::WHITE)).fill(theme.accent).min_size(vec2(86.0, 30.0));
                        if ui.add(button).clicked() {
                            close = true;
                        }
                    },
                );
            });
        if close {
            self.about_open = false;
        }
    }

    fn draw_page_setup(&mut self, ctx: &egui::Context, theme: &Theme) {
        if !self.page_setup_open {
            return;
        }
        Self::paint_modal_mask(ctx);
        let mut apply = false;
        let mut cancel = false;
        let metrics = self.page_draft.metrics();
        egui::Window::new("page_setup_dialog")
            .title_bar(false)
            .order(Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(Frame::none().fill(theme.panel).stroke(Stroke::new(1.0, theme.border)).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::same(20.0)))
            .show(ctx, |ui| {
                ui.set_width(500.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(self.t("页面设置", "Page setup")).size(16.0).strong().color(theme.text));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new("×").frame(false)).clicked() { cancel = true; }
                    });
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let preview_w = 104.0;
                    let preview_h = preview_w * (metrics.height_mm / metrics.width_mm);
                    let (rect, _) = ui.allocate_exact_size(vec2(preview_w + 16.0, preview_h.max(120.0)), Sense::hover());
                    let page_rect = Rect::from_center_size(rect.center(), vec2(preview_w, preview_h.min(160.0)));
                    ui.painter().rect_filled(page_rect, 2.0, theme.paper);
                    ui.painter().rect_stroke(page_rect, 2.0, Stroke::new(1.0, theme.border));
                    let m = &self.page_draft;
                    let inner = Rect::from_min_max(
                        pos2(page_rect.left() + m.margin_left / metrics.width_mm * page_rect.width(), page_rect.top() + m.margin_top / metrics.height_mm * page_rect.height()),
                        pos2(page_rect.right() - m.margin_right / metrics.width_mm * page_rect.width(), page_rect.bottom() - m.margin_bottom / metrics.height_mm * page_rect.height()),
                    );
                    ui.painter().rect_stroke(inner, 0.0, Stroke::new(1.0, theme.accent.gamma_multiply(0.5)));
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(self.page_setup.label(self.lang)).size(13.0).strong().color(theme.text));
                        ui.label(egui::RichText::new(format!("{} {} × {} px (96 dpi)", self.t("版心", "Text area"), metrics.content_width_px.round(), metrics.content_height_px.round())).size(10.5).color(theme.muted));
                        ui.label(egui::RichText::new(self.t("分页与打印按这套页面设置计算", "Pagination and printing use these page settings.")).size(10.5).color(theme.muted));
                    });
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(self.t("纸张", "Paper")).size(11.0).color(theme.muted).strong());
                    ui.add_space(10.0);
                    for size in [SizeKey::A4, SizeKey::A5, SizeKey::Letter] {
                        let label = match size { SizeKey::A4 => "A4", SizeKey::A5 => "A5", SizeKey::Letter => "Letter" };
                        if ui.selectable_label(self.page_draft.size == size, label).clicked() {
                            self.page_draft.size = size;
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(self.t("方向", "Orientation")).size(11.0).color(theme.muted).strong());
                    ui.add_space(10.0);
                    if ui.selectable_label(!self.page_draft.landscape, self.t("纵向", "Portrait")).clicked() {
                        self.page_draft.landscape = false;
                    }
                    if ui.selectable_label(self.page_draft.landscape, self.t("横向", "Landscape")).clicked() {
                        self.page_draft.landscape = true;
                    }
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new(self.t("页边距 (mm)", "Margins (mm)")).size(11.0).color(theme.muted).strong());
                egui::Grid::new("margins_grid").num_columns(4).spacing(vec2(16.0, 6.0)).show(ui, |ui| {
                    ui.label(self.t("上", "Top"));
                    ui.add(egui::DragValue::new(&mut self.page_draft.margin_top).range(0.0..=60.0).speed(0.1).suffix(" mm"));
                    ui.label(self.t("下", "Bottom"));
                    ui.add(egui::DragValue::new(&mut self.page_draft.margin_bottom).range(0.0..=60.0).speed(0.1).suffix(" mm"));
                    ui.end_row();
                    ui.label(self.t("左", "Left"));
                    ui.add(egui::DragValue::new(&mut self.page_draft.margin_left).range(0.0..=60.0).speed(0.1).suffix(" mm"));
                    ui.label(self.t("右", "Right"));
                    ui.add(egui::DragValue::new(&mut self.page_draft.margin_right).range(0.0..=60.0).speed(0.1).suffix(" mm"));
                    ui.end_row();
                });
                ui.add_space(4.0);
                ui.label(egui::RichText::new(self.t("页面设置默认作为本机个人偏好保存，不写入 Markdown 文件；不同文档共用同一套页面设置。", "Page settings are saved as a local preference and are not written into the Markdown file. All documents share the same page setup.")).size(10.0).color(theme.muted));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    let apply_button = egui::Button::new(egui::RichText::new(self.t("应用", "Apply")).color(Color32::WHITE)).fill(theme.accent).min_size(vec2(76.0, 30.0));
                    if ui.add(apply_button).clicked() { apply = true; }
                    if ui.add(egui::Button::new(self.t("恢复默认", "Restore defaults")).min_size(vec2(96.0, 30.0))).clicked() {
                        self.page_draft = PageSetup::default();
                    }
                    if ui.add(egui::Button::new(self.t("取消", "Cancel")).min_size(vec2(70.0, 30.0))).clicked() { cancel = true; }
                });
            });
        if apply {
            self.page_setup = self.page_draft.normalized();
            self.page_setup_open = false;
        } else if cancel {
            self.page_setup_open = false;
        }
    }

    fn draw_table_props(&mut self, ctx: &egui::Context, theme: &Theme) {
        if !self.table_props_open {
            return;
        }
        let Some((index, mut table, _, _)) = self.table_context() else {
            self.table_props_open = false;
            return;
        };
        Self::paint_modal_mask(ctx);
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new("table_props_dialog")
            .title_bar(false)
            .order(Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(Frame::none().fill(theme.panel).stroke(Stroke::new(1.0, theme.border)).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::same(20.0)))
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(self.t("表格属性", "Table properties")).size(16.0).strong().color(theme.text));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new("×").frame(false)).clicked() { cancel = true; }
                    });
                });
                ui.label(egui::RichText::new(self.t("调整表格样式、宽度和页面中的水平位置。", "Adjust table style, width and horizontal position.")).size(10.5).color(theme.muted));
                ui.add_space(10.0);
                ui.label(egui::RichText::new(self.t("表格样式", "Table style")).size(11.0).color(theme.muted).strong());
                for pair in [0, 1] {
                    ui.horizontal(|ui| {
                        for (style, zh, en, desc_zh, desc_en) in [
                            (TableStyle::Grid, "网格", "Grid", "完整边框，适合常规数据", "Full grid, for regular data"),
                            (TableStyle::ThreeLine, "三线表", "Three-line", "顶部和底部强调线，适合报告", "Emphasis rules top and bottom, for reports"),
                            (TableStyle::Striped, "斑马纹", "Striped", "隔行浅色底纹，便于横向阅读", "Alternating row tint for easy scanning"),
                            (TableStyle::Compact, "紧凑", "Compact", "更小的单元格留白，适合密集数据", "Tighter cells for dense data"),
                        ] {
                            if (pair == 0 && style != TableStyle::Grid && style != TableStyle::ThreeLine) || (pair == 1 && (style == TableStyle::Grid || style == TableStyle::ThreeLine)) {
                                continue;
                            }
                            let (rect, resp) = ui.allocate_exact_size(vec2(250.0, 62.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, 6.0, theme.hover);
                            }
                            if table.style == style {
                                ui.painter().rect_filled(rect, 6.0, theme.accent_weak);
                            }
                            ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, if table.style == style { theme.accent } else { theme.border }));
                            paint_text(ui.painter(), pos2(rect.left() + 12.0, rect.top() + 8.0), &self.t(zh, en), 12.0, theme.text, true);
                            paint_text(ui.painter(), pos2(rect.left() + 12.0, rect.top() + 28.0), &self.t(desc_zh, desc_en), 10.0, theme.muted, false);
                            if resp.clicked() {
                                table.style = style;
                            }
                        }
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(self.t("宽度", "Width")).size(11.0).color(theme.muted).strong());
                        ui.horizontal(|ui| {
                            if ui.selectable_label(table.width == TableWidth::Full, self.t("铺满页宽", "Full width")).clicked() {
                                table.width = TableWidth::Full;
                            }
                            if ui.selectable_label(table.width == TableWidth::Auto, self.t("按内容自适应", "Fit content")).clicked() {
                                table.width = TableWidth::Auto;
                            }
                        });
                    });
                    ui.add_space(20.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(self.t("水平位置", "Horizontal position")).size(11.0).color(theme.muted).strong());
                        ui.horizontal(|ui| {
                            for (align, zh, en) in [(Align::Left, "左", "Left"), (Align::Center, "居中", "Center"), (Align::Right, "右", "Right")] {
                                if ui.selectable_label(table.table_align == align, self.t(zh, en)).clicked() {
                                    table.table_align = align;
                                    if align != Align::Left {
                                        table.width = TableWidth::Auto;
                                    }
                                }
                            }
                        });
                    });
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new(self.t("表格位置仅在“按内容自适应”时最明显；选择居中或右对齐会自动切换为自适应宽度。", "Table position is most visible with fitted width; centred or right alignment switches to fitted width.")).size(9.5).color(theme.muted));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    let apply_button = egui::Button::new(egui::RichText::new(self.t("应用", "Apply")).color(Color32::WHITE)).fill(theme.accent).min_size(vec2(76.0, 30.0));
                    if ui.add(apply_button).clicked() { apply = true; }
                    if ui.add(egui::Button::new(self.t("取消", "Cancel")).min_size(vec2(70.0, 30.0))).clicked() { cancel = true; }
                });
            });
        if apply {
            let source = markdown::rebuild_table_source(&table);
            self.replace_block_source_keep_table(index, &source);
            self.table_props_open = false;
        } else if cancel {
            self.table_props_open = false;
        }
    }

    fn draw_alert(&mut self, ctx: &egui::Context, theme: &Theme) {
        let Some(alert) = self.alert.take() else {
            return;
        };
        Self::paint_modal_mask(ctx);
        let mut close = false;
        let mut confirmed = false;
        egui::Window::new("alert_dialog")
            .title_bar(false)
            .order(Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(
                Frame::none()
                    .fill(theme.panel)
                    .stroke(Stroke::new(1.0, theme.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::same(20.0)),
            )
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(
                    egui::RichText::new(&alert.title)
                        .size(16.0)
                        .strong()
                        .color(theme.text),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(&alert.message)
                        .size(12.0)
                        .color(theme.text),
                );
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    let ok = egui::Button::new(
                        egui::RichText::new(self.t("确定", "OK")).color(Color32::WHITE),
                    )
                    .fill(theme.accent)
                    .min_size(vec2(76.0, 30.0));
                    if ui.add(ok).clicked() {
                        confirmed = true;
                        close = true;
                    }
                    if alert.confirm.is_some() {
                        if ui
                            .add(
                                egui::Button::new(self.t("取消", "Cancel"))
                                    .min_size(vec2(70.0, 30.0)),
                            )
                            .clicked()
                        {
                            close = true;
                        }
                    }
                });
            });
        if confirmed {
            if let Some(action) = alert.confirm {
                match action {
                    PendingAction::CloseTab(id) => self.close_tab(id),
                    PendingAction::CloseWindow => {
                        self.allow_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
        if !close {
            self.alert = Some(alert);
        }
    }

    /// Accepts the exit: close requests are no longer intercepted.
    fn finish_exit(&mut self, ctx: &egui::Context) {
        self.allow_close = true;
        self.exit_confirm = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// The unsaved-documents prompt shown on close, laid out like the Windows
    /// task dialog the Electron build gets: warning icon, deep-blue main
    /// instruction, one line of detail, then three blue command-link rows.
    fn draw_exit_confirm(&mut self, ctx: &egui::Context, theme: &Theme) {
        if !self.exit_confirm {
            return;
        }
        Self::paint_modal_mask(ctx);
        let dark = theme.panel.r() < 110;
        let card = Rect::from_center_size(
            ctx.screen_rect().center(),
            vec2(392.0, 243.0),
        );
        let heading_color = if dark {
            Color32::from_rgb(0x9c, 0xc3, 0xff)
        } else {
            Color32::from_rgb(0x00, 0x33, 0x99)
        };
        let link_color = if dark {
            Color32::from_rgb(0x6c, 0xb0, 0xf5)
        } else {
            Color32::from_rgb(0x00, 0x78, 0xd7)
        };
        let link_hover = if dark {
            Color32::from_rgba_unmultiplied(0x6c, 0xb0, 0xf5, 26)
        } else {
            Color32::from_rgba_unmultiplied(0x00, 0x78, 0xd7, 18)
        };
        // Windows paints a pale focus rectangle around the default command link.
        let ring_color = if dark {
            Color32::from_rgb(0x55, 0x7a, 0x9e)
        } else {
            Color32::from_rgb(0x9a, 0xc1, 0xe8)
        };
        let rows = [
            (ExitChoice::SaveAll, self.t("全部保存并关闭", "Save all and close")),
            (ExitChoice::Discard, self.t("不保存", "Don't save")),
            (ExitChoice::Cancel, self.t("取消", "Cancel")),
        ];
        let heading = self.t("有文档尚未保存。", "Some documents have unsaved changes.");
        let detail = self.t(
            "关闭前要保存所有未保存的文档吗？",
            "Do you want to save all unsaved documents before closing?",
        );
        let title = self.t("未保存的文档", "Unsaved documents");
        let mut choice: Option<ExitChoice> = None;
        let mut close_hit = false;
        // Modal: take keyboard focus away from the editor so typing cannot slip
        // through behind the prompt.
        if let Some(focused) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(focused));
        }
        egui::Area::new(Id::new("exit_confirm"))
            .order(Order::Foreground)
            .fixed_pos(card.min)
            .show(ctx, |ui| {
                ui.set_min_size(card.size());
                let painter = ui.painter().clone();
                painter.rect_filled(card, Rounding::same(7.0), theme.paper);
                painter.rect_stroke(card, Rounding::same(7.0), Stroke::new(1.0, theme.border));
                paint_text(
                    &painter,
                    pos2(card.left() + 18.0, card.top() + 14.0),
                    &title,
                    12.0,
                    theme.text,
                    false,
                );

                let close_rect = Rect::from_min_size(
                    pos2(card.right() - 38.0, card.top() + 6.0),
                    vec2(28.0, 28.0),
                );
                let close_resp =
                    ui.interact(close_rect, Id::new("exit_confirm_close"), Sense::click());
                if close_resp.hovered() {
                    painter.rect_filled(close_rect, Rounding::same(4.0), theme.hover);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let c = close_rect.center();
                let stroke = Stroke::new(1.3, theme.muted);
                painter.line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], stroke);
                painter.line_segment([c + vec2(4.5, -4.5), c + vec2(-4.5, 4.5)], stroke);
                if close_resp.clicked() {
                    close_hit = true;
                }

                let icon_rect = Rect::from_min_size(
                    pos2(card.left() + 17.0, card.top() + 44.0),
                    vec2(32.0, 32.0),
                );
                let tri = vec![
                    pos2(icon_rect.center().x, icon_rect.top()),
                    pos2(icon_rect.right(), icon_rect.bottom()),
                    pos2(icon_rect.left(), icon_rect.bottom()),
                ];
                painter.add(egui::Shape::convex_polygon(
                    tri,
                    Color32::from_rgb(0xff, 0xc0, 0x01),
                    Stroke::new(1.6, Color32::from_rgb(0x2b, 0x2b, 0x2b)),
                ));
                let bar = Rect::from_min_size(
                    pos2(icon_rect.center().x - 1.7, icon_rect.top() + 9.0),
                    vec2(3.4, 12.0),
                );
                let dot = Rect::from_min_size(
                    pos2(icon_rect.center().x - 1.7, icon_rect.top() + 24.0),
                    vec2(3.4, 3.4),
                );
                painter.rect_filled(bar, 0.0, Color32::from_rgb(0x2b, 0x2b, 0x2b));
                painter.rect_filled(dot, 0.0, Color32::from_rgb(0x2b, 0x2b, 0x2b));

                let text_left = card.left() + 63.0;
                paint_text(
                    &painter,
                    pos2(text_left, card.top() + 45.0),
                    &heading,
                    13.5,
                    heading_color,
                    true,
                );
                paint_text(
                    &painter,
                    pos2(text_left, card.top() + 77.0),
                    &detail,
                    12.0,
                    theme.text,
                    false,
                );

                let mut row_top = card.top() + 110.0;
                for (index, (value, label)) in rows.iter().enumerate() {
                    let row = Rect::from_min_size(
                        pos2(card.left() + 56.0, row_top),
                        vec2(card.width() - 56.0 - 18.0, 32.0),
                    );
                    let resp = ui.interact(
                        row,
                        Id::new(("exit_confirm_row", index)),
                        Sense::click(),
                    );
                    if resp.hovered() {
                        painter.rect_filled(row, Rounding::same(3.0), link_hover);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if index == 0 || resp.hovered() {
                        painter.rect_stroke(
                            row,
                            Rounding::same(3.0),
                            Stroke::new(1.0, ring_color),
                        );
                    }
                    // Arrow as strokes so its weight matches the original chevron.
                    let ay = row.center().y;
                    let ax = row.left() + 15.0;
                    let arrow_stroke = Stroke::new(1.2, link_color);
                    painter.line_segment(
                        [pos2(ax, ay), pos2(ax + 12.0, ay)],
                        arrow_stroke,
                    );
                    painter.line_segment(
                        [pos2(ax + 7.5, ay - 5.0), pos2(ax + 12.5, ay)],
                        arrow_stroke,
                    );
                    painter.line_segment(
                        [pos2(ax + 7.5, ay + 5.0), pos2(ax + 12.5, ay)],
                        arrow_stroke,
                    );
                    paint_text(
                        &painter,
                        pos2(row.left() + 32.0, ay - 8.5),
                        label,
                        13.0,
                        link_color,
                        false,
                    );
                    if resp.clicked() {
                        choice = Some(*value);
                    }
                    row_top += 34.0;
                }
            });
        if close_hit {
            choice = Some(ExitChoice::Cancel);
        }
        if self.screenshot.is_none() {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                choice = Some(ExitChoice::Cancel);
            } else if ctx.input(|i| i.key_pressed(Key::Enter))
                && ctx.input(|i| i.pointer.hover_pos()).map_or(false, |p| card.contains(p))
            {
                choice = Some(ExitChoice::SaveAll);
            }
        }
        match choice {
            None => {}
            Some(ExitChoice::Cancel) => self.exit_confirm = false,
            Some(ExitChoice::Discard) => {
                self.exit_confirm = false;
                self.finish_exit(ctx);
            }
            Some(ExitChoice::SaveAll) => {
                self.exit_confirm = false;
                if self.save_all() {
                    self.finish_exit(ctx);
                }
            }
        }
    }

    fn base_document_name(&self) -> String {
        let title = self.tabs[self.active].title(self.lang);
        let lower = title.to_lowercase();
        for ext in [".markdown", ".mdown", ".md", ".txt"] {
            if lower.ends_with(ext) {
                return title[..title.len() - ext.len()].to_string();
            }
        }
        if title.is_empty() {
            self.t("未命名", "Untitled")
        } else {
            title
        }
    }

    /// Build the print PDF from the same static document the preview shows and
    /// hand it to the system print handler. Edge takes seconds to write the PDF
    /// (and its launcher may exit before the file lands), so this runs off the
    /// UI thread and the outcome is picked up by `poll_print_job`.
    fn print_document(&mut self) {
        if self.print_job.is_some() {
            return;
        }
        let doc = self.tabs[self.active].doc.clone();
        let base = self.base_document_name();
        let html = export::standalone_print_html(&doc, &base, &self.page_setup);
        let path = std::env::temp_dir().join(format!("doclite-print-{}.pdf", std::process::id()));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = export::export_pdf(&html, &path).and_then(|_| export::print_pdf(&path));
            let _ = tx.send(result);
        });
        self.print_job = Some(rx);
        self.show_toast(self.t("正在准备打印…", "Preparing to print…").to_string());
    }

    fn poll_print_job(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.print_job else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.print_job = None;
                if let Err(err) = result {
                    self.alert = Some(AlertState {
                        title: self.t("打印失败", "Printing failed"),
                        message: err,
                        confirm: None,
                    });
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.print_job = None;
            }
        }
    }

    fn export_document(&mut self, format: &str) {
        let doc = self.tabs[self.active].doc.clone();
        let base = self.base_document_name();
        let (ext, filter_name): (&str, &str) = match format {
            "docx" => ("docx", "Word document"),
            "doc" => ("doc", "Word 97-2003"),
            "wps" => ("wps", "WPS document"),
            "pdf" => ("pdf", "PDF"),
            "html" => ("html", "HTML page"),
            _ => ("txt", "Plain text"),
        };
        let path = rfd::FileDialog::new()
            .set_file_name(format!("{}.{}", base, ext))
            .add_filter(filter_name, &[ext])
            .save_file();
        let Some(path) = path else {
            return;
        };
        let result = match format {
            "html" => {
                let html = export::standalone_html(&doc, &base);
                export::write_export(&path, html.as_bytes())
            }
            "txt" => {
                let text = export::plain_text(&doc);
                export::write_export(&path, text.as_bytes())
            }
            "doc" | "wps" => {
                let rtf = export::rtf(&doc);
                export::write_export(&path, rtf.as_bytes())
            }
            "docx" => {
                let bytes = export::docx(&doc);
                export::write_export(&path, &bytes)
            }
            "pdf" => {
                let html = export::standalone_print_html(&doc, &base, &self.page_setup);
                export::export_pdf(&html, &path)
            }
            _ => Ok(()),
        };
        if let Err(err) = result {
            self.alert = Some(AlertState {
                title: self.t("导出失败", "Export failed"),
                message: err,
                confirm: None,
            });
        } else {
            self.show_toast(format!(
                "{} · {}",
                self.t("已导出", "Exported"),
                path.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            ));
        }
    }

    fn draw_print_overlay(&mut self, ctx: &egui::Context, theme: &Theme) {
        if !self.print_open {
            return;
        }
        let screen = ctx.screen_rect();
        let mut close = false;
        let mut print_now = false;
        Area::new(Id::new("print_overlay"))
            .fixed_pos(screen.min)
            .order(Order::Foreground)
            .show(ctx, |ui| {
                ui.set_min_size(screen.size());
                ui.painter().rect_filled(screen, 0.0, theme.panel);
                let toolbar = Rect::from_min_size(screen.min, vec2(screen.width(), 48.0));
                ui.painter().rect_filled(toolbar, 0.0, theme.panel);
                ui.painter().line_segment(
                    [
                        pos2(toolbar.left(), toolbar.bottom() - 0.5),
                        pos2(toolbar.right(), toolbar.bottom() - 0.5),
                    ],
                    Stroke::new(1.0, theme.border),
                );
                paint_icon(
                    ui.painter(),
                    pos2(toolbar.left() + 20.0, toolbar.center().y),
                    15.0,
                    Icon::Printer,
                    theme.muted,
                    1.6,
                );
                paint_text(
                    ui.painter(),
                    pos2(toolbar.left() + 36.0, toolbar.center().y - 7.0),
                    &self.t("打印预览 / PDF 导出", "Print preview / PDF export"),
                    12.5,
                    theme.text,
                    true,
                );
                let meta = format!(
                    "{} · {} · {} {}/{}/{}/{} mm",
                    self.base_document_name(),
                    self.page_setup.label(self.lang),
                    self.t("边距", "Margins"),
                    self.page_setup.margin_top,
                    self.page_setup.margin_right,
                    self.page_setup.margin_bottom,
                    self.page_setup.margin_left
                );
                paint_text(
                    ui.painter(),
                    pos2(toolbar.left() + 190.0, toolbar.center().y - 6.5),
                    &meta,
                    10.5,
                    theme.muted,
                    false,
                );
                let close_rect = Rect::from_min_size(
                    pos2(toolbar.right() - 160.0, toolbar.center().y - 14.0),
                    vec2(64.0, 28.0),
                );
                let cr = ui.interact(close_rect, Id::new("print_close"), Sense::click());
                ui.painter().rect_filled(close_rect, 4.0, theme.paper);
                ui.painter()
                    .rect_stroke(close_rect, 4.0, Stroke::new(1.0, theme.border));
                paint_text(
                    ui.painter(),
                    pos2(close_rect.center().x - 12.0, close_rect.center().y - 7.0),
                    &self.t("关闭", "Close"),
                    11.0,
                    theme.text,
                    false,
                );
                if cr.clicked() {
                    close = true;
                }
                let print_rect = Rect::from_min_size(
                    pos2(toolbar.right() - 90.0, toolbar.center().y - 14.0),
                    vec2(76.0, 28.0),
                );
                let pr = ui.interact(print_rect, Id::new("print_go"), Sense::click());
                ui.painter().rect_filled(print_rect, 4.0, theme.accent);
                paint_text(
                    ui.painter(),
                    pos2(print_rect.center().x - 20.0, print_rect.center().y - 7.0),
                    &self.t("打印", "Print"),
                    11.0,
                    Color32::WHITE,
                    false,
                );
                if pr.clicked() {
                    print_now = true;
                }
                let body = Rect::from_min_max(pos2(screen.left(), toolbar.bottom()), screen.max);
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(body)
                        .layout(Layout::top_down(egui::Align::Min)),
                );
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.ensure_doc();
                }
                let doc = self.tabs[self.active].doc.clone();
                let mut scroll = self.scroll_print;
                let _ = paper_view(
                    &mut child,
                    &doc,
                    theme,
                    self.lang,
                    self.page_setup,
                    self.pagination,
                    self.gap_hidden,
                    100.0,
                    true,
                    None,
                    body.height(),
                    "print_pages",
                    &mut scroll,
                    &[],
                    None,
                    None,
                );
                self.scroll_print = scroll;
            });
        // Direct printing opens the preview first and fires once the sheet has
        // actually been laid out, so the print job never carries an empty page.
        if self.print_pending > 0 {
            self.print_pending -= 1;
            if self.print_pending == 0 {
                print_now = true;
            }
            ctx.request_repaint();
        }
        if close {
            self.print_open = false;
            self.print_pending = 0;
        }
        if print_now {
            self.print_pending = 0;
            self.print_document();
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context, theme: &Theme, dt: f32) {
        let Some((message, remaining)) = self.toast.as_ref().cloned() else {
            return;
        };
        let remaining = remaining - dt as f64;
        if remaining <= 0.0 {
            self.toast = None;
            return;
        }
        self.toast = Some((message.clone(), remaining));
        let galley = ctx.fonts(|f| {
            f.layout_no_wrap(
                message.clone(),
                FontId::new(12.0, FontFamily::Proportional),
                Color32::WHITE,
            )
        });
        let rect = Rect::from_center_size(
            pos2(
                ctx.screen_rect().center().x,
                ctx.screen_rect().bottom() - 62.0,
            ),
            galley.size() + vec2(28.0, 14.0),
        );
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("toast")));
        painter.rect_filled(rect, 8.0, theme.text.gamma_multiply(0.9));
        painter.galley(
            pos2(
                rect.center().x - galley.size().x / 2.0,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            Color32::WHITE,
        );
    }

    fn handle_window_close(&mut self, ctx: &egui::Context) {
        let verdict = close_verdict(
            ctx.input(|i| i.viewport().close_requested()),
            self.screenshot.is_some(),
            self.allow_close,
            self.tabs.iter().any(|t| t.dirty()),
        );
        match verdict {
            CloseVerdict::Ignore => {}
            CloseVerdict::AllowOnce => self.allow_close = false,
            CloseVerdict::Prompt => {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.allow_close = false;
                self.exit_confirm = true;
            }
        }
    }

    fn handle_zoom_wheel(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.modifiers.ctrl) {
            let delta = ctx.input(|i| i.raw_scroll_delta.y);
            if delta.abs() > 0.5 {
                let step = if delta > 0.0 { 10.0 } else { -10.0 };
                self.increase_zoom(step);
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame_count = self.frame_count.saturating_add(1);
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        // Screenshots (Craft Anything check mode).
        if self.screenshot.is_some() {
            // A capture window never owns the OS focus, and egui hides the text
            // caret in unfocused windows. Pretend it is focused so the capture
            // shows what a real click would leave behind.
            if self.inline_edit.is_some() || self.cell_edit.is_some() || self.syntax.is_some() {
                ctx.input_mut(|input| input.focused = true);
            }
            let events = ctx.input(|i| i.events.clone());
            for event in events {
                if let egui::Event::Screenshot { image, .. } = event {
                    if let Some(path) = &self.screenshot {
                        let target = match self.shot_pending.take() {
                            Some(index) => {
                                let stem = path
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("shot");
                                path.with_file_name(format!("{stem}_f{index:03}.png"))
                            }
                            None => path.clone(),
                        };
                        let _ = Self::save_screenshot_png(&target, &image);
                    }
                    self.shot_done = self.shot_done.saturating_add(1);
                    let more = !self.shot_frames.is_empty() && self.shot_done < self.shot_frames.len();
                    if more {
                        // Keep going: the next frame in the list is requested below.
                    } else {
                        self.shot_saved = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
        if self.screenshot.is_some()
            && self.frame_count > 4
            && !self.type_queue.is_empty()
            && (self.inline_edit.is_some() || self.cell_edit.is_some() || self.syntax.is_some())
        {
            // Replay typing one character per frame, so every intermediate
            // layout gets a frame of its own and can be traced.
            let ch = self.type_queue.remove(0);
            let key = match ch {
                '\n' => Some((egui::Key::Enter, egui::Modifiers::NONE)),
                // Ctrl+Z, so a shot can exercise the undo path.
                '\u{1a}' => Some((egui::Key::Z, egui::Modifiers::COMMAND)),
                '\u{7f}' => Some((egui::Key::Delete, egui::Modifiers::NONE)),
                // Arrow and Tab keys, so caret navigation can be shot too.
                '\u{1}' => Some((egui::Key::ArrowUp, egui::Modifiers::NONE)),
                '\u{2}' => Some((egui::Key::ArrowDown, egui::Modifiers::NONE)),
                '\u{3}' => Some((egui::Key::ArrowLeft, egui::Modifiers::NONE)),
                '\u{4}' => Some((egui::Key::ArrowRight, egui::Modifiers::NONE)),
                '\u{5}' => Some((egui::Key::Tab, egui::Modifiers::NONE)),
                '\u{6}' => Some((egui::Key::Tab, egui::Modifiers::SHIFT)),
                _ => None,
            };
            if let Some((key, modifiers)) = key {
                // A queued control character means a key press, so the shot
                // exercises the real key path (which splits a list item, undoes,
                // deletes) instead of a text event egui would filter out.
                ctx.input_mut(|input| {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    })
                });
            } else {
                let text = ch.to_string();
                ctx.input_mut(|input| input.events.push(egui::Event::Text(text)));
            }
            ctx.request_repaint();
        }
        if let Some(theme) = ctx.input(|i| i.raw.system_theme) {
            self.system_dark = theme == egui::Theme::Dark;
        }
        let theme = self.theme();
        apply_style(ctx, &theme);

        self.handle_window_close(ctx);
        if self.shot_saved {
            return;
        }
        self.handle_shortcuts(ctx);
        self.handle_zoom_wheel(ctx);

        if self.view != ViewMode::Render && self.table_focus.is_some() {
            self.table_focus = None;
            if self.ribbon_tab == RibbonTab::Table {
                self.ribbon_tab = self.tab_before_table;
            }
        }
        let in_table = self.table_focus.is_some() && self.view == ViewMode::Render;
        if in_table && !self.was_in_table && self.ribbon_tab != RibbonTab::Table {
            self.tab_before_table = self.ribbon_tab;
            self.ribbon_tab = RibbonTab::Table;
        }
        if !in_table && self.was_in_table && self.ribbon_tab == RibbonTab::Table {
            self.ribbon_tab = self.tab_before_table;
        }
        self.was_in_table = in_table;

        self.draw_titlebar(ctx, &theme);
        self.draw_ribbon(ctx, &theme);
        self.draw_status(ctx, &theme);
        egui::CentralPanel::default()
            .frame(Frame::none().fill(theme.bg))
            .show(ctx, |ui| {
                self.draw_workspace(ui, &theme);
            });

        self.draw_menus(ctx, &theme);
        if let Some(path) = &self.trace {
            let state = ctx.data(|d| {
                d.get_temp::<(Option<Rect>, egui::Vec2, usize, egui::Vec2)>(Id::new("doclite.trace"))
            });
            if let Some((area, off, blocks, content)) = state {
                let typed = self
                    .inline_edit
                    .as_ref()
                    .map(|s| s.buffer.chars().count())
                    .unwrap_or(0);
                use std::io::Write as _;
                let line = format!(
                    "{}\t{}\t{}\t{:.2}\t{:.2}\t{:.2}\t{:.2}\t{:.2}\t{}\n",
                    self.frame_count,
                    typed,
                    blocks,
                    off.y,
                    content.y,
                    area.map(|a| a.top()).unwrap_or(-1.0),
                    area.map(|a| a.bottom()).unwrap_or(-1.0),
                    area.map(|a| a.height()).unwrap_or(-1.0),
                    self.type_queue.len(),
                );
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                {
                    let _ = f.write_all(line.as_bytes());
                }
            }
        }
        self.draw_findbar(ctx, &theme);
        self.draw_syntax_editor(ctx, &theme);
        self.draw_dialog(ctx, &theme);
        self.draw_page_setup(ctx, &theme);
        self.draw_table_props(ctx, &theme);
        self.draw_about(ctx, &theme);
        self.poll_print_job(ctx);
        self.draw_alert(ctx, &theme);
        self.draw_print_overlay(ctx, &theme);
        self.draw_exit_confirm(ctx, &theme);
        self.draw_toast(ctx, &theme, dt);
        if self.resizing_group.is_none() {
            self.sync_prefs();
        }

        if self.screenshot.is_some() && !self.shot_saved {
            ctx.request_repaint();
            if !self.shot_frames.is_empty() {
                // Frame list mode: capture several points of the same run, so a
                // replayed keystroke sequence can be inspected frame by frame.
                if self.shot_pending.is_none() {
                    if let Some(&index) = self.shot_frames.get(self.shot_done) {
                        if self.frame_count >= index {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                            self.shot_pending = Some(index);
                        }
                    }
                }
            } else if self.frame_count >= 120 && !self.shot_requested {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                self.shot_requested = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editable_lines_lists_paragraphs_once_and_bullets_one_by_one() {
        let doc = crate::markdown::parse("标题\n\n第一段\n\n- 甲\n- 乙\n\n尾段");
        let lines = editable_lines(&doc);
        // Heading/paragraph blocks count once, the list as many times as it
        // holds bullets, and the order is the reading order of the page.
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0].1, None);
        assert_eq!(lines[0].2, "标题");
        assert_eq!(lines[1].2, "第一段");
        assert_eq!(lines[2].1, Some(0));
        assert_eq!(lines[2].2, "甲");
        assert_eq!(lines[3].1, Some(1));
        assert_eq!(lines[3].2, "乙");
        assert_eq!(lines[4].2, "尾段");
        assert!(lines[2].0 == lines[3].0 && lines[2].0 != lines[1].0);
    }

    #[test]
    fn group_drag_width_follows_pointer_and_clamps_to_minimum() {        // Dragging the right edge right widens, left narrows.
        assert_eq!(dragged_group_width(160.0, 40.0), 200.0);
        assert_eq!(dragged_group_width(160.0, -40.0), 120.0);
        // Never below the 64 px floor, however far the pointer travels.
        assert_eq!(dragged_group_width(160.0, -1000.0), GROUP_MIN_WIDTH);
        assert_eq!(dragged_group_width(20.0, 0.0), GROUP_MIN_WIDTH);
    }

    #[test]
    fn compare_sync_maps_scroll_top_and_scroll_left_proportionally() {
        // Both axes have room: the follower lands at the same fraction.
        let target = proportional_scroll(
            vec2(60.0, 300.0),
            vec2(120.0, 600.0),
            vec2(240.0, 900.0),
            vec2(0.0, 0.0),
        );
        assert_eq!(target, vec2(120.0, 450.0));
        // Halfway down and half way right stays halfway on the other pane.
        let target = proportional_scroll(
            vec2(50.0, 100.0),
            vec2(100.0, 400.0),
            vec2(80.0, 1000.0),
            vec2(0.0, 0.0),
        );
        assert_eq!(target, vec2(40.0, 250.0));
    }

    #[test]
    fn compare_sync_leaves_axes_without_room_alone() {
        // The left source pane cannot scroll sideways, so the right pane keeps
        // its own horizontal offset instead of being snapped to zero.
        let target = proportional_scroll(
            vec2(0.0, 200.0),
            vec2(0.0, 400.0),
            vec2(300.0, 800.0),
            vec2(90.0, 12.0),
        );
        assert_eq!(target, vec2(90.0, 400.0));
        // Overshooting past the end clamps instead of running away.
        let target = proportional_scroll(
            vec2(9999.0, -50.0),
            vec2(100.0, 400.0),
            vec2(200.0, 800.0),
            vec2(0.0, 0.0),
        );
        assert_eq!(target, vec2(200.0, 0.0));
    }

    #[test]
    fn ribbon_auto_hide_waits_one_second_after_pointer_leaves() {
        let start = std::time::Instant::now();
        let mut deadline = None;
        assert!(!update_ribbon_auto_hide(
            true,
            false,
            false,
            false,
            false,
            &mut deadline,
            start,
        ));
        assert_eq!(deadline, Some(start + std::time::Duration::from_secs(1)));
        assert!(!update_ribbon_auto_hide(
            true,
            false,
            false,
            false,
            false,
            &mut deadline,
            start + std::time::Duration::from_millis(999),
        ));
        assert!(update_ribbon_auto_hide(
            true,
            false,
            false,
            false,
            false,
            &mut deadline,
            start + std::time::Duration::from_millis(1000),
        ));
        assert_eq!(deadline, None);
    }

    #[test]
    fn ribbon_auto_hide_is_cancelled_by_hover_pin_and_menu() {
        let now = std::time::Instant::now();
        let scheduled = Some(now + std::time::Duration::from_secs(1));
        for (pinned, menu_open, hovered) in [
            (false, false, true),
            (true, false, false),
            (false, true, false),
        ] {
            let mut deadline = scheduled;
            assert!(!update_ribbon_auto_hide(
                true,
                pinned,
                false,
                menu_open,
                hovered,
                &mut deadline,
                now,
            ));
            assert_eq!(deadline, None);
        }
    }

    #[test]
    fn sample_status_stats_match_electron() {
        let doc = markdown::parse(SAMPLE);
        assert_eq!(word_stats(&document_plain(&doc)), (356, 459));
    }

    #[test]
    fn inline_edit_preserves_existing_marks() {
        let doc = markdown::parse("正文 **粗体** 与 *斜体* 以及 `代码`。\n");
        let block = &doc.blocks[0];
        let buffer = "正文 粗体 与 斜体 以及 代码。";
        let rebuilt = App::inline_markdown_preserving(block, buffer).expect("source");
        assert!(rebuilt.contains("**粗体**"));
        assert!(rebuilt.contains("*斜体*"));
        assert!(rebuilt.contains("`代码`"));
        let _ = &block.align;
    }

    #[test]
    fn inline_quote_edit_keeps_block_type() {
        let doc = markdown::parse("> 引用 **重点**\n");
        let block = &doc.blocks[0];
        let rebuilt = App::inline_markdown_preserving(block, "引用 重点").expect("source");
        assert!(rebuilt.starts_with("> "));
        assert!(rebuilt.contains("**重点**"));
    }

    #[test]
    fn inline_list_edit_keeps_block_type_levels_and_marks() {
        let doc = markdown::parse("- 甲 **粗**\n  - 乙\n- 丙\n");
        let block = &doc.blocks[0];
        let rebuilt = App::inline_markdown_preserving(block, "甲 粗\n乙\n丙").expect("source");
        assert_eq!(rebuilt, "- 甲 **粗**\n  - 乙\n- 丙");
        // A line the user just typed continues the item above and survives.
        let rebuilt = App::inline_markdown_preserving(block, "甲 粗\n乙\n丙\n丁").expect("source");
        assert_eq!(rebuilt, "- 甲 **粗**\n  - 乙\n- 丙\n- 丁");
        // Round trip: the paper still parses this back into one list block.
        let redoc = markdown::parse(&format!("{}\n", rebuilt));
        assert_eq!(redoc.blocks.len(), 1);
        let BlockKind::List { items, ordered, .. } = &redoc.blocks[0].kind else {
            panic!("list lost after edit: {}", rebuilt);
        };
        assert!(!*ordered);
        assert_eq!(items.len(), 4);
        assert_eq!(items[1].level, 1);
        assert!(markdown::runs_plain_text(&items[0].runs).contains("甲 粗"));
        assert_eq!(markdown::runs_plain_text(&items[3].runs), "丁");
    }

    #[test]
    fn inline_ordered_list_edit_renumbers_and_keeps_marker() {
        let doc = markdown::parse("1. 一\n2. 二\n3. 三\n");
        let block = &doc.blocks[0];
        let rebuilt = App::inline_markdown_preserving(block, "一\n二\n三增").expect("source");
        assert_eq!(rebuilt, "1. 一\n2. 二\n3. 三增");
        let rebuilt = App::inline_markdown_preserving(block, "一\n二\n三\n四").expect("source");
        assert_eq!(rebuilt, "1. 一\n2. 二\n3. 三\n4. 四");
    }

    #[test]
    fn inline_edit_keeps_sup_and_sub_when_both_read_the_same_digit() {
        let doc = markdown::parse("- 上下标：或直接输入 x^2^、H~2~O\n");
        let block = &doc.blocks[0];
        let rebuilt =
            App::inline_markdown_preserving(block, "上下标：或直接输入 x2、H2O").expect("source");
        assert_eq!(rebuilt, "- 上下标：或直接输入 x^2^、H~2~O");
        let redoc = markdown::parse(&format!("{}\n", rebuilt));
        let BlockKind::List { items, .. } = &redoc.blocks[0].kind else {
            panic!("list lost after edit: {}", rebuilt);
        };
        let sup = items[0].runs.iter().any(|run| run.style.sup && run.text == "2");
        let sub = items[0].runs.iter().any(|run| run.style.sub && run.text == "2");
        assert!(sup, "sup lost: {}", rebuilt);
        assert!(sub, "sub lost: {}", rebuilt);
    }

    #[test]
    fn formulas_keep_their_typeset_shape_while_the_block_is_edited() {
        // Typing next to a formula must not turn `mc²` back into `mc^2` source,
        // and the LaTeX has to come back untouched when the edit is saved.
        let doc = markdown::parse("公式：$E = mc^2$ 与 $H_2O$\n");
        let BlockKind::Paragraph { runs } = &doc.blocks[0].kind else {
            panic!("expected a paragraph");
        };
        let buffer = runs_edit_text(runs);
        assert_eq!(buffer, "公式：E = mc² 与 H₂O");

        let styled = editor_runs(runs, &buffer);
        let joined: String = styled.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(joined, buffer, "editing must not change the text");
        assert!(
            styled.iter().any(|run| run.style.math && run.text == "E = mc²"),
            "the formula has to stay a math run while editing"
        );
        let job = inline_editor_job(
            &styled,
            600.0,
            16.0,
            false,
            27.0,
            Color32::BLACK,
            &Theme::light(),
            false,
        );
        assert_eq!(job.text, buffer, "caret indices rely on the job text");
        assert!(
            job.sections
                .iter()
                .any(|section| section.format.font_id == render::math_font(16.0)),
            "the formula must be laid out with the math face"
        );

        // Typing elsewhere in the line leaves both formulas alone.
        let typed = format!("{}（新）", buffer);
        let rebuilt = App::preserve_run_styles(runs, &typed);
        assert_eq!(rebuilt, "公式：$E = mc^2$ 与 $H_2O$（新）");
        let redoc = markdown::parse(&format!("{}\n", rebuilt));
        let BlockKind::Paragraph { runs } = &redoc.blocks[0].kind else {
            panic!("paragraph lost");
        };
        assert_eq!(runs.iter().filter(|run| run.style.math).count(), 2);
    }

    #[test]
    fn selection_formatting_preserves_unselected_marks() {
        let doc = markdown::parse("ab **cd** ef\n");
        let source = App::formatted_block_source(&doc.blocks[0], 0, 2, "bold").expect("source");
        assert_eq!(source, "**ab** **cd** ef");
    }

    #[test]
    fn selection_formatting_can_remove_a_mark() {
        let doc = markdown::parse("ab **cd** ef\n");
        let source = App::formatted_block_source(&doc.blocks[0], 3, 5, "bold").expect("source");
        assert_eq!(source, "ab cd ef");
    }

    #[test]
    fn selection_formatting_inserts_at_collapsed_cursor() {
        let doc = markdown::parse("ab cd\n");
        let source = App::formatted_block_source(&doc.blocks[0], 2, 2, "bold").expect("source");
        assert_eq!(source, "ab**文字** cd");
    }

    #[test]
    fn single_click_targets_only_typeable_blocks() {
        let doc = markdown::parse(
            "# 标题\n\n正文一段\n\n> 引用\n\n- 一\n- 二\n\n```rust\nfn a() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n",
        );
        let typeable: Vec<bool> = (0..doc.blocks.len()).map(|i| inline_editable(&doc, i)).collect();
        assert!(typeable.iter().any(|v| *v), "some block must accept a caret");
        for (index, block) in doc.blocks.iter().enumerate() {
            let expected = matches!(
                block.kind,
                BlockKind::Heading { .. }
                    | BlockKind::Paragraph { .. }
                    | BlockKind::Quote { .. }
                    | BlockKind::List { .. }
                    | BlockKind::Code { .. }
            );
            assert_eq!(typeable[index], expected, "block {index}");
        }
        assert!(!inline_editable(&doc, 999));
    }

    #[test]
    fn caret_lands_where_the_paper_was_clicked() {
        let ctx = egui::Context::default();
        // Same fonts the app uses: without them every glyph is zero-width and
        // the mapping would be meaningless.
        install_fonts(&ctx);
        // Fonts only exist once a frame has run.
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let text = "hello world";
        let theme = Theme::light();
        let runs = [Run::plain(text)];
        let (galley, line_height) = ctx.fonts(|fonts| {
            let job = inline_editor_job(
                &runs, 1000.0, 16.0, false, 20.0, Color32::BLACK, &theme, false,
            );
            (fonts.layout_job(job), 20.0)
        });

        // A click inside the first line, at its left edge, is the start of the text.
        let row = galley.rows.first().expect("one laid-out row");
        assert!(galley.size().x > 0.0, "fonts did not lay out any glyphs");
        let y = (row.min_y() + row.max_y()) * 0.5;
        assert_eq!(caret_ccursor(&galley, vec2(0.0, y)).index, 0);
        // A click in the middle of the line lands inside the text, not at either end.
        let middle = caret_ccursor(&galley, vec2(galley.size().x * 0.5, y));
        assert!(
            middle.index > 0 && middle.index < text.chars().count(),
            "mid-line click gave index {}",
            middle.index
        );
        // Past the end of the line the caret sits at the end of the text.
        let end = caret_ccursor(&galley, vec2(galley.size().x + 200.0, y));
        assert_eq!(end.index, text.chars().count());
    }

    #[test]
    fn editing_keeps_bold_runs_and_the_job_text_matches_the_buffer() {
        let doc = markdown::parse("这是 **轻量、专注** 的编辑器\n");
        let BlockKind::Paragraph { runs } = &doc.blocks[0].kind else {
            panic!("expected a paragraph");
        };
        let buffer = markdown::runs_plain_text(runs);
        let styled = editor_runs(runs, &buffer);
        let joined: String = styled.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(joined, buffer, "editing must not change the text");
        assert!(
            styled
                .iter()
                .any(|run| run.style.bold && run.text.contains("轻量")),
            "the bold span has to stay bold while editing"
        );

        let theme = Theme::light();
        let job = inline_editor_job(
            &styled,
            600.0,
            16.0,
            false,
            26.0,
            Color32::BLACK,
            &theme,
            false,
        );
        assert_eq!(job.text, buffer, "caret indices rely on the job text");
        assert!(
            job.sections
                .iter()
                .any(|section| section.format.font_id == doc_font(16.0, true)),
            "the bold span must be laid out with the bold face"
        );
    }

    #[test]
    fn editor_runs_always_cover_the_text_being_laid_out() {
        // The editor lays out the text it is handed right now, which can be one
        // keystroke ahead of the document the styles came from. Whatever the
        // text is, the runs must spell it out completely: a job that covers less
        // used to fall back to unstyled text for a frame, which made the line
        // reflow on every typed character.
        let doc = markdown::parse("这是 **轻量、专注** 的编辑器\n");
        let BlockKind::Paragraph { runs } = &doc.blocks[0].kind else {
            panic!("expected a paragraph");
        };
        for buffer in [
            String::new(),
            "这是轻量、专注的编辑器".to_string(),
            "这是 **轻量、专注 的编辑器".to_string(),
            "这是轻量、专注的编辑器，多打了一个字".to_string(),
            "\n\n".to_string(),
        ] {
            let styled = editor_runs(runs, &buffer);
            let joined: String = styled.iter().map(|run| run.text.as_str()).collect();
            assert_eq!(joined, buffer, "runs must spell exactly the laid-out text");
            let job = inline_editor_job(
                &styled,
                600.0,
                16.0,
                false,
                26.0,
                Color32::BLACK,
                &Theme::light(),
                false,
            );
            assert_eq!(job.text, buffer, "caret indices rely on the job text");
        }
    }

    #[test]
    fn close_request_prompts_once_then_lets_go() {
        // Unsaved work is never dropped by a bare close request.
        assert_eq!(close_verdict(true, false, false, true), CloseVerdict::Prompt);
        // Accepting the prompt issues a one-shot pass, so the retried close is
        // allowed. Losing this pass is what made "confirm" look unresponsive.
        assert_eq!(
            close_verdict(true, false, true, true),
            CloseVerdict::AllowOnce
        );
    }

    #[test]
    fn close_request_closes_clean_documents_and_skips_screenshots() {
        assert_eq!(
            close_verdict(true, false, false, false),
            CloseVerdict::AllowOnce
        );
        assert_eq!(close_verdict(true, true, false, true), CloseVerdict::Ignore);
        assert_eq!(close_verdict(false, false, false, true), CloseVerdict::Ignore);
    }

    #[test]
    fn a_press_outside_a_popup_closes_it_and_one_inside_does_not() {
        let ctx = egui::Context::default();
        let popup = Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 100.0));
        let press = |pos: Pos2| {
            let mut input = egui::RawInput::default();
            input
                .events
                .push(egui::Event::PointerMoved(pos));
            input.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            });
            let _ = ctx.run(input, |_| {});
            pressed_outside(&ctx, popup)
        };
        assert!(press(pos2(300.0, 300.0)), "a click on the paper dismisses the menu");
        assert!(!press(pos2(50.0, 50.0)), "a click inside the menu keeps it open");
    }

    #[test]
    fn editing_one_list_item_keeps_every_other_indent() {
        // The bug behind "缩进消失": the editor used to own the whole list and
        // repainted every bullet in one column. Writing back one item must leave
        // the neighbours exactly where they were.
        let doc = markdown::parse("- 一级\n  - 二级\n    - 三级\n  - 四级\n- 五级\n");
        let block = doc
            .blocks
            .iter()
            .find(|block| matches!(block.kind, BlockKind::List { .. }))
            .expect("a list block");
        let BlockKind::List { items, .. } = &block.kind else {
            unreachable!()
        };
        let out = App::inline_list_item_markdown(false, 1, items, 1, "改过的二级")
            .expect("markdown for the edited list");
        assert_eq!(
            out,
            "- 一级\n  - 改过的二级\n    - 三级\n  - 四级\n- 五级",
            "other items keep their level, the edited line keeps its own"
        );

        // A line added inside the item becomes a sibling right below it.
        let out = App::inline_list_item_markdown(false, 1, items, 1, "二级甲\n二级乙")
            .expect("markdown for the edited list");
        assert_eq!(
            out,
            "- 一级\n  - 二级甲\n  - 二级乙\n    - 三级\n  - 四级\n- 五级"
        );

        // Ordered lists renumber the inserted lines instead of repeating one.
        let doc = markdown::parse("1. 一\n2. 二\n3. 三\n");
        let block = doc
            .blocks
            .iter()
            .find(|block| matches!(block.kind, BlockKind::List { .. }))
            .expect("a list block");
        let BlockKind::List {
            ordered,
            start,
            items,
        } = &block.kind
        else {
            unreachable!()
        };
        let out = App::inline_list_item_markdown(*ordered, *start, items, 1, "二\n三")
            .expect("markdown for the edited list");
        assert_eq!(out, "1. 一\n2. 二\n3. 三\n4. 三");
    }

    #[test]
    fn enter_at_the_end_of_a_list_item_leaves_an_empty_sibling() {
        // Enter at the end of "乙" hands the editor "乙\n". `lines()` would drop
        // the trailing empty item, so no bullet ever appeared below; the item
        // has to split into "乙" and an empty sibling, once, with nothing
        // duplicated above it — the "重影" the paper used to show.
        let doc = markdown::parse("- 甲\n- 乙\n- 丙\n");
        let block = doc
            .blocks
            .iter()
            .find(|block| matches!(block.kind, BlockKind::List { .. }))
            .expect("a list block");
        let BlockKind::List { items, .. } = &block.kind else {
            unreachable!()
        };
        let out = App::inline_list_item_markdown(false, 1, items, 1, "乙\n")
            .expect("markdown for the split list");
        assert_eq!(out, "- 甲\n- 乙\n- \n- 丙");

        // Splitting at the start keeps the text as the second item, so the
        // caret can continue in it.
        let out = App::inline_list_item_markdown(false, 1, items, 1, "\n乙")
            .expect("markdown for the split list");
        assert_eq!(out, "- 甲\n- \n- 乙\n- 丙");
    }
}
//! Document model: page setup, documents, tabs and dialog kinds.

use std::path::PathBuf;

use frust_markdown_editor::{
    EditorState, Margins, Measure, Mode, Orientation, PageSize, Paper,
};

use crate::i18n::{Lang, t};
use crate::theme::Appearance;

// ---------------------------------------------------------------------------
// Page setup (0.47 `pageSetup.ts` values)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SizeKey {
    A4,
    A5,
    Letter,
}

impl SizeKey {
    pub const ALL: [SizeKey; 3] = [SizeKey::A4, SizeKey::A5, SizeKey::Letter];

    pub fn label(self) -> &'static str {
        match self {
            SizeKey::A4 => "A4",
            SizeKey::A5 => "A5",
            SizeKey::Letter => "Letter",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PageSetup {
    pub size: SizeKey,
    pub landscape: bool,
    pub margin_top: f32,
    pub margin_right: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            size: SizeKey::A4,
            landscape: false,
            margin_top: 25.4,
            margin_right: 25.4,
            margin_bottom: 25.4,
            margin_left: 25.4,
        }
    }
}

const MM_TO_PX: f32 = 96.0 / 25.4;

pub struct PageMetrics {
    pub width_mm: f32,
    pub height_mm: f32,
    pub width_px: f32,
    pub height_px: f32,
    pub margin_top_px: f32,
    pub margin_right_px: f32,
    pub margin_bottom_px: f32,
    pub margin_left_px: f32,
    pub content_width_px: f32,
    pub content_height_px: f32,
}

impl PageSetup {
    pub fn metrics(&self) -> PageMetrics {
        let (mut width, mut height) = match self.size {
            SizeKey::A4 => (210.0, 297.0),
            SizeKey::A5 => (148.0, 210.0),
            SizeKey::Letter => (215.9, 279.4),
        };
        if self.landscape {
            std::mem::swap(&mut width, &mut height);
        }
        let mt = self.margin_top * MM_TO_PX;
        let mr = self.margin_right * MM_TO_PX;
        let mb = self.margin_bottom * MM_TO_PX;
        let ml = self.margin_left * MM_TO_PX;
        PageMetrics {
            width_mm: width,
            height_mm: height,
            width_px: width * MM_TO_PX,
            height_px: height * MM_TO_PX,
            margin_top_px: mt,
            margin_right_px: mr,
            margin_bottom_px: mb,
            margin_left_px: ml,
            content_width_px: width * MM_TO_PX - ml - mr,
            content_height_px: height * MM_TO_PX - mt - mb,
        }
    }

    /// "A4 纵向" / "A4 Portrait".
    pub fn label(&self, lang: Lang) -> String {
        let orientation = match (lang.is_en(), self.landscape) {
            (false, false) => "纵向",
            (false, true) => "横向",
            (true, false) => "Portrait",
            (true, true) => "Landscape",
        };
        format!("{} {}", self.size.label(), orientation)
    }

    pub fn normalized(mut self) -> Self {
        let round = |v: f32| ((v.clamp(0.0, 60.0) * 10.0).round()) / 10.0;
        self.margin_top = round(self.margin_top);
        self.margin_right = round(self.margin_right);
        self.margin_bottom = round(self.margin_bottom);
        self.margin_left = round(self.margin_left);
        self
    }

    /// The `frust-markdown-editor` paper for this setup. `paginated = false`
    /// keeps the same sheet size, margins and page breaks, but stacks the
    /// sheets seamlessly into one continuous sheet.
    pub fn paper(&self, paginated: bool) -> Paper {
        let size = match self.size {
            SizeKey::A4 => PageSize::A4,
            SizeKey::A5 => PageSize::A5,
            SizeKey::Letter => PageSize::Letter,
        };
        Paper {
            size,
            orientation: if self.landscape {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            },
            margins: Margins::new(
                Measure::mm(self.margin_top),
                Measure::mm(self.margin_right),
                Measure::mm(self.margin_bottom),
                Measure::mm(self.margin_left),
            ),
            continuous: !paginated,
        }
    }
}

// ---------------------------------------------------------------------------
// Documents
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DocMode {
    Render,
    Source,
    Compare,
    Reading,
}

impl DocMode {
    pub fn label_zh(self) -> &'static str {
        match self {
            DocMode::Render => "渲染",
            DocMode::Source => "源码",
            DocMode::Compare => "对照",
            DocMode::Reading => "阅读",
        }
    }

    pub fn status_label(self, lang: Lang) -> &'static str {
        match self {
            DocMode::Render => t(lang, "渲染模式"),
            DocMode::Source => t(lang, "源码模式"),
            DocMode::Compare => t(lang, "对照模式"),
            DocMode::Reading => t(lang, "阅读模式"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PasteMode {
    Rich,
    Plain,
    Markdown,
    Image,
}

#[derive(Clone, Debug)]
pub struct FileMeta {
    pub encoding: String,
    pub bom: bool,
    pub eol: String,
}

impl Default for FileMeta {
    fn default() -> Self {
        Self {
            encoding: "utf-8".to_string(),
            bom: false,
            eol: "LF".to_string(),
        }
    }
}

pub struct Doc {
    /// Stable identity (the compare view pins its right pane to a document by
    /// id, so tab indices may shift freely).
    pub id: u64,
    pub editor: EditorState,
    /// Right (read-only WYSIWYG) pane of the compare view.
    pub mirror: Option<EditorState>,
    /// Secondary pane of the non-compare split view (same document, synced in
    /// both directions; read-only in Reading mode).
    pub split: Option<EditorState>,
    pub path: Option<PathBuf>,
    /// File name for documents that have not been saved yet.
    pub untitled: String,
    /// Tab is pinned via the tab context menu.
    pub pinned: bool,
    pub mode: DocMode,
    pub zoom: f32,
    /// Encoding / BOM / EOL remembered from the opened file.
    pub meta: FileMeta,
    /// Set when text was replaced programmatically (`set_markdown` clears
    /// the editor's own dirty flag).
    pub dirty_override: bool,
}

impl Doc {
    pub fn new(id: u64, untitled: String, markdown: &str) -> Self {
        let mut editor = EditorState::with_markdown(markdown);
        editor.set_block_renderers(crate::renderers::all());
        editor.set_paper(Paper::fill());
        editor.set_zoom(1.0);
        editor.mark_saved();
        Self {
            id,
            editor,
            mirror: None,
            split: None,
            path: None,
            untitled,
            pinned: false,
            mode: DocMode::Render,
            zoom: 1.0,
            meta: FileMeta::default(),
            dirty_override: false,
        }
    }

    pub fn title(&self, lang: Lang) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "document.md".to_string()),
            None => {
                if self.untitled.is_empty() {
                    if lang.is_en() {
                        "Untitled.md".to_string()
                    } else {
                        "未命名.md".to_string()
                    }
                } else {
                    self.untitled.clone()
                }
            }
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty_override || self.editor.is_dirty()
    }

    pub fn markdown(&self) -> String {
        self.editor.markdown()
    }

    /// Applies appearance (style), page setup and the mode's read-only flags
    /// to the editor, the compare mirror and the split secondary pane.
    pub fn apply_look(&mut self, appearance: Appearance, page: &PageSetup, paginated: bool) {
        let style = crate::theme::editor_style(appearance);
        let paper = page.paper(paginated);
        self.editor.set_style(style);
        self.editor.set_paper(paper);
        self.editor.set_zoom(self.zoom);
        if let Some(m) = self.mirror.as_mut() {
            m.set_style(style);
            m.set_paper(paper);
            m.set_zoom(self.zoom);
        }
        if let Some(s) = self.split.as_mut() {
            s.set_style(style);
            s.set_paper(paper);
            s.set_zoom(self.zoom);
            s.set_block_renderers(crate::renderers::all());
        }
    }

    /// Switches the document's view mode, creating or dropping the compare
    /// mirror as needed.
    pub fn set_mode(
        &mut self,
        mode: DocMode,
        appearance: Appearance,
        page: &PageSetup,
        paginated: bool,
    ) {
        let was_compare = self.mode == DocMode::Compare;
        self.mode = mode;
        self.split = None;
        match mode {
            DocMode::Render => {
                self.editor.set_mode(Mode::Wysiwyg);
                self.editor.set_read_only(false);
                self.mirror = None;
            }
            DocMode::Source => {
                self.editor.set_mode(Mode::Source);
                self.editor.set_read_only(false);
                self.mirror = None;
            }
            DocMode::Reading => {
                self.editor.set_mode(Mode::Wysiwyg);
                self.editor.set_read_only(true);
                self.mirror = None;
            }
            DocMode::Compare => {
                self.editor.set_mode(Mode::Source);
                self.editor.set_read_only(false);
                if !was_compare || self.mirror.is_none() {
                    let mut m = EditorState::with_markdown(&self.editor.markdown());
                    m.set_block_renderers(crate::renderers::all());
                    m.set_mode(Mode::Wysiwyg);
                    m.set_read_only(true);
                    m.mark_saved();
                    self.mirror = Some(m);
                }
            }
        }
        let _ = appearance;
        let _ = page;
        let _ = paginated;
    }

    /// Creates the secondary split pane for the current mode when missing.
    /// Render / Source panes are editable mirrors of the same document; the
    /// Reading pane is a read-only preview.
    pub fn ensure_split_pane(&mut self) {
        if self.split.is_some() {
            return;
        }
        let mut s = EditorState::with_markdown(&self.editor.markdown());
        s.set_block_renderers(crate::renderers::all());
        s.set_mode(if self.mode == DocMode::Source {
            Mode::Source
        } else {
            Mode::Wysiwyg
        });
        s.set_read_only(self.mode == DocMode::Reading);
        s.mark_saved();
        self.split = Some(s);
    }

    pub fn drop_split_pane(&mut self) {
        self.split = None;
    }

    /// Replaces the compare mirror's text with `markdown`, keeping its scroll
    /// position (the right pane is read-only and scrolls independently unless
    /// sync scrolling is on).
    pub fn set_mirror_text(&mut self, markdown: &str) {
        let Some(m) = self.mirror.as_mut() else {
            return;
        };
        let (sx, sy) = (m.scroll_x, m.scroll_y);
        if m.markdown() != markdown {
            m.set_markdown(markdown);
            m.set_read_only(true);
            m.mark_saved();
        }
        let _ = m.set_scroll(sx, sy);
    }

    /// Keeps the compare mirror in sync after the source pane changed.
    pub fn sync_mirror(&mut self) {
        let text = self.editor.markdown();
        self.set_mirror_text(&text);
    }

    /// Pushes the primary pane's content/selection/undo state to the split
    /// secondary pane (each keeps its own scroll position).
    pub fn sync_split_from_primary(&mut self) {
        if let Some(sp) = self.split.as_mut() {
            sync_editor_from(&self.editor, sp, true);
        }
    }

    /// Pushes the split secondary pane's edits back to the primary pane.
    pub fn sync_primary_from_split(&mut self) {
        if let Some(sp) = self.split.as_ref() {
            sync_editor_from(sp, &mut self.editor, true);
        }
    }
}

/// Copies the content, selection and dirty state of `src` onto `dst` without
/// disturbing `dst`'s scroll position (the two panes of a split view scroll
/// independently) or its undo stack. `dst` keeps its own mode, read-only flag
/// and zoom. Used to mirror edits between the two panes of a split view; the
/// undo history lives on the primary editor (the secondary pane's edits are
/// committed to the primary undo stack by the workspace closure).
pub fn sync_editor_from(src: &EditorState, dst: &mut EditorState, keep_scroll: bool) {
    if dst.markdown() != src.markdown() {
        let (sx, sy) = (dst.scroll_x, dst.scroll_y);
        dst.doc = src.doc.clone();
        dst.sel = src.sel;
        dst.last_edit = src.last_edit;
        dst.dirty = src.dirty;
        dst.revision += 1;
        dst.relayout();
        if keep_scroll {
            let _ = dst.set_scroll(sx, sy);
        } else {
            let _ = dst.set_scroll(src.scroll_x, src.scroll_y);
        }
    } else {
        dst.sel = src.sel;
        dst.dirty = src.dirty;
    }
}

// ---------------------------------------------------------------------------
// Ribbon tabs & dialogs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Insert,
    View,
    Table,
    Help,
}

/// Print range radio selection in the print settings dialog.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrintRangeMode {
    All,
    Current,
    Pages,
    Custom,
    Selection,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Dialog {
    About,
    Shortcuts,
    PageSetup,
    Export,
    InsertLink,
    InsertImage,
    InsertMermaid,
    InsertFormula,
    ConfirmClose(usize),
    ConfirmExit,
    PrintPreview,
    PrintSettings,
    FindBar,
    DocProperties(u64),
    ConfirmCloseMany { ids: Vec<u64>, keep: Option<u64> },
}

/// An open popup menu anchored inside the ribbon / title bar.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Popup {
    None,
    File,
    PasteMode,
    Lang,
    TableGrid,
    NewTab,
    ExportFormat,
    LinkDialog,
    CompareLeftDoc,
    CompareRightDoc,
    PrintPrinter,
    PrintPaperSource,
    PrintWhat,
    PrintNup,
    PrintScale,
}

impl Popup {
    pub fn is(&self, other: &Popup) -> bool {
        self == other
    }
}

/// Floating formula editor opened by clicking a rendered formula.
#[derive(Clone, Debug)]
pub struct FormulaDialog {
    pub block: usize,
    pub start: usize,
    pub end: usize,
    pub display: bool,
    pub tex: String,
    pub valid: bool,
}

/// Floating Mermaid diagram editor opened by clicking a rendered diagram.
#[derive(Clone, Debug)]
pub struct MermaidDialog {
    pub block: usize,
    pub code: String,
    pub valid: bool,
}
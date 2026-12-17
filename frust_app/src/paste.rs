//! Paste modes for the WYSIWYG editor (0.47 `getPasteMode` semantics):
//!
//! * `Rich` — read the clipboard's `HTML Format`, convert it to Markdown and
//!   insert it as formatted blocks; falls back to plain text when the
//!   clipboard carries no HTML.
//! * `Plain` — insert the text as-is (handled by the editor itself).
//! * `Markdown` — parse the pasted Markdown and insert it as real headings,
//!   lists, quotes, tables … at the caret.
//! * `Image` — handled by the editor's embedded image settings; a text paste
//!   falls back to `Rich`.

use frust_markdown_editor::{EditorState, Mode};
use markdown_editor_core::doc::{Block, Leaf, Pos, Selection};
use markdown_editor_core::editor::{EditKind, Snapshot};

use crate::model::PasteMode;

/// Handles a text paste that arrived as `EditCommand::Paste(text)`.
///
/// Returns `true` when the paste was consumed here. `false` means the caller
/// should forward the original action to [`EditorState::update`] (the
/// editor's own plain-text insertion).
pub fn handle_text_paste(ed: &mut EditorState, text: &str, mode: PasteMode) -> bool {
    if ed.current_mode() != Mode::Wysiwyg || ed.is_read_only() {
        return false;
    }
    match mode {
        PasteMode::Plain => false,
        PasteMode::Markdown => insert_markdown_blocks(ed, text),
        PasteMode::Rich | PasteMode::Image => {
            if let Some(html) = crate::win::clipboard_html() {
                let md = crate::htmlmd::html_to_markdown(&html);
                if !md.trim().is_empty() && insert_markdown_blocks(ed, &md) {
                    return true;
                }
            }
            false
        }
    }
}

/// Inserts `markdown` at the caret as parsed blocks, replacing any selection.
/// Keeps the undo history usable. Returns whether the document changed.
pub fn insert_markdown_blocks(ed: &mut EditorState, markdown: &str) -> bool {
    if markdown.trim().is_empty() {
        return false;
    }
    let temp = EditorState::with_markdown(markdown);
    let pasted: Vec<Block> = temp.doc.blocks.clone();
    if pasted.is_empty() {
        return false;
    }

    // Undo snapshot of the state before the paste.
    let prev = Snapshot {
        doc: ed.doc.clone(),
        sel: ed.sel,
    };
    ed.undo.push(prev);
    if ed.undo.len() > 300 {
        ed.undo.remove(0);
    }
    ed.redo.clear();
    ed.last_edit = EditKind::Other;

    let (a, b) = ed.sel.range();
    let caret = ed.doc.delete_range(a, b);
    let bi = caret.block;
    let off = caret.offset;

    let is_plain_para = |block: &Block| -> bool {
        block.leaf == Leaf::Paragraph && block.containers.is_empty()
    };

    // A single paragraph pastes inline: keep the current paragraph and its
    // style, only inserting the characters (with their inline styles).
    if pasted.len() == 1 && is_plain_para(&pasted[0]) {
        let first = &pasted[0];
        let mut pos = Pos::new(bi, off);
        for (ch, style) in first.chars.iter().zip(first.styles.iter()) {
            pos = ed.doc.insert_char(pos, *ch, style);
        }
        finish_edit(ed, pos);
        return true;
    }

    let head = ed.doc.blocks[bi].clone();
    let head_empty_para = is_plain_para(&head) && head.chars.is_empty();

    let caret_pos;
    if head_empty_para {
        // An empty paragraph is replaced by the pasted blocks.
        let count = pasted.len();
        ed.doc.blocks.splice(bi..=bi, pasted.iter().cloned());
        let last = bi + count - 1;
        caret_pos = Pos::new(last, ed.doc.blocks[last].len());
    } else {
        // Split the block at the caret: [head | tail]. The tail keeps the
        // block's container (list item, quote) like Enter does.
        let tail_pos = ed.doc.split_block(caret);
        let insert_at = bi + 1;
        let mut start = 0usize;

        let head_is_plain = is_plain_para(&ed.doc.blocks[bi]);
        if head_is_plain && is_plain_para(&pasted[0]) {
            // The first pasted paragraph continues the current paragraph.
            let first = &pasted[0];
            ed.doc.blocks[bi].chars.extend(first.chars.iter().copied());
            ed.doc.blocks[bi].styles.extend(first.styles.iter().cloned());
            start = 1;
        }

        let extra: Vec<Block> = pasted[start..].to_vec();
        let extra_count = extra.len();
        for (k, block) in extra.into_iter().enumerate() {
            ed.doc.blocks.insert(insert_at + k, block);
        }
        // Drop the trailing empty paragraph produced by the split when it
        // carries no text: it would show as a blank line after the paste.
        let tail_idx = tail_pos.block + extra_count;
        if tail_idx < ed.doc.blocks.len() {
            let tail = &ed.doc.blocks[tail_idx];
            let tail_empty_para = tail.leaf == Leaf::Paragraph && tail.chars.is_empty();
            let prev_same = tail_idx > 0
                && ed.doc.blocks[tail_idx - 1].containers == tail.containers;
            if tail_empty_para && (tail.containers.is_empty() || prev_same) {
                ed.doc.blocks.remove(tail_idx);
            }
        }
        if extra_count > 0 {
            let last = insert_at + extra_count - 1;
            caret_pos = Pos::new(last, ed.doc.blocks[last].len());
        } else {
            caret_pos = Pos::new(bi, ed.doc.blocks[bi].len());
        }
    }
    finish_edit(ed, caret_pos);
    true
}

fn finish_edit(ed: &mut EditorState, caret: Pos) {
    ed.sel = Selection::caret(ed.doc.clamp(caret));
    ed.dirty = true;
    ed.revision += 1;
    ed.reset_transient();
    ed.relayout();
    ed.touch();
}
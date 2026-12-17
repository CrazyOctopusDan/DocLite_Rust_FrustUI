use super::*;
use crate::doc::ColumnAlign;
use crate::extension::{BlockRenderer, Frame, Rectangle, RenderRequest, Size};
use crate::features::Features;
use crate::images::{ImageRejection, ImageSettings, PastedImage};
use crate::layout::Decor;
use crate::markdown::{parse, serialize};
use crate::{Effect, Paper};

fn round(doc: &Document) -> String {
    serialize(doc)
}

/// A 1×1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
    0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

#[test]
fn tab_nests_and_shift_tab_unnests_list_items() {
    let mut doc = parse("- a\n- b\n- c\n");
    assert!(nest_item(&mut doc, 1));
    assert_eq!(round(&doc), "- a\n  - b\n- c\n");
    assert!(nest_item(&mut doc, 2));
    assert_eq!(round(&doc), "- a\n  - b\n  - c\n");
    assert!(unnest_item(&mut doc, 1));
    assert_eq!(round(&doc), "- a\n- b\n  - c\n");
    assert!(unnest_item(&mut doc, 0));
    assert_eq!(round(&doc), "a\n\n- b\n  - c\n");
}

#[test]
fn first_item_cannot_be_nested() {
    let mut doc = parse("- a\n- b\n");
    assert!(!nest_item(&mut doc, 0));
}

#[test]
fn ribbon_commands_format_selection_and_toggle_lists() {
    let mut editor = EditorCore::with_markdown("hello world\n");
    editor.execute(Command::Focus);
    editor.execute(Command::SelectAll);
    editor.execute(Command::ToggleBold);
    assert_eq!(editor.markdown(), "**hello world**\n");
    editor.execute(Command::ToggleBold);
    assert_eq!(editor.markdown(), "hello world\n");
    editor.execute(Command::SelectAll);
    editor.execute(Command::ToggleItalic);
    assert_eq!(editor.markdown(), "*hello world*\n");

    let mut editor = EditorCore::with_markdown("item\n");
    editor.execute(Command::Focus);
    editor.execute(Command::SetBlock(BlockKind::Bullet));
    assert_eq!(editor.markdown(), "- item\n");
    editor.execute(Command::SetBlock(BlockKind::Bullet));
    assert_eq!(editor.markdown(), "item\n");
}

#[test]
fn indent_and_outdent_from_mid_line_apply_to_the_list_item() {
    let mut editor = EditorCore::with_markdown("- a\n- b\n");
    editor.execute(Command::Focus);
    editor.sel = Selection::caret(Pos::new(1, 1));
    editor.execute(Command::Indent);
    assert_eq!(editor.markdown(), "- a\n  - b\n");
    editor.execute(Command::Outdent);
    assert_eq!(editor.markdown(), "- a\n- b\n");

    let mut editor = EditorCore::with_markdown("- a\n- b\n");
    editor.execute(Command::Focus);
    editor.sel = Selection::caret(Pos::new(0, 1));
    editor.execute(Command::Indent);
    assert_eq!(editor.markdown(), "- a\n- b\n");
}

#[test]
fn enter_in_list_creates_new_item() {
    let mut doc = parse("- ab\n");
    let pos = doc.split_block(Pos::new(0, 1));
    assert_eq!(pos, Pos::new(1, 0));
    assert_eq!(round(&doc), "- a\n- b\n");
}

#[test]
fn enter_in_task_creates_unchecked_task() {
    let mut doc = parse("- [x] ab\n");
    doc.split_block(Pos::new(0, 1));
    assert_eq!(round(&doc), "- [x] a\n- [ ] b\n");
}

#[test]
fn nesting_keeps_task_state() {
    let mut doc = parse("- [ ] a\n- [x] b\n");
    assert!(nest_item(&mut doc, 1));
    assert_eq!(round(&doc), "- [ ] a\n  - [x] b\n");
    assert!(unnest_item(&mut doc, 1));
    assert_eq!(round(&doc), "- [ ] a\n- [x] b\n");
}

#[test]
fn wrap_and_join_lists_and_quotes() {
    let mut doc = parse("- a\n\nb\n");
    wrap_list(&mut doc, 1, 1, false, 1, None);
    assert_eq!(round(&doc), "- a\n- b\n");
    let mut doc = parse("x\n\ny\n");
    wrap_quote(&mut doc, 0, 1);
    assert_eq!(round(&doc), "> x\n>\n> y\n");
    let mut doc = parse("x\n");
    wrap_list(&mut doc, 0, 0, false, 1, Some(false));
    assert_eq!(round(&doc), "- [ ] x\n");
}

#[test]
fn toggle_task_state() {
    let mut doc = parse("- [ ] a\n");
    doc.set_task(0, 0, Some(true));
    assert_eq!(round(&doc), "- [x] a\n");
    doc.set_task(0, 0, None);
    assert_eq!(round(&doc), "- a\n");
}

fn insert(editor: &mut EditorCore, bytes: &[u8]) -> Vec<Event> {
    editor
        .execute(Command::InsertImage {
            bytes: bytes.to_vec(),
            name: Some("photo.png".into()),
        })
        .events
}

fn pasted(events: &[Event]) -> PastedImage {
    events
        .iter()
        .find_map(|event| match event {
            Event::ImagePasted(image) => Some(image.clone()),
            _ => None,
        })
        .expect("no ImagePasted event")
}

#[test]
fn disabled_images_are_rejected() {
    let mut editor = EditorCore::with_markdown("text");
    let events = insert(&mut editor, PNG);
    assert!(events.contains(&Event::ImageRejected {
        source: ImageSource::Insert,
        reason: ImageRejection::Disabled,
    }));
    assert_eq!(editor.markdown(), "text\n");
}

#[test]
fn embedded_images_become_data_urls() {
    let mut editor = EditorCore::with_markdown("").images(ImageSettings::embed());
    insert(&mut editor, PNG);
    let markdown = editor.markdown();
    assert!(markdown.starts_with("![photo](data:image/png;base64,iVBORw0KGgo"));
}

#[test]
fn embedded_images_are_short_in_source_mode() {
    let url = format!("data:image/png;base64,{}", "A".repeat(500));
    let text = format!("x ![a]({url}) y\n");
    let mut editor = EditorCore::with_markdown(&text);
    editor.set_mode(Mode::Source);
    let line = editor.doc.blocks[0].text();
    assert_eq!(line, "x ![a](data:image/png;embedded,1) y");
    assert_eq!(editor.markdown(), text);
    editor.set_mode(Mode::Wysiwyg);
    assert_eq!(editor.markdown(), text);
    // Switching again keeps the same number.
    editor.set_mode(Mode::Source);
    assert_eq!(editor.doc.blocks[0].text(), line);
}

#[test]
fn delegated_images_are_resolved_or_cancelled() {
    let mut editor = EditorCore::with_markdown("").images(ImageSettings::delegate());
    let image = pasted(&insert(&mut editor, PNG));
    assert_eq!(image.mime, "image/png");
    assert_eq!(image.extension(), "png");
    assert_eq!(image.file_name(), "photo.png");
    assert_eq!(editor.markdown(), "\n");
    assert_eq!(editor.pending_images(), 1);

    editor.execute(Command::ResolveImage {
        id: image.id,
        url: "assets/photo.png".into(),
        alt: "A photo".into(),
    });
    assert_eq!(editor.markdown(), "![A photo](assets/photo.png)\n");
    assert_eq!(editor.pending_images(), 0);

    editor.execute(Command::Undo);
    editor.execute(Command::Redo);
    assert_eq!(editor.markdown(), "![A photo](assets/photo.png)\n");

    let second = pasted(&insert(&mut editor, PNG));
    editor.execute(Command::CancelImage { id: second.id });
    assert_eq!(editor.markdown(), "![A photo](assets/photo.png)\n");
}

#[test]
fn delegated_images_in_source_mode() {
    let mut editor = EditorCore::with_markdown("a")
        .images(ImageSettings::delegate())
        .mode(Mode::Source);
    editor.execute(Command::SelectAll);
    editor.execute(Command::InsertText("x ".into()));
    let image = pasted(&insert(&mut editor, PNG));
    assert_eq!(editor.markdown(), "x ");
    editor.execute(Command::ResolveImage {
        id: image.id,
        url: "a.png".into(),
        alt: String::new(),
    });
    assert_eq!(editor.markdown(), "x ![](a.png)");
}

#[test]
fn rejects_unknown_types_and_large_images() {
    let mut editor = EditorCore::new().images(ImageSettings::embed().max_bytes(10));
    let events = insert(&mut editor, b"%PDF-1.7");
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ImageRejected {
            reason: ImageRejection::UnsupportedType(_),
            ..
        }
    )));
    let events = insert(&mut editor, PNG);
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ImageRejected {
            reason: ImageRejection::TooLarge { .. },
            ..
        }
    )));
}

#[test]
fn image_button_requests_an_image() {
    let mut editor = EditorCore::new().images(ImageSettings::embed());
    let events = editor.execute(Command::RequestImage).events;
    assert!(events.contains(&Event::ImageRequested));
}

#[test]
fn insert_table_and_type_in_cells() {
    let mut editor = EditorCore::with_markdown("intro\n");
    editor.sel = Selection::caret(Pos::new(0, 5));
    editor.execute(Command::InsertTable {
        rows: 2,
        columns: 2,
    });
    assert_eq!(editor.sel.head, Pos::new(1, 0));
    editor.execute(Command::InsertText("a".into()));
    editor.execute(Command::Indent);
    editor.execute(Command::InsertText("b".into()));
    editor.execute(Command::Indent);
    editor.execute(Command::InsertText("1\n2".into()));
    assert_eq!(
        editor.markdown(),
        "intro\n\n| a   | b   |\n| --- | --- |\n| 1 2 |     |\n"
    );
    assert_eq!(
        editor.doc.plain_text(Pos::new(1, 0), Pos::new(4, 0)),
        "a\tb\n1 2\t"
    );
}

#[test]
fn tab_moves_between_cells_and_adds_rows() {
    let mut editor = EditorCore::with_markdown("| a |\n| - |\n| 1 |\n");
    editor.sel = Selection::caret(Pos::new(1, 1));
    editor.execute(Command::Indent);
    assert_eq!(editor.doc.blocks.len(), 3);
    assert_eq!(editor.sel, Selection::caret(Pos::new(2, 0)));
    editor.execute(Command::Outdent);
    assert_eq!(
        editor.sel,
        Selection {
            anchor: Pos::new(1, 0),
            head: Pos::new(1, 1),
        }
    );
}

#[test]
fn enter_moves_down_adds_rows_and_leaves_the_table() {
    let mut editor = EditorCore::with_markdown("| a | b |\n| - | - |\n| 1 | 2 |\n");
    editor.sel = Selection::caret(Pos::new(1, 1));
    let _ = editor.enter(false);
    assert_eq!(editor.sel.head, Pos::new(3, 1));
    let _ = editor.enter(false);
    assert_eq!(editor.doc.blocks.len(), 6);
    assert_eq!(editor.sel.head, Pos::new(5, 0));
    let _ = editor.enter(false);
    assert_eq!(editor.doc.blocks.len(), 5);
    assert_eq!(editor.doc.blocks[4].leaf, Leaf::Paragraph);
    assert_eq!(editor.sel.head, Pos::new(4, 0));
    editor.execute(Command::InsertText("after".into()));
    assert_eq!(
        editor.markdown(),
        "| a   | b   |\n| --- | --- |\n| 1   | 2   |\n\nafter\n"
    );
}

#[test]
fn typing_a_header_row_creates_a_table() {
    let mut editor = EditorCore::new();
    editor.execute(Command::InsertText("| Name | Age |".into()));
    let _ = editor.enter(false);
    assert_eq!(editor.sel.head, Pos::new(2, 0));
    editor.execute(Command::InsertText("Ann".into()));
    assert_eq!(
        editor.markdown(),
        "| Name | Age |\n| ---- | --- |\n| Ann  |     |\n"
    );
}

#[test]
fn backspace_and_delete_keep_cells() {
    let mut editor = EditorCore::with_markdown("| a | b |\n| - | - |\n\nx\n");
    editor.sel = Selection::caret(Pos::new(1, 0));
    let _ = editor.backspace(false);
    assert_eq!(editor.doc.blocks.len(), 3);
    editor.sel = Selection::caret(Pos::new(0, 1));
    let _ = editor.delete_forward(false);
    assert_eq!(editor.doc.blocks[0].text(), "a");
    // At the start of the paragraph after the table: into the last cell.
    editor.sel = Selection::caret(Pos::new(2, 0));
    let _ = editor.backspace(false);
    assert_eq!(editor.sel.head, Pos::new(1, 1));
    assert_eq!(editor.markdown(), "| a   | b   |\n| --- | --- |\n\nx\n");
    // Block kinds that would split the table do nothing.
    editor.sel = Selection::caret(Pos::new(0, 0));
    editor.execute(Command::SetBlock(BlockKind::Bullet));
    editor.execute(Command::SetBlock(BlockKind::Heading(1)));
    editor.execute(Command::InsertRule);
    assert_eq!(editor.markdown(), "| a   | b   |\n| --- | --- |\n\nx\n");
}

#[test]
fn deleting_across_a_table() {
    let mut doc = parse("before\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\nafter\n");
    let pos = doc.delete_range(Pos::new(2, 0), Pos::new(5, 2));
    assert_eq!(pos, Pos::new(2, 0));
    assert_eq!(
        round(&doc),
        "before\n\n| a   |     |\n| --- | --- |\n|     |     |\n\nter\n"
    );

    let mut doc = parse("before\n\n| a | b |\n| - | - |\n\nafter\n");
    let pos = doc.delete_range(Pos::new(0, 3), Pos::new(3, 2));
    assert_eq!(pos, Pos::new(0, 3));
    assert_eq!(round(&doc), "befter\n");
}

#[test]
fn row_and_column_commands() {
    let mut editor = EditorCore::with_markdown("| a | b |\n| - | - |\n| 1 | 2 |\n");
    editor.sel = Selection::caret(Pos::new(0, 0));
    editor.execute(Command::SetColumnAlign(ColumnAlign::Center));
    assert_eq!(editor.formatting().column_align, Some(ColumnAlign::Center));
    editor.execute(Command::InsertColumn { right: true });
    editor.execute(Command::InsertRow { below: false });
    assert_eq!(
        editor.markdown(),
        "|     |     |     |\n| :-: | --- | --- |\n| a   |     | b   |\n| 1   |     | 2   |\n"
    );
    editor.execute(Command::DeleteRow);
    editor.execute(Command::DeleteColumn);
    assert_eq!(
        editor.markdown(),
        "| a   | b   |\n| :-: | --- |\n| 1   | 2   |\n"
    );
    editor.execute(Command::Undo);
    editor.execute(Command::DeleteTable);
    assert_eq!(editor.markdown(), "\n");
    assert!(!editor.formatting().table);
}

#[test]
fn table_layout_and_navigation() {
    let editor = EditorCore::with_markdown("| a | b |\n| - | - |\n| 1 | 2 |\n\nend\n");
    let layout = editor.layout.borrow();
    let (ax, ay, _) = layout.caret(Pos::new(0, 0)).unwrap();
    let (bx, by, _) = layout.caret(Pos::new(1, 0)).unwrap();
    let (_, y1, _) = layout.caret(Pos::new(2, 0)).unwrap();
    assert_eq!(ay, by);
    assert!(bx > ax);
    assert!(y1 > ay);
    assert_eq!(layout.hit(bx + 1.0, by + 1.0).block, 1);
    assert_eq!(layout.vertical(Pos::new(1, 0), bx, 1), Some(Pos::new(3, 0)));
    assert_eq!(
        layout.vertical(Pos::new(3, 0), bx, 1).map(|p| p.block),
        Some(4)
    );
    assert_eq!(
        layout.vertical(Pos::new(4, 0), ax, -1).map(|p| p.block),
        Some(2)
    );
}

#[test]
fn insert_table_in_source_mode() {
    let mut editor = EditorCore::with_markdown("x").mode(Mode::Source);
    editor.execute(Command::InsertTable {
        rows: 2,
        columns: 2,
    });
    assert_eq!(
        editor.markdown(),
        "x\n\n|     |     |\n| --- | --- |\n|     |     |\n"
    );
}

#[test]
fn scrolling_is_clamped() {
    let text = "line\n\n".repeat(400);
    let mut editor = EditorCore::with_markdown(&text);
    editor.update(Input::ScrollBy { dx: 0.0, dy: 500.0 });
    assert_eq!(editor.scroll_y, 500.0);
    editor.update(Input::ScrollBy {
        dx: 0.0,
        dy: -9999.0,
    });
    assert_eq!(editor.scroll_y, 0.0);
    editor.update(Input::ScrollTo {
        x: None,
        y: Some(1.0e9),
    });
    assert_eq!(editor.scroll_y, editor.max_scroll().1);
}

fn type_text(editor: &mut EditorCore, text: &str) {
    for c in text.chars() {
        editor.execute(Command::InsertText(c.to_string()));
    }
}

#[test]
fn disabled_features_are_not_created() {
    let mut editor = EditorCore::new().features(Features::COMMONMARK);
    type_text(&mut editor, "| a | b |");
    let _ = editor.enter(false);
    type_text(&mut editor, "- [ ] x");
    editor.execute(Command::InsertTable {
        rows: 2,
        columns: 2,
    });
    editor.execute(Command::SetBlock(BlockKind::Task));
    editor.execute(Command::SelectAll);
    editor.execute(Command::ToggleStrike);
    assert_eq!(editor.markdown(), "\\| a \\| b \\|\n\n- \\[ \\] x\n");
    assert!(!Features::COMMONMARK.allows(&Command::ToggleChecked));
    assert!(Features::COMMONMARK.allows(&Command::ToggleBold));
}

#[test]
fn switching_features_reads_the_document_again() {
    let mut editor = EditorCore::with_markdown("- [x] done ~~old~~\n\n| a |\n| - |\n");
    editor.set_features(Features {
        task_lists: false,
        tables: false,
        ..Features::ALL
    });
    // The table is written (padded) first, then read as text.
    assert_eq!(
        editor.markdown(),
        "- \\[x\\] done ~~old~~\n\n\\| a   \\|\n\\| --- \\|\n"
    );
    assert!(!editor.formatting().table);
}

/// Draws ```` ```box ```` blocks as a 100 × 50 box.
struct Boxes;

impl BlockRenderer for Boxes {
    fn languages(&self) -> Vec<String> {
        vec!["box".into()]
    }

    fn measure(&self, request: &RenderRequest<'_>) -> Option<Size> {
        (request.code != "invalid").then(|| Size::new(100.0, 50.0))
    }

    fn draw(&self, _: &mut Frame, _: Rectangle, _: &RenderRequest<'_>) {}
}

fn rendered(editor: &EditorCore, block: usize) -> bool {
    let layout = editor.layout.borrow();
    let custom = layout
        .decor
        .iter()
        .any(|decor| matches!(decor, Decor::Custom { block: b, .. } if *b == block));
    let lines: Vec<_> = layout
        .lines
        .iter()
        .filter(|line| line.block == block)
        .collect();
    if custom {
        assert_eq!(lines.len(), 1);
        assert_eq!((lines[0].end, lines[0].height), (0, 50.0));
    }
    custom
}

#[test]
fn rendered_blocks_show_code_while_editing() {
    let text = "intro\n\n```box\nx\n```\n\n```box\ninvalid\n```\n\nend\n";
    let mut editor = EditorCore::with_markdown(text).block_renderer(Boxes);
    assert!(editor.code_languages().contains(&"box".to_string()));
    assert!(rendered(&editor, 1));
    assert!(!rendered(&editor, 2), "the renderer declined");

    // A click on the block puts the caret in it and shows the code.
    let (x, y) = {
        let layout = editor.layout.borrow();
        let line = layout.lines.iter().find(|line| line.block == 1).unwrap();
        (line.xs[0] + 10.0, line.y + 10.0)
    };
    editor.update(Input::Press { x, y, clicks: 1 });
    assert_eq!(editor.sel.head.block, 1);
    assert!(!rendered(&editor, 1));

    editor.execute(Command::InsertText("y".into()));
    editor.update(Input::Key(
        Key::Named(Named::ArrowDown),
        Modifiers::empty(),
        None,
    ));
    assert_ne!(editor.sel.head.block, 1);
    assert!(rendered(&editor, 1));
    assert_eq!(
        editor.markdown(),
        "intro\n\n```box\nyx\n```\n\n```box\ninvalid\n```\n\nend\n"
    );

    // Source mode shows the Markdown.
    editor.set_mode(Mode::Source);
    assert!(!rendered(&editor, 2));
}

#[test]
fn end_moves_to_the_end_of_the_line() {
    let end = |text: &str, mode: Mode| {
        let mut editor = EditorCore::with_markdown(text);
        editor.set_mode(mode);
        let (x, y) = {
            let layout = editor.layout.borrow();
            (layout.lines[0].xs[0], layout.lines[0].y + 1.0)
        };
        editor.update(Input::Press { x, y, clicks: 1 });
        editor.update(Input::Key(Key::Named(Named::End), Modifiers::empty(), None));
        editor.sel.head
    };
    assert_eq!(end("hello world\n", Mode::Wysiwyg), Pos::new(0, 11));
    assert_eq!(end("hello world\n", Mode::Source), Pos::new(0, 11));
    // A hard break ends the line before the break.
    assert_eq!(end("a  \nbreak line\n", Mode::Wysiwyg), Pos::new(0, 1));
    // Wrapped lines end before the space they break at.
    assert_eq!(end(&"word ".repeat(80), Mode::Wysiwyg), Pos::new(0, 74));
}

/// Document coordinates inside the character at `pos`.
fn point_at(editor: &EditorCore, pos: Pos) -> (f32, f32) {
    let (x, y, height) = editor.layout.borrow().caret(pos).unwrap();
    (x + 1.0, y + height / 2.0)
}

fn right_click(editor: &mut EditorCore, pos: Pos) {
    let (x, y) = point_at(editor, pos);
    editor.update(Input::ContextMenu {
        at: crate::geometry::Point::new(5.0, 5.0),
        x,
        y,
    });
}

#[test]
fn right_click_in_the_selection_keeps_it() {
    let mut editor = EditorCore::with_markdown("hello world\n");
    let selection = Selection {
        anchor: Pos::new(0, 0),
        head: Pos::new(0, 5),
    };
    editor.sel = selection;
    right_click(&mut editor, Pos::new(0, 2));
    assert_eq!(editor.sel, selection);
    assert!(editor.context_menu.is_some());
    assert!(editor.focused);

    // A menu entry runs its command and closes the menu.
    editor.execute(Command::ToggleBold);
    assert!(editor.context_menu.is_none());
    assert_eq!(editor.markdown(), "**hello** world\n");
}

#[test]
fn right_click_outside_the_selection_moves_the_caret() {
    let mut editor = EditorCore::with_markdown("hello world\n");
    editor.sel = Selection {
        anchor: Pos::new(0, 0),
        head: Pos::new(0, 3),
    };
    right_click(&mut editor, Pos::new(0, 8));
    assert_eq!(editor.sel, Selection::caret(Pos::new(0, 8)));
    assert!(editor.context_menu.is_some());
}

#[test]
fn escape_closes_the_menu_only() {
    let mut editor = EditorCore::with_markdown("hello world\n");
    let selection = Selection {
        anchor: Pos::new(0, 0),
        head: Pos::new(0, 5),
    };
    editor.sel = selection;
    right_click(&mut editor, Pos::new(0, 1));
    let escape = Key::Named(Named::Escape);
    editor.update(Input::Key(escape.clone(), Modifiers::empty(), None));
    assert!(editor.context_menu.is_none());
    assert_eq!(editor.sel, selection);
    // Without a menu, Escape collapses the selection as before.
    editor.update(Input::Key(escape, Modifiers::empty(), None));
    assert_eq!(editor.sel, Selection::caret(Pos::new(0, 5)));
}

#[test]
fn scrolling_and_clicking_close_the_menu() {
    let mut editor = EditorCore::with_markdown("hello world\n");
    right_click(&mut editor, Pos::new(0, 1));
    editor.update(Input::Blink);
    assert!(editor.context_menu.is_some());
    editor.update(Input::ScrollBy { dx: 0.0, dy: 10.0 });
    assert!(editor.context_menu.is_none());

    right_click(&mut editor, Pos::new(0, 1));
    let (x, y) = point_at(&editor, Pos::new(0, 3));
    editor.update(Input::Press { x, y, clicks: 1 });
    assert!(editor.context_menu.is_none());
}

#[test]
fn right_click_in_a_table_cell_then_insert_column_left() {
    let mut editor = EditorCore::with_markdown("| a | b |\n| - | - |\n| 1 | 2 |\n");
    right_click(&mut editor, Pos::new(1, 0));
    assert_eq!(editor.sel.head.block, 1);
    editor.execute(Command::InsertColumn { right: false });
    assert_eq!(
        editor.markdown(),
        "| a   |     | b   |\n| --- | --- | --- |\n| 1   |     | 2   |\n"
    );
}

fn select(editor: &mut EditorCore, anchor: Pos, head: Pos) {
    editor.sel = Selection { anchor, head };
}

fn link_dialog(editor: &mut EditorCore) -> &LinkDialog {
    editor.update(Input::LinkDialog);
    editor.link_dialog.as_ref().expect("dialog is open")
}

#[test]
fn link_dialog_links_the_selection() {
    let mut editor = EditorCore::with_markdown("hello world\n");
    select(&mut editor, Pos::new(0, 0), Pos::new(0, 5));
    let dialog = link_dialog(&mut editor);
    assert_eq!(dialog.text.as_deref(), Some("hello"));
    assert!(!dialog.editing);
    assert_eq!(editor.link_url.as_deref(), Some("https://"));
    editor.update(Input::LinkUrl("https://example.org".into()));
    editor.update(Input::LinkApply);
    assert!(editor.link_dialog.is_none());
    assert!(editor.link_url.is_none());
    assert_eq!(editor.markdown(), "[hello](https://example.org) world\n");
}

#[test]
fn link_dialog_changes_the_text_to_display() {
    let mut editor = EditorCore::with_markdown("**hello** world\n");
    select(&mut editor, Pos::new(0, 0), Pos::new(0, 5));
    link_dialog(&mut editor);
    editor.update(Input::LinkText("hi there".into()));
    editor.update(Input::LinkUrl("https://example.org".into()));
    editor.update(Input::LinkApply);
    assert_eq!(
        editor.markdown(),
        "[**hi there**](https://example.org) world\n"
    );
    editor.execute(Command::Undo);
    assert_eq!(editor.markdown(), "**hello** world\n");
}

#[test]
fn link_dialog_edits_and_removes_a_link() {
    let mut editor = EditorCore::with_markdown("[hello](https://a.org) world\n");
    select(&mut editor, Pos::new(0, 1), Pos::new(0, 3));
    let dialog = link_dialog(&mut editor);
    assert!(dialog.editing);
    // The word at the caret is not widened, the selection is used as is.
    assert_eq!(dialog.text.as_deref(), Some("el"));
    assert_eq!(editor.link_url.as_deref(), Some("https://a.org"));

    select(&mut editor, Pos::new(0, 0), Pos::new(0, 5));
    link_dialog(&mut editor);
    editor.update(Input::LinkUrl("https://b.org".into()));
    editor.update(Input::LinkApply);
    assert_eq!(editor.markdown(), "[hello](https://b.org) world\n");

    select(&mut editor, Pos::new(0, 0), Pos::new(0, 5));
    link_dialog(&mut editor);
    editor.update(Input::LinkRemove);
    assert_eq!(editor.markdown(), "hello world\n");
}

#[test]
fn link_dialog_cancel_changes_nothing() {
    let mut editor = EditorCore::with_markdown("hello world\n");
    select(&mut editor, Pos::new(0, 0), Pos::new(0, 5));
    link_dialog(&mut editor);
    editor.update(Input::LinkUrl("https://example.org".into()));
    editor.update(Input::LinkCancel);
    assert!(editor.link_dialog.is_none());
    assert!(editor.link_url.is_none());
    assert_eq!(editor.markdown(), "hello world\n");
    assert!(!editor.can_undo());
}

#[test]
fn link_dialog_keeps_text_it_cannot_retype() {
    let mut editor = EditorCore::with_markdown("one\n\ntwo\n");
    select(&mut editor, Pos::new(0, 1), Pos::new(1, 2));
    assert!(link_dialog(&mut editor).text.is_none());
    editor.update(Input::LinkText("ignored".into()));
    editor.update(Input::LinkUrl("https://example.org".into()));
    editor.update(Input::LinkApply);
    assert_eq!(
        editor.markdown(),
        "o[ne](https://example.org)\n\n[tw](https://example.org)o\n"
    );
}

#[test]
fn link_dialog_without_text_inserts_the_address() {
    let mut editor = EditorCore::with_markdown("");
    assert_eq!(link_dialog(&mut editor).text.as_deref(), Some(""));
    editor.update(Input::LinkUrl("https://example.org".into()));
    editor.update(Input::LinkApply);
    // Text equal to the address is written as an autolink.
    assert_eq!(editor.markdown(), "<https://example.org>\n");
}

#[test]
fn link_dialog_in_source_mode_writes_markdown() {
    let mut editor = EditorCore::with_markdown("hello\n").mode(Mode::Source);
    select(&mut editor, Pos::new(0, 0), Pos::new(0, 5));
    editor.update(Input::LinkDialog);
    assert!(editor.link_dialog.is_none());
    assert_eq!(editor.markdown(), "[hello](https://)\n");
}

#[test]
fn drag_after_double_click_keeps_the_whole_word() {
    let mut editor = EditorCore::with_markdown("a CommonMark editor\n");
    let at = |editor: &EditorCore, offset: usize| {
        let layout = editor.layout.borrow();
        let line = &layout.lines[0];
        (line.xs[offset] + 1.0, line.y + 1.0)
    };
    let (x, y) = at(&editor, 5);
    editor.update(Input::Press { x, y, clicks: 2 });
    assert_eq!(editor.sel.range(), (Pos::new(0, 2), Pos::new(0, 12)));

    // A slight movement while the button is down keeps the word.
    let (x, y) = at(&editor, 6);
    editor.update(Input::Drag { x, y });
    assert_eq!(editor.sel.range(), (Pos::new(0, 2), Pos::new(0, 12)));

    // Dragging further extends by whole words.
    let (x, y) = at(&editor, 15);
    editor.update(Input::Drag { x, y });
    assert_eq!(editor.sel.range(), (Pos::new(0, 2), Pos::new(0, 19)));
    let (x, y) = at(&editor, 0);
    editor.update(Input::Drag { x, y });
    assert_eq!(editor.sel.range(), (Pos::new(0, 0), Pos::new(0, 12)));
}

#[test]
fn dragging_a_selection_to_the_edges_scrolls_along() {
    let text = "line\n\n".repeat(400);
    let mut editor = EditorCore::with_markdown(&text);
    let height = editor.viewport.get().height;
    editor.update(Input::Press {
        x: 100.0,
        y: 100.0,
        clicks: 1,
    });

    // The pointer stays at the bottom edge while the page moves below it.
    for _ in 0..20 {
        let y = editor.scroll_y + height - 5.0;
        editor.update(Input::Drag { x: 100.0, y });
    }
    let bottom = editor.scroll_y;
    assert!(bottom > 100.0, "scrolled down to {bottom}");
    let (_, caret, line) = editor.layout.borrow().caret(editor.sel.head).unwrap();
    assert!(caret >= bottom && caret + line <= bottom + height);

    // And back up at the top edge, with the selection still growing.
    for _ in 0..5 {
        let y = editor.scroll_y + 5.0;
        editor.update(Input::Drag { x: 100.0, y });
    }
    assert!(
        editor.scroll_y < bottom,
        "scrolled up to {}",
        editor.scroll_y
    );
    assert_ne!(editor.sel.anchor, editor.sel.head);
}

#[test]
fn a_shaky_click_near_the_edge_does_not_scroll() {
    let text = "line\n\n".repeat(400);
    let mut editor = EditorCore::with_markdown(&text);
    let height = editor.viewport.get().height;
    let y = {
        let layout = editor.layout.borrow();
        let line = layout
            .lines
            .iter()
            .rfind(|line| line.y + line.height / 2.0 < height - 1.0)
            .unwrap();
        line.y + line.height / 2.0
    };
    assert!(y > height - 24.0 - 40.0, "a line close to the edge: {y}");
    editor.update(Input::Press {
        x: 100.0,
        y,
        clicks: 1,
    });
    editor.update(Input::Drag { x: 101.0, y });
    assert_eq!(editor.scroll_y, 0.0);
}

#[test]
fn extending_by_a_long_block_does_not_jump_to_its_end() {
    let text = format!("{}\n", "word ".repeat(6000));
    let mut editor = EditorCore::with_markdown(&text);
    assert!(editor.max_scroll().1 > 0.0, "the block overflows");
    editor.update(Input::Press {
        x: 100.0,
        y: 60.0,
        clicks: 3,
    });
    editor.update(Input::Drag { x: 104.0, y: 60.0 });
    assert_eq!(editor.scroll_y, 0.0);

    // Dragging on through the block still follows the pointer.
    let height = editor.viewport.get().height;
    for _ in 0..10 {
        let y = editor.scroll_y + height - 5.0;
        editor.update(Input::Drag { x: 100.0, y });
    }
    assert!(editor.scroll_y > 0.0);
}

#[test]
fn read_only_ignores_every_edit() {
    let text = "# Title\n\n- [ ] task\n\nsome **bold** text\n";
    let mut editor = EditorCore::with_markdown(text).read_only(true);
    assert!(editor.is_read_only());
    let before = editor.markdown();
    let (x, y) = point_at(&editor, Pos::new(2, 2));
    editor.update(Input::Press { x, y, clicks: 1 });
    assert!(editor.is_focused(), "a click still places the caret");

    let none = Modifiers::empty();
    let command = Modifiers::COMMAND;
    let inputs = [
        Input::Key(Key::Character("x".into()), none, Some("x".into())),
        Input::Key(Key::Named(Named::Backspace), none, None),
        Input::Key(Key::Named(Named::Backspace), command, None),
        Input::Key(Key::Named(Named::Delete), none, None),
        Input::Key(Key::Named(Named::Enter), none, None),
        Input::Key(Key::Named(Named::Enter), command, None),
        Input::Key(Key::Named(Named::Tab), none, None),
        Input::Key(Key::Character("b".into()), command, None),
        Input::Key(Key::Character("x".into()), command, None),
        Input::Key(Key::Character("v".into()), command, None),
        Input::Compose("ab".into()),
        Input::Commit("ab".into()),
        Input::Paste(Some("pasted".into())),
        Input::LinkDialog,
        Input::LinkUrl("https://example.org".into()),
        Input::LinkApply,
        Input::Command(Command::InsertText("y".into())),
        Input::Command(Command::SetBlock(BlockKind::Heading(2))),
        Input::Command(Command::EditLink),
        Input::Command(Command::InsertTable {
            rows: 2,
            columns: 2,
        }),
        Input::Command(Command::Undo),
    ];
    for input in inputs {
        let update = editor.update(input.clone());
        assert!(!update.events.contains(&Event::Changed), "{input:?}");
        assert!(update.effects.is_empty(), "{input:?}");
    }
    assert_eq!(editor.markdown(), before);
    assert!(editor.link_url.is_none());
    assert!(!editor.is_dirty());

    // A click on the task checkbox does not check it.
    let (x, y) = {
        let layout = editor.layout.borrow();
        let task = &layout.tasks[0];
        (task.x + task.size / 2.0, task.y + task.size / 2.0)
    };
    let update = editor.update(Input::Press { x, y, clicks: 1 });
    assert!(!update.events.contains(&Event::Changed));
    assert_eq!(editor.markdown(), before);
}

#[test]
fn read_only_still_selects_copies_and_moves() {
    let mut editor = EditorCore::with_markdown("hello world\n").read_only(true);
    let (x, y) = point_at(&editor, Pos::new(0, 0));
    editor.update(Input::Press { x, y, clicks: 1 });
    editor.update(Input::Key(
        Key::Named(Named::ArrowRight),
        Modifiers::SHIFT,
        None,
    ));
    assert_eq!(editor.selected_text().as_deref(), Some("h"));
    let update = editor.execute(Command::SelectAll);
    assert!(update.events.contains(&Event::SelectionChanged));
    let update = editor.execute(Command::Copy);
    assert_eq!(
        update.effects,
        vec![Effect::WriteClipboard("hello world".into())]
    );
    assert!(editor.allows(&Command::Copy));
    assert!(!editor.allows(&Command::ToggleBold));
    assert!(!editor.allows(&Command::Cut));
}

#[test]
fn read_only_follows_links_with_a_plain_click() {
    let text = "see [the site](https://example.org) here\n";
    let click = |read_only: bool| {
        let mut editor = EditorCore::with_markdown(text).read_only(read_only);
        let (x, y) = point_at(&editor, Pos::new(0, 6));
        editor.update(Input::Press { x, y, clicks: 1 }).events
    };
    assert!(click(true).contains(&Event::LinkClicked("https://example.org".into())));
    assert!(
        !click(false)
            .iter()
            .any(|event| matches!(event, Event::LinkClicked(_))),
        "editing needs Ctrl/Cmd"
    );
}

#[test]
fn read_only_can_be_switched_off_again() {
    let mut editor = EditorCore::with_markdown("a\n");
    editor.execute(Command::Focus);
    editor.execute(Command::EditLink);
    editor.set_read_only(true);
    assert!(editor.link_url.is_none(), "the link bar closes");
    editor.execute(Command::InsertText("x".into()));
    assert_eq!(editor.markdown(), "a\n");
    editor.set_read_only(false);
    editor.execute(Command::InsertText("x".into()));
    assert_ne!(editor.markdown(), "a\n");
}

#[test]
fn rendered_blocks_stay_rendered_when_read_only() {
    let text = "intro\n\n```box\nx\n```\n";
    let mut editor = EditorCore::with_markdown(text)
        .block_renderer(Boxes)
        .read_only(true);
    let (x, y) = {
        let layout = editor.layout.borrow();
        let line = layout.lines.iter().find(|line| line.block == 1).unwrap();
        (line.xs[0] + 10.0, line.y + 10.0)
    };
    editor.update(Input::Press { x, y, clicks: 1 });
    assert_eq!(editor.sel.head.block, 1);
    assert!(rendered(&editor, 1));
}

#[test]
fn content_height_ignores_the_viewport_in_full_width_mode() {
    let editor = EditorCore::with_markdown("one line\n").paper(Paper::fill());
    editor.sync_viewport(Size::new(400.0, 2000.0));
    let layout = editor.layout.borrow().clone();
    assert_eq!(layout.height, 2000.0, "the page fills the viewport");
    assert!(layout.content_height > 0.0 && layout.content_height < 100.0);

    // Paper: the pages are the content.
    let editor = EditorCore::with_markdown("one line\n");
    let layout = editor.layout.borrow().clone();
    assert_eq!(layout.content_height, layout.height);
}

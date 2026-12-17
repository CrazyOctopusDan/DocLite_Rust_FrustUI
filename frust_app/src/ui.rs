//! Views of the DocLite 0.47 shell: title bar with document tabs, ribbon
//! tabs and panels, workspace, find bar, status bar and dialogs.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use frust::{
    Align, Alignment, AnyView, Color, CrossAxisAlignment, CursorIcon, DragStartBehavior, EdgeInsets,
    GestureDetector, OverlayPlacement, OverlaySide, Padding, SizedBox, Stack, StrokedIconSource,
    View, WindowCommand, any, colored_box, column, container, divider, mouse_region,
    overlay_portal, push_window_command, row, scroll_view, shortcuts,
    window_drag_region,
};
use frust_markdown_editor::{BlockKind, ColumnAlign, Command, Event, TextAlign, markdown_editor};

use crate::app::{
    APP_VERSION, CompareSide, ExportKind, MAX_SPLIT, MIN_SPLIT, RIBBON_GROUP_MIN_WIDTH,
    RibbonResize, SplitAxis, State,
};
use crate::i18n::{Lang, t};
use crate::icons;
use crate::model::{Dialog, DocMode, FormulaDialog, PasteMode, Popup, Tab};
use crate::theme::{self, Appearance, Palette};

type FontWeight = frust::authoring::text::FontWeight;

/// Runs an editor command from the ribbon and gives the keyboard focus back
/// to the document, matching 0.47's `run()` (which calls `view.focus()` after
/// every toolbar action). Without this a ribbon click blurs the editor and
/// the user has to click back into the page before typing.
fn run_cmd(s: &mut State, command: Command) {
    let doc = s.doc_mut();
    doc.editor.execute(command);
    doc.editor.execute(Command::Focus);
}

// ---------------------------------------------------------------------------
// Root
// ---------------------------------------------------------------------------

pub fn root(state: &mut State) -> impl View<State> {
    let pal = theme::palette(state.appearance);

    let mut children: Vec<AnyView<State>> = vec![any(title_bar(state, &pal)), any(ribbon(state, &pal))];
    if state.find.open {
        children.push(any(find_bar(state, &pal)));
    }
    let editor_bg = pal.editor_bg;
    let workspace_view = workspace(state, &pal);

    let main = column()
        .cross_axis(CrossAxisAlignment::Stretch)
        .children(children)
        .flex(1, container(workspace_view).fill(editor_bg))
        .child(any(status_bar(state, &pal)));

    let mut layers: Vec<AnyView<State>> = vec![any(main)];
    if let Some(dialog) = state.dialog.clone() {
        layers.push(any(scrim(&pal)));
        layers.push(any(dialog_layer(state, &pal, dialog)));
    }
    if state.formula_edit.is_some() {
        layers.push(any(
            GestureDetector(
                colored_box::<State>()
                    .fill(Color::from_rgba8(0, 0, 0, 0))
                    .expand(),
            )
            .on_tap(|s: &mut State| {
                s.formula_edit = None;
            }),
        ));
        layers.push(any(formula_editor_layer(state, &pal)));
    }
    let root = Stack(layers);

    shortcuts(root)
        .on("Mod+N", "新建", |s: &mut State| s.new_blank())
        .on("Mod+O", "打开", |s: &mut State| s.open_files())
        .on("Mod+S", "保存", |s: &mut State| {
            s.save();
        })
        .on("Mod+Z", "撤销", |s: &mut State| {
            run_cmd(s, Command::Undo);
        })
        .on("Mod+Y", "重做", |s: &mut State| {
            run_cmd(s, Command::Redo);
        })
        .on("Mod+F", "查找", |s: &mut State| {
            s.find.open = true;
            s.popup = Popup::None;
        })
        .on("Mod+H", "替换", |s: &mut State| {
            s.find.open = true;
            s.popup = Popup::None;
        })
        .on("Mod+P", "打印预览", |s: &mut State| s.open_print_preview())
        .on("Mod+W", "关闭页签", |s: &mut State| {
            let i = s.active;
            s.request_close(i);
        })
        .on("Escape", "关闭公式编辑", |s: &mut State| {
            if s.formula_edit.is_some() {
                s.formula_edit = None;
            }
        })
}

// ---------------------------------------------------------------------------
// Building blocks
// ---------------------------------------------------------------------------

fn inset(left: f64, top: f64, right: f64, bottom: f64) -> EdgeInsets {
    EdgeInsets {
        left,
        top,
        right,
        bottom,
    }
}

fn clear() -> Color {
    Color::from_rgba8(0, 0, 0, 0)
}

/// Menus, ribbon and dialogs use Microsoft YaHei Light (with Microsoft
/// YaHei / Segoe UI fallbacks) for every piece of shell text.
fn ui_font_family() -> frust::authoring::text::FontFamily {
    frust::authoring::text::FontFamily::stack([
        "Microsoft YaHei Light",
        "Microsoft YaHei",
        "Segoe UI",
    ])
}

/// Shell text factory: every `text(…)` in this module gets the Microsoft
/// YaHei Light family stack.
fn text(content: impl Into<String>) -> frust::TextView {
    frust::text(content).family(ui_font_family())
}

/// Shell text-field factory: opts into the theme's UI font family (Microsoft
/// YaHei Light) while keeping the field's own size/weight.
fn text_input<State: 'static, F: Fn(&mut State, String) + 'static>(
    value: impl Into<String>,
    on_change: F,
) -> frust::TextInputView<State> {
    frust::text_input(value, on_change)
        .themed_family(frust::authoring::ThemeTextType::LabelLarge)
}

fn filler(color: Color) -> AnyView<State> {
    any(colored_box::<State>().fill(color).expand())
}

fn hover_wrap(view: AnyView<State>, key: String) -> AnyView<State> {
    let enter = key.clone();
    let exit = key;
    any(
        mouse_region(view)
            .cursor(CursorIcon::Pointer)
            .on_enter(move |s: &mut State| {
                if s.hover.as_deref() != Some(enter.as_str()) {
                    s.hover = Some(enter.clone());
                }
            })
            .on_exit(move |s: &mut State| {
                if s.hover.as_deref() == Some(exit.as_str()) {
                    s.hover = None;
                }
            }),
    )
}

fn is_hover(hover: &Option<String>, key: &str) -> bool {
    hover.as_deref() == Some(key)
}

/// 0.47 colours the active style card with a neutral grey outline.
fn style_active_border(pal: &Palette) -> Color {
    pal.style_active_border
}

/// Compact ribbon icon button (32 × 32, 0.47 `.rbtn`): a 20 px line icon in a
/// rounded square, highlighted with the pale-blue accent when active.
#[allow(clippy::too_many_arguments)]
fn icon_btn(
    icon: StrokedIconSource,
    _label: String,
    key: String,
    active: bool,
    enabled: bool,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let bg = if active && enabled {
        p.accent_weak
    } else if hov && enabled {
        p.hover
    } else {
        clear()
    };
    let fg = if !enabled {
        p.muted
    } else if active {
        p.accent
    } else {
        p.text
    };
    let body = SizedBox(Some(32.0), Some(32.0)).child(
        container(Align(
            Alignment::new(0.0, -0.42),
            frust::icon(icon).size(20.0).stroke_width(1.6).color(fg),
        ))
        .fill(bg)
        .radius(4.0),
    );
    let btn = GestureDetector(body).on_tap(move |s: &mut State| {
        if enabled {
            on_press(s);
        }
    });
    hover_wrap(any(btn), key)
}

/// Style-gallery card (正文 / 标题 1–6), matching 0.47 `.style-card`.
#[allow(clippy::too_many_arguments)]
fn style_card(
    label: String,
    key: String,
    active: bool,
    level: u8,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let bg = if active {
        p.paper
    } else if hov {
        p.hover
    } else {
        clear()
    };
    let fg = p.text;
    let border = if active {
        style_active_border(pal)
    } else {
        clear()
    };
    let font_size: f32 = match level {
        1 => 15.0,
        2 => 14.0,
        3 => 13.5,
        4 => 13.0,
        5 => 12.5,
        6 => 12.0,
        _ => 11.5,
    };
    let weight = if level == 0 {
        FontWeight::REGULAR
    } else {
        FontWeight::SEMI_BOLD
    };
    let em: f64 = label
        .chars()
        .map(|c| {
            if (c as u32) >= 0x2E80 {
                1.0
            } else if c == ' ' {
                0.32
            } else {
                0.58
            }
        })
        .sum();
    let width = (em * font_size as f64 + 15.5).max(if level == 0 { 54.0 } else { 50.0 });
    let body = SizedBox(Some(width), Some(44.0)).child(
        container(Align(
            Alignment::CENTER,
            text(label).size(font_size).color(fg).weight(weight),
        ))
        .fill(bg)
        .radius(3.0)
        .border(border, if active { 2.0 } else { 1.0 }),
    );
    let btn = GestureDetector(body).on_tap(on_press);
    hover_wrap(any(btn), key)
}

/// A resizable ribbon group: the content natural width is measured by
/// layout, a stored width overrides it (minimum 64 px), content is clipped to
/// the group, and a 6 px handle on the right edge starts a horizontal drag
/// that updates the width live. The border and handle are painted over the
/// child, and the handle gets pointer events first.
struct RibbonGroup<State: 'static> {
    name: String,
    width: Option<f64>,
    border: Color,
    accent: Color,
    child: AnyView<State>,
    handle: AnyView<State>,
    natural: Rc<RefCell<HashMap<String, f64>>>,
}

struct RibbonGroupWidget {
    name: String,
    width: Option<f64>,
    border: Color,
    accent: Color,
    child: frust::authoring::ChildPod,
    handle: frust::authoring::ChildPod,
    natural: Rc<RefCell<HashMap<String, f64>>>,
    /// True between a pointer Down on the handle and its Up/Cancel, so the
    /// handle keeps receiving moves even after the pointer leaves its 6 px
    /// hit rect (or the group after a live width change).
    grab_captured: bool,
    /// The handle's laid-out x. It is frozen while a drag is in progress so
    /// the GestureDetector's local coordinate space does not move with the
    /// width (which would halve every delta and stall the drag).
    handle_x: f64,
    drag_origin_x: Option<f64>,
}

impl<State: 'static> frust::View<State> for RibbonGroup<State> {
    type Element = RibbonGroupWidget;

    fn build(&self, ctx: &mut frust::authoring::BuildCtx<'_>) -> RibbonGroupWidget {
        RibbonGroupWidget {
            name: self.name.clone(),
            width: self.width,
            border: self.border,
            accent: self.accent,
            child: frust::authoring::build_child(&self.child, ctx),
            handle: frust::authoring::build_child(&self.handle, ctx),
            natural: self.natural.clone(),
            grab_captured: false,
            handle_x: 0.0,
            drag_origin_x: None,
        }
    }

    fn rebuild(
        &self,
        prev: &Self,
        element: &mut RibbonGroupWidget,
        ctx: &mut frust::authoring::BuildCtx<'_>,
    ) -> frust::authoring::ChangeFlags {
        let mut flags = frust::authoring::ChangeFlags::NONE;
        if prev.width != self.width {
            element.width = self.width;
            flags |= frust::authoring::ChangeFlags::LAYOUT;
        }
        if prev.border != self.border || prev.accent != self.accent {
            element.border = self.border;
            element.accent = self.accent;
            flags |= frust::authoring::ChangeFlags::PAINT;
        }
        if prev.name != self.name {
            element.name = self.name.clone();
        }
        flags
            | frust::authoring::rebuild_child(&prev.child, &self.child, &mut element.child, ctx)
            | frust::authoring::rebuild_child(&prev.handle, &self.handle, &mut element.handle, ctx)
    }

    fn teardown(&self, element: &mut RibbonGroupWidget, ctx: &mut frust::authoring::BuildCtx<'_>) {
        frust::authoring::teardown_child(&self.child, &mut element.child, ctx);
        frust::authoring::teardown_child(&self.handle, &mut element.handle, ctx);
    }
}

impl frust::authoring::Widget for RibbonGroupWidget {
    fn layout(
        &mut self,
        ctx: &mut frust::authoring::LayoutCtx,
        bc: &frust::authoring::BoxConstraints,
    ) -> frust::kurbo::Size {
        let child_bc = frust::authoring::BoxConstraints::loose(frust::kurbo::Size::new(
            f64::INFINITY,
            150.0,
        ));
        let child_size = self.child.layout_child(ctx, &child_bc);
        let natural = (child_size.width + 1.0).max(RIBBON_GROUP_MIN_WIDTH);
        self.natural.borrow_mut().insert(self.name.clone(), natural);
        let width = self.width.unwrap_or(natural).max(RIBBON_GROUP_MIN_WIDTH);
        let height = 63.0_f64;
        // 0.47 compact ribbon: 32 px buttons sit 5 px below the ribbon top;
        // full-height children (the paste-mode cell) start at the top.
        let y = if child_size.height >= height - 0.5 {
            0.0
        } else {
            5.0
        };
        self.child.set_origin(frust::kurbo::Point::new(0.0, y));
        let handle_bc = frust::authoring::BoxConstraints::tight(frust::kurbo::Size::new(6.0, height));
        let _ = self.handle.layout_child(ctx, &handle_bc);
        let target_x = width - 6.0;
        if let Some(frozen) = self.drag_origin_x {
            self.handle
                .set_origin(frust::kurbo::Point::new(frozen, 0.0));
        } else {
            self.handle_x = target_x;
            self.handle.set_origin(frust::kurbo::Point::new(target_x, 0.0));
        }
        bc.constrain(frust::kurbo::Size::new(width, height))
    }

    fn paint(
        &mut self,
        ctx: &mut frust::authoring::PaintCtx,
        scene: &mut dyn frust::authoring::PaintScene,
    ) {
        let origin = ctx.origin();
        let size = ctx.size();
        let clip_w = (size.width - 1.0).max(0.0);
        scene.push_clip(origin, frust::kurbo::Size::new(clip_w, size.height));
        self.child.paint_child(ctx, scene);
        scene.pop_clip();
        scene.fill_rect(
            frust::kurbo::Point::new(origin.x + size.width - 1.0, origin.y + 3.0),
            frust::kurbo::Size::new(1.0, size.height - 3.0),
            self.border,
        );
        // Hover/drag accent bar on the right-edge hot zone (drawn here so it
        // tracks the border while the hit-test handle stays frozen mid-drag).
        scene.fill_rect(
            frust::kurbo::Point::new(origin.x + size.width - 4.0, origin.y + 3.0),
            frust::kurbo::Size::new(2.0, size.height - 3.0),
            self.accent,
        );
        self.handle.paint_child(ctx, scene);
    }

    fn event(
        &mut self,
        ctx: &mut frust::authoring::EventCtx,
        event: &frust::authoring::InputEvent,
    ) -> frust::authoring::EventResult {
        use frust::authoring::{InputEvent, PointerPhase};
        if let InputEvent::Pointer(pe) = event {
            if pe.phase == PointerPhase::Down && self.handle.contains(pe.position) {
                self.grab_captured = true;
                self.drag_origin_x = Some(self.handle_x);
            }
            if self.grab_captured {
                let res = self.handle.event_child(ctx, event);
                if matches!(pe.phase, PointerPhase::Up | PointerPhase::Cancel) {
                    self.grab_captured = false;
                    self.drag_origin_x = None;
                    // Put the hit-test handle back on the (new) right edge.
                    ctx.request_layout();
                }
                return res;
            }
        }
        let handle = frust::authoring::route_event_single(&mut self.handle, ctx, event);
        if !matches!(handle, frust::authoring::EventResult::Ignored) {
            return handle;
        }
        frust::authoring::route_event_single(&mut self.child, ctx, event)
    }

    fn semantics(&self, ctx: &mut frust::authoring::SemanticsCtx) {
        self.child.semantics_child(ctx);
        self.handle.semantics_child(ctx);
    }

    fn hit_test_self(&self) -> bool {
        false
    }

    frust::authoring::visit_children!(child, handle);
}

/// Horizontal scroller for the whole ribbon strip: the child is laid out
/// with unbounded width, clipped to the viewport, shifted by the stored
/// offset, and wheel scrolling moves it left/right (with a 3 px scrollbar).
struct RibbonScroll<State: 'static> {
    child: AnyView<State>,
    track: Color,
    thumb: Color,
    /// Changing this (the active ribbon tab) resets the horizontal offset.
    reset_key: u8,
}

struct RibbonScrollWidget {
    child: frust::authoring::ChildPod,
    track: Color,
    thumb: Color,
    reset_key: u8,
    offset: f64,
    max_offset: f64,
    viewport_w: f64,
}

impl RibbonScrollWidget {
    fn sync_child(&mut self) {
        self.child.set_origin(frust::kurbo::Point::new(-self.offset, 0.0));
    }
}

impl<State: 'static> frust::View<State> for RibbonScroll<State> {
    type Element = RibbonScrollWidget;

    fn build(&self, ctx: &mut frust::authoring::BuildCtx<'_>) -> RibbonScrollWidget {
        RibbonScrollWidget {
            child: frust::authoring::build_child(&self.child, ctx),
            track: self.track,
            thumb: self.thumb,
            reset_key: self.reset_key,
            offset: 0.0,
            max_offset: 0.0,
            viewport_w: 0.0,
        }
    }

    fn rebuild(
        &self,
        prev: &Self,
        element: &mut RibbonScrollWidget,
        ctx: &mut frust::authoring::BuildCtx<'_>,
    ) -> frust::authoring::ChangeFlags {
        let mut flags = frust::authoring::ChangeFlags::NONE;
        if prev.track != self.track || prev.thumb != self.thumb {
            element.track = self.track;
            element.thumb = self.thumb;
            flags |= frust::authoring::ChangeFlags::PAINT;
        }
        if prev.reset_key != self.reset_key {
            element.reset_key = self.reset_key;
            element.offset = 0.0;
            flags |= frust::authoring::ChangeFlags::LAYOUT;
        }
        flags
            | frust::authoring::rebuild_child(&prev.child, &self.child, &mut element.child, ctx)
    }

    fn teardown(&self, element: &mut RibbonScrollWidget, ctx: &mut frust::authoring::BuildCtx<'_>) {
        frust::authoring::teardown_child(&self.child, &mut element.child, ctx);
    }
}

impl frust::authoring::Widget for RibbonScrollWidget {
    fn layout(
        &mut self,
        ctx: &mut frust::authoring::LayoutCtx,
        bc: &frust::authoring::BoxConstraints,
    ) -> frust::kurbo::Size {
        let child_bc = frust::authoring::BoxConstraints::new(
            frust::kurbo::Size::new(0.0, 0.0),
            frust::kurbo::Size::new(f64::INFINITY, 150.0),
        );
        let child_size = self.child.layout_child(ctx, &child_bc);
        let viewport_w = if bc.max().width.is_finite() {
            bc.max().width
        } else {
            child_size.width
        };
        let height = child_size.height;
        self.viewport_w = viewport_w;
        self.max_offset = (child_size.width - viewport_w).max(0.0);
        self.offset = self.offset.clamp(0.0, self.max_offset);
        self.sync_child();
        bc.constrain(frust::kurbo::Size::new(viewport_w, height))
    }

    fn paint(
        &mut self,
        ctx: &mut frust::authoring::PaintCtx,
        scene: &mut dyn frust::authoring::PaintScene,
    ) {
        let origin = ctx.origin();
        let size = ctx.size();
        scene.push_clip(origin, size);
        self.child.paint_child(ctx, scene);
        scene.pop_clip();
        if self.max_offset > 0.5 && size.width > 8.0 {
            let track_y = origin.y + size.height - 3.0;
            scene.fill_rounded_rect(
                frust::kurbo::Point::new(origin.x, track_y),
                frust::kurbo::Size::new(size.width, 3.0),
                1.5,
                self.track,
            );
            let thumb_w =
                (size.width * size.width / (size.width + self.max_offset)).clamp(24.0, size.width);
            let t = (self.offset / self.max_offset).clamp(0.0, 1.0);
            let thumb_x = origin.x + t * (size.width - thumb_w);
            scene.fill_rounded_rect(
                frust::kurbo::Point::new(thumb_x, track_y),
                frust::kurbo::Size::new(thumb_w, 3.0),
                1.5,
                self.thumb,
            );
        }
    }

    fn event(
        &mut self,
        ctx: &mut frust::authoring::EventCtx,
        event: &frust::authoring::InputEvent,
    ) -> frust::authoring::EventResult {
        if let frust::authoring::InputEvent::Scroll { delta, .. } = event {
            use frust::authoring::ScrollDelta;
            let amount = match delta {
                ScrollDelta::Lines(x, y) => {
                    if x.abs() > 0.0 {
                        x * 36.0
                    } else {
                        -y * 36.0
                    }
                }
                ScrollDelta::Pixels(x, y) => {
                    if x.abs() > 0.0 {
                        *x
                    } else {
                        -y
                    }
                }
            };
            if self.max_offset > 0.0 && amount.is_finite() && amount != 0.0 {
                let next = (self.offset + amount).clamp(0.0, self.max_offset);
                if (next - self.offset).abs() > 0.001 {
                    self.offset = next;
                    self.sync_child();
                    ctx.request_redraw();
                }
                return frust::authoring::EventResult::Handled;
            }
            return frust::authoring::EventResult::Ignored;
        }
        frust::authoring::route_event_single(&mut self.child, ctx, event)
    }

    fn semantics(&self, ctx: &mut frust::authoring::SemanticsCtx) {
        self.child.semantics_child(ctx);
    }

    fn hit_test_self(&self) -> bool {
        true
    }

    frust::authoring::visit_children!(child);
}

/// Compact ribbon group (0.47 `.rgroup`): white background, a 1 px right
/// separator inset 3 px from the top, and buttons aligned 5 px below the top.
/// The right edge carries a 6 px drag handle that resizes the group live and
/// persists its width.
fn group(
    state: &State,
    title: &str,
    pal: &Palette,
    buttons: Vec<AnyView<State>>,
) -> AnyView<State> {
    let p = *pal;
    let (pad_l, pad_r, gap, top_pad): (f64, f64, f64, f64) = match title {
        "剪贴板" => (15.0, 7.0, 0.0, 0.0),
        "编辑" => (9.0, 9.0, 6.0, 0.0),
        "查找" => (8.0, 8.0, 1.0, 0.0),
        "字体" => (6.0, 6.0, 1.0, 0.0),
        "段落" => (7.5, 7.5, 2.0, 0.0),
        "样式" => (9.0, 22.0, 6.0, 6.0),
        _ => (7.0, 7.0, 2.0, 0.0),
    };
    let body = row()
        .cross_axis(CrossAxisAlignment::Center)
        .gap(gap)
        .children(buttons);
    let content = any(Padding(inset(pad_l, top_pad, pad_r, 0.0), body));

    // Right-edge 6 px drag handle. Hover highlights the accent line; the
    // GestureDetector captures the pointer for the whole horizontal drag.
    let key = format!("ribbon-resize:{title}");
    let hovered = is_hover(&state.hover, &key);
    let active = state
        .ribbon_resize
        .as_ref()
        .is_some_and(|r| r.group == title);
    let accent = if active || hovered { p.accent } else { clear() };
    // Transparent hit area: the visible accent bar is painted by
    // RibbonGroupWidget at the live right edge.
    let bar = SizedBox(Some(6.0), Some(63.0)).child(
        colored_box::<State>().fill(clear()).expand(),
    );
    let name = title.to_string();
    let natural = state.ribbon_group_natural.clone();
    let natural_for_drag = natural.clone();
    let gesture = GestureDetector(bar)
        .drag_start_behavior(DragStartBehavior::Down)
        .on_horizontal_drag_start(move |s: &mut State, _d| {
            let base = s
                .ribbon_group_widths
                .get(&name)
                .copied()
                .or_else(|| natural_for_drag.borrow().get(&name).copied())
                .unwrap_or(160.0)
                .max(RIBBON_GROUP_MIN_WIDTH);
            s.ribbon_resize = Some(RibbonResize {
                group: name.clone(),
                width: base,
            });
            s.ribbon_group_widths.insert(name.clone(), base);
        })
        .on_horizontal_drag_update(|s: &mut State, d: frust::DragUpdateDetails| {
            let dx = d.delta.x;
            let next = if let Some(r) = s.ribbon_resize.as_mut() {
                r.width = (r.width + dx).max(RIBBON_GROUP_MIN_WIDTH);
                Some((r.group.clone(), r.width))
            } else {
                None
            };
            if let Some((name, w)) = next {
                s.ribbon_group_widths.insert(name, w);
            }
        })
        .on_horizontal_drag_end(|s: &mut State, _d| s.finish_ribbon_resize())
        .on_horizontal_drag_cancel(|s: &mut State| s.finish_ribbon_resize());
    let enter_key = key.clone();
    let exit_key = key;
    let region = mouse_region(gesture)
        .cursor(CursorIcon::ColResize)
        .on_enter(move |s: &mut State| {
            if s.hover.as_deref() != Some(enter_key.as_str()) {
                s.hover = Some(enter_key.clone());
            }
        })
        .on_exit(move |s: &mut State| {
            if s.hover.as_deref() == Some(exit_key.as_str()) {
                s.hover = None;
            }
        });
    let width = state.ribbon_group_widths.get(title).copied();
    any(RibbonGroup {
        name: title.to_string(),
        width,
        border: p.border,
        accent,
        child: content,
        handle: any(region),
        natural,
    })
}

/// Small hoverable square button (title-bar quick actions, tab close …).
fn mini_btn(
    icon: StrokedIconSource,
    label: &str,
    key: String,
    size: f64,
    icon_px: f64,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let bg = if hov { p.hover_strong } else { clear() };
    let fg = if hov { p.text } else { p.muted };
    let _ = label;
    let body = SizedBox(Some(size), Some(size)).child(
        container(Align(
            Alignment::CENTER,
            frust::icon(icon).size(icon_px).stroke_width(2.0).color(fg),
        ))
        .fill(bg)
        .radius(4.0),
    );
    let btn = GestureDetector(body).on_tap(on_press);
    hover_wrap(any(btn), key)
}

fn menu_item(
    label: String,
    shortcut: String,
    key: String,
    enabled: bool,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let bg = if hov { p.hover } else { p.panel };
    let fg = if enabled { p.text } else { p.muted };
    let content = row()
        .cross_axis(CrossAxisAlignment::Center)
        .child(any(text(label).size(12.5).color(fg)))
        .flex(1, filler(clear()))
        .child(any(text(shortcut).size(11.0).color(p.muted)));
    let view = SizedBox(Some(230.0), Some(30.0)).child(
        GestureDetector(
            container(Padding(inset(10.0, 0.0, 10.0, 0.0), Align(Alignment::new(-1.0, 0.0), content)))
                .fill(bg),
        )
        .on_tap(move |s: &mut State| {
            if enabled {
                s.popup = Popup::None;
                on_press(s);
            }
        }),
    );
    hover_wrap(any(view), key)
}

fn menu_panel(items: Vec<AnyView<State>>, pal: &Palette, width: f64) -> AnyView<State> {
    any(SizedBox(Some(width), None).child(
        container(Padding(inset(4.0, 4.0, 4.0, 4.0), column().children(items)))
            .fill(pal.panel)
            .radius(6.0)
            .border(pal.border, 1.0),
    ))
}

/// Paste-mode menu row: label on top, the 0.47 hint line below, check when
/// selected.
fn paste_menu_item(
    label: String,
    desc: String,
    key: String,
    active: bool,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let bg = if hov { p.hover } else { p.panel };
    let mut content = row()
        .cross_axis(CrossAxisAlignment::Center)
        .gap(8.0)
        .child(any(
            column()
                .cross_axis(CrossAxisAlignment::Start)
                .gap(1.0)
                .child(any(text(label).size(12.5).color(p.text)))
                .child(any(text(desc).size(10.5).color(p.muted))),
        ))
        .flex(1, filler(clear()));
    if active {
        content = content.child(any(frust::icon(icons::CHECK).size(13.0).stroke_width(2.0).color(p.accent)));
    }
    let view = SizedBox(Some(236.0), Some(42.0)).child(
        GestureDetector(
            container(Padding(inset(10.0, 0.0, 10.0, 0.0), Align(Alignment::new(-1.0, 0.0), content)))
                .fill(bg)
                .radius(4.0),
        )
        .on_tap(move |s: &mut State| {
            s.popup = Popup::None;
            on_press(s);
        }),
    );
    hover_wrap(any(view), key)
}

// ---------------------------------------------------------------------------
// Title bar (38 px): badge, quick buttons, document tabs, appearance, window
// ---------------------------------------------------------------------------

fn title_bar(state: &State, pal: &Palette) -> AnyView<State> {
    let hover = &state.hover;
    let pal_c = *pal;

    let badge: AnyView<State> = match &state.app_icon {
        Some(src) => any(
            SizedBox(Some(30.0), Some(30.0))
                .child(frust::Image(src.clone()).label("Doc Lite")),
        ),
        None => any(SizedBox(Some(30.0), Some(30.0)).child(
            container(Align(
                Alignment::CENTER,
                text("文".to_string())
                    .size(15.0)
                    .color(Color::WHITE)
                    .weight(FontWeight::BOLD),
            ))
            .fill(pal.accent)
            .radius(6.0),
        )),
    };
    let badge = Padding(inset(0.0, 0.0, 5.0, 0.0), badge);

    let left = Padding(
        inset(10.0, 2.0, 4.0, 0.0),
        row()
            .cross_axis(CrossAxisAlignment::Center)
            .gap(2.0)
            .child(any(badge))
            .child(mini_btn(
                icons::FOLDER_OPEN,
                "打开",
                "q-open".into(),
                28.0,
                18.0,
                hover,
                pal,
                |s| s.open_files(),
            ))
            .child(mini_btn(
                icons::SAVE,
                "保存",
                "q-save".into(),
                28.0,
                18.0,
                hover,
                pal,
                |s| {
                    s.save();
                },
            ))
            .child(any(Padding(
                inset(4.0, 0.0, 4.0, 0.0),
                SizedBox(Some(1.0), Some(18.0)).child(colored_box::<State>().fill(pal.border).expand()),
            )))
            .child(mini_btn(
                icons::UNDO,
                "撤销",
                "q-undo".into(),
                28.0,
                18.0,
                hover,
                pal,
                |s| {
                    run_cmd(s, Command::Undo);
                },
            ))
            .child(mini_btn(
                icons::REDO,
                "重做",
                "q-redo".into(),
                28.0,
                18.0,
                hover,
                pal,
                |s| {
                    run_cmd(s, Command::Redo);
                },
            )),
    );

    let appearance_icon = match state.appearance {
        Appearance::Light => icons::SUN,
        Appearance::Dark => icons::MOON,
        Appearance::Eye => icons::EYE_CARE,
        Appearance::System => icons::MONITOR,
    };
    let right = row()
        .cross_axis(CrossAxisAlignment::Stretch)
        .child(mini_btn(
            appearance_icon,
            "外观",
            "q-appearance".into(),
            28.0,
            18.0,
            hover,
            pal,
            |s| s.cycle_appearance(),
        ))
        .child(win_button(icons::MINUS, 46.0, 14.0, pal, || WindowCommand::Minimize))
        .child(win_button(icons::SQUARE, 46.0, 12.0, pal, || {
            WindowCommand::ToggleMaximized
        }))
        .child(close_button(pal, hover));

    let drag = window_drag_region(
        row()
            .cross_axis(CrossAxisAlignment::Stretch)
            .child(any(left))
            .flex(1, any(Padding(inset(2.0, 5.0, 2.0, 0.0), doc_tabs(state, &pal_c))))
            .child(any(Align(Alignment::new(1.0, 0.0), right))),
    )
    .double_click_toggles_maximize(true);

    any(
        column()
            .cross_axis(CrossAxisAlignment::Stretch)
            .child(any(SizedBox(None, Some(36.0)).child(container(drag).fill(pal_c.panel)))) 
            .child(any(SizedBox(None, Some(1.0)).child(
                colored_box::<State>().fill(pal.border).expand(),
            ))),
    )
}

fn win_button(
    icon: StrokedIconSource,
    width: f64,
    icon_px: f64,
    pal: &Palette,
    command: fn() -> WindowCommand,
) -> AnyView<State> {
    let p = *pal;
    let bg = p.panel;
    let view = SizedBox(Some(width), Some(36.0)).child(
        container(
            GestureDetector(Align(
                Alignment::CENTER,
                frust::icon(icon).size(icon_px).stroke_width(2.0).color(p.text),
            ))
            .on_tap(move |_: &mut State| push_window_command(command())),
        )
        .fill(bg),
    );
    any(view)
}

fn close_button(pal: &Palette, hover: &Option<String>) -> AnyView<State> {
    let p = *pal;
    let closing = is_hover(hover, "win-close");
    let bg = if closing { p.close_hover } else { p.panel };
    let fg = if closing { Color::WHITE } else { p.text };
    let view = SizedBox(Some(46.0), Some(36.0)).child(
        container(
            GestureDetector(Align(
                Alignment::CENTER,
                frust::icon(icons::X).size(15.0).stroke_width(2.0).color(fg),
            ))
            .on_tap(|_: &mut State| push_window_command(WindowCommand::RequestClose)),
        )
        .fill(bg),
    );
    hover_wrap(any(view), "win-close".into())
}

fn doc_tabs(state: &State, pal: &Palette) -> AnyView<State> {
    let hover = &state.hover;
    let p = *pal;
    let mut tabs: Vec<AnyView<State>> = Vec::new();
    for (i, doc) in state.docs.iter().enumerate() {
        let active = i == state.active;
        let bg = if active {
            p.paper
        } else if is_hover(hover, &format!("doctab-{i}")) {
            p.hover
        } else {
            clear()
        };
        let fg = if active { p.text } else { p.muted };
        let title = doc.title(state.lang);
        let dirty = doc.is_dirty();
        let title_view = if active {
            text(title).size(11.5).color(fg).weight(FontWeight::MEDIUM)
        } else {
            text(title).size(11.5).color(fg)
        };
        let label = GestureDetector(title_view).on_tap(move |s: &mut State| {
            s.activate(i);
        });
        // File icon matches the 0.47 dom-tab-icon: accent when active, muted otherwise.
        let tab_icon = frust::icon(icons::FILE_TEXT)
            .size(14.0)
            .stroke_width(1.8)
            .color(if active { p.accent } else { p.muted });
        let mut tab_row = row()
            .cross_axis(CrossAxisAlignment::Center)
            .gap(5.0)
            .child(any(tab_icon))
            .child(any(label));
        if dirty {
            tab_row = tab_row.child(any(text("●".to_string()).size(7.0).color(p.dirty)));
        }
        let close = mini_btn(
            icons::X,
            "关闭页签",
            format!("doctab-x-{i}"),
            16.0,
            10.0,
            hover,
            pal,
            move |s: &mut State| s.request_close(i),
        );
        tab_row = tab_row.child(any(close));
        let inner = container(Align(
            Alignment::CENTER,
            Padding(inset(10.0, 3.0, 8.0, 0.0), tab_row),
        ))
        .fill(bg)
        .radius(6.0)
        .border(if active { p.border } else { clear() }, 1.0);
        tabs.push(any(SizedBox(None, Some(31.0)).child(inner)));
    }

    let new_menu_open = state.popup == Popup::NewTab;
    let new_menu: Option<AnyView<State>> = if new_menu_open {
        Some(menu_panel(
            vec![
                menu_item(
                    t(state.lang, "新建文件").to_string(),
                    "Ctrl+N".into(),
                    "nt-new".into(),
                    true,
                    hover,
                    pal,
                    |s: &mut State| s.new_blank(),
                ),
                menu_item(
                    t(state.lang, "打开文件").to_string(),
                    "Ctrl+O".into(),
                    "nt-open".into(),
                    true,
                    hover,
                    pal,
                    |s: &mut State| s.open_files(),
                ),
                menu_item(
                    t(state.lang, "关闭当前页签").to_string(),
                    "Ctrl+W".into(),
                    "nt-close".into(),
                    true,
                    hover,
                    pal,
                    |s: &mut State| {
                        let i = s.active;
                        s.request_close(i);
                    },
                ),
            ],
            pal,
            230.0,
        ))
    } else {
        None
    };

    let plus = any(SizedBox(Some(29.0), Some(24.0)).child(
        container(GestureDetector(Align(
            Alignment::CENTER,
            frust::icon(icons::PLUS)
                .size(15.0)
                .stroke_width(2.0)
                .color(p.muted),
        ))
        .on_tap(|s: &mut State| s.new_blank()))
        .fill(clear()),
    ));
    let more_btn = any(SizedBox(Some(19.0), Some(24.0)).child(
        container(GestureDetector(Align(
            Alignment::CENTER,
            frust::icon(icons::CHEVRON_DOWN)
                .size(14.0)
                .stroke_width(2.0)
                .color(p.muted),
        ))
        .on_tap(|s: &mut State| {
            s.popup = if s.popup == Popup::NewTab {
                Popup::None
            } else {
                Popup::NewTab
            };
        }))
        .fill(clear()),
    ));
    let more = overlay_portal(more_btn)
        .overlay(new_menu)
        .placement(OverlayPlacement::on(OverlaySide::Bottom))
        .on_outside_tap(|s: &mut State| {
            if s.popup == Popup::NewTab {
                s.popup = Popup::None;
            }
        })
        .on_escape(|s: &mut State| s.popup = Popup::None);

    let action_divider = SizedBox(Some(1.0), Some(24.0)).child(
        colored_box::<State>().fill(p.border).expand(),
    );
    let actions = container(
        row()
            .cross_axis(CrossAxisAlignment::Center)
            .child(plus)
            .child(any(action_divider))
            .child(any(more)),
    )
    .fill(p.panel)
    .radius(6.0)
    .border(p.border, 1.0);

    any(
        row()
            .cross_axis(CrossAxisAlignment::Center)
            .gap(2.0)
            .children(tabs)
            .child(any(Padding(inset(4.0, 0.0, 0.0, 0.0), actions))),
    )
}

// ---------------------------------------------------------------------------
// Ribbon
// ---------------------------------------------------------------------------

fn ribbon(state: &State, pal: &Palette) -> AnyView<State> {
    let p = *pal;
    let mut col = column()
        .cross_axis(CrossAxisAlignment::Stretch)
        .child(any(ribbon_tabs(state, pal)))
        .child(any(SizedBox(None, Some(1.0)).child(
            colored_box::<State>().fill(p.border).expand(),
        )));
    if !state.ribbon_collapsed {
        let mut items: Vec<AnyView<State>> = Vec::new();
        match state.tab {
            Tab::Home => home_tab(state, pal, &mut items),
            Tab::Insert => insert_tab(state, pal, &mut items),
            Tab::View => view_tab(state, pal, &mut items),
            Tab::Table => table_tab(state, pal, &mut items),
            Tab::Help => help_tab(state, pal, &mut items),
        }
        let strip = RibbonScroll {
            child: any(
                row()
                    .cross_axis(CrossAxisAlignment::Stretch)
                    .children(items),
            ),
            track: p.border,
            thumb: p.muted,
            reset_key: state.tab as u8,
        };
        let content = Padding(inset(0.0, 0.0, 0.0, 0.0), strip);
        let bg = any(colored_box::<State>().fill(p.panel).expand());
        col = col.child(any(SizedBox(None, Some(63.0)).child(Stack((bg, any(content))))));
        col = col.child(any(SizedBox(None, Some(1.0)).child(
            colored_box::<State>().fill(p.border).expand(),
        )));
    }
    any(col)
}

fn ribbon_tab_item(
    state: &State,
    pal: &Palette,
    tab: Tab,
    tab_label: &'static str,
) -> AnyView<State> {
    let hover = &state.hover;
    let p = *pal;
    let active = state.tab == tab;
    let key = format!("rtab-{tab_label}");
    let hov = is_hover(hover, &key);
    let fg = if active {
        p.accent
    } else if hov {
        p.text
    } else {
        p.muted
    };
    let weight = if active {
        FontWeight::MEDIUM
    } else {
        FontWeight::REGULAR
    };
    let label = state.tr(tab_label);
    let em: f64 = label
        .chars()
        .map(|c| if (c as u32) >= 0x2E80 { 1.0 } else { 0.56 })
        .sum();
    let width = (em * 12.5 + 28.0).max(57.0);
    let content = container(
        GestureDetector(SizedBox(Some(width), Some(29.0)).child(Align(
            Alignment::CENTER,
            text(label).size(12.5).color(fg).weight(weight),
        )))
        .on_tap(move |s: &mut State| {
            s.activate_ribbon_tab(tab);
        }),
    )
    .fill(if hov && !active { p.hover } else { clear() })
    .radius(4.0);
    let underline = SizedBox(None, Some(2.0)).child(
        Padding(
            inset(1.0, 0.0, 1.0, 0.0),
            colored_box::<State>()
                .fill(if active { p.accent } else { clear() })
                .expand(),
        ),
    );
    let tab_view = SizedBox(Some(width), Some(31.0)).child(
        column()
            .cross_axis(CrossAxisAlignment::Stretch)
            .child(any(content))
            .child(any(underline)),
    );
    hover_wrap(any(tab_view), key)
}
fn ribbon_tabs(state: &State, pal: &Palette) -> AnyView<State> {
    let hover = &state.hover;
    let p = *pal;
    let lang = state.lang;

    // 文件 — plain menu entry (no filled pill), matching 0.47's top menu row.
    let file_open = state.popup == Popup::File;
    let file_hov = is_hover(hover, "rfile");
    let file_btn = container(
        GestureDetector(
            SizedBox(Some(72.0), Some(31.0)).child(
                Padding(
                    inset(6.0, 0.0, 0.0, 3.0),
                    Align(
                        Alignment::new(-1.0, 0.0),
                        row()
                            .cross_axis(CrossAxisAlignment::Center)
                            .gap(6.0)
                            .child(any(
                                frust::icon(icons::MENU)
                                    .size(15.0)
                                    .stroke_width(2.0)
                                    .color(p.text),
                            ))
                            .child(any(
                                text(t(lang, "文件").to_string())
                                    .size(12.5)
                                    .color(p.text)
                                    .weight(FontWeight::MEDIUM),
                            )),
                    ),
                ),
            ),
        )
        .on_tap(|s: &mut State| {
            s.popup = if s.popup == Popup::File {
                Popup::None
            } else {
                Popup::File
            };
        }),
    )
    .fill(if file_open || file_hov { p.hover } else { clear() })
    .radius(4.0);
    let file_menu: Option<AnyView<State>> = if file_open {
        Some(file_menu(state, pal))
    } else {
        None
    };
    let file_portal = overlay_portal(hover_wrap(any(file_btn), "rfile".into()))
        .overlay(file_menu)
        .placement(OverlayPlacement::on(OverlaySide::Bottom))
        .on_outside_tap(|s: &mut State| {
            if s.popup == Popup::File {
                s.popup = Popup::None;
            }
        })
        .on_escape(|s: &mut State| s.popup = Popup::None);

    // Language picker: 90 × 24 outlined pill, muted 12.5 px label.
    let lang_open = state.popup == Popup::Lang;
    let lang_btn = container(
        GestureDetector(
            SizedBox(Some(90.0), Some(24.0)).child(
                Padding(
                    inset(10.0, 0.0, 9.0, 0.0),
                    row()
                        .cross_axis(CrossAxisAlignment::Center)
                        .child(any(
                            text(lang.picker_label().to_string())
                                .size(11.0)
                                .color(p.muted),
                        ))
                        .flex(1, filler(clear()))
                        .child(any(
                            frust::icon(icons::CHEVRON_DOWN)
                                .size(12.0)
                                .stroke_width(2.0)
                                .color(p.muted),
                        )),
                ),
            ),
        )
        .on_tap(|s: &mut State| {
            s.popup = if s.popup == Popup::Lang {
                Popup::None
            } else {
                Popup::Lang
            };
        }),
    )
    .fill(p.panel)
    .radius(4.0)
    .border(p.border, 1.0);
    let lang_menu: Option<AnyView<State>> = if lang_open {
        let item = |label: &str, code: &str, key: &str, pal: &Palette, on_press: fn(&mut State)| {
            let p = *pal;
            let hov = is_hover(hover, key);
            let bg = if hov { p.hover } else { p.panel };
            let view = SizedBox(Some(150.0), Some(28.0)).child(
                GestureDetector(
                    container(
                        Align(
                            Alignment::new(-1.0, 0.0),
                            Padding(
                                inset(10.0, 0.0, 10.0, 0.0),
                                text(label.to_string()).size(12.0).color(p.text),
                            ),
                        ),
                    )
                    .fill(bg),
                )
                .on_tap(move |s: &mut State| {
                    s.popup = Popup::None;
                    on_press(s);
                }),
            );
            let _ = code;
            hover_wrap(any(view), key.to_string())
        };
        let items = vec![
            item("跟随系统语言", "", "lang-sys", pal, |s| {
                let l = crate::i18n::detect_lang();
                s.set_lang(l);
            }),
            item("中文", "", "lang-zh", pal, |s| s.set_lang(Lang::Zh)),
            item("English", "", "lang-en", pal, |s| s.set_lang(Lang::En)),
        ];
        Some(menu_panel(items, pal, 158.0))
    } else {
        None
    };
    let lang_portal = overlay_portal(lang_btn)
        .overlay(lang_menu)
        .placement(OverlayPlacement::on(OverlaySide::Bottom))
        .on_outside_tap(|s: &mut State| {
            if s.popup == Popup::Lang {
                s.popup = Popup::None;
            }
        })
        .on_escape(|s: &mut State| s.popup = Popup::None);

    let mut tabs_row: Vec<AnyView<State>> = vec![
        any(file_portal),
        ribbon_tab_item(state, pal, Tab::Home, "开始"),
        ribbon_tab_item(state, pal, Tab::Insert, "插入"),
        ribbon_tab_item(state, pal, Tab::View, "视图"),
    ];
    if state.tab == Tab::Table || state.was_in_table {
        tabs_row.push(ribbon_tab_item(state, pal, Tab::Table, "表格工具"));
    }
    tabs_row.push(ribbon_tab_item(state, pal, Tab::Help, "帮助"));

    let row_view = Padding(
        inset(12.0, 0.0, 8.0, 0.0),
        row()
            .cross_axis(CrossAxisAlignment::Center)
            .children(tabs_row)
            .child(any(SizedBox(Some(5.0), None)))
            .child(any(lang_portal))
            .flex(1, filler(clear())),
    );

    any(
        SizedBox(None, Some(31.0)).child(
            container(row_view)
                .fill(p.panel)
                .expand(),
        ),
    )
}
fn file_menu(state: &State, pal: &Palette) -> AnyView<State> {
    let hover = &state.hover;
    let it = |zh: &'static str, sc: &str, key: &str, pal: &Palette, f: fn(&mut State)| {
        menu_item(
            t(state.lang, zh).to_string(),
            sc.to_string(),
            key.to_string(),
            true,
            hover,
            pal,
            f,
        )
    };
    let sep = |pal: &Palette| {
        any(Padding(
            inset(0.0, 3.0, 0.0, 3.0),
            divider(pal.border),
        ))
    };
    let items = vec![
        it("新建", "Ctrl+N", "fm-new", pal, |s| s.new_blank()),
        it("打开…", "Ctrl+O", "fm-open", pal, |s| s.open_files()),
        it("保存", "Ctrl+S", "fm-save", pal, |s| {
            s.save();
        }),
        it("另存为…", "Ctrl+Shift+S", "fm-saveas", pal, |s| {
            s.save_as();
        }),
        sep(pal),
        it("导出为…", "", "fm-export", pal, |s| s.open_insert(Dialog::Export)),
        it("打印预览", "Ctrl+P", "fm-preview", pal, |s| {
            s.open_print_preview()
        }),
        it("打印", "", "fm-print", pal, |s| s.print_doc()),
        it("页面设置…", "", "fm-page", pal, |s| {
            s.open_insert(Dialog::PageSetup)
        }),
        sep(pal),
        it("退出", "Alt+F4", "fm-exit", pal, |s| s.request_exit()),
    ];
    menu_panel(items, pal, 238.0)
}

// -- Home -------------------------------------------------------------------

fn home_tab(state: &State, pal: &Palette, items: &mut Vec<AnyView<State>>) {
    let hover = &state.hover;
    let fmt = state.doc().editor.formatting();
    let can_undo = state.doc().editor.can_undo();
    let can_redo = state.doc().editor.can_redo();
    let lang = state.lang;

    // 剪贴板: paste-mode select
    let paste_open = state.popup == Popup::PasteMode;
    let paste_label = match state.paste_mode {
        PasteMode::Rich => t(lang, "保留格式"),
        PasteMode::Plain => t(lang, "纯文本"),
        PasteMode::Markdown => "Markdown",
        PasteMode::Image => t(lang, "图片"),
    };
    let paste_btn = GestureDetector(SizedBox(Some(96.0), Some(26.0)).child(
        container(Padding(
            inset(12.0, 0.0, 2.5, 0.0),
            row()
                .cross_axis(CrossAxisAlignment::Center)
                .child(any(
                    text(paste_label.to_string()).size(10.5).color(pal.text),
                ))
                .flex(1, filler(clear()))
                .child(any(
                    frust::icon(icons::CHEVRON_DOWN)
                        .size(16.0)
                        .stroke_width(1.8)
                        .color(pal.muted),
                )),
        ))
        .fill(pal.panel)
        .radius(4.0)
        .border(if paste_open { pal.accent } else { pal.border }, 1.0),
    ))
    .on_tap(|s: &mut State| {
        s.popup = if s.popup == Popup::PasteMode {
            Popup::None
        } else {
            Popup::PasteMode
        };
    });
    let paste_menu: Option<AnyView<State>> = if paste_open {
        let mk = |label: &'static str, hint: &'static str, mode: PasteMode, key: &str| {
            paste_menu_item(
                t(lang, label).to_string(),
                t(lang, hint).to_string(),
                key.to_string(),
                state.paste_mode == mode,
                hover,
                pal,
                move |s: &mut State| s.set_paste_mode(mode),
            )
        };
        Some(menu_panel(
            vec![
                mk("保留格式", "保留网页 / Word 样式", PasteMode::Rich, "pm-rich"),
                mk("纯文本", "只保留文字与换行", PasteMode::Plain, "pm-plain"),
                mk("Markdown", "把源码解析为标题、列表等", PasteMode::Markdown, "pm-md"),
                mk("图片", "把剪贴板图片插入正文", PasteMode::Image, "pm-img"),
            ],
            pal,
            244.0,
        ))
    } else {
        None
    };
    let paste_portal = overlay_portal(paste_btn)
        .overlay(paste_menu)
        .placement(OverlayPlacement::on(OverlaySide::Bottom))
        .on_outside_tap(|s: &mut State| {
            if s.popup == Popup::PasteMode {
                s.popup = Popup::None;
            }
        })
        .on_escape(|s: &mut State| s.popup = Popup::None);
    let paste_cell = SizedBox(Some(96.0), Some(63.0)).child(Padding(
        inset(0.0, 13.0, 0.0, 0.0),
        column()
            .cross_axis(CrossAxisAlignment::Start)
            .gap(2.0)
            .child(any(
                text(t(lang, "粘贴模式").to_string())
                    .size(10.5)
                    .color(pal.muted),
            ))
            .child(any(paste_portal)),
    ));
    items.push(group(state, "剪贴板", pal, vec![any(paste_cell)]));
    
    items.push(group(
        state,
        "编辑",
        pal,
        vec![
            icon_btn(icons::UNDO, t(lang, "撤销").into(), "h-undo".into(), false, can_undo, hover, pal, |s| {
                run_cmd(s, Command::Undo);
            }),
            icon_btn(icons::REDO, t(lang, "重做").into(), "h-redo".into(), false, can_redo, hover, pal, |s| {
                run_cmd(s, Command::Redo);
            }),
        ],
    ));
    
    items.push(group(
        state,
        "查找",
        pal,
        vec![
            icon_btn(icons::SEARCH, t(lang, "查找").into(), "h-find".into(), state.find.open, true, hover, pal, |s| {
                s.toggle_find();
            }),
            icon_btn(icons::REPLACE, t(lang, "替换").into(), "h-replace".into(), false, true, hover, pal, |s| {
                s.find.open = true;
                s.popup = Popup::None;
            }),
        ],
    ));
    
    items.push(group(
        state,
        "字体",
        pal,
        vec![
            icon_btn(icons::BOLD, t(lang, "加粗").into(), "h-bold".into(), fmt.bold, true, hover, pal, |s| {
                run_cmd(s, Command::ToggleBold);
            }),
            icon_btn(icons::ITALIC, t(lang, "斜体").into(), "h-italic".into(), fmt.italic, true, hover, pal, |s| {
                run_cmd(s, Command::ToggleItalic);
            }),
            icon_btn(icons::STRIKE, t(lang, "删除线").into(), "h-strike".into(), fmt.strike, true, hover, pal, |s| {
                run_cmd(s, Command::ToggleStrike);
            }),
            icon_btn(icons::CODE_INLINE, t(lang, "行内代码").into(), "h-code".into(), fmt.code, true, hover, pal, |s| {
                run_cmd(s, Command::ToggleCode);
            }),
            icon_btn(icons::SUPERSCRIPT, t(lang, "上标").into(), "h-sup".into(), fmt.superscript, true, hover, pal, |s| {
                run_cmd(s, Command::ToggleSuperscript);
            }),
            icon_btn(icons::SUBSCRIPT, t(lang, "下标").into(), "h-sub".into(), fmt.subscript, true, hover, pal, |s| {
                run_cmd(s, Command::ToggleSubscript);
            }),
        ],
    ));
    
    let tight = fmt.list == Some(false);
    let ordered = fmt.list == Some(true);
    items.push(group(
        state,
        "段落",
        pal,
        vec![
            icon_btn(icons::BULLET_LIST, t(lang, "项目符号").into(), "h-bullet".into(), tight, true, hover, pal, |s| {
                run_cmd(s, Command::SetBlock(BlockKind::Bullet));
            }),
            icon_btn(icons::ORDERED_LIST, t(lang, "编号").into(), "h-ordered".into(), ordered, true, hover, pal, |s| {
                run_cmd(s, Command::SetBlock(BlockKind::Ordered));
            }),
            icon_btn(icons::INDENT_DECREASE, t(lang, "减少缩进").into(), "h-outdent".into(), false, true, hover, pal, |s| {
                run_cmd(s, Command::Outdent);
            }),
            icon_btn(icons::INDENT_INCREASE, t(lang, "增加缩进").into(), "h-indent".into(), false, true, hover, pal, |s| {
                run_cmd(s, Command::Indent);
            }),
            icon_btn(icons::ALIGN_LEFT, t(lang, "左对齐").into(), "h-align-left".into(), fmt.align == TextAlign::Left, true, hover, pal, |s| {
                run_cmd(s, Command::SetAlign(TextAlign::Left));
            }),
            icon_btn(icons::ALIGN_CENTER, t(lang, "居中").into(), "h-align-center".into(), fmt.align == TextAlign::Center, true, hover, pal, |s| {
                run_cmd(s, Command::SetAlign(TextAlign::Center));
            }),
            icon_btn(icons::ALIGN_RIGHT, t(lang, "右对齐").into(), "h-align-right".into(), fmt.align == TextAlign::Right, true, hover, pal, |s| {
                run_cmd(s, Command::SetAlign(TextAlign::Right));
            }),
            icon_btn(icons::ALIGN_JUSTIFY, t(lang, "两端对齐").into(), "h-align-justify".into(), fmt.align == TextAlign::Justify, true, hover, pal, |s| {
                run_cmd(s, Command::SetAlign(TextAlign::Justify));
            }),
            icon_btn(icons::QUOTE, t(lang, "引用").into(), "h-quote".into(), fmt.quote, true, hover, pal, |s| {
                run_cmd(s, Command::SetBlock(BlockKind::Quote));
            }),
        ],
    ));
    
    // 样式 gallery: 正文 + 标题 1..6
    let block = fmt.block;
    let mut styles: Vec<AnyView<State>> = Vec::new();
    styles.push(style_card(
        t(lang, "正文").to_string(),
        "h-p".into(),
        block == BlockKind::Paragraph,
        0,
        hover,
        pal,
        |s| {
            run_cmd(s, Command::SetBlock(BlockKind::Paragraph));
        },
    ));
    for level in 1..=6u8 {
        let zh: &'static str = match level {
            1 => "标题1",
            2 => "标题2",
            3 => "标题3",
            4 => "标题4",
            5 => "标题5",
            _ => "标题6",
        };
        let label = if lang == Lang::Zh {
            format!("标题 {level}")
        } else {
            t(lang, zh).to_string()
        };
        styles.push(style_card(
            label,
            format!("h-h{level}"),
            block == BlockKind::Heading(level),
            level,
            hover,
            pal,
            move |s| {
                run_cmd(s, Command::SetBlock(BlockKind::Heading(level)));
            },
        ));
    }
    items.push(group(state, "样式", pal, styles));
}

fn hint_box(state: &State, pal: &Palette, zh: &'static str) -> AnyView<State> {
    let lang = state.lang;
    let pal = *pal;
    any(Padding(
        inset(18.0, 12.0, 12.0, 8.0),
        SizedBox(
            Some(300.0),
            None,
        )
        .child(text(t_sized(lang, zh)).size(11.0).color(pal.muted)),
    ))
}

fn t_sized(lang: Lang, zh: &'static str) -> String {
    match zh {
        "hint-view" => t(
            lang,
            "渲染、源码、对照、阅读均支持缩放。对照模式将鼠标移到某一栏后，可用 Ctrl+滚轮单独缩放该栏。",
        )
        .to_string(),
        "hint-insert" => t(
            lang,
            "Mermaid 支持流程、时序、甘特等图；公式支持行内 $…$ 与公式块 $$…$$，也可从插入页签插入。",
        )
        .to_string(),
        "hint-home" => t(
            lang,
            "Markdown 优先，Word 式操作；支持 Mermaid、公式、上下标与多格式导出。作者信息见关于小文。",
        )
        .to_string(),
        _ => String::new(),
    }
}

// -- Insert -----------------------------------------------------------------

fn insert_tab(state: &State, pal: &Palette, items: &mut Vec<AnyView<State>>) {
    let hover = &state.hover;
    let lang = state.lang;
    let p = *pal;

    // 表格 button with an 8 × 10 picker popup.
    let grid_open = state.popup == Popup::TableGrid;
    let table_btn = icon_btn(
        icons::TABLE,
        t(lang, "表格").into(),
        "i-table".into(),
        grid_open,
        true,
        hover,
        pal,
        |s: &mut State| {
            s.popup = if s.popup == Popup::TableGrid {
                Popup::None
            } else {
                Popup::TableGrid
            };
        },
    );
    let grid_menu: Option<AnyView<State>> = if grid_open {
        let mut grid_rows: Vec<AnyView<State>> = Vec::new();
        let pick = state.grid_pick;
        for r in 0..10usize {
            let mut cells: Vec<AnyView<State>> = Vec::new();
            for c in 0..8usize {
                let lit = r < pick.0 && c < pick.1;
                let cell = SizedBox(Some(15.0), Some(15.0)).child(
                    container(colored_box::<State>().fill(if lit { p.accent_weak } else { p.panel }).expand())
                        .radius(2.0)
                        .border(if lit { p.accent } else { p.border }, 1.0),
                );
                let hit = GestureDetector(
                    mouse_region(any(cell))
                        .cursor(CursorIcon::Pointer)
                        .on_enter(move |s: &mut State| {
                            s.grid_pick = (r + 1, c + 1);
                        }),
                )
                .on_tap(move |s: &mut State| {
                    s.popup = Popup::None;
                    s.doc_mut()
                        .editor
                        .execute(Command::InsertTable { rows: r + 1, columns: c + 1 });
                });
                cells.push(any(hit));
            }
            grid_rows.push(any(row().gap(2.0).children(cells)));
        }
        let label = format!(
            "{} {} × {}",
            t(lang, "插入"),
            pick.0.max(1),
            pick.1.max(1)
        );
        let content = column()
            .cross_axis(CrossAxisAlignment::Center)
            .gap(5.0)
            .child(any(row_views_list(grid_rows)))
            .child(any(text(label).size(11.5).color(p.text)));
        Some(any(
            container(Padding(inset(8.0, 8.0, 8.0, 8.0), content))
                .fill(p.panel)
                .radius(6.0)
                .border(p.border, 1.0),
        ))
    } else {
        None
    };
    let table_portal = overlay_portal(table_btn)
        .overlay(grid_menu)
        .placement(OverlayPlacement::on(OverlaySide::Bottom))
        .on_outside_tap(|s: &mut State| {
            if s.popup == Popup::TableGrid {
                s.popup = Popup::None;
            }
        })
        .on_escape(|s: &mut State| s.popup = Popup::None);

    let buttons = vec![
        any(table_portal),
        icon_btn(icons::LINK, t(lang, "链接").into(), "i-link".into(), false, true, hover, pal, |s| {
            s.open_insert(Dialog::InsertLink);
        }),
        icon_btn(icons::IMAGE, t(lang, "图片").into(), "i-image".into(), false, true, hover, pal, |s| {
            s.open_insert(Dialog::InsertImage);
        }),
        icon_btn(icons::MERMAID, "Mermaid".into(), "i-mermaid".into(), false, true, hover, pal, |s| {
            s.open_insert(Dialog::InsertMermaid);
        }),
        icon_btn(icons::SIGMA, t(lang, "公式").into(), "i-formula".into(), false, true, hover, pal, |s| {
            s.open_insert(Dialog::InsertFormula);
        }),
        icon_btn(icons::CODE_BLOCK, t(lang, "代码块").into(), "i-code".into(), false, true, hover, pal, |s| {
            run_cmd(s, Command::SetBlock(BlockKind::Code));
        }),
        icon_btn(icons::MINUS, t(lang, "分割线").into(), "i-rule".into(), false, true, hover, pal, |s| {
            run_cmd(s, Command::InsertRule);
        }),
    ];
    items.push(group(state, "插入", pal, buttons));
    items.push(hint_box(state, pal, "hint-insert"));
}

/// `column().child()` only takes one view per call; append rows one by one.
fn row_views_list(rows: Vec<AnyView<State>>) -> AnyView<State> {
    let mut col = column().gap(2.0);
    for r in rows {
        col = col.child(any(r));
    }
    any(col)
}

// -- View -------------------------------------------------------------------

fn view_tab(state: &State, pal: &Palette, items: &mut Vec<AnyView<State>>) {
    let hover = &state.hover;
    let lang = state.lang;
    let mode = state.view_mode;
    let zoom = (state.active_zoom() * 100.0).round() as i32;
    let compare = mode == DocMode::Compare;
    let split_vis = state.split_visible();

    items.push(group(
        state,
        "模式",
        pal,
        vec![
            icon_btn(icons::FILE_TEXT, t(lang, "渲染").into(), "v-render".into(), mode == DocMode::Render, true, hover, pal, |s| {
                s.set_doc_mode(DocMode::Render);
            }),
            icon_btn(icons::FILE_CODE, t(lang, "源码").into(), "v-source".into(), mode == DocMode::Source, true, hover, pal, |s| {
                s.set_doc_mode(DocMode::Source);
            }),
            icon_btn(icons::COLUMNS, t(lang, "对照").into(), "v-compare".into(), mode == DocMode::Compare, true, hover, pal, |s| {
                s.set_doc_mode(DocMode::Compare);
            }),
            icon_btn(icons::EYE, t(lang, "阅读").into(), "v-reading".into(), mode == DocMode::Reading, true, hover, pal, |s| {
                s.set_doc_mode(DocMode::Reading);
            }),
        ],
    ));
    
    items.push(group(
        state,
        "页面",
        pal,
        vec![
            icon_btn(icons::ROWS, t(lang, "分页").into(), "v-pages".into(), state.paginated, true, hover, pal, |s| {
                s.toggle_paginated();
            }),
            icon_btn(icons::SETTINGS2, t(lang, "页面设置").into(), "v-pagesetup".into(), false, true, hover, pal, |s| {
                s.open_insert(Dialog::PageSetup);
            }),
        ],
    ));
    
    // 分屏 (0.47): 分屏 / 垂直 / 水平 / 同步 / 差异
    let split_active = compare || state.split_open;
    items.push(group(
        state,
        "分屏",
        pal,
        vec![
            icon_btn(
                icons::PANEL_RIGHT,
                t(lang, "分屏").into(),
                "v-split".into(),
                split_active,
                !compare,
                hover,
                pal,
                |s| s.toggle_split(),
            ),
            icon_btn(
                icons::COLUMNS,
                t(lang, "垂直").into(),
                "v-split-v".into(),
                state.split_axis == SplitAxis::Vertical && split_vis,
                true,
                hover,
                pal,
                |s| s.choose_split_axis(SplitAxis::Vertical),
            ),
            icon_btn(
                icons::ROWS,
                t(lang, "水平").into(),
                "v-split-h".into(),
                state.split_axis == SplitAxis::Horizontal && split_vis,
                true,
                hover,
                pal,
                |s| s.choose_split_axis(SplitAxis::Horizontal),
            ),
            icon_btn(
                icons::REFRESH_CW,
                t(lang, "同步").into(),
                "v-sync".into(),
                state.sync_scroll && compare,
                compare,
                hover,
                pal,
                |s| s.toggle_sync_scroll(),
            ),
            icon_btn(
                icons::DIFF,
                t(lang, "差异").into(),
                "v-diff".into(),
                state.diff_mode && compare,
                compare,
                hover,
                pal,
                |s| s.toggle_diff_mode(),
            ),
        ],
    ));
    
    items.push(group(
        state,
        "显示",
        pal,
        vec![
            icon_btn(icons::SUN, t(lang, "浅色").into(), "v-light".into(), state.appearance == Appearance::Light, true, hover, pal, |s| {
                s.set_appearance(Appearance::Light);
            }),
            icon_btn(icons::MOON, t(lang, "深色").into(), "v-dark".into(), state.appearance == Appearance::Dark, true, hover, pal, |s| {
                s.set_appearance(Appearance::Dark);
            }),
            icon_btn(icons::EYE_CARE, t(lang, "护眼").into(), "v-eye".into(), state.appearance == Appearance::Eye, true, hover, pal, |s| {
                s.set_appearance(Appearance::Eye);
            }),
            icon_btn(icons::MONITOR, t(lang, "跟随系统").into(), "v-system".into(), state.appearance == Appearance::System, true, hover, pal, |s| {
                s.set_appearance(Appearance::System);
            }),
        ],
    ));
    
    items.push(group(
        state,
        "输出",
        pal,
        vec![
            icon_btn(icons::DOWNLOAD, t(lang, "导出").into(), "v-export".into(), false, true, hover, pal, |s| {
                s.open_insert(Dialog::Export);
            }),
            icon_btn(icons::FILE_TEXT, t(lang, "打印预览").into(), "v-preview".into(), false, true, hover, pal, |s| {
                s.open_print_preview();
            }),
            icon_btn(icons::PRINTER, t(lang, "打印").into(), "v-print".into(), false, true, hover, pal, |s| {
                s.print_doc();
            }),
        ],
    ));
    
    let zoom_label = format!("{zoom}%");
    items.push(group(
        state,
        "缩放",
        pal,
        vec![
            icon_btn(icons::ZOOM_OUT, t(lang, "缩小").into(), "v-zoomout".into(), false, zoom > 50, hover, pal, |s| {
                s.zoom_by(-5.0);
            }),
            any(
                SizedBox(Some(44.0), Some(52.0)).child(
                    Align(
                        Alignment::CENTER,
                        text(zoom_label).size(12.0).color(pal.text).weight(FontWeight::MEDIUM),
                    ),
                ),
            ),
            icon_btn(icons::ZOOM_IN, t(lang, "放大").into(), "v-zoomin".into(), false, zoom < 250, hover, pal, |s| {
                s.zoom_by(5.0);
            }),
        ],
    ));
    items.push(hint_box(state, pal, "hint-view"));
}

// -- Table tools (contextual) ----------------------------------------------

fn table_tab(state: &State, pal: &Palette, items: &mut Vec<AnyView<State>>) {
    let hover = &state.hover;
    let lang = state.lang;
    let align = state.doc().editor.formatting().column_align;

    items.push(group(
        state,
        "行",
        pal,
        vec![
            icon_btn(icons::ARROW_UP_TO_LINE, t(lang, "上方插入行").into(), "t-above".into(), false, true, hover, pal, |s| {
                run_cmd(s, Command::InsertRow { below: false });
            }),
            icon_btn(icons::ARROW_DOWN_TO_LINE, t(lang, "下方插入行").into(), "t-below".into(), false, true, hover, pal, |s| {
                run_cmd(s, Command::InsertRow { below: true });
            }),
            icon_btn(icons::TRASH, t(lang, "删除当前行").into(), "t-delrow".into(), false, true, hover, pal, |s| {
                run_cmd(s, Command::DeleteRow);
            }),
        ],
    ));
    
    items.push(group(
        state,
        "列",
        pal,
        vec![
            icon_btn(icons::ARROW_LEFT_TO_LINE, t(lang, "左侧插入列").into(), "t-left".into(), false, true, hover, pal, |s| {
                run_cmd(s, Command::InsertColumn { right: false });
            }),
            icon_btn(icons::ARROW_RIGHT_TO_LINE, t(lang, "右侧插入列").into(), "t-right".into(), false, true, hover, pal, |s| {
                run_cmd(s, Command::InsertColumn { right: true });
            }),
            icon_btn(icons::TRASH, t(lang, "删除当前列").into(), "t-delcol".into(), false, true, hover, pal, |s| {
                run_cmd(s, Command::DeleteColumn);
            }),
        ],
    ));
    
    items.push(group(
        state,
        "对齐",
        pal,
        vec![
            icon_btn(icons::ALIGN_LEFT, t(lang, "列左对齐").into(), "t-align-l".into(), align == Some(ColumnAlign::Left), true, hover, pal, |s| {
                run_cmd(s, Command::SetColumnAlign(ColumnAlign::Left));
            }),
            icon_btn(icons::ALIGN_CENTER, t(lang, "列居中").into(), "t-align-c".into(), align == Some(ColumnAlign::Center), true, hover, pal, |s| {
                run_cmd(s, Command::SetColumnAlign(ColumnAlign::Center));
            }),
            icon_btn(icons::ALIGN_RIGHT, t(lang, "列右对齐").into(), "t-align-r".into(), align == Some(ColumnAlign::Right), true, hover, pal, |s| {
                run_cmd(s, Command::SetColumnAlign(ColumnAlign::Right));
            }),
        ],
    ));
    
    items.push(group(
        state,
        "表格",
        pal,
        vec![icon_btn(icons::TRASH, t(lang, "删除表格").into(), "t-deltable".into(), false, true, hover, pal, |s| {
            run_cmd(s, Command::DeleteTable);
        })],
    ));
}

// -- Help -------------------------------------------------------------------

fn help_tab(state: &State, pal: &Palette, items: &mut Vec<AnyView<State>>) {
    let hover = &state.hover;
    let lang = state.lang;
    items.push(group(
        state,
        "帮助",
        pal,
        vec![
            icon_btn(icons::BOOK_OPEN, t(lang, "快捷键").into(), "hp-keys".into(), false, true, hover, pal, |s| {
                s.dialog = Some(Dialog::Shortcuts);
            }),
            icon_btn(icons::INFO, t(lang, "关于小文").into(), "hp-about".into(), false, true, hover, pal, |s| {
                s.dialog = Some(Dialog::About);
            }),
        ],
    ));
        let about_icon: AnyView<State> = match &state.app_icon {
        Some(src) => any(SizedBox(Some(38.0), Some(38.0)).child(frust::Image(src.clone()))),
        None => any(SizedBox(Some(38.0), Some(38.0))),
    };
    let about_inline = Padding(
        inset(5.0, 0.0, 5.0, 0.0),
        row()
            .cross_axis(CrossAxisAlignment::Center)
            .gap(9.0)
            .child(about_icon)
            .child(any(
                column()
                    .gap(2.0)
                    .child(any(
                        text("小文 Doc Lite".to_string())
                            .size(12.0)
                            .color(pal.text)
                            .weight(FontWeight::SEMI_BOLD),
                    ))
                    .child(any(
                        text(format!("v{APP_VERSION} · {}", t(lang, "多文件版")))
                            .size(11.0)
                            .color(pal.muted),
                    )),
            )),
    );
    items.push(group(
        state,
        "版本",
        pal,
        vec![any(
            SizedBox(Some(190.0), Some(54.0)).child(Align(
                Alignment::new(-1.0, 0.0),
                about_inline,
            )),
        )],
    ));
}

// ---------------------------------------------------------------------------
// Workspace (single / split / compare panes)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaneKind {
    Primary,
    Mirror,
    Split,
}

fn pane_editor(doc: &crate::model::Doc, kind: PaneKind) -> &frust_markdown_editor::EditorState {
    match kind {
        PaneKind::Primary => &doc.editor,
        PaneKind::Mirror => doc.mirror.as_ref().unwrap_or(&doc.editor),
        PaneKind::Split => doc.split.as_ref().unwrap_or(&doc.editor),
    }
}

fn workspace(state: &mut State, pal: &Palette) -> AnyView<State> {
    let mode = state.view_mode;
    let dark = state.appearance.is_dark();
    let p = *pal;
    let lang = state.lang;
    match mode {
        DocMode::Compare => {
            let ai = state.active_index();
            let left_md = state.docs[ai].editor.markdown();
            let ti = state.compare_target_index();
            let right_md = state.docs[ti].markdown();
            let diff = if state.diff_mode {
                Some(crate::diff::compute(&left_md, &right_md))
            } else {
                None
            };
            let changes = diff.as_ref().map(|d| d.changes);

            // Left pane head: 左侧文档 + document picker + counts + zoom
            let lines = left_md.lines().count().max(1);
            let chars = left_md.chars().count();
            let meta = if lang.is_en() {
                format!("{lines} lines · {chars} chars")
            } else {
                format!("{lines} 行 · {chars} 字符")
            };
            let left_zoom = (state.compare_source_zoom * 100.0).round() as i32;
            let left_head = pane_head(
                icons::FILE_CODE,
                t(lang, "左侧文档").to_string(),
                vec![
                    doc_select(state, true, pal),
                    meta_label(meta, p.muted, pal),
                    pane_zoom(
                        left_zoom,
                        "cz-left",
                        &state.hover,
                        pal,
                        |s| s.zoom_by_side(-10.0, CompareSide::Source),
                        |s| s.zoom_by_side(10.0, CompareSide::Source),
                    ),
                ],
                pal,
            );
            let left_body: AnyView<State> = if let Some(d) = diff.as_ref() {
                diff_pane(state, pal, d.left.clone(), true, dark)
            } else {
                pane_view(state, pal, PaneKind::Primary)
            };

            // Right pane head: 右侧文档 + target picker + 差异/同步 + count + zoom
            let right_zoom = (state.compare_render_zoom * 100.0).round() as i32;
            let mut right_tools = vec![doc_select(state, false, pal)];
            right_tools.push(compare_toggle(
                icons::DIFF,
                t(lang, "差异").to_string(),
                "ct-diff".into(),
                state.diff_mode,
                &state.hover,
                pal,
                |s| s.toggle_diff_mode(),
            ));
            right_tools.push(compare_toggle(
                if state.sync_scroll { icons::LINK2 } else { icons::UNLINK },
                t(lang, "同步").to_string(),
                "ct-sync".into(),
                state.sync_scroll,
                &state.hover,
                pal,
                |s| s.toggle_sync_scroll(),
            ));
            if let Some(n) = changes {
                let label = if n == 0 {
                    t(lang, "无差异").to_string()
                } else if lang.is_en() {
                    format!("{n} changes")
                } else {
                    format!("{n} 处差异")
                };
                let color = if n > 0 { p.accent } else { p.muted };
                right_tools.push(meta_label(label, color, pal));
            }
            right_tools.push(pane_zoom(
                right_zoom,
                "cz-right",
                &state.hover,
                pal,
                |s| s.zoom_by_side(-10.0, CompareSide::Render),
                |s| s.zoom_by_side(10.0, CompareSide::Render),
            ));
            let right_head = pane_head(
                icons::FILE_TEXT,
                t(lang, "右侧文档").to_string(),
                right_tools,
                pal,
            );
            let right_body: AnyView<State> = if let Some(d) = diff.as_ref() {
                diff_pane(state, pal, d.right.clone(), false, dark)
            } else {
                pane_view(state, pal, PaneKind::Mirror)
            };

            let left_section = column()
                .cross_axis(CrossAxisAlignment::Stretch)
                .child(any(left_head))
                .flex(1, container(left_body).fill(p.editor_bg));
            let right_section = column()
                .cross_axis(CrossAxisAlignment::Stretch)
                .child(any(right_head))
                .flex(1, container(right_body).fill(p.editor_bg));

            let ratio = state.compare_split.clamp(MIN_SPLIT, MAX_SPLIT);
            let lf = ratio.round() as u32;
            let rf = 100u32.saturating_sub(lf);
            if state.split_axis == SplitAxis::Vertical {
                any(row()
                    .cross_axis(CrossAxisAlignment::Stretch)
                    .flex(lf, left_section)
                    .child(any(split_divider(state, pal)))
                    .flex(rf, right_section))
            } else {
                any(column()
                    .cross_axis(CrossAxisAlignment::Stretch)
                    .flex(lf, left_section)
                    .child(any(split_divider(state, pal)))
                    .flex(rf, right_section))
            }
        }
        _ => {
            if !state.split_open {
                return any(container(pane_view(state, pal, PaneKind::Primary)).fill(p.editor_bg));
            }
            let ai = state.active_index();
            let doc = &state.docs[ai];
            let doc_title = doc.title(lang);
            let zoom_pct = (doc.zoom * 100.0).round() as i32;
            let (left_head, right_head): (AnyView<State>, AnyView<State>) = match mode {
                DocMode::Render => (
                    pane_head(icons::FILE_TEXT, doc_title, vec![], pal),
                    pane_head(icons::FILE_TEXT, t(lang, "当前文档").to_string(), vec![], pal),
                ),
                DocMode::Reading => (
                    pane_head(icons::EYE, doc_title, vec![], pal),
                    pane_head(icons::EYE, t(lang, "阅读预览").to_string(), vec![], pal),
                ),
                _ => {
                    let src = doc.editor.markdown();
                    let lines = src.lines().count().max(1);
                    let chars = src.chars().count();
                    let meta = if lang.is_en() {
                        format!("{lines} lines · {chars} chars")
                    } else {
                        format!("{lines} 行 · {chars} 字符")
                    };
                    (
                        pane_head(
                            icons::FILE_CODE,
                            t(lang, "Markdown源码").to_string(),
                            vec![
                                meta_label(meta, p.muted, pal),
                                pane_zoom(
                                    zoom_pct,
                                    "sz-src",
                                    &state.hover,
                                    pal,
                                    |s| s.zoom_by(-10.0),
                                    |s| s.zoom_by(10.0),
                                ),
                            ],
                            pal,
                        ),
                        pane_head(
                            icons::FILE_CODE,
                            t(lang, "Markdown源码").to_string(),
                            vec![],
                            pal,
                        ),
                    )
                }
            };
            let left_pane = column()
                .cross_axis(CrossAxisAlignment::Stretch)
                .child(any(left_head))
                .flex(1, container(pane_view(state, pal, PaneKind::Primary)).fill(p.editor_bg));
            let right_pane = column()
                .cross_axis(CrossAxisAlignment::Stretch)
                .child(any(right_head))
                .flex(1, container(pane_view(state, pal, PaneKind::Split)).fill(p.editor_bg));
            let ratio = state.split_ratio.clamp(MIN_SPLIT, MAX_SPLIT);
            let lf = ratio.round() as u32;
            let rf = 100u32.saturating_sub(lf);
            if state.split_axis == SplitAxis::Vertical {
                any(row()
                    .cross_axis(CrossAxisAlignment::Stretch)
                    .flex(lf, left_pane)
                    .child(any(split_divider(state, pal)))
                    .flex(rf, right_pane))
            } else {
                any(column()
                    .cross_axis(CrossAxisAlignment::Stretch)
                    .flex(lf, left_pane)
                    .child(any(split_divider(state, pal)))
                    .flex(rf, right_pane))
            }
        }
    }
}

/// 36 px pane header: icon + 600-weight title at the left, tools at the right,
/// 1 px bottom border over the panel colour (0.47 `.pane-head`).
fn pane_head(
    icon: StrokedIconSource,
    title: String,
    tools: Vec<AnyView<State>>,
    pal: &Palette,
) -> AnyView<State> {
    let mut inner = row()
        .cross_axis(CrossAxisAlignment::Center)
        .gap(6.0)
        .child(any(frust::icon(icon).size(14.0).stroke_width(2.0).color(pal.text)))
        .child(any(
            text(title)
                .size(11.5)
                .color(pal.text)
                .weight(FontWeight::SEMI_BOLD),
        ))
        .flex(1, filler(clear()));
    for tool in tools {
        inner = inner.child(any(tool));
    }
    let body = SizedBox(None, Some(35.0)).child(Padding(
        inset(14.0, 0.0, 14.0, 0.0),
        Align(Alignment::new(-1.0, 0.0), inner),
    ));
    any(
        column()
            .cross_axis(CrossAxisAlignment::Stretch)
            .child(any(container(body).fill(pal.panel)))
            .child(any(SizedBox(None, Some(1.0)).child(
                colored_box::<State>().fill(pal.border).expand(),
            ))),
    )
}

fn meta_label(label: String, color: Color, _pal: &Palette) -> AnyView<State> {
    any(text(label).size(11.0).color(color))
}

/// `− 100% ＋` pane zoom control (0.47 `.pane-zoom`).
fn pane_zoom(
    percent: i32,
    key_prefix: &str,
    hover: &Option<String>,
    pal: &Palette,
    on_minus: impl Fn(&mut State) + 'static,
    on_plus: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let minus_key = format!("{key_prefix}-minus");
    let plus_key = format!("{key_prefix}-plus");
    let minus = pane_zoom_btn("−", minus_key, hover, pal, on_minus);
    let plus = pane_zoom_btn("＋", plus_key, hover, pal, on_plus);
    any(row()
        .cross_axis(CrossAxisAlignment::Center)
        .gap(4.0)
        .child(any(minus))
        .child(any(
            SizedBox(Some(38.0), None).child(
                Align(
                    Alignment::CENTER,
                    text(format!("{percent}%"))
                        .size(11.5)
                        .color(p.muted),
                ),
            ),
        ))
        .child(any(plus)))
}

fn pane_zoom_btn(
    glyph: &'static str,
    key: String,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let bg = if hov { p.hover } else { p.panel };
    let body = SizedBox(Some(20.0), Some(20.0)).child(
        container(
            GestureDetector(Align(
                Alignment::CENTER,
                text(glyph.to_string()).size(12.0).color(p.text),
            ))
            .on_tap(on_press),
        )
        .fill(bg)
        .radius(3.0)
        .border(p.border, 1.0),
    );
    hover_wrap(any(body), key)
}

/// 0.47 `.compare-toggle`: icon + label pill button, 24 px tall.
fn compare_toggle(
    icon: StrokedIconSource,
    label: String,
    key: String,
    active: bool,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let (bg, border, fg) = if active {
        (p.accent_weak, p.accent, p.accent)
    } else if hov {
        (p.hover, p.border, p.text)
    } else {
        (p.panel, p.border, p.muted)
    };
    let body = SizedBox(Some(54.0), Some(24.0)).child(
        container(
            GestureDetector(
                Padding(
                    inset(7.0, 0.0, 7.0, 0.0),
                    row()
                        .cross_axis(CrossAxisAlignment::Center)
                        .gap(4.0)
                        .child(any(frust::icon(icon).size(13.0).stroke_width(2.0).color(fg)))
                        .child(any(text(label).size(11.0).color(fg))),
                ),
            )
            .on_tap(on_press),
        )
        .fill(bg)
        .radius(4.0)
        .border(border, 1.0),
    );
    hover_wrap(any(body), key)
}

/// Compare document picker (0.47 `<select class="compare-doc-select">`).
fn doc_select(state: &State, left: bool, pal: &Palette) -> AnyView<State> {
    let lang = state.lang;
    let p = *pal;
    let popup = if left {
        Popup::CompareLeftDoc
    } else {
        Popup::CompareRightDoc
    };
    let open = state.popup == popup;
    let active_i = state.active_index();
    let label = if left {
        state.docs[active_i].title(lang)
    } else {
        match state.compare_target {
            Some(id) => state
                .docs
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.title(lang))
                .unwrap_or_else(|| t(lang, "跟随当前文档").to_string()),
            None => t(lang, "跟随当前文档").to_string(),
        }
    };
    let width = if left { 150.0 } else { 160.0 };
    let pbtn = popup.clone();
    let btn = container(
        GestureDetector(
            SizedBox(Some(width), Some(24.0)).child(Padding(
                inset(6.0, 0.0, 6.0, 0.0),
                row()
                    .cross_axis(CrossAxisAlignment::Center)
                    .gap(4.0)
                    .child(any(text(label).size(11.0).color(p.text)))
                    .flex(1, filler(clear()))
                    .child(any(
                        frust::icon(icons::CHEVRON_DOWN).size(12.0).stroke_width(2.0).color(p.muted),
                    )),
            )),
        )
        .on_tap(move |s: &mut State| {
            s.popup = if s.popup == pbtn {
                Popup::None
            } else {
                pbtn.clone()
            };
        }),
    )
    .fill(p.panel)
    .radius(4.0)
    .border(p.border, 1.0);

    let menu: Option<AnyView<State>> = if open {
        let hover = &state.hover;
        let mut rows: Vec<AnyView<State>> = Vec::new();
        if !left {
            rows.push(doc_pick_item(
                t(lang, "跟随当前文档").to_string(),
                "cd-follow".into(),
                state.compare_target.is_none(),
                hover,
                pal,
                |s| s.set_compare_target(None),
            ));
        }
        for (i, d) in state.docs.iter().enumerate() {
            let id = d.id;
            let title = d.title(lang);
            let selected = if left {
                i == active_i
            } else {
                state.compare_target == Some(id)
            };
            let key = format!("cd-{}-{id}", if left { "l" } else { "r" });
            rows.push(doc_pick_item(title, key, selected, hover, pal, move |s| {
                if left {
                    s.activate(i);
                } else {
                    s.set_compare_target(Some(id));
                }
            }));
        }
        Some(menu_panel(rows, pal, 200.0))
    } else {
        None
    };
    let pout = popup;
    let portal = overlay_portal(btn)
        .overlay(menu)
        .placement(OverlayPlacement::on(OverlaySide::Bottom))
        .on_outside_tap(move |s: &mut State| {
            if s.popup == pout {
                s.popup = Popup::None;
            }
        })
        .on_escape(|s: &mut State| s.popup = Popup::None);
    hover_wrap(
        any(portal),
        if left { "cd-left".into() } else { "cd-right".into() },
    )
}

fn doc_pick_item(
    label: String,
    key: String,
    selected: bool,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let bg = if hov { p.hover } else { p.panel };
    let fg = if selected { p.accent } else { p.text };
    let mut content = row()
        .cross_axis(CrossAxisAlignment::Center)
        .gap(6.0)
        .child(any(text(label).size(12.0).color(fg)))
        .flex(1, filler(clear()));
    if selected {
        content = content.child(any(frust::icon(icons::CHECK).size(12.0).stroke_width(2.0).color(p.accent)));
    }
    let view = SizedBox(Some(192.0), Some(28.0)).child(
        GestureDetector(
            container(Padding(inset(8.0, 0.0, 8.0, 0.0), Align(Alignment::new(-1.0, 0.0), content)))
                .fill(bg)
                .radius(4.0),
        )
        .on_tap(move |s: &mut State| {
            s.popup = Popup::None;
            on_press(s);
        }),
    );
    hover_wrap(any(view), key)
}

/// 6 px draggable divider between the panes (drag 28–72 %, double-click reset).
fn split_divider(state: &State, pal: &Palette) -> AnyView<State> {
    let p = *pal;
    let vertical = state.split_axis == SplitAxis::Vertical;
    let active = state.divider_active;
    let hovered = is_hover(&state.hover, "split-divider");
    let color = if active || hovered { p.accent } else { p.border };
    let bar = if vertical {
        any(SizedBox(Some(6.0), None).child(colored_box::<State>().fill(color).expand()))
    } else {
        any(SizedBox(None, Some(6.0)).child(colored_box::<State>().fill(color).expand()))
    };
    let cursor = if vertical {
        CursorIcon::ColResize
    } else {
        CursorIcon::RowResize
    };
    let gesture = GestureDetector(bar)
        .on_pan_start(move |s: &mut State, _d| {
            s.divider_active = true;
        })
        .on_pan_update(move |s: &mut State, d: frust::DragUpdateDetails| {
            let delta = if vertical {
                d.delta.x as f32
            } else {
                d.delta.y as f32
            };
            if delta == 0.0 {
                return;
            }
            let total = if vertical {
                crate::win::client_logical_size()
                    .map(|(w, _)| w)
                    .unwrap_or(1000.0)
            } else {
                let h = crate::win::client_logical_size()
                    .map(|(_, h)| h)
                    .unwrap_or(720.0);
                let chrome = 39.0 + 84.0 + 26.0 + if s.find.open { 41.0 } else { 0.0 };
                (h - chrome).max(120.0)
            };
            let next = s.split_ratio() + delta / total.max(1.0) * 100.0;
            s.set_split_ratio(next);
        })
        .on_pan_end(move |s: &mut State, _d| {
            s.divider_active = false;
        })
        .on_double_tap(|s: &mut State, _d| {
            s.reset_split_ratio();
        });
    let region = mouse_region(gesture)
        .cursor(cursor)
        .on_enter(|s: &mut State| {
            if s.hover.as_deref() != Some("split-divider") {
                s.hover = Some("split-divider".into());
            }
        })
        .on_exit(|s: &mut State| {
            if s.hover.as_deref() == Some("split-divider") {
                s.hover = None;
            }
        });
    any(region)
}

/// One diff block: rounded translucent background plus a 3px inset stripe on
/// the left edge (mirrors 0.47's `.diff-del` / `.diff-add` box-shadow).
/// Painted directly instead of via `Row` + `Stretch`/`expand()`: inside the
/// scroll column the height bound is infinite, and `Flex` collapses a
/// stretched cross axis to zero there (the row measured 0 tall and painted
/// outside its parent's background).
struct DiffBlock<State: 'static> {
    child: AnyView<State>,
    bg: Color,
    bar: Option<Color>,
}

struct DiffBlockWidget {
    child: frust::authoring::ChildPod,
    bg: Color,
    bar: Option<Color>,
}

impl<State: 'static> frust::View<State> for DiffBlock<State> {
    type Element = DiffBlockWidget;

    fn build(&self, ctx: &mut frust::authoring::BuildCtx<'_>) -> DiffBlockWidget {
        DiffBlockWidget {
            child: frust::authoring::build_child(&self.child, ctx),
            bg: self.bg,
            bar: self.bar,
        }
    }

    fn rebuild(
        &self,
        prev: &Self,
        element: &mut DiffBlockWidget,
        ctx: &mut frust::authoring::BuildCtx<'_>,
    ) -> frust::authoring::ChangeFlags {
        let mut flags = frust::authoring::ChangeFlags::NONE;
        if prev.bg != self.bg || prev.bar != self.bar {
            element.bg = self.bg;
            element.bar = self.bar;
            flags |= frust::authoring::ChangeFlags::PAINT;
        }
        flags
            | frust::authoring::rebuild_child(&prev.child, &self.child, &mut element.child, ctx)
    }

    fn teardown(&self, element: &mut DiffBlockWidget, ctx: &mut frust::authoring::BuildCtx<'_>) {
        frust::authoring::teardown_child(&self.child, &mut element.child, ctx);
    }
}

impl frust::authoring::Widget for DiffBlockWidget {
    fn layout(
        &mut self,
        ctx: &mut frust::authoring::LayoutCtx,
        bc: &frust::authoring::BoxConstraints,
    ) -> frust::kurbo::Size {
        let size = self.child.layout_child(ctx, bc);
        self.child.set_origin(frust::kurbo::Point::ZERO);
        bc.constrain(size)
    }

    fn paint(&mut self, ctx: &mut frust::authoring::PaintCtx, scene: &mut dyn frust::authoring::PaintScene) {
        let origin = ctx.origin();
        let size = ctx.size();
        if self.bg != clear() {
            scene.fill_rounded_rect(origin, size, 3.0, self.bg);
        }
        if let Some(bar) = self.bar {
            scene.push_clip_rounded(origin, size, 3.0);
            scene.fill_rect(
                origin,
                frust::kurbo::Size::new(3.0, size.height),
                bar,
            );
            scene.pop_clip();
        }
        self.child.paint_child(ctx, scene);
    }

    fn event(
        &mut self,
        ctx: &mut frust::authoring::EventCtx,
        event: &frust::authoring::InputEvent,
    ) -> frust::authoring::EventResult {
        frust::authoring::route_event_single(&mut self.child, ctx, event)
    }

    fn semantics(&self, ctx: &mut frust::authoring::SemanticsCtx) {
        self.child.semantics_child(ctx);
    }

    fn hit_test_self(&self) -> bool {
        false
    }

    frust::authoring::visit_children!(child);
}

fn diff_row(
    content: String,
    changed: bool,
    add: bool,
    dark: bool,
    pal: &Palette,
) -> AnyView<State> {
    let p = *pal;
    // CSS-style straight (unpremultiplied) RGBA, exactly as 0.47's styles.css
    // declares them; Frust premultiplies internally.
    let (bg, bar) = if !changed {
        (clear(), None)
    } else if dark {
        if add {
            (
                Color::from_rgba8(74, 222, 128, 36),
                Some(Color::from_rgba8(74, 222, 128, 209)),
            )
        } else {
            (
                Color::from_rgba8(248, 113, 113, 36),
                Some(Color::from_rgba8(248, 113, 113, 209)),
            )
        }
    } else if add {
        (
            Color::from_rgba8(22, 163, 74, 26),
            Some(Color::from_rgba8(22, 163, 74, 184)),
        )
    } else {
        (
            Color::from_rgba8(220, 38, 38, 26),
            Some(Color::from_rgba8(220, 38, 38, 184)),
        )
    };
    let body = Padding(
        inset(12.0, 6.0, 12.0, 6.0),
        text(content).size(12.5).color(p.text),
    );
    any(DiffBlock::<State> {
        child: any(body),
        bg,
        bar,
    })
}

/// Read-only block list for the compare view's 差异 mode: removed blocks in
/// red on the left, added blocks in green on the right; the two lists scroll
/// together while 同步 is on.
fn diff_pane(
    state: &mut State,
    pal: &Palette,
    rows: Vec<crate::diff::DiffRow>,
    left: bool,
    dark: bool,
) -> AnyView<State> {
    let p = *pal;
    let mut col = column().cross_axis(CrossAxisAlignment::Stretch).gap(2.0);
    if rows.is_empty() {
        let empty = if state.lang.is_en() {
            "(empty document)"
        } else {
            "（空文档）"
        };
        col = col.child(any(Padding(
            inset(18.0, 14.0, 18.0, 14.0),
            text(empty.to_string()).size(12.5).color(p.muted),
        )));
    }
    for row in rows {
        col = col.child(any(diff_row(row.text, row.changed, !left, dark, &p)));
    }
    let sheet = container(
        container(Padding(inset(10.0, 10.0, 10.0, 10.0), col)).fill(p.paper),
    )
    .fill(p.paper);
    let ctrl = if left {
        state.diff_left.clone()
    } else {
        state.diff_right.clone()
    };
    let sync = move |s: &mut State, info: frust::ScrollInfo| {
        if !(s.sync_scroll && s.view_mode == DocMode::Compare && s.diff_mode) {
            return;
        }
        if info.max_offset <= 0.5 {
            return;
        }
        let target = if left {
            s.diff_right.clone()
        } else {
            s.diff_left.clone()
        };
        let target_max = target.max_offset();
        if target_max <= 0.5 {
            return;
        }
        let want = (info.offset / info.max_offset).clamp(0.0, 1.0) * target_max;
        if (target.offset() - want).abs() > 1.0 {
            target.jump_to(want);
        }
    };
    let sv: frust::ScrollView<State> = scroll_view(container(sheet).fill(p.editor_bg))
        .controller(ctrl)
        .on_scroll(sync);
    any(sv)
}

fn pane_view(state: &mut State, pal: &Palette, kind: PaneKind) -> AnyView<State> {
    let doc = &state.docs[state.active_index()];
    let snapshot = pane_editor(doc, kind);
    let p = *pal;
    let view = markdown_editor(snapshot)
        .toolbar(false)
        .status_bar(false)
        .context_menu(kind != PaneKind::Mirror)
        .view(move |s: &mut State, action| {
            let ai = s.active_index();
            if kind == PaneKind::Mirror {
                let scrolled;
                let mut zoom_changed: Option<f32> = None;
                {
                    let Some(m) = s.docs[ai].mirror.as_mut() else {
                        return;
                    };
                    let before_y = m.scroll_y;
                    let output = m.update(action);
                    scrolled = (m.scroll_y - before_y).abs() > 0.01;
                    for ev in &output.events {
                        if let Event::ZoomChanged(z) = ev {
                            zoom_changed = Some(*z);
                        }
                    }
                }
                if let Some(z) = zoom_changed {
                    s.compare_render_zoom =
                        z.clamp(crate::app::ZOOM_MIN, crate::app::ZOOM_MAX);
                    s.compare_side = CompareSide::Render;
                    s.apply_compare_zoom();
                }
                if scrolled {
                    s.sync_compare_scroll(CompareSide::Render);
                }
                return;
            }

            // 0.47 paste modes: 保留格式 / 纯文本 / Markdown / 图片 handled at
            // the action boundary before the editor's own plain insertion.
            // The secondary pane edits its own state (its layout may differ
            // from the primary pane's), so keep the pre-edit snapshot to
            // commit onto the primary undo stack below.
            let pre_split = if kind == PaneKind::Split {
                s.docs[ai]
                    .split
                    .as_ref()
                    .map(|ed| (ed.doc.clone(), ed.sel))
            } else {
                None
            };
            let mut consumed = false;
            if let Some(text) = action.paste_text().map(str::to_owned) {
                let mode = s.paste_mode;
                let doc = &mut s.docs[ai];
                let edited = match kind {
                    PaneKind::Split => doc.split.as_mut(),
                    _ => Some(&mut doc.editor),
                };
                if let Some(ed) = edited {
                    consumed = crate::paste::handle_text_paste(ed, &text, mode);
                }
            }

            let mut changed = false;
            let mut moved = false;
            let mut scrolled = false;
            let mut zoom_changed: Option<f32> = None;
            let mut formula_clicked: Option<FormulaDialog> = None;

            if !consumed {
                let doc = &mut s.docs[ai];
                let before_y;
                let output;
                match kind {
                    PaneKind::Split => {
                        let Some(ed) = doc.split.as_mut() else {
                            return;
                        };
                        before_y = ed.scroll_y;
                        output = ed.update(action);
                        scrolled = (ed.scroll_y - before_y).abs() > 0.01;
                    }
                    _ => {
                        before_y = doc.editor.scroll_y;
                        output = doc.editor.update(action);
                        scrolled = (doc.editor.scroll_y - before_y).abs() > 0.01;
                    }
                }
                for ev in &output.events {
                    match ev {
                        Event::Changed => changed = true,
                        Event::SelectionChanged => moved = true,
                        Event::ZoomChanged(z) => zoom_changed = Some(*z),
                        Event::FormulaClicked {
                            block,
                            start,
                            end,
                            display,
                            tex,
                        } if kind == PaneKind::Primary => {
                            formula_clicked = Some(FormulaDialog {
                                block: *block,
                                start: *start,
                                end: *end,
                                display: *display,
                                tex: tex.clone(),
                                valid: crate::formula::formula_valid(tex),
                            });
                        }
                        _ => {}
                    }
                }
            } else {
                changed = true;
                moved = true;
            }

            match kind {
                PaneKind::Primary => {
                    if s.view_mode == DocMode::Compare {
                        if let Some(z) = zoom_changed {
                            s.compare_source_zoom =
                                z.clamp(crate::app::ZOOM_MIN, crate::app::ZOOM_MAX);
                            s.compare_side = CompareSide::Source;
                            s.apply_compare_zoom();
                        }
                        if changed {
                            s.refresh_compare_mirror();
                        }
                        if scrolled {
                            s.sync_compare_scroll(CompareSide::Source);
                        }
                    } else {
                        if let Some(z) = zoom_changed {
                            let z = z.clamp(crate::app::ZOOM_MIN, crate::app::ZOOM_MAX);
                            let doc = &mut s.docs[ai];
                            doc.zoom = z;
                            if let Some(sp) = doc.split.as_mut() {
                                sp.set_zoom(z);
                            }
                        }
                        if changed {
                            let doc = &mut s.docs[ai];
                            doc.sync_mirror();
                            doc.sync_split_from_primary();
                        }
                    }
                }
                PaneKind::Split => {
                    if let Some(z) = zoom_changed {
                        let z = z.clamp(crate::app::ZOOM_MIN, crate::app::ZOOM_MAX);
                        let doc = &mut s.docs[ai];
                        doc.zoom = z;
                        if let Some(sp) = doc.split.as_mut() {
                            sp.set_zoom(z);
                        }
                    }
                    if changed {
                        let doc = &mut s.docs[ai];
                        if let Some((prev_doc, prev_sel)) = pre_split {
                            doc.editor.undo.push(
                                markdown_editor_core::editor::Snapshot {
                                    doc: prev_doc,
                                    sel: prev_sel,
                                },
                            );
                            if doc.editor.undo.len() > 300 {
                                doc.editor.undo.remove(0);
                            }
                            doc.editor.redo.clear();
                        }
                        doc.sync_primary_from_split();
                        doc.sync_mirror();
                    }
                }
                PaneKind::Mirror => {}
            }

            if let Some(dialog) = formula_clicked {
                s.formula_edit = Some(dialog);
                s.popup = Popup::None;
                // Focus the popup field and place the caret at the end of the code.
                s.formula_focus.request();
            }
            if changed || moved {
                s.sync_table_tab();
            }
        });
    any(container(view).fill(p.editor_bg))
}

// ---------------------------------------------------------------------------
// Find bar
// ---------------------------------------------------------------------------

fn bar_btn(
    label: String,
    key: String,
    active: bool,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let bg = if active {
        p.accent_weak
    } else if hov {
        p.hover
    } else {
        p.panel
    };
    let fg = if active { p.accent } else { p.text };
    let body = container(
        GestureDetector(Padding(inset(9.0, 4.0, 9.0, 4.0), text(label).size(11.5).color(fg)))
            .on_tap(on_press),
    )
    .fill(bg)
    .radius(4.0)
    .border(if active { p.accent } else { p.border }, 1.0);
    hover_wrap(any(body), key)
}

fn find_bar(state: &State, pal: &Palette) -> AnyView<State> {
    let hover = &state.hover;
    let lang = state.lang;
    let p = *pal;
    let matches = state.find_matches();
    let n = matches.len();
    let count_label = if state.find.query.is_empty() {
        String::new()
    } else if n == 0 {
        t(lang, "未找到").to_string()
    } else {
        format!("{}/{}", (state.find.index.min(n.saturating_sub(1))) + 1, n)
    };

    let query_input = SizedBox(Some(180.0), Some(28.0)).child(
        text_input(
            state.find.query.clone(),
            |s: &mut State, v: String| {
                s.find.query = v;
                s.find.index = 0;
            },
        )
        .placeholder(t(lang, "查找内容").to_string()),
    );
    let replace_input = SizedBox(Some(180.0), Some(28.0)).child(
        text_input(
            state.find.replace.clone(),
            |s: &mut State, v: String| {
                s.find.replace = v;
            },
        )
        .placeholder(t(lang, "替换内容").to_string()),
    );

    let can_step = n > 0;
    let bar = row()
        .cross_axis(CrossAxisAlignment::Center)
        .gap(6.0)
        .child(any(text(t(lang, "查找内容").to_string()).size(11.5).color(p.muted)))
        .child(any(query_input))
        .child(any(bar_btn(
            t(lang, "上一个").to_string(),
            "fb-prev".into(),
            false,
            hover,
            pal,
            |s| {
                if s.find_matches().is_empty() {
                    return;
                }
                s.step_match(false);
            },
        )))
        .child(any(bar_btn(
            t(lang, "下一个").to_string(),
            "fb-next".into(),
            false,
            hover,
            pal,
            |s| {
                if s.find_matches().is_empty() {
                    return;
                }
                s.step_match(true);
            },
        )))
        .child(any(bar_btn(
            "Aa".to_string(),
            "fb-case".into(),
            state.find.case_sensitive,
            hover,
            pal,
            |s| {
                s.find.case_sensitive = !s.find.case_sensitive;
                s.find.index = 0;
            },
        )))
        .child(any(bar_btn(
            t(lang, "全字匹配").to_string(),
            "fb-word".into(),
            state.find.whole_word,
            hover,
            pal,
            |s| {
                s.find.whole_word = !s.find.whole_word;
                s.find.index = 0;
            },
        )))
        .child(any(
            SizedBox(Some(70.0), None).child(
                Align(
                    Alignment::new(-1.0, 0.0),
                    text(count_label).size(11.5).color(p.muted),
                ),
            ),
        ))
        .flex(1, filler(clear()))
        .child(any(text(t(lang, "替换为").to_string()).size(11.5).color(p.muted)))
        .child(any(replace_input))
        .child(any(bar_btn(
            t(lang, "替换").to_string(),
            "fb-replace".into(),
            false,
            hover,
            pal,
            |s| s.replace_one(),
        )))
        .child(any(bar_btn(
            t(lang, "全部替换").to_string(),
            "fb-replaceall".into(),
            false,
            hover,
            pal,
            |s| s.replace_all(),
        )))
        .child(mini_btn(icons::X, "关闭", "fb-close".into(), 24.0, 15.0, hover, pal, |s| {
            s.find.open = false;
        }));

    let can_step = can_step;
    let _ = can_step;
    any(
        column()
            .cross_axis(CrossAxisAlignment::Stretch)
            .child(any(SizedBox(None, Some(40.0)).child(
                Padding(
                    inset(12.0, 5.0, 12.0, 5.0),
                    bar,
                ),
            )))
            .child(any(SizedBox(None, Some(1.0)).child(
                colored_box::<State>().fill(p.border).expand(),
            ))),
    )
}

// ---------------------------------------------------------------------------
// Status bar (26 px)
// ---------------------------------------------------------------------------

fn status_bar(state: &State, pal: &Palette) -> AnyView<State> {
    let pal = *pal;
    let lang = state.lang;
    let doc = state.doc();
    let mode = state.view_mode;
    let compare = mode == DocMode::Compare;
    let words = doc.editor.word_count();
    let chars = crate::app::char_count_without_whitespace(&doc.markdown());
    let dirty = doc.is_dirty();
    let state_label = match mode {
        DocMode::Reading => t(lang, "只读阅读"),
        DocMode::Compare => t(
            lang,
            if state.diff_mode {
                "差异对比"
            } else {
                "源码对照"
            },
        ),
        DocMode::Source => t(lang, "源码编辑"),
        DocMode::Render => t(lang, "编辑中"),
    };
    let page_label = format!(
        "{} · {}",
        state.page.label(lang),
        t(lang, if state.paginated { "分页状态" } else { "连续" })
    );
    let mode_label = if compare {
        format!(
            "{} · {}",
            t(lang, "对照模式"),
            state.split_axis.label(lang)
        )
    } else {
        mode.status_label(lang).to_string()
    };
    let split_label: Option<String> = if state.split_visible() && !compare {
        Some(
            t(
                lang,
                if mode == DocMode::Reading {
                    "分屏 · 阅读预览"
                } else {
                    "分屏 · 双栏可编辑"
                },
            )
            .to_string(),
        )
    } else {
        None
    };
    let zoom_label = if compare {
        format!(
            "{} {}% · {} {}%",
            t(lang, "源码"),
            (state.compare_source_zoom * 100.0).round() as i32,
            t(lang, "渲染"),
            (state.compare_render_zoom * 100.0).round() as i32
        )
    } else {
        format!("{}%", (doc.zoom * 100.0).round() as i32)
    };
    let word_label = format!("{} {words}", t(lang, "字数"));
    let char_label = format!("{} {chars}", t(lang, "字符数"));
    let encoding = doc.meta.encoding.to_uppercase();
    let eol = doc.meta.eol.to_uppercase();
    let doc_count = state.docs.len();
    let count_label = if lang.is_en() {
        format!("{doc_count} document{}", if doc_count == 1 { "" } else { "s" })
    } else {
        format!("{doc_count} 个文档")
    };
    let message = if dirty {
        t(lang, "未保存").to_string()
    } else if state.message.is_empty() {
        t(lang, "就绪").to_string()
    } else {
        state.message.clone()
    };

    let cell = |content: String, color: Color| {
        any(Padding(
            inset(10.0, 0.0, 10.0, 0.0),
            Align(
                Alignment::new(-1.0, 0.0),
                text(content).size(11.0).color(color),
            ),
        ))
    };
    let msg_color = if dirty { pal.dirty } else { pal.muted };

    let mut row_view = row()
        .cross_axis(CrossAxisAlignment::Stretch)
        .child(cell(message, msg_color))
        .child(cell(state_label.to_string(), pal.muted))
        .child(cell(count_label, pal.muted));
    if let Some(label) = split_label {
        row_view = row_view.child(cell(label, pal.muted));
    }
    row_view = row_view
        .child(cell(word_label, pal.muted))
        .child(cell(char_label, pal.muted))
        .child(cell(encoding, pal.muted))
        .child(cell(eol, pal.muted))
        .flex(1, filler(pal.panel))
        .child(cell(
            page_label,
            if state.paginated { pal.accent } else { pal.muted },
        ))
        .child(cell(mode_label.to_string(), pal.muted))
        .child(cell(zoom_label, pal.muted));

    any(
        column()
            .cross_axis(CrossAxisAlignment::Stretch)
            .child(any(SizedBox(None, Some(1.0)).child(
                colored_box::<State>().fill(pal.border).expand(),
            )))
            .child(any(SizedBox(None, Some(25.0)).child(row_view))),
    )
}

// ---------------------------------------------------------------------------
// Dialogs
// ---------------------------------------------------------------------------

fn scrim(pal: &Palette) -> AnyView<State> {
    any(colored_box::<State>().fill(pal.scrim).expand())
}

fn dialog_button(
    label: String,
    key: String,
    primary: bool,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let bg = if primary {
        p.accent
    } else if hov {
        p.hover
    } else {
        clear()
    };
    let fg = if primary { p.accent_fg } else { p.text };
    let body = container(
        GestureDetector(Padding(
            inset(16.0, 6.0, 16.0, 6.0),
            Align(Alignment::CENTER, text(label).size(12.5).color(fg)),
        ))
        .on_tap(on_press),
    )
    .fill(bg)
    .radius(4.0)
    .border(if primary { p.accent } else { p.border }, 1.0);
    hover_wrap(any(body), key)
}

fn dialog_panel(
    title: String,
    width: f64,
    pal: &Palette,
    body: Vec<AnyView<State>>,
    buttons: Vec<AnyView<State>>,
) -> AnyView<State> {
    let mut col = column()
        .gap(12.0)
        .child(any(
            text(title)
                .size(16.0)
                .color(pal.text)
                .weight(FontWeight::SEMI_BOLD),
        ));
    for b in body {
        col = col.child(any(b));
    }
    if !buttons.is_empty() {
        col = col.child(any(
            row()
                .gap(8.0)
                .main_axis(frust::MainAxisAlignment::End)
                .children(buttons),
        ));
    }
    any(Align(
        Alignment::CENTER,
        SizedBox(
            Some(width),
            None,
        )
        .child(
            container(Padding(inset(24.0, 18.0, 24.0, 16.0), col))
                .fill(pal.paper)
                .radius(8.0)
                .border(pal.border, 1.0),
        ),
    ))
}

fn dialog_text(content: String, size: f64, color: Color) -> AnyView<State> {
    any(text(content).size(size as f32).color(color))
}

fn labeled_input(
    label: String,
    value: String,
    placeholder: String,
    width: f64,
    pal: &Palette,
    on_change: impl Fn(&mut State, String) + 'static,
) -> AnyView<State> {
    any(row()
        .cross_axis(CrossAxisAlignment::Center)
        .gap(8.0)
        .child(any(text(label).size(12.0).color(pal.muted)))
        .child(any(
            SizedBox(Some(width), Some(30.0)).child(text_input(value, on_change).placeholder(placeholder)),
        )))
}

fn choice_btn(
    label: String,
    key: String,
    active: bool,
    hover: &Option<String>,
    pal: &Palette,
    on_press: impl Fn(&mut State) + 'static,
) -> AnyView<State> {
    let p = *pal;
    let hov = is_hover(hover, &key);
    let bg = if active {
        p.accent_weak
    } else if hov {
        p.hover
    } else {
        p.panel
    };
    let fg = if active { p.accent } else { p.text };
    let body = container(
        GestureDetector(Padding(inset(12.0, 5.0, 12.0, 5.0), text(label).size(12.0).color(fg)))
            .on_tap(on_press),
    )
    .fill(bg)
    .radius(4.0)
    .border(if active { p.accent } else { p.border }, 1.0);
    hover_wrap(any(body), key)
}

// ---------------------------------------------------------------------------
// Formula editor (hover + click-to-edit)
// ---------------------------------------------------------------------------

fn apply_formula_text(s: &mut State, value: String) {
    let Some(mut dialog) = s.formula_edit.clone() else {
        return;
    };
    dialog.tex = value;
    dialog.valid = crate::formula::formula_valid(&dialog.tex);
    let trimmed_len = dialog.tex.trim().chars().count();
    let ai = s.active_index();
    let doc = &mut s.docs[ai];
    doc.editor.set_formula(
        dialog.block,
        dialog.start,
        dialog.end,
        dialog.display,
        &dialog.tex,
    );
    dialog.end = if dialog.display {
        trimmed_len
    } else {
        dialog.start + trimmed_len + 2
    };
    doc.sync_mirror();
    doc.sync_split_from_primary();
    s.formula_edit = Some(dialog);
}

struct FormulaPreview {
    tex: String,
    ink: Color,
    error: Color,
}

struct FormulaPreviewWidget {
    tex: String,
    ink: Color,
    error: Color,
}

impl<State: 'static> View<State> for FormulaPreview {
    type Element = FormulaPreviewWidget;

    fn build(&self, _ctx: &mut frust::authoring::BuildCtx<'_>) -> FormulaPreviewWidget {
        FormulaPreviewWidget {
            tex: self.tex.clone(),
            ink: self.ink,
            error: self.error,
        }
    }

    fn rebuild(
        &self,
        prev: &Self,
        element: &mut FormulaPreviewWidget,
        _ctx: &mut frust::authoring::BuildCtx<'_>,
    ) -> frust::authoring::ChangeFlags {
        let mut flags = frust::authoring::ChangeFlags::NONE;
        if prev.tex != self.tex {
            element.tex = self.tex.clone();
            flags |= frust::authoring::ChangeFlags::PAINT;
        }
        if prev.ink != self.ink || prev.error != self.error {
            element.ink = self.ink;
            element.error = self.error;
            flags |= frust::authoring::ChangeFlags::PAINT;
        }
        flags
    }
}

impl frust::authoring::Widget for FormulaPreviewWidget {
    fn layout(
        &mut self,
        _ctx: &mut frust::authoring::LayoutCtx,
        bc: &frust::authoring::BoxConstraints,
    ) -> frust::kurbo::Size {
        bc.constrain(frust::kurbo::Size::new(420.0, 150.0))
    }

    fn paint(
        &mut self,
        ctx: &mut frust::authoring::PaintCtx,
        scene: &mut dyn frust::authoring::PaintScene,
    ) {
        use frust_markdown_editor::extension::{
            Font, Point as FPoint, Text as FText, TextAlign as FAlign, TextBaseline as FBaseline,
        };
        let origin = ctx.origin();
        let size = ctx.size();
        let (w, h) = (size.width as f32, size.height as f32);
        let core = |c: Color| {
            let v = c.to_rgba8();
            frust_markdown_editor::Color::from_rgba8(v.r, v.g, v.b, v.a as f32 / 255.0)
        };
        let ink = core(self.ink);
        let error = core(self.error);
        let mut frame =
            frust_markdown_editor::preview_frame(frust_markdown_editor::geometry::Size::new(w, h));
        let mut drawn = false;
        if let Some(renderer) = frust_markdown_editor::extension::inline_math_renderer()
            && let Some(m) = renderer.measure(self.tex.trim(), 21.0)
        {
            let x = ((w - m.width) / 2.0).max(10.0);
            let baseline = h / 2.0 + (m.ascent - m.descent) / 2.0;
            renderer.draw(&mut frame, x, baseline, self.tex.trim(), 21.0, ink);
            drawn = true;
        }
        if !drawn {
            frame.fill_text(FText {
                content: "公式语法错误".to_string(),
                position: FPoint::new(w / 2.0, h / 2.0 - 9.0),
                color: error,
                size: 13.5,
                line_height: Some(18.0),
                font: Font::Sans,
                align_x: FAlign::Center,
                align_y: FBaseline::Top,
            });
        }
        scene.push_transform(frust::kurbo::Affine::translate((origin.x, origin.y)));
        frust_markdown_editor::replay_preview_frame(&frame, scene);
        scene.pop_transform();
    }
}

fn formula_editor_layer(state: &mut State, pal: &Palette) -> AnyView<State> {
    let Some(dialog) = state.formula_edit.clone() else {
        return any(colored_box::<State>().fill(clear()));
    };
    let p = *pal;
    let panel_w = 560.0_f64;
    let red = Color::from_rgba8(220, 38, 38, 255);
    let border_color = if dialog.valid { p.border } else { red };

    let header_left = row()
        .cross_axis(CrossAxisAlignment::Center)
        .gap(8.0)
        .child(any(
            text("公式编辑")
                .size(14.5)
                .color(p.text)
                .weight(FontWeight::SEMI_BOLD),
        ))
        .child(any(text("LaTeX").size(11.5).color(p.muted)));
    let close = hover_wrap(
        any(
            GestureDetector(container(Padding(
                inset(7.0, 2.0, 7.0, 4.0),
                text("×").size(19.0).color(p.muted),
            )))
            .on_tap(|s: &mut State| {
                s.formula_edit = None;
            }),
        ),
        "formula-close".into(),
    );
    let header = row()
        .cross_axis(CrossAxisAlignment::Center)
        .main_axis(frust::MainAxisAlignment::SpaceBetween)
        .child(any(header_left))
        .child(close);

    let input = text_input(dialog.tex.clone(), |s: &mut State, v: String| {
        apply_formula_text(s, v)
    })
    .multiline(7)
    .focus_handle(state.formula_focus.clone());
    let input_box = container(Padding(inset(10.0, 10.0, 10.0, 10.0), input))
        .fill(p.panel)
        .radius(8.0)
        .border(p.border, 1.0);

    let preview = FormulaPreview {
        tex: dialog.tex.clone(),
        ink: p.text,
        error: red,
    };
    let preview_box = container(Padding(
        inset(0.0, 0.0, 0.0, 0.0),
        SizedBox(Some(panel_w - 40.0), Some(150.0)).child(any(preview)),
    ))
    .fill(p.paper)
    .radius(8.0)
    .border(border_color, if dialog.valid { 1.0 } else { 1.5 });

    let hint = text("输入会实时更新正文语法错误时节点处会显示红框提示")
        .size(11.0)
        .color(p.muted);

    let col = column()
        .cross_axis(CrossAxisAlignment::Stretch)
        .gap(10.0)
        .child(any(header))
        .child(any(SizedBox(Some(panel_w - 40.0), Some(158.0)).child(input_box)))
        .child(any(preview_box))
        .child(any(hint));

    let panel = container(Padding(inset(20.0, 16.0, 20.0, 16.0), col))
        .fill(p.paper)
        .radius(12.0)
        .border(p.border, 1.0);
    let floating = SizedBox(Some(panel_w), None).child(panel);
    any(Align(
        Alignment::TOP_RIGHT,
        Padding(inset(0.0, 236.0, 14.0, 0.0), floating),
    ))
}

fn dialog_layer(state: &State, pal: &Palette, dialog: Dialog) -> AnyView<State> {
    let hover = &state.hover;
    let lang = state.lang;
    let p = *pal;

    match dialog {
        Dialog::About => {
            let body = vec![
                dialog_text(
                    format!("小文 Doc Lite v{APP_VERSION} · {}", t(lang, "多文件版")),
                    13.0,
                    p.accent,
                ),
                dialog_text(t(lang, "轻量、专注、Word 风格的 Markdown 桌面编辑器").to_string(), 12.5, p.text),
                dialog_text(format!("{}: {} / Wang Guan", t(lang, "作者"), t(lang, "王冠")), 12.5, p.text),
                dialog_text(format!("© 2026 {}", t(lang, "保留作者署名权")), 12.0, p.muted),
                dialog_text(
                    t(
                        lang,
                        "以 Markdown 为原文，提供接近 Word 的浏览、排版、绘图与打印体验。",
                    )
                    .to_string(),
                    12.0,
                    p.text,
                ),
            ];
            let buttons = vec![dialog_button(
                t(lang, "知道了").to_string(),
                "dlg-ok".into(),
                true,
                hover,
                pal,
                |s| s.dialog = None,
            )];
            dialog_panel(t(lang, "关于小文 DocLite").to_string(), 460.0, pal, body, buttons)
        }
        Dialog::Shortcuts => {
            let text_body = "Ctrl+N    新建\nCtrl+O    打开\nCtrl+S    保存\nCtrl+Shift+S  另存为\nCtrl+W    关闭当前页签\nCtrl+F    查找\nCtrl+H    替换\nCtrl+P    打印预览\nCtrl+Z / Ctrl+Y    撤销 / 重做\nCtrl+B    加粗\nCtrl+I    斜体\nCtrl+滚轮    缩放当前视图";
            let body = vec![dialog_text(text_body.to_string(), 12.5, p.text)];
            let buttons = vec![dialog_button(
                t(lang, "知道了").to_string(),
                "dlg-ok".into(),
                true,
                hover,
                pal,
                |s| s.dialog = None,
            )];
            dialog_panel(t(lang, "快捷键").to_string(), 520.0, pal, body, buttons)
        }
        Dialog::PageSetup => page_setup_dialog(state, pal),
        Dialog::Export => {
            let item = |kind: ExportKind, title: String, desc: String, key: String| -> AnyView<State> {
                let hov = is_hover(hover, &key);
                let bg = if hov { p.hover } else { p.panel };
                let content = column()
                    .gap(2.0)
                    .child(any(text(title).size(12.5).color(p.text).weight(FontWeight::MEDIUM)))
                    .child(any(text(desc).size(11.0).color(p.muted)));
                let view = SizedBox(Some(420.0), None).child(
                    GestureDetector(
                        container(Padding(inset(14.0, 9.0, 14.0, 9.0), content))
                            .fill(bg)
                            .radius(6.0)
                            .border(p.border, 1.0),
                    )
                    .on_tap(move |s: &mut State| s.export_doc(kind)),
                );
                hover_wrap(any(view), key)
            };
            let body = vec![
                item(
                    ExportKind::Docx,
                    t(lang, "Word 文档 (.docx)").to_string(),
                    t(lang, "保留标题、列表、表格与基础样式").to_string(),
                    "ex-docx".into(),
                ),
                item(
                    ExportKind::Doc,
                    t(lang, "Word 97-2003 (.doc)").to_string(),
                    t(lang, "RTF 兼容格式，Word / WPS 可直接打开").to_string(),
                    "ex-doc".into(),
                ),
                item(
                    ExportKind::Pdf,
                    t(lang, "PDF (.pdf)").to_string(),
                    t(lang, "A4 版式，保留当前排版与图形").to_string(),
                    "ex-pdf".into(),
                ),
                item(
                    ExportKind::Html,
                    "HTML (.html)".to_string(),
                    "standalone HTML".to_string(),
                    "ex-html".into(),
                ),
                item(
                    ExportKind::Txt,
                    t(lang, "纯文本 (.txt)").to_string(),
                    t(lang, "去掉 Markdown 标记后的正文").to_string(),
                    "ex-txt".into(),
                ),
            ];
            let buttons = vec![dialog_button(
                t(lang, "取消").to_string(),
                "dlg-cancel".into(),
                false,
                hover,
                pal,
                |s| s.dialog = None,
            )];
            dialog_panel(t(lang, "导出文档").to_string(), 440.0, pal, body, buttons)
        }
        Dialog::InsertLink => {
            let body = vec![labeled_input(
                t(lang, "链接地址").to_string(),
                state.input1.clone(),
                "https://example.com".into(),
                320.0,
                pal,
                |s, v| s.input1 = v,
            )];
            let buttons = vec![
                dialog_button(t(lang, "取消").to_string(), "dlg-cancel".into(), false, hover, pal, |s| {
                    s.dialog = None
                }),
                dialog_button(t(lang, "确定").to_string(), "dlg-ok".into(), true, hover, pal, |s| {
                    let url = s.input1.trim().to_string();
                    s.dialog = None;
                    if !url.is_empty() {
                        s.doc_mut()
                            .editor
                            .execute(Command::InsertText(format!("[{}]({})", url, url)));
                    }
                }),
            ];
            dialog_panel(t(lang, "插入链接").to_string(), 480.0, pal, body, buttons)
        }
        Dialog::InsertImage => {
            let body = vec![
                labeled_input(
                    t(lang, "图片地址").to_string(),
                    state.input1.clone(),
                    "https://… 或 本地路径".into(),
                    320.0,
                    pal,
                    |s, v| s.input1 = v,
                ),
                labeled_input(
                    t(lang, "替代文字").to_string(),
                    state.input2.clone(),
                    String::new(),
                    320.0,
                    pal,
                    |s, v| s.input2 = v,
                ),
            ];
            let buttons = vec![
                dialog_button(t(lang, "取消").to_string(), "dlg-cancel".into(), false, hover, pal, |s| {
                    s.dialog = None
                }),
                dialog_button(t(lang, "确定").to_string(), "dlg-ok".into(), true, hover, pal, |s| {
                    let url = s.input1.trim().to_string();
                    let alt = s.input2.trim().to_string();
                    s.dialog = None;
                    if url.is_empty() {
                        return;
                    }
                    if std::path::Path::new(&url).is_file() {
                        run_cmd(s, Command::InsertImageFile(std::path::PathBuf::from(&url)));
                    } else {
                        run_cmd(s, Command::InsertImageLink { url, alt });
                    }
                }),
            ];
            dialog_panel(t(lang, "插入图片").to_string(), 480.0, pal, body, buttons)
        }
        Dialog::InsertMermaid => {
            let body = vec![
                any(
                    SizedBox(Some(440.0), None).child(
                        text_input(state.input1.clone(), |s: &mut State, v: String| s.input1 = v)
                            .multiline(6),
                    ),
                ),
                dialog_text(
                    t(
                        lang,
                        "支持流程图、时序图、甘特图等 Mermaid 语法；插入后可在渲染模式直接看到图形。",
                    )
                    .to_string(),
                    11.5,
                    p.muted,
                ),
            ];
            let buttons = vec![
                dialog_button(t(lang, "取消").to_string(), "dlg-cancel".into(), false, hover, pal, |s| {
                    s.dialog = None
                }),
                dialog_button(t(lang, "确定").to_string(), "dlg-ok".into(), true, hover, pal, |s| {
                    let code = s.input1.trim().to_string();
                    s.dialog = None;
                    if !code.is_empty() {
                        s.doc_mut()
                            .editor
                            .execute(Command::InsertText(format!("\n```mermaid\n{code}\n```\n")));
                    }
                }),
            ];
            dialog_panel(t(lang, "插入 Mermaid 图").to_string(), 540.0, pal, body, buttons)
        }
        Dialog::InsertFormula => {
            let body = vec![
                any(
                    SizedBox(Some(440.0), None).child(
                        text_input(state.input1.clone(), |s: &mut State, v: String| s.input1 = v)
                            .multiline(2),
                    ),
                ),
                dialog_text(
                    format!(
                        "{}\n{}",
                        t(lang, "示例：E = mc^2, \\frac{a}{b}, \\sum_{i=1}^{n} i。"),
                        t(lang, "作为独立公式块否则插入行内公式")
                    ),
                    11.5,
                    p.muted,
                ),
            ];
            let buttons = vec![
                dialog_button(t(lang, "取消").to_string(), "dlg-cancel".into(), false, hover, pal, |s| {
                    s.dialog = None
                }),
                dialog_button(t(lang, "确定").to_string(), "dlg-ok".into(), true, hover, pal, |s| {
                    let code = s.input1.trim().to_string();
                    s.dialog = None;
                    if !code.is_empty() {
                        s.doc_mut()
                            .editor
                            .execute(Command::InsertText(format!("\n```math\n{code}\n```\n")));
                    }
                }),
            ];
            dialog_panel(t(lang, "插入公式").to_string(), 500.0, pal, body, buttons)
        }
        Dialog::ConfirmClose(i) => {
            let body = vec![dialog_text(
                t(lang, "当前文档有未保存的更改，继续操作将丢失这些更改。确定继续吗？").to_string(),
                12.5,
                p.text,
            )];
            let buttons = vec![
                dialog_button(t(lang, "保存").to_string(), "dlg-save".into(), true, hover, pal, move |s| {
                    s.dialog = None;
                    if s.save_index(i) {
                        s.close_now(i);
                    }
                }),
                dialog_button(t(lang, "不保存").to_string(), "dlg-discard".into(), false, hover, pal, move |s| {
                    s.dialog = None;
                    let idx = if i < s.docs.len() { i } else { s.active };
                    s.close_now(idx);
                }),
                dialog_button(t(lang, "取消").to_string(), "dlg-cancel".into(), false, hover, pal, |s| {
                    s.dialog = None
                }),
            ];
            dialog_panel(state.tr("关闭"), 420.0, pal, body, buttons)
        }
        Dialog::ConfirmExit => {
            let body = vec![dialog_text(
                t(lang, "当前文档有未保存的更改，继续操作将丢失这些更改。确定继续吗？").to_string(),
                12.5,
                p.text,
            )];
            let buttons = vec![
                dialog_button(t(lang, "保存").to_string(), "dlg-save".into(), true, hover, pal, |s| {
                    s.dialog = None;
                    let mut ok = true;
                    for i in 0..s.docs.len() {
                        if s.docs[i].is_dirty() && !s.save_index(i) {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        push_window_command(WindowCommand::RequestClose);
                    }
                }),
                dialog_button(t(lang, "不保存").to_string(), "dlg-discard".into(), false, hover, pal, |s| {
                    s.dialog = None;
                    push_window_command(WindowCommand::RequestClose);
                }),
                dialog_button(t(lang, "取消").to_string(), "dlg-cancel".into(), false, hover, pal, |s| {
                    s.dialog = None
                }),
            ];
            dialog_panel(state.tr("退出"), 420.0, pal, body, buttons)
        }
        Dialog::PrintPreview => print_preview(state, pal),
        Dialog::FindBar => dialog_panel("".into(), 300.0, pal, vec![], vec![]),
    }
}

fn page_setup_dialog(state: &State, pal: &Palette) -> AnyView<State> {
    let hover = &state.hover;
    let lang = state.lang;
    let p = *pal;

    let mut size_btns: Vec<AnyView<State>> = Vec::new();
    for k in crate::model::SizeKey::ALL {
        size_btns.push(choice_btn(
            k.label().to_string(),
            format!("ps-size-{}", k.label()),
            state.page.size == k,
            hover,
            pal,
            move |s: &mut State| {
                s.page.size = k;
                s.apply_look();
            },
        ));
    }
    let orient_btns = vec![
        choice_btn(
            t(lang, "纵向").to_string(),
            "ps-portrait".into(),
            !state.page.landscape,
            hover,
            pal,
            |s: &mut State| {
                s.page.landscape = false;
                s.apply_look();
            },
        ),
        choice_btn(
            t(lang, "横向").to_string(),
            "ps-landscape".into(),
            state.page.landscape,
            hover,
            pal,
            |s: &mut State| {
                s.page.landscape = true;
                s.apply_look();
            },
        ),
    ];

    let margin_labels = [t(lang, "上"), t(lang, "下"), t(lang, "左"), t(lang, "右")];
    // Fields order in state: top, right, bottom, left → display top, bottom, left, right.
    let order = [0usize, 2, 3, 1];
    let mut margin_row: Vec<AnyView<State>> = Vec::new();
    for (slot, label) in margin_labels.iter().enumerate() {
        let field = order[slot];
        margin_row.push(any(Padding(
            inset(0.0, 0.0, 10.0, 0.0),
            row()
                .cross_axis(CrossAxisAlignment::Center)
                .gap(5.0)
                .child(any(text(label.to_string()).size(12.0).color(p.muted)))
                .child(any(
                    SizedBox(Some(64.0), Some(30.0)).child(text_input(
                        state.margin_fields[field].clone(),
                        move |s: &mut State, v: String| {
                            s.margin_fields[field] = v;
                        },
                    )),
                )),
        )));
    }

    let body = vec![
        any(row()
            .cross_axis(CrossAxisAlignment::Center)
            .gap(8.0)
            .child(any(text(format!("{}: ", t(lang, "纸张尺寸"))).size(12.0).color(p.muted)))
            .children(size_btns)),
        any(row()
            .cross_axis(CrossAxisAlignment::Center)
            .gap(8.0)
            .child(any(text(format!("{}: ", t(lang, "页面方向"))).size(12.0).color(p.muted)))
            .children(orient_btns)),
        any(row()
            .cross_axis(CrossAxisAlignment::Center)
            .gap(8.0)
            .child(any(text(format!("{}: ", t(lang, "页边距 (mm)"))).size(12.0).color(p.muted)))
            .children(margin_row)),
        dialog_text(
            t(
                lang,
                "页面设置默认作为本机个人偏好保存，不写入 Markdown 文件；不同文档共用同一套页面设置。",
            )
            .to_string(),
            11.0,
            p.muted,
        ),
    ];

    let buttons = vec![
        dialog_button(t(lang, "恢复默认").to_string(), "ps-reset".into(), false, hover, pal, |s| {
            s.reset_page_setup();
        }),
        dialog_button(t(lang, "取消").to_string(), "dlg-cancel".into(), false, hover, pal, |s| {
            s.dialog = None
        }),
        dialog_button(t(lang, "应用").to_string(), "dlg-ok".into(), true, hover, pal, |s| {
            s.apply_page_setup();
            s.dialog = None;
        }),
    ];
    dialog_panel(t(lang, "页面设置").to_string(), 640.0, pal, body, buttons)
}

fn print_preview(state: &State, pal: &Palette) -> AnyView<State> {
    let lang = state.lang;
    let p = *pal;
    let title = format!("{} — {}", t(lang, "打印预览标题"), state.doc().title(lang));
    let preview: AnyView<State> = match state.print.as_ref() {
        Some(ed) => any(
            markdown_editor(ed)
                .toolbar(false)
                .status_bar(false)
                .context_menu(false)
                .view(|s: &mut State, action| {
                    if let Some(pr) = s.print.as_mut() {
                        let _ = pr.update(action);
                    }
                }),
        ),
        None => filler(p.bg),
    };
    let header = row()
        .cross_axis(CrossAxisAlignment::Center)
        .child(any(text(title).size(14.0).color(p.text).weight(FontWeight::SEMI_BOLD)))
        .flex(1, filler(p.paper))
        .child(any(
            Padding(
                inset(0.0, 0.0, 8.0, 0.0),
                container(
                    GestureDetector(Padding(
                        inset(14.0, 6.0, 14.0, 6.0),
                        text(t(lang, "打印").to_string()).size(12.5).color(p.accent_fg),
                    ))
                    .on_tap(|s: &mut State| s.print_doc()),
                )
                .fill(p.accent)
                .radius(4.0),
            ),
        ))
        .child(any(container(
            GestureDetector(Padding(
                inset(14.0, 6.0, 14.0, 6.0),
                text(t(lang, "关闭").to_string()).size(12.5).color(p.text),
            ))
            .on_tap(|s: &mut State| {
                s.dialog = None;
                s.print = None;
            }),
        )
        .radius(4.0)
        .border(p.border, 1.0)));

    let panel = column()
        .child(any(Padding(inset(14.0, 10.0, 14.0, 10.0), header)))
        .child(any(SizedBox(None, Some(1.0)).child(
            colored_box::<State>().fill(p.border).expand(),
        )))
        .child(any(
            SizedBox(Some(900.0), Some(600.0)).child(container(preview).fill(p.bg)),
        ));

    any(Align(
        Alignment::CENTER,
        SizedBox(
            Some(900.0),
            None,
        )
        .child(
            container(panel)
                .fill(p.paper)
                .radius(8.0)
                .border(p.border, 1.0),
        ),
    ))
}

// Keep imports used even when features are trimmed.
#[allow(dead_code)]
fn _touch(_: PasteMode, _: theme::Palette) {
    let _ = theme::palette(Appearance::Light);
}
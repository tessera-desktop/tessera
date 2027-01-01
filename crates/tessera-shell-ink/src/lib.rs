//! Ink — interactive full-output screen annotation glass (`ChromeLayer::Ink`,
//! ADR-0316).
//!
//! Three-state lifecycle:
//! - [`InkMode::Destroyed`]: dormant; zero composition, zero input capture,
//!   hardware plane bypasses unaffected.
//! - [`InkMode::Editing`]: intercepts pointer and keyboard input over the
//!   output to draw vector strokes (pen, highlighter, arrow, rectangle) and place
//!   inline text notes (with full Wayland IME / CJK support via [`TextField`]),
//!   with a floating minimalist toolbar at the bottom edge.
//! - [`InkMode::Pinned`]: exits editing while keeping every stroke and
//!   text note visible on the glass; toolbar hides and all pointer/keyboard input
//!   passes strictly through to underlying windows (`click-through`). A blank
//!   pinned canvas keeps its history without blocking hardware planes.
//!
//! Clearing the canvas (`InkAction::Clear`) removes all strokes and text
//! notes while keeping the canvas alive in its current active mode (and is
//! undoable); only `InkAction::Destroy` tears down the canvas and returns
//! to [`InkMode::Destroyed`].

use portico_ui::{
    Align, Color, CornerRadii, Frame, Input, Insets, LayoutOpts, Rect as UiRect, TextSpan,
};
use tessera_design::{Design, materials};
use tessera_desktop::ink::{InkColor, InkMark, validate_marks};
use tessera_desktop::window::Window;
use tessera_desktop::workspace::WorkspaceSnapshot;
use tessera_i18n::Localizer;
use tessera_primitives::input::{KeyChar, Mods, TextInputState, XKB_KEY_Escape, XKB_KEY_Return};
use tessera_primitives::{Point, Rect, Size};

use tessera_shell::component::{Chrome, ChromeEvents, ChromeLayer, ChromeUpdate, CursorShape};
use tessera_shell::widgets::text_field::{TextEdit, TextField};

mod render;
mod toolbar;

const MIN_POINT_DISTANCE_SQ: f32 = 4.0; // 2.0 logical px decimation

/// High-contrast presentation color palette (RGBA).
const PALETTE: [[u8; 4]; 5] = [
    [245, 250, 255, 255], // Cool White
    [255, 77, 94, 255],   // Signal Red
    [255, 184, 48, 255],  // Amber
    [52, 211, 153, 255],  // Mint
    [56, 189, 248, 255],  // Sky
];

fn agent_color(color: InkColor) -> [u8; 4] {
    PALETTE[match color {
        InkColor::White => 0,
        InkColor::Red => 1,
        InkColor::Amber => 2,
        InkColor::Mint => 3,
        InkColor::Sky => 4,
    }]
}

fn tool_color(mut rgba: [u8; 4], tool: InkTool) -> [u8; 4] {
    if tool == InkTool::Highlighter {
        rgba[3] = 104;
    }
    rgba
}

/// Lifecycle state of Ink (ADR-0316).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InkMode {
    /// Canvas does not exist; zero rendering, zero input capture.
    #[default]
    Destroyed,
    /// Canvas is active and intercepts pointer/keyboard for drawing and text.
    Editing,
    /// Canvas stays visible on top while all input passes through underneath.
    Pinned,
}

/// Active drawing/annotation tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InkTool {
    #[default]
    Pen,
    Highlighter,
    Arrow,
    Rect,
    Text,
}

impl InkTool {
    const fn stroke_width(self) -> f32 {
        match self {
            Self::Pen => 3.0,
            Self::Highlighter => 16.0,
            Self::Arrow => 3.0,
            Self::Rect => 2.5,
            Self::Text => 0.0,
        }
    }
}

/// Discrete lifecycle commands dispatched to [`Ink`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InkAction {
    /// `Destroyed -> Editing`, `Editing -> Pinned`, `Pinned -> Editing`.
    Toggle,
    /// Clear all strokes and text notes without destroying the canvas.
    Clear,
    /// Destroy the canvas and return to [`InkMode::Destroyed`].
    Destroy,
}

/// One vector stroke or geometric shape in logical output coordinates.
/// Rendered natively on the compositor's Primary canvas via `optics-gfx`.
#[derive(Debug, Clone, PartialEq)]
pub struct InkStroke {
    pub tool: InkTool,
    pub color: [u8; 4],
    pub width: f32,
    pub points: Vec<(f32, f32)>,
}

impl InkStroke {
    // A single point can draw a pen dot. Arrows and rectangles require
    // a second endpoint, and very narrow rectangles paint no interior.
    fn drawable(&self) -> bool {
        match self.tool {
            InkTool::Pen | InkTool::Highlighter => !self.points.is_empty(),
            InkTool::Arrow => self.points.len() >= 2,
            InkTool::Rect => matches!(
                self.points.as_slice(),
                [(x0, y0), (x1, y1), ..] if (x1 - x0).abs() > 1. && (y1 - y0).abs() > 1.
            ),
            InkTool::Text => false,
        }
    }

    /// Conservative logical bounding rectangle covering the stroke, its width,
    /// anti-aliasing fringe, and any arrowhead wings.
    #[must_use]
    pub fn logical_bounds(&self) -> Option<Rect> {
        let &(first_x, first_y) = self.points.first()?;
        let mut min_x = first_x;
        let mut min_y = first_y;
        let mut max_x = first_x;
        let mut max_y = first_y;
        for &(x, y) in &self.points[1..] {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        let extra = match self.tool {
            InkTool::Arrow => self.width + 24.0,
            _ => self.width * 0.5 + 4.0,
        };
        let x0 = (min_x - extra).floor() as i32;
        let y0 = (min_y - extra).floor() as i32;
        let x1 = (max_x + extra).ceil() as i32;
        let y1 = (max_y + extra).ceil() as i32;
        Some(Rect {
            origin: Point { x: x0, y: y0 },
            size: Size {
                w: (x1 - x0).max(1),
                h: (y1 - y0).max(1),
            },
        })
    }
}

/// One committed text note in logical output coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct InkText {
    pub position: (f32, f32),
    pub color: [u8; 4],
    pub text: String,
}

struct ActiveTextDraft {
    position: (f32, f32),
    color: [u8; 4],
    field: TextField,
}

#[derive(Debug, Clone)]
enum UndoEntry {
    Stroke,
    Text,
    Clear {
        strokes: Vec<InkStroke>,
        texts: Vec<InkText>,
    },
}

/// Ink — compositor-owned screen annotation glass (`ChromeLayer::Ink`).
pub struct Ink {
    // Manual lifecycle, independent of the ephemeral desktop lease.
    mode: InkMode,
    agent_strokes: Vec<InkStroke>,
    agent_texts: Vec<InkText>,
    tool: InkTool,
    color_index: usize,
    strokes: Vec<InkStroke>,
    active_stroke: Option<InkStroke>,
    texts: Vec<InkText>,
    active_text: Option<ActiveTextDraft>,
    undo_stack: Vec<UndoEntry>,
    redo_strokes: Vec<InkStroke>,
    redo_texts: Vec<InkText>,
    prev_mouse_down: bool,
    design: Design,
    stroke_revision: u64,
}

impl Default for Ink {
    fn default() -> Self {
        Self::new()
    }
}

impl Ink {
    #[must_use]
    pub fn new() -> Self {
        Self {
            mode: InkMode::Destroyed,
            agent_strokes: Vec::new(),
            agent_texts: Vec::new(),
            tool: InkTool::Pen,
            color_index: 0,
            strokes: Vec::new(),
            active_stroke: None,
            texts: Vec::new(),
            active_text: None,
            undo_stack: Vec::new(),
            redo_strokes: Vec::new(),
            redo_texts: Vec::new(),
            prev_mouse_down: false,
            design: Design::dark(),
            stroke_revision: 0,
        }
    }

    pub fn mode(&self) -> InkMode {
        if self.mode == InkMode::Destroyed && self.has_agent_marks() {
            InkMode::Pinned
        } else {
            self.mode
        }
    }

    fn has_agent_marks(&self) -> bool {
        !self.agent_strokes.is_empty() || !self.agent_texts.is_empty()
    }

    /// Replace only the active desktop lease's marks. These are always
    /// click-through and cannot appear in user undo or redo history.
    pub fn set_agent_marks(
        &mut self,
        marks: Vec<InkMark>,
        bounds: Rect,
    ) -> Result<(), &'static str> {
        if self.mode == InkMode::Editing && !marks.is_empty() {
            return Err("Ink is being edited");
        }
        validate_marks(&marks, bounds)?;
        self.agent_strokes.clear();
        self.agent_texts.clear();
        let xy = |p: Point| (p.x as f32, p.y as f32);
        for mark in marks {
            let (tool, color, points) = match mark {
                InkMark::Text { at, color, text } => {
                    self.agent_texts.push(InkText {
                        position: xy(at),
                        color: agent_color(color),
                        text,
                    });
                    continue;
                }
                InkMark::Arrow { color, points } => (InkTool::Arrow, color, points.to_vec()),
                InkMark::Rect { color, points } => (InkTool::Rect, color, points.to_vec()),
                InkMark::Pen { color, points } => (InkTool::Pen, color, points),
                InkMark::Highlighter { color, points } => (InkTool::Highlighter, color, points),
            };
            self.agent_strokes.push(InkStroke {
                tool,
                color: tool_color(agent_color(color), tool),
                width: tool.stroke_width(),
                points: points.into_iter().map(xy).collect(),
            });
        }
        self.bump_strokes();
        Ok(())
    }

    /// Copy the visible canvas for rendering in another shell or theme.
    /// Exclude undo history, input state and uncommitted IME composition.
    #[must_use]
    pub fn snapshot(&self) -> Self {
        let mut copy = Self {
            mode: self.mode,
            tool: self.tool,
            color_index: self.color_index,
            strokes: self.strokes.clone(),
            texts: self.texts.clone(),
            active_stroke: self.active_stroke.clone(),
            agent_strokes: self.agent_strokes.clone(),
            agent_texts: self.agent_texts.clone(),
            stroke_revision: self.stroke_revision,
            ..Self::new()
        };
        if let Some(draft) = &self.active_text {
            copy.texts.push(InkText {
                position: draft.position,
                color: draft.color,
                text: draft.field.text().to_owned(),
            });
        }
        copy
    }

    /// Borrow the same ordered paths for drawing and damage tracking.
    pub fn visible_strokes(&self) -> impl Iterator<Item = &InkStroke> {
        // Committed paths have already passed finish_active_stroke or
        // validate_marks. A live shape may still lack its second corner.
        self.strokes
            .iter()
            .chain(&self.agent_strokes)
            .chain(self.active_stroke.as_ref().filter(|path| path.drawable()))
    }

    fn bump_strokes(&mut self) {
        self.stroke_revision = self.stroke_revision.wrapping_add(1);
    }

    fn current_color(&self) -> [u8; 4] {
        tool_color(PALETTE[self.color_index % PALETTE.len()], self.tool)
    }

    fn commit_active_text(&mut self) {
        if let Some(draft) = self.active_text.take() {
            let trimmed = draft.field.text().trim();
            if !trimmed.is_empty() {
                self.texts.push(InkText {
                    position: draft.position,
                    color: draft.color,
                    text: draft.field.text().to_owned(),
                });
                self.undo_stack.push(UndoEntry::Text);
                self.redo_strokes.clear();
                self.redo_texts.clear();
            }
        }
    }

    fn finish_active_stroke(&mut self) {
        if let Some(stroke) = self.active_stroke.take()
            && stroke.drawable()
        {
            self.strokes.push(stroke);
            self.undo_stack.push(UndoEntry::Stroke);
            self.redo_strokes.clear();
            self.redo_texts.clear();
            self.bump_strokes();
        }
    }

    pub fn clear_agent_marks(&mut self) {
        if self.has_agent_marks() {
            self.agent_strokes.clear();
            self.agent_texts.clear();
            self.bump_strokes();
        }
    }

    fn clear_canvas(&mut self) {
        self.clear_agent_marks();
        self.commit_active_text();
        self.finish_active_stroke();
        if self.strokes.is_empty() && self.texts.is_empty() {
            return;
        }
        let had_strokes = !self.strokes.is_empty();
        let prev_strokes = std::mem::take(&mut self.strokes);
        let prev_texts = std::mem::take(&mut self.texts);
        self.undo_stack.push(UndoEntry::Clear {
            strokes: prev_strokes,
            texts: prev_texts,
        });
        self.redo_strokes.clear();
        self.redo_texts.clear();
        if had_strokes {
            self.bump_strokes();
        }
    }

    fn destroy_canvas(&mut self) {
        self.clear_agent_marks();
        if self.mode == InkMode::Destroyed {
            return;
        }
        let had_strokes = !self.strokes.is_empty() || self.active_stroke.is_some();
        self.mode = InkMode::Destroyed;
        self.strokes.clear();
        self.active_stroke = None;
        self.texts.clear();
        self.active_text = None;
        self.undo_stack.clear();
        self.redo_strokes.clear();
        self.redo_texts.clear();
        self.prev_mouse_down = false;
        if had_strokes {
            self.bump_strokes();
        }
    }

    fn undo(&mut self) {
        self.commit_active_text();
        self.finish_active_stroke();
        match self.undo_stack.pop() {
            Some(UndoEntry::Stroke) => {
                if let Some(stroke) = self.strokes.pop() {
                    self.redo_strokes.push(stroke);
                    self.bump_strokes();
                }
            }
            Some(UndoEntry::Text) => {
                if let Some(text) = self.texts.pop() {
                    self.redo_texts.push(text);
                }
            }
            Some(UndoEntry::Clear { strokes, texts }) => {
                let restored_strokes = !strokes.is_empty();
                self.strokes = strokes;
                self.texts = texts;
                if restored_strokes {
                    self.bump_strokes();
                }
            }
            None => {}
        }
    }

    fn redo(&mut self) {
        if let Some(stroke) = self.redo_strokes.pop() {
            self.strokes.push(stroke);
            self.undo_stack.push(UndoEntry::Stroke);
            self.bump_strokes();
        } else if let Some(text) = self.redo_texts.pop() {
            self.texts.push(text);
            self.undo_stack.push(UndoEntry::Text);
        }
    }

    /// Apply a lifecycle action (`Toggle`, `Clear`, or `Destroy`) to Ink.
    pub fn apply(&mut self, action: InkAction) {
        self.apply_action(action);
    }

    /// Whether a canvas is alive (`Editing` or `Pinned`). Use
    /// [`Chrome::requires_composition`] for presentation decisions.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.mode() != InkMode::Destroyed
    }

    /// Monotonic stroke revision bumped on every stroke mutation.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.stroke_revision
    }

    fn apply_action(&mut self, action: InkAction) {
        match action {
            InkAction::Toggle => match self.mode {
                InkMode::Destroyed | InkMode::Pinned => {
                    self.mode = InkMode::Editing;
                    self.prev_mouse_down = false;
                }
                InkMode::Editing => {
                    self.commit_active_text();
                    self.finish_active_stroke();
                    self.mode = InkMode::Pinned;
                    self.prev_mouse_down = false;
                }
            },
            InkAction::Clear => {
                if self.is_active() {
                    self.clear_canvas();
                }
            }
            InkAction::Destroy => {
                self.destroy_canvas();
            }
        }
    }

    fn rect_contains(rect: UiRect, x: f32, y: f32) -> bool {
        x >= rect.x && x <= rect.x + rect.w && y >= rect.y && y <= rect.y + rect.h
    }

    fn point_in_toolbar(&self, x: f32, y: f32, display: (f32, f32)) -> bool {
        self.mode == InkMode::Editing
            && Self::rect_contains(toolbar::Toolbar::new(display).bounds, x, y)
    }

    fn handle_pointer(&mut self, input: &Input) {
        if self.mode != InkMode::Editing {
            self.prev_mouse_down = false;
            return;
        }
        let (x, y) = input.cursor();
        let down = input.mouse_down(portico_ui::MouseButton::Left);
        let just_pressed =
            !self.prev_mouse_down && (down || input.mouse_pressed(portico_ui::MouseButton::Left));
        let just_released = !down && (self.prev_mouse_down || just_pressed);
        self.prev_mouse_down = down;

        let (w, h) = input.display_size();
        if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
            if just_released {
                self.finish_active_stroke();
            }
            return;
        }
        if just_pressed {
            if self.point_in_toolbar(x, y, input.display_size()) {
                return;
            }
            if self.tool == InkTool::Text {
                self.commit_active_text();
                self.active_text = Some(ActiveTextDraft {
                    position: (x, y),
                    color: self.current_color(),
                    field: TextField::default(),
                });
            } else {
                self.commit_active_text();
                self.active_stroke = Some(InkStroke {
                    tool: self.tool,
                    color: self.current_color(),
                    width: self.tool.stroke_width(),
                    points: vec![(x, y)],
                });
                self.bump_strokes();
            }
        } else if down || just_released {
            // The final motion and button release can arrive in the same frame.
            if let Some(stroke) = self.active_stroke.as_mut() {
                match stroke.tool {
                    InkTool::Pen | InkTool::Highlighter => {
                        let push = stroke.points.last().is_none_or(|&(lx, ly)| {
                            let dx = x - lx;
                            let dy = y - ly;
                            dx * dx + dy * dy >= MIN_POINT_DISTANCE_SQ
                        });
                        if push {
                            stroke.points.push((x, y));
                            self.bump_strokes();
                        }
                    }
                    InkTool::Arrow | InkTool::Rect => {
                        // A held button also produces frames without motion.
                        if stroke.points.get(1) != Some(&(x, y)) {
                            if stroke.points.len() < 2 {
                                stroke.points.push((x, y));
                            } else {
                                stroke.points[1] = (x, y);
                            }
                            self.bump_strokes();
                        }
                    }
                    InkTool::Text => {}
                }
            }
        }
        if just_released {
            self.finish_active_stroke();
        }
    }

    fn render_texts(&self, frame: &mut Frame, display: (f32, f32)) {
        const FONT: f32 = 18.;
        const PAD_X: f32 = 10.;
        const PAD_Y: f32 = 6.;

        if self.texts.is_empty() && self.agent_texts.is_empty() && self.active_text.is_none() {
            return;
        }
        // Every palette color is bright, including white. Preserve that ink
        // against an opaque dark backing even in light chrome and over video.
        let background = Design::dark().colors.application_surface;
        let original_theme = frame.theme();
        let mut place = |id: &str,
                         (x, y): (f32, f32),
                         [r, g, b, a]: [u8; 4],
                         text: &str,
                         draft: Option<&[TextSpan<'_>]>| {
            let metrics = frame.measure_text(text, FONT);
            let w = (metrics.width + 2. * PAD_X).max(36.).min(display.0);
            let h = (metrics.height + 2. * PAD_Y).max(30.);
            let rect = UiRect {
                x: x.min(display.0 - w).max(0.),
                y: y.min(display.1 - h).max(0.),
                w,
                h,
            };
            let fg = Color::rgba(r, g, b, a);
            let opts = LayoutOpts {
                bg: background,
                border: if draft.is_some() {
                    fg
                } else {
                    fg.with_alpha(96)
                },
                border_width: self.design.strokes.hairline,
                corner_radii: CornerRadii::uniform(self.design.radii.control),
                padding: Insets::xy(PAD_X, PAD_Y),
                align: Align::Center,
                ..Default::default()
            };
            frame.set_theme(original_theme.with_fg(fg));
            frame.place(id, &materials::chrome_place(rect, opts), |frame| {
                let label = match draft {
                    Some(spans) => frame.rich_text(spans),
                    None => frame.text(text),
                };
                label
                    .size(FONT)
                    .max_width((display.0 - 2. * PAD_X).max(1.))
                    .ellipsis()
                    .show();
            });
        };
        for (idx, note) in self.texts.iter().chain(&self.agent_texts).enumerate() {
            place(
                &format!("tessera-ink-text-{idx}"),
                note.position,
                note.color,
                &note.text,
                None,
            );
        }
        if let Some(draft) = &self.active_text {
            let full = draft.field.text();
            let (before, after) = full
                .split_at_checked(draft.field.cursor_byte())
                .unwrap_or((full, ""));
            let preedit = draft.field.preedit_text().unwrap_or_default();
            let mut spans = Vec::with_capacity(4);
            if !before.is_empty() {
                spans.push(TextSpan::new(before));
            }
            if !preedit.is_empty() {
                spans.push(TextSpan::new(preedit).underline());
            }
            spans.push(TextSpan::new("|"));
            if !after.is_empty() {
                spans.push(TextSpan::new(after));
            }
            place(
                "tessera-ink-text-draft",
                draft.position,
                draft.color,
                &format!("{before}{preedit}|{after}"),
                Some(&spans),
            );
        }
        frame.set_theme(original_theme);
    }
}

impl Chrome for Ink {
    fn layer(&self) -> ChromeLayer {
        ChromeLayer::Ink
    }

    fn requires_composition(&self) -> bool {
        // Editing always paints the toolbar. Pinning commits any in-progress
        // draft or path, so only committed marks can paint outside editing.
        self.mode == InkMode::Editing
            || !self.strokes.is_empty()
            || !self.texts.is_empty()
            || self.has_agent_marks()
    }

    fn persistent_decoration(&self) -> bool {
        self.mode != InkMode::Editing && self.requires_composition()
    }

    fn captures_pointer(
        &self,
        _x: f32,
        _y: f32,
        _display: (f32, f32),
        _windows: &[Window],
        _workspaces: &WorkspaceSnapshot,
    ) -> bool {
        self.mode == InkMode::Editing
    }

    fn captures_keyboard(&self) -> bool {
        self.mode == InkMode::Editing
    }

    fn text_input_state(&self) -> Option<TextInputState> {
        (self.mode == InkMode::Editing)
            .then(|| self.active_text.as_ref().map(|draft| draft.field.context()))
            .flatten()
    }

    fn edit_text(&mut self, edit: TextEdit, out: &mut ChromeEvents) {
        if self.mode != InkMode::Editing {
            return;
        }
        if let Some(draft) = self.active_text.as_mut()
            && draft.field.apply(edit)
        {
            out.scene_changed = true;
        }
    }

    fn cursor_shape_at(
        &self,
        x: f32,
        y: f32,
        display: (f32, f32),
        _windows: &[Window],
        _workspaces: &WorkspaceSnapshot,
    ) -> Option<CursorShape> {
        if self.mode != InkMode::Editing {
            return None;
        }
        if self.point_in_toolbar(x, y, display) {
            return Some(CursorShape::Default);
        }
        Some(match self.tool {
            InkTool::Text => CursorShape::Text,
            _ => CursorShape::Crosshair,
        })
    }

    fn update(&mut self, update: ChromeUpdate<'_>) {
        if let ChromeUpdate::Appearance(design) = update {
            self.design = *design;
        }
    }

    fn key_char(&mut self, kc: &KeyChar, out: &mut ChromeEvents) {
        if self.mode != InkMode::Editing {
            return;
        }
        // Active inline text editing delegates to TextField (preserving IME
        // preedit composition so Escape/Return commit preedit first).
        if let Some(draft) = self.active_text.as_mut() {
            if draft.field.composing() {
                draft.field.key(kc);
                out.scene_changed = true;
                return;
            }
            if kc.keysym == XKB_KEY_Escape || kc.keysym == XKB_KEY_Return {
                self.commit_active_text();
                out.scene_changed = true;
                return;
            }
            if !kc.mods.has(Mods::ALT) && !kc.mods.has(Mods::SUPER) && draft.field.key(kc) {
                out.scene_changed = true;
            }
            return;
        }

        if kc.keysym == XKB_KEY_Escape {
            // Exit editing into Pinned passthrough mode: annotations stay
            // visible and underlying windows become interactive.
            self.apply_action(InkAction::Toggle);
            out.scene_changed = true;
            return;
        }

        let ctrl = kc.mods.has(Mods::CTRL);
        let shift = kc.mods.has(Mods::SHIFT);
        // XKB can deliver a control byte instead of a printable character
        // for Ctrl+Z, Ctrl+Y and Ctrl+L. The letter keysym is still available.
        let key = if ctrl {
            char::from_u32(kc.keysym)
                .filter(char::is_ascii_alphabetic)
                .or(kc.ch)
        } else {
            kc.ch
        };
        match key.map(|c| c.to_ascii_lowercase()) {
            Some('1') if !ctrl => {
                self.tool = InkTool::Pen;
                out.scene_changed = true;
            }
            Some('2') if !ctrl => {
                self.tool = InkTool::Highlighter;
                out.scene_changed = true;
            }
            Some('3') if !ctrl => {
                self.tool = InkTool::Arrow;
                out.scene_changed = true;
            }
            Some('4') if !ctrl => {
                self.tool = InkTool::Rect;
                out.scene_changed = true;
            }
            Some('5') if !ctrl => {
                self.tool = InkTool::Text;
                out.scene_changed = true;
            }
            Some('z') if ctrl && shift => {
                self.redo();
                out.scene_changed = true;
            }
            Some('z') if ctrl => {
                self.undo();
                out.scene_changed = true;
            }
            Some('y') if ctrl => {
                self.redo();
                out.scene_changed = true;
            }
            Some('l') if ctrl => {
                self.clear_canvas();
                out.scene_changed = true;
            }
            _ => {}
        }
    }

    fn render(
        &mut self,
        frame: &mut Frame,
        input: &Input,
        _windows: &[Window],
        _workspaces: &WorkspaceSnapshot,
        i18n: &Localizer,
        out: &mut ChromeEvents,
    ) {
        if !self.requires_composition() {
            return;
        }
        self.handle_pointer(input);
        self.render_texts(frame, input.display_size());
        if self.mode == InkMode::Editing {
            self.render_toolbar(frame, input.display_size(), i18n, out);
        }
    }
}

#[cfg(test)]
mod tests;

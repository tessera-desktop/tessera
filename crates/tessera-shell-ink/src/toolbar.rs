//! A single floating surface. The same geometry excludes canvas input on
//! the first frame, including the first frame after an output resize.

use portico_ui::{Align, Color, CornerRadii, Frame, Insets, LayoutOpts, Rect};
use tessera_design::{SurfaceRole, icons::Glyph, materials};
use tessera_i18n::{Localizer, Message};
use tessera_shell::component::ChromeEvents;

use super::{Ink, InkAction, InkTool, PALETTE};

const TOOLS: [(InkTool, Glyph, Message); 5] = [
    (InkTool::Pen, Glyph::Pencil, Message::InkPen),
    (
        InkTool::Highlighter,
        Glyph::Highlighter,
        Message::InkHighlighter,
    ),
    (InkTool::Arrow, Glyph::ArrowUpRight, Message::InkArrow),
    (InkTool::Rect, Glyph::Rectangle, Message::InkRectangle),
    (InkTool::Text, Glyph::Type, Message::InkText),
];
const COLORS: [Message; PALETTE.len()] = [
    Message::InkWhite,
    Message::InkRed,
    Message::InkAmber,
    Message::InkMint,
    Message::InkSky,
];

const BUTTON: f32 = 34.;
const SWATCH: f32 = 28.;
const DIVIDER: f32 = 18.;
const PAD: f32 = 7.;
const ROW_GAP: f32 = 4.;

pub(super) struct Toolbar {
    pub bounds: Rect,
    compact: bool,
    scale: f32,
}

impl Toolbar {
    pub fn new(display: (f32, f32)) -> Self {
        let tools = TOOLS.len() as f32 * BUTTON;
        let colors = COLORS.len() as f32 * SWATCH;
        let width = tools + colors + 4. * BUTTON + 2. * DIVIDER + 2. * PAD;
        let available = (display.0 - 16.).max(1.);
        let compact = width > available;
        // On narrow outputs put Undo/Clear beside the tools and Pin/Close
        // beside the palette. Both rows have seven full-size targets.
        let (w, h) = if compact {
            (
                tools + DIVIDER + 2. * BUTTON + 2. * PAD,
                2. * BUTTON + ROW_GAP + 2. * PAD,
            )
        } else {
            (width, BUTTON + 2. * PAD)
        };
        let scale = (available / w).min(display.1 / h).clamp(0., 1.);
        let bounds = Rect {
            x: ((display.0 - w * scale) * 0.5).round(),
            y: (display.1 - h * scale - 24.).max(0.),
            w: w * scale,
            h: h * scale,
        };
        Self {
            bounds,
            compact,
            scale,
        }
    }

    fn palette(&self, f: &mut Frame, ink: &Ink, i18n: &Localizer) -> Option<Command> {
        let design = &ink.design;
        let colors = design.colors;
        let s = self.scale;
        let mut clicked = None;
        let tile = if self.compact { BUTTON } else { SWATCH };
        for (index, message) in COLORS.into_iter().enumerate() {
            let [r, g, b, a] = PALETTE[index];
            let label = i18n.text(message);
            let (response, _) = f
                .row()
                .width(tile * s)
                .height(BUTTON * s)
                .align(Align::Center)
                .items_center()
                .corner_radii((design.radii.chip - PAD) * s)
                .style(design.interaction.row_style(index == ink.color_index))
                .id_label(message.key(), label)
                .tooltip(label)
                .show(|f| {
                    let selected = index == ink.color_index;
                    f.row()
                        .width(26. * s)
                        .height(26. * s)
                        .align(Align::Center)
                        .items_center()
                        .corner_radii(13. * s)
                        .border(colors.application_text)
                        .border_width(if selected { 1.5 * s } else { 0. })
                        .show(|f| {
                            f.row()
                                .width(18. * s)
                                .height(18. * s)
                                .corner_radii(9. * s)
                                .border(colors.application_border)
                                .border_width(s)
                                .bg(Color::rgba(r, g, b, a))
                                .empty();
                        });
                });
            if response.clicked {
                clicked = Some(Command::Color(index));
            }
        }

        clicked
    }
}

enum Command {
    Tool(InkTool),
    Color(usize),
    Undo,
    Clear,
    Pin,
    Close,
}

impl Ink {
    pub(super) fn render_toolbar(
        &mut self,
        frame: &mut Frame,
        display: (f32, f32),
        i18n: &Localizer,
        out: &mut ChromeEvents,
    ) {
        let toolbar = Toolbar::new(display);
        let s = toolbar.scale;
        let design = &self.design;
        let colors = design.colors;
        let theme = frame.theme();
        let button =
            |f: &mut Frame, glyph: Glyph, message: Message, selected: bool, enabled: bool| {
                let label = i18n.text(message);
                let fg = if !enabled {
                    colors.menu_text_disabled
                } else if selected {
                    colors.on_accent
                } else {
                    colors.application_text
                };
                f.set_theme(theme.with_fg(fg));
                let (response, _) = f
                    .row()
                    .width(BUTTON * s)
                    .height(BUTTON * s)
                    .align(Align::Center)
                    .items_center()
                    .corner_radii((design.radii.chip - PAD) * s)
                    .corner_curvature(0.4)
                    .bg(if selected {
                        colors.application_accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .style(design.interaction.row_style(selected))
                    .disabled(!enabled)
                    .id_label(message.key(), label)
                    .tooltip(label)
                    .show(|f| f.icon(glyph, 20. * s));
                f.set_theme(theme);
                response.clicked
            };
        let separator = |f: &mut Frame| {
            f.centered(DIVIDER * s, BUTTON * s, |f| {
                f.row()
                    .width(1.)
                    .height(20. * s)
                    .bg(colors.application_border)
                    .empty();
            });
        };
        let draft = self.active_stroke.is_some() || self.active_text.is_some();
        let can_undo = draft || !self.undo_stack.is_empty();
        let can_clear =
            draft || !self.strokes.is_empty() || !self.texts.is_empty() || self.has_agent_marks();
        let body = LayoutOpts {
            corner_radii: CornerRadii::uniform(design.radii.chip * s),
            corner_curvature: 0.4,
            padding: Insets::all(PAD * s),
            gap: ROW_GAP * s,
            ..materials::panel(design)
        };
        let mut clicked = None;
        materials::place_floating(
            frame,
            "tessera-ink-toolbar",
            SurfaceRole::FloatingPanel,
            design,
            toolbar.bounds,
            body,
            |f| {
                for row in 0..=usize::from(toolbar.compact) {
                    f.row().items_center().show(|f| {
                        if row == 0 {
                            for (tool, icon, label) in TOOLS {
                                if button(f, icon, label, tool == self.tool, true) {
                                    clicked = Some(Command::Tool(tool));
                                }
                            }
                            separator(f);
                        }
                        if !toolbar.compact || row == 1 {
                            if let Some(color) = toolbar.palette(f, self, i18n) {
                                clicked = Some(color);
                            }
                            separator(f);
                        }
                        if row == 0 {
                            if button(f, Glyph::Undo, Message::InkUndo, false, can_undo) {
                                clicked = Some(Command::Undo);
                            }
                            if button(f, Glyph::Trash, Message::InkClear, false, can_clear) {
                                clicked = Some(Command::Clear);
                            }
                        }
                        if !toolbar.compact || row == 1 {
                            if button(f, Glyph::Pin, Message::InkPin, false, true) {
                                clicked = Some(Command::Pin);
                            }
                            if button(f, Glyph::X, Message::InkClose, false, true) {
                                clicked = Some(Command::Close);
                            }
                        }
                    });
                }
            },
        );
        match clicked {
            Some(Command::Tool(tool)) if self.tool != tool => {
                self.commit_active_text();
                self.tool = tool;
            }
            Some(Command::Color(index)) if self.color_index != index => {
                self.color_index = index;
                let color = self.current_color();
                if let Some(draft) = self.active_text.as_mut() {
                    draft.color = color;
                }
            }
            Some(Command::Undo) => self.undo(),
            Some(Command::Clear) => self.clear_canvas(),
            Some(Command::Pin) => self.apply_action(InkAction::Toggle),
            Some(Command::Close) => self.destroy_canvas(),
            _ => return,
        }
        out.scene_changed = true;
        out.immediate_rebuild = true;
    }
}

#[cfg(test)]
mod tests {
    use portico_ui::{Input, MouseButton};
    use tessera_shell::Shell;
    use tessera_shell_preview::testing::present;

    use super::*;
    use crate::InkMode;

    #[test]
    fn toolbar_controls_use_the_same_bounds_as_the_canvas_exclusion() {
        for display in [(960., 600.), (320., 480.), (220., 160.)] {
            let toolbar = Toolbar::new(display);
            let rect = toolbar.bounds;
            assert!(rect.x >= 0. && rect.x + rect.w <= display.0);
            assert!(rect.y >= 0. && rect.y + rect.h <= display.1);
            let mut shell = Shell::headless().unwrap();
            let mut ink = Ink::new();
            ink.apply(InkAction::Toggle);
            shell.add(Box::new(ink));

            let click = |shell: &mut Shell, x, y| {
                for (press, release) in [(false, false), (true, false), (false, true)] {
                    let mut input = Input::new(display, 1. / 60.);
                    input
                        .set_cursor(x, y)
                        .set_mouse_down(MouseButton::Left, press)
                        .set_mouse_pressed(MouseButton::Left, press)
                        .set_mouse_released(MouseButton::Left, release);
                    shell.prepare_frame(&input);
                    present(shell);
                }
            };
            let s = toolbar.scale;
            let left = rect.x + PAD * s;
            let right = rect.x + rect.w - PAD * s;
            let top = rect.y + (PAD + BUTTON / 2.) * s;
            let bottom = rect.y + rect.h - (PAD + BUTTON / 2.) * s;
            click(&mut shell, left + BUTTON * 2.5 * s, top);
            assert_eq!(shell.component::<Ink>().unwrap().tool, InkTool::Arrow);
            let last_swatch = if toolbar.compact {
                left + 4.5 * BUTTON * s
            } else {
                right - (4. * BUTTON + DIVIDER + SWATCH / 2.) * s
            };
            click(&mut shell, last_swatch, bottom);
            let ink = shell.component::<Ink>().unwrap();
            assert_eq!(ink.color_index, 4);
            assert!(ink.visible_strokes().next().is_none());

            click(&mut shell, 10., 10.);
            assert_eq!(
                shell.component::<Ink>().unwrap().visible_strokes().count(),
                1
            );
            let clear = if toolbar.compact { 0.5 } else { 2.5 };
            click(&mut shell, right - clear * BUTTON * s, top);
            assert!(
                shell
                    .component::<Ink>()
                    .unwrap()
                    .visible_strokes()
                    .next()
                    .is_none()
            );
            click(&mut shell, right - (clear + 1.) * BUTTON * s, top);
            assert_eq!(
                shell.component::<Ink>().unwrap().visible_strokes().count(),
                1
            );
            click(&mut shell, right - 1.5 * BUTTON * s, bottom);
            assert_eq!(shell.component::<Ink>().unwrap().mode(), InkMode::Pinned);
            shell.with_component_mut::<Ink, _>(|ink| ink.apply(InkAction::Toggle));
            click(&mut shell, right - BUTTON * 0.5 * s, bottom);
            assert_eq!(shell.component::<Ink>().unwrap().mode(), InkMode::Destroyed);
        }
    }
}

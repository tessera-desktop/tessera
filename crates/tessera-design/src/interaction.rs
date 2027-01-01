//! Product interaction policy (ADR-0351). The host owns routing and the
//! clock. Portico owns retained values, focus traversal and interpolation.
//! Components supply hit tests, stable identities and semantic state.

use portico_ui::{Color, CursorHint, Frame, Response, Style, UiContext};
use tessera_theme::Semantic;

use crate::colors::opaque;

/// Apply before building any controls. Portico keeps explicit link, text,
/// viewport and drag hints distinct from ordinary activation.
pub fn configure_cursors(frame: &mut Frame) {
    frame.set_control_cursor_policy(portico_ui::CursorPolicy::Arrow);
}

/// Visible values match wp_cursor_shape_device_v1. Hiding a pointer is a
/// separate operation and never sends a shape number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum CursorShape {
    Hidden = 0,
    #[default]
    Default = 1,
    Link = 4,
    Busy = 6,
    Crosshair = 8,
    Text = 9,
    Copy = 12,
    Move = 13,
    NotAllowed = 15,
    Grab = 16,
    Grabbing = 17,
    ResizeEw = 26,
    ResizeNs = 27,
    ResizeNesw = 28,
    ResizeNwse = 29,
    ZoomIn = 33,
    ZoomOut = 34,
}

impl CursorShape {
    #[must_use]
    pub fn protocol_shape(self) -> Option<u32> {
        (self != Self::Hidden).then_some(self as u32)
    }
}

impl From<CursorHint> for CursorShape {
    fn from(hint: CursorHint) -> Self {
        match hint {
            CursorHint::Default => Self::Default,
            CursorHint::Pointer => Self::Link,
            CursorHint::Text => Self::Text,
            CursorHint::ResizeNs => Self::ResizeNs,
            CursorHint::ResizeEw => Self::ResizeEw,
            CursorHint::Grab => Self::Grab,
            CursorHint::Grabbing => Self::Grabbing,
            CursorHint::Busy => Self::Busy,
            CursorHint::Crosshair => Self::Crosshair,
            CursorHint::NotAllowed => Self::NotAllowed,
            CursorHint::ResizeNwse => Self::ResizeNwse,
            CursorHint::ResizeNesw => Self::ResizeNesw,
            CursorHint::Move => Self::Move,
            CursorHint::Copy => Self::Copy,
            CursorHint::ZoomIn => Self::ZoomIn,
            CursorHint::ZoomOut => Self::ZoomOut,
            CursorHint::Hidden => Self::Hidden,
        }
    }
}

/// Apply once when the preference changes. Never reset a running caret on
/// every frame. The same setting also snaps Frame::approach animations.
pub fn configure_motion(ui: &mut UiContext<'_>, reduced: bool) {
    if ui.reduced_motion() != reduced {
        ui.set_reduced_motion(reduced);
        ui.set_caret_blink(if reduced {
            0.0
        } else {
            portico_ui::DEFAULT_CARET_BLINK_PERIOD_S
        });
    }
}

/// Transient feedback for a manually hit-tested target. A press only
/// applies while the pointer is over the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerState {
    Rest,
    Hover,
    Press,
}

impl PointerState {
    #[must_use]
    pub fn at(hovered: bool, pressed: bool) -> Self {
        match (hovered, pressed) {
            (false, _) => Self::Rest,
            (true, false) => Self::Hover,
            (true, true) => Self::Press,
        }
    }
}

/// Three stops shared by manually drawn targets and Portico widgets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feedback {
    pub(crate) rest: Color,
    pub(crate) hover: Color,
    pub(crate) press: Color,
}

impl Feedback {
    #[must_use]
    pub fn tint(self, state: PointerState) -> Color {
        match state {
            PointerState::Rest => self.rest,
            PointerState::Hover => self.hover,
            PointerState::Press => self.press,
        }
    }

    #[must_use]
    pub(crate) fn style(self) -> Style {
        Style::new()
            .with_bg(self.rest)
            .with_bg_hover(self.hover)
            .with_bg_pressed(self.press)
    }

    /// Match Portico's pressable hover and press followers. Use a separate
    /// scope from the layout node, even when the caller reuses its label.
    #[must_use]
    pub fn paint(self, frame: &mut Frame, id: &str, state: PointerState) -> Color {
        self.sample(frame, id, state, false)
    }

    fn sample(self, frame: &mut Frame, id: &str, state: PointerState, reset: bool) -> Color {
        frame.push_id(id);
        let hover = frame.approach(
            "##hover",
            f32::from(state != PointerState::Rest),
            if reset { 0. } else { 14. },
        );
        let press = frame.approach(
            "##press",
            f32::from(state == PointerState::Press),
            if reset { 0. } else { 18. },
        );
        frame.pop_id();
        self.rest.lerp(self.hover, hover).lerp(self.press, press)
    }
}

/// Compact, immutable snapshot. Selection is separate from keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interaction {
    pub row: Feedback,
    pub current: Color,
    pub button: Feedback,
    pub primary: Feedback,
    pub focus: Color,
}

impl Interaction {
    pub(crate) fn new(s: Semantic, high: bool, row: Feedback, current: Color) -> Self {
        Self {
            row,
            current,
            button: Feedback {
                rest: opaque(s.control),
                hover: opaque(s.hover),
                press: opaque(s.pressed),
            },
            primary: Feedback {
                rest: opaque(s.accent.solid),
                hover: opaque(s.accent.hover),
                press: opaque(s.accent.pressed),
            },
            focus: if high {
                opaque(s.text)
            } else {
                opaque(s.accent.focus)
            },
        }
    }

    /// Reset retained hover immediately when a row becomes current. The
    /// caller may paint the current fill on a separate moving indicator.
    #[must_use]
    pub fn row_overlay(
        self,
        frame: &mut Frame,
        id: &str,
        current: bool,
        state: PointerState,
    ) -> Color {
        self.row.sample(
            frame,
            id,
            if current { PointerState::Rest } else { state },
            current,
        )
    }

    /// Portico's pressable box attenuates hover by 0.72. Correct once at
    /// the adapter boundary. A selected row still accepts keyboard focus.
    pub(crate) fn box_hover(self) -> Color {
        self.row
            .hover
            .with_alpha((f32::from(self.row.hover.a()) / 0.72).round() as u8)
    }

    #[must_use]
    pub fn row_style(self, current: bool) -> Style {
        let style = if current {
            ink_only()
        } else {
            Style::new()
                .with_bg_hover(self.box_hover())
                .with_bg_pressed(self.row.press)
        };
        style.with_accent(self.focus)
    }

    /// A subtle button paints its hover colour at full strength.
    #[must_use]
    pub fn subtle_style(self) -> Style {
        self.row.style().with_accent(self.focus)
    }

    #[must_use]
    pub fn icon_style(self) -> Style {
        ink_only().with_accent(self.focus)
    }

    #[must_use]
    pub fn segment_style(self) -> Style {
        Style::new().with_bg_hover(self.button.hover)
    }

    #[must_use]
    pub fn field_style(self) -> Style {
        Style::new()
            .with_bg_hover(self.button.hover)
            .with_accent(self.focus)
    }
}

/// Preserve semantic background and keyboard ring on icon-only actions,
/// hardware marks, and canvases with their own direct manipulation feedback.
#[must_use]
pub fn ink_only() -> Style {
    Style::new()
        .with_bg_hover(Color::TRANSPARENT)
        .with_bg_pressed(Color::TRANSPARENT)
}

/// Tonal tiles keep their resting fill and inherit the parent's press.
#[must_use]
pub fn still_tile() -> Style {
    Style::new().with_bg_hover(Color::TRANSPARENT)
}

/// The colour itself is the content of an annotation swatch.
#[must_use]
pub fn swatch(color: Color) -> Style {
    Style::new()
        .with_bg(color)
        .with_bg_hover(color)
        .with_bg_pressed(color)
}

/// Consume Portico's already eased progress exactly once, before emitting
/// children. Do not run a second animation on a retained control.
#[derive(Debug, Clone, Copy, Default)]
pub struct Progress {
    hover: f32,
    press: f32,
}

impl From<Response> for Progress {
    fn from(response: Response) -> Self {
        Self {
            hover: response.hover_t.clamp(0., 1.),
            press: response.active_t.clamp(0., 1.),
        }
    }
}

impl Progress {
    /// Nested pressables both report hover. Subtract the child follower so
    /// the parent settles at rest over the child and fades back on exit.
    #[must_use]
    pub fn excluding(self, child: Self) -> Self {
        Self {
            hover: (self.hover - child.hover).max(0.),
            press: (self.press - child.press).max(0.),
        }
    }

    #[must_use]
    pub fn tint(self, feedback: Feedback) -> Color {
        feedback
            .rest
            .lerp(feedback.hover, self.hover)
            .lerp(feedback.press, self.press)
    }

    #[must_use]
    pub fn ink(self, rest: Color, hover: Color) -> Color {
        let ink = rest.lerp(hover, self.hover);
        ink.with_alpha((f32::from(ink.a()) * (1. - 0.18 * self.press)).round() as u8)
    }

    #[must_use]
    pub fn image_opacity(self) -> f32 {
        (0.88 + 0.12 * self.hover) * (1. - 0.18 * self.press)
    }

    #[must_use]
    pub fn knob(self, muted: Color, text: Color) -> Color {
        muted.lerp(text, self.hover * 0.45)
    }

    #[must_use]
    pub fn level(self, track: Color, text: Color, selected: f32) -> Color {
        let lift = (0.16 * self.hover).max(0.28 * self.press);
        track.lerp(text, selected.clamp(0., 1.).max(lift))
    }
}

impl crate::DialColors {
    /// Keep accent and status ink recognisable when a tile wakes up.
    #[must_use]
    pub fn hover_ink(self, fg: Color, bg: Color) -> Color {
        if fg == self.text_muted {
            self.text
        } else if fg == self.accent_foreground {
            fg.lerp(bg, 0.16)
        } else if fg == self.text {
            self.accent_text
        } else {
            fg.lerp(self.text, 0.35)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Design, DialColors};
    use portico_ui::{Input, LayoutOpts, MouseButton, Ui};

    #[test]
    fn manual_feedback_tracks_portico_and_releases_the_frame_clock() {
        let mut ui = Ui::headless().unwrap();
        let policy = Design::light().interaction;
        let mut input = Input::new((128., 128.), 1. / 60.);
        let draw = |ui: &mut Ui, input: &Input, state: PointerState, current| {
            let (response, overlay) = ui.frame(input, |f| {
                let response = f
                    .row()
                    .with_opts(&LayoutOpts {
                        width: 40.,
                        height: 40.,
                        style: policy.row_style(current),
                        ..Default::default()
                    })
                    .id_label("control", "Control")
                    .empty();
                let overlay = policy.row_overlay(f, "manual", current, state);
                assert_eq!(
                    policy.row_overlay(f, "other", false, PointerState::Rest),
                    Color::TRANSPARENT
                );
                (response, overlay)
            });
            let snap = ui.snapshot().unwrap();
            ui.activate(&snap).unwrap();
            if !current {
                let expected = Color::TRANSPARENT
                    .lerp(policy.row.hover, response.hover_t)
                    .lerp(policy.row.press, response.active_t);
                assert_eq!(overlay, expected);
            }
            (response, overlay)
        };
        input.set_cursor(100., 100.);
        let (rest, _) = draw(&mut ui, &input, PointerState::Rest, false);
        input.set_cursor(rest.rect.x + 8., rest.rect.y + 8.);
        let (_, first) = draw(&mut ui, &input, PointerState::Hover, false);
        assert!(first.a() > 0 && first.a() < policy.row.hover.a());
        assert!(ui.anim_pending());
        input.set_mouse_pressed(MouseButton::Left, true);
        input.set_mouse_down(MouseButton::Left, true);
        let (_, press) = draw(&mut ui, &input, PointerState::Press, false);
        assert!(press.a() > first.a());
        input.set_mouse_pressed(MouseButton::Left, false);
        input.set_mouse_down(MouseButton::Left, false);
        input.set_mouse_released(MouseButton::Left, true);
        let (_, current) = draw(&mut ui, &input, PointerState::Hover, true);
        assert_eq!(current, Color::TRANSPARENT);
        input.set_mouse_released(MouseButton::Left, false);
        input.set_cursor(100., 100.);
        for _ in 0..90 {
            draw(&mut ui, &input, PointerState::Rest, true);
        }
        assert!(!ui.anim_pending());
        assert_eq!(
            draw(&mut ui, &input, PointerState::Rest, false).1,
            Color::TRANSPARENT
        );
        configure_motion(&mut ui, true);
        input.set_cursor(rest.rect.x + 8., rest.rect.y + 8.);
        assert_eq!(
            draw(&mut ui, &input, PointerState::Hover, false).1,
            policy.row.hover
        );
        assert!(!ui.anim_pending());
    }

    #[test]
    fn current_row_keeps_keyboard_focus_and_disabled_rows_are_skipped() {
        let mut ui = Ui::headless().unwrap();
        let policy = Design::dark().interaction;
        configure_motion(&mut ui, true);
        let mut draw = |input: &Input| {
            let rows = ui.frame(input, |f| {
                ["Disabled", "Current"].map(|id| {
                    let current = id == "Current";
                    f.row()
                        .with_opts(&LayoutOpts {
                            width: 64.,
                            height: 24.,
                            disabled: !current,
                            style: policy.row_style(current),
                            ..Default::default()
                        })
                        .id_label(id, id)
                        .empty()
                })
            });
            let snap = ui.snapshot().unwrap();
            ui.activate(&snap).unwrap();
            rows
        };
        let mut input = Input::new((128., 128.), 1. / 60.);
        input.set_cursor(100., 100.);
        let [disabled, current] = draw(&input);
        assert!(!current.focus_visible);
        input.set_cursor(disabled.rect.x + 4., disabled.rect.y + 4.);
        let [disabled, _] = draw(&input);
        assert!(!disabled.hovered);
        let mut tab = input.clone();
        tab.push_key(portico_ui::key::TAB, true, false);
        draw(&tab);
        let [disabled, current] = draw(&input);
        assert!(!disabled.focus_visible);
        assert!(current.focus_visible);
    }

    #[test]
    fn level_mark_color_interpolates_smoothly_for_hover_press_and_disabled() {
        for hud in [DialColors::dark(), DialColors::light()] {
            let mark = |selected, enabled: bool, hover, press| {
                let progress = if enabled {
                    Progress { hover, press }
                } else {
                    Progress::default()
                };
                progress.level(hud.control_track, hud.text, selected)
            };
            let rest = mark(0.0, true, 0.0, 0.0);
            let mid_hover = mark(0.0, true, 0.5, 0.0);
            let full_hover = mark(0.0, true, 1.0, 0.0);
            let full_press = mark(0.0, true, 1.0, 1.0);
            let active = mark(1.0, true, 1.0, 1.0);
            let disabled = mark(0.0, false, 1.0, 1.0);

            assert_eq!(rest, hud.control_track);
            assert_eq!(mid_hover, hud.control_track.lerp(hud.text, 0.16 * 0.5));
            assert_eq!(full_hover, hud.control_track.lerp(hud.text, 0.16));
            assert_eq!(full_press, hud.control_track.lerp(hud.text, 0.28));
            assert_ne!(rest, mid_hover);
            assert_ne!(mid_hover, full_hover);
            assert_ne!(full_hover, full_press);
            assert_eq!(active, hud.text);
            assert_eq!(disabled, hud.control_track);
        }
    }
}

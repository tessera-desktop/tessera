//! Modal dialog scaffolding, standard action buttons, and keyboard traps.

use portico_ui::{Frame, LayoutOpts, Rect};
use tessera_design::{Design, SurfaceRole, materials};

/// Standard modal dialog width for Tessera prompts.
pub const DEFAULT_MODAL_WIDTH: f32 = 460.0;
/// Standard modal inner padding.
pub const DEFAULT_MODAL_PAD: f32 = 16.0;
/// Standard title row height.
pub const DEFAULT_TITLE_HEIGHT: f32 = 24.0;
/// Standard action button height.
pub const DEFAULT_BUTTON_HEIGHT: f32 = tessera_design::mosaic::CORE.size.control;
/// Standard action button width for binary yes/no dialogs.
pub const DEFAULT_BUTTON_WIDTH: f32 = 96.0;

/// Style variant for action buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActionButtonStyle {
    /// Default surface background (unaccented).
    #[default]
    Default,
    /// Accented affirmative button (e.g. primary action or "Allow once").
    Accented,
    /// Keyboard focus is independent of pointer hover.
    Focused,
    AccentedFocused,
}

impl ActionButtonStyle {
    #[must_use]
    pub fn with_focus(self, focused: bool) -> Self {
        match (self, focused) {
            (Self::Default, true) => Self::Focused,
            (Self::Accented, true) => Self::AccentedFocused,
            _ => self,
        }
    }
}

/// Paint a modal's full-output veil.
///
/// Call this before anything else the modal draws. The veil is the modal's own
/// first fill: it dims the desktop so the panel reads as the only live
/// surface, and `opacity` drains it while the modal leaves.
pub fn place_modal_veil(frame: &mut Frame, display: (f32, f32), design: &Design, opacity: f32) {
    frame.place(
        "tessera-modal-veil",
        &materials::chrome_place(
            Rect {
                x: 0.0,
                y: 0.0,
                w: display.0,
                h: display.1,
            },
            materials::modal_scrim(design, opacity),
        ),
        |_| {},
    );
}

/// Place a modal's panel body: one painted fill, one hairline, and the
/// elevation halo that separates it from the desktop it dims.
///
/// The modal's full-output veil is placed by the caller first, so the halo
/// darkens the veil rather than the desktop.
pub fn place_modal_panel(frame: &mut Frame, id: &str, panel_rect: Rect, design: &Design) {
    materials::place_floating(
        frame,
        id,
        SurfaceRole::ProminentPanel,
        design,
        panel_rect,
        materials::surface(design, SurfaceRole::ProminentPanel),
        |_| {},
    );
}

/// Render a single styled action button.
pub fn render_action_button(
    frame: &mut Frame,
    id: &str,
    rect: Rect,
    label: &str,
    style: ActionButtonStyle,
    state: tessera_design::PointerState,
    design: &Design,
) {
    let focused = matches!(
        style,
        ActionButtonStyle::Focused | ActionButtonStyle::AccentedFocused
    );
    let feedback = match style {
        ActionButtonStyle::Accented | ActionButtonStyle::AccentedFocused => {
            design.interaction.primary
        }
        ActionButtonStyle::Default | ActionButtonStyle::Focused => design.interaction.button,
    };
    let filled = matches!(
        style,
        ActionButtonStyle::Accented | ActionButtonStyle::AccentedFocused
    );
    let painted = feedback.paint(frame, id, state);
    let bg = if focused && !filled && design.contrast != tessera_desktop::settings::Contrast::High {
        design.colors.application_surface
    } else {
        painted
    };

    frame.place(
        id,
        &materials::chrome_place(
            rect,
            LayoutOpts {
                bg,
                border_width: if focused
                    && design.contrast == tessera_desktop::settings::Contrast::High
                {
                    2.0
                } else {
                    0.0
                },
                border: design.colors.high_contrast_border,
                corner_radii: portico_ui::CornerRadii::uniform(design.radii.control),
                padding: portico_ui::Insets::ZERO,
                ..materials::surface_layout()
            },
        ),
        |frame| {
            frame.centered(rect.w, rect.h, |frame| {
                if filled {
                    frame.push_style(portico_ui::Style::new().with_fg(design.colors.on_accent));
                }
                frame.label_with(
                    label,
                    &portico_ui::LabelOpts {
                        size: design.typography.body,
                        weight: if focused { 700.0 } else { 500.0 },
                        ..Default::default()
                    },
                );
                if filled {
                    frame.pop_style();
                }
            });
        },
    );
}

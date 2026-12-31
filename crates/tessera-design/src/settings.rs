//! Design tokens of the standalone Settings application (ADR-0295).
//!
//! Settings is an opaque application window, not chrome over the desktop, so
//! it does not use the glass product surfaces. Its colors are one tonal ramp,
//! mirrored between schemes, in the shape of the Portico showcase design
//! system: the canvas lowest, the navigation rail one step above it, cards
//! above the rail, controls one plane above the card they rest on, and
//! transient surfaces (menus, popovers) above everything.
//!
//! Tonal steps separate groups and controls. High contrast restores the
//! shared tile edge. Navigation rows use the same neutral
//! overlays as shell lists, composed over the opaque rail.

use portico_ui::{Color, Shadow, Theme};

use crate::Design;
use crate::mosaic::CORE;

/// Spacing, geometry, and layout constants of the Settings window, in
/// logical px at 1× text scale. Geometry that holds text grows with the
/// accessibility text scale; the Settings kit applies that factor.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct SettingsMetrics {
    /// The 8 px spacing scale with its 4 px half step.
    pub space_xs: f32,
    pub space_sm: f32,
    pub space_md: f32,
    pub space_lg: f32,
    pub space_xl: f32,
    pub space_xxl: f32,
    pub card_radius: f32,
    pub control_radius: f32,
    /// Height of a button, menu trigger, field, or segmented control.
    pub control_height: f32,
    /// Width of a trailing menu trigger.
    pub choice_width: f32,
    /// Width of a trailing text field.
    pub field_width: f32,
    pub row_min_height: f32,
    pub row_pad_x: f32,
    pub row_pad_y: f32,
    pub row_gap: f32,
    /// Optical hang: prose above and below a card sits this far inside its
    /// edge so the rounded corner and the text's side bearing read aligned.
    pub hang: f32,
    /// Preferred width of a track and its trailing reading or preset menu.
    pub slider_width: f32,
    /// Keep enough pointer travel before moving the controls below the label.
    pub slider_track_min: f32,
    /// Fixed reading column, including localized units and sign.
    pub slider_value_width: f32,
    pub sidebar_width: f32,
    pub sidebar_pad: f32,
    pub nav_row_height: f32,
    pub nav_glyph_size: f32,
    pub nav_label_gap: f32,
    /// Below this window width the sidebar becomes a top bar.
    pub compact_breakpoint: f32,
    /// The page column never stretches past a comfortable measure.
    pub page_max_width: f32,
    pub page_gutter: f32,
    pub page_gutter_compact: f32,
}

impl SettingsMetrics {
    pub const STANDARD: SettingsMetrics = SettingsMetrics {
        space_xs: CORE.space.base * 0.5,
        space_sm: CORE.space.base,
        space_md: CORE.space.base * 1.5,
        space_lg: CORE.space.base * 2.0,
        space_xl: CORE.space.base * 3.0,
        space_xxl: CORE.space.base * 4.0,
        card_radius: CORE.radius.card,
        control_radius: CORE.radius.control,
        control_height: CORE.size.control,
        choice_width: 200.0,
        field_width: 240.0,
        row_min_height: 52.0,
        row_pad_x: 20.0,
        row_pad_y: 12.0,
        row_gap: 16.0,
        hang: 4.0,
        slider_width: 320.0,
        slider_track_min: 144.0,
        slider_value_width: 56.0,
        sidebar_width: 236.0,
        sidebar_pad: 12.0,
        nav_row_height: CORE.size.row,
        nav_glyph_size: CORE.size.icon,
        nav_label_gap: 10.0,
        compact_breakpoint: 640.0,
        page_max_width: 744.0,
        page_gutter: 32.0,
        page_gutter_compact: 20.0,
    };
}

impl Default for SettingsMetrics {
    fn default() -> Self {
        Self::STANDARD
    }
}

pub use crate::colors::SettingsColors;

impl SettingsColors {
    /// Navigation inherits the theme ink and leaves status colors to drafts.
    #[must_use]
    pub fn navigation_ink(&self, selected: bool) -> Color {
        if selected || self.high_contrast {
            self.text
        } else {
            self.text_secondary
        }
    }

    /// Portico paints a rectangular row wash whenever switch hover is
    /// enabled. Standalone pills retain their own track and focus ring.
    #[must_use]
    pub fn switch_style(self) -> portico_ui::Style {
        crate::interaction::ink_only().with_bg(self.switch_track)
    }

    /// The segmented track uses an inset thumb in normal contrast and a
    /// visible outline in high contrast. Portico reads different thumb colors
    /// for light borderless tracks and outlined or dark tracks.
    #[must_use]
    pub fn segment_theme(self, base: Theme) -> Theme {
        base.with_bg(self.sunken)
            .with_border(self.border)
            .with_surface_elevated(self.segment_thumb)
            .with_active(self.segment_thumb)
            .with_border_width(self.border_width)
    }

    /// Use the resolved primary stops for both manual and toolkit buttons.
    #[must_use]
    pub fn button_style(self, primary: bool) -> portico_ui::Style {
        let style = if primary {
            self.interaction.primary.style().with_fg(self.on_accent)
        } else {
            self.interaction.button.style()
        };
        style.with_accent(self.interaction.focus)
    }

    /// A soft wash of a status hue for a callout body.
    #[must_use]
    pub fn wash(&self, color: Color) -> Color {
        color.with_alpha(if self.light { 22 } else { 30 })
    }

    /// Shadow under a floating surface (menus, the apply bar).
    #[must_use]
    pub fn float_shadow(&self) -> Shadow {
        Shadow::new(0.0, CORE.space.base, CORE.shadow.blur, 0.0, self.shadow)
    }

    /// The whole portico-ui theme of the Settings window.
    ///
    /// Every token a stock widget reads is mapped here: overriding only the
    /// background and accent leaves stock hover, press, well, and scrollbar
    /// tones in place, and the window then speaks two design languages.
    #[must_use]
    pub fn theme(&self, design: &Design) -> Theme {
        let metrics = SettingsMetrics::STANDARD;
        crate::themes::application(design)
            .with_bg(self.canvas)
            .with_fg(self.text)
            .with_accent(self.accent)
            .with_border(self.border)
            .with_surface(self.card)
            .with_surface_sunken(self.sunken)
            .with_surface_elevated(self.elevated)
            .with_disabled(self.text_tertiary)
            .with_error(self.critical)
            .with_success(self.success)
            .with_warning(self.warning)
            .with_overlay_shadow(self.float_shadow())
            .with_corner_radius(metrics.control_radius)
            .with_slider_track_color(self.slider_track)
            .with_slider_fill_color(self.accent)
            .with_slider_knob_color(self.slider_knob)
            .with_scrollbar_thumb_color(self.scrollbar_thumb)
            .with_scrollbar_thumb_hover_color(self.scrollbar_thumb.with_alpha(110))
            .with_scrollbar_thumb_active_color(self.scrollbar_thumb.with_alpha(150))
            .with_scrollbar_track_color(Color::TRANSPARENT)
    }
}

#[cfg(test)]
mod tests {
    use tessera_desktop::settings::Contrast;

    use super::*;

    /// Relative luminance of an sRGB color, for ordering planes.
    fn luma(color: Color) -> f32 {
        0.2126 * f32::from(color.r())
            + 0.7152 * f32::from(color.g())
            + 0.0722 * f32::from(color.b())
    }

    #[test]
    fn dark_planes_rise_from_canvas_to_control() {
        let c = SettingsColors::for_design(&Design::dark());
        assert!(luma(c.canvas) < luma(c.rail));
        assert!(luma(c.rail) < luma(c.card));
        assert!(luma(c.card) < luma(c.control));
        assert!(luma(c.sunken) < luma(c.card));
    }

    #[test]
    fn light_cards_lift_off_the_canvas() {
        let c = SettingsColors::for_design(&Design::light());
        assert!(c.light);
        assert!(luma(c.rail) < luma(c.canvas));
        assert!(luma(c.canvas) < luma(c.card));
        assert!(luma(c.sunken) < luma(c.card));
    }

    #[test]
    fn nested_edges_follow_dial_across_materials() {
        for design in [Design::dark(), Design::light()] {
            for material in tessera_desktop::settings::Material::ALL {
                for contrast in [Contrast::Normal, Contrast::High] {
                    let design = design.with_material(material).with_contrast(contrast);
                    let c = SettingsColors::for_design(&design);
                    assert_eq!(
                        (c.border, c.border_width),
                        design.dial_colors().tile_border(false)
                    );
                    assert_eq!(c.theme(&design).border(), c.border);
                    assert_eq!(c.switch_track.a(), 255);
                    assert_eq!(c.slider_track.a(), 255);
                }
            }
        }
    }

    #[test]
    fn navigation_and_dial_share_the_painted_row_hierarchy() {
        for design in [Design::dark(), Design::light()] {
            for contrast in [Contrast::Normal, Contrast::High] {
                let design = design.with_contrast(contrast);
                let c = SettingsColors::for_design(&design);
                let dial = design.dial_colors();
                assert_eq!(c.navigation_ink(true), c.text);
                assert_eq!(
                    c.navigation_ink(false),
                    if contrast == Contrast::High {
                        c.text
                    } else {
                        c.text_secondary
                    }
                );
                assert_eq!(c.interaction, design.interaction);
                assert_eq!(dial.interaction, design.interaction);
                let hover = c.interaction.box_hover();
                let painted = (f32::from(hover.a()) * 0.72).round() as u8;
                assert_eq!(hover.with_alpha(painted), design.interaction.row.hover);
                assert!(painted < design.interaction.row.press.a());
                assert!(design.interaction.row.press.a() < design.interaction.current.a());
            }
        }
    }

    #[test]
    fn high_contrast_strengthens_edges_and_secondary_text() {
        for design in [Design::dark(), Design::light()] {
            let normal = SettingsColors::for_design(&design);
            let high = SettingsColors::for_design(&design.with_contrast(Contrast::High));
            assert_eq!(normal.border, Color::TRANSPARENT);
            assert_eq!(
                high.border,
                design
                    .with_contrast(Contrast::High)
                    .colors
                    .high_contrast_border
            );
            let text = luma(normal.text);
            assert!(
                (luma(high.text_secondary) - text).abs()
                    < (luma(normal.text_secondary) - text).abs()
            );
            assert!(high.high_contrast && !normal.high_contrast);
        }
    }
}

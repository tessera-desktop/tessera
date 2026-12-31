//! portico-ui theme factories for product-level surfaces.

use portico_ui::{Color, Shadow, Theme};

use crate::Design;
use crate::mosaic::CORE;

pub use tessera_theme::PRESETS;

/// Keep geometry and text metrics identical across Portico hosts. A zero border
/// and focus width make the toolkit lift the input fill on keyboard focus.
fn controls(base: Theme, edge_width: f32) -> Theme {
    base.with_font_size(CORE.typography.body)
        .with_font_size_sm(CORE.typography.aux)
        .with_font_size_lg(CORE.typography.title)
        .with_icon_size(CORE.size.icon)
        .with_gap(CORE.space.base)
        .with_corner_radius(CORE.radius.control)
        .with_slider_track_thickness(CORE.size.track)
        .with_border_width(edge_width)
        .with_focus_ring_width(2.0 * edge_width)
}

/// Apply the shared compact menu appearance to an existing portico-ui theme.
#[must_use]
pub fn menu(base: Theme, design: &Design) -> Theme {
    controls(base, design.surfaces.menu.border_width)
        .with_bg(design.colors.popover_surface)
        .with_fg(design.colors.menu_text)
        .with_border(design.colors.menu_border)
        .with_hover(design.interaction.row.hover)
        .with_active(design.interaction.current)
        .with_corner_radius(design.radii.menu_item)
}

/// Derive the subdued menu-heading theme without changing other menu tokens.
#[must_use]
pub fn menu_heading(menu: Theme, design: &Design) -> Theme {
    menu.with_fg(design.colors.menu_text_heading)
}

/// Derive the inert-row menu theme without changing other menu tokens.
#[must_use]
pub fn menu_disabled(menu: Theme, design: &Design) -> Theme {
    menu.with_fg(design.colors.menu_text_disabled)
}

/// The application theme used by System Settings and trusted chrome surfaces.
///
/// The portico-ui base must match the design's scheme: it supplies the widget
/// defaults the tokens below do not override (caret, selection, focus ring),
/// which would sit on the wrong tonal side otherwise.
#[must_use]
pub fn application(design: &Design) -> Theme {
    let base = application_base(design);
    let menu_surface = design.surfaces.menu;
    let overlay_alpha = (menu_surface.shadow_alpha * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    let overlay_shadow = Shadow::new(
        0.0,
        menu_surface.shadow_offset_y,
        menu_surface.shadow_blur,
        0.0,
        design.colors.shadow_ink.with_alpha(overlay_alpha),
    );
    base.with_bg(design.colors.application_surface)
        .with_border(design.colors.application_border)
        .with_error(design.colors.critical)
        .with_success(design.colors.validation)
        .with_overlay_shadow(overlay_shadow)
        .with_corner_radius(design.radii.control)
        .with_slider_track_color(design.colors.slider_track)
        .with_slider_fill_color(design.colors.slider_fill)
        .with_slider_knob_color(design.colors.slider_knob)
        .with_scrollbar_width(design.strokes.scrollbar)
        .with_scrollbar_radius(design.radii.scrollbar)
        // Thumb-only bar: a permanent track strip reads as a stray divider
        // on cards and chrome surfaces. The scheme-correct rest/hover/active
        // thumb ramp comes from the portico-ui base theme.
        .with_scrollbar_track_color(Color::TRANSPARENT)
}

/// The scheme-correct portico-ui base with the resolved text and accent colors.
///
/// Hosts that own the portico-ui context push this onto `Ui::set_theme` when the
/// desktop scheme changes so bare portico-ui widgets — vector icons and anything
/// not explicitly styled — draw on the same tonal side as the design
/// instead of the creation-time dark token set. It deliberately carries no
/// background or border colors: components supply their own
/// surface materials and only inherit the tonal defaults.
#[must_use]
pub fn application_base(design: &Design) -> Theme {
    let base = if design.is_light() {
        Theme::light()
    } else {
        Theme::dark()
    };
    controls(base, design.surfaces.tile.border_width)
        .with_fg(design.colors.application_text)
        .with_accent(design.colors.application_accent)
        .with_surface(design.interaction.button.rest)
        .with_hover(design.interaction.button.hover)
        .with_active(design.interaction.button.press)
}

/// The scheme-correct widget theme inside Dial's solid surfaces.
#[must_use]
pub fn hud(colors: &crate::DialColors) -> Theme {
    let base = if colors.is_light() {
        Theme::light()
    } else {
        Theme::dark()
    };
    controls(base, colors.tile_border_width)
        .with_bg(colors.surface)
        .with_fg(colors.text)
        .with_accent(colors.accent)
        .with_border(colors.border)
        .with_hover(colors.interaction.box_hover())
        .with_active(colors.interaction.row.press)
        .with_slider_track_color(colors.control_track)
        .with_slider_fill_color(colors.accent)
        .with_slider_knob_color(colors.control_knob)
        .with_scrollbar_width(5.0)
        .with_scrollbar_radius(2.5)
        // Thumb-only bar: no permanent track strip. The rest state borrows
        // muted ink so it stays legible over both lifted and recessed cards;
        // dragging uses the shared accent.
        .with_scrollbar_track_color(Color::TRANSPARENT)
        .with_scrollbar_thumb_color(colors.text_muted.with_alpha(96))
        .with_scrollbar_thumb_hover_color(colors.text_muted.with_alpha(150))
        .with_scrollbar_thumb_active_color(colors.accent.with_alpha(170))
}

/// Derive the subdued HUD caption theme without changing other tokens.
#[must_use]
pub fn hud_muted(theme: Theme, colors: &crate::DialColors) -> Theme {
    theme.with_fg(colors.text_muted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mosaic_geometry_and_edge_policy_apply_to_all_hosts() {
        use tessera_desktop::settings::Contrast;
        let metrics = crate::SettingsMetrics::STANDARD;
        assert_eq!(metrics.control_height, CORE.size.control);
        assert_eq!(metrics.nav_row_height, CORE.size.row);
        assert_eq!(metrics.nav_glyph_size, CORE.size.icon);
        for design in [Design::dark(), Design::light()] {
            for contrast in [Contrast::Normal, Contrast::High] {
                let design = design.with_contrast(contrast);
                let edge = design.surfaces.tile.border_width;
                for theme in [
                    application_base(&design),
                    application(&design),
                    menu(Theme::dark(), &design),
                    hud(&design.dial_colors()),
                    crate::SettingsColors::for_design(&design).theme(&design),
                ] {
                    assert_eq!(theme.font_size(), CORE.typography.body);
                    assert_eq!(theme.font_size_sm(), CORE.typography.aux);
                    assert_eq!(theme.font_size_lg(), CORE.typography.title);
                    assert_eq!(theme.icon_size(), CORE.size.icon);
                    assert_eq!(theme.gap(), CORE.space.base);
                    assert_eq!(theme.corner_radius(), CORE.radius.control);
                    assert_eq!(theme.slider_track_thickness(), CORE.size.track);
                    assert_eq!(theme.border_width(), edge);
                    assert_eq!(theme.focus_ring_width(), 2.0 * edge);
                }
            }
        }
    }

    #[test]
    fn shipped_palettes_match_the_vendored_mosaic_release() {
        use crate::mosaic::{CLAY, DEFAULT, IRIS, Rgb};
        let native = |Rgb(red, green, blue)| tessera_theme::Rgb { red, green, blue };
        for (name, standard) in [("default", DEFAULT), ("iris", IRIS), ("clay", CLAY)] {
            let theme = tessera_theme::builtin(name).expect("shipped theme");
            for (p, expected) in [(theme.dark, standard.dark), (theme.light, standard.light)] {
                assert_eq!(p.background, native(expected.background));
                assert_eq!(p.surface, native(expected.surface));
                assert_eq!(p.accent, native(expected.accent));
                assert_eq!(p.foreground, native(expected.text));
                assert_eq!(p.danger, native(expected.danger));
                assert_eq!(p.success, native(expected.success));
                assert_eq!(p.warning, native(expected.warning));
            }
        }
        for (design, expected) in [
            (Design::dark(), DEFAULT.dark),
            (Design::light(), DEFAULT.light),
        ] {
            let settings = crate::SettingsColors::for_design(&design);
            assert_eq!(settings.canvas.0, expected.background.argb());
            assert_eq!(settings.card.0, expected.surface.argb());
            assert_eq!(design.colors.application_accent.0, expected.accent.argb());
        }
    }

    #[test]
    fn menu_theme_uses_semantic_tokens() {
        let design = Design::dark();
        let theme = menu(Theme::light(), &design);
        assert_eq!(theme.fg(), design.colors.menu_text);
        assert_eq!(theme.border(), design.colors.menu_border);
        assert_eq!(theme.hover(), design.interaction.row.hover);
        assert_eq!(theme.active(), design.interaction.current);
    }

    #[test]
    fn application_theme_preserves_the_existing_control_palette() {
        let design = Design::dark();
        let theme = application(&design);
        assert_eq!(theme.bg(), design.colors.application_surface);
        assert_eq!(theme.fg(), design.colors.application_text);
        assert_eq!(theme.accent(), design.colors.application_accent);
        assert_eq!(theme.error(), design.colors.critical);
        assert_eq!(theme.success(), design.colors.validation);
    }

    #[test]
    fn application_theme_follows_the_design_scheme() {
        let design = Design::light();
        let theme = application(&design);
        assert_eq!(theme.bg(), design.colors.application_surface);
        assert_eq!(theme.fg(), design.colors.application_text);
        assert_eq!(theme.accent(), design.colors.application_accent);
        assert_eq!(theme.error(), design.colors.critical);
        assert_eq!(theme.success(), design.colors.validation);
    }

    #[test]
    fn hud_theme_follows_the_dial_scheme() {
        for colors in [crate::DialColors::dark(), crate::DialColors::light()] {
            let theme = hud(&colors);
            assert_eq!(theme.fg(), colors.text);
            assert_eq!(theme.bg(), colors.surface);
            assert_eq!(theme.accent(), colors.accent);
            assert_eq!(theme.hover(), colors.interaction.box_hover());
            assert_eq!(theme.active(), colors.interaction.row.press);
            assert_eq!(hud_muted(theme, &colors).fg(), colors.text_muted);
        }
    }

    /// Optics v0.0.98 treats `transparent` as a literal value: a widget with no
    /// explicit `bg` atom rests on the theme's sunken well. A preset-derived
    /// theme must therefore carry an opaque well, or every text field and
    /// checkbox in the product would paint no surface at all.
    #[test]
    fn application_and_hud_themes_keep_an_opaque_field_well() {
        for design in [Design::dark(), Design::light()] {
            let theme = application(&design);
            assert_ne!(theme.surface_sunken(), Color::TRANSPARENT);
            assert_eq!(theme.surface_sunken().a(), 255);
            assert_eq!(theme.bg().a(), 255);
        }
        for colors in [crate::DialColors::dark(), crate::DialColors::light()] {
            let theme = hud(&colors);
            assert_ne!(theme.surface_sunken(), Color::TRANSPARENT);
            assert_eq!(theme.surface_sunken().a(), 255);
        }
    }
}

//! The Settings design kit: the one vocabulary every page is built from.
//!
//! Pages never pick colors, sizes, or paddings. They describe content — a
//! group of rows, a switch, a choice, a slider — and the kit lays it out from
//! the Settings design tokens in `tessera-design` ([`SettingsColors`],
//! [`SettingsMetrics`], and the product type scale), so every page reads as
//! part of the same application. The shape follows the Portico showcase
//! design system: an 8 px spacing scale, a single type ramp, a tonal plane
//! hierarchy, tonal groups, and a page column capped at a comfortable measure.
//!
//! # Text scale
//!
//! portico-ui grows every font with the accessibility text scale but leaves
//! explicit geometry alone. Everything here that holds text — control
//! heights, menu and field widths, gutters — goes through [`Kit::scaled`],
//! and a row whose control would crowd its title stacks the control beneath
//! the title instead.
//!
//! Navigation icons use the shared chrome registry. Keep the complete
//! sidebar and an open menu covered by the GPU submission test (ADR-0295).

mod controls;

pub(crate) type WallpaperPick = Result<(tessera_desktop::settings::WallpaperMode, String), ()>;

pub(crate) use controls::{
    Name, button, choice, describe, field, search_choice, segmented, segmented_width, slider,
    switch,
};
pub(crate) use tessera_design::SettingsColors as Palette;

use portico_ui::IconId;
use portico_ui::{Align, Color, CornerRadii, Frame, Insets, LayoutOpts, TextBuf};
use tessera_design::{Design, SettingsMetrics};
use tessera_i18n::{Localizer, Message};

/// The Settings metrics at 1× text scale.
pub(crate) const fn metrics() -> SettingsMetrics {
    SettingsMetrics::STANDARD
}

/// CSS weight tiers of the type ramp.
pub(crate) mod weight {
    pub const REGULAR: f32 = 400.0;
    pub const MEDIUM: f32 = 500.0;
    pub const SEMIBOLD: f32 = 600.0;
    pub const BOLD: f32 = 700.0;
}

/// Fixed vertical space inside a column. A uniform gap cannot say "this
/// heading belongs to the list under it".
pub(crate) fn spacer(f: &mut Frame, height: f32) {
    f.column()
        .with_opts(&LayoutOpts {
            height,
            ..Default::default()
        })
        .show(|_| {});
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ZoneEvent {
    Hover {
        binding: Option<usize>,
        place: Option<tessera_desktop::hot_zone::HotZonePlace>,
    },
    Select(usize),
    Move {
        index: usize,
        place: tessera_desktop::hot_zone::HotZonePlace,
        dragging: bool,
    },
    SelectEmpty(tessera_desktop::hot_zone::HotZonePlace),
}

/// Coordinates are fractions of the available travel after zooming.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Crop {
    pub zoom: f32,
    pub x: f32,
    pub y: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Self {
            zoom: 1.,
            x: 0.5,
            y: 0.5,
        }
    }
}

impl Crop {
    pub fn square(self, w: u32, h: u32) -> (u32, u32, u32) {
        let side = ((w.min(h) as f32 / self.zoom.clamp(1., 3.)).round() as u32).max(1);
        let offset = |n: u32, t: f32| ((n - side) as f32 * t.clamp(0., 1.)).round() as u32;
        (offset(w, self.x), offset(h, self.y), side)
    }
}

pub(crate) enum PortraitChange {
    Choose,
    Save,
    Cancel,
    Automatic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WallpaperPreviewStatus {
    Loading,
    Ready,
    Failed,
}

pub(crate) enum Panel {
    Zones {
        display: (f32, f32),
        selected: Option<usize>,
        empty_place: Option<tessera_desktop::hot_zone::HotZonePlace>,
        policy: tessera_desktop::hot_zone::HotZonePolicy,
        preview_secondary: bool,
        replay: bool,
    },
    Dock {
        style: tessera_desktop::dock::MinimizeAnimationStyle,
        replay: bool,
    },
    Portrait(Option<PortraitChange>, Crop),
    Desktop {
        preferences: Box<tessera_desktop::settings::DesktopPreferences>,
        on_battery: bool,
        draft: tessera_desktop::settings::WallpaperSettings,
        pick: bool,
    },
}

/// A single canvas region, resolved by node id after layout and scrolling.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Illustration {
    pub node: u64,
    pub family: tessera_design::device::Family,
    pub replay: bool,
}

/// Everything a page needs to draw itself: resolved colors, the design
/// tokens, the localizer, the width of the page column, and the text scale.
pub struct Kit<'a> {
    pub(crate) font_samples: Option<&'a std::collections::BTreeMap<String, portico_ui::IconId>>,
    pub(crate) palettes: Option<&'a crate::app::appearance::Palettes>,
    pub(crate) palette_request: std::cell::Cell<Option<(String, tessera_theme::ColorTheme)>>,
    pub(crate) palette_error: Option<Message>,
    pub(crate) compact: bool,
    pub(crate) power: tessera_desktop::system::PowerState,
    pub(crate) panel: std::cell::Cell<Option<(u64, Panel)>>,
    pub(crate) zone_event: Option<ZoneEvent>,
    pub(crate) account: Option<&'a crate::app::accounts::Account>,
    pub(crate) account_request: std::cell::Cell<Option<crate::app::accounts::Request>>,
    pub(crate) account_status: Option<Message>,
    pub(crate) portrait_custom: bool,
    pub(crate) portrait_editing: Option<(u32, u32)>,
    pub(crate) portrait_status: Option<Message>,
    pub(crate) has_portrait_photo: bool,
    pub(crate) wallpaper_picked: Option<WallpaperPick>,
    pub(crate) wallpaper_status: Option<WallpaperPreviewStatus>,
    pub(crate) illustration: std::cell::Cell<Option<Illustration>>,
    pub(crate) palette: Palette,
    pub(crate) design: &'a Design,
    pub(crate) i18n: &'a Localizer,
    /// Outer width of the page column; cards span it.
    pub(crate) width: f32,
    /// The accessibility text scale portico-ui applies to every font.
    pub(crate) text_scale: f32,
}

/// Semantic tone of a callout or status mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Info,
    Warning,
    Critical,
}

/// Whether a control can act now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ControlState {
    Enabled,
    /// Present but blocked by another setting; shown dimmed.
    Disabled,
    /// The backend or device cannot serve it; shown as "Unavailable".
    Unavailable,
}

impl ControlState {
    pub(crate) fn enabled_if(enabled: bool) -> Self {
        if enabled {
            Self::Enabled
        } else {
            Self::Disabled
        }
    }

    pub(crate) fn available_if(available: bool) -> Self {
        if available {
            Self::Enabled
        } else {
            Self::Unavailable
        }
    }
}

/// A tinted message spanning the page column.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Callout<'s> {
    pub id: &'s str,
    pub tone: Tone,
    pub title: &'s str,
    pub detail: Option<&'s str>,
    /// Label of an action button.
    pub action: Option<&'s str>,
    pub dismissible: bool,
}

impl<'s> Callout<'s> {
    pub(crate) fn new(id: &'s str, tone: Tone, title: &'s str) -> Self {
        Self {
            id,
            tone,
            title,
            detail: None,
            action: None,
            dismissible: false,
        }
    }

    pub(crate) fn detail(mut self, detail: &'s str) -> Self {
        self.detail = Some(detail);
        self
    }

    pub(crate) fn action(mut self, label: &'s str) -> Self {
        self.action = Some(label);
        self
    }

    pub(crate) fn dismissible(mut self) -> Self {
        self.dismissible = true;
        self
    }
}

/// One menu row.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ChoiceSpec<'s> {
    pub id: &'s str,
    pub title: &'s str,
    pub subtitle: Option<&'s str>,
    pub items: &'s [&'s str],
    pub enabled: bool,
    /// Menu width at 1× text scale; long labels want more than the default.
    pub width: f32,
}

/// What the user did with a callout.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct CalloutResponse {
    pub action: bool,
    pub dismissed: bool,
}

/// One slider row.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SliderSpec<'s> {
    pub id: &'s str,
    pub title: &'s str,
    /// The formatted reading shown beside the title and read to assistive
    /// technology.
    pub value_text: &'s str,
    pub range: (f32, f32),
    /// Range hint for hover and assistive technology.
    pub ends: Option<(&'s str, &'s str)>,
    pub state: ControlState,
}

impl<'a> Kit<'a> {
    pub(crate) fn new(
        design: &'a Design,
        i18n: &'a Localizer,
        palette: Palette,
        width: f32,
        text_scale: f32,
    ) -> Self {
        Self {
            illustration: Default::default(),
            panel: Default::default(),
            compact: false,
            power: Default::default(),
            font_samples: None,
            palettes: None,
            palette_request: Default::default(),
            palette_error: None,
            zone_event: None,
            account: None,
            account_request: Default::default(),
            account_status: None,
            portrait_custom: false,
            portrait_editing: None,
            portrait_status: None,
            has_portrait_photo: false,
            wallpaper_picked: None,
            wallpaper_status: None,
            palette,
            design,
            i18n,
            width: width.max(1.0),
            text_scale: if text_scale.is_finite() && text_scale > 0.0 {
                text_scale
            } else {
                1.0
            },
        }
    }

    pub(crate) fn i18n(&self) -> &'a Localizer {
        self.i18n
    }

    pub(crate) fn palette(&self) -> &Palette {
        &self.palette
    }

    /// `px` of text-holding geometry at the current text scale. Geometry
    /// grows with larger text and never shrinks below its 1× size, so small
    /// text keeps comfortable targets.
    pub(crate) fn scaled(&self, px: f32) -> f32 {
        (px * self.text_scale.max(1.0)).round()
    }

    pub(crate) fn control_height(&self) -> f32 {
        self.scaled(metrics().control_height)
    }

    /// The rendered width of `text` at the logical `size`. portico-ui's
    /// measurement does not apply the text scale; rendering does.
    pub(crate) fn measure(&self, f: &Frame, text: &str, size: f32) -> f32 {
        f.measure_text(text, size * self.text_scale).width
    }

    pub(crate) fn tone_color(&self, tone: Tone) -> Color {
        match tone {
            Tone::Info => self.palette.accent_text,
            Tone::Warning => self.palette.warning,
            Tone::Critical => self.palette.critical,
        }
    }

    /// Reserve the interactive canvas slot inside the device card.
    pub(crate) fn device_art(
        &self,
        f: &mut Frame,
        family: tessera_design::device::Family,
        width: f32,
        height: f32,
    ) {
        // Keep the keyboard focus ring, but let the card show
        // through the entire pointer target, even when pressed.
        f.push_style(self.palette.interaction.icon_style());
        let r = f
            .column()
            .with_opts(&LayoutOpts {
                width,
                height,
                ..Default::default()
            })
            .id_label("device-art", self.i18n.text(Message::ReplayDevice))
            .empty();
        f.pop_style();
        self.illustration.set(Some(Illustration {
            node: r.id,
            family,
            replay: r.clicked,
        }));
    }

    /// The type ramp, from the product type scale.
    pub(crate) fn title_size(&self) -> f32 {
        self.design.typography.title
    }

    pub(crate) fn headline_size(&self) -> f32 {
        self.design.typography.headline
    }

    pub(crate) fn body_size(&self) -> f32 {
        self.design.typography.body
    }

    pub(crate) fn caption_size(&self) -> f32 {
        self.design.typography.label
    }

    /// One line of text.
    pub(crate) fn label(&self, f: &mut Frame, text: &str, size: f32, weight: f32, color: Color) {
        f.text(text).size(size).weight(weight).color(color).show();
    }

    /// Wrapped running text no wider than `max_width`.
    pub(crate) fn prose(&self, f: &mut Frame, text: &str, size: f32, color: Color, max_width: f32) {
        f.text(text)
            .size(size)
            .color(color)
            .wrap(true)
            .max_width(max_width.max(1.0))
            .show();
    }

    /// A glyph in `color`.
    pub(crate) fn glyph(&self, f: &mut Frame, icon: impl Into<IconId>, size: f32, color: Color) {
        let original = f.theme();
        f.set_theme(original.with_fg(color));
        f.icon(icon.into(), size);
        f.set_theme(original);
    }

    /// A centered symbol for an empty state.
    fn tile(
        &self,
        f: &mut Frame,
        icon: IconId,
        fill: Color,
        glyph_color: Color,
        size: f32,
        glyph: f32,
    ) {
        let inset = ((size - glyph) * 0.5).max(0.0);
        f.row()
            .with_opts(&LayoutOpts {
                width: size,
                height: size,
                padding: Insets::all(inset),
                corner_radii: CornerRadii::uniform((size * 0.28).round()),
                bg: fill,
                cross: Align::Center,
                ..Default::default()
            })
            .show(|f| self.glyph(f, icon, glyph, glyph_color));
    }

    /// Fixed vertical space.
    pub(crate) fn space(&self, f: &mut Frame, height: f32) {
        spacer(f, height);
    }

    /// Align the title and summary with the group headings below them.
    pub(crate) fn page_header(&self, f: &mut Frame, title: &str, summary: &str) {
        let m = metrics();
        let width = (self.width - m.hang).max(1.);
        f.column()
            .width(self.width)
            .gap(m.space_xs)
            .padding(Insets::trbl(0., 0., 0., m.hang))
            .show(|f| {
                f.text(title)
                    .size(self.title_size())
                    .weight(weight::SEMIBOLD)
                    .color(self.palette.text)
                    .wrap(true)
                    .max_width(width)
                    .show();
                if !summary.is_empty() {
                    self.prose(
                        f,
                        summary,
                        self.caption_size(),
                        self.palette.text_secondary,
                        width,
                    );
                }
            });
    }

    /// A titled card of rows. `title` sits above the card, `footer` below it;
    /// both are optional. The closure adds rows through [`Group`]. Each group
    /// is its own id scope, so equal row titles in two groups never collide.
    pub(crate) fn group<R>(
        &self,
        f: &mut Frame,
        id: &str,
        title: Option<&str>,
        footer: Option<&str>,
        body: impl FnOnce(&mut Group<'_, '_, '_>) -> R,
    ) -> R {
        let m = metrics();
        let p = self.palette;
        f.push_id(id);
        let result = f
            .column()
            .with_opts(&LayoutOpts {
                width: self.width,
                gap: m.space_sm,
                cross: Align::Stretch,
                ..Default::default()
            })
            .show_flat(|f| {
                if let Some(title) = title {
                    f.row()
                        .with_opts(&LayoutOpts {
                            padding: Insets::trbl(0.0, 0.0, 0.0, m.hang),
                            ..Default::default()
                        })
                        .show(|f| {
                            f.text(title)
                                .size(self.headline_size())
                                .weight(weight::SEMIBOLD)
                                .color(p.text)
                                .wrap(true)
                                .max_width((self.width - m.hang).max(1.0))
                                .show();
                        });
                }
                let result = f
                    .column()
                    .with_opts(&LayoutOpts {
                        bg: p.card,
                        border: p.border,
                        border_width: p.border_width,
                        corner_radii: CornerRadii::uniform(m.card_radius),
                        cross: Align::Stretch,
                        ..Default::default()
                    })
                    .show_flat(|f| {
                        body(&mut Group {
                            f: &mut *f,
                            kit: self,
                            rows: 0,
                        })
                    });
                if let Some(footer) = footer {
                    self.footnote_with(f, footer, p.text_secondary);
                }
                result
            });
        f.pop_id();
        result
    }

    /// A tinted message spanning the page column, with an optional action
    /// button and an optional dismiss button.
    pub(crate) fn callout(&self, f: &mut Frame, callout: &Callout<'_>) -> CalloutResponse {
        let m = metrics();
        let p = self.palette;
        let color = self.tone_color(callout.tone);
        let dismiss = self.i18n.text(Message::SettingsDismiss);
        let button_w =
            |label: &str| self.measure(f, label, self.body_size()) + 2.0 * m.space_md + m.space_md;
        let trailing = callout.action.map_or(0.0, button_w)
            + if callout.dismissible {
                button_w(dismiss)
            } else {
                0.0
            };
        let text_w = self.width - 2.0 * m.space_lg - 8.0 - m.space_md - trailing;
        let mut response = CalloutResponse::default();
        f.push_id(callout.id);
        f.row()
            .with_opts(&LayoutOpts {
                width: self.width,
                min_height: self.scaled(48.0),
                padding: Insets::xy(m.space_lg, m.space_md),
                gap: m.space_md,
                cross: Align::Center,
                bg: p.wash(color),
                border: p.border,
                border_width: p.border_width,
                corner_radii: CornerRadii::uniform(m.card_radius),
                ..Default::default()
            })
            .show(|f| {
                self.dot(f, color);
                f.column()
                    .with_opts(&LayoutOpts {
                        flex: 1.0,
                        gap: 2.0,
                        ..Default::default()
                    })
                    .show(|f| {
                        f.text(callout.title)
                            .size(self.body_size())
                            .weight(weight::MEDIUM)
                            .color(p.text)
                            .wrap(true)
                            .max_width(text_w.max(1.0))
                            .show();
                        if let Some(detail) = callout.detail.filter(|detail| !detail.is_empty()) {
                            self.prose(f, detail, self.caption_size(), p.text_secondary, text_w);
                        }
                    });
                if let Some(action) = callout.action {
                    response.action = button(f, self, action, false, false);
                }
                if callout.dismissible {
                    response.dismissed = button(f, self, dismiss, false, false);
                }
            });
        f.pop_id();
        response
    }

    /// A centered, quiet placeholder for a page with nothing to edit.
    pub(crate) fn empty_state(&self, f: &mut Frame, icon: IconId, title: &str, detail: &str) {
        let m = metrics();
        let p = self.palette;
        let text_w = (self.width - 2.0 * m.space_xxl).min(self.scaled(420.0));
        f.column()
            .with_opts(&LayoutOpts {
                width: self.width,
                padding: Insets::xy(m.space_xxl, 40.0),
                gap: m.space_sm,
                cross: Align::Center,
                bg: p.card,
                border: p.border,
                border_width: p.border_width,
                corner_radii: CornerRadii::uniform(m.card_radius),
                ..Default::default()
            })
            .show(|f| {
                self.tile(f, icon, p.control, p.text_secondary, 48.0, 24.0);
                self.space(f, m.space_xs);
                f.text(title)
                    .size(self.headline_size())
                    .weight(weight::SEMIBOLD)
                    .color(p.text)
                    .wrap(true)
                    .max_width(text_w.max(1.0))
                    .align(Align::Center)
                    .show();
                if !detail.is_empty() {
                    f.text(detail)
                        .size(self.body_size())
                        .color(p.text_secondary)
                        .wrap(true)
                        .max_width(text_w.max(1.0))
                        .align(Align::Center)
                        .show();
                }
            });
    }

    /// A small secondary paragraph between groups (apply semantics, hints).
    pub(crate) fn footnote(&self, f: &mut Frame, text: &str) {
        self.footnote_with(f, text, self.palette.text_tertiary);
    }

    fn footnote_with(&self, f: &mut Frame, text: &str, color: Color) {
        let m = metrics();
        f.row()
            .with_opts(&LayoutOpts {
                padding: Insets::trbl(0.0, m.hang, 0.0, m.hang),
                ..Default::default()
            })
            .show(|f| {
                self.prose(
                    f,
                    text,
                    self.caption_size(),
                    color,
                    self.width - m.hang * 2.0,
                );
            });
    }

    /// A small colored status dot.
    pub(crate) fn dot(&self, f: &mut Frame, color: Color) {
        f.row()
            .with_opts(&LayoutOpts {
                width: 8.0,
                height: 8.0,
                bg: color,
                corner_radii: CornerRadii::uniform(4.0),
                ..Default::default()
            })
            .show(|_| {});
    }
}

/// The rows of one settings card. High contrast adds inset row separators.
pub(crate) struct Group<'g, 'fr, 'k> {
    f: &'g mut Frame<'fr>,
    kit: &'g Kit<'k>,
    rows: usize,
}

impl<'k> Group<'_, '_, 'k> {
    pub(crate) fn kit(&self) -> &Kit<'k> {
        self.kit
    }

    /// Inner width of a row (card width minus the row's side padding).
    pub(crate) fn inner_width(&self) -> f32 {
        (self.kit.width - 2.0 * metrics().row_pad_x).max(1.0)
    }

    pub(crate) fn caption_width(&self, label: &str) -> f32 {
        self.kit.measure(self.f, label, self.kit.caption_size())
    }

    /// Whether `trailing` px of controls would crowd a row's title, so the
    /// row stacks the controls beneath it.
    fn stacks(&self, trailing: f32) -> bool {
        trailing > self.inner_width() * 0.55
    }

    fn begin_row(&mut self) {
        let m = metrics();
        if self.rows > 0 && self.kit.palette.border_width > 0.0 {
            let color = self.kit.palette.border;
            let hairline = self.kit.palette.border_width;
            self.f
                .row()
                .with_opts(&LayoutOpts {
                    height: hairline,
                    padding: Insets::xy(m.row_pad_x, 0.0),
                    ..Default::default()
                })
                .show(|f| {
                    f.row()
                        .with_opts(&LayoutOpts {
                            flex: 1.0,
                            height: hairline,
                            bg: color,
                            ..Default::default()
                        })
                        .show(|_| {});
                });
        }
        self.rows += 1;
    }

    /// A free-form row spanning the card's inner width. Each row is its own
    /// id scope.
    pub(crate) fn custom<R>(&mut self, body: impl FnOnce(&mut Frame, &Kit<'k>) -> R) -> R {
        let m = metrics();
        self.begin_row();
        let kit = self.kit;
        self.f.push_id_int(self.rows as i64);
        let result = self
            .f
            .column()
            .with_opts(&LayoutOpts {
                min_height: m.row_min_height,
                padding: Insets::xy(m.row_pad_x, m.row_pad_y),
                gap: m.space_sm,
                cross: Align::Stretch,
                ..Default::default()
            })
            .show_flat(|f| body(f, kit));
        self.f.pop_id();
        result
    }

    /// A title (and optional subtitle) with `trailing_w` px of controls at
    /// the end of the row, built by `trailing`. When the controls would
    /// crowd the title (large text, narrow window) they move beneath it.
    pub(crate) fn row<R>(
        &mut self,
        title: &str,
        subtitle: Option<&str>,
        enabled: bool,
        trailing_w: f32,
        trailing: impl FnOnce(&mut Frame, &Kit<'k>) -> R,
    ) -> R {
        let m = metrics();
        self.begin_row();
        let kit = self.kit;
        let p = kit.palette;
        let stacked = self.stacks(trailing_w);
        let text_w = if stacked || trailing_w <= 0.0 {
            self.inner_width()
        } else {
            (self.inner_width() - trailing_w - m.row_gap).max(80.0)
        };
        let text = |f: &mut Frame| {
            f.column()
                .with_opts(&LayoutOpts {
                    flex: if stacked { 0.0 } else { 1.0 },
                    gap: m.space_xs,
                    ..Default::default()
                })
                .show(|f| {
                    kit.prose(
                        f,
                        title,
                        kit.body_size(),
                        if enabled { p.text } else { p.text_tertiary },
                        text_w,
                    );
                    if let Some(subtitle) = subtitle.filter(|subtitle| !subtitle.is_empty()) {
                        kit.prose(
                            f,
                            subtitle,
                            kit.caption_size(),
                            if enabled {
                                p.text_secondary
                            } else {
                                p.text_tertiary
                            },
                            text_w,
                        );
                    }
                });
        };
        self.f.push_id_int(self.rows as i64);
        let opts = LayoutOpts {
            min_height: m.row_min_height,
            padding: Insets::xy(m.row_pad_x, m.row_pad_y),
            gap: if stacked { m.space_sm } else { m.row_gap },
            cross: if stacked { Align::Start } else { Align::Center },
            ..Default::default()
        };
        let result = if stacked {
            self.f.column().with_opts(&opts).show_flat(|f| {
                text(f);
                trailing(f, kit)
            })
        } else {
            self.f.row().with_opts(&opts).show_flat(|f| {
                text(f);
                trailing(f, kit)
            })
        };
        self.f.pop_id();
        result
    }

    /// A row ending in a switch. Returns whether the value changed.
    pub(crate) fn switch(
        &mut self,
        id: &str,
        title: &str,
        subtitle: Option<&str>,
        value: &mut bool,
        enabled: bool,
    ) -> bool {
        let width = self.kit.scaled(40.0);
        self.row(title, subtitle, enabled, width, |f, kit| {
            let name = Name {
                title,
                description: subtitle,
            };
            switch(f, kit, id, name, value, !enabled)
        })
    }

    /// The width of a trailing menu, at the current text scale.
    pub(crate) fn choice_width(&self, base: f32) -> f32 {
        self.kit.scaled(base).min(self.inner_width())
    }

    /// A row ending in a pop-up menu of `items`, at the standard menu width.
    /// Returns whether the selection changed.
    pub(crate) fn choice(
        &mut self,
        id: &str,
        title: &str,
        subtitle: Option<&str>,
        selected: &mut usize,
        items: &[&str],
        enabled: bool,
    ) -> bool {
        let spec = ChoiceSpec {
            id,
            title,
            subtitle,
            items,
            enabled,
            width: metrics().choice_width,
        };
        self.choice_with(&spec, selected)
    }

    /// A row ending in a pop-up menu described by `spec`.
    pub(crate) fn choice_with(&mut self, spec: &ChoiceSpec<'_>, selected: &mut usize) -> bool {
        let width = self.choice_width(spec.width);
        self.row(spec.title, spec.subtitle, spec.enabled, width, |f, kit| {
            choice(f, kit, spec.id, selected, spec.items, width, !spec.enabled)
        })
    }

    /// A row ending in a segmented control of `items` (short, mutually
    /// exclusive labels). A segmented control cannot wrap or truncate
    /// gracefully, so when its labels do not fit the row whole (large text, a
    /// narrow window, a long translation) the row offers the same choice as a
    /// menu instead.
    pub(crate) fn segmented(
        &mut self,
        id: &str,
        title: &str,
        subtitle: Option<&str>,
        selected: &mut usize,
        items: &[&str],
    ) -> bool {
        let width = segmented_width(self.f, self.kit, items);
        if width > self.inner_width() {
            return self.choice(id, title, subtitle, selected, items, true);
        }
        self.row(title, subtitle, true, width, |f, kit| {
            segmented(f, kit, id, selected, items, width)
        })
    }

    /// A row ending in a single-line text field.
    pub(crate) fn field(
        &mut self,
        id: &str,
        title: &str,
        subtitle: Option<&str>,
        buffer: &mut TextBuf,
        placeholder: Option<&str>,
    ) -> bool {
        let width = self
            .kit
            .scaled(metrics().field_width)
            .min(self.inner_width());
        self.row(title, subtitle, true, width, |f, kit| {
            let name = Name {
                title,
                description: subtitle,
            };
            field(f, kit, id, name, buffer, placeholder, width)
        })
    }

    /// Reserve a focusable canvas in the scrolled card. The renderer uses the
    /// resolved bounds, including the scroll offset, for painting and picking.
    pub(crate) fn canvas(&mut self, label: Message, height: f32) -> (u64, bool) {
        self.canvas_with(label, height, |_, _| {})
    }

    pub(crate) fn canvas_with(
        &mut self,
        label: Message,
        height: f32,
        draw: impl FnOnce(&mut Frame, f32),
    ) -> (u64, bool) {
        let width = self.inner_width();
        self.custom(|f, k| {
            f.push_style(k.palette.interaction.icon_style());
            let (r, ()) = f
                .column()
                .with_opts(&LayoutOpts {
                    width,
                    height,
                    ..Default::default()
                })
                .id_label("preview", k.i18n.text(label))
                .show(|f| draw(f, width));
            f.pop_style();
            (r.id, r.clicked)
        })
    }

    /// A read-only value at the end of a row.
    pub(crate) fn value(&mut self, title: &str, subtitle: Option<&str>, value: &str) {
        let kit = self.kit;
        let width = kit.measure(self.f, value, kit.body_size()).ceil();
        let p = kit.palette;
        let available = self.inner_width();
        self.row(title, subtitle, true, width, |f, kit| {
            kit.prose(f, value, kit.body_size(), p.text_secondary, available);
        });
    }

    /// Reserve a stable trailing column for the track and its reading.
    /// Measure the title, never the current reading, so dragging through a
    /// digit boundary cannot change the mapping between pointer and value.
    pub(crate) fn slider_row<R>(
        &mut self,
        title: &str,
        enabled: bool,
        reading_width: f32,
        controls: impl FnOnce(&mut Frame, &Kit<'k>, f32) -> R,
    ) -> R {
        let m = metrics();
        let kit = self.kit;
        let inner = self.inner_width();
        let title_w = kit.measure(self.f, title, kit.body_size()).ceil();
        let available = inner - title_w - m.row_gap;
        let minimum = m.slider_track_min + m.space_md + reading_width;
        let stacked = available < minimum;
        let width = if stacked {
            inner
        } else {
            available.min(m.slider_width.max(minimum))
        };
        self.custom(|f, kit| {
            let label = |f: &mut Frame| {
                kit.prose(
                    f,
                    title,
                    kit.body_size(),
                    if enabled {
                        kit.palette.text
                    } else {
                        kit.palette.text_tertiary
                    },
                    if stacked {
                        inner
                    } else {
                        inner - width - m.row_gap
                    },
                );
            };
            if stacked {
                label(f);
                controls(f, kit, width)
            } else {
                f.row().width(inner).cross(Align::Center).show_flat(|f| {
                    label(f);
                    f.flex(1.);
                    f.spacer(0.);
                    controls(f, kit, width)
                })
            }
        })
    }

    pub(crate) fn slider(&mut self, spec: &SliderSpec<'_>, value: &mut f32) -> bool {
        if spec.state == ControlState::Unavailable {
            let unavailable = self.kit.i18n.text(Message::Unavailable);
            self.value(spec.title, None, unavailable);
            return false;
        }
        let m = metrics();
        let disabled = spec.state == ControlState::Disabled;
        let reading = self.kit.scaled(m.slider_value_width);
        let hint = spec.ends.map(|(low, high)| format!("{low} → {high}"));
        self.slider_row(spec.title, !disabled, reading, |f, k, width| {
            f.row()
                .width(width)
                .gap(m.space_md)
                .cross(Align::Center)
                .show_flat(|f| {
                    let changed = slider(
                        f,
                        spec.id,
                        Name {
                            title: spec.title,
                            description: hint.as_deref(),
                        },
                        spec.value_text,
                        value,
                        spec.range,
                        disabled,
                    );
                    f.text(spec.value_text)
                        .size(k.body_size())
                        .weight(weight::MEDIUM)
                        .color(if disabled {
                            k.palette.text_tertiary
                        } else {
                            k.palette.text_secondary
                        })
                        .width(reading)
                        .align(Align::End)
                        .show();
                    changed
                })
        })
    }

    /// A short note inside the card, colored by `tone` (or secondary text
    /// when `None`).
    pub(crate) fn note(&mut self, tone: Option<Tone>, text: &str) {
        let width = self.inner_width();
        self.custom(|f, kit| {
            let p = kit.palette;
            f.row()
                .with_opts(&LayoutOpts {
                    gap: metrics().space_sm,
                    cross: Align::Center,
                    ..Default::default()
                })
                .show(|f| {
                    let color = match tone {
                        Some(tone) => {
                            let color = kit.tone_color(tone);
                            kit.dot(f, color);
                            color
                        }
                        None => p.text_secondary,
                    };
                    kit.prose(f, text, kit.caption_size(), color, width - 16.0);
                });
        });
    }
}

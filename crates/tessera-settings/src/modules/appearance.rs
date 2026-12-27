mod fonts;
mod palette;
mod picker;
mod wallpaper;

use crate::app::appearance::Resources;
use optics_ui::Frame;
use tessera_desktop::settings::ColorScheme;
use tessera_desktop::settings::DEFAULT_CURSOR_THEME;
use tessera_desktop::settings::DesktopPreferences;
use tessera_desktop::settings::Material;
use tessera_desktop::settings::MaterialCeilingReason;
use tessera_desktop::settings::ResolvedMaterial;
use tessera_desktop::settings::SettingsAction;
use tessera_desktop::settings::SettingsSnapshot;
use tessera_i18n::{Localizer, Message};

use crate::kit::{self, Group, Tone};
use crate::module::{
    ApplyPolicy, DraftState, Kit, ModuleCategory, ModuleEvents, ModuleId, ModuleMetadata,
    SettingsModule,
};

pub(crate) const APPEARANCE_MODULE_ID: ModuleId = ModuleId::new("appearance");

/// Explicit-apply editor for the complete compositor-owned desktop preference
/// profile and wallpaper. Apply validates both before emitting either action.
pub(crate) struct AppearanceModule {
    authoritative: DesktopPreferences,
    draft: DesktopPreferences,
    resources: Resources,
    wallpaper: wallpaper::WallpaperEditor,
    node: u64,
    on_battery: bool,
    source: Option<bool>,
    preview: Option<tessera_design::Design>,
    palette_editor: Option<palette::Editor>,
    paused_palette: Option<palette::Editor>,
    selected_palette: Option<tessera_theme::ColorTheme>,
    loaded_theme: Option<tessera_desktop::settings::ColorTheme>,
    /// What the shell draws right now, from the snapshot (ADR-0252). Live
    /// state: it is shown, never drafted.
    resolution: Option<ResolvedMaterial>,
    /// The user edited the draft since it was last reset; decides whether a
    /// newer snapshot may replace it. Whether anything is pending is a diff.
    touched: bool,
}

impl AppearanceModule {
    pub(crate) fn new() -> Self {
        Self::with_resources(Resources::default())
    }

    pub(crate) fn with_resources(resources: Resources) -> Self {
        let preferences = DesktopPreferences::default();
        let mut module = Self {
            authoritative: preferences.clone(),
            draft: preferences,
            resources,
            wallpaper: wallpaper::WallpaperEditor::new(),
            node: 0,
            on_battery: false,
            source: None,
            preview: None,
            palette_editor: None,
            paused_palette: None,
            selected_palette: None,
            loaded_theme: None,
            resolution: None,
            touched: false,
        };
        module.reset_editor();
        module
    }

    fn reset_editor(&mut self) {
        self.palette_editor = None;
        self.selected_palette = None;
        self.preview = None;
        self.draft = self.authoritative.clone();
        self.touched = false;
    }

    fn refresh_preview(&mut self) {
        // Retain the last valid preview while a font field is incomplete.
        if let Ok(candidate) = self.candidate() {
            self.preview =
                (self.palette_editor.is_some() || candidate != self.authoritative).then(|| {
                    if let Some(editor) = &self.palette_editor {
                        let mut custom = candidate.clone();
                        custom.accent_color = None;
                        return tessera_design::Design::from_theme(&custom, Some(editor.preview));
                    }
                    tessera_design::Design::from_theme(
                        &candidate,
                        if candidate.theme == self.authoritative.theme {
                            self.loaded_theme
                        } else {
                            self.selected_palette
                        },
                    )
                });
        }
    }

    fn candidate(&self) -> Result<DesktopPreferences, &'static str> {
        self.draft.validate()?;
        Ok(self.draft.clone())
    }

    /// Whether the draft differs from the authoritative profile. A draft that
    /// does not parse is an edit by definition: it came from the user.
    fn edited(&self) -> bool {
        self.touched
            && self
                .candidate()
                .map_or(true, |preferences| preferences != self.authoritative)
    }
}

/// Retain a configured external theme even when it is no longer installed.
/// Keep the original available when temporarily choosing a different one.
fn resource_choice(
    group: &mut Group,
    title: Message,
    installed: &[String],
    original: &str,
    current: &mut String,
    i18n: &Localizer,
) -> bool {
    let mut names: Vec<_> = installed.iter().map(String::as_str).collect();
    for value in [original, current.as_str()] {
        if !names.contains(&value) {
            names.push(value);
        }
    }
    let mut index = names
        .iter()
        .position(|name| *name == current)
        .unwrap_or_default();
    let labels: Vec<_> = names
        .iter()
        .map(|&name| match (title, name) {
            (Message::IconTheme, tessera_launch_services::icons::DEFAULT_ICON_THEME) => {
                i18n.text(Message::SystemDefault)
            }
            (Message::CursorTheme, DEFAULT_CURSOR_THEME) => i18n.text(Message::Automatic),
            (Message::CursorTheme, "tessera-user-light") => i18n.text(Message::PreferLight),
            (Message::CursorTheme, "tessera-user-dark") => i18n.text(Message::PreferDark),
            _ => name,
        })
        .collect();
    if labels.len() == 1 {
        group.value(i18n.text(title), None, labels[0]);
        return false;
    }
    let changed = if title == Message::CursorTheme
        && names.iter().all(|v| {
            matches!(
                *v,
                DEFAULT_CURSOR_THEME | "tessera-user-light" | "tessera-user-dark"
            )
        }) {
        group.segmented("resource", i18n.text(title), None, &mut index, &labels)
    } else if labels.len() > 5 {
        use optics_ui::patterns::{ComboBox, ComboBoxItem};
        let width = group.choice_width(240.);
        let name = i18n.text(title);
        group.row(name, None, true, width, |f, k| {
            let items: Vec<_> = labels.iter().map(|s| ComboBoxItem::new(*s)).collect();
            let combo = ComboBox::new("resource").width(width).searchable(
                name,
                i18n.text(Message::SearchThemes),
                i18n.text(Message::NoMatchingThemes),
                tessera_design::icons::Glyph::Search,
            );
            if let Some(next) = kit::search_choice(f, k, combo, &items, Some(index)) {
                index = next;
                true
            } else {
                false
            }
        })
    } else {
        group.choice(
            "resource",
            i18n.text(title),
            None,
            &mut index,
            &labels,
            true,
        )
    };
    if changed {
        *current = names[index].to_owned();
        return true;
    }
    false
}

/// Drag to preview intermediate sizes, or pick an exact common value.
/// Include the current value so opening the menu never rounds a custom size.
fn size_row(
    group: &mut Group,
    title: &str,
    current: u32,
    presets: &[u32],
    step: u32,
    unit: &str,
) -> Option<u32> {
    let menu_width = group.choice_width(90.);
    let mut result = None;
    group.slider_row(title, true, menu_width, |f, k, width| {
        let mut values = presets.to_vec();
        let mut index = values.binary_search(&current).unwrap_or_else(|pos| {
            values.insert(pos, current);
            pos
        });
        let labels: Vec<_> = values.iter().map(|n| format!("{n}{unit}")).collect();
        let labels: Vec<_> = labels.iter().map(String::as_str).collect();
        let stacked = width - menu_width < 100.;
        let controls = |f: &mut Frame| {
            f.row()
                .width(if stacked {
                    width
                } else {
                    (width - menu_width - kit::metrics().space_md).max(1.)
                })
                .show(|f| {
                    let mut value = current as f32;
                    let range = (presets[0] as f32, presets[presets.len() - 1] as f32);
                    if kit::slider(
                        f,
                        "size",
                        kit::Name {
                            title,
                            description: None,
                        },
                        labels[index],
                        &mut value,
                        range,
                        false,
                    ) {
                        result = Some((value / step as f32).round() as u32 * step);
                    }
                });
            if kit::choice(f, k, "preset", &mut index, &labels, menu_width, false) {
                result = Some(values[index]);
            }
        };
        if stacked {
            f.column()
                .width(width)
                .gap(kit::metrics().space_sm)
                .show(controls);
        } else {
            f.row()
                .width(width)
                .gap(kit::metrics().space_md)
                .cross(optics_ui::Align::Center)
                .show(controls);
        }
    });
    result
}

/// The localized name of `material`, as the dropdown lists it.
fn material_name(material: Material, i18n: &Localizer) -> &str {
    i18n.text(match material {
        Material::Opaque => Message::MaterialOpaque,
        Material::Translucent => Message::MaterialTranslucent,
        Material::Frosted => Message::MaterialFrosted,
        Material::LiquidGlass => Message::MaterialLiquidGlass,
    })
}

/// "Drawn as … right now: …" when the live resolution lowered the saved
/// preference. `None` while the preference is drawn as chosen, before the
/// compositor reported a resolution, or when the resolution belongs to a
/// different preference than the one shown (a just-applied edit).
fn drawn_as_note(
    resolution: Option<ResolvedMaterial>,
    preference: Material,
    i18n: &Localizer,
) -> Option<String> {
    let resolution = resolution?;
    let reason = resolution.limited_by?;
    if resolution.preferred != preference || resolution.effective == resolution.preferred {
        return None;
    }
    let why = i18n.text(match reason {
        MaterialCeilingReason::Renderer => Message::MaterialLimitRenderer,
        MaterialCeilingReason::HighContrast => Message::MaterialLimitHighContrast,
        MaterialCeilingReason::OnBattery => Message::MaterialLimitOnBattery,
        MaterialCeilingReason::LowBattery => Message::MaterialLimitLowBattery,
        MaterialCeilingReason::PowerSaver => Message::MaterialLimitPowerSaver,
    });
    Some(i18n.material_drawn_as(material_name(resolution.effective, i18n), why))
}

/// Menu row of `material`; rows follow [`Material::ALL`], cheapest first.
fn material_index(material: Material) -> usize {
    Material::ALL
        .iter()
        .position(|candidate| *candidate == material)
        .unwrap_or(0)
}

/// The material on menu row `index`; an out-of-range row is Opaque.
fn material_at(index: usize) -> Material {
    Material::ALL.get(index).copied().unwrap_or_default()
}

impl Default for AppearanceModule {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsModule for AppearanceModule {
    fn metadata(&self) -> ModuleMetadata {
        ModuleMetadata {
            id: APPEARANCE_MODULE_ID,
            title: Message::Appearance,
            summary: Message::AppearanceDescription,
            icon: tessera_design::icons::Glyph::Appearance,
            category: ModuleCategory::Personalization,
            keywords: &[
                "theme",
                "wallpaper",
                "image",
                "video",
                "background",
                "壁纸",
                "背景",
                "appearance",
                "material",
                "glass",
                "blur",
                "transparency",
                "icons",
                "fonts",
                "cursor",
                "motion",
            ],
            apply_policy: ApplyPolicy::Explicit,
        }
    }

    fn pinned_header(&mut self, frame: &mut Frame, kit: &Kit, height: f32) -> bool {
        self.header(frame, kit, height);
        true
    }

    fn render(&mut self, frame: &mut Frame, kit: &Kit, out: &mut ModuleEvents) {
        let i18n = kit.i18n();
        let mut edited = false;

        let materials = [
            i18n.text(Message::MaterialOpaque),
            i18n.text(Message::MaterialTranslucent),
            i18n.text(Message::MaterialFrosted),
            i18n.text(Message::MaterialLiquidGlass),
        ];
        kit.group(frame, "appearance-style", None, None, |group| {
            edited |= self.pick_theme(group, kit);
            let mut scheme = usize::from(self.draft.color_scheme.or_dark() == ColorScheme::Light);
            if group.segmented(
                "appearance-color-scheme",
                i18n.text(Message::AppearanceColorScheme),
                None,
                &mut scheme,
                &[
                    i18n.text(Message::PreferDark),
                    i18n.text(Message::PreferLight),
                ],
            ) {
                self.draft.color_scheme = if scheme == 1 {
                    ColorScheme::Light
                } else {
                    ColorScheme::Dark
                };
                edited = true;
            }
            edited |= self.edit_palette(group, kit);
            let mut material = material_index(self.draft.material);
            if group.choice(
                "appearance-material",
                i18n.text(Message::Material),
                Some(i18n.text(Message::MaterialDescription)),
                &mut material,
                &materials,
                true,
            ) {
                self.draft.material = material_at(material);
                edited = true;
            }
            // The preference is what is edited; when a ceiling lowered
            // it, say what is drawn and why instead of letting the two
            // differ silently.
            if let Some(note) = drawn_as_note(self.resolution, self.draft.material, i18n) {
                group.note(Some(Tone::Warning), &note);
            }
            let mut on_battery = material_index(self.draft.material_power.on_battery);
            if kit.power.has_battery
                && group.choice(
                    "appearance-material-on-battery",
                    i18n.text(Message::MaterialOnBattery),
                    Some(i18n.text(Message::MaterialPowerDescription)),
                    &mut on_battery,
                    &[
                        materials[0],
                        materials[1],
                        materials[2],
                        i18n.text(Message::MaterialNoLimit),
                    ],
                    true,
                )
            {
                self.draft.material_power.on_battery = material_at(on_battery);
                edited = true;
            }
            edited |= group.switch(
                "appearance-reduced-motion",
                i18n.text(Message::ReducedMotion),
                Some(i18n.text(Message::ReducedMotionDescription)),
                &mut self.draft.reduced_motion,
                true,
            );
        });

        let pick = self.wallpaper.render(frame, kit);
        kit.group(
            frame,
            "appearance-fonts",
            Some(i18n.text(Message::AppearanceFonts)),
            None,
            |group| {
                edited |= fonts::row(
                    group,
                    Message::InterfaceFont,
                    &mut self.draft.font_name,
                    &self.resources.fonts,
                    i18n,
                );
                edited |= fonts::row(
                    group,
                    Message::MonospaceFont,
                    &mut self.draft.monospace_font_name,
                    &self.resources.mono,
                    i18n,
                );
                if let Some(scale) = size_row(
                    group,
                    i18n.text(Message::TextScale),
                    (self.draft.text_scale * 100.).round() as u32,
                    &[50, 75, 90, 100, 110, 125, 150, 175, 200, 250, 300],
                    5,
                    "%",
                ) {
                    self.draft.text_scale = f64::from(scale) / 100.;
                    edited = true;
                }
            },
        );

        kit.group(
            frame,
            "appearance-icons-cursor",
            Some(i18n.text(Message::AppearanceIconsAndCursor)),
            None,
            |group| {
                edited |= resource_choice(
                    group,
                    Message::IconTheme,
                    &self.resources.icons,
                    &self.authoritative.icon_theme,
                    &mut self.draft.icon_theme,
                    i18n,
                );
                edited |= resource_choice(
                    group,
                    Message::CursorTheme,
                    &self.resources.cursors,
                    &self.authoritative.cursor_theme,
                    &mut self.draft.cursor_theme,
                    i18n,
                );
                if let Some(size) = size_row(
                    group,
                    i18n.text(Message::CursorSize),
                    self.draft.cursor_size,
                    &[8, 16, 24, 32, 40, 48, 64, 96, 128],
                    1,
                    " px",
                ) {
                    self.draft.cursor_size = size;
                    edited = true;
                }
            },
        );

        self.touched |= edited;
        if edited {
            // The picker is drawn before the editor processes its input.
            out.redraw = true;
            self.refresh_preview();
        }
        kit.panel.set(Some((
            self.node,
            crate::kit::Panel::Desktop {
                preferences: Box::new(self.candidate().unwrap_or_else(|_| self.draft.clone())),
                draft: self.wallpaper.candidate(),
                on_battery: self.on_battery,
                pick,
            },
        )));
    }

    fn preview_design(&self) -> Option<&tessera_design::Design> {
        self.preview.as_ref()
    }

    fn draft_state(&self) -> DraftState {
        if self.palette_editor.is_some() {
            return DraftState::Editing(Message::PaletteFinish);
        }
        if self.candidate().is_err() {
            return DraftState::Invalid(Message::InvalidAppearanceSettings);
        }
        match self.wallpaper.draft_state() {
            DraftState::Clean if self.edited() => DraftState::Dirty,
            state => state,
        }
    }

    fn apply(&mut self, out: &mut ModuleEvents) {
        if self.draft_state() != DraftState::Dirty {
            return;
        }
        let Ok(preferences) = self.candidate() else {
            return;
        };
        if preferences != self.authoritative {
            out.actions.push(SettingsAction::SetDesktopPreferences {
                preferences: preferences.clone(),
            });
        }
        // The draft is now what the compositor holds; the confirming
        // snapshot (or a rejection's fresh one) replaces it.
        // The loaded palette belongs to the previous identifier. Until
        // confirmation, resolve the new preset directly from the catalog.
        if preferences.theme != self.authoritative.theme {
            self.loaded_theme = self.selected_palette;
        }
        self.wallpaper.apply(out);
        self.authoritative = preferences;
        self.touched = false;
    }

    fn revert(&mut self) {
        self.wallpaper.revert();
        self.reset_editor();
    }

    fn update_settings(&mut self, snapshot: &SettingsSnapshot) {
        // Decide against the profile the draft was edited from: an untouched
        // draft, or one edited back to where it started, follows the new
        // snapshot; a pending edit survives it.
        let pending = self.edited() || self.palette_editor.is_some();
        let source = snapshot
            .power
            .has_battery
            .then_some(snapshot.power.on_battery);
        if self.source != source {
            self.source = source;
            self.on_battery = source.unwrap_or(false);
        }
        self.wallpaper.update_settings(snapshot);
        self.authoritative = snapshot.preferences.clone();
        self.loaded_theme = snapshot.color_theme;
        self.resolution = snapshot.material;
        if pending {
            // Accessibility owns contrast and can publish while this page has a draft.
            self.draft.accessibility = self.authoritative.accessibility;
            self.draft.contrast = self.authoritative.contrast;
            self.refresh_preview();
        } else {
            self.reset_editor();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_is_local_until_apply_and_revert_restores_the_snapshot() {
        let mut module = AppearanceModule::new();
        module.draft.color_scheme = ColorScheme::Light;
        module.touched = true;
        module.refresh_preview();
        let preview = *module.preview_design().unwrap();
        assert!(preview.is_light());
        assert_ne!(module.authoritative.color_scheme, ColorScheme::Light);
        module.draft.font_name.clear();
        module.refresh_preview();
        assert_eq!(module.preview_design(), Some(&preview));
        module.revert();
        assert!(module.preview_design().is_none());
        assert_eq!(module.draft_state(), DraftState::Clean);
    }

    #[test]
    fn edits_before_apply_confirmation_use_the_new_preset() {
        let mut module = AppearanceModule::new();
        let mut snapshot = SettingsSnapshot::default();
        snapshot.preferences.theme = Some("custom".into());
        snapshot.color_theme = Some(Default::default());
        module.update_settings(&snapshot);
        module.draft.theme = Some("forest".into());
        module.touched = true;
        module.refresh_preview();
        module.apply(&mut ModuleEvents::default());
        assert_eq!(module.authoritative.theme.as_deref(), Some("forest"));
        module.draft.color_scheme = ColorScheme::Light;
        module.touched = true;
        module.refresh_preview();
        let expected = tessera_design::Design::for_preferences(&module.candidate().unwrap());
        assert_eq!(module.preview_design(), Some(&expected));
    }

    #[test]
    fn changing_scheme_preserves_explicit_theme_overrides() {
        let mut module = AppearanceModule::new();
        let mut snapshot = SettingsSnapshot::default();
        snapshot.preferences.accent_color =
            Some(tessera_desktop::settings::AccentColor::parse_hex("#3366FF").unwrap());
        module.update_settings(&snapshot);
        module.draft.color_scheme = ColorScheme::Light;
        assert_eq!(
            module.candidate().unwrap().accent_color,
            snapshot.preferences.accent_color
        );
        module.select_theme(Some("forest".into()));
        module.refresh_preview();
        assert_eq!(
            module.preview_design().unwrap().colors.application_accent,
            tessera_design::Design::for_preferences(&DesktopPreferences {
                theme: Some("forest".into()),
                color_scheme: ColorScheme::Light,
                ..Default::default()
            })
            .colors
            .application_accent
        );
    }

    #[test]
    fn material_dropdown_rows_round_trip_every_material() {
        for material in Material::ALL {
            assert_eq!(material_at(material_index(material)), material);
        }
        assert_eq!(material_at(99), Material::Opaque);
    }

    #[test]
    fn a_ceiling_is_explained_and_an_unlimited_preference_is_not() {
        let i18n = Localizer::default();
        let limited = ResolvedMaterial {
            preferred: Material::Frosted,
            effective: Material::Translucent,
            limited_by: Some(MaterialCeilingReason::LowBattery),
        };
        let note = drawn_as_note(Some(limited), Material::Frosted, &i18n).expect("a note");
        assert!(
            note.contains("Translucent") && note.contains("battery is low"),
            "{note}"
        );
        let chosen = ResolvedMaterial {
            preferred: Material::Frosted,
            effective: Material::Frosted,
            limited_by: None,
        };
        assert_eq!(drawn_as_note(Some(chosen), Material::Frosted, &i18n), None);
        assert_eq!(drawn_as_note(None, Material::Frosted, &i18n), None);
        assert_eq!(
            drawn_as_note(Some(limited), Material::Opaque, &i18n),
            None,
            "a resolution of another preference is not shown against this one"
        );
    }

    #[test]
    fn the_on_battery_limit_reaches_the_transaction() {
        let mut module = AppearanceModule::new();
        module.draft.material_power.on_battery = Material::Translucent;
        assert_eq!(
            module.candidate().unwrap().material_power.on_battery,
            Material::Translucent
        );
    }

    #[test]
    fn a_material_choice_reaches_the_transaction() {
        let mut module = AppearanceModule::new();
        module.draft.material = Material::Frosted;
        assert_eq!(module.candidate().unwrap().material, Material::Frosted);
    }

    #[test]
    fn a_draft_with_an_empty_font_is_reported_invalid_before_apply() {
        let mut module = AppearanceModule::new();
        assert_eq!(module.draft_state(), DraftState::Clean);
        module.draft.font_name.clear();
        module.touched = true;
        assert_eq!(
            module.draft_state(),
            DraftState::Invalid(Message::InvalidAppearanceSettings)
        );
        let mut out = ModuleEvents::default();
        module.apply(&mut out);
        assert!(out.actions.is_empty(), "an invalid draft never leaves");
        module.draft.font_name = "Sans 12".into();
        assert_eq!(module.draft_state(), DraftState::Dirty);
        module.apply(&mut out);
        assert_eq!(out.actions.len(), 1);
        assert_eq!(module.draft_state(), DraftState::Clean);
    }

    #[test]
    fn applying_a_draft_keeps_newer_accessibility_preferences() {
        let mut module = AppearanceModule::new();
        module.draft.theme = Some("forest".into());
        module.touched = true;
        let mut external = SettingsSnapshot::default();
        external.preferences.accessibility.visual.high_contrast = true;
        module.update_settings(&external);
        assert_eq!(
            module.candidate().unwrap().effective_contrast(),
            tessera_desktop::settings::Contrast::High
        );
        let mut out = ModuleEvents::default();
        module.apply(&mut out);
        assert!(
            matches!(&out.actions[..], [SettingsAction::SetDesktopPreferences {preferences}] if preferences.accessibility.visual.high_contrast && preferences.theme.as_deref()==Some("forest"))
        );
    }

    #[test]
    fn toggling_a_setting_twice_leaves_nothing_to_apply() {
        let mut module = AppearanceModule::new();
        module.draft.reduced_motion = !module.draft.reduced_motion;
        module.touched = true;
        assert_eq!(module.draft_state(), DraftState::Dirty);
        module.draft.reduced_motion = !module.draft.reduced_motion;
        assert_eq!(module.draft_state(), DraftState::Clean);
    }

    #[test]
    fn a_snapshot_replaces_an_untouched_draft_and_spares_a_pending_one() {
        let mut module = AppearanceModule::new();
        let mut external = SettingsSnapshot::default();
        external.preferences.reduced_motion = !external.preferences.reduced_motion;
        module.update_settings(&external);
        assert_eq!(
            module.draft.reduced_motion, external.preferences.reduced_motion,
            "an untouched draft follows the desktop"
        );
        assert_eq!(module.draft_state(), DraftState::Clean);

        module.draft.icon_theme = "Papirus".into();
        module.touched = true;
        let mut newer = external.clone();
        newer.revision += 1;
        newer.preferences.cursor_size += 8;
        module.update_settings(&newer);
        assert_eq!(
            module.draft.icon_theme.as_str(),
            "Papirus",
            "a pending edit survives"
        );
        assert_eq!(module.draft_state(), DraftState::Dirty);
    }
}

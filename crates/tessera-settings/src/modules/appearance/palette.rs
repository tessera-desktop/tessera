//! A card shows the dark and light surfaces with their own accents.
//! The editor copies a palette. Only a named, validated copy can be applied.
use super::AppearanceModule;
use crate::kit::{self, Group, Kit, Name, Tone, metrics};
use portico_ui::{Align, Color, Frame, LayoutOpts, TextBuf};
use tessera_desktop::settings::ColorScheme;
use tessera_i18n::{Localizer, Message};
use tessera_theme::{ColorTheme, Rgb};

// Localize only built-ins. A user-provided name is always shown verbatim.
fn presets(i: &Localizer) -> impl Iterator<Item = (&'static str, &'static str)> {
    tessera_theme::PRESETS.iter().map(move |&(id, label)| {
        let name = match id {
            "iris" => i.text(Message::PaletteIris),
            "clay" => i.text(Message::PaletteClay),
            _ => label,
        };
        (id, name)
    })
}

fn color(rgb: Rgb) -> Color {
    Color::rgb(rgb.red, rgb.green, rgb.blue)
}

enum Card<'a> {
    Theme(&'a ColorTheme),
    New,
    Resume,
    Collapse,
}

fn swatch(f: &mut Frame, k: &Kit, label: &str, card: Card<'_>, selected: bool) -> bool {
    let p = k.palette();
    let (response, ()) = f
        .row()
        .width(60.)
        .height(38.)
        .align(Align::Center)
        .cross(Align::Center)
        .corner_radii(11.)
        .border(if selected { p.text } else { p.border })
        .border_width(if selected { 1.5 } else { p.border_width })
        .style(p.interaction.row_style(false))
        .id_label("palette", label)
        .tooltip(label)
        .show(|f| {
            if let Card::Theme(palette) = card {
                // Two semicircles share one centre along the light/dark seam.
                for (i, plane) in [palette.dark, palette.light].into_iter().enumerate() {
                    f.row()
                        .width(26.)
                        .height(30.)
                        .align(if i == 0 { Align::End } else { Align::Start })
                        .cross(Align::Center)
                        .bg(color(plane.surface))
                        .corner_radii(if i == 0 {
                            [7., 0., 0., 7.]
                        } else {
                            [0., 7., 7., 0.]
                        })
                        .show(|f| {
                            f.row()
                                .width(10.)
                                .height(20.)
                                .corner_radii(if i == 0 {
                                    [10., 0., 0., 10.]
                                } else {
                                    [0., 10., 10., 0.]
                                })
                                .bg(color(plane.accent))
                                .show(|_| {});
                        });
                }
            } else if matches!(card, Card::Resume) {
                k.glyph(f, tessera_design::icons::Glyph::Edit, 16., p.text_secondary);
            } else {
                f.text(if matches!(card, Card::Collapse) {
                    "−"
                } else {
                    "+"
                })
                .size(22.)
                .color(p.text_secondary)
                .show();
            }
        });
    response.clicked
}

pub(super) struct Editor {
    name: TextBuf,
    fields: [[TextBuf; 4]; 2],
    pub(super) preview: ColorTheme,
    valid: bool,
    error: Option<Message>,
    modified: bool,
    saving: bool,
}

impl Editor {
    fn new(theme: ColorTheme) -> Self {
        let fields = [theme.dark, theme.light].map(|p| {
            [p.accent, p.background, p.surface, p.foreground].map(|c| TextBuf::new(16, &c.to_hex()))
        });
        Self {
            name: TextBuf::new(80, ""),
            fields,
            preview: theme,
            valid: true,
            error: None,
            modified: false,
            saving: false,
        }
    }

    fn candidate(&self) -> Option<ColorTheme> {
        let mut theme = self.preview;
        for (plane, fields) in [&mut theme.dark, &mut theme.light]
            .into_iter()
            .zip(&self.fields)
        {
            for (target, field) in [
                &mut plane.accent,
                &mut plane.background,
                &mut plane.surface,
                &mut plane.foreground,
            ]
            .into_iter()
            .zip(fields)
            {
                *target = Rgb::parse_hex(field.as_str().trim()).ok()?;
            }
        }
        tessera_theme::encode(theme).ok()?;
        Some(theme)
    }
}

impl AppearanceModule {
    fn palette_for(&self, id: Option<&str>, kit: &Kit) -> ColorTheme {
        if id == self.authoritative.theme.as_deref()
            && let Some(theme) = self.loaded_theme
        {
            return theme;
        }
        id.and_then(|name| {
            tessera_theme::builtin(name).or_else(|| kit.palettes?.get(name).copied())
        })
        .unwrap_or_default()
    }

    fn pause_palette(&mut self) {
        // An untouched copy should start from the next selection on reopen.
        self.paused_palette = self.palette_editor.take().filter(|e| e.modified);
    }

    pub(super) fn pick_theme(&mut self, group: &mut Group, kit: &Kit) -> bool {
        let i = kit.i18n();
        let original = self.authoritative.theme.as_deref();
        let mut cards = vec![(
            original.filter(|s| *s == "default"),
            i.text(Message::SystemDefault),
        )];
        cards.extend(presets(i).map(|(id, label)| (Some(id), label)));
        if let Some(library) = kit.palettes {
            cards.extend(
                library
                    .keys()
                    .map(|name| (Some(name.as_str()), name.as_str())),
            );
        }
        if let Some(id) = original.filter(|id| !cards.iter().any(|c| c.0 == Some(*id))) {
            cards.push((Some(id), id));
        }
        let current = self.draft.theme.as_deref();
        let label = if self.palette_editor.is_some() {
            Some(i.text(Message::PaletteNew))
        } else {
            cards.iter().find(|c| c.0 == current).map(|c| c.1)
        };
        let width = ((cards.len() + 1) as f32 * 68. - 8.).min(group.inner_width());
        let mut selected = None;
        let mut toggle_editor = false;
        group.row(
            i.text(Message::AppearanceTheme),
            label,
            true,
            width,
            |f, k| {
                f.row()
                    .with_opts(&LayoutOpts {
                        width,
                        wrap: true,
                        gap: 8.,
                        row_gap: 8.,
                        ..Default::default()
                    })
                    .show(|f| {
                        for (index, (id, name)) in cards.iter().enumerate() {
                            f.push_id_int(index as i64);
                            let theme = self.palette_for(*id, k);
                            if swatch(
                                f,
                                k,
                                name,
                                Card::Theme(&theme),
                                *id == current && self.palette_editor.is_none(),
                            ) && (*id != current || self.palette_editor.is_some())
                            {
                                selected = Some((id.map(str::to_owned), theme));
                            }
                            f.pop_id();
                        }
                        let (action, card) = if self.palette_editor.is_some() {
                            (Message::PaletteCollapse, Card::Collapse)
                        } else if self.paused_palette.is_some() {
                            (Message::PaletteResume, Card::Resume)
                        } else {
                            (Message::PaletteNew, Card::New)
                        };
                        toggle_editor = swatch(f, k, i.text(action), card, false);
                    });
            },
        );
        if let Some((id, theme)) = selected {
            if self.palette_editor.is_some() {
                self.pause_palette();
            }
            self.select_theme(id);
            self.selected_palette = Some(theme);
            return true;
        }
        if toggle_editor {
            if self.palette_editor.is_some() {
                self.pause_palette();
            } else {
                self.palette_editor = Some(
                    self.paused_palette
                        .take()
                        .unwrap_or_else(|| Editor::new(self.palette_for(current, kit))),
                );
            }
            return true;
        }
        false
    }

    pub(super) fn edit_palette(&mut self, group: &mut Group, kit: &Kit) -> bool {
        let Some(editor) = &mut self.palette_editor else {
            return false;
        };
        let i = kit.i18n();
        if editor.saving {
            editor.saving = kit.palette_error.is_none();
            editor.error = kit.palette_error;
            let name = editor.name.as_str().trim().to_owned();
            if let Some(theme) = kit.palettes.and_then(|p| p.get(&name)).copied()
                && editor.error.is_none()
            {
                self.palette_editor = None;
                self.select_theme(Some(name));
                self.selected_palette = Some(theme);
                return true;
            }
        }
        if group.field(
            "palette-name",
            i.text(Message::PaletteName),
            None,
            &mut editor.name,
            Some("Aurora"),
        ) {
            editor.modified = true;
            editor.error = None;
        }
        let light = self.draft.color_scheme.or_dark() == ColorScheme::Light;
        let index = usize::from(light);
        let plane = if light {
            editor.preview.light
        } else {
            editor.preview.dark
        };
        let mut changed = false;
        for ((title, field), selected) in [
            Message::PaletteAccent,
            Message::PaletteBackground,
            Message::PaletteSurface,
            Message::PaletteText,
        ]
        .into_iter()
        .zip(&mut editor.fields[index])
        .zip([
            plane.accent,
            plane.background,
            plane.surface,
            plane.foreground,
        ]) {
            let label = i.text(title);
            let width = group.inner_width().min(272.);
            changed |= group.row(label, None, true, width, |f, k| {
                let (_, changed) = f
                    .row()
                    .width(width)
                    .gap(10.)
                    .cross(Align::Center)
                    .show(|f| {
                        let mut picked = false;
                        let mut custom = true;
                        for (idx, (id, name)) in
                            std::iter::once(("default", i.text(Message::SystemDefault)))
                                .chain(presets(i))
                                .enumerate()
                        {
                            let theme = tessera_theme::builtin(id).unwrap_or_default();
                            let sample = if light { theme.light } else { theme.dark };
                            let rgb = match title {
                                Message::PaletteAccent => sample.accent,
                                Message::PaletteBackground => sample.background,
                                Message::PaletteSurface => sample.surface,
                                _ => sample.foreground,
                            };
                            custom &= selected != rgb;
                            let description = format!("{label} · {name}");
                            f.push_id_int(idx as i64);
                            let (response, ()) = f
                                .row()
                                .width(24.)
                                .height(24.)
                                .corner_radii(12.)
                                .bg(color(rgb))
                                .border(if selected == rgb {
                                    k.palette().text
                                } else {
                                    k.palette().text_secondary
                                })
                                .border_width(if selected == rgb { 2. } else { 0.5 })
                                .id_label("sample", &description)
                                .tooltip(&description)
                                .show(|_| {});
                            f.pop_id();
                            if response.clicked {
                                field.set(&rgb.to_hex());
                                picked = true;
                            }
                        }
                        if custom {
                            f.row()
                                .width(24.)
                                .height(24.)
                                .corner_radii(12.)
                                .bg(color(selected))
                                .border(k.palette().text_secondary)
                                .border_width(1.)
                                .show(|_| {});
                        } else {
                            f.spacer(24.);
                        }
                        kit::field(
                            f,
                            k,
                            "color",
                            Name {
                                title: label,
                                description: None,
                            },
                            field,
                            Some("#RRGGBB"),
                            (width - 34. * (2 + tessera_theme::PRESETS.len()) as f32).max(70.),
                        ) || picked
                    });
                changed
            });
        }
        if changed {
            editor.modified = true;
            editor.error = None;
            let next = editor.candidate();
            editor.valid = next.is_some();
            if let Some(theme) = next {
                editor.preview = theme;
            }
        }
        let name = editor.name.as_str().trim().to_owned();
        let name_valid = tessera_theme::valid_name(&name)
            && tessera_theme::builtin(&name).is_none()
            && !kit.palettes.is_some_and(|p| p.contains_key(&name))
            && self.authoritative.theme.as_deref() != Some(&name);
        let warning = if !editor.valid {
            Some(Message::PaletteInvalid)
        } else if !name.is_empty() && !name_valid {
            Some(Message::PaletteNameError)
        } else {
            editor.error
        };
        if let Some(message) = warning {
            group.note(Some(Tone::Warning), i.text(message));
        }
        let mut cancel = false;
        group.custom(|f, k| {
            f.row().gap(metrics().space_sm).align(Align::End).show(|f| {
                cancel = kit::button(f, k, i.text(Message::Cancel), false, false);
                if kit::button(
                    f,
                    k,
                    i.text(Message::PaletteSave),
                    true,
                    !editor.valid || !name_valid,
                ) {
                    kit.palette_request.set(Some((name, editor.preview)));
                    editor.saving = true;
                }
            });
        });
        if cancel {
            self.palette_editor = None;
        }
        cancel || changed
    }
}

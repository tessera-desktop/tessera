//! Edit the effective global keymap as one draft. Choosing the keys separately
//! avoids invoking an existing compositor shortcut while trying to rebind it.

use crate::kit::{self, Group, metrics, weight};
use crate::module::{
    ApplyPolicy, DraftState, Kit, ModuleCategory, ModuleEvents, ModuleId, ModuleMetadata,
    SettingsModule,
};
use portico_ui::patterns::{ComboBox, ComboBoxItem};
use portico_ui::{Align, CornerRadii, Frame, Insets, LayoutOpts};
use tessera_design::icons::Glyph;
use tessera_desktop::keybind::{Action, KEY_NAMES, Keybind, Keymap, keysym_from_name, keysym_name};
use tessera_desktop::settings::{SettingsAction, SettingsSnapshot};
use tessera_i18n::Message;
use tessera_primitives::input::Mods;

const MODIFIERS: [(Mods, &str); 4] = [
    (Mods::SUPER, "Super"),
    (Mods::CTRL, "Ctrl"),
    (Mods::ALT, "Alt"),
    (Mods::SHIFT, "Shift"),
];

fn labels(action: Action) -> (Message, Message) {
    use Message::*;
    match action {
        Action::Aperture => (ShortcutCapture, ShortcutAperture),
        Action::ToggleInk => (ShortcutCapture, ShortcutInk),
        Action::ClearInk => (ShortcutCapture, ShortcutClearInk),
        Action::DestroyInk => (ShortcutCapture, ShortcutCloseInk),
        Action::TogglePivot => (Desktop, ShortcutPivot),
        Action::ToggleVista => (Desktop, ZoneVista),
        Action::ToggleDial => (Desktop, ShortcutDial),
        Action::ToggleEcho => (Desktop, Notifications),
        Action::ToggleSkylight => (Desktop, ZoneSkylight),
        Action::CloseFocused => (ShortcutWindows, CloseWindow),
        Action::CycleFocus => (ShortcutWindows, ShortcutNextWindow),
        Action::CycleFocusBack => (ShortcutWindows, ShortcutPreviousWindow),
        Action::WorkspaceNext => (ShortcutWindows, ShortcutNextWorkspace),
        Action::WorkspacePrev => (ShortcutWindows, ShortcutPreviousWorkspace),
        Action::ToggleFullscreen => (ShortcutWindows, ShortcutFullscreen),
        Action::ToggleAlwaysOnTop => (ShortcutWindows, AlwaysOnTop),
        Action::Lock => (Session, LockNow),
        Action::Quit => (Session, QuitSession),
    }
}

fn key_labels(binding: Keybind) -> Vec<&'static str> {
    let mut keys = Vec::with_capacity(5);
    for (flag, name) in MODIFIERS {
        if binding.mods.has(flag) {
            keys.push(name);
        }
    }
    keys.push(keysym_name(binding.keysym).unwrap_or("?"));
    keys
}

fn keycaps(group: &mut Group, binding: Keybind, selected: bool, conflict: Option<Action>) -> bool {
    let m = metrics();
    let keys = key_labels(binding);
    let width = group.inner_width();
    let needed = keys
        .iter()
        .map(|key| {
            (group.caption_width(key).ceil() + 2. * m.space_sm + m.space_xs)
                .max(group.kit().scaled(m.space_xl))
        })
        .sum::<f32>()
        + (keys.len() + 1) as f32 * m.space_xs;
    let i18n = group.kit().i18n();
    let title = i18n.text(labels(binding.action).1);
    let subtitle = conflict.map(|other| {
        format!(
            "{} · {}",
            i18n.text(Message::ShortcutAssigned),
            i18n.text(labels(other).1)
        )
    });
    group.row(title, subtitle.as_deref(), true, needed, |f, k| {
        let p = k.palette();
        let (bg, fg) = if conflict.is_some() {
            (p.wash(p.critical), p.critical)
        } else if selected {
            (p.wash(p.accent_text), p.accent_text)
        } else {
            (p.control, p.text)
        };
        let name = format!("{title} · {}", keys.join(" + "));
        let (response, ()) = f
            .row()
            .with_opts(&LayoutOpts {
                width: needed.min(width),
                min_height: k.control_height(),
                padding: Insets::xy(m.space_xs, m.space_xs),
                gap: m.space_xs,
                row_gap: m.space_xs,
                wrap: true,
                align: Align::End,
                cross: Align::Center,
                style: p.interaction.subtle_style(),
                corner_radii: CornerRadii::uniform(m.control_radius),
                ..Default::default()
            })
            .id_label("shortcut", &name)
            .show(|f| {
                for key in keys {
                    f.row()
                        .with_opts(&LayoutOpts {
                            bg,
                            min_width: k.scaled(m.space_xl),
                            padding: Insets::xy(m.space_sm, m.space_xs),
                            corner_radii: CornerRadii::uniform(m.control_radius * 0.6),
                            border: p.border,
                            border_width: p.border_width,
                            align: Align::Center,
                            cross: Align::Center,
                            ..Default::default()
                        })
                        .show(|f| k.label(f, key, k.caption_size(), weight::SEMIBOLD, fg));
                }
            });
        response.clicked
    })
}

fn editor(group: &mut Group, binding: &mut Keybind, default: Option<Keybind>) {
    let width = group.inner_width();
    group.custom(|f, k| {
        let m = metrics();
        let i18n = k.i18n();
        f.row()
            .with_opts(&LayoutOpts {
                width,
                gap: m.space_lg,
                row_gap: m.space_sm,
                wrap: true,
                cross: Align::Center,
                ..Default::default()
            })
            .show(|f| {
                for (flag, name) in MODIFIERS {
                    let mut checked = binding.mods.has(flag);
                    if f.checkbox(name, &mut checked) {
                        binding.mods.0 ^= flag.0;
                    }
                }
                let current = keysym_name(binding.keysym);
                let selected = KEY_NAMES.iter().position(|name| Some(*name) == current);
                let items: Vec<_> = KEY_NAMES
                    .iter()
                    .map(|&name| ComboBoxItem::new(name))
                    .collect();
                let combo = ComboBox::new("shortcut-key")
                    .width(k.scaled(144.).min(width))
                    .popup_width(k.scaled(m.choice_width).min(width))
                    .searchable(
                        i18n.text(Message::ShortcutKey),
                        i18n.text(Message::ShortcutSearch),
                        i18n.text(Message::ShortcutNoMatch),
                        Glyph::Search,
                    );
                if let Some(index) = kit::search_choice(f, k, combo, &items, selected)
                    && let Some(keysym) = keysym_from_name(KEY_NAMES[index])
                {
                    binding.keysym = keysym;
                }
                if let Some(default) = default
                    && kit::button(
                        f,
                        k,
                        i18n.text(Message::WallpaperDefault),
                        false,
                        *binding == default,
                    )
                {
                    *binding = default;
                }
            });
    });
}

#[derive(Default)]
pub(crate) struct ShortcutsModule {
    saved: Vec<Keybind>,
    draft: Vec<Keybind>,
    selected: Option<usize>,
    conflict: bool,
}

impl ShortcutsModule {
    fn duplicate(&self, index: usize) -> Option<Action> {
        let binding = self.draft[index];
        self.draft.iter().enumerate().find_map(|(i, b)| {
            (i != index && b.mods == binding.mods && b.keysym == binding.keysym).then_some(b.action)
        })
    }

    // A custom alias may precede the built-in chord. Reserve exact
    // matches first, then pair edited slots with any remaining defaults.
    fn default_for(&self, index: usize, defaults: &[Keybind]) -> Option<Keybind> {
        let binding = self.draft[index];
        if defaults.contains(&binding) {
            return Some(binding);
        }
        let same_action = |b: &&Keybind| b.action == binding.action;
        let slot = self.draft[..index]
            .iter()
            .filter(same_action)
            .filter(|b| !defaults.contains(b))
            .count();
        defaults
            .iter()
            .filter(same_action)
            .filter(|b| !self.draft.contains(b))
            .nth(slot)
            .copied()
    }

    fn row(
        &mut self,
        group: &mut Group,
        index: usize,
        defaults: &[Keybind],
        out: &mut ModuleEvents,
    ) {
        let binding = self.draft[index];
        if keycaps(
            group,
            binding,
            self.selected == Some(index),
            self.duplicate(index),
        ) {
            self.selected = (self.selected != Some(index)).then_some(index);
            out.redraw = true;
        }
        if self.selected == Some(index) {
            let default = self.default_for(index, defaults);
            editor(group, &mut self.draft[index], default);
            out.redraw |= self.draft[index] != binding;
        }
    }
}

impl SettingsModule for ShortcutsModule {
    fn metadata(&self) -> ModuleMetadata {
        ModuleMetadata {
            id: ModuleId::new("shortcuts"),
            title: Message::Shortcuts,
            summary: Message::ShortcutsDescription,
            icon: Glyph::Key,
            category: ModuleCategory::Personalization,
            keywords: &[
                "keyboard",
                "keybind",
                "hotkey",
                "screenshot",
                "printscreen",
                "ink",
                "键盘",
                "热键",
                "截图",
                "标注",
            ],
            apply_policy: ApplyPolicy::Explicit,
        }
    }

    fn render(&mut self, frame: &mut Frame, kit: &Kit, out: &mut ModuleEvents) {
        use Message::*;
        let i18n = kit.i18n();
        let defaults = Keymap::defaults().effective_bindings();
        for section in [ShortcutCapture, Desktop, ShortcutWindows, Session] {
            kit.group(
                frame,
                section.key(),
                Some(i18n.text(section)),
                None,
                |group| {
                    for index in 0..self.draft.len() {
                        if labels(self.draft[index].action).0 == section {
                            self.row(group, index, &defaults, out);
                        }
                    }
                    // A file override can claim a default chord and leave the
                    // original action unbound. Offer it here without resetting
                    // unrelated shortcuts.
                    for &default in &defaults {
                        let (category, label) = labels(default.action);
                        if category == section
                            && !self.draft.iter().any(|b| b.action == default.action)
                            && group.row(
                                i18n.text(label),
                                None,
                                true,
                                group.choice_width(160.),
                                |f, k| kit::button(f, k, i18n.text(ZoneEmpty), false, false),
                            )
                        {
                            self.selected = Some(self.draft.len());
                            self.draft.push(default);
                            out.redraw = true;
                        }
                    }
                },
            );
        }
        kit.group(
            frame,
            "shortcut-reset",
            None,
            Some(i18n.text(ShortcutFixed)),
            |group| {
                let enabled = self.draft != defaults;
                if group.row(
                    i18n.text(ShortcutReset),
                    None,
                    enabled,
                    group.choice_width(176.),
                    |f, k| kit::button(f, k, i18n.text(ZoneRestore), false, !enabled),
                ) {
                    self.draft = defaults;
                    self.selected = None;
                    out.redraw = true;
                }
            },
        );
    }

    fn draft_state(&self) -> DraftState {
        if self.conflict {
            DraftState::Invalid(Message::ShortcutConflict)
        } else if self.draft == self.saved {
            DraftState::Clean
        } else if (0..self.draft.len()).any(|i| self.duplicate(i).is_some()) {
            DraftState::Invalid(Message::ShortcutDuplicate)
        } else if self.draft.iter().any(|b| {
            (b.mods == Mods::NONE || b.mods == Mods::SHIFT)
                && matches!(b.keysym, 0x20..=0x7e)
                && !self.saved.contains(b)
        }) {
            DraftState::Invalid(Message::ShortcutText)
        } else if Keymap::validate_bindings(&self.draft).is_err() {
            DraftState::Invalid(Message::ShortcutReserved)
        } else {
            DraftState::Dirty
        }
    }

    fn update_settings(&mut self, snapshot: &SettingsSnapshot) {
        let next = &snapshot.shortcuts;
        if *next == self.saved {
            return;
        }
        if self.draft == self.saved || self.draft == *next {
            self.draft.clone_from(next);
            self.selected = None;
            self.conflict = false;
        } else {
            self.conflict = true;
        }
        self.saved.clone_from(next);
    }

    fn apply(&mut self, out: &mut ModuleEvents) {
        if self.draft_state() == DraftState::Dirty {
            out.actions.push(SettingsAction::SetShortcuts {
                bindings: self.draft.clone(),
            });
            self.saved.clone_from(&self.draft);
            self.selected = None;
        }
    }

    fn revert(&mut self) {
        self.draft.clone_from(&self.saved);
        self.selected = None;
        self.conflict = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_primitives::input::XKB_KEY_Escape;

    #[test]
    fn changing_one_shortcut_keeps_aliases_and_rejects_replacing_newer_settings() {
        let mut snapshot = SettingsSnapshot::default();
        let defaults = snapshot.shortcuts.clone();
        let alias = Keybind {
            action: Action::ToggleInk,
            mods: Mods::SUPER | Mods::SHIFT,
            keysym: u32::from(b'a'),
        };
        snapshot.shortcuts.insert(0, alias);
        let mut editor = ShortcutsModule::default();
        editor.update_settings(&snapshot);
        assert_eq!(editor.default_for(0, &defaults), None);
        editor.draft[1].keysym = u32::from(b'z');
        assert_eq!(editor.default_for(1, &defaults), Some(defaults[0]));
        snapshot.revision += 1;
        editor.update_settings(&snapshot);
        assert_eq!(editor.draft_state(), DraftState::Dirty);
        snapshot.shortcuts[2].keysym = u32::from(b'p');
        editor.update_settings(&snapshot);
        assert_eq!(
            editor.draft_state(),
            DraftState::Invalid(Message::ShortcutConflict)
        );
        let mut out = ModuleEvents::default();
        editor.apply(&mut out);
        assert!(out.actions.is_empty());
        editor.revert();
        assert_eq!(editor.draft_state(), DraftState::Clean);
        assert_eq!(editor.draft, snapshot.shortcuts);
    }

    #[test]
    fn system_and_typing_shortcuts_are_protected_without_dropping_existing_config() {
        let mut snapshot = SettingsSnapshot::default();
        snapshot.shortcuts[0].mods = Mods::NONE;
        snapshot.shortcuts[0].keysym = u32::from(b'h');
        let mut editor = ShortcutsModule::default();
        editor.update_settings(&snapshot);
        editor.draft[1].mods = Mods::CTRL | Mods::ALT;
        editor.draft[1].keysym = XKB_KEY_Escape;
        assert_eq!(
            editor.draft_state(),
            DraftState::Invalid(Message::ShortcutReserved)
        );
        editor.draft[1].keysym = u32::from(b't');
        editor.draft[1].mods = Mods::SHIFT;
        assert_eq!(
            editor.draft_state(),
            DraftState::Invalid(Message::ShortcutText)
        );
        editor.draft[1].mods = Mods::SUPER;
        assert_eq!(editor.draft_state(), DraftState::Dirty);
        let mut out = ModuleEvents::default();
        editor.apply(&mut out);
        assert!(
            matches!(&out.actions[..], [SettingsAction::SetShortcuts {bindings}] if bindings[0] == snapshot.shortcuts[0])
        );
    }
}

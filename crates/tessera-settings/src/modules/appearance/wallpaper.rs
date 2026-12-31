use portico_ui::{Frame, LayoutOpts};
use tessera_desktop::settings::{
    SettingsAction, SettingsSnapshot, WallpaperMode, WallpaperSettings,
};
use tessera_i18n::Message;

use crate::kit::{self, Tone, WallpaperPreviewStatus, metrics};
use crate::module::{DraftState, Kit, ModuleEvents};

pub(super) struct WallpaperEditor {
    authoritative: WallpaperSettings,
    mode: WallpaperMode,
    source: Option<String>,
    alternate: Option<String>,
    picker_error: bool,
    pause_on_battery: bool,
    touched: bool,
}

impl WallpaperEditor {
    pub(super) fn new() -> Self {
        let authoritative = WallpaperSettings::default();
        let mut module = Self {
            mode: authoritative.mode,
            source: None,
            alternate: None,
            picker_error: false,
            pause_on_battery: authoritative.pause_on_battery,
            authoritative,
            touched: false,
        };
        module.reset_editor();
        module
    }

    fn reset_editor(&mut self) {
        self.mode = self.authoritative.mode;
        self.source = self.authoritative.source.clone();
        self.alternate = None;
        self.picker_error = false;
        self.pause_on_battery = self.authoritative.pause_on_battery;
        self.touched = false;
    }

    pub(super) fn candidate(&self) -> WallpaperSettings {
        WallpaperSettings {
            mode: self.mode,
            source: self.source.clone(),
            pause_on_battery: self.pause_on_battery,
        }
        .normalized()
    }

    fn select_mode(&mut self, mode: WallpaperMode) {
        if self.mode != mode {
            std::mem::swap(&mut self.source, &mut self.alternate);
            self.mode = mode;
            self.picker_error = false;
        }
    }

    fn edited(&self) -> bool {
        self.touched && self.candidate() != self.authoritative.normalized()
    }

    pub(super) fn render(&mut self, frame: &mut Frame, kit: &Kit) -> bool {
        let i18n = kit.i18n();
        let mut edited = false;
        let mut pick = false;

        match &kit.wallpaper_picked {
            Some(Ok((mode, path))) if *mode == self.mode => {
                self.source = Some(path.clone());
                self.picker_error = false;
                edited = true;
            }
            Some(Err(())) => self.picker_error = true,
            _ => {}
        }

        kit.group(
            frame,
            "wallpaper-mode-source",
            Some(i18n.text(Message::Wallpaper)),
            None,
            |group| {
                let mut selected = WallpaperMode::ALL
                    .iter()
                    .position(|m| *m == self.mode)
                    .unwrap_or(0);
                if group.segmented(
                    "wallpaper-mode",
                    i18n.text(Message::WallpaperMode),
                    None,
                    &mut selected,
                    &[
                        i18n.text(Message::WallpaperModeImage),
                        i18n.text(Message::WallpaperModeVideo),
                    ],
                ) {
                    self.select_mode(WallpaperMode::ALL[selected]);
                    edited = true;
                }

                let filename = self
                    .source
                    .as_deref()
                    .and_then(|path| std::path::Path::new(path).file_name())
                    .and_then(|name| name.to_str())
                    .unwrap_or_else(|| {
                        i18n.text(match self.mode {
                            WallpaperMode::Image => Message::WallpaperBuiltin,
                            WallpaperMode::Video => Message::WallpaperEmptyVideo,
                        })
                    });
                let reset = self.mode == WallpaperMode::Image && self.source.is_some();
                let choose = i18n.text(Message::WallpaperChooseFile);
                let restore = i18n.text(Message::WallpaperDefault);
                let width = if kit.compact && reset {
                    group.inner_width()
                } else {
                    group.choice_width(if reset { 240. } else { 120. })
                };
                let mut restore_default = false;
                group.row(
                    i18n.text(Message::WallpaperSource),
                    Some(filename),
                    true,
                    width,
                    |f, k| {
                        f.row()
                            .with_opts(&LayoutOpts {
                                width,
                                wrap: true,
                                gap: metrics().space_sm,
                                row_gap: metrics().space_sm,
                                align: portico_ui::Align::End,
                                ..Default::default()
                            })
                            .show(|f| {
                                if reset {
                                    restore_default = kit::button(f, k, restore, false, false);
                                }
                                pick = kit::button(f, k, choose, false, false);
                            });
                    },
                );
                if restore_default {
                    self.source = None;
                    edited = true;
                }
                if pick || restore_default {
                    self.picker_error = false;
                }
                if self.picker_error {
                    group.note(
                        Some(Tone::Warning),
                        i18n.text(Message::WallpaperPickerError),
                    );
                }
                match kit.wallpaper_status {
                    Some(WallpaperPreviewStatus::Loading) => group.note(
                        Some(Tone::Info),
                        i18n.text(Message::WallpaperPreviewLoading),
                    ),
                    Some(WallpaperPreviewStatus::Failed) => group.note(
                        Some(Tone::Warning),
                        i18n.text(Message::WallpaperPreviewError),
                    ),
                    _ => {}
                }
                edited |= kit.power.has_battery
                    && group.switch(
                        "wallpaper-pause-on-battery",
                        i18n.text(Message::WallpaperPauseOnBattery),
                        Some(i18n.text(Message::WallpaperPauseOnBatteryDescription)),
                        &mut self.pause_on_battery,
                        true,
                    );
            },
        );

        self.touched |= edited;
        pick
    }

    pub(super) fn draft_state(&self) -> DraftState {
        if !self.edited() {
            DraftState::Clean
        } else if self.candidate().validate().is_err() {
            DraftState::Invalid(Message::WallpaperInvalid)
        } else {
            DraftState::Dirty
        }
    }

    pub(super) fn apply(&mut self, out: &mut ModuleEvents) {
        if self.draft_state() != DraftState::Dirty {
            return;
        }
        let candidate = self.candidate();
        out.actions.push(SettingsAction::SetWallpaper {
            settings: candidate.clone(),
        });
        self.authoritative = candidate;
        self.touched = false;
    }

    pub(super) fn revert(&mut self) {
        self.reset_editor();
    }

    pub(super) fn update_settings(&mut self, snapshot: &SettingsSnapshot) {
        let pending = self.edited();
        self.authoritative = snapshot.wallpaper.clone();
        if !pending {
            self.reset_editor();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_to_video_requires_source_before_apply() {
        let mut module = WallpaperEditor::new();
        module.mode = WallpaperMode::Video;
        module.touched = true;
        assert_eq!(
            module.draft_state(),
            DraftState::Invalid(Message::WallpaperInvalid)
        );
        module.source = Some("/tmp/ambient.mp4".into());
        assert_eq!(module.draft_state(), DraftState::Dirty);
        let mut out = ModuleEvents::default();
        module.apply(&mut out);
        assert_eq!(out.actions.len(), 1);
        assert_eq!(module.draft_state(), DraftState::Clean);
    }

    #[test]
    fn image_mode_accepts_empty_source_for_builtin_wallpaper() {
        let mut module = WallpaperEditor::new();
        module.authoritative = WallpaperSettings {
            mode: WallpaperMode::Video,
            source: Some("/tmp/ambient.mp4".into()),
            pause_on_battery: true,
        };
        module.reset_editor();
        module.select_mode(WallpaperMode::Image);
        assert_eq!(module.source, None);
        module.select_mode(WallpaperMode::Video);
        assert_eq!(module.source.as_deref(), Some("/tmp/ambient.mp4"));
        module.select_mode(WallpaperMode::Image);
        module.touched = true;
        assert_eq!(module.draft_state(), DraftState::Dirty);
    }

    #[test]
    fn pause_on_battery_toggle_reaches_transaction() {
        let mut module = WallpaperEditor::new();
        assert!(module.pause_on_battery);
        module.pause_on_battery = false;
        module.touched = true;
        assert_eq!(module.draft_state(), DraftState::Dirty);
        let mut out = ModuleEvents::default();
        module.apply(&mut out);
        assert!(matches!(
            out.actions.as_slice(),
            [SettingsAction::SetWallpaper { settings }] if !settings.pause_on_battery
        ));
    }
}

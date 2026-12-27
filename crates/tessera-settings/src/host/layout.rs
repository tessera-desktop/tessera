//! Window composition, page chrome and explicit-apply controls.
use super::*;

impl SettingsHost {
    /// Build one frame of the window at `size` logical pixels.
    pub fn render(&mut self, f: &mut Frame, size: (f32, f32), i18n: &Localizer) {
        tessera_design::interaction::configure_cursors(f);
        let design = *self.design();
        let palette = self.palette();
        let compact = size.0 < COMPACT_BREAKPOINT;
        f.set_theme(palette.theme(&design));
        self.illustration = None;
        self.page_top = 0.0;
        self.drag_area = None;
        let root = LayoutOpts {
            width: size.0.max(1.0),
            height: size.1.max(1.0),
            bg: palette.canvas,
            ..Default::default()
        };
        if compact {
            // Narrow: a top bar with a page menu replaces the rail, and the
            // page takes the full width.
            f.column().with_opts(&root).show(|f| {
                let bar_h = self.render_top_bar(f, size.0, &design, &palette, i18n);
                self.page_top = bar_h;
                self.render_page(f, (size.0, size.1 - bar_h), true, &design, &palette, i18n);
            });
        } else {
            let sidebar_w = metrics().sidebar_width;
            f.row().with_opts(&root).show(|f| {
                self.render_sidebar(f, (sidebar_w, size.1), &design, &palette, i18n);
                self.render_page(
                    f,
                    (size.0 - sidebar_w, size.1),
                    false,
                    &design,
                    &palette,
                    i18n,
                );
            });
        }
    }

    fn render_page(
        &mut self,
        f: &mut Frame,
        size: (f32, f32),
        compact: bool,
        design: &Design,
        palette: &Palette,
        i18n: &Localizer,
    ) {
        let m = metrics();
        let gutter = if compact {
            m.page_gutter_compact
        } else {
            m.page_gutter
        };
        let page_w = (size.0 - gutter * 2.0).clamp(1.0, m.page_max_width);
        let mut kit = Kit::new(design, i18n, *palette, page_w, self.text_scale());
        kit.power = self.snapshot.as_ref().map(|s| s.power).unwrap_or_default();
        kit.compact = compact;
        kit.font_samples = Some(&self.font_samples);
        kit.palettes = Some(&self.palettes);
        kit.palette_error = self.palette_error.take();
        kit.zone_event = self.zone_event.take();
        kit.account = self.account.as_ref();
        kit.account_status = self.account_status;
        kit.portrait_custom = self.portrait_custom;
        kit.portrait_editing = self.portrait_editing;
        kit.portrait_status = self.portrait_status;
        kit.has_portrait_photo = self.has_portrait_photo;
        kit.wallpaper_picked = self.wallpaper_picked.take();
        kit.wallpaper_status = self.wallpaper_status;
        let metadata = self.modules.get(self.selected);
        let explicit = metadata.is_some_and(|module| module.apply_policy == ApplyPolicy::Explicit);
        let mut events = ModuleEvents::default();
        let mut dismiss_notice = false;
        let mut bar = BarAction::None;
        f.column()
            .with_opts(&LayoutOpts {
                width: size.0.max(1.0),
                height: size.1.max(1.0),
                cross: Align::Center,
                ..Default::default()
            })
            .show(|f| {
                let pinned = self.snapshot.is_some()
                    && self
                        .modules
                        .module_mut(self.selected)
                        .is_some_and(|page| page.pinned_header(f, &kit, size.1));
                // Balance the scroll track so cards line up with a fixed header.
                let theme = f.theme();
                let leading = if pinned {
                    theme.scrollbar_width()
                        + theme.scrollbar_edge_inset()
                        + theme.scrollbar_content_gap()
                } else {
                    0.
                };
                f.scroll_area(self.selected.as_str())
                    .flex(1.0)
                    .padding_insets(Insets::trbl(
                        if pinned {
                            0.
                        } else if compact {
                            m.space_xl
                        } else {
                            28.0
                        },
                        0.0,
                        m.space_xl,
                        leading,
                    ))
                    .show(|f| {
                        f.column()
                            .with_opts(&LayoutOpts {
                                width: size.0.max(1.0),
                                cross: Align::Center,
                                ..Default::default()
                            })
                            .show(|f| {
                                f.column()
                                    .with_opts(&LayoutOpts {
                                        width: page_w,
                                        gap: m.space_xl,
                                        cross: Align::Stretch,
                                        ..Default::default()
                                    })
                                    .show(|f| {
                                        let local = metadata
                                            .is_some_and(|m| m.apply_policy == ApplyPolicy::Local);
                                        if self.snapshot.is_none() && !local {
                                            kit.space(f, m.space_xxl);
                                            kit.empty_state(
                                                f,
                                                Glyph::RefreshCw.id(),
                                                i18n.text(Message::ConnectingToDesktop),
                                                "",
                                            );
                                            return;
                                        }
                                        if let Some(module) = metadata.filter(|_| !pinned) {
                                            kit.page_header(
                                                f,
                                                i18n.text(module.title),
                                                i18n.text(module.summary),
                                            );
                                        }
                                        if !local {
                                            match &self.connection {
                                                Connection::ReadOnly { reason } => {
                                                    kit.callout(
                                                        f,
                                                        &Callout::new(
                                                            "settings-read-only",
                                                            Tone::Warning,
                                                            i18n.text(Message::SettingsReadOnly),
                                                        )
                                                        .detail(reason),
                                                    );
                                                }
                                                Connection::Lost { .. } => {
                                                    kit.callout(
                                                        f,
                                                        &Callout::new(
                                                            "settings-link-lost",
                                                            Tone::Info,
                                                            i18n.text(
                                                                Message::SettingsConnectionLost,
                                                            ),
                                                        ),
                                                    );
                                                }
                                                Connection::Connecting | Connection::Connected => {}
                                            }
                                            if let Some(notice) = &self.notice {
                                                dismiss_notice = kit
                                                    .callout(
                                                        f,
                                                        &Callout::new(
                                                            "settings-rejected",
                                                            Tone::Critical,
                                                            i18n.text(
                                                                Message::SettingsChangeRejected,
                                                            ),
                                                        )
                                                        .detail(&notice.detail)
                                                        .dismissible(),
                                                    )
                                                    .dismissed;
                                            }
                                        }
                                        if let Some(module) = self.modules.module_mut(self.selected)
                                        {
                                            module.render(f, &kit, &mut events);
                                        }
                                    });
                            });
                    });
                if explicit && self.snapshot.is_some() {
                    let state = self.modules.draft_state(self.selected);
                    if matches!(state, DraftState::Dirty | DraftState::Invalid(_)) {
                        bar = apply_bar(f, &kit, state);
                    }
                }
            });
        self.account_request = kit.account_request.take();
        self.illustration = kit.illustration.get();
        self.panel = kit.panel.take();
        if let Some(request) = kit.palette_request.take() {
            self.palette_request = Some(request);
        }
        self.redraw = events.redraw;
        self.overlay_open = f.has_open_overlay();
        if dismiss_notice {
            self.notice = None;
        }
        if let Some(page) = events.navigate {
            self.redraw |= self.navigate(page.as_str());
        }
        for action in events.actions {
            self.queue(action);
        }
        match bar {
            BarAction::Apply => self.apply_selected(),
            BarAction::Revert => self.revert_selected(),
            BarAction::None => {}
        }
    }
}

/// What the apply bar asked for this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BarAction {
    None,
    Apply,
    Revert,
}

/// Fixed sibling of the scroll area. Keep actions on the page grid and
/// reserve a second line only when the localized status needs it.
fn apply_bar(f: &mut Frame, kit: &Kit, state: DraftState) -> BarAction {
    let m = metrics();
    let p = *kit.palette();
    let i18n = kit.i18n();
    let (message, can_apply) = match state {
        DraftState::Editing(_) | DraftState::Clean => return BarAction::None,
        DraftState::Invalid(reason) => (i18n.text(reason), false),
        DraftState::Dirty => (i18n.text(Message::SettingsUnsavedChanges), true),
    };
    let revert = i18n.text(Message::SettingsRevert);
    let apply = i18n.text(Message::SettingsApply);
    let buttons = [revert, apply]
        .iter()
        .map(|label| kit.measure(f, label, kit.body_size()) + 2.0 * m.space_md)
        .sum::<f32>()
        + m.space_sm;
    let inline = kit.width - buttons - 2.0 * m.space_sm;
    let stacked = inline < kit.measure(f, message, kit.caption_size());
    let mut action = BarAction::None;
    let opts = LayoutOpts {
        width: kit.width,
        padding: Insets::xy(0., m.space_sm),
        gap: m.space_sm,
        cross: Align::Center,
        ..Default::default()
    };
    let status = |f: &mut Frame| {
        kit.prose(
            f,
            message,
            kit.caption_size(),
            if can_apply {
                p.text_secondary
            } else {
                p.critical
            },
            if stacked { kit.width } else { inline },
        );
    };
    let mut controls = |f: &mut Frame| {
        f.flex(1.0);
        f.spacer(0.0);
        if kit::button(f, kit, revert, false, false) {
            action = BarAction::Revert;
        }
        if kit::button(f, kit, apply, true, !can_apply) {
            action = BarAction::Apply;
        }
    };
    if stacked {
        f.column()
            .with_opts(&LayoutOpts {
                cross: Align::Stretch,
                ..opts
            })
            .show(|f| {
                status(f);
                f.row()
                    .with_opts(&LayoutOpts {
                        gap: m.space_sm,
                        ..Default::default()
                    })
                    .show(controls);
            });
    } else {
        f.row().with_opts(&opts).show(|f| {
            status(f);
            controls(f);
        });
    }
    action
}

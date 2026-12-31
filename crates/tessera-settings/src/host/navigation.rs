//! Wide sidebar and compact page picker share the same fixed module registry.
use super::*;

#[derive(Default)]
pub(super) struct Navigation {
    locale: Option<Localizer>,
    query: String,
    titles: Vec<&'static str>,
    groups: [Vec<ModuleMetadata>; ModuleCategory::ALL.len()],
}

impl Navigation {
    fn refresh(&mut self, modules: &ModuleRegistry, locale: &Localizer, query: &str) {
        if self.locale == Some(*locale) && self.query == query {
            return;
        }
        self.locale = Some(*locale);
        self.query.clear();
        self.query.push_str(query);
        self.titles.clear();
        self.titles
            .extend(modules.metadata().map(|m| locale.text(m.title)));
        for group in &mut self.groups {
            group.clear();
        }
        if query.is_empty() {
            for (category, group) in ModuleCategory::ALL.into_iter().zip(&mut self.groups) {
                group.extend(modules.metadata().filter(|m| m.category == category));
            }
        } else {
            // A flat result list shares the order used by Enter.
            self.groups[0].extend(modules.metadata().filter(|m| m.matches(query, locale)));
        }
    }
}

impl SettingsHost {
    // Keep the window controls in the existing navigation strip. The blank
    // space beside them belongs to the compositor's interactive move grab.
    fn window_controls(&mut self, f: &mut Frame, kit: &Kit, width: f32) {
        let p = kit.palette;
        let (minimize, maximize) = self.chrome.capabilities.unwrap_or((true, true));
        let toggle = if self.chrome.maximized {
            (
                WindowAction::Restore,
                Glyph::WindowRestore,
                Message::RestoreWindow,
            )
        } else {
            (
                WindowAction::Maximize,
                Glyph::WindowMaximize,
                Message::MaximizeWindow,
            )
        };
        let mut remaining = width;
        for (action, glyph, label) in [
            Some((WindowAction::Close, Glyph::X, Message::CloseWindow)),
            minimize.then_some((
                WindowAction::Minimize,
                Glyph::WindowMinimize,
                Message::MinimizeWindow,
            )),
            maximize.then_some(toggle),
        ]
        .into_iter()
        .flatten()
        {
            let label = kit.i18n.text(label);
            let (response, ()) = f
                .row()
                .with_opts(&LayoutOpts {
                    width: 32.,
                    height: 32.,
                    padding: Insets::xy(8., 8.),
                    corner_radii: CornerRadii::uniform(metrics().control_radius),
                    style: p.interaction.subtle_style(),
                    ..Default::default()
                })
                .id_label(label, label)
                .tooltip(label)
                .show(|f| {
                    kit.glyph(f, glyph, 16., p.text_secondary);
                });
            if response.clicked {
                self.window_action = Some(action);
            }
            remaining -= 32.;
            self.drag_area = Some(portico_ui::Rect {
                x: response.rect.x + response.rect.w,
                w: remaining.max(0.),
                ..response.rect
            });
        }
        f.spacer(remaining.max(0.));
    }

    /// The compact window's navigation: the current page in a menu of every
    /// page. Returns the bar's height.
    pub(super) fn render_top_bar(
        &mut self,
        f: &mut Frame,
        width: f32,
        design: &Design,
        palette: &Palette,
        i18n: &Localizer,
    ) -> f32 {
        let m = metrics();
        let p = *palette;
        let kit = Kit::new(design, i18n, p, width, self.text_scale());
        let height = kit.control_height() + 2.0 * m.space_md;
        self.navigation.refresh(&self.modules, i18n, "");
        let mut selected = self
            .modules
            .metadata()
            .position(|page| page.id == self.selected)
            .unwrap_or(0);
        let mut picked = None;
        f.row()
            .with_opts(&LayoutOpts {
                width,
                height,
                padding: Insets::xy(m.page_gutter_compact, m.space_md),
                cross: Align::Center,
                bg: p.rail,
                ..Default::default()
            })
            .show(|f| {
                let available = (width - 2.0 * m.page_gutter_compact).max(1.0);
                let heading = i18n.text(Message::Settings);
                let menu_w = if self.chrome.visible() {
                    let menu = (available - 128.).clamp(1., kit.scaled(m.sidebar_width));
                    self.window_controls(f, &kit, available - menu);
                    menu
                } else if available
                    >= kit.scaled(m.sidebar_width)
                        + kit.measure(f, heading, kit.headline_size())
                        + m.space_xl
                {
                    kit.label(f, heading, kit.headline_size(), weight::BOLD, p.text);
                    f.flex(1.0);
                    f.spacer(0.0);
                    kit.scaled(m.sidebar_width)
                } else {
                    available
                };
                if kit::choice(
                    f,
                    &kit,
                    "settings-page-menu",
                    &mut selected,
                    &self.navigation.titles,
                    menu_w,
                    false,
                ) {
                    picked = self.modules.metadata().nth(selected).map(|page| page.id);
                }
            });
        self.focus_search = false;
        if let Some(id) = picked {
            self.select(id);
        }
        height
    }

    pub(super) fn render_sidebar(
        &mut self,
        f: &mut Frame,
        size: (f32, f32),
        design: &Design,
        palette: &Palette,
        i18n: &Localizer,
    ) {
        let m = metrics();
        let p = *palette;
        let kit = Kit::new(design, i18n, p, size.0, self.text_scale());
        let inner_w = (size.0 - 2.0 * m.sidebar_pad).max(1.0);
        let mut picked: Option<ModuleId> = None;
        f.column()
            .with_opts(&LayoutOpts {
                width: size.0,
                height: size.1.max(1.0),
                padding: Insets::trbl(m.space_lg, m.sidebar_pad, m.space_md, m.sidebar_pad),
                bg: p.rail,
                cross: Align::Stretch,
                ..Default::default()
            })
            .show(|f| {
                f.row()
                    .with_opts(&LayoutOpts {
                        padding: Insets::xy(m.space_sm, 0.0),
                        min_height: kit.control_height(),
                        cross: Align::Center,
                        ..Default::default()
                    })
                    .show(|f| {
                        if self.chrome.visible() {
                            self.window_controls(
                                f,
                                &kit,
                                if self.search.as_str().is_empty() {
                                    inner_w - 2. * m.space_sm
                                } else {
                                    96.
                                },
                            );
                        } else {
                            kit.label(
                                f,
                                i18n.text(Message::Settings),
                                kit.headline_size(),
                                weight::BOLD,
                                p.text,
                            );
                        }
                        if !self.search.as_str().is_empty() {
                            f.flex(1.0);
                            f.spacer(0.0);
                            if f.action(i18n.text(Message::Cancel))
                                .height(kit.control_height())
                                .style(p.interaction.subtle_style().with_fg(p.accent_text))
                                .show()
                                .clicked
                            {
                                self.clear_search();
                            }
                        }
                    });
                kit::spacer(f, m.space_sm);
                if std::mem::take(&mut self.focus_search) {
                    f.focus(SEARCH_FIELD_LABEL);
                }
                let response = f
                    .field(SEARCH_FIELD_LABEL, &mut self.search)
                    .placeholder(i18n.text(Message::SearchSettings))
                    .leading(Glyph::Search, 14.0)
                    .size(inner_w, kit.control_height() + 2.0)
                    .style(p.interaction.field_style().with_bg(p.card))
                    .show();
                let submitted = response.submitted && !self.search.as_str().trim().is_empty();
                kit::describe(f, i18n.text(Message::SearchSettings), None, None);
                if submitted {
                    self.activate_first_result(i18n);
                }
                kit::spacer(f, m.space_lg);
                let query = self.search.as_str();
                let query = query.trim();
                self.navigation.refresh(&self.modules, i18n, query);
                let groups = &self.navigation.groups;
                f.flex(1.0);
                f.scroll("settings-sidebar-scroll", |f| {
                    let row_gap = 2.0;
                    f.column()
                        .with_opts(&LayoutOpts {
                            width: inner_w,
                            gap: row_gap,
                            cross: Align::Stretch,
                            ..Default::default()
                        })
                        .show(|f| {
                            if groups.iter().all(Vec::is_empty) {
                                f.row()
                                    .with_opts(&LayoutOpts {
                                        padding: Insets::xy(m.space_sm, m.space_sm),
                                        ..Default::default()
                                    })
                                    .show(|f| {
                                        kit.prose(
                                            f,
                                            i18n.text(Message::NoMatchingSettings),
                                            kit.caption_size(),
                                            p.text_tertiary,
                                            inner_w - 2.0 * m.space_sm,
                                        );
                                    });
                                return;
                            }
                            for (index, group) in
                                groups.iter().filter(|g| !g.is_empty()).enumerate()
                            {
                                if index > 0 {
                                    // The column adds a row gap on either side of the spacer.
                                    kit::spacer(f, m.space_lg - 2.0 * row_gap);
                                }
                                f.for_each(
                                    group,
                                    |module| module.id.as_str(),
                                    |f, module| {
                                        if nav_row(
                                            f,
                                            &kit,
                                            module,
                                            self.selected == module.id,
                                            inner_w,
                                            self.modules.draft_state(module.id),
                                        ) {
                                            picked = Some(module.id);
                                        }
                                    },
                                );
                            }
                        });
                });
            });
        if let Some(id) = picked {
            self.select(id);
        }
    }
}
/// The current page fill and trailing draft status are independent.
fn nav_row(
    f: &mut Frame,
    kit: &Kit,
    module: &ModuleMetadata,
    selected: bool,
    width: f32,
    draft: DraftState,
) -> bool {
    let m = metrics();
    let p = kit.palette;
    let title = kit.i18n.text(module.title);
    let status = match draft {
        DraftState::Clean => None,
        DraftState::Dirty => Some((p.accent_text, Message::SettingsUnsavedChanges)),
        DraftState::Editing(reason) => Some((p.accent_text, reason)),
        DraftState::Invalid(reason) => Some((p.critical, reason)),
    };
    let reserved = 2.0 * m.space_sm
        + m.nav_glyph_size
        + m.nav_label_gap
        + if status.is_some() {
            2.0 * m.nav_label_gap + m.space_sm
        } else {
            0.0
        };
    let (response, ()) = f
        .row()
        .with_opts(&LayoutOpts {
            min_height: kit.scaled(m.nav_row_height),
            gap: m.nav_label_gap,
            padding: Insets::xy(m.space_sm, 0.0),
            corner_radii: CornerRadii::uniform(m.control_radius),
            cross: Align::Center,
            // The current page has no click action. Keep its fill stable
            // while Portico independently draws the keyboard focus ring.
            style: p.interaction.row_style(selected),
            bg: if selected {
                p.interaction.current
            } else {
                Color::TRANSPARENT
            },
            ..Default::default()
        })
        .id_label("settings-nav", title)
        .show(|f| {
            kit.glyph(f, module.icon, m.nav_glyph_size, p.navigation_ink(selected));
            f.text(title)
                .size(kit.body_size())
                .weight(if selected {
                    weight::SEMIBOLD
                } else {
                    weight::REGULAR
                })
                .color(p.text)
                .max_width((width - reserved).max(1.0))
                .ellipsis()
                .show();
            if let Some((color, message)) = status {
                kit::describe(f, title, Some(kit.i18n.text(message)), None);
                f.flex(1.0);
                f.spacer(0.0);
                kit.dot(f, color);
            }
        });
    response.clicked && !selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_follow_search_locale_and_compact_navigation() {
        let modules = builtin_modules();
        let mut nav = Navigation::default();
        let en = Localizer::new("en");
        let zh = Localizer::new("zh-CN");
        nav.refresh(&modules, &en, "e");
        assert!(
            nav.groups.iter().flatten().map(|m| m.id).eq(modules
                .metadata()
                .filter(|m| m.matches("e", &en))
                .map(|m| m.id))
        );
        for locale in [&en, &zh] {
            let category = ModuleCategory::Personalization;
            nav.refresh(&modules, locale, locale.text(category.title()));
            assert!(
                nav.groups[0].iter().map(|m| m.id).eq(modules
                    .metadata()
                    .filter(|m| m.category == category)
                    .map(|m| m.id))
            );
            assert!(nav.groups[1..].iter().all(Vec::is_empty));
        }
        nav.refresh(&modules, &en, "dock");
        assert!(nav.groups.iter().flatten().any(|m| m.id.as_str() == "dock"));
        nav.refresh(&modules, &en, "zzzz");
        assert!(nav.groups.iter().all(Vec::is_empty));
        let english = nav.titles.clone();
        nav.refresh(&modules, &zh, "zzzz");
        assert_ne!(english, nav.titles);
        nav.refresh(&modules, &zh, "");
        assert_eq!(nav.titles.len(), modules.len());
        assert_eq!(nav.groups.iter().flatten().count(), modules.len());
        for (category, group) in ModuleCategory::ALL.into_iter().zip(&nav.groups) {
            assert!(group.iter().all(|item| item.category == category));
        }
    }
}

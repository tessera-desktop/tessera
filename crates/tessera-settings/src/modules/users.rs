//! The account page holds only presentation drafts. System actions go to
//! the local account adapter and never enter the compositor outbox.
use crate::app::accounts::{self, Account, Request};
use crate::kit::{
    self, ControlState, Crop, Group, Panel, PortraitChange, SliderSpec, metrics, weight,
};
use crate::module::{
    ApplyPolicy, Kit, ModuleCategory, ModuleEvents, ModuleId, ModuleMetadata, SettingsModule,
};
use portico_ui::{Align, Frame, TextBuf};
use tessera_desktop::settings::SettingsSnapshot;
use tessera_i18n::Message::{self, *};

#[derive(Default)]
pub(crate) struct UsersModule {
    name: Option<TextBuf>,
    password: bool,
    options: bool,
    reset: bool,
    crop: Crop,
}

impl SettingsModule for UsersModule {
    fn metadata(&self) -> ModuleMetadata {
        ModuleMetadata {
            id: ModuleId::new("users"),
            title: UserAccounts,
            summary: UserAccountsDescription,
            icon: tessera_design::icons::Glyph::Users,
            category: ModuleCategory::System,
            keywords: &[
                "accounts", "avatar", "portrait", "photo", "password", "sign-in", "头像", "形象",
                "密码", "登录",
            ],
            apply_policy: ApplyPolicy::Local,
        }
    }
    fn update_settings(&mut self, _: &SettingsSnapshot) {}
    fn render(&mut self, f: &mut Frame, k: &Kit, out: &mut ModuleEvents) {
        let Some(account) = k.account else {
            if k.account_status.is_none() {
                k.account_request.set(Some(Request::Load));
            }
            k.footnote(f, k.i18n.text(k.account_status.unwrap_or(AccountWait)));
            return;
        };
        let i = k.i18n;
        self.identity(f, k, account, out);
        let busy = k.account_status == Some(AccountWait);
        let details = |f: &mut Frame, kit: &Kit| {
            kit.group(
                f,
                "account-details",
                Some(i.text(AccountIdentity)),
                None,
                |g| {
                    let profile = &account.profile;
                    if !profile.username.is_empty() {
                        g.value(i.text(AccountLogin), None, &profile.username);
                    }
                    if !profile.hostname.is_empty() {
                        g.value(i.text(AccountDevice), None, &profile.hostname);
                    }
                    if account.manage && link(g, AccountManage, busy) {
                        k.account_request.set(Some(Request::Manage));
                    }
                },
            );
        };
        let mut security = |f: &mut Frame, kit: &Kit, out: &mut ModuleEvents| {
            kit.group(f, "sign-in", Some(i.text(AccountSignIn)), None, |g| {
                if self.password {
                    g.note(None, i.text(AccountPasswordHint));
                    let (cancel, open) = actions(g, Cancel, AccountContinue, busy);
                    if open {
                        k.account_request.set(Some(Request::Password));
                    }
                    if open || cancel {
                        self.password = false;
                        out.redraw = true;
                    }
                } else if account.password && link(g, AccountPassword, busy) {
                    self.password = true;
                    out.redraw = true;
                }
                if link(g, AccountScreenLock, false) {
                    out.navigate = Some(ModuleId::new("power"));
                }
            });
        };
        if k.width >= k.scaled(600.) {
            let gap = metrics().space_lg;
            let narrow = Kit::new(
                k.design,
                i,
                *k.palette(),
                (k.width - gap) * 0.5,
                k.text_scale,
            );
            f.row()
                .width(k.width)
                .gap(gap)
                .cross(Align::Start)
                .show(|f| {
                    details(f, &narrow);
                    security(f, &narrow, out);
                });
        } else {
            details(f, k);
            security(f, k, out);
        }
        if let Some(status) = k.account_status {
            k.footnote(f, i.text(status));
        }
    }
}

impl UsersModule {
    fn identity(&mut self, f: &mut Frame, k: &Kit, a: &Account, out: &mut ModuleEvents) {
        let i = k.i18n;
        let m = metrics();
        let busy = matches!(k.portrait_status, Some(AccountChoosing | AccountLoading));
        let mut change = None;
        let editing = k.portrait_editing.is_some();
        let size = if editing { 128. } else { 64. };
        let photo_label = if k.portrait_custom {
            AccountPhotoMenu
        } else {
            AccountChoose
        };
        k.group(f, "identity", None, None, |g| {
            let width = g.inner_width();
            let node = g.custom(|f, k| {
                let label = i.text(photo_label);
                let button = k.measure(f, label, k.body_size()).ceil() + 2. * m.space_lg;
                let edit = a.rename && !editing && self.name.is_none();
                let edit_width = if edit { 32. + m.space_sm } else { 0. };
                let inline = !editing
                    && width >= size + 2. * m.space_lg + button + k.scaled(112.) + edit_width;
                let text_width =
                    width - size - m.space_lg - if inline { button + m.space_lg } else { 0. };
                let mut clicked = false;
                let node = f
                    .row()
                    .width(width)
                    .gap(m.space_lg)
                    .cross(Align::Center)
                    .show_flat(|f| {
                        let (portrait, ()) = f
                            .column()
                            .width(size)
                            .height(size)
                            .style(k.palette.interaction.icon_style())
                            .disabled(busy || editing)
                            .id_label("photo", label)
                            .tooltip(label)
                            .show(|f| {
                                if !k.has_portrait_photo && !editing {
                                    let mut style = k
                                        .design
                                        .avatars
                                        .persona_header
                                        .for_seed(a.profile.avatar_seed());
                                    style.initials_scale /= k.text_scale.max(1.);
                                    style.render_fallback(f, &a.profile.initials, size);
                                }
                            });
                        clicked = portrait.clicked;
                        f.column().flex(1.).gap(m.space_xs).show(|f| {
                            f.row().gap(m.space_sm).cross(Align::Center).show(|f| {
                                f.text(&a.profile.display_name)
                                    .weight(weight::SEMIBOLD)
                                    .size(k.headline_size())
                                    .color(k.palette.text)
                                    .max_width((text_width - edit_width).max(1.))
                                    .wrap(true)
                                    .show();
                                if edit {
                                    let title = i.text(AccountEdit);
                                    let (r, ()) = f
                                        .row()
                                        .width(32.)
                                        .height(32.)
                                        .cross(Align::Center)
                                        .align(Align::Center)
                                        .corner_radii(m.control_radius)
                                        .style(k.palette.interaction.subtle_style())
                                        .disabled(k.account_status == Some(AccountWait))
                                        .id_label("edit-name", title)
                                        .tooltip(title)
                                        .show(|f| {
                                            k.glyph(
                                                f,
                                                tessera_design::icons::Glyph::Edit,
                                                16.,
                                                k.palette.text_secondary,
                                            )
                                        });
                                    if r.clicked {
                                        self.name =
                                            Some(TextBuf::new(512, &a.profile.display_name));
                                        out.redraw = true;
                                    }
                                }
                            });
                            let subtitle = match (editing, a.role) {
                                (true, _) => i.text(AccountCrop).to_owned(),
                                (_, Some(role)) => {
                                    format!("{} · {}", i.text(AccountCurrent), i.text(role))
                                }
                                _ => i.text(AccountCurrent).to_owned(),
                            };
                            k.prose(
                                f,
                                &subtitle,
                                k.caption_size(),
                                k.palette.text_secondary,
                                text_width,
                            );
                        });
                        if inline {
                            clicked |= kit::button(f, k, label, false, busy);
                        }
                        portrait.id
                    });
                if !inline && !editing {
                    f.row().show(|f| {
                        clicked |= kit::button(f, k, label, false, busy);
                    });
                }
                if clicked && !busy && !editing {
                    if k.portrait_custom {
                        self.options = !self.options;
                        self.reset = false;
                        out.redraw = true;
                    } else {
                        change = Some(PortraitChange::Choose);
                    }
                }
                node
            });
            if let Some(name) = &mut self.name {
                g.field("name", i.text(AccountName), None, name, None);
                let input = name.as_str();
                let text = input.trim();
                let valid = accounts::valid_name(text) && text != a.profile.display_name;
                let (cancel, save) = actions(
                    g,
                    Cancel,
                    AccountSave,
                    k.account_status == Some(AccountWait) || !valid,
                );
                if save {
                    k.account_request.set(Some(Request::Rename(text.into())));
                }
                if cancel || save {
                    self.name = None;
                    out.redraw = true;
                }
            }
            if let Some((width, height)) = k.portrait_editing {
                let (.., side) = self.crop.square(width, height);
                for (id, title, value, range, available) in [
                    ("zoom", AccountZoom, &mut self.crop.zoom, (1., 3.), true),
                    (
                        "crop-x",
                        AccountHorizontal,
                        &mut self.crop.x,
                        (0., 1.),
                        width > side,
                    ),
                    (
                        "crop-y",
                        AccountVertical,
                        &mut self.crop.y,
                        (0., 1.),
                        height > side,
                    ),
                ] {
                    out.redraw |= g.slider(
                        &SliderSpec {
                            id,
                            title: i.text(title),
                            value_text: &format!("{:.0}%", *value * 100.),
                            range,
                            ends: None,
                            state: ControlState::enabled_if(!busy && available),
                        },
                        value,
                    );
                }
                let (cancel, save) = actions(g, Cancel, AccountUsePhoto, busy);
                if !busy && cancel {
                    change = Some(PortraitChange::Cancel);
                }
                if save {
                    change = Some(PortraitChange::Save);
                }
            } else if self.reset && k.portrait_custom {
                g.note(None, i.text(AccountResetHint));
                let (cancel, reset) = actions(g, Cancel, AccountDefault, busy);
                if cancel || reset {
                    self.reset = false;
                    self.options = false;
                    out.redraw = true;
                }
                if reset {
                    change = Some(PortraitChange::Automatic);
                }
            } else if self.options && k.portrait_custom {
                if action(g, AccountChoose, busy) {
                    change = Some(PortraitChange::Choose);
                }
                if action(g, AccountDefault, busy) {
                    self.reset = true;
                    out.redraw = true;
                }
            }
            if let Some(status) = k.portrait_status {
                g.note(None, i.text(status));
            }
            if matches!(change, Some(PortraitChange::Choose)) {
                self.crop = Crop::default();
            }
            if change.is_some() {
                self.options = false;
            }
            k.panel
                .set(Some((node, Panel::Portrait(change, self.crop))));
        });
    }
}

fn action(g: &mut Group, label: Message, disabled: bool) -> bool {
    g.custom(|f, k| {
        f.row()
            .show_flat(|f| kit::button(f, k, k.i18n.text(label), false, disabled))
    })
}

fn actions(g: &mut Group, secondary: Message, primary: Message, disabled: bool) -> (bool, bool) {
    let width = g.inner_width();
    g.custom(|f, k| {
        let labels = [k.i18n.text(secondary), k.i18n.text(primary)];
        let needed = labels
            .iter()
            .map(|s| k.measure(f, s, k.body_size()) + 2. * metrics().space_md)
            .sum::<f32>()
            + metrics().space_sm;
        let buttons = |f: &mut Frame| {
            (
                kit::button(f, k, labels[0], false, false),
                kit::button(f, k, labels[1], true, disabled),
            )
        };
        if width >= needed {
            f.row().gap(metrics().space_sm).show_flat(buttons)
        } else {
            f.column().gap(metrics().space_sm).show_flat(buttons)
        }
    })
}

fn link(g: &mut Group, label: Message, disabled: bool) -> bool {
    let width = g.inner_width();
    g.custom(|f, k| {
        let text = k.i18n.text(label);
        let (r, ()) = f
            .row()
            .width(width)
            .min_height(metrics().row_min_height - 2. * metrics().row_pad_y)
            .cross(Align::Center)
            .gap(metrics().space_sm)
            .style(k.palette.interaction.subtle_style())
            .corner_radii(metrics().control_radius)
            .id_label("link", text)
            .disabled(disabled)
            .show(|f| {
                f.text(text)
                    .flex(1.)
                    .wrap(true)
                    .size(k.body_size())
                    .color(k.palette.text)
                    .show();
                k.glyph(
                    f,
                    portico_ui::Icon::ChevronRight,
                    16.,
                    k.palette.text_secondary,
                );
            });
        r.clicked && !disabled
    })
}

//! MPRIS now playing. Header and controls share the sheet's height budget.

use super::*;
use mpris::{MediaSnapshot, Request};
use tessera_design::icons::Glyph;
use tessera_mpris::Loop;

fn player_icon(icons: &IconSet, player: &mpris::MediaSnapshot) -> Option<*mut c_void> {
    [&player.desktop_entry, &player.identity, &player.player]
        .into_iter()
        .filter(|key| !key.is_empty())
        .find_map(|key| icons.get(&key.trim_end_matches(".desktop").to_ascii_lowercase()))
        // Chrome can publish only "Chrome" and chrome.instanceNN, while
        // its XDG entry and StartupWMClass are both google-chrome.
        .or_else(|| {
            if player.identity.eq_ignore_ascii_case("chrome")
                || player.player.eq_ignore_ascii_case("chrome")
            {
                icons
                    .get("google-chrome")
                    .or_else(|| icons.get("com.google.chrome"))
            } else {
                None
            }
        })
        .or_else(|| icons.default_icon())
}

impl Dial {
    pub(crate) fn render_bento_media_card(
        &mut self,
        f: &mut Frame,
        width: f32,
        hud: DialColors,
        type_scale: TypeScale,
        i18n: &Localizer,
    ) {
        let snapshot = &self.now_playing;
        let base = themes::hud(&hud);
        let muted = themes::hud_muted(base, &hud);
        let mut hovered = None;
        let text_w = (width - MEDIA_PAD * 2.0 - MEDIA_ART - 12.0).max(1.0);
        let title = if snapshot.title.is_empty() {
            i18n.text(Message::NotPlaying)
        } else {
            &snapshot.title
        };
        let source = if snapshot.artist.is_empty() {
            snapshot.identity.clone()
        } else {
            format!("{} · {}", snapshot.artist, snapshot.identity)
        };
        let title = ellipsize(f, title, type_scale.body, text_w);
        let source = ellipsize(f, &source, type_scale.footnote, text_w);
        let (border, border_width) = hud.tile_border(false);
        f.set_theme(base);
        f.column()
            .with_opts(&LayoutOpts {
                width,
                height: snapshot.height(),
                gap: MEDIA_GAP,
                padding: portico_ui::Insets::all(MEDIA_PAD),
                corner_radii: portico_ui::CornerRadii::uniform(20.0),
                bg: hud.surface_recessed,
                border,
                border_width,
                cross: Align::Stretch,
                ..Default::default()
            })
            .show(|f| {
                f.row()
                    .height(MEDIA_ART)
                    .gap(12.0)
                    .cross(Align::Center)
                    .show(|f| {
                        if let Some(cover) = &self.cover {
                            // SAFETY: the panel owns this upload through the frame.
                            unsafe {
                                f.image_rounded(cover.as_raw().cast(), MEDIA_ART, MEDIA_ART, 10.0)
                            };
                        } else if let Some(icon) = player_icon(&self.icons, snapshot) {
                            // SAFETY: the current app catalog owns this texture until
                            // a new catalog is delivered between frames.
                            unsafe { f.image(icon.cast(), MEDIA_ART, MEDIA_ART) };
                        } else {
                            f.centered(MEDIA_ART, MEDIA_ART, |f| {
                                f.icon(Glyph::Headphones.id(), 28.0)
                            });
                        }
                        f.column().width(text_w).gap(3.0).show(|f| {
                            display_label(f, &title, type_scale.body);
                            f.set_theme(muted);
                            secondary_label(f, &source, type_scale.footnote);
                            f.set_theme(base);
                        });
                    });

                let controls = Controls {
                    snapshot,
                    handle: self.media.as_ref(),
                    width: width - 2. * MEDIA_PAD,
                    hud,
                    i18n,
                    size: type_scale.footnote,
                };
                controls.summary(f);
                let actions = [
                    (
                        "previous",
                        MediaCommand::Previous,
                        Message::MediaPrevious,
                        Glyph::SkipBack,
                        snapshot.can_previous,
                    ),
                    (
                        "play-pause",
                        if snapshot.playing {
                            MediaCommand::Pause
                        } else {
                            MediaCommand::Play
                        },
                        if snapshot.playing {
                            Message::MediaPause
                        } else {
                            Message::MediaPlay
                        },
                        if snapshot.playing {
                            Glyph::Pause
                        } else {
                            Glyph::Play
                        },
                        snapshot.can_play_pause,
                    ),
                    (
                        "next",
                        MediaCommand::Next,
                        Message::MediaNext,
                        Glyph::SkipForward,
                        snapshot.can_next,
                    ),
                ];
                f.row()
                    .height(MEDIA_PLAY)
                    .gap(12.0)
                    .align(Align::Center)
                    .cross(Align::Center)
                    .show(|f| {
                        for (id, command, message, glyph, enabled) in actions {
                            let primary =
                                matches!(command, MediaCommand::Play | MediaCommand::Pause);
                            let size = if primary { MEDIA_PLAY } else { 36.0 };
                            let (bg, fg, hover) = match (enabled, primary) {
                                (false, _) => (Color::TRANSPARENT, hud.text_muted, hud.text_muted),
                                (true, true) => (
                                    hud.accent,
                                    hud.accent_foreground,
                                    hud.hover_ink(hud.accent_foreground, hud.accent),
                                ),
                                (true, false) => (Color::TRANSPARENT, hud.text, hud.accent_text),
                            };
                            f.set_theme(base);
                            let response = inline_action(
                                f,
                                &format!("tessera-hud-media-{id}"),
                                i18n.text(message),
                                LayoutOpts {
                                    width: size,
                                    height: size,
                                    bg,
                                    disabled: !enabled,
                                    corner_radii: portico_ui::CornerRadii::uniform(size * 0.5),
                                    ..Default::default()
                                },
                                fg,
                                hover,
                                |f| {
                                    f.centered(size, size, |f| {
                                        f.icon(glyph.id(), if primary { 22.0 } else { 19.0 })
                                    })
                                },
                            );
                            if enabled && response.hovered {
                                hovered = Some((Tip::Media(message), response.rect));
                            }
                            if enabled
                                && response.clicked
                                && let Some(media) = &self.media
                            {
                                media.request(&snapshot.owner, mpris::Request::Control(command));
                            }
                        }
                    });
                controls.details(f);
            });
        f.set_theme(base);
        if let Some((tip, rect)) = hovered {
            self.hover_tip(tip, rect);
        }
    }
}

const ROW: f32 = 30.;
struct Action {
    label: Message,
    value: String,
    request: Request,
    active: bool,
}

impl Action {
    fn new(label: Message, request: Request) -> Self {
        Self {
            label,
            request,
            active: false,
            value: String::new(),
        }
    }
}

impl MediaSnapshot {
    pub(crate) fn height(&self) -> f32 {
        let mut count = 1 + usize::from(self.position.is_some() && self.length.is_some());
        if self.expanded {
            count += self.options().len().div_ceil(2) + usize::from(self.volume.is_some());
            for page in [&self.tracks, &self.playlists] {
                if !page.items.is_empty() {
                    count += 1 + page.items.len();
                }
            }
        }
        MEDIA_H + count as f32 * (ROW + MEDIA_GAP)
    }

    fn options(&self) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut add = |label, cmd, active, value: String| {
            actions.push(Action {
                label,
                request: Request::Control(cmd),
                active,
                value,
            });
        };
        if self.can_seek {
            add(
                Message::MediaRewind,
                MediaCommand::Seek(-10_000_000),
                false,
                String::new(),
            );
            add(
                Message::MediaForward,
                MediaCommand::Seek(10_000_000),
                false,
                String::new(),
            );
        }
        if self.can_control {
            add(Message::Stop, MediaCommand::Stop, false, String::new());
        }
        if self.can_raise {
            add(
                Message::MediaRaise,
                MediaCommand::Raise,
                false,
                String::new(),
            );
        }
        if let Some(v) = self.fullscreen {
            add(
                Message::MediaFullscreen,
                MediaCommand::Fullscreen(!v),
                v,
                String::new(),
            );
        }
        if let Some(v) = self.shuffle {
            add(
                Message::MediaShuffle,
                MediaCommand::Shuffle(!v),
                v,
                String::new(),
            );
        }
        if let Some(mode) = self.repeat {
            let (label, next) = match mode {
                Loop::Track => (Message::MediaOne, Loop::Playlist),
                Loop::Playlist => (Message::MediaAll, Loop::None),
                _ => (Message::MediaRepeat, Loop::Track),
            };
            add(
                label,
                MediaCommand::Loop(next),
                mode != Loop::None,
                String::new(),
            );
        }
        if let Some((rate, next)) = self.speed {
            add(
                Message::MediaSpeed,
                MediaCommand::Rate(next),
                rate != 1.,
                format!(" {rate:.2}×"),
            );
        }
        actions
    }
}

fn clock(micros: i64) -> String {
    let s = micros.max(0) / 1_000_000;
    format!("{}:{:02}", s / 60, s % 60)
}

struct Controls<'a> {
    snapshot: &'a MediaSnapshot,
    handle: Option<&'a MediaHandle>,
    width: f32,
    hud: DialColors,
    i18n: &'a Localizer,
    size: f32,
}

impl Controls<'_> {
    fn send(&self, request: Request) {
        if let Some(handle) = self.handle {
            handle.request(&self.snapshot.owner, request);
        }
    }

    fn button(&self, f: &mut Frame, key: &str, label: &str, width: f32, active: bool) -> bool {
        let title = ellipsize(f, label, self.size, (width - 8.).max(1.));
        inline_action(
            f,
            &format!("tessera-media-{key}"),
            label,
            LayoutOpts {
                width,
                height: ROW,
                align: Align::Center,
                cross: Align::Center,
                corner_radii: portico_ui::CornerRadii::uniform(9.),
                bg: self.hud.control_track,
                ..Default::default()
            },
            if active {
                self.hud.accent_text
            } else {
                self.hud.text
            },
            self.hud.accent_text,
            |f| secondary_label(f, &title, self.size),
        )
        .clicked
    }

    fn actions(&self, f: &mut Frame, key: &str, actions: Vec<Action>) {
        let mut iter = actions.into_iter().enumerate();
        while iter.len() > 0 {
            let width = if iter.len() == 1 {
                self.width
            } else {
                (self.width - 8.) / 2.
            };
            f.row().height(ROW).gap(8.).show(|f| {
                for (idx, action) in iter.by_ref().take(2) {
                    let label = format!("{}{}", self.i18n.text(action.label), action.value);
                    if self.button(f, &format!("{key}-{idx}"), &label, width, action.active) {
                        self.send(action.request);
                    }
                }
            });
        }
    }

    fn slider(
        &self,
        f: &mut Frame,
        label: Message,
        reading: &str,
        value: f32,
        enabled: bool,
    ) -> Option<f32> {
        let mut change = None;
        f.row().height(ROW).gap(8.).cross(Align::Center).show(|f| {
            let mut v = value;
            if enabled {
                f.size_next((self.width - 116.).max(1.), ROW);
                if f.slider(
                    &format!("{}##media-{label:?}", self.i18n.text(label)),
                    &mut v,
                    0.,
                    1.,
                ) {
                    change = Some(v.clamp(0., 1.));
                }
            }
            secondary_label(f, reading, self.size);
        });
        change
    }

    fn summary(&self, f: &mut Frame) {
        let s = self.snapshot;
        if let (Some(pos), Some(len)) = (s.position, s.length) {
            let track = s.track.clone();
            let enabled = s.can_seek && track.is_some();
            let reading = format!("{} / {}", clock(pos), clock(len));
            if let Some(v) = self.slider(
                f,
                Message::MediaPosition,
                &reading,
                pos as f32 / len as f32,
                enabled,
            ) && let Some(id) = track
            {
                let target = ((v as f64 * len as f64) as i64).min(len - 1);
                self.send(Request::Control(MediaCommand::SetPosition(id, target)));
            }
        }
        let mut actions = vec![Action::new(
            if s.expanded {
                Message::MediaCollapse
            } else {
                Message::MediaDetails
            },
            Request::Expand,
        )];
        if s.multiple {
            let mut cycle = Action::new(
                if s.pinned {
                    Message::MediaCycle
                } else {
                    Message::MediaAuto
                },
                Request::Cycle,
            );
            cycle.active = s.pinned;
            actions.push(cycle);
        }
        self.actions(f, "summary", actions);
    }

    fn details(&self, f: &mut Frame) {
        let s = self.snapshot;
        if !s.expanded {
            return;
        }
        if let Some(volume) = s.volume {
            let reading = format!("{} {:.0}%", self.i18n.text(Message::Volume), volume * 100.);
            if let Some(v) = self.slider(
                f,
                Message::MediaVolume,
                &reading,
                volume.min(1.) as f32,
                true,
            ) {
                self.send(Request::Control(MediaCommand::Volume(v as f64)));
            }
        }
        self.actions(f, "options", s.options());
        for (tracks, page, label) in [
            (true, &s.tracks, Message::MediaTracks),
            (false, &s.playlists, Message::MediaLists),
        ] {
            if page.items.is_empty() {
                continue;
            }
            let end = page.index + page.items.len() as u32;
            f.row().height(ROW).gap(8.).cross(Align::Center).show(|f| {
                let title = format!(
                    "{} {}–{} / {}",
                    self.i18n.text(label),
                    page.index + 1,
                    end,
                    page.total
                );
                secondary_label(f, &title, self.size);
                if page.index != 0 || end < page.total {
                    let next = if end < page.total { end } else { 0 };
                    let name = if next == 0 {
                        Message::MediaRestart
                    } else {
                        Message::MediaMore
                    };
                    if self.button(
                        f,
                        &format!("page-{tracks}"),
                        self.i18n.text(name),
                        90.,
                        false,
                    ) {
                        self.send(if tracks {
                            Request::Tracks(next)
                        } else {
                            Request::Playlists(next)
                        });
                    }
                }
            });
            for (id, name) in &page.items {
                let cmd = if tracks {
                    MediaCommand::GoTo(id.clone())
                } else {
                    MediaCommand::ActivatePlaylist(id.clone())
                };
                if s.can_control {
                    if self.button(
                        f,
                        &format!("{tracks}-{id}"),
                        name,
                        self.width,
                        tracks && s.track.as_ref() == Some(id),
                    ) {
                        self.send(Request::Control(cmd));
                    }
                } else {
                    f.row()
                        .height(ROW)
                        .show(|f| secondary_label(f, name, self.size));
                }
            }
        }
    }
}
#[test]
fn desktop_entry_takes_priority_over_player_name_and_generic_icon() {
    let app = std::ptr::dangling_mut::<u8>().cast();
    let name = std::ptr::dangling_mut::<u16>().cast();
    let fallback = std::ptr::dangling_mut::<u32>().cast();
    let icons = IconSet::from_raw_with_default(
        [("google-chrome".into(), app), ("chrome".into(), name)].into(),
        Some(fallback),
    );
    let mut player = mpris::MediaSnapshot {
        desktop_entry: "Google-Chrome.desktop".into(),
        identity: "Chrome".into(),
        ..Default::default()
    };
    assert_eq!(player_icon(&icons, &player), Some(app));
    player.desktop_entry.clear();
    assert_eq!(player_icon(&icons, &player), Some(name));
    let chrome_only = IconSet::from_raw([("google-chrome".into(), app)].into());
    assert_eq!(player_icon(&chrome_only, &player), Some(app));
    player.identity.clear();
    assert_eq!(player_icon(&icons, &player), Some(fallback));
}

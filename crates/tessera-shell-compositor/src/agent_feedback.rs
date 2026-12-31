//! Trusted visual feedback for input applied by an Agent Interaction Domain.
//!
//! The physical user's XDG cursor remains untouched. This component projects
//! each applied operation onto the human's read-only mirror as a
//! semi-transparent mask plus a text label naming the external operation, so
//! the observer still sees the window content underneath.
//!
//! Pursuant to ADR-0150 and ADR-0152:
//! - The pointer sprite dynamically reflects the `wp_cursor_shape_device_v1`
//!   cursor shape requested on the Agent's seat from the dedicated `tessera-ai`
//!   XDG cursor theme, with centered operation glyphs during active input.
//! - A compact AI tag identifies the action outside the landing area.
//! - Click operations display a lightweight geometric ripple pulse at the click
//!   coordinate.
//! - Keyboard operations display a transient Keycast HUD anchored to the
//!   bottom-right corner of the window mirror, rendering keycap badges for
//!   recent keystrokes with smooth fade-in and fade-out animations.
//! - If the target is not visible, a compact background-operation pill is drawn
//!   at the screen top edge instead.
//!
//! Directed Interaction Domain capture renders client surfaces directly and
//! therefore never includes this layer, preventing an Agent from steering
//! from its own feedback layer.

mod cursor;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use portico_ui::{Align, Color, Frame, Input, LayoutOpts, Rect};
use tessera_assets::cursors;
use tessera_authority::interaction_domain::InteractionDomainSnapshot;
use tessera_authority::interaction_domain::InteractionDomainState;
use tessera_authority::interaction_domain::{HUMAN_INTERACTION_DOMAIN, InteractionDomainId};
use tessera_design::Design;
use tessera_design::materials::{chrome_place, surface_layout};
use tessera_desktop::window::Window;
use tessera_desktop::window::WindowId;
use tessera_desktop::workspace::WorkspaceSnapshot;
use tessera_primitives::Point;
use tessera_primitives::input::ButtonState;

use self::cursor::{Action, AgentCursorSet, render_agent_glyph};
use crate::types::{AgentActivity, AgentInputKind};
use tessera_shell::component::{
    Chrome, ChromeEvents, ChromeUpdate, Localizer, Message, SCREEN_CORNER_INSET, ellipsize,
};

const HOLD_FOR: Duration = Duration::from_secs(4);
const FADE_FOR: Duration = Duration::from_secs(2);
const VISIBLE_FOR: Duration = Duration::from_secs(6);
const CLICK_PULSE_FOR: Duration = Duration::from_millis(450);
const KEYCAST_HOLD_FOR: Duration = Duration::from_millis(1200);
const KEYCAST_FADE_FOR: Duration = Duration::from_millis(400);
const KEYCAST_VISIBLE_FOR: Duration = Duration::from_millis(1600);
const KEYCAST_HEIGHT: f32 = 28.0;
const MAX_KEYCAST_ITEMS: usize = 4;
const LABEL_HEIGHT: f32 = 28.0;
const BACKGROUND_HEIGHT: f32 = 34.0;

/// Where an applied Agent operation is projected for the human observer.
#[derive(Debug, Clone, Copy, PartialEq)]
struct MirrorRegion {
    rect: Rect,
    radius: f32,
}

/// Non-interactive, compositor-owned projection of Agent input activity.
pub struct AgentFeedback {
    interaction_domains: InteractionDomainSnapshot,
    activity: BTreeMap<InteractionDomainId, VisualActivity>,
    design: Design,
    cursor_sets: Option<[AgentCursorSet; 2]>,
    reduced_motion: bool,
    // Keep the last presented footprints through the next scene, including
    // any immediate rebuilds. Shape changes can shrink or move a tag.
    painted: Vec<Rect>,
    previous: Vec<Rect>,
}

#[derive(Debug, Clone)]
struct KeycastEntry {
    label: String,
    at: Instant,
}

#[derive(Debug)]
struct VisualActivity {
    latest: AgentActivity,
    latest_at: Instant,
    pointer_position: Option<Point>,
    cursor_shape: Option<u32>,
    click_pulse: Option<ClickPulse>,
    last_action: Option<(Action, Instant)>,
    keycast: Vec<KeycastEntry>,
    pressed: std::collections::BTreeSet<u32>,
}

#[derive(Debug, Clone, Copy)]
struct ClickPulse {
    position: Point,
    at: Instant,
}

impl VisualActivity {
    fn new(activity: &AgentActivity, now: Instant) -> Self {
        Self {
            latest: activity.clone(),
            latest_at: now,
            pointer_position: None,
            cursor_shape: None,
            click_pulse: None,
            last_action: None,
            keycast: Vec::new(),
            pressed: Default::default(),
        }
    }

    fn apply(&mut self, activity: &AgentActivity, now: Instant) {
        self.latest.clone_from(activity);
        self.latest_at = now;
        self.pointer_position = activity.position.or(self.pointer_position);
        self.cursor_shape = activity.cursor_shape.or(self.cursor_shape);
        if let AgentInputKind::PointerButton { button, state } = activity.kind {
            match state {
                ButtonState::Pressed => {
                    self.pressed.insert(button);
                }
                ButtonState::Released => {
                    self.pressed.remove(&button);
                }
            }
        }
        // A batch may include press, motion and release before a single
        // frame. A release must neither erase that indication nor restart it.
        match activity.kind {
            AgentInputKind::Click { button }
            | AgentInputKind::PointerButton {
                button,
                state: ButtonState::Pressed,
            } => {
                self.click_pulse = self
                    .pointer_position
                    .map(|position| ClickPulse { position, at: now });
                self.last_action = Some((Action::Click(button), now));
            }
            AgentInputKind::PointerButton {
                state: ButtonState::Released,
                ..
            } => {}
            AgentInputKind::PointerMove => {
                self.last_action = (!self.pressed.is_empty()).then_some((Action::Drag, now));
            }
            AgentInputKind::Scroll { dx, dy } => {
                self.last_action = Some((Action::scroll(dx, dy), now));
            }
            AgentInputKind::Keyboard { .. } | AgentInputKind::Key { .. } => {
                self.last_action = Some((Action::Keyboard, now));
            }
        }
        if let AgentInputKind::Keyboard {
            key_name: Some(key),
        }
        | AgentInputKind::Key {
            key_name: key,
            state: ButtonState::Pressed,
        } = &activity.kind
        {
            self.keycast.push(KeycastEntry {
                label: key.clone(),
                at: now,
            });
            if self.keycast.len() > MAX_KEYCAST_ITEMS {
                self.keycast.remove(0);
            }
        }
    }

    fn action(&self, now: Instant) -> Option<Action> {
        let (action, at) = self.last_action?;
        let lifetime = match action {
            Action::Keyboard => KEYCAST_VISIBLE_FOR,
            Action::Drag if !self.pressed.is_empty() => VISIBLE_FOR,
            _ => CLICK_PULSE_FOR,
        };
        (now.saturating_duration_since(at) < lifetime).then_some(action)
    }
}

impl AgentFeedback {
    /// Construct the feedback layer, uploading the pointer sprites through
    /// the composition root's gfx device.
    #[must_use]
    pub fn new(device: &optics_gfx::Device) -> Self {
        Self::with_cursor_sets(Some([
            AgentCursorSet::upload(device, &cursors::AI_LIGHT),
            AgentCursorSet::upload(device, &cursors::AI_DARK),
        ]))
    }

    /// Construct a headless feedback layer without GPU cursor sprites (for
    /// offline tests and standalone previews).
    #[must_use]
    pub fn headless() -> Self {
        Self::with_cursor_sets(None)
    }

    fn with_cursor_sets(cursor_sets: Option<[AgentCursorSet; 2]>) -> Self {
        Self {
            interaction_domains:
                tessera_authority::interaction_domain::InteractionDomainModel::new().snapshot(),
            activity: BTreeMap::new(),
            design: Design::dark(),
            cursor_sets,
            reduced_motion: false,
            painted: Vec::new(),
            previous: Vec::new(),
        }
    }

    /// Record one successfully applied Agent input operation.
    pub fn report_activity(&mut self, activity: &AgentActivity) {
        let now = Instant::now();
        use std::collections::btree_map::Entry;
        let state = match self.activity.entry(activity.interaction_domain) {
            Entry::Occupied(entry) => {
                let state = entry.into_mut();
                if activity.sequence <= state.latest.sequence {
                    return;
                }
                if state.latest.window != activity.window {
                    *state = VisualActivity::new(activity, now);
                }
                state
            }
            Entry::Vacant(entry) => entry.insert(VisualActivity::new(activity, now)),
        };
        state.apply(activity, now);
        if self.reduced_motion {
            state.click_pulse = None;
        }
    }
}

impl Chrome for AgentFeedback {
    fn layer(&self) -> tessera_shell::ChromeLayer {
        tessera_shell::ChromeLayer::AmbientFeedback
    }

    fn prepare_frame(
        &mut self,
        _input: &Input,
        _windows: &[Window],
        _workspaces: &WorkspaceSnapshot,
    ) {
        self.previous.clone_from(&self.painted);
    }

    fn render(
        &mut self,
        f: &mut Frame,
        input: &Input,
        windows: &[Window],
        _workspaces: &WorkspaceSnapshot,
        i18n: &Localizer,
        _out: &mut ChromeEvents,
    ) {
        let now = Instant::now();
        self.painted.clear();
        let live_interaction_domains = self
            .interaction_domains
            .interaction_domains
            .iter()
            .filter(|interaction_domain| {
                interaction_domain.state != InteractionDomainState::Revoked
            })
            .map(|interaction_domain| interaction_domain.id)
            .collect::<std::collections::BTreeSet<_>>();
        self.activity.retain(|interaction_domain, activity| {
            live_interaction_domains.contains(interaction_domain)
                && now.saturating_duration_since(activity.latest_at) < VISIBLE_FOR
                && (*interaction_domain != HUMAN_INTERACTION_DOMAIN
                    || activity.pointer_position.is_some()
                    || activity.action(now).is_some())
        });

        let (display_w, display_h) = input.display_size();
        let display = (display_w.max(1.0), display_h.max(1.0));
        let interaction_domains = &self.interaction_domains;
        let design = &self.design;
        // Contrast polarity follows shell foreground: light on dark chrome,
        // dark on light chrome.
        let cursor_set = self.cursor_sets.as_ref().map(|variants| {
            &variants[usize::from(design.scheme == tessera_desktop::settings::ColorScheme::Light)]
        });
        let mut background = Vec::new();
        for (interaction_domain, activity) in &mut self.activity {
            let interaction_domain_state = interaction_domains
                .interaction_domains
                .iter()
                .find(|candidate| candidate.id == *interaction_domain)
                .map(|candidate| candidate.state)
                .unwrap_or(InteractionDomainState::Revoked);
            let age = now.saturating_duration_since(activity.latest_at);
            let alpha = activity_alpha(age, interaction_domain_state);

            // Clean expired keycast items
            activity
                .keycast
                .retain(|k| now.saturating_duration_since(k.at) < KEYCAST_VISIBLE_FOR);

            if *interaction_domain == HUMAN_INTERACTION_DOMAIN {
                if let Some(pos) = activity.pointer_position {
                    render_agent_glyph(
                        f,
                        *interaction_domain,
                        activity,
                        pos,
                        display,
                        alpha,
                        now,
                        design,
                        cursor_set,
                        i18n,
                        &mut self.painted,
                    );
                } else if let Some(action) = activity.action(now) {
                    // Desktop control may start with keys. Do not fabricate a
                    // landing point or expose the key text in the cursor tag.
                    let rect = cursor::render_tag(
                        f,
                        *interaction_domain,
                        None,
                        Some(action),
                        display,
                        alpha,
                        design,
                        i18n,
                    );
                    self.painted.push(rect);
                }
                continue;
            }
            if let Some(region) = window_mirror_region(windows, activity.latest.window, display) {
                let position = activity
                    .pointer_position
                    .filter(|&pos| region.contains(pos));
                render_pointer_feedback(
                    f,
                    *interaction_domain,
                    activity,
                    region,
                    position,
                    display,
                    interaction_domain_state,
                    alpha,
                    now,
                    i18n,
                    design,
                    cursor_set,
                    &mut self.painted,
                );
            } else {
                background.push((
                    *interaction_domain,
                    &activity.latest,
                    interaction_domain_state,
                    alpha,
                ));
            }
        }

        for (index, (interaction_domain, activity, interaction_domain_state, alpha)) in
            background.into_iter().enumerate()
        {
            let rect = render_background_activity(
                f,
                interaction_domain,
                activity,
                interaction_domain_state,
                alpha,
                display,
                index,
                i18n,
                design,
            );
            self.painted.push(rect);
        }
    }

    fn requires_composition(&self) -> bool {
        // Do not release the retained overlay until render has removed it.
        !self.activity.is_empty() || !self.painted.is_empty()
    }

    fn update(&mut self, update: ChromeUpdate<'_>) {
        match update {
            ChromeUpdate::InteractionDomains(snapshot) => {
                self.interaction_domains = snapshot.clone();
                self.activity.retain(|interaction_domain, _| {
                    snapshot.interaction_domains.iter().any(|candidate| {
                        candidate.id == *interaction_domain
                            && candidate.state != InteractionDomainState::Revoked
                    })
                });
            }
            ChromeUpdate::DesktopControl(false) => {
                self.activity.remove(&HUMAN_INTERACTION_DOMAIN);
            }
            ChromeUpdate::Appearance(design) => self.design = *design,
            ChromeUpdate::ReducedMotion(reduced) => {
                self.reduced_motion = reduced;
                if reduced {
                    for state in self.activity.values_mut() {
                        state.click_pulse = None;
                    }
                }
            }
            _ => {}
        }
    }

    fn anim_pending(&self) -> bool {
        self.requires_composition()
    }

    fn damage_pending(&self) -> bool {
        self.painted.is_empty() && !self.previous.is_empty()
    }

    fn painted_regions(&self, _windows: &[Window], _display: (f32, f32)) -> Option<Vec<Rect>> {
        Some(self.painted.clone())
    }

    fn damage_regions(&self, _windows: &[Window], _display: (f32, f32)) -> Option<Vec<Rect>> {
        let mut regions = self.painted.clone();
        regions.extend(
            self.previous
                .iter()
                .filter(|rect| !self.painted.contains(rect)),
        );
        Some(regions)
    }
}

fn window_mirror_region(
    windows: &[Window],
    window: WindowId,
    display: (f32, f32),
) -> Option<MirrorRegion> {
    let window = windows
        .iter()
        .find(|candidate| candidate.id == window && candidate.read_only && !candidate.minimized)?;
    let left = (window.position.x as f32).max(0.0);
    let top = (window.position.y as f32).max(0.0);
    let right = (window.position.x as f32 + window.size.w as f32).min(display.0);
    let bottom = (window.position.y as f32 + window.size.h as f32).min(display.1);
    (right > left && bottom > top).then_some(MirrorRegion {
        rect: Rect {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
        },
        radius: if window.state.fullscreen { 0.0 } else { 7.0 },
    })
}

impl MirrorRegion {
    // The mask and pointer share the same visible, half-open rectangle.
    fn contains(self, position: Point) -> bool {
        let x = position.x as f32;
        let y = position.y as f32;
        x >= self.rect.x
            && x < self.rect.x + self.rect.w
            && y >= self.rect.y
            && y < self.rect.y + self.rect.h
    }
}

fn render_pointer_feedback(
    f: &mut Frame,
    interaction_domain: InteractionDomainId,
    activity: &VisualActivity,
    region: MirrorRegion,
    position: Option<Point>,
    display: (f32, f32),
    interaction_domain_state: InteractionDomainState,
    alpha: u8,
    now: Instant,
    i18n: &Localizer,
    design: &Design,
    cursor_set: Option<&AgentCursorSet>,
    painted: &mut Vec<Rect>,
) {
    let MirrorRegion { rect, radius } = region;
    painted.push(rect);
    render_shape(
        f,
        &format!("tessera-agent-mask-{}", interaction_domain.0),
        rect,
        design
            .colors
            .modal_scrim
            .with_alpha(scaled_alpha(alpha, 6, 17)),
        design
            .colors
            .application_border
            .with_alpha(scaled_alpha(alpha, 2, 3)),
        1.0,
        radius,
    );

    // Render Keycast HUD at the bottom-right of the operated window
    if !activity.keycast.is_empty() {
        render_keycast_hud(
            f,
            interaction_domain,
            rect,
            &activity.keycast,
            now,
            alpha,
            design,
            painted,
        );
    }

    let label = activity_label(
        &activity.latest,
        interaction_domain_state,
        i18n,
        position.is_some(),
    );
    let measured = f.measure_text(&label, design.typography.footnote).width;
    let width = (measured + 20.0)
        .clamp(128.0, 290.0)
        .min((display.0 - 16.0).max(1.0));
    let label_rect = window_label_rect(rect, width, display);
    painted.push(label_rect);
    let label = ellipsize(
        f,
        &label,
        design.typography.footnote,
        (label_rect.w - 14.0).max(0.0),
    );
    f.place(
        &format!("tessera-agent-label-{}", interaction_domain.0),
        &chrome_place(
            label_rect,
            LayoutOpts {
                bg: design
                    .colors
                    .application_surface
                    .with_alpha(scaled_alpha(alpha, 9, 10)),
                border: design
                    .colors
                    .application_border
                    .with_alpha(scaled_alpha(alpha, 3, 4)),
                border_width: 1.0,
                corner_radii: portico_ui::CornerRadii::uniform(LABEL_HEIGHT * 0.5),
                ..surface_layout()
            },
        ),
        |f| {
            f.centered(label_rect.w, label_rect.h, |f| {
                f.label_with(
                    &label,
                    &portico_ui::LabelOpts {
                        size: design.typography.footnote,
                        ..Default::default()
                    },
                )
            });
        },
    );
    // Paint over the scrim. The domain label belongs to the mirror,
    // while only the compact action tag follows the cursor.
    if let Some(pos) = position {
        render_agent_glyph(
            f,
            interaction_domain,
            activity,
            pos,
            display,
            alpha,
            now,
            design,
            cursor_set,
            i18n,
            painted,
        );
    }
}

fn render_keycast_hud(
    f: &mut Frame,
    interaction_domain: InteractionDomainId,
    window_rect: Rect,
    keycast: &[KeycastEntry],
    now: Instant,
    alpha: u8,
    design: &Design,
    painted: &mut Vec<Rect>,
) {
    let mut badge_widths = Vec::with_capacity(keycast.len());
    let mut total_width = 0.0;
    for key in keycast {
        let measured = f.measure_text(&key.label, design.typography.footnote).width;
        let w = (measured + 18.0).max(28.0);
        badge_widths.push(w);
        total_width += w;
    }
    let gap = 6.0;
    total_width += gap * (keycast.len().saturating_sub(1) as f32);

    let max_start_x = window_rect.x + window_rect.w - 16.0 - total_width;
    let mut cur_x = max_start_x.max(window_rect.x + 8.0);
    let y = (window_rect.y + window_rect.h - 16.0 - KEYCAST_HEIGHT).max(window_rect.y + 8.0);

    for (index, (key, &width)) in keycast.iter().zip(&badge_widths).enumerate() {
        let age = now.saturating_duration_since(key.at);
        let key_alpha = if age <= KEYCAST_HOLD_FOR {
            alpha
        } else {
            let fade =
                age.saturating_sub(KEYCAST_HOLD_FOR).as_secs_f32() / KEYCAST_FADE_FOR.as_secs_f32();
            ((alpha as f32) * (1.0 - tessera_shell::widgets::motion::smoothstep(fade))).round()
                as u8
        };

        let badge_rect = Rect {
            x: cur_x,
            y,
            w: width,
            h: KEYCAST_HEIGHT,
        };
        painted.push(badge_rect);
        cur_x += width + gap;

        f.place(
            &format!("tessera-agent-keycast-{}-{index}", interaction_domain.0),
            &chrome_place(
                badge_rect,
                LayoutOpts {
                    bg: design
                        .colors
                        .application_surface
                        .with_alpha(scaled_alpha(key_alpha, 9, 10)),
                    border: design
                        .colors
                        .application_border
                        .with_alpha(scaled_alpha(key_alpha, 4, 5)),
                    border_width: 1.0,
                    corner_radii: portico_ui::CornerRadii::uniform(6.0),
                    ..surface_layout()
                },
            ),
            |f| {
                f.centered(badge_rect.w, badge_rect.h, |f| {
                    f.label_with(
                        &key.label,
                        &portico_ui::LabelOpts {
                            size: design.typography.footnote,
                            ..Default::default()
                        },
                    )
                });
            },
        );
    }
}

fn render_click_ripple(
    f: &mut Frame,
    interaction_domain: InteractionDomainId,
    position: Point,
    pulse_at: Instant,
    now: Instant,
    alpha: u8,
    design: &Design,
) {
    let elapsed = now.saturating_duration_since(pulse_at).as_secs_f32();
    let total = CLICK_PULSE_FOR.as_secs_f32();
    let t = (elapsed / total).clamp(0.0, 1.0);
    let radius = 6.0 + 16.0 * tessera_shell::widgets::motion::ease_out_cubic(t);
    let ripple_alpha = ((1.0 - tessera_shell::widgets::motion::smoothstep(t))
        * (alpha as f32 / 255.0)
        * 200.0) as u8;
    let rect = Rect {
        x: position.x as f32 - radius,
        y: position.y as f32 - radius,
        w: radius * 2.0,
        h: radius * 2.0,
    };
    render_shape(
        f,
        &format!("tessera-agent-click-ripple-{}", interaction_domain.0),
        rect,
        Color::TRANSPARENT,
        design.colors.agent_cursor.with_alpha(ripple_alpha),
        1.5,
        radius,
    );
}

fn render_background_activity(
    f: &mut Frame,
    interaction_domain: InteractionDomainId,
    activity: &AgentActivity,
    interaction_domain_state: InteractionDomainState,
    alpha: u8,
    display: (f32, f32),
    index: usize,
    i18n: &Localizer,
    design: &Design,
) -> Rect {
    let label = activity_label(activity, interaction_domain_state, i18n, false);
    let measured = f.measure_text(&label, design.typography.footnote).width;
    let width = (measured + 28.0)
        .clamp(190.0, 360.0)
        .min((display.0 - 16.0).max(1.0));
    let rect = Rect {
        x: ((display.0 - width) * 0.5).max(8.0),
        y: SCREEN_CORNER_INSET + index as f32 * (BACKGROUND_HEIGHT + 7.0),
        w: width,
        h: BACKGROUND_HEIGHT,
    };
    let label = ellipsize(
        f,
        &label,
        design.typography.footnote,
        (rect.w - 31.0).max(0.0),
    );
    let border = design
        .colors
        .application_border
        .with_alpha(scaled_alpha(alpha, 1, 2));
    f.place(
        &format!("tessera-agent-background-{}", interaction_domain.0),
        &chrome_place(
            rect,
            LayoutOpts {
                bg: design
                    .colors
                    .application_surface
                    .with_alpha(scaled_alpha(alpha, 9, 10)),
                border,
                border_width: 1.0,
                corner_radii: portico_ui::CornerRadii::uniform(BACKGROUND_HEIGHT * 0.5),
                ..surface_layout()
            },
        ),
        |f| {
            f.row()
                .with_opts(&LayoutOpts {
                    width: rect.w,
                    height: rect.h,
                    gap: 8.0,
                    padding: portico_ui::Insets::all(8.0),
                    cross: Align::Center,
                    ..Default::default()
                })
                .show(|f| {
                    f.column()
                        .with_opts(&LayoutOpts {
                            width: 7.0,
                            height: 7.0,
                            bg: design.colors.menu_text_heading.with_alpha(alpha),
                            corner_radii: portico_ui::CornerRadii::uniform(3.5),
                            ..Default::default()
                        })
                        .show(|_| {});
                    f.label_with(
                        &label,
                        &portico_ui::LabelOpts {
                            size: design.typography.footnote,
                            ..Default::default()
                        },
                    );
                });
        },
    );
    rect
}

fn activity_label(
    activity: &AgentActivity,
    state: InteractionDomainState,
    i18n: &Localizer,
    pointer_visible: bool,
) -> String {
    let interaction_domain = &activity.interaction_domain_label;
    let operation = operation_label(&activity.kind, i18n);
    let state_suffix = if state == InteractionDomainState::Paused {
        format!(" · {}", i18n.text(Message::InteractionDomainPaused))
    } else {
        String::new()
    };
    if pointer_visible {
        format!(
            "{} · {interaction_domain} · {operation}{state_suffix}",
            i18n.text(Message::AgentBadge)
        )
    } else {
        format!(
            "{interaction_domain} · {} · {operation}{state_suffix}",
            i18n.text(Message::AgentOperating)
        )
    }
}

fn operation_label(kind: &AgentInputKind, i18n: &Localizer) -> String {
    match kind {
        AgentInputKind::PointerMove => i18n.text(Message::AgentPointerMove).to_owned(),
        AgentInputKind::Click { button } | AgentInputKind::PointerButton { button, .. } => {
            i18n.text(Action::Click(*button).label()).to_owned()
        }
        AgentInputKind::Scroll { dx, dy } => i18n.text(Action::scroll(*dx, *dy).label()).to_owned(),
        AgentInputKind::Keyboard {
            key_name: Some(key),
        } => format!("{}: {key}", i18n.text(Message::AgentKeyboard)),
        AgentInputKind::Keyboard { key_name: None } => i18n.text(Message::AgentKeyboard).to_owned(),
        AgentInputKind::Key { key_name, .. } => {
            format!("{}: {key_name}", i18n.text(Message::AgentKeyboard))
        }
    }
}

fn activity_alpha(age: Duration, state: InteractionDomainState) -> u8 {
    let state_alpha = if state == InteractionDomainState::Paused {
        150.0
    } else {
        255.0
    };
    if age <= HOLD_FOR {
        return state_alpha as u8;
    }
    let fade = age.saturating_sub(HOLD_FOR).as_secs_f32() / FADE_FOR.as_secs_f32();
    (state_alpha * (1.0 - tessera_shell::widgets::motion::smoothstep(fade))).round() as u8
}

fn scaled_alpha(alpha: u8, numerator: u16, denominator: u16) -> u8 {
    let scaled = u16::from(alpha).saturating_mul(numerator) / denominator.max(1);
    u8::try_from(scaled.min(255)).unwrap_or(255)
}

fn centered_rect(position: Point, diameter: f32) -> Rect {
    Rect {
        x: position.x as f32 - diameter * 0.5,
        y: position.y as f32 - diameter * 0.5,
        w: diameter,
        h: diameter,
    }
}

fn window_label_rect(window: Rect, width: f32, display: (f32, f32)) -> Rect {
    let w = width.min((display.0 - 16.0).max(1.0));
    Rect {
        x: (window.x + (window.w - w) * 0.5).clamp(0.0, (display.0 - w).max(0.0)),
        y: (window.y + 12.0)
            .max(SCREEN_CORNER_INSET)
            .min((display.1 - LABEL_HEIGHT).max(0.0)),
        w,
        h: LABEL_HEIGHT,
    }
}

fn render_shape(
    f: &mut Frame,
    id: &str,
    rect: Rect,
    background: Color,
    border: Color,
    border_width: f32,
    radius: f32,
) {
    f.place(
        id,
        &chrome_place(
            rect,
            LayoutOpts {
                bg: background,
                border,
                border_width,
                corner_radii: portico_ui::CornerRadii::uniform(radius),
                ..surface_layout()
            },
        ),
        |f| {
            f.column()
                .with_opts(&LayoutOpts {
                    width: rect.w,
                    height: rect.h,
                    ..Default::default()
                })
                .show(|_| {});
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activity(
        sequence: u64,
        kind: AgentInputKind,
        position: Option<Point>,
        cursor_shape: Option<u32>,
    ) -> AgentActivity {
        AgentActivity {
            sequence,
            interaction_domain: InteractionDomainId(7),
            interaction_domain_label: "Fuji".into(),
            window: WindowId(42),
            position,
            kind,
            cursor_shape,
        }
    }

    #[test]
    fn action_sprites_expire_and_restore_application_shape() {
        let now = Instant::now();
        for (kind, action) in [
            (
                AgentInputKind::Click { button: 0x110 },
                Action::Click(0x110),
            ),
            (
                AgentInputKind::Click { button: 0x111 },
                Action::Click(0x111),
            ),
            (
                AgentInputKind::Click { button: 0x112 },
                Action::Click(0x112),
            ),
            (AgentInputKind::Scroll { dx: 1., dy: -2. }, Action::Up),
            (AgentInputKind::Scroll { dx: 1., dy: 1. }, Action::Down),
            (AgentInputKind::Scroll { dx: -2., dy: 1. }, Action::Left),
            (AgentInputKind::Scroll { dx: 2., dy: 1. }, Action::Right),
        ] {
            let event = activity(1, kind, Some(Point { x: 10, y: 20 }), Some(9));
            let mut visual = VisualActivity::new(&event, now);
            visual.apply(&event, now);
            assert_eq!(visual.action(now), Some(action));
            assert_eq!(visual.action(now + CLICK_PULSE_FOR), None);
            assert_eq!(visual.cursor_shape, Some(9));
        }
    }

    #[test]
    fn drag_and_pointer_state_are_window_scoped() {
        let mut feedback = AgentFeedback::headless();
        let pos = Some(Point { x: 10, y: 20 });
        let button = |state| AgentInputKind::PointerButton {
            button: 0x110,
            state,
        };
        let id = InteractionDomainId(7);
        feedback.report_activity(&activity(1, button(ButtonState::Pressed), pos, Some(4)));
        feedback.report_activity(&activity(2, AgentInputKind::PointerMove, pos, None));
        assert_eq!(
            feedback.activity[&id].action(Instant::now()),
            Some(Action::Drag)
        );
        feedback.report_activity(&activity(3, button(ButtonState::Released), None, None));
        feedback.report_activity(&activity(4, AgentInputKind::PointerMove, pos, None));
        assert_eq!(feedback.activity[&id].action(Instant::now()), None);
        let mut key = activity(5, AgentInputKind::Keyboard { key_name: None }, None, None);
        key.window = WindowId(99);
        feedback.report_activity(&key);
        let visual = &feedback.activity[&id];
        assert_eq!(visual.action(visual.latest_at), Some(Action::Keyboard));
        assert!(visual.pointer_position.is_none() && visual.click_pulse.is_none());
        assert!(visual.cursor_shape.is_none());
    }

    #[test]
    fn a_batched_release_preserves_the_action_without_extending_it() {
        let now = Instant::now();
        let press = |state| {
            activity(
                1,
                AgentInputKind::PointerButton {
                    button: 0x111,
                    state,
                },
                Some(Point { x: 40, y: 60 }),
                Some(4),
            )
        };
        let down = press(ButtonState::Pressed);
        let up = press(ButtonState::Released);
        let mut visual = VisualActivity::new(&down, now);
        visual.apply(&down, now);
        visual.apply(&up, now + Duration::from_millis(20));
        assert_eq!(
            visual.action(now + Duration::from_millis(21)),
            Some(Action::Click(0x111))
        );
        assert_eq!(visual.action(now + CLICK_PULSE_FOR), None);
        visual.apply(&down, now);
        visual.apply(
            &activity(
                2,
                AgentInputKind::PointerMove,
                Some(Point { x: 90, y: 60 }),
                None,
            ),
            now,
        );
        visual.apply(&up, now);
        assert_eq!(visual.action(now), Some(Action::Drag));
    }

    #[test]
    fn reduced_motion_keeps_action_labels_without_click_motion() {
        let mut feedback = AgentFeedback::headless();
        let mut event = activity(
            1,
            AgentInputKind::Click { button: 0x110 },
            Some(Point { x: 35, y: 17 }),
            Some(4),
        );
        feedback.report_activity(&event);
        feedback.update(ChromeUpdate::ReducedMotion(true));
        assert!(
            feedback.activity[&event.interaction_domain]
                .click_pulse
                .is_none()
        );
        event.sequence += 1;
        feedback.report_activity(&event);
        let visual = &feedback.activity[&event.interaction_domain];
        assert!(visual.click_pulse.is_none());
        assert_eq!(visual.action(visual.latest_at), Some(Action::Click(0x110)));
        assert_eq!(visual.action(visual.latest_at + CLICK_PULSE_FOR), None);
        feedback.update(ChromeUpdate::ReducedMotion(false));
        event.sequence += 1;
        feedback.report_activity(&event);
        assert!(
            feedback.activity[&event.interaction_domain]
                .click_pulse
                .is_some()
        );
    }

    #[test]
    fn retiring_a_tag_repairs_its_previous_footprint() {
        let display = (400., 300.);
        let input = Input::new(display, 0.);
        let mut host = tessera_shell::Shell::headless().unwrap();
        host.add(Box::new(AgentFeedback::headless()));
        host.set_reduced_motion(true);
        let mut click = activity(
            1,
            AgentInputKind::Click { button: 0x110 },
            Some(Point { x: 393, y: 294 }),
            Some(1),
        );
        click.interaction_domain = HUMAN_INTERACTION_DOMAIN;
        host.with_component_mut::<AgentFeedback, _>(|feedback| feedback.report_activity(&click));
        host.prepare_frame(&input);
        let first = host.component::<AgentFeedback>().unwrap().painted.clone();
        assert_eq!(first.len(), 2); // centered glyph and its tag
        let tag = first[1];
        assert!(tag.x + tag.w < 393. && tag.y + tag.h < 294.);
        host.activate_scene().unwrap();

        // A click times out while the pointer is stationary.
        host.with_component_mut::<AgentFeedback, _>(|feedback| {
            let state = feedback
                .activity
                .get_mut(&HUMAN_INTERACTION_DOMAIN)
                .unwrap();
            state.last_action = Some((Action::Click(0x110), Instant::now() - CLICK_PULSE_FOR));
        });
        host.prepare_frame(&input);
        let fb = host.component::<AgentFeedback>().unwrap();
        assert!(fb.painted[1].w < tag.w);
        assert!(fb.damage_regions(&[], display).unwrap().contains(&tag));
        let last = fb.painted.clone();
        host.activate_scene().unwrap();

        host.set_desktop_control(false);
        host.prepare_frame(&input);
        let fb = host.component::<AgentFeedback>().unwrap();
        assert!(!fb.requires_composition() && fb.painted.is_empty());
        assert_eq!(fb.damage_regions(&[], display), Some(last));
        host.activate_scene().unwrap();
        host.prepare_frame(&input);
        assert!(!host.damage_pending() && !host.anim_pending());
    }

    #[test]
    fn keyboard_activity_manifests_key_label() {
        let mut feedback = AgentFeedback::headless();
        feedback.report_activity(&activity(
            1,
            AgentInputKind::PointerMove,
            Some(Point { x: 120, y: 80 }),
            Some(1),
        ));
        feedback.report_activity(&activity(
            2,
            AgentInputKind::Keyboard {
                key_name: Some("↵ Enter".into()),
            },
            None,
            None,
        ));

        let visual = feedback
            .activity
            .get(&InteractionDomainId(7))
            .expect("activity");
        assert_eq!(visual.pointer_position, Some(Point { x: 120, y: 80 }));
        assert_eq!(visual.cursor_shape, Some(1));
        assert_eq!(
            visual.latest.kind,
            AgentInputKind::Keyboard {
                key_name: Some("↵ Enter".into())
            }
        );
        assert_eq!(visual.keycast.len(), 1);
        assert_eq!(visual.keycast[0].label, "↵ Enter");
        assert_eq!(
            operation_label(&visual.latest.kind, &Localizer::new("en-US")),
            "Keyboard: ↵ Enter"
        );
    }

    #[test]
    fn stale_activity_cannot_rewind_visual_state() {
        let mut feedback = AgentFeedback::headless();
        feedback.report_activity(&activity(
            2,
            AgentInputKind::Keyboard {
                key_name: Some("Esc".into()),
            },
            None,
            None,
        ));
        feedback.report_activity(&activity(
            1,
            AgentInputKind::Click { button: 0x110 },
            Some(Point { x: 1, y: 2 }),
            Some(4),
        ));
        let visual = feedback
            .activity
            .get(&InteractionDomainId(7))
            .expect("activity");
        assert_eq!(visual.latest.sequence, 2);
        assert_eq!(visual.pointer_position, None);
    }

    #[test]
    fn region_projects_only_inside_a_read_only_human_mirror() {
        let mut window = Window::new(WindowId(42));
        window.position = Point { x: 20, y: 30 };
        window.size = tessera_primitives::Size { w: 100, h: 80 };
        let region =
            |w: &Window| window_mirror_region(std::slice::from_ref(w), WindowId(42), (200., 90.));
        assert!(region(&window).is_none());
        window.read_only = true;
        let visible = region(&window).unwrap();
        assert!(visible.contains(Point { x: 20, y: 30 }));
        assert!(visible.contains(Point { x: 119, y: 89 }));
        assert!(!visible.contains(Point { x: 120, y: 35 }));
        assert!(!visible.contains(Point { x: 25, y: 90 }));
        window.minimized = true;
        assert!(region(&window).is_none());
        window.minimized = false;
        window.position.x = -100;
        assert!(region(&window).is_none());
    }

    #[test]
    fn click_pulse_is_recorded() {
        let position = Point { x: 50, y: 50 };
        let act = activity(
            1,
            AgentInputKind::Click { button: 0x110 },
            Some(position),
            Some(1),
        );
        let mut feedback = AgentFeedback::headless();
        feedback.report_activity(&act);
        let visual = feedback.activity.get(&InteractionDomainId(7)).unwrap();
        assert!(visual.click_pulse.is_some());
        assert_eq!(visual.click_pulse.unwrap().position, position);
    }

    #[test]
    fn cursor_shape_updates_dynamically() {
        let mut feedback = AgentFeedback::headless();
        feedback.report_activity(&activity(
            1,
            AgentInputKind::PointerMove,
            Some(Point { x: 10, y: 10 }),
            Some(1),
        ));
        assert_eq!(
            feedback
                .activity
                .get(&InteractionDomainId(7))
                .unwrap()
                .cursor_shape,
            Some(1)
        );
        feedback.report_activity(&activity(
            2,
            AgentInputKind::PointerMove,
            Some(Point { x: 20, y: 20 }),
            Some(9), // text / ibeam
        ));
        assert_eq!(
            feedback
                .activity
                .get(&InteractionDomainId(7))
                .unwrap()
                .cursor_shape,
            Some(9)
        );
    }

    #[test]
    fn keycast_hud_accumulates_and_bounds_items() {
        let mut feedback = AgentFeedback::headless();
        for i in 1..=6 {
            feedback.report_activity(&activity(
                i,
                AgentInputKind::Keyboard {
                    key_name: Some(format!("Key{i}")),
                },
                None,
                None,
            ));
        }
        let visual = feedback.activity.get(&InteractionDomainId(7)).unwrap();
        assert_eq!(visual.keycast.len(), MAX_KEYCAST_ITEMS);
        assert_eq!(visual.keycast.last().unwrap().label, "Key6");
    }

    #[test]
    fn pointer_button_and_key_states_manifest_in_feedback() {
        let mut feedback = AgentFeedback::headless();
        // Drag press down
        feedback.report_activity(&activity(
            1,
            AgentInputKind::PointerButton {
                button: 0x110,
                state: tessera_primitives::input::ButtonState::Pressed,
            },
            Some(Point { x: 40, y: 50 }),
            Some(1),
        ));
        let visual = feedback.activity.get(&InteractionDomainId(7)).unwrap();
        assert!(visual.click_pulse.is_some());
        assert_eq!(visual.click_pulse.unwrap().position, Point { x: 40, y: 50 });

        // Key down
        feedback.report_activity(&activity(
            2,
            AgentInputKind::Key {
                key_name: "Ctrl".into(),
                state: tessera_primitives::input::ButtonState::Pressed,
            },
            None,
            None,
        ));
        let visual = feedback.activity.get(&InteractionDomainId(7)).unwrap();
        assert_eq!(visual.keycast.last().unwrap().label, "Ctrl");
    }

    #[test]
    fn labels_are_localized_and_unicode_safe() {
        let zh = Localizer::new("zh-CN");
        assert_eq!(
            operation_label(
                &AgentInputKind::Keyboard {
                    key_name: Some("↵ 回车".into())
                },
                &zh
            ),
            "键盘输入: ↵ 回车"
        );
        assert_eq!(
            operation_label(&AgentInputKind::Click { button: 0x111 }, &zh),
            "右键点击"
        );
        assert_eq!(
            tessera_shell::component::truncate("智能体正在操作", 5),
            "智能体正…"
        );
    }
}

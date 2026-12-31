//! Compositor-only Polkit conversation. Credentials never enter the public
//! SecretPrompt result, renderer text, accessibility labels, or clipboard.

use super::*;
use tessera_design::icons::Glyph;
use tessera_i18n::Message;
#[cfg(test)]
use tessera_primitives::input::Mods;
use zeroize::Zeroizing;

/// Display text supplied by the private agent transport, in authority order.
pub struct AuthPromptParams {
    pub action_id: String,
    pub message: String,
    pub identities: Vec<String>,
}

/// An inbound update for the current system authentication conversation.
pub enum AuthUpdate {
    Prompt(String),
    Info(String),
    Failed,
}

/// A single-use outbound event. Deliberately neither Clone nor Debug.
pub enum AuthEvent {
    Select(usize),
    Response(Zeroizing<String>),
    Cancel,
}

const RESPONSE_LIMIT: usize = 1024;
const LINE_H: f32 = 20.0;

enum Phase {
    Review {
        focused: bool,
    },
    Waiting,
    Failed,
    Question {
        prompt: String,
        answer: Zeroizing<String>,
    },
}

pub(super) struct Auth {
    params: AuthPromptParams,
    selected: usize,
    phase: Phase,
    info: Option<String>,
    page: usize,
    pages: usize,
    // Cache wrapping across keystrokes. Reset when prompt text or output changes.
    lines: Vec<String>,
    presented: Option<(f32, f32, Reserved, Localizer, f32)>,
    pub(super) edges: crate::consent::PrimaryEdges,
    pressed_accept: bool,
}

impl Auth {
    pub(super) fn new(params: AuthPromptParams) -> Self {
        Self {
            params,
            selected: 0,
            phase: Phase::Review { focused: false },
            info: None,
            page: 0,
            pages: 1,
            lines: Vec::new(),
            presented: None,
            edges: Default::default(),
            pressed_accept: false,
        }
    }

    fn reset_presentation(&mut self) {
        self.page = 0;
        self.edges = Default::default();
        self.pressed_accept = false;
        self.presented = None;
    }

    pub(super) fn update(&mut self, update: AuthUpdate) {
        if matches!(self.phase, Phase::Failed) {
            return;
        }
        match update {
            AuthUpdate::Info(info) => self.info = Some(info),
            AuthUpdate::Prompt(prompt) if matches!(self.phase, Phase::Waiting) => {
                self.phase = Phase::Question {
                    prompt,
                    // Never reallocate while typing: even a superseded password
                    // must remain inside the buffer zeroized on drop.
                    answer: Zeroizing::new(String::with_capacity(RESPONSE_LIMIT)),
                };
            }
            // Never collect credentials before review or interrupt a question.
            AuthUpdate::Prompt(_) | AuthUpdate::Failed => {
                self.phase = Phase::Failed;
                self.info = None;
            }
        }
        self.reset_presentation();
    }

    pub(super) fn failed(&self) -> bool {
        matches!(self.phase, Phase::Failed)
    }

    fn accept(&mut self) -> Option<AuthEvent> {
        self.presented?;
        let event = match &mut self.phase {
            Phase::Review { .. } => AuthEvent::Select(self.selected),
            Phase::Question { answer, .. } => AuthEvent::Response(std::mem::take(answer)),
            Phase::Waiting | Phase::Failed => return None,
        };
        self.phase = Phase::Waiting;
        self.info = None;
        self.reset_presentation();
        Some(event)
    }

    fn step_identity(&mut self, next: bool) {
        let count = self.params.identities.len();
        if let Phase::Review { focused } = &mut self.phase
            && count > 1
        {
            *focused = false;
            self.selected = (self.selected + if next { 1 } else { count - 1 }) % count;
            self.reset_presentation();
        }
    }

    fn step_page(&mut self, next: bool) {
        self.page = if next {
            (self.page + 1).min(self.pages - 1)
        } else {
            self.page.saturating_sub(1)
        };
        self.pressed_accept = false;
    }

    pub(super) fn key(&mut self, key: &KeyChar) -> Option<AuthEvent> {
        let action = crate::consent::action(key, self.presented.is_some());
        if action == KeyAction::Escape {
            return Some(AuthEvent::Cancel);
        }
        self.presented?;
        match (&mut self.phase, action) {
            (Phase::Review { focused }, KeyAction::Tab) => *focused = !*focused,
            (Phase::Review { focused: true } | Phase::Question { .. }, KeyAction::Enter) => {
                return self.accept();
            }
            (Phase::Question { answer, .. }, KeyAction::Char(c)) if !c.is_control() => {
                if answer.len() + c.len_utf8() > RESPONSE_LIMIT {
                    // Never submit a silently truncated credential.
                    return Some(AuthEvent::Cancel);
                }
                answer.push(c);
            }
            (Phase::Question { answer, .. }, KeyAction::Backspace) => {
                answer.pop();
            }
            (_, KeyAction::Left | KeyAction::Right) => {
                self.step_identity(action == KeyAction::Right)
            }
            (_, KeyAction::Up | KeyAction::Down) => self.step_page(action == KeyAction::Down),
            _ => {}
        }
        None
    }

    fn layout_lines(
        &self,
        frame: &Frame,
        size: f32,
        width: f32,
        i18n: &Localizer,
        identity: &str,
    ) -> Vec<String> {
        let mut rows = Vec::new();
        let mut add = |text: &str| {
            wrap(
                text,
                |line| frame.measure_text(line, size).width <= width,
                &mut rows,
            );
        };
        if let Phase::Question { prompt, .. } = &self.phase {
            add(prompt);
        }
        if let Some(info) = &self.info {
            add(info);
        }
        add(&self.params.message);
        if !identity.is_empty() {
            add(identity);
        }
        add(&format!(
            "{} · {}",
            i18n.text(Message::AuthAction),
            self.params.action_id
        ));
        rows
    }

    pub(super) fn render(
        &mut self,
        frame: &mut Frame,
        input: &Input,
        reserved: Reserved,
        design: &Design,
        i18n: &Localizer,
    ) -> Option<AuthEvent> {
        let (width, height) = input.display_size();
        let w = width - (reserved.left + reserved.right) as f32;
        let h = height - (reserved.top + reserved.bottom) as f32;
        // Never offer confirmation where the controls cannot fit.
        if w < 352.0 || h < 208.0 {
            return Some(AuthEvent::Cancel);
        }
        let old = frame.theme();
        frame.set_theme(themes::application(design));
        let inner = (w - 48.0).min(460.0);
        let selectors =
            matches!(self.phase, Phase::Review { .. }) && self.params.identities.len() > 1;
        let identity = format!(
            "{} · {}",
            i18n.text(Message::AuthAccount),
            self.params.identities[self.selected]
        );
        let account_width = if selectors { inner - 76.0 } else { inner };
        let account_text = ellipsize(frame, &identity, design.typography.body, account_width);
        let geometry = (width, height, reserved, *i18n, design.typography.body);
        let ready = self.presented.replace(geometry) == Some(geometry);
        if !ready {
            self.pressed_accept = false;
            self.lines = self.layout_lines(
                frame,
                design.typography.body,
                inner,
                i18n,
                if identity == account_text {
                    ""
                } else {
                    &identity
                },
            );
        }
        let rows = &self.lines;
        let capacity = (((h - 180.0) / LINE_H) as usize).clamp(1, 8);
        self.pages = rows.len().div_ceil(capacity).max(1);
        self.page = self.page.min(self.pages - 1);
        let line_count = rows.len().min(capacity);
        let panel_h = 164.0 + line_count as f32 * LINE_H;
        let panel_w = inner + PANEL_PAD * 2.0;
        let panel = Rect {
            x: reserved.left as f32 + (w - panel_w) / 2.0,
            y: reserved.top as f32 + (h - panel_h) / 2.0,
            w: panel_w,
            h: panel_h,
        };
        let x = panel.x + PANEL_PAD;
        let y = panel.y + PANEL_PAD;
        let row = |offset: f32, h: f32| Rect {
            x,
            y: y + offset,
            w: inner,
            h,
        };
        let bottom = row(panel_h - 2.0 * PANEL_PAD - BUTTON_H, BUTTON_H);
        place_modal_veil(frame, (width, height), design, 1.0);
        place_modal_panel(frame, "auth-panel", panel, design);
        let heading = row(0.0, TITLE_H);
        frame.place(
            "auth-heading",
            &materials::chrome_place(heading, materials::transparent()),
            |frame| {
                frame.row().with_opts(&stretch(heading)).show(|frame| {
                    frame.icon(Glyph::Shield.id(), 20.0);
                    frame.spacer(8.0);
                    frame.label_with(
                        i18n.text(Message::AuthTitle),
                        &portico_ui::LabelOpts {
                            size: design.typography.headline,
                            ..Default::default()
                        },
                    );
                });
            },
        );
        let cursor = input.cursor();
        let pressed = input.mouse_pressed(portico_ui::MouseButton::Left);
        let down = pressed || input.mouse_down(portico_ui::MouseButton::Left);
        let edges = std::mem::take(&mut self.edges);
        let hover = |rect| contains(rect, cursor.0, cursor.1);
        let focused_button = match self.phase {
            Phase::Review { focused: true } => Some("auth-accept"),
            _ => None,
        };
        let button = |frame: &mut Frame, id, rect, text: &str, accent| {
            let focus = focused_button == Some(id);
            render_action_button(
                frame,
                id,
                rect,
                text,
                if accent {
                    ActionButtonStyle::Accented
                } else {
                    ActionButtonStyle::Default
                }
                .with_focus(focus),
                tessera_design::PointerState::at(hover(rect), down),
                design,
            );
            ready && edges.press.is_some_and(|(x, y)| contains(rect, x, y))
        };
        let account = row(TITLE_H + 4.0 + line_count as f32 * LINE_H, BUTTON_H);
        let mut change_identity = None;
        if selectors {
            let prev = Rect {
                x: x + inner - 66.0,
                w: 30.0,
                ..account
            };
            let next = Rect {
                x: x + inner - 30.0,
                w: 30.0,
                ..account
            };
            if button(frame, "auth-prev", prev, "←", false) {
                change_identity = Some(false);
            }
            if button(frame, "auth-next", next, "→", false) {
                change_identity = Some(true);
            }
        }
        label(
            frame,
            "auth-name",
            Rect {
                w: account_width,
                ..account
            },
            &account_text,
            design.typography.body,
        );
        for (i, line) in rows
            .iter()
            .skip(self.page * capacity)
            .take(capacity)
            .enumerate()
        {
            label(
                frame,
                &format!("auth-detail-{i}"),
                row(TITLE_H + 4.0 + i as f32 * LINE_H, LINE_H),
                line,
                design.typography.body,
            );
        }
        let field = row(64.0 + line_count as f32 * LINE_H, FIELD_H);
        match &self.phase {
            Phase::Question { answer, .. } => masked_field(frame, answer, field, *design),
            Phase::Review { .. } => label(
                frame,
                "auth-hint",
                field,
                i18n.text(Message::AuthReviewHint),
                design.typography.label,
            ),
            Phase::Waiting | Phase::Failed => label(
                frame,
                "auth-wait",
                field,
                i18n.text(if matches!(self.phase, Phase::Failed) {
                    Message::AuthFailed
                } else {
                    Message::AuthWait
                }),
                design.typography.label,
            ),
        }
        if self.pages > 1 {
            let prev = Rect { w: 26.0, ..bottom };
            let next = Rect {
                x: x + 30.0,
                ..prev
            };
            if button(frame, "auth-page-up", prev, "↑", false) {
                self.step_page(false);
            }
            if button(frame, "auth-page-down", next, "↓", false) {
                self.step_page(true);
            }
            label(
                frame,
                "auth-page",
                Rect {
                    x: x + 62.0,
                    w: 48.0,
                    ..bottom
                },
                &format!("{}/{}", self.page + 1, self.pages),
                design.typography.footnote,
            );
        }
        let pages_w = if self.pages > 1 { 118.0 } else { 0.0 };
        let action_w = ((inner - pages_w - 8.0) * 0.5).min(112.0);
        let accept = Rect {
            x: x + inner - action_w,
            w: action_w,
            ..bottom
        };
        let cancel = if matches!(self.phase, Phase::Waiting | Phase::Failed) {
            accept
        } else {
            Rect {
                x: accept.x - action_w - 8.0,
                w: action_w,
                ..bottom
            }
        };
        let cancelled = button(
            frame,
            "auth-cancel",
            cancel,
            i18n.text(Message::Cancel),
            false,
        );
        let mut accepted = false;
        if !matches!(self.phase, Phase::Waiting | Phase::Failed) {
            let text = if matches!(self.phase, Phase::Review { .. }) {
                Message::AuthContinue
            } else {
                Message::AuthSubmit
            };
            let accent = !matches!(self.phase, Phase::Review { focused: false });
            let accept_pressed = button(frame, "auth-accept", accept, i18n.text(text), accent);
            if edges.press.is_some() {
                self.pressed_accept = accept_pressed;
            }
            if let Some((x, y)) = edges.release {
                accepted = std::mem::take(&mut self.pressed_accept) && contains(accept, x, y);
            }
        }
        frame.set_theme(old);
        if cancelled {
            return Some(AuthEvent::Cancel);
        }
        if let Some(next) = change_identity {
            self.step_identity(next);
        } else if accepted {
            return self.accept();
        }
        None
    }
}

fn label(frame: &mut Frame, id: &str, rect: Rect, text: &str, size: f32) {
    frame.place(
        id,
        &materials::chrome_place(rect, materials::transparent()),
        |frame| {
            frame.row().with_opts(&stretch(rect)).show(|frame| {
                frame.label_with(
                    text,
                    &portico_ui::LabelOpts {
                        size,
                        ..Default::default()
                    },
                );
            });
        },
    );
}

/// Keep even unbroken action names readable. Bound each shaping probe
/// independently of the size of the incoming message.
fn wrap(mut text: &str, mut fits: impl FnMut(&str) -> bool, rows: &mut Vec<String>) {
    while !text.is_empty() {
        let ends: Vec<_> = text
            .char_indices()
            .take(128)
            .map(|(i, c)| i + c.len_utf8())
            .collect();
        let split = ends.partition_point(|end| fits(&text[..*end]));
        let mut end = ends[split.saturating_sub(1)];
        if end < text.len()
            && let Some(i) = text[..end].rfind(' ')
            && i > 0
        {
            end = i + 1;
        }
        rows.push(text[..end].to_owned());
        text = &text[end..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_primitives::input::{XKB_KEY_Escape, XKB_KEY_Return, XKB_KEY_Right, XKB_KEY_Tab};

    fn fixture() -> SecretPrompt {
        let mut prompt = SecretPrompt::new();
        prompt.start_auth_prompt(AuthPromptParams {
            action_id: "org.example.change".into(),
            message: "Change time zone".into(),
            identities: vec!["alex".into(), "sam".into()],
        });
        prompt
    }

    fn press(prompt: &mut SecretPrompt, keysym: u32) {
        prompt.key_char(
            &KeyChar {
                keysym,
                ch: None,
                mods: Mods::NONE,
            },
            &mut ChromeEvents::default(),
        );
    }

    fn type_char(prompt: &mut SecretPrompt, c: char, mods: Mods) {
        prompt.key_char(
            &KeyChar {
                keysym: c as u32,
                ch: Some(c),
                mods,
            },
            &mut ChromeEvents::default(),
        );
    }

    // Simulate a rendered frame where cursor placement isn't being tested.
    fn visible(prompt: &mut SecretPrompt) {
        prompt.auth.as_mut().unwrap().presented = Some((
            800.0,
            600.0,
            Reserved::default(),
            Localizer::new("en-US"),
            13.0,
        ));
    }

    fn begin_question(prompt: &mut SecretPrompt) {
        visible(prompt);
        press(prompt, XKB_KEY_Tab);
        press(prompt, XKB_KEY_Return);
        assert!(matches!(
            prompt.take_auth_event(),
            Some(AuthEvent::Select(0))
        ));
        prompt.update_auth_prompt(AuthUpdate::Prompt("Password".into()));
        visible(prompt);
    }

    #[test]
    fn selecting_an_identity_requires_visible_review_and_deliberate_focus() {
        let mut prompt = fixture();
        press(&mut prompt, XKB_KEY_Tab);
        visible(&mut prompt);
        press(&mut prompt, XKB_KEY_Return);
        assert!(prompt.take_auth_event().is_none());
        press(&mut prompt, XKB_KEY_Tab);
        press(&mut prompt, XKB_KEY_Right);
        visible(&mut prompt);
        press(&mut prompt, XKB_KEY_Return);
        assert!(prompt.take_auth_event().is_none());
        press(&mut prompt, XKB_KEY_Tab);
        press(&mut prompt, XKB_KEY_Return);
        assert!(matches!(
            prompt.take_auth_event(),
            Some(AuthEvent::Select(1))
        ));
        visible(&mut prompt);
        press(&mut prompt, XKB_KEY_Return);
        assert!(prompt.take_auth_event().is_none());
        assert!(prompt.is_active() && prompt.captures_keyboard());
        press(&mut prompt, XKB_KEY_Escape);
        assert!(matches!(prompt.take_auth_event(), Some(AuthEvent::Cancel)));
        assert!(!prompt.is_active());
        assert!(!prompt.take_cancelled());
    }

    #[test]
    fn unsolicited_question_cannot_skip_review() {
        let mut prompt = fixture();
        prompt.update_auth_prompt(AuthUpdate::Prompt("Early question".into()));
        visible(&mut prompt);
        type_char(&mut prompt, 'x', Mods::NONE);
        press(&mut prompt, XKB_KEY_Return);
        assert!(prompt.take_auth_event().is_none());
        assert!(matches!(prompt.auth.as_ref().unwrap().phase, Phase::Failed));
    }

    #[test]
    fn each_question_has_one_fresh_masked_reply_and_no_public_answer() {
        let mut prompt = fixture();
        begin_question(&mut prompt);
        type_char(&mut prompt, 'v', Mods::CTRL);
        type_char(&mut prompt, '密', Mods::NONE);
        prompt.update_auth_prompt(AuthUpdate::Info("A second factor may follow".into()));
        visible(&mut prompt);
        type_char(&mut prompt, '码', Mods::NONE);
        press(&mut prompt, XKB_KEY_Return);
        assert!(prompt.take_confirmed().is_none());
        assert!(
            matches!(prompt.take_auth_event(), Some(AuthEvent::Response(answer)) if *answer == "密码")
        );
        assert!(prompt.take_auth_event().is_none());
        prompt.update_auth_prompt(AuthUpdate::Prompt("Code".into()));
        visible(&mut prompt);
        type_char(&mut prompt, '1', Mods::NONE);
        press(&mut prompt, XKB_KEY_Return);
        assert!(
            matches!(prompt.take_auth_event(), Some(AuthEvent::Response(answer)) if *answer == "1")
        );
        assert!(prompt.is_active());
    }

    #[test]
    fn cancellation_failure_or_force_close_discard_pending_input() {
        let mut prompt = fixture();
        begin_question(&mut prompt);
        type_char(&mut prompt, 'x', Mods::NONE);
        prompt.update_auth_prompt(AuthUpdate::Failed);
        visible(&mut prompt);
        assert!(matches!(prompt.auth.as_ref().unwrap().phase, Phase::Failed));
        press(&mut prompt, XKB_KEY_Return);
        assert!(prompt.take_auth_event().is_none());
        prompt.command(ChromeCommand::DismissModal, &mut ChromeEvents::default());
        type_char(&mut prompt, 'z', Mods::NONE);
        assert!(!prompt.is_active());
        assert!(prompt.buffer.is_empty());
        assert!(matches!(prompt.take_auth_event(), Some(AuthEvent::Cancel)));
        assert!(!prompt.take_cancelled());
        let mut prompt = fixture();
        begin_question(&mut prompt);
        type_char(&mut prompt, 'q', Mods::NONE);
        press(&mut prompt, XKB_KEY_Return);
        prompt.force_cancel();
        assert!(prompt.take_auth_event().is_none());
        assert!(prompt.take_confirmed().is_none());
        assert!(!prompt.is_active());
    }

    #[test]
    fn overflow_cancels_instead_of_sending_a_prefix() {
        let mut prompt = fixture();
        begin_question(&mut prompt);
        for _ in 0..RESPONSE_LIMIT {
            type_char(&mut prompt, 'a', Mods::NONE);
        }
        assert!(prompt.is_active());
        type_char(&mut prompt, '界', Mods::NONE);
        assert!(matches!(prompt.take_auth_event(), Some(AuthEvent::Cancel)));
        assert!(!prompt.is_active());
    }

    #[test]
    fn release_requires_a_fresh_press_after_the_first_frame() {
        let mut prompt = fixture();
        let mut ui = portico_ui::Ui::headless().unwrap();
        tessera_design::icons::install(&mut ui).unwrap();
        // Center of the accept button for this two-line request.
        let mut render = |prompt: &mut SecretPrompt, pressed: bool, released: bool| {
            let mut input = Input::new((560.0, 300.0), 1.0 / 60.0);
            input.set_cursor(455.0, 220.0);
            if pressed {
                prompt.primary_button(input.cursor(), true);
            }
            if released {
                prompt.primary_button(input.cursor(), false);
            }
            input.set_mouse_pressed(portico_ui::MouseButton::Left, pressed);
            input.set_mouse_released(portico_ui::MouseButton::Left, released);
            input.set_mouse_down(portico_ui::MouseButton::Left, pressed);
            ui.frame(&input, |frame| {
                prompt.render(
                    frame,
                    &input,
                    &[],
                    &WorkspaceSnapshot { outputs: vec![] },
                    &Localizer::new("zh-CN"),
                    &mut ChromeEvents::default(),
                );
            });
        };
        render(&mut prompt, true, false);
        render(&mut prompt, false, true);
        assert!(prompt.take_auth_event().is_none());
        prompt.primary_button((1., 1.), true);
        render(&mut prompt, false, true);
        assert!(prompt.take_auth_event().is_none());
        render(&mut prompt, true, false);
        render(&mut prompt, false, true);
        assert!(matches!(
            prompt.take_auth_event(),
            Some(AuthEvent::Select(0))
        ));
        prompt.update_auth_prompt(AuthUpdate::Prompt("Password".into()));
        render(&mut prompt, false, false);
        type_char(&mut prompt, 'x', Mods::NONE);
        render(&mut prompt, false, false);
        assert!(prompt.take_auth_event().is_none());
    }

    #[test]
    fn long_localized_messages_and_action_names_are_not_truncated() {
        let original = format!("更改时间。 Action org.{}", "example".repeat(300));
        let mut rows = vec![];
        wrap(&original, |s| s.chars().count() <= 23, &mut rows);
        assert!(rows.iter().all(|line| line.chars().count() <= 23));
        assert_eq!(rows.concat(), original);
    }
}

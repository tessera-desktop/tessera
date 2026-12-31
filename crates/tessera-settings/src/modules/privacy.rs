//! Privacy settings: audit and revoke persisted ScreenCast permissions
//! owned by `xdg-desktop-portal-atrium` (ADR-0328).

use crate::app::privacy::{PortalPrivacyBackend, PrivacyBackend, ScreenCastGrant};
use crate::kit;
use crate::module::{
    ApplyPolicy, Kit, ModuleCategory, ModuleEvents, ModuleId, ModuleMetadata, SettingsModule,
};
use portico_ui::Frame;
use tessera_desktop::settings::SettingsSnapshot;
use tessera_i18n::Message;

use std::sync::mpsc;
use tessera_wl_client::WakeSender;

#[derive(Clone, PartialEq, Eq)]
enum Request {
    Refresh,
    One(String),
    All,
}

type Reply = Result<Vec<ScreenCastGrant>, ()>;

impl Request {
    fn execute(self, backend: &mut dyn PrivacyBackend) -> Reply {
        match self {
            Self::Refresh => (),
            Self::One(id) => {
                backend.revoke(&id)?;
            }
            Self::All => {
                backend.revoke_all()?;
            }
        }
        backend.list()
    }
}

struct MemoryBackend {
    grants: Vec<ScreenCastGrant>,
}

impl PrivacyBackend for MemoryBackend {
    fn list(&mut self) -> Result<Vec<ScreenCastGrant>, ()> {
        Ok(self.grants.clone())
    }
    fn revoke(&mut self, grant_id: &str) -> Result<bool, ()> {
        let before = self.grants.len();
        self.grants.retain(|g| g.grant_id != grant_id);
        Ok(self.grants.len() != before)
    }
    fn revoke_all(&mut self) -> Result<u32, ()> {
        let count = self.grants.len() as u32;
        self.grants.clear();
        Ok(count)
    }
}

enum Source {
    Offline(MemoryBackend),
    Portal(WakeSender<()>),
}

pub(crate) struct PrivacyModule {
    source: Source,
    pending: Option<mpsc::Receiver<Reply>>,
    grants: Vec<ScreenCastGrant>,
    loaded: bool,
    unavailable: bool,
    expanded: Option<String>,
    confirm: Option<Request>,
}

fn scope(g: &ScreenCastGrant) -> (&str, &str, &str) {
    (&g.app_id, &g.source_type, &g.target_label)
}

impl PrivacyModule {
    pub(crate) fn live(wake: WakeSender<()>) -> Self {
        Self {
            source: Source::Portal(wake),
            ..Self::empty()
        }
    }

    pub(crate) fn empty() -> Self {
        Self {
            source: Source::Offline(MemoryBackend { grants: vec![] }),
            pending: None,
            grants: vec![],
            loaded: false,
            unavailable: false,
            expanded: None,
            confirm: None,
        }
    }

    fn offline(backend: MemoryBackend) -> Self {
        let mut module = Self {
            source: Source::Offline(backend),
            ..Self::empty()
        };
        module.run(Request::Refresh);
        module
    }

    pub(crate) fn preview() -> Self {
        Self::offline(MemoryBackend {
            grants: (0..5)
                .map(|n| ScreenCastGrant {
                    grant_id: format!("preview-{n}"),
                    app_id: if n == 4 {
                        "org.mozilla.firefox"
                    } else {
                        "com.obsproject.Studio"
                    }
                    .into(),
                    source_type: "output".into(),
                    target_label: if n == 4 { "DP-2" } else { "eDP-1" }.into(),
                    created_at: 1735689600 + n * 86400,
                    last_used_at: 1735693200 + n * 86400,
                    active_sessions: u32::from(n == 3),
                })
                .collect(),
        })
    }

    fn run(&mut self, request: Request) {
        self.confirm = None;
        self.expanded = None;
        match &mut self.source {
            Source::Offline(backend) => {
                let reply = request.execute(backend);
                self.install(reply);
            }
            Source::Portal(wake) => {
                // Only one operation may be in flight. Keep the reply here
                // even if the user switches pages before the wake arrives.
                let (tx, rx) = mpsc::channel();
                let wake = wake.clone();
                self.pending = Some(rx);
                if std::thread::Builder::new()
                    .name("settings-privacy".into())
                    .spawn(move || {
                        let reply = request.execute(&mut PortalPrivacyBackend::default());
                        let _ = tx.send(reply);
                        let _ = wake.send(());
                    })
                    .is_err()
                {
                    self.install(Err(()));
                }
            }
        }
    }

    fn install(&mut self, reply: Reply) {
        self.pending = None;
        self.loaded = true;
        self.unavailable = reply.is_err();
        self.grants = reply.unwrap_or_default();
        self.grants.sort_by(|a, b| {
            scope(a)
                .cmp(&scope(b))
                .then_with(|| b.last_used_at.cmp(&a.last_used_at))
                .then_with(|| b.created_at.cmp(&a.created_at))
                .then_with(|| a.grant_id.cmp(&b.grant_id))
        });
    }
}

fn timestamp(seconds: u64) -> Option<String> {
    let time: libc::time_t = seconds.try_into().ok()?;
    let mut out = std::mem::MaybeUninit::uninit();
    // SAFETY: both pointers remain valid and localtime_r initializes out on success.
    let t = unsafe {
        if libc::localtime_r(&time, out.as_mut_ptr()).is_null() {
            return None;
        }
        out.assume_init()
    };
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min
    ))
}

// Put Cancel under the original rightmost action so a double-click
// cannot authorize a revocation.
fn action_row(
    g: &mut kit::Group,
    k: &Kit,
    title: &str,
    first: Message,
    second: Option<Message>,
) -> (bool, bool) {
    use Message::*;
    let i = k.i18n();
    let asking = second == Some(Cancel);
    let width = g.inner_width();
    let needed = k.scaled(if second.is_some() { 184. } else { 100. });
    g.row(
        title,
        asking.then(|| i.text(PrivacyScreencastHint)),
        true,
        needed,
        |f, k| {
            let buttons = |f: &mut Frame| {
                (
                    kit::button(f, k, i.text(first), false, false),
                    second.is_some_and(|label| kit::button(f, k, i.text(label), false, false)),
                )
            };
            if width < needed {
                f.column().gap(kit::metrics().space_sm).show_flat(buttons)
            } else {
                f.row().gap(kit::metrics().space_sm).show_flat(buttons)
            }
        },
    )
}

impl SettingsModule for PrivacyModule {
    fn metadata(&self) -> ModuleMetadata {
        ModuleMetadata {
            id: ModuleId::new("privacy"),
            title: Message::Privacy,
            summary: Message::PrivacyDescription,
            icon: tessera_design::icons::Glyph::Shield,
            category: ModuleCategory::System,
            keywords: &[
                "privacy",
                "permissions",
                "screencast",
                "screen",
                "recording",
                "share",
                "revoke",
                "隐私",
                "权限",
                "录屏",
                "撤销",
            ],
            apply_policy: ApplyPolicy::Local,
        }
    }

    fn update_settings(&mut self, _: &SettingsSnapshot) {}

    fn render(&mut self, f: &mut Frame, k: &Kit, out: &mut ModuleEvents) {
        use Message::*;
        let i = k.i18n();
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(reply) => self.install(reply),
                Err(mpsc::TryRecvError::Disconnected) => self.install(Err(())),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        } else if !self.loaded {
            self.run(Request::Refresh);
        }
        let mut execute = None;
        let mut confirm = self.confirm.clone();
        let mut expanded = self.expanded.clone();
        let has_grants = !self.grants.is_empty();
        k.group(f, "screencast-permissions", None, None, |g| {
            if self.pending.is_some() {
                g.note(None, i.text(PrivacyLoading));
                return;
            }
            if self.confirm == Some(Request::All) {
                match action_row(
                    g,
                    k,
                    i.text(PrivacyConfirmAll),
                    PrivacyRevokeAll,
                    Some(Cancel),
                ) {
                    (true, _) => execute = Some(Request::All),
                    (_, true) => confirm = None,
                    _ => {}
                }
            } else {
                match action_row(
                    g,
                    k,
                    i.text(PrivacyScreencastSection),
                    PrivacyRefresh,
                    has_grants.then_some(PrivacyRevokeAll),
                ) {
                    (true, _) => execute = Some(Request::Refresh),
                    (_, true) => confirm = Some(Request::All),
                    _ => {}
                }
            }
            if !has_grants {
                g.note(
                    None,
                    i.text(if self.unavailable {
                        PrivacyScreencastUnavailable
                    } else {
                        PrivacyScreencastEmpty
                    }),
                );
            }
            for group in self.grants.chunk_by(|a, b| scope(a) == scope(b)) {
                let head = &group[0];
                let label = if head.app_id.is_empty() {
                    &head.source_type
                } else {
                    &head.app_id
                };
                let mut subtitle = head.target_label.clone();
                let open = self.expanded.as_ref() == Some(&head.grant_id);
                if group.len() > 1 {
                    subtitle.push_str(&format!("  × {}", group.len()));
                }
                if group.iter().any(|x| x.active_sessions > 0) {
                    subtitle.push_str(&format!(" · {}", i.text(PrivacyScreencastActive)));
                }
                if group.len() > 1 {
                    if g.row(label, Some(&subtitle), true, k.scaled(110.), |f, k| {
                        kit::button(
                            f,
                            k,
                            i.text(if open {
                                PrivacyCollapse
                            } else {
                                PrivacyDetails
                            }),
                            false,
                            false,
                        )
                    }) {
                        expanded = (!open).then(|| head.grant_id.clone());
                        confirm = None;
                    }
                    if !open {
                        continue;
                    }
                }
                for (index, grant) in group.iter().enumerate() {
                    let request = Request::One(grant.grant_id.clone());
                    let mut title = label.clone();
                    let mut detail = subtitle.clone();
                    if group.len() > 1 {
                        let (key, seconds) = if grant.last_used_at > 0 {
                            (PrivacyLastUsed, grant.last_used_at)
                        } else {
                            (PrivacySaved, grant.created_at)
                        };
                        title = format!("{} · {}", grant.target_label, index + 1);
                        detail = timestamp(seconds)
                            .filter(|_| seconds != 0)
                            .map(|date| format!("{} {date}", i.text(key)))
                            .unwrap_or_default();
                        if grant.active_sessions > 0 {
                            if !detail.is_empty() {
                                detail.push_str(" · ");
                            }
                            detail.push_str(i.text(PrivacyScreencastActive));
                        }
                    }
                    if self.confirm.as_ref() == Some(&request) {
                        let question = [title.as_str(), detail.as_str(), i.text(PrivacyConfirmOne)]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                        match action_row(g, k, &question, PrivacyRevoke, Some(Cancel)) {
                            (true, _) => execute = Some(request),
                            (_, true) => confirm = None,
                            _ => {}
                        }
                    } else if g.row(&title, Some(&detail), true, k.scaled(100.), |f, k| {
                        kit::button(f, k, i.text(PrivacyRevoke), false, false)
                    }) {
                        confirm = Some(request);
                    }
                }
            }
        });
        if execute.is_some() || confirm != self.confirm || expanded != self.expanded {
            out.redraw = true;
        }
        self.confirm = confirm;
        self.expanded = expanded;
        if let Some(request) = execute {
            self.run(request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_keeps_independent_ids_for_identical_permissions() {
        let mut module = PrivacyModule::preview();
        assert_eq!(
            module
                .grants
                .chunk_by(|a, b| scope(a) == scope(b))
                .map(|x| x.len())
                .collect::<Vec<_>>(),
            [4, 1]
        );
        module.run(Request::One("preview-3".into()));
        module.run(Request::Refresh);
        assert_eq!(module.grants.len(), 4);
        assert!(module.grants.iter().all(|g| g.active_sessions == 0));
    }
    #[test]
    fn privacy_module_lists_and_revokes_grants() {
        let backend = MemoryBackend {
            grants: vec![
                ScreenCastGrant {
                    grant_id: "g1".into(),
                    app_id: "com.obsproject.Studio".into(),
                    source_type: "output".into(),
                    target_label: "DP-1".into(),
                    created_at: 1,
                    last_used_at: 2,
                    active_sessions: 1,
                },
                ScreenCastGrant {
                    grant_id: "g2".into(),
                    app_id: "com.obsproject.Studio".into(),
                    source_type: "workspace".into(),
                    target_label: "DP-1 · Stream".into(),
                    created_at: 1,
                    last_used_at: 2,
                    active_sessions: 0,
                },
            ],
        };
        let mut module = PrivacyModule::offline(backend);
        assert_eq!(module.grants.len(), 2);
        assert!(!module.unavailable);

        module.run(Request::One("g1".into()));
        assert_eq!(module.grants.len(), 1);
        assert_eq!(module.grants[0].grant_id, "g2");

        module.run(Request::All);
        assert!(module.grants.is_empty());
    }
}

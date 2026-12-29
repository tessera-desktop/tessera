//! The managed Agent Interaction Domain lifecycle (ADR-0125): locate,
//! create-on-first-use, and revoke, with crash recovery through the
//! per-instance state store. Ownership is proven by the authenticated
//! principal subject, never by the recovery file alone.

use std::path::{Path, PathBuf};

use crate::Client;
use tessera_authority::interaction_domain::HUMAN_INTERACTION_DOMAIN;
use tessera_authority::interaction_domain::InteractionDomainId;
use tessera_authority::interaction_domain::InteractionDomainKind;
use tessera_authority::interaction_domain::InteractionDomainSnapshot;
use tessera_authority::interaction_domain::InteractionDomainState;
use tessera_authority::interaction_domain::SeatCapabilities;
use tessera_authority::interaction_domain::VirtualOutput;
use tessera_protocol::{InteractionDomainAction, InteractionDomainActionResult};

use crate::state::{CaptureSlot, SessionError, StateStore};

/// One agent-owned Interaction Domain and its latest model revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedInteractionDomain {
    pub id: InteractionDomainId,
    pub revision: u64,
}

/// Process-local lifecycle manager with crash-recovery metadata.
pub struct InteractionDomainSession {
    label: String,
    subject: String,
    state_dir: PathBuf,
    scope: String,
    store: Option<StateStore>,
    captures: Option<CaptureSlot>,
    managed: Option<InteractionDomainId>,
}

impl InteractionDomainSession {
    /// Bind the recovery namespace without claiming it or changing any files.
    pub fn deferred(label: &str, instance_id: &str, subject: &str, state_dir: &Path) -> Self {
        Self {
            label: label.to_owned(),
            subject: subject.to_owned(),
            state_dir: state_dir.to_owned(),
            scope: format!("{instance_id}:{subject}"),
            store: None,
            captures: None,
            managed: None,
        }
    }

    /// Explicitly reserve a scope for callers requiring immediate exclusion.
    pub fn acquire(
        label: &str,
        instance_id: &str,
        subject: &str,
        state_dir: &Path,
    ) -> Result<Self, SessionError> {
        let mut session = Self::deferred(label, instance_id, subject, state_dir);
        session.store = Some(StateStore::acquire(state_dir, &session.scope)?);
        Ok(session)
    }

    pub fn owns_recovery_lock(&self) -> bool {
        self.store.is_some()
    }

    /// Leave any live domain recoverable. Never locate or adopt one on exit.
    pub fn release(&mut self) -> Result<(), SessionError> {
        self.managed = None;
        self.store = None;
        if let Some(captures) = self.captures.take() {
            captures.clear()?;
        }
        Ok(())
    }

    /// Read the live domain for this connector without adopting it, taking
    /// the recovery lock, or repairing or clearing the owner's files.
    pub fn inspect(
        &self,
        client: &mut Client,
    ) -> Result<(InteractionDomainSnapshot, Option<ManagedInteractionDomain>), SessionError> {
        if client
            .agent_issued()
            .is_some_and(|agent| agent.principal != self.subject)
        {
            return Err(SessionError::InvalidState);
        }
        let snapshot = client.interaction_domains()?;
        let id = self.select(&snapshot)?;
        let managed = id.map(|id| ManagedInteractionDomain {
            id,
            revision: snapshot.revision,
        });
        Ok((snapshot, managed))
    }

    fn select(
        &self,
        snapshot: &InteractionDomainSnapshot,
    ) -> Result<Option<InteractionDomainId>, SessionError> {
        let candidates = || {
            snapshot
                .interaction_domains
                .iter()
                .filter(|interaction_domain| {
                    interaction_domain.kind == InteractionDomainKind::Agent
                        && interaction_domain.label == self.label
                        && interaction_domain.state != InteractionDomainState::Revoked
                        && snapshot
                            .principals
                            .iter()
                            .find(|principal| principal.id == interaction_domain.controller)
                            .and_then(|principal| principal.subject.as_deref())
                            == Some(self.subject.as_str())
                })
                .map(|interaction_domain| interaction_domain.id)
        };
        if let Some(id) = self.managed
            && candidates().any(|candidate| candidate == id)
        {
            return Ok(Some(id));
        }
        if let Some(record) = StateStore::read(&self.state_dir, &self.scope)?
            && record.label == self.label
            && record.subject == self.subject
            && candidates().any(|id| id.0 == record.interaction_domain)
        {
            return Ok(Some(InteractionDomainId(record.interaction_domain)));
        }

        let candidates = candidates().collect::<Vec<_>>();
        match candidates.as_slice() {
            [] => Ok(None),
            [id] => Ok(Some(*id)),
            _ => Err(SessionError::Ambiguous {
                label: self.label.clone(),
                interaction_domains: candidates.iter().map(|id| id.0).collect(),
            }),
        }
    }

    /// Claim an existing live domain, without creating authority.
    pub fn locate(
        &mut self,
        client: &mut Client,
    ) -> Result<(InteractionDomainSnapshot, Option<ManagedInteractionDomain>), SessionError> {
        self.resolve(client, false)
    }

    /// Reuse the agent's live Interaction Domain or create it atomically on first use.
    pub fn ensure(
        &mut self,
        client: &mut Client,
    ) -> Result<ManagedInteractionDomain, SessionError> {
        let (_, managed) = self.resolve(client, true)?;
        managed.ok_or(SessionError::UnexpectedResponse)
    }

    fn resolve(
        &mut self,
        client: &mut Client,
        create: bool,
    ) -> Result<(InteractionDomainSnapshot, Option<ManagedInteractionDomain>), SessionError> {
        // Inspect again under exclusion, even if a previous status found a
        // candidate. A failed first use or absent domain must not pin a scope.
        let store = match self.store.take() {
            Some(store) => store,
            None => StateStore::acquire(&self.state_dir, &self.scope)?,
        };
        let result = self.resolve_locked(client, create, &store);
        if self.managed.is_some() {
            self.store = Some(store);
        }
        result
    }

    fn resolve_locked(
        &mut self,
        client: &mut Client,
        create: bool,
        store: &StateStore,
    ) -> Result<(InteractionDomainSnapshot, Option<ManagedInteractionDomain>), SessionError> {
        let (snapshot, mut managed) = self.inspect(client)?;
        if managed.is_none() {
            self.managed = None;
            store.clear()?;
            if create {
                let result = client.interaction_domain_action(InteractionDomainAction::Create {
                    label: self.label.clone(),
                    capabilities: SeatCapabilities::POINTER_KEYBOARD,
                    output: Some(VirtualOutput::DEFAULT_AGENT),
                })?;
                let InteractionDomainActionResult::Created { bundle } = result else {
                    return Err(SessionError::UnexpectedResponse);
                };
                managed = Some(ManagedInteractionDomain {
                    id: bundle.interaction_domain,
                    revision: bundle.revision,
                });
            }
        }
        if let Some(domain) = managed
            && self.managed != Some(domain.id)
        {
            store.write(domain.id, &self.label, &self.subject)?;
            self.managed = Some(domain.id);
        }
        Ok((snapshot, managed))
    }

    /// Permanently revoke the managed Interaction Domain, returning all controlled groups
    /// to the human Interaction Domain in the same optimistic revision.
    pub fn revoke(&mut self, client: &mut Client) -> Result<bool, SessionError> {
        let (_, managed) = self.locate(client)?;
        let Some(managed) = managed else {
            return Ok(false);
        };
        let result = client.interaction_domain_action(InteractionDomainAction::Revoke {
            interaction_domain: managed.id,
            fallback: HUMAN_INTERACTION_DOMAIN,
            expected_revision: Some(managed.revision),
        })?;
        let InteractionDomainActionResult::Revoked { .. } = result else {
            return Err(SessionError::UnexpectedResponse);
        };
        self.managed = None;
        self.store
            .take()
            .ok_or(SessionError::InvalidState)?
            .clear()?;
        if let Some(captures) = &self.captures {
            captures.clear()?;
        }
        Ok(true)
    }

    /// Atomically persist the latest directed capture for agent clients that
    /// do not forward image content into the model conversation.
    pub fn store_capture(&self, png: &[u8]) -> Result<PathBuf, SessionError> {
        self.store
            .as_ref()
            .ok_or(SessionError::InvalidState)?
            .write_capture(png)
    }

    fn captures(&mut self) -> Result<&CaptureSlot, SessionError> {
        Ok(match &mut self.captures {
            Some(slot) => slot,
            empty => empty.insert(CaptureSlot::reserve(&self.state_dir, &self.scope)?),
        })
    }

    /// Discard the last physical desktop image without changing domain state.
    pub fn clear_desktop_capture(&self) -> Result<(), SessionError> {
        if let Some(captures) = &self.captures {
            captures.clear_desktop()?;
        }
        Ok(())
    }

    /// Physical desktop pixels must never replace the private domain image.
    pub fn store_desktop_capture(&mut self, png: &[u8]) -> Result<PathBuf, SessionError> {
        self.captures()?.write("desktop", png)
    }

    /// Atomically persist the latest per-window capture under its own name
    /// so it never overwrites the directed Interaction Domain capture.
    pub fn store_window_capture(&mut self, png: &[u8]) -> Result<PathBuf, SessionError> {
        self.captures()?.write("window", png)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_authority::interaction_domain::InteractionDomainModel;

    #[test]
    fn physical_captures_are_private_to_each_bridge_and_independent_of_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = || InteractionDomainSession::deferred("agent", "slot", "subject", dir.path());
        let mut first = bridge();
        let mut other = bridge();
        let desktop = first.store_desktop_capture(b"first").unwrap();
        let window = first.store_window_capture(b"first window").unwrap();
        let other_desktop = other.store_desktop_capture(b"other").unwrap();
        let other_window = other.store_window_capture(b"other window").unwrap();
        assert!(!first.owns_recovery_lock() && !other.owns_recovery_lock());
        let owner =
            InteractionDomainSession::acquire("agent", "slot", "subject", dir.path()).unwrap();
        let independent =
            InteractionDomainSession::acquire("agent", "another", "subject", dir.path()).unwrap();
        assert!(independent.owns_recovery_lock());
        let directed = owner.store_capture(b"domain").unwrap();
        assert_eq!(std::fs::read(&desktop).unwrap(), b"first");
        assert_eq!(std::fs::read(&window).unwrap(), b"first window");
        first.clear_desktop_capture().unwrap();
        assert!(!desktop.exists() && window.exists());
        first.release().unwrap();
        assert!(!window.exists());
        assert_eq!(std::fs::read(&other_desktop).unwrap(), b"other");
        assert_eq!(std::fs::read(&other_window).unwrap(), b"other window");
        drop(other);
        assert!(!other_desktop.exists() && !other_window.exists());
        assert_eq!(std::fs::read(&directed).unwrap(), b"domain");
    }

    #[test]
    fn status_ignores_wrong_subject_and_refuses_ambiguous_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = InteractionDomainSession::deferred("agent", "slot", "subject", dir.path());
        let mut model = InteractionDomainModel::new();
        let create = |model: &mut InteractionDomainModel, subject: &str| {
            model
                .create_agent_interaction_domain_for_subject(
                    "agent",
                    SeatCapabilities::POINTER_KEYBOARD,
                    Some(subject.to_owned()),
                )
                .interaction_domain
        };
        let foreign = create(&mut model, "unrelated");
        let store = StateStore::acquire(dir.path(), &bridge.scope).unwrap();
        store.write(foreign, "agent", "subject").unwrap();
        assert_eq!(bridge.select(&model.snapshot()).unwrap(), None);
        let first = create(&mut model, "subject");
        assert_eq!(bridge.select(&model.snapshot()).unwrap(), Some(first));
        create(&mut model, "subject");
        assert!(matches!(
            bridge.select(&model.snapshot()),
            Err(SessionError::Ambiguous { .. })
        ));
        assert_eq!(
            StateStore::read(dir.path(), &bridge.scope)
                .unwrap()
                .unwrap()
                .interaction_domain,
            foreign.0
        );
        store.write(first, "agent", "subject").unwrap();
        assert_eq!(bridge.select(&model.snapshot()).unwrap(), Some(first));
        assert!(!bridge.owns_recovery_lock());
    }
}

//! Physical reservations follow the lifetime of delegated interaction groups.
//! A workspace reserves future transfers without granting future windows.
use super::*;
use std::collections::HashSet;
use tessera_desktop::workspace::{Workspace, WorkspaceModel};

#[derive(Debug, Clone, Default)]
pub(super) struct PhysicalDelegation {
    workspace: Option<WorkspaceId>,
    connection: Option<u64>,
}

impl InteractionDomainModel {
    pub(super) fn record_control_change(
        &mut self,
        group: InteractionGroupId,
        source: InteractionDomainId,
        target: InteractionDomainId,
    ) {
        if target == HUMAN_INTERACTION_DOMAIN {
            self.physical_delegations.remove(&group);
        } else if source == HUMAN_INTERACTION_DOMAIN {
            self.physical_delegations
                .insert(group, PhysicalDelegation::default());
        } else if let Some(delegation) = self.physical_delegations.get_mut(&group) {
            // A trusted reassignment supersedes the previous connection.
            delegation.connection = None;
        }
    }

    pub fn has_physical_delegations(&self) -> bool {
        !self.physical_delegations.is_empty()
    }

    /// Associate a committed physical transfer with its transport in the same
    /// frame-thread operation. An unrelated disconnect must never reclaim it.
    pub fn bind_physical_handoff(&mut self, group: InteractionGroupId, connection: u64) {
        if let Some(delegation) = self.physical_delegations.get_mut(&group) {
            delegation.connection.get_or_insert(connection);
        }
    }

    /// A shared pairing identity cannot spend another transport's handoff.
    /// An unbound group is still subject to domain and seat authorization.
    pub fn physical_input_permitted(&self, window: WindowId, connection: u64) -> bool {
        self.window_groups.get(&window).is_some_and(|group| {
            self.physical_delegations
                .get(group)
                .and_then(|delegation| delegation.connection)
                .is_none_or(|owner| owner == connection)
        })
    }

    /// A domain has one seat and one focus. All connection-bound physical
    /// groups on that seat must have the same owner.
    pub fn physical_recipient_permitted(
        &self,
        domain: InteractionDomainId,
        connection: u64,
    ) -> bool {
        self.physical_delegations.iter().all(|(id, delegation)| {
            delegation
                .connection
                .is_none_or(|owner| owner == connection)
                || self
                    .interaction_groups
                    .get(id)
                    .is_some_and(|group| group.control_interaction_domain != domain)
        })
    }

    /// Plan trusted returns using current group membership. A dialog can
    /// replace the original anchor while a connection is live.
    pub fn physical_handoffs_for_connection(
        &self,
        connection: u64,
    ) -> Vec<InteractionDomainMutation> {
        self.physical_delegations
            .iter()
            .filter(|(_, delegation)| delegation.connection == Some(connection))
            .filter_map(|(id, _)| {
                let group = self.interaction_groups.get(id)?;
                Some(InteractionDomainMutation::TransferWindow {
                    window: *group.windows.first()?,
                    target: HUMAN_INTERACTION_DOMAIN,
                    retain_source_as_observer: false,
                    expected_members: Some(group.windows.clone()),
                })
            })
            .collect()
    }

    /// Check the live workspace of every member, including toplevels outside
    /// the anchor's workspace. Reclaim is never blocked by a reservation.
    pub fn validate_physical_handoff(
        &self,
        workspaces: &WorkspaceModel,
        mutations: &[InteractionDomainMutation],
    ) -> Result<(), InteractionDomainError> {
        let mut groups = BTreeSet::new();
        let reserved = self
            .physical_delegations
            .values()
            .filter_map(|d| d.workspace)
            .collect::<HashSet<_>>();
        for mutation in mutations {
            let InteractionDomainMutation::TransferWindow { window, target, .. } = mutation else {
                continue;
            };
            let group = self
                .interaction_group_for_window(*window)
                .ok_or(InteractionDomainError::UnknownWindow(*window))?;
            if !groups.insert(group.id) {
                return Err(InteractionDomainError::DuplicateGroupTransfer(group.id));
            }
            if *target == HUMAN_INTERACTION_DOMAIN {
                continue;
            }
            if group.control_interaction_domain != HUMAN_INTERACTION_DOMAIN {
                return Err(InteractionDomainError::AlreadyControlledBy(
                    group.control_interaction_domain,
                ));
            }
            for id in &reserved {
                if workspaces
                    .workspace(*id)
                    .is_some_and(|ws| ws.toplevels.iter().any(|w| group.windows.contains(w)))
                {
                    return Err(InteractionDomainError::WorkspaceReserved(*id));
                }
            }
        }
        Ok(())
    }

    /// Reserve the workspace and transfer all of its reviewed groups in a
    /// single optimistic transaction. Workspace moves need not advance the
    /// authority revision, so check live placement as well as group membership.
    pub fn transact_workspace_handoff(
        &mut self,
        workspace: &Workspace,
        expected_revision: u64,
        mutations: &[InteractionDomainMutation],
    ) -> Result<InteractionDomainTransactionReceipt, InteractionDomainError> {
        if self
            .physical_delegations
            .values()
            .any(|d| d.workspace == Some(workspace.id))
        {
            return Err(InteractionDomainError::WorkspaceReserved(workspace.id));
        }
        let mut remaining = workspace.toplevels.iter().copied().collect::<HashSet<_>>();
        let mut recipient = None;
        let mut groups = BTreeSet::new();
        for mutation in mutations {
            let InteractionDomainMutation::TransferWindow {
                window,
                target,
                expected_members: Some(_),
                retain_source_as_observer: true,
            } = mutation
            else {
                return Err(InteractionDomainError::InvalidWorkspaceHandoff);
            };
            if *target == HUMAN_INTERACTION_DOMAIN || *recipient.get_or_insert(*target) != *target {
                return Err(InteractionDomainError::InvalidWorkspaceHandoff);
            }
            let group = self
                .interaction_group_for_window(*window)
                .ok_or(InteractionDomainError::UnknownWindow(*window))?;
            if group.control_interaction_domain != HUMAN_INTERACTION_DOMAIN {
                return Err(InteractionDomainError::AlreadyControlledBy(
                    group.control_interaction_domain,
                ));
            }
            if !groups.insert(group.id) {
                return Err(InteractionDomainError::DuplicateGroupTransfer(group.id));
            }
            if !group.windows.iter().all(|id| remaining.remove(id)) {
                return Err(InteractionDomainError::WorkspaceMembershipChanged(
                    workspace.id,
                ));
            }
        }
        if !remaining.is_empty() {
            return Err(InteractionDomainError::WorkspaceMembershipChanged(
                workspace.id,
            ));
        }

        // The staged transaction also requires exact expected_members for
        // each group. Only infallible tagging remains after it commits.
        let receipt = self.transact(Some(expected_revision), mutations)?;
        for group in groups {
            self.physical_delegations.insert(
                group,
                PhysicalDelegation {
                    workspace: Some(workspace.id),
                    connection: None,
                },
            );
        }
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests;

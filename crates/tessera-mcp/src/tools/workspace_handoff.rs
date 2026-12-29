//! A review describes the complete proposed transfer. Never refresh the
//! revision, membership, or destination while committing it.
use super::*;
use std::collections::BTreeSet;
use tessera_authority::interaction_domain::InteractionDomainSnapshot;

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Review {
    workspace_id: u64,
    target_domain_id: u64,
    expected_revision: u64,
    groups: Vec<Vec<WindowId>>,
}

pub(super) fn transfer_schema() -> Value {
    let id = json!({"type":"integer","minimum":1});
    json!({
        "type":"object",
        "properties":{
            "workspace_id": {"type":"integer","minimum":0},
            "target_domain_id": id,
            "expected_revision": id,
            "groups":{"type":"array","minItems":1,"maxItems":64,
                "items":{"type":"array","uniqueItems":true,"minItems":1,"maxItems":256,"items":id}}
        },
        "required":["workspace_id","target_domain_id","expected_revision","groups"],
        "additionalProperties":false
    })
}

fn pinned_workspace(mode: BridgeMode, id: u64) -> Result<WorkspaceId, PlatformError> {
    if !matches!(mode, BridgeMode::PhysicalWorkspace(anchor) if anchor == id) {
        return Err(invalid(
            "workspace_id must match the configured physical workspace",
        ));
    }
    Ok(WorkspaceId(id))
}

impl Review {
    fn preview(
        workspace: WorkspaceId,
        windows: &[WindowId],
        snapshot: &InteractionDomainSnapshot,
        domain: InteractionDomainId,
    ) -> Result<Self, PlatformError> {
        let members = windows.iter().copied().collect::<BTreeSet<_>>();
        let mut remaining = members.clone();
        let mut groups = Vec::new();
        for group in &snapshot.interaction_groups {
            if group.windows.is_disjoint(&members) {
                continue;
            }
            if group.control_interaction_domain != HUMAN_INTERACTION_DOMAIN {
                return Err(invalid(
                    "workspace contains an already delegated group or private mirror",
                ));
            }
            if !group.windows.iter().all(|window| remaining.remove(window)) {
                return Err(invalid("a group spans workspaces or membership changed"));
            }
            groups.push(group.windows.iter().copied().collect());
        }
        if !remaining.is_empty() {
            return Err(invalid("workspace membership is incomplete; review again"));
        }
        let review = Self {
            workspace_id: workspace.0,
            target_domain_id: domain.0,
            expected_revision: snapshot.revision,
            groups,
        };
        review.action(domain)?;
        Ok(review)
    }

    fn action(
        &self,
        domain: InteractionDomainId,
    ) -> Result<InteractionDomainAction, PlatformError> {
        if domain.0 != self.target_domain_id {
            return Err(invalid("managed domain changed; review again"));
        }
        if !(1..=64).contains(&self.groups.len()) {
            return Err(invalid("physical handoff requires 1..=64 groups"));
        }
        let mut mutations = Vec::with_capacity(self.groups.len());
        for group in &self.groups {
            let window = group
                .first()
                .copied()
                .ok_or_else(|| invalid("empty group"))?;
            let members = group.iter().copied().collect::<BTreeSet<_>>();
            if members.len() != group.len() {
                return Err(invalid("duplicate window in group"));
            }
            mutations.push(InteractionDomainMutation::TransferWindow {
                window,
                target: domain,
                expected_members: Some(members),
                retain_source_as_observer: true,
            });
        }
        let action = InteractionDomainAction::TransferWorkspace {
            workspace: WorkspaceId(self.workspace_id),
            expected_revision: self.expected_revision,
            mutations,
        };
        action.validate().map_err(invalid)?;
        Ok(action)
    }
}

impl TesseraPlatform {
    pub(super) fn preview_workspace(
        &mut self,
        arguments: Value,
    ) -> Result<ToolCallResult, PlatformError> {
        let args: WorkspaceArgs = parse(arguments)?;
        let workspace = pinned_workspace(self.config.mode, args.workspace_id)?;
        platform::run(&mut self.conn, self.config.io_timeout, |client| {
            let (snapshot, managed) = self.interaction_domain.locate(client)?;
            let domain = managed.ok_or(PlatformError::NoManagedInteractionDomain)?.id;
            let entry = client
                .workspaces()?
                .outputs
                .into_iter()
                .flat_map(|output| output.workspaces)
                .find(|entry| entry.id == workspace)
                .ok_or_else(|| invalid("physical workspace unavailable"))?;
            let review = Review::preview(workspace, &entry.toplevels, &snapshot, domain)?;
            Ok(ToolCallResult::json(json!({
                "transfer": review, "retain_source_as_observer": true,
            })))
        })
    }

    pub(super) fn transfer_workspace(
        &mut self,
        arguments: Value,
    ) -> Result<ToolCallResult, PlatformError> {
        let review: Review = parse(arguments)?;
        pinned_workspace(self.config.mode, review.workspace_id)?;
        platform::run(&mut self.conn, GRANT_TIMEOUT, |client| {
            let (_, managed) = self.interaction_domain.locate(client)?;
            let domain = managed.ok_or(PlatformError::NoManagedInteractionDomain)?.id;
            let result = client.interaction_domain_action(review.action(domain)?)?;
            let InteractionDomainActionResult::TransactionCommitted { receipt } = result else {
                return Err(PlatformError::UnexpectedResponse);
            };
            Ok(ToolCallResult::json(
                json!({"status":"committed", "receipt":receipt}),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_authority::interaction_domain::InteractionDomainModel;

    #[test]
    fn review_is_exact_and_cannot_follow_a_replacement_domain() {
        let mut model = InteractionDomainModel::new();
        let windows = [WindowId(2), WindowId(3), WindowId(4)];
        for group in [&windows[..2], &windows[2..]] {
            let client = model.register_client(None);
            model
                .create_interaction_group(client, group, HUMAN_INTERACTION_DOMAIN)
                .unwrap();
        }
        let snapshot = model.snapshot();
        let domain = InteractionDomainId(2);
        let preview = |ids: &[WindowId]| Review::preview(WorkspaceId(7), ids, &snapshot, domain);
        assert!(preview(&[]).is_err());
        assert!(preview(&windows[1..]).is_err());
        assert!(preview(&[WindowId(100)]).is_err());
        let mut review: Review = parse(json!(preview(&windows).unwrap())).unwrap();
        assert_eq!(review.groups.len(), 2);
        assert!(review.action(InteractionDomainId(3)).is_err());
        assert!(matches!(review.action(domain).unwrap(),
            InteractionDomainAction::TransferWorkspace { expected_revision, workspace: WorkspaceId(7), .. }
            if expected_revision == snapshot.revision));
        review.groups.push(vec![WindowId(2)]);
        assert!(review.action(domain).is_err());
    }

    #[test]
    fn connector_is_pinned_and_does_not_request_desktop_or_launch_authority() {
        let mode = BridgeMode::PhysicalWorkspace(7);
        assert!(pinned_workspace(mode, 8).is_err());
        assert_eq!(pinned_workspace(mode, 7).unwrap(), WorkspaceId(7));
        let ops = catalog_ops(mode);
        assert!(ops.contains(&ActorCapability::ObserveWorkspaces));
        assert!(!ops.contains(&ActorCapability::ControlDesktop));
        assert!(!ops.contains(&ActorCapability::LaunchInInteractionDomain));
        assert!(!ToolKind::InteractionDomainTransferWindow.in_mode(mode));
        for kind in [
            ToolKind::InteractionDomainPreviewWorkspace,
            ToolKind::InteractionDomainTransferWorkspace,
        ] {
            assert!(kind.in_mode(mode));
            assert!(!kind.in_mode(BridgeMode::Workspace));
            assert!(!kind.in_mode(BridgeMode::Desktop));
            assert_eq!(
                kind.for_connector(mode, 53).input_schema["properties"]["workspace_id"]["const"],
                7
            );
        }
    }
}

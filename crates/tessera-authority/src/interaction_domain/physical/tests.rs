use super::*;

fn agent(model: &mut InteractionDomainModel) -> InteractionDomainId {
    model
        .create_agent_interaction_domain("agent", SeatCapabilities::POINTER_KEYBOARD)
        .interaction_domain
}

fn group(
    model: &mut InteractionDomainModel,
    domain: InteractionDomainId,
    windows: &[u64],
) -> InteractionGroupId {
    let client = model.register_client(None);
    let windows = windows.iter().copied().map(WindowId).collect::<Vec<_>>();
    model
        .create_interaction_group(client, &windows, domain)
        .unwrap()
}

fn transfer(target: InteractionDomainId, windows: &[u64]) -> InteractionDomainMutation {
    InteractionDomainMutation::TransferWindow {
        window: WindowId(windows[0]),
        expected_members: Some(windows.iter().copied().map(WindowId).collect()),
        target,
        retain_source_as_observer: true,
    }
}

fn workspace(model: &mut WorkspaceModel, connector: &str, windows: &[u64]) -> WorkspaceId {
    let output = model.add_output(connector);
    let id = model.current_workspace(output).unwrap();
    for &window in windows {
        model.place_toplevel(id, WindowId(window));
    }
    id
}

#[test]
fn delegation_tracks_human_origin_independently_of_mirrors_and_pauses() {
    let mut model = InteractionDomainModel::new();
    let domain = agent(&mut model);
    let private = group(&mut model, domain, &[1]);
    model
        .set_observer(private, HUMAN_INTERACTION_DOMAIN, true)
        .unwrap();
    model.bind_physical_handoff(private, 1);
    assert!(!model.has_physical_delegations());
    assert!(model.physical_handoffs_for_connection(1).is_empty());

    let delegated = group(&mut model, HUMAN_INTERACTION_DOMAIN, &[2]);
    model
        .transfer_control(
            delegated,
            domain,
            TransferOptions {
                retain_source_as_observer: false,
            },
        )
        .unwrap();
    model.bind_physical_handoff(delegated, 1);
    model.pause_interaction_domain(domain).unwrap();
    assert!(model.has_physical_delegations());
    assert!(model.physical_handoffs_for_connection(2).is_empty());
    assert!(model.physical_input_permitted(WindowId(1), 2));
    assert!(model.physical_input_permitted(WindowId(2), 1));
    assert!(!model.physical_input_permitted(WindowId(2), 2));
    assert!(!model.physical_input_permitted(WindowId(99), 1));
    assert!(!model.physical_recipient_permitted(domain, 2));
    model.add_window_to_group(delegated, WindowId(3)).unwrap();
    model.remove_window(WindowId(2)).unwrap();
    assert!(!model.physical_input_permitted(WindowId(3), 2));

    let returns = model.physical_handoffs_for_connection(1);
    assert_eq!(
        returns,
        [InteractionDomainMutation::TransferWindow {
            window: WindowId(3),
            target: HUMAN_INTERACTION_DOMAIN,
            retain_source_as_observer: false,
            expected_members: Some(BTreeSet::from([WindowId(3)])),
        }]
    );
    model.transact(Some(model.revision()), &returns).unwrap();
    assert!(model.seat_controls_window(HUMAN_SEAT, WindowId(3)));
    assert!(!model.has_physical_delegations());
    assert!(model.physical_handoffs_for_connection(1).is_empty());
}

#[test]
fn ordinary_handoffs_accept_independent_siblings_but_never_steal_or_bounce() {
    let mut model = InteractionDomainModel::new();
    let mut placement = WorkspaceModel::new();
    let ws = workspace(&mut placement, "DP-1", &[1, 2, 3]);
    let a = agent(&mut model);
    let b = agent(&mut model);
    let first = group(&mut model, HUMAN_INTERACTION_DOMAIN, &[1, 2]);
    group(&mut model, HUMAN_INTERACTION_DOMAIN, &[3]);
    let claim = transfer(a, &[1, 2]);
    let sibling = transfer(b, &[3]);
    model
        .validate_physical_handoff(&placement, std::slice::from_ref(&claim))
        .unwrap();
    model.transact(None, std::slice::from_ref(&claim)).unwrap();
    model.bind_physical_handoff(first, 1);
    assert!(model.physical_recipient_permitted(a, 1));
    assert!(!model.physical_recipient_permitted(a, 2));
    assert!(model.physical_recipient_permitted(b, 2));
    assert!(
        model
            .validate_physical_handoff(&placement, &[transfer(b, &[2, 1])])
            .is_err()
    );
    assert!(
        model
            .transact_workspace_handoff(
                placement.workspace(ws).unwrap(),
                model.revision(),
                &[claim, sibling.clone()]
            )
            .is_err()
    );
    let bounce = [
        transfer(HUMAN_INTERACTION_DOMAIN, &[1, 2]),
        transfer(b, &[2, 1]),
    ];
    assert_eq!(
        model.validate_physical_handoff(&placement, &bounce),
        Err(InteractionDomainError::DuplicateGroupTransfer(first))
    );
    model
        .validate_physical_handoff(&placement, &[sibling])
        .unwrap();
    // A trusted subsequent handoff detaches the old connection.
    model
        .transfer_control(first, b, TransferOptions::default())
        .unwrap();
    assert!(model.physical_handoffs_for_connection(1).is_empty());
    assert!(model.has_physical_delegations());
    assert!(model.physical_input_permitted(WindowId(2), 2));
    model
        .revoke_interaction_domain(b, HUMAN_INTERACTION_DOMAIN)
        .unwrap();
    assert!(!model.has_physical_delegations());
    model.validate().unwrap();
}

#[test]
fn workspace_claim_requires_exact_reviewed_coverage_and_rolls_back_on_error() {
    let mut model = InteractionDomainModel::new();
    let mut placement = WorkspaceModel::new();
    let ws = workspace(&mut placement, "DP-1", &[1, 2, 3]);
    let ws = placement.workspace(ws).unwrap();
    let a = agent(&mut model);
    let b = agent(&mut model);
    group(&mut model, HUMAN_INTERACTION_DOMAIN, &[1, 2]);
    group(&mut model, HUMAN_INTERACTION_DOMAIN, &[3]);
    group(&mut model, HUMAN_INTERACTION_DOMAIN, &[4]);
    let x = transfer(a, &[1, 2]);
    let y = transfer(a, &[3]);
    let before = model.snapshot();
    let invalid = [
        vec![],
        vec![x.clone()],
        vec![x.clone(), y.clone(), transfer(a, &[4])],
        vec![x.clone(), transfer(a, &[2, 1]), y.clone()],
        vec![x.clone(), transfer(b, &[3])],
        vec![x.clone(), transfer(a, &[3, 4])],
        vec![
            x.clone(),
            InteractionDomainMutation::TransferWindow {
                window: WindowId(3),
                target: a,
                expected_members: None,
                retain_source_as_observer: true,
            },
        ],
        vec![
            x.clone(),
            InteractionDomainMutation::SetState {
                interaction_domain: a,
                state: InteractionDomainState::Paused,
            },
        ],
    ];
    for mutations in invalid {
        assert!(
            model
                .transact_workspace_handoff(ws, before.revision, &mutations)
                .is_err()
        );
        assert_eq!(model.snapshot(), before);
        assert!(!model.has_physical_delegations());
    }
    let valid = [x, y];
    assert!(
        model
            .transact_workspace_handoff(ws, before.revision - 1, &valid)
            .is_err()
    );
    assert!(!model.has_physical_delegations());
    model
        .transact_workspace_handoff(ws, before.revision, &valid)
        .unwrap();
    assert!(model.has_physical_delegations());
}

#[test]
fn workspace_reservation_covers_new_arrivals_until_last_reviewed_group_leaves() {
    let mut model = InteractionDomainModel::new();
    let mut placement = WorkspaceModel::new();
    let first = workspace(&mut placement, "DP-1", &[1, 2]);
    let second = workspace(&mut placement, "DP-2", &[3]);
    let third = workspace(&mut placement, "DP-3", &[4, 5]);
    let a = agent(&mut model);
    let b = agent(&mut model);
    for ids in [&[1][..], &[2], &[3], &[4, 5]] {
        group(&mut model, HUMAN_INTERACTION_DOMAIN, ids);
    }
    let handoff = [transfer(a, &[1]), transfer(a, &[2])];
    model
        .transact_workspace_handoff(
            placement.workspace(first).unwrap(),
            model.revision(),
            &handoff,
        )
        .unwrap();
    assert_eq!(
        model.transact_workspace_handoff(
            placement.workspace(first).unwrap(),
            model.revision(),
            &handoff
        ),
        Err(InteractionDomainError::WorkspaceReserved(first)),
    );
    model
        .transact_workspace_handoff(
            placement.workspace(second).unwrap(),
            model.revision(),
            &[transfer(b, &[3])],
        )
        .unwrap();
    let late = [transfer(b, &[4, 5])];
    model.validate_physical_handoff(&placement, &late).unwrap();
    placement.move_toplevel(WindowId(5), first);
    assert_eq!(placement.workspace_of(WindowId(4)), Some(third));
    assert!(model.seat_controls_window(HUMAN_SEAT, WindowId(5)));
    assert_eq!(
        model.validate_physical_handoff(&placement, &late),
        Err(InteractionDomainError::WorkspaceReserved(first))
    );
    let reclaim = [transfer(HUMAN_INTERACTION_DOMAIN, &[1])];
    model
        .validate_physical_handoff(&placement, &reclaim)
        .unwrap();
    model.transact(None, &reclaim).unwrap();
    assert!(model.validate_physical_handoff(&placement, &late).is_err());
    model.remove_window(WindowId(2)).unwrap();
    model.validate_physical_handoff(&placement, &late).unwrap();
    assert!(model.has_physical_delegations());
    assert!(!model.physical_input_permitted(WindowId(2), 2));
    model
        .revoke_interaction_domain(b, HUMAN_INTERACTION_DOMAIN)
        .unwrap();
    assert!(!model.has_physical_delegations());
    model.validate().unwrap();
}

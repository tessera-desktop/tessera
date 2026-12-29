---
id: ADR-0360
title: "Concurrent agent handoffs and physical workspace reservations"
status: accepted
date: 2026-12-28
scope: authority, ipc, wayland, runtime, mcp
superseded_by: null
negative_knowledge: true
---

# 0360. Concurrent agent handoffs and physical workspace reservations

- Status: Accepted
- Date: 2026-12-28
- Amends: [ADR-0125](0125-ipc-primitive-families-and-shared-ipc-client.md)
- Extends: [ADR-0299](0299-delegating-interaction-groups.md)
- Amends: [ADR-0317](0317-computer-use-scopes-and-desktop-handoff.md)

## Context and Problem Statement

An MCP host can start several copies of one configured connector. The first
copy used to lock the recovery record at connection time. Merely listing
tools could keep a second host from starting. Giving every process a new
credential would fragment pairings and lose crash recovery. Independent
credentials also do nothing to arbitrate control of the same physical seat.

A physical workspace can contain private mirrors, independent applications
and windows sharing a Wayland connection across workspace boundaries. A
workspace move can change this set without changing the authority revision.
Any design must preserve both the actual input group and the scope the
user reviewed.

## Decision Drivers

Allow parallel work with disjoint input authority. Preserve human reclaim,
bounded and observable transitions, explicit pairing, and recovery of private
work. Check the same resources for native IPC and MCP. Keep read access
subject to its own permissions.

## Considered Options

1. Serialize MCP hosts or allocate anonymous identities on contention.
2. Maintain a desktop, workspace and window intention-lock tree in a broker.
3. Derive conflicts at the compositor's existing commit point from the
   desktop reservation, physical group provenance and current membership.

## Decision Outcome

Adopt option 3. There are two independent lifetimes.

**Connector recovery.** A stable mode, instance and authenticated subject
identify one recoverable domain. `InteractionDomainSession::deferred` lets
peers inspect status without acquiring ownership or changing the record.
Only the managing process holds the nonblocking file lock. It releases it
on reset or exit. A busy tool returns a retryable error. A reader cannot
revoke a domain on exit. Separate stable instances support concurrent
managers. Physical screenshots occupy private, independently locked slots.

**Physical control.** The compositor frame thread orders all transfers,
desktop activation, input and reclaim. `InteractionDomainModel` records
groups transferred out of the human domain. It keeps the original
workspace reservation, when present, on the transferred groups. The
ordinary group controller remains the sole source of input routing.
Observer lists, labels and mirror placement never establish authority.

| Request | Conflicting reservations | Concurrent work |
| --- | --- | --- |
| Physical group | Desktop, same group, any reserved workspace containing a member | Disjoint groups, including siblings in an unreserved workspace |
| Physical workspace | Desktop, existing claim on that workspace, any group outside human control | Complete, disjoint groups elsewhere |
| Physical desktop | Active or paused reservation of another actor, any outstanding physical delegation | Independently controlled private domains |
| Private sandbox launch | Existing domain ownership and launch policy apply | Physical and other private seats |
| Observation | Existing per-resource observation grants apply | No additional writer reservation |

Protocol 53 adds `TransferWorkspace`. Its separate wire discriminant prevents
silent downgrade to a transaction lacking a reservation. The MCP
`physical-workspace:<id>` profile requests workspace metadata and group
transfer capabilities. It exposes neither global desktop control nor an
application launcher. The profile pins the bridge's target. IPC enforces the
authenticated capability ceiling, resource allowlists and subject ownership.
A bridge setting alone cannot confine another program holding the credential.

At commit, validate the reviewed revision and exact group member sets
against the actual workspace. Require 1–64 whole human-controlled groups
of at most 256 members each, one destination, read-only human mirrors and
no extra or repeated members. Commit the complete transaction or none.
Reject mixed workspaces containing private mirrors and groups spanning
workspaces. A single-group review can cover siblings across workspaces
when every member is permitted and none is reserved.

### Invariants & Behavioral Boundaries

- `DesktopLease::check_delegation` counts paused reservations. The frame
  thread checks for delegated groups again when redeeming consent, including
  resumption. A human handoff ends a conflicting desktop reservation.
- New independent windows in a reserved workspace stay under human control.
  Moving a window or mirror cannot expand a grant. Related dialogs follow
  the existing group. Every attempted transfer checks live placement.
- Group handoff through paired IPC binds control to the originating
  connection. A second connection using the same credential cannot drive
  that group or acquire another physical group on its seat. Direct agent
  reassignment and repeated transfers of one group in a batch are refused.
- Returning or closing the last claimed group releases its workspace.
  Pause retains the reservation. Revocation returns control to the human
  seat. Disconnect, actor expiry, removal of the principal, ceiling changes
  and withdrawal of transfer or input grants schedule physical returns.
  Trusted user transfers have no transport owner. Human reclaim always
  takes priority. Reclaim uses current group members in bounded batches
  before queued actor input and invalidates observations and captures.
- Private domains can survive EOF. A recovered domain cannot inherit
  physical control from a dead connection. Obtain a new review.

## Rejected Alternatives & Negative Knowledge

The previous installation-wide exclusion is useful for writing recovery
state. Acquiring it for discovery serializes idle readers. Random identities
on contention would turn an accidental duplicate into a new authorization
request. Silently adopting the first available domain risks taking over
unrelated work.

A literal IX/X tree needs a second membership index and lock migration
when a group spans workspaces. Private mirrors also give a group multiple
visual parents. The model already serializes control changes, so querying
the live groups provides intention-lock semantics without another lock
manager, blocking waits or lock upgrades. Granting future arrivals would
let moving a window expose an unreviewed application. A timer per window
would duplicate actor expiry and interrupt long tasks independently of
the authenticated session.

## Consequences

The default `workspace` connector retains its isolated seat. Physical
workspace handoff requires matching v53 endpoints and a separate pairing.
Preview can go stale during unrelated authority changes. Reobserve and
review again. There is no automatic retry or fairness queue. Disjoint
agents can work concurrently, but a shared authority revision still
invalidates observations after a topology change.

The authority tests in `interaction_domain::physical` cover reservation
lifetime and rollback. Wayland tests exercise live membership and seat
routing. The MCP stdio tests exercise simultaneous hosts, reviewed
workspace handoff and version refusal. See the
[bridge contract](../reference/tessera-mcp.md) and
[IPC reference](../reference/ipc.md) for operational details.

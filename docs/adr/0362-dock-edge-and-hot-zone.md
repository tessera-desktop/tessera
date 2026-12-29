---
id: ADR-0362
title: "One edge for the Dock and its hot zone"
status: accepted
date: 2026-12-28
scope: shell, settings, runtime, config
superseded_by: null
negative_knowledge: true
---

# 0362. One edge for the Dock and its hot zone

- Status: Accepted
- Date: 2026-12-28
- Amends: [ADR-0297](0297-shell-client-panel-role-and-supervision.md)
- Extends: [ADR-0254](0254-dual-channel-reachability-and-component-mounted-hot-zones.md)

## Context and problem statement

The shell saved its edge with the pinned applications. The compositor
independently resolved an explicit Dock hot zone. A summon could move the
Dock back to the hot zone, and a catalog refresh could return it to the
saved position. A drag also left the pointer trigger behind.

## Decision outcome

An explicit Dock binding owns the edge, including when Dock is the secondary
action. The Dock stays centered on that edge, horizontal at the top and
bottom and vertical on the sides. The trigger alone follows `at`. A shared
trigger moves with both actions and keeps the same offset and activation
method. The existing perimeter validator rejects a collision.

The shell seeds its local edge from `[dock].position` and keeps that fallback
in `dock_state.json` alongside its pins. With no explicit Dock binding, a
drag changes that fallback. Default zones follow it. An empty mapping stays
disabled and an explicit list without Dock stays without a Dock trigger.
Adding an explicit Dock binding suspends the fallback. Removing the binding
restores it. This requires no state migration or mirrored writes.

A completed bound drag submits `SettingsAction::SetHotZones` with the
revision and bindings from the same settings snapshot. The existing shell
scope includes `WriteSettingsHotZones`. Its command thread already handles
typed settings edits, lease expiry, transport errors and snapshot refresh.
The shell skips writes before the first revision or in a preview session.
Losing pointer focus while the button is down, dismissing the Dock or
receiving a newer bound revision cancels the gesture. After release the
shell restores the committed edge until a successful settings snapshot
supplies the new one.

The compositor checks session state, expected revision, pending display
previews and the full perimeter policy. The configuration worker checks
the file baseline before replacement and patches just the edge for a
single-edge move. Queue pressure, stale state and failed writes leave the
old position usable for a retry. The frame threads perform no new file
operations.

## Alternatives and consequences

Using the panel's `set_dock` report as a write request would mistake startup,
reconnects and visibility reports for edits. Mirroring two persistent
positions would require conflict resolution and coordinated writes. A
private Wayland request would duplicate the existing revisioned settings
path and its failure handling. The panel protocol, public IPC permissions
and on-disk schema remain unchanged.

Tests exercise interrupted drags, primary and secondary bindings, independent
offsets, local fallback, preserved TOML and external replacement during a
pending edit.

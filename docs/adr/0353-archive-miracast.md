---
id: ADR-0353
title: "Archive the Miracast sender"
status: accepted
date: 2026-12-26
scope: [runtime, packaging, desktop, settings, shell/dial, ipc]
superseded_by: null
negative_knowledge: true
---

# 0353. Archive the Miracast sender

- Status: Accepted
- Date: 2026-12-26
- Deciders: Tessera Maintainers
- Supersedes: [ADR-0188](0188-out-of-process-casting-and-discovery-service.md), [ADR-0191](0191-casting-p2p-belongs-to-the-system-wifi-authority.md), [ADR-0192](0192-first-party-miracast-caster.md), [ADR-0330](0330-miracast-video-policy.md), [ADR-0335](0335-live-capture-feedback.md), [ADR-0338](0338-optional-miracast-module.md)
- Amends: [ADR-0311](0311-functional-data-tree-crate-owned-assets-and-declarative-destdir-install.md), [ADR-0331](0331-miracast-capture-backpressure.md), [ADR-0332](0332-wireless-service-ownership.md), [ADR-0333](0333-live-miracast-output-control.md), [ADR-0334](0334-capture-stream-demand.md)
- Amends: [ADR-0239](0239-the-control-center-is-a-right-anchored-sheet.md)
- Amends: [ADR-0242](0242-networkmanager-owns-station-networking-behind-a-neutral-service.md)
- Amends: [ADR-0340](0340-unified-desktop-entry-and-context-contract.md)

## Context

The optional sender still required a separate build path, receiver controls,
a radio backend and an encoder. Successful local encoding and protocol tests
did not establish smooth playback on a receiver. Frame reuse under load and
unpredictable receiver behavior left the experience below the release bar.
Making the feature optional also left control entries visible in builds
that could never service them.

## Decision

Archive discovery, Wi-Fi Display negotiation, encoding, the receiver policy
and the sender UI together. Stop building, distributing and testing the
sender. Packaging supports `core` and `agent`. `all` selects both.

- **INV-ARCH-195**. The archived crates must stay outside the workspace
  and its dependency graph, including optional and test dependencies.
  `cargo xtask check-boundaries` checks both package names and dependencies.
- IPC 52 removes wireless display commands, the `ControlCast` capability,
  receiver snapshots, video settings and the five `cast.*` entries. Upgrade
  session binaries together. Clients should discover available operations
  with `ListEntries`. Old sender binaries cannot control the desktop.
- Schema 2 accepts legacy `[cast]` tables for upgrades. They have no effect.
  Editing other settings preserves these tables for rollback.
- [ADR-0186](0186-session-scoped-virtual-extend-outputs-and-offscreen-output-streaming.md) remains in force. Virtual outputs, capture pacing, privacy
  indicators, permission revocation and portal screen sharing have independent
  users. The existing `cast_streams` wire field counts virtual output streams.
  They never trigger discovery or expose a receiver button. Wi-Fi station
  management keeps its own provider selection and tests.

## Alternatives and consequences

Hiding the tile alone would leave unsupported commands and a second CI
configuration. Keeping an excluded source copy in the tree would separate
the old sender from the exact dependencies it was tested with. Retaining
the complete tagged revision keeps the fixtures and implementation together.
A future sender would need a new support decision and end-to-end evidence
from real receivers.

## Archive

The last release containing the optional implementation is `v0.0.136`
(`7a00de4742e2505cfec7432bbe494ea087194d09`). Read the historical material
without modifying the current checkout.

```sh
git show v0.0.136:docs/explanation/miracast-source.md
git show v0.0.136:docs/reference/tessera-cast.md
git show v0.0.136:docs/dev/guides/runbooks/miracast.md
git archive --format=tar.gz --prefix=tessera-0.0.136/ -o tessera-0.0.136.tar.gz v0.0.136
```

The full archive includes both crates, the test pattern, protocol fixtures,
radio tests, build configuration and matching IPC types. It receives no
maintenance or release qualification.

---
id: ADR-0361
title: "Mosaic design inputs and deliberate consent"
status: accepted
date: 2026-12-28
scope: design, shell, runtime/input, authentication
superseded_by: null
negative_knowledge: true
---

# 0361. Mosaic design inputs and deliberate consent

- Status: Accepted
- Date: 2026-12-28
- Extends: [ADR-0046](0046-design-system-crate.md), [ADR-0072](0072-desktop-preference-authority-and-toolkit-compatibility.md), [ADR-0351](0351-shared-interaction-policy.md)
- Amends: [ADR-0090](0090-native-capability-broker-and-stateless-mcp-edge.md), [ADR-0359](0359-session-polkit-agent.md)
- Retains: [ADR-0317](0317-computer-use-scopes-and-desktop-handoff.md)

## Context and problem statement

Arca, Sigil, the shell and the web gallery need common roles for colors,
geometry, assets and interaction states while retaining independent builds.
A visual change to a default action must agree with actual input routing.
In particular, a grant duration describes what an approval would mean.
Selecting a duration does not express consent.

## Decision outcome

Mosaic maintains the shared sources and reviewed reference designs.
`tessera-design` consumes a generated, versioned Rust module checked into
this repository. Update it with the Mosaic exporter and review the product
adapters together. No local checkout path, web runtime or live theme
download enters the compositor. Tessera owns preference resolution, roles
specific to compositing, policy and actual rendering. The portal exports
supported standard preferences at its existing runtime boundary.

Neutral fills distinguish selection from focus. Focus increases foreground
weight or icon emphasis as well as lifting the surface. High contrast can
introduce necessary outlines. Material belongs on eligible chrome. Body
content and credential surfaces remain solid. In high contrast or without
a usable backdrop, choose solid surfaces. Preserve the underlying preference.

### Trusted actions

- Ordinary consent starts on Cancel or Deny. Tab or reverse Tab moves
  between the two actions. Enter activates the focused action. Shortcuts
  carrying Control, Alt or Super cannot move focus to Allow.
- Runtime grants start at **Once**. Arrow keys or the radio group select
  the duration. Changing it returns focus to Deny. Only Allow commits it.
  Existing grant values, revocation and authority checks are unchanged.
- Starting or resuming desktop control requires a primary press and release
  inside Allow on the same presented request. Keyboard navigation cannot
  authorize a handoff. Escape cancels.
- Polkit review requires deliberate focus on Continue for keyboard approval.
  A change of identity clears it. Enter submits the current answer during
  an actual question. Polkit and its authentication backend own credential
  validation and authorization lifetime. The gallery never handles secrets.

The compositor routes each captured physical primary edge with its logical
position to the foremost participating pointer owner before frame merging.
A frame retains only the last cursor position and cannot establish where
either edge occurred. Trusted controls discard stale edges on opening and
relayout, and cannot grant through clipped or absent buttons. Motion,
hover, a synthetic cursor and an isolated release cannot prove a click.

## Alternatives and consequences

A toolkit dependency would couple the web gallery and independent clients
to compositor releases. The checked-in module instead costs an explicit
upgrade and comparison step. Painting one button per grant lifetime made
the duration itself actionable, obscured the safe default and penalized
long translations. A single radio group with equally sized action buttons
keeps scope and approval separate. Rejecting every same-frame click would
also discard legitimate fast clicks.

Headless tests cover forward and reverse focus, first layout, short outputs,
duration selection, identity changes and both directions of a crossing click.
The nested Wayland MCP scenarios exercise deliberate pairing and grants,
then verify the separate physical handoff contract.

---
id: ADR-0352
title: "Role-specific cursor themes and automatic foreground selection"
status: accepted
date: 2026-12-26
scope: assets, desktop, compositor, shell
superseded_by: null
negative_knowledge: true
---

# 0352. Role-specific cursor themes and automatic foreground selection

- Status: Accepted
- Date: 2026-12-26
- Amends [0150](0150-standard-xdg-cursors-and-unified-asset-pipeline-for-agent-feedback.md)

## Context and Problem Statement

On a fresh desktop, resolving the external theme named `default` makes the
physical pointer depend on installed files. A fixed light fallback also
ignores changes in shell appearance. The agent must remain identifiable
when both pointers are visible at 24 pixels, including over applications
that request the same cursor shape on both seats.

## Decision Outcome

Use `tessera-user` as the automatic preference. Resolve it in the compositor
to the embedded foreground appropriate for the shell scheme. Preserve
explicit selections, including the XDG theme named `default`. Apply the
same automatic fallback for shapes missing from external themes.

Reserve the two embedded agent themes for observer feedback. The shell
selects between their uploaded sprites on each draw. An action can
temporarily replace the requested shape and expand a separate localized
AI tag. The [cursor specification](../dev/design/foundations/cursors.md)
owns artwork, timing and the review sheets.

### Invariants & Behavioral Boundaries

- A foreground change preserves each hotspot. A stationary physical
  cursor must refresh when the resolved pixels change.
- Both families cover the XDG shape set independently. Neither bundled
  agent theme participates in the human inheritance chain.
- Agent feedback uses a center hotspot. It consumes activity without
  moving the physical pointer or changing either seat's requested shape.
  Directed domain capture continues to exclude observer feedback.

## Rejected Alternatives & Negative Knowledge

### Rewrite existing theme names on startup

An explicit `default` may select a working theme through XDG inheritance.
Writing a concrete foreground back to settings would also disable automatic
switching on subsequent appearance changes.

### Keep bitmap copies next to embedded SVGs

Artist-provided PNGs have precedence in external themes. The same rule
let stale bundled PNGs hide vector revisions. Ship the original vectors
alone and rasterize through the shared asset library.

### Draw the actor name inside each cursor

At small sizes the letters compete with the target and operation. An
external tag leaves the center open and has room for translated verbs.

## Consequences

Both roles work without installing cursor files. The human cache keys
images by shape and raster size and invalidates on preference changes.
Both agent foregrounds occupy GPU memory for the shell's lifetime. The
client cursor surface protocol and host cursors in nested sessions keep
their existing ownership.

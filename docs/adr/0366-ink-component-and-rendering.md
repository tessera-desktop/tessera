---
id: ADR-0366
title: "Ink component and shared stroke rendering"
status: draft
date: 2027-01-01
scope: shell/ink, runtime/presentation, dev/previews
superseded_by: null
negative_knowledge: true
---

# 0366. Ink component and shared stroke rendering

- Status: Draft
- Date: 2027-01-01
- Amends: [ADR-0349](0349-modular-shell-chrome-crates-and-component-previews.md)
- Related: [ADR-0316](0316-live-screen-annotation-glass.md), [ADR-0356](0356-workspace-preview-entry-points.md)

## Context and Problem Statement

The Ink preview mounted the real toolbar and text fields, but only the
compositor could draw vector marks. Dragging the pen changed the model
without putting a line on the preview canvas.

## Decision Drivers

- Keep interactive and exported stroke geometry consistent with the desktop.
- Preserve compositor ownership of input, plane selection and trusted UI.
- Allow Ink to build and run independently of prompts and other overlays.

## Decision Outcome

Move the component, toolbar, stroke renderer, tests and `ink-preview` into
`tessera-shell-ink`. The compositor calls `Ink::draw_strokes` on its Primary
canvas before shell submission. The example uses the same method via
`PreviewApp::draw_underlay` in both the Wayland and offline PNG paths.
The shell then draws text and controls above the strokes.

### Invariants & Behavioral Boundaries

The compositor owns desktop authorization, input routing, output placement
and damage tracking. The component accepts a canvas and scale. The preview
harness has no dependency on Ink. Fixtures stay in the example.

## Consequences

Ink changes have a smaller build scope. The compositor now registers one
more component crate, and both preview backends must preserve draw order
and scale when submitting a frame.

## Rejected Alternatives & Negative Knowledge

A preview-only renderer could drift on curves, transparency and arrowheads.
Linking the compositor into the preview would pull in the desktop runtime.
Keeping the shared renderer in the existing compositor chrome crate would
still rebuild the trusted prompts and scene overlays for each Ink change.

## Verification

`cargo xtask check-boundaries` checks component isolation and the development
dependency on the preview harness. Run `cargo test -p tessera-shell-ink`
and compare the [interactive and exported demos](../dev/guides/verification/previews/shell.md#ink).

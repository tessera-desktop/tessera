# Cursors

Status: **Adopted**.

Tessera gives the person a rounded pointer and marks the agent's target
with an open focus frame. Both roles have light and dark foregrounds.
Their silhouettes and hotspots identify who is acting even in grayscale.

## Pointer behavior

Keep the pointer stable as it crosses ordinary controls. Change shape when the
operation changes. The control itself provides [state feedback](../surfaces.md#interaction-hierarchy).

| Operation | XDG shape | Examples |
|-----------|-----------|----------|
| Choose or activate | `default` | Buttons, switches, result rows, workspace targets, menu items, clear buttons |
| Follow an explicit link | `pointer` | A link inside a paragraph |
| Edit text | `text` | The editable part of Pivot search, a Settings field, the Ink text tool |
| Pick coordinates | `crosshair` | Aperture region selection, including the staged region, pixel sampling, drawing |
| Manipulate an object | `grab` or `grabbing` | A rotatable device preview or an active drag |
| Resize or reject an operation | Corresponding resize shape or `not-allowed` | A resize edge or a protected target |

Call `tessera_design::interaction::configure_cursors` before building
controls. Optics applies `CursorPolicy::Arrow` to ordinary controls and
preserves the hand for link buttons. Use a viewport cursor for a tool
inside a canvas and a frame hint for an active drag.

A component that owns pointer input can override the current hint.
Otherwise Shell, Settings and the preview inspector translate the full
Optics hint through `CursorShape::from`. A hidden pointer stays hidden
until a visible shape takes over. Wayland clients use the pointer-enter
serial for both changes and reapply the shape on re-entry. When chrome
releases the pointer, the focused client's cursor takes over.

## Visual language

| Foreground | Physical seat | Agent feedback |
|---|---|---|
| Light, on a dark desktop | `tessera-user-light` · white with an ink edge | `tessera-ai-light` · lavender with a deep violet edge |
| Dark, on a light desktop | `tessera-user-dark` · ink with a white edge | `tessera-ai-dark` · violet with a white edge |

Use a compact, rounded arrow with no stem or trail for the default human
pointer. The tip is the active point. Keep the hands, text caret and
directional controls familiar. Preserve their individual hotspots.

The agent's default shape has four open corners around the active point.
Leave the target visible. Keep the letters **AI** outside the shape in a
small tag that flips at the display edges. Use a distinct set of glyphs for
application shapes such as text, link, resize and grab. All use the same
center hotspot. Changing operation or foreground keeps the target fixed.

![User and agent cursor silhouettes in both foregrounds](cursors-preview.svg)

## Operation feedback

The tag expands briefly to name an action in the shell language. A click
uses a common landing mark and identifies the button in the tag. Scrolling
uses one of four direction marks. Click and scroll indications last up to
450 ms. Drag uses the grabbing glyph, and keyboard input uses the text glyph
for up to 1.6 s. The requested application shape resumes after the action.
Reduced motion suppresses the animated click response.

![Agent operation glyphs and separate AI tags](agent-actions-preview.svg)

A successful direct text commit reports keyboard activity without copying
the committed text into the feedback event. Use the last known pointer in
the same window when available. With no pointer, show the operation on the
mirror label or a standalone tag for desktop control. A pointer location
does not establish the bounds of an input field.

The window mask, domain label and keycast remain separate feedback. The
agent overlay belongs to the observer's desktop and stays outside directed
domain captures. It never sets the physical pointer.

## Resource and runtime ownership

The four original MIT-licensed themes in
`crates/tessera-assets/assets/cursors/` contain `index.theme` and
`cursors/<name>.svg`. They ship with the binary. Keep standard XDG names
and X11 aliases together. Stamp each SVG root with `data-hotspot-x` and
`data-hotspot-y` in its 24-unit viewBox. The human arrow uses `(6, 2.625)`
and agent shapes use `(12, 12)`. Bundled SVGs are the only artwork source.
A sibling PNG would override edits to the vector.

- The compositor's `CursorCache` resolves [UI preferences](../../../reference/config.md#ui).
  The default `tessera-user` follows appearance. Explicit foregrounds pin
  the variant and legacy `Tessera` selects light. External themes retain
  XDG inheritance and PNG overrides. Missing shapes use the automatic
  human fallback. The cache keys each shape by its rasterized pixel size
  and resets on a theme, size or scheme change.
- Shell's `AgentFeedback` uploads both agent variants from embedded SVGs and
  chooses the foreground at draw time. Each has 36 application shapes and
  five additional glyphs for click and scrolling. The design palette owns
  the tag and ripple colours. No human theme or installed file supplies
  agent imagery.

## Verification

Review the two contact sheets when changing the artwork. Compare the roles
at 24, 32 and 48 pixels over mixed content. Check pointer tip alignment,
center alignment, and foreground changes while the cursor is stationary.
Exercise a click, scroll, drag, text commit and return to rest near the
screen edges. Check both the new and previous tag locations for stale pixels.

## Record lifecycle

This page is the living design and resource-ownership specification. Update
it and its contact sheet alongside implementation changes; Git preserves
previous revisions. Routine visual revisions do not require an ADR or an
archive copy. A future change to cursor resolution, ownership, or capture
boundaries must be evaluated against the architecture significance test.
The original SVG/fallback and MIT-art decisions remain recorded in
[ADR-0070](../../../adr/0070-svg-cursors-with-bundled-bibata-fallback.md) and
[ADR-0122](../../../adr/0122-original-mit-cursor-theme-replaces-bibata.md).
[ADR-0352](../../../adr/0352-role-specific-cursor-themes.md) defines the
current theme resolution and role boundaries.

Return to [Assets](assets.md) or [Foundations](index.md).

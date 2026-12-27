# Surfaces

Chrome surfaces pick one semantic `SurfaceRole` each. Every role resolves
through the active `Design` snapshot in `tessera-design`
(ADR-0046, ADR-0252, ADR-0253) to a fill, an edge policy, a corner radius, and
a scheme-tuned analytic elevation shadow. Components consume roles through
`materials::surface`, `materials::popover`, `materials::canvas_panel`, and
`materials::place_floating` instead of hard-coding borders or fills.

## Role selection

| Role | When to use |
|------|-------------|
| `ProminentPanel` | The panel that owns attention: prompts, the app picker, the pivot |
| `FloatingPanel` | Panels that carry content: Reel, Dock live previews |
| `Menu` | Text-bearing transient surfaces: the app context menu |
| `Tooltip` | A one-line name bubble anchored to an owner |
| `Dock` | The Dock bar and its collapsed capsule |
| `Chip` | Compact floating status pills |
| `Tile` | A cell on a panel canvas |

Do not improvise new bodies per component. If none of the rows fits, extend
`tessera-design` with a semantic role and document it here.

Selection markers are not surfaces. A region selection, window highlight, or
other marquee over pixels the user is about to capture never takes a body at
all: no fill, no halo, no rounded corners. It is a square-cornered border over
untouched content, because the preview must show exactly what the capture will
include. Rounding corners the capture actually keeps reads as a floating surface
rather than a tool. Optical instruments are the exception — the pixel-picking
loupe frames a reading, so it keeps a rounded body.

## Surface tokens (dark appearance, `Material::Opaque`)

| Token | Value | Used by |
|-------|-------|---------|
| `panel_surface` | rgb(30, 30, 34), alpha 255 | Floating and prominent panel bodies (material scales alpha) |
| `panel_border` | white, alpha 26, 1 px | Subtle hairline rim in `Translucent` / `Frosted` only (borderless in `Opaque` & `LiquidGlass`) |
| `high_contrast_border` | rgb(132, 132, 140), alpha 255, 1 px | Explicit floating-body boundary under `Contrast::High` |
| `popover_surface` | rgb(44, 44, 46), alpha 255 | Menu and popover bodies over arbitrary content |
| `popover_border` | white, alpha 34, 1 px | Subtle popover rim in `Translucent` / `Frosted` only |
| `card_surface` | white, alpha 14 | Card and tile fill on panels and the Dock |
| `shadow_ink` | black, alpha 255 | Analytic elevation shadow beneath a floating body |
| `radii.panel_lg` | 18 px | Shared outer radius for Dock, Dial, Pivot, preview, and Reel panels |
| `interaction.row.tint(PointerState::Hover)` | white, alpha 4 | Immediate pointer feedback inside a body |
| `interaction.row.tint(PointerState::Press)` | white, alpha 7 | Acknowledgement on press |
| `interaction.current` | white, alpha 11 | Current item inside the parent body |
| `preview.inactive_content_brightness` | 0.74 | Opaque brightness for nonfocused preview siblings |
| `preview.focused` | scale 1.0, lift 0 px | Stationary focus inside an anchored preview panel |
| `preview.staged` | scale 1.06, lift 7 px | Restrained foreground staging in Reel |
| `DialColors::background` | rgb(18, 18, 20), alpha 255 | Dial dark grouped background |
| `DialColors::surface` | rgb(30, 30, 34), alpha 255 | Dial dark elevated cards |
| `DialColors::surface_recessed` | rgb(20, 20, 23), alpha 255 | Dial dark recessed tiles and wells (borderless in normal contrast) |
| `DialColors::border` | white, alpha 26 (normal) / rgb(132, 132, 140) (high contrast) | Dial rim (`Translucent`/`Frosted`) or high-contrast edge |
| `DialColors::accent` | rgb(10, 132, 255) | Dial active controls, sliders, and gauges |
| `DialColors::selection_surface` | rgb(24, 55, 86), alpha 255 | Dial dark selected surface |

The light Dial appearance maps the same roles to
`rgb(242, 242, 247)` for the grouped background, opaque white (`rgb(255, 255, 255)`)
elevated cards, `rgb(240, 240, 244)` recessed borderless tiles, dark text, and
`rgb(0, 122, 255)` for the accent.

## Surface roles

A role names where a surface sits in the hierarchy, never how expensive a body it
wears. Roles vary in elevation shadow, corner radius, and body fill; shadow alpha
is deeper in dark appearance so dark solid surfaces float cleanly off dark windows.

| Role | Dark alpha | Light alpha | Blur | Y offset | Use |
|------|------------|-------------|------|----------|-----|
| `Chip` | 0.28 | 0.16 | 6 px | 3 px | Skylight moments and card, `PrivacyIndicator` capsule, loupe |
| `Tooltip` | 0.26 | 0.16 | 10 px | 5 px | Dock and Dial hover labels |
| `Menu` | 0.36 | 0.20 | 18 px | 8 px | Text-bearing transient surfaces: context menus, tray popovers |
| `FloatingPanel` | 0.36 | 0.20 | 18 px | 8 px | Dial cards, Dock live previews, Reel |
| `ProminentPanel` | 0.42 | 0.24 | 22 px | 10 px | Modal prompts, app picker, and Pivot |
| `Dock` | 0.38 | 0.22 | 18 px | 3 px | The resting Dock; morphing scales blur and offset with its body |
| `Tile` | 0.00 | 0.00 | — | — | A reading or control cell sitting on a panel or the Dock body |

`Menu` is the legibility role: it takes the palette's highest-opacity body in
every material (`255` opaque, `230–236` translucent, `214–222` frosted,
`196–208` liquid glass) because it floats over arbitrary application content
and carries text.

The current role-to-component mapping:

| Component | Role |
|-----------|------|
| App context menu | `Menu` |
| Dock bar and collapsed capsule | `Dock` |
| Dock hover surface | `Tooltip`, or `FloatingPanel` when it hosts live previews |
| Reel | `FloatingPanel` |
| Skylight (moments & card) and `PrivacyIndicator` | `Chip` |
| Modal prompts and app picker | `ProminentPanel` |
| Pivot | `ProminentPanel` |

## Layering rules

- `Opaque` (solid) and `LiquidGlass` floating chrome carry **no UI border** in
  normal contrast: solid bodies separate through analytic elevation shadows and
  tonal lift, while `LiquidGlass` renders its own directional optical rim in
  shader.
- `Translucent` and `Frosted` carry a quiet `1 px` hairline rim because neither
  draws a shader edge. `Contrast::High` restores strong `1 px` borders across
  all floating chrome and nested tiles.
- Nested tiles share the [edge policy](foundations/shape-and-border.md).
  Dial, Settings, preview drawers and prompt fields use tone and spacing
  for grouping in normal contrast. Settings keeps its opaque canvas even
  when the desktop uses glass.
- Every floating chrome body — including context menus and tray popovers — is
  placed with `materials::place_floating`, which attaches its analytic shadow
  and reports its backdrop geometry in one call.
- Toast and reading text uses the product text colors at full strength.

## Interaction hierarchy

A [default arrow](foundations/cursors.md#pointer-behavior) stays still in
shape while feedback appears at the target. Keep the hit box, label position
and geometry stable. Use one neutral fill per row and leave the current row
identifiable when the pointer moves elsewhere.

| State | Dark alpha | Light alpha | Meaning |
|-------|------------|-------------|---------|
| Rest | 0 | 0 | The row shows its parent surface |
| Hover | 4 | 14 | The pointer can act here |
| Press | 7 | 24 | The control received input |
| Current | 11 | 36 | Pivot's Enter target, the active menu item or the current Settings page |
| Keyboard focus | Separate indicator | Separate indicator | A ring, caret or active row marks the next keyboard target |

These are 8-bit alpha values for white in dark mode and dark ink in light
mode. Linear-light blending makes a small white overlay particularly visible
on dark surfaces. [ADR-0351](../../adr/0351-shared-interaction-policy.md)
assigns feedback to `Design.interaction`. Each component supplies the
target and its semantic state.

| Target | How to apply the policy |
|--------|-------------------------|
| Optics row | Use `row_style(current)` on the pressable and paint `interaction.current` once when selected. The adapter compensates for the Optics hover multiplier. |
| Hand-drawn row | Use `row_overlay(frame, id, current, state)` with a stable scoped ID. Paint the current indicator separately. |
| Solid action | Use `SettingsColors::button_style` or the shared modal button renderer. Both draw the same neutral or primary tones. |
| Inline action | Use `icon_style()` and read `interaction::Progress::from(f.response())` before building children. Change the foreground inside the original hit area. |
| Text input | Use `field_style()` for Optics fields and `interaction.focus` for a manual focus indicator. |
| Standalone switch | Use `SettingsColors::switch_style()`. The native knob and track show the state. Suppress the rectangular row wash outside the pill. |

- When the pointer crosses the current row, keep its existing fill. In Pivot
  the return hint follows keyboard navigation. In Settings the current page
  keeps its heavier label while another row can receive a keyboard ring.
- A menu follows the pointer when it moves the active command, so the active
  row gets the current fill. Only one command in that menu is the Enter target.
- Solid buttons use the theme's opaque control tones. Inline actions may
  change only the glyph. Reserve accent for primary actions, meaningful
  on/off states and keyboard indicators. Disabled controls stay still.
- Check both schemes with the pointer on a different row from the current
  one, then on the same row. Check keyboard traversal, high contrast and
  reduced motion. Verify translucent surfaces over varied backdrops.

Run `cargo run --locked -p xtask -- check-boundaries` for source checks and
`cargo test --locked -p tessera-tests --test interaction` for rendered rows.
The latter compares the local resting surface with the pixels after input.

The Dock live-preview panel and Reel use this exact contract,
including the shared control and panel radii. Client pixels, subsurfaces, and
popups belonging to one preview are all composited through the same
`control`-radius clip, so the content and interaction geometry have one
silhouette. Selection moves between cards *inside* their one parent body.
Components must not reinterpret selection as a blue-white border, a nested
floating body, or an opaque fill.

Preview visibility and preview hierarchy are independent. Opacity is reserved
for opening and closing the complete panel; it must not de-emphasize sibling
preview pixels, because translucent client content blends with the panel below
and appears washed out. Use the shared brightness token instead.

## Preview anatomy

A preview group is one `FloatingPanel` body. Each card is ordinary content inside
that parent, never a nested body. The card's outer rectangle includes its live
preview and label and is the authoritative pointer and selection target. The
preview rectangle alone clips the live client surface with `radii.control`.

The `Focused` selection treatment leaves card geometry stationary. The `Staged`
treatment adds the shared scale and upward lift for presentations such as
Reel. Both treatments retain the same neutral selected
wash and sibling-brightness policy. Staging changes geometry, not the hierarchy.

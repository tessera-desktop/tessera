# Shape and Border

Status: **Adopted** for shared radii and strokes; keyboard focus treatment is
partial.

Shape communicates hierarchy and hit geometry. A visible silhouette, its
clip, and its interaction bounds use the same semantic role unless the
component explicitly provides a larger invisible target.

## Radius roles

The current `Radii` snapshot is scheme-invariant.

| Token | Logical radius | Typical use |
|------|----------------|-------------|
| `menu_item` | 7 px | Compact menu rows |
| `popover` | 12 px | Frosted popover bodies |
| `control` | 12 px | Controls and live-preview clips |
| `card` | 16 px | Content cards |
| `chip` | 16 px | Compact floating status pills |
| `panel_lg` | 18 px | Large floating panels (Dock, Dial, Pivot, Reel) |
| `cell` | 22 px | Large cells and grouped controls |
| `application` | 24 px | Application-level surfaces |
| `scrollbar` | 2.5 px | Scrollbar thumb |

Use a role token instead of choosing the nearest number. If an element has no
matching role, keep its radius local until multiple components establish a
shared meaning.

## Stroke roles

`Strokes::hairline` is 1 logical px and `Strokes::scrollbar` is 5 logical px.
A hairline still resolves at the physical output scale; it must not disappear
or become uneven after rasterization.

Borders are **not** a default decoration on modern solid chrome. Edge
treatment follows one pure policy on `(Material, Contrast)` in
`tessera-design`:

- **`Opaque` (Normal contrast):** Borderless (`0 px`). Solid floating chrome
  (Dock, Dial, Pivot, menus, popovers, toasts) separates from the
  desktop through scheme-tuned analytic elevation shadows and tonal lift, never
  a wireframe outline.
- **`LiquidGlass` (Normal contrast):** Borderless in UI (`0 px`). The GPU
  liquid-glass shader renders its own directional `rim_light` and
  `ambient_fresnel`; a flat UI stroke would clash with that optical rim.
- **`Translucent` and `Frosted` (Normal contrast):** Quiet `1 px` hairline rim.
  Neither material renders an optical shader edge, so a subtle low-alpha
  hairline keeps the cut edge crisp over arbitrary content.
- **`Contrast::High` (any material; capped to `Opaque`):** Explicit high-contrast
  `1 px` borders on floating bodies and nested controls.
- **Nested surfaces** use `SurfaceRole::Tile` regardless of the outer
  material. In normal contrast, separate content with spacing, tonal steps
  and concentric radii. Dial tiles, Settings groups, preview controls and
  prompt fields share this rule. In high contrast, draw the tile edge and
  inset any row separators equally on both sides.

Use the fewest boundaries needed to explain the interaction. A group fill
and aligned labels already show which controls belong together. Keep
keyboard focus, errors, empty checkboxes and precision selections visible
independently of the resting edge.

## Geometry rules

- Keep nested shapes concentric. Inner radii follow the outer radius and
  inset instead of introducing unrelated curves.
- Use one authoritative rounded geometry for paint, clip, hit testing, and
  optical focus.
- Do not add an outline merely to indicate hover or selection inside glass.
- Reserve rings for semantic focus, identity, progress, or status roles.
- Test very small shapes after output scaling; a nominal radius may collapse
  into a capsule or disc and should do so intentionally.

## Focus gap

Glass selection and keyboard focus are distinct. The current neutral glass
focus field is adopted for structural selection, but a complete cross-surface
keyboard focus indicator is not yet centralized. New components must still
provide a visible keyboard focus state and document how it remains distinct
from selection and validation.

See [Surfaces](../surfaces.md) for silhouette and surface-role rules and
[Accessibility](../guidelines/accessibility.md) for focus requirements.

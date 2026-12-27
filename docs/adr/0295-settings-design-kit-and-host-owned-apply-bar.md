---
id: ADR-0295
title: "Settings Design Kit and Host-Owned Apply Bar"
status: accepted
date: 2026-12-07
scope: apps/settings
superseded_by: null
negative_knowledge: true
---

# 0295. Settings Design Kit and Host-Owned Apply Bar

- Status: Accepted
- Date: 2026-12-07
- Note (2026-12-27): The host now draws text-only page headings. Icons belong to navigation only. The display picker appears only for multiple outputs and marks the edited output with a check.
- Amendment (2026-12-27) — Settings groups and controls follow the
  [shared tile edge policy](../dev/design/foundations/shape-and-border.md).
  Normal contrast uses tonal grouping. High contrast restores opaque
  outlines and inset rules. This supersedes the permanent hairlines in
  the original plane treatment below.

## Context

Every Settings page laid itself out by hand. Pages picked their own sizes,
paddings and headings. Some drew a title and some did not. Accessibility
shipped hard-coded English. Each explicit-apply page (Display, Power,
Appearance) placed its own Apply and Reset buttons at the bottom of a long
scroll, so the user could not see whether an edit was pending. Validation ran
only after Apply was pressed.

The Optics showcase design system (`examples/showcase/common/design.h`)
already defines the visual language Settings should speak: an 8 px spacing
scale, one type ramp, a tonal plane hierarchy, hairline-bordered cards, and a
page column capped at a reading measure.

## Decision

1. **Tokens in `tessera-design`.** Visual styling is a design specification
   (`docs/dev/standards/invariants.md`). The Settings color planes (`SettingsColors`,
   with literals in `colors.rs` like every product color), navigation symbols
   (`Glyph`), metrics (`SettingsMetrics`), and theme builder live in
   `tessera-design`. Type sizes come from the product `TypeScale`.
2. **One kit.** `tessera-settings/src/kit` turns those tokens into the only
   page vocabulary. Pages describe groups of rows (switch, menu, segmented,
   slider, field, value, note), callouts, and empty states. Each group and
   each row is its own id scope. Callouts, sliders, and menus take spec
   structs.
3. **Planes, not overlays.** One ramp, mirrored between schemes: canvas <
   rail < card < control < elevated. Washes, borders, and dividers are opaque
   colors precomputed against their surface, because Optics blends in linear
   light, where a small alpha reads much stronger than the same alpha in
   sRGB. High contrast (either `Contrast::High` or the accessibility
   high-contrast switch, as the compositor treats them) strengthens every
   edge and secondary text tone.
4. **Toolkit patterns, not hand-rolled controls.** Menus are optics-ui's
   `ComboBox`: disclosure semantics with expanded state, arrow keys,
   Return/Space, Escape and click-outside dismissal, menu and menu-item roles
   with the selection exposed, and exact placement below the trigger. The kit
   only themes it. Switches, sliders, and fields keep a real disabled state
   and are named after their row (title as name, subtitle as description,
   slider reading as value) through `optics_ui_a11y`.
5. **Text scale.** optics-ui scales fonts but deliberately not explicit
   geometry. Every text-holding height, width, and gutter goes through
   `Kit::scaled`. A row whose control would crowd its title stacks the
   control beneath it. A segmented control that cannot show its labels whole
   becomes a menu.

   Slider rows measure the localized title and reserve a stable reading
   column beside the track. This keeps the pointer mapping fixed as values
   change. Preset menus use the same layout. When the track would shrink
   below 144 logical pixels, the track and reading move below the label
   together. Range hints remain available on hover and in the accessible
   description.
6. **The host draws the page frame.** The heading contains the title and
   summary. The host places connection notices above the module content.
   Modules choose a vector symbol from the shared [chrome icon
   registry](0262-tessera-owns-backdrop-materials-scene-runtime-and-chrome-glyphs.md).
   Sidebar and search rows paint the same 18 px symbol directly on the row.
   The resting symbol uses secondary text ink. Selection and high contrast
   use primary text ink. This keeps color available for draft and error
   indicators. Labels provide the accessible names and the entire row is
   one target. A neutral row fill marks the current page.

   In the wide sidebar, 16 logical pixels separate categories. The icon
   and label identify each destination without repeating category headings.
   Exact localized category names remain searchable. Search results form a
   single list in registry order. Below 640 px a compact text menu keeps
   the same page order. Appearance opens by default, and deep links take
   precedence.

   Settings owns integrated client-side window controls in the existing
   sidebar heading or compact navigation row. It leaves `xdg-decoration`
   unbound. Negotiating even a client preference allowed a compositor to
   select borderless server ownership and hide every visible window action.
   [ADR-0063](0063-compositor-owned-borderless-decoration-policy.md) still
   governs clients that negotiate decorations. Settings honors advertised
   window capabilities and fullscreen state. Its Wayland adapter owns move
   and resize grabs and dispatches minimize, maximize and restore requests.
7. **The host owns apply.** Explicit modules report `draft_state()` and
   implement `apply()` and `revert()`. Dirty and invalid drafts get a fixed
   footer outside the scroll area. It shares the page background and column
   edges, so no card shadow or overlay obscures the last row. The sidebar
   keeps the draft dot. The footer pairs a short status with Revert and
   Apply, stacking only when the translated text needs more room. Invalid
   drafts show the reason and disable Apply. Clean drafts and intermediate
   edits omit the footer.
   - Whether anything is pending is a **diff** against the authoritative
     settings, not a flag: editing a value and editing it back leaves nothing
     to apply. A separate "touched" flag only decides whether a newer
     snapshot may replace the draft. The decision uses the settings the draft
     was edited from.
   - Display edits one output at a time (the outbox keeps only the newest
     `SetDisplay`), so while one output has unapplied edits the picker locks
     the others instead of discarding the draft.
8. **Escape order.** An open menu is the innermost transient and takes Escape
   before the search field does.
9. **Glyph budget (revised 2026-12-27).** Optics caches icon masks at
   device-pixel sizes. The pinned Optics revision `533f40b` has a shared
   render plan capacity of 1024 accesses. A plan access count alone cannot
   predict how many icons fit. The regression test
   `full_sidebar_and_open_menu_submit_in_one_gpu_pass` exercises a complete
   Settings frame with the material menu open on a Vulkan device. Repeat
   the [manual check](../dev/guides/verification/previews/settings.md)
   when changing glyphs or upgrading Optics.

## Appearance editor amendment (2026-12-27)

Appearance owns the desktop preferences and wallpaper editors. Each follows
new snapshots independently while clean. One Apply bar validates both
drafts and queues only changed settings, preferences first, with consecutive
revisions. The IPC operations can succeed or fail separately. Revert resets
both editors. The old wallpaper route resolves to Appearance.

The picker pairs both variants on each card. It includes shipped presets,
validated user themes and the active palette supplied by the compositor.
Saving a named copy creates an independent asset under the user themes
directory. The Settings application publishes that file without replacement
after layout, using the schema and contrast rules from `tessera-theme`.
Preview hosts keep additions in memory. Apply still sends only the theme
identifier through the desktop preferences transaction. Revert changes the
selection and leaves saved assets available. Both variants come from the
same theme definition. Dark and Light select a variant. Older System values
display the desktop's dark fallback and survive unrelated edits.

The theme owns its accent. Switching to another palette clears the outgoing
override. Returning to the original palette before Apply restores it.
Accessibility owns the high-contrast switch, including disabling an older
explicit High preference. The Appearance draft follows accessibility updates
so applying it cannot undo a newer accessibility change.

Settings snapshots carry the platform power state and aggregated battery
reading. The system power probe distinguishes a present system battery
from peripheral batteries and external power. It republishes changes even
when the material ceiling stays the same. Appearance, Sound and Power
Management use this shared capability and preserve hidden settings.
The preview starts on the actual source and follows plug changes. A
manual preview selection only changes the simulated source. The preview
uses the shared material ceilings for battery, low charge and power saver.

A module can supply a fixed header above the scrolling controls. Appearance
uses it for one desktop preview. The wallpaper engine supplies the live
background. The application renders a transparent window, panel, pointer
and Dock layer off-thread when their inputs change. Simulated battery
power affects only the preview. The compositor owns live optical effects
and power ceilings under
[ADR-0252](0252-chrome-materials-are-one-swappable-shell-wide-choice.md).
The application discovers local assets at startup. Modules receive a
catalog and never scan directories during layout. Keep unknown configured
values selectable so editing another field cannot replace them.
Fontconfig supplies the family catalog. Optics owns the anchored searchable
popup, keyboard focus, filtering and virtualized result rows. Settings maps
the original item index back to a family or theme. The popup occupies no
page layout space. A worker extracts the two sample glyphs as vector paths
so a long list does not consume a registered text family per entry. Missing
outlines leave the family selectable by name. Separate point-size menus preserve
custom sizes and leave configured style and fallback names intact when only
the size changes. Scale and cursor size pair a slider with common values.
The wallpaper picker uses the desktop portal and shows the filename. Keep
image and video selections separate during editing. Only the active mode
and its source enter the wallpaper transaction.

## Consequences

- Pages are shorter and uniform, and a new page cannot drift from the visual
  system without going through the kit and the tokens.
- A pending edit is always visible, can always be reverted, and disappears
  when edited back.
- Host tests drive the presented accessibility tree headlessly. They cover
  unique widget ids and named controls on every page, in both schemes and at
  both widths. They also cover menu placement and keyboard use, text-scale
  growth, high contrast, Escape order, the display picker lock, and
  apply/revert through the bar.

## Negative Knowledge

- **Colored navigation tiles.** Twelve independently colored backgrounds
  competed with the row selection and the form. At small sizes each tile
  also reduced the space available for the symbol. The silhouette and label
  now identify the destination in every theme.
- **Historical icon limit (resolved).** A tinted glyph per page, as a wide rail and
  later as the compact icon rail. With the page tile and a `ComboBox` open,
  the frame needed 10–11 icon masks and failed to render. The baseline had
  nine.
- **Translucent hairlines and selection washes** (5–12 % alpha) rendered as
  heavy grey rules under linear-light blending.
- **A hand-rolled dropdown** (pressable trigger and an `ANCHORED` place) had
  no keyboard support or disclosure and menu semantics. Optics documents that
  `ANCHORED` against a zero-height anchor can put the list on top of its
  trigger.
- **Naming a `ComboBox` after its row** with `optics_ui_a11y` does not work.
  The pattern's last node is internal, and while the menu is open it is the
  last menu item, which the override would misname. The disclosure keeps the
  pattern's name (the current value), read after the row's title label.
- **Fixed control geometry** (30 px controls, fixed menu widths) clipped text
  at larger text scales. `measure_text` also ignores the text scale.
- **Flag-based dirty state.** Pressing Return in an untouched field, or
  toggling a switch twice, showed "Unsaved changes" with nothing to apply.
- **The stock segmented skin** fills the chosen segment with the accent. In a
  form full of them this reads louder than the content.
- **The stock switch skin** paints the knob in the foreground color: a dark
  knob in the light scheme.
- **A white slider knob** has no outline or shadow in the skin and vanished on
  a white card. The light scheme uses an accent knob.
- **Colors defined inside `tessera-settings`** violated the design-token rule.
  `tessera-design` also forbids color literals outside `colors.rs`, and its
  tests enforce that.

## Follow-ups (Optics)

- Let `ComboBox` and `SegmentedControl` take an accessible name, so a menu or
  segment group can be named after the setting it controls.
- Give the slider and switch skins a knob outline or shadow token.

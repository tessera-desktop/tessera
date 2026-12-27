---
id: ADR-0355
title: "Floating window size follows explicit resize intent"
status: accepted
date: 2026-12-27
scope: desktop, wayland, configuration
superseded_by: null
negative_knowledge: true
---

# 0355. Floating window size follows explicit resize intent

- Status: Accepted
- Date: 2026-12-27
- Amends [ADR-0131](0131-placement-stagger-for-colliding-origins.md) by removing the duplicate session geometry map.
- Related decisions include [ADR-0026](0026-configuration-system.md) and [ADR-0118](0118-launch-placement-and-workspace-isolation.md).

## Context and problem statement

A viewer opens a 640 × 480 image, moves to another location and closes.
The next image measures 400 × 300. Recording both dimensions on every move
and close caused Tessera to propose 640 × 480 again. The same problem arose
when another instance of the application closed after a deliberate resize.

At the initial bufferless commit Tessera can see the toplevel metadata and
parent. The toolkit's default dimensions are private to the client. A zero
dimension in the first xdg-shell configure delegates that axis to the client.
Waiting for a mapped buffer to infer the default introduces a visible resize
and still cannot establish what the user wanted.

## Decision drivers

Keep content-driven sizing portable, preserve deliberate changes across
launches, and keep position, workspace and role independent of size.
One policy must govern both the protocol response and the mapped result.

## Decision outcome

The client selects its default floating dimensions. Tessera owns managed
states, explicit placement rules and user preferences. The compositor sends
the managed dimensions for fullscreen or maximized windows. For floating
windows it applies the first matching rule's explicit size, then eligible
history, then delegates to the client. Policy dimensions must be at least
100 logical pixels on each axis. This threshold does not constrain the
client's own buffer. Transients never share primary-window history.

The desktop crate defines the size policy. The config crate parses it.
The runtime installs it at startup and reload. The Wayland server resolves
placement for initial configure, mapping and pre-map state restoration.
The live floating rectangle used to exit maximization or fullscreen stays
local to that window, independent of cross-launch memory.

| Policy | Eligible history |
| --- | --- |
| `user-resized` (default) | Last completed interactive resize or explicit compositor geometry command that changed the effective size |
| `never` | None |
| `always` | Latest observed floating dimensions, including passive closes, or the explicit size if no later observation exists |

A client buffer commit or xdg_surface geometry declaration never constitutes
a resize command. Moving a window, returning a resize to its starting size,
or destroying another instance cannot replace the explicit preference.
Tiled geometry and temporary animation or output rectangles cannot seed it.
The per-rule `remember_size` overrides the global size policy. A full
`remember = false` vetoes history reads and writes for that rule.
Switching a preference off leaves existing records intact.

### Persistence and upgrades

One bounded map backs both session lookups and atomic JSON replacement.
The existing version 2 field `size` is an observation. Only `always` consults
it. The optional `user_size` records explicit intent. An explicit resize
invalidates the older observation. This additive change preserves existing
positions and workspaces without inventing provenance for old sizes.
A write failure is logged and the running session retains its choice.

## Considered options and rejected alternatives

- **Remember every rectangle by default.** Predictable for fixed workspaces,
  but converts incidental client sizes into persistent preferences. Keep it
  as an opt-in.
- **Always delegate.** Appropriate for some viewers, but loses deliberate
  resizes. Offer it per rule or globally.
- **Store a single origin tag on the live surface.** A second instance has
  its own lifecycle. Its close could still overwrite another window's choice.
  Separate explicit and observed values also survive policy changes.
- **Ask clients to override the configure or add a private protocol.**
  Overriding managed states conflicts with compositor layout. A new extension
  requires coordinated client adoption when standard xdg-shell already
  supports delegation.
- **Use application allowlists or infer intent from size hints.** Hints
  describe constraints. They provide no evidence of a resize gesture.

## Consequences

Applications sharing an app ID share an explicit preference. A viewer that
should always follow its content can opt out through a size-only rule while
keeping its position. Users who previously disabled all geometry restoration
through `remember_window_positions` should also set `remember_window_sizes`
to `"never"`. Historical manual resizes cannot be distinguished from passive
observations until the next explicit resize.

The Wayland probe checks the first configure and mapped geometry across
successive launches. Unit tests cover reload, disk round trips, transients,
pre-map maximization, no-op gestures and concurrent instance close order.

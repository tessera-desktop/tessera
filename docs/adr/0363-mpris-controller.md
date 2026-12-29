---
id: ADR-0363
title: "MPRIS controller ownership and Dial media controls"
status: accepted
date: 2026-12-28
scope: shell/dial, session bus, media
superseded_by: null
negative_knowledge: true
---

# 0363. MPRIS controller ownership and Dial media controls

- Status: Accepted
- Date: 2026-12-28
- Extends: [ADR-0349](0349-modular-shell-chrome-crates-and-component-previews.md)

## Context and Problem Statement

Dial used to enumerate players every 750 ms and send three commands to the
last selected bus name. A well-known name can change owners between a frame
and a click. Even within one owner, a track can end during a seek. The
[MPRIS 2.2 specification](https://specifications.freedesktop.org/mpris/latest/)
also allows optional interfaces, variable controls and players that cannot
pause. A single playing flag cannot express those differences.

## Decision Drivers

- Preserve the identity of the target across asynchronous interaction.
- Keep session I/O and artwork decoding outside the renderer.
- Make advanced controls discoverable without loading every queue at startup.
- Keep the compositor and pure shell independent of media protocols.

## Decision Outcome

The desktop acts as a controller. External players own playback, queues and
playlists. Three layers divide responsibility.

1. `tessera-dbus` owns message delivery. A connection handle can opt into
   reply deadlines. A late reply cannot satisfy another call.
2. `tessera-mpris` owns the root, Player, TrackList and Playlists bindings,
   command encoding, capability checks, property dictionaries and signal
   classification. `Player::resolve` binds calls to a unique owner.
3. Dial owns selection, the command queue, artwork, position estimation and
   presentation. Its worker publishes a typed snapshot. Rendering uses the
   same row model as height measurement. Localized controls perform no bus I/O.

### Invariants & Behavioral Boundaries

- Subscribe before discovery. Coalesce changes by sender, read current
  properties on change and reconcile once per minute for missed signals.
  The worker checks local signal queues at most 80 ms after an idle command
  wait. Synchronous replies have a two-second deadline per call.
- Prefer playing, then paused, then stopped players in stable bus-name order.
  A manual pin follows its owner until released or no longer applicable.
  Commands carry the displayed owner. Absolute seeks also carry the displayed
  track object path. Recheck capabilities before sending.
- Use explicit Play and Pause for the two button states. Interpolate the
  microsecond position with a monotonic clock and playback rate. Seeked,
  track, rate and status changes refresh the sample. Only visible playback
  needs clock-driven redraws.
- Separate player volume from system volume. Offer speed presets within
  advertised limits, repeat and shuffle when supported, and Raise and
  Fullscreen when permitted. Collection pages load on expansion. Fetch at
  most four track descriptions or playlists at a time and invalidate them
  on collection signals.
- The protocol API exposes URI opening, queue edits and Quit. Dial offers
  navigation and activation. Arbitrary URI input, destructive edits and
  application termination belong to a player or a dedicated editing flow.
- `check-boundaries` excludes the binding from the compositor, shell core,
  domain and wire DTO crates. The private-bus test exercises signals,
  owner changes, stale requests, optional collections and wire values.

## Rejected Alternatives & Negative Knowledge

- Faster enumeration increases idle traffic and still leaves command races.
  Relying exclusively on signals leaves a missed update uncorrected.
- A second bus stack adds another connection and dispatch model to maintain.
  The existing reader already demultiplexes replies and signals.
- Rendering a complete queue at all times makes frame and metadata costs
  scale with library size. TrackList still requires reading its ID array.
- A global media daemon introduces IPC and lifecycle policy for one consumer.
  A synchronous binding and one worker suffice for Dial.

## Consequences

A slow player can delay other calls on the same worker until its reply
deadline. Position is an estimate between samples. Players may omit optional
controls and collections. Protocol coverage and interoperability with
individual applications require separate verification.

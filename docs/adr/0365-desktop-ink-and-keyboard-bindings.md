---
id: ADR-0365
title: "Desktop Ink and editable keyboard bindings"
status: draft
date: 2027-01-01
scope: desktop, settings, IPC, shell
superseded_by: null
negative_knowledge: true
---

# 0365. Desktop Ink and editable keyboard bindings

- Status: Draft
- Date: 2027-01-01
- Extends [ADR-0316](0316-live-screen-annotation-glass.md) and [ADR-0317](0317-computer-use-scopes-and-desktop-handoff.md).

## Context and Problem Statement

An agent explaining a screen needs to point at content without moving
focus, intercepting input or altering a user's annotations. The interactive
Ink toggle is now adjacent to screenshot capture on the keyboard. People
who use the previous chord should be able to keep it through Settings.

## Decision Drivers

- Preserve the click-through behavior and drawing order of pinned Ink.
- End temporary marks with the desktop handoff that authorized them.
- Keep existing file overrides and give the editor a way to release a chord.

## Decision Outcome

Protocol 54 adds an Ink operation to desktop control. A paired client
spends a desktop observation to replace a bounded list of marks. The
compositor checks the active generation and scene, validates the entire
list against the primary output and draws it using Ink's existing passes.
A separate list keeps the user's undo history intact. Pausing or ending
control retires the marks.

The interactive default becomes `Super+PrintScreen`. Settings displays
the effective keymap and writes an explicit list with `keybind_defaults`
disabled. Restoring the default list removes this override. Handwritten
files continue to layer over the built-in bindings by default.

### Invariants & Behavioral Boundaries

Interactive editing rejects incoming annotations. Agent marks alone
require composition with no keyboard or pointer capture. An empty update
clears only the requesting handoff's marks. Changing global bindings
requires the separate `WriteSettingsShortcuts` permission.

## Rejected Alternatives & Negative Knowledge

Simulated pointer and keyboard events would depend on toolbar layout and
could reach a focused application. Appending shortcut overrides would
keep a previous default chord active when the user moved its action.

## Consequences

Desktop annotations require visible consent and are temporary. An explicit
keyboard map stays fixed across changes to built-in defaults until reset.

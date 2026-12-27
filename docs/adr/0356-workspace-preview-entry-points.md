---
id: ADR-0356
title: "Workspace preview entry points and scenario ownership"
status: accepted
date: 2026-12-27
scope: workspace, shell, Settings, Lock
superseded_by: null
negative_knowledge: true
---

# 0356. Workspace preview entry points and scenario ownership

- Status: Accepted
- Date: 2026-12-27
- Extends: [ADR-0278](0278-development-previews-are-cargo-examples.md) with root-level discovery and checks.
- Amends: [ADR-0349](0349-modular-shell-chrome-crates-and-component-previews.md) by consolidating the Skylight preview targets.

## Context and problem statement

At a virtual workspace root Cargo searches the default members for a named
example. Settings and Lock were already selected. Six shell packages needed
an explicit package selector. Skylight also had two preview executables with
separate flags and inspectors for battery readings and modal warnings.

## Decision drivers

Keep commands predictable, preserve isolated builds and exercise production
input routing. A scenario change should be possible from the same window
when it uses the same host and simulated state.

## Decision outcome

Run `cargo run --example <name>-preview` from the workspace root. Each
owner declares its targets under `examples/` and belongs to the workspace
default members. The existing `xtask check-boundaries` reads Cargo metadata
to check unique preview names, default membership and `test = true`.
The [manual catalog](../dev/guides/verification/previews/index.md) documents
each target and the expected result of each scenario.

Group related states that share a host. Skylight mounts both `Skylight`
and `BatteryAlert` in production order. `--mode battery` selects a transient
reading. `--mode battery-alert` starts the modal with its own percentage
and severity. The shell owns capture and dismissal. Preview controls own
scenario selection and replay. Production thresholds and behavior stay
unchanged. Migrate the retired target by adding `--mode battery-alert`
before its existing `--percent` and `--critical` flags.

Independent workflows may share an owner without sharing a preview. The
compositor's picker, switcher and drawing tools each have different input
and fixture requirements. Settings keeps its mock IPC server. Lock keeps
its ordinary window and simulated credentials. Neither needs the shell
Inspector. Nested startup routes remain a separate integration mechanism.

## Consequences

The six shell packages already participated as dependencies. They now
participate directly in unqualified build, test and lint commands. New
owners must consider this cost. Package selectors remain available for
targeted checks. Removing the separate alert executable breaks scripts
that invoked its target name or matched its Wayland app ID.

## Rejected alternatives and negative knowledge

- A common target named `preview` loses unambiguous root selection and
  collides in Cargo's shared examples output directory.
- A wrapper, alias list or central preview crate adds another registry
  alongside Cargo metadata. A central crate also couples unrelated builds.
- One target per state duplicates the host and prevents exercising the
  transition from normal HUD input to modal capture and back.
- Folding critical warnings into transient readings would remove explicit
  acknowledgement and change the desktop's low-battery policy.

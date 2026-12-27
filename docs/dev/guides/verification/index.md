# Verification

How to run Tessera during development, check by hand that a change works, and
see what has been verified so far. Procedures here follow
[Verification Standards](../../standards/verification.md); automated tests follow
[Testing Standards](../../standards/testing.md).

To build Tessera and start it for the first time, begin with the
[Build and Run guide](../../../how-to/build-and-run.md); see
[Local Verification](../local-verification.md) for daily startup, manual checks,
debugging, and hot reload.

---

## 1. Start Here

| Need | Go to |
| :--- | :--- |
| Pick the cheapest check for a change and run it | [Manual Verification Playbook](manual-verification.md) |
| See what is verified, where, and when | [Support Matrix](support-matrix.md) |
| Check a component in isolation or export a PNG | [Component previews](previews/index.md) · [Checks by component](previews/shell.md#what-to-check-in-each-example) |
| Check real windows, IPC, focus and shell integration | [Nested session verification](nested-verification.md) · [Startup routes](nested-verification.md#2-startup-routes) |
| Release an area that touches real hardware | The acceptance gate for that area, below |

---

### Try Dial by hand

Run one command at a time from the repository root in a Wayland session.

| What you want to see | Command | First check |
| --- | --- | --- |
| Dial in its own window | `cargo run --example dial-preview -- --tab dial` | Press `Alt+N`, then `Alt+E`. Find the sample notification in Echo. |
| Dial on a nested desktop | `TESSERA_PREVIEW=dial ./scripts/run-nested-session.sh --instance review` | Click outside Dial. Check the sheet disappears and the Dock remains interactive. |

Use the [manual playbook](manual-verification.md) for a complete walk-through.
The [component catalog](previews/index.md) covers individual surfaces and the
[nested guide](nested-verification.md) covers the six startup routes.

### Which check covers my change?

| Change | Start here | Follow up when needed |
| --- | --- | --- |
| State, config, IPC codecs and Wayland protocol logic | [Core and private Wayland tests](../../standards/testing.md#test-plans) | [Inject an inner client](manual-verification.md#inner-clients) for runtime behavior |
| Dial and Echo | [Dial tabs and Echo banners](previews/shell.md) | [Post a real IPC notification](nested-verification.md#check-echo) |
| Dock, Pivot, Skylight and battery alerts | [Component controls](previews/shell.md#what-to-check-in-each-example) | [Launch, stack and focus inner clients](nested-verification.md#check-window-management) |
| Vista, Reel, Ink, Aperture, prompts and overlays | [Mock windows and picker states](previews/shell.md#what-to-check-in-each-example) | [Rendering](render-correctness.md), [presentation](presentation-scenarios.md) or [consent and handoff](mcp-verification.md) |
| Settings | [Mock presets and faults](previews/settings.md) | [Apply against nested IPC](nested-verification.md#check-settings), then [physical outputs](multi-output-acceptance.md) for modesetting |
| Lock | [Fake credentials](previews/lock.md) | [Nested lock and physical PAM](surface-verification.md#verify-the-lock-screen) |

A screenshot demonstrates appearance. Exercise input for interaction changes,
use a nested client for cross-process behavior, and record hardware results
separately. The [support matrix](support-matrix.md) records completed checks.

### What to include in a review

Copy the following into the change description. Record each layer separately
so an offline image and an interactive run are distinguishable.

```text
Revision and build profile
Component and verification layer
Command, preview flags and environment
Starting state and actions
Expected outcome
Observed outcome and evidence
Untested paths and reason
```

## 2. Documents

| Document | Class | Ladder layer | Scope |
| :--- | :--- | :--- | :--- |
| [`manual-verification.md`](manual-verification.md) | Playbook | 2–4 | Hands-on walkthroughs, expected results, client injection and a nested checklist. |
| [Nested session verification](nested-verification.md) | Procedure | 3 | Startup routes, preview versus live services, IPC targeting, Settings and focus checks. |
| [Render correctness](render-correctness.md) | Procedure | 1–4 | Reel exit, popup updates, image repair and render traces. |
| [Presentation scenarios](presentation-scenarios.md) | Procedure | 2–4 | Procedural Wayland, captured pixels and physical plane paths. |
| [`support-matrix.md`](support-matrix.md) | Support matrix | 2–4 | Recorded status of every area, with date, environment, and procedure. |
| [Component previews](previews/index.md) | Preview guide | 2 | Commands and manual checks for Settings, Lock and Shell. See also the [authoring contract](previews/authoring.md). |
| [`surface-verification.md`](surface-verification.md) | Procedure | 2–4 | Dial, Settings, and lock screen: previews, agent pixel capture, nested lock, physical lock, production exclusion. |
| [`mcp-verification.md`](mcp-verification.md) | Procedure | 3–4 | `tessera-mcp` three-scope verification (`window`, `workspace`, `desktop`): nested visual chrome (`WorkspaceGlow`, `AgentFeedback`, `AI • Esc`), consent/handoff, and Layer 4 KMS fallback checks. |
| [`overview-pacing.md`](overview-pacing.md) | Procedure | 2–4 | Controlled overview workload, render intervals, native flips and gesture checks. |
| [`runtime-architecture.md`](runtime-architecture.md) | Verification contract | 1–4 | Runtime ownership boundaries, shell supervision invariants, and non-blocking service-work gates. |
| [`vt-drm-verification.md`](vt-drm-verification.md) | Procedure | 4 | Bare-metal DRM/KMS session: desktop pass, presentation loop, planes and direct scanout, client GPU acceleration. |
| [`automated-isolated-vt-drm.md`](automated-isolated-vt-drm.md) | Procedure | 4 | Automated isolated-VT DRM/KMS harness: `logind` VT switching, environment and scheduler isolation, telemetry phases, and safe host recovery. |
| [`multi-output-acceptance.md`](multi-output-acceptance.md) | Acceptance gate | 4 | Output roles, mirror letterbox, absolute input, simultaneous direct scanout, tentative display revert, per-output targets. |
| [`network-hardware-acceptance.md`](network-hardware-acceptance.md) | Acceptance gate | 4 | Live Kestrel/NetworkManager checks, station operations on an isolated AP (ADR-0242). |

Related procedures outside this directory:

- [Nested Backend Development](../nested-backend.md) — socket discovery,
  process replacement, and backend limits for Layer 3.
- [How to Validate KMS Overlay Offload](../../../how-to/kms-overlay-validation.md)
  — the overlay candidate, complete-set `TEST_ONLY`, and deactivation matrix
  (public, because packagers run it).

---

## 3. The Ladder in One Line

Unit & logic → surface preview → nested integration → physical. Run the
cheapest layer that can fail for the change; a result from one layer never
stands in for another. The full model is in
[Verification Standards](../../standards/verification.md#2-the-verification-ladder),
and what CI does not cover is in
[Testing Standards](../../standards/testing.md#6-automation-boundary).

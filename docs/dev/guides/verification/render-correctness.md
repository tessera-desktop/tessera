# Render correctness after Super+Tab

Use this procedure when a faded window preview, dim desktop or old input
panel reappears during later updates. A fast frame can still have wrong
pixels. Record the build of the **running compositor**, backend, output
mode and scale, client, input method and reproduction count.

## Capture a short interval

Run the matching CLI against the affected compositor. Begin the interaction
after starting the command and finish before the lease expires.

```sh
tessera diagnose render --duration 8 --out render.json
```

The render profile requests render and scanout events. The existing recorder
holds up to 8192 events. It takes no screenshots and records no text, keys,
window titles or surface addresses in the render events. If events were
lost, shorten the lease and avoid polling full snapshots during capture.
The recorder drops events when a reader holds the lock so recording
cannot stall presentation. A lease can start or stop mid-frame. Ignore incomplete
assessments at either edge. An idle session or an older compositor may produce
no render evidence. An OK result means the recorded checks passed, with no
claim about unseen pixels.

Repeat the failing interaction and a control with one change at a time.
Record failures per attempt and whether the residue covers the preview strip,
the desktop or just the old popup bounds.

| Interaction | What it isolates |
| --- | --- |
| Type in a focused terminal, then repeat after click-to-focus | Popup lifecycle and focus without Reel |
| Super+Tab then type plain text, then repeat with composition | Local client updates versus a mapped input popup |
| Release Super, wait three seconds, then compose | Overlap with the fade versus stale retained pixels |
| Dismiss with Escape, then trigger a small redraw | Reel exit without a focus change |
| Move the pointer only | Check for a cursor-only commit before treating it as a desktop redraw |
| Move, resize and dismiss the panel, then repeat in a second client | Old bounds, placement, client-specific submissions |

### Reading the bundle

Filter `snapshot.events` on `kind`. Group the three render events by `a`,
the damage assessment sequence within this compositor. It advances even when
the backend declines the frame. The timestamp `mono_us` uses CLOCK_MONOTONIC.

| Event | Meaning |
| --- | --- |
| `render_scene` | `b` is Reel opacity in millionths, `d` counts mapped input popups. Flag bits 0–4 indicate Reel active, Reel presentation present, full output delta after carry, pending damage carried, and diagnostic full repaint enabled. |
| `render_target` | One acquisition. `d` identifies a target, `flags & 65535` its image and `flags >> 16` its GPU frame slot. `b` and `c` count current damage and effective repaint pixels. They summarize rectangle areas and cannot prove spatial coverage. |
| `render_outcome` | Aggregate result in `d`. Values 0–6 mean composited, direct scanout, overlay, underlay, cursor only, no damage and retry. Submission alone cannot confirm a physical flip. |

The final nonzero opacity still requires composition. The first scene without
Reel must carry a full desktop delta because the scrim covered every pixel.
Inspect the target and outcome of that same assessment. A retry before
submission must carry damage forward. A completed GPU submission followed by
a busy display can already have advanced the image history. Look for recurring
differences by (target, image). Frame slots and image indices serve different
purposes. Use the existing CPU/GPU trace logs for detailed region and stage
analysis. Avoid calculating buffer age from a count of attempted frames.

## Automated regression checks

[ADR-0350](../../../adr/0350-chrome-retirement-and-render-correctness.md)
defines the composition and pixel invariants. For new transient chrome,
exercise open, interrupted dismissal and settling in the owning crate.
Use `tessera_shell_preview::testing::assert_converges_to_idle` for a shell
that should become empty. It checks animation, deadlines, damage, input and
composition, then replays the retained list over transparent pixels at the
shell scale. A component with its own prepass must drive that prepass as
the runtime does and call `assert_clear_scene` on the clean frame. Avoid
an extra preparation tick that could erase the evidence.

```sh
cargo test --locked -p tessera-shell-preview --lib detects_stranded_pixels
cargo test --locked -p tessera-shell-compositor --lib vista_composition_follows
PROPTEST_CASES=1024 cargo test --locked -p tessera-shell-compositor --lib interrupted_previews
```

The negative control paints a button after relinquishing composition. The
test passes only if replay catches those pixels. The property test varies
frame time (including zero), motion settings, live clients, repeated opens,
dismissals and swipe direction. Re-run with the reported Proptest regression
seed saved in the generated regression file. Preserve the minimized case in
a focused deterministic test when fixing a defect.

## Reproduce with controlled inputs

```sh
cargo test --locked -p tessera-shell-compositor --lib reel_owns_composition
cargo test --locked -p tessera --lib incremental_reel_exit
cargo nextest run --locked -p tessera-tests --test e2e -E 'test(nested_reel_exit)'
```

The first test steps the real motion profile at 60, 120 and 144 Hz with
short and sustained holds and reduced motion. The second compares each
presented offscreen image with a separate full render of the same scrim and
synthetic popup. It varies ring depth and scale, including fractional scale,
and requires repeated partial repairs on every acquired image. Native CI
selects Lavapipe and fails if the ICD is missing. A Vulkan initialization
error fails the test locally too.

The third command sends Wayland keys from a headless parent at scales 1
and 2 into a nested compositor. Parent capture observes the child without
asking it for an extra repaint. Each client has its own pre-switch pixel
baseline. Once both samples return to baseline, the test keeps the first
snapshot with the Reel exit and its matching render outcome. It requires
zero dropped events in that snapshot. Six key presses then alternate
the focused client's color. Each observation checks that the other client's
sample stays unchanged. The test also checks focus, exit damage and submission.
Repeat with `TESSERA_FORCE_FULL_REPAINT=1` to exercise the diagnostic control.

## Check presentation on a physical host

Use [the overview build instructions](overview-pacing.md#prepare-on-the-desktop)
to prebuild the binaries and obtain the absolute path of the E2E executable.
On a spare active local text login set `profile_bin` to that path and use
the actual single connector in place of `eDP-1`. Leave the graphical session
running on its own VT. The test never switches VTs.

```bash
export TESSERA_TARGET_DIR="$PWD/target/release-fast"
TESSERA_AUTOMATION_BACKEND=drm TESSERA_PROFILE_CONNECTOR=eDP-1 \
  "$profile_bin" --ignored --exact --nocapture \
  desktop_automation::reel::drm_reel_exit_reaches_a_fresh_host_flip
```

The isolated DRM parent uses scale 2 with VRR off. The nested child handles
Super+Tab via Wayland. The parent samples the client before, during and
after the fade. Hardware statistics are published every 16 submissions.
The test allows up to 40 key-driven updates for a commit on the selected
connector that began after the clean observation and subsequently flipped.
Missing monotonic timing, a stale commit or the wrong output cannot satisfy
the check. Keep the printed timestamps with the build and mode.

This verifies progress on the physical host. It cannot identify the exact
pixels scanned out by individual planes or exercise a native DRM Reel
shortcut. For native input coverage, switch into foot with Super+Tab,
compose, backspace, commit and cancel in the affected IME. Repeat three
times and check the panel and preview bounds during each update.

For a physical-display claim, repeat on the affected machine following
[VT/DRM verification](vt-drm-verification.md). Observe the panel externally
if requesting a screenshot changes the symptom. An input method anchor
timeout indicates a placement problem and needs separate evidence of stale
pixels before attributing a desktop remnant to it.

## Ownership and diagnostic controls

| Decision | Reason |
| --- | --- |
| Reel owns visibility and the presentation lifetime. The runtime compares chrome modes. | The shared motion profile snaps to its endpoint. A second opacity cutoff can advance the mode change while the old scene is still being drawn. |
| The client tracker owns old and new popup bounds. Optics owns per-image repair. | Keep a single history per surface. A second ring ledger would have to mirror acquisition failures and backend invalidations. |
| Use the bounded flight recorder and deterministic test inputs. | A second recorder, continuous readback and recording application content would add overhead and expose private data. Tests can replay the same sequence without storing user input. |
| Start a separate test session with `TESSERA_FORCE_FULL_REPAINT=1` to compare rasterization. | This expands canvas writes on acquired images. It leaves damage assessment, idle skips, direct scanout and the native history intact. A missing scheduled frame needs the scene trace. |
| Compare reduced motion, opaque material and `TESSERA_PRESENTATION_MODE=composite` separately. | Existing controls can isolate motion, backdrop sampling and KMS plane transitions. Each can also change timing. |
| Keep normal culling, texture uploads and GPU synchronization. | Disabling these globally changes the workload. Investigate individual paths only if full rendering still differs, using client buffer checks and GPU validation on an isolated reproducer. |

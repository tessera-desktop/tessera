---
id: ADR-0350
title: "Chrome retirement and render correctness"
status: accepted
date: 2026-12-26
scope: shell/chrome, runtime/damage, dev/testing
superseded_by: null
negative_knowledge: true
---

# 0350. Chrome retirement and render correctness

- Status: Accepted
- Date: 2026-12-26
- Extends [0342](0342-shared-motion-profiles.md) and [0349](0349-modular-shell-chrome-crates-and-component-previews.md)

## Context and Problem Statement

Releasing Super ends keyboard capture while Reel still draws a fading
full-screen scrim. At less than one percent opacity Reel used to relinquish
composition. The mode change then repainted the entire desktop **with** the
scrim. The first clean scene could have no remaining damage. Later local
updates, including input method popups, exposed different old pixels as
images rotated. Vista also used different thresholds for drawing, modal
ownership and scene effects.

## Decision Outcome

Each component owns its visual lifetime. Reel uses its prepared presentation
during the fade. Vista derives rendering and composition from one reveal
sample. Both motion profiles reach exact endpoints. Input can end earlier.
Ordinary shell panels may keep composition for extra retirement frames if
their host needs them to clear previous content.

The runtime accounts for full-output effects in the chrome mode comparison
and carries damage across deferred submissions. The client tracker accounts
for popup bounds. Optics determines repair for each acquired image.
Diagnostics observe this sequence without driving another frame.

### Invariants & Behavioral Boundaries

- **INV-ARCH-192**. A component must retain composition while it contributes
  pixels or a visible backdrop. On release the retained scene must be clear.
  Removing a full-output effect must damage its entire previous footprint
  on the first clean assessment. The shared preview harness replays the
  retained scene. Component tests cover prepasses and interrupted motion.
  Nested automation checks the actual damage and submission.
- **INV-ARCH-193**. The native CI suite must compare incremental and full
  rendering on a working Vulkan device. Every image in each tested ring
  must undergo repeated partial repair. Missing devices, missing coverage
  and differing pixels fail the test. CI selects Mesa Lavapipe.

## Rejected Alternatives & Negative Knowledge

### Lower the opacity cutoff or repaint a fixed number of frames

A smaller cutoff still lets two observers disagree. A fixed delay depends
on frame rate, interruption timing and which images are acquired. Neither
establishes that the clean scene was submitted.

### Keep another image history or force full rendering in production

The renderer already owns per-image epochs. A second ledger would need to
mirror retries and invalidation. Full writes cost bandwidth and cannot
repair a frame that was never scheduled. Keep the override diagnostic only.

### Use a screenshot of the affected compositor as the only test

A capture may schedule the repaint under investigation. The pixel oracle
reads already rendered offscreen images. The end-to-end test samples the
parent and correlates the child's recorded scene, target and outcome.

## Consequences

The CPU check covers the retained shell display list. Effects drawn by the
compositor need separate pixel tests. The hardware profile requires an
isolated text login and verifies a fresh host KMS commit and flip. Specific
plane contents and native input method behavior still require verification
on the affected display. See the
[render correctness procedure](../dev/guides/verification/render-correctness.md).

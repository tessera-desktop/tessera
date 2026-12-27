[Verification Index](index.md) > Support Matrix

---

# Support Matrix

The recorded verification status of every area that automated tests cannot
fully cover. Each row states what was observed, where, and when, and links the
procedure that produces the result. Status vocabulary and update rules are in
[Verification Standards](../../standards/verification.md#5-evidence--the-support-matrix).

Milestone scope and planned work are in the [Roadmap](../../../explanation/roadmap.md).
A roadmap milestone marked complete is not a verification result: a row here is
Verified only when its procedure has passed on a recorded environment.

---

## 1. Surface Previews (Layer 2)

| Area | Status | Last result | Environment | Procedure | Notes |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Lock screen preview | Partial | 2026-12-27 | Theseus Linux, nested Wayland | [Surface: lock preview](surface-verification.md#run-the-lock-preview) | First frame only. Fake credential loop untested. |
| Settings preview | Partial | 2026-12-27 | Theseus Linux, nested Wayland | [Surface: Settings preview](surface-verification.md#run-the-settings-preview) | First frame and CPU benchmark passed. Manual fault scenarios untested. |
| Shell component previews | Partial | 2026-12-27 | Theseus Linux, nested Wayland | [Component checks](previews/shell.md#what-to-check-in-each-example) | [Root commands and first frames](#workspace-preview-commands-2026-12-27) checked. Manual interaction remains open. |
| Dial sheet preview | Partial | 2026-12-27 | Theseus Linux, Optics CPU | [Dial preview](previews/shell.md#what-to-check-in-each-example) | Both tabs exported. Interactive tab and charging shortcuts untested. |

## 2. Nested Integration (Layer 3)

| Area | Status | Last result | Environment | Procedure | Notes |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Startup routes | Partial | 2026-12-27 | Theseus Linux, Tessera Wayland host | [Routes](nested-verification.md#2-startup-routes) | Five visible surfaces. Reel had no clients. Keyboard and dismissal checks remain open. |
| Echo delivery | Partial | 2026-12-27 | Theseus Linux, Tessera Wayland host | [Echo](nested-verification.md#check-echo) | Message visible and IPC dismissal verified. Dismissal by clicking the sheet remains untested. |
| Nested session smoke | Partial | 2026-12-27 | Theseus Linux, Tessera Wayland host | [Nested checklist](manual-verification.md#nested-smoke-checklist) | Desktop and clients visible. Manual keyboard, resize and dismissal checks pending. |
| Inner client injection | Partial | 2026-12-27 | Theseus Linux, Tessera Wayland host | [Inner clients](manual-verification.md#inner-clients) | Settings and Foot mapped. Protocol dump and Flatpak untested. |
| Production lock in nested session | Unrecorded | — | — | [Surface: nested lock](surface-verification.md#nested-integration-the-production-lock) | |
| Settings against a nested compositor | Partial | 2026-12-27 | Theseus Linux, Tessera Wayland host | [Settings nested](nested-verification.md#check-settings) | Window mapped inside nested. Host placement and Apply/Revert remain unverified. |

## 3. Physical (Layer 4)

| Area | Status | Last result | Environment | Procedure | Notes |
| :--- | :--- | :--- | :--- | :--- | :--- |
| DRM/KMS single-output desktop | Unrecorded | — | — | [VT/DRM Verification](vt-drm-verification.md#try-the-desktop) | Implemented in M4; physical hardware gate record still pending. |
| Presentation loop and direct scanout | Unrecorded | — | — | [VT/DRM Verification](vt-drm-verification.md#try-the-desktop) | |
| Client GPU acceleration | Unrecorded | — | — | [VT/DRM Verification](vt-drm-verification.md#verify-client-gpu-acceleration) | |
| Multi-output, mirror, absolute input | Unrecorded | — | — | [Multi-Output Acceptance](multi-output-acceptance.md) | Requires two outputs on one DRM card. |
| KMS overlay offload | Unrecorded | — | — | [How to Validate KMS Overlay Offload](../../../how-to/kms-overlay-validation.md) | |
| Video underlay hole-punching | Unrecorded | — | — | [How to Validate KMS Overlay Offload § Video Underlay](../../../how-to/kms-overlay-validation.md#video-underlay) | Enabled by default alongside overlay offload (ADR-0291); `TESSERA_PRESENTATION_MODE=composite` disables all bypasses. Needs a KMS driver with a Primary alpha format and a `zpos` range below Primary. |
| Multi-GPU cross-device scanout | Unrecorded | — | — | [How to Validate KMS Overlay Offload § Multi-GPU](../../../how-to/kms-overlay-validation.md#multi-gpu) | Requires two KMS cards, one driving an external output. |
| Physical lock, PAM, suspend and resume | Unrecorded | — | — | [Surface: physical session](surface-verification.md#verify-a-physical-session) | |
| Network live checks | Partial | 2026-11-17 | Reference host, NetworkManager with wpa_supplicant | [Network gate §1](network-hardware-acceptance.md#1-automated-live-checks) | See [network record](#network-live-checks-2026-11-17). Profile CRUD live test not run. |
| Network station operations | Unrecorded | — | — | [Network gate §2](network-hardware-acceptance.md#2-station-operations-isolated-test-ap-required) | Requires an isolated test AP. |

---

## 4. Result Records

Detailed observations behind rows whose status is not Unrecorded. Newest
first; keep one record per run.

### Workspace preview commands (2026-12-27)

Worktree based on `92e82a70`, dev profile, local Optics and nested Tessera
on Theseus Linux 7.3.0-theseus. This run follows the Skylight consolidation.

- All 13 previews built together. Each root command accepted `--help`
  without a package selector. All 11 shell previews exported PNGs.
- All 13 default windows signaled a first frame via `--ready-fd`. Skylight
  also signaled separately for warning and critical starts. The critical
  PNG showed 4% and urgent charging instructions in both themes.
- The nested host reported a missing XKB Compose table for `C.UTF-8`.
  Manual keyboard, pointer and Inspector checks remain open. See the
  [Skylight procedure](previews/shell.md#skylight-battery-alert).

### Preview and nested checks (2026-12-27)

Local worktree based on `92e82a70` with preview changes, Tessera 0.0.137,
dev profile, local Optics 0.0.129 (`533f40bd`). Theseus Linux x86_64,
kernel 7.3.0-theseus, Intel 8086:7d51 with i915. The nested host was
Tessera at scale 2 with a 2974 × 1730 presentation target.

These observations predate the consolidation of battery alerts into Skylight.
Interactive checks remained open after the first frames and image exports.

- All 14 preview commands matched Cargo targets. The 12 shell exports had
  visible variation in each half. Dial's normal and high-contrast Echo sheets
  differed at 1280 × 720. Aperture showed a staged region after the fix.
- All 14 examples signaled their first frame on the nested Wayland display.
- The isolated Echo session passed send, list and dismiss over IPC. The
  nested window list showed Settings appear and disappear on close.
- Separate inner display captures showed Dial, Echo with the test message,
  Pivot, Skylight and Vista. The Reel startup capture showed only the
  desktop with no clients. Another run listed both Foot and Settings.
  These observations do not establish physical output or live radio behavior.

### Network live checks (2026-11-17)

Host: reference host, NetworkManager with wpa_supplicant.

- `wlp0s20f3` station connected, `p2p-dev-wlp0s20f3` present and ready;
- live snapshot: `Wifi`, `wifi_enabled = true`, SSID reported, real signal bars;
- live P2P discovery: authority `NetworkManager`, no sink in range;
- historical Miracast probe (component archived at v0.0.136, [ADR-0353](../../../adr/0353-archive-miracast.md)): `wifi-p2p device ready`;
- not run: the profile CRUD live test skipped because the headless session has
  no polkit agent to create a transient profile; run it from a real desktop
  session.

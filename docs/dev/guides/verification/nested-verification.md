[Verification Index](index.md) > [Manual Verification Playbook](manual-verification.md) > Nested session verification

# Nested session verification

Use this Layer 3 procedure for changes that cross a process boundary or depend
on real window placement, stacking, input, focus, wallpaper or IPC. For one
component's layout or mock states, start with [component previews](previews/index.md).
For physical output, input devices and presentation timing, use the
[VT/DRM procedure](vt-drm-verification.md).

For a first pass, open Dial, inspect the header and dismiss the sheet. For a
cross-process check, use [Echo](#check-echo) or [Settings](#check-settings).
Keep the host desktop visible so you can tell which session receives input.

## 1. Start an isolated session

Run from the repository root in a terminal on a Wayland desktop after
[development setup](../setup.md). In terminal A run one command at a time.
Close the outer window before reusing the instance. If the window stops
responding, press `Ctrl+C` in A. See [nested backend development](../nested-backend.md)
for socket discovery and process replacement.

```bash
TESSERA_PREVIEW=dial ./scripts/run-nested-session.sh --instance review
```

The launcher builds matching companions, sets the nested backend and prints
`Session config=… ipc=…`. Record both paths and the inner
`server: listening on WAYLAND_DISPLAY=wayland-N` message. Expect a host
window with Dial open. An empty desktop alone is insufficient for this case.

1. Hover over the gear in the Dial header. The tooltip should identify
   Settings. Move the pointer away and check that the tooltip disappears.
2. Click the wallpaper outside the sheet. The sheet should close without
   activating a control behind it.
3. Move the pointer over the Dock. Check that it responds, with no invisible
   layer intercepting input. Close the outer window to finish this pass.

For another pass with the same binaries, choose one command below.
Drop `--no-build` after source changes. Use a fresh instance name for fresh
config and state. The same instance can retain edits between restarts.

```bash
TESSERA_PREVIEW=echo ./scripts/run-nested-session.sh --instance review --no-build
# Plain desktop with normal services. Live actions can affect the host.
TESSERA_PREVIEW= ./scripts/run-nested-session.sh --instance review --no-build
```

## 2. Startup routes

Each value requests one surface at startup. This works even if the host
captures global shortcuts. Use a normal open action separately to verify
shortcut routing. The table assumes the standard shell build.

| `TESSERA_PREVIEW` | Owner | What to check |
| --- | --- | --- |
| `dial` | Shell client | Click the gear. The sheet closes and one Settings window opens inside Tessera. |
| `echo` | Shell client | Dial opens on its notification tab. Post the IPC notification below, then dismiss it and check the list. |
| `pivot` | Shell client | Type a search, launch an installed application and verify the inner window receives focus. |
| `skylight` | Shell client | Check the HUD against the wallpaper, dismiss it and verify the area accepts input again. |
| `vista` | Compositor | Inspect overview placement. Repeat with inner clients, select one and check focus after exit. |
| `reel` | Compositor | Requests the switcher. An empty session may have no candidates. Press `Super+Tab` with two inner clients and verify selection, cancellation and focus. |

The parser trims whitespace and ignores ASCII case. Legacy aliases are
`control-center` and `control_center` for Dial and `switcher` for Reel.
Dock, Settings, Lock, Ink, Aperture, prompts and individual indicators have
no dedicated startup value. Use their [examples](previews/index.md) or exercise
the normal action in a session. No sample windows or notifications are
injected by these routes.

### Preview mode and live services

| Invocation | Variable absent | Empty string | Nonempty value |
| --- | --- | --- | --- |
| `run-nested-session.sh` | Defaults to `dial` | Removes the variable before launch | Passes the value through |
| Direct `tessera` process | Normal backends | Preview backends without a startup surface | Preview backends, matching route if recognized |

**An unknown value still enables preview mode.** The runtime tests variable
presence separately from route matching. Preview mode uses mock host-system,
network and Bluetooth backends, temporary Dock state and a temporary actor
data store. It does not isolate every external service. The launcher supplies
separate XDG config, data, state and IPC paths independently of preview mode.
For live-service checks use the empty assignment with the launcher, or unset
the variable for direct execution. Live actions may affect the host.

## 3. Target the correct session

In terminal B use the same worktree, profile, target directory, overrides and
instance as terminal A. Compare the socket with the printed `ipc=` path before
sending commands. A missing socket means the session is not ready or the
parameters differ.

```bash
bin=$(./scripts/run-nested-session.sh --instance review --print-bin-dir)
ipc=$(./scripts/run-nested-session.sh --instance review --print-ipc)
printf 'Binaries %s\nIPC %s\n' "$bin" "$ipc"
test -S "$ipc" && "$bin/tessera" --socket "$ipc" window --json
```

### Check Echo

Start terminal A with the notification list open. Close any previous
`review` window first.

```bash
TESSERA_PREVIEW=echo ./scripts/run-nested-session.sh --instance review
```

In terminal B, post a test message to the isolated session.

```bash
bin=$(./scripts/run-nested-session.sh --instance review --print-bin-dir)
ipc=$(./scripts/run-nested-session.sh --instance review --print-ipc)
"$bin/tessera" --socket "$ipc" notification send "Nested review" "Echo check"
"$bin/tessera" --socket "$ipc" notification list
```

- [ ] Find **Nested review** with the body **Echo check** in the sheet and in
      the terminal output. The open sheet can suppress a separate banner.
- [ ] Dismiss the item with its close button. Leave the sheet open.
- [ ] Repeat only the last command in B. The entry should be gone from both
      the sheet and the command output. The host notification list should
      remain unchanged.

### Check Settings

Keep the nested desktop running in A. Close any Settings window opened
from Dial first. The IPC socket selects the compositor being edited.
`WAYLAND_DISPLAY` selects the desktop drawing the window. Choose one placement
at a time. Close Settings before switching placement because a second launch
can raise the existing window.

**Host placement.** Run this in terminal B to compare the Settings window
with the nested desktop side by side.

```bash
bin=$(./scripts/run-nested-session.sh --instance review --print-bin-dir)
ipc=$(./scripts/run-nested-session.sh --instance review --print-ipc)
"$bin/tessera-settings" --socket "$ipc" appearance
```

**Inner placement.** To check focus and decorations inside Tessera instead,
replace `wayland-N` with A’s current display name and run this in B.

```bash
bin=$(./scripts/run-nested-session.sh --instance review --print-bin-dir)
ipc=$(./scripts/run-nested-session.sh --instance review --print-ipc)
inner=wayland-N
WAYLAND_DISPLAY="$inner" "$bin/tessera-settings" --socket "$ipc" appearance
```

1. Note the original scheme. Choose a visibly different scheme and leave
   the change pending. Settings should preview it while the nested shell
   retains its previous colors.
2. Click **Revert**. Check the original colors return and the action bar closes.
3. Change the scheme again and click **Apply**. Reopen Settings on the same
   socket. Check the selection persisted and the nested shell adopted it.
4. Restore the original scheme, click **Apply** and close Settings. Check
   that the host desktop kept its own scheme throughout.

If Settings is read-only, check the executable path in the isolated config.
The launcher initializes a missing config and preserves existing edits.

### Check window management

Start two clients. For example, if Foot is installed, run
`WAYLAND_DISPLAY=wayland-N foot` in each of two terminals, replacing
`wayland-N` with A's actual display name. Verify both in the IPC window list. Resize the outer window,
switch focus, open and dismiss the changed surface, then type into the focused
client. Check for stale pixels, clipped controls, click-through and lost focus.
Use [development keybindings](../nested-backend.md#2-configure-non-super-keybindings)
if the host consumes the normal shortcut.

### Open a preview inside the nested desktop

In a second terminal, replace `wayland-N` with the inner display printed
at startup. To check another component, use its command from the
[preview catalog](previews/shell.md)
with the same display prefix.

```bash
WAYLAND_DISPLAY=wayland-N cargo run --example dial-preview -- --tab dial
```

Check that the preview appears inside the outer Tessera window. Press
`F12` to hide and restore the Inspector. Close the preview with `Ctrl+Q`.
The nested desktop should stay open and accept pointer input.

## 4. Diagnose a failed check

| Symptom | Check first |
| --- | --- |
| The example works but the nested sheet never opens | Confirm the startup spelling and shell build. Rerun without `--no-build` and check the shell companion log. |
| The IPC list is empty while the app is visible on the host | Check the inner display name and compare the socket with terminal A. A host Settings window can control nested IPC without appearing in the nested list. |
| A second Settings launch stays on the wrong desktop | Close the first Settings window for that socket, then start it with the intended display. |
| Radio changes do not reach hardware | Check preview mode before diagnosing drivers. Use the live network procedure for hardware evidence. |
| Another session owns the IPC directory | Choose a different instance and check any explicit path overrides in [local verification](../local-verification.md). |

## 5. Record the result

Record the revision, profile, instance, preview value (including empty),
host compositor, size and scale, exact actions, expected and observed results,
and a screenshot or log for failures. Mark unexercised paths explicitly.
Close inner clients and the outer window. Repeat with the same instance for
persistence checks. See the [support matrix](support-matrix.md) for recorded
coverage and the [network gate](network-hardware-acceptance.md) for live radios.

When adding a route, compare the [launcher](../../../../scripts/lib/session.py),
[compositor startup](../../../../crates/tessera/src/runtime/bootstrap.rs) and
[shell client](../../../../crates/tessera-shell-client/src/app.rs). Update
this table and the [environment reference](../../internals/environment-variables.md)
together.

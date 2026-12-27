[Verification Index](index.md) > Manual Verification Playbook

# Manual verification playbook

Run these checks from the repository root in a terminal on your Wayland
desktop after [development setup](../setup.md). Pick the part you changed.
Run one example at a time and close it before starting the next.

| I want to check | Start here |
| --- | --- |
| A panel, menu, animation or layout | [Dial walkthrough](#dial-in-a-window) or [all shell components](previews/shell.md#what-to-check-in-each-example) |
| Battery warning severity and dismissal | [Skylight alert](previews/shell.md#skylight-battery-alert) |
| Search, responsive layout, drafts or errors | [Settings](#settings) |
| Password field and rejection feedback | [Lock preview](#lock-preview) |
| Window focus, notifications or changes across processes | [Nested desktop](#nested-desktop) |
| Monitor modes, physical input or real authentication | [Hardware checks](#hardware-checks) |

## Dial in a window

```bash
cargo run --example dial-preview -- --tab dial
```

Click inside the preview to give it keyboard focus. The Inspector beside
or below the panel controls the simulated desktop.

- [ ] Press `Alt+B` twice. Hover over the battery after each press. The
      charging status should change and then return to its original state.
- [ ] Press `Alt+N`, then `Alt+E`. Find the new notification in Echo. Press
      `Alt+D` to return to Dial. Check that the two tabs never overlap.
- [ ] Press `Ctrl+T` to switch themes and `Ctrl+H` to toggle high contrast.
      Read the labels and compare active and inactive controls.
- [ ] Hide the Inspector with `F12`, resize the window and switch tabs again.
      Check that the controls remain visible and respond to clicks.
- [ ] Press `Ctrl+Q` to close the preview.

For a transient banner, run [Echo's own example](previews/shell.md).
For delivery from a different process, follow the [nested Echo check](nested-verification.md#check-echo).

## Settings

Start with the mock desktop. Edits in this example use the preview server.

```bash
cargo run --example settings-preview -- --size 960x680 appearance
```

- [ ] Press `Ctrl+F`, type `dock`, pause and press `Enter`. The Dock page
      opens. Press `Escape` to clear the filter. All categories return and
      Dock stays selected.
- [ ] Return to Appearance and choose another color scheme. The preview
      changes and the Apply bar appears. Visit another page. A dot should
      mark Appearance in the sidebar.
- [ ] Return to Appearance and click **Revert**. The original scheme returns,
      and the dot and Apply bar disappear.
- [ ] Narrow the window below 640 logical pixels. Use the top menu to change
      pages. Widen it again. The sidebar should highlight the page you chose.
- [ ] Close the window and run the next command to check a rejected edit.

```bash
cargo run --example settings-preview -- \
  --mode reject-stale --size 420x360 appearance
```

Choose a different scheme. At this width, both buttons should fit below
the pending-change message. Click **Apply**. Check that a rejection notice
appears and the rejected choice does not become the saved setting.
Close the window with `Ctrl+Q`.

See [Settings presets and fault modes](previews/settings.md)
for touchpads, multiple displays, read-only and disconnected sessions.

## Lock preview

Use only dummy text. This example runs in an ordinary window and performs
no PAM authentication.

```bash
cargo run --example lock-preview -- --password test
```

- [ ] Type a few characters, press `Backspace`, then `Ctrl+U`. Check that
      the masked input shrinks and then clears.
- [ ] Enter `wrong` and press `Enter`. Check the rejection message and
      verify that the field accepts another attempt.
- [ ] Enter `test` and press `Enter`. The preview should close and
      your host desktop should stay unlocked. Use `Escape` to exit early.

## Nested desktop

In terminal A, start the full desktop inside a host window.

```bash
TESSERA_PREVIEW=dial ./scripts/run-nested-session.sh --instance review
```

Wait for the window and note the inner `WAYLAND_DISPLAY` printed in the log.
Click outside Dial to dismiss it. Use the [startup route table](nested-verification.md#2-startup-routes)
to open a different surface on the next run.

| Goal | What to do | Pass when |
| --- | --- | --- |
| [Notifications](nested-verification.md#check-echo) | Start with `echo`, send a message from terminal B and dismiss it in the sheet. | The item disappears from both the sheet and the nested IPC list. |
| [Settings integration](nested-verification.md#check-settings) | Preview a change, revert it, then apply it and reopen Settings. | The nested shell follows the applied value and the host stays unchanged. Restore the original value. |
| [Focus and resizing](#inner-clients) | Open two clients and switch between them. | Only the focused client receives typing and both windows redraw cleanly. |

### Inner clients

Use the actual display name from terminal A in place of `wayland-N`. If
Foot is installed, run these commands in two separate host terminals.

```bash
WAYLAND_DISPLAY=wayland-N foot --title=First
```

```bash
WAYLAND_DISPLAY=wayland-N foot --title=Second
```

1. Locate **First** and **Second** inside the nested desktop. Click each one
   and type a different word without pressing Enter. The other word should
   remain unchanged.
2. Drag a window edge, then resize the outer window. Check the terminal
   contents for stale strips or clipped text.
3. Open and dismiss a panel. Click a terminal and type again. Check that
   only that terminal receives the keys. Close both clients.

For protocol inspection, run `WAYLAND_DISPLAY=wayland-N wayland-info`
from another host terminal. For an installed Flatpak, substitute its app ID
in `flatpak run --env=WAYLAND_DISPLAY=wayland-N APP_ID` and check that its
window appears inside Tessera.

### Nested smoke checklist

- [ ] The outer window opens and shows wallpaper and Dock.
- [ ] The requested panel opens, responds and dismisses cleanly.
- [ ] An inner client receives input and redraws after resizing.
- [ ] Closing the outer window ends the session and returns terminal A to
      the prompt. If needed, press `Ctrl+C` there.

## Hardware checks

Use the [VT/DRM guide](vt-drm-verification.md) for a physical session,
the [multi-output procedure](multi-output-acceptance.md) for monitor changes
and the [physical lock procedure](surface-verification.md#verify-a-physical-session)
for authentication. Read the recovery steps before switching sessions.

## Record your result

For each check, note the command, starting state, action, expected result
and what you saw. Mark it **passed**, **failed** or **not run**. Include
the scale, window size and a screenshot when reporting visual problems.
Keep preview and nested observations separate in the [support matrix](support-matrix.md).

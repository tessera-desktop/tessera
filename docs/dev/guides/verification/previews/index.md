[Verification](../index.md) > [Manual playbook](../manual-verification.md)

# Manual component previews

Run one command at a time from the repository root after
[development setup](../../setup.md). Use a Wayland terminal for interactive
checks. Add `-- --help` to see an example's controls. Cargo accepts
`--locked` before `--example` when you want to enforce the lockfile.

| Surface | Command | What to check |
| --- | --- | --- |
| Settings | `cargo run --example settings-preview` | [Pages, presets and IPC failures](settings.md) |
| Lock | `cargo run --example lock-preview` | [Layouts and fake authentication](lock.md) |
| Dial | `cargo run --example dial-preview` | [Quick controls and Echo history](shell.md#dial-quick-controls) |
| Dock | `cargo run --example dock-preview` | Edge placement and windows |
| Echo | `cargo run --example echo-preview` | Notification banners |
| Pivot | `cargo run --example pivot-preview` | Search and keyboard focus |
| Skylight | `cargo run --example skylight-preview` | HUD, readings and [battery alerts](shell.md#skylight-battery-alert) |
| Prompts | `cargo run --example prompts-preview` | Mock consent flows |
| Vista | `cargo run --example vista-preview` | Picker scopes |
| Reel | `cargo run --example reel-preview` | Window switching |
| Ink | `cargo run --example ink-preview -- --demo` | [Draw, pin and export annotations](shell.md#ink) |
| Aperture | `cargo run --example aperture-preview` | Region selection and pixel loupe |
| Overlays | `cargo run --example overlays-preview` | Capture indicators |

See [shell scenarios and pass criteria](shell.md#what-to-check-in-each-example)
for keys and [PNG export](shell.md#repeatable-visual-checks) for offline checks.
Use [nested verification](../nested-verification.md) for real IPC, focus,
stacking and cross-process behavior. `TESSERA_PREVIEW` selects a nested
startup route. Cargo examples take arguments after `--`.

## First pass

For a first Dial pass, run the following command. Press `Alt+N` to post a
sample notification, then `Alt+E` to inspect it on the Echo tab. Press
`Alt+D` to return to the controls. Check that switching tabs preserves the
notification and that the two views never overlap.

```bash
cargo run --example dial-preview -- --tab dial
```

## Account portraits

Compare the Dial header with Settings and the centered lock preview. Use
separate terminals and the same local account.

```bash
cargo run --example settings-preview -- users
cargo run --example lock-preview -- --composition centered --state ready
```

- On an account without a [configured photo](../../../../reference/persona.md#portrait-selection),
  compare initials and disc color across all three windows. Toggle the Dial
  theme. The disc should keep the same color with no extra ring.
- Standalone `dial-preview` uses the headless Dial and always shows the
  fallback. Choosing a photo in Settings **preview** affects only that preview.
- For photo checks, [start a nested session](../nested-verification.md#1-start-an-isolated-session)
  with `TESSERA_PREVIEW=dial`. Run the centered lock preview from a terminal
  **inside** that session so it shares the same data directory. Choose a
  photo in the nested desktop's real Settings. Reopen Dial and check the
  circular crop there and in the running lock preview. Select **Automatic
  portrait** and verify the next available photo appears, or initials if
  the account has no other photo.

## Finish the manual pass

- [ ] Dismiss and reopen the component. Look for duplicated layers or stale text.
- [ ] Resize the window and repeat the action near the edges. The visible
      controls should still respond where they are drawn.
- [ ] For shell examples, use `F12` to hide the Inspector. Check that the
      component remains usable. Press `Ctrl+Q` to exit.
- [ ] Record the command, action and visible result. For a failure, include
      the window size, scale and a screenshot of the affected area.

If a problem only occurs with other windows present, repeat the check
[inside the nested desktop](../nested-verification.md#open-a-preview-inside-the-nested-desktop).


Use [physical verification](../vt-drm-verification.md) for KMS scanout,
real devices and PAM. To add a scenario or a new target, follow the
[authoring contract](authoring.md).

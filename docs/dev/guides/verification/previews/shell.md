[Verification](../index.md) > [Manual previews](index.md)

# Shell previews

Run one line at a time. Add `--help` after the Cargo separator for each
example's exact controls. These examples share the
[`tessera-shell-preview` harness](../../../../../crates/tessera-shell-preview/src/cli.rs)
([ADR-0349](../../../../adr/0349-modular-shell-chrome-crates-and-component-previews.md)).
Settings and Lock use separate harnesses.

```bash
# Ordinary shell-client chrome components
cargo run --example dial-preview -- --tab dial
cargo run --example dock-preview -- --edge bottom
cargo run --example echo-preview -- --count 2
cargo run --example pivot-preview
cargo run --example skylight-preview -- --mode card
cargo run --example skylight-preview -- --mode battery-alert --percent 4 --critical

# Compositor-owned chrome surfaces
cargo run --example prompts-preview -- --kind capability
cargo run --example vista-preview -- --pick window
cargo run --example reel-preview -- --windows 5
cargo run --example ink-preview
cargo run --example aperture-preview -- --mode region
cargo run --example overlays-preview

# Headless offline Dark+Light comparison PNG export (no Wayland display needed)
cargo run --example dial-preview -- --png /tmp/dial.png
```

## What to check in each example

Focus the component stage before using its shortcuts. Compare a baseline with
the changed state. For dismissal paths, reopen the surface and check for stale
content or duplicate layers.

| Example | Exercise | Pass criterion |
| --- | --- | --- |
| `dial-preview` | Press `Alt+B`, hover over the battery, then press `Alt+E` and `Alt+D`. | Charging state changes and the sheet keeps a single active tab. |
| `echo-preview` | Clear with `C`, post with `N`, toggle DND with `D` and post again. | Banners clear, a new banner appears with DND off and DND suppresses interruptions. |
| `dock-preview` | Use `1`–`4` to cycle edges and `W` to add a mock window. | The strip follows the requested edge and the running indicator stays with its icon. |
| `pivot-preview` | Type a filter, clear it, dismiss and reopen with `Ctrl+R`. | Results track the query and keyboard input works after reopening. |
| `skylight-preview` | Press `1`–`6` to cycle OSDs. | Each new status replaces the previous one without leaving stale labels. |
| [Skylight battery alert](#skylight-battery-alert) | Press `7`, then `C`. Dismiss with Enter and press `R`. | The warning changes severity and reopens once. |
| `prompts-preview` | Use `Alt+1`–`Alt+6`, dismiss and reopen with `Alt+R`. Use dummy input only. | Each prompt shows its own choices and no previous secret appears in the next prompt. |
| `vista-preview` | Switch picker scopes with `Alt+1`–`Alt+3`. | The selectable targets match window, output and workspace respectively. |
| `reel-preview` | Compare `--windows 4` and `--windows 5`. Move with Left and Right. | The layout changes from fixed to carousel and the selected card remains visible. |
| [Ink](#ink) | Draw a line, pin with `Alt+I` and clear with `Alt+C`. | The line follows the pointer and stays visible when pinned. Clear removes the marks. |
| `aperture-preview` | Drag a region, switch to the pixel loupe with `Alt+2`, cancel and restart with `Alt+R`. | The active tool follows the pointer and old selection bounds disappear. |
| `overlays-preview` | Toggle mic, screen and desktop control with `Alt+M`, `Alt+S`, `Alt+D`. | Each indicator responds independently. Verify actual permissions separately. |

**Echo has two entry points.** Use `dial-preview --tab echo` for the notification
list and `echo-preview` for transient banners. The nested route `echo` opens
the list.

## Ink

Start with a sample drawing, then compare it with a repeatable PNG export.

```bash
cargo run --example ink-preview -- --demo --no-inspector
cargo run --example ink-preview -- --demo --scale 2 --png /tmp/ink.png
```

1. Drag with the pen, highlighter, arrow and rectangle tools. Add a text note
   and press Enter. Check that each mark appears while you draw and remains
   in place on release. Use `Ctrl+Z` to undo your last edit.
2. Press `Alt+I` to pin. The toolbar should disappear and marks should remain.
   Press it again to resume editing. Use `Ctrl+P` to export your current marks
   to `/tmp/tessera-ink-preview.png`. Compare stroke positions and widths in
   both themes. Clear with `Alt+C` and restore the sample with `Alt+R`.
3. Open the Inspector with `F12`. Check that strokes stay on the stage. Try
   `--size 320x480` to exercise the two-row toolbar.
4. For a presentation without controls use `--demo --pinned --no-inspector`.
   For a sample agent note use `--agent-note --no-inspector`. The sample
   runs locally without a desktop handoff.

Use a [nested session](../nested-verification.md) to check input passing through
to real windows or test the [desktop Ink tool](../../../../reference/tessera-mcp.md#desktop-ink).

## Skylight battery alert

```bash
cargo run --example skylight-preview -- --mode battery --level 8
cargo run --example skylight-preview -- --mode battery-alert
cargo run --example skylight-preview -- --mode battery-alert --percent 4 --critical
```

1. In the first window, let the battery reading expire. Press `5` to replay
   it. The reading disappears on its own and takes no keyboard focus.
2. Press `7` or choose **Show Battery Alert** in the Inspector. The warning
   stays until dismissed. Press `5` and check that the alert retains input.
3. Toggle severity with `C`. The wording and battery fill should change.
   Adjust **Battery** in the Inspector. The percentage changes in place.
4. Dismiss with **OK**, Enter or Escape. Press `R` to reopen with the same
   percentage and severity. Dismiss and press `5` again. The reading still
   uses the original `--level`. Outside the alert, `C` toggles charging.
5. Use the last command for a direct critical start. Expect 4% and the
   urgent charging instruction in both themes. Add `--png /tmp/critical.png`
   for a static comparison.

## Dial quick controls

Run `cargo run --example dial-preview -- --tab dial`.

1. Move across the padding of Wi-Fi, Bluetooth, power profile, Do Not Disturb
   and appearance. In dark mode the entire rounded tile should brighten gently.
   Hold the mouse button down for a stronger tint, then drag outside and release.
   The tile should return to its original fill and value.
2. Click the body of Wi-Fi or Bluetooth to toggle it. Check that the active
   accent stays visible on hover. Move onto the chevron. The tile should
   return to its resting fill while a circle appears behind the arrow. Hold
   to strengthen only that circle. Release to open details and verify that
   the switch value is unchanged. Repeat just above the circle inside the
   taller hit area, then check the other tile.
3. Move across the header icons and audio controls. The icons should respond
   individually. The slider group background should stay still.
4. Use `Ctrl+T` to check that light tiles darken slightly on hover. Toggle
   high contrast with `Ctrl+H` and use `Tab` to check that the focus ring is
   distinct on both the tile and the chevron. With reduced motion (`Ctrl+M`),
   the tint should appear and clear immediately.

## Repeatable visual checks

- `F12` toggles the Inspector. Start with `--no-inspector` for a clean stage.
- Use `Ctrl+T`, `Ctrl+H` and `Ctrl+M` to compare theme, high contrast and
  reduced motion. Check selected, hovered and focused controls in each state.
- Record the size, scale and initial flags. `--png` renders a stage-only
  dark/light pair at scale 2 by default. `--scale` accepts 1 through 4 for PNG
  export. A PNG cannot demonstrate keyboard routing or animation timing.

```bash
cargo run --example dial-preview -- \
  --tab echo --size 640x720 --scale 1 --high-contrast --png /tmp/dial-echo.png
```

A PNG always contains both themes and uses reduced motion. `--size` sets
each stage's logical dimensions. At scale 1 the command above produces a
1280 × 720 sheet. Each stage may contain at most 16,777,216 physical pixels.
The Aperture export stages a sample region or centers the loupe. Check real
pointer input separately in the interactive window.

Inspect the two halves at actual size. The Echo list should occupy the same
area in both themes, with readable timestamps and no clipped labels. Repeat
without `--high-contrast` using a different filename to compare emphasis.
For pointer behavior, reopen the interactive example and repeat the action.

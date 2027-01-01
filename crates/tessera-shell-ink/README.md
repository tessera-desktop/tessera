# tessera-shell-ink

Ink provides live screen annotation inside the Tessera compositor. It owns
the toolbar, pointer and text editing, undo history, temporary agent marks
and Optics vector rendering. The compositor controls desktop permissions,
input routing, damage and presentation. See [ADR-0316](../../docs/adr/0316-live-screen-annotation-glass.md).

## Preview

Run from the workspace root. The interactive example needs Wayland. PNG
export runs offline and shows the same stage in dark and light themes.

```bash
cargo run --example ink-preview
cargo run --example ink-preview -- --demo --no-inspector
cargo run --example ink-preview -- --demo --pinned --scale 2 --png /tmp/ink.png
cargo run --example ink-preview -- --agent-note --no-inspector
```

Start with an empty canvas or use `--demo` for sample annotations.
`Alt+I` toggles editing and pinned mode. `Alt+C` clears the canvas.
`Alt+R` discards edits and resets the scene to fit the current window.
Use `Ctrl+P` to export current marks and `F12` to toggle the Inspector.
The `--agent-note` sample runs without a live [desktop handoff](../../docs/reference/tessera-mcp.md#desktop-ink).

## Rendering

The compositor and the preview both call `Ink::draw_strokes` before
submitting the shell. The preview uses the same code for the Wayland
window and PNG export. Text and controls render above the strokes.
The preview harness remains a development dependency.

Run `cargo test -p tessera-shell-ink` and follow the
[manual preview checks](../../docs/dev/guides/verification/previews/shell.md#ink).

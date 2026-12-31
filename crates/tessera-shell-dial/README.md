# tessera-shell-dial

Dial hosts the shared right-anchored quick-settings sheet, MPRIS media deck,
persona header, and StatusNotifierItem (`tray`) host. The `tessera-shell-echo`
crate owns notification history and transient banners. Each sheet opens
independently at its configured edge ([ADR-0326](../../docs/adr/0326-flexible-hot-zone-placement-and-overview-preview.md),
[ADR-0347](../../docs/adr/0347-rename-control-center-to-dial.md),
[ADR-0349](../../docs/adr/0349-modular-shell-chrome-crates-and-component-previews.md)).

## Preview

```bash
cargo run --example dial-preview
cargo run --example dial-preview -- --tab echo --png /tmp/dial.png
```

## Scope

The sheet is the display-and-control surface for desktop-computer behavior
([ADR-0115](../../docs/adr/0115-command-panel-desktop-behavior-scope.md)):
sound, displays, network and Bluetooth, power, the session, notifications, the
tray, and the user's persona. The scope test is the user's computer, not this
compositor. Compositor mechanism — window-tree internals, IPC state,
introspection — stays in the CLI and MCP.

Persistent settings are out of scope. They belong to the standalone Settings
application
([ADR-0238](../../docs/adr/0238-settings-is-a-standalone-application-behind-its-own-scope.md)),
which the header's gear opens. The one exception is the Dark Mode tile: the
color scheme is a daily control, so the tile commits a complete
desktop-preferences transaction built from the last settings snapshot, and
does nothing before that snapshot arrives.

## Interaction feedback

Use the [shared interaction policy](../../docs/dev/design/surfaces.md#interaction-hierarchy).
List rows inherit `hud.interaction.row_style(false)`. Quick toggles, detail
switches, action pills and session buttons keep their surface still on
hover. Inline actions keep the full hit area and keyboard ring and change
only the foreground. Read `interaction::Progress` from the Portico response
before building children. Preserve meaningful colours such as a live
microphone indicator and vary only the opacity of tray textures. Keep
static readings outside adjacent hit targets.

Wi-Fi and Bluetooth share one scan indicator. The service snapshot
controls the scanning state. Only the visible detail page requests animation
frames, and reduced motion keeps the accent with a stationary arrow.

## Layout

Each sheet is up to 396 px wide and sized to its own content within the
reserved edges. Only the active sheet contributes a body to the frame.

**Controls card**, top to bottom:

- **Header** — the persona disc (photo or built-in silhouette shared with the
  lock screen), display name, and `@user · host`, battery gauge, Settings, Lock, and
  Power icon buttons with tooltips. Power discloses a session strip —
  Suspend, Restart, Power off — and every action leaves through the
  system-level confirmation.
- **Toggles** — Wi-Fi and Bluetooth (with disclosures to their pages),
  Power profile (session picker), Do Not Disturb, and Dark Mode.
- **Faders** show an icon, a track and one percentage on the same line.
  The microphone icon highlights live capture. Stepped backlights get
  one mark per level and a named reading (ADR-0168). Display and keyboard brightness share a row unless the
  panel is narrow or the keyboard needs five steps. The microphone keeps
  its own mute (ADR-0216).
- **Now playing** shows metadata, playback progress and transport controls.
  Playback options expose player volume, repeat, shuffle, speed, fullscreen,
  player focus, queue navigation and playlist activation where supported.
  With multiple players, cycle through pinned players and automatic selection.
  The [MPRIS worker](../../docs/adr/0363-mpris-controller.md)
  decodes local or embedded cover art, retaining one cover. The render
  pre-pass uploads changed artwork. The application catalog supplies the
  desktop icon when the cover is unavailable.
- **Tray** — StatusNotifierItem icons pinned to the card's bottom edge, paged
  when they overflow (ADR-0221); right-click opens the dbusmenu popover above
  the icon.

Detail pages replace the whole main page, including the account header,
with their own navigation bar and content. Sound lists playback devices. Microphone
lists capture devices and shows the live capture banner. Each row offers a
picker only when its own inventory contains multiple devices. Only a constrained list reserves a
scrollbar gutter. Wi-Fi and Bluetooth stay quiet on entry when already connected
and start discovery on entry only when powered and disconnected/idle (ADR-0364);
manual refresh triggers discovery on demand, and leaving Bluetooth or toggling
its scan button stops active discovery immediately.
The power switch and device rows follow confirmed snapshots. An unavailable
adapter has no power switch. See the
[Bluetooth regression checks](../tessera/README.md#bluetooth-regression-checks)
for provider, protocol and UI coverage.
Leaving Wi-Fi drops a half-typed passphrase.

**Echo (Notifications)** opens a toolbar beside the newest messages. The shared
`echo` module draws the same app icon, sender, summary and first body
line for banners and history. It fits up to five cards and two inset backs
within the reserved edges. Scroll or use the arrows to reach older messages.
The × on each card dismisses one message. **Clear all** includes hidden entries.

## Interaction

`Super+S` toggles Dial and `Super+N` toggles Echo (Notifications).
The top edge's right-of-center (`after`) slot opens Dial on left-click and Echo on
right-click. The sliders button in Echo returns to Dial.
Switching resets detail pages, tray popovers and session controls.
A four-finger swipe down opens controls. A swipe up, a press outside the
sheet or the active binding closes it. Escape dismisses the innermost layer
first. The tray and media workers wake the shell when their snapshots change.

## Rendering

The active sheet uses the shell material and a critically damped fade with
a 24 px slide. Every page sizes to its live content within the reserved edges
and transitions height, directional page navigation, detail power switches, and
the session strip on the same critically damped spring (clipped to the card's
inner bounds; snapped under reduced motion). Damage includes its body,
elevation halo and slide, any shrunk footprint retired across swapchain slots,
plus any open tray popover. A four-frame retirement window repairs the vacated
pixels after motion settles (ADR-0227).

## Boundaries

The component owns presentation and interaction state only. Snapshots arrive
through the `Chrome` trait; intents leave through `ChromeEvents` (system
actions, the scheme transaction, dismissed notifications, lock, launching
Settings) and the shared tray command channel. It has no D-Bus, Wayland, or
process authority of its own.

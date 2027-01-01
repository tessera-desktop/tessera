# Settings Reference

Persistent settings are edited in **Settings** (`tessera-settings`), a
standalone application that talks to the compositor over IPC. Dial
holds daily live controls only; its gear opens Settings.

## Access

| Action | Result |
|--------|--------|
| Dial gear (`Super+S`, then ⚙) | Open Settings |
| `tessera-settings` | Open Settings |
| `tessera-settings PAGE` | Open Settings on one page, for example `tessera-settings display` |
| Launcher entry **Settings** | Open Settings |

Opening Settings again brings the existing window to the front and selects
the requested page. In the sidebar, press `Ctrl+F` to search and `Enter` to
open the first match. Press `Escape` or click **Cancel** to restore the full
list. Narrow windows show a page menu in the top bar.

A highlight marks the current page. A dot beside a page means it has unapplied
changes. An error dot means the draft needs attention. Select the page to
review the details and apply or revert the changes.

Text fields use the Wayland clipboard. `Ctrl+C` and `Ctrl+X` publish the
selection, and `Ctrl+V` requests text from the current selection. If you
switch fields while Settings reads the clipboard, the text cannot enter
the new field. A second paste supersedes any unfinished request.

Buttons and navigation rows keep the arrow cursor. The current page stays
highlighted while the pointer moves over another row. Keyboard navigation
shows a separate focus ring. Editable text uses the I-beam and draggable
device previews keep their grab cursors.

## Pages

| Page | Category | Apply behavior | Backend |
|------|----------|----------------|---------|
| `display` | Hardware | 15-second preview, then explicit Keep changes | Tessera output model and direct DRM backend: default topology, automatic/extend/mirror role, mode, scale, primary, arrangement |
| `input` | Hardware | Instant | Tessera input policy and libinput backend (keyboard repeat, mouse and touchpad) |
| `power` | Hardware | Explicit Apply button | Named profiles for dimming, locking, display power and sleep on each power source |
| `appearance` | Personalization | Preview locally, then Apply | [Color themes](config.md#color-themes), scheme, materials, wallpaper, fonts, icons and cursor |
| `sound` | Personalization | Instant, gain commits on release | [System sound effects](config.md#system-sounds), theme, independent gain and five event categories |
| `dock` | Personalization | Instant | Tessera `[dock]` configuration |
| `hot-zones` | Personalization | Explicit Apply button | Tessera [hot zone bindings](config.md#hot-zones) |
| `shortcuts` | Personalization | Explicit Apply button | [Global keyboard bindings](keyboard-shortcuts.md) |
| `accessibility` | System | Instant | Tessera accessibility preferences |
| `users` | System | Current user only | Local accounts and Tessera portrait |
| `privacy` | System | Instant (local portal) | Persisted ScreenCast permissions (`org.atrium.Portal.ScreenCastPermissions`) |
| `about` | System | Read-only | Local device, processor, memory, operating system and kernel |

The `about` page reads local device information and remains available while
Settings reconnects. Click the device to replay the animation. To rotate
it, drag horizontally, scroll sideways with two fingers, or hold Shift and
use the mouse wheel. Vertical scrolling moves the page.
The picture is a family illustration. Memory shows the kernel's
reported total in GiB, which can differ from installed RAM.

Search matches each page's title, id and keywords.

## Shortcuts

Open **Settings → Shortcuts** or run `tessera-settings shortcuts`. Select a
key combination, check the modifiers and choose the main key from the
searchable list. This lets you assign a combination without firing it.
Include Super, Ctrl or Alt when assigning a letter, digit or space so
ordinary typing stays available. Review any conflicts and select **Apply**.
**Revert** discards pending edits.

The page starts from the effective bindings, including file overrides and
both shortcuts for quitting Tessera. You can restore an individual default
or reset the entire list. Applying a full reset removes custom bindings.
The double tap of Super, emergency dialog dismissal and virtual terminal
switches remain compositor controls.

## Local users and portraits

Open **Settings → User Accounts** to see the current user and other local
interactive users. Settings uses the login UID range in `/etc/login.defs`.
Other accounts are read-only.

Use **Choose photo** to crop a local image to a square. If the chooser
fails, enter an absolute path and select **Use photo**.

Clicking the portrait also opens the photo chooser. **Automatic portrait**
removes the saved selection and looks for existing [account photos](persona.md).
If none is available, Tessera displays your initials. The development
preview keeps changes in memory.

## Appearance and wallpaper

Open **Settings → Appearance**. Each theme card pairs its dark and light
colors. Hover for its name or click to preview it on the simulated desktop.
Select **+** to copy the current palette. Pick colors or enter `#RRGGBB`
values for each scheme. **Save palette** adds a new [theme file](config.md#color-themes).
**Apply** activates it. Reverting the selection leaves saved files intact.

Scroll to **Wallpaper**. The old
`tessera-settings wallpaper` shortcut also opens Appearance. Choose an image
or video. The desktop above the controls stays visible as you scroll.
On a device with a system battery, switch between **Plugged in** and
**On battery** to preview panel opacity
and animated wallpaper playback. This switch only changes the simulation.
The real desktop uses the current power source. On mains-only devices,
Appearance, Power Management and Sound hide battery-specific controls
and preserve the corresponding preferences.

**Apply** saves the edited preferences and wallpaper. **Revert** restores
both drafts. On battery or in Power Saver mode, **Pause animated wallpaper
on battery** suspends playback. Locking the session or covering the
desktop with a fullscreen window always pauses playback.

## Dock

Select a minimize style to apply it and watch a window minimize and return.
Click the picture to replay without changing settings. Reduced motion keeps
the preview still. Both Dock and Hot Zones use the static wallpaper when
available, with the built-in picture as a fallback for dynamic backgrounds.

## Hot Zones

Open **Settings → Hot Zones** or run `tessera-settings hot-zones`.
The interactive mini-desktop Overview follows the primary display's proportions
and shows every active binding directly on the perimeter. Drag any edge marker
along an edge or into a corner, fine-tune an edge offset with the `0%–100%`
position slider, or click a marker to edit its **Main action** and optional
**Right-click action** (for click triggers). Set **Main action** to
**Unassigned** to let clicks pass through and disable hover at that spot. Hover
bindings perform one action after a dwell. Selecting a marker previews its
trigger directly in the Overview canvas.

The default top-edge end (`at = 0.85`) and top-right bindings open Dial
on left-click and Notifications on right-click. To move Notifications
and its popups together, assign Notifications as the main action at the
desired position. The first main assignment determines placement, followed
by the first right-click assignment and finally the top end. Clear earlier
main assignments if needed. The Dock can have one trigger. Clear it before
moving it to another edge.

Edge bindings use continuous normalized offsets (`0.0..=1.0`) and shrink
symmetrically to fit narrow displays rather than going dormant. Choose
**Apply** to save all edits together or **Revert** to discard them.
**Restore defaults** followed by **Apply** returns to the built-in layout
that follows the Dock. Clearing every assignment instead disables all
perimeter triggers. Keyboard shortcuts remain available in either case.

## Privacy

Open **Settings → Privacy** or run `tessera-settings privacy` to audit and
revoke persisted ScreenCast permissions granted through
`xdg-desktop-portal-atrium` ([ADR-0328](../adr/0328-tiered-screencast-persistence-and-revocation.md)).
Settings fetches permissions when you first open Privacy. **Refresh** updates
the list and sharing status. Grants with the same application identifier,
source type and target label share one row. Open **Details** to inspect
individual grants, most recently used first.

Confirming **Revoke** deletes one grant and stops any sharing that uses it.
Confirming **Revoke All** clears every persisted grant and closes the
corresponding live sessions. Raw restore
tokens are never exposed by the portal management interface.

## Settings Transactions

Settings keeps one revisioned snapshot. It fetches the snapshot on connect
and again after every `SettingsChanged` event, so edits made by the CLI, the
Dial's Dark Mode tile, or another client appear immediately. Edits
are submitted as typed actions carrying the revision they were drafted
against; the compositor validates, persists, applies, and journals each one.
A stale revision or backend failure shows a banner with the compositor's
reason, and the page returns to the authoritative state. Settings edits are
refused while the session is locked.

Instant pages emit an action per change while a control moves; Settings
sends only the newest draft of each kind. If the compositor link drops,
drafts are held and sent after the reconnect.

The wire schema is in [persistent settings](ipc.md#persistent-settings).
Settings, the CLI, and other IPC clients share one authority, one revision
counter, and one mutation journal.

## Permission

An anonymous IPC connection holds no observation or command capability
(fail-closed, [ADR-0304](../adr/0304-fail-closed-authorization-reaches-every-first-party-client.md)).
Every Settings connection claims the built-in `tessera-settings` scope, which the compositor
grants to `/usr/bin/tessera-settings`, `/usr/local/bin/tessera-settings`, and
the trusted sibling `tessera-settings` binary beside the running `tessera`
executable (see `[ipc.scope_executables]` in the
[Configuration Reference](config.md)). The scope observes settings, windows,
outputs and system status, permits settings transactions, and focuses only a
window Settings owns, so a later invocation can raise the running window.
When the compositor grants the scope but withholds the `session` capability,
Settings opens **read-only**: it shows live settings, labels itself
read-only, and refuses each edit with the reason. A copy of Settings whose
scope claim is refused has nothing it may observe and reports the refusal.

## Live Controls

| Surface | Access | Scope |
|---------|--------|-------|
| Dial | `Super+S`, left-click the shared edge or use IPC | Wi-Fi, Bluetooth, Do Not Disturb, color scheme, volume, brightness, microphone, keyboard backlight, Power profile, battery, media, tray |
| Notifications | `Super+N` or right-click the shared top-edge slot | Read and dismiss messages |

Live controls change service state, not persistent configuration. Their wire
schema is in [live system controls](ipc.md#live-system-controls).

[ADR-0238](../adr/0238-settings-is-a-standalone-application-behind-its-own-scope.md)
records the move to a standalone application and the Settings scope;
[ADR-0239](../adr/0239-the-control-center-is-a-right-anchored-sheet.md)
and [ADR-0347](../adr/0347-rename-control-center-to-dial.md) record the Dial
sheet; [ADR-0326](../adr/0326-flexible-hot-zone-placement-and-overview-preview.md)
describes flexible perimeter hot-zone placement and Overview previews;
[ADR-0328](../adr/0328-tiered-screencast-persistence-and-revocation.md)
describes ScreenCast permission auditing and revocation.

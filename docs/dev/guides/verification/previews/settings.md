[Verification](../index.md) > [Manual previews](index.md)

# Settings preview

The production Settings window and IPC `Link` connect to an
in-process wire-level `tessera_ipc::Server` ([ADR-0257](../../../../adr/0257-explicit-ipc-socket-override-and-settings-preview-harness.md)).

```bash
# Default desktop preset
cargo run --example settings-preview

# Multi-display preset on the Display page (exercises arrangement, mirror, 15s preview)
cargo run --example settings-preview -- \
  --preset multi-display display

# Compact (<640px) page menu + laptop touchpad & OnBattery material ceiling + read-only scope
cargo run --example settings-preview -- \
  --preset laptop --mode read-only --size 540x720 input

# Mock IPC server only — connect an unmodified production `tessera-settings` or `tessera` CLI
cargo run --example settings-preview -- \
  --mock-server-only --socket /tmp/mock-settings.sock
```

## Options

- `--preset`: `desktop` (default), `multi-display`, `laptop`, `minimal`
- `--mode`: `live` (default), `read-only`, `reject-stale`, `reject-locked`, `disconnected`
- `--size WIDTHxHEIGHT`: fixed initial logical size (e.g. `540x720`, `960x680`, `1440x900`)
- `--ready-fd FD`: writes one byte (`1`) after the first presented frame
- `[PAGE]`: optional deep-link target (`display`, `input`, `power`, `appearance`, `sound`, `dock`, `hot-zones`, `shortcuts`, `accessibility`, `privacy`, `users`, `about`)

## Window and pending changes

1. Start the preview with the default desktop policy. Check for Close,
   Minimize and Maximize at the upper left, with one set of controls and
   no separate title bar. Settings draws these controls itself even on a
   borderless desktop. Check the tooltips and keyboard focus order.
2. Drag the space beside the buttons with search cleared. Resize from
   an edge and a corner. Below 640 px the buttons should share the page
   picker row. Check minimize, maximize and restore where supported.
   Fullscreen should hide all window buttons. Leave fullscreen to restore them.
3. Switch the color scheme. Scroll to the last control. The footer should
   stay below the scroll area without covering the control or casting a
   shadow. At 420 × 360 and normal text size, check that the status and
   both actions fit on one line. Try larger text and check for overlap.
4. Revert and check that the preview returns to its initial scheme and
   the footer disappears. Edit again and Apply. Verify the new scheme
   stays selected and the sidebar dot clears. Check that Close exits the preview.

## Shortcuts

Run `cargo run --example settings-preview -- shortcuts`. Check that Aperture
shows PrintScreen and Ink shows Super + PrintScreen. Remove Super from Ink
and check that the conflict identifies Aperture and blocks Apply. Choose
Super + Shift + A, apply and reopen the page. Restore defaults and apply.
Repeat at compact width in English and Chinese.

## Slider rows

1. Run `cargo run --example settings-preview -- sound`. Check that Effect
   volume, its track and the percentage share one row. Drag through 9%,
   10% and 100%. Only the knob, fill and reading should move. Disable
   sound effects and check the dimmed slider ignores input.
2. Open Input. Compare the keyboard repeat tracks and hover them to check
   the opposite speed directions. Check keyboard adjustment and verify
   that the reading includes the correct unit. Check the scale on Display
   and the size menus in Appearance.
3. Resize to 420 px, increase text size and repeat in Chinese. When
   space runs out, the controls should move under the label. Check that
   the value stays visible and that long labels never cover the track.

## Manual checks

Launch without a page argument. Appearance should be selected. At
1080 × 760, check all twelve sidebar labels and symbols. Expect a larger
gap before Display and Accessibility, with no headings or divider lines.
The page title stays text-only. Open the Material menu while the whole
sidebar is visible. Check for a complete frame, intact icons, and a
check mark on the current material. Close the menu with Escape.

Click the keyboard symbol on Input and then the Display label. Each
row should act as one target. Hover another row and check that selection
stays clear. Check the symbols at 1× and 2× in both light and dark schemes.
They should sit directly on the row, with no individual color tiles. The
selected symbol should match the label ink. Other symbols use secondary
ink until high contrast is enabled, when all use primary text ink. Verify
that Dock and Display are distinguishable and keyboard keys remain clear.
Try both English and Chinese.

Search for `Hardware` (Chinese `硬件`). Expect Display, Input and Power
Management among the matches. Search results keep their icons and have
uniform spacing across category boundaries. Clear the query to restore
the two larger gaps. Check that the compact menu keeps the same page order.
Search for `display` and press Enter, then compare with a direct launch
using `cargo run --example settings-preview -- display`.

Open Display with the default desktop preset. Expect a text heading and a
single connector label above the settings. There should be no monitor picker.
Switch to Input and check that the current navigation row uses a neutral fill
and heavier text. Tab through the sidebar to check the separate focus ring.

With `--preset multi-display display`, select the second connector. The check
should move with the editor while the primary label stays on the first output.
Change the scale and check that switching outputs is blocked until Apply or
Revert. Revert and switch back. At narrow widths the choices should stack
without clipping their names or resolutions.

Check both sides of the 640 px breakpoint. At 639 px the page menu replaces
the sidebar. At 640 px search and the icon sidebar return. Change a scheme on
Appearance and check that Revert clears the draft. Repeat in `reject-stale`
mode and check the rejection notice after Apply. In `read-only` mode look for
the explanation of the restriction. In `disconnected` mode open About and
verify it remains available.

## Appearance

```bash
cargo run --example settings-preview -- appearance
cargo run --example settings-preview -- --size 360x760 appearance
cargo run --example settings-preview -- --preset laptop appearance
```

1. Check that the simulated desktop stays visible when you scroll to the
   bottom, including at 360 × 760. Search for wallpaper or 壁纸. Both
   should find Appearance. The old `wallpaper` argument opens the same page.
2. Hover the swatches for Default, Iris and Clay. Select each card in
   Dark and Light. The two halves should show both accents. Check the window,
   selected row, sliders, Dock and pointer. Switch pages and return.
   The draft should survive. Revert should restore the original palette.
3. Under Wallpaper, click **Choose file** and cancel. Nothing should change.
   Pick a local image. Check that only the filename appears next to the
   controls and the image appears on the desktop. Switch to Video. Apply
   should stay unavailable until you choose a video. Pick a playable video
   and verify playback. Switch back to Image and check the previous image
   returns. Try **Use default**, then change the theme. Revert once and
   check that both settings return to their saved values.
4. With the laptop preset, set Panel material to Frosted glass and its
   battery limit to Opaque.
   Enable Pause animated wallpaper on battery. Select On battery above the
   preview. The panel and Dock should turn opaque and playback should stop.
   Switch back to Plugged in. Playback and the chosen tint should return.
   Changing simulated power alone should leave Apply hidden. Check optical
   blur and refraction in a running Tessera session.
5. Under Text, choose 12 pt for the interface. Click the family name, search
   and select another family. Check that 12 pt stays selected and the
   monospace font stays unchanged. Repeat for monospace. Watch the title
   and path in the miniature window. Drag Text scale and Cursor size, then
   use their menus to return to 100% and 24 px. Check Automatic, Light and
   Dark pointers. With extra cursor themes installed, use the menu. A lone
   icon theme appears as a value. With multiple themes, choose a different
   one and inspect the folder and terminal. Missing icons use fallback symbols.
   Reduce motion should suppress the short preview entrance animation.
6. Apply a theme and wallpaper together. Reopen Appearance and check both
   selections. The preview server keeps changes in memory. Enable Increase
   contrast under Accessibility and check that the simulated panel stays
   opaque even after a material change. Restore the original settings.

### Font and theme pickers

1. Scroll until **Interface font** sits near the bottom of the window.
   Open the family picker. The popup should appear above the trigger and
   the other rows should stay put. Repeat near the top and at 360 px width.
2. Check for a small gap between the popup and its trigger. The selected
   family keeps its check mark when you hover another row. Compare the
   **Aa** samples of two families. A symbol font with supported sample
   glyphs should show its own symbols. Starting at the top, turn the wheel
   one notch per row and check that no partial highlight remains below
   the search field. A touchpad should scroll smoothly. The search field
   stays fixed in both cases. Reopen with the keyboard and check that
   the search field has a visible focus ring.
3. Start typing immediately. Enter a query with no matches, then clear it.
   Move past the visible rows with the arrow keys and press Enter. Only
   the chosen family should change. Verify the point size and the other
   family are unchanged.
4. Reopen and try Escape, a second trigger click and an outside click
   separately. Each should dismiss without committing. Reopen to check
   the query is empty. Repeat with **Monospace font**.
5. If more than five icon or cursor themes are available, search that menu
   too. Short lists keep the compact controls.

### Named palettes

- Select Clay, open **+**, then click Clay again. The editor should
  close immediately. Reopen it and click **−** to check the same behavior.
- Enter a name and change a color. Click Default, Iris and Clay in quick
  succession. The selected outline and desktop should settle on Clay
  without another pointer movement. Click the pencil to resume editing.
  Verify that both the name and the edited color survived. Cancel the copy
  and check that **+** returns. Repeat with reduced motion enabled.

To verify saving and applying a copy, follow these steps.

1. Select Iris and click **+**. Name the copy `Aurora`. In Dark, pick the
   Clay accent and check the preview. Switch to Light. Its colors should
   still match Iris. Try a white background in Dark and check that Save
   stays disabled and the last readable preview remains visible.
2. Fix the background, then save. The new card should be selected. Revert
   should restore the previous selection and leave the card available.
   Select it again, Apply, then leave and return. Try saving a duplicate
   or the reserved name `iris`. Neither should replace existing artwork.
3. The preview keeps new cards in memory. In a live test account, save a
   uniquely named card and reopen Settings to verify it persists.

### Power sources and menus

- Compare the desktop and laptop presets on Appearance, Power Management
  and Sound. Only the laptop offers preview power selection, battery
  material and wallpaper rules, battery profile editing and battery sounds.
- In a live laptop session, plug and unplug power with an unsaved theme.
  Preview power should follow the source and the theme draft should remain.
  The battery controls should stay available while plugged in.
- Open Panel material. Click the same trigger again, including its chevron.
  The menu should close and leave the value unchanged. Repeat with the
  battery menu and check outside click, Escape and keyboard selection.
  With little room below the trigger, check that the list opens above it
  when there is sufficient space.

## Visual checks

1. Open Display in light and dark schemes. In normal contrast, check that
   groups stand out from the canvas and fields from the group. Search,
   menus and position fields should have no resting outline. Rows should
   have no horizontal rules.
2. Tab into a position field. Check that focus is visible and moves with
   the keyboard. In the multi-display preset, verify that the check mark
   still identifies the edited display after focus moves away.
3. Enable high contrast and return to Display. Check for distinct group
   and control outlines and separators inset equally on both sides. Turn
   high contrast off and verify that the outlines disappear.
4. Open a shell preview with a controls drawer. Compare its groups and
   fields with Settings at the same contrast setting.

For an optional visual comparison of selected segments and group edges,
export the Appearance gallery.

```bash
cargo run --locked -p tessera-settings --example theme-gallery -- /tmp/tessera-themes zh-CN
```

## User Accounts

Run these commands separately from the workspace root.

```bash
cargo run --example settings-preview -- users
cargo run --example settings-preview -- --size 420x820 users
```

1. Check that Alex Morgan and the 64 px initials share a row. Account
   and Sign-in & security should sit side by side in the wide window.
   The narrow layout stacks them. Only the current profile should appear.
   On a live installation with a supported user manager, look for Manage
   users inside Account. Try both languages and larger text.
2. Edit the name with the pencil. Cancel once, then save a new name.
   The initials should change while the login stays `alex`. Check that
   there is no Apply bar.
3. Click the avatar or Change photo. Cancel the file chooser, then try a
   wide image. Zoom in and move both axes. Cancel the crop and verify the
   previous portrait returns. Repeat with Use photo. Open Photo options,
   cancel Reset photo once, then confirm it. Verify the initials return.
   An unreadable image should allow another attempt without a path field.
4. Select Change password. Cancel once, then confirm. The preview should
   show a preview-only notice. No terminal or password field should open.
   Screen lock settings should open Power Management.
5. Restart the example. Check that the original example profile returns.
   The installed Settings application uses real accounts even with a mock
   compositor socket. For a read-only check there, cancel before confirming
   changes. Expect no pencil or account type without AccountsService and
   no password action without a supported terminal and password tool.

## Privacy

```bash
cargo run --example settings-preview -- privacy
```

The example uses in-memory permissions. The installed Settings application
talks to the real portal even with a mock compositor socket.

1. Check that four OBS grants for eDP-1 appear together and the row shows
   sharing activity. Open **Details** and find the active grant.
2. Choose **Revoke**, then **Cancel**. All four entries should remain.
   Repeat and confirm. Refresh and check that three OBS grants remain,
   the active indicator disappears and the Firefox permission is unchanged.
3. Cancel **Revoke All** once, then confirm it. Refresh should leave the
   list empty. Restart the example to restore the fixtures.

## About this device

```bash
cargo run --example settings-preview -- --device ThinkPad
cargo run --example settings-preview -- --device ThinkPad --size 420x820
```

1. Check that the drag hint stays under the illustration. In a wide window,
   the manufacturer, model, processor and RAM appear beside it. Narrow the
   window and check that the model moves below the illustration and the
   specifications move to Hardware. Each value should appear once.
   Click the illustration to replay.
2. Drag slowly to the right. The front edge of the laptop should move right.
   Drag past either stop, then reverse slightly. The device should respond
   immediately. Hold still, then release. Check for a smooth return without
   a second opening animation.
3. Try horizontal touchpad scrolling and Shift + wheel over the device.
   Vertical scrolling should move the page. With reduced motion enabled,
   check that release restores the resting pose immediately.

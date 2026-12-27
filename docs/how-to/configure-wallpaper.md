# How to Configure the Wallpaper

Configure the wallpaper interactively with live preview in
**Settings → Appearance → Wallpaper** (`tessera-settings appearance`), or edit the
`[wallpaper]` table directly in `$XDG_CONFIG_HOME/tessera/config.toml`. A valid
save replaces the live wallpaper; an invalid schema or an asset that cannot be
loaded leaves the previous wallpaper visible.

In Settings, select **Image** or **Video**, click **Choose file**, then
check the desktop preview before selecting **Apply**. To restore the
built-in image, switch to **Image** and select **Use default** if a custom
image is selected. Canceling the file chooser leaves the selection intact.

Animated wallpapers (video and animated GIF/WebP) automatically suspend
decoding and playback while the session is locked or covered by a fullscreen
window, and by default also pause on battery or in Power Saver mode
(`pause_on_battery = true`).

Unset `TESSERA_WALLPAPER` while testing persistent configuration. That variable
is a process-start source override and takes precedence over the table.

## Image Wallpaper

Set a still or animated image (PNG, JPEG, WebP, GIF, BMP, TIFF, QOI):

```toml
[wallpaper]
mode = "image"
source = "/home/user/Pictures/wallpaper.webp"
```

Omit `source` in image mode to use the built-in wallpaper. Relative paths
resolve from the directory containing `config.toml`.

## Video Wallpaper

Set a looping video that `ffmpeg` can decode:

```toml
[wallpaper]
mode = "video"
source = "/home/user/Videos/ambient.webm"
```

Set `pause_on_battery = false` if you want animated wallpapers to keep playing
while running on battery power:

```toml
[wallpaper]
mode = "video"
source = "/home/user/Videos/ambient.webm"
pause_on_battery = false
```

Setting `reduced_motion = true` under `[ui]` freezes video playback on its
current frame.

# Persona

`tessera_avatar::persona::Profile` resolves the effective user's account name,
display name, initials and group labels. These fields are for presentation only.
The optional `persona` feature adds static photo support.

## Portrait selection

Settings, Dial and the centered lock screen use the first decodable
image in this order.

1. The Settings override at `$XDG_DATA_HOME/tessera/avatars/selected-portrait`.
2. `face.png`, `face.jpg`, `face.webp`, then `face` in that same directory.
3. `~/.face`, then `~/.face.icon`.

If no photo is usable, show the first alphanumeric character of up to two
display-name words, then fall back to the username initial. Examples include
`JD` for Jane Doe and `明` for 明月. An unknown account with no usable name gets
a silhouette. The account color stays the same across all three surfaces.

The default data home is `~/.local/share`. Settings atomically saves a
512-pixel square PNG. **Automatic portrait** removes only this override.
Original photos remain intact. Unreadable selections are skipped at startup.

## Rendering and reload

The portrait pipeline crops the first decoded frame to a square and applies a
circular mask. The host uploads one 256 × 256 RGBA texture. Portraits never
request animation frames.

Dial and the centered lock screen watch the selection and photo
paths. A change triggers a debounced reload. A partial write keeps the last
usable portrait during bounded retries. Removing all photos restores the
account initials. An initial texture upload failure uses the same fallback.

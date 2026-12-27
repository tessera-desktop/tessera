# tessera-avatar

`persona::Profile` resolves local account display names and initials.
Authentication belongs to the lock host and the security domain.

The `persona` feature supplies static portraits to Settings, Dial
and the centered lock screen. They share the same photo selection, circular
crop and account initials. Settings prepares pixels on a worker thread.
The shell and lock host upload photo textures on initial load and on file changes.

See the [persona reference](../../docs/reference/persona.md) for source order,
persistence and live reload.

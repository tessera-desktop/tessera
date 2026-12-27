# tessera-wl-client

Shared Wayland client event-loop and XKB keyboard helpers for Tessera's standalone Wayland clients.

## GPU presentation

Enable the `gpu` feature to use [shared Wayland presentation](../../docs/adr/0358-wayland-client-presentation.md).
Create one `Gpu` per client and one `Swapchain` per mapped surface.
Drop the swapchain before destroying its Wayland surface. The default
feature set keeps event-loop users independent of Vulkan and Optics.

## Responsibilities

- Common `wayland-client` queue dispatch, seat/keyboard XKB keymap handling, and surface utility glue shared by `tessera-shell-client`, `tessera-lock`, and `tessera-settings`.
- `PointerCursor` tracks pointer focus and applies visible or hidden cursor requests with the current enter serial. Shell, Settings and the preview inspector share it.
- Keeps Wayland client plumbing out of `tessera-primitives` and prevents duplicated boilerplate across first-party applications.

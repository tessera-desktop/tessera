# tessera-mpris

Synchronous [MPRIS 2.2](https://specifications.freedesktop.org/mpris/latest/)
controller over `tessera-dbus`. See [ADR-0363](../../docs/adr/0363-mpris-controller.md).

Subscribe with `Monitor::subscribe` before listing names. Resolve each player
once per owner lifetime. Read `Player::state` and check `State::allows` before
dispatching commands. The low-level `send` method encodes requests directly.
Check `CanEditTracks` on TrackList before edits and verify playlist availability
before activation. Positions and offsets use signed microseconds.

Run `cargo test -p tessera-mpris -p tessera-shell-dial -p tessera-dbus`.
The integration fixture needs `dbus-daemon` and starts an isolated session.

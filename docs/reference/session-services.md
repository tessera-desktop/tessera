# Session Service Commands

`tessera` supervises `tessera-shell`, `tessera-idle`, `tessera-networkd`,
`tessera-bluetoothd` and, in physical sessions, `tessera-auth`.
`tessera-idle` starts `tessera-lock`. Installed session binaries must be
siblings of `tessera`: the compositor resolves each one next to its own
executable, verifies ownership and mode, and refuses a replacement found on
`PATH`. A missing sibling is reported as an unavailable service rather than
silently substituted.

## System Authentication

In a physical DRM login, Tessera starts `tessera-auth` automatically.
Nested, headless and preview sessions leave registration to their host.
Install the [core package](../how-to/build-and-run.md) including the
matching sibling binary. Do not run it by hand or start it as a second
service. `tessera-auth --version` and `--help` work without a session.

If another provider manages authentication, set
`TESSERA_AUTH_AGENT=external` in the compositor's launch environment.
That provider must arrange its own startup. A recognized registration
conflict leaves the existing provider in place for the session. Otherwise
the supervisor backs off after failure for up to 60 seconds between attempts.
A missing listener does not prevent login. The system retains its existing
policies, including outright denials and operations allowed without a prompt.

### Respond to a challenge

Check the action ID, description and account before continuing. Use Left
and Right to choose among offered accounts, Up and Down to read additional
pages, then Tab and Enter or click Continue. Enter submits one masked answer.
Escape or Ctrl+Alt+Escape cancels. Unexpected request? Cancel it. No caller
identity is inferred from the description.

A challenge expires after 120 seconds. Another prompt, a locked session,
an inactive VT or powered-off outputs can prevent it from opening. Locking
or leaving the VT cancels an open conversation. The panel displays no
plaintext answer, but a display share may show the action and account.
The listener keeps no password history. A failed attempt requires a new
request. The system helper and its PAM configuration determine supported
authentication methods.

### Verification

Use the simulated panel to check layout, localization and keyboard operation.
Use dummy input only. This preview cannot authorize a system operation.

```sh
cargo run --locked --example prompts-preview -- --kind auth
```

For physical acceptance use a disposable local login on a test machine.
Check the user journal for the registration message, then choose an installed
action which requires authentication under that account's policy. For
example, if UDisks is installed:

```sh
journalctl --user -u tessera.service -b -g 'tessera-auth|auth:'
pkcheck --action-id org.freedesktop.udisks2.filesystem-mount-system --process "$$"
pkcheck --action-id org.freedesktop.udisks2.filesystem-mount-system --process "$$" --allow-user-interaction
```

These checks request an authorization decision without mounting a disk.
Check cancellation first. Confirm the requester returns, focus recovers and
no input reaches an underlying editor. Repeat while locking, switching VT
and closing the requester. In a fresh test session check a successful
conversation last, since the policy can retain authorization. Verify that
logging out removes registration and a subsequent login registers once.
If a check is allowed outright or explicitly denied, it cannot exercise
interactive authentication. Do not weaken policy to force a prompt.

See [ADR-0359](../adr/0359-session-polkit-agent.md) for process boundaries
and the [listener tests](../../crates/tessera-auth/README.md) for isolated
registration, failure and cancellation coverage.

## Lock Screen

| Command or option | Result |
|-------------------|--------|
| `tessera-lock` | Lock the Wayland session connected by `WAYLAND_DISPLAY`. |
| `tessera-lock --ready-fd FD` | Write one byte after the compositor confirms that the secure frame was presented on every output. `FD` must be an inherited, writable descriptor. |
| `tessera-lock --help` | Print local usage without connecting to Wayland. |
| `tessera-lock --version` | Print the package version. |

The command exits with status `0` after authenticated unlock. A setup,
protocol, or rendering failure exits nonzero. An unavailable authentication
service leaves the secure lock active and displays an error. If a confirmed
lock client disappears, the compositor keeps the session fail-closed;
restarting a different locker cannot take over that lock.

## Idle Coordinator

| Command or option | Default | Result |
|-------------------|---------|--------|
| `tessera-idle` | — | Run one idle coordinator for the current session. |
| `--lock-now` | off | Ask the running coordinator to lock; start the sibling lock screen directly if the coordinator is unavailable. |
| `--dim-after SECONDS\|off` | `300` | Set or disable the backlight-dim stage. |
| `--lock-after SECONDS\|off` | `600` | Set or disable the automatic lock stage. |
| `--off-after-lock SECONDS\|off` | `30` | Delay from secure lock to physical display power-off. |
| `--suspend-after SECONDS\|off` | `off` | Set or disable the logind suspend request. |
| `--dim-percent 1..100` | `30` | Set the dimmed hardware-backlight percentage. |
| `--socket PATH` | `$XDG_RUNTIME_DIR/tessera.sock` | Select the compositor IPC socket used for output power. |
| `--control-socket PATH` | `$XDG_RUNTIME_DIR/tessera-idle.sock` | Select the owner-only datagram control socket. |
| `--no-logind` | off | Disable lock-before-sleep monitoring, the sleep delay inhibitor, and automatic suspend. |
| `--help` | — | Print local usage. |
| `--version` | — | Print the package version. |

Timeouts cannot exceed 604800 seconds. Enabled dim, lock and suspend times must increase. Suspend requires automatic lock.
Invalid policy or a second live coordinator exits nonzero.

The compositor supplies validated options from `[idle]`; manual daemon
invocation is primarily for diagnostics. Nested sessions automatically
disable backlight dimming, physical output power, logind integration, and
suspend while retaining the lock stage.

See the [Configuration Reference](config.md#idle-and-locking) for persistent
policy, [How to Install and Verify the Lock Screen](../how-to/lock-screen.md)
for installation and PAM validation, and
[How to Configure Locking and Idle](../how-to/lock-and-idle.md) for the user
workflow.

## Network Service

| Command or option | Default | Result |
|-------------------|---------|--------|
| `tessera-networkd` | — | Run the out-of-process station-network service (ADR-0242). |
| `--socket PATH` | `$XDG_RUNTIME_DIR/tessera-networkd.sock` | Owner-only control socket. The service refuses a parent it does not own or one that is group/world-writable. |
| `--backend auto\|kestrel\|networkmanager\|mock` | from `[network] backend` | Absolute backend selection; `mock` exists for previews and tests only. |
| `--help` | — | Print local usage. |

The compositor never opens NetworkManager or Kestrel itself. It speaks
network protocol version 2 over the socket and renders the snapshot the
service publishes; without the service Dial reports the network
as unavailable. Upgrade the compositor and network service together. See the [Configuration Reference](config.md#network).

## Bluetooth Service

| Command or option | Default | Result |
|-------------------|---------|--------|
| `tessera-bluetoothd` | — | Run the out-of-process Bluetooth service (ADR-0339). |
| `--socket PATH` | `$XDG_RUNTIME_DIR/tessera-bluetoothd.sock` | Owner-only control socket. The service refuses a parent it does not own or one that is group/world-writable. |
| `--backend auto\|bluez\|mock` | `auto` | Backend selection; `auto` and `bluez` connect to `org.bluez` without D-Bus activation and never fall back to `mock`. `mock` exists for previews and tests only. |
| `--help` | — | Print local usage. |

The compositor never links `tessera-dbus` or opens BlueZ itself. It speaks
Bluetooth protocol version 1 over the socket and renders the snapshot the
service publishes; without the service Dial reports Bluetooth as
unavailable. Upgrade the compositor and Bluetooth service together.

## Desktop Shell

| Command or option | Result |
|-------------------|--------|
| `tessera-shell` | Run the supervised Wayland shell client hosting ordinary desktop chrome (Dock, Skylight, Dial, Echo, Pivot; [ADR-0297](../adr/0297-shell-client-panel-role-and-supervision.md)). |
| `tessera-shell --help` | Print local usage. |
| `tessera-shell --version` | Print the package version. |

The compositor spawns `tessera-shell` over a pre-authenticated Wayland socket
and automatically restarts it with bounded backoff if it exits unexpectedly.
Compositor-owned security overlays, prompts, and the session lock remain
outside `tessera-shell` so a shell crash never compromises session authority.

# tessera-auth

Session Polkit authentication listener for the physical Tessera desktop.
[ADR-0359](../../docs/adr/0359-session-polkit-agent.md) describes the trust
boundary. See the [session guide](../../docs/reference/session-services.md#system-authentication)
for installation, operator controls and acceptance checks.

## Process and private channel

The compositor launches this binary as the user. Its only private argument,
`--socket-fd FD`, names an inherited Unix `SOCK_SEQPACKET` endpoint.
The agent restores close-on-exec before contacting logind or Polkit. An
existing agent is never displaced. Exit 2 identifies a recognized duplicate
registration, exit 1 a startup failure and exit 0 a normal disconnect.

The wire is private to binaries from one build. Each packet has a one-byte
kind and nonzero big-endian u32 conversation ID, followed by zero or more
UTF-8 fields each prefixed by a big-endian u16 byte count. Limit 16 KiB
including header. No embedded NUL. Responses are a single line up to 1024
bytes. The compositor does not receive the Polkit cookie.

| Direction | Kind | Fields |
| --- | --- | --- |
| To compositor | B | Action ID, message, 1–32 identity labels in authority order |
| To compositor | P, I | One question or information string respectively |
| To compositor | F, E | No fields. Authentication failed or conversation ended respectively |
| To agent | S | One decimal zero-based index. Starts the authentication helper |
| To agent | R | One answer to the outstanding question |
| To agent | C | No fields. Cancel this conversation |

The listener rejects concurrent requests. Its GLib context serializes
cancellation and helper callbacks. It allows 120 seconds and briefly shows a
failure notice. End retires the UI regardless of authorization outcome.
A successful conversation callback reports completion to the library.
Only the system helper can establish proof of identity.

## Verification

Install development files for `polkit-agent-1`, `gio-unix-2.0` and
`libsystemd`, a C compiler, pkg-config and dbus-daemon. From the workspace:

```sh
cargo nextest run --locked -p tessera-auth
cargo nextest run --locked -p tessera -p tessera-shell-compositor -E 'test(auth)'
```

The native tests compile test-only translation units. They substitute
helper entry points, supply simulated logind results and exercise real
listener registration on a private bus. They never prompt for a password.

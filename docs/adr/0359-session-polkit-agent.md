---
id: ADR-0359
title: "Session Polkit agent and compositor-owned authentication"
status: accepted
date: 2026-12-28
scope: runtime/session, shell/authentication, packaging
superseded_by: null
negative_knowledge: true
---

# 0359. Session Polkit agent and compositor-owned authentication

- Status: Accepted
- Date: 2026-12-28

## Context and problem statement

A local session can mount removable media or change networks for months
without an authentication challenge. When a system service does require
proof of identity, installing polkitd alone leaves the desktop without a
conversation partner. Ordinary policy denials must remain denials. A system
action can also originate outside Tessera, including from a sandbox or an
application operated by an Actor.

## Decision drivers

Keep system policy and PAM under distribution control. Preserve the
[compositor D-Bus boundary](0207-compositor-dbus-isolation-and-prebaked-cursor-strategy.md)
and the compositor's physical input and lock gates. A stalled authentication
helper must never stall presentation. A development session must never
appropriate a real user's authentication requests.

## Decision outcome

Ship one nonprivileged sibling, `tessera-auth`, in the core component.
The physical compositor starts it through the existing asynchronous child
launcher. The listener registers an explicit local, active logind session.
An inherited session ID and the user's logind display are ordered fallbacks
only for processes outside a login session, such as systemd user services.
A stale explicit choice fails closed. Polkit remains the final authority on
whether registration matches the caller. There is no UID-wide registration.

The child confines the GLib event loop, system bus, identity lookup and
[PolkitAgentListener](https://polkit.pages.freedesktop.org/polkit/PolkitAgentListener.html)
subclass to its own process. The C adapter uses the installed GObject headers
and [PolkitAgentSession](https://polkit.pages.freedesktop.org/polkit/PolkitAgentSession.html)
for the distribution's authentication helper. Rust handles session process
bootstrap, supervision and UI orchestration. The system service requesting
the check owns execution. Polkit and its helper own the cookie, authentication
outcome, policy, retries by the caller and any retained authorization.

### Invariants and behavioral boundaries

- **Private UI.** A fresh anonymous packet socket connects each generation to
  its parent. The compositor admits only its trusted sibling. The child checks
  the socket type, peer UID and parent PID. This authenticates the relationship,
  without claiming executable attestation against an arbitrary same-UID parent.
  No command, path, public IPC scope or Wayland role grants access to this UI.
- **Deliberate consent.** Show action ID, message and offered Unix identities.
  Require an explicit selection even for passwordless authentication. Treat
  descriptions as display text. Never infer a trustworthy caller or AI origin
  from a supplied message, application name or command line.
- **One owner.** Only one interactive prompt may occupy the compositor.
  Busy, inactive, locked and powered-off states decline new requests. Lock,
  VT loss, user dismissal, authority cancellation or loss, timeout and channel
  failure retire the conversation. Late packets cannot resolve a new dialog.
- **Credential handling.** Direct physical keys only to the compositor's
  authentication panel. Preserve lock and emergency dismissal. Suppress
  ordinary shortcuts, consume the closing batch and retire delayed Slow Keys
  before returning input to applications. The desktop control lease pauses,
  and IPC input injection is refused. The renderer sees mask glyphs. All responses, even
  echo-on questions, are masked. Wipe owned answer and transport buffers.
  No clipboard, secret service, command line, telemetry or log transports
  answers. The compositor and listener are trusted with transient plaintext.
  Library-internal copies, OS memory and a compromised user account remain
  outside these guarantees. Screen sharing can show the masked panel.
- **Availability.** Every request expires. The socket is in the existing
  epoll set. Both peers use bounded nonblocking messages. The child gets
  bounded restart backoff. Registration conflict leaves the existing provider
  alone. Failure never relaxes policy or prevents desktop login.

## Rejected alternatives and negative knowledge

- **External agent as the sole implementation.** Mature agents work for
  installations that choose them. Ordinary client windows cannot participate
  in Tessera's compositor-owned prompt and Actor exclusion paths. Keep an
  explicit deployment override for such sessions.
- **In-process listener or shell client.** Linking GLib, NSS and authentication
  callbacks into the display server adds blocking work and failure modes.
  Ordinary shell restarts would interrupt a sensitive interaction.
- **Reuse generic vault IPC.** An application-supplied title and one returned
  password cannot represent identity review, cancellation and several PAM
  questions. The system variant shares visual primitives only.
- **Implement helper protocol, policy, password storage or PAM directly.**
  Each would duplicate distribution behavior or add a privileged component.
  Use the installed library and leave Sigil, Portal and lock authentication
  independent.
- **Separate repository or user unit.** The private wire and renderer evolve
  with the compositor. A second release line or an independently started
  service adds ordering and credential-channel problems with no other consumer.

## Consequences

The core package gains Polkit, GLib and libsystemd build dependencies. Only
the listener links the Polkit libraries. Upgrades ship the pair together.
This design limits prompts to one seat-bound session, Unix user identities
and bounded textual conversations. A policy denial, missing agent, headless
session or unsupported identity cannot fall back to administrator execution.
A fresh attempt after failure requires another challenge.

## Verification

`check-boundaries` and the session ELF checks enforce linkage isolation.
The [listener tests](../../crates/tessera-auth/README.md) use a private
D-Bus authority and simulated helper callbacks. Runtime tests drive real
packet sockets and headless chrome with literal fixtures. The
[session guide](../reference/session-services.md#system-authentication)
separates preview, policy checks and physical login acceptance.

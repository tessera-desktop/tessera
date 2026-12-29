---
id: ADR-0364
title: "On-demand wireless discovery, orthogonal scan state, and zero-polling radio services"
status: accepted
date: 2026-12-29
scope: [bluetooth, network, desktop/system, runtime, dbus, shell/dial, power]
superseded_by: null
negative_knowledge: true
---

# 0364. On-demand wireless discovery, orthogonal scan state, and zero-polling radio services

- Status: Accepted
- Date: 2026-12-29
- Deciders: Tessera Maintainers
- Amends: [ADR-0162](0162-wireless-network-subsystem-and-iwd-bridge.md), [ADR-0175](0175-bluetooth-peripheral-subsystem-and-bluez-bridge.md), [ADR-0242](0242-networkmanager-owns-station-networking-behind-a-neutral-service.md), [ADR-0339](0339-out-of-process-bluetooth-service.md)
- Related: [ADR-0200](0200-event-driven-wireless-subsystem-and-station-lifecycle.md), [ADR-0281](0281-session-loss-and-service-stop-are-bounded.md), [ADR-0347](0347-rename-control-center-to-dial.md)

---

## Context and Problem Statement

An audit of live wireless power and discovery behavior across `tessera-bluetoothd`,
`tessera-networkd`, `tessera`, and Dial revealed four structural defects that
violated low-power desktop discipline and created subtle UI bugs:

1. **Connectivity and discovery were conflated into single enums.**
   `WifiLinkState` and `BluetoothLinkState` each carried a `Scanning` variant
   alongside `Connected`, `Idle`, and `Disconnected`. Because a radio can scan
   while already connected:
   - `KestrelBackend` and `NetworkManagerBackend` kept `wifi_state = Connected`
     during an active scan while connected, leaving Dial's scan indicator
     stationary on manual refresh — while the compositor runtime briefly
     overwrote `status.wifi_state = Scanning`, dimming Skylight's Wi-Fi mark.
   - `BluezBackend` let `Scanning` preempt `Connected`, hiding link state while
     discovering a second peripheral.
   - Audio feedback (`observe_wifi`) had to special-case `WifiLinkState::Scanning`
     to avoid false disconnect cues.

2. **Unconditional auto-scan on detail-page entry and uncancelled Bluetooth scans.**
   Opening Dial's Wi-Fi or Bluetooth detail page unconditionally triggered active
   discovery even when the radio already held a live link. Opening the panel just
   to inspect status, disconnect a headset, or toggle a switch caused avoidable
   off-channel Wi-Fi latency spikes, 2.4 GHz Bluetooth A2DP audio contention,
   and extra radio power draw. Worse, leaving the Bluetooth page, closing Dial,
   or initiating `Pair`/`Connect` did not release Tessera's discovery session,
   leaving BlueZ scanning for the full 20-second safety ceiling.

3. **Periodic D-Bus polling in `BluezBackend` and timer polling in both daemons.**
   Unlike Kestrel and NetworkManager, `BluezBackend` did not subscribe to D-Bus
   signals: it issued a full `GetManagedObjects` dump every 2 seconds forever.
   In addition, `BluezBackend::open()` did not verify `NameHasOwner("org.bluez")`
   before calling BlueZ, risking accidental D-Bus activation. Both
   `tessera-bluetoothd` and `tessera-networkd` also polled `UnixListener::accept`
   every 50 ms (`ACCEPT_POLL`) and woke their worker threads every 250–500 ms
   (`IDLE_CADENCE`) forever, preventing deep CPU C-states at idle.

4. **Client polling inside the compositor.**
   Both `tessera/src/bluetooth.rs` and `tessera/src/network.rs` polled
   `events_rx.try_recv()` on a 100 ms `commands.recv_timeout` loop even while
   connected and idle — adding 20 wakeups/second inside the compositor and up to
   100 ms of artificial event latency.

## Decision Drivers

- **Quiet when connected, on-demand when needed.** Once connected, wireless
  radios remain in their low-energy state; active discovery occurs only when
  explicitly requested by the user or when entering a wireless detail page while
  powered and disconnected/idle.
- **Orthogonal state modeling.** Link connectivity and active discovery are
  independent facts and must not overwrite one another.
- **Zero idle wakeups.** An idle desktop with steady wireless state must produce
  zero timer wakeups and zero D-Bus traffic across `tessera-bluetoothd`,
  `tessera-networkd`, and their compositor client threads.
- **Bounded, cleanly cancelled Bluetooth discovery.** Active Bluetooth discovery
  must stop immediately when the user leaves the Bluetooth page, closes Dial,
  clicks the scan toggle while scanning, or starts pairing/connecting, while
  retaining the 20-second hard ceiling for CLI/MCP callers.
- **Clean break, KISS.** Remove the conflated `Scanning` link-state variants
  rather than keeping dead enum values, and use minimal standard Linux primitives
  (`poll(2)` + `eventfd(2)` + `Condvar` + D-Bus match rules) with no new crates.

## Considered Options

- **Option A — Minimal UI patch only:** Stop auto-scanning in Dial and keep the
  existing link-state enums and polling loops.
- **Option B — Full orthogonal state + symmetric on-demand discovery + event-driven daemons & clients:**
  Break clean on the domain enums, add `StopBluetoothScan` / `Request::StopScan`,
  make `BluezBackend` D-Bus signal-driven with server-side match filtering and
  burst coalescing, and eliminate all timer polling in both daemons and
  compositor client loops.

## Decision Outcome

Chosen option: **Option B**. It resolves the domain modeling flaw, the radio
power/contention policy, and the CPU wakeup root causes in one coherent design.

### 1. Orthogonal Connectivity and Discovery State (`tessera-desktop`, `tessera-network`, `tessera-bluetooth`)

- Remove `Scanning` from both `WifiLinkState` (`Disabled | Disconnected | Connecting | Connected`)
  and `BluetoothLinkState` (`Disabled | Unavailable | Idle | Connected`).
- Add orthogonal discovery flags:
  - `SystemStatus::wifi_scanning: bool` and `SystemStatus::bluetooth_scanning: bool` (`#[serde(default)]`).
  - `NetworkSnapshot::wifi_scanning: bool` (`#[serde(default)]`, `tessera-network` protocol v3).
  - `BluetoothSnapshot::scanning: bool` (`#[serde(default)]`, `tessera-bluetooth` protocol v2).
- Add `SystemAction::StopBluetoothScan` (`bluetooth.stop_scan` in `tessera-protocol`,
  `Request::StopScan` in `tessera-bluetooth`, `BluetoothBackend::stop_scan()`).
- Stop optimistically mutating `status.wifi_state` on `SystemAction::ScanWifi`
  in the compositor runtime; both Wi-Fi and Bluetooth scan state follow confirmed
  service snapshots.

### 2. Symmetric On-Demand Wireless Discovery Policy (`tessera-shell-dial`, `BluezBackend`)

- **Quiet when connected:** Entering `Page::Wifi` when `wifi_state != Disconnected`
  (including `Connected` and `Connecting`) or `Page::Bluetooth` when
  `bluetooth_state != Idle` (including `Connected`) emits **no** scan action.
- **Auto-discover only when needed:** Entering `Page::Wifi` when powered,
  `Disconnected`, and not already scanning emits one `ScanWifi`. Entering
  `Page::Bluetooth` when powered, `Idle`, and not already scanning emits one
  `ScanBluetooth`.
- **Manual discovery on demand:** Clicking the header scan button starts
  discovery whether connected or disconnected. On `Page::Wifi`, clicking while
  already scanning is a no-op. On `Page::Bluetooth`, clicking while scanning
  emits `StopBluetoothScan` (toggle semantics).
- **Immediate Bluetooth discovery release:**
  - Leaving `Page::Bluetooth` (Back, Escape, page switch, Dial close, or Echo
    switch) emits `StopBluetoothScan` whenever Dial observed an active scan or
    requested one.
  - `BluezBackend::pair()` and `BluezBackend::connect()` release Tessera's own
    active discovery session before invoking BlueZ `Pair` / `Connect`, eliminating
    2.4 GHz inquiry/paging contention.
  - `BluezBackend::stop_scan()` only calls `Adapter1.StopDiscovery` when Tessera
    owns an active discovery session (`discovery_deadline.is_some()`), so it is
    idempotent and never disrupts external D-Bus clients.
  - The 20-second `DISCOVERY_WINDOW` remains as a hard ceiling for non-UI callers.

### 3. Event-Driven, Zero-Idle-Wakeup Radio Services and Clients

- **`tessera-env::signals::ShutdownSignal`:** Combines an `AtomicBool` with a
  non-blocking `eventfd(2)` written inside the async-signal-safe `SIGINT`/`SIGTERM`
  handler. Both `tessera-bluetoothd` and `tessera-networkd` replace their 50 ms
  `ACCEPT_POLL` sleep loops with blocking `poll(2)` on `(listener_fd, event_fd)`.
- **`tessera-dbus` signal & lifecycle improvements:**
  - Add `Connection::close()` so dropping a backend actively unblocks and
    terminates its signal-listener thread with zero thread or FD leaks.
  - Add `MessageStream::for_match_rules(conn, rules)` and `arg0=` matching in
    `SignalFilter` so one signal thread can subscribe to precise server-filtered
    rules.
- **Signal-driven `BluezBackend` (no 2-second polling):**
  - `BluezBackend::open()` checks `NameHasOwner("org.bluez")` first so BlueZ is
    never D-Bus-activated.
  - Subscribes via `MessageStream::for_match_rules` to `org.bluez`
    `ObjectManager` signals, `PropertiesChanged` with `arg0='org.bluez.Adapter1'`
    and `arg0='org.bluez.Device1'`, and `NameOwnerChanged` with `arg0='org.bluez'`.
    High-frequency unrelated signals (`GattCharacteristic1`, `MediaPlayer1`,
    `MediaTransport1`) are filtered out by `dbus-daemon` before reaching the
    process; noisy device property updates (`RSSI`, `TxPower`, `ManufacturerData`,
    `ServiceData`) are ignored locally; relevant bursts coalesce over a 150 ms
    window.
- **Deadline-driven daemon workers (`tessera-bluetoothd`, `tessera-networkd`):**
  - `BluetoothBackend` and `NetworkBackend` expose `set_waker` and
    `next_deadline()`.
  - Signal threads wake the worker immediately via `WorkerMsg::Wake`.
  - When `next_deadline()` is `None` and the backend is live, the worker blocks
    indefinitely in `Receiver::recv()` — **zero wakeups per second at idle**.
  - `KestrelBackend` and `NetworkManagerBackend` likewise close their signal
    connections on `Drop` and ignore non-projected signal noise (such as
    `Device.Signal`-only updates on Kestrel).
- **Zero-polling compositor clients (`tessera/src/bluetooth.rs`, `tessera/src/network.rs`):**
  - The reader thread applies incoming events directly to the shared snapshot and
    signals disconnects through a bounded `Mutex + Condvar` mailbox. The client
    loop blocks indefinitely until a command, disconnect, or handle drop arrives.

### Invariants & Behavioral Boundaries

- `[INV-WIRELESS-ORTHOGONAL-SCAN]`: Link connectivity (`WifiLinkState`,
  `BluetoothLinkState`) and discovery activity (`wifi_scanning`,
  `bluetooth_scanning`) are orthogonal fields; active discovery never overwrites
  a live `Connected` link state.
- `[INV-WIRELESS-QUIET-WHEN-CONNECTED]`: Entering Dial's Wi-Fi or Bluetooth
  detail page while connected never triggers an automatic radio scan; discovery
  while connected requires explicit user action.
- `[INV-BT-RELEASE-ON-EXIT]`: Tessera releases its own BlueZ discovery session
  immediately on leaving the Bluetooth page, closing Dial, toggling scan off,
  disabling Bluetooth, or starting `Pair`/`Connect`, and always within the
  20-second `DISCOVERY_WINDOW` ceiling.
- `[INV-RADIO-ZERO-IDLE-WAKEUP]`: When steady and idle with no active scan or
  retry deadline, `tessera-bluetoothd`, `tessera-networkd`, and their compositor
  client threads perform zero periodic timer wakeups and zero D-Bus polls.
- `[INV-BT-NO-ACTIVATION]`: `BluezBackend::open()` checks `NameHasOwner("org.bluez")`
  before issuing any BlueZ call and never D-Bus-activates a stopped service.

## Rejected Alternatives & Negative Knowledge

### Option A — UI-only auto-scan removal
- **Why considered**: Smallest diff; avoids touching backend traits, D-Bus
  handling, and daemon protocols.
- **Why rejected**: Left three root defects unfixed: (1) manual Wi-Fi scan while
  connected remained visually broken because `WifiLinkState::Connected` masked
  `Scanning`; (2) leaving the Bluetooth page still leaked up to 20 s of active
  radio discovery; and (3) idle CPU wakeups from 2 s `GetManagedObjects` polling,
  50 ms accept loops, 250–500 ms worker ticks, and 100 ms compositor client
  loops dominated real steady-state power draw far more than occasional scans.

### Keeping `Scanning` in `WifiLinkState` / `BluetoothLinkState` as deprecated variants
- **Why considered**: Avoids bumping the internal Unix-socket protocol versions.
- **Why rejected**: Both daemon sockets are private per-user sibling contracts
  with explicit `Hello { version }` negotiation. Leaving dead enum variants would
  preserve ambiguity in every exhaustive match across the workspace. Breaking
  clean keeps the state machine minimal and compiler-verified.

### Re-enabling Intel `btusb` USB runtime autosuspend from Tessera
- **Why considered**: Disabling USB autosuspend keeps the USB controller active.
- **Why rejected**: USB runtime PM policy is host kernel/udev configuration
  (and on this hardware is deliberately pinned to avoid an Intel firmware-download
  race during bring-up). A desktop shell must never override host udev/modprobe
  hardware quirks; Tessera's responsibility is radio discovery discipline and
  zero idle userspace wakeups.

## Consequences

### Positive
- Connected Wi-Fi and Bluetooth sessions remain completely undisturbed when
  opening Dial, while manual scanning works cleanly with accurate spinner
  feedback and zero loss of connected status.
- Leaving the Bluetooth page or clicking Pair/Connect stops RF discovery
  immediately, improving pairing/connection reliability and reducing battery use.
- Steady-state idle wakeups and D-Bus traffic drop to zero across
  `tessera-bluetoothd`, `tessera-networkd`, and the compositor's wireless client
  threads, while state updates propagate with sub-millisecond latency.

### Negative / Trade-offs
- Internal daemon socket protocols bump (`tessera-bluetooth` v1 -> v2,
  `tessera-network` v2 -> v3); sibling binaries must be upgraded together (already
  guaranteed by `trusted_sibling_program` and `make install`).
- `BluezBackend` relies on BlueZ emitting standard `ObjectManager` and
  `PropertiesChanged` signals on the system bus; a synthetic mock D-Bus server
  in tests must emit signals (or trigger commands) rather than relying on a
  2-second background refresh.

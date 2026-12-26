[Verification Index](index.md) > [Manual Verification Playbook](manual-verification.md) > Network Hardware Acceptance

---

# Network Hardware Acceptance

This is the Layer 4 acceptance gate for the station-network service
(`tessera-networkd`,
[ADR-0242](../../../adr/0242-networkmanager-owns-station-networking-behind-a-neutral-service.md)). It complements the automated fake-daemon suites with checks on a
real radio and a running Kestrel or NetworkManager service.

## 1. Automated live checks

Run the [live test](../../standards/testing.md#5-live-tests) for the active
provider. The Kestrel test reads a snapshot. The NetworkManager test also
subscribes over the daemon socket and requests a Wi-Fi scan. Neither test
edits saved profiles.

```bash
cargo nextest run --locked -p tessera-network-system --run-ignored only \
  -E 'test(live_kestrel_backend_reads_real_snapshot)'
# On a NetworkManager host
cargo nextest run --locked -p tessera-network-system --run-ignored only \
  -E 'test(live_networkmanager_service_publishes_a_real_snapshot)'
```

The real-hardware test caught a `Settings.ListConnections` object-path bug that
the fake API had masked; keep this gate in the release checklist.

## 2. Station operations (isolated test AP required)

Do not run these on a host whose only uplink is the interface under test.
Use a disposable access point and a wired/out-of-band console.

```bash
# Creates and deletes a non-autoconnecting profile named tessera-live-test.
# Skips when polkit cannot authorize the create; run it in a desktop session.
cargo nextest run -p tessera-network-system --run-ignored only \
  -E 'test(live_networkmanager_profile)' --no-capture
```

- [ ] Auto selects Kestrel first and uses NetworkManager when Kestrel is
      absent. Explicit selection of a stopped service reports unavailable
      and leaves it stopped.
- [ ] Scan lists access points with correct security and signal bars.
- [ ] Connect to WPA2-PSK, WPA3-SAE, and open networks; disconnect; reconnect.
- [ ] Forget a saved network; verify the profile is gone from `nmcli`.
- [ ] Toggle auto-connect on a saved network; verify `connection.autoconnect`.
- [ ] Toggle the radio off/on; verify Wi-Fi disabled and restored.
- [ ] As an unprivileged user whose polkit policy denies settings changes,
      verify a named refusal is surfaced, not a retry loop or a fabricated
      success.
- [ ] On a wired-primary host, verify `NetworkState::Wired` and the physical
      interface name.
- [ ] Repeat on a Kestrel host with `backend = "kestrel"` and `backend = "auto"`.
- [ ] Unplug/replug a USB Wi-Fi adapter; verify the service adopts the new
      device path without a session restart.

## 3. Release rule

For changes to `tessera-network*`, complete sections 1 and 2 on the target
distribution. Record the date, host, distribution and provider version in the
[Support Matrix](support-matrix.md).

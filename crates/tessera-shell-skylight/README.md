# tessera-shell-skylight

Skylight floating status HUD (`Skylight`), calendar clock formatter (`clock`),
and low-battery modal barrier (`BatteryAlert`) for the Tessera shell
([ADR-0312](../../docs/adr/0312-glance-hud-moments-and-a-clicked-card.md),
[ADR-0349](../../docs/adr/0349-modular-shell-chrome-crates-and-component-previews.md)).

## Responsibilities

- `Skylight`: floating HUD card (time, Gregorian/lunar date, workspace strip,
  battery, network, quick jump to Dial) and transient system OSD reading
  moments (`OsdKind`, `OsdParams`).
- Shares edge-anchor and privacy-capsule geometry with
  `tessera-shell-compositor`'s `PrivacyIndicator` exclusively through
  `tessera_shell::privacy_slot`.
- `BatteryAlert`: exclusive modal barrier for low/critical battery
  warnings (`BatteryAlertParams`).

## Preview

```bash
cargo run --example skylight-preview -- --mode card
cargo run --example skylight-preview -- --mode battery --level 8
cargo run --example skylight-preview -- --mode battery-alert --percent 4 --critical
```

Press `7` to open the modal, `C` to toggle severity, Enter to dismiss and
`R` to reopen. See the [manual checks](../../docs/dev/guides/verification/previews/shell.md#skylight-battery-alert).

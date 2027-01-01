# tessera-shell-compositor

Compositor-owned trusted and scene-dependent chrome surfaces linked exclusively
by the `tessera` compositor binary
([ADR-0297](../../docs/adr/0297-shell-client-panel-role-and-supervision.md),
[ADR-0349](../../docs/adr/0349-modular-shell-chrome-crates-and-component-previews.md)).

## Responsibilities

- **Scene-dependent / compositor-live surfaces**: `Vista` (+ `layout::vista`),
  `Reel` (+ `layout::reel` + `preview`), `Aperture`, `HotZones`,
  `PrivacyIndicator`.
- **Trusted authority & security surfaces**: `AgentFeedback`,
  `ControlledWindowGuard`, `AppPicker`, `SecretPrompt`, `ConfirmPrompt`,
  `CapabilityPrompt`.

## Consent

Ordinary approvals start on Deny or Cancel. Duration selection and approval
are separate. Desktop control requires a physical press and release inside
Allow. Trusted prompts use the position of each button edge, since a single
frame may span several pointer events. See
[ADR-0361](../../docs/adr/0361-mosaic-design-and-consent.md).

## Boundaries

- `tessera-shell-client` must never depend on this crate (enforced by
  `cargo run -p xtask -- check-boundaries`).

## Previews

```bash
cargo run --example prompts-preview -- --kind capability
cargo run --example prompts-preview -- --kind auth
cargo run --example vista-preview -- --pick window
cargo run --example reel-preview -- --windows 5
cargo run --example aperture-preview -- --mode region
cargo run --example overlays-preview
```

For screen annotations see [Ink and its preview](../tessera-shell-ink/README.md).

The auth preview uses simulated identities and discards all responses. Keep real
credentials out of this preview. Use Left and Right to choose an account, Up and
Down to page through long requests, then Tab and Enter to begin. Escape cancels
at every step. The mock conversation never registers with Polkit.

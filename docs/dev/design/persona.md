# Persona Portraits

Persona presentation combines user-owned profile content with host-owned
product chrome. Content selection and rendering stay separate from visual
style so the lock screen, Dial and Settings can
share one profile without becoming the same composition. Account values are
defaults; they are not the same as authenticated Actor principals.

## Responsibility boundary

| Responsibility | Owner |
|----------------|-------|
| Presentation profile and account defaults | `tessera_avatar::persona` |
| Photo selection and initials | `tessera_avatar::persona` with the `persona` feature |
| Still-image normalization and live reload | `tessera_avatar::persona::portrait` |
| Fallback colors, silhouette and initials scale | `tessera-design` |
| Portrait size and placement | Presentation host |

The complete source and reload contract is documented in the
[Persona Reference](../../reference/persona.md). The
module boundary is recorded in
[ADR-0111](../../adr/0111-persona-as-shell-domain-with-feature-gated-portrait-runtime.md).

## Visual roles

| Role | Use |
|------|-----|
| `PersonaHeader` | Dial header and Settings account preview |
| `LockHero` | Centered lock composition |

Use one circular photo or disc without a decorative ring. The host supplies
the diameter. When no photo is available, the profile supplies a stable
username-derived seed. The design layer maps it to one of five muted fills
with white initials at a contrast ratio of at least 7:1. The color stays
constant across hosts, theme changes and display-name edits. An empty label
shows a head-and-shoulders mark.

## Custom content

User customization changes profile content, not the design role. The ordered
`PortraitConfig` contract resolves canonical Tessera still images,
then freedesktop-compatible faces. The same immutable
configuration drives initial loading and filesystem observation, so custom
content appears consistently across every consumer. Future display-name and
behavior settings belong to the same presentation profile rather than the
security-principal model.

Presentation code never discovers files or chooses source precedence.
The design layer receives a color seed and the label to draw. Usernames,
file paths and photo textures stay with the profile and host.

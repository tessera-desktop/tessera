---
id: ADR-0311
title: "Functional data/ tree, crate-owned embedded assets, and declarative DESTDIR staging"
status: accepted
date: 2026-12-15
scope: data, assets, xtask, packaging, ci
superseded_by: null
negative_knowledge: true
---

# ADR-0311: Functional data/ tree, crate-owned embedded assets, and declarative DESTDIR staging

- Status: Accepted
- Amended by: [ADR-0353](0353-archive-miracast.md) — Miracast-specific provisions are historical.
- Date: 2026-12-15
- Deciders: Tessera Maintainers
- Note: The root `Makefile` now owns staging. The installer and manifest checks formerly in `xtask` have been retired.
- Supersedes: [ADR-0241](0241-system-mirrors-the-install-prefix.md)
- Amends: [ADR-0069](0069-documentation-owned-installation-and-throwaway-development-staging.md)
- Amended by: [ADR-0338](0338-optional-miracast-module.md) — `casting` is an opt-in install component; default staging installs `core` and `agent`.
- Amended by: [ADR-0349](0349-modular-shell-chrome-crates-and-component-previews.md) — bundled shell icons move to `crates/tessera-shell-catalog/assets/icons/`.

---

## Context and Problem Statement

[ADR-0241](0241-system-mirrors-the-install-prefix.md) replaced `contrib/` with a
prefix-mirrored `system/` directory and checked it against the hand-written
Markdown table in `docs/how-to/build-and-run.md`. In practice, three structural
gaps remained compared to standard Linux desktop packaging practice:

1. **Ambiguous root naming and split ownership.** `system/` collided with both
   OS-backend source naming (`tessera-network-system`) and systemd unit scope
   (`system/lib/systemd/system/` and `system/lib/systemd/user/`). Meanwhile,
   the reason `data/` was previously rejected — synonymy with a root `assets/`
   directory — existed only because crate-embedded assets and test/example media
   were lumped together at the repository root instead of living with their
   owners.
2. **Hardcoded `/usr` inside shipped units.** Although ADR-0241 rejected
   `system/usr/` to preserve `--prefix=/usr/local` relocatability,
   `tessera.service` still hardcoded `ExecStart=/usr/bin/tessera`, silently
   breaking non-`/usr` prefixes and store-based distributions (e.g. NixOS).
3. **No machine-executable `DESTDIR` staging entry point.** While
   [ADR-0069](0069-documentation-owned-installation-and-throwaway-development-staging.md)
   rightly removed the old `scripts/install.sh` that wrote into `~/.local` and
   mixed build logic with installs, leaving only a Markdown table forced every
   downstream packager to transcribe `install -Dm...` lines by hand and kept
   binary and data verification split across two separate `xtask` gates.

## Decision Drivers

- Align root layout with established Linux desktop conventions (`data/`).
- Keep embedded binary assets owned by the crate that compiles them in, with no
  cross-crate `../../../assets/` traversal.
- Make the binary, data, configuration and systemd unit
  directories genuinely configurable via `.in` templates.
- Provide one executable install contract and a fail-closed
  `DESTDIR`-only staging interface that never touches host `/` or `~/.local`.

## Decision Outcome

1. **Crate-owned embedded assets and fixture placement replace root `assets/`.**
   - Bundled cursor SVG themes live under `crates/tessera-assets/assets/cursors/`.
   - Bundled shell icons live under `crates/tessera-shell-catalog/assets/icons/`.
   - The default fallback wallpaper lives under
     `crates/tessera-wallpaper/assets/procedural-generation.png` and is exported
     once as `tessera_wallpaper::DEFAULT_WALLPAPER_BYTES`.
   - Test media lives in `tests/fixtures/`. [ADR-0348](0348-image-and-video-only-wallpaper.md)
     retired the parallax example.

2. **Functional `data/` replaces prefix-mirrored `system/`.**
   Installable non-binary artifacts live in functional directories under `data/`:
   `data/bin/`, `data/systemd/{user,system}/`, `data/pam/`,
   `data/applications/`, and `data/icons/`.
3. **Templates parameterize installed paths.**
   `data/systemd/user/tessera.service.in` expands `@bindir@` and
   `@systemdsystemunitdir@`. The unit starts the compositor at the selected
   binary path without embedding the package root.
4. **The root Makefile owns staging.** `make install` copies prebuilt
   binaries and data. `make install-data` needs no compiled binaries.
   The [install guide](../how-to/build-and-run.md#install-manifest)
   lists destinations, components and overrides.
5. **Exercise the installer in CI.** The
   [packaging tests](../../scripts/tests/test_install.py) stage each
   component, the default selection and the complete package. CI also
   stages the actual release binaries under a non-default prefix.

### Invariants & Behavioral Boundaries

- [INV-ARCH-182] The installed paths and modes match the documented
  components. Every file under `data/` has a documented source and the
  default binary set agrees with the session launcher.
- [INV-ARCH-183] Staging requires a separate package root. Reject protected
  destinations, escaping paths and symlinks within that tree. Stop on a
  failed copy. The packager owns the private staging directory and publishes
  it only after the command succeeds.

## Rejected Alternatives & Negative Knowledge

- **Keep `system/` and rename only to `prefix/` or `packaging/sysroot/`.**
  Leaves the `/usr` vs `/etc` special-case mapping baked into the source tree,
  keeps `assets/` mixed at the repository root, and still forces packagers to
  transcribe Markdown tables by hand.
- **Mirror absolute paths (`rootfs/usr/...` and `rootfs/etc/...`).**
  Hardcodes `/usr` into the source layout and complicates `--prefix=/usr/local`
  or custom distro unit directories.
- **Allow `make install` without `DESTDIR` to install into `/usr/local` or `~/.local`.**
  Reintroduces the host-pollution and stale-metadata leakage rejected by
  [ADR-0069](0069-documentation-owned-installation-and-throwaway-development-staging.md).

## Consequences

### Positive

- Downstream packagers stage full or per-component builds with a single standard
  `make install DESTDIR="$pkgdir" PREFIX=/usr SYSCONFDIR=/etc` call.
- Non-`/usr` prefixes render `tessera.service` with the matching `ExecStart`.
- Root layout is unambiguous: `crates/`, `data/`, `docs/`, `scripts/`, `tests/`,
  `xtask/`, and `Makefile`.
- Embedded binary assets live inside the crates that own them.

### Negative / Trade-offs

- Breaking for external packaging recipes that copied paths directly from
  `system/`.
- A shipped file needs an install rule and a row in the public guide.
  A failed staging attempt can leave a partial package in `DESTDIR`.

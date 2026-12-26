---
id: ADR-0279
title: "Build profiles keep symbolication and pin the shipping strip"
status: accepted
date: 2026-11-30
scope: workspace/build, tooling/xtask, docs
superseded_by: null
negative_knowledge: true
---

# 0279. Build Profiles Keep Symbolication and Pin the Shipping Strip

- Status: Accepted
- Date: 2026-11-30
- Deciders: Tessera Maintainers
- Amends: [ADR-0206](0206-pure-compositor-dependency-hygiene-and-build-parallelism.md)

---

## Context and Problem Statement

ADR-0206 §5 introduced `release-fast` as the profile for judging pacing and
animation: `dev` cannot hold a 120 Hz 5 MP frame budget, and `release` spends
ThinLTO link time on every edit. The profile was declared as:

```toml
[profile.release-fast]
inherits = "release"
debug = "full"
lto = false
codegen-units = 16
```

Cargo merges a custom profile into its parent **key by key** and does so
silently. `[profile.release]` sets `strip = "symbols"`, so `release-fast`
inherited a linker strip that ran after code generation and removed the
debuginfo the profile had just requested. `cargo build -v` passed both
`-C debuginfo=2` and `-C strip=symbols` to rustc; the strip won. The resulting
binary reported `stripped`, `nm` reported `no symbols`, and only a
`.debug_gdb_scripts` section survived.

Nothing failed. The compositor ran at production speed, `cargo run` succeeded,
and every document that promised "full debug symbols" kept promising it. The
defect only surfaced when the profile was used for the one job its name
implies: a `perf record -g` sample or a panic backtrace produced `??` and
`[unknown]`, which reads as a broken profiler, not a broken profile. An agent
working from the manifest comment and the documentation had no way to tell the
difference and would spend its budget debugging the profiler.

The same defect has a second, quieter cost: the text that describes the build
(`Cargo.toml` comments, README, how-to, tutorial, local-development table) is
the specification an AI agent executes against. A profile that claims evidence
it cannot produce is worse than a profile that claims less.

## Decision Drivers

- **The diagnostic profile must produce evidence.** A backtrace, a flame
  graph, and a line-level `perf` sample are the only machine-readable view of
  a real-time compositor; a stripped binary removes that view.
- **The shipping profile must stay small.** Production binaries ship without
  a symbol table, and that decision is not weakened to make development
  convenient.
- **Iteration latency remains the reason the profile exists.** No LTO and
  parallel codegen keep relinks short; a profile that silently re-enables
  ThinLTO defeats its own purpose.
- **Inheritance must not be able to reverse a declared intent.** A profile
  states its own evidence contract, locally and readably, rather than relying
  on a default three files away.
- **The contract must be mechanically enforced.** Prose did not catch this at
  all; a gate must fail closed on the next occurrence.

## Decision Outcome

### 1. The diagnostic profile keeps symbolication

`[profile.release-fast]` stays the release-codegen fast-relink profile, and it
now states its full contract locally:

```toml
[profile.release-fast]
inherits = "release"
debug = "line-tables-only"
strip = "none"
lto = false
codegen-units = 16
```

`strip = "none"` is load-bearing rather than decorative: without it the
inherited `[profile.release]` strip silently wins. `line-tables-only` keeps
symbol names and line numbers at a fraction of `full`'s size, which is what
`perf` sampling and panic backtraces consume. Single-stepping with local
variables is not this profile's job; `dev` keeps `line-tables-only` plus an
unoptimized shape for that.

### 2. The shipping profile stays stripped and debuginfo-free

`[profile.release]` keeps `strip = "symbols"` and requests no debuginfo. The
artifact users install never carries evidence the maintainer profile owns.

### 3. Verify the shipped binaries

The release job runs `python3 -B scripts/dev.py verify-release`. This uses
`readelf` to inspect every executable in the default session build for
a retained `.symtab` and dynamic Optics dependencies. The earlier
manifest-only profile checker has been retired.

### 4. Documentation states the shape once per audience

The public pages (`README.md`, the how-to, the tutorial) state the profile
shape independently because the documentation scope firewall forbids them to
link into `docs/dev/`. The maintainer page
([Local Verification](../dev/guides/local-verification.md#profiles)) owns the full
table and the rationale. No page promises symbols that the linker removes.

### Invariants & Behavioral Boundaries

This record mints no `INV-` tag. The contract is a build-time gate, not a
system invariant with process-corruption blast radius, and the
[admissibility rules](../dev/standards/invariants.md) reject tagging it. CI checks the
shipping profile. Verify diagnostic symbolication separately when editing
build profiles.

## Consequences

### Positive

- `perf` samples, flame graphs, and panic backtraces from `release-fast`
  resolve to function names and source lines.
- `release-fast` relinks stay short: no LTO, 16 codegen units.
- The manifest, the documentation, and the produced binary now agree, so a
  developer can verify the published profile.

### Negative / Trade-offs

- `target/release-fast/` grows: symbols and line tables are retained. This is
  intentional evidence, not an oversight; `release` remains the small artifact.
- Verifying the release artifact alone cannot detect lost line tables
  in a diagnostic build.

## Rejected Alternatives & Negative Knowledge

### Alternative A: Delete `release-fast` and use `release` (Rejected)

- **Why considered**: one fewer profile, one fewer inheritance trap.
- **Why rejected**: every edit pays ThinLTO plus single-codegen-unit link time,
  which collapses the edit-run loop the profile exists to protect. Daily
  evidence would arrive so slowly that it stops being used.

### Alternative B: Keep `debug = "full"` and add `strip = "none"` (Rejected)

- **Why considered**: the original comment asked for full debug symbols.
- **Why rejected**: `full` serves interactive stepping with local variables,
  which `dev` already owns. Machine consumers need symbol names and line
  numbers, not DWARF variable records; `full` multiplies binary size and link
  work for evidence nothing consumes.

### Alternative C: Remove `debug` and leave the inherited strip (Rejected)

- **Why considered**: "it only needs to be fast enough to look at".
- **Why rejected**: the profile is also the only fast way to profile a
  compositor. Without symbols it produces no evidence, and the documentation
  would have to admit that the profile cannot answer "why did this frame miss
  its budget" — the exact question it is reached for.

### Alternative D: Document the shape and rely on review (Rejected)

- **Why considered**: the profile is seven lines; the mistake looks obvious.
- **Why rejected**: it shipped wrong and passed every review, because
  inheritance merges are invisible in a diff and Cargo emits no warning. Only
  an executable gate can hold the contract.

### Alternative E: Tune profiles through `CARGO_PROFILE_*` environment
variables (Rejected)

- **Why considered**: no manifest change at all.
- **Why rejected**: the effective profile then depends on shell state that no
  document, CI job, or agent can read. Evidence would differ between two
  terminals running the same command.

## Verification

- After `cargo build --locked --release`, run `python3 -B scripts/dev.py verify-release`.
  A missing executable, a failed ELF inspection, a dynamic Optics dependency or
  a retained `.symtab` fails the check.
- Manual confirmation of the diagnostic profile: `cargo build --profile
  release-fast -p tessera` followed by `file target/release-fast/tessera`
  reports `not stripped`, and a panic backtrace or `perf record -g` sample
  resolves function names.

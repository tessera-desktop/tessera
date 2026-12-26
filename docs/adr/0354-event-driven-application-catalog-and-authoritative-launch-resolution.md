---
id: ADR-0354
title: "Event-driven application catalog and authoritative launch resolution"
status: accepted
date: 2026-12-26
scope: launch-services, shell/catalog, compositor, shell
superseded_by: null
negative_knowledge: true
---

# 0354. Event-driven application catalog and authoritative launch resolution

- Status: Accepted
- Date: 2026-12-26
- Deciders: Tessera Maintainers
- Amends: [ADR-0022](0022-application-launcher.md) (replaces static/polling desktop discovery with OS-native event-driven watching and live launch resolution), [ADR-0297](0297-shell-client-panel-role-and-supervision.md) (eliminates unsynchronized 30-second polling across `tessera` and `tessera-shell` and decouples `LaunchApp` execution from the compositor's asynchronous UI catalog cache)
- Related: [ADR-0160](0160-consolidate-application-subsystem.md), [ADR-0164](0164-universal-domain-pruning-and-primitives-canonization.md), [ADR-0209](0209-in-tree-dependency-replacement-and-minimalism.md), [ADR-0349](0349-modular-shell-chrome-crates-and-component-previews.md)

---

## Context and Problem Statement

After [ADR-0297](0297-shell-client-panel-role-and-supervision.md) split ordinary desktop chrome (`Dock`, `Pivot`) into `tessera-shell` while keeping application execution (`Command::LaunchApp`, `Command::LaunchInInteractionDomain`) and trusted/scene chrome (`AppPicker`, `Vista`, `Reel`) in `tessera`, both processes kept independent 30-second periodic polling timers (`APP_RESCAN_INTERVAL`) driving `tessera_shell_catalog::Scanner`.

This architecture exhibited three compounding defects in real-world package and Flatpak workflows:

1. **Polling latency vs. idle disk churn**: Package and Flatpak installs, upgrades, and uninstalls remained invisible for up to 30 seconds, while an idle desktop continuously re-walked XDG directories every 30 seconds. Shortening the timer (the earlier 5-second cadence) caused visible background I/O churn.
2. **Cross-process catalog split-brain on launch**: `tessera-shell` and `tessera` polled on independent phases, and `tessera` resolved `Command::LaunchApp` and `Command::LaunchInInteractionDomain` against its own cached `self.catalog.launcher_apps` (further delayed by paced multi-frame GPU `IconUpload`). When a user uninstalled a higher-precedence Flatpak export that shadowed a native `/usr/share/applications/*.desktop` entry, `tessera-shell` could refresh first while `tessera` still executed the stale `flatpak run ...` command from memory — failing silently until the compositor's separate 30-second timer expired. Similarly, launching a freshly installed app via `tessera-shell`, `tessera-mcp`, or CLI could fail with `unknown desktop entry`.
3. **Missing first-time Flatpak directory and in-place update awareness**: Before the first user Flatpak installation, `~/.local/share/flatpak/exports/share/applications` does not exist. In addition, an in-place `flatpak update` flips `app/<id>/current/active` and touches `<flatpak_root>/.changed` even when the exported `.desktop` symlink path itself is unchanged.

## Decision Drivers

- **Zero stale-exec window**: Launching a `desktop_id` must always reflect the live XDG filesystem precedence at the instant of activation, regardless of UI cache state or cross-process timing.
- **Immediate, zero-idle-I/O reactivity**: Installing, updating, or removing native or Flatpak applications (including first-time Flatpak setups and in-place `flatpak update` commit flips) must refresh both `tessera-shell` and `tessera` within a short coalescing window (~200 ms) while doing zero disk I/O when idle.
- **Minimalism and strict boundaries**: Keep all OS watch syscalls encapsulated inside the headless `tessera-launch-services` crate with zero new third-party dependencies ([ADR-0209](0209-in-tree-dependency-replacement-and-minimalism.md), `[INV-LAUNCH-01]`), keeping `tessera-shell-catalog` 100% safe Rust and preserving the IPC protocol surface unchanged.
- **Bounded kernel watch budget**: Never recursively watch thousands of icon-theme subdirectories.

## Decision Outcome

### 1. Authoritative single-entry resolution in `tessera-launch-services`

Add `tessera_launch_services::resolve_entry` and `resolve_entry_in` (`crates/tessera-launch-services/src/entries/scan.rs`) to resolve a single `desktop_id` directly against the live XDG data-directory hierarchy without walking unrelated entries or icon themes. It enforces exact Desktop Entry Specification precedence, `Hidden=true` masking, `NoDisplay` / `OnlyShowIn` / `NotShowIn` / `TryExec` filtering, menu-spec hyphen-to-subdirectory lookup without traversing directory symlinks, and path-traversal rejection.

`tessera` resolves both `Command::LaunchApp` and `Command::LaunchInInteractionDomain` via `resolve_entry` (`crates/tessera/src/runtime/iteration/actions.rs`) rather than reading `self.catalog.launcher_apps`. If the live result diverges from the cached catalog (e.g., within the watcher's debounce window), the compositor nudges `self.catalog.app_scanner.refresh()` so compositor chrome (`AppPicker`, `Vista`, `Reel`) catches up immediately. `tessera-mcp` likewise uses `enumerate_metadata()` for `apps_list` and `resolve_entry()` for pre-launch validation.

### 2. Zero-dependency Linux `inotify` watcher in `tessera-launch-services::watch`

Add `CatalogWatcher`, `WatchWaker`, and `WatchSignal` (`crates/tessera-launch-services/src/watch.rs`) built directly on Linux `inotify_init1`, `eventfd`, and `poll(2)` via `libc`:

- **XDG `applications/` trees**: Watches `<data_dir>/applications` and its real subdirectories (bounded, never following directory symlinks) for `.desktop` and `mimeinfo.cache` changes plus directory lifecycle events.
- **Ancestor stepping**: For any target directory that does not yet exist (such as `~/.local/share/flatpak/exports/share/applications` before the first user Flatpak install), watches the nearest existing ancestor directory and filters strictly for the next missing path component, stepping down automatically on creation and falling back cleanly on deletion or move.
- **Flatpak installation roots**: Automatically derives `<flatpak_root>` from any XDG data directory ending in `exports/share` (e.g., `/var/lib/flatpak` and `~/.local/share/flatpak`) and watches for `.changed`, `.removed`, and `exports`, catching in-place `flatpak update` symlink flips immediately without hardcoded paths.
- **Bounded icon watching**: Watches top-level icon bases, active + `hicolor` theme roots (`index.theme`, `icon-theme.cache`), and a bounded set (max 64) of parent directories of currently resolved application icons — typically ~40 total watches instead of recursively watching 1,000+ theme directories.
- **Inode-aliased convergence**: Declaratively reconciles desired watches into `wd -> WatchState`, merging masks and rules when distinct paths alias the same inode and pruning stale descriptors on `IN_MOVE_SELF` / `IN_IGNORED` / `IN_Q_OVERFLOW`.
- **Graceful degradation**: If `inotify_init1` fails (e.g., exhausted `max_user_instances`), logs a warning and reports `is_event_driven() == false` so `Scanner` falls back to 30-second polling instead of failing.

### 3. Event-driven `tessera-shell-catalog::Scanner` and polling removal

Refactor `tessera_shell_catalog::Scanner` (`crates/tessera-shell-catalog/src/lib.rs`) to own a `CatalogWatcher` on its single background worker thread:

- Sleeps indefinitely in `poll(2)` while idle (zero CPU, zero disk I/O).
- Coalesces filesystem bursts with a 200 ms quiet debounce capped at 1000 ms maximum latency.
- Executes immediately on explicit `Scanner::request(ScanRequest)` (startup, icon-theme change, or display-scale change) or `Scanner::refresh()`.
- Feeds resolved icon parent directories back into the watcher after each scan.
- Exposes `Scanner::spawn_in` for hermetic directory-isolated tests.

Remove `APP_RESCAN_INTERVAL` and periodic rescan timers from both `tessera` (`crates/tessera/src/runtime/`) and `tessera-shell-client` (`crates/tessera-shell-client/src/app.rs`), and ensure display-scale changes in `tessera` (`settings.rs` and `output_pass.rs`) explicitly trigger `queue_app_scan()`.

### Invariants & Behavioral Boundaries

- `[INV-LAUNCH-02] Authoritative Launch Resolution`: `Command::LaunchApp` and `Command::LaunchInInteractionDomain` MUST resolve `desktop_id` directly against the live XDG desktop-entry hierarchy (`tessera_launch_services::resolve_entry`) rather than executing from an asynchronous UI catalog cache. Enforced by `test_inv_launch_resolves_live_xdg_entry_over_stale_cache` in `crates/tessera/src/runtime/iteration/actions.rs`.
- `[INV-LAUNCH-03] Event-Driven Catalog Synchronization`: `tessera_shell_catalog::Scanner` MUST react to XDG `applications/` mutations (including first-time creation via ancestor watches) and Flatpak `.changed` updates via OS-native `inotify` without host polling timers. Enforced by `test_inv_scanner_reacts_to_desktop_and_flatpak_changes_via_inotify` in `crates/tessera-shell-catalog/src/lib.rs`.

## Consequences

### Positive

- Native and Flatpak installs, updates (including in-place `current/active` flips), and uninstalls refresh Pivot, Dock, and compositor chrome within ~200 ms instead of up to 30 seconds.
- Launching an application immediately after an install, update, or Flatpak uninstallation always executes the authoritative live `.desktop` entry with zero stale-cache failure window.
- Idle sessions perform zero periodic `.desktop` directory walks or timer wakeups in either `tessera` or `tessera-shell`.
- Zero new third-party dependencies and zero IPC protocol changes.

### Negative / Trade-offs

- Both `tessera` and `tessera-shell` each hold one `inotify` instance (~40 watches each, well below standard Linux limits of 128 instances and 65k+ watches) and run one brief metadata/icon scan when installed applications actually change.
- Remote/network filesystems that do not emit local `inotify` events are not live-watched unless an explicit refresh or appearance change occurs; local XDG directories (`/usr/share`, `/var/lib/flatpak`, `~/.local/share`) are unaffected.

## Rejected Alternatives & Negative Knowledge

### Shorter fixed-cadence polling (e.g., 2–5 seconds) (Rejected)

- **Why considered**: Minimal code diff to shorten the staleness window.
- **Why rejected**: Previously regressed to visible idle disk churn (5-second cadence was bumped to 30 seconds in v0.0.41), still leaves a stale window during rapid install/uninstall flows, and does not solve dual-process phase split-brain between `tessera-shell` and `tessera`.

### Single-authority catalog replicated over compositor IPC (`GetApps` / `AppsChanged`) (Rejected)

- **Why considered**: Consolidates `.desktop` walking into one process (`tessera`) and broadcasts catalog updates to `tessera-shell`.
- **Why rejected**: Both processes render on separate Vulkan devices (`optics_gfx::Device`) and may operate at different fractional scales, so both still require background icon decoding and GPU `IconCache` uploads; replicating full `Entry` arrays over JSON IPC adds wire schema surface, protocol version gating, and serialization overhead while still requiring live `resolve_entry` at launch time to prevent debounce/MCP races. Sharing the event-driven `Scanner` crate keeps both hosts decoupled, simple, and consistent within milliseconds.

### Recursive `inotify` watches across entire icon theme trees (Rejected)

- **Why considered**: Catches arbitrary icon edits in any theme subdirectory automatically.
- **Why rejected**: Desktop icon themes such as Papirus and Adwaita contain 700–3,000+ subdirectories per base; watching them recursively in two processes wastes thousands of kernel watches and risks hitting `fs.inotify.max_user_watches`. Watching `applications/`, Flatpak `.changed`, theme roots, and the bounded parent directories of currently resolved app icons delivers the same practical coverage in ~40 watches.

### Adopting a third-party file-watcher crate such as `notify` (Rejected)

- **Why considered**: Off-the-shelf cross-platform file-watching abstraction.
- **Why rejected**: Pulls a transitive dependency tree contrary to [ADR-0209](0209-in-tree-dependency-replacement-and-minimalism.md), spawns extra internal threads, and still requires custom ancestor stepping, directory-symlink avoidance, inode-aliased watch merging, and Flatpak `.changed` filtering. Direct Linux `inotify` + `eventfd` + `poll(2)` over `libc` (already a direct dependency of `tessera-launch-services`) keeps everything on the existing single `tessera-app-scan` worker thread with exact semantics.

## Verification

- `cargo test -p tessera-launch-services` verifies `resolve_entry_in` (precedence, Flatpak unshadowing, `Hidden=true` masking, subdirectories, broken/directory symlinks, path-traversal rejection) and `CatalogWatcher` (desktop create/modify/delete, ancestor stepping for first-time Flatpak directories, `.changed` updates, resolved icon edits, and `WatchWaker` interruption).
- `cargo test -p tessera-shell-catalog` runs `test_inv_scanner_reacts_to_desktop_and_flatpak_changes_via_inotify` verifying `[INV-LAUNCH-03]` end-to-end across native -> Flatpak install -> in-place `flatpak update` -> Flatpak uninstall.
- `cargo test -p tessera --lib` runs `test_inv_launch_resolves_live_xdg_entry_over_stale_cache` verifying `[INV-LAUNCH-02]`.
- `cargo xtask check-adrs`, `cargo xtask check-boundaries`, and `cargo xtask check-docs` validate ADR registry integrity, crate dependency boundaries, and documentation links.

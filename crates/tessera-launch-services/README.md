# tessera-launch-services

Desktop application discovery, icon-theme lookup, sandboxed process launching,
and system intent search for Tessera.

## Responsibilities

- **Discovery (`entries`)**: Scan XDG application directories, parse `.desktop`
  files, resolve single entries authoritatively against the live XDG hierarchy
  (`resolve_entry`, `resolve_entry_in`), extract localized names/categories,
  and strip `Exec` field codes.
- **Watching (`watch`)**: Zero-dependency Linux `inotify` + `eventfd` +
  `poll(2)` watcher (`CatalogWatcher`, `WatchWaker`) tracking XDG
  `applications/` trees, ancestor creation for first-time Flatpak setups,
  Flatpak `.changed` updates, and bounded resolved-icon parent directories
  ([ADR-0354](../../docs/adr/0354-event-driven-application-catalog-and-authoritative-launch-resolution.md)).
- **Icons (`icons`)**: Scale-aware freedesktop icon theme lookup, inheritance,
  and directory resolution.
- **Launching (`launcher`)**: Spawning detached processes, terminal wrapping,
  and bubblewrap/cgroup interaction domain sandboxing.
- **Intent Search (`search`)**: Progressively disclosed intent query engine,
  math calculation, command palette execution, and agent prompt delegation.

## Query contract

The library takes borrowed snapshots and performs no I/O during a query.
Unified results follow a stable order of calculations, commands, windows,
applications and optional agent intents. Application matches preserve catalog
order and use desktop IDs for activation. Running applications are matched by
desktop ID stem or StartupWMClass, preferring the active window.

Pivot supplies its catalog and visible windows. The CLI reads XDG metadata
without resolving icons. Only explicit `tessera query '@…'` requests read a
live window snapshot from the session. CLI results preview actions without
executing them.

## Related Documentation

- [ADR-0354: Event-driven application catalog and authoritative launch resolution](../../docs/adr/0354-event-driven-application-catalog-and-authoritative-launch-resolution.md)
- [ADR-0164: Universal domain pruning and primitives canonization](../../docs/adr/0164-universal-domain-pruning-and-primitives-canonization.md)
- [ADR-0160: Consolidate application subsystem into tessera-apps](../../docs/adr/0160-consolidate-application-subsystem.md)
- [ADR-0157: Headless intent subsystem](../../docs/adr/0157-headless-intent-subsystem-and-pivot-surface-decoupling.md)
- [Architecture](../../docs/explanation/architecture.md)

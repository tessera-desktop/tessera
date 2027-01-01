# System Architecture Governance

This document codifies the workspace topology, subsystem boundaries, and
non-negotiable architectural red-lines of Tessera.

The hard architectural dependency invariants are checked from Cargo metadata by
`cargo run -p xtask -- check-boundaries`. This document states the layering
intent those invariants protect.

---

## 1. Concentric Workspace Topology

Tessera organizes its Cargo workspace into concentric layers. Dependencies flow
strictly from outer layers inward; backward or circular dependencies across
layer boundaries are prohibited.

```text
┌─────────────────────────────────────────────────────────────────┐
│  Layer 5: Composition Root (`crates/tessera`)                   │
│  - Display engine ownership, session orchestration, teardown    │
├─────────────────────────────────────────────────────────────────┤
│  Layer 4: Presentation, Surfaces & First-Party Apps             │
│  - Pure chrome host & shared shell infrastructure (ADR-0349):   │
│    `tessera-shell`, `tessera-shell-catalog`, `tessera-shell-a11y`│
│  - Modular chrome components (ADR-0349):                        │
│    `tessera-shell-{compositor,ink}` (compositor-only),          │
│    `tessera-shell-{dial,dock,echo,pivot,skylight}` (shell-only) │
│  - Shell process: `tessera-shell-client` (`tessera-shell`)      │
│  - Standalone apps & surfaces: `tessera-settings`,              │
│    `tessera-lock`, `tessera-wallpaper`, `tessera-avatar`        │
├─────────────────────────────────────────────────────────────────┤
│  Layer 3: Capabilities, Platform & Adapters                     │
│  - GPU & native graphics: `tessera-composite`,                  │
│    `tessera-material`, `tessera-image`                          │
│  - Hardware & Wayland: `tessera-platform`, `tessera-wayland`,   │
│    `tessera-wl-client`, `tessera-dbus`                          │
│  - Services & management: `tessera-launch-services`,            │
│    `tessera-assets`, `tessera-audio`, `tessera-control`,        │
│    `tessera-mcp`, `tessera-nora`, `tessera-idle`,               │
│    `tessera-network-system`, `tessera-bluetooth-system`,        │
│    `tessera-config`, `tessera-design`, `tessera-env`,           │
│    `tessera-auth`                                               │
├─────────────────────────────────────────────────────────────────┤
│  Layer 2: Domain Contracts & Wire                               │
│  - Desktop, network & Bluetooth state: `tessera-desktop`,       │
│    `tessera-network`, `tessera-bluetooth`                       │
│  - Authority: `tessera-authority`                               │
│  - Wire protocol: `tessera-protocol`, `tessera-ipc`             │
│  - In-memory audit ring: `tessera-audit`                        │
├─────────────────────────────────────────────────────────────────┤
│  Layer 1: Axiomatic Primitives                                  │
│  - Physical values: `tessera-primitives`                        │
│  - Color definitions and resolution: `tessera-theme`             │
│  - Locale negotiation: `tessera-i18n`                           │
│  - Native telemetry: `tessera-telemetry`                        │
└─────────────────────────────────────────────────────────────────┘
```

The `tessera-wayland-protocols` package is a generated C ABI table owned by the
`tessera-wayland` boundary, not an independent layer. `tessera-i18n`'s message
tables are generated from its locale catalogs by `xtask i18n` (ADR-0283), but it
remains an ordinary typed crate with no build script and no dependencies.
`tessera-test-support` is test-only shared infrastructure and
`tessera-shell-preview` is the dev-only standalone chrome preview harness
(ADR-0349); neither may be linked as a normal dependency by production binaries.

The optional [GPU feature of tessera-wl-client](../adr/0358-wayland-client-presentation.md)
owns the Vulkan instance bindings and swapchain lifecycle for Shell, Settings,
lock and preview windows. Each application owns its Wayland roles, UI state
and frame scheduling. The compositor selects its own device through
`tessera-platform`.

`tessera-theme` validates bundled and external palettes with one schema.
`tessera-config` resolves file references and samples each file before
reading it. The compositor hands the startup baseline to the configuration
worker so edits during backend initialization remain visible. On reload,
a broken theme keeps the previous palette while valid preference changes
still apply. The [Settings snapshot](../reference/ipc.md) carries both
variants to clients. Only the identifier is editable. `tessera-design`
maps the [semantic colors](design/foundations/color.md) to Optics surfaces.
Its [interaction policy](../adr/0351-shared-interaction-policy.md) translates
semantic control states into widget styles, manual painting and cursor hints.
Components own hit testing and visual lifetime. The host routes input and
schedules frames. A component that releases input while fading keeps
composition until its last visible sample ([ADR-0350](../adr/0350-chrome-retirement-and-render-correctness.md)).
The compositor resolves the human theme and the observer overlay chooses
the agent glyph independently. Both read embedded vectors through
`tessera-assets` ([ADR-0352](../adr/0352-role-specific-cursor-themes.md)).

---

## 2. Architectural Red-Lines

### 2.1 Composition-Root Resource Ownership
- **Red-Line**: The `tessera` binary owns the display engine lifecycle (host,
  GPU device, presentation surface, canvas, renderer, and Wayland server) with
  strict drop order ([ADR-0158](../adr/0158-clean-break-workspace-boundaries.md)).
- **Enforcement**: No production library depends on the `tessera` package
  ([ADR-0159](../adr/0159-package-boundaries-follow-capabilities.md)).

### 2.2 Protocol Purity
- **Red-Line**: `tessera-protocol` contains versioned wire DTOs and audit
  vocabulary only. It has no socket, filesystem persistence, or GPU
  dependency ([ADR-0158](../adr/0158-clean-break-workspace-boundaries.md)).
- **Enforcement**: Unix framing, socket paths, and client/server connection
  handling live in `tessera-ipc`; the composition root supplies application
  policy at the boundary.

### 2.3 Domain Isolation
- **Red-Line**: Domain packages (`tessera-desktop`, `tessera-authority`) cannot
  depend on platform, storage, transport, or graphics implementations.
  `tessera-primitives` holds foundational values only and cannot become a
  miscellaneous helper crate ([ADR-0159](../adr/0159-package-boundaries-follow-capabilities.md)).
- **Enforcement**: `check-boundaries` rejects any forbidden normal dependency
  across `tessera-primitives`, `tessera-desktop`, `tessera-authority`,
  `tessera-protocol`, and `tessera-test-support` (`[dev-dependencies]` only
  outside `tessera-tests`).

### 2.4 Shell/Platform Firewall
- **Red-Line**: `tessera-shell` and the modular chrome component crates
  (`tessera-shell-{compositor,dial,dock,echo,ink,pivot,skylight}`) communicate
  through the component contract and cannot depend on Wayland or renderer
  internals. Shell components emit typed events; they do not mutate the server
  or write configuration directly
  ([ADR-0158](../adr/0158-clean-break-workspace-boundaries.md),
  [ADR-0349](../adr/0349-modular-shell-chrome-crates-and-component-previews.md)).
- **Enforcement**: `check-boundaries` enforces `tessera-shell` purity,
  sibling chrome crate isolation (only `tessera-shell-dial -> tessera-shell-echo`
  is permitted), `tessera-shell-a11y` Optics independence, `tessera-shell-preview`
  dev-only usage, and `INV-ARCH-49` motion lints across every chrome crate.
  The process boundary checks keep ordinary shell crates out of `tessera`
  and both `tessera-shell-compositor` and `tessera-shell-ink` out of
  `tessera-shell-client`.

### 2.5 Native-Library Build Ownership
- **Red-Line**: Native-library generation has exactly one build owner shared by
  its consumers. Subsystems must not use intermediate crates as passthrough
  re-export conduits ([ADR-0159](../adr/0159-package-boundaries-follow-capabilities.md)).
- **Enforcement**: `tessera-wayland-protocols` is built once for all consumers.

### 2.6 Test and Workspace Environment Isolation
- **Red-Line**: Automated tests, previews, and ephemeral tool runs must NEVER
  mutate, read, or depend on the host user's home directory (`$HOME`, `~/.config`,
  `~/.local`) or global host state. All stateful filesystem operations must isolate
  inside `tempfile::tempdir()` or local test scratch roots. Network listeners must
  bind ephemeral ports (`:0`) ([ADR-0201](../adr/0201-decouple-documentation-governance-from-agent-configuration-and-canonize-sandbox-isolation.md)).
- **Enforcement**: Dedicated test assertions enforce `tempdir` lifecycle and
  sandbox isolation (`[INV-ARCH-87]`).

### 2.7 Subsystem Modules Inside the Composition Root
- Host audio control (ADR-0216) is a module of the composition root with a
  backend trait and a test double. Native short-form feedback playback links
  `libpipewire` and therefore lives in its own capability package,
  `tessera-audio` ([ADR-0318](../adr/0318-semantic-session-feedback-and-native-playback.md)).
- **Network and Bluetooth** each ship as a package pair. The compositor links
  a pure contract crate and the `-system` daemon owns `tessera-dbus`.
  - `tessera-network` + `tessera-network-system` (`tessera-networkd`,
    [ADR-0242](../adr/0242-networkmanager-owns-station-networking-behind-a-neutral-service.md)).
  - `tessera-bluetooth` + `tessera-bluetooth-system` (`tessera-bluetoothd`,
    [ADR-0339](../adr/0339-out-of-process-bluetooth-service.md)).
- **System authentication** runs in a supervised `tessera-auth` process
  ([ADR-0359](../adr/0359-session-polkit-agent.md)). The agent owns the
  Polkit registration and authentication conversation. The compositor hosts
  the trusted prompt and communicates over a private socket pair. The
  session build checks that only `tessera-auth` links Polkit directly.
- **Enforcement** via `check-boundaries` forbids `tessera -> tessera-dbus`,
  `tessera -> tessera-auth`, `tessera -> tessera-network-system`, and
  `tessera -> tessera-bluetooth-system`
  ([ADR-0159](../adr/0159-package-boundaries-follow-capabilities.md),
  [ADR-0207](../adr/0207-compositor-dbus-isolation-and-prebaked-cursor-strategy.md),
  [ADR-0339](../adr/0339-out-of-process-bluetooth-service.md)).

---

### 2.8 Runtime Ownership and Fault Isolation

[ADR-0294](../adr/0294-compositor-authority-and-restartable-desktop-shell.md)
defines the runtime boundary independently of crate boundaries. A shell
client receives only compositor-projected state, submits its own surfaces,
and uses scoped asynchronous actions. Compositor state, input and frame
scheduling remain authoritative when the shell stalls or disconnects.
Cross-process ingress uses bounded admission and per-iteration work limits.
The [verification contract](guides/verification/runtime-architecture.md) defines
the checks required for a component cutover.

[ADR-0297](../adr/0297-shell-client-panel-role-and-supervision.md) makes that
boundary concrete. The compositor supervises one `tessera-shell` process per
session and hands it an anonymous Wayland endpoint, the only credential for
the private `tessera_shell_v1` panel role. The panel is one output-sized
surface above client windows and below compositor chrome. It hosts the Dock,
Pivot, Dial and the transient readings; the compositor keeps
trusted and scene-dependent chrome. The shell reads state and acts through
the IPC socket under the `tessera-shell` scope, and reports the facts the
compositor's input policy follows (input region, keyboard mode, reservation,
dock edge) as double-buffered role state. `tessera-shell-client` may not depend on the server, platform, compositing
engine, compositor-only chrome, or composition root (`[INV-ARCH-178]`,
`check-boundaries`). Both processes maintain independent GPU icon caches fed by
the shared event-driven `inotify` catalog scanner (`tessera-shell-catalog`),
while `tessera` resolves application launches authoritatively against the live
XDG hierarchy ([ADR-0354](../adr/0354-event-driven-application-catalog-and-authoritative-launch-resolution.md)).

## 3. Crate Addition and Workspace Integrity

1. **Flat Directory Layout**: Package directories are one level below `crates/`
   and match package names. Directory nesting grants no dependency rights.
2. **Modules by Default**: Retain a package only for a real API, process,
   platform boundary, feature boundary, or resource-ownership boundary. A large
   module with one owner remains a module.
3. **Explicit Dependency Invariants**: Hard boundary rules (application
   isolation, `tessera` never depending on `tessera-dbus`, `tessera-i18n`
   staying dependency-free, archived packages staying outside the workspace) are enforced
   mechanically by `cargo run -p xtask -- check-boundaries`.
4. **Moving Code Preserves Behavior**: Refactors must preserve tests and
   behavior, and must not leave compatibility facade packages for removed names.

See [Project Layout](project-layout.md) for the source tree map and
per-package ownership notes.

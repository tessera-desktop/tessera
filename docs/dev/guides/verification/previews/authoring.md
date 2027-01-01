[Verification](../index.md) > [Manual previews](index.md)

# Authoring a preview

When adding a preview, include its Cargo command, an action to perform and
an observable result in the [catalog](index.md). Document any new [nested startup
route](../nested-verification.md#2-startup-routes) separately.

Use the owning package's `examples/` directory. Give each independently
exercised surface a unique `<name>-preview` target. Keep related scenarios
together when they share a host, as Skylight does for readings and alerts.
Settings and Lock keep their own hosts. See [ADR-0356](../../../../adr/0356-workspace-preview-entry-points.md).

## Package Layout

```
crates/tessera-<name>/
├── Cargo.toml
├── src/
│   ├── lib.rs        # model, rendering, window runtime: everything both entry points share
│   └── main.rs       # production entry point: argument parsing + privileged pieces only
└── examples/
    └── <name>-preview/
        ├── main.rs   # preview entry point
        └── mock_*.rs # preview-only mocks and fault injection
```

A single-file preview may be `examples/<name>-preview.rs` instead.

```toml
[[bin]]
name = "tessera-<name>"
path = "src/main.rs"

[[example]]
name = "<name>-preview"
path = "examples/<name>-preview/main.rs"
test = true
```

Include the owner in the root manifest's `default-members` and set
`test = true` for every preview. Run `cargo run --example <name>-preview -- --help`
from the repository root. The existing `xtask check-boundaries` checks
membership, unique preview names and test participation using Cargo metadata.

## Zero Preview Code in Production

- There is no preview feature. `src/` must contain **zero** mock or simulated
  code paths and no `cfg` switch for previews; everything preview-specific
  lives under `examples/`.
- Shared UI, model, rendering, and window runtime code lives in `src/lib.rs` so
  both entry points use the same code. In `tessera-settings` that is
  `tessera_settings::app`; in `tessera-lock` it is `tessera_lock::render`.
- For vector graphics beneath the shell, call the production renderer from
  `PreviewApp::draw_underlay`. Both the live stage and the PNG exporter run
  this hook before shell submission. See [Ink](shell.md#ink).
- Code a preview must **never** reach stays in the production binary. PAM
  authentication lives in `tessera-lock`'s `src/main.rs` (`mod auth`), so
  `lock-preview`, which links only the library, cannot call it.
- Prefer **wire-level mocking** (like `settings-preview` running a real
  in-process `tessera_ipc::Server`) whenever the production binary is an IPC
  client: it tests the real transport, reconnection, and scope negotiation for
  free. Only replace the window shell itself (like `lock-preview`) when the
  production shell uses a privileged/session-locking Wayland protocol
  (`ext_session_lock_v1`).

## Standard CLI & Window Contract

The following rules apply to each preview.

| Contract item | Requirement |
| :--- | :--- |
| **App ID** | `dev.tessera.<Name>Preview` (never reuse the production reverse-DNS app ID). |
| **Session isolation** | Never bind the production single-instance socket, never write to `~/.config/tessera`, never touch real PAM or host `tessera.sock`. Use ephemeral temp directories with RAII `Drop` cleanup. |
| **`--size WIDTHxHEIGHT`** | Set a deterministic initial logical size for compact, desktop, and ultrawide layout checks. |
| **`--ready-fd FD`** | Write one byte and close `FD` after the first presented frame. Accept any byte, including the newline from Lock. |
| **Preset / fault flags** | Expose explicit, parse-validated flags (`--preset`, `--mode`, `--state`, etc.) with `-h`/`--help` and `-V`/`--version`. |

## Workspace Gates

Examples are not `bin` targets, so they are excluded from `target/release/`
distribution builds by construction. Clippy still covers them through
`--all-targets`, and their tests run through `test = true`.

```bash
# 1. Unit tests (library, binary, and preview) and clippy
cargo test --locked --example <name>-preview
cargo clippy --locked -p tessera-<name> --all-targets -- -D warnings

# 2. Repository architecture gates
cargo run --locked -p xtask -- check-boundaries
cargo run --locked -p xtask -- check-docs

# 3. For an owner that ships a binary, check production exclusion
prod_target=$(mktemp -d)
cargo build --locked --release --target-dir "$prod_target" -p tessera-<name>
test -x "$prod_target/release/tessera-<name>"
test ! -e "$prod_target/release/examples/<name>-preview"
rm -rf "$prod_target"
```

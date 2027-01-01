# Local worktree

Keep machine-specific paths in `.cargo/config.toml` in the linked
worktree. The shared `.cargo/local.toml.example` is a setup template.
When upgrading, preserve any edits to the old template in the ignored
copy before pulling. Check `git check-ignore -v .cargo/config.toml`
and review `git diff --cached -- .cargo Cargo.lock` before promoting changes
to `main`.

Use one repository with a primary checkout on `main` and a linked checkout on `local`. Both consume the same tracked dependency declarations. The local worktree alone overrides both graphics sources. Keep a separate Cargo target directory in each checkout.

| Component | main | local |
| --- | --- | --- |
| Rust bindings | Git commits pinned in Cargo.toml and Cargo.lock | Optics and Portico crates |
| Native libraries | Verified static installation in the user cache | Shared libraries in both Meson builds |
| Cargo config | No source overrides | Ignored copy of [the template](../../../.cargo/local.toml.example) |
| Cargo.lock | Reviewed release graph | Patched working copy, never staged |

## Workspace setup

Use the prerequisites in [Setup](setup.md).

The template assumes this layout. Use `git worktree list` to locate your
checkouts. Both paths in the ignored Cargo configuration are relative to
the Tessera root. Adjust all crate and build paths together if needed.

```text
projects/
├── forma/workspace/
│   ├── optics/
│   └── portico-local/
└── tessera-desktop/
    ├── main/tessera/
    └── workspace/tessera-local/
```

For an existing linked checkout, skip creation. If the branch exists
without a checkout, run `git worktree add ../../workspace/tessera-local local`
from `main/tessera/` instead of using `-b local`.

For a fresh pair, start with a clean checkout in `main/tessera/` and run

```bash
python3 -B scripts/dev.py setup
git worktree add -b local ../../workspace/tessera-local main
cd ../../workspace/tessera-local
python3 -B scripts/dev.py setup
python3 -B scripts/dev.py doctor
git worktree list
```

Setup enables the repository hook for the current worktree only. On local it creates a missing configuration, preserves existing files and lets Cargo refresh the working lock. On main the graph must already be locked. Setup stops if a custom core.hooksPath is active. Integrate the hooks manually before switching paths. Keep only one of the two Cargo config filenames.

## Daily development

Run `python3 -B scripts/dev.py doctor` for read-only graph verification. Session builds use locked metadata. After changing a binding or updating the template, review the ignored config and rerun setup explicitly. Compare it with `git diff --no-index .cargo/local.toml.example .cargo/config.toml`. Preserve personal settings when updating the patch. Never hide changes with index flags.

Use [the session launchers](setup.md#session-builds) or run:

```bash
./scripts/with-optics.sh cargo check --locked
./scripts/with-optics.sh cargo nextest run --locked
```

Launchers, doctor and the commit hook check that only the local branch uses both patches. A local static build still uses patched sources. CI checks the release graph independently.

## Promote to main

Review `git log main..local` and `git diff main...local`. Make sure every feature being promoted can use published Optics and Portico releases. In a clean main checkout, use `git merge --squash local` only for a fully reviewed batch, or select individual commits. Inspect the staged diff. If an approved upgrade is needed, update the applicable `rev` pins in `Cargo.toml` and refresh the canonical lock with `cargo metadata --format-version 1`. Check the graph with `python3 -B scripts/dev.py verify-graph`. Run the locked checks above and the relevant session tests before committing.

## Synchronize local

Keep the local lock unstaged. Compare it with HEAD and preserve any intentional dependency edits separately. If upstream changes require a clean lock for synchronization, save the working lock outside the checkout and restore only Cargo.lock from HEAD. Fast-forward with `git merge --ff-only main` when possible. Squash promotion leaves divergent history. Inspect it, then merge main into local or rebase only the unpromoted commits after preserving all work. Rerun setup to refresh the local lock. Do not discard work or force-push as a routine synchronization step.

## Troubleshooting

- A partial patch, duplicate configuration or stale native directory requires updating the ignored configuration. Check every binding against the template.
- A lockfile failure on main requires review of the canonical manifest and lock. Do not run an unlocked build to silence it.
- For cache and offline operation see [session builds](setup.md#session-builds). For release checks see [workflow](workflow.md).

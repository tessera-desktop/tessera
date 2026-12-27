# Contributor Documentation

[Project governance](../governance.md) · [Engineering standards](standards/README.md) · [Guides](guides/) · [Internals](internals/)

Contributor-only documentation for tessera. User-facing material lives under
the other `docs/` sections; see the [documentation index](../index.md).

## Start here

- Prepare the [toolchain](guides/setup.md) or [local worktree](guides/local-worktree.md).
- Check [project layout](project-layout.md), [architecture](architecture.md) and [design language](design/index.md) before changing boundaries.
- Choose a [verification level](internals/quality-assurance.md), run [local checks](guides/local-verification.md) and review the [hardware support matrix](guides/verification/support-matrix.md).
- Inspect [individual UI components](guides/verification/previews/index.md) or [verify a nested session](guides/verification/nested-verification.md). The [component table](guides/verification/index.md#which-check-covers-my-change) maps each surface to its checks.
- Follow the [review gates](guides/workflow.md) and [manual verification procedures](guides/verification/index.md).
- Investigate a regression using [case notes](internals/investigations/index.md) and [observability](internals/observability.md).
- Consult [architectural decisions](../adr/index.md) for binding choices and the [computer-use proposal](internals/rfc-0001-computer-use-contract.md) for historical context.

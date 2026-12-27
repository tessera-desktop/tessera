---
id: ADR-0357
title: "Settings account actions and portrait ownership"
status: accepted
date: 2026-12-27
scope: apps/settings, avatar
superseded_by: null
negative_knowledge: true
---

# 0357. Settings account actions and portrait ownership

- Status: Accepted
- Date: 2026-12-27
- Extends [ADR-0238](0238-settings-is-a-standalone-application-behind-its-own-scope.md) and [ADR-0106](0106-shared-identity-portrait-contract-and-vrm-renderer-boundary.md).

## Context and problem statement

A portrait, the login identity, and authentication share a page but have
different owners and lifetimes. The desktop settings outbox can coalesce
and replay changes. Replaying an account operation after reconnection
would be surprising and could reopen an authentication prompt.

## Decision outcome

The User Accounts module emits local requests. The application runs
system calls on workers, permits one account operation at a time and
refreshes the profile after completion. Account actions carry no password,
never join the compositor outbox, and remain independent of Apply and Revert.

- Resolve the effective user's profile locally. Ask AccountsService for
  the account by UID, its type and real name. Only expose name editing when
  the service supplies that property. Its policy determines whether a write
  succeeds. Never infer administrative rights from display names or groups.
- A confirmed password request opens the installed system password tool
  in a supported terminal. The system tool owns authentication and prompts.
  Pass fixed arguments without a shell or a caller-selected username.
  Offer a user administration launcher only when a supported tool exists.
  Link to the power page for screen lock timing.
- Selecting an image starts a temporary crop. The preview and saved image
  share one crop calculation. Only explicit confirmation saves a normalized
  photo or removes the private selection. Automatic portrait sources remain
  intact. The avatar crate owns storage and fallback precedence.
- The preview executable supplies a fictional identity and handles account
  requests in memory. It may open the image chooser. It never launches an
  account tool or reads or writes the local portrait selection. A different
  compositor socket alone does not put a production binary in preview mode.

## Rejected alternatives and negative knowledge

Embedding password fields would extend input, clipboard, accessibility and
diagnostic boundaries into credential handling. A custom privileged account
daemon would duplicate existing OS authorization. A visual role derived
from group membership could suggest rights the OS has never granted.

## Consequences and verification

Available actions vary by installation. Password changes use an external
window. Native fingerprint enrollment, automatic login policy, and direct
user creation and deletion remain outside this adapter. Verify both layouts
and preview isolation with the [Settings checklist](../dev/guides/verification/previews/settings.md#user-accounts).

[Verification](../index.md) > [Manual previews](index.md)

# Lock screen preview

This ordinary Wayland window uses the production lock renderer and `LockState`.
The preview leaves your session unlocked and never calls PAM. Use fake text only.

```bash
# Interactive default preview (any nonempty text + Enter accepts; Escape closes)
cargo run --example lock-preview

# Hold a specific visual state and composition at a fixed logical size
cargo run --example lock-preview -- \
  --composition cinematic --state rejected --size 1280x800

# Interactive accept/reject loop with a fake password (never pass a real password)
cargo run --example lock-preview -- --password test
```

## Options

- `--composition`: `cinematic`, `centered`, `bsod`
- `--state`: `ready`, `typing`, `checking`, `rejected`, `unavailable`, `ambient`
- `--result` / `--password`: deterministic submission outcome or fake password match
- `--background PATH`: process-local wallpaper override
- `--size WIDTHxHEIGHT` and `--ready-fd FD`

## Manual checks

With the fake password above, submit a different test string first. Verify the
rejection message and retry with `test`. Use the [lock procedure](../surface-verification.md#verify-the-lock-screen)
for session locking and physical authentication checks.

# Ore (Rune)

Ore, a local-first desktop mail client, rebuilt in Rust on [Rune](https://github.com/anomalyco/rune).

## Requirements

- Rust 1.99.1 (installed automatically from `rust-toolchain.toml`)
- macOS, Windows or Linux (Linux: `libxkbcommon-dev libwayland-dev`)
- Optional: `cargo install --git https://github.com/anomalyco/rune --rev 29ae84f4eb1dff7ffb27ec4bc4f7e371614b82d2 rune-cli` for `rune dev`

## Develop

```sh
cargo run                       # open Ore
rune dev                        # live patching / watch-and-restart
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
scripts/arch-check.sh
```

Headless snapshots, no window needed:

```sh
cargo build
target/debug/ore --list-scenes
target/debug/ore --snap reading.png --scene reading --theme dark --settle
```

## Layout

| Path | Crate | What |
| --- | --- | --- |
| `apps/desktop` | `ore-desktop` | Composition root: app state, host impls, window shell |
| `features/sidebar` | `ore-feature-sidebar` | Mailboxes and unread counts |
| `features/message-list` | `ore-feature-message-list` | Virtualised message rows, keyboard stepping |
| `features/reader` | `ore-feature-reader` | Message header, body and actions |
| `crates/ore-core` | `ore-core` | Headless domain: mailboxes, messages, intents, store |
| `crates/ore-ui` | `ore-ui` | Design system: theme, 8 pt grid, icons, formatting |

See [ARCHITECTURE.md](ARCHITECTURE.md) and [AGENTS.md](AGENTS.md).

## Keys

| Key | Action |
| --- | --- |
| ↓ / j, ↑ / k | Next / previous message |
| e | Archive the open message |
| ⇧⌘B | Show / hide the sidebar |

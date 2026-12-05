# Ore (Rune)

Ore, a local-first desktop mail client, rebuilt in Rust on [Rune](https://github.com/anomalyco/rune).

## Requirements

- Rust 1.99.1 (installed automatically from `rust-toolchain.toml`)
- macOS, Windows or Linux (Linux: `libxkbcommon-dev libwayland-dev`)
- Optional: `cargo install --git https://github.com/anomalyco/rune --rev 29ae84f4eb1dff7ffb27ec4bc4f7e371614b82d2 rune-cli` for `rune dev`

## Develop

```sh
cargo run                       # open Ore on your mail
cargo run -- --demo             # the demo accounts, kept in memory: your mail is left alone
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
| `crates/ore-mime` | `ore-mime` | Mail format: parsing, building, HTML and text to documents |
| `crates/ore-net` | `ore-net` | Requests to the web: HTTPS only, bounded in time and size |
| `crates/ore-store` | `ore-store` | Mail on disk: one SQLite database |
| `crates/ore-ui` | `ore-ui` | Design system: theme, 8 pt grid, icons, formatting |

Ore keeps your mail in `Mail.sqlite` in its data folder: `~/Library/Application Support/com.khonlabs.ore` on
macOS, `%APPDATA%\com.khonlabs.ore` on Windows, `~/.local/share/com.khonlabs.ore` elsewhere. `RUNE_DIRS_ROOT`
moves it, for an isolated run. When the file can't be opened, Ore says why and leaves it as it was; starting over
moves it into `Backups` beside it, never deleting it.

See [ARCHITECTURE.md](ARCHITECTURE.md) and [AGENTS.md](AGENTS.md).

## Keys

| Key | Action |
| --- | --- |
| ↓ / j, ↑ / k | Next / previous message |
| e | Archive the open message |
| ⇧⌘B | Show / hide the sidebar |

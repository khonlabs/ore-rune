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
| `features/message-list` | `ore-feature-message-list` | Virtualised message rows, choosing them, search |
| `features/reader` | `ore-feature-reader` | Conversation, body, files, filing and marking, one message or several |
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

## Reading

The reader shows the open message's whole conversation, oldest first. The open message shows in full, with everyone
it went to; the others show in full while unread and as a line once read. Press a message's header to open it up or
close it, or Expand All and Collapse All for every one at once. Each message you open starts at the top of its
conversation.

## Files

Pressing a message's file opens it; its button, or its context menu, saves it where you choose. A file that can run
code, isn't the kind of file its sender says, or opens as a web page waits until you say to open it. Files open from
copies in Ore's cache folder, which Ore empties as it starts: Save… keeps a file. Every file Ore writes carries the
system's mark for files from elsewhere (Gatekeeper's quarantine on macOS, the Mark of the Web on Windows).

## Search

The field above the list searches all your mail, or only the mailbox open beside it, as you type. It takes Gmail's
operators: `"exact phrase"`, `-left out`, `a OR b`, `from:` `to:` `cc:` `subject:` `filename:`, `has:attachment`,
`is:unread|read|flagged|unflagged`, `in:inbox|sent|trash|…|anywhere`, `after:`/`before:` (`2026/01/31`, or a Buddhist
Era year such as `2569/01/31`) and `newer_than:`/`older_than:` (`3d`, `2m`, `1y`). Words are found in bodies too,
Thai included, and each result shows where its body has them.

## Choosing several

Choose messages as in the system's lists: ⌘-click adds a message or takes it out, ⇧-click runs from the last one
chosen, ⇧↓ and ⇧↑ grow or shrink the run, ⌘A chooses every message listed. The reader then shows them as a stack,
with the commands run most on them; the toolbar and the single keys act on all of them at once, and one Undo takes it
all back. Right-click a message (or ⌃-click it) for a menu of the same commands: on every chosen message when it is
one of them, else on that message alone, leaving what is chosen as it was.

## Keys

| Key | Action |
| --- | --- |
| ↓ / j, ↑ / k | Next / previous message |
| ⇧↓, ⇧↑ | Choose the next / previous message as well |
| ⌘A | Choose every message listed |
| e | Archive |
| ! | Move to Junk; in Junk, back to the Inbox |
| #, ⌫ | Move to Trash; in Trash, delete forever, once you confirm |
| i | Move to the Inbox |
| ⇧I / ⇧U | Mark as read / unread |
| s | Flag / unflag |
| v | Move to… |
| ; / : | Open up / close every message of the conversation |
| ⌘Z | Undo the last change, then the one before it |
| /, ⌘F | Search |
| Return, in the search field | Go to the results, opening the first |
| Escape, in the search field | Empty the field, then leave it |
| ⇧⌘B | Show / hide the sidebar |

The single keys act on the chosen messages, as Gmail's do. Filing a message says so at the foot of the window, with Undo.
On a keyboard that types another script, Thai say, they are the keys a US keyboard has in their place. On Windows and
Linux, Ctrl stands in for ⌘.

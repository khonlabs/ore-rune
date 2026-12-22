# Ore (Rune)

Ore, a local-first desktop mail client, in Rust on [Rune](https://github.com/anomalyco/rune). Layout follows
[`opencode-rune`](https://github.com/anomalyco/opencode-rune). Before adding code, read [`wiki/index.md`](wiki/index.md) and the pages it lists for what you are changing.

## Layout

- `apps/desktop` (`ore-desktop`): composition root. `App` state, host-trait impls (`hosts.rs`), window shell (`shell/`).
- `features/<id>` (`ore-feature-<id>`): one capability each; a `<Name>Host` trait plus `view`. No feature depends on another.
  `features/workspace` is the window's tabs and the panes side by side in each: it knows what a pane shows (`Shows`),
  never how. The list, the reader (the overview while no message is open), the assistant and the calendar each fill a
  pane; the composers dock over them, in the window's corner.
- `crates/ore-core`: headless mail domain. No Rune, no UI, no I/O.
- `crates/ore-ai`: the assistant's domain on the person's own key (OpenAI, Gemini, Claude, OpenAI-compatible servers):
  setup, prompts, each provider's requests and answers. No I/O; features may use it, the app sends its requests.
- `crates/ore-page`: a mail `Document` drawn as Ore draws it (boxes, tables, text, pictures, trimming); the reader's
  bodies and the composer's enclosed original share it through its `Source<H>` trait.
- `crates/ore-ui`: design system on rune-kit (theme, 8 pt grid, icons, formatting, widgets). Knows nothing about mail.
- `crates/ore-imap`, `crates/ore-smtp`, `crates/ore-keychain`, `crates/ore-mime`, `crates/ore-net`, `crates/ore-store`,
  `crates/ore-sync`, `crates/ore-update`, `crates/ore-webview`: talking to IMAP and SMTP servers, account passwords in
  the system's credential store, mail format, web requests and connections, mail on disk, keeping accounts in step with
  their servers and sending through them, keeping Ore itself current from Khon Labs' release feed, showing designed mail
  as its sender laid it out in the system's web view. The app's to use; features never depend on them.

## Commands

- `cargo run` — opens Ore on your mail; `cargo run -- --demo` opens the demo accounts in memory instead, one of them
  kept in step with a server in memory.
- `cargo test --workspace` — domain, formatting and headless UI tests.
- `cargo clippy --workspace --all-targets -- -D warnings`
- `scripts/arch-check.sh` — layer, pin, naming, unsafe and file-size rules.
- Headless look: `cargo build && target/debug/ore --snap out.png --scene reading --theme dark --settle`
  (`--list-scenes`, `--tree tree.json`). Check UI changes this way before calling them done.
- `rune dev` — live patching / watch-and-restart (`rune.toml`).
- Release: `.github/workflows/release.yml`, the repo's only workflow, releases each push to main that brings
  Conventional Commits since the newest `v<version>` tag (`feat:` minor, `fix:` patch, `type!:` major; anything else
  releases nothing), set at build time by `scripts/release/set-version.sh`, and makes the tag and the GitHub release.
  So title pull requests `feat: …` / `fix: …`, in words the person using Ore reads in the notes: `scripts/release/macos.sh` (Ore.app for Apple
  silicon: DMG and updater zip, signed ad hoc for now), `scripts/release/windows.sh` (Rune's per-user installer,
  `rune bundle --format win-setup`, and updater zip, unsigned), `scripts/release/linux.sh` (x86_64 AppImage, built on
  Ubuntu 22.04, which is also the updater's download; unsigned) and `scripts/release/publish.sh` (the khonlabs/updates
  feeds, which the workflow pushes: `ore/stable/latest.json`, signed by `rune-update-sign` with the
  `ORE_UPDATE_SIGNING_KEY` secret, without which nothing is published, and the old `ore/release.json`). Rune's tools
  install at the pinned rev (`scripts/release/rune-rev.sh`). Each
  build carries the third-party notices `scripts/release/notices.sh <target> <file>` writes from the lockfile
  (cargo-about).

## Rules

- Rune is pinned to one `dev` rev in the root `Cargo.toml`; every `anomalyco/rune` line and patch shares it. Members use `*.workspace = true`.
- A dependency's licence must be one `scripts/release/about.toml` accepts, and read as it says: `notices.sh` fails the
  release, and main's own release build, otherwise.
- UI sends `MailIntent`s; only `MailStore` changes mail. Behaviour keys off `MailboxRole`, never mailbox names.
- Behaviour with modes or phases is an explicit state machine: one `enum State` whose variants carry only valid data, and `step(&mut State, Event) -> Effects` returning effects for the caller to run. No clusters of `bool`/`Option`/timestamps encoding a mode.
- Spacing comes from `ore_ui::space` (8 pt grid, 4 pt half step); colours from the `Scheme` (`kit.c.*`; `signal` only for
  unread, flags and the calendar's now and today; `tints` only for a person, in their face and their own card, and for kinds of file).
  A control that is on is ink (`bg_accent`, with `knob_on` on it), or the accent the person chose for their system.
- Depth is lightness, not shadow: window, pane, card, raised field, each from `ore_ui::surface`; glass only for controls that
  float, and `surface::lift` the one soft shadow under what floats. The window stays opaque: a transparent one loses Rune's
  off-thread present that scrolling and hover rely on.
  Every fill, edge and figure is one flat colour: no gradients, glows or washes. Large
  type comes from `ore_ui::display`, a person's face from `ore_ui::face`. One solid (`Submit`) action to a pane or a dialog,
  besides the top bar's New Message.
- No file I/O, network or blocking work on the UI thread. Start slow work in `on_ready`; `poll` returns true only when visible state changed.
  The one read is the preferences, once, before the first frame (`app/prefs.rs`); their writes go to their worker.
- Mail reaches the disk only through `MailStore::take_changes` → the disk thread (`app/disk.rs`); never write the
  database from anywhere else.
- Read the clock through `rune::time` (`ore_ui::format::now()`), never `SystemTime::now` / `Instant::now` (clippy denies them).
- Text the person can select is made so by `ore_ui::widgets::selectable`, which shows the selection in its kit's colour, never
  `El::selectable` (clippy denies it: Rune's own highlight is white, unseen on a light page).
- What the person does moves as one glide: `shell/motion_tests.rs` plays it through Rune's motion gate. Fix what it finds;
  allow it only with the reason it is right.
- Virtual-row handlers find their item by id, never by row index.
- Tests live in a sibling `tests.rs`. Core logic gets unit tests; UI gets headless `rune::Runtime` tests driven by element keys.
- Keep `.rs` files under 800 lines; split by capability, not by size alone.

# Ore (Rune)

Ore, a local-first desktop mail client, in Rust on [Rune](https://github.com/anomalyco/rune). Layout follows
[`opencode-rune`](https://github.com/anomalyco/opencode-rune). Before adding code, read [`wiki/index.md`](wiki/index.md) and the pages it lists for what you are changing.

## Layout

`apps/desktop` → `features/<id>` → `crates/`, each depending only downward, no feature on another. What each crate is for:
[`wiki/architecture/crates.md`](wiki/architecture/crates.md).

## Wiki

`wiki/` holds what the code can't say, or says only across many files: why, what must stay true, flows across crates, limits,
how servers and systems behave. You write it; the person reads it. The code, its history, RFCs and providers' docs are the
sources: cite them by path or URL, don't copy them in. Pages are in Thai, with code and terms as they are.

- **Reading:** start at `wiki/index.md` and open only the pages for the work at hand. Where a page and the code disagree, the code says
  what Ore does: fix the page in the same change. `git log -- wiki/` and `wiki/log.md` say how it got here.
- **Changing behaviour:** update the page that describes it in the same commit. Rewrite what is no longer so; never append a
  note beside it. Leave out what the file's own `//!` or its code says plainly: lists of files, signatures, tests.
- **Answering:** when working something out took several files, file the answer in the page it belongs to.
- **A new page:** one subject, `sources:` in its front matter naming the code it describes (`x.rs` covers `x/` too), one line in
  `wiki/index.md`, and links to and from its neighbours. Split by subject before 30 KB.
- **Lint:** when asked, run `scripts/wiki-check.sh --stale`, read those pages against the code, and look for contradictions and
  subjects without a page. Log the pass.
- `wiki/log.md` is append-only, `## [YYYY-MM-DD] lint|decision|query|ingest | Title`: passes, decisions and answers filed, not
  edits that came with code.

## Commands

- `cargo run --profile release-quick` — opens Ore on your mail (a debug build can stop at a check of Rune's own,
  [`wiki/tooling/rune.md`](wiki/tooling/rune.md)); `cargo run -- --demo` opens the demo accounts in memory instead, one of
  them kept in step with a server in memory.
- `cargo test --workspace` — domain, formatting and headless UI tests.
- `cargo clippy --workspace --all-targets -- -D warnings`
- `scripts/arch-check.sh` — layer, pin, naming, unsafe and file-size rules.
- Headless look: `cargo build && target/debug/ore --snap out.png --scene reading --theme dark --settle`
  (`--list-scenes`, `--tree tree.json`). Check UI changes this way before calling them done.
- `rune dev` — live patching / watch-and-restart (`rune.toml`).
- `scripts/mail-servers.sh test` — the IMAP and SMTP tests against real servers (Dovecot, Cyrus, Postfix), in a throwaway container.
- `scripts/wiki-check.sh` — the wiki's links, index, sources and page sizes; `--stale` lists pages older than their code.
- Release: a push to main releases what its Conventional Commits say (`feat:` minor, `fix:` patch, `type!:` major, anything
  else nothing), so title pull requests `feat: …` / `fix: …`, in words the person using Ore reads in the notes. How:
  [`wiki/tooling/release.md`](wiki/tooling/release.md).

## Rules

- Rune is pinned to one `dev` rev in the root `Cargo.toml`; every `anomalyco/rune` line and patch shares it. Members use `*.workspace = true`.
- A dependency's licence must be one `scripts/release/about.toml` accepts, and read as it says: `notices.sh` fails the
  release, and main's own release build, otherwise.
- UI sends `MailIntent`s; only `MailStore` changes mail. Behaviour keys off `MailboxRole`, never mailbox names.
- Behaviour with modes or phases is an explicit state machine: one `enum State` whose variants carry only valid data, and `step(&mut State, Event) -> Effects` returning effects for the caller to run. No clusters of `bool`/`Option`/timestamps encoding a mode.
- Spacing comes from `ore_ui::space` (8 pt grid, 4 pt half step); colours from the `Scheme` (`kit.c.*`; `signal` only for
  unread, flags and the calendar's now and today; `tints` only for a person, in their face, and for kinds of file).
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

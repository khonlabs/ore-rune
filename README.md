# Ore (Rune)

Ore, a local-first desktop mail client, rebuilt in Rust on [Rune](https://github.com/anomalyco/rune).

## Requirements

- Rust 1.99.1 (installed automatically from `rust-toolchain.toml`)
- macOS, Windows or Linux (Linux: `libxkbcommon-dev libwayland-dev`)
- Optional: `cargo install --git https://github.com/anomalyco/rune --rev 413bddc4e26ff675b41af3f9c602f826976c23fa rune-cli` for `rune dev`

## Develop

```sh
cargo run                       # open Ore on your mail
cargo run -- --demo             # the demo accounts in memory, one syncing with a server in memory: your mail is left alone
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

## Release

GitHub Actions releases Ore for Macs, Windows and Linux (`.github/workflows/release.yml`). A merge to main is a release when its pull request
or commits follow [Conventional Commits](https://www.conventionalcommits.org/): since the newest `v<version>` tag,
`feat:` raises the minor version, `fix:` the patch, and `type!:` or a `BREAKING CHANGE:` footer the major; anything
else (`docs:`, `chore:`, a plain title) releases nothing. The workflow builds as that version
(`scripts/release/set-version.sh`, not committed), tags it and makes its GitHub release. Its notes are
`ReleaseNotes/<version>.html` if a pull request wrote them, otherwise its `feat:` and `fix:` titles since the last tag:

- `scripts/release/macos.sh` builds Ore.app for Apple silicon Macs (macOS 13 and later): a DMG, and a zip for copies
  of Ore to update from. For now it is signed ad hoc; once the signing secrets are set, it is signed with Khon Labs'
  Developer ID and notarized, and from then on it should stay so.
- `scripts/release/windows.sh` builds Ore for 64-bit Windows: an installer that puts it in the person's own
  `%LOCALAPPDATA%\Programs\Ore` without an administrator (`apps/desktop/bundle/ore.iss`, Inno Setup), and a zip for
  copies of Ore to update from. Neither is signed yet.
- `scripts/release/linux.sh` builds Ore for 64-bit Linux PCs (x86_64) on Ubuntu 22.04, so it needs no newer glibc
  than 2.35: an AppImage, one file a person marks as a program and opens, which copies of Ore also update from, in
  place, wherever the person keeps it. It isn't signed.
- The workflow puts them all up as the assets of ore-rune's GitHub release `v<version>`. Then
  `scripts/release/publish.sh` writes a page with the notes and links to those downloads, and a new `release.json`
  naming them, into the khonlabs/updates checkout's `public/ore/`, taking out the page of the release before: the feed
  holds only the latest release and no files of Ore's own. The workflow pushes it, and the self-hosted site (Dokploy)
  serves it.

Each build carries the third-party notices of what is built into it: `scripts/release/notices.sh` writes them from
`Cargo.lock` with [cargo-about](https://github.com/EmbarkStudios/cargo-about) (`cargo install cargo-about --version
0.9.3 --locked --features cli`), into `Ore.app/Contents/Resources/ThirdPartyNotices.txt` on a Mac, beside `ore.exe`
on Windows and into the AppImage's `usr/share/doc/ore/` on Linux, where each update brings them again. `scripts/release/about.toml` lists the licences Ore may ship and
where to read those crates don't carry; a crate under any other, or a licence file that changed since it was read,
stops the release, and main's own build of it on each push.

A pull request that changes the release tries it without publishing. `scripts/release/setup-secrets.sh` walks you
through the secrets the workflow needs (certificate, notary key, OAuth clients, a deploy key for khonlabs/updates);
each script also runs on a computer of your own.

## Layout

| Path | Crate | What |
| --- | --- | --- |
| `apps/desktop` | `ore-desktop` | Composition root: app state, host impls, window shell |
| `features/workspace` | `ore-feature-workspace` | The window's tabs, and the panes side by side in each |
| `features/home` | `ore-feature-home` | What a tab opens on: one field that asks and searches, and what there is to begin |
| `features/sidebar` | `ore-feature-sidebar` | Accounts, mailboxes and unread counts, and what you read last |
| `features/message-list` | `ore-feature-message-list` | Virtualised message rows, choosing them, search |
| `features/reader` | `ore-feature-reader` | Conversation, body, files, filing and marking, one message or several |
| `features/composer` | `ore-feature-composer` | Messages being written: their fields and files, drafts kept as you write |
| `features/assistant` | `ore-feature-assistant` | The chat beside the mail |
| `features/autopilot` | `ore-feature-autopilot` | The assistant's suggestions for the inbox, done once you approve them |
| `features/notes` | `ore-feature-notes` | Notes kept beside the mail |
| `features/calendar` | `ore-feature-calendar` | The calendars of your accounts |
| `features/overview` | `ore-feature-overview` | A mailbox at a glance |
| `features/outbox` | `ore-feature-outbox` | Mail not yet gone: the Outbox under the sidebar, and what to do with each message |
| `features/settings` | `ore-feature-settings` | Settings: the choices for the whole app, and every key |
| `crates/ore-core` | `ore-core` | Headless domain: mailboxes, messages, intents, store |
| `crates/ore-imap` | `ore-imap` | IMAP: a client for mail servers, over any connection |
| `crates/ore-keychain` | `ore-keychain` | Account passwords, kept in the system's credential store |
| `crates/ore-mime` | `ore-mime` | Mail format: parsing, building, HTML and text to documents |
| `crates/ore-net` | `ore-net` | Requests to the web, HTTPS only and bounded in time and size; private connections to mail servers |
| `crates/ore-smtp` | `ore-smtp` | SMTP: handing mail to a server to deliver, over any connection |
| `crates/ore-store` | `ore-store` | Mail on disk: one SQLite database |
| `crates/ore-ui` | `ore-ui` | Design system: theme, 8 pt grid, icons, formatting, keyboard shortcuts |
| `crates/ore-update` | `ore-update` | Keeping Ore current on a Mac, a PC or Linux: the release feed, checking a download, putting it in place |

Ore keeps your mail in `Mail.sqlite` in its data folder: `~/Library/Application Support/com.khonlabs.ore` on
macOS, `%APPDATA%\com.khonlabs.ore` on Windows, `~/.local/share/com.khonlabs.ore` elsewhere. `RUNE_DIRS_ROOT`
moves it, for an isolated run. When the file can't be opened, Ore says why and leaves it as it was; starting over
moves it into `Backups` beside it, never deleting it.

Your preferences, such as how the sidebar is arranged, how large you read messages and what you chose in Settings,
are kept in `prefs.json` in Ore's config folder: the data folder on macOS and Windows, `~/.config/com.khonlabs.ore`
elsewhere. A snapshot, a test or `--demo` keeps its own in memory.

Your accounts' passwords are never in Ore's files: they are kept in your system's credential store, under
`com.khonlabs.ore.accounts`: the login keychain on macOS, Credential Manager on Windows, and the Secret Service
(GNOME Keyring, KWallet) elsewhere, which has to be running for Ore to keep one. Removing an account in Settings
removes its password too.

See [ARCHITECTURE.md](ARCHITECTURE.md) and [AGENTS.md](AGENTS.md).

## Window

Ore's window has tabs across its top, as a browser does, and each tab has panes side by side: the message list, the
message you read, a chat with the assistant, a note, a message you write, the calendar. **+ Add** puts another beside
what is there. Drag the gap between two panes to share their width, a pane's grip to carry it past another, and use
its bar to put it away or close it; one put away waits as a pill in the top bar. In a narrow window the sidebar folds
away first, then the panes you used longest ago wait there too. ⌘T opens a tab, ⌘W closes the pane you are in or the
tab, ⌃Tab goes to the next, and ⌘[ and ⌘] go back and forward through the mail a tab has been at. Ore opens next time
with the tabs you left.

A new tab is home: one field that asks the assistant and searches your mail alike, and under it the ways to begin a
chat, a message, a note, an event or the autopilot. Add conversations or files to what you ask, and home offers to
summarize, answer or follow up on them instead. Without an assistant set up, the field searches. The microphone starts
your Mac's own dictation, which types what you say in the field; on Windows it says how to start voice typing. Ore never
listens itself.

The window lets a little of your desktop through, blurred. It is solid where your system is set to reduce transparency
or increase contrast.

## Sidebar

The tiles at the top show every account's mail together, one account's alone, or the calendar. Under them are the
views across your accounts (All Inboxes, Flagged, All Sent, All Mail); drag them into the order you like. Recents
holds the last conversations you read, and says how much of one is unread once more has come. All Sent shows once you
have two accounts. All Inboxes counts what is unread, and Flagged what is flagged. With several accounts, each one's
mailboxes start closed under its name, which counts what is unread in its Inbox: press the name to open them, and again
to close them, or press the account's tile to see them alone. Ore remembers both from one launch to the next.

Drag mail from the list onto one of its account's mailboxes to file it there: a folder or label, the Inbox, Archive, Junk
or Trash. Drag one of several chosen messages and they all go. A closed account opens while you hold mail it can take,
and a mailbox lights up while it would take it; ⌘Z takes it back.

## Reading

The reader shows the open message's whole conversation, oldest first. The open message shows in full, with everyone
it went to; the others show in full while unread and as a line once read. Press a message's header to open it up or
close it, or Expand All and Collapse All for every one at once. Each message you open starts at the top of its
conversation.

## Notes

A note is a page to jot on beside the mail, kept on this computer alone and named by its first line. Its bar goes to
your other notes, copies it, puts it in a message or deletes it. One you leave empty goes by itself.

## Filters and blocking

A message's More menu (⋮) blocks its sender, as Gmail's does: their mail to that account goes to Junk as it comes, and
their messages say so, with Unblock and Move to Junk. Filter Messages Like This opens a filter for mail from them in
Settings, on the account's page: choose which mail (from, to, subject, words it has or hasn't, a file) and what
happens to it as it arrives (skip the Inbox, mark it read, star it, label it or move it to a folder, delete it), and,
if you like, have it sort the mail already here too. The account's page lists its filters, to edit or delete, and
the addresses it blocks, to unblock. Filters meet mail as it arrives, not what Ore first downloads.

## Files

Pressing a message's file opens it; its button, or its context menu, saves it where you choose. A file that can run
code, isn't the kind of file its sender says, or opens as a web page waits until you say to open it. Files open from
copies in Ore's cache folder, which Ore empties as it starts: Save… keeps a file. Every file Ore writes carries the
system's mark for files from elsewhere (Gatekeeper's quarantine on macOS, the Mark of the Web on Windows).

## Search

The field above the list searches all your mail, or only the mailbox open beside it, as you type. It takes Gmail's
operators: `"exact phrase"`, `-left out`, `a OR b`, `from:` `to:` `cc:` `bcc:` `subject:` `filename:`, `has:attachment`,
`is:unread|read|flagged|unflagged|important|muted`, `category:primary|promotions|social|updates|forums` (the Inbox's
tabs, as you sorted them), `list:` (a mailing list, by its name or address), `in:inbox|sent|trash|snoozed|…|anywhere`, `label:` (a label or folder of yours, as Gmail
writes it: `label:my-projects`, or `in:` with its name), `larger:`/`smaller:` (`5M`, `200K`, or bytes), `after:`/`before:` (`2026/01/31`, or a Buddhist
Era year such as `2569/01/31`) and `newer_than:`/`older_than:` (`3d`, `2m`, `1y`). Words are found in bodies too,
Thai included, and each result shows where its body has them.

## Choosing several

Choose messages as in the system's lists: ⌘-click adds a message or takes it out, ⇧-click runs from the last one
chosen, ⇧↓ and ⇧↑ grow or shrink the run, ⌘A chooses every message listed. The reader then shows them as a stack,
with the commands run most on them; the bar over them and the single keys act on all of them at once, and one Undo takes it
all back. Right-click a message (or ⌃-click it) for a menu of the same commands: on every chosen message when it is
one of them, else on that message alone, leaving what is chosen as it was.

## Writing

New Message (⌘N) opens a composer in a pane beside what you read. Reply, Reply All and Forward open one answering a
message: on the bar under the conversation, on each message of it shown in full, in a row's menu, or with ⌘R, ⇧⌘R and
⇧⌘F (r, a and f as single keys). Write as many at once as you like, each in its own pane. A reply goes where the message asks replies to go, from the address it came
to, quoting it; replying to all copies everyone else it went to, never you and never anyone twice; a forward carries the
message and its files. The account's signature sits under your text, and follows a change of From until you change it.

What you write is kept in the account's Drafts as you write (half a second after you pause, every five seconds while
you type on) and when you close the composer; an empty one isn't kept. A draft in Drafts, written here or on another
device, opens again with Edit Draft or a double-click on its row and goes on as the same message, never a copy. Files
attach from the system's file dialog or by dropping them on the composer; sending waits for those still being read.

A `mailto:` link, in a message or opened with Ore by the system, opens a composer filled in as the link asks. Only to,
cc, bcc, subject and body are read: a link can't attach a file or add a header of its own. A link that launches Ore
opens once your mail has.

On a Mac, Settings › General names the app email links open in and, with Make Ore Default, asks macOS to make it Ore
(macOS may ask you to confirm). What it shows is read from macOS each time General shows and each time Ore comes back
to the front, so a choice made in another mail app since is never mistaken for Ore's. A copy of Ore that isn't
running from its app bundle, or a macOS before 12, can't ask, and General says so. On Windows and Linux, the system's
own settings choose the app.

## Sending

Send (⇧⌘D) takes a message out of Drafts and holds it for five seconds (or as long as you choose in Settings, from
none to thirty), with Undo at the foot of the window (or ⌘Z) to take it back to its composer. Then it goes, one message at a time in the order they were sent, and its copy is
filed in Sent. A try that fails for a reason that passes (no connection, a server busy or down) is made again 15
seconds later, then twice as long after each try, up to an hour.

A message the server refuses, or one lost on its way with no word of whether it arrived, waits in the Outbox at the
foot of the sidebar until you send it again, change it or discard it. One that may have arrived says so, offers to
show Sent, and asks before going again; so does one that was on its way when Ore quit.

Each message goes through its own account's server, which keeps a copy in Sent; once it went, Ore asks that server
what changed, and the server's copy takes the place of the one filed at once. While an account waits for you to sign
in again, its mail isn't tried: the server would only turn it away. iCloud and other IMAP accounts send through their
SMTP server, and Ore files the copy in Sent; Gmail and Outlook file their own, Gmail's SMTP server too. Outlook takes a message of a few
megabytes in one request: a larger one goes up as a draft without its files, the files after it one at a time, and
then that draft is sent. The demo server keeps what the demo accounts send in Sent, and what they send themselves
arrives in their Inbox.

## Keeping in step

Each account Ore reaches keeps in step with its server: a full pass as Ore opens and every five minutes after, at once
with Get All New Mail (⇧⌘N), and again as the computer wakes from sleep. What you do to a message holds here at once
and reaches the server five seconds later, so Undo never has to ask it; a change the server refuses is undone, saying
why. Beside an account's name, a mark shows while a check takes long enough to notice, and when the server can't be
reached, asks Ore to wait, turns down your sign-in or fails; point at it for why, and when Ore tries again.

A draft you write is kept in the account's Drafts on its server too, so you find it on your other devices: five
seconds after you last saved it, each save in place of the one before. While a save is on its way, the draft here is
the one that counts, whatever the server says of its copy. A server that won't keep a draft is said so; the draft
stays on this computer, and goes again when you next save it. A draft discarded or sent here goes from the server, and
one deleted on another device goes from here.

A message you open whose body isn't on this computer downloads from its server, beside the account's syncing, so it
never waits behind a long sync; one that takes a while shows a loader, and one the server can't give says why, with
Try Again. Reply to or forward such a message and it downloads first: the composer quotes it whole, with its files when
you forward it, or, should the server not give it, starts from its preview and says so. After each pass, new mail downloads ahead, up to fifteen messages, inboxes first and newest first, leaving
out mail in Trash or Junk and messages whose files add up to more than 2 MB. Nothing is asked of a server while it
waits for you to sign in again: each sign-in it turns down counts toward locking the account.

Ore keeps iCloud and other IMAP accounts in step over IMAP, told at once of what changes in the Inbox by a server that
can say (IDLE); Gmail and Outlook through their own APIs, asked every 45 seconds whether anything changed, since
neither tells a desktop app. A Gmail account added with an app password keeps in step over IMAP in Gmail's own terms:
each message once, filed under its labels, archived by taking the Inbox off, and told at once of what changes in All
Mail. Its calendars aren't reached that way, and the addresses it sends as are written in Ore, as for other servers. `--demo` opens a demo server in memory instead, beside the demo's other two accounts.

Add Account, at the foot of the sidebar or in Settings › Accounts, adds iCloud (with an app-specific password), Gmail,
Outlook or any other mail server. Ore signs in before it keeps anything: a password goes in your system's credential
store once the server takes it. Gmail and Outlook ask nothing here: you sign in on Google's or Microsoft's page in
your browser, and Ore keeps the token it is given in the same store. A copy of Ore offers that only when it is built or
started with its client id at Google (`ORE_GOOGLE_CLIENT_ID`, with `ORE_GOOGLE_CLIENT_SECRET`) or at Microsoft
(`ORE_MICROSOFT_CLIENT_ID`). Gmail can also be added with an app password made for Ore in your Google Account (it
needs 2-Step Verification), as iCloud is: Use an App Password Instead, or the only way where Ore can't sign in on
Google's page.

## Assistant

Ore's assistant runs on your own key: choose OpenAI, Gemini, Claude or a server that speaks OpenAI's API in
Settings › AI, with the model and the language you read in. The key is kept in your system's credential store, and
mail goes to that provider only when you ask for something. Until you choose a provider, none of the assistant's
buttons show.

In the reader, Summarize sums up the open conversation in a card above it, and Translate puts mail into your language
where it stands, with Show Original to take it back; a message's own menu does either for that message alone. In a composer, Write
with AI… (⌘J) writes from a line saying what you want, and Rewrite improves what you wrote, fixes its spelling and
grammar, makes it shorter, more formal or friendlier, translates it, or makes it sound like you: Settings › AI ›
Writing Style learns how you write from the mail an account sent, as a guide you can read and change.

Ask in Chat, the bubble over the mail (or ⌘J), opens a chat beside it. It reads the whole of the open conversation, or the
messages you chose; the chips above its field say everything it will read, and how much of it. Ask anything, or
start from Summarize, What do I need to do?, Draft a reply or Translate. An answer points at the mail it rests on
with numbers that open that message, and a draft comes as a card that Reply, Reply All, New Message or Insert hands
to a composer: nothing is sent from the chat.

Give a chat more to read in any of these ways: press a suggestion beside the chips (the mail you have with someone
in the conversation, or a file that came with it); type `@` for a person, a conversation, everything a search
finds, or a file by name; choose Add to Chat in a message's menu or a file's; or drag messages from the list
onto the chat. Each addition is a chip that takes it out again. Files are read only when you add them: PDFs,
pictures (PNG, JPEG, GIF, WebP) and text files, up to 12 MB a question. Whether a PDF or a picture can be read is
your provider's and model's to say, and the chat tells you when it can't.

Autopilot goes through the newest mail in your inbox and suggests what to do with each conversation: answer it, flag
it, put it off, mark it read or archive it, and why. Untick what you don't want and approve the rest; nothing happens
before you do, and one ⌘Z takes all of it back. It never deletes or sends mail.

Chats are kept on this computer from one launch to the next (the hundred used last), each with the mail it is
about: the clock at the head of the chat lists them, and deletes one or all. A chat goes when its mail is deleted
for good or its account is removed.

## Settings

The gear at the foot of the sidebar, or ⌘,, opens Settings. General sets the theme (the system's, light or dark),
whether pictures on the web load without asking (never in Junk: they tell senders when and where you opened their
message), which new mail Ore notifies you of (none; what comes to Primary, as Gmail does, which is all of it while no
inbox tabs are on; or all of it), how long a message you send can be taken back and, on a Mac or Windows, whether
Ore's icon in the Dock or on the taskbar counts the mail unread in your inboxes, as All Inboxes does. Shortcuts turns
the single keys off or on and lists every key Ore has, from the same tables the keys are read by. Each choice holds at
once and from one launch to the next.

On a Mac and on Windows, General ends with Updates: which Ore this is, and whether a newer one is out. Ore looks a
little after it opens and every six hours, downloads a newer Ore on its own, and puts it in place as you quit, or at
once with Restart to Update. A download goes in only when it is exactly what the release feed
(`https://updates.khonlabs.com/ore/release.json`) says and, on a Mac, Ore whole; a Mac copy that is Khon Labs'
notarized app takes only another. A copy that can't replace itself (still on its disk image, not installed with
Ore's installer, or in a folder it can't write to) says why and links to the download instead.

Accounts lists your accounts in the order the sidebar shows them: drag one by its handle, or press ⌥↑ or ⌥↓, to
move it. Open one to change what the sidebar calls it, the name people see on mail you send, the other addresses you
send from (an entry that isn't an email address is pointed out, and nothing changes until it is fixed) and its
signature; each change holds as you type. Remove… asks first, saying what would go that exists only on this
computer (drafts, messages not yet sent), then deletes the account's mail from this computer: nothing is deleted on
the server. Its composers close, and what showed its mail moves on.

## Keys

| Key | Action |
| --- | --- |
| ↓ / j, ↑ / k | Next / previous message |
| ⇧↓, ⇧↑ | Choose the next / previous message as well |
| ⌘A | Choose every message listed |
| e, ⌃⌘A | Archive |
| !, ⇧⌘J | Move to Junk; in Junk, back to the Inbox |
| #, ⌫ or ⌦ | Move to Trash; in Trash, delete forever, once you confirm |
| i, ⌃⌘I | Move to the Inbox |
| ⇧I, ⇧⌘U / ⇧U, ⌥⌘U | Mark as read / unread |
| s, ⇧⌘L | Flag / unflag |
| v | Move to… |
| ; / :, ⌥⌘→ / ⌥⌘← | Open up / close every message of the conversation |
| ⌘Z | Undo the last change, then the one before it; a message just sent comes back to its composer |
| c, ⌘N | New message |
| ⌘R / r, ⇧⌘R / a, ⇧⌘F / f | Reply, Reply All, Forward |
| ⇧⌘D, in a composer | Send |
| ⇧⌘A, in a composer | Attach files |
| ⇧⌘⌫, in a composer | Discard the draft, once you confirm |
| ⌥⌘1 to ⌥⌘4, in a composer | Go to To, Cc, Bcc, Subject |
| /, ⌘F | Search |
| Return, in the search field | Go to the results, opening the first |
| Escape, in the search field | Empty the field, then leave it |
| ⌘T, ⌘W | New tab; close the pane you are in, or the tab |
| ⌃Tab, ⌃⇧Tab | Next / previous tab |
| ⌘[, ⌘] | Back / forward through the mail a tab has been at; in a message you write, less / more indent |
| ⇧⌘B | Show / hide the sidebar |
| ⌘J | Show / hide the chat beside the mail; in a composer, Write with AI… |
| ⌘+ or ⌘=, ⌘-, ⌘0 | Bigger / smaller message text, back to its actual size |
| ⌘, | Settings |
| Escape, in a menu, dialog or the Outbox | Close it |

The single keys act on the chosen messages, as Gmail's do; turn them off in Settings › Shortcuts and only the other
keys act. Filing a message says so at the foot of the window, with Undo. On a keyboard that types another script, Thai
say, the single keys are the keys a US keyboard has in their place. On Windows and Linux, Ctrl stands in for ⌘;
⌃⌘A, ⌃⌘I, ⌥⌘→ and ⌥⌘← are a Mac's alone, since there they would be Ctrl+A, which chooses everything, and the
desktop's own keys for changing workspace.

⌘+ and ⌘- set what messages say larger and smaller, a step at a time from 80% to 200%, and ⌘0 sets it back as written.
Only the text grows: pictures and the room between paragraphs keep their size, so a newsletter laid out in columns still
fits. Ore keeps the size for the next time it opens.

On a Mac the menu bar has every command too, each with its key: Settings… in the Ore menu; New Message, New Tab,
Attach Files…, Discard Draft and Close Pane under File; Search and Go to Field under Edit; Show or Hide Sidebar, Show or Hide
Chat, Back, Forward, the tabs either side, Bigger Text, Smaller Text and Actual Size under View; and under Message, Send, the answers, filing, marking and opening up the
conversation, each named for what it would do (Unflag when every chosen message is flagged, Not Junk in Junk). An
item is dimmed while it would do nothing; while a menu, dialog or Settings is open, all but the sidebar's are.

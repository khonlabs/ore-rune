//! Filing and marking the chosen messages, one or several: the toolbar's buttons and the keys
//! that do the same ([`Command`]), the Move to… menu, and the question before messages are
//! deleted for good. Each ends as one [`MailIntent`] for all of them, handed to
//! [`ReaderHost::apply_to_rows`]; one message's own menu, to [`ReaderHost::apply`] ([`Extent`]).

use ore_core::{Action, Discarded, MailIntent, MailStore, Mailbox, MailboxId, MailboxRole, Message, MessageId};
use ore_ui::keys::{Binding, Keyboard, Keymap, Keys, Reads, Shortcut, on_mac};
use ore_ui::widgets::{self, Answer, Confirm};
use ore_ui::{Scheme, format, icons, space};
use rune::{Chord, ChordKey, ChordMod, El, Icon, Tx, icon, row};
use rune_kit::{ButtonVariant, Kit, Menu, MenuItem};

use crate::chosen::{chosen, newest_first, whole_rows};
use crate::{Asking, ReaderHost, labeling, snoozing};

/// What the person can do with the chosen messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Archive,
    /// Into Junk; out of it, back to the Inbox, when they are all there.
    Junk,
    /// Into Trash; when they are all there already, the question whether to delete them for good.
    Trash,
    /// Back to the Inbox: out of Junk or Trash, or from wherever they were filed.
    MoveToInbox,
    MarkRead(bool),
    /// Flagged while any isn't, unflagged once all are.
    ToggleFlag,
    /// Gmail's importance marker on or off, where their accounts mark importance.
    MarkImportant(bool),
    /// The Move to… menu: the mailboxes they can be moved to.
    MoveTo,
    /// The Label as… menu: the labels they can wear.
    LabelAs,
    /// The Snooze menu: the times they can be set aside until, while they are kept.
    Snooze,
    /// Their conversations muted while any isn't, while they are kept; unmuted once all are.
    Mute,
    /// When they are all in Junk or all in Trash, the question whether to delete them for good.
    DeleteForever,
}

impl Command {
    /// What the command does, as a list of shortcuts names it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Archive => "Archive",
            Self::Junk => "Move to Junk",
            Self::Trash => "Move to Trash",
            Self::MoveToInbox => "Move to Inbox",
            Self::MarkRead(true) => "Mark as Read",
            Self::MarkRead(false) => "Mark as Unread",
            Self::ToggleFlag => "Flag or Unflag",
            Self::MarkImportant(true) => "Mark as Important",
            Self::MarkImportant(false) => "Mark as Not Important",
            Self::MoveTo => "Move to…",
            Self::LabelAs => "Label as…",
            Self::Snooze => "Snooze…",
            Self::Mute => "Mute or Unmute",
            Self::DeleteForever => "Delete Forever…",
        }
    }
}

/// How far into their conversations what is done to messages goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Extent {
    /// As far as what is done goes on a conversation whole: they stand for rows of the list.
    Rows,
    /// No further than the messages: one message's own menu acts on it alone, as Gmail's ⋮ does.
    Messages,
}

impl Extent {
    /// What `messages` are marked as, together: each of these unread, flagged or important while
    /// any of its messages is.
    pub(crate) fn marked<'a, H: ReaderHost>(self, host: &'a H, messages: &[&'a Message]) -> Vec<Vec<&'a Message>> {
        match self {
            Self::Rows => whole_rows(host, messages),
            Self::Messages => messages.iter().map(|message| vec![*message]).collect(),
        }
    }

    /// Has the host carry out `intent`, this far.
    pub(crate) fn apply<H: ReaderHost>(self, host: &mut H, intent: MailIntent) {
        match self {
            Self::Rows => host.apply_to_rows(intent),
            Self::Messages => host.apply(intent),
        }
    }
}

/// The keys that run each command on the chosen messages, in the order Settings lists them:
/// Gmail's single keys, so habits carry over, and Apple Mail's chords, which work whether or not
/// single keys are on: ⌃⌘A archives and ⌃⌘I moves to the Inbox on a Mac alone ([`on_mac`]), and
/// Delete moves to Trash, ⌫ or ⌦.
pub(crate) const KEYS: [Binding<Command>; 13] = [
    Binding::new(
        "message.archive",
        Command::Archive,
        Keys::single('e').or(on_mac(&[command('a').with(ChordMod::Ctrl)])),
    ),
    Binding::new("message.junk", Command::Junk, Keys::single('!').or(&[command('j').with(ChordMod::Shift)])),
    Binding::new(
        "message.trash",
        Command::Trash,
        Keys::single('#').or(&[Chord::new(ChordKey::Backspace), Chord::new(ChordKey::Delete)]),
    ),
    Binding::new(
        "message.move-to-inbox",
        Command::MoveToInbox,
        Keys::single('i').or(on_mac(&[command('i').with(ChordMod::Ctrl)])),
    ),
    Binding::new("message.move-to", Command::MoveTo, Keys::single('v')),
    Binding::new("message.label-as", Command::LabelAs, Keys::single('l')),
    Binding::new("message.snooze", Command::Snooze, Keys::single('b')),
    Binding::new("message.mute", Command::Mute, Keys::single('m')),
    Binding::new(
        "message.mark-read",
        Command::MarkRead(true),
        Keys::single('I').or(&[command('u').with(ChordMod::Shift)]),
    ),
    Binding::new(
        "message.mark-unread",
        Command::MarkRead(false),
        Keys::single('U').or(&[command('u').with(ChordMod::Alt)]),
    ),
    Binding::new("message.flag", Command::ToggleFlag, Keys::single('s').or(&[command('l').with(ChordMod::Shift)])),
    Binding::new("message.mark-important", Command::MarkImportant(true), Keys::single('+')),
    Binding::new("message.mark-not-important", Command::MarkImportant(false), Keys::single('-')),
];

/// `key` with ⌘ on a Mac, Ctrl elsewhere.
const fn command(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary)
}

/// The line of [`KEYS`] that runs `command`: none for Delete Forever, which is asked first.
fn binding(command: Command) -> Option<&'static Binding<Command>> {
    KEYS.iter().find(|binding| binding.command == command)
}

/// The key a tooltip or a menu item names for `command`.
pub(crate) fn hint(command: Command, keyboard: Keyboard<'_>) -> Option<String> {
    keyboard.hint(binding(command)?)
}

/// The commands and their keys, as Settings lists them.
pub(crate) fn shortcuts(keymap: &Keymap) -> Vec<Shortcut> {
    KEYS.iter().map(|binding| keymap.shortcut(binding, binding.command.title(), Reads::Mail)).collect()
}

/// Every command: those with keys, and Delete Forever.
pub(crate) fn commands() -> impl Iterator<Item = Command> {
    KEYS.iter().map(|binding| binding.command).chain([Command::DeleteForever])
}

/// The keys that run `command` by `keymap`.
pub(crate) fn keys(command: Command, keymap: &Keymap) -> Keys {
    binding(command).map_or(Keys::NONE, |binding| keymap.keys(binding))
}

/// What `command` reads for `messages`, the chosen ones, in any order, whose rows show `rows` whole, as
/// the toolbar names it (Not Junk for mail all in Junk, Delete Forever… for mail all in Trash, Unflag
/// once all rows are flagged), and whether it would do anything to them.
pub(crate) fn reads(
    store: &MailStore,
    command: Command,
    messages: &[&Message],
    rows: &[Vec<&Message>],
) -> (&'static str, bool) {
    let lie = || discarded(store, messages);
    let title = match command {
        Command::Junk if lie() == Some(Discarded::Junk) => "Not Junk",
        Command::Trash if lie() == Some(Discarded::Trash) => "Delete Forever…",
        Command::ToggleFlag if !rows.is_empty() && all_flagged(rows) => "Unflag",
        Command::ToggleFlag => "Flag",
        Command::Mute if all_muted(store, messages) => "Unmute",
        Command::Mute => "Mute",
        command => command.title(),
    };
    let enabled = match command {
        Command::MarkRead(true) => rows.iter().flatten().any(|m| !m.is_read()),
        // A row reads unread while any message of it is: only one read whole can be marked.
        Command::MarkRead(false) => rows.iter().any(|row| row.iter().all(|m| m.is_read())),
        Command::MoveTo => store.can_move(messages, rows, format::now()),
        Command::LabelAs => !store.labels_for(rows).is_empty(),
        Command::Snooze => !messages.is_empty() && lie().is_none(),
        Command::Mute => muting(store, messages).is_some(),
        Command::MarkImportant(important) => {
            marks_importance(store, messages) && rows.iter().flatten().any(|m| store.importance(m) != Some(important))
        }
        Command::DeleteForever => lie().is_some(),
        _ => !messages.is_empty(),
    };
    (title, enabled)
}

/// Runs `command` on the chosen messages. False when none is chosen, or the command has nothing
/// to do with them: Delete Forever on mail that is kept, Move to… with nowhere to go.
pub fn run<H: ReaderHost>(host: &mut H, command: Command) -> bool {
    let chosen: Vec<MessageId> = chosen(host).iter().map(|m| m.id).collect();
    run_on(host, command, &chosen)
}

/// Runs `command` on `messages`, chosen or not, which stand for rows of the list: what a context menu
/// opened on them does, and a row's own buttons. It goes as far into the conversation each lies in as
/// what it does goes ([`MailStore::reach`]). False when none is in the store, or the command has
/// nothing to do with them.
pub fn run_on<H: ReaderHost>(host: &mut H, command: Command, messages: &[MessageId]) -> bool {
    run_within(host, Extent::Rows, command, messages)
}

/// Runs `command` on `messages`, as far into their conversations as `extent` says: Mute always on
/// them whole, as it is conversations that are muted. As [`run_on`] otherwise.
pub(crate) fn run_within<H: ReaderHost>(
    host: &mut H,
    extent: Extent,
    command: Command,
    messages: &[MessageId],
) -> bool {
    let extent = if command == Command::Mute { Extent::Rows } else { extent };
    let messages = newest_first(host.store(), messages.iter().copied());
    match outcome(host.store(), command, &messages, &extent.marked(host, &messages)) {
        Outcome::Apply(intent) => {
            extent.apply(host, intent);
            true
        }
        Outcome::Ask(asking) => {
            host.reader_mut().asking = Some(asking);
            true
        }
        Outcome::Nothing => false,
    }
}

/// Opens what `command` asks the person before it acts on the chosen messages (the Move to…
/// menu, the question before deleting for good) and nothing else: a command that acts at once is
/// left undone. False when it asks nothing.
pub fn ask<H: ReaderHost>(host: &mut H, command: Command) -> bool {
    let chosen = chosen(host);
    let Outcome::Ask(asking) = outcome(host.store(), command, &chosen, &whole_rows(host, &chosen)) else {
        return false;
    };
    host.reader_mut().asking = Some(asking);
    true
}

/// What running a command on messages comes to.
enum Outcome {
    Apply(MailIntent),
    Ask(Asking),
    Nothing,
}

/// `messages` are in the store, newest first; `marked` is what they are marked as ([`Extent::marked`]).
fn outcome(store: &MailStore, command: Command, messages: &[&Message], marked: &[Vec<&Message>]) -> Outcome {
    if messages.is_empty() {
        return Outcome::Nothing;
    }
    let ids = ids(messages);
    let discarded = discarded(store, messages);
    let action = match command {
        Command::Archive => Action::Archive,
        Command::Junk if discarded == Some(Discarded::Junk) => Action::MoveToInbox,
        Command::Junk => Action::MarkJunk,
        Command::DeleteForever if discarded.is_none() => return Outcome::Nothing,
        Command::Trash if discarded != Some(Discarded::Trash) => Action::Trash,
        // The question names all it deletes: as far into their conversations as that goes.
        Command::Trash | Command::DeleteForever => {
            let rows: Vec<Vec<MessageId>> = marked.iter().map(|row| self::ids(row)).collect();
            return Outcome::Ask(Asking::DeleteForever(store.reach(&Action::DeleteForever, &ids, &rows)));
        }
        Command::MoveToInbox => Action::MoveToInbox,
        Command::MarkRead(read) => Action::MarkRead(read),
        Command::ToggleFlag => Action::Flag(!all_flagged(marked)),
        Command::MarkImportant(important) if marks_importance(store, messages) => Action::MarkImportant(important),
        Command::MarkImportant(_) => return Outcome::Nothing,
        Command::MoveTo if !store.can_move(messages, marked, format::now()) => return Outcome::Nothing,
        Command::MoveTo => return Outcome::Ask(Asking::MoveTo),
        Command::LabelAs if !store.labels_for(marked).is_empty() => return Outcome::Ask(Asking::LabelAs),
        Command::LabelAs => return Outcome::Nothing,
        Command::Snooze if discarded.is_none() => return Outcome::Ask(Asking::Snooze),
        Command::Snooze => return Outcome::Nothing,
        Command::Mute if all_muted(store, messages) => Action::Mute(false),
        Command::Mute if discarded.is_none() => Action::Mute(true),
        Command::Mute => return Outcome::Nothing,
    };
    Outcome::Apply(MailIntent::new(action, ids))
}

fn ids(messages: &[&Message]) -> Vec<MessageId> {
    messages.iter().map(|message| message.id).collect()
}

/// Where `messages` lie, thrown away, when they all lie alike: all in Trash, or all in Junk.
/// `None` when any is kept, or some lie in Trash and some in Junk: they are offered the way in, as
/// kept mail is, and nothing deletes them for good together.
pub(crate) fn discarded(store: &MailStore, messages: &[&Message]) -> Option<Discarded> {
    let (first, rest) = messages.split_first()?;
    let lie = store.discarded(first)?;
    rest.iter().all(|m| store.discarded(m) == Some(lie)).then_some(lie)
}

/// Whether each of `marked` has a flag: a conversation, while any message of it does.
fn all_flagged(marked: &[Vec<&Message>]) -> bool {
    marked.iter().all(|messages| messages.iter().any(|m| m.is_flagged()))
}

/// Whether every account of `messages` marks importance.
fn marks_importance(store: &MailStore, messages: &[&Message]) -> bool {
    !messages.is_empty() && messages.iter().all(|m| store.importance(m).is_some())
}

/// The button that marks `messages` important while none is, or not important while any is, as a
/// conversation is important while any of it is. `None` where an account of theirs marks no
/// importance.
pub(crate) fn importance(store: &MailStore, messages: &[&Message]) -> Option<Filing> {
    if !marks_importance(store, messages) {
        None
    } else if messages.iter().any(|m| store.importance(m) == Some(true)) {
        Some(("important", &icons::IMPORTANT, "Mark as Not Important", Command::MarkImportant(false)))
    } else {
        Some(("important", &icons::IMPORTANT, "Mark as Important", Command::MarkImportant(true)))
    }
}

/// Whether the conversations of `messages` are all muted.
fn all_muted(store: &MailStore, messages: &[&Message]) -> bool {
    !messages.is_empty() && messages.iter().all(|m| store.is_muted(m.id))
}

/// The button that mutes the conversations of `messages` while they are kept and any isn't
/// muted, or unmutes them once all are. `None` for mail thrown away that isn't muted.
pub(crate) fn muting(store: &MailStore, messages: &[&Message]) -> Option<Filing> {
    if all_muted(store, messages) {
        Some(("mute", &icons::MUTE, "Unmute", Command::Mute))
    } else if !messages.is_empty() && discarded(store, messages).is_none() {
        Some(("mute", &icons::MUTE, "Mute", Command::Mute))
    } else {
        None
    }
}

pub(crate) fn dismiss<H: ReaderHost>(host: &mut H) {
    host.reader_mut().stop_asking();
}

/// A button of the toolbar's, or of the page for several messages: its key, icon, label and
/// command.
pub(crate) type Filing = (&'static str, &'static Icon, &'static str, Command);

/// Where mail lying as `discarded` has the person file it: kept mail in, mail thrown away back,
/// or out for good.
pub(crate) fn filing(discarded: Option<Discarded>) -> &'static [Filing] {
    match discarded {
        None => &KEPT,
        Some(Discarded::Junk) => &IN_JUNK,
        Some(Discarded::Trash) => &IN_TRASH,
    }
}

static KEPT: [Filing; 3] = [
    ("archive", &icons::ARCHIVE, "Archive", Command::Archive),
    ("junk", &icons::JUNK, "Move to Junk", Command::Junk),
    ("trash", &icons::TRASH, "Move to Trash", Command::Trash),
];

static IN_JUNK: [Filing; 3] = [
    ("inbox", &icons::INBOX, "Not Junk", Command::MoveToInbox),
    ("trash", &icons::TRASH, "Move to Trash", Command::Trash),
    ("delete", &icons::DELETE_FOREVER, "Delete Forever…", Command::DeleteForever),
];

static IN_TRASH: [Filing; 2] = [
    ("inbox", &icons::INBOX, "Move to Inbox", Command::MoveToInbox),
    ("delete", &icons::DELETE_FOREVER, "Delete Forever…", Command::DeleteForever),
];

/// How messages are `marked` ([`Extent::marked`]), as the buttons that change it: read while any is
/// unread, unread once all are read; flagged while any row, or message, of them isn't, unflagged once
/// all are.
pub(crate) fn marking(marked: &[Vec<&Message>]) -> [Filing; 2] {
    let read = if marked.iter().flatten().any(|m| !m.is_read()) {
        ("read", &icons::UNREAD, "Mark as Read", Command::MarkRead(true))
    } else {
        ("read", &icons::UNREAD, "Mark as Unread", Command::MarkRead(false))
    };
    let flag = if all_flagged(marked) {
        ("flag", &icons::FLAG_FILLED, "Unflag", Command::ToggleFlag)
    } else {
        ("flag", &icons::FLAG, "Flag", Command::ToggleFlag)
    };
    [read, flag]
}

/// The toolbar's button that runs `command`; its tooltip names the key that does too.
pub(crate) fn button<H: ReaderHost>((key, glyph, label, command): Filing, keyboard: Keyboard<'_>, k: &Kit) -> El {
    let mut button = widgets::quiet_button(glyph, label).on_press(move |host: &mut H| {
        run(host, command);
    });
    if let Some(hint) = hint(command, keyboard) {
        button = button.shortcut(hint);
    }
    button.build(k).key(format!("reader-{key}"))
}

/// A menu of the toolbar's, called `label`, with nothing in it yet: the button that opens it runs
/// `filing`'s command, as its key does.
pub(crate) fn menu<H: ReaderHost>(host: &H, filing: Filing, label: &str, open: bool, k: &Kit) -> Menu {
    Menu::new(format!("reader-{}", filing.0))
        .label(label)
        .trigger(button::<H>(filing, host.keyboard(), k))
        .open(open)
        .on_close(dismiss::<H>)
}

/// Move to…, as the toolbar has it: a button that opens the list of the mailboxes the chosen messages can
/// be moved to, with nothing in it yet.
pub(crate) fn move_menu<H: ReaderHost>(host: &H, k: &Kit) -> Menu {
    let open = matches!(host.reader().asking, Some(Asking::MoveTo));
    menu(host, ("move", &icons::FOLDER, "Move to…", Command::MoveTo), "Move to", open, k)
}

/// An item for each mailbox in `targets`, as the sidebar lists it, keyed `{prefix}-{mailbox}`:
/// picking one moves `messages` there, as far into their conversations as `extent` says.
pub(crate) fn move_items<H: ReaderHost>(
    targets: &[&Mailbox],
    messages: &[MessageId],
    extent: Extent,
    prefix: &str,
    k: &Kit,
) -> Vec<MenuItem> {
    targets
        .iter()
        .map(|target| {
            let (to, moved) = (target.id, messages.to_vec());
            MenuItem::new(target.title())
                .key(format!("{prefix}-{}", to.0))
                .lead(mailbox_lead(target, k))
                .on_select(move |host: &mut H| move_to(host, extent, &moved, to))
        })
        .collect()
}

/// A mailbox's icon, indented under its parents as the sidebar indents it.
fn mailbox_lead(mailbox: &Mailbox, k: &Kit) -> El {
    let indent = space::MD * mailbox.depth() as f32;
    row().pl(indent).child(icon(mailbox_icon(mailbox.role), 16.0).color(k.c.icon_base))
}

/// The sidebar's icon for a mailbox with `role`.
fn mailbox_icon(role: MailboxRole) -> &'static Icon {
    match role {
        MailboxRole::Inbox => &icons::INBOX,
        MailboxRole::Flagged => &icons::FLAG,
        MailboxRole::Important => &icons::IMPORTANT,
        MailboxRole::Drafts => &icons::DRAFTS,
        MailboxRole::Sent => &icons::SENT,
        MailboxRole::Archive => &icons::ARCHIVE,
        MailboxRole::AllMail => &icons::ALL_MAIL,
        MailboxRole::Junk => &icons::JUNK,
        MailboxRole::Trash => &icons::TRASH,
        MailboxRole::Custom => &icons::FOLDER,
    }
}

/// Moves `messages` to `to`, as far into their conversations as `extent` says: what `to` is for is
/// done to them, as dropping them on it in the sidebar does ([`MailStore::move_to`]).
fn move_to<H: ReaderHost>(host: &mut H, extent: Extent, messages: &[MessageId], to: MailboxId) {
    dismiss(host);
    if let Some(intent) = host.store().move_to(messages, to, host.scope()) {
        extent.apply(host, intent);
    }
}

/// What the reader lays over the window for triage: the toolbar's Move to…, Label as… or Snooze menu
/// while it is open, or the question whether to delete messages for good.
pub(crate) fn overlays<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(asking) = &host.reader().asking else { return };
    let (store, k) = (host.store(), &scheme.kit);
    let chosen = chosen(host);
    let ids: Vec<MessageId> = chosen.iter().map(|m| m.id).collect();
    let (menu, items) = match asking {
        Asking::MoveTo => {
            let targets = store.move_targets(&chosen, &whole_rows(host, &chosen), format::now());
            (move_menu(host, k), move_items::<H>(&targets, &ids, Extent::Rows, "move-to", k))
        }
        Asking::LabelAs => {
            let labels = store.labels_for(&whole_rows(host, &chosen));
            (labeling::menu(host, k), labeling::items::<H>(&labels, &ids, Extent::Rows, "label-as", k))
        }
        Asking::Snooze if !chosen.is_empty() && discarded(store, &chosen).is_none() => {
            (snoozing::menu(host, k), snoozing::items::<H>(&ids, Extent::Rows, "snooze"))
        }
        Asking::DeleteForever(messages) => {
            let messages: Vec<&Message> = messages.iter().filter_map(|id| store.message(*id)).collect();
            if !messages.is_empty() {
                delete_dialog::<H>(&messages, k, layer);
            }
            return;
        }
        _ => return,
    };
    if !items.is_empty() {
        items.into_iter().fold(menu, Menu::item).build_overlay(k, layer);
    }
}

/// Whether to delete `messages` for good.
fn delete_dialog<H: ReaderHost>(messages: &[&Message], k: &Kit, layer: &mut Vec<El>) {
    let ids: Vec<MessageId> = messages.iter().map(|m| m.id).collect();
    let (title, detail) = match messages {
        [only] => (
            "Delete this message forever?".to_owned(),
            format!("“{}” will be gone for good. This can’t be undone.", only.display_subject()),
        ),
        _ => (
            format!("Delete {} messages forever?", messages.len()),
            "They will be gone for good. This can’t be undone.".to_owned(),
        ),
    };
    Confirm {
        key: "reader-delete",
        title,
        body: Some(widgets::dialog_text(k, detail)),
        go: Answer { says: "Delete Forever", key: "reader-delete-confirm", variant: ButtonVariant::Danger },
        stay: Answer { says: "Cancel", key: "reader-delete-cancel", variant: ButtonVariant::Submit },
        stay_first: false,
    }
    .build(k, move |host: &mut H| delete_forever(host, &ids), |host: &mut H, _: &mut Tx| dismiss(host), layer);
}

fn delete_forever<H: ReaderHost>(host: &mut H, messages: &[MessageId]) {
    dismiss(host);
    host.apply(MailIntent::new(Action::DeleteForever, messages.iter().copied()));
}

#[cfg(test)]
mod tests;

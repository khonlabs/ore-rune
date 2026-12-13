//! Filing and marking the chosen messages, one or several: the toolbar's buttons and the keys
//! that do the same ([`Command`]), the Move to… menu, and the question before messages are
//! deleted for good. Each ends as one [`MailIntent`] for all of them, handed to
//! [`ReaderHost::apply`].

use ore_core::{Action, Discarded, MailIntent, MailStore, Mailbox, MailboxId, MailboxRole, Message, MessageId, Scope};
use ore_ui::keys::{Keys, Offer, Press, Shortcut, on_mac};
use ore_ui::{Scheme, icons, space, widgets};
use rune::{Chord, ChordKey, ChordMod, El, Icon, Tx, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, IconButton, IconButtonVariant, Kit, Menu, MenuItem};

use crate::{Asking, ReaderHost, chosen, labeling, newest_first, snoozing};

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

/// The keys that run each command on the chosen messages, in the order Settings lists them:
/// Gmail's single keys, so habits carry over, and Apple Mail's chords, which work whether or not
/// single keys are on: ⌃⌘A archives and ⌃⌘I moves to the Inbox on a Mac alone ([`on_mac`]), and
/// Delete moves to Trash, ⌫ or ⌦.
const KEYS: [(Command, Keys); 13] = [
    (Command::Archive, Keys::single('e').or(on_mac(&[command('a').with(ChordMod::Ctrl)]))),
    (Command::Junk, Keys::single('!').or(&[command('j').with(ChordMod::Shift)])),
    (Command::Trash, Keys::single('#').or(&[Chord::new(ChordKey::Backspace), Chord::new(ChordKey::Delete)])),
    (Command::MoveToInbox, Keys::single('i').or(on_mac(&[command('i').with(ChordMod::Ctrl)]))),
    (Command::MoveTo, Keys::single('v')),
    (Command::LabelAs, Keys::single('l')),
    (Command::Snooze, Keys::single('b')),
    (Command::Mute, Keys::single('m')),
    (Command::MarkRead(true), Keys::single('I').or(&[command('u').with(ChordMod::Shift)])),
    (Command::MarkRead(false), Keys::single('U').or(&[command('u').with(ChordMod::Alt)])),
    (Command::ToggleFlag, Keys::single('s').or(&[command('l').with(ChordMod::Shift)])),
    (Command::MarkImportant(true), Keys::single('+')),
    (Command::MarkImportant(false), Keys::single('-')),
];

/// `key` with ⌘ on a Mac, Ctrl elsewhere.
const fn command(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary)
}

/// The keys that run `command`: none for Delete Forever, which is asked first.
pub(crate) fn keys(command: Command) -> Keys {
    KEYS.iter().find(|(c, _)| *c == command).map_or(Keys::chords(&[]), |&(_, keys)| keys)
}

/// The command `press` runs.
pub(crate) fn command_for(press: Press<'_>, tx: &Tx) -> Option<Command> {
    KEYS.iter().find(|(_, keys)| keys.matches(press, tx)).map(|&(command, _)| command)
}

/// The commands and their keys, as Settings lists them.
pub(crate) fn shortcuts() -> Vec<Shortcut> {
    KEYS.iter().map(|&(command, keys)| Shortcut { does: command.title(), keys }).collect()
}

/// `command` as a menu offers it for `messages`, the chosen ones, in any order: what it reads for
/// them, as the toolbar names it (Not Junk for mail all in Junk, Delete Forever… for mail all in
/// Trash, Unflag once all are flagged), its keys, and whether it would do anything to them.
pub(crate) fn offer(store: &MailStore, command: Command, messages: &[&Message]) -> Offer<Command> {
    let lie = || discarded(store, messages);
    let title = match command {
        Command::Junk if lie() == Some(Discarded::Junk) => "Not Junk",
        Command::Trash if lie() == Some(Discarded::Trash) => "Delete Forever…",
        Command::ToggleFlag if !messages.is_empty() && all_flagged(messages) => "Unflag",
        Command::ToggleFlag => "Flag",
        Command::Mute if all_muted(store, messages) => "Unmute",
        Command::Mute => "Mute",
        command => command.title(),
    };
    let enabled = match command {
        Command::MarkRead(read) => messages.iter().any(|m| m.is_read() != read),
        Command::MoveTo => !store.move_targets(messages).is_empty(),
        Command::LabelAs => !store.labels_for(messages).is_empty(),
        Command::Snooze => !messages.is_empty() && lie().is_none(),
        Command::Mute => muting(store, messages).is_some(),
        Command::MarkImportant(important) => {
            marks_importance(store, messages) && messages.iter().any(|m| store.importance(m) != Some(important))
        }
        Command::DeleteForever => lie().is_some(),
        _ => !messages.is_empty(),
    };
    Offer { command, title, keys: keys(command), enabled }
}

/// Runs `command` on the chosen messages. False when none is chosen, or the command has nothing
/// to do with them: Delete Forever on mail that is kept, Move to… with nowhere to go.
pub fn run<H: ReaderHost>(host: &mut H, command: Command, tx: &mut Tx) -> bool {
    let chosen: Vec<MessageId> = chosen(host).iter().map(|m| m.id).collect();
    run_on(host, command, &chosen, tx)
}

/// Runs `command` on `messages`, chosen or not: what a context menu opened on them does, and a
/// row's own buttons in the list. False
/// when none is in the store, or the command has nothing to do with them.
pub fn run_on<H: ReaderHost>(host: &mut H, command: Command, messages: &[MessageId], tx: &mut Tx) -> bool {
    let messages = reach(host, command, messages);
    let store = host.store();
    match outcome(store, command, &newest_first(store, messages)) {
        Outcome::Apply(intent) => {
            host.apply(intent, tx);
            true
        }
        Outcome::Ask(asking) => {
            host.reader_mut().asking = Some(asking);
            true
        }
        Outcome::Nothing => false,
    }
}

/// The messages `command` on `messages` goes on, as Gmail's go on a conversation whole: a mark
/// (read, important) and Trash on the whole conversation each lies in, where its row does
/// ([`ReaderHost::marked_together`]), so a conversation thrown away takes the person's replies
/// with it and leaves no row in Sent, though not a draft of an answer still being written; taking
/// it out of the Inbox (archive, snooze, mute) on `messages` and on whatever of that conversation
/// is in an Inbox, so a conversation chosen in Sent or under a label leaves the Inbox too; anything
/// else on `messages` alone.
fn reach<H: ReaderHost>(host: &H, command: Command, messages: &[MessageId]) -> Vec<MessageId> {
    let store = host.store();
    match command {
        Command::MarkRead(_) | Command::MarkImportant(_) => host.marked_together(messages),
        Command::Trash => together(host, messages, |message| !store.lies_in(message, MailboxRole::Drafts)),
        Command::Archive | Command::Snooze | Command::Mute => {
            together(host, messages, |message| store.lies_in(message, MailboxRole::Inbox))
        }
        _ => messages.to_vec(),
    }
}

/// `messages`, and those of the whole conversation each lies in, where its row does, that `with`
/// takes, each once.
fn together<H: ReaderHost>(host: &H, messages: &[MessageId], with: impl Fn(&Message) -> bool) -> Vec<MessageId> {
    let store = host.store();
    let mut reach = messages.to_vec();
    for id in host.marked_together(messages) {
        if !reach.contains(&id) && store.message(id).is_some_and(&with) {
            reach.push(id);
        }
    }
    reach
}

/// Opens what `command` asks the person before it acts on the chosen messages (the Move to…
/// menu, the question before deleting for good) and nothing else: a command that acts at once is
/// left undone. False when it asks nothing.
pub fn ask<H: ReaderHost>(host: &mut H, command: Command) -> bool {
    let Outcome::Ask(asking) = outcome(host.store(), command, &chosen(host)) else { return false };
    host.reader_mut().asking = Some(asking);
    true
}

/// What running a command on messages comes to.
enum Outcome {
    Apply(MailIntent),
    Ask(Asking),
    Nothing,
}

/// `messages` are in the store, newest first.
fn outcome(store: &MailStore, command: Command, messages: &[&Message]) -> Outcome {
    if messages.is_empty() {
        return Outcome::Nothing;
    }
    let ids: Vec<MessageId> = messages.iter().map(|m| m.id).collect();
    let discarded = discarded(store, messages);
    let action = match command {
        Command::Archive => Action::Archive,
        Command::Junk if discarded == Some(Discarded::Junk) => Action::MoveToInbox,
        Command::Junk => Action::MarkJunk,
        Command::Trash | Command::DeleteForever if discarded == Some(Discarded::Trash) => {
            return Outcome::Ask(Asking::DeleteForever(ids));
        }
        Command::DeleteForever if discarded.is_some() => return Outcome::Ask(Asking::DeleteForever(ids)),
        Command::DeleteForever => return Outcome::Nothing,
        Command::Trash => Action::Trash,
        Command::MoveToInbox => Action::MoveToInbox,
        Command::MarkRead(read) => Action::MarkRead(read),
        Command::ToggleFlag => Action::Flag(!all_flagged(messages)),
        Command::MarkImportant(important) if marks_importance(store, messages) => Action::MarkImportant(important),
        Command::MarkImportant(_) => return Outcome::Nothing,
        Command::MoveTo if !store.move_targets(messages).is_empty() => return Outcome::Ask(Asking::MoveTo(ids)),
        Command::MoveTo => return Outcome::Nothing,
        Command::LabelAs if !store.labels_for(messages).is_empty() => return Outcome::Ask(Asking::LabelAs(ids)),
        Command::LabelAs => return Outcome::Nothing,
        Command::Snooze if discarded.is_none() => return Outcome::Ask(Asking::Snooze(ids)),
        Command::Snooze => return Outcome::Nothing,
        Command::Mute if all_muted(store, messages) => Action::Mute(false),
        Command::Mute if discarded.is_none() => Action::Mute(true),
        Command::Mute => return Outcome::Nothing,
    };
    Outcome::Apply(MailIntent::new(action, ids))
}

/// Where `messages` lie, thrown away, when they all lie alike: all in Trash, or all in Junk.
/// `None` when any is kept, or some lie in Trash and some in Junk: they are offered the way in, as
/// kept mail is, and nothing deletes them for good together.
pub(crate) fn discarded(store: &MailStore, messages: &[&Message]) -> Option<Discarded> {
    let (first, rest) = messages.split_first()?;
    let lie = store.discarded(first)?;
    rest.iter().all(|m| store.discarded(m) == Some(lie)).then_some(lie)
}

fn all_flagged(messages: &[&Message]) -> bool {
    messages.iter().all(|m| m.is_flagged())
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

fn any_unread(messages: &[&Message]) -> bool {
    messages.iter().any(|m| !m.is_read())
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

/// How the chosen messages are marked, as the buttons that change it: read while any is unread,
/// unread once all are read, of what marking them reads `marked_together` (their whole
/// conversations, while the list is by conversation); flagged while any of `messages` isn't,
/// unflagged once all are.
pub(crate) fn marking(messages: &[&Message], marked_together: &[&Message]) -> [Filing; 2] {
    let read = if any_unread(marked_together) {
        ("read", &icons::UNREAD, "Mark as Read", Command::MarkRead(true))
    } else {
        ("read", &icons::UNREAD, "Mark as Unread", Command::MarkRead(false))
    };
    let flag = if all_flagged(messages) {
        ("flag", &icons::FLAG_FILLED, "Unflag", Command::ToggleFlag)
    } else {
        ("flag", &icons::FLAG, "Flag", Command::ToggleFlag)
    };
    [read, flag]
}

/// The toolbar's buttons for where `chosen` can go, the Move to… menu and the Label as… one. Mail thrown away
/// offers the way back and the way out for good rather than the way in.
pub(crate) fn filing_buttons<H: ReaderHost>(host: &H, chosen: &[&Message], k: &Kit) -> El {
    let mut filed = row().gap(space::XS).center_y();
    for &filing in filing(discarded(host.store(), chosen)) {
        filed = filed.child(button::<H>(filing, host.single_keys(), k));
    }
    if let Some(menu) = move_menu(host, chosen, k) {
        filed = filed.child(menu.build_trigger(k));
    }
    match labeling::menu(host, chosen, k) {
        Some(menu) => filed.child(menu.build_trigger(k)),
        None => filed,
    }
}

/// The toolbar's buttons for how `chosen` are marked, and the Snooze menu while they are kept.
pub(crate) fn marking_buttons<H: ReaderHost>(host: &H, chosen: &[&Message], k: &Kit) -> El {
    let mut marked = row().gap(space::XS).center_y();
    for filing in marking(chosen, &crate::marked_together(host, chosen)) {
        marked = marked.child(button::<H>(filing, host.single_keys(), k));
    }
    match snoozing::menu(host, chosen, k) {
        Some(menu) => marked.child(menu.build_trigger(k)),
        None => marked,
    }
}

/// The button that runs `command`; its tooltip names the key that does too.
fn button<H: ReaderHost>((key, glyph, label, command): Filing, single_keys: bool, k: &Kit) -> El {
    let mut button = IconButton::new(glyph).variant(IconButtonVariant::GhostMuted).label(label).help(label).on_press(
        move |host: &mut H, tx: &mut Tx| {
            run(host, command, tx);
        },
    );
    if let Some(hint) = keys(command).hint(single_keys) {
        button = button.shortcut(hint);
    }
    button.build(k).key(format!("reader-{key}"))
}

/// Move to…: a button that opens the list of the mailboxes the chosen messages can be moved to,
/// as the sidebar lists them. `None` when they can go nowhere together.
fn move_menu<H: ReaderHost>(host: &H, chosen: &[&Message], k: &Kit) -> Option<Menu> {
    let targets = host.store().move_targets(chosen);
    if targets.is_empty() {
        return None;
    }
    let ids: Vec<MessageId> = chosen.iter().map(|m| m.id).collect();
    let open = matches!(&host.reader().asking, Some(Asking::MoveTo(asked)) if *asked == ids);
    let asked = ids.clone();
    let mut trigger = IconButton::new(&icons::FOLDER)
        .variant(IconButtonVariant::GhostMuted)
        .label("Move to…")
        .help("Move to…")
        .on_press(move |host: &mut H| host.reader_mut().asking = Some(Asking::MoveTo(asked.clone())));
    if let Some(hint) = keys(Command::MoveTo).hint(host.single_keys()) {
        trigger = trigger.shortcut(hint);
    }
    let menu = Menu::new("reader-move")
        .label("Move to")
        .trigger(trigger.build(k).key("reader-move"))
        .open(open)
        .on_close(dismiss::<H>);
    Some(move_items::<H>(&targets, &ids, "move-to", k).into_iter().fold(menu, Menu::item))
}

/// An item for each mailbox in `targets`, as the sidebar lists it, keyed `{prefix}-{mailbox}`:
/// picking one moves `messages` there.
pub(crate) fn move_items<H: ReaderHost>(
    targets: &[&Mailbox],
    messages: &[MessageId],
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
                .on_select_tx(move |host: &mut H, tx: &mut Tx| move_to(host, &moved, to, tx))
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

/// Moves `messages` to `to`. Where mail has labels, the open mailbox's comes off them as they
/// leave that mailbox for the other.
fn move_to<H: ReaderHost>(host: &mut H, messages: &[MessageId], to: MailboxId, tx: &mut Tx) {
    dismiss(host);
    let store = host.store();
    let from = match host.scope() {
        Scope::Mailbox(open)
            if messages.iter().any(|id| store.message(*id).is_some_and(|m| m.mailboxes.contains(&open))) =>
        {
            Some(open)
        }
        _ => None,
    };
    host.apply(MailIntent::new(Action::Move { to, from }, messages.iter().copied()), tx);
}

/// What the reader lays over the window for triage: the Move to…, Label as… and Snooze menus
/// while they are open, and the question whether to delete messages for good.
pub(crate) fn overlays<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    let chosen = chosen(host);
    if let Some(menu) = move_menu(host, &chosen, k) {
        menu.build_overlay(k, layer);
    }
    if let Some(menu) = labeling::menu(host, &chosen, k) {
        menu.build_overlay(k, layer);
    }
    if let Some(menu) = snoozing::menu(host, &chosen, k) {
        menu.build_overlay(k, layer);
    }
    if let Some(Asking::DeleteForever(messages)) = &host.reader().asking {
        let store = host.store();
        let messages: Vec<&Message> = messages.iter().filter_map(|id| store.message(*id)).collect();
        if !messages.is_empty() {
            delete_dialog::<H>(&messages, k, layer);
        }
    }
}

/// Whether to delete `messages` for good. Keeping them is the default: Cancel is the emphasised
/// button, where a dialog's default goes, and Return presses it. Only a deliberate press of
/// Delete Forever deletes.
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
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new("Delete Forever")
                .variant(ButtonVariant::Danger)
                .on_press(move |host: &mut H, tx: &mut Tx| delete_forever(host, &ids, tx))
                .build(k)
                .key("reader-delete-confirm"),
        )
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Submit)
                .on_press(dismiss::<H>)
                .build(k)
                .key("reader-delete-cancel")
                .default_button()
                .autofocus(),
        );
    Dialog::new("reader-delete", title)
        .child(widgets::dialog_body(k, el().w_full().child(text(detail).font(k.ty.ui).color(k.c.text_base).wrap())))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(dismiss::<H>)
        .build(k, layer);
}

fn delete_forever<H: ReaderHost>(host: &mut H, messages: &[MessageId], tx: &mut Tx) {
    dismiss(host);
    host.apply(MailIntent::new(Action::DeleteForever, messages.iter().copied()), tx);
}

#[cfg(test)]
mod tests;

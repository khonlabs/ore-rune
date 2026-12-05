//! Filing and marking the open message: the toolbar's buttons and the single keys that do the
//! same ([`Command`], [`command_for`]), the Move to… menu, and the question before a message is
//! deleted for good. Each ends as a [`MailIntent`] handed to [`ReaderHost::apply`].

use ore_core::{Action, Discarded, MailIntent, Mailbox, MailboxId, MailboxRole, Message, MessageId, Scope};
use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, Icon, Tx, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, IconButton, IconButtonVariant, Kit, Menu, MenuItem};

use crate::{Asking, ReaderHost, selected};

/// What the person can do with the open message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Archive,
    /// Into Junk; out of it, back to the Inbox, when it is there.
    Junk,
    /// Into Trash; already there, the question whether to delete it for good.
    Trash,
    /// Back to the Inbox: out of Junk or Trash, or from wherever it was filed.
    MoveToInbox,
    MarkRead(bool),
    /// Flagged when it isn't, unflagged when it is.
    ToggleFlag,
    /// The Move to… menu: the mailboxes it can be moved to.
    MoveTo,
    /// In Junk or Trash, the question whether to delete it for good.
    DeleteForever,
}

/// The single keys that run a command while nothing takes typing: Gmail's, so habits carry
/// over. ⌫ moves to Trash as well; the window reads that key itself.
const KEYS: [(char, Command); 8] = [
    ('e', Command::Archive),
    ('!', Command::Junk),
    ('#', Command::Trash),
    ('i', Command::MoveToInbox),
    ('I', Command::MarkRead(true)),
    ('U', Command::MarkRead(false)),
    ('s', Command::ToggleFlag),
    ('v', Command::MoveTo),
];

/// The command `key`, typed on its own, runs.
pub fn command_for(key: char) -> Option<Command> {
    KEYS.iter().find(|(k, _)| *k == key).map(|&(_, command)| command)
}

/// How a button's tooltip names the key that does what it does: "E", "⇧I", "!".
fn key_hint(command: Command) -> Option<String> {
    if command == Command::Trash {
        return Some("⌫".to_owned());
    }
    let (key, _) = KEYS.iter().find(|(_, c)| *c == command)?;
    Some(if key.is_uppercase() { format!("⇧{key}") } else { key.to_uppercase().collect() })
}

/// Runs `command` on the open message. False when no message is open, or the command has
/// nothing to do with it: Delete Forever on mail that is kept, Move to… with nowhere to go.
pub fn run<H: ReaderHost>(host: &mut H, command: Command, tx: &mut Tx) -> bool {
    match outcome(host, command) {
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

/// Opens what `command` asks the person before it acts on the open message (the Move to… menu,
/// the question before deleting for good) and nothing else: a command that acts at once is left
/// undone. False when it asks nothing.
pub fn ask<H: ReaderHost>(host: &mut H, command: Command) -> bool {
    let Outcome::Ask(asking) = outcome(host, command) else { return false };
    host.reader_mut().asking = Some(asking);
    true
}

/// What running a command on the open message comes to.
enum Outcome {
    Apply(MailIntent),
    Ask(Asking),
    Nothing,
}

fn outcome<H: ReaderHost>(host: &H, command: Command) -> Outcome {
    let Some(message) = selected(host) else { return Outcome::Nothing };
    let (id, discarded) = (message.id, host.store().discarded(message));
    let action = match command {
        Command::Archive => Action::Archive,
        Command::Junk if discarded == Some(Discarded::Junk) => Action::MoveToInbox,
        Command::Junk => Action::MarkJunk,
        Command::Trash | Command::DeleteForever if discarded == Some(Discarded::Trash) => {
            return Outcome::Ask(Asking::DeleteForever(id));
        }
        Command::DeleteForever if discarded.is_some() => return Outcome::Ask(Asking::DeleteForever(id)),
        Command::DeleteForever => return Outcome::Nothing,
        Command::Trash => Action::Trash,
        Command::MoveToInbox => Action::MoveToInbox,
        Command::MarkRead(read) => Action::MarkRead(read),
        Command::ToggleFlag => Action::Flag(!message.is_flagged()),
        Command::MoveTo if host.store().move_targets(message).next().is_some() => {
            return Outcome::Ask(Asking::MoveTo(id));
        }
        Command::MoveTo => return Outcome::Nothing,
    };
    Outcome::Apply(MailIntent::one(action, id))
}

fn dismiss<H: ReaderHost>(host: &mut H) {
    host.reader_mut().stop_asking();
}

/// The toolbar's buttons for the open message, nothing while none is: where it can go, then how
/// it is marked. Mail thrown away offers the way back and the way out for good rather than the
/// way in.
pub(crate) fn actions<H: ReaderHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Some(m) = selected(host) else { return row() };
    let filing: &[(&str, &'static Icon, &str, Command)] = match host.store().discarded(m) {
        None => &[
            ("archive", &icons::ARCHIVE, "Archive", Command::Archive),
            ("junk", &icons::JUNK, "Move to Junk", Command::Junk),
            ("trash", &icons::TRASH, "Move to Trash", Command::Trash),
        ],
        Some(Discarded::Junk) => &[
            ("inbox", &icons::INBOX, "Not Junk", Command::MoveToInbox),
            ("trash", &icons::TRASH, "Move to Trash", Command::Trash),
            ("delete", &icons::DELETE_FOREVER, "Delete Forever…", Command::DeleteForever),
        ],
        Some(Discarded::Trash) => &[
            ("inbox", &icons::INBOX, "Move to Inbox", Command::MoveToInbox),
            ("delete", &icons::DELETE_FOREVER, "Delete Forever…", Command::DeleteForever),
        ],
    };
    let mut filed = row().gap(space::XS).center_y();
    for &(key, glyph, label, command) in filing {
        filed = filed.child(button::<H>(k, key, glyph, label, command));
    }
    if let Some(menu) = move_menu(host, k) {
        filed = filed.child(menu.build_trigger(k));
    }

    let (read, flagged) = (m.is_read(), m.is_flagged());
    let marked = row()
        .gap(space::XS)
        .center_y()
        .child(button::<H>(
            k,
            "read",
            &icons::UNREAD,
            if read { "Mark as Unread" } else { "Mark as Read" },
            Command::MarkRead(!read),
        ))
        .child(button::<H>(
            k,
            "flag",
            if flagged { &icons::FLAG_FILLED } else { &icons::FLAG },
            if flagged { "Unflag" } else { "Flag" },
            Command::ToggleFlag,
        ));
    row().key("reader-actions").gap(space::MD).center_y().child(filed).child(marked)
}

fn button<H: ReaderHost>(k: &Kit, key: &str, glyph: &'static Icon, label: &str, command: Command) -> El {
    let mut button =
        IconButton::new(glyph).variant(IconButtonVariant::GhostMuted).label(label).help(label).on_press_tx(
            move |host: &mut H, tx: &mut Tx| {
                run(host, command, tx);
            },
        );
    if let Some(hint) = key_hint(command) {
        button = button.shortcut(hint);
    }
    button.build(k).key(format!("reader-{key}"))
}

/// Move to…: a button that opens the list of the mailboxes the open message can be moved to,
/// as the sidebar lists them. `None` when it can go nowhere.
fn move_menu<H: ReaderHost>(host: &H, k: &Kit) -> Option<Menu> {
    let message = selected(host)?;
    let store = host.store();
    let targets: Vec<&Mailbox> = store.move_targets(message).collect();
    if targets.is_empty() {
        return None;
    }
    let id = message.id;
    let open = host.reader().asking == Some(Asking::MoveTo(id));
    let mut trigger = IconButton::new(&icons::FOLDER)
        .variant(IconButtonVariant::GhostMuted)
        .label("Move to…")
        .help("Move to…")
        .on_press(move |host: &mut H| host.reader_mut().asking = Some(Asking::MoveTo(id)));
    if let Some(hint) = key_hint(Command::MoveTo) {
        trigger = trigger.shortcut(hint);
    }
    let mut menu = Menu::new("reader-move")
        .label("Move to")
        .trigger(trigger.build(k).key("reader-move"))
        .open(open)
        .on_close(dismiss::<H>);
    for target in targets {
        let to = target.id;
        let item = MenuItem::new(target.title())
            .key(format!("move-to-{}", to.0))
            .lead(mailbox_lead(target, k))
            .on_select_tx(move |host: &mut H, tx: &mut Tx| move_to(host, id, to, tx));
        menu = menu.item(item);
    }
    Some(menu)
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

/// Moves `message` to `to`. Where mail has labels, the open mailbox's comes off it as it leaves
/// that mailbox for the other.
fn move_to<H: ReaderHost>(host: &mut H, message: MessageId, to: MailboxId, tx: &mut Tx) {
    dismiss(host);
    let from = match host.scope() {
        Scope::Mailbox(open) if host.store().message(message).is_some_and(|m| m.mailboxes.contains(&open)) => {
            Some(open)
        }
        _ => None,
    };
    host.apply(MailIntent::one(Action::Move { to, from }, message), tx);
}

/// What the reader lays over the window for triage: the Move to… menu while it is open, and the
/// question whether to delete a message for good.
pub(crate) fn overlays<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    if let Some(menu) = move_menu(host, k) {
        menu.build_overlay(k, layer);
    }
    if let Some(Asking::DeleteForever(message)) = host.reader().asking
        && let Some(message) = host.store().message(message)
    {
        delete_dialog::<H>(message, k, layer);
    }
}

/// Whether to delete `message` for good. Keeping it is the default: Cancel is the emphasised
/// button, where a dialog's default goes, and Return presses it. Only a deliberate press of
/// Delete Forever deletes.
fn delete_dialog<H: ReaderHost>(message: &Message, k: &Kit, layer: &mut Vec<El>) {
    let id = message.id;
    let detail = format!("“{}” will be gone for good. This can’t be undone.", message.display_subject());
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new("Delete Forever")
                .variant(ButtonVariant::Danger)
                .on_press_tx(move |host: &mut H, tx: &mut Tx| delete_forever(host, id, tx))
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
    Dialog::new("reader-delete", "Delete this message forever?")
        .child(widgets::dialog_body(k, el().w_full().child(text(detail).font(k.ty.ui).color(k.c.text_base).wrap())))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(dismiss::<H>)
        .build(k, layer);
}

fn delete_forever<H: ReaderHost>(host: &mut H, message: MessageId, tx: &mut Tx) {
    dismiss(host);
    host.apply(MailIntent::one(Action::DeleteForever, message), tx);
}

#[cfg(test)]
mod tests;

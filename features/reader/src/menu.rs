//! The context menu of messages in the list: a row's, or every chosen row's when the person
//! presses one of them ([`Selection::menu_targets`]). It files, moves, labels and marks them as
//! the toolbar does, but acts on the messages it was opened on: opening it on a row that isn't chosen
//! chooses nothing, so the message open in the reader stays open, unread mail stays unread. On
//! one message it starts with the ways to answer it, or to go on with it when it is a draft. One
//! conversation opens in a tab of its own from there.
//!
//! A message has the same menu where it is read ([`open_on_message`]): on its bubble in a chat, on
//! its page as its sender laid it out, and on a picture it carries, where the menu starts with
//! opening and saving that. So has each message shown in full in a thread, under its More button
//! (⋮), as in Gmail ([`more_button`]). Both file and mark that message alone, where a row's menu
//! and the toolbar's go on its conversation whole ([`Extent`]). Both have Summarize Message and
//! Translate under the ways to answer it, while the person has an assistant; and end with Copy,
//! where it is read: what the message says itself, as plain text; then Print and Download Message,
//! its source as an `.eml` file; then Filter Messages Like This and Block its sender
//! ([`blocking`]). While the person has an assistant, Add to Assistant has its chat beside the
//! mail read the messages too. Forward as Attachment starts a message carrying the messages as
//! files.
//!
//! Mail in an Inbox moves to another of its tabs from Move to Tab, while the person keeps tabs
//! ([`sorting`]).
//!
//! The toolbar's More (⋯) is a menu on the chosen messages too ([`on_toolbar`]); what it holds is
//! the toolbar's ([`crate::toolbar`]).
//!
//! [`Selection::menu_targets`]: ore_core::Selection::menu_targets

use ore_ai::Offer;
use ore_core::document::{ColorScheme, ImageSource, Window, fresh, plain};
use ore_core::{Message, MessageId};
use ore_ui::keys::Keyboard;
use ore_ui::{Scheme, format, icons, widgets};
use rune::{El, PointerPress, Tx, el};
use rune_kit::{ControlSize, Kit, Menu, MenuEntry, MenuItem};

use crate::chosen::{newest_first, stood_for};
use crate::triage::{self, Command, Extent, Filing};
use crate::{Asking, ReaderHost, answer, blocking, files, labeling, snoozing, sorting, summary, toolbar, translation};

/// The menu, open where the person pressed, on the messages it acts on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MessagesMenu {
    messages: Vec<MessageId>,
    /// Where it opened; none under a message's More button.
    at: Option<PointerPress>,
    /// Which of its submenus is open, if one is.
    submenu: Option<Submenu>,
    /// What it was opened on.
    on: Opened,
    /// The part of the message that is the picture it was opened on, if it was on one.
    picture: Option<String>,
}

/// A submenu of the menu's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Submenu {
    MoveTo,
    LabelAs,
    MoveToTab,
    Snooze,
}

/// What a menu was opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opened {
    /// Rows of the list.
    Rows,
    /// A message where it is read, its bubble, its page or a picture in it: the menu ends with
    /// Copy.
    Message,
    /// A message's More button, in a thread.
    More,
    /// The toolbar's More button, on the chosen messages.
    Toolbar,
}

impl Opened {
    /// How far into their conversations what the menu does goes.
    fn extent(self) -> Extent {
        match self {
            Self::Rows | Self::Toolbar => Extent::Rows,
            Self::Message | Self::More => Extent::Messages,
        }
    }
}

impl MessagesMenu {
    /// The messages it acts on.
    pub(crate) fn messages(&self) -> &[MessageId] {
        &self.messages
    }

    /// The messages whose rows the list outlines while the menu is open: none for the toolbar's,
    /// which is on the chosen rows, outlined as chosen already.
    pub(crate) fn outlined(&self) -> &[MessageId] {
        match self.on {
            Opened::Toolbar => &[],
            Opened::Rows | Opened::Message | Opened::More => &self.messages,
        }
    }

    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        self.messages.iter_mut().for_each(|message| *message = now(*message));
    }
}

/// The toolbar's More menu, open on `messages`, the chosen ones.
pub(crate) fn on_toolbar(messages: Vec<MessageId>) -> Asking {
    Asking::Menu(MessagesMenu { messages, at: None, submenu: None, on: Opened::Toolbar, picture: None })
}

/// Whether the toolbar's More menu is open.
pub(crate) fn toolbar_open<H: ReaderHost>(host: &H) -> bool {
    matches!(&host.reader().asking, Some(Asking::Menu(menu)) if menu.on == Opened::Toolbar)
}

/// Opens the context menu of the list's row `row` where the person pressed it, `at`: on what every
/// chosen row stands for when `row` is one of them, else on what `row` alone does.
pub fn open_menu<H: ReaderHost>(host: &mut H, row: MessageId, at: PointerPress) {
    let messages = stood_for(host, host.selection().menu_targets(row));
    let menu = MessagesMenu { messages, at: Some(at), submenu: None, on: Opened::Rows, picture: None };
    host.reader_mut().asking = Some(Asking::Menu(menu));
}

/// Opens the context menu of `message` where it is read, where the person pressed it, `at`: on its
/// bubble or its page, or on `picture`, one its page shows. One it carries is opened and saved
/// from there.
pub fn open_on_message<H: ReaderHost>(
    host: &mut H,
    message: MessageId,
    picture: Option<&ImageSource>,
    at: PointerPress,
) {
    let carried = host.store().message(message).zip(picture).and_then(|(message, picture)| message.pictured(picture));
    let picture = carried.map(|part| part.part.clone());
    let menu = MessagesMenu { messages: vec![message], at: Some(at), submenu: None, on: Opened::Message, picture };
    host.reader_mut().asking = Some(Asking::Menu(menu));
}

/// The open menu, over the window; nothing once its messages are gone from the store.
pub(crate) fn overlay<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(Asking::Menu(open)) = &host.reader().asking else { return };
    let messages = newest_first(host.store(), open.messages.iter().copied());
    if messages.is_empty() {
        return;
    }
    let k = &scheme.kit;
    let base = match (open.on, open.at) {
        (Opened::Toolbar, _) => return toolbar::more_overlay(host, &messages, open.submenu, k, layer),
        (Opened::More, _) => more_menu::<H>(messages[0].id, true, k),
        (_, at) => rune_kit::context_menu("reader-menu", el(), at),
    };
    menu::<H>(host, open, &messages, base, k).build_overlay(k, layer);
}

/// Message `message`'s More button (⋮), which opens its menu under it, as Gmail's does.
pub(crate) fn more_button<H: ReaderHost>(host: &H, message: MessageId, k: &Kit) -> El {
    let open = matches!(
        &host.reader().asking,
        Some(Asking::Menu(menu)) if menu.on == Opened::More && menu.messages == [message]
    );
    more_menu::<H>(message, open, k).build_trigger(k)
}

/// The menu under message `message`'s More button, `open` or not, without its items.
fn more_menu<H: ReaderHost>(message: MessageId, open: bool, k: &Kit) -> Menu {
    let trigger = widgets::quiet_button(&icons::ELLIPSIS, "More").control_size(ControlSize::Small).on_press(
        move |host: &mut H| {
            let menu =
                MessagesMenu { messages: vec![message], at: None, submenu: None, on: Opened::More, picture: None };
            host.reader_mut().asking = Some(Asking::Menu(menu));
        },
    );
    Menu::new(format!("reader-message-{}-more-menu", message.0))
        .trigger(trigger.build(k).key(format!("reader-message-{}-more", message.0)))
        .open(open)
}

/// For a picture, opening and saving it; for one message, or one conversation in the list, how to
/// write from it, and for any, forwarding them as files; for a conversation in the list, the tab of its own it opens in, where
/// the window works in tabs; then where `messages` go, as the toolbar files them, and the other
/// mailboxes they can be moved to; then how they are marked.
/// `base` is the menu without its items.
fn menu<H: ReaderHost>(host: &H, open: &MessagesMenu, messages: &[&Message], base: Menu, k: &Kit) -> Menu {
    let store = host.store();
    let ids: Vec<MessageId> = messages.iter().map(|m| m.id).collect();
    let label = match ids.len() {
        1 => "Message".to_owned(),
        n => format!("{n} Messages"),
    };
    let mut menu = base.label(label).on_close(triage::dismiss::<H>);
    if let (Some(part), [only]) = (&open.picture, ids.as_slice())
        && store.attachment(*only, part).is_ok()
    {
        menu = picture_items::<H>(*only, part).into_iter().fold(menu, Menu::item).separator();
    }
    let one_conversation = messages.iter().all(|message| message.thread == messages[0].thread);
    let written_from = match (open.on, ids.as_slice()) {
        (Opened::Rows, [newest, others @ ..]) if others.is_empty() || (one_conversation && host.conversations()) => {
            answer::standing_for(host, *newest).map(|message| message.id)
        }
        (Opened::Message | Opened::More, [only]) => Some(*only),
        _ => None,
    };
    if let Some(message) = written_from {
        menu = answer::menu_items::<H>(host, message, triage::dismiss::<H>).fold(menu, Menu::item);
    }
    menu = menu.item(forward_as_attachment::<H>(&ids)).separator();
    // What a message's own buttons did before its More took them: high up, where they are found.
    if let (Opened::Message | Opened::More, [only]) = (open.on, ids.as_slice()) {
        let summarize = summary::menu_item::<H>(host, *only, triage::dismiss::<H>);
        let translate = translation::menu_item::<H>(host, *only, triage::dismiss::<H>);
        if summarize.is_some() || translate.is_some() {
            menu = summarize.into_iter().chain(translate).fold(menu, Menu::item).separator();
        }
    }
    if open.on == Opened::Rows && one_conversation && host.has_tabs() {
        menu = menu.item(open_in_tab::<H>(messages[0].id)).separator();
    }
    let keyboard = host.keyboard();
    let extent = open.on.extent();
    for &filing in triage::filing(triage::discarded(store, messages)) {
        menu = menu.item(item::<H>(filing, &ids, extent, keyboard));
    }
    let marked = extent.marked(host, messages);
    let targets = store.move_targets(messages, &marked, format::now());
    if !targets.is_empty() {
        let entries =
            triage::move_items::<H>(&targets, &ids, extent, "menu-move-to", k).into_iter().map(MenuEntry::item);
        let move_to = MenuItem::new("Move to").key("reader-menu-move").icon(&icons::FOLDER);
        menu = menu.item(submenu::<H>(move_to, Submenu::MoveTo, entries.collect(), open.submenu));
    }
    let labels = store.labels_for(&marked);
    if !labels.is_empty() {
        let entries = labeling::items::<H>(&labels, &ids, extent, "menu-label-as", k).into_iter().map(MenuEntry::item);
        let label_as = MenuItem::new("Label as").key("reader-menu-label").icon(&icons::LABEL);
        menu = menu.item(submenu::<H>(label_as, Submenu::LabelAs, entries.collect(), open.submenu));
    }
    let tabs = sorting::items::<H>(host, messages, "menu-move-to-tab");
    if !tabs.is_empty() {
        let move_to_tab = MenuItem::new("Move to Tab").key("reader-menu-move-to-tab").icon(&icons::INBOX);
        let entries = tabs.into_iter().map(MenuEntry::item).collect();
        menu = menu.item(submenu::<H>(move_to_tab, Submenu::MoveToTab, entries, open.submenu));
    }
    if triage::discarded(store, messages).is_none() {
        let entries = snoozing::items::<H>(&ids, extent, "menu-snooze").into_iter().map(MenuEntry::item);
        let snooze = MenuItem::new("Snooze").key("reader-menu-snooze").icon(&icons::CLOCK);
        menu = menu.item(submenu::<H>(snooze, Submenu::Snooze, entries.collect(), open.submenu));
    }
    if let Some(mute) = triage::muting(store, messages) {
        menu = menu.item(item::<H>(mute, &ids, extent, keyboard));
    }
    menu = menu.separator();
    for filing in triage::marking(&marked) {
        menu = menu.item(item::<H>(filing, &ids, extent, keyboard));
    }
    if let Some(importance) = triage::importance(store, &marked.concat()) {
        menu = menu.item(item::<H>(importance, &ids, extent, keyboard));
    }
    if host.assistant().offer() != Offer::Off {
        menu = menu.separator().item(add_to_assistant::<H>(&ids));
    }
    if let (Opened::Message | Opened::More, [only]) = (open.on, ids.as_slice()) {
        menu = menu.separator();
        if open.on == Opened::Message {
            menu = menu.item(copy::<H>(*only, ore_page::color_scheme(k)));
        }
        menu = menu.item(print::<H>(*only)).item(download::<H>(*only));
        if let Some(message) = messages.first() {
            let items = blocking::menu_items::<H>(host, message);
            if !items.is_empty() {
                menu = items.into_iter().fold(menu.separator(), Menu::item);
            }
        }
    }
    menu
}

/// The items that open and save `part` of `message`, a picture its page shows, as the menu of a
/// file does.
fn picture_items<H: ReaderHost>(message: MessageId, part: &str) -> [MenuItem; 2] {
    let (open, save) = (part.to_owned(), part.to_owned());
    [
        MenuItem::new("Open Picture").key("reader-menu-open-picture").icon(&icons::OPEN_OUTSIDE).on_select_tx(
            move |host: &mut H, tx: &mut Tx| {
                triage::dismiss(host);
                files::open(host, message, &open, tx);
            },
        ),
        MenuItem::new("Save Picture…").key("reader-menu-save-picture").icon(&icons::SAVE).on_select_tx(
            move |host: &mut H, tx: &mut Tx| {
                triage::dismiss(host);
                host.save_file(message, &save, tx);
            },
        ),
    ]
}

/// The item that starts a message carrying `messages` as files, as Gmail's Forward as Attachment.
fn forward_as_attachment<H: ReaderHost>(messages: &[MessageId]) -> MenuItem {
    let messages = messages.to_vec();
    MenuItem::new("Forward as Attachment").key("reader-menu-forward-attached").icon(&icons::PAPERCLIP).on_select_tx(
        move |host: &mut H, tx: &mut Tx| {
            triage::dismiss(host);
            host.forward_as_attachment(messages.clone(), tx);
        },
    )
}

/// The item that opens the conversation of `message` in a tab of its own, the one that shows left
/// as it is.
fn open_in_tab<H: ReaderHost>(message: MessageId) -> MenuItem {
    MenuItem::new("Open in New Tab").key("reader-menu-open-in-tab").icon(&icons::ADD).on_select(move |host: &mut H| {
        triage::dismiss(host);
        host.open_in_tab(message);
    })
}

/// The item that prints `message` alone.
fn print<H: ReaderHost>(message: MessageId) -> MenuItem {
    MenuItem::new("Print").key("reader-menu-print").icon(&icons::PRINT).on_select_tx(
        move |host: &mut H, tx: &mut Tx| {
            triage::dismiss(host);
            host.print(vec![message], tx);
        },
    )
}

/// The item that saves `message`'s source, as its server keeps it, where the person chooses.
fn download<H: ReaderHost>(message: MessageId) -> MenuItem {
    MenuItem::new("Download Message").key("reader-menu-download").icon(&icons::SAVE).on_select_tx(
        move |host: &mut H, tx: &mut Tx| {
            triage::dismiss(host);
            host.download_message(message, tx);
        },
    )
}

/// The item that has the assistant's chat read `messages` too: one brings its conversation.
fn add_to_assistant<H: ReaderHost>(messages: &[MessageId]) -> MenuItem {
    let messages = messages.to_vec();
    MenuItem::new("Add to Assistant").key("reader-menu-assistant").icon(&icons::SPARKLES).on_select(
        move |host: &mut H| {
            triage::dismiss(host);
            host.add_to_assistant(&messages);
        },
    )
}

/// The item that copies what `message` says itself as plain text, as a wide `window` of that colour
/// scheme reads it: without the history it quotes or its signature, its preview while its body
/// can't be had.
fn copy<H: ReaderHost>(message: MessageId, window: ColorScheme) -> MenuItem {
    MenuItem::new("Copy").key("reader-menu-copy").icon(&icons::DUPLICATE).on_select_tx(
        move |host: &mut H, tx: &mut Tx| {
            triage::dismiss(host);
            let said = match host.reading(message).document() {
                Some(document) => plain(fresh(document.in_window(Window::wide(window))).blocks()),
                None => host.store().message(message).map(|m| m.preview.clone()).unwrap_or_default(),
            };
            tx.copy(said);
        },
    )
}

/// The item that runs `command` on `messages`, as far into their conversations as `extent` says, with
/// the key that runs it on the chosen ones.
pub(crate) fn item<H: ReaderHost>(
    (key, glyph, label, command): Filing,
    messages: &[MessageId],
    extent: Extent,
    keyboard: Keyboard<'_>,
) -> MenuItem {
    let messages = messages.to_vec();
    let item = MenuItem::new(label)
        .key(format!("reader-menu-{key}"))
        .icon(glyph)
        .danger(command == Command::DeleteForever)
        .on_select(move |host: &mut H| {
            triage::dismiss(host);
            triage::run_within(host, extent, command, &messages);
        });
    match triage::hint(command, keyboard) {
        Some(hint) => item.shortcut(hint),
        None => item,
    }
}

/// `item` as the trigger of submenu `which` of `entries`, open while `open` says it is.
pub(crate) fn submenu<H: ReaderHost>(
    item: MenuItem,
    which: Submenu,
    entries: Vec<MenuEntry>,
    open: Option<Submenu>,
) -> MenuItem {
    item.submenu(entries, open == Some(which))
        .on_submenu(move |host: &mut H, shown: bool| show_submenu(host, which, shown))
        // A press opens it too, not only resting the pointer on it or the keys.
        .on_select(move |host: &mut H| show_submenu(host, which, true))
}

/// Opens submenu `which` (`shown`), or closes it when it is the one open.
fn show_submenu<H: ReaderHost>(host: &mut H, which: Submenu, shown: bool) {
    if let Some(Asking::Menu(menu)) = &mut host.reader_mut().asking {
        if shown {
            menu.submenu = Some(which);
        } else if menu.submenu == Some(which) {
            menu.submenu = None;
        }
    }
}

#[cfg(test)]
mod tests;

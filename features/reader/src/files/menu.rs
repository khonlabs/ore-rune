//! The context menu of a message's file: what its tile does, and what is done with all of the
//! message's files at once. The menu of a file a model can be given, a PDF, a picture or text, also
//! has the assistant read it, once the person has set one up.

use ore_ai::{GivenFile, Offer};
use ore_core::{MailStore, MessageId};
use ore_ui::{Scheme, icons};
use rune::{El, PointerPress, Tx, el};
use rune_kit::{Menu, MenuItem};

use super::{dismiss, file_key, opening};
use crate::{Asking, Reader, ReaderHost};

/// The menu of what can be done with a file, open where the person pressed it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FileMenu {
    message: MessageId,
    part: String,
    at: PointerPress,
}

impl FileMenu {
    /// Whether its message still has the file it is on.
    pub(crate) fn is_held(&self, store: &MailStore) -> bool {
        store.attachment(self.message, &self.part).is_ok()
    }

    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        self.message = now(self.message);
    }
}

/// Opens the menu of `message`'s file `part` where the person pressed it, `at`.
pub(super) fn open_menu<H: ReaderHost>(host: &mut H, message: MessageId, part: &str, at: PointerPress) {
    host.reader_mut().asking = Some(Asking::FileMenu(FileMenu { message, part: part.to_owned(), at }));
}

/// `opens`, what opens `message`'s file `part`, as what its menu opens on.
pub(super) fn trigger<H: ReaderHost>(host: &H, message: MessageId, part: &str, opens: El, scheme: &Scheme) -> El {
    let at = open_on(host.reader(), message, part);
    rune_kit::context_menu(key(message, part), opens, at).build_trigger(&scheme.kit)
}

/// The open menu, over the window.
pub(super) fn overlay<H: ReaderHost>(host: &H, open: &FileMenu, scheme: &Scheme, layer: &mut Vec<El>) {
    let (message, part) = (open.message, open.part.as_str());
    let menu = rune_kit::context_menu(key(message, part), el(), Some(open.at));
    items(host, message, part, menu).build_overlay(&scheme.kit, layer);
}

/// Where `message`'s file `part` has its menu open, if it has.
fn open_on(reader: &Reader, message: MessageId, part: &str) -> Option<PointerPress> {
    match &reader.asking {
        Some(Asking::FileMenu(open)) if open.message == message && open.part == part => Some(open.at),
        _ => None,
    }
}

fn key(message: MessageId, part: &str) -> String {
    format!("{}-menu", file_key(message, part))
}

/// `menu`, on `message`'s file `part`, with what can be done with it.
fn items<H: ReaderHost>(host: &H, message: MessageId, part: &str, menu: Menu) -> Menu {
    let (open_part, save_part, ask_part) = (part.to_owned(), part.to_owned(), part.to_owned());
    let mut menu = menu
        .label("File")
        .item(MenuItem::new("Open").key("reader-file-menu-open").on_select_tx(move |host: &mut H, tx: &mut Tx| {
            dismiss(host);
            opening::open(host, message, &open_part, tx);
        }))
        .item(MenuItem::new("Save…").key("reader-file-menu-save").on_select_tx(move |host: &mut H, tx: &mut Tx| {
            dismiss(host);
            host.save_file(message, &save_part, tx);
        }))
        .on_close(dismiss::<H>);
    let store = host.store();
    if store.message(message).is_some_and(|message| message.files().nth(1).is_some()) {
        let all = MenuItem::new("Save All…").key("reader-file-menu-save-all");
        menu = menu.item(all.on_select_tx(move |host: &mut H, tx: &mut Tx| {
            dismiss(host);
            host.save_files(message, tx);
        }));
    }
    let asks = host.assistant().offer() == Offer::Ready
        && store.attachment(message, part).is_ok_and(|file| GivenFile::of(message, file).is_some());
    if asks {
        let add = MenuItem::new("Add to Assistant").key("reader-file-menu-assistant").icon(&icons::SPARKLES);
        menu = menu.separator().item(add.on_select(move |host: &mut H| {
            dismiss(host);
            host.add_file_to_assistant(message, &ask_part);
        }));
    }
    menu
}

#[cfg(test)]
mod tests;

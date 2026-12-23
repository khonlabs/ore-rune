//! What a printed page says of each message, besides its body, which the disk adds.

use ore_core::{Address, Attachment, Message, MessageId, Platform};
use ore_feature_reader as reader;
use ore_mime::printout::{Printed, Printout};
use ore_ui::format;
use rune::Tx;

use super::transfers::{Event, Failed};
use super::{App, because};

impl App {
    /// Prints `messages`, a conversation oldest first: the page that prints it opens in the
    /// person's browser, which prints it. Those not downloaded yet are first.
    pub(crate) fn print(&mut self, messages: Vec<MessageId>, tx: &mut Tx) {
        let Some(last) = messages.iter().rev().find_map(|&id| self.store.message(id)) else { return };
        let subject = last.display_subject().to_owned();
        self.step_files(Event::Print { subject, messages }, tx);
    }

    /// Those of `messages` still here, and the page that prints them, oldest first. Those in
    /// `failed` say on it why they are only their previews. Pictures on the web print where the
    /// person loads them for every message.
    pub(super) fn printout(&self, messages: Vec<MessageId>, failed: &Failed) -> (Vec<MessageId>, Box<Printout>) {
        let store = &self.store;
        let found: Vec<&Message> = messages.iter().filter_map(|&id| store.message(id)).collect();
        let people = |addresses: &[Address]| addresses.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        let printed = found.iter().map(|message| Printed {
            from: message.from.to_string(),
            date: format::long_date(message.received),
            to: people(&message.to),
            cc: people(&message.cc),
            preview: message.preview.clone(),
            missing: failed.get(&message.id).map(|why| because("This message couldn’t be downloaded", why)),
            files: message.files().map(named).collect(),
            remote_images: reader::loads_remote_images(self, message.id),
        });
        let last = found.last();
        let account = last
            .and_then(|last| store.account(last.account))
            .map(|account| Address { name: account.display_name.clone(), email: account.email.clone() }.to_string());
        let printout = Printout {
            subject: last.map(|last| last.display_subject().to_owned()).unwrap_or_default(),
            account: account.unwrap_or_default(),
            messages: printed.collect(),
        };
        (found.iter().map(|message| message.id).collect(), Box::new(printout))
    }
}

/// `file` as a page lists it: its name and size, as its chip has them.
fn named(file: &Attachment) -> String {
    format!("{}, {}", file.file_name(Platform::current()), format::file_size(file.size))
}

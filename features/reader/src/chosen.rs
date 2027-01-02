//! What is chosen, as the reader shows it and the commands act on it: the messages the chosen rows stand
//! for, newest first, and what each command reads and would do for them. The window asks at every look it
//! takes, and they may be all the mail there is, so it is worked out once per change to what is chosen,
//! to the rows the list shows or to the mail.

use std::cell::{OnceCell, RefCell};
use std::cmp::Reverse;
use std::rc::Rc;

use ore_core::{Gathering, MailStore, Message, MessageId, Selection};
use ore_ui::keys::Offer;

use crate::ReaderHost;
use crate::triage::{self, Command};

/// What is chosen, as last worked out.
#[derive(Clone, Debug, Default)]
pub(crate) struct Chosen(RefCell<Option<Rc<Standing>>>);

/// What is chosen, worked out of these: what the list has chosen, its rows, and the mail at a revision.
#[derive(Debug)]
struct Standing {
    selection: Selection,
    rows: Rc<Gathering>,
    revision: u64,
    /// What the rows chosen stand for, newest first.
    messages: Vec<MessageId>,
    /// What each command reads, and whether it would do anything, once asked.
    offers: OnceCell<Vec<(Command, (&'static str, bool))>>,
}

/// What is chosen, as it stands.
fn standing<H: ReaderHost>(host: &H) -> Rc<Standing> {
    let (store, selection, rows) = (host.store(), host.selection(), host.rows());
    let mut last = host.reader().chosen.0.borrow_mut();
    let holds = |last: &&Rc<Standing>| {
        last.revision == store.revision() && Rc::ptr_eq(&last.rows, &rows) && last.selection == *selection
    };
    if let Some(last) = last.as_ref().filter(holds) {
        return last.clone();
    }
    let messages = newest_first(store, rows.stood_for(store, selection.messages()));
    let messages = messages.into_iter().map(|message| message.id).collect();
    let (selection, revision) = (selection.clone(), store.revision());
    last.insert(Rc::new(Standing { selection, rows, revision, messages, offers: OnceCell::new() })).clone()
}

/// The messages the chosen rows stand for ([`Gathering::stood_for`]) still in the store, newest first, as
/// the list shows them.
pub(crate) fn chosen<H: ReaderHost>(host: &H) -> Vec<&Message> {
    let store = host.store();
    standing(host).messages.iter().filter_map(|id| store.message(*id)).collect()
}

/// The first of [`chosen`].
pub(crate) fn newest<H: ReaderHost>(host: &H) -> Option<&Message> {
    let newest = *standing(host).messages.first()?;
    host.store().message(newest)
}

/// `command` as a menu offers it for what is chosen: what it reads for that, its keys, and whether it
/// would do anything ([`triage::reads`]).
pub(crate) fn offer<H: ReaderHost>(host: &H, command: Command) -> Offer<Command> {
    let standing = standing(host);
    let offers = standing.offers.get_or_init(|| {
        let (store, chosen) = (host.store(), chosen(host));
        let rows = whole_rows(host, &chosen);
        triage::commands().map(|command| (command, triage::reads(store, command, &chosen, &rows))).collect()
    });
    let (title, enabled) = offers.iter().find(|(of, _)| *of == command).map_or((command.title(), false), |of| of.1);
    Offer { command, title, keys: triage::keys(command, host.keyboard().keymap), enabled }
}

/// The messages `rows` of the list stand for ([`Gathering::stood_for`]).
pub(crate) fn stood_for<H: ReaderHost>(host: &H, rows: impl IntoIterator<Item = MessageId>) -> Vec<MessageId> {
    host.rows().stood_for(host.store(), rows)
}

/// What the rows of `messages` show, each whole ([`Gathering::whole_rows`]) and newest first.
pub(crate) fn whole_rows<'a, H: ReaderHost>(host: &'a H, messages: &[&Message]) -> Vec<Vec<&'a Message>> {
    let store = host.store();
    let whole = host.rows().whole_rows(store, messages.iter().map(|message| message.id));
    whole.into_iter().map(|row| newest_first(store, row)).collect()
}

/// Those of `messages` still in `store`, newest first, as the list shows them.
pub(crate) fn newest_first(store: &MailStore, messages: impl IntoIterator<Item = MessageId>) -> Vec<&Message> {
    let mut found: Vec<&Message> = messages.into_iter().filter_map(|id| store.message(id)).collect();
    found.sort_unstable_by_key(|message| Reverse((message.received, message.id)));
    found
}

#[cfg(test)]
mod tests;

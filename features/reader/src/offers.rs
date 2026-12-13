//! What the reader does from a key or from the menu bar ([`Act`]): answer the open message, run a
//! [`Command`] on the chosen messages, open up or close the whole conversation, sum it up,
//! translate it or print it. A key finds its act in the same tables the menu bar offers ([`offers`]), so the
//! two never differ.

use ore_core::Answer;
use ore_ui::keys::{Keys, Offer, Press};
use rune::Tx;

use crate::triage::{self, Command};
use crate::{ReaderHost, answer, conversation, summary, transcript, translation};

/// What the reader does from a key or from the menu bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Answers the message open in the reader.
    Answer(Answer),
    /// Runs a command on the chosen messages.
    Run(Command),
    /// Opens up every message of the open conversation.
    ExpandAll,
    /// Closes every message of the open conversation but the open one.
    CollapseAll,
    /// Sums up the open conversation, or sends the person to finish setting the assistant up.
    Summarize,
    /// Translates the open conversation into the language the person reads in, or shows its own
    /// words again.
    Translate,
    /// Prints the open conversation (Print All).
    Print,
}

/// Filing the chosen messages, as the menu bar lists it.
const FILING: [Command; 8] = [
    Command::Archive,
    Command::Junk,
    Command::Trash,
    Command::MoveToInbox,
    Command::MoveTo,
    Command::LabelAs,
    Command::Snooze,
    Command::Mute,
];

/// Marking the chosen messages, as the menu bar lists it.
const MARKING: [Command; 5] = [
    Command::MarkRead(true),
    Command::MarkRead(false),
    Command::ToggleFlag,
    Command::MarkImportant(true),
    Command::MarkImportant(false),
];

/// The act `press` asks for, if any.
pub(crate) fn act_for(press: Press<'_>, tx: &Tx) -> Option<Act> {
    if conversation::EXPAND_ALL.matches(press, tx) {
        return Some(Act::ExpandAll);
    }
    if conversation::COLLAPSE_ALL.matches(press, tx) {
        return Some(Act::CollapseAll);
    }
    if conversation::PRINT.matches(press, tx) {
        return Some(Act::Print);
    }
    answer::answer_for(press, tx).map(Act::Answer).or_else(|| triage::command_for(press, tx).map(Act::Run))
}

/// Does `act`. False when it does nothing: no message is chosen, the open one can't be answered,
/// the conversation is already as `act` would leave it, no provider is chosen to sum it up or
/// translate it, or nothing in it needs translating.
pub fn act<H: ReaderHost>(host: &mut H, act: Act, tx: &mut Tx) -> bool {
    match act {
        Act::Answer(answer) => answer::answer(host, answer),
        Act::Run(command) => triage::run(host, command, tx),
        Act::ExpandAll => conversation::expand_all(host, true),
        Act::CollapseAll => conversation::expand_all(host, false),
        Act::Summarize => summary::ask_or_set_up(host),
        Act::Translate => translation::translate_conversation(host),
        Act::Print => transcript::print_all(host, tx),
    }
}

/// The acts the menu bar offers, with what each reads and whether it would do anything now, in
/// the menu's sections: answering the open message, filing the chosen messages, marking them, and
/// the open conversation: opening it up or closing it, summing it up, translating it and printing
/// it.
pub fn offers<H: ReaderHost>(host: &H) -> [Vec<Offer<Act>>; 4] {
    let store = host.store();
    let chosen = crate::chosen(host);
    let marked_together = crate::marked_together(host, &chosen);
    let run = |command| {
        let marks = matches!(command, Command::MarkRead(_) | Command::MarkImportant(_));
        let messages = if marks { &marked_together } else { &chosen };
        let offer = triage::offer(store, command, messages);
        Offer { command: Act::Run(offer.command), title: offer.title, keys: offer.keys, enabled: offer.enabled }
    };
    let answerable = answer::answerable(host).is_some();
    let answering = answer::KEYS
        .iter()
        .map(|&(answer, keys)| Offer {
            command: Act::Answer(answer),
            title: answer::title(answer),
            keys,
            enabled: answerable,
        })
        .collect();
    let mut conversation = [(Act::ExpandAll, true), (Act::CollapseAll, false)]
        .map(|(act, opened)| {
            let (title, keys) = conversation::fold_all(opened);
            Offer { command: act, title, keys, enabled: !conversation::turning(host, opened).is_empty() }
        })
        .to_vec();
    conversation.push(Offer {
        command: Act::Summarize,
        title: "Summarize Conversation",
        keys: Keys::chords(&[]),
        enabled: summary::offered(host),
    });
    let (title, enabled) = translation::offer(host);
    conversation.push(Offer { command: Act::Translate, title, keys: Keys::chords(&[]), enabled });
    let open = host.selection().open().filter(|&open| store.message(open).is_some());
    conversation.push(Offer {
        command: Act::Print,
        title: "Print All…",
        keys: conversation::PRINT,
        enabled: open.is_some(),
    });
    [answering, FILING.map(run).to_vec(), MARKING.map(run).to_vec(), conversation]
}

#[cfg(test)]
mod tests;

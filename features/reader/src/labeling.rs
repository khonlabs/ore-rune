//! Label as…, as Gmail has it: the labels the person made that the chosen messages can wear, each
//! checked when every one of them wears it and marked "On some" when only some do. A row's are its
//! whole conversation's, as its chips are; one message's own menu, that message's alone. Picking a
//! label puts it on all of them, or takes it off all of them once they all wear it; either is one
//! [`Action::Labels`] that ⌘Z takes back. Only mail that lives under labels has them: folders file
//! mail in one place, which Move to… does.

use ore_core::{Action, Labeled, MailIntent, Mailbox, MailboxId, Message, MessageId};
use ore_ui::{icons, space};
use rune::{El, Tx, icon, row};
use rune_kit::{IconButton, IconButtonVariant, Kit, Menu, MenuItem};

use crate::triage::{self, Command, Extent};
use crate::{Asking, ReaderHost};

/// What picking `label`, worn by `messages` as `labeled` says, does to them: on all of them, or
/// off all of them once they all wear it.
pub(crate) fn toggled(label: MailboxId, labeled: Labeled, messages: &[MessageId]) -> MailIntent {
    let action = match labeled {
        Labeled::Every => Action::Labels { add: Vec::new(), remove: vec![label] },
        Labeled::Some | Labeled::No => Action::Labels { add: vec![label], remove: Vec::new() },
    };
    MailIntent::new(action, messages.iter().copied())
}

/// Label as…: a button that opens the labels the chosen messages, whose rows show `rows` whole, can
/// wear. `None` when they can wear none together: mail that lives in folders, mail of more than one
/// account, an account with no labels of the person's.
pub(crate) fn menu<H: ReaderHost>(host: &H, chosen: &[&Message], rows: &[Vec<&Message>], k: &Kit) -> Option<Menu> {
    let labels = host.store().labels_for(rows);
    if labels.is_empty() {
        return None;
    }
    let ids: Vec<MessageId> = chosen.iter().map(|m| m.id).collect();
    let open = matches!(host.reader().asking, Some(Asking::LabelAs));
    let mut trigger = IconButton::new(&icons::LABEL)
        .variant(IconButtonVariant::GhostMuted)
        .label("Label as…")
        .help("Label as…")
        .on_press(|host: &mut H| host.reader_mut().asking = Some(Asking::LabelAs));
    if let Some(hint) = triage::keys(Command::LabelAs).hint(host.single_keys()) {
        trigger = trigger.shortcut(hint);
    }
    let menu = Menu::new("reader-label")
        .label("Label as")
        .trigger(trigger.build(k).key("reader-label"))
        .open(open)
        .on_close(triage::dismiss::<H>);
    Some(items::<H>(&labels, &ids, Extent::Rows, "label-as", k).into_iter().fold(menu, Menu::item))
}

/// An item for each of `labels`, as the sidebar lists it, keyed `{prefix}-{label}`: checked when
/// every one of `messages` wears it, and picking one puts it on them or takes it off, as far into
/// their conversations as `extent` says.
pub(crate) fn items<H: ReaderHost>(
    labels: &[(&Mailbox, Labeled)],
    messages: &[MessageId],
    extent: Extent,
    prefix: &str,
    k: &Kit,
) -> Vec<MenuItem> {
    labels
        .iter()
        .map(|&(label, labeled)| {
            let intent = toggled(label.id, labeled, messages);
            let item = MenuItem::new(label.title())
                .key(format!("{prefix}-{}", label.id.0))
                .lead(lead(label, k))
                .checked(labeled == Labeled::Every)
                .on_select_tx(move |host: &mut H, tx: &mut Tx| {
                    triage::dismiss(host);
                    extent.apply(host, intent.clone(), tx);
                });
            match labeled {
                Labeled::Some => item.description("On some"),
                Labeled::Every | Labeled::No => item,
            }
        })
        .collect()
}

/// A label's tag, indented under its parents as the sidebar indents it.
fn lead(label: &Mailbox, k: &Kit) -> El {
    let indent = space::MD * label.depth() as f32;
    row().pl(indent).child(icon(&icons::LABEL, 16.0).color(k.c.icon_base))
}

#[cfg(test)]
mod tests;

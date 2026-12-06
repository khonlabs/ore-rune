//! Older mail than the open scope's list shows, while its servers hold some: it is asked for as the
//! end of the list comes near, a batch at a time, and a footer row after the last message's shows it
//! loading, or why it couldn't be had and a button that asks again. An empty list asks at once. A
//! search's results ask for none.

use std::ops::Range;

use ore_core::ServerError;
use ore_ui::{Scheme, space, widgets};
use rune::{Align, El, col, el};
use rune_kit::{Button, ControlSize, Kit, Loader};

use crate::{MessageListHost, rows};

/// How many rows short of the end older mail is asked for, so that it comes before the person
/// reaches the end: about two screens of rows.
const AHEAD: usize = 25;

/// Whether the open scope's servers hold older mail than its list shows, and how asking for it
/// stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OlderMail {
    /// None to ask for: each server gave all it holds of the scope, or none can be asked.
    None,
    /// Some waits on a server: it is asked for as the end of the list comes near.
    Waiting,
    /// It is being read.
    Loading,
    /// It couldn't be read, for this reason: it is asked for again only when the person says.
    Failed(ServerError),
}

/// The rows `visible` of the list are on screen: notes whether they come near the end of the open
/// scope's list.
pub(crate) fn seen<H: MessageListHost>(host: &mut H, visible: &Range<usize>) {
    let near = host.message_list().search.shown().is_none() && visible.end + AHEAD >= rows(host).len();
    let scope = host.scope();
    host.message_list_mut().near_end = near.then_some(scope);
}

/// Asks for older mail while the open scope's list shows its end or comes near it, and some waits
/// on a server. True when it asked.
pub(crate) fn ask<H: MessageListHost>(host: &mut H) -> bool {
    if !near_end(host) || host.older_mail() != OlderMail::Waiting {
        return false;
    }
    host.load_older(false);
    true
}

/// Whether the open scope's list shows its end or comes near it: it is empty, or its rows on
/// screen were last seen near its end. A search's results never do.
fn near_end<H: MessageListHost>(host: &H) -> bool {
    let list = host.message_list();
    list.search.shown().is_none() && (list.near_end == Some(host.scope()) || rows(host).is_empty())
}

/// Whether the list ends in a footer row: while it shows the open scope's mail, and the scope's
/// servers hold older mail.
pub(crate) fn has_footer<H: MessageListHost>(host: &H) -> bool {
    host.message_list().search.shown().is_none() && host.older_mail() != OlderMail::None
}

/// The row after the last message's while the list has one ([`has_footer`]): a spinner while older
/// mail waits or is being read, and once it failed, why and a button that asks again.
pub(crate) fn footer<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let content = match host.older_mail() {
        OlderMail::None => return el().key(FOOTER),
        OlderMail::Waiting | OlderMail::Loading => loader(k),
        OlderMail::Failed(why) => col()
            .w_full()
            .center()
            .gap(space::SM)
            .child(
                rune::text(format!("Couldn’t load older messages. {why}"))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
                    .align(Align::Center),
            )
            .child(try_again::<H>(k)),
    };
    col().key(FOOTER).w_full().center().px(space::MD).py(space::MD).child(content)
}

/// What an empty list shows while the servers hold older mail of its scope: a spinner while it
/// waits or is being read, and once it failed, why and a button that asks again. None when they
/// hold none, and the list is simply empty.
pub(crate) fn empty<H: MessageListHost>(host: &H, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let shown = match host.older_mail() {
        OlderMail::None => return None,
        OlderMail::Waiting | OlderMail::Loading => col().w_full().h_full().center().child(loader(k)),
        OlderMail::Failed(why) => {
            widgets::empty_state_with_actions(k, "Couldn’t Load Messages", &why.to_string(), try_again::<H>(k))
        }
    };
    Some(shown.key(FOOTER))
}

/// The footer row's key, and an empty list's while older mail waits.
pub(crate) const FOOTER: &str = "message-older";

/// A spinner saying that older messages are on their way.
fn loader(k: &Kit) -> El {
    Loader::new().size(space::MD).color(k.c.icon_faint).build(k).label("Loading older messages")
}

/// The button that asks the servers again for the older mail they couldn't give.
fn try_again<H: MessageListHost>(k: &Kit) -> El {
    Button::new("Try Again")
        .control_size(ControlSize::Small)
        .on_press(|host: &mut H| host.load_older(true))
        .build(k)
        .key("message-older-again")
}

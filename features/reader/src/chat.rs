//! The open conversation as a chat: a bubble of what each message says itself, without the
//! history it quotes or its signature, under the day it was sent where the person is. The
//! person's own sit on the right, everyone else's on the left beside their sender's face; a run of
//! one sender's comes under their name once ([`ore_core::chat::rows`]). The newest is at the top,
//! or at the bottom as the person chose in Settings ([`ReaderHost::chat_order`]).
//!
//! However long the conversation, only the bubbles on screen are built, and only those near them
//! have their bodies read ([`shown`]); the day over them stays at the top as they scroll. The open
//! message's bubble is brought into view as the chat opens.
//!
//! A bubble starts brief: a long message shows its first blocks under Show More. The history it
//! quotes and its signature show where they were once the person presses the three dots standing in
//! their place. Pressing its sender's name, its chevron or Return opens it whole: who it went to,
//! and the buttons that answer it. ↑ and ↓ go from bubble to bubble.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::ops::Range;
use std::rc::Rc;

use ore_core::chat::{Row, rows as chat_rows};
use ore_core::{Message, MessageId};
use ore_ui::{Scheme, format, space};
use rune::{El, GrowthSpec, Selector, col, el, memo, row, text};

use crate::{ReaderHost, bubble, conversation, summary};

/// The key of the list of its rows.
const LIST: &str = "reader-chat";

/// How many rows beyond those on screen, either way, have their bodies read ahead: about what
/// the list builds around them.
const NEAR: usize = 12;

/// A row's height before it is measured: a bubble of a few lines.
const ESTIMATE: f32 = 12.0 * space::GRID;

/// How far the person unfolded a bubble past brief.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unfold {
    /// All it says itself, however long: Show More.
    More,
    /// All it says, and who it went to and the buttons that answer it.
    Whole,
}

/// The reader's state of the open conversation as a chat.
#[derive(Default)]
pub(crate) struct Chat {
    /// The bubbles the person unfolded; the rest are brief.
    unfolded: HashMap<MessageId, Unfold>,
    /// The messages on screen and near it, as the chat last laid out; none before it has.
    near: Vec<MessageId>,
    /// The chat's rows, kept until the conversation, the order or the zone changes.
    rows: Selector<Vec<Row>>,
}

impl Chat {
    /// Forgets the conversation: the next starts brief, nothing of it on screen yet.
    pub(crate) fn leave(&mut self) {
        self.unfolded.clear();
        self.near.clear();
    }

    /// Calls each message as `now` calls it.
    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        self.unfolded = self.unfolded.drain().map(|(message, unfold)| (now(message), unfold)).collect();
        for message in &mut self.near {
            *message = now(*message);
        }
    }

    pub(crate) fn unfold(&self, message: MessageId) -> Option<Unfold> {
        self.unfolded.get(&message).copied()
    }

    pub(crate) fn set_unfold(&mut self, message: MessageId, unfold: Option<Unfold>) {
        match unfold {
            Some(unfold) => self.unfolded.insert(message, unfold),
            None => self.unfolded.remove(&message),
        };
    }
}

impl Clone for Chat {
    /// The same bubbles unfolded and on screen; its rows are worked out again.
    fn clone(&self) -> Self {
        Self { unfolded: self.unfolded.clone(), near: self.near.clone(), rows: Selector::new() }
    }
}

impl fmt::Debug for Chat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Chat").field("unfolded", &self.unfolded).field("near", &self.near).finish_non_exhaustive()
    }
}

/// The rows of the chat of `open`'s conversation.
pub(crate) fn rows<H: ReaderHost>(host: &H, open: MessageId) -> Rc<Vec<Row>> {
    let store = host.store();
    let order = host.chat_order();
    let zone = format::zone();
    let messages = conversation::messages(host, open);
    let key = (messages.clone(), store.revision(), order, zone.iana_name().map(str::to_owned));
    host.reader().chat.rows.get_or_compute(key, || chat_rows(store, &messages, &zone, order))
}

/// The messages whose bodies the chat of `open` shows: those on screen and near it, or before the
/// chat has laid out, those around the open one.
pub(crate) fn shown<H: ReaderHost>(host: &H, open: MessageId) -> Vec<MessageId> {
    let store = host.store();
    let near = &host.reader().chat.near;
    let mut shown: Vec<MessageId> = if near.is_empty() {
        let messages: Vec<MessageId> = rows(host, open).iter().filter_map(|row| row.message()).collect();
        let at = messages.iter().position(|&message| message == open).unwrap_or(0);
        messages[at.saturating_sub(NEAR)..(at + NEAR + 1).min(messages.len())].to_vec()
    } else {
        near.iter().copied().filter(|&message| store.message(message).is_some()).collect()
    };
    if !shown.contains(&open) {
        shown.push(open);
    }
    shown
}

/// Keeps which messages are on screen and near it, from `visible`, the rows on screen. True when
/// that changed, and with it the bodies the app reads.
fn seen<H: ReaderHost>(host: &mut H, open: MessageId, visible: Range<usize>) -> bool {
    let rows = rows(host, open);
    let (start, end) = (visible.start.saturating_sub(NEAR), (visible.end + NEAR).min(rows.len()));
    let near: Vec<MessageId> =
        rows.get(start..end).unwrap_or_default().iter().filter_map(|row| row.message()).collect();
    let chat = &mut host.reader_mut().chat;
    if chat.near == near {
        return false;
    }
    chat.near = near;
    true
}

/// The chat of `open`'s conversation under its header, the open message's bubble in view, and the
/// answer being written to it under its bubbles.
pub(crate) fn view<H: ReaderHost>(host: &H, open: &Message, answering: Option<El>, scheme: &Scheme) -> El {
    let all = rows(host, open.id);
    let count = all.iter().filter(|row| row.message().is_some()).count();
    let days: Vec<usize> =
        all.iter().enumerate().filter(|(_, row)| matches!(row, Row::Day(_))).map(|(n, _)| n).collect();
    let open_id = open.id;
    let row_scheme = scheme.clone();
    let now = format::now();
    let selected = bubble::key(open_id);
    // Every row is as wide as the list: known in the frame that first lays it out.
    let width = memo::layout_with(LIST, |[_, _, width, _]| width);
    let list = col()
        .key(LIST)
        .w_full()
        .role("feed")
        .label("Messages")
        .growth(GrowthSpec::default())
        .virtual_rows(
            all.len(),
            ESTIMATE,
            move |host: &H, n| match rows(host, open_id).get(n) {
                Some(Row::Day(day)) => Cow::Owned(day_key(*day)),
                Some(Row::Bubble(bubble)) => Cow::Owned(bubble::key(bubble.message)),
                None => Cow::Borrowed("reader-chat-end"),
            },
            move |host: &H, n| match rows(host, open_id).get(n).copied() {
                Some(Row::Day(day)) => day_row(day, now, &row_scheme),
                Some(Row::Bubble(found)) => bubble::view(host, found, open_id, width, &row_scheme),
                None => el(),
            },
        )
        .virtual_sticky_headers(days)
        .virtual_selected_row(Some(selected.as_str()))
        .reveal_selected(true)
        .on_visible_rows(move |host: &mut H, visible| seen(host, open_id, visible));
    let header = conversation::header(host, open, count, scheme);
    // Level with the header: the first face stands under where the subject starts.
    let bubbles =
        col().w_full().px(conversation::HEADER_INSET).gap(space::SM).children(summary::card(host, scheme)).child(list);
    // The answer keeps a card's distance from the pane's sides, as it does under a thread.
    let said = col()
        .w_full()
        .gap(space::SM)
        .child(bubbles)
        .children(answering.map(|answer| col().w_full().px(space::SM).child(answer)));
    conversation::page(page_key(open.id), header, said)
}

/// The key of the page showing the conversation of `open` as a chat.
pub(crate) fn page_key(open: MessageId) -> String {
    format!("reader-chat-{}", open.0)
}

fn day_key(day: jiff::civil::Date) -> String {
    format!("reader-day-{day}")
}

/// The day the bubbles under it were sent, "Today", "Yesterday" or its date, in the middle of the
/// chat: it stays at the top while they scroll under it.
fn day_row(day: jiff::civil::Date, now: ore_core::Timestamp, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let label = format::day(day, now);
    row().key(day_key(day)).w_full().justify_center().py(space::XS).role("heading").label(label.clone()).child(
        el().px(space::SM)
            .py(space::XS)
            .radius(k.radius.lg)
            .fill(k.c.bg_base)
            .border(1.0, k.c.border_muted)
            .child(text(label).font(k.ty.small).color(k.c.text_muted)),
    )
}

#[cfg(test)]
mod tests;

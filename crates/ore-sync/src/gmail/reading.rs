//! Reading Gmail: what changed in the account since Ore last read it, older mail, messages read
//! again, and a message whole.
//!
//! Gmail is read as one scope, the whole account, Spam and Trash included. Gmail numbers each
//! change it keeps a history of, and the cursor holds the number of the last Ore has read
//! ([`Cursor`]). A first read takes that number before it lists anything, so whatever changes while
//! it lists is read after; it then lists the newest messages, a batch at a time, up to
//! [`FIRST_READ`]. Each read after takes the whole history since ([`Fold`]): messages that came are
//! listed, a batch at a time, messages deleted vanish, and those whose labels changed change by
//! those labels alone.
//!
//! Gmail keeps about a week of its history. Once it no longer has what Ore read up to, Ore asks how
//! every message stands instead ([`catch_up`]), and reads the history on from there: what Ore holds
//! stays, with all it keeps of its own of each message (its snooze, its place in what was read
//! back). What came meanwhile is listed a batch at a time whenever the history has nothing new
//! ([`read_gap`]), so however much it is, neither new mail nor what changes now waits for it.
//!
//! Older mail is read back a batch at a time by listing what came before all that is read so far,
//! since when the cursor also holds: the account's ([`older`]), or one label's by itself
//! ([`older_under`]), under a cursor of its own. A message is listed from what Gmail says of it without its
//! bodies ([`messages`](super::messages)), many at a time in batches. One Gmail fails to describe
//! holds up none of the others: it is asked for again with each sync, or, one there all along, by
//! the survey of the account ([`surveying`](super::surveying)).

use std::borrow::Cow;
use std::collections::HashSet;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ore_core::{ChangeSet, Header, Reading, RemoteMailboxId, RemoteRef, ServerError, SyncScope, SyncState};
use serde::Deserialize;

use super::api::{Api, cost, query, read};
use super::categories;
use super::cursor::{Cursor, Failing, Left, label_back, write_label_back};
use super::history::{BATCH, Batch, Fold, Record, history_now, history_since};
use super::labels::{self, Labels};
use super::messages::{self, LISTING, Listed};
use super::surveying::{self, Standings};
use crate::google::batch;
use crate::session::LONGEST_SOURCE;

/// How many of the account's newest messages a first read lists: a list's worth several times
/// over. Older ones are read back when asked for.
const FIRST_READ: usize = 200;
/// How many messages may wait to be described at most: more failing is Gmail failing, and not they.
const FAILING: usize = 50;
/// The longest a message's source is as Gmail gives it, in JSON as base64.
const LONGEST_RAW: u64 = LONGEST_SOURCE.div_ceil(3) * 4 + 1024;

/// What changed in the account since `state`, as one change set: see the module's description.
pub(super) fn sync(api: &Api, labels: &mut Labels, state: &SyncState) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::new(SyncScope::Account);
    let cursor = match state.progress.cursor.as_ref().map(Cursor::of) {
        None => return first_read(api, labels, state, changes),
        Some(None) => {
            // Read before in words this session doesn't write: the account is read anew, and what
            // it held forgotten.
            changes.reset = true;
            let forgotten = SyncState { let_go: state.let_go.clone(), ..SyncState::default() };
            return first_read(api, labels, &forgotten, changes);
        }
        Some(Some(cursor)) => cursor,
    };
    if !cursor.sorted {
        // Asked for before the history is, which says what Gmail sorts again from here on.
        changes.categories = categories::sorted(api, &state.known)?;
    }
    let cursor = Cursor { sorted: true, ..cursor };
    match cursor.left {
        Left::First(left) => read_on_first(api, labels, state, cursor, left, changes),
        Left::Gap(_) | Left::Nothing => read_history(api, labels, state, cursor, changes),
    }
}

/// The newest batch of the account's mail older than the oldest `state` read it back to. Under a
/// cursor this session doesn't write, nothing: the next sync reads the account anew.
pub(super) fn older(api: &Api, labels: &mut Labels, state: &SyncState) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::older(SyncScope::Account);
    let Some(cursor) = state.progress.cursor.as_ref().and_then(Cursor::of) else { return Ok(changes) };
    let Some(back) = cursor.back else {
        // Nothing has been read yet: the account had nothing to read.
        changes.reached_end = true;
        return Ok(changes);
    };
    let step = read_back(api, labels, state, Among::account(&cursor), Span { since: None, until: Some(back) }, BATCH)?;
    changes.reached_end = step.exhausted;
    changes.cursor = Some(Cursor { back: step.back.or(cursor.back), ..cursor }.write());
    changes.upserts = step.listed.headers;
    Ok(changes)
}

/// The newest batch of the mail under `label` older than the oldest `state` read it back to by itself, or
/// than what Ore holds of it: what the rest of the account holds from between isn't listed with it.
/// Where the account is read on from stays as it was.
pub(super) fn older_under(
    api: &Api,
    labels: &mut Labels,
    label: &RemoteMailboxId,
    state: &SyncState,
) -> Result<ChangeSet, ServerError> {
    let mut changes = ChangeSet::older(SyncScope::Mailbox(label.clone()));
    let span = Span { since: None, until: label_back(state.progress.cursor.as_ref()) };
    let step = read_back(api, labels, state, Among { label: Some(label), ..Among::default() }, span, BATCH)?;
    changes.reached_end = step.exhausted;
    changes.cursor = step.back.or(span.until).map(write_label_back);
    changes.upserts = step.listed.headers;
    Ok(changes)
}

/// The messages Gmail calls by `references`, read again: each it has as an upsert, each it hasn't
/// as vanished. One it fails to describe is neither, unless it fails on them all. Most are Ore's own
/// to doubt, and no one waits for them.
pub(super) fn refetch(api: &Api, labels: &mut Labels, references: &[RemoteRef]) -> Result<ChangeSet, ServerError> {
    let ids: Vec<String> = references.iter().map(|reference| reference.as_str().to_owned()).collect();
    let listed = messages::listed(&api.in_background(), labels, &ids)?;
    let mut changes = ChangeSet::new(SyncScope::Account);
    changes.upserts = listed.headers;
    changes.vanished = listed.missing.into_iter().map(RemoteRef::new).collect();
    Ok(changes)
}

/// The whole of message `reference`, as its RFC 5322 source.
pub(super) fn source(api: &Api, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
    #[derive(Deserialize)]
    struct Raw<'a> {
        // Lent by the answer, which holds a whole message: base64 has nothing JSON escapes.
        #[serde(borrow)]
        raw: Cow<'a, str>,
    }
    let path = format!("/messages/{}{}", reference, query(&[("format", "raw"), ("fields", "raw")]));
    let answer = api
        .bytes(&path, LONGEST_RAW, cost::MESSAGE)?
        .ok_or_else(|| ServerError::Refused("Gmail no longer has that message.".to_owned()))?;
    let raw: Raw<'_> = read(&answer)?;
    // Base64 for addresses, padded or not.
    URL_SAFE_NO_PAD
        .decode(raw.raw.trim_end_matches('='))
        .map_err(|_| ServerError::Garbled("Gmail sent a message Ore couldn’t read.".to_owned()))
}

/// The first read's first batch, from the history's number now.
fn first_read(api: &Api, labels: &mut Labels, state: &SyncState, changes: ChangeSet) -> Result<ChangeSet, ServerError> {
    let history = history_now(api)?;
    let cursor = Cursor { history, back: None, left: Left::First(FIRST_READ), sorted: true, failing: Vec::new() };
    read_on_first(api, labels, state, cursor, FIRST_READ, changes)
}

/// The first read's next batch of the `left` it still lists, back from where `cursor` left it.
fn read_on_first(
    api: &Api,
    labels: &mut Labels,
    state: &SyncState,
    cursor: Cursor,
    left: usize,
    mut changes: ChangeSet,
) -> Result<ChangeSet, ServerError> {
    let span = Span { since: None, until: cursor.back };
    let step = read_back(&api.in_background(), labels, state, Among::account(&cursor), span, next_step(left))?;
    let left = match left.saturating_sub(step.asked) {
        left if left > 0 && !step.exhausted => Left::First(left),
        _ => Left::Nothing,
    };
    let cursor = Cursor { back: step.back.or(cursor.back), left, ..cursor };
    changes.reached_end = step.exhausted;
    changes.reading = Reading::On { more: left != Left::Nothing };
    changes.all_since = cursor.all_since();
    changes.cursor = Some(cursor.write());
    changes.upserts = step.listed.headers;
    Ok(changes)
}

/// How many messages the first read lists next, `left` of them still to be listed. It begins with as
/// many as one request describes, since the person looks at an empty window until they are here, and
/// goes on to the end of a batch: the quota lets Ore read that many within a minute, and no batch more.
fn next_step(left: usize) -> usize {
    if left == FIRST_READ { batch::MOST } else { (left - 1) % BATCH + 1 }
}

/// The history since `cursor`, all of it, folded into one change set, which lists a batch of the
/// messages it brings. When it brings more, the cursor goes no further than what the batch lists,
/// and the next read takes all that follows again: what changed twice changes a message here to
/// where it ended up, never to what it passed through on the way. While `cursor` has a gap left to
/// list, a history with nothing in it lets a batch of that be listed instead.
fn read_history(
    api: &Api,
    labels: &mut Labels,
    state: &SyncState,
    cursor: Cursor,
    mut changes: ChangeSet,
) -> Result<ChangeSet, ServerError> {
    let records = match history_since(api, cursor.history)? {
        Some(records) => records,
        None => match history_now(api)? {
            // Nothing happened since: it is the history before that Gmail let go of.
            now if now == cursor.history => Vec::new(),
            now => return catch_up(api, labels, state, Cursor { history: now, ..cursor }, changes),
        },
    };
    if let (Left::Gap(before), true) = (cursor.left, records.is_empty()) {
        return read_gap(api, labels, state, cursor, before, changes);
    }
    let places = labels.placing(records.iter().flat_map(Record::labels))?;
    let mut fold = Fold::new(state, &cursor.failing);
    for record in &records {
        fold.take(record, places)?;
    }
    changes.changed = fold.changes(places);
    let (mut listed, cut_at) = list_on(api, labels, &mut fold, cursor.history)?;
    let mut failing: Vec<Failing> =
        cursor.failing.iter().filter(|failing| !fold.is_gone(&failing.id)).cloned().collect();
    if cut_at.is_none() {
        let ids: Vec<String> = failing.iter().map(|failing| failing.id.clone()).collect();
        let again = messages::listed_alone(api, labels, &ids)?;
        failing.retain(|failing| again.failed.iter().any(|(failed, _)| *failed == failing.id));
        again.missing.iter().for_each(|id| fold.delete(id));
        listed.headers.extend(again.headers);
    }
    let awaited = cursor.failing.iter().filter(|failing| failing.came).map(|failing| &failing.id);
    let awaited = awaited.filter(|id| !fold.is_gone(id));
    let mut came: Vec<RemoteRef> = fold.came().chain(awaited).map(|id| RemoteRef::new(id.as_str())).collect();
    for message in new_to(state, &listed) {
        if !came.contains(&message) {
            came.push(message);
        }
    }
    let failing = failing_on(failing, &listed, |id| fold.has_come(id))?;
    changes.came = Some(came);

    // What is read whole is as it is now, later than anything else that says so.
    let whole: HashSet<&RemoteRef> = listed.headers.iter().map(|header| &header.reference).collect();
    changes.changed.retain(|(message, _)| !whole.contains(message));
    changes.categories.retain(|(message, _)| !whole.contains(message));
    changes.vanished = fold.gone().collect();
    changes.upserts = listed.headers;
    changes.reading = Reading::On { more: cut_at.is_some() || cursor.left != Left::Nothing };
    // Cut where it began, it has more that came than one batch lists.
    changes.all_since = cursor.all_since().filter(|_| cut_at != Some(cursor.history));
    let history = cut_at.or(fold.last()).unwrap_or(cursor.history);
    changes.cursor = Some(Cursor { history, failing, ..cursor }.write());
    Ok(changes)
}

/// The next batch of the messages `fold` brings since the history's number `start`, and how far the
/// history is then read, when more is to be listed. Those Gmail no longer has are gone: a batch
/// with none but such makes way for the next, or the next read would find the same again. What one
/// request brings is the person's new mail; more than that is a while's worth, and leaves them room.
fn list_on(api: &Api, labels: &mut Labels, fold: &mut Fold, start: u64) -> Result<(Listed, Option<u64>), ServerError> {
    loop {
        let Batch { ids, cut_at } = fold.batch(start);
        let listed = match ids.len() {
            0..=batch::MOST => messages::listed(api, labels, &ids)?,
            _ => messages::listed(&api.in_background(), labels, &ids)?,
        };
        listed.missing.iter().for_each(|id| fold.delete(id));
        if cut_at.is_none() || listed.missing.len() < ids.len() {
            return Ok((listed, cut_at));
        }
    }
}

/// How everything Ore holds stands now, Gmail no longer keeping the history from where Ore had read
/// it up to: each message is filed, flagged and sorted as Gmail has it, and one it doesn't list,
/// gone or passed over, is to be asked for by its name. The history is read on from `cursor`, where
/// it stood before all this was asked, and what came meanwhile listed beside it ([`read_gap`]).
fn catch_up(
    api: &Api,
    labels: &mut Labels,
    state: &SyncState,
    cursor: Cursor,
    mut changes: ChangeSet,
) -> Result<ChangeSet, ServerError> {
    let Standings { by_name, .. } = surveying::standings(&api.in_background(), labels)?;
    changes.categories.clear();
    for message in state.known.iter() {
        let Some(standing) = by_name.get(message) else { continue };
        changes.placements.push((message.clone(), standing.mailboxes.clone()));
        changes.changed.push((message.clone(), labels::flagged(standing.flags)));
        changes.categories.extend(standing.category.map(|category| (message.clone(), category)));
    }
    changes.left_out = state.known.iter().filter(|message| !by_name.contains_key(*message)).cloned().collect();
    changes.came = Some(Vec::new());
    changes.reading = Reading::On { more: true };
    changes.cursor = Some(Cursor { left: Left::Gap(None), ..cursor }.write());
    Ok(changes)
}

/// The newest batch of what Ore lacks of the mail that came until `before`, and since the oldest
/// message read. The last of it goes on to the history.
fn read_gap(
    api: &Api,
    labels: &mut Labels,
    state: &SyncState,
    cursor: Cursor,
    before: Option<i64>,
    mut changes: ChangeSet,
) -> Result<ChangeSet, ServerError> {
    let span = Span { since: gap_since(&cursor, state), until: before };
    let step = read_back(&api.in_background(), labels, state, Among::account(&cursor), span, BATCH)?;
    let left = if step.exhausted { Left::Nothing } else { Left::Gap(step.back.or(before)) };
    let failing = failing_on(cursor.failing, &step.listed, |_| false)?;
    changes.came = Some(new_to(state, &step.listed).chain(step.held).collect());
    let cursor = Cursor { left, failing, ..cursor };
    changes.reading = Reading::On { more: true };
    changes.all_since = cursor.all_since();
    changes.cursor = Some(cursor.write());
    changes.upserts = step.listed.headers;
    Ok(changes)
}

/// Those of `listed` that came, by when Gmail received them, whether or not its history says so:
/// it may have lost the record of it, or left out what it was. What was deleted for good here is
/// old mail put back.
fn new_to<'a>(state: &'a SyncState, listed: &'a Listed) -> impl Iterator<Item = RemoteRef> + 'a {
    let headers = listed.headers.iter().filter(|header| !state.let_go.contains(&header.reference));
    headers.filter(|header| state.progress.is_new(header.received)).map(|header| header.reference.clone())
}

/// Since when what Ore lacks came while Gmail kept no history of it, in milliseconds since 1970: all
/// from there on was read. Read to its end, the account has nothing older that Ore was to leave
/// unread, and all it lacks came since.
fn gap_since(cursor: &Cursor, state: &SyncState) -> Option<i64> {
    cursor.back.filter(|_| !state.progress.reached_end)
}

/// The messages Gmail is to be asked for again with the next sync: those of `failing`, and those of
/// `listed` it failed to describe, whether each came as `came` says.
fn failing_on(
    mut failing: Vec<Failing>,
    listed: &Listed,
    came: impl Fn(&str) -> bool,
) -> Result<Vec<Failing>, ServerError> {
    failing.extend(listed.failed.iter().map(|(id, _)| Failing { came: came(id), id: id.clone() }));
    match listed.failed.first() {
        Some((_, why)) if failing.len() > FAILING => Err(why.clone()),
        _ => Ok(failing),
    }
}

/// A stretch of the account's mail by when it came, in milliseconds since 1970: after the second of
/// `since`, up to and with that of `until`.
#[derive(Clone, Copy)]
struct Span {
    since: Option<i64>,
    until: Option<i64>,
}

impl Span {
    /// What Gmail finds it by; none for all of it. Gmail's dates are in whole seconds: mail in the
    /// last second is found again, and what of it Ore holds passed over.
    fn query(&self) -> Option<String> {
        let second = |millis: i64| millis.div_euclid(1000) + 1;
        let since = self.since.map(|millis| format!("after:{}", second(millis)));
        let until = self.until.map(|millis| format!("before:{}", second(millis)));
        let words: Vec<String> = since.into_iter().chain(until).collect();
        (!words.is_empty()).then(|| words.join(" "))
    }
}

/// Which of the account's messages a step back in time looks among.
#[derive(Clone, Copy, Default)]
struct Among<'a> {
    /// Those under this label; all of them for none.
    label: Option<&'a RemoteMailboxId>,
    /// But these, which Gmail failed on before.
    failing: &'a [Failing],
}

impl<'a> Among<'a> {
    fn account(cursor: &'a Cursor) -> Self {
        Self { label: None, failing: &cursor.failing }
    }
}

/// What one step back in time read.
struct Step {
    listed: Listed,
    /// The messages Ore holds on the pages it went through: one that came to it beside sync came
    /// here too.
    held: Vec<RemoteRef>,
    /// How many messages Ore lacked it asked Gmail to describe.
    asked: usize,
    /// Since when all that came is read, in milliseconds since 1970; none when it read none.
    back: Option<i64>,
    /// It went through everything there was.
    exhausted: bool,
}

/// The newest `wanted` of the messages `among` picks in `span` that `state` lacks, listed in brief: a
/// person scrolling back reads far more of them than they open.
fn read_back(
    api: &Api,
    labels: &mut Labels,
    state: &SyncState,
    among: Among<'_>,
    span: Span,
    wanted: usize,
) -> Result<Step, ServerError> {
    let span = span.query();
    let chats = messages::chats(api, span.as_deref())?;
    let (mut ids, mut held): (Vec<String>, Vec<RemoteRef>) = (Vec::new(), Vec::new());
    let mut page_token: Option<String> = None;
    let exhausted = loop {
        let mut pairs = vec![("includeSpamTrash", "true"), ("maxResults", LISTING)];
        pairs.extend(among.label.map(|label| ("labelIds", label.as_str())));
        pairs.extend(span.as_deref().map(|span| ("q", span)));
        pairs.extend(page_token.as_deref().map(|token| ("pageToken", token)));
        let page = messages::list_ids(api, &pairs)?;
        let mut left_over = false;
        for id in page.messages.into_iter().map(|named| named.id).filter(|id| !chats.contains(id)) {
            let message = RemoteRef::new(id.as_str());
            if state.wants(&message) && !among.failing.iter().any(|failing| failing.id == id) {
                if ids.len() == wanted {
                    left_over = true;
                    break;
                }
                ids.push(id);
            } else if state.known.contains(&message) {
                held.push(message);
            }
        }
        if left_over || ids.len() == wanted || page.next_page_token.is_none() {
            // The last message is seen once the last page is, all of it.
            break page.next_page_token.is_none() && !left_over;
        }
        page_token = page.next_page_token;
    };
    let listed = messages::listed_in_brief(api, labels, &ids, among.label)?;
    let back = read_to(&listed.headers, exhausted);
    Ok(Step { listed, held, asked: ids.len(), back, exhausted })
}

/// Since when all that came is read once `headers` are, the next of a list, or the last of it. Gmail
/// lists the newest first, but now and then an old message among them, which says nothing of those
/// between: the middle one of them says how far the list has come, whatever a few of them say. Those
/// before it are held by the next read, and passed over.
fn read_to(headers: &[Header], is_last: bool) -> Option<i64> {
    let mut received: Vec<i64> = headers.iter().map(|header| header.received.as_millisecond()).collect();
    received.sort_unstable();
    received.get(if is_last { 0 } else { received.len() / 2 }).copied()
}

#[cfg(test)]
mod tests;

//! The invitations the reader shows above the messages that carry them
//! ([`Attachments::invitation`](ore_core::Attachments::invitation)).
//!
//! A message's invitation is read once its body is, as the files of a message read whole come with
//! its body: its calendar file from the disk, then read as an [`Invitation`] in the person's zone
//! on a worker, as a file can be as large as [`LARGEST_INVITATION`](ore_core::LARGEST_INVITATION).
//! Where it stands on their calendars ([`Invitation::standing`]) is worked out as it is read, and
//! again whenever the calendars change; one their calendars don't show, or show at another time,
//! has its account's read again, once ([`take_awaited`](Invitations::take_awaited)). What the
//! reader no longer keeps the body of is let go; when the person chooses another zone, every
//! invitation is read again in it.

use std::collections::HashMap;
use std::sync::Arc;

use jiff::tz::TimeZone;
use ore_calendar::invitation::{OnCalendar, Standing};
use ore_calendar::{CalendarStore, Invitation, Method, ical};
use ore_core::{AccountId, MessageId};
use ore_feature_reader::{self as reader, Invited};
use ore_ui::format;

use super::App;
use super::disk::Disk;
use super::wake::Wake;
use super::workers::Workers;

pub(crate) struct Invitations {
    kept: HashMap<MessageId, Kept>,
    reader: Workers<Unread, Read>,
    /// The zone they are read in: the person's.
    zone: TimeZone,
    /// The accounts whose calendars don't show an invitation read since the last look as it says.
    awaited: Vec<AccountId>,
}

/// A message the reader shows whose invitation is to be read: its calendar file `part`, which came
/// through `account`.
struct Wanted {
    message: MessageId,
    account: AccountId,
    part: String,
}

/// How far a message's invitation has come.
enum Kept {
    /// Its calendar file asked of the disk.
    Fetching(AccountId),
    /// Being read on a worker.
    Reading(AccountId),
    Shown(Box<Shown>),
    /// None to show: its file isn't on this computer, or holds no invitation Ore can read.
    Unreadable,
}

/// An invitation read, and where it stands on the calendars as of their revision `revision`.
struct Shown {
    invitation: Invitation,
    account: AccountId,
    standing: Standing,
    revision: u64,
}

/// A calendar file to read on a worker, in `zone`.
struct Unread {
    message: MessageId,
    bytes: Arc<[u8]>,
    zone: TimeZone,
}

/// What a worker read of a calendar file in `zone`: none when it holds no invitation.
struct Read {
    message: MessageId,
    zone: TimeZone,
    invitation: Option<Invitation>,
}

impl Invitations {
    /// Invitations read in `zone`, the person's, waking the window through `wake` as each is read.
    pub(crate) fn new(zone: TimeZone, wake: Wake) -> Self {
        let reader = Workers::new("ore-read-invitation", 1, wake, |unread: Unread| Read {
            invitation: read(&unread.bytes, &unread.zone),
            message: unread.message,
            zone: unread.zone,
        });
        Self { kept: HashMap::new(), reader, zone, awaited: Vec::new() }
    }

    /// The invitation `message` carries, as the reader shows it: none until it is read, or when
    /// there is none to show.
    pub(crate) fn invited(&self, message: MessageId) -> Option<Invited<'_>> {
        let Some(Kept::Shown(shown)) = self.kept.get(&message) else { return None };
        Some(Invited { invitation: &shown.invitation, standing: &shown.standing, zone: &self.zone })
    }

    /// Whether every invitation asked for has been read.
    pub(crate) fn is_settled(&self) -> bool {
        self.kept.values().all(|kept| matches!(kept, Kept::Shown(_) | Kept::Unreadable))
    }

    /// Brings the invitations up to date: reads them all again in `zone` when it is not the one
    /// they were read in, takes in those workers read, asks the disk for each of the `wanted` not
    /// asked for yet, works out again where each stands when the `calendars` changed, and lets go
    /// of those neither wanted nor `kept`. True when what the reader shows changed.
    fn refresh(
        &mut self,
        disk: &mut Disk,
        wanted: &[Wanted],
        calendars: &CalendarStore,
        zone: &TimeZone,
        kept: impl Fn(MessageId) -> bool,
    ) -> bool {
        let mut changed = false;
        if *zone != self.zone {
            self.zone = zone.clone();
            changed = !self.kept.is_empty();
            self.kept.clear();
            self.reader.drop_waiting(|_| true);
        }
        changed |= self.take_read(calendars);
        for want in wanted {
            self.kept.entry(want.message).or_insert_with(|| {
                disk.invitation(want.message, want.part.clone());
                Kept::Fetching(want.account)
            });
        }
        changed |= self.restand(calendars);
        let reader = &self.reader;
        self.kept.retain(|message, _| {
            let keep = wanted.iter().any(|want| want.message == *message) || kept(*message);
            if !keep {
                reader.drop_waiting(|unread| unread.message == *message);
            }
            keep
        });
        changed
    }

    /// `message`'s calendar file came from the disk: `None` when it isn't on this computer, or
    /// couldn't be read. It is read on a worker, or here when no worker could start. True when
    /// that changed what the reader shows.
    pub(crate) fn arrived(&mut self, message: MessageId, bytes: Option<Arc<[u8]>>, calendars: &CalendarStore) -> bool {
        let Some(&Kept::Fetching(account)) = self.kept.get(&message) else { return false };
        let Some(bytes) = bytes else {
            self.kept.insert(message, Kept::Unreadable);
            return false;
        };
        match self.reader.ask(Unread { message, bytes, zone: self.zone.clone() }) {
            Ok(()) => {
                self.kept.insert(message, Kept::Reading(account));
                false
            }
            Err(unread) => {
                let invitation = read(&unread.bytes, &unread.zone);
                self.show(message, account, invitation, calendars)
            }
        }
    }

    /// The accounts whose calendars don't show an invitation read since the last look as it says,
    /// once each: to read them again, as it may have come since.
    pub(crate) fn take_awaited(&mut self) -> Vec<AccountId> {
        std::mem::take(&mut self.awaited)
    }

    /// Takes in the invitations workers read, in the zone still the person's. True when one
    /// shows.
    fn take_read(&mut self, calendars: &CalendarStore) -> bool {
        let read: Vec<Read> = self.reader.finished().collect();
        let mut changed = false;
        for Read { message, zone, invitation } in read {
            if zone != self.zone {
                continue;
            }
            if let Some(&Kept::Reading(account)) = self.kept.get(&message) {
                changed |= self.show(message, account, invitation, calendars);
            }
        }
        changed
    }

    /// Keeps `invitation`, read from `message`'s calendar file, with where it stands on the
    /// `calendars`; its account's are awaited when it asks the person to come and they don't show
    /// it, or show it at another time. True when it shows.
    fn show(
        &mut self,
        message: MessageId,
        account: AccountId,
        invitation: Option<Invitation>,
        calendars: &CalendarStore,
    ) -> bool {
        let Some(invitation) = invitation else {
            self.kept.insert(message, Kept::Unreadable);
            return false;
        };
        let standing = invitation.standing(calendars, account, &self.zone);
        let asks = invitation.method == Method::Request && !invitation.cancelled;
        let shows_as_asked = standing.event != OnCalendar::Missing && standing.moved.is_none();
        if asks && !shows_as_asked && !self.awaited.contains(&account) {
            self.awaited.push(account);
        }
        let shown = Shown { invitation, account, standing, revision: calendars.revision() };
        self.kept.insert(message, Kept::Shown(Box::new(shown)));
        true
    }

    /// Works out again where each invitation shown stands, where the `calendars` changed since.
    /// True when one stands otherwise now.
    fn restand(&mut self, calendars: &CalendarStore) -> bool {
        let mut changed = false;
        for kept in self.kept.values_mut() {
            let Kept::Shown(shown) = kept else { continue };
            if shown.revision == calendars.revision() {
                continue;
            }
            let standing = shown.invitation.standing(calendars, shown.account, &self.zone);
            changed |= standing != shown.standing;
            shown.standing = standing;
            shown.revision = calendars.revision();
        }
        changed
    }
}

impl App {
    /// Reads the invitations of the messages the reader shows, once their bodies are read, and
    /// keeps where each stands on the calendars; has the calendars that don't show one yet read
    /// again.
    pub(super) fn refresh_invitations(&mut self) -> bool {
        let wanted: Vec<Wanted> = reader::shown(self)
            .into_iter()
            .filter(|&message| self.bodies.reading(message).document().is_some())
            .filter_map(|message| self.store.message(message))
            .filter_map(|message| {
                let file = message.attachments.invitation()?;
                Some(Wanted { message: message.id, account: message.account, part: file.part.clone() })
            })
            .collect();
        // The person's as it is now: the calendar's own waits for it to show.
        let zone = format::zone();
        let bodies = &self.bodies;
        let changed =
            self.invitations.refresh(&mut self.disk, &wanted, &self.calendars, &zone, |message| bodies.keeps(message));
        for account in self.invitations.take_awaited() {
            self.await_invitation(account);
        }
        changed
    }
}

/// The invitation in a calendar file's `bytes` ([`ical::text_of`]), its times without a zone read
/// in `zone`: none when they hold none Ore can read.
fn read(bytes: &[u8], zone: &TimeZone) -> Option<Invitation> {
    Invitation::read(&ical::text_of(bytes), zone).ok()
}

#[cfg(test)]
mod tests;

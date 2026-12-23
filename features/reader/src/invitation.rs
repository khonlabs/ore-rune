//! The invitation a message carries, above what the message says: what it tells of which event,
//! when and where that is, when their calendar has it instead once it moved, who organizes it and
//! what it clashes with on the person's calendars; then whether they're going, once their calendar
//! shows it and lets them answer.

use ore_calendar::Invitation;
use ore_calendar::describe;
use ore_calendar::event::{EventId, Response};
use ore_calendar::invitation::{Method, OnCalendar, Standing};
use ore_calendar::words::{self, ANSWERS};
use ore_core::MessageId;
use ore_ui::{Scheme, format, icons, space, widgets};
use rune::{Color, El, Icon, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Kit, SegmentedControl};

use crate::{Invited, ReaderHost};

/// The calendar beside what the card says.
const MARK: f32 = 20.0;
/// The marks beside its quieter lines.
const LINE_MARK: f32 = 14.0;
/// The most clashes named; past them the rest are counted.
const CLASHES_NAMED: usize = 3;
/// What an event without a title is called.
const UNTITLED: &str = "(No title)";

/// The card of the invitation `message` carries, as `invited` has it.
pub(crate) fn card<H: ReaderHost>(message: MessageId, invited: Invited<'_>, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Invited { invitation, standing, zone } = invited;
    let key = format!("reader-invitation-{}", message.0);
    let today = format::now().to_zoned(zone.clone()).date();
    let mut when = words::when(&invitation.time, zone, today);
    if let Some(repeats) = describe::invitation_repeats(invitation) {
        when = format!("{when} · {repeats}");
    }
    let when = text(when).key(format!("{key}-when")).font(k.ty.small).color(k.c.text_muted).wrap();
    let mut lines = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::XS)
        .child(headline(invitation, k).key(format!("{key}-headline")))
        .child(widgets::selectable(k, when));
    if let Some(moved) = &standing.moved {
        let now = format!("On your calendar: {}", words::when(moved, zone, today));
        lines = lines.child(marked(&icons::CLOCK, now, k.c.text_base, k).key(format!("{key}-moved")));
    }
    if !invitation.location.is_empty() {
        let location = invitation.location.clone();
        lines = lines.child(marked(&icons::PLACE, location, k.c.text_muted, k).key(format!("{key}-location")));
    }
    if let Some(organizer) = organized_by(invitation) {
        lines = lines.child(marked(&icons::GUESTS, organizer, k.c.text_muted, k).key(format!("{key}-organizer")));
    }
    if let Some(clashes) = clashes(invitation, standing) {
        lines = lines.child(marked(&icons::WARNING, clashes, k.c.warning.fg, k).key(format!("{key}-clashes")));
    }
    if invitation.others > 0 {
        let events = if invitation.others == 1 { "event" } else { "events" };
        let others = format!("{} more {events} in this file", invitation.others);
        lines = lines.child(marked(&icons::CALENDAR, others, k.c.text_muted, k).key(format!("{key}-others")));
    }
    let ink = if invitation.cancelled { k.c.icon_faint } else { k.c.icon_base };
    let calendar = icon(&icons::CALENDAR, MARK).color(ink).mt(beside(k.ty.ui_medium.line_height, MARK));
    let mut card = col()
        .key(key.clone())
        .w_full()
        .radius(k.radius.md)
        .clip_rounded(k.radius.md)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_muted)
        .child(row().w_full().items_start().gap(space::MD).padding(space::MD).child(calendar).child(lines));
    if let Some(footer) = going::<H>(invitation, standing, &key, k) {
        card = card.child(footer);
    }
    card
}

/// What the card says first: what the invitation tells of its event, then the event's title, struck
/// through once the organizer called it off.
fn headline(invitation: &Invitation, k: &Kit) -> El {
    let line = headline_words(invitation);
    let title = titled(&invitation.title);
    let words = widgets::selectable(k, text(line.clone()).font(k.ty.ui_medium).color(k.c.text_base).wrap_anywhere());
    if invitation.cancelled { words.strike(line.len() - title.len(), line.len(), None) } else { words }
}

/// The words of the headline: "Ploy accepted: Offsite", "Cancelled: Offsite", or the title alone
/// for an invitation to come. The title always ends it.
fn headline_words(invitation: &Invitation) -> String {
    let title = titled(&invitation.title);
    // A proposal may list the organizer, whom it goes to, among the guests.
    let guests = &invitation.attendees;
    let guest = guests.iter().find(|guest| !guest.organizer).or(guests.first());
    let guest = guest.map(|guest| (guest.display_name(), guest.response));
    let lead = match (&invitation.method, guest) {
        (Method::Reply, Some((who, Response::Accepted))) => format!("{who} accepted: "),
        (Method::Reply, Some((who, Response::Tentative))) => format!("{who} might come: "),
        (Method::Reply, Some((who, Response::Declined))) => format!("{who} declined: "),
        (Method::Counter, Some((who, _))) => format!("{who} proposes another time: "),
        (Method::DeclineCounter, _) => "New time declined: ".to_owned(),
        _ if invitation.cancelled => "Cancelled: ".to_owned(),
        _ => String::new(),
    };
    format!("{lead}{title}")
}

/// Who organizes it, for an invitation from them: a guest's answer or proposal goes to the
/// organizer, who needn't be told it's theirs.
fn organized_by(invitation: &Invitation) -> Option<String> {
    if matches!(invitation.method, Method::Reply | Method::Counter) {
        return None;
    }
    let name = invitation.organizer.as_ref()?.display_name();
    (!name.is_empty()).then(|| format!("Organized by {name}"))
}

/// The events of the person's own it overlaps, by title: "Clashes with Standup and Lunch", the
/// rest counted past the first few. None when it clashes with nothing, or for a guest's answer,
/// which tells the organizer of an event already on their calendar.
fn clashes(invitation: &Invitation, standing: &Standing) -> Option<String> {
    if invitation.method == Method::Reply || standing.clashes.is_empty() {
        return None;
    }
    let titles: Vec<&str> = standing.clashes.iter().map(|clash| titled(&clash.event.title)).collect();
    let named = if titles.len() <= CLASHES_NAMED {
        describe::list(&titles)
    } else {
        let more = format!("{} more", titles.len() - (CLASHES_NAMED - 1));
        let mut shown = titles[..CLASHES_NAMED - 1].to_vec();
        shown.push(&more);
        describe::list(&shown)
    };
    Some(format!("Clashes with {named}"))
}

/// Under an invitation to come: Yes, Maybe or No, their answer picked once they gave one, while
/// their calendar shows it and lets them answer; that it isn't on it while it doesn't, whether it
/// is still to come or the organizer has called it off since. Nothing for anything else, or for one
/// they may not answer there.
fn going<H: ReaderHost>(invitation: &Invitation, standing: &Standing, key: &str, k: &Kit) -> Option<El> {
    if invitation.method != Method::Request || invitation.cancelled {
        return None;
    }
    let content = match &standing.event {
        OnCalendar::Answerable { answer, target } => answer_choice::<H>(*answer, target, key, k),
        OnCalendar::Missing => {
            text("Not on your calendar").key(format!("{key}-missing")).font(k.ty.small).color(k.c.text_faint).grow(1.0)
        }
        OnCalendar::Held(_) => return None,
    };
    let footer = row()
        .w_full()
        .px(space::MD)
        .py(space::SM)
        .gap(space::SM)
        .center_y()
        .border_sides([0.5, 0.0, 0.0, 0.0], k.c.border_muted)
        .child(content);
    Some(footer)
}

/// "Going?" and the choice of answers, `answer` picked unless it is none yet; picking one answers
/// `target` with it.
fn answer_choice<H: ReaderHost>(answer: Response, target: &EventId, key: &str, k: &Kit) -> El {
    let picked = ANSWERS.iter().position(|&(_, each)| each == answer);
    let labels = ANSWERS.map(|(label, _)| label);
    let target = target.clone();
    let choice = SegmentedControl::new(&labels, picked)
        .label("Going?")
        .fit()
        .on_pick(move |host: &mut H, picked: usize, _: &mut Tx| {
            if let Some(&(_, response)) = ANSWERS.get(picked) {
                host.answer_invitation(target.clone(), response);
            }
        })
        .build(k)
        .key(format!("{key}-going"));
    row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(text("Going?").font(k.ty.ui_medium).color(k.c.text_base).a11y_hidden())
        .child(el().grow(1.0))
        .child(choice)
}

/// A quiet line of `words` in `ink`, a `mark` before it on its first line. An address longer than the
/// line, as a call's often is, goes on under itself.
fn marked(mark: &'static Icon, words: String, ink: Color, k: &Kit) -> El {
    let style: TextStyle = k.ty.small;
    row()
        .w_full()
        .items_start()
        .gap(space::SM)
        .child(icon(mark, LINE_MARK).color(ink).mt(beside(style.line_height, LINE_MARK)))
        .child(widgets::selectable(k, text(words).font(style).color(ink).wrap_anywhere().grow(1.0).min_w(0.0)))
}

/// `title`, or what an event without one is called.
fn titled(title: &str) -> &str {
    if title.trim().is_empty() { UNTITLED } else { title }
}

/// How far down a mark `height` tall sits to centre on a first line `line_height` tall.
fn beside(line_height: f32, height: f32) -> f32 {
    ((line_height - height) / 2.0).max(0.0)
}

#[cfg(test)]
mod tests;

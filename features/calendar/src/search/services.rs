//! Asking the calendar services for what a search finds, beside what Ore keeps: their events from
//! over a year back are found only there. Once the person asks, at the foot of the results or under
//! the word that none were found, each account's service searches the calendars shown, and what it
//! finds joins the results. The foot says which are being searched, that they were, or why one
//! couldn't be, with a button to ask again.

use ore_calendar::describe::list;
use ore_calendar::sync::Searched;
use ore_core::{AccountId, ServerError};
use ore_ui::widgets::{loader, note};
use ore_ui::{Scheme, space};
use rune::{El, col, row};
use rune_kit::{Button, ControlSize, Kit};

use crate::CalendarHost;

/// The foot's key.
pub(super) const FOOT: &str = "calendar-search-services";

/// What the foot shows of asking the services for the field's words, centred: none when there is no
/// service to ask, or the words name nothing a service's search looks for.
pub(super) fn foot<H: CalendarHost>(host: &H, scheme: &Scheme) -> Option<El> {
    let words = host.calendar_half().search.service_words();
    if words.is_empty() {
        return None;
    }
    let asked = host.services_searched(&words);
    if asked.is_empty() {
        return None;
    }
    let k = &scheme.kit;
    let names = |wanted: fn(&Searched) -> bool| -> Vec<&str> {
        asked
            .iter()
            .filter(|(_, searched)| searched.as_ref().is_some_and(wanted))
            .map(|(account, _)| title(host, *account))
            .collect()
    };
    let content = col().center().gap(space::SM);
    let searching = names(|searched| matches!(searched, Searched::Searching));
    let content = if !searching.is_empty() {
        let label = format!("Searching {}…", list(&searching));
        content.child(row().center().gap(space::SM).child(loader(k, &label)).child(note(k, label)))
    } else if asked.iter().any(|(_, searched)| matches!(searched, Some(Searched::Failed(_)))) {
        let failures = asked.iter().filter_map(|(account, searched)| match searched {
            Some(Searched::Failed(why)) => Some(failure(title(host, *account), why)),
            _ => None,
        });
        content.children(failures.map(|line| note(k, line))).child(ask::<H>(
            &words,
            "Try Again",
            "calendar-search-again",
            k,
        ))
    } else if asked.iter().all(|(_, searched)| *searched == Some(Searched::Done)) {
        content.child(note(k, format!("Searched {} for older events.", list(&names(|_| true)))))
    } else {
        content.child(ask::<H>(&words, "Search Server for Older Events", "calendar-search-older", k))
    };
    Some(content.key(FOOT))
}

/// The button that asks the services for `words`, labelled `label`.
fn ask<H: CalendarHost>(words: &[String], label: &str, key: &str, k: &Kit) -> El {
    let words = words.to_vec();
    Button::new(label)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H| host.search_services(&words))
        .build(k)
        .key(key.to_owned())
}

/// Why the calendar service of the account called `name` couldn't be searched.
fn failure(name: &str, why: &ServerError) -> String {
    match why {
        ServerError::Unavailable(_) => format!("Couldn’t reach {name} to search its older events."),
        ServerError::RateLimited(_) => format!("{name} asked Ore to slow down. Try again in a minute."),
        ServerError::SignInRefused(_) | ServerError::NoCredentials => {
            format!("Sign in to {name} again to search its older events.")
        }
        ServerError::Refused(why) => format!("{name} couldn’t be searched. {why}"),
        // A search is sent to no one: what only a message comes to is told as it stands.
        ServerError::Garbled(_) | ServerError::RecipientsRefused(_) | ServerError::RecipientsPutOff(_) => {
            format!("Couldn’t search {name}: {why}")
        }
    }
}

/// The name Ore shows for `account`.
fn title<H: CalendarHost>(host: &H, account: AccountId) -> &str {
    host.accounts().iter().find(|shown| shown.id == account).map_or("an account", |shown| shown.title())
}

#[cfg(test)]
mod tests;

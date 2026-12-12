//! Leaving a list the person asked to leave ([`ore_feature_reader`]'s Unsubscribe): the way its
//! message names. One click is a `List-Unsubscribe=One-Click` post on a worker (RFC 8058), with
//! nothing of the person's sent but what the address holds, and its answer becomes a notice. A
//! message goes from the account the list wrote to, to the list's one address alone (its `cc` and
//! `bcc` ignored), saying only that the person unsubscribes. A page opens in the browser, where
//! the person finishes it.

use std::sync::Arc;

use ore_core::{Draft, MessageId, Prefill, Unsubscribe};
use ore_net::{Http, Request};
use ore_ui::format;
use rune::Tx;

use super::notices::Notice;
use super::wake::Wake;
use super::workers::Workers;
use super::{App, stamp};

/// What the body of a one-click post says, as RFC 8058 has it.
const ONE_CLICK: &str = "List-Unsubscribe=One-Click";

/// What a message that unsubscribes says, where its `mailto:` link says nothing.
const SAYS: &str = "Unsubscribe";

/// The one-click posts under way.
pub(crate) struct Unsubscribing {
    posts: Workers<Post, Posted>,
    /// How many posts are yet to be answered.
    awaited: usize,
}

/// A one-click post to `url`, leaving `sender`'s list.
struct Post {
    sender: String,
    url: String,
}

/// What came of a post: whether the list took it.
struct Posted {
    sender: String,
    took: Result<(), String>,
}

impl Unsubscribing {
    /// Posts through `http`, waking the window through `wake` with each answer.
    pub(crate) fn new(http: Arc<dyn Http>, wake: Wake) -> Self {
        Self { posts: Workers::new("ore-unsubscribe", 2, wake, move |post| run(&*http, post)), awaited: 0 }
    }

    /// Whether every post asked has been answered.
    pub(crate) fn is_idle(&self) -> bool {
        self.awaited == 0
    }

    /// Asks the list at `url` to stop sending `sender`'s mail; the sender back when that can't start.
    fn post(&mut self, sender: String, url: String) -> Result<(), String> {
        self.posts.ask(Post { sender, url }).map_err(|post| post.sender)?;
        self.awaited += 1;
        Ok(())
    }

    /// What the posts answered since the last look.
    fn answered(&mut self) -> Vec<Posted> {
        let posted: Vec<Posted> = self.posts.finished().collect();
        self.awaited -= posted.len();
        posted
    }
}

fn run(http: &dyn Http, Post { sender, url }: Post) -> Posted {
    let request = Request::post(url).body("application/x-www-form-urlencoded", ONE_CLICK);
    let took = match http.send(&request) {
        Ok(response) if response.is_success() => Ok(()),
        Ok(response) => Err(format!("its list answered {}", response.status)),
        Err(err) => Err(err.to_string()),
    };
    Posted { sender, took }
}

impl App {
    /// Leaves the list `message` came from, the way its body names: the person said to.
    pub(crate) fn unsubscribe_from(&mut self, message: MessageId, tx: &mut Tx) {
        let Some(way) = self.bodies.unsubscribe(message).cloned() else { return };
        let Some(sender) = self.store.message(message).map(|m| m.from.display_name().to_owned()) else { return };
        match way {
            Unsubscribe::OneClick(url) => {
                if let Err(sender) = self.unsubscribing.post(sender, url) {
                    self.tell(format!("Couldn’t unsubscribe from {sender}: Ore couldn’t start asking."));
                }
            }
            Unsubscribe::Mail(link) => self.mail_to_leave(message, &sender, &link),
            Unsubscribe::Page(link) => match ore_core::document::Href::parse(&link) {
                Some(href) => self.open_link(&href, tx),
                None => self.tell(format!("Couldn’t unsubscribe from {sender}: its page’s address can’t be read.")),
            },
        }
    }

    /// Sends the message `link` asks for, which leaves `sender`'s list, from the account
    /// `message` came to: to the list's own address alone.
    fn mail_to_leave(&mut self, message: MessageId, sender: &str, link: &str) {
        let asked = ore_mime::mailto::parse(link).unwrap_or_default();
        let Some(to) = asked.to.into_iter().next() else {
            return self.tell(format!("Couldn’t unsubscribe from {sender}: its address can’t be read."));
        };
        let id = self.new_draft_id();
        let Some(m) = self.store.message(message) else { return };
        let Some(account) = self.store.account(m.account) else { return };
        let from = m.to.iter().chain(&m.cc).find(|person| account.can_send_from(&person.email));
        let prefill = Prefill { to: vec![to], from: from.map(|person| person.email.clone()), ..Prefill::default() };
        let mut draft = Draft::start(id, &prefill, account);
        draft.subject = if asked.subject.trim().is_empty() { SAYS.to_owned() } else { asked.subject };
        draft.text = if asked.body.trim().is_empty() { SAYS.to_owned() } else { asked.body };
        let now = format::now();
        match self.store.queue(draft, stamp(now), now) {
            Ok(_) => self.notices.say(Notice::Done(format!("Unsubscribed from {sender}"))),
            Err(err) => self.tell(format!("Couldn’t unsubscribe from {sender}: {err}.")),
        }
    }

    /// Says what came of the one-click posts answered since the last look. True when one was.
    pub(crate) fn poll_unsubscribing(&mut self) -> bool {
        let posted = self.unsubscribing.answered();
        for Posted { sender, took } in &posted {
            match took {
                Ok(()) => self.notices.say(Notice::Done(format!("Unsubscribed from {sender}"))),
                Err(why) => self.tell(format!("Couldn’t unsubscribe from {sender}: {why}.")),
            }
        }
        !posted.is_empty()
    }
}

#[cfg(test)]
mod tests;

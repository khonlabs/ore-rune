//! The tabs of the Inbox, as Gmail has them ([`ore_core::category`]): All first, then Primary and
//! each category the person keeps a tab for ([`MessageListHost::tabs`]). They stand over an
//! inbox's rows (All Inboxes, or an account's Inbox) while it isn't searched, and say which of its
//! mail the rows show: All, every message; a category's tab, those it holds
//! ([`MailStore::in_tab`]). The tab chosen shows its name, the others their icon, and each how
//! much of it is unread; a tab says its name when the pointer rests on it. The tab chosen holds
//! across the inboxes until another is chosen, and the list opens on All.
//!
//! Rows carried out of the list and let go on a category's tab go there, with all mail from their
//! senders from then on ([`MessageListHost::sort`]). While they are held over it, it opens to say
//! its name.
//!
//! [`MailStore::in_tab`]: ore_core::MailStore::in_tab

use std::borrow::Cow;

use ore_core::selection::Event as Choice;
use ore_core::{Carried, Category, MailboxRole, MessageId, Scope, TabCounts, Tabs};
use ore_ui::{Scheme, icons, space, surface};
use rune::{El, Icon, PayloadHover, PointerEvent, Tx, icon, row, text};
use rune_kit::headless::{TabItem, Tabs as TabList};

use crate::{MessageListHost, ask_excerpts};

/// A tab's height: shorter than the search field over it, on the 8 pt grid.
const HEIGHT: f32 = 3.5 * space::GRID;

/// One of the tabs: All, or a category's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    All,
    Of(Category),
}

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Of(category) => category.title(),
        }
    }

    /// What its key ends in.
    fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Of(category) => category.name(),
        }
    }

    fn glyph(self) -> &'static Icon {
        match self {
            Self::All => &icons::ALL_MAIL,
            Self::Of(Category::Primary) => &icons::INBOX,
            Self::Of(Category::Promotions) => &icons::PROMOTIONS,
            Self::Of(Category::Social) => &icons::SOCIAL,
            Self::Of(Category::Updates) => &icons::UPDATES,
            Self::Of(Category::Forums) => &icons::FORUMS,
        }
    }

    fn category(self) -> Option<Category> {
        match self {
            Self::All => None,
            Self::Of(category) => Some(category),
        }
    }
}

/// The key of a tab.
pub(crate) fn key(tab: Option<Category>) -> String {
    format!("message-tab-{}", tab.map_or(Tab::All, Tab::Of).id())
}

/// The tabs that stand over the rows: those the person keeps, over an inbox's rows while it isn't
/// searched. None elsewhere, or while the person keeps no tabs.
pub(crate) fn shown<H: MessageListHost>(host: &H) -> Option<Tabs> {
    let tabs = host.tabs();
    let inbox = match host.scope() {
        Scope::AllInboxes => true,
        Scope::Mailbox(id) => host.store().mailbox(id).is_some_and(|mailbox| mailbox.role == MailboxRole::Inbox),
        Scope::AllSent | Scope::AllMail | Scope::Flagged | Scope::Snoozed => false,
    };
    (!tabs.is_empty() && inbox && host.message_list().search.shown().is_none()).then_some(tabs)
}

/// The category whose tab the rows show, and the tabs it is among; none while they show All, or
/// no tabs stand over them. A tab the person no longer keeps shows All.
pub(crate) fn filter<H: MessageListHost>(host: &H) -> Option<(Category, Tabs)> {
    let tabs = shown(host)?;
    let category = host.message_list().tab.filter(|category| tabs.has(*category))?;
    Some((category, tabs))
}

/// How much of the open scope is unread under each of `tabs`, counted as the rows are: messages,
/// or conversations.
fn counts<H: MessageListHost>(host: &H, tabs: Tabs) -> TabCounts {
    let (store, scope, grouped) = (host.store(), host.scope(), host.conversations());
    let key = (scope, tabs, grouped, store.revision());
    *host.message_list().counts.get_or_compute(key, || store.unread_in_tabs(&store.messages_in(scope), tabs, grouped))
}

/// How much is unread under the tab the rows show; none while they show All.
pub(crate) fn unread<H: MessageListHost>(host: &H) -> Option<usize> {
    filter(host).map(|(category, tabs)| counts(host, tabs).of(category))
}

/// The tabs over the rows, as a strip that scrolls sideways when it is wider than the list.
pub(crate) fn view<H: MessageListHost>(host: &H, scheme: &Scheme) -> Option<El> {
    let tabs = shown(host)?;
    let chosen = filter(host).map(|(category, _)| category);
    let counts = counts(host, tabs);
    let unread_all = if host.conversations() {
        host.store().unread_conversations(host.scope())
    } else {
        host.store().unread_count(host.scope())
    };
    let held = host.message_list().held_over;
    let all: Vec<Tab> = std::iter::once(Tab::All).chain(tabs.categories().map(Tab::Of)).collect();
    let selected = all.iter().position(|tab| tab.category() == chosen).unwrap_or(0);
    let items = all.into_iter().map(|tab| {
        let unread = tab.category().map_or(unread_all, |category| counts.of(category));
        let look = Look { chosen: tab.category() == chosen, held: held.is_some() && held == tab.category(), unread };
        let name = match unread {
            0 => tab.title().to_owned(),
            unread => format!("{}, {unread} unread", tab.title()),
        };
        let trigger = trigger::<H>(tab, look, &name, scheme);
        TabItem::new(tab.id(), name).trigger(trigger)
    });
    let strip = TabList::new("message-tabs")
        .label("Inbox tabs")
        .tablist(row().key("message-tabs").gap(space::XS).center_y())
        .tabs(items)
        .selected(selected)
        .on_select(|host: &mut H, _: usize, id: &str| choose(host, Category::named(id)))
        .build_tablist();
    Some(row().key("message-tabs-bar").w_full().px(space::SM + space::XS).pb(space::SM).scroll_x().child(strip))
}

/// How a tab shows.
#[derive(Clone, Copy)]
struct Look {
    chosen: bool,
    /// Rows carried out of the list are held over it.
    held: bool,
    unread: usize,
}

/// A tab as it shows: its icon, its name while it is chosen or rows are held over it, and how
/// much of it is unread. A category's takes rows let go on it.
fn trigger<H: MessageListHost>(tab: Tab, look: Look, name: &str, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let (ink, glyph_ink) = match (look.held, look.chosen) {
        (true, _) => (c.text_accent, c.icon_accent),
        (false, true) => (c.text_base, c.icon_base),
        (false, false) => (c.text_muted, c.icon_muted),
    };
    let mut el = row()
        .key(key(tab.category()))
        .h(HEIGHT)
        .px(space::SM)
        .gap(space::XS)
        .center_y()
        .radius(k.radius.sm)
        .continuous_corners()
        .child(icon(tab.glyph(), 16.0).color(glyph_ink));
    if look.chosen || look.held {
        el = el.child(text(tab.title()).font(k.ty.ui_medium).color(ink));
    } else {
        el = el.help(name.to_owned());
    }
    if look.unread > 0 {
        el = el.child(text(look.unread.to_string()).font(k.ty.small).color(if look.held { ink } else { c.text_muted }));
    }
    el = if look.held {
        el.fill(k.alpha(c.bg_accent, 0.12)).border(1.0, c.border_focus)
    } else if look.chosen {
        // Lifted off the page as a chosen row is.
        el.fill(c.layer_02).border(1.0, surface::hairline(k))
    } else {
        k.interactive(el)
    };
    match tab.category() {
        Some(category) => takes::<H>(el, category),
        None => el,
    }
}

/// `tab`, of `category`, taking rows let go on it.
fn takes<H: MessageListHost>(tab: El, category: Category) -> El {
    tab.on_payload_hover(move |host: &mut H, hover: &PayloadHover, _: &mut Tx| {
        let held = &mut host.message_list_mut().held_over;
        if hover.over() {
            *held = Some(category);
        } else if *held == Some(category) {
            *held = None;
        }
    })
    .on_payload_drop_as(move |host: &mut H, carried: &Carried, _: PointerEvent, _: &mut Tx| {
        host.message_list_mut().held_over = None;
        host.sort(&carried.0, category);
    })
}

/// Shows the rows of `tab`'s tab, All for none, and keeps what is chosen to them.
pub fn choose<H: MessageListHost>(host: &mut H, tab: Option<Category>) {
    if host.message_list().tab == tab {
        return;
    }
    host.message_list_mut().tab = tab;
    host.choose(Choice::Relisted);
    ask_excerpts(host);
}

/// Shows the tab `message` is under, when the open scope lists it but the tab shown doesn't: for
/// a message opened from elsewhere (a notification, a link to it), so its row shows. One listed
/// only by its conversation is under every tab that has some of it.
pub fn reveal<H: MessageListHost>(host: &mut H, message: MessageId) {
    let Some((shown_tab, tabs)) = filter(host) else { return };
    let store = host.store();
    let listed = crate::listed_for(host, message);
    let mut under = listed.iter().filter_map(|&listed| store.message(listed)).map(|listed| store.tab_of(listed, tabs));
    let Some(newest) = under.next() else { return };
    if newest != shown_tab && !under.any(|tab| tab == shown_tab) {
        choose(host, Some(newest));
    }
}

/// What the rows' scroll is known by: the open scope's, and its tab's when it shows one.
pub(crate) fn scroll_key(scope: Cow<'static, str>, tab: Option<Category>) -> String {
    match tab {
        None => format!("message-scroll-{scope}"),
        Some(category) => format!("message-scroll-{scope}-{}", category.name()),
    }
}

#[cfg(test)]
mod tests;

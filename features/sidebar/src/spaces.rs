//! The tiles at the head of the sidebar: every account's mail together, each account's alone, and
//! the calendar. Choosing one turns the whole sidebar to it, as a browser's spaces do, and goes
//! to its inbox: what is kept apart in life is kept apart here, one press away.

use ore_core::{Account, AccountId, MailStore, MailboxRole, Scope};
use ore_ui::surface::{self, LINE};
use ore_ui::{Scheme, icons, space};
use rune::{El, Tx, icon, row, text};
use rune_kit::Kit;

use crate::SidebarHost;

/// How tall a tile is.
const TILE: f32 = 4.5 * space::GRID;

/// Whose mail the sidebar lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Space {
    /// Every account's, under the views across them.
    #[default]
    All,
    /// This one's alone.
    Account(AccountId),
}

impl Space {
    /// The space as `store` has it: every account's, for one whose account is gone, or is the only
    /// one there is.
    pub(crate) fn within(self, store: &MailStore) -> Self {
        match self {
            Self::Account(id) if store.accounts().len() > 1 && store.account(id).is_some() => self,
            Self::All | Self::Account(_) => Self::All,
        }
    }

    /// Whether its sidebar has a row for `scope`.
    pub(crate) fn lists(self, store: &MailStore, scope: Scope) -> bool {
        match (self, scope) {
            (Self::All, _) => true,
            (Self::Account(id), Scope::Mailbox(mailbox)) => {
                store.mailbox(mailbox).is_some_and(|mailbox| mailbox.account == id)
            }
            (Self::Account(_), _) => false,
        }
    }

    /// Where choosing it goes: its inbox.
    pub(crate) fn inbox(self, store: &MailStore) -> Scope {
        let Self::Account(id) = self else { return Scope::AllInboxes };
        let inbox = store.mailboxes_of(id).find(|mailbox| mailbox.role == MailboxRole::Inbox);
        inbox.map_or(Scope::AllInboxes, |mailbox| Scope::Mailbox(mailbox.id))
    }

    /// The key of its tile.
    pub fn key(self) -> String {
        match self {
            Self::All => "space-all".to_owned(),
            Self::Account(id) => format!("space-{}", id.0),
        }
    }
}

/// The tiles, side by side across the sidebar.
pub fn spaces<H: SidebarHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let store = host.store();
    let current = (!host.shows_calendar()).then(|| host.arrangement().space.within(store));
    let all = icon(&icons::INBOX, space::MD).color(ink(k, current == Some(Space::All)));
    let mut tiles = vec![space_tile::<H>(Space::All, "All Mail and Accounts", all, current, k)];
    if store.accounts().len() > 1 {
        tiles.extend(store.accounts().iter().map(|account| {
            let space = Space::Account(account.id);
            let initial = text(initial(account)).font(k.ty.ui_medium).color(ink(k, current == Some(space)));
            space_tile::<H>(space, account.title(), initial, current, k)
        }));
    }
    let chosen = host.shows_calendar();
    let glyph = icon(&icons::CALENDAR, space::MD).color(ink(k, chosen));
    let calendar = tile("space-calendar".to_owned(), "Calendar", glyph, chosen, k)
        .on_press(|host: &mut H, _: &mut Tx| host.show_calendar());
    row()
        .key("spaces")
        .w_full()
        .gap(space::XS)
        .px(space::SM)
        .role("group")
        .label("Spaces")
        .children(tiles)
        .child(calendar)
}

fn space_tile<H: SidebarHost>(space: Space, title: &str, mark: El, current: Option<Space>, k: &Kit) -> El {
    tile(space.key(), title, mark, current == Some(space), k).on_press(move |host: &mut H, tx: &mut Tx| {
        host.arrangement_mut().space = space;
        host.keep_arrangement();
        let inbox = space.inbox(host.store());
        host.select_scope(inbox, tx);
    })
}

/// A tile of `mark`, named `title`, edged while it is the one chosen.
fn tile(key: String, title: &str, mark: El, chosen: bool, k: &Kit) -> El {
    let tile =
        row().key(key).h(TILE).grow(1.0).flex_basis(0.0).min_w(0.0).center().radius(k.radius.sm).continuous_corners();
    let tile = k
        .interactive(tile.child(mark.a11y_hidden()))
        .label(title.to_owned())
        .help(title.to_owned())
        .a11y_selected(chosen);
    let fill = if chosen { k.c.pressed } else { k.c.hover };
    let edge = if chosen { surface::hairline(k) } else { rune::Color::TRANSPARENT };
    tile.fill(fill).border(LINE, edge)
}

fn ink(k: &Kit, chosen: bool) -> rune::Color {
    if chosen { k.c.icon_base } else { k.c.icon_muted }
}

/// What stands for `account` on its tile: the letter its name starts with.
fn initial(account: &Account) -> String {
    account.title().trim().chars().next().map(|letter| letter.to_uppercase().collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests;

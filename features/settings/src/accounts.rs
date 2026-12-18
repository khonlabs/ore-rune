//! Accounts: every account in the order the sidebar lists them, which the person changes by
//! dragging one, or with ⌥↑ and ⌥↓, and the way to add another. Each opens a page of its own
//! ([`account`](crate::account)).

use ore_core::sync::Status;
use ore_core::{Account, AccountId};
use ore_ui::{icons, space, widgets};
use rune::{Cursor, El, TextEdit, col, icon, row, text};
use rune_kit::sortable::{SortableItem, SortableKeyboardMode, SortableList, SortableMove, SortableState};
use rune_kit::{Button, Kit, SelectState};

use crate::SettingsHost;
use crate::account::{self, Editor, Field};
use crate::filters::{self, Draft};
use ore_ui::settings::{card, setting};

/// How big a row's handle and chevron are.
const ICON: f32 = 2.0 * space::GRID;

/// What an account's row says while it waits for the person to sign it in again.
const RECONNECT: &str = "Needs to reconnect";

/// The Accounts page: the list, or the account opened from it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Accounts {
    view: View,
    /// The list's drag, or its move by keyboard, while one is under way.
    sorting: SortableState,
    /// Where an edit lands that comes for a field whose account isn't open: never shown.
    nowhere: TextEdit,
    /// Whether the menu of labels of the filter being written is open.
    labels: SelectState,
}

#[derive(Clone, Debug, Default)]
enum View {
    #[default]
    List,
    Account(Box<Editor>),
}

impl Accounts {
    /// The account open, with what is being written for it.
    pub(crate) fn opened(&self) -> Option<&Editor> {
        match &self.view {
            View::Account(editor) => Some(editor),
            View::List => None,
        }
    }

    pub(crate) fn opened_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.view {
            View::Account(editor) => Some(editor),
            View::List => None,
        }
    }

    pub(crate) fn open(&mut self, account: &Account) {
        self.view = View::Account(Box::new(Editor::new(account)));
    }

    /// Back to the list.
    pub(crate) fn back(&mut self) {
        self.view = View::List;
    }

    /// Starts writing `draft`, a filter for the account open, over its page.
    pub(crate) fn write_filter(&mut self, draft: Draft) {
        if let View::Account(editor) = &mut self.view {
            editor.filter = Some(Box::new(draft));
            self.labels = SelectState::default();
        }
    }

    /// Stops writing a filter, keeping nothing of it.
    pub(crate) fn stop_filter(&mut self) {
        if let View::Account(editor) = &mut self.view {
            editor.filter = None;
        }
    }

    /// The filter being written for the account open.
    pub(crate) fn filter_mut(&mut self) -> Option<&mut Draft> {
        self.opened_mut()?.filter.as_deref_mut()
    }

    /// Field `field` of the filter being written, for its edits to land in.
    pub(crate) fn filter_field_mut(&mut self, field: filters::Field) -> &mut TextEdit {
        match &mut self.view {
            View::Account(editor) => match editor.filter.as_deref_mut() {
                Some(draft) => draft.field_mut(field),
                None => &mut self.nowhere,
            },
            View::List => &mut self.nowhere,
        }
    }

    pub(crate) fn labels(&self) -> &SelectState {
        &self.labels
    }

    pub(crate) fn labels_mut(&mut self) -> &mut SelectState {
        &mut self.labels
    }

    /// The open account's `field`, for its edits to land in.
    pub(crate) fn field_mut(&mut self, field: Field) -> &mut TextEdit {
        match &mut self.view {
            View::Account(editor) => editor.field_mut(field),
            View::List => &mut self.nowhere,
        }
    }
}

/// The open account's page, or the list when none is open (or the one open is gone).
pub(crate) fn view<H: SettingsHost>(host: &H, k: &Kit) -> El {
    let opened = host.settings().accounts().opened();
    match opened.and_then(|editor| Some((editor, host.store().account(editor.id())?))) {
        Some((editor, account)) => {
            account::view::<H>(host.store(), account, host.sync_status(account.id).as_ref(), editor, k)
        }
        None => list::<H>(host, k),
    }
}

/// What the open account's page asks, over the panel.
pub(crate) fn overlay<H: SettingsHost>(host: &H, k: &Kit, layer: &mut Vec<El>) {
    let Some(editor) = host.settings().accounts().opened() else { return };
    if let Some(account) = host.store().account(editor.id()) {
        account::overlay::<H>(account, editor, k, layer);
        if let Some(draft) = editor.filter() {
            filters::overlay::<H>(host, account, draft, k, layer);
        }
    }
}

/// The accounts, or what says there are none yet, and the way to add one under them.
fn list<H: SettingsHost>(host: &H, k: &Kit) -> El {
    let add = Button::new("Add…").on_press(|host: &mut H| host.add_account()).build(k).key("settings-add-account");
    let adding = card(k, setting(k, "Add Account", "Connect another mailbox to Ore.", add));
    col().w_full().gap(space::LG).child(accounts::<H>(host, k)).child(adding)
}

/// The accounts in the sidebar's order, each dragged to a new place by its handle.
fn accounts<H: SettingsHost>(host: &H, k: &Kit) -> El {
    let accounts = host.store().accounts();
    if accounts.is_empty() {
        return widgets::empty_state(k, "No Accounts", "The accounts you add to Ore are listed here.");
    }
    let items = accounts
        .iter()
        .map(|account| {
            let line = line::<H>(account, host.sync_status(account.id).as_ref(), k);
            SortableItem::new(account.id.0.to_string(), account.title(), line)
        });
    let list = SortableList::new("settings-accounts")
        .label("Accounts")
        .items(items)
        .keyboard_mode(SortableKeyboardMode::AltArrowsOnly)
        .state(&host.settings().accounts().sorting, |host: &mut H| &mut host.settings_mut().accounts_mut().sorting)
        .on_move(moved::<H>)
        .build(k);
    let hint = "Drag an account, or press ⌥↑ or ⌥↓, to change where it sits in the sidebar.";
    col()
        .w_full()
        .gap(space::SM)
        .child(card(k, list))
        .child(text(hint).font(k.ty.caption()).color(k.c.text_muted).wrap().px(space::MD))
}

/// An account's row: the handle it is dragged by, then what Ore calls it and its address (or its
/// provider, where the name is the address already), which open its page; in their place, in the
/// warning's colour, that it waits for the person to sign it in again, as `status` says, which its
/// page does. While a drag starts on the handle, the rest of the row takes the press.
fn line<H: SettingsHost>(account: &Account, status: Option<&Status>, k: &Kit) -> El {
    let id = account.id;
    let title = account.title();
    let (detail, ink) = if status.and_then(Status::waits_for_sign_in).is_some() {
        (RECONNECT, k.c.warning.fg)
    } else if title == account.email {
        (account.provider.name(), k.c.text_muted)
    } else {
        (account.email.as_str(), k.c.text_muted)
    };
    let grip = icon(&icons::GRIP, ICON).color(k.c.icon_faint).cursor(Cursor::Grab).a11y_hidden();
    let open = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::SM)
        .padding(space::SM)
        .center_y()
        .radius(k.radius.md)
        .hover_fill(k.c.hover)
        .focusable(true)
        .role("button")
        .label(format!("{title}, {detail}"))
        .on_press(move |host: &mut H| open::<H>(host, id))
        .child(widgets::avatar(k, &account.address().initials()))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(title.to_owned()).font(k.ty.ui).color(k.c.text_base).truncate())
                .child(text(detail.to_owned()).font(k.ty.caption()).color(ink).truncate()),
        )
        .child(icon(&icons::DISCLOSURE, ICON).color(k.c.icon_muted).a11y_hidden())
        .key(format!("settings-account-{}", id.0));
    row().w_full().gap(space::XS).padding(space::XS).pl(space::SM).center_y().child(grip).child(open)
}

fn open<H: SettingsHost>(host: &mut H, id: AccountId) {
    if let Some(account) = host.store().account(id).cloned() {
        host.settings_mut().accounts_mut().open(&account);
    }
}

/// A row dragged, or moved by keyboard, to its new place.
fn moved<H: SettingsHost>(host: &mut H, moved: SortableMove) {
    if let Ok(id) = moved.item_id.parse().map(AccountId) {
        host.move_account(id, moved.to_index);
    }
}

#[cfg(test)]
mod tests;

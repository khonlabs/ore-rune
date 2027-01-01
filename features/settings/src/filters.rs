//! An account's filters and blocked addresses, on its page, as Gmail's Filters and Blocked
//! Addresses: each filter with what it finds and what it does, to edit or delete, and the way to
//! make another; each address blocked, to unblock. A filter is made, or edited, in a dialog over
//! the page: which mail (from, to, subject, words it has and hasn't, a file), and what happens to
//! it, and, as it is kept, whether it meets the mail already here too. "Filter Messages Like
//! This" opens it from a message ([`crate::Settings::new_filter`]).

use ore_core::filter::{Actions, Criteria, Filter};
use ore_core::{Account, AccountEdit, MailStore, MailboxRole, Organization};
use ore_ui::settings::{section, setting};
use ore_ui::space;
use ore_ui::widgets::{self, Answer, Confirm};
use rune::{El, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Dialog, Kit, Select, SelectOption, TextInput};

use crate::SettingsHost;
use crate::account::{Over, close_over};

/// How wide the dialog is: room for a field's name beside it.
const WIDTH: f32 = 70.0 * space::GRID;
/// The label option that gives none.
const NO_LABEL: &str = "none";
/// How wide a field of the dialog is.
const FIELD_WIDTH: f32 = 40.0 * space::GRID;

/// One of the fields of a filter's criteria.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    From,
    To,
    Subject,
    Words,
    Without,
}

impl Field {
    const ALL: [Self; 5] = [Self::From, Self::To, Self::Subject, Self::Words, Self::Without];

    fn name(self) -> &'static str {
        match self {
            Self::From => "From",
            Self::To => "To",
            Self::Subject => "Subject",
            Self::Words => "Has the Words",
            Self::Without => "Doesn’t Have",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::From => "settings-filter-from",
            Self::To => "settings-filter-to",
            Self::Subject => "settings-filter-subject",
            Self::Words => "settings-filter-words",
            Self::Without => "settings-filter-without",
        }
    }
}

/// A filter being made or edited.
#[derive(Clone, Debug, Default)]
pub(crate) struct Draft {
    /// The filter of the account's it takes the place of; none for a new one.
    replacing: Option<Filter>,
    from: TextEdit,
    to: TextEdit,
    subject: TextEdit,
    words: TextEdit,
    without: TextEdit,
    has_attachment: bool,
    actions: Actions,
    /// Whether it meets the mail already here too, once kept.
    existing: bool,
}

impl Draft {
    /// A new filter, finding mail as `criteria` say.
    pub(crate) fn new(criteria: &Criteria) -> Self {
        Self {
            replacing: None,
            from: TextEdit::new(criteria.from.clone()),
            to: TextEdit::new(criteria.to.clone()),
            subject: TextEdit::new(criteria.subject.clone()),
            words: TextEdit::new(criteria.words.clone()),
            without: TextEdit::new(criteria.without.clone()),
            has_attachment: criteria.has_attachment,
            actions: Actions::default(),
            existing: false,
        }
    }

    /// `filter` of the account's, as `store` keeps it, to write anew.
    fn editing(filter: Filter, store: &MailStore) -> Self {
        // Kept as edited, it gives the label the dialog shows: none where the one it gave is gone.
        let label = filter.actions.label.filter(|label| store.mailbox(*label).is_some());
        let (draft, actions) = (Self::new(&filter.criteria), Actions { label, ..filter.actions.clone() });
        Self { actions, replacing: Some(filter), ..draft }
    }

    fn field(&self, field: Field) -> &TextEdit {
        match field {
            Field::From => &self.from,
            Field::To => &self.to,
            Field::Subject => &self.subject,
            Field::Words => &self.words,
            Field::Without => &self.without,
        }
    }

    pub(crate) fn field_mut(&mut self, field: Field) -> &mut TextEdit {
        match field {
            Field::From => &mut self.from,
            Field::To => &mut self.to,
            Field::Subject => &mut self.subject,
            Field::Words => &mut self.words,
            Field::Without => &mut self.without,
        }
    }

    fn criteria(&self) -> Criteria {
        let typed = |field: Field| self.field(field).text.trim().to_owned();
        Criteria {
            from: typed(Field::From),
            to: typed(Field::To),
            subject: typed(Field::Subject),
            words: typed(Field::Words),
            without: typed(Field::Without),
            has_attachment: self.has_attachment,
        }
    }

    /// The filter written, once it asks for some mail and does something to it.
    fn filter(&self) -> Option<Filter> {
        let criteria = self.criteria();
        (!criteria.is_empty() && !self.actions.is_empty()).then(|| Filter { criteria, actions: self.actions.clone() })
    }
}

/// The account's filters and the addresses it blocks, each a section of its page.
pub(crate) fn sections<H: SettingsHost>(store: &MailStore, account: &Account, k: &Kit) -> Vec<El> {
    let id = account.id;
    let mut filters: Vec<El> = account
        .filters
        .iter()
        .enumerate()
        .map(|(place, filter)| {
            let label = filter.actions.label.and_then(|label| store.mailbox(label)).map(|m| m.title().to_owned());
            let button = |says: &str, does: &str, press: fn(&mut H, Filter)| {
                let filter = filter.clone();
                let button = Button::new(says).on_press(move |host: &mut H| press(host, filter.clone()));
                button.build(k).key(format!("settings-filter-{place}-{does}"))
            };
            let buttons = row().gap(space::SM).child(button("Edit…", "edit", edit)).child(button(
                "Delete…",
                "delete",
                ask_deletion,
            ));
            let does = filter.actions.summary(account.organization, label.as_deref());
            setting(k, &filter.criteria.summary(), &does, buttons).key(format!("settings-filter-{place}"))
        })
        .collect();
    let create = Button::new("Create Filter…").on_press(create::<H>).build(k).key("settings-filter-create");
    let detail = "Sort mail as it comes: skip the Inbox, mark it, label it or delete it.";
    filters.push(setting(k, "New Filter", detail, create));

    let blocked: Vec<El> = if account.blocked.is_empty() {
        let detail = "Block someone from a message’s More menu, and their mail goes to Junk.";
        vec![setting(k, "No One Blocked", detail, col()).key("settings-blocked-none")]
    } else {
        account
            .blocked
            .iter()
            .enumerate()
            .map(|(place, email)| {
                let unblocking = email.clone();
                let unblock = Button::new("Unblock")
                    .on_press(move |host: &mut H| host.unblock(id, &unblocking))
                    .build(k)
                    .key(format!("settings-blocked-{place}-unblock"));
                setting(k, email, "Mail from them goes to Junk.", unblock).key(format!("settings-blocked-{place}"))
            })
            .collect()
    };
    vec![section(k, "Filters", filters), section(k, "Blocked Addresses", blocked)]
}

/// The question before `filter` is deleted.
pub(crate) fn confirm_deletion<H: SettingsHost>(filter: &Filter, k: &Kit, layer: &mut Vec<El>) {
    let says = format!("{}\n\nMail it has sorted already stays where it is.", filter.criteria.summary());
    let deleting = filter.clone();
    Confirm {
        key: "settings-delete-filter",
        title: "Delete this filter?".to_owned(),
        body: Some(widgets::dialog_body(k, text(says).font(k.ty.ui).color(k.c.text_base).wrap_anywhere())),
        go: Answer { says: "Delete Filter", key: "settings-delete-filter-confirm", variant: ButtonVariant::Danger },
        stay: Answer { says: "Cancel", key: "settings-delete-filter-cancel", variant: ButtonVariant::Submit },
        stay_first: false,
    }
    .build(k, move |host: &mut H| delete(host, &deleting), |host: &mut H, _: &mut Tx| close_over(host), layer);
}

/// The dialog making or editing a filter.
pub(crate) fn dialog<H: SettingsHost>(host: &H, account: &Account, draft: &Draft, k: &Kit, layer: &mut Vec<El>) {
    let store = host.store();
    let mut over = Vec::new();
    let fields = Field::ALL.map(|field| {
        let input = TextInput::new(draft.field(field))
            .width(Some(FIELD_WIDTH))
            .label(field.name())
            .spellcheck(false)
            .on_edit_opt(move |host: &mut H| Some(host.settings_mut().accounts_mut().filter_mut()?.field_mut(field)))
            .build(k)
            .key(field.key());
        line(k, field.name(), input)
    });
    let attachment = Checkbox::new(draft.has_attachment)
        .label("Has attachment")
        .on_toggle(|host: &mut H| change(host, |draft| draft.has_attachment = !draft.has_attachment))
        .build(k)
        .key("settings-filter-attachment");
    let actions = &draft.actions;
    let check = |label: &str, key: &str, on: bool, flip: fn(&mut Actions)| {
        Checkbox::new(on)
            .label(label)
            .on_toggle(move |host: &mut H| change(host, |draft| flip(&mut draft.actions)))
            .build(k)
            .key(key)
    };
    let mut then = col()
        .gap(space::SM)
        .child(check("Skip the Inbox (Archive it)", "settings-filter-skip-inbox", actions.skip_inbox, |a| {
            a.skip_inbox = !a.skip_inbox;
        }))
        .child(check("Mark as read", "settings-filter-read", actions.mark_read, |a| a.mark_read = !a.mark_read))
        .child(check("Star it", "settings-filter-star", actions.star, |a| a.star = !a.star));
    if let Some(labels) = labels::<H>(host, store, account, draft, k, &mut over) {
        then = then.child(labels);
    }
    then = then.child(check("Delete it", "settings-filter-delete", actions.delete, |a| a.delete = !a.delete));
    let existing = Checkbox::new(draft.existing)
        .label("Also apply to matching mail already here")
        .on_toggle(|host: &mut H| change(host, |draft| draft.existing = !draft.existing))
        .build(k)
        .key("settings-filter-existing");
    let heading = |words: &str| text(words.to_owned()).font(k.ty.ui_medium).color(k.c.text_base);
    let body = col()
        .w_full()
        .gap(space::MD)
        .child(heading("Find Mail"))
        .children(fields)
        .child(attachment)
        .child(heading("Then"))
        .child(then)
        .child(existing);
    let keep = Button::new(if draft.replacing.is_some() { "Save Filter" } else { "Create Filter" })
        .variant(ButtonVariant::Submit)
        .disabled(draft.filter().is_none())
        .on_press(|host: &mut H, _: &mut Tx| keep(host))
        .build(k)
        .key("settings-filter-keep")
        .default_button();
    let cancel = Button::new("Cancel").on_press(close_over::<H>).build(k).key("settings-filter-cancel");
    let title = if draft.replacing.is_some() { "Edit Filter" } else { "New Filter" };
    Dialog::new("settings-filter", title)
        .child(widgets::dialog_body(k, body))
        .footer(row().gap(space::SM).child(cancel).child(keep))
        .width(WIDTH)
        .fit()
        // Taller than Ore's smallest window: it scrolls under its title, its buttons held in view.
        .body_scrollable(true)
        // What is half written isn't lost to a click beside it.
        .click_outside(false)
        .open(true)
        .on_close(close_over::<H>)
        .build(k, layer);
    layer.extend(over);
}

/// A field's name beside it.
fn line(k: &Kit, name: &str, control: El) -> El {
    row()
        .w_full()
        .gap(space::MD)
        .center_y()
        .child(text(name.to_owned()).font(k.ty.ui).color(k.c.text_base).grow(1.0))
        .child(control)
}

/// Apply the Label, or Move to Folder where the account keeps mail in folders: none, or which.
/// None for an account without labels or folders of the person's.
fn labels<H: SettingsHost>(
    host: &H,
    store: &MailStore,
    account: &Account,
    draft: &Draft,
    k: &Kit,
    over: &mut Vec<El>,
) -> Option<El> {
    let mut options = vec![SelectOption::new(NO_LABEL, "None")];
    options.extend(
        store
            .mailboxes_of(account.id)
            // One thrown away since is offered to the filter that files there still, and to no other.
            .filter(|m| m.role == MailboxRole::Custom && (m.takes_moved_mail() || draft.actions.label == Some(m.id)))
            .map(|m| SelectOption::new(m.id.0.to_string(), m.title().to_owned())),
    );
    if options.len() == 1 {
        return None;
    }
    let name = match account.organization {
        Organization::Labels => "Apply the Label",
        Organization::Folders => "Move to Folder",
    };
    let current = match draft.actions.label {
        Some(label) => label.0.to_string(),
        None => NO_LABEL.to_owned(),
    };
    let pick = Select::options("settings-filter-label", options)
        .current(Some(current.as_str()))
        .label(name)
        .open_state(host.settings().accounts().labels(), |host: &mut H| host.settings_mut().accounts_mut().labels_mut())
        .on_choose(|host: &mut H, id: &str, _| {
            let label = id.parse().ok().map(ore_core::MailboxId);
            change(host, |draft| draft.actions.label = label);
        })
        .build(k, over);
    Some(line(k, name, pick))
}

/// Changes the filter being written with `edit`.
fn change<H: SettingsHost>(host: &mut H, edit: impl FnOnce(&mut Draft)) {
    if let Some(draft) = host.settings_mut().accounts_mut().filter_mut() {
        edit(draft);
    }
}

fn create<H: SettingsHost>(host: &mut H) {
    host.settings_mut().accounts_mut().write_filter(Draft::new(&Criteria::default()));
}

fn edit<H: SettingsHost>(host: &mut H, filter: Filter) {
    let draft = Draft::editing(filter, host.store());
    host.settings_mut().accounts_mut().write_filter(draft);
}

fn ask_deletion<H: SettingsHost>(host: &mut H, filter: Filter) {
    if let Some(editor) = host.settings_mut().accounts_mut().opened_mut() {
        editor.over = Some(Over::FilterDeletion(filter));
    }
}

fn delete<H: SettingsHost>(host: &mut H, filter: &Filter) {
    close_over(host);
    let opened = host.settings().opened_account();
    let Some(account) = opened.and_then(|id| host.store().account(id)) else { return };
    let (id, mut filters) = (account.id, account.filters.clone());
    if let Some(place) = filters.iter().position(|each| each == filter) {
        filters.remove(place);
        host.edit_account(id, AccountEdit::Filters(filters));
    }
}

/// Keeps the filter written for the account open, in place of the one it edits, and runs it on
/// the mail already here when the person asked; then closes the dialog.
fn keep<H: SettingsHost>(host: &mut H) {
    let Some(draft) = host.settings_mut().accounts_mut().filter_mut().cloned() else { return };
    let opened = host.settings().opened_account();
    let (Some(filter), Some(account)) = (draft.filter(), opened.and_then(|id| host.store().account(id))) else {
        return;
    };
    let (id, mut filters) = (account.id, account.filters.clone());
    match draft.replacing.and_then(|edited| filters.iter().position(|each| *each == edited)) {
        Some(place) => filters[place] = filter.clone(),
        // One filter made twice is one filter.
        None if filters.contains(&filter) => {}
        None => filters.push(filter.clone()),
    }
    host.edit_account(id, AccountEdit::Filters(filters));
    if draft.existing {
        host.filter_existing(id, &filter);
    }
    close_over(host);
}

#[cfg(test)]
mod tests;

//! An account's own page: how it signs in, and the way to sign it in again; what Ore calls it and
//! the name its mail goes out under, the other addresses it sends from, its signature, and
//! removing it. Names and the signature are kept as the person writes them. The other addresses
//! are kept once the person leaves their field, or the page, or Settings: a field emptied to be
//! written again, or an address half written, takes no address away from the messages being
//! written from it. Nothing of them is kept while one isn't an address, and the page says which
//! once the person leaves the field. An account whose server lists the other addresses it sends
//! from shows them as the server lists them, for the person to change there.

use ore_core::adding::Reconnection;
use ore_core::document::Href;
use ore_core::sync::Status;
use ore_core::{Account, AccountEdit, AccountId, Filter, MailStore, PendingWork, Revocation, SenderAlias};
use ore_ui::{format, icons, space, widgets};
use rune::{El, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit, TextInput};

use crate::filters::{self, Draft};
use crate::{Removal, SettingsHost};
use ore_ui::settings::{caption, section, setting, setting_with_detail};

/// How wide a field at the end of a setting's row is.
const FIELD_WIDTH: f32 = 30.0 * space::GRID;
/// How many lines the signature's field shows before it scrolls.
const SIGNATURE_ROWS: usize = 4;
/// How wide the question before removing an account is: room for its three answers in a row.
const REMOVAL_WIDTH: f32 = 70.0 * space::GRID;

/// One of the fields an account's page edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Nickname,
    Sender,
    Aliases,
    Signature,
}

impl Field {
    fn name(self) -> &'static str {
        match self {
            Self::Nickname => "Account Name",
            Self::Sender => "Sender Name",
            Self::Aliases => "Also Send As",
            Self::Signature => "Signature",
        }
    }

    /// The field's element key.
    fn key(self) -> &'static str {
        match self {
            Self::Nickname => "settings-account-nickname",
            Self::Sender => "settings-account-sender",
            Self::Aliases => "settings-account-aliases",
            Self::Signature => "settings-account-signature",
        }
    }
}

/// What is being written for the account open, and what its page asks.
#[derive(Clone, Debug)]
pub(crate) struct Editor {
    id: AccountId,
    nickname: TextEdit,
    sender: TextEdit,
    aliases: TextEdit,
    signature: TextEdit,
    /// What was written in Also Send As that names no address, as the person left the field.
    invalid: Vec<String>,
    pub(crate) over: Option<Over>,
}

/// What lies over an account's page, one thing at a time.
#[derive(Clone, Debug)]
pub(crate) enum Over {
    /// The question whether to remove the account, which would lose this.
    Removal(PendingWork),
    /// A filter being written for it.
    Filter(Box<Draft>),
    /// The question whether to delete this filter of its.
    FilterDeletion(Filter),
}

impl Editor {
    pub(crate) fn new(account: &Account) -> Self {
        Self {
            id: account.id,
            nickname: TextEdit::new(account.nickname.clone()),
            sender: TextEdit::new(account.display_name.clone()),
            aliases: TextEdit::new(account.aliases_text()),
            signature: TextEdit::new(account.signature.clone()),
            invalid: Vec::new(),
            over: None,
        }
    }

    pub(crate) fn id(&self) -> AccountId {
        self.id
    }

    fn field(&self, field: Field) -> &TextEdit {
        match field {
            Field::Nickname => &self.nickname,
            Field::Sender => &self.sender,
            Field::Aliases => &self.aliases,
            Field::Signature => &self.signature,
        }
    }

    pub(crate) fn field_mut(&mut self, field: Field) -> &mut TextEdit {
        match field {
            Field::Nickname => &mut self.nickname,
            Field::Sender => &mut self.sender,
            Field::Aliases => &mut self.aliases,
            Field::Signature => &mut self.signature,
        }
    }
}

/// The page of `account`, which stands as `status` says where Ore keeps it in step.
pub(crate) fn view<H: SettingsHost>(
    store: &MailStore,
    account: &Account,
    status: Option<&Status>,
    editor: &Editor,
    k: &Kit,
) -> El {
    let nickname = input::<H>(editor, Field::Nickname, &account.email, k);
    let sender = input::<H>(editor, Field::Sender, "Your name", k);
    col()
        .w_full()
        .gap(space::LG)
        .child(header::<H>(account, k))
        .children(sign_in::<H>(account, status, k).map(|row| section(k, "Sign-In", vec![row])))
        .child(section(
            k,
            "Names",
            vec![
                setting(k, Field::Nickname.name(), "How this account appears in the sidebar.", nickname),
                setting(k, Field::Sender.name(), "The name recipients see on mail you send.", sender),
            ],
        ))
        .child(section(k, "Send As", vec![send_as::<H>(account, editor, k)]))
        .child(section(k, "Signature", vec![signature::<H>(editor, k)]))
        .children(filters::sections::<H>(store, account, k))
        .child(section(k, "Account", account_rows::<H>(account, k)))
}

/// Its address, and removing it.
fn account_rows<H: SettingsHost>(account: &Account, k: &Kit) -> Vec<El> {
    vec![address(account, k), removal::<H>(k)]
}

/// What lies over the page of `account`.
pub(crate) fn overlay<H: SettingsHost>(host: &H, account: &Account, editor: &Editor, k: &Kit, layer: &mut Vec<El>) {
    match &editor.over {
        Some(Over::Removal(pending)) => confirm_removal::<H>(account, *pending, k, layer),
        Some(Over::Filter(draft)) => filters::dialog(host, account, draft, k, layer),
        Some(Over::FilterDeletion(filter)) => filters::confirm_deletion::<H>(filter, k, layer),
        None => {}
    }
}

/// The question before the account is removed, which would lose `pending`.
fn confirm_removal<H: SettingsHost>(account: &Account, pending: PendingWork, k: &Kit, layer: &mut Vec<El>) {
    let revocation = account.provider.revocation();
    let said = [
        Some(
            "Messages downloaded for this account will be deleted from this computer. Nothing is deleted on the server."
                .to_owned(),
        ),
        lost(pending),
        access(&account.email, revocation),
    ];
    let said = said.into_iter().flatten().collect::<Vec<_>>().join(" ");
    let danger = |label: &str, key: &str, press: fn(&mut H, &mut Tx)| {
        Button::new(label).variant(ButtonVariant::Danger).on_press(press).build(k).key(key)
    };
    let mut footer =
        row().gap(space::SM).child(danger("Remove Account", "settings-remove-account-confirm", |host, tx| {
            remove(host, Removal::Here, tx)
        }));
    footer = match revocation {
        Revocation::None => footer,
        Revocation::OnRequest => {
            footer.child(danger("Remove and Revoke Access", "settings-remove-account-revoke", |host, tx| {
                remove(host, Removal::Revoking, tx)
            }))
        }
        Revocation::ByPerson(_) => footer.child(danger(
            "Remove and Open App Permissions",
            "settings-remove-account-open-permissions",
            remove_and_open_permissions::<H>,
        )),
    };
    let footer = footer.child(
        Button::new("Cancel")
            .variant(ButtonVariant::Submit)
            .on_press(close_over::<H>)
            .build(k)
            .key("settings-remove-account-cancel")
            .default_button()
            .autofocus(),
    );
    Dialog::new("settings-remove-account", widgets::dialog_title(&format!("Remove {}?", account.email)))
        .child(widgets::dialog_text(k, said))
        .footer(footer)
        .width(REMOVAL_WIDTH)
        .fit()
        .open(true)
        .on_close(close_over::<H>)
        .build(k, layer);
}

/// What becomes of Ore's access to the account at `email` once it is removed, as a sentence; none
/// when only what Ore keeps here signs it in.
pub(crate) fn access(email: &str, revocation: Revocation) -> Option<String> {
    match revocation {
        Revocation::None => None,
        Revocation::OnRequest => {
            Some(format!("Revoking access also signs Ore out of {email} on your other computers."))
        }
        Revocation::ByPerson(_) => Some(format!(
            "Ore keeps its access to {email} until you remove Ore from that account’s app permissions, which also \
             signs it out on your other computers."
        )),
    }
}

/// What removing an account would lose that is here alone, as a sentence; none when nothing.
pub(crate) fn lost(pending: PendingWork) -> Option<String> {
    let counted = |count, one, many| (count > 0).then(|| format::counted(count, one, many));
    let parts: Vec<String> = [
        counted(pending.unsent, "message that hasn’t been sent", "messages that haven’t been sent"),
        counted(pending.drafts, "draft kept only on this computer", "drafts kept only on this computer"),
        counted(pending.changes, "change the server doesn’t have yet", "changes the server doesn’t have yet"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let (last, rest) = parts.split_last()?;
    let all = if rest.is_empty() { last.clone() } else { format!("{} and {last}", rest.join(", ")) };
    Some(format!("This also deletes {all}."))
}

/// The way back to the list, beside what the account is called.
fn header<H: SettingsHost>(account: &Account, k: &Kit) -> El {
    let back = widgets::quiet_button(&icons::BACK, "Back to Accounts")
        .on_press(leave::<H>)
        .build(k)
        .key("settings-account-back");
    row().w_full().gap(space::SM).center_y().child(back).child(
        text(account.title().to_owned())
            .font(k.ty.body_medium)
            .color(k.c.text_base)
            .truncate()
            .key("settings-account-title"),
    )
}

fn input<H: SettingsHost>(editor: &Editor, field: Field, placeholder: &str, k: &Kit) -> El {
    TextInput::new(editor.field(field))
        .width(Some(FIELD_WIDTH))
        .label(field.name())
        .placeholder(placeholder)
        .on_edit_opt(move |host: &mut H| host.settings_mut().accounts_mut().field_mut(field))
        .on_change(move |host: &mut H, _: &mut Tx| typed(host, field))
        .build(k)
        .key(field.key())
}

/// The other addresses the account sends from: as its server lists them, or as the person writes
/// them.
fn send_as<H: SettingsHost>(account: &Account, editor: &Editor, k: &Kit) -> El {
    if account.provider.lists_senders() { listed_aliases(account, k) } else { aliases::<H>(editor, k) }
}

/// Also Send As, as the account's server lists it.
fn listed_aliases(account: &Account, k: &Kit) -> El {
    let shown = |address: &str| text(address.to_owned()).font(k.ty.ui).color(k.c.text_muted).truncate();
    let mut addresses: Vec<El> = account.other_senders().map(|alias| shown(&alias.email)).collect();
    if addresses.is_empty() {
        addresses.push(shown("None"));
    }
    let detail = format!("Read from your {} settings. Add or verify addresses there.", account.provider.name());
    let addresses = col().children(addresses).items_end().max_w(FIELD_WIDTH).key("settings-account-listed-aliases");
    setting(k, Field::Aliases.name(), &detail, addresses)
}

/// Also Send As, which says what names no address once the person leaves it.
fn aliases<H: SettingsHost>(editor: &Editor, k: &Kit) -> El {
    let field = Field::Aliases;
    let control = TextInput::new(editor.field(field))
        .width(Some(FIELD_WIDTH))
        .label(field.name())
        .placeholder("alias@example.com")
        .spellcheck(false)
        .invalid(!editor.invalid.is_empty())
        .on_edit_opt(move |host: &mut H| host.settings_mut().accounts_mut().field_mut(field))
        .on_change(|host: &mut H, _: &mut Tx| revised_aliases(host))
        .on_submit(|host: &mut H, _: &mut Tx| keep_aliases(host))
        .on_focus_change(|host: &mut H, focused, _: &mut Tx| {
            if !focused {
                keep_aliases(host);
            }
        })
        .build(k)
        .key(field.key());
    let detail = match editor.invalid.as_slice() {
        [] => "Other addresses you send from, separated by commas. Your provider must accept them for this account."
            .to_owned(),
        [entry] => format!("“{entry}” isn’t an email address."),
        entries => {
            let quoted: Vec<String> = entries.iter().map(|entry| format!("“{entry}”")).collect();
            format!("{} aren’t email addresses.", quoted.join(", "))
        }
    };
    let detail = caption(k, detail, !editor.invalid.is_empty()).key("settings-account-aliases-detail");
    setting_with_detail(k, field.name(), detail, control)
}

fn signature<H: SettingsHost>(editor: &Editor, k: &Kit) -> El {
    let field = Field::Signature;
    let area = widgets::writing_area(editor.field(field))
        .width(None)
        .rows(SIGNATURE_ROWS)
        .label(field.name())
        .on_edit_opt(move |host: &mut H| host.settings_mut().accounts_mut().field_mut(field))
        .on_change(move |host: &mut H, _: &mut Tx| typed(host, field))
        .build(k)
        .key(field.key());
    let detail = "Plain text, added under the messages you write from this account.";
    col().w_full().gap(space::SM).padding(space::MD).child(area).child(caption(k, detail, false))
}

fn address(account: &Account, k: &Kit) -> El {
    let email = text(account.email.clone()).font(k.ty.ui).color(k.c.text_muted).truncate();
    setting(k, "Email", account.provider.name(), email)
}

/// How `account` signs in, and Reconnect…, which signs it in again: what Ore keeps stops working
/// once the person changes their password with their provider or takes Ore's access away there.
/// While its server no longer lets Ore in, as `status` says, the row says why in the warning's
/// colour. None for an account that signs in with nothing Ore keeps.
fn sign_in<H: SettingsHost>(account: &Account, status: Option<&Status>, k: &Kit) -> Option<El> {
    let (name, kept) = match Reconnection::of(account)? {
        Reconnection::Password(_) => (
            "Password".to_owned(),
            "Kept in your system’s credential store. Reconnect once you change it with your provider.".to_owned(),
        ),
        Reconnection::Web(renewal) => {
            let service = renewal.service.name();
            let said = format!(
                "Signed in on {service}’s page. Reconnect if you change your password or remove Ore’s access there."
            );
            (format!("{service} Account"), said)
        }
    };
    let detail = match status.and_then(Status::waits_for_sign_in) {
        Some(why) => caption(k, format!("{why} Reconnect to keep this account up to date."), true),
        None => caption(k, kept, false),
    };
    let detail = detail.key("settings-account-sign-in-detail");
    let id = account.id;
    let button = Button::new("Reconnect…")
        .on_press(move |host: &mut H| host.reconnect(id))
        .build(k)
        .key("settings-account-reconnect");
    Some(setting_with_detail(k, &name, detail, button))
}

fn removal<H: SettingsHost>(k: &Kit) -> El {
    let button = Button::new("Remove…").on_press(ask_removal::<H>).build(k).key("settings-remove-account");
    let detail = "Deletes its downloaded mail from this computer. Nothing is deleted on the server.";
    setting(k, "Remove Account", detail, button)
}

/// Keeps what was just written in `field`, a name or the signature, as it stands: a name without
/// the spaces around it. Also Send As is kept as the person leaves it ([`keep_aliases`]).
fn typed<H: SettingsHost>(host: &mut H, field: Field) {
    let Some(editor) = host.settings().accounts().opened() else { return };
    let (id, written) = (editor.id, editor.field(field).text.clone());
    let edit = match field {
        Field::Nickname => AccountEdit::Nickname(written.trim().to_owned()),
        Field::Sender => AccountEdit::DisplayName(written.trim().to_owned()),
        Field::Signature => AccountEdit::Signature(written),
        Field::Aliases => return,
    };
    host.edit_account(id, edit);
}

/// What Also Send As holds, read for the account open: the addresses written, or what names none.
/// `None` with no account open, or with one whose server lists its addresses, which has no such
/// field.
fn read_aliases<H: SettingsHost>(host: &H) -> Option<Result<Vec<SenderAlias>, Vec<String>>> {
    let editor = host.settings().accounts().opened()?;
    let account = host.store().account(editor.id).filter(|account| !account.provider.lists_senders())?;
    Some(account.read_aliases(&editor.aliases.text))
}

/// Also Send As written in: once all of it reads as addresses, the page stops saying what wasn't
/// one. Nothing is kept until the person leaves the field.
fn revised_aliases<H: SettingsHost>(host: &mut H) {
    if let Some(Ok(_)) = read_aliases(host)
        && let Some(editor) = host.settings_mut().accounts_mut().opened_mut()
    {
        editor.invalid.clear();
    }
}

/// The person left Also Send As, or its page: keeps the addresses written, where each is one and
/// they aren't the account's already, or says what in it names no address.
pub(crate) fn keep_aliases<H: SettingsHost>(host: &mut H) {
    let Some(read) = read_aliases(host) else { return };
    let invalid = match read {
        Ok(aliases) => {
            let kept = host.settings().accounts().opened().and_then(|editor| host.store().account(editor.id));
            if let Some(account) = kept.filter(|account| account.aliases != aliases) {
                host.edit_account(account.id, AccountEdit::Aliases(aliases));
            }
            Vec::new()
        }
        Err(invalid) => invalid,
    };
    if let Some(editor) = host.settings_mut().accounts_mut().opened_mut() {
        editor.invalid = invalid;
    }
}

/// Back to the list, once what is written on the account's page is kept.
fn leave<H: SettingsHost>(host: &mut H) {
    keep_aliases(host);
    host.settings_mut().accounts_mut().back();
}

/// Asks before removing the account, saying what that would lose, counted as the question opens.
pub(crate) fn ask_removal<H: SettingsHost>(host: &mut H) {
    let Some(id) = host.settings().accounts().opened().map(Editor::id) else { return };
    let pending = host.store().pending_work(id);
    if let Some(editor) = host.settings_mut().accounts_mut().opened_mut() {
        editor.over = Some(Over::Removal(pending));
    }
}

fn remove<H: SettingsHost>(host: &mut H, removal: Removal, tx: &mut Tx) {
    let Some(id) = host.settings().accounts().opened().map(Editor::id) else { return };
    host.settings_mut().accounts_mut().back();
    host.remove_account(id, removal, tx);
}

/// Removes the account, then opens the page of it where the person ends Ore's access, which Ore
/// can't end itself.
fn remove_and_open_permissions<H: SettingsHost>(host: &mut H, tx: &mut Tx) {
    let Some(id) = host.settings().accounts().opened().map(Editor::id) else { return };
    let page = host.store().account(id).and_then(|account| match account.provider.revocation() {
        Revocation::ByPerson(page) => Href::parse(page),
        Revocation::None | Revocation::OnRequest => None,
    });
    remove(host, Removal::Here, tx);
    if let Some(page) = page {
        host.open_link(&page, tx);
    }
}

/// Closes what lies over the account's page, keeping nothing of it.
pub(crate) fn close_over<H: SettingsHost>(host: &mut H) {
    if let Some(editor) = host.settings_mut().accounts_mut().opened_mut() {
        editor.over = None;
    }
}

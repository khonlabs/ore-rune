use crate::address::{is_envelope_path, same_email};
use crate::server::Servers;
use crate::{AccountId, Address, Category, Filter, Flags};

/// Where an account's mail lives, and what it takes to reach it. The UI shows the provider's name
/// and mark; behaviour keys off [`Organization`] and mailbox roles, never off which provider it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    /// The built-in sample account, for trying Ore without signing in.
    Demo,
    /// iCloud Mail, over IMAP and SMTP with an app-specific password.
    Icloud(Servers),
    /// Any other IMAP and SMTP server.
    Imap(Servers),
    /// Gmail and Google Workspace, over the Gmail API.
    Gmail,
    /// Gmail and Google Workspace, over IMAP and SMTP with an app password: its labels read and
    /// changed through Gmail's own words for them.
    GmailImap(Servers),
    /// Outlook.com and Microsoft 365, over Microsoft Graph: an account kept in `Directory`.
    Microsoft(Directory),
}

/// Who keeps a Microsoft account: Microsoft itself (Outlook.com, Hotmail), or a work or school.
/// Where the person ends Ore's access to it differs between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Directory {
    Personal,
    Organization,
}

/// How the server that sends an account's mail takes a message, and so what can be learnt of one whose
/// answer never came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// By a name it gives the message before it sends it: an upload at Gmail, a draft at Outlook. Asked
    /// by that name, the server says what became of the message.
    Named,
    /// Whole, keeping a copy in Sent itself: one found there went.
    Kept,
    /// Whole, keeping nothing: no one can tell whether it went.
    Untold,
}

/// How Ore's access to an account can end beyond this computer, once the person no longer wants
/// it: removing the account ends only what Ore keeps here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Revocation {
    /// Nothing for Ore to end or point to: the demo's, or a password, which the person ends with
    /// their provider, where they made it.
    None,
    /// Ore ends it itself when asked (OAuth revocation, RFC 7009), which signs Ore out of the
    /// account on every computer.
    OnRequest,
    /// Only the person can, by removing Ore on this page of their account's.
    ByPerson(&'static str),
}

/// The tenant Microsoft keeps every personal account in.
const PERSONAL_TENANT: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

impl Directory {
    /// The directory a Microsoft sign-in's `tenant` names: any tenant but the one personal accounts
    /// share is a work or school's, and so is none, where Ore can't tell.
    pub fn of_tenant(tenant: Option<&str>) -> Self {
        match tenant {
            Some(tenant) if tenant.eq_ignore_ascii_case(PERSONAL_TENANT) => Self::Personal,
            _ => Self::Organization,
        }
    }
}

/// Where the person behind a personal Microsoft account removes the apps they let in.
const PERSONAL_APP_PERMISSIONS: &str = "https://account.live.com/consent/Manage";
/// Where the person behind a work or school account does: My Apps.
const ORGANIZATION_APP_PERMISSIONS: &str = "https://myapps.microsoft.com";

impl Provider {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Demo => "Demo",
            Self::Icloud(_) => "iCloud",
            Self::Imap(_) => "IMAP",
            Self::Gmail | Self::GmailImap(_) => "Gmail",
            Self::Microsoft(_) => "Outlook",
        }
    }

    /// How Ore's access to the account can end beyond this computer: Google ends a grant when Ore
    /// asks; Microsoft gives apps no way to end their own, so the person removes Ore on their page.
    pub fn revocation(&self) -> Revocation {
        match self {
            Self::Demo | Self::Icloud(_) | Self::Imap(_) | Self::GmailImap(_) => Revocation::None,
            Self::Gmail => Revocation::OnRequest,
            Self::Microsoft(Directory::Personal) => Revocation::ByPerson(PERSONAL_APP_PERMISSIONS),
            Self::Microsoft(Directory::Organization) => Revocation::ByPerson(ORGANIZATION_APP_PERMISSIONS),
        }
    }

    /// The servers the account signs in to, when it keeps its mail on IMAP.
    pub fn servers(&self) -> Option<&Servers> {
        match self {
            Self::Icloud(servers) | Self::Imap(servers) | Self::GmailImap(servers) => Some(servers),
            Self::Demo | Self::Gmail | Self::Microsoft(_) => None,
        }
    }

    /// How the server that sends the account's mail takes each message.
    pub fn delivery(&self) -> Delivery {
        match self {
            Self::Gmail | Self::Microsoft(_) => Delivery::Named,
            Self::Demo | Self::GmailImap(_) => Delivery::Kept,
            Self::Icloud(_) | Self::Imap(_) => Delivery::Untold,
        }
    }

    /// Whether the server that sends the account's mail files a copy of each message in Sent
    /// itself, as Gmail's do, its SMTP server's too, and Microsoft's. Any other SMTP server keeps
    /// none: Ore files it there.
    pub fn keeps_sent(&self) -> bool {
        self.delivery() != Delivery::Untold
    }

    /// Whether the server that sends the account's mail has it among the drafts it keeps until it goes,
    /// as Outlook's does.
    pub fn sends_drafts(&self) -> bool {
        matches!(self, Self::Microsoft(_))
    }

    /// Whether the account's server, read whole, lists the mail under any one of its labels apart, as
    /// Gmail's API does: the Inbox is read back by itself, not with all that was archived meanwhile.
    pub fn reads_labels_back(&self) -> bool {
        matches!(self, Self::Gmail)
    }

    /// Whether a draft written over elsewhere keeps its name on the account's server, as Outlook's
    /// do, so that only what it says tells. Any other server names each save of a draft anew.
    pub fn changes_drafts_in_place(&self) -> bool {
        matches!(self, Self::Microsoft(_))
    }

    /// How the account's server flags a draft uploaded flagged as `flags`: Gmail and Outlook take no
    /// flags with one, and have it read and unstarred.
    pub fn flags_kept(&self, flags: Flags) -> Flags {
        match self {
            Self::Gmail | Self::Microsoft(_) => flags.union(Flags::SEEN).difference(Flags::FLAGGED),
            Self::Demo | Self::GmailImap(_) | Self::Icloud(_) | Self::Imap(_) => flags,
        }
    }

    /// The flags a message may have though the account's server doesn't say so: one it doesn't say of
    /// a message stays as Ore has it. Gmail keeps no mark of a message answered or forwarded; Outlook
    /// keeps the last of the two, and says it only of a message read whole.
    pub fn flags_unsaid(&self) -> Flags {
        match self {
            Self::Gmail | Self::Microsoft(_) => Flags::ANSWERED.union(Flags::FORWARDED),
            Self::Demo | Self::GmailImap(_) | Self::Icloud(_) | Self::Imap(_) => Flags::empty(),
        }
    }

    /// Whether the account's server calls a message by the mailbox it is in, as IMAP does, so that one
    /// moved goes from the one and comes to the other under a name of its own there.
    pub fn names_by_mailbox(&self) -> bool {
        matches!(self, Self::Icloud(_) | Self::Imap(_))
    }

    /// How many messages the account's server is asked to change at a time, as many as it does in a
    /// few seconds: what the person does next, and mail that comes, wait no longer than that behind
    /// thousands. Gmail changes a thousand in one request, and an IMAP server a set of them in one
    /// command. Outlook is asked for each by itself, and runs four of an account's requests at once.
    pub(crate) fn changes_at_once(&self) -> usize {
        match self {
            Self::Demo | Self::Gmail | Self::GmailImap(_) | Self::Icloud(_) | Self::Imap(_) => 1_000,
            Self::Microsoft(_) => 100,
        }
    }

    /// Whether the account's server keeps in its Trash what Ore asks it to delete for good, until
    /// it empties that itself, as Gmail does: Ore isn't let to delete a message there at once.
    pub fn keeps_deleted(&self) -> bool {
        matches!(self, Self::Gmail)
    }

    /// Whether the account's server sorts mail into the Inbox's categories and marks what matters
    /// itself, and finds it by both, as Gmail's do. Elsewhere Ore sorts it ([`Category::guess`](crate::Category::guess)).
    pub fn sorts_mail(&self) -> bool {
        matches!(self, Self::Gmail | Self::GmailImap(_))
    }

    /// Whether the account's mail is sorted into the Inbox's categories as it comes in, by its
    /// server or by Ore. iCloud's never is: it all shows under Primary, but for the senders the
    /// person sorts themselves.
    pub fn has_categories(&self) -> bool {
        !matches!(self, Self::Icloud(_))
    }

    /// The mailbox mail to `email` comes to, as the provider's servers read an address of their own:
    /// one with a tag after a `+` comes to the address without it, and at Gmail one with dots in its
    /// name, or at `googlemail.com`, to the one without. An iCloud address made while Apple's domain
    /// was another has the same name at each since. Any other IMAP server's rules are its own, so
    /// there an address is the mailbox it says.
    fn mailbox_of(&self, email: &str) -> String {
        let email = email.trim();
        let tags = matches!(self, Self::Gmail | Self::GmailImap(_) | Self::Icloud(_) | Self::Microsoft(_));
        let Some((name, domain)) = email.rsplit_once('@').filter(|_| tags) else { return email.to_owned() };
        let name = name.split_once('+').map_or(name, |(name, _)| name);
        let is_at = |domains: &[&str]| domains.iter().any(|known| domain.eq_ignore_ascii_case(known));
        match self {
            Self::Gmail | Self::GmailImap(_) if is_at(&["gmail.com", "googlemail.com"]) => {
                format!("{}@gmail.com", name.replace('.', ""))
            }
            Self::Icloud(_) if is_at(&["icloud.com", "me.com", "mac.com"]) => format!("{name}@icloud.com"),
            _ => format!("{name}@{domain}"),
        }
    }

    /// Whether the account's server lists the other addresses it sends from, as the Gmail API
    /// does: they are read from it ([`Account::listed_aliases`]), and the person adds them there,
    /// not in Ore. Gmail's IMAP server lists none, so the person adds them in Ore.
    pub fn lists_senders(&self) -> bool {
        matches!(self, Self::Gmail)
    }
}

/// How an account files mail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Organization {
    /// Each message lives in exactly one folder (IMAP, Microsoft Graph). Archiving moves it.
    #[default]
    Folders,
    /// A message carries any number of labels (Gmail). Archiving takes the Inbox label off; the
    /// message stays in All Mail.
    Labels,
}

/// An address an account may send from: a Gmail "send as" alias, an iCloud+ custom domain, a shared
/// mailbox, or its own, with what its server says of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SenderAlias {
    pub email: String,
    /// The sender name for this address; empty sends under the account's display name.
    pub name: String,
    /// Where replies to mail sent from this address go; empty adds no Reply-To.
    pub reply_to: String,
    /// False for someone else's mailbox the person may send from (a shared support@): mail to it
    /// isn't mail to them, so Reply All keeps it.
    pub is_own: bool,
}

impl SenderAlias {
    pub fn new(email: impl Into<String>) -> Self {
        Self { email: email.into(), name: String::new(), reply_to: String::new(), is_own: true }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: AccountId,
    pub provider: Provider,
    pub organization: Organization,
    pub email: String,
    /// The sender name recipients see in From.
    pub display_name: String,
    /// What the person calls this account ("Work"); empty when they haven't named it.
    pub nickname: String,
    /// The other addresses it sends from. Its own is among them only where its server says more of it
    /// than that mail goes from it: new mail goes from another, the first here, or replies to it go
    /// elsewhere ([`Account::listed_aliases`]).
    pub aliases: Vec<SenderAlias>,
    /// Plain text the composer puts under new messages from this account; empty for none.
    pub signature: String,
    /// The person's filters for mail coming to it, in the order they made them.
    pub filters: Vec<Filter>,
    /// The addresses whose mail to it goes to Junk as it comes, as the person wrote them.
    pub blocked: Vec<String>,
    /// The senders the person sorted into a tab of the Inbox, in the order they sorted them: all
    /// their mail to it shows there, whatever it came in as.
    pub sorted: Vec<SortedSender>,
}

/// A sender the person sorted into a tab of the Inbox ([`crate::Action::Sort`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SortedSender {
    /// Their address, as their mail names it.
    pub email: String,
    pub category: Category,
}

impl Account {
    pub fn new(id: AccountId, provider: Provider, email: impl Into<String>, display_name: impl Into<String>) -> Self {
        Self {
            id,
            provider,
            organization: Organization::default(),
            email: email.into(),
            display_name: display_name.into(),
            nickname: String::new(),
            aliases: Vec::new(),
            signature: String::new(),
            filters: Vec::new(),
            blocked: Vec::new(),
            sorted: Vec::new(),
        }
    }

    pub fn with_organization(mut self, organization: Organization) -> Self {
        self.organization = organization;
        self
    }

    /// The account's own address, under its display name.
    pub fn address(&self) -> Address {
        Address::new(self.display_name.clone(), self.email.clone())
    }

    /// The name Ore shows for the account: its nickname, else the address.
    pub fn title(&self) -> &str {
        let nickname = self.nickname.trim();
        if nickname.is_empty() { &self.email } else { nickname }
    }

    /// Whether mail from `email` to the account goes to Junk as it comes.
    pub fn blocks(&self, email: &str) -> bool {
        self.blocked.iter().any(|blocked| same_email(blocked, email))
    }

    /// The blocked addresses with `email` among them (`blocked`), or not: Block and Unblock. Each
    /// address counts once, whatever its case.
    pub fn blocking(&self, email: &str, blocked: bool) -> Vec<String> {
        let mut list: Vec<String> = self.blocked.iter().filter(|b| !same_email(b, email)).cloned().collect();
        if blocked {
            list.push(email.trim().to_owned());
        }
        list
    }

    /// The tab the person sorted mail from `email` to the account into, when they did.
    pub fn sorts(&self, email: &str) -> Option<Category> {
        self.sorted.iter().find(|sorted| same_email(&sorted.email, email)).map(|sorted| sorted.category)
    }

    /// The senders sorted, with `email` sorted into `category` last, or sorted no more (`None`).
    /// Each address counts once, whatever its case.
    pub fn sorting(&self, email: &str, category: Option<Category>) -> Vec<SortedSender> {
        let mut list: Vec<SortedSender> =
            self.sorted.iter().filter(|sorted| !same_email(&sorted.email, email)).cloned().collect();
        if let Some(category) = category {
            list.push(SortedSender { email: email.trim().to_owned(), category });
        }
        list
    }

    /// Whether `email` is the person themself: mail to it comes where mail to the account's address
    /// does, or to an alias that counts as theirs. Reply All leaves these out.
    pub fn owns(&self, email: &str) -> bool {
        let mailbox = self.provider.mailbox_of(email);
        let is_mailbox = |own: &str| same_email(&self.provider.mailbox_of(own), &mailbox);
        is_mailbox(&self.email) || self.aliases.iter().any(|a| a.is_own && is_mailbox(&a.email))
    }

    /// The addresses that are the person's own in the account: its mailbox's, and the aliases of it.
    pub fn own_addresses(&self) -> impl Iterator<Item = &str> {
        let aliases = self.aliases.iter().filter(|alias| alias.is_own).map(|alias| &*alias.email);
        std::iter::once(&*self.email).chain(aliases)
    }

    /// Whether the account can send from `email`: its own address or any alias.
    pub fn can_send_from(&self, email: &str) -> bool {
        same_email(&self.email, email) || self.aliases.iter().any(|a| same_email(&a.email, email))
    }

    /// Every address the account sends from, the one new mail goes from first, each under the name it
    /// goes out with.
    pub fn senders(&self) -> Vec<Address> {
        let own = self.aliases.iter().all(|alias| !self.is_at(alias)).then(|| self.address());
        own.into_iter().chain(self.aliases.iter().map(|alias| self.alias_address(alias))).collect()
    }

    /// The address new mail goes from: the one the account's server sends from by default, where it
    /// says, else its own.
    pub fn default_sender(&self) -> Address {
        self.senders().into_iter().next().unwrap_or_else(|| self.address())
    }

    /// The addresses it sends from besides its own.
    pub fn other_senders(&self) -> impl Iterator<Item = &SenderAlias> {
        self.aliases.iter().filter(|alias| !self.is_at(alias))
    }

    /// Whether `alias` is the account's own address.
    fn is_at(&self, alias: &SenderAlias) -> bool {
        same_email(&alias.email, &self.email)
    }

    /// The From for mail written from `email`: that alias, or the account's own address, under the
    /// name it goes out with. An address the account sends from no more (an alias removed since)
    /// stands alone: nothing goes from it ([`can_send_from`](Self::can_send_from)), but what was
    /// written from it still says so.
    pub fn sender(&self, email: &str) -> Address {
        match self.aliases.iter().find(|alias| same_email(&alias.email, email)) {
            Some(alias) => self.alias_address(alias),
            None if same_email(&self.email, email) => self.address(),
            None => Address::email(email),
        }
    }

    /// Who to answer as when a message went to `recipients`: the first of them that is an address the
    /// account sends from, or whose mail comes to one, as mail to `support+x@` does to `support@`;
    /// else the one new mail goes from.
    pub fn reply_sender(&self, recipients: &[Address]) -> Address {
        let reached = recipients.iter().find_map(|recipient| self.sender_reached(&recipient.email));
        reached.unwrap_or_else(|| self.default_sender())
    }

    /// The address the account sends from that mail to `email` comes to: itself, when it is one.
    fn sender_reached(&self, email: &str) -> Option<Address> {
        if self.can_send_from(email) {
            return Some(self.sender(email));
        }
        let mailbox = self.provider.mailbox_of(email);
        self.senders().into_iter().find(|sender| same_email(&self.provider.mailbox_of(&sender.email), &mailbox))
    }

    /// Where replies to mail sent from `email` go, when not back to it: that address's Reply-To.
    pub fn reply_to(&self, email: &str) -> Option<Address> {
        let alias = self.aliases.iter().find(|a| same_email(&a.email, email))?;
        let reply_to = alias.reply_to.trim();
        (!reply_to.is_empty()).then(|| Address::email(reply_to))
    }

    /// Takes `edit`; false when it asked for what already was.
    pub fn edit(&mut self, edit: AccountEdit) -> bool {
        fn set<T: PartialEq>(field: &mut T, value: T) -> bool {
            let changed = *field != value;
            *field = value;
            changed
        }
        match edit {
            AccountEdit::Nickname(nickname) => set(&mut self.nickname, nickname),
            AccountEdit::DisplayName(name) => set(&mut self.display_name, name),
            AccountEdit::Aliases(aliases) => set(&mut self.aliases, aliases),
            AccountEdit::Signature(signature) => set(&mut self.signature, signature),
            AccountEdit::Filters(filters) => set(&mut self.filters, filters),
            AccountEdit::Blocked(blocked) => set(&mut self.blocked, blocked),
            AccountEdit::Sorted(sorted) => set(&mut self.sorted, sorted),
        }
    }

    /// The other addresses the account sends from, as the person writes them: separated by commas.
    pub fn aliases_text(&self) -> String {
        self.other_senders().map(|alias| alias.email.as_str()).collect::<Vec<_>>().join(", ")
    }

    /// `typed`, the other addresses the account sends from as the person wrote them (separated by
    /// commas, semicolons or line breaks), as its aliases: an address it had already keeps what is
    /// stored with it, and its own address or one written twice counts once. `Err` with the
    /// entries that name no address a server could take mail for, as written.
    pub fn read_aliases(&self, typed: &str) -> Result<Vec<SenderAlias>, Vec<String>> {
        let entries = typed.split([',', ';', '\n', '\r']).map(str::trim).filter(|entry| !entry.is_empty());
        let (addresses, invalid): (Vec<&str>, Vec<&str>) = entries.partition(|entry| names_a_mailbox(entry));
        if !invalid.is_empty() {
            return Err(invalid.into_iter().map(str::to_owned).collect());
        }
        let mut aliases: Vec<SenderAlias> = Vec::new();
        for email in addresses {
            if same_email(email, &self.email) || aliases.iter().any(|alias| same_email(&alias.email, email)) {
                continue;
            }
            let kept = self.aliases.iter().find(|alias| same_email(&alias.email, email));
            aliases.push(kept.cloned().unwrap_or_else(|| SenderAlias::new(email)));
        }
        Ok(aliases)
    }

    /// `listed`, the addresses the account's server lists it as sending from, the one it sends new mail
    /// from first, as its aliases: one listed twice counts once; one no server could take mail for, not
    /// at all; and its own only where that says anything.
    pub fn listed_aliases(&self, listed: Vec<SenderAlias>) -> Vec<SenderAlias> {
        let mut aliases: Vec<SenderAlias> = Vec::with_capacity(listed.len());
        for mut alias in listed {
            alias.email = alias.email.trim().to_owned();
            if names_a_mailbox(&alias.email) && !aliases.iter().any(|kept| same_email(&kept.email, &alias.email)) {
                aliases.push(alias);
            }
        }
        if aliases.first().is_some_and(|first| self.is_at(first) && first.reply_to.trim().is_empty()) {
            aliases.remove(0);
        }
        aliases
    }

    fn alias_address(&self, alias: &SenderAlias) -> Address {
        let name = if alias.name.trim().is_empty() { &self.display_name } else { &alias.name };
        Address::new(name.clone(), alias.email.clone())
    }
}

/// A change the person makes to an account: what it is called, how its mail goes out and what
/// happens to mail coming in. The rest (its address, its provider, how it files mail) is its
/// server's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountEdit {
    /// What Ore calls it; empty for its address.
    Nickname(String),
    /// The sender name recipients see on its mail.
    DisplayName(String),
    /// The other addresses it sends from.
    Aliases(Vec<SenderAlias>),
    /// Plain text put under the messages written from it; empty for none.
    Signature(String),
    /// Its filters, in place of those it had.
    Filters(Vec<Filter>),
    /// The addresses it blocks, in place of those it blocked ([`Account::blocking`]).
    Blocked(Vec<String>),
    /// The senders sorted into tabs of its Inbox, in place of those sorted
    /// ([`Account::sorting`]).
    Sorted(Vec<SortedSender>),
}

/// Whether `entry` is an address a server could take mail for: one `@`, and a dotted domain.
pub(crate) fn names_a_mailbox(entry: &str) -> bool {
    let Some((local, domain)) = entry.split_once('@') else { return false };
    is_envelope_path(entry)
        && !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

#[cfg(test)]
mod tests;

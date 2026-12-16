//! The tabs of the Inbox, as Gmail sorts it: Primary for what people write, Promotions for deals
//! and offers, Social for what social networks send, Updates for receipts, bills and notices,
//! Forums for mailing lists. Each message comes in as one category ([`crate::Message::category`]):
//! its server's word for it where the server sorts mail itself (Gmail's category labels), else
//! Ore's guess from how it was sent ([`Category::guess`]). The person has the last word: a sender
//! they sort into a tab ([`crate::Action::Sort`]) is kept with its account
//! ([`crate::Account::sorted`]), and all its mail shows there from then on
//! ([`crate::MailStore::category_of`]).
//!
//! Which categories have tabs of their own is the person's choice ([`Tabs`]). Mail of a category
//! without one shows under Primary, as Gmail has it; with none, the Inbox is one list.

use crate::Address;

/// Which tab of the Inbox a message belongs in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    /// What people write: everything the other categories don't take.
    #[default]
    Primary,
    /// Deals, offers and other marketing mail.
    Promotions,
    /// What social networks and media sites send.
    Social,
    /// Receipts, confirmations, bills, statements and other notices.
    Updates,
    /// Mail from online groups, discussion boards and mailing lists.
    Forums,
}

impl Category {
    /// Every category, in the order the Inbox's tabs stand.
    pub const ALL: [Self; 5] = [Self::Primary, Self::Promotions, Self::Social, Self::Updates, Self::Forums];

    /// What its tab is called.
    pub fn title(self) -> &'static str {
        match self {
            Self::Primary => "Primary",
            Self::Promotions => "Promotions",
            Self::Social => "Social",
            Self::Updates => "Updates",
            Self::Forums => "Forums",
        }
    }

    /// What mail its tab holds, as Settings says it.
    pub fn detail(self) -> &'static str {
        match self {
            Self::Primary => "Mail from people, and anything the other tabs don’t take.",
            Self::Promotions => "Deals, offers and other marketing mail.",
            Self::Social => "Mail from social networks and media sites.",
            Self::Updates => "Receipts, confirmations, bills and statements.",
            Self::Forums => "Mail from online groups, discussion boards and mailing lists.",
        }
    }

    /// The name it is kept under. Never changed: what an earlier Ore kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Promotions => "promotions",
            Self::Social => "social",
            Self::Updates => "updates",
            Self::Forums => "forums",
        }
    }

    /// The category kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|category| category.name() == name)
    }

    /// Ore's guess at the category of a message from `from` about `subject`, sent as `traits`
    /// say, as Gmail sorts mail its own way: mail people write stays in Primary, and only mail a
    /// machine or a list sent goes elsewhere. A social network's mail is Social, a discussion
    /// list's Forums; of the rest, what reads as a receipt or a notice is Updates, what reads as
    /// an offer or comes from a marketing address is Promotions, and other bulk mail is Promotions
    /// unless a machine's notice address sent it.
    pub fn guess(from: &Address, subject: &str, traits: Traits) -> Self {
        let sender = Sender::of(&from.email);
        if sender.is_social() {
            return Self::Social;
        }
        if traits.discussion {
            return Self::Forums;
        }
        let notices = traits.automated || sender.sends_notices();
        let markets = sender.markets();
        if !notices && !markets && !traits.bulk {
            return Self::Primary;
        }
        let subject = subject.to_lowercase();
        if says_any(&subject, TRANSACTIONS) {
            Self::Updates
        } else if markets || says_any(&subject, OFFERS) || !notices {
            Self::Promotions
        } else {
            Self::Updates
        }
    }
}

/// What a message's header block says of how it was sent: what tells mail a person wrote from
/// mail a list or a machine sent. Each is a fact of its own, read from a field of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Traits {
    /// It came through a list its members write to (`List-Post`), as a group's or a forum's mail
    /// does.
    pub discussion: bool,
    /// It was sent to many at once: it came through a list (`List-Id`), says how to stop it
    /// (`List-Unsubscribe`), or its `Precedence` is bulk, list or junk.
    pub bulk: bool,
    /// A program sent it of its own accord (`Auto-Submitted` other than `no`).
    pub automated: bool,
}

/// Which categories have tabs of their own in the Inbox, beside All and Primary: mail of a
/// category without one shows under Primary. With none, the Inbox shows as one list. Primary,
/// where the rest goes, is never left out while there are tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tabs(u8);

impl Tabs {
    /// No tabs: the Inbox is one list.
    pub const NONE: Self = Self(0);

    /// Gmail's own: Promotions, Social and Updates.
    pub const DEFAULT: Self =
        Self::NONE.with(Category::Promotions, true).with(Category::Social, true).with(Category::Updates, true);

    /// These tabs with `category`'s on or off. Primary's goes with the others, and is no one's
    /// to turn on or off.
    pub const fn with(self, category: Category, on: bool) -> Self {
        let bit = Self::bit(category);
        if on { Self(self.0 | bit) } else { Self(self.0 & !bit) }
    }

    /// Whether the Inbox has tabs at all.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether `category` has a tab of its own: Primary while there are tabs.
    pub const fn has(self, category: Category) -> bool {
        match category {
            Category::Primary => !self.is_empty(),
            category => self.0 & Self::bit(category) != 0,
        }
    }

    /// The tab mail of `category` shows under: its own, or Primary's when it has none.
    pub const fn tab_of(self, category: Category) -> Category {
        if self.has(category) { category } else { Category::Primary }
    }

    /// The categories with tabs, in the order the tabs stand: Primary first, none without tabs.
    pub fn categories(self) -> impl Iterator<Item = Category> {
        Category::ALL.into_iter().filter(move |category| self.has(*category))
    }

    /// The names of the categories with tabs beside Primary, to keep them by
    /// ([`Category::name`]).
    pub fn names(self) -> Vec<&'static str> {
        self.categories().filter(|category| *category != Category::Primary).map(Category::name).collect()
    }

    /// The tabs `names` keeps: each name of a category beside Primary turns its tab on; names
    /// not known are passed over.
    pub fn named<S: AsRef<str>>(names: &[S]) -> Self {
        names.iter().filter_map(|name| Category::named(name.as_ref())).fold(Self::NONE, |tabs, c| tabs.with(c, true))
    }

    const fn bit(category: Category) -> u8 {
        match category {
            Category::Primary => 0,
            category => 1 << category as u8,
        }
    }
}

impl Default for Tabs {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Some of the categories: those a search looks in (`category:`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Categories(u8);

impl Categories {
    const EVERY: Self = Self((1 << Category::ALL.len()) - 1);

    /// `category` alone.
    pub const fn only(category: Category) -> Self {
        Self(1 << category as u8)
    }

    /// Every category but these.
    pub const fn others(self) -> Self {
        Self(Self::EVERY.0 & !self.0)
    }

    /// Those in both.
    pub const fn and(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Those in either.
    pub const fn or(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether there are none: mail asked to be in two categories at once, or in one and not.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn has(self, category: Category) -> bool {
        self.0 & Self::only(category).0 != 0
    }

    /// Each of them, in the order the Inbox's tabs stand.
    pub fn iter(self) -> impl Iterator<Item = Category> {
        Category::ALL.into_iter().filter(move |category| self.has(*category))
    }
}

/// Domains social networks and media sites send their mail from. A subdomain is theirs too.
const SOCIAL: &[&str] = &[
    "bsky.app",
    "discord.com",
    "discordapp.com",
    "facebook.com",
    "facebookmail.com",
    "instagram.com",
    "line.me",
    "linkedin.com",
    "mastodon.social",
    "medium.com",
    "meetup.com",
    "nextdoor.com",
    "pinterest.com",
    "quora.com",
    "reddit.com",
    "redditmail.com",
    "snapchat.com",
    "threads.net",
    "tiktok.com",
    "tumblr.com",
    "twitter.com",
    "x.com",
    "youtube.com",
];

/// Words of a local part a machine sends notices from: `no-reply`, `billing`, `alerts`.
const NOTICE_SENDERS: &[&str] = &[
    "account",
    "accounts",
    "alert",
    "alerts",
    "automated",
    "billing",
    "booking",
    "bookings",
    "bounce",
    "builds",
    "calendar",
    "donotreply",
    "invoice",
    "invoices",
    "mailer-daemon",
    "noreply",
    "notification",
    "notifications",
    "notify",
    "order",
    "orders",
    "postmaster",
    "receipt",
    "receipts",
    "security",
    "statements",
    "update",
    "updates",
];

/// Words of a local part marketing is sent from: `news`, `deals`, `offers`.
const MARKETING_SENDERS: &[&str] = &[
    "deal",
    "deals",
    "marketing",
    "news",
    "newsletter",
    "newsletters",
    "offer",
    "offers",
    "promo",
    "promos",
    "promotion",
    "promotions",
    "sale",
    "sales",
    "shop",
    "store",
];

/// What a subject says that makes a machine's mail a receipt or a notice, in lowercase.
const TRANSACTIONS: &[&str] = &[
    "booking",
    "confirm",
    "delivered",
    "delivery",
    "invoice",
    "itinerary",
    "order",
    "password",
    "payment",
    "receipt",
    "reservation",
    "security",
    "shipped",
    "sign-in",
    "statement",
    "verification",
    "verify",
    "your bill",
    "การจอง",
    "คำสั่งซื้อ",
    "ชำระ",
    "ใบเสร็จ",
    "ใบแจ้ง",
    "ยืนยัน",
    "รหัสผ่าน",
];

/// What a subject says that makes mail an offer, in lowercase.
const OFFERS: &[&str] = &[
    "% off",
    "coupon",
    "deal",
    "discount",
    "free shipping",
    "last chance",
    "limited time",
    "offer",
    "sale",
    "ส่วนลด",
    "ดีล",
    "ลดราคา",
    "โปรโมชั่น",
    "โปรโมชัน",
];

/// Whether `text`, in lowercase, says any of `words`: a word in Latin letters where a word of
/// `text` starts ("offer" in "offers", not "deal" in "ideal"), one in a script written without
/// spaces, as Thai is, anywhere.
fn says_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| {
        let latin = word.starts_with(|c: char| c.is_ascii_alphanumeric());
        text.match_indices(word).any(|(at, _)| !latin || !text[..at].ends_with(char::is_alphanumeric))
    })
}

/// A sender's address, in its parts.
struct Sender {
    /// The words of its local part, in lowercase: `no-reply` and `noreply` are one.
    words: Vec<String>,
    /// Its domain, in lowercase, without a trailing dot.
    domain: String,
}

impl Sender {
    fn of(email: &str) -> Self {
        let email = email.trim().to_lowercase();
        let (local, domain) = email.rsplit_once('@').unwrap_or((email.as_str(), ""));
        let joined = local.replace(['-', '_'], "");
        let mut words: Vec<String> =
            local.split(['.', '-', '_', '+']).filter(|word| !word.is_empty()).map(str::to_owned).collect();
        // `no-reply`, `do_not_reply`, `mailer-daemon`: the whole local part, joined, is a word too.
        words.extend([joined, local.to_owned()]);
        Self { words, domain: domain.trim_end_matches('.').to_owned() }
    }

    fn is_social(&self) -> bool {
        SOCIAL.iter().any(|social| {
            self.domain == *social || self.domain.strip_suffix(social).is_some_and(|sub| sub.ends_with('.'))
        })
    }

    fn sends_notices(&self) -> bool {
        self.says_any(NOTICE_SENDERS)
    }

    fn markets(&self) -> bool {
        self.says_any(MARKETING_SENDERS)
    }

    fn says_any(&self, words: &[&str]) -> bool {
        self.words.iter().any(|word| words.contains(&word.as_str()))
    }
}

#[cfg(test)]
mod tests;

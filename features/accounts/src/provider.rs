//! Each way to add an account as the person sees it: the mark that stands for its mail, what that
//! covers, and where its password comes from; and the row it is chosen by.

use ore_core::adding::{Kind, Offer, Preset, Via};
use ore_ui::{icons, space, widgets};
use rune::{El, Icon, col, icon, row, text};
use rune_kit::Kit;

use crate::{AccountsHost, Event, act};

/// A row's mark, and the chevron at its end.
const ROW_MARK: f32 = 4.0 * space::GRID;
const ROW_CHEVRON: f32 = 2.0 * space::GRID;
/// The room around a row's mark and words, and between them.
const ROW_INSET: f32 = space::SM + space::XS;
/// From where a row's words start, as the lines between rows do.
pub(crate) const ROW_WORDS: f32 = ROW_INSET + ROW_MARK + ROW_INSET;

/// What stands for a provider's mail: no one's logo, which is theirs to give.
enum Mark {
    Glyph(&'static Icon),
    /// The name, or as much of it as it is known by.
    Letters(&'static str),
}

/// The mark of the mail `offer` adds, on a tile `side` points square.
pub(crate) fn mark(k: &Kit, offer: Offer, side: f32) -> El {
    let mark = match offer {
        Offer::Password(Kind::Gmail) | Offer::Web(Via::OwnGoogle | Via::FounderGoogle) => Mark::Glyph(&icons::MAIL),
        Offer::Password(Kind::Icloud) => Mark::Glyph(&icons::CLOUD),
        Offer::Web(Via::Microsoft) => Mark::Glyph(&icons::TILES),
        Offer::Password(Kind::Imap) => Mark::Glyph(&icons::SERVER),
        Offer::Password(Kind::Preset(preset)) => Mark::Letters(match preset {
            Preset::Yahoo => "Y!",
            Preset::Aol => "Aol",
            Preset::Zoho => "Z",
            Preset::Fastmail => "F",
            Preset::Gmx => "GMX",
            Preset::Yandex => "Ya",
            Preset::MailRu => "@",
            Preset::Qq => "QQ",
            Preset::NetEase => "163",
            Preset::Naver => "N",
        }),
    };
    match mark {
        Mark::Glyph(glyph) => widgets::glyph_tile(k, glyph, side, side / 2.0),
        Mark::Letters(letters) => widgets::letter_tile(k, letters, side),
    }
}

/// What `offer` covers, in a few words beside its name.
pub(crate) fn covers(offer: Offer) -> &'static str {
    match offer {
        Offer::Password(Kind::Gmail) | Offer::Web(Via::OwnGoogle | Via::FounderGoogle) => "Gmail and Google Workspace",
        Offer::Password(Kind::Icloud) => "Addresses at icloud.com, me.com and mac.com",
        Offer::Web(Via::Microsoft) => "Outlook.com and Microsoft 365",
        Offer::Password(Kind::Imap) => "Any provider with IMAP and SMTP",
        Offer::Password(Kind::Preset(preset)) => match preset {
            Preset::Yahoo => "Addresses at yahoo.com and Yahoo’s other domains",
            Preset::Aol => "Addresses at aol.com and AOL’s other domains",
            Preset::Zoho => "Zoho’s own addresses, and domains kept there",
            Preset::Fastmail => "Fastmail’s own addresses, and domains kept there",
            Preset::Gmx => "Addresses at gmx.com, gmx.net and GMX’s other domains",
            Preset::Yandex => "Yandex’s own addresses, and domains kept there",
            Preset::MailRu => "Addresses at mail.ru, inbox.ru, list.ru and bk.ru",
            Preset::Qq => "Addresses at qq.com",
            Preset::NetEase => "Addresses at 163.com, 126.com and yeah.net",
            Preset::Naver => "Addresses at naver.com",
        },
    }
}

/// Where an account's password comes from, under the field that asks for it.
pub(crate) struct Help {
    /// What the person has to know first, in a sentence or two.
    pub note: &'static str,
    /// What they do on `page`, as a link says it.
    pub does: &'static str,
    pub page: &'static str,
}

/// Where the password of an account of `kind` comes from; none for a server Ore knows nothing of.
pub(crate) fn help(kind: Kind) -> Option<Help> {
    let help = |note, does, page| Some(Help { note, does, page });
    match kind {
        Kind::Gmail => help(
            "Not your Google password. Google offers app passwords once 2‑Step Verification is on.",
            "Create One",
            "https://myaccount.google.com/apppasswords",
        ),
        Kind::Icloud => help(
            "Not your Apple Account’s password. Make one for Ore under Sign-In and Security.",
            "Create One",
            "https://account.apple.com/account/manage",
        ),
        Kind::Preset(preset) => match preset {
            Preset::Yahoo => help(
                "Not your Yahoo password. Make one for Ore under Account Security.",
                "How to Create One",
                "https://help.yahoo.com/kb/SLN15241.html",
            ),
            Preset::Aol => help(
                "Not your AOL password. Make one for Ore under Account Security.",
                "How to Create One",
                "https://help.aol.com/articles/create-and-manage-app-password",
            ),
            Preset::Zoho => help(
                "Turn on IMAP Access in Zoho Mail’s settings first. With two-factor authentication on, enter an \
                 app-specific password.",
                "How to Turn On IMAP",
                "https://www.zoho.com/mail/help/imap-access.html",
            ),
            Preset::Fastmail => help(
                "Not your Fastmail password. Make one under Privacy & Security; the Basic plan has none.",
                "How to Create One",
                "https://www.fastmail.com/help/articles/360058752854/app-passwords/",
            ),
            Preset::Gmx => help(
                "Turn on POP3 & IMAP in GMX’s settings first. With two-factor authentication on, enter an \
                 application-specific password.",
                "How to Turn On IMAP",
                "https://support.gmx.com/pop-imap/toggle.html",
            ),
            Preset::Yandex => help(
                "Not your Yandex password. Allow IMAP and app passwords in Yandex Mail’s settings, under Email \
                 clients.",
                "Create One",
                "https://id.yandex.com/security/app-passwords",
            ),
            Preset::MailRu => help(
                "Not your Mail.ru password. Make one in Mail.ru’s settings, under Security.",
                "How to Create One",
                "https://help.mail.ru/mail/login/mailer/",
            ),
            Preset::Qq => help(
                "Not your QQ password. QQ Mail gives you one when you turn on IMAP in its settings.",
                "Open QQ Mail",
                "https://mail.qq.com",
            ),
            Preset::NetEase => help(
                "Not your NetEase password. NetEase gives you one when you turn on IMAP in its settings.",
                "Open NetEase Mail",
                "https://mail.163.com",
            ),
            Preset::Naver => help(
                "Not your Naver password. Turn on 2-step verification, and IMAP/SMTP in Naver Mail’s settings, \
                 first.",
                "How to Turn On IMAP",
                "https://help.naver.com/service/30029/contents/21344",
            ),
        },
        Kind::Imap => None,
    }
}

/// What an offer's keys end in.
pub(crate) fn slug(offer: Offer) -> &'static str {
    match offer {
        Offer::Password(Kind::Gmail) | Offer::Web(Via::OwnGoogle | Via::FounderGoogle) => "gmail",
        Offer::Password(Kind::Icloud) => "icloud",
        Offer::Web(Via::Microsoft) => "outlook",
        Offer::Password(Kind::Imap) => "other",
        Offer::Password(Kind::Preset(preset)) => match preset {
            Preset::Yahoo => "yahoo",
            Preset::Aol => "aol",
            Preset::Zoho => "zoho",
            Preset::Fastmail => "fastmail",
            Preset::Gmx => "gmx",
            Preset::Yandex => "yandex",
            Preset::MailRu => "mail-ru",
            Preset::Qq => "qq",
            Preset::NetEase => "netease",
            Preset::Naver => "naver",
        },
    }
}

/// What a row goes on to, and how it says so.
pub(crate) struct Choice {
    pub name: &'static str,
    pub covers: &'static str,
    /// The offer whose mark it bears.
    pub marked: Offer,
    /// What pressing it does to the sheet.
    pub does: Event<'static>,
}

impl Choice {
    /// The row that goes on to the form of `offer`.
    pub(crate) fn of(offer: Offer) -> Self {
        Self { name: offer.name(), covers: covers(offer), marked: offer, does: Event::Add(offer) }
    }

    /// The row: its mark, its name and what it covers, and a chevron. `corners` round it where it meets
    /// the edge of what it lies in.
    pub(crate) fn row<H: AccountsHost>(self, k: &Kit, corners: [f32; 4]) -> El {
        let Self { name, covers, marked, does } = self;
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .child(text(name).font(k.ty.ui_medium).color(k.c.text_base).truncate())
            .child(text(covers).font(k.ty.caption()).color(k.c.text_muted).truncate());
        let choice = row()
            .w_full()
            .gap(ROW_INSET)
            .padding(ROW_INSET)
            .center_y()
            .corners(corners)
            .focusable(true)
            .press_on_return()
            .role("button")
            .label(format!("{name}, {covers}"))
            .on_press(move |host: &mut H| act(host, does.clone()))
            .child(mark(k, marked, ROW_MARK))
            .child(words)
            .child(icon(&icons::DISCLOSURE, ROW_CHEVRON).color(k.c.icon_faint).a11y_hidden());
        k.interactive(choice)
    }
}

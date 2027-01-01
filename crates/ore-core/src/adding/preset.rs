//! Mail providers whose servers Ore knows, so the person enters an address and a password alone. Each
//! is an IMAP account like any other once it is added: what a [`Preset`] knows is where its servers
//! are, which username they take, and what they take for a password ([`Passcode`]).
//!
//! Where each says so: [Yahoo](https://help.yahoo.com/kb/SLN3697.html),
//! [AOL](https://help.aol.com/articles/how-do-i-use-other-email-applications-to-send-and-receive-my-aol-mail),
//! [Zoho](https://www.zoho.com/mail/help/imap-access.html),
//! [Fastmail](https://www.fastmail.com/help/articles/1500000278342/),
//! [GMX](https://support.gmx.com/pop-imap/imap/server.html),
//! [Yandex](https://www.yandex.com/support/yandex-360/customers/mail/en/mail-clients/others.html),
//! [Mail.ru](https://help.mail.ru/mail/login/mailer/) and
//! [Naver](https://help.naver.com/service/30029/contents/21344). QQ Mail's and NetEase's are as
//! [Thunderbird](https://autoconfig.thunderbird.net/v1.1/qq.com) knows them.

use crate::{Protocol, Security, Server, Servers};

use super::local_part;

/// A mail provider whose servers Ore knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    Yahoo,
    Aol,
    Zoho,
    Fastmail,
    Gmx,
    Yandex,
    MailRu,
    Qq,
    NetEase,
    Naver,
}

/// What an account's servers take for a password.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Passcode {
    /// The account's own password.
    Password,
    /// A password the person makes for one app, which their provider shows once.
    AppPassword,
    /// An app password, as Apple calls it.
    AppSpecificPassword,
    /// An app password, as QQ Mail and NetEase call it.
    AuthorizationCode,
}

impl Passcode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Password => "Password",
            Self::AppPassword => "App Password",
            Self::AppSpecificPassword => "App-Specific Password",
            Self::AuthorizationCode => "Authorization Code",
        }
    }

    /// What it is in a sentence, with its article: “an app password”.
    pub(super) fn in_words(self) -> &'static str {
        match self {
            Self::Password => "the account’s password",
            Self::AppPassword => "an app password",
            Self::AppSpecificPassword => "an app-specific password",
            Self::AuthorizationCode => "an authorization code",
        }
    }

    /// Whether the provider made it, out of letters and digits alone: any space in it is from how it
    /// was shown.
    pub(super) fn is_made(self) -> bool {
        self != Self::Password
    }
}

/// Where a provider's servers are: its IMAP server, private from the first byte, then its SMTP server.
type Hosts = [&'static str; 2];

/// What Ore knows of a provider.
struct Known {
    name: &'static str,
    /// Its servers for every address but those of [`Self::apart`].
    hosts: Hosts,
    /// The servers it keeps the addresses at some domains on, apart from the others.
    apart: &'static [(&'static [&'static str], Hosts)],
    smtp_security: Security,
    passcode: Passcode,
    /// An address as it gives them, to show the shape of one.
    example: &'static str,
}

impl Known {
    const fn new(name: &'static str, hosts: Hosts, passcode: Passcode, example: &'static str) -> Self {
        Self { name, hosts, apart: &[], smtp_security: Security::Tls, passcode, example }
    }

    /// Its servers for the address at `domain`.
    fn hosts_of(&self, domain: &str) -> Hosts {
        let at = |domains: &[&str]| domains.iter().any(|each| each.eq_ignore_ascii_case(domain));
        self.apart.iter().find(|(domains, _)| at(domains)).map_or(self.hosts, |&(_, hosts)| hosts)
    }
}

const YAHOO: Known =
    Known::new("Yahoo Mail", ["imap.mail.yahoo.com", "smtp.mail.yahoo.com"], Passcode::AppPassword, "you@yahoo.com");
const AOL: Known = Known::new("AOL Mail", ["imap.aol.com", "smtp.aol.com"], Passcode::AppPassword, "you@aol.com");
/// Zoho keeps the mail of the domains people bring apart from that of the addresses it gives.
const ZOHO: Known = Known {
    apart: &[(&["zohomail.com", "zoho.com"], ["imap.zoho.com", "smtp.zoho.com"])],
    ..Known::new("Zoho Mail", ["imappro.zoho.com", "smtppro.zoho.com"], Passcode::Password, "you@zohomail.com")
};
const FASTMAIL: Known =
    Known::new("Fastmail", ["imap.fastmail.com", "smtp.fastmail.com"], Passcode::AppPassword, "you@fastmail.com");
/// The GMX of the German-speaking countries is a service of its own.
const GMX: Known = Known {
    apart: &[(
        &["gmx.net", "gmx.de", "gmx.at", "gmx.ch", "gmx.eu", "gmx.biz", "gmx.org", "gmx.info"],
        ["imap.gmx.net", "mail.gmx.net"],
    )],
    ..Known::new("GMX", ["imap.gmx.com", "mail.gmx.com"], Passcode::Password, "you@gmx.com")
};
const YANDEX: Known =
    Known::new("Yandex Mail", ["imap.yandex.com", "smtp.yandex.com"], Passcode::AppPassword, "you@yandex.com");
const MAIL_RU: Known = Known::new("Mail.ru", ["imap.mail.ru", "smtp.mail.ru"], Passcode::AppPassword, "you@mail.ru");
const QQ: Known = Known::new("QQ Mail", ["imap.qq.com", "smtp.qq.com"], Passcode::AuthorizationCode, "you@qq.com");
const NETEASE: Known = Known {
    apart: &[(&["126.com"], ["imap.126.com", "smtp.126.com"]), (&["yeah.net"], ["imap.yeah.net", "smtp.yeah.net"])],
    ..Known::new("NetEase Mail", ["imap.163.com", "smtp.163.com"], Passcode::AuthorizationCode, "you@163.com")
};
const NAVER: Known = Known {
    smtp_security: Security::StartTls,
    ..Known::new("Naver Mail", ["imap.naver.com", "smtp.naver.com"], Passcode::AppPassword, "you@naver.com")
};

impl Preset {
    /// The providers, in the order the person is offered them: the best known first.
    pub const ALL: [Self; 10] = [
        Self::Yahoo,
        Self::Aol,
        Self::Zoho,
        Self::Fastmail,
        Self::Gmx,
        Self::Yandex,
        Self::MailRu,
        Self::Qq,
        Self::NetEase,
        Self::Naver,
    ];

    fn known(self) -> &'static Known {
        match self {
            Self::Yahoo => &YAHOO,
            Self::Aol => &AOL,
            Self::Zoho => &ZOHO,
            Self::Fastmail => &FASTMAIL,
            Self::Gmx => &GMX,
            Self::Yandex => &YANDEX,
            Self::MailRu => &MAIL_RU,
            Self::Qq => &QQ,
            Self::NetEase => &NETEASE,
            Self::Naver => &NAVER,
        }
    }

    pub fn name(self) -> &'static str {
        self.known().name
    }

    pub fn passcode(self) -> Passcode {
        self.known().passcode
    }

    /// An address as the provider gives them, to show the shape of one.
    pub fn example(self) -> &'static str {
        self.known().example
    }

    /// The servers of the account at `email`, signed in to as the whole address.
    pub fn servers(self, email: &str) -> Servers {
        let known = self.known();
        let [imap, smtp] = known.hosts_of(email.rsplit_once('@').map_or("", |(_, domain)| domain));
        let server =
            |host, security: Security, protocol| Server::new(host, security.usual_port(protocol), security, email);
        Servers {
            imap: server(imap, Security::Tls, Protocol::Imap),
            smtp: server(smtp, known.smtp_security, Protocol::Smtp),
        }
    }

    /// The usernames its servers may take for `email`, in the order to try them: the whole address, and
    /// at Yandex, which asks for it there, the name before the `@`.
    pub(super) fn usernames(self, email: &str) -> Vec<String> {
        let mut usernames = vec![email.to_owned()];
        if self == Self::Yandex {
            usernames.push(local_part(email).to_owned());
        }
        usernames
    }

    /// The provider an account on `servers` is with, when it is one Ore knows.
    pub fn of(servers: &Servers) -> Option<Self> {
        let keeps = |[imap, _]: Hosts| imap == servers.imap.host;
        Self::ALL.into_iter().find(|preset| {
            let known = preset.known();
            keeps(known.hosts) || known.apart.iter().any(|&(_, hosts)| keeps(hosts))
        })
    }
}

#[cfg(test)]
mod tests;

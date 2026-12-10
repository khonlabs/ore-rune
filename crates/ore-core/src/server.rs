//! The servers an account that keeps its mail on IMAP signs in to: the IMAP server its mail is
//! kept on, and the SMTP server it is sent through. A preset (iCloud, Gmail) gives them, or the
//! person does. Every connection is made private, from its first byte or before anything else is
//! said: there is no setting that sends a password in the clear.

/// How a connection to a server is made private.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Security {
    /// TLS from the first byte: IMAP on 993, SMTP on 465.
    Tls,
    /// A plain connection the server is asked to make private before anything else is said
    /// (STARTTLS): SMTP on 587, IMAP on 143.
    StartTls,
}

impl Security {
    /// The ways, in the order the person is offered them.
    pub const ALL: [Self; 2] = [Self::Tls, Self::StartTls];

    pub fn name(self) -> &'static str {
        match self {
            Self::Tls => "TLS",
            Self::StartTls => "STARTTLS",
        }
    }

    /// The port a server of `protocol` usually listens on for connections made private this way.
    pub fn usual_port(self, protocol: Protocol) -> u16 {
        match (protocol, self) {
            (Protocol::Imap, Self::Tls) => 993,
            (Protocol::Imap, Self::StartTls) => 143,
            (Protocol::Smtp, Self::Tls) => 465,
            (Protocol::Smtp, Self::StartTls) => 587,
        }
    }
}

/// What a server of an IMAP account is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Protocol {
    /// Keeping its mail.
    Imap,
    /// Sending it.
    Smtp,
}

impl Protocol {
    pub fn name(self) -> &'static str {
        match self {
            Self::Imap => "IMAP",
            Self::Smtp => "SMTP",
        }
    }
}

/// One server: where it is, how a connection to it is made private, and the name the account
/// signs in to it with.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub username: String,
}

impl Server {
    pub fn new(host: impl Into<String>, port: u16, security: Security, username: impl Into<String>) -> Self {
        Self { host: host.into(), port, security, username: username.into() }
    }
}

/// The servers of an account that keeps its mail on IMAP.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Servers {
    /// Where its mail is kept.
    pub imap: Server,
    /// What its mail is sent through.
    pub smtp: Server,
}

impl Servers {
    /// iCloud Mail's servers, signed in to as `imap_username` and `smtp_username`: which form of
    /// the address each one takes is found when the account is added.
    pub fn icloud(imap_username: impl Into<String>, smtp_username: impl Into<String>) -> Self {
        Self {
            imap: Server::new("imap.mail.me.com", 993, Security::Tls, imap_username),
            smtp: Server::new("smtp.mail.me.com", 587, Security::StartTls, smtp_username),
        }
    }

    /// Gmail's servers, signed in to as `email`, the whole address, on both.
    pub fn gmail(email: impl Into<String>) -> Self {
        let email = email.into();
        Self {
            imap: Server::new("imap.gmail.com", 993, Security::Tls, email.clone()),
            smtp: Server::new("smtp.gmail.com", 465, Security::Tls, email),
        }
    }
}

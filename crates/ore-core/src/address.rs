/// A person or mailbox as a header names them: `Ploy Srisuk <ploy@example.com>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Address {
    /// The display name, empty when the sender gave none.
    pub name: String,
    pub email: String,
}

impl Address {
    pub fn new(name: impl Into<String>, email: impl Into<String>) -> Self {
        Self { name: name.into(), email: email.into() }
    }

    /// An address without a display name.
    pub fn email(email: impl Into<String>) -> Self {
        Self { name: String::new(), email: email.into() }
    }

    /// The name people recognise: the display name, or the address when there is none.
    pub fn display_name(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() { &self.email } else { name }
    }

    /// Whether this is `email`, whatever its case and surrounding space.
    pub fn is(&self, email: &str) -> bool {
        same_email(&self.email, email)
    }
}

/// Whether two addresses name the same mailbox. Domains are case-insensitive, and in practice so is
/// every local part a person types, so the whole address is compared without case.
pub fn same_email(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

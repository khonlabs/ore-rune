//! The system Ore runs on, where what it does with a file depends on it: which files run code,
//! which names the file system takes.

/// A desktop system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
    /// Linux and the other Unix desktops.
    Linux,
}

impl Platform {
    /// The system Ore runs on.
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

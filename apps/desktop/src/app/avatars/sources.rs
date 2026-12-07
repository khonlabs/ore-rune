//! Where logos come from: the web, through Google's favicon service ([`WebLogos`]), or, for a run
//! that must reach nothing outside (the demo, the scenes, tests), marks drawn for the demo's
//! companies ([`DemoLogos`]).

use std::sync::Arc;

use ore_core::avatar::Answer;
use ore_net::{Fetch, FetchError};

/// What answers for a domain's logo.
pub(crate) trait LogoSource: Send + Sync {
    /// What is known of `domain`'s logo: its picture as it came, that it has none, or that it
    /// couldn't be asked for now. Blocks: called on a worker.
    fn logo(&self, domain: &str) -> Answer;
}

/// Google's favicon service: free, needing no key, and told only the domain, never who wrote from
/// it or to whom. It gives the largest icon a domain has, up to the size asked, and answers 404
/// for a domain it has none for.
const FAVICONS: &str = "https://www.google.com/s2/favicons";

/// How many pixels across a logo is asked for: four times a face, for a sharp one on any screen.
const ASKED_PIXELS: u32 = 128;

/// Logos from the web, over `web`.
pub(crate) struct WebLogos {
    web: Arc<dyn Fetch>,
}

impl WebLogos {
    pub(crate) fn new(web: Arc<dyn Fetch>) -> Self {
        Self { web }
    }
}

impl LogoSource for WebLogos {
    fn logo(&self, domain: &str) -> Answer {
        // A logo domain is letters, digits, dots and hyphens alone: nothing to escape.
        match self.web.picture(&format!("{FAVICONS}?domain={domain}&sz={ASKED_PIXELS}")) {
            Ok(bytes) => Answer::Logo(bytes.into()),
            Err(FetchError::Unreachable(_) | FetchError::Unanswered(_)) => Answer::Unreached,
            // Busy or failing: worth asking again later.
            Err(FetchError::Status(status)) if status == 429 || status >= 500 => Answer::Unreached,
            // None to be had (404 and the like), or none Ore takes.
            Err(FetchError::Status(_) | FetchError::TooLarge | FetchError::NotSecure) => Answer::Lacking,
        }
    }
}

/// Marks drawn for the demo's companies, and none for any other domain, as the favicon service
/// answers for a domain without one.
pub(crate) struct DemoLogos;

impl LogoSource for DemoLogos {
    fn logo(&self, domain: &str) -> Answer {
        match DEMO_MARKS.iter().find(|(company, _)| *company == domain) {
            Some((_, mark)) => Answer::Logo(Arc::from(mark.as_bytes())),
            None => Answer::Lacking,
        }
    }
}

/// Each demo company's mark: a plain shape on its colour, 64 pixels square.
const DEMO_MARKS: &[(&str, &str)] = &[
    (
        "rust-weekly.example",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#B7410E"/><circle cx="32" cy="32" r="16" fill="none" stroke="#fff" stroke-width="7"/><circle cx="32" cy="32" r="5" fill="#fff"/></svg>"##,
    ),
    (
        "skyair.example",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><circle cx="32" cy="32" r="32" fill="#0A66C2"/><path d="M12 38 L52 18 L40 46 L32 36 Z" fill="#fff"/></svg>"##,
    ),
    (
        "shop.example",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#1E8E3E"/><path d="M24 24 a8 8 0 0 1 16 0" fill="none" stroke="#fff" stroke-width="4"/><rect x="16" y="24" width="32" height="26" rx="4" fill="#fff"/></svg>"##,
    ),
    (
        "cloud.example",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#3B82F6"/><circle cx="26" cy="34" r="10" fill="#fff"/><circle cx="37" cy="29" r="12" fill="#fff"/><rect x="16" y="34" width="34" height="10" rx="5" fill="#fff"/></svg>"##,
    ),
    (
        "conf.example",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#7C3AED"/><rect x="14" y="34" width="10" height="16" rx="2" fill="#fff"/><rect x="27" y="18" width="10" height="32" rx="2" fill="#fff"/><rect x="40" y="26" width="10" height="24" rx="2" fill="#fff"/></svg>"##,
    ),
    (
        "studio.example",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><circle cx="32" cy="32" r="32" fill="#111"/><path d="M24 18 L48 32 L24 46 Z" fill="#FF4F8B"/></svg>"##,
    ),
    (
        "weekly.example",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#D93025"/><path d="M14 22 L22 44 L32 28 L42 44 L50 22" fill="none" stroke="#fff" stroke-width="6" stroke-linejoin="round" stroke-linecap="round"/></svg>"##,
    ),
    (
        "lamp.example",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><circle cx="32" cy="32" r="32" fill="#F4B400"/><circle cx="32" cy="28" r="12" fill="#fff"/><rect x="26" y="38" width="12" height="10" rx="3" fill="#fff"/></svg>"##,
    ),
    (
        "example.net",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#0F766E"/><path d="M32 14 L50 32 L32 50 L14 32 Z" fill="#fff"/></svg>"##,
    ),
];

//! A copy of Ore on a Mac keeping itself current: it asks the release feed for the latest Ore,
//! downloads the archive the feed offers for this kind of Mac, unpacks it into a folder of its own
//! and checks it is Khon Labs' notarized app at the version offered; on the person's word, or as
//! Ore quits, it checks it again and swaps it into its own place. Each step blocks: run them off
//! the UI thread.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use ore_net::{Http, Request};

use crate::{Feed, Offer, Version, mac, staging};

/// Where updates come from, and whose they must be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The release feed's address.
    pub feed: String,
    /// The app's id: an update must carry it.
    pub bundle_id: String,
    /// The Apple Developer team whose Developer ID signs every release.
    pub team: String,
}

/// A newer Ore than this copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newer {
    pub version: String,
    /// Where it is downloaded by hand.
    pub page: String,
    /// Why this copy can't put it in its own place, if it can't: no archive for this Mac, an app
    /// that isn't Khon Labs' signed Ore, one run from where it was downloaded or from a folder the
    /// person can't change. The page is then the way to it.
    pub held: Option<String>,
}

pub struct Updater {
    http: Arc<dyn Http>,
    source: Source,
    this: Version,
    /// The app this copy runs from, which an update replaces.
    app: PathBuf,
    /// Where updates are downloaded and unpacked: a folder of Ore's own, emptied for each.
    staging: PathBuf,
    /// What the feed last offered.
    offered: Mutex<Option<Offer>>,
    /// The update downloaded and checked, ready to go in.
    staged: Mutex<Option<PathBuf>>,
}

impl Updater {
    /// This copy, at version `this`, updating from `source` through `http` and downloading into
    /// `staging`; `None` when it isn't running from an app, or `this` is no version.
    pub fn for_this_copy(http: Arc<dyn Http>, source: Source, this: &str, staging: PathBuf) -> Option<Self> {
        let app = mac::running_app()?;
        let this = Version::parse(this)?;
        Some(Self { http, source, this, app, staging, offered: Mutex::default(), staged: Mutex::default() })
    }

    /// The newer Ore the feed offers; none when this copy is the latest.
    pub fn latest(&self) -> Result<Option<Newer>, String> {
        let answer = self.http.send(&Request::get(&self.source.feed)).map_err(|err| format!("{err}"))?;
        if !answer.is_success() {
            return Err(format!("the release feed answered {}", answer.status));
        }
        let offer = Feed::parse(&answer.body)?.offer(self.this, crate::target());
        let newer = offer.as_ref().map(|offer| Newer {
            version: offer.version.to_string(),
            page: offer.page.clone(),
            held: match offer.download {
                Some(_) => self.why_held(),
                None => Some("there is no download of it for this Mac".to_owned()),
            },
        });
        *self.offered.lock().unwrap_or_else(PoisonError::into_inner) = offer;
        Ok(newer)
    }

    /// Downloads Ore `version`, as the feed last offered it, and checks it: the feed's length and
    /// SHA-256, Khon Labs' notarized app, the version offered. Ready to [`install`](Self::install).
    pub fn stage(&self, version: &str) -> Result<(), String> {
        let offered = self.offered.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let offer = offered
            .filter(|offer| offer.version.to_string() == version)
            .ok_or_else(|| format!("the release feed no longer offers Ore {version}"))?;
        let download = offer.download.ok_or("there is no download of it for this Mac")?;
        let answer = self.http.send(&Request::get(&download.url)).map_err(|err| format!("{err}"))?;
        if !answer.is_success() {
            return Err(format!("the download answered {}", answer.status));
        }
        download.check(&answer.body)?;

        std::fs::remove_dir_all(&self.staging).ok();
        let unpacked = self.staging.join("unpacked");
        let archive = self.staging.join("update.zip");
        std::fs::create_dir_all(&unpacked).map_err(|err| format!("couldn’t make a folder for the update: {err}"))?;
        std::fs::write(&archive, &answer.body).map_err(|err| format!("couldn’t keep the update: {err}"))?;
        mac::unpack(&archive, &unpacked)?;
        std::fs::remove_file(&archive).ok();

        let app = staging::the_app(&unpacked)?;
        mac::verify(&app, &self.source.bundle_id, &self.source.team, true)
            .map_err(|why| format!("the update was turned away: {why}"))?;
        let says = mac::version_of(&app)?;
        if says != version {
            return Err(format!("the update says it is Ore {says}, not {version}"));
        }
        *self.staged.lock().unwrap_or_else(PoisonError::into_inner) = Some(app);
        Ok(())
    }

    /// Puts the update downloaded in this copy's place, checking it again first: the running copy
    /// goes on from memory, and the next launch opens the update.
    pub fn install(&self) -> Result<(), String> {
        let staged = self.staged.lock().unwrap_or_else(PoisonError::into_inner).take().ok_or("no update is downloaded")?;
        mac::verify(&staged, &self.source.bundle_id, &self.source.team, false)
            .map_err(|why| format!("the downloaded update changed since it was checked: {why}"))?;
        if let Some(why) = mac::why_fixed(&self.app) {
            return Err(format!("Ore can’t replace itself: {why}"));
        }
        staging::swap(&staged, &self.app, mac::copy)?;
        std::fs::remove_dir_all(&self.staging).ok();
        Ok(())
    }

    /// Why this copy can't put an update in its own place, if it can't.
    fn why_held(&self) -> Option<String> {
        if let Err(why) = mac::verify(&self.app, &self.source.bundle_id, &self.source.team, false) {
            return Some(format!("this copy of Ore can’t replace itself: {why}"));
        }
        mac::why_fixed(&self.app).map(|why| format!("this copy of Ore can’t replace itself: {why}"))
    }
}

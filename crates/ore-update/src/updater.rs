//! A copy of Ore keeping itself current: it asks the release feed for the latest Ore, downloads
//! the archive the feed offers for this kind of computer, unpacks it into a folder of its own and
//! checks it as far as this computer can ([`os`]): on a Mac, that it is Ore whole at the version
//! offered and, for a copy that is Khon Labs' signed app, Khon Labs' notarized app; on Linux, that
//! it is an AppImage. On the person's word, or as Ore quits, it checks it again and swaps it into
//! its own place. Each step blocks: run them off the UI thread.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use ore_net::{Http, Request};

#[cfg(target_os = "linux")]
use crate::linux as os;
#[cfg(target_os = "macos")]
use crate::mac as os;
#[cfg(target_os = "windows")]
use crate::windows as os;
use crate::{Feed, Offer, Version, staging};

/// Where updates come from, and whose they must be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The release feed's address.
    pub feed: String,
    /// The app's id: an update must carry it (on a Mac, where releases are signed).
    pub bundle_id: String,
    /// The Apple Developer team whose Developer ID signs every release for a Mac.
    pub team: String,
}

/// A newer Ore than this copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newer {
    pub version: String,
    /// Where it is downloaded by hand.
    pub page: String,
    /// Why this copy can't put it in its own place, if it can't: no archive for this computer, a
    /// copy that wasn't installed with Ore's installer (Windows), one run from where it was
    /// downloaded or from a folder the person can't change. The page is then the way to it.
    pub held: Option<String>,
}

pub struct Updater {
    http: Arc<dyn Http>,
    source: Source,
    this: Version,
    /// The app this copy runs from (on Windows, its program), which an update replaces.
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
    /// `staging`; `None` when it isn't running from an installed app, or `this` is no version.
    pub fn for_this_copy(http: Arc<dyn Http>, source: Source, this: &str, staging: PathBuf) -> Option<Self> {
        let app = os::running_app()?;
        let this = Version::parse(this)?;
        Some(Self { http, source, this, app, staging, offered: Mutex::default(), staged: Mutex::default() })
    }

    /// The newer Ore the feed offers; none when this copy is the latest. Clears away first what an
    /// earlier update left beside this copy.
    pub fn latest(&self) -> Result<Option<Newer>, String> {
        staging::sweep(&self.app);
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
                None => Some(no_download()),
            },
        });
        *self.offered.lock().unwrap_or_else(PoisonError::into_inner) = offer;
        Ok(newer)
    }

    /// Downloads Ore `version`, as the feed last offered it, and checks it: the feed's length and
    /// SHA-256, then on a Mac Ore whole at the version offered (Khon Labs' notarized app, for a
    /// signed copy). Ready to [`install`](Self::install).
    pub fn stage(&self, version: &str) -> Result<(), String> {
        let offered = self.offered.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let offer = offered
            .filter(|offer| offer.version.to_string() == version)
            .ok_or_else(|| format!("the release feed no longer offers Ore {version}"))?;
        let download = offer.download.ok_or_else(no_download)?;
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
        os::unpack(&archive, &unpacked)?;
        std::fs::remove_file(&archive).ok();

        let app = os::the_app(&unpacked)?;
        os::check(&app, &self.app, &self.source, version)?;
        *self.staged.lock().unwrap_or_else(PoisonError::into_inner) = Some(app);
        Ok(())
    }

    /// Puts the update downloaded in this copy's place, checking it again first: the running copy
    /// goes on from memory, and the next launch opens the update.
    pub fn install(&self) -> Result<(), String> {
        let staged =
            self.staged.lock().unwrap_or_else(PoisonError::into_inner).take().ok_or("no update is downloaded")?;
        os::recheck(&staged, &self.app, &self.source)?;
        if let Some(why) = os::why_fixed(&self.app) {
            return Err(format!("Ore can’t replace itself: {why}"));
        }
        staging::swap(&staged, &self.app, os::copy)?;
        // The program is in: what goes beside it follows, or the next update brings it again.
        if let Some(unpacked) = staged.parent() {
            for name in os::BESIDE {
                staging::put_beside(unpacked, name, &self.app).ok();
            }
        }
        std::fs::remove_dir_all(&self.staging).ok();
        Ok(())
    }

    /// Opens the AppImage just put in place once this process has gone. Rune's relaunch would open
    /// this copy's own program again, inside the mount of the AppImage it came from.
    #[cfg(target_os = "linux")]
    pub fn reopen(&self) -> Result<(), String> {
        os::reopen(&self.app).map_err(|err| format!("Ore couldn’t open the update: {err}"))
    }

    /// Why this copy can't put an update in its own place, if it can't.
    fn why_held(&self) -> Option<String> {
        os::why_held(&self.app, &self.source).map(|why| format!("this copy of Ore can’t replace itself: {why}"))
    }
}

/// Why a newer Ore can't be downloaded here: the feed has nothing for this kind of computer.
fn no_download() -> String {
    format!("there is no download of it for this {}", os::COMPUTER)
}

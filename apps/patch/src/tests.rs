use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ore_update::{APP, ARTIFACT, CHANNEL, Copy, FEED, StageStep};
use rune_update::engine::UpdateEngine;
use rune_update::feed::{FeedCandidate, FeedOutcome, StaticJsonFeed};
use rune_update::model::{InstallKind, PatchFormat, TargetArch, TargetOs, TargetPlatform};
use rune_update::packaging::manifest::{
    DeltaArtifactInput, ManifestBuildInput, TargetArtifactInput, build_and_sign_manifest, generate_keypair,
    sha256_checksum,
};
use rune_update::store::{MemoryUpdateStore, StoreData};
use rune_update::tar_zst::Policy;
use rune_update::transport::{HttpRequest, HttpResponse, Transport, TransportError};
use tempfile::TempDir;

use super::{Content, Made, Release, contents, make, prove, worth_it};

const OLDER: &str = "0.32.0";
const NEWER: &str = "0.33.0";
const TARGET: &str = "darwin-aarch64";
const WHOLE_URL: &str = "https://example.com/Ore-0.33.0-macos-arm64.zip";
const PATCH_URL: &str = "https://example.com/Ore-0.33.0-from-0.32.0-macos-arm64.rnpatch";

/// Bytes nothing compresses, the same for the same `seed`, as a program's code nearly is.
fn code(seed: u64, length: usize) -> Vec<u8> {
    let mut state = seed;
    std::iter::repeat_with(|| {
        state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        (state >> 56) as u8
    })
    .take(length)
    .collect()
}

/// A release of Ore in a folder of its own: its app, and its download, which stands for the zip.
struct Built {
    folder: TempDir,
}

impl Built {
    /// Ore.app whose program is `program`, `notices` beside it, and a download of `size` bytes.
    fn new(program: &[u8], notices: &str, size: usize) -> Self {
        let built = Self { folder: TempDir::new().expect("a folder") };
        let app = built.app();
        fs::create_dir_all(app.join("Contents/MacOS")).expect("made");
        fs::write(app.join("Contents/MacOS/ore"), program).expect("written");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(app.join("Contents/MacOS/ore"), fs::Permissions::from_mode(0o755)).expect("a program");
        }
        fs::write(app.join("Contents/ThirdPartyNotices.txt"), notices).expect("written");
        fs::write(built.download(), code(size as u64, size)).expect("written");
        built
    }

    fn app(&self) -> PathBuf {
        self.folder.path().join("Ore.app")
    }

    fn download(&self) -> PathBuf {
        self.folder.path().join("Ore.zip")
    }
}

/// Two releases of Ore a fix apart, each a download of 200 kB.
fn releases() -> (Built, Built) {
    let older = code(1, 300_000);
    let mut newer = older.clone();
    newer.splice(100_000..100_010, code(2, 500));
    (Built::new(&older, "Licences", 200_000), Built::new(&newer, "Licences, and one more", 200_001))
}

/// The patch from `older` to `newer`, as a release makes it.
fn patch(older: &Built, newer: &Built) -> Vec<u8> {
    let folder = TempDir::new().expect("a folder");
    let path = folder.path().join("Ore.rnpatch");
    let (older_app, newer_app) = (older.app(), newer.app());
    let older = Release::read(&older.download(), &older_app).expect("read");
    let newer = Release::read(&newer.download(), &newer_app).expect("read");
    let made = make(&older, &newer, &path).expect("made");
    assert!(matches!(made, Made::Written { .. }), "{made}");
    let patch = fs::read(&path).expect("written");
    assert_eq!(fs::read_dir(folder.path()).expect("listed").count(), 1, "nothing is left beside the patch");
    patch
}

/// The feed and the files it names, as the web serves them.
struct Web(HashMap<&'static str, Vec<u8>>);

impl Transport for Web {
    fn get(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let body = self.0.get(request.url.as_str()).cloned();
        Ok(HttpResponse {
            status: if body.is_some() { 200 } else { 404 },
            headers: Vec::new(),
            body: Box::new(std::io::Cursor::new(body.unwrap_or_default())),
        })
    }
}

/// `newer` in the feed, signed, with `patch` from the release before.
fn published(newer: &Built, patch: Vec<u8>, older: &Built) -> (Web, [u8; 32]) {
    let key = generate_keypair().expect("a key for this test");
    let whole = fs::read(newer.download()).expect("read");
    let input = ManifestBuildInput {
        app: APP.into(),
        artifact: ARTIFACT.into(),
        channel: CHANNEL.into(),
        sequence: 33_000,
        version: NEWER.into(),
        rollout_percent: 100,
        required: false,
        notes: None,
        targets: vec![TargetArtifactInput {
            target_key: TARGET.into(),
            url: WHOLE_URL.into(),
            size: whole.len() as u64,
            checksum: sha256_checksum(&whole),
            patches: vec![DeltaArtifactInput {
                format: PatchFormat::RunePatchV1,
                url: PATCH_URL.into(),
                size: patch.len() as u64,
                checksum: sha256_checksum(&patch),
                from_sha256: sha256_checksum(&fs::read(older.download()).expect("read")).to_hex(),
                to_sha256: None,
            }],
        }],
    };
    let feed = build_and_sign_manifest(&input, Some(key.secret_key())).expect("signed");
    // The version a patch is from, which publish.sh adds: a copy never updated knows itself by no other name.
    let feed = feed.replace("\"from_sha256\"", &format!("\"from_version\": \"{OLDER}\", \"from_sha256\""));
    let web = Web(HashMap::from([(FEED, feed.into_bytes()), (WHOLE_URL, whole), (PATCH_URL, patch)]));
    (web, key.public_key)
}

/// What a copy of Ore came to, and the steps it heard of on the way.
struct Updated {
    app: BTreeMap<PathBuf, Content>,
    /// Whether each download it began was of a patch, and how much of it there was to fetch.
    downloads: Vec<(bool, u64)>,
}

/// Ore `version`, running from `installed`, taking the update `web` offers as Rune's updater has a Mac's
/// or a PC's copy take it. `newer` is what the whole download holds.
fn update(version: &str, installed: &Path, (web, key): (Web, [u8; 32]), newer: &Built) -> Updated {
    let staging = TempDir::new().expect("a folder");
    let copy = Copy { version: version.into(), updates: staging.path().join("Updates") };
    let mut config = copy.config();
    config.trust.ed25519_public_keys = vec![key];
    let feed = StaticJsonFeed::new(FEED).with_expected_identity(APP, ARTIFACT, CHANNEL);
    let store = MemoryUpdateStore::new(StoreData::default());
    let engine = UpdateEngine::new(config, Arc::new(feed), Arc::new(web), Arc::new(store));
    let mac = TargetPlatform { os: TargetOs::Macos, arch: TargetArch::Aarch64, install: InstallKind::MacosApp };
    let candidate: Box<FeedCandidate> = match engine.check_feed(mac, &[]).expect("read") {
        FeedOutcome::Available(candidate) => candidate,
        other => panic!("no update: {other:?}"),
    };

    let downloads = RefCell::new(Vec::new());
    let report = |step: StageStep, _: u64, total: u64| {
        if let StageStep::Downloading { delta } = step
            && downloads.borrow().last() != Some(&(delta, total))
        {
            downloads.borrow_mut().push((delta, total));
        }
    };
    let mut tries = 0;
    let app = engine
        .stage_candidate(&candidate, Some(installed), None, |whole, delta| {
            tries += 1;
            let staged = staging.path().join(format!("try-{tries}"));
            if let Some((patch, base)) = delta {
                engine.stream_and_apply_delta(base, patch, &staged, None, &report)?;
                return Ok(staged);
            }
            let unzip = |zip: &Path, _: &Path| {
                assert_eq!(fs::read(zip).expect("read"), fs::read(newer.download()).expect("read"));
                Ok(())
            };
            engine.stream_or_unpack_archive(whole, &staged, Policy::default(), unzip, &report)?;
            Ok(newer.app())
        })
        .expect("updated");
    Updated { app: contents(&app).expect("read"), downloads: downloads.into_inner() }
}

#[test]
fn a_copy_of_the_release_before_downloads_the_patch_alone() {
    let (older, newer) = releases();
    let patch = patch(&older, &newer);
    let size = patch.len() as u64;
    assert!(size < 2_000, "what changed, not the release: {size}");

    let updated = update(OLDER, &older.app(), published(&newer, patch, &older), &newer);

    assert!(updated.app == contents(&newer.app()).expect("read"), "the newer Ore, file for file");
    assert_eq!(updated.downloads, [(true, size)], "progress is of the patch, and nothing else is fetched");
}

#[test]
fn a_copy_that_isnt_as_it_was_released_downloads_the_whole_release() {
    let (older, newer) = releases();
    let patch = patch(&older, &newer);
    let size = patch.len() as u64;
    fs::write(older.app().join("Contents/MacOS/ore"), code(3, 300_000)).expect("changed");

    let updated = update(OLDER, &older.app(), published(&newer, patch, &older), &newer);

    assert!(updated.app == contents(&newer.app()).expect("read"), "the newer Ore all the same");
    assert_eq!(updated.downloads, [(true, size), (false, 200_001)]);
}

#[test]
fn a_copy_older_than_the_patches_downloads_the_whole_release() {
    let (older, newer) = releases();
    let patch = patch(&older, &newer);

    let updated = update("0.20.0", &older.app(), published(&newer, patch, &older), &newer);

    assert!(updated.app == contents(&newer.app()).expect("read"));
    assert_eq!(updated.downloads, [(false, 200_001)], "the patch isn't tried");
}

#[test]
fn a_patch_that_saves_too_little_isnt_written() {
    assert!(worth_it(80, 100));
    assert!(!worth_it(81, 100));

    let (older, newer) = (Built::new(&code(1, 50_000), "", 40_000), Built::new(&code(2, 50_000), "", 40_001));
    let folder = TempDir::new().expect("a folder");
    let path = folder.path().join("Ore.rnpatch");
    let (older_app, newer_app) = (older.app(), newer.app());
    let made = make(
        &Release::read(&older.download(), &older_app).expect("read"),
        &Release::read(&newer.download(), &newer_app).expect("read"),
        &path,
    );

    assert!(matches!(made, Ok(Made::NotWorthIt { whole: 40_001, .. })), "{made:?}");
    assert!(!path.exists());
}

#[test]
fn a_patch_that_gives_anything_but_the_newer_release_is_found_out() {
    let (older, newer) = releases();
    let folder = TempDir::new().expect("a folder");
    let path = folder.path().join("Ore.rnpatch");
    fs::write(&path, patch(&older, &newer)).expect("written");
    let (older_app, newer_app) = (older.app(), newer.app());
    let older = Release::read(&older.download(), &older_app).expect("read");
    let newer = Release::read(&newer.download(), &newer_app).expect("read");
    assert_eq!(prove(&older, &newer, &path), Ok(()));

    assert!(prove(&newer, &older, &path).is_err(), "it is for another release");
    fs::write(newer_app.join("Contents/Extra.txt"), "").expect("written");
    assert!(prove(&older, &newer, &path).is_err(), "a file is missing");
    fs::remove_file(newer_app.join("Contents/Extra.txt")).expect("removed");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let program = newer_app.join("Contents/MacOS/ore");
        fs::set_permissions(program, fs::Permissions::from_mode(0o644)).expect("changed");
        assert!(prove(&older, &newer, &path).is_err(), "Ore wouldn't open");
    }
}

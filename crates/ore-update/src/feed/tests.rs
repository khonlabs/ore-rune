use sha2::{Digest, Sha256};

use super::*;

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn feed(version: &str, page: &str, url: &str, digest: &str) -> String {
    format!(
        r#"{{"version":"{version}","page":"{page}","notes":"https://updates.example/ore/Ore-{version}.html",
            "downloads":{{"macos-arm64":{{"url":"{url}","size":3,"sha256":"{digest}"}}}}}}"#
    )
}

#[test]
fn a_feed_names_the_latest_ore_its_page_and_an_archive_for_each_kind_of_computer() {
    let text = feed("0.2.0", "https://updates.example/ore/Ore-0.2.0.dmg", "https://updates.example/ore/a.zip", DIGEST);
    let feed = Feed::parse(text.as_bytes()).unwrap();
    assert_eq!(feed.version, Version::new(0, 2, 0));
    assert_eq!(feed.page, "https://updates.example/ore/Ore-0.2.0.dmg");
    assert_eq!(feed.notes.as_deref(), Some("https://updates.example/ore/Ore-0.2.0.html"));
    let download = &feed.downloads["macos-arm64"];
    assert_eq!((download.url.as_str(), download.size), ("https://updates.example/ore/a.zip", 3));
}

#[test]
fn a_feed_without_downloads_still_names_the_latest_ore() {
    let feed = Feed::parse(br#"{"version":"1.0.0","page":"https://updates.example/ore/"}"#).unwrap();
    assert!(feed.downloads.is_empty());
    assert_eq!(feed.notes, None);
}

#[test]
fn a_feed_ore_cant_trust_is_turned_away_saying_why() {
    let page = "https://updates.example/ore/Ore.dmg";
    let zip = "https://updates.example/ore/a.zip";
    let turned_away = [
        (feed("0.2", page, zip, DIGEST), "no version"),
        (feed("0.2.0", "http://updates.example/ore/Ore.dmg", zip, DIGEST), "isn’t secure"),
        (feed("0.2.0", page, "http://updates.example/ore/a.zip", DIGEST), "isn’t secure"),
        (feed("0.2.0", page, zip, "ABCDEF"), "SHA-256"),
        (feed("0.2.0", page, zip, &DIGEST.to_uppercase()), "SHA-256"),
        ("not json".to_owned(), "garbled"),
    ];
    for (text, why) in turned_away {
        let err = Feed::parse(text.as_bytes()).unwrap_err();
        assert!(err.contains(why), "{err} for {text}");
    }
}

#[test]
fn only_an_older_copy_is_offered_the_latest_with_the_archive_for_its_kind_of_computer() {
    let text = feed("0.2.0", "https://updates.example/ore/Ore.dmg", "https://updates.example/ore/a.zip", DIGEST);
    let feed = Feed::parse(text.as_bytes()).unwrap();

    let offer = feed.clone().offer(Version::new(0, 1, 9), Some("macos-arm64")).unwrap();
    assert_eq!(offer.version, Version::new(0, 2, 0));
    assert_eq!(offer.page, "https://updates.example/ore/Ore.dmg");
    assert_eq!(offer.download.map(|download| download.url).as_deref(), Some("https://updates.example/ore/a.zip"));

    let elsewhere = feed.clone().offer(Version::new(0, 1, 9), Some("macos-x64")).unwrap();
    assert_eq!(elsewhere.download, None, "none built for it: the page is the way");
    assert_eq!(feed.clone().offer(Version::new(0, 1, 9), None).unwrap().download, None);

    assert_eq!(feed.clone().offer(Version::new(0, 2, 0), Some("macos-arm64")), None, "the latest already");
    assert_eq!(feed.offer(Version::new(0, 3, 0), Some("macos-arm64")), None, "newer than the feed's");
}

#[test]
fn a_download_is_the_archive_only_with_the_feeds_length_and_digest() {
    let bytes = b"zip";
    let digest: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    let download = Download { url: "https://updates.example/a.zip".to_owned(), size: 3, sha256: digest };
    assert_eq!(download.check(bytes), Ok(()));
    assert!(download.check(b"zi").unwrap_err().contains("2 bytes, not the 3"), "cut short");
    assert!(download.check(b"zap").unwrap_err().contains("SHA-256"), "changed on the way");
}

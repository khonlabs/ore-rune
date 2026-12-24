#!/usr/bin/env python3
"""Points Ore's feeds at a release: publish.sh runs this, once it has everything it needs.

    feed.py <version> <dist> <download url> <notes> <feed folder> <rune-update-sign> <target>=<file>...

Nothing in the feed folder changes until the new manifest is signed, by the key in
ORE_UPDATE_SIGNING_KEY, and reads back as a copy of Ore reads it.
"""

import hashlib
import html
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

FEED_URL = "https://updates.khonlabs.com/ore"
# Who latest.json is for: copies of Ore check all three before they read a word more of it.
APP, ARTIFACT, CHANNEL = "ore", "desktop", "stable"
# The feed from before rune-update names the updater's downloads its own way.
OLD_TARGETS = {"macos-arm64": "darwin-aarch64", "windows-x64": "windows-x64", "linux-x64": "linux-x64-appimage"}
PATCH_FORMAT, PATCH_MAGIC = "rnpatch-v1", b"RNPATCH1"


def check(ok, what):
    if not ok:
        sys.exit(f"error: {what}")


class File:
    """One of the release's files, as the feeds name it."""

    def __init__(self, path, download_url):
        data = path.read_bytes()
        self.path = path
        self.named = {
            "url": f"{download_url}/{path.name}",
            "size": len(data),
            "sha256": hashlib.sha256(data).hexdigest(),
        }

    @property
    def signed_as(self):
        """<file>@<url>: rune-update-sign hashes the file, and signs its length and SHA-256 with the URL."""
        return f"{self.path}@{self.named['url']}"


class Patch(File):
    """What turns an older release into this one: <file>-from-<older version>.rnpatch."""

    def __init__(self, path, download_url):
        super().__init__(path, download_url)
        self.from_version = path.stem.rpartition("-from-")[2]
        with path.open("rb") as patch:
            check(patch.read(8) == PATCH_MAGIC, f"{path.name} isn't a patch")
            header = json.loads(patch.read(int.from_bytes(patch.read(4), "little")))
        self.from_sha256, self.to_sha256 = header["from_sha256"], header["to_sha256"]


def parts(version):
    return tuple(int(part) for part in version.split("."))


def sequence_of(version):
    """Release order for rune-update, which takes only a manifest whose sequence is above the last it
    read: major.minor.patch as one number, so minor and patch each stay under 1000."""
    major, minor, patch = parts(version)
    check(minor < 1000 and patch < 1000, f"version {version}: minor and patch must stay under 1000 for the feed's sequence")
    return major * 1_000_000 + minor * 1_000 + patch


def only_forward(version, old_feed, manifest):
    """Holds both feeds to moving forward."""
    if old_feed.exists():
        live = json.loads(old_feed.read_text())["version"]
        check(parts(live) < parts(version), f"release.json already offers Ore {live}; raise the version past it")
    if manifest.exists():
        doc = json.loads(manifest.read_text())
        live, sequence = doc["release"]["version"], doc["sequence"]
        check(
            parts(live) < parts(version) and sequence < sequence_of(version),
            f"latest.json already offers Ore {live} (sequence {sequence}); raise the version past it",
        )


def sign(tool, version, notes_url, files, patches):
    """The manifest rune-update-sign builds of `files` and their `patches`, by target, and signs."""
    with tempfile.TemporaryDirectory() as scratch:
        out = Path(scratch, "latest.json")
        command = [tool, "manifest", "--app", APP, "--artifact", ARTIFACT, "--channel", CHANNEL]
        command += ["--version", version, "--sequence", str(sequence_of(version)), "--notes", notes_url]
        command += ["--key-env", "ORE_UPDATE_SIGNING_KEY", "--out", str(out)]
        for target, file in files.items():
            command += ["--target", f"{target}={file.signed_as}"]
            for patch in patches[target]:
                command += ["--patch", f"{target}:{PATCH_FORMAT}:{patch.from_sha256}={patch.signed_as}"]
        check(subprocess.run(command).returncode == 0, "rune-update-sign didn't sign latest.json")
        return json.loads(out.read_text())


def read_back(doc, version, files, patches):
    """Holds the signed manifest to what a copy of Ore looks for in it: Ore's, this version, and each
    download and patch as it is in the release's folder, signed."""
    signed = "the signed latest.json"
    check(doc.get("schema") == 1, f"{signed} isn't schema 1")
    whose = tuple(doc.get(key) for key in ("app", "artifact", "channel"))
    check(whose == (APP, ARTIFACT, CHANNEL), f"{signed} isn't for {APP}/{ARTIFACT}/{CHANNEL}")
    check(doc.get("sequence") == sequence_of(version), f"{signed} doesn't carry sequence {sequence_of(version)}")
    release = doc.get("release", {})
    check(release.get("version") == version, f"{signed} doesn't offer {version}")
    targets = release.get("targets", {})
    check(set(targets) == set(files), f"{signed} names {sorted(targets)}, not {sorted(files)}")

    def holds(entry, file):
        check(file.named.items() <= entry.items(), f"{signed} doesn't name {file.path.name} as it is")
        check(entry.get("signature"), f"{signed} leaves {file.path.name} unsigned")

    for target, file in files.items():
        holds(targets[target], file)
        entries = {entry.get("url"): entry for entry in targets[target].get("patches", [])}
        check(len(entries) == len(patches[target]), f"{signed} has {len(entries)} patches for {target}, not {len(patches[target])}")
        for patch in patches[target]:
            entry = entries.get(patch.named["url"], {})
            holds(entry, patch)
            check(
                (entry.get("format"), entry.get("from_sha256")) == (PATCH_FORMAT, patch.from_sha256),
                f"{signed} doesn't say what {patch.path.name} is from",
            )
            check(patch.to_sha256 == file.named["sha256"], f"{patch.path.name} isn't for {file.path.name}")
            check(patch.named["size"] < file.named["size"], f"{patch.path.name} is no smaller than {file.path.name}")


def page(version, notes, files):
    """The release's page: its downloads and its notes."""

    def link(target):
        return html.escape(files[target].named["url"])

    name = f"Ore {html.escape(version)}"
    return f"""<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>What’s new in {name}</title>
<style>body {{ font: 16px/1.5 system-ui, sans-serif; max-width: 40rem; margin: 3rem auto; padding: 0 1rem }}</style>
<body>
<h1>{name}</h1>
<ul class="downloads">
  <li><a href="{link("macos-arm64-dmg")}">Download for Mac</a>: Apple silicon, macOS 13 or later</li>
  <li><a href="{link("windows-x64-setup")}">Download for Windows</a>: 64-bit, Windows 10 or later</li>
  <li><a href="{link("linux-x64-appimage")}">Download for Linux</a>: an AppImage for 64-bit PCs (x86_64), on Ubuntu 22.04, Debian 12, Fedora 36 or later; mark it as a program to open it</li>
</ul>
{notes}
</body>
</html>
"""


def write(path, text):
    """Writes `path` whole: a copy of Ore reads the feed before or the feed after, never half of one."""
    fresh = path.with_name(f".{path.name}.new")
    fresh.write_text(text, encoding="utf-8")
    os.replace(fresh, path)


def main():
    version, dist, download_url, notes, feed, tool, *targets = sys.argv[1:]
    dist, feed = Path(dist), Path(feed)
    old_feed, manifest, pages = feed / "release.json", feed / "stable" / "latest.json", feed / "releases"
    page_name = f"Ore-{version}.html"
    page_url = f"{FEED_URL}/releases/{page_name}"
    check(not (pages / page_name).exists(), f"{page_name} is already in the feed; raise the version")
    only_forward(version, old_feed, manifest)

    files, patches = {}, {}
    for target, name in (entry.split("=", 1) for entry in targets):
        files[target] = File(dist / name, download_url)
        made = dist.glob(f"{Path(name).stem}-from-*.rnpatch")
        patches[target] = [Patch(path, download_url) for path in sorted(made)]

    doc = sign(tool, version, page_url, files, patches)
    read_back(doc, version, files, patches)
    # rune-update-sign has no word for the version a patch is from, which isn't signed: a copy that was
    # installed and never updated knows itself by its version alone. A wrong one costs that copy the whole
    # download, for a patch says itself what it applies to.
    versions = {patch.named["url"]: patch.from_version for of in patches.values() for patch in of}
    for entry in doc["release"]["targets"].values():
        for patch in entry.get("patches", []):
            patch["from_version"] = versions[patch["url"]]

    # The page, then the feeds, latest.json last: a copy of Ore that reads one finds all it names in place.
    pages.mkdir(parents=True, exist_ok=True)
    manifest.parent.mkdir(parents=True, exist_ok=True)
    write(pages / page_name, page(version, Path(notes).read_text(encoding="utf-8"), files))
    downloads = {name: files[target].named for name, target in OLD_TARGETS.items()}
    old = {"version": version, "page": page_url, "notes": page_url, "downloads": downloads}
    write(old_feed, json.dumps(old, indent=2) + "\n")
    write(manifest, json.dumps(doc, indent=2) + "\n")

    # Only the latest release's page stays. Downloads live on GitHub.
    for path in pages.iterdir():
        if path.is_file() and path.name != page_name:
            path.unlink()

    print(f"Pointed {feed} at Ore {version} (sequence {sequence_of(version)}), downloaded from {download_url}:")
    for target, file in files.items():
        print(f"  {target}: {file.path.name}, {file.named['size']} bytes")
        for patch in patches[target]:
            print(f"    from {patch.from_version}: {patch.named['size']} bytes")


main()

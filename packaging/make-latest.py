#!/usr/bin/env python3
"""Writes latest.json next to the release files, for the in-app updater.

Run from the folder holding the packages. Reads VER, TAG and GITHUB_REPOSITORY from the
environment and the notes from ../CHANGELOG.md. Entries without a .minisig are only announced
(the program never installs them by itself)."""
import base64, json, os, re, datetime

ver, tag, repo = os.environ["VER"], os.environ["TAG"], os.environ["GITHUB_REPOSITORY"]
base = f"https://github.com/{repo}/releases/download/{tag}"
candidates = {
    "linux-x86_64-appimage": f"Search-{ver}-x86_64.AppImage",
    "linux-x86_64-tarball": f"search-linux-{ver}-x86_64-linux.tar.gz",
    "linux-aarch64-tarball": f"search-linux-{ver}-aarch64-linux.tar.gz",
    "linux-x86_64-deb": f"search-linux_{ver}-1_amd64.deb",
    "linux-aarch64-deb": f"search-linux_{ver}-1_arm64.deb",
    "linux-x86_64-rpm": f"search-linux-{ver}-1.x86_64.rpm",
    "linux-aarch64-rpm": f"search-linux-{ver}-1.aarch64.rpm",
    "linux-x86_64-arch": f"search-linux-{ver}-1-x86_64.pkg.tar.zst",
}
platforms = {}
for key, name in candidates.items():
    if not os.path.exists(name):
        continue
    sig = ""
    if os.path.exists(name + ".minisig"):
        sig = base64.b64encode(open(name + ".minisig", "rb").read()).decode()
    platforms[key] = {"url": f"{base}/{name}", "signature": sig}

log = open("../CHANGELOG.md").read()
m = re.search(r"^## " + re.escape(ver) + r"[^\n]*\n(.*?)(?=^## |\Z)", log, re.S | re.M)
notes = m.group(1).strip() if m else ""
manifest = {
    "version": ver,
    "notes": notes,
    "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "platforms": platforms,
}
with open("latest.json", "w") as f:
    json.dump(manifest, f, indent=2)
print(open("latest.json").read())

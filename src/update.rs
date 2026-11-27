//! Auto-update engine: no UI, no async runtime. Ported from lumen-text's updater.
//!
//! * `latest.json`, attached to every GitHub release, says which version is current and where
//!   the signed files are.
//! * Files are signed with minisign. The public key is built into the program
//!   (`src/update_key.pub`); nothing that doesn't verify against it is ever installed. The
//!   signature carries a *trusted comment* naming the version and the file, so an old, validly
//!   signed file can't be passed off as a newer release.
//! * Downloads are HTTPS only, capped in size and time, into the user's cache folder.
//! * Install kinds: an AppImage (the file is replaced, the old one kept as `.old`), the user
//!   install at `~/.local/bin/search` (the binary is replaced from the release tarball), or a
//!   system package / anything else (only announced, with the command to run).
//!
//! Plain functions over plain data, so they can be tested; the window side is
//! `browser/updates.rs`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::Deserialize;

pub const REPO: &str = "castrogusttavo/search-linux";
pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/castrogusttavo/search-linux/releases/latest/download/latest.json";
/// The minisign public key every release file must be signed with.
const PUBLIC_KEY: &str = include_str!("update_key.pub");

pub const STARTUP_DELAY: Duration = Duration::from_secs(20);
pub const CHECK_EVERY: Duration = Duration::from_secs(4 * 3600);
const MANIFEST_CAP: u64 = 256 * 1024;
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(25);
const ASSET_CAP: u64 = 400 * 1024 * 1024;
const ASSET_TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// The version running.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

// ---- versions ------------------------------------------------------------------

/// `major.minor.patch`, compared numerically.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct Version([u64; 3]);

impl Version {
    /// `0.0.8` or `v0.0.8`; anything else (a suffix, four parts, an empty part) is refused.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().trim_start_matches(['v', 'V']);
        let parts: Vec<&str> = s.split('.').collect();
        if parts.len() != 3 {
            return None;
        }
        let mut v = [0u64; 3];
        for (i, p) in parts.iter().enumerate() {
            if p.is_empty() || p.len() > 9 || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            v[i] = p.parse().ok()?;
        }
        Some(Version(v))
    }
}

/// Is `remote` strictly newer than `current`? A version that can't be read is never newer.
pub fn is_newer(remote: &str, current: &str) -> bool {
    match (Version::parse(remote), Version::parse(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

// ---- schedule ---------------------------------------------------------------------

/// When to check next: once shortly after start-up, then every [`CHECK_EVERY`]; after a failure
/// again with a growing delay (5 min, 10 min, … at most the usual interval), never giving up.
#[derive(Clone, Debug)]
pub struct Schedule {
    next: Instant,
    failures: u32,
}

pub fn backoff(failures: u32) -> Duration {
    let secs = 300u64.saturating_mul(1u64 << failures.saturating_sub(1).min(10));
    Duration::from_secs(secs).min(CHECK_EVERY)
}

impl Schedule {
    pub fn new(now: Instant, first_delay: Duration) -> Schedule {
        Schedule { next: now + first_delay, failures: 0 }
    }
    pub fn due(&self, now: Instant) -> bool {
        now >= self.next
    }
    pub fn on_success(&mut self, now: Instant) {
        self.failures = 0;
        self.next = now + CHECK_EVERY;
    }
    pub fn on_failure(&mut self, now: Instant) {
        self.failures += 1;
        self.next = now + backoff(self.failures);
    }
}

/// Announces each version once: one not newer than the last announced stays quiet.
#[derive(Clone, Debug, Default)]
pub struct Announcer {
    last: Option<Version>,
}

impl Announcer {
    pub fn should_announce(&mut self, version: &str) -> bool {
        let Some(v) = Version::parse(version) else { return false };
        if self.last.is_some_and(|l| l >= v) {
            return false;
        }
        self.last = Some(v);
        true
    }
}

// ---- the manifest -------------------------------------------------------------------

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Platform {
    pub url: String,
    /// Base64 of the `.minisig` file; empty for entries that are only announced.
    #[serde(default)]
    pub signature: String,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: String,
    #[serde(default)]
    pub platforms: BTreeMap<String, Platform>,
}

pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let m: Manifest = serde_json::from_str(text).map_err(|e| format!("invalid latest.json: {e}"))?;
    if Version::parse(&m.version).is_none() {
        return Err(format!("invalid version in latest.json: {:?}", m.version));
    }
    Ok(m)
}

/// The key of a file in `platforms`: `linux-x86_64-appimage`, `linux-aarch64-tarball`, …
pub fn platform_key(arch: &str, format: &str) -> String {
    format!("linux-{arch}-{format}")
}

// ---- how this copy was installed ------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallKind {
    /// Running from an AppImage; the path is the AppImage file itself (`$APPIMAGE`).
    AppImage(PathBuf),
    /// `~/.local/bin/search`, as `install.sh` and the tarball put it; the path is that file.
    User(PathBuf),
    /// Under /usr/bin: put there by a package manager, which is what updates it.
    System,
    /// A build run in place, another prefix, anything else: only announced.
    Other,
}

impl InstallKind {
    pub fn can_self_update(&self) -> bool {
        matches!(self, InstallKind::AppImage(_) | InstallKind::User(_))
    }
    pub fn label(&self) -> &'static str {
        match self {
            InstallKind::AppImage(_) => "AppImage",
            InstallKind::User(_) => "user install",
            InstallKind::System => "system package",
            InstallKind::Other => "manual install",
        }
    }
    /// Which `platforms` entry matches this install (a system install depends on the distro).
    pub fn format_key(&self, pkg: PkgFormat) -> &'static str {
        match self {
            InstallKind::AppImage(_) => "appimage",
            InstallKind::System => pkg.format_key().unwrap_or("tarball"),
            _ => "tarball",
        }
    }
}

/// The install kind, from the running executable (already resolved), `$APPIMAGE` and `$HOME`.
pub fn detect_kind(exe: &Path, appimage_env: Option<&str>, home: Option<&Path>) -> InstallKind {
    if let Some(a) = appimage_env.filter(|a| !a.is_empty()) {
        return InstallKind::AppImage(PathBuf::from(a));
    }
    // Only the place `install.sh` and the tarball use: a build run from a source tree (under
    // ~/…/target/) must never be overwritten.
    if let Some(home) = home {
        if exe == home.join(".local/bin/search") {
            return InstallKind::User(exe.to_path_buf());
        }
    }
    if exe.starts_with("/usr/bin") || exe.starts_with("/bin") || exe.starts_with("/usr/sbin") {
        return InstallKind::System;
    }
    InstallKind::Other
}

/// The package format of the running distribution (`/etc/os-release`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PkgFormat {
    Deb,
    Rpm,
    Arch,
    Unknown,
}

impl PkgFormat {
    pub fn format_key(self) -> Option<&'static str> {
        match self {
            PkgFormat::Deb => Some("deb"),
            PkgFormat::Rpm => Some("rpm"),
            PkgFormat::Arch => Some("arch"),
            PkgFormat::Unknown => None,
        }
    }
}

pub fn pkg_format(os_release: &str) -> PkgFormat {
    let mut ids: Vec<String> = Vec::new();
    for line in os_release.lines() {
        if let Some((k, v)) = line.split_once('=') {
            if k == "ID" || k == "ID_LIKE" {
                ids.extend(v.trim().trim_matches('"').trim_matches('\'').split_whitespace().map(|s| s.to_lowercase()));
            }
        }
    }
    let has = |names: &[&str]| ids.iter().any(|i| names.contains(&i.as_str()));
    if has(&["debian", "ubuntu", "linuxmint", "pop", "raspbian", "elementary", "kali", "neon", "zorin"]) {
        PkgFormat::Deb
    } else if has(&["fedora", "rhel", "centos", "rocky", "almalinux", "amzn", "ol", "nobara"]) {
        PkgFormat::Rpm
    } else if has(&["arch", "manjaro", "endeavouros", "cachyos", "garuda", "artix"]) {
        PkgFormat::Arch
    } else {
        PkgFormat::Unknown
    }
}

/// What a person with a system-managed install runs to upgrade to the file at `url`.
pub fn install_command(fmt: PkgFormat, url: &str) -> Option<String> {
    let file = url.rsplit('/').next().unwrap_or(url);
    Some(match fmt {
        PkgFormat::Deb => format!("curl -fLO {url} && sudo apt install ./{file}"),
        PkgFormat::Rpm => format!("sudo dnf install {url}"),
        PkgFormat::Arch => format!("curl -fLO {url} && sudo pacman -U ./{file}"),
        PkgFormat::Unknown => return None,
    })
}

// ---- what to do about a release --------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub url: String,
    /// Base64 `.minisig`, as in `latest.json`.
    pub signature: String,
    /// The file's name (the URL's last part); it is in the signed trusted comment.
    pub name: String,
}

/// A newer release, and what can be done with it on this machine.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub pub_date: String,
    /// The GitHub release page.
    pub page: String,
    /// A signed file, for installs that can update themselves.
    pub asset: Option<Asset>,
    /// The command to run, for system-managed installs of a known distro.
    pub command: Option<String>,
}

fn url_ok(url: &str, https_only: bool) -> bool {
    url.starts_with("https://") || (!https_only && url.starts_with("http://"))
}

pub fn release_page(version: &str) -> String {
    format!("https://github.com/{REPO}/releases/tag/v{version}")
}

/// `None` when `m` is not newer than `current`.
pub fn evaluate(
    m: &Manifest,
    current: &str,
    kind: &InstallKind,
    arch: &str,
    pkg: PkgFormat,
    https_only: bool,
) -> Option<Release> {
    if !is_newer(&m.version, current) {
        return None;
    }
    let key = platform_key(arch, kind.format_key(pkg));
    let plat = m.platforms.get(&key).filter(|p| url_ok(&p.url, https_only));
    let asset = plat.filter(|p| kind.can_self_update() && !p.signature.is_empty()).map(|p| Asset {
        url: p.url.clone(),
        signature: p.signature.clone(),
        name: p.url.split(['?', '#']).next().unwrap_or(&p.url).rsplit('/').next().unwrap_or("").to_string(),
    });
    let command = match kind {
        InstallKind::System => plat.and_then(|p| install_command(pkg, &p.url)),
        _ => None,
    };
    let version = m.version.trim_start_matches(['v', 'V']).to_string();
    Some(Release {
        page: release_page(&version),
        version,
        notes: m.notes.clone(),
        pub_date: m.pub_date.clone(),
        asset,
        command,
    })
}

// ---- signatures ---------------------------------------------------------------------------

/// Standard base64 (padding optional, whitespace ignored).
pub fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return Err("invalid base64".into()),
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// A `.minisig` given as its text or as base64 of that text (as in `latest.json`).
fn signature_text(sig: &str) -> Result<String, String> {
    if sig.trim_start().starts_with("untrusted comment:") {
        return Ok(sig.to_string());
    }
    String::from_utf8(base64_decode(sig)?).map_err(|_| "signature is not text".to_string())
}

/// The trusted comment CI signs into every release file: it ties the signature to one
/// version and one file name.
pub fn expected_comment(version: &str, file: &str) -> String {
    format!("search-linux {version} {file}")
}

/// The keys in a public key text: one or more minisign `.pub` files (a comment line and a base64
/// line each) or bare base64 lines. Several keys make rotating the signing key possible.
fn parse_public_keys(text: &str) -> Result<Vec<minisign_verify::PublicKey>, String> {
    let keys: Result<Vec<_>, _> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("untrusted comment:"))
        .map(minisign_verify::PublicKey::from_base64)
        .collect();
    let keys = keys.map_err(|e| format!("bad public key: {e}"))?;
    if keys.is_empty() {
        return Err("no public key".into());
    }
    Ok(keys)
}

/// Verifies `path` against `sig` with any key of `pubkey`, streaming (the file is never held
/// whole in memory). `comment`, when given, must equal the signature's trusted comment.
pub fn verify_file(pubkey: &str, sig: &str, path: &Path, comment: Option<&str>) -> Result<(), String> {
    let keys = parse_public_keys(pubkey)?;
    let sig = minisign_verify::Signature::decode(&signature_text(sig)?).map_err(|e| format!("bad signature: {e}"))?;
    // The signature names the key that made it: only that one can verify it.
    let mut v = keys
        .iter()
        .find_map(|k| k.verify_stream(&sig).ok())
        .ok_or("signature rejected: it was not made by a key this program trusts")?;
    let mut f = fs::File::open(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("read error: {e}"))?;
        if n == 0 {
            break;
        }
        v.update(&buf[..n]);
    }
    v.finalize().map_err(|e| format!("signature does not match the file: {e}"))?;
    if let Some(want) = comment {
        if sig.trusted_comment() != want {
            return Err(format!("signature is for another file or version ({:?})", sig.trusted_comment()));
        }
    }
    Ok(())
}

// ---- download -----------------------------------------------------------------------------

/// Downloads `url` to `dest`. Stops when the file grows past `cap` bytes or the transfer takes
/// longer than `timeout`; `progress` gets the size so far. HTTPS only unless a test says
/// otherwise, redirects included.
pub fn download(
    url: &str,
    dest: &Path,
    cap: u64,
    timeout: Duration,
    https_only: bool,
    progress: Option<&AtomicU64>,
) -> Result<u64, String> {
    if !url_ok(url, https_only) {
        return Err(format!("refusing to download {url}"));
    }
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let _ = fs::remove_file(dest);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .https_only(https_only)
        .user_agent(format!("search-linux/{}", current_version()))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| format!("download failed: {e}"))?;
    if response.body().content_length().is_some_and(|n| n > cap) {
        return Err("download is larger than allowed".into());
    }
    let mut body = response.body_mut().as_reader();
    let mut out = fs::File::create(dest).map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    let result = loop {
        let n = match body.read(&mut buf) {
            Ok(n) => n,
            Err(e) => break Err(format!("download failed: {e}")),
        };
        if n == 0 {
            break Ok(total);
        }
        total += n as u64;
        if total > cap {
            break Err("download is larger than allowed".into());
        }
        if let Err(e) = out.write_all(&buf[..n]) {
            break Err(format!("cannot write {}: {e}", dest.display()));
        }
        if let Some(p) = progress {
            p.store(total, Ordering::Relaxed);
        }
    };
    match result {
        Ok(0) => {
            let _ = fs::remove_file(dest);
            Err("empty download".into())
        }
        Ok(n) => Ok(n),
        Err(e) => {
            let _ = fs::remove_file(dest);
            Err(e)
        }
    }
}

// ---- the environment ------------------------------------------------------------------------

/// Everything the engine needs from the machine, so a test can build one by hand.
#[derive(Clone, Debug)]
pub struct Env {
    pub manifest_url: String,
    pub pubkey: String,
    pub https_only: bool,
    pub cache: PathBuf,
    pub arch: String,
    pub kind: InstallKind,
    pub pkg: PkgFormat,
    pub current: String,
    /// Debug builds only: behave like a release build even when this is a local one.
    pub forced: bool,
}

pub fn cache_dir() -> PathBuf {
    gtk::glib::user_cache_dir().join("search").join("update")
}

impl Env {
    pub fn detect() -> Env {
        let exe = std::env::current_exe().ok().and_then(|p| fs::canonicalize(&p).ok().or(Some(p))).unwrap_or_default();
        let appimage = std::env::var("APPIMAGE").ok();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        #[allow(unused_mut)]
        let mut env = Env {
            manifest_url: DEFAULT_MANIFEST_URL.to_string(),
            pubkey: PUBLIC_KEY.to_string(),
            https_only: true,
            cache: cache_dir(),
            arch: std::env::consts::ARCH.to_string(),
            kind: detect_kind(&exe, appimage.as_deref(), home.as_deref()),
            pkg: pkg_format(&fs::read_to_string("/etc/os-release").unwrap_or_default()),
            current: current_version().to_string(),
            forced: false,
        };
        // Overrides for testing the whole path against a local server, in a debug build only:
        // in a release build the address, the key and the target are not for anyone to change.
        #[cfg(debug_assertions)]
        {
            if let Ok(url) = std::env::var("SEARCH_UPDATE_URL") {
                env.manifest_url = url;
                env.https_only = false;
                env.forced = true;
            }
            if let Ok(key) = std::env::var("SEARCH_UPDATE_PUBKEY") {
                env.pubkey = fs::read_to_string(&key).unwrap_or(key);
            }
            if let Ok(target) = std::env::var("SEARCH_UPDATE_EXE") {
                env.kind = InstallKind::User(PathBuf::from(target));
            }
            if let Ok(version) = std::env::var("SEARCH_UPDATE_AS") {
                env.current = version;
            }
            if let Ok(dir) = std::env::var("SEARCH_UPDATE_CACHE") {
                env.cache = PathBuf::from(dir);
            }
            if std::env::var("SEARCH_UPDATE_FORCE").is_ok_and(|v| v == "1") {
                env.forced = true;
            }
        }
        env
    }

    /// Should this process check by itself (at start-up and every 4 hours)? A debug build doesn't.
    pub fn auto_checks(&self) -> bool {
        self.forced || !cfg!(debug_assertions)
    }
}

// ---- the pipeline ------------------------------------------------------------------------------

/// Fetches and reads `latest.json`; `Some` when a newer release exists.
pub fn check(env: &Env) -> Result<Option<Release>, String> {
    let tmp = env.cache.join("latest.json.part");
    download(&env.manifest_url, &tmp, MANIFEST_CAP, MANIFEST_TIMEOUT, env.https_only, None)?;
    let text = fs::read_to_string(&tmp).map_err(|e| format!("cannot read latest.json: {e}"));
    let _ = fs::remove_file(&tmp);
    let m = parse_manifest(&text?)?;
    Ok(evaluate(&m, &env.current, &env.kind, &env.arch, env.pkg, env.https_only))
}

fn staged_path(env: &Env, rel: &Release, asset: &Asset) -> PathBuf {
    env.cache.join(&rel.version).join(&asset.name)
}

/// Downloads the release file into the cache and verifies its signature (a good earlier
/// download is reused).
pub fn stage(env: &Env, rel: &Release, progress: Option<&AtomicU64>) -> Result<PathBuf, String> {
    let asset = rel.asset.as_ref().ok_or("this release has no file for this installation")?;
    if asset.name.is_empty() || asset.name.contains(['/', '\\']) || asset.name.starts_with('.') {
        return Err("unsafe file name in latest.json".into());
    }
    // Downloads of other versions aren't needed any more.
    if let Ok(rd) = fs::read_dir(&env.cache) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy() != rel.version.as_str() && e.path().is_dir() {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
    let path = staged_path(env, rel, asset);
    let comment = expected_comment(&rel.version, &asset.name);
    if path.is_file() && verify_file(&env.pubkey, &asset.signature, &path, Some(&comment)).is_ok() {
        return Ok(path);
    }
    let part = path.with_extension("part");
    download(&asset.url, &part, ASSET_CAP, ASSET_TIMEOUT, env.https_only, progress)?;
    if let Err(e) = verify_file(&env.pubkey, &asset.signature, &part, Some(&comment)) {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    fs::rename(&part, &path).map_err(|e| format!("cannot move the download: {e}"))?;
    Ok(path)
}

/// Puts a verified file in place. Returns the program to start on "Restart".
pub fn install(env: &Env, staged: &Path) -> Result<PathBuf, String> {
    match &env.kind {
        InstallKind::AppImage(target) => apply_appimage(staged, target).map(|_| target.clone()),
        InstallKind::User(exe) => apply_user(staged, exe).map(|_| exe.clone()),
        _ => Err("this installation is managed by something else".into()),
    }
}

/// Download, verify and install in one go; the cached copy is removed afterwards.
pub fn update(env: &Env, rel: &Release, progress: Option<&AtomicU64>) -> Result<PathBuf, String> {
    let staged = stage(env, rel, progress)?;
    let res = install(env, &staged);
    if res.is_ok() {
        if let Some(dir) = staged.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
    res
}

// ---- applying --------------------------------------------------------------------------------

fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|e| format!("chmod {}: {e}", path.display()))
}

/// Replaces `target` with the file `new` is, keeping the previous one as `<target>.old`. The swap
/// is a single `rename`, so `target` is always there, and a running copy keeps its own inode.
fn swap_in(new_content: &Path, target: &Path) -> Result<PathBuf, String> {
    let dir = target.parent().ok_or("bad path")?;
    let name = target.file_name().ok_or("bad path")?.to_string_lossy().into_owned();
    let new = dir.join(format!("{name}.new"));
    let old = dir.join(format!("{name}.old"));
    let _ = fs::remove_file(&new);
    if fs::rename(new_content, &new).is_err() {
        fs::copy(new_content, &new).map_err(|e| format!("cannot write next to {} ({}): {e}", target.display(), dir.display()))?;
    }
    if let Err(e) = set_mode(&new, 0o755) {
        let _ = fs::remove_file(&new);
        return Err(e);
    }
    if target.exists() {
        let _ = fs::remove_file(&old);
        if fs::hard_link(target, &old).is_err() {
            let _ = fs::copy(target, &old);
        }
    }
    fs::rename(&new, target).map_err(|e| {
        let _ = fs::remove_file(&new);
        format!("cannot replace {}: {e}", target.display())
    })?;
    Ok(old)
}

/// Replaces the AppImage at `target` with `staged`.
pub fn apply_appimage(staged: &Path, target: &Path) -> Result<PathBuf, String> {
    swap_in(staged, target)
}

/// Whether a file is a program the system can run (ELF) and not something else in disguise.
fn looks_like_program(path: &Path) -> bool {
    let mut magic = [0u8; 4];
    fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok()
        && &magic == b"\x7fELF"
        && fs::metadata(path).is_ok_and(|m| m.len() > 1000)
}

/// Replaces the user install at `exe` with the program inside the release tarball.
pub fn apply_user(staged: &Path, exe: &Path) -> Result<(), String> {
    let work = staged.parent().ok_or("bad path")?.join("unpacked");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("mkdir: {e}"))?;
    let out = Command::new("tar")
        .arg("-xzf")
        .arg(staged)
        .arg("-C")
        .arg(&work)
        .args(["--strip-components=1", "--no-same-owner"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run tar: {e}"))?;
    if !out.status.success() {
        let _ = fs::remove_dir_all(&work);
        return Err(format!("tar failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let bin = work.join("bin/search");
    if !looks_like_program(&bin) {
        let _ = fs::remove_dir_all(&work);
        return Err("the archive does not look like a search-linux release".into());
    }
    let result = swap_in(&bin, exe).map(|_| ());
    let _ = fs::remove_dir_all(&work);
    result
}

/// Starts `exe` again in its own process group after a short delay, so it outlives this process
/// and the single-instance registration is gone when it asks for it.
pub fn spawn_detached(exe: &Path, appimage: bool) {
    use std::os::unix::process::CommandExt;
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg("sleep 0.6; exec \"$0\" \"$@\"").arg(exe);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    if appimage {
        // The old mount's AppRun exports these; the new AppImage sets its own.
        for k in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
            cmd.env_remove(k);
        }
    }
    if let Ok(mut child) = cmd.spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::Arc;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("search-update-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    // ---- versions and schedule

    #[test]
    fn versions_parse_and_compare_numerically() {
        assert!(is_newer("0.0.10", "0.0.9"));
        assert!(is_newer("v0.1.0", "0.0.99"));
        assert!(!is_newer("0.0.7", "0.0.7"));
        assert!(!is_newer("0.0.6", "0.0.7"));
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1..3", "v", "1.2.3-rc1", "99999999999.0.0"] {
            assert!(Version::parse(bad).is_none(), "{bad:?}");
            assert!(!is_newer(bad, "0.0.1"), "an unreadable version is never newer: {bad:?}");
        }
    }

    #[test]
    fn checks_back_off_and_recover() {
        let now = Instant::now();
        let mut s = Schedule::new(now, Duration::from_secs(20));
        assert!(!s.due(now) && s.due(now + Duration::from_secs(21)));
        s.on_failure(now);
        assert_eq!(backoff(1), Duration::from_secs(300));
        assert_eq!(backoff(2), Duration::from_secs(600));
        assert_eq!(backoff(40), CHECK_EVERY, "never longer than the usual interval");
        s.on_success(now);
        assert!(!s.due(now + Duration::from_secs(3600)) && s.due(now + CHECK_EVERY));
    }

    #[test]
    fn each_version_is_announced_once() {
        let mut a = Announcer::default();
        assert!(a.should_announce("0.0.8"));
        assert!(!a.should_announce("0.0.8"));
        assert!(!a.should_announce("0.0.7"));
        assert!(a.should_announce("0.0.9"));
        assert!(!a.should_announce("nonsense"));
    }

    // ---- install kinds and distros

    #[test]
    fn the_install_kind_comes_from_where_the_program_is() {
        let home = Path::new("/home/ana");
        assert_eq!(detect_kind(Path::new("/tmp/x"), Some("/home/ana/Search.AppImage"), Some(home)), InstallKind::AppImage("/home/ana/Search.AppImage".into()));
        assert_eq!(detect_kind(Path::new("/home/ana/.local/bin/search"), None, Some(home)), InstallKind::User("/home/ana/.local/bin/search".into()));
        assert_eq!(detect_kind(Path::new("/usr/bin/search"), None, Some(home)), InstallKind::System);
        // A build run from a source tree is never overwritten.
        assert_eq!(detect_kind(Path::new("/home/ana/src/search-linux/target/release/search"), None, Some(home)), InstallKind::Other);
        assert_eq!(detect_kind(Path::new("/opt/search/bin/search"), None, Some(home)), InstallKind::Other);
        assert_eq!(detect_kind(Path::new("/home/ana/.local/bin/search"), Some(""), Some(home)), InstallKind::User("/home/ana/.local/bin/search".into()), "an empty $APPIMAGE is not one");
    }

    #[test]
    fn only_appimage_and_user_installs_update_themselves() {
        assert!(InstallKind::AppImage("/x".into()).can_self_update());
        assert!(InstallKind::User("/x".into()).can_self_update());
        assert!(!InstallKind::System.can_self_update());
        assert!(!InstallKind::Other.can_self_update());
    }

    #[test]
    fn the_distro_decides_the_package_and_the_command() {
        assert_eq!(pkg_format("ID=ubuntu\nID_LIKE=debian\n"), PkgFormat::Deb);
        assert_eq!(pkg_format("ID=fedora\n"), PkgFormat::Rpm);
        assert_eq!(pkg_format("ID=\"endeavouros\"\nID_LIKE=arch\n"), PkgFormat::Arch);
        assert_eq!(pkg_format("ID=gentoo\n"), PkgFormat::Unknown);
        let url = "https://github.com/x/y/releases/download/v1/p.deb";
        assert_eq!(install_command(PkgFormat::Deb, url).unwrap(), format!("curl -fLO {url} && sudo apt install ./p.deb"));
        assert!(install_command(PkgFormat::Rpm, url).unwrap().starts_with("sudo dnf install https://"));
        assert!(install_command(PkgFormat::Arch, url).unwrap().contains("pacman -U ./p.deb"));
        assert!(install_command(PkgFormat::Unknown, url).is_none());
    }

    // ---- deciding

    fn manifest(version: &str) -> Manifest {
        let mut platforms = BTreeMap::new();
        let base = format!("https://github.com/castrogusttavo/search-linux/releases/download/v{version}");
        for (k, f) in [
            ("linux-x86_64-appimage", format!("Search-{version}-x86_64.AppImage")),
            ("linux-x86_64-tarball", format!("search-linux-{version}-x86_64-linux.tar.gz")),
            ("linux-x86_64-deb", format!("search-linux_{version}-1_amd64.deb")),
        ] {
            let signed = !k.ends_with("deb");
            platforms.insert(k.to_string(), Platform { url: format!("{base}/{f}"), signature: if signed { "c2ln".into() } else { String::new() } });
        }
        Manifest { version: version.into(), notes: "## What changed\n- A thing\n- Another".into(), pub_date: String::new(), platforms }
    }

    #[test]
    fn nothing_to_do_when_not_newer() {
        let m = manifest("0.0.7");
        assert!(evaluate(&m, "0.0.7", &InstallKind::System, "x86_64", PkgFormat::Deb, true).is_none());
        assert!(evaluate(&m, "0.0.8", &InstallKind::System, "x86_64", PkgFormat::Deb, true).is_none());
    }

    #[test]
    fn a_user_install_gets_the_signed_tarball() {
        let m = manifest("0.0.8");
        let r = evaluate(&m, "0.0.7", &InstallKind::User("/x".into()), "x86_64", PkgFormat::Deb, true).unwrap();
        let a = r.asset.unwrap();
        assert_eq!(a.name, "search-linux-0.0.8-x86_64-linux.tar.gz");
        assert!(r.command.is_none());
        assert_eq!(r.page, "https://github.com/castrogusttavo/search-linux/releases/tag/v0.0.8");
    }

    #[test]
    fn an_appimage_gets_the_signed_appimage() {
        let m = manifest("0.0.8");
        let r = evaluate(&m, "0.0.7", &InstallKind::AppImage("/x".into()), "x86_64", PkgFormat::Unknown, true).unwrap();
        assert_eq!(r.asset.unwrap().name, "Search-0.0.8-x86_64.AppImage");
    }

    #[test]
    fn a_system_install_is_only_told_what_to_run() {
        let m = manifest("0.0.8");
        let r = evaluate(&m, "0.0.7", &InstallKind::System, "x86_64", PkgFormat::Deb, true).unwrap();
        assert!(r.asset.is_none(), "a system package is never replaced by the program itself");
        assert!(r.command.unwrap().contains("search-linux_0.0.8-1_amd64.deb"));
    }

    #[test]
    fn nothing_is_installed_from_an_unsigned_entry_or_a_plain_http_address() {
        let mut m = manifest("0.0.8");
        m.platforms.get_mut("linux-x86_64-tarball").unwrap().signature = String::new();
        let r = evaluate(&m, "0.0.7", &InstallKind::User("/x".into()), "x86_64", PkgFormat::Deb, true).unwrap();
        assert!(r.asset.is_none(), "no signature, no install");
        let mut m = manifest("0.0.8");
        m.platforms.get_mut("linux-x86_64-tarball").unwrap().url = "http://evil.example/a.tar.gz".into();
        let r = evaluate(&m, "0.0.7", &InstallKind::User("/x".into()), "x86_64", PkgFormat::Deb, true).unwrap();
        assert!(r.asset.is_none(), "https only");
    }

    #[test]
    fn another_architecture_finds_nothing_to_install() {
        let m = manifest("0.0.8");
        let r = evaluate(&m, "0.0.7", &InstallKind::User("/x".into()), "riscv64", PkgFormat::Deb, true).unwrap();
        assert!(r.asset.is_none());
    }

    #[test]
    fn a_bad_manifest_is_an_error_not_a_crash() {
        assert!(parse_manifest("not json").is_err());
        assert!(parse_manifest(r#"{"version":"banana"}"#).is_err());
        assert!(parse_manifest(r#"{"version":"0.0.8"}"#).is_ok());
    }

    // ---- signatures (with a key made here, not the real one)

    fn keypair() -> (minisign::PublicKey, minisign::SecretKey) {
        let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        (kp.pk, kp.sk)
    }

    fn sign(sk: &minisign::SecretKey, data: &[u8], comment: &str) -> String {
        minisign::sign(None, sk, std::io::Cursor::new(data), Some(comment), Some("test")).unwrap().to_string()
    }

    fn b64(bytes: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in bytes.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            out.push(T[(n >> 18) as usize & 63] as char);
            out.push(T[(n >> 12) as usize & 63] as char);
            out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
            out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
        }
        out
    }

    #[test]
    fn a_good_signature_verifies_in_text_and_in_base64() {
        let dir = scratch("sig-ok");
        let (pk, sk) = keypair();
        let file = dir.join("a.bin");
        fs::write(&file, b"the program").unwrap();
        let comment = expected_comment("0.0.8", "a.bin");
        let sig = sign(&sk, b"the program", &comment);
        let pubkey = pk.to_box().unwrap().to_string();
        verify_file(&pubkey, &sig, &file, Some(&comment)).unwrap();
        // As latest.json carries it: base64 of the .minisig text.
        verify_file(&pubkey, &b64(sig.as_bytes()), &file, Some(&comment)).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_changed_file_a_wrong_key_or_a_wrong_comment_is_refused() {
        let dir = scratch("sig-bad");
        let (pk, sk) = keypair();
        let (other_pk, _) = keypair();
        let file = dir.join("a.bin");
        let comment = expected_comment("0.0.8", "a.bin");
        let sig = sign(&sk, b"the program", &comment);
        let pubkey = pk.to_box().unwrap().to_string();

        fs::write(&file, b"the program, tampered").unwrap();
        assert!(verify_file(&pubkey, &sig, &file, Some(&comment)).unwrap_err().contains("does not match"));

        fs::write(&file, b"the program").unwrap();
        let other = other_pk.to_box().unwrap().to_string();
        assert!(verify_file(&other, &sig, &file, Some(&comment)).unwrap_err().contains("not made by a key"));

        // A validly signed OLD file offered as a newer release: the comment names the old one.
        let old = sign(&sk, b"the program", &expected_comment("0.0.1", "a.bin"));
        assert!(verify_file(&pubkey, &old, &file, Some(&comment)).unwrap_err().contains("another file or version"));
        // The same signature for another file name.
        assert!(verify_file(&pubkey, &sig, &file, Some(&expected_comment("0.0.8", "b.bin"))).is_err());

        assert!(verify_file(&pubkey, "garbage", &file, None).is_err());
        assert!(verify_file("not a key", &sig, &file, None).is_err());
        assert!(verify_file("", &sig, &file, None).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_key_built_in_is_a_real_public_key() {
        assert_eq!(parse_public_keys(PUBLIC_KEY).unwrap().len(), 1);
    }

    // ---- download, against a server on this machine

    /// Serves `routes` (path → (status, body)) until the listener is dropped with the process.
    fn serve(routes: Vec<(&'static str, u16, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let routes = Arc::new(routes);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let routes = routes.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap_or(0);
                    loop {
                        let mut h = String::new();
                        if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                            break;
                        }
                    }
                    let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let (status, body) = routes
                        .iter()
                        .find(|(p, ..)| *p == path)
                        .map(|(_, s, b)| (*s, b.clone()))
                        .unwrap_or((404, b"no".to_vec()));
                    let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = stream.write_all(&body);
                });
            }
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    #[test]
    fn download_gets_the_file_and_refuses_what_it_shouldnt() {
        let dir = scratch("download");
        let base = serve(vec![("/ok", 200, vec![7u8; 5000]), ("/big", 200, vec![1u8; 100_000]), ("/empty", 200, vec![]), ("/err", 500, b"x".to_vec())]);
        let dest = dir.join("f");
        let t = Duration::from_secs(10);
        assert_eq!(download(&format!("{base}/ok"), &dest, 1_000_000, t, false, None).unwrap(), 5000);
        assert_eq!(fs::read(&dest).unwrap().len(), 5000);
        let seen = AtomicU64::new(0);
        download(&format!("{base}/ok"), &dest, 1_000_000, t, false, Some(&seen)).unwrap();
        assert_eq!(seen.load(Ordering::Relaxed), 5000);

        assert!(download(&format!("{base}/big"), &dest, 50_000, t, false, None).unwrap_err().contains("larger"));
        assert!(!dest.exists(), "a refused download leaves nothing behind");
        assert!(download(&format!("{base}/empty"), &dest, 1000, t, false, None).unwrap_err().contains("empty"));
        assert!(download(&format!("{base}/err"), &dest, 1000, t, false, None).is_err());
        // Plain http is refused outright when https is required, and so are other schemes.
        assert!(download(&format!("{base}/ok"), &dest, 1_000_000, t, true, None).unwrap_err().contains("refusing"));
        assert!(download("file:///etc/passwd", &dest, 1000, t, false, None).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- applying

    #[test]
    fn an_appimage_is_replaced_atomically_and_the_old_one_kept() {
        let dir = scratch("appimage");
        let target = dir.join("Search.AppImage");
        fs::write(&target, b"old image").unwrap();
        let staged = dir.join("new");
        fs::write(&staged, b"new image").unwrap();
        let old = apply_appimage(&staged, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new image");
        assert_eq!(fs::read(old).unwrap(), b"old image");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o755);
        let _ = fs::remove_dir_all(&dir);
    }

    fn release_tarball(dir: &Path, program: &[u8]) -> PathBuf {
        let tree = dir.join("search-linux-9.9.9-x86_64-linux");
        fs::create_dir_all(tree.join("bin")).unwrap();
        fs::write(tree.join("bin/search"), program).unwrap();
        fs::write(tree.join("README.md"), "readme").unwrap();
        let tgz = dir.join("search-linux-9.9.9-x86_64-linux.tar.gz");
        let st = Command::new("tar").arg("-czf").arg(&tgz).arg("-C").arg(dir).arg("search-linux-9.9.9-x86_64-linux").status().unwrap();
        assert!(st.success());
        tgz
    }

    fn fake_program(tag: u8) -> Vec<u8> {
        let mut p = b"\x7fELF".to_vec();
        p.extend(std::iter::repeat_n(tag, 4000));
        p
    }

    #[test]
    fn a_user_install_takes_the_program_from_the_tarball() {
        let dir = scratch("user");
        let exe = dir.join("bin-dir/search");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, fake_program(1)).unwrap();
        let tgz = release_tarball(&dir.join("pkg"), &fake_program(2)).clone();
        let _ = &tgz;
        let staged_dir = dir.join("cache");
        fs::create_dir_all(&staged_dir).unwrap();
        let staged = staged_dir.join("r.tar.gz");
        fs::copy(&tgz, &staged).unwrap();
        apply_user(&staged, &exe).unwrap();
        assert_eq!(fs::read(&exe).unwrap()[4], 2, "the new program is in place");
        assert_eq!(fs::read(exe.with_file_name("search.old")).unwrap()[4], 1, "and the old one kept");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tarball_without_a_program_in_it_is_refused_and_nothing_is_replaced() {
        let dir = scratch("user-bad");
        let exe = dir.join("bin-dir/search");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, fake_program(1)).unwrap();
        for (name, program) in [("script", b"#!/bin/sh\necho owned\n".repeat(200)), ("tiny", b"\x7fELF".to_vec())] {
            let sub = dir.join(name);
            let tgz = release_tarball(&sub, &program);
            let staged_dir = dir.join(format!("cache-{name}"));
            fs::create_dir_all(&staged_dir).unwrap();
            let staged = staged_dir.join("r.tar.gz");
            fs::copy(&tgz, &staged).unwrap();
            assert!(apply_user(&staged, &exe).unwrap_err().contains("does not look like"), "{name}");
            assert_eq!(fs::read(&exe).unwrap()[4], 1, "{name}: the installed program is untouched");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- the whole path: manifest, signed download, install

    fn env_for(base: &str, cache: PathBuf, pubkey: String, kind: InstallKind) -> Env {
        Env {
            manifest_url: format!("{base}/latest.json"),
            pubkey,
            https_only: false,
            cache,
            arch: "x86_64".into(),
            kind,
            pkg: PkgFormat::Unknown,
            current: "0.0.7".into(),
            forced: true,
        }
    }

    #[test]
    fn a_newer_signed_release_is_downloaded_verified_and_installed() {
        let dir = scratch("e2e");
        let exe = dir.join("home/search");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, fake_program(1)).unwrap();
        let tgz = release_tarball(&dir.join("pkg"), &fake_program(9));
        let bytes = fs::read(&tgz).unwrap();
        let name = tgz.file_name().unwrap().to_string_lossy().into_owned();
        let (pk, sk) = keypair();
        let sig = sign(&sk, &bytes, &expected_comment("9.9.9", &name));

        // The server needs its own address inside the manifest: serve first, with the routes
        // that don't need it, then the manifest on a second server.
        let files = serve(vec![("/pkg.tar.gz", 200, bytes.clone())]);
        let manifest = format!(
            r#"{{"version":"9.9.9","notes":"What changed\n- It works","platforms":{{"linux-x86_64-tarball":{{"url":"{files}/{name}","signature":"{}"}}}}}}"#,
            b64(sig.as_bytes())
        );
        let files = serve(vec![(Box::leak(format!("/{name}").into_boxed_str()), 200, bytes), ("/latest.json", 200, manifest.clone().into_bytes())]);
        let manifest = manifest.replace(&manifest[manifest.find("http://").unwrap()..manifest.find(&format!("/{name}")).unwrap()], &files);
        let base = serve(vec![("/latest.json", 200, manifest.into_bytes())]);

        let env = env_for(&base, dir.join("cache"), pk.to_box().unwrap().to_string(), InstallKind::User(exe.clone()));
        let rel = check(&env).unwrap().expect("9.9.9 is newer than 0.0.7");
        assert_eq!(rel.version, "9.9.9");
        let progress = AtomicU64::new(0);
        let started = update(&env, &rel, Some(&progress)).unwrap();
        assert_eq!(started, exe);
        assert_eq!(fs::read(&exe).unwrap()[4], 9, "the new program is installed");
        assert!(progress.load(Ordering::Relaxed) > 0);
        assert!(!env.cache.join("9.9.9").exists(), "the cached download is removed after installing");

        // Up to date now: nothing to do.
        let mut same = env.clone();
        same.current = "9.9.9".into();
        assert!(check(&same).unwrap().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_release_signed_by_someone_else_is_never_installed() {
        let dir = scratch("e2e-forged");
        let exe = dir.join("home/search");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, fake_program(1)).unwrap();
        let tgz = release_tarball(&dir.join("pkg"), &fake_program(6));
        let bytes = fs::read(&tgz).unwrap();
        let name = tgz.file_name().unwrap().to_string_lossy().into_owned();
        let (trusted_pk, _) = keypair();
        let (_, attacker_sk) = keypair();
        let sig = sign(&attacker_sk, &bytes, &expected_comment("9.9.9", &name));
        let files = serve(vec![(Box::leak(format!("/{name}").into_boxed_str()), 200, bytes)]);
        let manifest = format!(
            r#"{{"version":"9.9.9","platforms":{{"linux-x86_64-tarball":{{"url":"{files}/{name}","signature":"{}"}}}}}}"#,
            b64(sig.as_bytes())
        );
        let base = serve(vec![("/latest.json", 200, manifest.into_bytes())]);
        let env = env_for(&base, dir.join("cache"), trusted_pk.to_box().unwrap().to_string(), InstallKind::User(exe.clone()));
        let rel = check(&env).unwrap().unwrap();
        let err = update(&env, &rel, None).unwrap_err();
        assert!(err.contains("not made by a key"), "{err}");
        assert_eq!(fs::read(&exe).unwrap()[4], 1, "the installed program is untouched");
        assert!(!env.cache.join("9.9.9").join(&name).exists(), "and the forged download is gone");
        let _ = fs::remove_dir_all(&dir);
    }
}

//! The password vault: sign-ins kept in one encrypted file, opened with a
//! master password. Nothing here touches the screen, the network or GTK.
//!
//! **Design.** The master password is stretched with Argon2id (64 MiB, three
//! passes) into a 256-bit key; the sign-ins are sealed with XChaCha20-Poly1305
//! under a fresh random 24-byte nonce at every save. The file's header (magic,
//! cost parameters, salt) is authenticated as associated data, so changing a
//! cost parameter to make unlocking cheap, or swapping the salt, fails the same
//! way a wrong password does. Only the key is kept in memory while unlocked,
//! and it is wiped when the vault is dropped.
//!
//! **What this does not do.** It cannot stop software running as the same
//! user from reading the process's memory while the vault is unlocked, and the
//! strings GTK hands over (the typed master password, a filled password) are
//! copies it can't scrub. It protects the file at rest: a stolen disk or
//! backup reveals nothing without the master password, and a short password is
//! only as strong as Argon2id makes guessing it slow.
//!
//! File: `"SRCHVLT1"`, m (KiB), t, p as little-endian u32, salt (16), nonce
//! (24), then the ciphertext with its 16-byte tag.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

const MAGIC: &[u8; 8] = b"SRCHVLT1";
const SALT: usize = 16;
const NONCE: usize = 24;
const KDF_BYTES: usize = 12;
const HEADER: usize = MAGIC.len() + KDF_BYTES + SALT;

/// Argon2id cost: memory in KiB, passes, lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kdf {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl Kdf {
    pub const STRONG: Kdf = Kdf { m_kib: 64 * 1024, t: 3, p: 1 };

    /// A file can't talk the program into unreasonable work: a header asking
    /// for gigabytes is corrupt, not a reason to try.
    fn acceptable(self) -> bool {
        (8..=512 * 1024).contains(&self.m_kib) && (1..=10).contains(&self.t) && (1..=4).contains(&self.p)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a vault, or one from a newer version.
    Unsupported,
    /// Too short or its header is nonsense.
    Corrupt,
    /// Wrong password, or the file was changed: the two can't be told apart,
    /// and shouldn't be.
    WrongPasswordOrTampered,
    /// The system had no randomness to give.
    Random,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub host: String,
    pub username: String,
    pub password: String,
    pub added: u64,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

#[derive(Deserialize)]
struct Plain {
    entries: Vec<Entry>,
}

#[derive(Serialize)]
struct PlainRef<'a> {
    entries: &'a [Entry],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Added,
    Updated,
    Unchanged,
}

pub struct Vault {
    key: Zeroizing<[u8; 32]>,
    salt: [u8; SALT],
    kdf: Kdf,
    entries: Vec<Entry>,
}

fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| Error::Random)?;
    Ok(bytes)
}

fn derive(password: &str, salt: &[u8], kdf: Kdf) -> Result<Zeroizing<[u8; 32]>, Error> {
    let params = Params::new(kdf.m_kib, kdf.t, kdf.p, Some(32)).map_err(|_| Error::Corrupt)?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|_| Error::Corrupt)?;
    Ok(key)
}

fn header(kdf: Kdf, salt: &[u8; SALT]) -> [u8; HEADER] {
    let mut h = [0u8; HEADER];
    h[..8].copy_from_slice(MAGIC);
    h[8..12].copy_from_slice(&kdf.m_kib.to_le_bytes());
    h[12..16].copy_from_slice(&kdf.t.to_le_bytes());
    h[16..20].copy_from_slice(&kdf.p.to_le_bytes());
    h[20..].copy_from_slice(salt);
    h
}

impl Vault {
    /// A new, empty vault under this master password.
    pub fn create(password: &str, kdf: Kdf) -> Result<Vault, Error> {
        let salt = random::<SALT>()?;
        let key = derive(password, &salt, kdf)?;
        Ok(Vault { key, salt, kdf, entries: Vec::new() })
    }

    pub fn unlock(file: &[u8], password: &str) -> Result<Vault, Error> {
        if file.len() < HEADER + NONCE + 16 {
            return Err(Error::Corrupt);
        }
        if &file[..8] != MAGIC {
            return Err(Error::Unsupported);
        }
        let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().expect("four bytes"));
        let kdf = Kdf { m_kib: word(8), t: word(12), p: word(16) };
        if !kdf.acceptable() {
            return Err(Error::Corrupt);
        }
        let salt: [u8; SALT] = file[20..HEADER].try_into().expect("sixteen bytes");
        let nonce = &file[HEADER..HEADER + NONCE];
        let sealed = &file[HEADER + NONCE..];

        let key = derive(password, &salt, kdf)?;
        let cipher = XChaCha20Poly1305::new_from_slice(&key[..]).map_err(|_| Error::Corrupt)?;
        let plain = cipher
            .decrypt(
                <&chacha20poly1305::XNonce>::try_from(nonce).map_err(|_| Error::Corrupt)?,
                Payload { msg: sealed, aad: &file[..HEADER] },
            )
            .map(Zeroizing::new)
            .map_err(|_| Error::WrongPasswordOrTampered)?;
        let plain: Plain = serde_json::from_slice(&plain).map_err(|_| Error::Corrupt)?;
        // `Plain` has a Drop-bearing field type, so move the entries out whole.
        let mut plain = plain;
        let entries = std::mem::take(&mut plain.entries);
        Ok(Vault { key, salt, kdf, entries })
    }

    /// The file's bytes. A new nonce every time: one is never used twice
    /// under the same key.
    pub fn seal(&self) -> Result<Vec<u8>, Error> {
        let nonce = random::<NONCE>()?;
        let head = header(self.kdf, &self.salt);
        let plain = Zeroizing::new(
            serde_json::to_vec(&PlainRef { entries: &self.entries }).map_err(|_| Error::Corrupt)?,
        );
        let cipher = XChaCha20Poly1305::new_from_slice(&self.key[..]).map_err(|_| Error::Corrupt)?;
        let sealed = cipher
            .encrypt(
                <&chacha20poly1305::XNonce>::try_from(&nonce[..]).map_err(|_| Error::Corrupt)?,
                Payload { msg: &plain, aad: &head },
            )
            .map_err(|_| Error::Corrupt)?;
        let mut out = Vec::with_capacity(HEADER + NONCE + sealed.len());
        out.extend_from_slice(&head);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    /// A new master password: a new salt and a new key. The caller saves.
    pub fn change_password(&mut self, new: &str) -> Result<(), Error> {
        let salt = random::<SALT>()?;
        self.key = derive(new, &salt, self.kdf)?;
        self.salt = salt;
        Ok(())
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The sign-ins for a site, exactly: a password saved for one host is
    /// never offered to another, subdomains included.
    pub fn for_host(&self, host: &str) -> Vec<&Entry> {
        self.entries.iter().filter(|e| e.host == host).collect()
    }

    pub fn upsert(&mut self, host: &str, username: &str, password: &str, now: u64) -> Change {
        match self.entries.iter_mut().find(|e| e.host == host && e.username == username) {
            Some(e) if e.password == password => Change::Unchanged,
            Some(e) => {
                e.password.zeroize();
                e.password = password.to_owned();
                e.added = now;
                Change::Updated
            }
            None => {
                self.entries.push(Entry {
                    host: host.to_owned(),
                    username: username.to_owned(),
                    password: password.to_owned(),
                    added: now,
                });
                Change::Added
            }
        }
    }

    /// Whether this exact sign-in is already kept, with this password.
    pub fn knows(&self, host: &str, username: &str, password: &str) -> bool {
        self.entries.iter().any(|e| e.host == host && e.username == username && e.password == password)
    }

    pub fn remove(&mut self, host: &str, username: &str) {
        self.entries.retain(|e| !(e.host == host && e.username == username));
    }
}

/// A new master password has to be worth having.
pub fn check_new_password(password: &str, again: &str) -> Result<(), &'static str> {
    if password.chars().count() < 8 {
        return Err("Use at least 8 characters.");
    }
    if password != again {
        return Err("The two passwords differ.");
    }
    Ok(())
}

/// The site a sign-in belongs to: the page's host, lower case, `www.` dropped.
/// The port is not part of it.
pub fn host_key(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = if host.starts_with('[') {
        host.split(']').next().map(|h| format!("{h}]"))?
    } else {
        host.split(':').next()?.to_owned()
    };
    let host = host.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    (!host.is_empty()).then_some(host)
}

/// Whether a page may be offered sign-ins or have one saved from it: a secure
/// page, or this machine's own.
pub fn fillable(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    url.starts_with("http://") && matches!(host_key(url).as_deref(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cheap enough for a test; the real cost is `Kdf::STRONG`.
    const FAST: Kdf = Kdf { m_kib: 64, t: 1, p: 1 };

    fn filled() -> Vault {
        let mut v = Vault::create("correct horse", FAST).unwrap();
        v.upsert("example.com", "ana", "s3cret", 10);
        v.upsert("example.com", "bob", "hunter2", 11);
        v.upsert("other.org", "ana", "pw", 12);
        v
    }

    #[test]
    fn round_trips_with_the_right_password() {
        let file = filled().seal().unwrap();
        let back = Vault::unlock(&file, "correct horse").unwrap();
        assert_eq!(back.entries().len(), 3);
        assert!(back.knows("example.com", "ana", "s3cret"));
    }

    #[test]
    fn a_wrong_password_opens_nothing() {
        let file = filled().seal().unwrap();
        assert_eq!(Vault::unlock(&file, "wrong").err(), Some(Error::WrongPasswordOrTampered));
        assert_eq!(Vault::unlock(&file, "").err(), Some(Error::WrongPasswordOrTampered));
    }

    #[test]
    fn the_file_does_not_contain_what_it_keeps() {
        let file = filled().seal().unwrap();
        let text = String::from_utf8_lossy(&file);
        for secret in ["s3cret", "hunter2", "example.com", "ana"] {
            assert!(!text.contains(secret), "{secret} is in the file in the clear");
        }
    }

    #[test]
    fn every_byte_of_the_file_is_protected() {
        let file = filled().seal().unwrap();
        // Flip one bit anywhere past the magic: salt, nonce, tag or body.
        for i in (MAGIC.len()..file.len()).step_by(3) {
            let mut bad = file.clone();
            bad[i] ^= 1;
            assert!(Vault::unlock(&bad, "correct horse").is_err(), "a change at byte {i} was not noticed");
        }
    }

    #[test]
    fn the_cost_parameters_are_authenticated_too() {
        let file = filled().seal().unwrap();
        // Ask for one fewer pass: it must not unlock, even with the right password.
        let mut bad = file.clone();
        bad[12..16].copy_from_slice(&2u32.to_le_bytes());
        assert!(Vault::unlock(&bad, "correct horse").is_err());
    }

    #[test]
    fn a_header_asking_for_absurd_work_is_refused_at_once() {
        let mut file = filled().seal().unwrap();
        file[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(Vault::unlock(&file, "x").err(), Some(Error::Corrupt));
    }

    #[test]
    fn short_and_foreign_files_are_not_vaults() {
        assert_eq!(Vault::unlock(b"tiny", "x").err(), Some(Error::Corrupt));
        let mut file = filled().seal().unwrap();
        file[..8].copy_from_slice(b"NOTAVLT!");
        assert_eq!(Vault::unlock(&file, "x").err(), Some(Error::Unsupported));
    }

    #[test]
    fn every_save_has_a_new_nonce_and_a_different_file() {
        let v = filled();
        let (a, b) = (v.seal().unwrap(), v.seal().unwrap());
        assert_ne!(&a[HEADER..HEADER + NONCE], &b[HEADER..HEADER + NONCE]);
        assert_ne!(a, b);
    }

    #[test]
    fn changing_the_password_changes_the_key_not_the_contents() {
        let mut v = filled();
        v.change_password("a different one").unwrap();
        let file = v.seal().unwrap();
        assert!(Vault::unlock(&file, "correct horse").is_err());
        let back = Vault::unlock(&file, "a different one").unwrap();
        assert_eq!(back.entries().len(), 3);
    }

    #[test]
    fn sign_ins_are_per_host_and_exact() {
        let v = filled();
        assert_eq!(v.for_host("example.com").len(), 2);
        assert!(v.for_host("evil-example.com").is_empty());
        assert!(v.for_host("sub.example.com").is_empty(), "a subdomain is another site");
        assert!(v.for_host("example.com.evil.net").is_empty());
    }

    #[test]
    fn upsert_adds_updates_and_leaves_alone() {
        let mut v = Vault::create("pw pw pw pw", FAST).unwrap();
        assert_eq!(v.upsert("a.com", "u", "one", 1), Change::Added);
        assert_eq!(v.upsert("a.com", "u", "one", 2), Change::Unchanged);
        assert_eq!(v.upsert("a.com", "u", "two", 3), Change::Updated);
        assert_eq!(v.entries().len(), 1);
        assert!(v.knows("a.com", "u", "two") && !v.knows("a.com", "u", "one"));
        v.remove("a.com", "u");
        assert!(v.entries().is_empty());
    }

    #[test]
    fn a_new_master_password_has_to_be_worth_having() {
        assert!(check_new_password("short", "short").is_err());
        assert!(check_new_password("long enough", "long enougx").is_err());
        assert!(check_new_password("long enough", "long enough").is_ok());
        // Eight characters, not eight bytes.
        assert!(check_new_password("ççççççç", "ççççççç").is_err());
        assert!(check_new_password("çççççççç", "çççççççç").is_ok());
    }

    #[test]
    fn the_host_is_the_page_host_alone() {
        assert_eq!(host_key("https://www.Example.com:8443/a?b#c").as_deref(), Some("example.com"));
        assert_eq!(host_key("https://user:pw@login.example.com/").as_deref(), Some("login.example.com"));
        assert_eq!(host_key("http://[::1]:3000/").as_deref(), Some("[::1]"));
        assert_eq!(host_key("about:blank"), None);
    }

    #[test]
    fn only_secure_pages_and_this_machine_take_sign_ins() {
        assert!(fillable("https://example.com/login"));
        assert!(fillable("http://localhost:8765/x"));
        assert!(fillable("http://127.0.0.1/"));
        assert!(!fillable("http://example.com/login"));
        assert!(!fillable("http://localhost.evil.com/"));
        assert!(!fillable("file:///etc/passwd"));
        assert!(!fillable("javascript:alert(1)"));
    }
}

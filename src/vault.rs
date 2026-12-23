//! Encrypting entries. All cryptography comes from the `argon2` and
//! `chacha20poly1305` crates.
//!
//! A random data key seals each entry with XChaCha20-Poly1305. The file holds
//! that key twice: sealed with a key made from the password, and sealed with a
//! key made from the recovery key. Argon2id makes both. Changing the password
//! only seals the data key again.
//!
//! Every sealed piece is tied to its purpose, such as "snippet 7", so pieces
//! cannot be swapped inside the file.

use crate::snippet::Snippet;
use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use std::io;
use zeroize::{Zeroize, Zeroizing};

const KEY_LENGTH: usize = 32;
const SALT_LENGTH: usize = 16;
const NONCE_LENGTH: usize = 24;
const RECOVERY_LENGTH: usize = 20;

/// The second choice that RFC 9106 recommends: 64 MiB, 3 passes, 4 lanes.
const MEMORY_KIB: u32 = if cfg!(test) { 64 } else { 64 * 1024 };
const PASSES: u32 = 3;
const LANES: u32 = 4;
/// A changed file must not make the app use up the computer.
const MOST_MEMORY_KIB: u32 = 1024 * 1024;
const MOST_PASSES: u32 = 50;
const MOST_LANES: u32 = 64;

/// Has no letters that look like digits.
const RECOVERY_LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The data key. Wiped when dropped, and boxed so that moving it leaves no copy.
pub struct Key(Box<Zeroizing<[u8; KEY_LENGTH]>>);

/// Bytes that the file shows as hexadecimal text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Bytes(pub Vec<u8>);

impl TryFrom<String> for Bytes {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Bytes, Self::Error> {
        let digit = |byte: u8| (byte as char).to_digit(16).map(|digit| digit as u8);
        let (pairs, []) = text.as_bytes().as_chunks::<2>() else {
            return Err("encrypted data is cut off");
        };
        pairs
            .iter()
            .map(|[high, low]| Some(digit(*high)? << 4 | digit(*low)?))
            .collect::<Option<Vec<u8>>>()
            .map(Bytes)
            .ok_or("encrypted data has wrong characters")
    }
}

impl From<Bytes> for String {
    fn from(bytes: Bytes) -> String {
        let digit = |value: u8| char::from(b"0123456789abcdef"[value as usize]);
        let bytes = bytes.0.iter();
        bytes
            .flat_map(|byte| [digit(byte >> 4), digit(byte & 15)])
            .collect()
    }
}

/// The data key, sealed with a key made from a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lock {
    memory_kib: u32,
    passes: u32,
    lanes: u32,
    salt: Bytes,
    key: Bytes,
}

/// The part of an encrypted file that the secrets open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vault {
    password: Lock,
    recovery: Lock,
}

const PASSWORD: &str = "data key for password";
const RECOVERY: &str = "data key for recovery key";

fn random<const N: usize>() -> io::Result<Zeroizing<[u8; N]>> {
    let mut bytes = Zeroizing::new([0; N]);
    getrandom::fill(&mut *bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes)
}

fn seal(key: &Key, purpose: &str, plain: &[u8]) -> io::Result<Vec<u8>> {
    // 24 random bytes are enough to never repeat.
    let nonce = random::<NONCE_LENGTH>()?;
    let payload = Payload {
        msg: plain,
        aad: purpose.as_bytes(),
    };
    let sealed = XChaCha20Poly1305::new((&**key.0).into())
        .encrypt(&XNonce::from(*nonce), payload)
        .map_err(|_| io::Error::other("The text could not be encrypted."))?;
    Ok([nonce.as_slice(), &sealed].concat())
}

/// None: another key, another purpose or changed bytes.
fn unseal(key: &Key, purpose: &str, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (nonce, sealed) = sealed.split_first_chunk::<NONCE_LENGTH>()?;
    let payload = Payload {
        msg: sealed,
        aad: purpose.as_bytes(),
    };
    let plain = XChaCha20Poly1305::new((&**key.0).into()).decrypt(&XNonce::from(*nonce), payload);
    plain.ok().map(Zeroizing::new)
}

impl Lock {
    fn new(secret: &[u8], purpose: &str, key: &Key) -> io::Result<Lock> {
        let mut lock = Lock {
            memory_kib: MEMORY_KIB,
            passes: PASSES,
            lanes: LANES,
            salt: Bytes(random::<SALT_LENGTH>()?.to_vec()),
            key: Bytes(Vec::new()),
        };
        lock.key = Bytes(seal(&lock.stretch(secret)?, purpose, &**key.0)?);
        Ok(lock)
    }

    /// Makes a key from a secret. Slow on purpose, so guessing is slow too.
    fn stretch(&self, secret: &[u8]) -> io::Result<Key> {
        let failed = |error: argon2::Error| io::Error::other(error.to_string());
        let params = Params::new(self.memory_kib, self.passes, self.lanes, Some(KEY_LENGTH))
            .map_err(failed)?;
        let count = params.block_count();
        let mut memory: Vec<Block> = Vec::new();
        memory
            .try_reserve_exact(count)
            .map_err(|_| io::Error::from(io::ErrorKind::OutOfMemory))?;
        memory.resize(count, Block::new());
        // Wiped and given back to Windows at the end of this function.
        let mut memory = Zeroizing::new(memory);
        let mut key = Key(Box::new(Zeroizing::new([0; KEY_LENGTH])));
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into_with_memory(
                secret,
                &self.salt.0,
                key.0.as_mut_slice(),
                memory.as_mut_slice(),
            )
            .map_err(failed)?;
        Ok(key)
    }

    /// None: wrong secret.
    fn open(&self, secret: &[u8], purpose: &str) -> io::Result<Option<Key>> {
        let Some(bytes) = unseal(&self.stretch(secret)?, purpose, &self.key.0) else {
            return Ok(None);
        };
        let mut key = Key(Box::new(Zeroizing::new([0; KEY_LENGTH])));
        if bytes.len() != KEY_LENGTH {
            return Ok(None);
        }
        key.0.copy_from_slice(&bytes);
        Ok(Some(key))
    }

    fn is_valid(&self) -> bool {
        self.memory_kib <= MOST_MEMORY_KIB
            && self.passes <= MOST_PASSES
            && self.lanes <= MOST_LANES
            && self.salt.0.len() == SALT_LENGTH
            && Params::new(self.memory_kib, self.passes, self.lanes, None).is_ok()
    }
}

impl Vault {
    /// Makes a new data key. Also returns the recovery key to show once.
    pub fn create(password: &str) -> io::Result<(Vault, Key, Zeroizing<String>)> {
        let key = Key(Box::new(random()?));
        let recovery = random::<RECOVERY_LENGTH>()?;
        let vault = Vault {
            password: Lock::new(password.as_bytes(), PASSWORD, &key)?,
            recovery: Lock::new(&*recovery, RECOVERY, &key)?,
        };
        Ok((vault, key, write_recovery(&recovery)))
    }

    /// The same data and recovery key with another password.
    pub fn with_password(&self, password: &str, key: &Key) -> io::Result<Vault> {
        Ok(Vault {
            password: Lock::new(password.as_bytes(), PASSWORD, key)?,
            recovery: self.recovery.clone(),
        })
    }

    /// None: wrong password.
    pub fn open(&self, password: &str) -> io::Result<Option<Key>> {
        self.password.open(password.as_bytes(), PASSWORD)
    }

    /// None: wrong recovery key.
    pub fn recover(&self, typed: &str) -> io::Result<Option<Key>> {
        match read_recovery(typed) {
            Some(secret) => self.recovery.open(&*secret, RECOVERY),
            None => Ok(None),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.password.is_valid() && self.recovery.is_valid()
    }
}

/// Eight groups of four letters. Each letter holds five bits.
fn write_recovery(bytes: &[u8; RECOVERY_LENGTH]) -> Zeroizing<String> {
    let mut text = Zeroizing::new(String::with_capacity(40));
    for at in 0..RECOVERY_LENGTH * 8 / 5 {
        if at > 0 && at % 4 == 0 {
            text.push('-');
        }
        let bits = (at * 5..at * 5 + 5).fold(0, |bits, bit| {
            bits << 1 | (bytes[bit / 8] >> (7 - bit % 8) & 1) as usize
        });
        text.push(RECOVERY_LETTERS[bits] as char);
    }
    text
}

/// Accepts small letters, missing dashes, and O, I and L for 0 and 1.
fn read_recovery(text: &str) -> Option<Zeroizing<[u8; RECOVERY_LENGTH]>> {
    let mut bytes = Zeroizing::new([0u8; RECOVERY_LENGTH]);
    let mut at = 0;
    for letter in text.bytes().filter(|byte| !matches!(byte, b'-' | b' ')) {
        let letter = match letter.to_ascii_uppercase() {
            b'O' => b'0',
            b'I' | b'L' => b'1',
            other => other,
        };
        let value = RECOVERY_LETTERS.iter().position(|other| *other == letter)?;
        for bit in (0..5).rev() {
            *bytes.get_mut(at / 8)? |= (value >> bit & 1) as u8 * (0x80 >> (at % 8));
            at += 1;
        }
    }
    (at == RECOVERY_LENGTH * 8).then_some(bytes)
}

/// Raised if the layout below ever changes.
const LAYOUT: u8 = 1;

/// A plain byte layout, because a JSON reader leaves copies of the text behind
/// in memory that this app could not wipe.
pub fn seal_snippet(key: &Key, purpose: &str, snippet: &Snippet) -> io::Result<Bytes> {
    let parts = [&snippet.title, &snippet.group, &snippet.text];
    let length = 2 + parts.iter().map(|part| 8 + part.len()).sum::<usize>();
    let mut plain = Zeroizing::new(Vec::with_capacity(length));
    plain.push(LAYOUT);
    plain.push(snippet.pinned as u8 | (snippet.has_blanks as u8) << 1);
    for part in parts {
        plain.extend((part.len() as u64).to_le_bytes());
        plain.extend(part.as_bytes());
    }
    seal(key, purpose, &plain).map(Bytes)
}

/// None: another key, another purpose or changed bytes.
pub fn open_snippet(key: &Key, purpose: &str, sealed: &Bytes) -> Option<Snippet> {
    let plain = unseal(key, purpose, &sealed.0)?;
    let ([LAYOUT, flags], mut rest) = plain.split_first_chunk::<2>()? else {
        return None;
    };
    let mut part = || {
        let (length, after) = rest.split_first_chunk::<8>()?;
        let length = usize::try_from(u64::from_le_bytes(*length)).ok()?;
        let (text, after) = after.split_at_checked(length)?;
        rest = after;
        str::from_utf8(text).ok().map(str::to_owned)
    };
    let mut snippet = Snippet::default();
    snippet.title = part()?;
    snippet.group = part()?;
    snippet.text = part()?;
    snippet.pinned = flags & 1 != 0;
    snippet.has_blanks = flags & 2 != 0;
    Some(snippet)
}

impl Zeroize for Snippet {
    fn zeroize(&mut self) {
        self.title.zeroize();
        self.text.zeroize();
        self.group.zeroize();
    }
}

impl Drop for Snippet {
    fn drop(&mut self) {
        self.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippet() -> Snippet {
        let mut snippet = Snippet::default();
        snippet.title = "Tïtle".into();
        snippet.text = "line\r\n\0 😀 {name}".into();
        snippet.pinned = true;
        snippet
    }

    #[test]
    fn password_and_recovery_key_open_the_same_data() {
        let (vault, key, recovery) = Vault::create("correct horse").unwrap();
        let sealed = seal_snippet(&key, "snippet 1", &snippet()).unwrap();
        for key in [vault.open("correct horse"), vault.recover(&recovery)] {
            let opened = open_snippet(&key.unwrap().unwrap(), "snippet 1", &sealed);
            assert_eq!(opened, Some(snippet()));
        }
        for wrong in ["", "correct hors", "Correct horse", &recovery] {
            assert!(vault.open(wrong).unwrap().is_none(), "{wrong}");
        }
        for wrong in [
            "",
            "correct horse",
            &recovery[1..],
            &format!("{}0", *recovery),
        ] {
            assert!(vault.recover(wrong).unwrap().is_none(), "{wrong}");
        }
    }

    #[test]
    fn a_new_password_replaces_the_old_one_and_keeps_the_recovery_key() {
        let (vault, key, recovery) = Vault::create("first").unwrap();
        let sealed = seal_snippet(&key, "x", &snippet()).unwrap();
        let vault = vault.with_password("second", &key).unwrap();
        assert!(vault.open("first").unwrap().is_none());
        for key in [vault.open("second"), vault.recover(&recovery)] {
            assert!(open_snippet(&key.unwrap().unwrap(), "x", &sealed).is_some());
        }
    }

    #[test]
    fn changed_or_moved_data_is_refused() {
        let (_, key, _) = Vault::create("a").unwrap();
        let (_, other, _) = Vault::create("a").unwrap();
        let sealed = seal_snippet(&key, "snippet 1", &snippet()).unwrap();
        assert_ne!(sealed, seal_snippet(&key, "snippet 1", &snippet()).unwrap());
        assert!(open_snippet(&key, "snippet 2", &sealed).is_none());
        assert!(open_snippet(&other, "snippet 1", &sealed).is_none());
        for at in 0..sealed.0.len() {
            let mut changed = sealed.clone();
            changed.0[at] ^= 1;
            assert!(open_snippet(&key, "snippet 1", &changed).is_none());
            changed.0.truncate(at);
            assert!(open_snippet(&key, "snippet 1", &changed).is_none());
        }
    }

    #[test]
    fn recovery_key_is_easy_to_type() {
        let bytes = std::array::from_fn(|at| (at * 37 + 1) as u8);
        let text = write_recovery(&bytes);
        assert_eq!(text.len(), 39);
        let typed = text.to_lowercase().replace('-', " ");
        for typed in [&*text, &typed.replace('0', "o").replace('1', "l")] {
            assert_eq!(*read_recovery(typed).unwrap(), bytes);
        }
        assert!(read_recovery(&text.replace('-', "U")).is_none());
    }

    #[test]
    fn hexadecimal_survives_and_bad_text_is_refused() {
        let bytes = Bytes((0..=255).collect());
        assert_eq!(Bytes::try_from(String::from(bytes.clone())), Ok(bytes));
        for bad in ["0", "0g", "é"] {
            assert!(Bytes::try_from(bad.to_owned()).is_err());
        }
    }

    #[test]
    fn extreme_costs_in_a_file_are_refused() {
        let (vault, ..) = Vault::create("a").unwrap();
        assert!(vault.is_valid());
        for change in [
            |lock: &mut Lock| lock.memory_kib = u32::MAX,
            |lock: &mut Lock| lock.memory_kib = 0,
            |lock: &mut Lock| lock.passes = 1_000_000,
            |lock: &mut Lock| lock.lanes = 0,
            |lock: &mut Lock| lock.salt.0.clear(),
        ] {
            let mut bad = vault.clone();
            change(&mut bad.recovery);
            assert!(!bad.is_valid());
        }
    }
}

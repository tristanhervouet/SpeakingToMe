//! The encryption of the sync folder, the same on every device: a key
//! derived from the passphrase with Argon2 (salt in `meta.json`), and each
//! device file sealed with XChaCha20-Poly1305 (24-byte nonce, then the
//! ciphertext). `meta.json` also holds a sealed check value, so a wrong
//! passphrase is told apart from a damaged file.

pub mod clips;

use argon2::Argon2;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

/// The folder made inside the folder the user picks.
pub const FOLDER: &str = "SpeakingToMe-Sync";
const CHECK: &[u8] = b"speaking-to-me-sync-v1";
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// `meta.json`, at the root of the sync folder.
#[derive(Serialize, Deserialize)]
pub struct Meta {
    pub v: u32,
    pub salt: String,
    pub check: String,
}

pub fn derive_key(pass: &str, salt: &[u8]) -> Result<[u8; 32], String> {
    let mut key = [0u8; 32];
    Argon2::default().hash_password_into(pass.as_bytes(), salt, &mut key).map_err(|e| e.to_string())?;
    Ok(key)
}

pub fn encrypt(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>, String> {
    let mut nonce = [0u8; 24];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let ct = XChaCha20Poly1305::new(&(*key).into())
        .encrypt(&XNonce::from(nonce), data)
        .map_err(|_| "E:encrypt".to_string())?;
    let mut out = nonce.to_vec();
    out.extend(ct);
    Ok(out)
}

pub fn decrypt(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 24 + 16 {
        return Err("E:decrypt".into());
    }
    let (nonce, ct) = data.split_at(24);
    let nonce: [u8; 24] = nonce.try_into().map_err(|_| "E:decrypt".to_string())?;
    XChaCha20Poly1305::new(&(*key).into())
        .decrypt(&XNonce::from(nonce), ct)
        .map_err(|_| "E:decrypt".to_string())
}

/// The key of an existing folder, from its `meta.json`; `E:pass_wrong` if the
/// passphrase is not the one the folder was made with.
pub fn join(meta_json: &[u8], passphrase: &str) -> Result<[u8; 32], String> {
    join_checked(meta_json, passphrase, CHECK)
}

fn join_checked(meta_json: &[u8], passphrase: &str, expected: &[u8]) -> Result<[u8; 32], String> {
    if passphrase.chars().count() < 8 {
        return Err("E:pass_short".into());
    }
    let meta: Meta = serde_json::from_slice(meta_json).map_err(|e| e.to_string())?;
    let salt = B64.decode(&meta.salt).map_err(|e| e.to_string())?;
    let key = derive_key(passphrase, &salt)?;
    let check = B64.decode(&meta.check).map_err(|e| e.to_string())?;
    match decrypt(&key, &check) {
        Ok(v) if v == expected => Ok(key),
        _ => Err("E:pass_wrong".into()),
    }
}

/// A new folder: its `meta.json` and key.
pub fn create(passphrase: &str) -> Result<(Vec<u8>, [u8; 32]), String> {
    if passphrase.chars().count() < 8 {
        return Err("E:pass_short".into());
    }
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
    let key = derive_key(passphrase, &salt)?;
    let meta = Meta { v: 1, salt: B64.encode(salt), check: B64.encode(encrypt(&key, CHECK)?) };
    Ok((serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_opens_with_its_passphrase_only() {
        let (meta, key) = create("correct horse").unwrap();
        assert_eq!(join(&meta, "correct horse").unwrap(), key);
        assert_eq!(join(&meta, "wrong horse!").unwrap_err(), "E:pass_wrong");
        assert_eq!(join(&meta, "short").unwrap_err(), "E:pass_short");
        let sealed = encrypt(&key, b"hello").unwrap();
        assert_eq!(decrypt(&key, &sealed).unwrap(), b"hello");
        assert!(decrypt(&[0u8; 32], &sealed).is_err());
    }
}

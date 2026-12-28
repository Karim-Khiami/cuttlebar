//! Checksums and signatures, with the functions that Windows has for them.

use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::Security::Cryptography::{
    BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALG_HANDLE, BCRYPT_ECDSA_PUBLIC_P256_MAGIC,
    BCRYPT_FLAGS, BCRYPT_KEY_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptDestroyKey, BCryptHash,
    BCryptImportKeyPair, BCryptVerifySignature,
};

use crate::Result;

fn check(status: NTSTATUS, what: &str) -> Result<()> {
    status.ok().map_err(|e| format!("{what}: {e}"))
}

pub fn sha256(bytes: &[u8]) -> Result<[u8; 32]> {
    let mut sum = [0; 32];
    // SAFETY: the constant is documented as a handle that is always open, and
    // both buffers are passed on with their real size.
    check(unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut sum) }, "the checksum")?;
    Ok(sum)
}

struct Key(BCRYPT_KEY_HANDLE);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key is open and closed only here.
        let _ = unsafe { BCryptDestroyKey(self.0) };
    }
}

/// Was this text signed by the owner of the key? The signature is ECDSA with
/// P-256 and SHA-256. `key` is x and y, and `signature` is r and s.
pub fn is_signed(text: &str, signature: &[u8; 64], key: &[u8; 64]) -> Result<bool> {
    let sum = sha256(text.as_bytes())?;
    // The layout of BCRYPT_ECCKEY_BLOB: a number for the kind, the size of one
    // coordinate, and then both.
    let mut blob = Vec::with_capacity(72);
    blob.extend(BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend(32u32.to_le_bytes());
    blob.extend(key);
    let mut handle = BCRYPT_KEY_HANDLE::default();
    // SAFETY: the constant is a handle that is always open, `handle` is valid
    // for writing, and the blob is passed on with its size.
    let status = unsafe {
        BCryptImportKeyPair(
            BCRYPT_ECDSA_P256_ALG_HANDLE,
            None,
            BCRYPT_ECCPUBLIC_BLOB,
            &mut handle,
            &blob,
            0,
        )
    };
    check(status, "the key")?;
    let key = Key(handle);
    // SAFETY: the key is open, and this kind of key needs no padding.
    let status =
        unsafe { BCryptVerifySignature(key.0, None, &sum, signature, BCRYPT_FLAGS::default()) };
    // Every error means that the signature doesn't count.
    Ok(status.is_ok())
}

#[cfg(test)]
mod tests {
    use bar_core::update::{KEY, from_hex};

    use super::*;

    /// Made by `tools/sign.py --new-key`, for a version that nobody would install.
    const SIGNATURE: &str = "2590f56048b1b0dd9b7964a8f5b3b38101f496cdc9c14a1c70e7f398b9b60431\
                             8dfcb8f03f0b43bc7597a9a0c5c7ebc14ae9c4c12b8ab586510975a879aef96f";

    #[test]
    fn a_checksum_is_the_one_from_the_standard() {
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256(b"abc").unwrap(), from_hex(sum).unwrap());
    }

    #[test]
    fn only_the_right_signature_counts() {
        // The key made this signature when the app still had its first name. It never
        // signs a test again.
        let text = format!("tidebar 0.0.0 0 {}", "0".repeat(64));
        let (key, signature) = (from_hex(KEY).unwrap(), from_hex(SIGNATURE).unwrap());
        assert!(is_signed(&text, &signature, &key).unwrap());
        assert!(!is_signed(&text.replace("0.0.0", "0.0.1"), &signature, &key).unwrap());
        let mut other = signature;
        other[40] ^= 1;
        assert!(!is_signed(&text, &other, &key).unwrap());
        assert!(!is_signed(&text, &[0; 64], &key).unwrap());
        // Not a point on the curve, so not a key.
        assert!(is_signed(&text, &signature, &[7; 64]).is_err());
    }
}

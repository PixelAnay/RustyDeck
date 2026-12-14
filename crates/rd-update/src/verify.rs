//! Minisign verification with the embedded public key.

use minisign_verify::{PublicKey, Signature};

use crate::UpdateError;

/// Verify `data` against the text of a `.minisig` file with the base64 public key `public_key`.
/// Legacy (non-prehashed) signatures are refused: `minisign -S` writes prehashed ones.
pub fn verify_signature(public_key: &str, data: &[u8], sig_file: &[u8]) -> Result<(), UpdateError> {
    if public_key.trim().is_empty() || public_key.starts_with("REPLACE_") {
        return Err(UpdateError::NoPublicKey);
    }
    let pk = PublicKey::from_base64(public_key.trim())
        .map_err(|e| UpdateError::Signature(format!("public key: {e}")))?;
    let text = std::str::from_utf8(sig_file)
        .map_err(|_| UpdateError::Signature("signature file is not text".into()))?;
    let sig = Signature::decode(text).map_err(|e| UpdateError::Signature(e.to_string()))?;
    pk.verify(data, &sig, false)
        .map_err(|e| UpdateError::Signature(e.to_string()))
}

//! In-memory store for small binary assets such as album artwork. Ids are derived from the content, so the same
//! image keeps the same id. The store is bounded in bytes per asset and in the number of assets (oldest first out).
//! [`AssetStore::response`] turns one asset into an HTTP response. Which listeners route to it is decided in\n//! `server.rs` and `usb/router.rs` (local and USB only; the Wi-Fi browser listener does not serve artwork).

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Body;
use axum::http::{header, HeaderValue, Response, StatusCode};
use sha2::{Digest, Sha256};

/// Largest single asset accepted.
pub const MAX_ASSET_BYTES: usize = 2 * 1024 * 1024;
/// Assets kept before the oldest is dropped.
pub const MAX_ASSETS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AssetError {
    #[error("asset is {size} bytes, the limit is {limit}")]
    TooLarge { size: usize, limit: usize },
    #[error("asset is empty")]
    Empty,
}

/// Image type from the first bytes. Anything else is `None`, and is served as an opaque download.
pub fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'B', b'M', ..] => Some("image/bmp"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// Ids made by [`AssetStore::put`]: `art-` plus lowercase hex.
fn valid_id(id: &str) -> bool {
    id.strip_prefix("art-").is_some_and(|h| {
        !h.is_empty()
            && h.len() <= 32
            && h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

pub struct AssetStore {
    max_bytes: usize,
    max_items: usize,
    items: Mutex<VecDeque<(String, Arc<Asset>)>>,
}

impl Default for AssetStore {
    fn default() -> Self {
        Self::new(MAX_ASSET_BYTES, MAX_ASSETS)
    }
}

impl AssetStore {
    pub fn new(max_bytes: usize, max_items: usize) -> Self {
        Self {
            max_bytes,
            max_items: max_items.max(1),
            items: Mutex::new(VecDeque::new()),
        }
    }

    /// Store `bytes` and return the asset id (`art-` plus 16 hex characters of the SHA-256).
    pub fn put(&self, mime: &str, bytes: Vec<u8>) -> Result<String, AssetError> {
        if bytes.is_empty() {
            return Err(AssetError::Empty);
        }
        if bytes.len() > self.max_bytes {
            return Err(AssetError::TooLarge {
                size: bytes.len(),
                limit: self.max_bytes,
            });
        }
        let digest = Sha256::digest(&bytes);
        let mut id = String::from("art-");
        for b in &digest[..8] {
            let _ = write!(id, "{b:02x}");
        }
        let mut items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        if items.iter().any(|(k, _)| *k == id) {
            return Ok(id);
        }
        while items.len() >= self.max_items {
            items.pop_front();
        }
        items.push_back((
            id.clone(),
            Arc::new(Asset {
                mime: mime.to_string(),
                bytes,
            }),
        ));
        Ok(id)
    }

    pub fn get(&self, id: &str) -> Option<Arc<Asset>> {
        self.items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, a)| Arc::clone(a))
    }

    /// `GET /asset/<id>`: the bytes with a content type sniffed from the bytes themselves (the stored `mime` came
    /// from the OS and is not trusted), cached forever because the id is a hash of the content.
    pub fn response(&self, id: &str) -> Response<Body> {
        let found = valid_id(id).then(|| self.get(id)).flatten();
        let Some(asset) = found else {
            return status_only(StatusCode::NOT_FOUND);
        };
        let mime = sniff_image(&asset.bytes).unwrap_or("application/octet-stream");
        let mut res = Response::new(Body::from(asset.bytes.clone()));
        let h = res.headers_mut();
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
        h.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; sandbox"),
        );
        res
    }

    pub fn len(&self) -> usize {
        self.items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn status_only(status: StatusCode) -> Response<Body> {
    let mut res = Response::new(Body::empty());
    *res.status_mut() = status;
    res
}

impl std::fmt::Debug for AssetStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssetStore")
            .field("items", &self.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_sniffs_the_type_and_caches_forever() {
        let s = AssetStore::default();
        // The stored mime lies; the bytes are a PNG.
        let id = s
            .put("text/html", vec![0x89, b'P', b'N', b'G', 1, 2])
            .expect("put");
        let r = s.response(&id);
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "image/png");
        assert!(r.headers()[header::CACHE_CONTROL]
            .to_str()
            .expect("str")
            .contains("immutable"));
        assert_eq!(r.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let other = s.put("image/png", b"<svg onload=x>".to_vec()).expect("put");
        assert_eq!(
            s.response(&other).headers()[header::CONTENT_TYPE],
            "application/octet-stream"
        );
        assert_eq!(sniff_image(b"\xFF\xD8\xFF\xE0"), Some("image/jpeg"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff_image(b"GIF89a"), Some("image/gif"));
    }

    #[test]
    fn response_rejects_unknown_and_malformed_ids() {
        let s = AssetStore::default();
        for id in [
            "",
            "art-",
            "art-zz",
            "../x",
            "art-0123456789abcdef",
            "ART-1",
        ] {
            assert_eq!(s.response(id).status(), StatusCode::NOT_FOUND, "{id}");
        }
    }

    #[test]
    fn size_cap_and_empty_are_rejected() {
        let s = AssetStore::new(4, 2);
        assert_eq!(s.put("image/png", vec![]), Err(AssetError::Empty));
        assert_eq!(
            s.put("image/png", vec![0; 5]),
            Err(AssetError::TooLarge { size: 5, limit: 4 })
        );
        assert!(s.put("image/png", vec![1; 4]).is_ok());
    }

    #[test]
    fn same_content_same_id_and_oldest_is_evicted() {
        let s = AssetStore::new(16, 2);
        let a = s.put("image/png", vec![1]).expect("a");
        assert_eq!(s.put("image/png", vec![1]).expect("again"), a);
        assert_eq!(s.len(), 1);
        let b = s.put("image/png", vec![2]).expect("b");
        let c = s.put("image/jpeg", vec![3]).expect("c");
        assert!(s.get(&a).is_none());
        assert_eq!(s.get(&b).expect("b").bytes, vec![2]);
        assert_eq!(s.get(&c).expect("c").mime, "image/jpeg");
        assert!(a.starts_with("art-") && a.len() == 20);
    }
}

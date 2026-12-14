//! In-memory store for small binary assets such as album artwork. Ids are derived from the content, so the same
//! image keeps the same id. The store is bounded in bytes per asset and in the number of assets (oldest first out).
//! Serving the bytes over HTTP is a separate, later decision (BLUEPRINT 10): this only holds them.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};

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

#[cfg(test)]
mod tests {
    use super::*;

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

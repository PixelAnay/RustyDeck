//! The ureq based [`Fetcher`]: rustls, timeouts, size cap, no redirect to plain http.

use std::io::Read;
use std::time::Duration;

use crate::{require_https, Fetcher, UpdateError};

pub struct UreqFetcher {
    agent: ureq::Agent,
}

impl UreqFetcher {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
            .redirects(3)
            .user_agent(concat!("rustydeck-agent/", env!("CARGO_PKG_VERSION")))
            .build();
        Self { agent }
    }
}

impl Default for UreqFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Fetcher for UreqFetcher {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, UpdateError> {
        require_https(url)?;
        let resp = self
            .agent
            .get(url)
            .call()
            .map_err(|e| UpdateError::Fetch(e.to_string()))?;
        let mut out = Vec::new();
        resp.into_reader()
            .take(max_bytes as u64 + 1)
            .read_to_end(&mut out)
            .map_err(|e| UpdateError::Fetch(e.to_string()))?;
        if out.len() > max_bytes {
            return Err(UpdateError::Fetch("response is larger than the cap".into()));
        }
        Ok(out)
    }
}

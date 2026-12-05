//! Weak `ETag` generation, `If-None-Match` evaluation, and public cache
//! headers shared by the public JSON API and SSR HTML/sitemap endpoints.

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};

use crate::render::RENDERER_VERSION;

/// Public delivery cache policy: short fresh window with stale-while-revalidate
/// so publishes/edits appear quickly while CDNs and reverse proxies stay fast.
pub const PUBLIC_CACHE_CONTROL: &str = "public, max-age=60, stale-while-revalidate=300";

/// Incremental weak-ETag builder backed by SHA-256 and seeded with
/// [`RENDERER_VERSION`].
pub struct EtagHasher {
    hasher: Sha256,
}

impl EtagHasher {
    pub fn new(kind: &str) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(RENDERER_VERSION.to_le_bytes());
        hasher.update(b":");
        hasher.update(kind.as_bytes());
        hasher.update(b":");
        Self { hasher }
    }

    pub fn update_str(&mut self, value: &str) {
        self.hasher.update((value.len() as u64).to_le_bytes());
        self.hasher.update(value.as_bytes());
    }

    pub fn update_opt_str(&mut self, value: Option<&str>) {
        match value {
            Some(v) => {
                self.hasher.update([1u8]);
                self.update_str(v);
            }
            None => self.hasher.update([0u8]),
        }
    }

    pub fn update_i64(&mut self, value: i64) {
        self.hasher.update(value.to_le_bytes());
    }

    pub fn update_u64(&mut self, value: u64) {
        self.hasher.update(value.to_le_bytes());
    }

    pub fn update_bool(&mut self, value: bool) {
        self.hasher.update([u8::from(value)]);
    }

    /// Formats a weak entity-tag `W/"<16 lowercase hex chars>"`.
    pub fn finish(self) -> String {
        let digest = self.hasher.finalize();
        let mut hex = String::with_capacity(20);
        hex.push_str("W/\"");
        for byte in &digest[..8] {
            use std::fmt::Write as _;
            let _ = write!(hex, "{byte:02x}");
        }
        hex.push('"');
        hex
    }
}

/// Weak comparison per RFC 9110 §13.1.2: matches `*` or any comma-separated
/// entity-tag whose opaque-tag equals `etag`'s opaque-tag.
pub fn if_none_match_matches(headers: &HeaderMap, etag: &str) -> bool {
    let target = strip_weak_prefix(etag.trim());
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|header_val| {
            header_val
                .split(',')
                .map(str::trim)
                .any(|candidate| candidate == "*" || strip_weak_prefix(candidate) == target)
        })
}

fn strip_weak_prefix(tag: &str) -> &str {
    tag.strip_prefix("W/")
        .or_else(|| tag.strip_prefix("w/"))
        .unwrap_or(tag)
}

/// Builds a `304 Not Modified` response carrying `ETag` and public
/// `Cache-Control`.
pub fn not_modified(etag: &str) -> Response {
    let mut response = StatusCode::NOT_MODIFIED.into_response();
    apply_cache_headers(&mut response, etag);
    response
}

/// Attaches `ETag` and public `Cache-Control` headers to an existing response.
pub fn apply_cache_headers(response: &mut Response, etag: &str) {
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(etag) {
        headers.insert(header::ETAG, value);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(PUBLIC_CACHE_CONTROL),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etag_is_deterministic_and_weak() {
        let mut a = EtagHasher::new("post");
        a.update_str("hello");
        a.update_i64(42);
        let tag_a = a.finish();

        let mut b = EtagHasher::new("post");
        b.update_str("hello");
        b.update_i64(42);
        assert_eq!(tag_a, b.finish());
        assert!(tag_a.starts_with("W/\""));
        assert!(tag_a.ends_with('"'));
    }

    #[test]
    fn if_none_match_handles_weak_strong_lists_and_wildcard() {
        let etag = "W/\"0123456789abcdef\"";
        for candidate in [
            "W/\"0123456789abcdef\"",
            "\"0123456789abcdef\"",
            "W/\"other\", W/\"0123456789abcdef\"",
            "*",
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(header::IF_NONE_MATCH, candidate.parse().unwrap());
            assert!(
                if_none_match_matches(&headers, etag),
                "should match {candidate}"
            );
        }

        let mut headers = HeaderMap::new();
        headers.insert(
            header::IF_NONE_MATCH,
            "W/\"ffffffffffffffff\"".parse().unwrap(),
        );
        assert!(!if_none_match_matches(&headers, etag));
    }
}

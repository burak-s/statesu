//! Saved SSR page settings for one blog.
//!
//! Owners opt in to proxy-ready SSR HTML pages (`/public/blogs/{slug}/pages/...`)
//! by saving a validated, schema-versioned `PageSettings` document. `None`
//! disables the SSR pages endpoint (`404`) so blogs never expose unintended
//! canonical URLs before the owner configures `site_origin`.

use crate::blog::service::normalize_origin;
use crate::error::Error;
use crate::ids::valid_slug;

pub const PAGE_SETTINGS_VERSION: u32 = 1;

pub const MAX_PATH_BYTES: usize = 128;
pub const MAX_EXCLUDED_SLUGS: usize = 64;
pub const MAX_LANG_BYTES: usize = 35;
pub const MAX_TITLE_BYTES: usize = 128;
pub const MAX_DESCRIPTION_BYTES: usize = 320;
pub const MAX_NAV_LINKS: usize = 12;
pub const MAX_NAV_LABEL_BYTES: usize = 48;
pub const MAX_URL_BYTES: usize = 256;
pub const MAX_AUTHOR_NAME_BYTES: usize = 128;

fn default_base_path() -> String {
    "/blog".to_owned()
}

fn default_lang() -> String {
    "en".to_owned()
}

/// Structured SSR page settings persisted as validated JSON on `blogs.page_settings`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageSettings {
    pub version: u32,
    pub site_origin: String,
    #[serde(default = "default_base_path")]
    pub base_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_slugs: Vec<String>,
    #[serde(default = "default_lang")]
    pub lang: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nav_links: Vec<NavLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stylesheet_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_url: Option<String>,
}

/// One navigation item rendered in the SSR page header.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavLink {
    pub label: String,
    pub href: String,
}

impl PageSettings {
    /// Validates and normalizes every field in place. Storage and SSR delivery
    /// only ever observe the normalized form.
    pub fn validate(&mut self) -> Result<(), Error> {
        if self.version != PAGE_SETTINGS_VERSION {
            return Err(Error::InvalidInput);
        }
        self.site_origin = validate_site_origin(&self.site_origin)?;
        self.base_path = normalize_route_path(&self.base_path)?;
        self.index_path = match self.index_path.take() {
            Some(raw) if !raw.trim().is_empty() => Some(normalize_route_path(&raw)?),
            _ => None,
        };
        if self.excluded_slugs.len() > MAX_EXCLUDED_SLUGS {
            return Err(Error::InvalidInput);
        }
        for slug in &mut self.excluded_slugs {
            *slug = slug.trim().to_owned();
            if !valid_slug(slug) {
                return Err(Error::InvalidInput);
            }
        }
        self.excluded_slugs.sort();
        self.excluded_slugs.dedup();

        self.lang = validate_lang(&self.lang)?;
        self.title = validate_optional_text(self.title.take(), MAX_TITLE_BYTES)?;
        self.description = validate_optional_text(self.description.take(), MAX_DESCRIPTION_BYTES)?;

        if self.nav_links.len() > MAX_NAV_LINKS {
            return Err(Error::InvalidInput);
        }
        for link in &mut self.nav_links {
            link.label = validate_required_text(&link.label, MAX_NAV_LABEL_BYTES)?;
            link.href = validate_link_url(&link.href)?;
        }

        self.stylesheet_url = match self.stylesheet_url.take() {
            Some(raw) if !raw.trim().is_empty() => Some(validate_link_url(&raw)?),
            _ => None,
        };
        self.author_name = validate_optional_text(self.author_name.take(), MAX_AUTHOR_NAME_BYTES)?;
        self.author_url = match self.author_url.take() {
            Some(raw) if !raw.trim().is_empty() => Some(validate_link_url(&raw)?),
            _ => None,
        };
        Ok(())
    }

    /// Path serving the blog index (`index_path` when set, otherwise `base_path`).
    pub fn effective_index_path(&self) -> &str {
        self.index_path.as_deref().unwrap_or(&self.base_path)
    }

    /// Display title (`title` override when set, otherwise the blog's `name`).
    pub fn effective_title<'a>(&'a self, blog_name: &'a str) -> &'a str {
        self.title.as_deref().unwrap_or(blog_name)
    }

    /// Path for a single post slug (`/{slug}` when `base_path == "/"`, else `{base_path}/{slug}`).
    pub fn post_path(&self, slug: &str) -> String {
        if self.base_path == "/" {
            format!("/{slug}")
        } else {
            format!("{}/{slug}", self.base_path)
        }
    }

    /// Path for `sitemap.xml` under `effective_index_path`.
    pub fn sitemap_path(&self) -> String {
        let index = self.effective_index_path();
        if index == "/" {
            "/sitemap.xml".to_owned()
        } else {
            format!("{index}/sitemap.xml")
        }
    }

    /// Canonical absolute URL derived strictly from `site_origin` (never `Host`).
    pub fn canonical_url(&self, path: &str) -> String {
        format!("{}{}", self.site_origin, path)
    }

    /// Absolute stylesheet URL (root-relative paths resolve against `site_origin`
    /// so direct previews and proxied pages both load cleanly).
    pub fn resolved_stylesheet_url(&self) -> Option<String> {
        let raw = self.stylesheet_url.as_deref()?;
        if raw.starts_with('/') {
            Some(format!("{}{}", self.site_origin, raw))
        } else {
            Some(raw.to_owned())
        }
    }

    /// Origin allowed in CSP `style-src` for the configured `stylesheet_url`.
    pub fn stylesheet_csp_origin(&self) -> Option<String> {
        let resolved = self.resolved_stylesheet_url()?;
        origin_of_url(&resolved)
    }

    /// Resolves `author_url` against `site_origin` when root-relative.
    pub fn resolved_author_url(&self) -> Option<String> {
        let raw = self.author_url.as_deref()?;
        if raw.starts_with('/') {
            Some(format!("{}{}", self.site_origin, raw))
        } else {
            Some(raw.to_owned())
        }
    }

    /// True if `slug` is explicitly excluded or its rendered post path would
    /// collide with `effective_index_path` (for both root and non-root layouts).
    pub fn is_excluded_slug(&self, slug: &str) -> bool {
        self.excluded_slugs.iter().any(|s| s == slug)
            || self.post_path(slug) == self.effective_index_path()
    }
}

/// Parses stored `page_settings` defensively: invalid or unsupported JSON reads
/// as `None` so one bad row never breaks delivery.
pub fn parse_saved(raw: &str) -> Option<PageSettings> {
    let mut value: PageSettings = serde_json::from_str(raw).ok()?;
    value.validate().ok()?;
    Some(value)
}

/// Serializes validated `PageSettings` for storage.
pub fn to_json(value: &PageSettings) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| {
        Error::Internal(crate::error::InternalError::new(std::io::Error::other(
            "page settings serialize",
        )))
    })
}

/// `site_origin` must be a bare `https://` origin, or `http://` only for local
/// development hosts (`localhost`, `127.0.0.1`, `[::1]`).
fn validate_site_origin(input: &str) -> Result<String, Error> {
    let normalized = normalize_origin(input)?;
    if normalized.len() > MAX_URL_BYTES {
        return Err(Error::InvalidInput);
    }
    if let Some(rest) = normalized.strip_prefix("http://") {
        let host = if rest.starts_with('[') {
            rest.split_once(']')
                .map(|(h, _)| format!("{h}]"))
                .unwrap_or_default()
        } else {
            rest.split(':').next().unwrap_or_default().to_owned()
        };
        if !matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]") {
            return Err(Error::InvalidInput);
        }
    }
    Ok(normalized)
}

/// `"/"` or lowercase slug segments (`^/[a-z0-9-]+(?:/[a-z0-9-]+)*$`), ≤128 bytes.
fn normalize_route_path(input: &str) -> Result<String, Error> {
    let trimmed = input.trim();
    if trimmed == "/" {
        return Ok("/".to_owned());
    }
    let without_trailing = trimmed.trim_end_matches('/');
    if !without_trailing.starts_with('/') || without_trailing.len() > MAX_PATH_BYTES {
        return Err(Error::InvalidInput);
    }
    let rest = &without_trailing[1..];
    if rest.is_empty() || rest.split('/').any(|segment| !valid_slug(segment)) {
        return Err(Error::InvalidInput);
    }
    Ok(without_trailing.to_owned())
}

/// BCP-47 language tag: `^[a-zA-Z]{2,8}(?:-[a-zA-Z0-9]{1,8})*$`.
fn validate_lang(input: &str) -> Result<String, Error> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_LANG_BYTES {
        return Err(Error::InvalidInput);
    }
    let mut parts = trimmed.split('-');
    let first = parts.next().ok_or(Error::InvalidInput)?;
    if !(2..=8).contains(&first.len()) || !first.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(Error::InvalidInput);
    }
    for subtag in parts {
        if !(1..=8).contains(&subtag.len()) || !subtag.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(Error::InvalidInput);
        }
    }
    Ok(trimmed.to_owned())
}

fn validate_required_text(input: &str, max_bytes: usize) -> Result<String, Error> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > max_bytes || !is_single_line_printable(trimmed) {
        return Err(Error::InvalidInput);
    }
    Ok(trimmed.to_owned())
}

fn validate_optional_text(
    input: Option<String>,
    max_bytes: usize,
) -> Result<Option<String>, Error> {
    let Some(raw) = input else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > max_bytes || !is_single_line_printable(trimmed) {
        return Err(Error::InvalidInput);
    }
    Ok(Some(trimmed.to_owned()))
}

fn is_single_line_printable(text: &str) -> bool {
    text.chars()
        .all(|ch| (0x20..=0x7E).contains(&(ch as u32)) || (ch as u32) >= 0xA0)
}

/// Accepts either a root-relative path starting with `/` (not `//`) or an
/// `https://` URL (no credentials, whitespace, or control chars).
fn validate_link_url(input: &str) -> Result<String, Error> {
    let trimmed = input.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_URL_BYTES
        || trimmed
            .bytes()
            .any(|b| b <= 0x20 || b == 0x7F || matches!(b, b'"' | b'<' | b'>' | b'\\'))
    {
        return Err(Error::InvalidInput);
    }
    if trimmed.starts_with('/') {
        if trimmed.starts_with("//") {
            return Err(Error::InvalidInput);
        }
        return Ok(trimmed.to_owned());
    }
    let (scheme, rest) = trimmed.split_once("://").ok_or(Error::InvalidInput)?;
    if !scheme.eq_ignore_ascii_case("https") {
        return Err(Error::InvalidInput);
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let normalized_origin = normalize_origin(&format!("https://{authority}"))?;
    let suffix = &rest[authority_end..];
    Ok(format!("{normalized_origin}{suffix}"))
}

fn origin_of_url(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return None;
    }
    Some(format!(
        "{}://{}",
        scheme.to_ascii_lowercase(),
        authority.to_ascii_lowercase()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(value: serde_json::Value) -> PageSettings {
        serde_json::from_value(value).expect("deserialize page settings")
    }

    #[test]
    fn valid_settings_normalize_and_compute_paths() {
        let mut settings = parse(json!({
            "version": 1,
            "site_origin": "HTTPS://BurakSelcuk.me",
            "base_path": "/",
            "index_path": "/blog/",
            "excluded_slugs": ["notes", "about", "notes"],
            "lang": "tr",
            "title": "Burak Selçuk",
            "description": "Personal notes and writing.",
            "nav_links": [
                { "label": "Home", "href": "/" },
                { "label": "GitHub", "href": "HTTPS://GitHub.com/burak" }
            ],
            "stylesheet_url": "/assets/blog.css",
            "author_name": "Burak Selçuk",
            "author_url": "/about"
        }));
        settings.validate().expect("valid");
        assert_eq!(settings.site_origin, "https://burakselcuk.me");
        assert_eq!(settings.base_path, "/");
        assert_eq!(settings.effective_index_path(), "/blog");
        assert_eq!(settings.excluded_slugs, vec!["about", "notes"]);
        assert_eq!(settings.post_path("statesu"), "/statesu");
        assert_eq!(settings.sitemap_path(), "/blog/sitemap.xml");
        assert_eq!(
            settings.canonical_url("/statesu"),
            "https://burakselcuk.me/statesu"
        );
        assert_eq!(
            settings.resolved_stylesheet_url().as_deref(),
            Some("https://burakselcuk.me/assets/blog.css")
        );
        assert_eq!(
            settings.stylesheet_csp_origin().as_deref(),
            Some("https://burakselcuk.me")
        );
        assert_eq!(settings.nav_links[1].href, "https://github.com/burak");
        assert!(settings.is_excluded_slug("about"));
        assert!(settings.is_excluded_slug("blog"));
        assert!(!settings.is_excluded_slug("statesu"));

        // Non-root index shadowing a post under base_path is also excluded.
        let mut nested = parse(json!({
            "version": 1,
            "site_origin": "https://example.com",
            "base_path": "/posts",
            "index_path": "/posts/news"
        }));
        nested.validate().expect("valid nested index");
        assert!(nested.is_excluded_slug("news"));
        assert!(!nested.is_excluded_slug("other"));
    }

    #[test]
    fn rejects_invalid_origins_paths_langs_and_urls() {
        // Non-localhost http origin is rejected; localhost http is allowed.
        assert!(
            parse(json!({ "version": 1, "site_origin": "http://example.com" }))
                .validate()
                .is_err()
        );
        assert!(
            parse(json!({ "version": 1, "site_origin": "http://localhost:8080" }))
                .validate()
                .is_ok()
        );
        // Paths with uppercase, traversal, or missing slash fail.
        for bad_path in ["blog", "/Blog", "/a//b", "/../etc", "/bad_slug"] {
            assert!(
                parse(json!({
                    "version": 1,
                    "site_origin": "https://example.com",
                    "base_path": bad_path
                }))
                .validate()
                .is_err(),
                "path {bad_path:?} should fail"
            );
        }
        // Dangerous nav/stylesheet URLs are rejected.
        for bad_url in [
            "javascript:alert(1)",
            "//evil.example/a.css",
            "http://insecure.example/a.css",
            "https://user:pass@example.com/a.css",
            "relative.css",
        ] {
            assert!(
                parse(json!({
                    "version": 1,
                    "site_origin": "https://example.com",
                    "stylesheet_url": bad_url
                }))
                .validate()
                .is_err(),
                "url {bad_url:?} should fail"
            );
        }
        // Invalid BCP-47 lang tags.
        for bad_lang in ["", "e", "en_US", "123", "en--US"] {
            assert!(
                parse(json!({
                    "version": 1,
                    "site_origin": "https://example.com",
                    "lang": bad_lang
                }))
                .validate()
                .is_err(),
                "lang {bad_lang:?} should fail"
            );
        }
        // Unknown fields rejected by serde.
        assert!(
            serde_json::from_value::<PageSettings>(json!({
                "version": 1,
                "site_origin": "https://example.com",
                "extra": true
            }))
            .is_err()
        );
    }
}

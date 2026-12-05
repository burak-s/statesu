//! Pure server-side rendering: Markdown-to-HTML sanitization, appearance CSS
//! emission, and SEO-ready HTML/sitemap assembly.
//!
//! This module has no database or HTTP dependencies so it stays pure,
//! deterministic, and trivially unit-testable.

pub mod css;
pub mod html;
pub mod markdown;

pub use markdown::{
    PostSummary, RenderedMarkdown, extract_excerpt, extract_summary, render_markdown,
};

/// Bump whenever renderer output changes in a way that should invalidate
/// cached `ETag`s for public JSON and SSR HTML responses.
pub const RENDERER_VERSION: u32 = 1;

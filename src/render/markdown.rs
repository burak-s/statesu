//! Pure-Rust Markdown-to-HTML renderer with strict sanitization, bounded
//! `{width=N}` image pins, trusted media `srcset` enrichment, and automatic
//! plain-text excerpt + cover image extraction.
//!
//! Security and rendering semantics mirror `web/src/embed/media-renderer.js`
//! and are verified together via `tests/fixtures/markdown_parity.json`.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::OnceLock;

use ammonia::{Builder, UrlRelative};
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};

use crate::media::MediaPublicMeta;

/// Maximum Unicode scalar values in an extracted plain-text excerpt.
pub const EXCERPT_MAX_CHARS: usize = 160;
/// Inclusive rendered-pixel bounds for `{width=N}` and metadata widths.
const WIDTH_RANGE: std::ops::RangeInclusive<u32> = 1..=9999;

/// Output of one Markdown render pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedMarkdown {
    pub html: String,
    pub excerpt: String,
    pub cover_image: Option<String>,
}

/// Lightweight summary output without HTML serialization or sanitization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostSummary {
    pub excerpt: String,
    pub cover_image: Option<String>,
}

/// Renders Markdown into sanitized HTML alongside a plain-text excerpt and
/// optional cover image URL.
///
/// Raw HTML in the input is discarded before serialization and the output is
/// scrubbed through `ammonia` as an unconditional second defense layer.
pub fn render_markdown(
    markdown: &str,
    media: &[MediaPublicMeta],
    fallback_title: Option<&str>,
) -> RenderedMarkdown {
    let media_by_url: HashMap<&str, &MediaPublicMeta> = media
        .iter()
        .map(|item| (item.source_url.as_str(), item))
        .collect();

    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let raw_events = coalesce_text_events(Parser::new_ext(markdown, options));

    let mut transformed = Vec::with_capacity(raw_events.len());
    let mut cover_image: Option<String> = None;
    let mut excerpt_collector = ExcerptCollector::default();
    let mut link_stack: Vec<bool> = Vec::new();
    let mut heading_depth: usize = 0;
    let mut code_block_depth: usize = 0;
    let mut suppressed_inline_tag: Option<&'static str> = None;

    let mut iter = raw_events.into_iter().peekable();
    while let Some(event) = iter.next() {
        if let Some(tag) = suppressed_inline_tag {
            match &event {
                Event::InlineHtml(raw) if is_closing_tag(raw, tag) => {
                    suppressed_inline_tag = None;
                    continue;
                }
                Event::End(
                    TagEnd::Paragraph
                    | TagEnd::Heading(_)
                    | TagEnd::Item
                    | TagEnd::BlockQuote(_)
                    | TagEnd::TableCell,
                ) => {
                    suppressed_inline_tag = None;
                }
                _ => continue,
            }
        }
        match event {
            // Raw author HTML is dropped unconditionally; inline <script>/<style>
            // also suppresses its body so code never leaks into text or excerpts.
            Event::Html(_) => {}
            Event::InlineHtml(ref raw) => {
                if let Some(tag) = opening_suppressed_tag(raw) {
                    suppressed_inline_tag = Some(tag);
                }
            }

            Event::Start(Tag::Heading { .. }) => {
                heading_depth += 1;
                excerpt_collector.push_separator(false);
                transformed.push(event);
            }
            Event::End(TagEnd::Heading(_)) => {
                heading_depth = heading_depth.saturating_sub(1);
                excerpt_collector.push_separator(false);
                transformed.push(event);
            }

            Event::Start(Tag::CodeBlock(_)) => {
                code_block_depth += 1;
                transformed.push(event);
            }
            Event::End(TagEnd::CodeBlock) => {
                code_block_depth = code_block_depth.saturating_sub(1);
                transformed.push(event);
            }

            Event::Start(Tag::Paragraph | Tag::Item | Tag::BlockQuote(_) | Tag::TableCell) => {
                excerpt_collector.push_separator(heading_depth == 0);
                transformed.push(event);
            }
            Event::End(
                TagEnd::Paragraph | TagEnd::Item | TagEnd::BlockQuote(_) | TagEnd::TableCell,
            ) => {
                excerpt_collector.push_separator(heading_depth == 0);
                transformed.push(event);
            }

            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                if let Some(safe_href) = safe_http_url(&dest_url) {
                    link_stack.push(true);
                    transformed.push(Event::Start(Tag::Link {
                        link_type,
                        dest_url: CowStr::from(safe_href),
                        title,
                        id,
                    }));
                } else {
                    // Unsafe links lose the anchor, never the words inside.
                    link_stack.push(false);
                }
            }
            Event::End(TagEnd::Link) => {
                if link_stack.pop().unwrap_or(false) {
                    transformed.push(Event::End(TagEnd::Link));
                }
            }

            Event::Start(Tag::Image {
                dest_url, title, ..
            }) => {
                let alt = collect_image_alt(&mut iter);
                let width_pin = consume_width_pin(&mut iter);
                if let Some(safe_src) = safe_http_url(&dest_url) {
                    if cover_image.is_none() {
                        cover_image = Some(safe_src.clone());
                    }
                    let meta = media_by_url.get(safe_src.as_str()).copied();
                    let markup = render_image_markup(&safe_src, &alt, &title, width_pin, meta);
                    transformed.push(Event::Html(CowStr::from(markup)));
                } else if !alt.is_empty() {
                    // Without a safe URL the words stay, the image does not.
                    transformed.push(Event::Text(CowStr::from(alt)));
                }
            }

            Event::Text(ref text) => {
                if code_block_depth == 0 {
                    excerpt_collector.push_text(text, heading_depth == 0);
                }
                transformed.push(event);
            }
            Event::Code(ref code) => {
                if code_block_depth == 0 {
                    excerpt_collector.push_text(code, heading_depth == 0);
                }
                transformed.push(event);
            }
            Event::SoftBreak | Event::HardBreak => {
                if code_block_depth == 0 {
                    excerpt_collector.push_separator(heading_depth == 0);
                }
                transformed.push(event);
            }

            other => transformed.push(other),
        }
    }

    let mut raw_html = String::new();
    html::push_html(&mut raw_html, transformed.into_iter());
    let html = sanitizer().clean(&raw_html).to_string();
    let excerpt = excerpt_collector.finish(fallback_title);

    RenderedMarkdown {
        html,
        excerpt,
        cover_image,
    }
}

/// Fast summary extraction (`excerpt` + optional `cover_image`) without HTML
/// serialization or sanitization; used by default JSON listings and SSR blog
/// index pages.
pub fn extract_summary(markdown: &str, fallback_title: Option<&str>) -> PostSummary {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut collector = ExcerptCollector::default();
    let mut cover_image: Option<String> = None;
    let mut heading_depth: usize = 0;
    let mut code_block_depth: usize = 0;
    let mut image_depth: usize = 0;
    let mut suppressed_inline_tag: Option<&'static str> = None;

    let mut iter = Parser::new_ext(markdown, options).peekable();
    while let Some(event) = iter.next() {
        if image_depth > 0 {
            match event {
                Event::Start(Tag::Image { .. }) => image_depth += 1,
                Event::End(TagEnd::Image) => {
                    image_depth -= 1;
                    if image_depth == 0
                        && code_block_depth == 0
                        && let Some(remainder) = take_post_image_text_without_width_pin(&mut iter)
                    {
                        collector.push_text(&remainder, heading_depth == 0);
                    }
                }
                _ => {}
            }
            continue;
        }
        if let Some(tag) = suppressed_inline_tag {
            match &event {
                Event::InlineHtml(raw) if is_closing_tag(raw, tag) => {
                    suppressed_inline_tag = None;
                    continue;
                }
                Event::End(
                    TagEnd::Paragraph
                    | TagEnd::Heading(_)
                    | TagEnd::Item
                    | TagEnd::BlockQuote(_)
                    | TagEnd::TableCell,
                ) => {
                    suppressed_inline_tag = None;
                }
                _ => continue,
            }
        }
        match event {
            Event::Html(_) => {}
            Event::InlineHtml(ref raw) => {
                if let Some(tag) = opening_suppressed_tag(raw) {
                    suppressed_inline_tag = Some(tag);
                }
            }
            Event::Start(Tag::Heading { .. }) => {
                heading_depth += 1;
                collector.push_separator(false);
            }
            Event::End(TagEnd::Heading(_)) => {
                heading_depth = heading_depth.saturating_sub(1);
                collector.push_separator(false);
            }
            Event::Start(Tag::CodeBlock(_)) => code_block_depth += 1,
            Event::End(TagEnd::CodeBlock) => {
                code_block_depth = code_block_depth.saturating_sub(1);
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                image_depth = 1;
                if cover_image.is_none()
                    && let Some(safe_src) = safe_http_url(&dest_url)
                {
                    cover_image = Some(safe_src);
                }
            }
            Event::Start(Tag::Paragraph | Tag::Item | Tag::BlockQuote(_) | Tag::TableCell)
            | Event::End(
                TagEnd::Paragraph | TagEnd::Item | TagEnd::BlockQuote(_) | TagEnd::TableCell,
            ) => {
                collector.push_separator(heading_depth == 0);
            }
            Event::Text(text) | Event::Code(text) if code_block_depth == 0 => {
                collector.push_text(&text, heading_depth == 0);
            }
            Event::SoftBreak | Event::HardBreak if code_block_depth == 0 => {
                collector.push_separator(heading_depth == 0);
            }
            _ => {}
        }
    }
    PostSummary {
        excerpt: collector.finish(fallback_title),
        cover_image,
    }
}

/// Consumes consecutive `Event::Text` items immediately following an image
/// (only up to `{width=9999}`'s length if it starts with `{`) and returns any
/// remaining non-width-pin text so `{width=N}` never leaks into excerpts.
fn take_post_image_text_without_width_pin<'a, I>(
    iter: &mut std::iter::Peekable<I>,
) -> Option<String>
where
    I: Iterator<Item = Event<'a>>,
{
    const MAX_PIN_BYTES: usize = "{width=9999}".len();
    let starts_with_brace = matches!(iter.peek(), Some(Event::Text(t)) if t.starts_with('{'));
    if !starts_with_brace {
        return None;
    }
    let mut buf = String::new();
    while let Some(Event::Text(_)) = iter.peek() {
        if let Some(Event::Text(text)) = iter.next() {
            buf.push_str(&text);
            if buf.contains('}') || buf.len() >= MAX_PIN_BYTES {
                break;
            }
        }
    }
    if let Some((consumed, _)) = parse_leading_width_suffix(&buf) {
        let rest = &buf[consumed..];
        (!rest.is_empty()).then(|| rest.to_owned())
    } else {
        Some(buf)
    }
}

/// Fast plain-text excerpt extraction without HTML serialization or sanitization.
pub fn extract_excerpt(markdown: &str, fallback_title: Option<&str>) -> String {
    extract_summary(markdown, fallback_title).excerpt
}

/// Detects an opening inline `<script...>` or `<style...>` tag (ignoring
/// self-closing tags).
fn opening_suppressed_tag(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.ends_with("/>") {
        return None;
    }
    let inner = trimmed.strip_prefix('<')?.trim_start();
    for tag in ["script", "style"] {
        if let Some(rest) = inner
            .get(..tag.len())
            .filter(|p| p.eq_ignore_ascii_case(tag))
        {
            let after = &inner[rest.len()..];
            if after.is_empty() || after.starts_with('>') || after.starts_with(char::is_whitespace)
            {
                return Some(tag);
            }
        }
    }
    None
}

/// Detects a matching closing `</script>` or `</style>` inline HTML token.
fn is_closing_tag(raw: &str, tag: &str) -> bool {
    let trimmed = raw.trim();
    let Some(inner) = trimmed.strip_prefix("</") else {
        return false;
    };
    let name = inner.trim_start().trim_end_matches('>').trim_end();
    name.eq_ignore_ascii_case(tag)
}

/// Coalesces consecutive `Event::Text` items in linear amortized time so
/// patterns split across punctuation tokens (such as `{width=640}`) appear in
/// one contiguous slice.
fn coalesce_text_events<'a>(parser: Parser<'a>) -> Vec<Event<'a>> {
    let mut events: Vec<Event<'a>> = Vec::new();
    let mut first_text: Option<CowStr<'a>> = None;
    let mut pending_buf = String::new();

    let flush = |events: &mut Vec<Event<'a>>,
                 first_text: &mut Option<CowStr<'a>>,
                 pending_buf: &mut String| {
        if !pending_buf.is_empty() {
            events.push(Event::Text(CowStr::from(std::mem::take(pending_buf))));
        } else if let Some(single) = first_text.take() {
            events.push(Event::Text(single));
        }
    };

    for event in parser {
        if let Event::Text(next) = event {
            if !pending_buf.is_empty() {
                pending_buf.push_str(&next);
            } else if let Some(first) = first_text.take() {
                pending_buf.reserve(first.len() + next.len());
                pending_buf.push_str(&first);
                pending_buf.push_str(&next);
            } else {
                first_text = Some(next);
            }
        } else {
            flush(&mut events, &mut first_text, &mut pending_buf);
            events.push(event);
        }
    }
    flush(&mut events, &mut first_text, &mut pending_buf);
    events
}

/// Drains inline events inside `Tag::Image`..`TagEnd::Image` into plain alt text.
fn collect_image_alt<'a, I>(iter: &mut std::iter::Peekable<I>) -> String
where
    I: Iterator<Item = Event<'a>>,
{
    let mut alt = String::new();
    let mut depth: usize = 1;
    for event in iter.by_ref() {
        match event {
            Event::Start(Tag::Image { .. }) => depth += 1,
            Event::End(TagEnd::Image) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Event::Text(text) | Event::Code(text) => alt.push_str(&text),
            Event::SoftBreak | Event::HardBreak => alt.push(' '),
            _ => {}
        }
    }
    alt
}

/// Consumes a leading `{width=N}` (1–4 ASCII digits) from the next text event.
/// Valid pins (`1..=9999`) return `Some(n)`; `{width=0}` still consumes the
/// suffix so it never leaks as literal text (mirroring `media-renderer.js`).
fn consume_width_pin<'a, I>(iter: &mut std::iter::Peekable<I>) -> Option<u32>
where
    I: Iterator<Item = Event<'a>>,
{
    let (consumed_len, width) = match iter.peek() {
        Some(Event::Text(text)) => parse_leading_width_suffix(text)?,
        _ => return None,
    };
    if let Some(Event::Text(text)) = iter.peek_mut() {
        let remainder = &text[consumed_len..];
        if remainder.is_empty() {
            iter.next();
        } else {
            *text = CowStr::from(remainder.to_owned());
        }
    }
    width
}

/// Matches a leading `{width=\d{1,4}}` and returns `(consumed_bytes, clamped_width)`.
fn parse_leading_width_suffix(text: &str) -> Option<(usize, Option<u32>)> {
    let rest = text.strip_prefix("{width=")?;
    let close = rest.find('}')?;
    let digits = &rest[..close];
    if !(1..=4).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let parsed = digits.parse::<u32>().ok()?;
    let consumed = "{width=".len() + close + 1;
    Some((consumed, clamp_width(Some(parsed))))
}

fn clamp_width(value: Option<u32>) -> Option<u32> {
    value.filter(|v| WIDTH_RANGE.contains(v))
}

/// Validates an absolute `http://` or `https://` URL with no credentials or
/// control characters, normalizing the scheme to lowercase.
pub fn safe_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .bytes()
            .any(|b| b <= 0x20 || b == 0x7F || matches!(b, b'"' | b'<' | b'>'))
    {
        return None;
    }
    let (scheme, rest) = trimmed.split_once("://")?;
    let scheme = match scheme {
        s if s.eq_ignore_ascii_case("https") => "https",
        s if s.eq_ignore_ascii_case("http") => "http",
        _ => return None,
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{rest}"))
}

/// Builds one escaped `<img>` tag; responsive `srcset`/`sizes` are emitted
/// exclusively from trusted `MediaPublicMeta` entries.
fn render_image_markup(
    src: &str,
    alt: &str,
    title: &str,
    width_pin: Option<u32>,
    meta: Option<&MediaPublicMeta>,
) -> String {
    let width = width_pin.or_else(|| meta.and_then(|m| clamp_width(m.source_width)));
    let mut out = String::with_capacity(src.len() + alt.len() + 64);
    out.push_str("<img src=\"");
    push_escaped_attr(&mut out, src);
    out.push_str("\" alt=\"");
    push_escaped_attr(&mut out, alt);
    out.push('"');

    if !title.is_empty() {
        out.push_str(" title=\"");
        push_escaped_attr(&mut out, title);
        out.push('"');
    }
    if let Some(w) = width {
        let _ = write!(out, " width=\"{w}\"");
    }
    if let Some(meta) = meta {
        let mut srcset = String::new();
        for variant in &meta.variants {
            let Some(variant_width) = variant.width else {
                continue;
            };
            let Some(variant_url) = safe_http_url(&variant.url) else {
                continue;
            };
            if !srcset.is_empty() {
                srcset.push_str(", ");
            }
            push_escaped_attr(&mut srcset, &variant_url);
            let _ = write!(srcset, " {variant_width}w");
        }
        if !srcset.is_empty() {
            out.push_str(" srcset=\"");
            out.push_str(&srcset);
            out.push('"');
            out.push_str(" sizes=\"");
            match width {
                Some(w) => {
                    let _ = write!(out, "(max-width: 640px) 100vw, min({w}px, 100vw)");
                }
                None => out.push_str("100vw"),
            }
            out.push('"');
        }
    }
    out.push_str(" loading=\"lazy\">");
    out
}

fn push_escaped_attr(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
}

/// Shared, immutable `ammonia` sanitizer configured once for the process.
fn sanitizer() -> &'static Builder<'static> {
    static SANITIZER: OnceLock<Builder<'static>> = OnceLock::new();
    SANITIZER.get_or_init(|| {
        let tags = HashSet::from([
            "p",
            "br",
            "hr",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "ul",
            "ol",
            "li",
            "blockquote",
            "pre",
            "code",
            "em",
            "strong",
            "del",
            "s",
            "sup",
            "sub",
            "table",
            "thead",
            "tbody",
            "tr",
            "th",
            "td",
            "span",
            "a",
            "img",
        ]);
        let mut tag_attributes = HashMap::new();
        tag_attributes.insert("a", HashSet::from(["href", "title"]));
        tag_attributes.insert(
            "img",
            HashSet::from(["src", "alt", "title", "width", "srcset", "sizes"]),
        );

        let mut builder = Builder::empty();
        builder
            .tags(tags)
            .tag_attributes(tag_attributes)
            .url_schemes(HashSet::from(["http", "https"]))
            .url_relative(UrlRelative::Deny)
            .link_rel(Some("noopener noreferrer"))
            .set_tag_attribute_value("a", "target", "_blank")
            .set_tag_attribute_value("img", "loading", "lazy")
            .strip_comments(true);
        builder
    })
}

/// Collects whitespace-normalized plain text for excerpts, preferring body
/// paragraphs over headings while capping buffered memory cleanly.
#[derive(Default)]
struct ExcerptCollector {
    body: String,
    all: String,
}

/// Stop buffering after enough characters to find a clean word boundary.
const EXCERPT_BUFFER_CAP_CHARS: usize = EXCERPT_MAX_CHARS * 2;

impl ExcerptCollector {
    fn push_text(&mut self, text: &str, is_body: bool) {
        if is_body {
            push_collapsed(&mut self.body, text);
        }
        push_collapsed(&mut self.all, text);
    }

    fn push_separator(&mut self, is_body: bool) {
        if is_body && !self.body.is_empty() && !self.body.ends_with(' ') {
            self.body.push(' ');
        }
        if !self.all.is_empty() && !self.all.ends_with(' ') {
            self.all.push(' ');
        }
    }

    fn finish(self, fallback_title: Option<&str>) -> String {
        let candidate = if !self.body.trim().is_empty() {
            self.body
        } else if !self.all.trim().is_empty() {
            self.all
        } else {
            let mut fallback = String::new();
            if let Some(title) = fallback_title {
                push_collapsed(&mut fallback, title);
            }
            fallback
        };
        truncate_excerpt(candidate.trim())
    }
}

fn push_collapsed(buf: &mut String, input: &str) {
    if buf.chars().count() >= EXCERPT_BUFFER_CAP_CHARS {
        return;
    }
    let mut prev_space = buf.ends_with(' ');
    for ch in input.chars() {
        if ch.is_whitespace() {
            if !prev_space && !buf.is_empty() {
                buf.push(' ');
                prev_space = true;
            }
        } else {
            buf.push(ch);
            prev_space = false;
            if buf.chars().count() >= EXCERPT_BUFFER_CAP_CHARS {
                break;
            }
        }
    }
}

/// Truncates plain text to at most `EXCERPT_MAX_CHARS` Unicode scalar values
/// (including the trailing `…`), preferring a word boundary.
fn truncate_excerpt(text: &str) -> String {
    let char_count = text.chars().count();
    if char_count <= EXCERPT_MAX_CHARS {
        return text.to_owned();
    }
    // Reserve 1 char for the ellipsis.
    let limit = EXCERPT_MAX_CHARS - 1;
    let byte_cutoff = text
        .char_indices()
        .nth(limit)
        .map(|(idx, _)| idx)
        .unwrap_or(text.len());
    let slice = &text[..byte_cutoff];
    let trimmed = match slice.rfind(' ') {
        Some(space_idx) if space_idx >= byte_cutoff / 2 => slice[..space_idx].trim_end(),
        _ => slice.trim_end(),
    };
    format!("{trimmed}…")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::service::MediaPublicVariantMeta;
    use uuid::Uuid;

    fn sample_media() -> Vec<MediaPublicMeta> {
        vec![MediaPublicMeta {
            id: Uuid::now_v7(),
            source_url: "https://media.example/statesu/blogs/bb/media/source.webp".to_owned(),
            source_width: Some(1600),
            source_height: Some(900),
            mime: "image/webp".to_owned(),
            zoom_url: "https://media.example/statesu/blogs/bb/media/w1280.webp".to_owned(),
            variants: vec![
                MediaPublicVariantMeta {
                    label: "w640".to_owned(),
                    url: "https://media.example/statesu/blogs/bb/media/w640.webp".to_owned(),
                    width: Some(640),
                    height: Some(360),
                },
                MediaPublicVariantMeta {
                    label: "w1280".to_owned(),
                    url: "https://media.example/statesu/blogs/bb/media/w1280.webp".to_owned(),
                    width: Some(1280),
                    height: Some(720),
                },
            ],
        }]
    }

    #[test]
    fn renders_gfm_tables_strikethrough_and_safe_links() {
        let md = "# Title\n\nHello ~~old~~ **new** [site](https://example.com/a?b=1).\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
        let rendered = render_markdown(md, &[], None);
        assert!(rendered.html.contains("<h1>Title</h1>"));
        assert!(rendered.html.contains("<del>old</del>"));
        assert!(rendered.html.contains("<strong>new</strong>"));
        assert!(rendered.html.contains("<table>"));
        assert!(rendered.html.contains("href=\"https://example.com/a?b=1\""));
        assert!(rendered.html.contains("target=\"_blank\""));
        assert!(rendered.html.contains("rel=\"noopener noreferrer\""));
        assert_eq!(rendered.excerpt, "Hello old new site. A B 1 2");
        assert_eq!(rendered.cover_image, None);
    }

    #[test]
    fn width_pin_and_trusted_media_srcset() {
        let media = sample_media();
        let md = "![retina](https://media.example/statesu/blogs/bb/media/source.webp){width=640}";
        let rendered = render_markdown(md, &media, None);
        assert!(rendered.html.contains("width=\"640\""));
        assert!(
            rendered
                .html
                .contains("sizes=\"(max-width: 640px) 100vw, min(640px, 100vw)\"")
        );
        assert!(rendered.html.contains("w640.webp 640w"));
        assert!(rendered.html.contains("w1280.webp 1280w"));
        assert!(rendered.html.contains("loading=\"lazy\""));
        assert!(!rendered.html.contains("{width=640}"));
        assert_eq!(
            rendered.cover_image.as_deref(),
            Some("https://media.example/statesu/blogs/bb/media/source.webp")
        );
    }

    #[test]
    fn width_pin_edge_cases_match_js_renderer() {
        let media = sample_media();
        // {width=0} is consumed and falls back to metadata source_width.
        let zero = render_markdown(
            "![alt](https://media.example/statesu/blogs/bb/media/source.webp){width=0} end",
            &media,
            None,
        );
        assert!(zero.html.contains("width=\"1600\""));
        assert!(!zero.html.contains("{width=0}"));
        assert!(zero.html.contains("end"));

        // 5 digits stays literal text; width inside code stays untouched.
        let five = render_markdown(
            "![alt](https://example.com/pic.png){width=99999} and `![x](https://example.com/a.png){width=640}`",
            &[],
            None,
        );
        assert!(five.html.contains("{width=99999}"));
        assert!(
            five.html
                .contains("<code>![x](https://example.com/a.png){width=640}</code>")
        );
    }

    #[test]
    fn strips_raw_html_and_unsafe_protocols_preserving_text() {
        let md = "<script>alert(1)</script>\n\nhello <img src=x onerror=alert(1)> [click](javascript:alert(1)) ![pic](data:image/svg+xml,hi)";
        let rendered = render_markdown(md, &[], Some("Fallback"));
        assert!(!rendered.html.contains("<script"));
        assert!(!rendered.html.contains("onerror"));
        assert!(!rendered.html.contains("javascript:"));
        assert!(!rendered.html.contains("<a"));
        assert!(!rendered.html.contains("<img"));
        assert!(rendered.html.contains("hello"));
        assert!(rendered.html.contains("click"));
        assert!(rendered.html.contains("pic"));
        assert_eq!(rendered.cover_image, None);
    }

    #[test]
    fn near_limit_punctuation_heavy_markdown_renders_linearly_and_summary_matches() {
        // ~240 KiB of punctuation-heavy text that splits into many adjacent
        // pulldown-cmark Text events; quadratic copying would stall noticeably.
        let unit = "a-b_c*d!e?f(g)[h]{i} ";
        let mut md = String::with_capacity(245 * 1024);
        md.push_str("Intro ![Hero](https://example.com/hero.webp){width=640} ");
        while md.len() < 240 * 1024 {
            md.push_str(unit);
        }
        let start = std::time::Instant::now();
        let rendered = render_markdown(&md, &[], Some("Fallback"));
        let summary = extract_summary(&md, Some("Fallback"));
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "render took unexpectedly long: {:?}",
            start.elapsed()
        );
        assert_eq!(summary.excerpt, rendered.excerpt);
        assert_eq!(summary.cover_image, rendered.cover_image);
        assert_eq!(
            summary.cover_image.as_deref(),
            Some("https://example.com/hero.webp")
        );
        assert!(rendered.html.contains("width=\"640\""));
    }

    #[test]
    fn extract_summary_and_render_markdown_agree_on_nested_images_and_covers() {
        let cases = [
            (
                "nested image inside relative outer image yields no cover",
                "![![inner](https://example.com/i)](relative)\n\nBody text.",
                None,
            ),
            (
                "nested image inside safe outer image keeps outer cover",
                "![![inner](https://example.com/i)](https://example.com/outer.webp)\n\nBody text.",
                Some("https://example.com/outer.webp"),
            ),
            (
                "image inside link still counts as cover",
                "[![photo](https://example.com/linked.webp)](https://example.com/)\n\nBody text.",
                Some("https://example.com/linked.webp"),
            ),
            (
                "inline script tag inside image alt never suppresses following paragraph",
                "![<script>x](https://example.com/pic.webp) After image.",
                Some("https://example.com/pic.webp"),
            ),
        ];

        for (label, md, expected_cover) in cases {
            let rendered = render_markdown(md, &[], Some("Fallback"));
            let summary = extract_summary(md, Some("Fallback"));
            assert_eq!(rendered.cover_image.as_deref(), expected_cover, "{label}");
            assert_eq!(summary.cover_image, rendered.cover_image, "{label}");
            assert_eq!(summary.excerpt, rendered.excerpt, "{label}");
        }
    }

    #[test]
    fn shared_markdown_parity_fixture() {
        #[derive(serde::Deserialize)]
        struct Fixture {
            media: Vec<FixtureMedia>,
            cases: Vec<FixtureCase>,
        }
        #[derive(serde::Deserialize)]
        struct FixtureMedia {
            id: Uuid,
            source_url: String,
            source_width: Option<u32>,
            source_height: Option<u32>,
            mime: String,
            zoom_url: String,
            variants: Vec<FixtureVariant>,
        }
        #[derive(serde::Deserialize)]
        struct FixtureVariant {
            label: String,
            url: String,
            width: Option<u32>,
            height: Option<u32>,
        }
        #[derive(serde::Deserialize)]
        struct FixtureCase {
            name: String,
            markdown: String,
            must_contain: Vec<String>,
            must_not_contain: Vec<String>,
        }

        let raw = include_str!("../../tests/fixtures/markdown_parity.json");
        let fixture: Fixture = serde_json::from_str(raw).expect("parse parity fixture");
        let media: Vec<MediaPublicMeta> = fixture
            .media
            .into_iter()
            .map(|m| MediaPublicMeta {
                id: m.id,
                source_url: m.source_url,
                source_width: m.source_width,
                source_height: m.source_height,
                mime: m.mime,
                zoom_url: m.zoom_url,
                variants: m
                    .variants
                    .into_iter()
                    .map(|v| MediaPublicVariantMeta {
                        label: v.label,
                        url: v.url,
                        width: v.width,
                        height: v.height,
                    })
                    .collect(),
            })
            .collect();

        for case in fixture.cases {
            let rendered = render_markdown(&case.markdown, &media, None);
            for needle in &case.must_contain {
                assert!(
                    rendered.html.contains(needle),
                    "case `{}` missing {:?}\nactual html:\n{}",
                    case.name,
                    needle,
                    rendered.html
                );
            }
            for forbidden in &case.must_not_contain {
                assert!(
                    !rendered.html.contains(forbidden),
                    "case `{}` unexpectedly contained {:?}\nactual html:\n{}",
                    case.name,
                    forbidden,
                    rendered.html
                );
            }
        }
    }

    #[test]
    fn excerpt_truncates_cleanly_at_word_boundary_and_falls_back() {
        let long = format!("{} endword", "word ".repeat(50));
        let rendered = render_markdown(&long, &[], None);
        assert!(rendered.excerpt.chars().count() <= EXCERPT_MAX_CHARS);
        assert!(rendered.excerpt.ends_with('…'));

        let code_only = render_markdown("```rs\nfn main() {}\n```", &[], Some("My Post Title"));
        assert_eq!(code_only.excerpt, "My Post Title");
    }

    #[test]
    fn safe_http_url_rejects_credentials_and_bad_schemes() {
        assert_eq!(
            safe_http_url("HTTPS://Example.com/a?b=1#c").as_deref(),
            Some("https://Example.com/a?b=1#c")
        );
        for bad in [
            "",
            "javascript:alert(1)",
            "data:text/html,hi",
            "mailto:a@b.com",
            "ftp://example.com/a",
            "https://user:pass@example.com/a",
            "https://",
            "/relative/path",
        ] {
            assert_eq!(safe_http_url(bad), None, "should reject {bad:?}");
        }
    }
}

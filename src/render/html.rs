//! Pure SSR HTML document, `sitemap.xml`, route-resolution, and CSP builders.
//!
//! Every public URL is derived strictly from the blog's saved
//! `PageSettings.site_origin` — incoming `Host` and `X-Forwarded-Host` headers
//! are never read or trusted.

use std::fmt::Write as _;

use time::OffsetDateTime;

use crate::blog::appearance::EmbedAppearance;
use crate::blog::pages::PageSettings;
use crate::ids::valid_slug;
use crate::render::css::page_stylesheet;

/// Shared rendering inputs for one blog's SSR HTML pages.
pub struct PageContext<'a> {
    pub blog_name: &'a str,
    pub settings: &'a PageSettings,
    pub appearance: Option<&'a EmbedAppearance>,
}

/// Summary row for rendering one item on the blog index page.
pub struct IndexPostEntry {
    pub slug: String,
    pub title: String,
    pub excerpt: String,
    pub published_at: i64,
}

/// Inputs for rendering a single published post article page.
pub struct RenderedPostPage<'a> {
    pub slug: &'a str,
    pub title: &'a str,
    pub content_html: &'a str,
    pub excerpt: &'a str,
    pub cover_image: Option<&'a str>,
    pub published_at: i64,
    pub updated_at: i64,
}

/// Lean row for building `sitemap.xml` without reading Markdown bodies.
pub struct SitemapEntry {
    pub slug: String,
    pub published_at: i64,
    pub updated_at: i64,
}

/// Resolved target for `/public/blogs/{blog_slug}/pages[/{*path}]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageRoute {
    Index,
    Post(String),
    Sitemap,
    NotFound,
}

/// Error returned when the incoming page path is malformed (maps to HTTP 400).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPagePath;

/// Resolves the sub-path after `/public/blogs/{blog_slug}/pages` against the
/// blog's saved `PageSettings`.
pub fn resolve_page_route(
    raw_subpath: Option<&str>,
    settings: &PageSettings,
) -> Result<PageRoute, InvalidPagePath> {
    let normalized = normalize_incoming_path(raw_subpath)?;
    if normalized == settings.sitemap_path() {
        return Ok(PageRoute::Sitemap);
    }
    if normalized == settings.effective_index_path() {
        return Ok(PageRoute::Index);
    }
    let candidate_slug = if settings.base_path == "/" {
        normalized.strip_prefix('/')
    } else {
        normalized
            .strip_prefix(&settings.base_path)
            .and_then(|rest| rest.strip_prefix('/'))
    };
    if let Some(slug) = candidate_slug
        && !slug.contains('/')
        && valid_slug(slug)
        && !settings.is_excluded_slug(slug)
    {
        return Ok(PageRoute::Post(slug.to_owned()));
    }
    Ok(PageRoute::NotFound)
}

/// Normalizes an incoming subpath, rejecting traversal, double slashes,
/// backslashes, and control characters.
fn normalize_incoming_path(raw_subpath: Option<&str>) -> Result<String, InvalidPagePath> {
    let Some(raw) = raw_subpath else {
        return Ok("/".to_owned());
    };
    if raw.bytes().any(|b| b <= 0x1F || b == 0x7F || b == b'\\')
        || raw.contains("//")
        || raw.starts_with('/')
    {
        return Err(InvalidPagePath);
    }
    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok("/".to_owned());
    }
    if trimmed
        .split('/')
        .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Err(InvalidPagePath);
    }
    Ok(format!("/{trimmed}"))
}

/// Builds the locked-down, script-free `Content-Security-Policy` header for
/// SSR HTML pages.
pub fn page_csp(settings: &PageSettings) -> String {
    let mut style_src = String::from("style-src 'unsafe-inline'");
    if let Some(origin) = settings.stylesheet_csp_origin() {
        let _ = write!(style_src, " {origin}");
    }
    let img_src = if settings.site_origin.starts_with("http://") {
        "img-src https: http://localhost:* http://127.0.0.1:*"
    } else {
        "img-src https:"
    };
    format!(
        "default-src 'none'; {style_src}; {img_src}; font-src 'self' https:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    )
}

/// Renders the blog index HTML page.
pub fn render_blog_index(ctx: &PageContext<'_>, posts: &[IndexPostEntry]) -> String {
    let site_title = ctx.settings.effective_title(ctx.blog_name);
    let description = ctx.settings.description.as_deref().unwrap_or(site_title);
    let canonical = ctx
        .settings
        .canonical_url(ctx.settings.effective_index_path());

    let mut head_extra = String::new();
    push_meta(&mut head_extra, "name", "description", description);
    push_canonical(&mut head_extra, &canonical);
    push_meta(&mut head_extra, "property", "og:type", "website");
    push_meta(&mut head_extra, "property", "og:title", site_title);
    push_meta(&mut head_extra, "property", "og:description", description);
    push_meta(&mut head_extra, "property", "og:url", &canonical);
    push_meta(&mut head_extra, "name", "twitter:card", "summary");
    push_meta(&mut head_extra, "name", "twitter:title", site_title);
    push_meta(&mut head_extra, "name", "twitter:description", description);

    let mut body = String::new();
    body.push_str("<main class=\"statesu-page\">");
    if posts.is_empty() {
        body.push_str("<p class=\"statesu-meta\">No published posts yet.</p>");
    } else {
        body.push_str("<ul class=\"statesu-post-list\">");
        for post in posts {
            let href = ctx.settings.post_path(&post.slug);
            let iso_date = format_iso_date(post.published_at);
            body.push_str("<li class=\"statesu-post-item\">");
            body.push_str("<h2><a href=\"");
            push_escaped(&mut body, &href);
            body.push_str("\">");
            push_escaped(&mut body, &post.title);
            body.push_str("</a></h2>");
            body.push_str("<time class=\"statesu-meta\" datetime=\"");
            push_escaped(&mut body, &iso_date);
            body.push_str("\">");
            push_escaped(&mut body, &iso_date);
            body.push_str("</time>");
            if !post.excerpt.is_empty() {
                body.push_str("<p class=\"statesu-excerpt\">");
                push_escaped(&mut body, &post.excerpt);
                body.push_str("</p>");
            }
            body.push_str("</li>");
        }
        body.push_str("</ul>");
    }
    body.push_str("</main>");

    render_document(ctx, site_title, &head_extra, &body)
}

/// Renders one published post article HTML page with OpenGraph, Twitter Card,
/// canonical URL, and `BlogPosting` JSON-LD metadata.
pub fn render_post_page(ctx: &PageContext<'_>, post: &RenderedPostPage<'_>) -> String {
    let site_title = ctx.settings.effective_title(ctx.blog_name);
    let page_title = format!("{} — {site_title}", post.title);
    let post_path = ctx.settings.post_path(post.slug);
    let canonical = ctx.settings.canonical_url(&post_path);
    let published_iso = format_iso_datetime(post.published_at);
    let modified_iso = format_iso_datetime(post.updated_at.max(post.published_at));
    let published_date = format_iso_date(post.published_at);

    let mut head_extra = String::new();
    push_meta(&mut head_extra, "name", "description", post.excerpt);
    push_canonical(&mut head_extra, &canonical);
    push_meta(&mut head_extra, "property", "og:type", "article");
    push_meta(&mut head_extra, "property", "og:title", post.title);
    push_meta(&mut head_extra, "property", "og:description", post.excerpt);
    push_meta(&mut head_extra, "property", "og:url", &canonical);
    push_meta(
        &mut head_extra,
        "property",
        "article:published_time",
        &published_iso,
    );
    push_meta(
        &mut head_extra,
        "property",
        "article:modified_time",
        &modified_iso,
    );
    if let Some(image) = post.cover_image {
        push_meta(&mut head_extra, "property", "og:image", image);
        push_meta(
            &mut head_extra,
            "name",
            "twitter:card",
            "summary_large_image",
        );
        push_meta(&mut head_extra, "name", "twitter:image", image);
    } else {
        push_meta(&mut head_extra, "name", "twitter:card", "summary");
    }
    push_meta(&mut head_extra, "name", "twitter:title", post.title);
    push_meta(&mut head_extra, "name", "twitter:description", post.excerpt);

    let json_ld = build_blog_posting_json_ld(
        ctx.settings,
        post,
        &canonical,
        &published_iso,
        &modified_iso,
    );
    head_extra.push_str("<script type=\"application/ld+json\">");
    head_extra.push_str(&escape_json_ld(&json_ld));
    head_extra.push_str("</script>\n");

    let mut body = String::with_capacity(post.content_html.len() + 512);
    body.push_str("<main class=\"statesu-page\"><article class=\"statesu-article\">");
    body.push_str("<h1 class=\"statesu-title\">");
    push_escaped(&mut body, post.title);
    body.push_str("</h1>");
    body.push_str("<time class=\"statesu-meta\" datetime=\"");
    push_escaped(&mut body, &published_iso);
    body.push_str("\">");
    push_escaped(&mut body, &published_date);
    body.push_str("</time>");
    body.push_str("<div class=\"statesu-body\">");
    body.push_str(post.content_html);
    body.push_str("</div>");
    body.push_str("<footer class=\"statesu-footer\"><a href=\"");
    push_escaped(&mut body, ctx.settings.effective_index_path());
    body.push_str("\">&larr; ");
    push_escaped(&mut body, site_title);
    body.push_str("</a></footer></article></main>");

    render_document(ctx, &page_title, &head_extra, &body)
}

/// Renders a clean `404 Not Found` HTML page (marked `noindex`).
pub fn render_not_found_page(ctx: &PageContext<'_>) -> String {
    let site_title = ctx.settings.effective_title(ctx.blog_name);
    let page_title = format!("Not Found — {site_title}");
    let mut head_extra = String::new();
    push_meta(&mut head_extra, "name", "robots", "noindex");

    let mut body = String::new();
    body.push_str("<main class=\"statesu-page\">");
    body.push_str("<h1 class=\"statesu-title\">Not Found</h1>");
    body.push_str("<p class=\"statesu-meta\">This page could not be found.</p>");
    body.push_str("<p><a href=\"");
    push_escaped(&mut body, ctx.settings.effective_index_path());
    body.push_str("\">&larr; ");
    push_escaped(&mut body, site_title);
    body.push_str("</a></p></main>");

    render_document(ctx, &page_title, &head_extra, &body)
}

/// Renders `sitemap.xml` listing the blog index and every non-excluded
/// published post under `settings.site_origin`.
pub fn render_sitemap(settings: &PageSettings, entries: &[SitemapEntry]) -> String {
    let visible: Vec<&SitemapEntry> = entries
        .iter()
        .filter(|entry| !settings.is_excluded_slug(&entry.slug))
        .collect();
    let mut xml = String::with_capacity(256 + visible.len() * 140);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");

    let index_loc = settings.canonical_url(settings.effective_index_path());
    xml.push_str("  <url><loc>");
    push_escaped(&mut xml, &index_loc);
    xml.push_str("</loc>");
    if let Some(latest) = visible
        .iter()
        .map(|e| e.updated_at.max(e.published_at))
        .max()
    {
        xml.push_str("<lastmod>");
        xml.push_str(&format_iso_date(latest));
        xml.push_str("</lastmod>");
    }
    xml.push_str("</url>\n");

    for entry in visible {
        let loc = settings.canonical_url(&settings.post_path(&entry.slug));
        let lastmod = format_iso_date(entry.updated_at.max(entry.published_at));
        xml.push_str("  <url><loc>");
        push_escaped(&mut xml, &loc);
        xml.push_str("</loc><lastmod>");
        xml.push_str(&lastmod);
        xml.push_str("</lastmod></url>\n");
    }
    xml.push_str("</urlset>\n");
    xml
}

fn render_document(
    ctx: &PageContext<'_>,
    page_title: &str,
    head_extra: &str,
    main_html: &str,
) -> String {
    let site_title = ctx.settings.effective_title(ctx.blog_name);
    let css = page_stylesheet(ctx.appearance);
    let mut out = String::with_capacity(css.len() + head_extra.len() + main_html.len() + 512);
    out.push_str("<!doctype html>\n<html lang=\"");
    push_escaped(&mut out, &ctx.settings.lang);
    out.push_str("\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str("<title>");
    push_escaped(&mut out, page_title);
    out.push_str("</title>\n");
    out.push_str(head_extra);
    out.push_str("<style>\n");
    out.push_str(&css);
    out.push_str("</style>\n");
    if let Some(stylesheet_href) = ctx.settings.resolved_stylesheet_url() {
        out.push_str("<link rel=\"stylesheet\" href=\"");
        push_escaped(&mut out, &stylesheet_href);
        out.push_str("\">\n");
    }
    out.push_str("</head>\n<body>\n<div class=\"statesu-shell\">\n");
    out.push_str("<header class=\"statesu-header\"><a class=\"statesu-site-title\" href=\"");
    push_escaped(&mut out, ctx.settings.effective_index_path());
    out.push_str("\">");
    push_escaped(&mut out, site_title);
    out.push_str("</a>");
    if !ctx.settings.nav_links.is_empty() {
        out.push_str("<nav class=\"statesu-nav\" aria-label=\"Site\">");
        for link in &ctx.settings.nav_links {
            out.push_str("<a href=\"");
            push_escaped(&mut out, &link.href);
            out.push_str("\">");
            push_escaped(&mut out, &link.label);
            out.push_str("</a>");
        }
        out.push_str("</nav>");
    }
    out.push_str("</header>\n");
    out.push_str(main_html);
    out.push_str("\n</div>\n</body>\n</html>\n");
    out
}

fn build_blog_posting_json_ld(
    settings: &PageSettings,
    post: &RenderedPostPage<'_>,
    canonical: &str,
    published_iso: &str,
    modified_iso: &str,
) -> String {
    let mut doc = serde_json::json!({
        "@context": "https://schema.org",
        "@type": "BlogPosting",
        "headline": post.title,
        "description": post.excerpt,
        "datePublished": published_iso,
        "dateModified": modified_iso,
        "url": canonical,
        "mainEntityOfPage": {
            "@type": "WebPage",
            "@id": canonical
        }
    });
    if let Some(obj) = doc.as_object_mut() {
        if let Some(image) = post.cover_image {
            obj.insert("image".to_owned(), serde_json::json!(image));
        }
        if let Some(author_name) = &settings.author_name {
            let mut author = serde_json::json!({
                "@type": "Person",
                "name": author_name
            });
            if let Some(author_url) = settings.resolved_author_url()
                && let Some(author_obj) = author.as_object_mut()
            {
                author_obj.insert("url".to_owned(), serde_json::json!(author_url));
            }
            obj.insert("author".to_owned(), author);
        }
    }
    serde_json::to_string(&doc).unwrap_or_else(|_| "{}".to_owned())
}

/// Prevents `</script>` breakouts inside JSON-LD blocks.
fn escape_json_ld(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for ch in json.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            other => out.push(other),
        }
    }
    out
}

fn push_meta(out: &mut String, attr: &str, key: &str, content: &str) {
    out.push_str("<meta ");
    out.push_str(attr);
    out.push_str("=\"");
    out.push_str(key);
    out.push_str("\" content=\"");
    push_escaped(out, content);
    out.push_str("\">\n");
}

fn push_canonical(out: &mut String, href: &str) {
    out.push_str("<link rel=\"canonical\" href=\"");
    push_escaped(out, href);
    out.push_str("\">\n");
}

fn push_escaped(out: &mut String, input: &str) {
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
}

pub fn format_iso_date(unix_secs: i64) -> String {
    let dt = OffsetDateTime::from_unix_timestamp(unix_secs).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    format!(
        "{:04}-{:02}-{:02}",
        dt.year(),
        u8::from(dt.month()),
        dt.day()
    )
}

pub fn format_iso_datetime(unix_secs: i64) -> String {
    let dt = OffsetDateTime::from_unix_timestamp(unix_secs).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        dt.year(),
        u8::from(dt.month()),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_settings(value: serde_json::Value) -> PageSettings {
        let mut ps: PageSettings = serde_json::from_value(value).unwrap();
        ps.validate().unwrap();
        ps
    }

    #[test]
    fn resolves_default_blog_base_path_routes() {
        let settings = sample_settings(json!({
            "version": 1,
            "site_origin": "https://example.com",
            "base_path": "/blog",
            "excluded_slugs": ["reserved"]
        }));
        assert_eq!(
            resolve_page_route(Some("blog"), &settings),
            Ok(PageRoute::Index)
        );
        assert_eq!(
            resolve_page_route(Some("blog/"), &settings),
            Ok(PageRoute::Index)
        );
        assert_eq!(
            resolve_page_route(Some("blog/hello-world"), &settings),
            Ok(PageRoute::Post("hello-world".to_owned()))
        );
        assert_eq!(
            resolve_page_route(Some("blog/sitemap.xml"), &settings),
            Ok(PageRoute::Sitemap)
        );
        assert_eq!(
            resolve_page_route(Some("blog/reserved"), &settings),
            Ok(PageRoute::NotFound)
        );
        assert_eq!(resolve_page_route(None, &settings), Ok(PageRoute::NotFound));
        assert!(resolve_page_route(Some("blog/../etc"), &settings).is_err());
        assert!(resolve_page_route(Some("blog//post"), &settings).is_err());
    }

    #[test]
    fn resolves_root_posts_with_separate_blog_index() {
        let settings = sample_settings(json!({
            "version": 1,
            "site_origin": "https://burakselcuk.me",
            "base_path": "/",
            "index_path": "/blog",
            "excluded_slugs": ["about", "notes"]
        }));
        assert_eq!(
            resolve_page_route(Some("blog"), &settings),
            Ok(PageRoute::Index)
        );
        assert_eq!(
            resolve_page_route(Some("blog/sitemap.xml"), &settings),
            Ok(PageRoute::Sitemap)
        );
        assert_eq!(
            resolve_page_route(Some("statesu"), &settings),
            Ok(PageRoute::Post("statesu".to_owned()))
        );
        assert_eq!(
            resolve_page_route(Some("about"), &settings),
            Ok(PageRoute::NotFound)
        );
        assert_eq!(resolve_page_route(None, &settings), Ok(PageRoute::NotFound));
    }

    #[test]
    fn post_page_escapes_json_ld_and_enforces_script_free_csp() {
        let settings = sample_settings(json!({
            "version": 1,
            "site_origin": "https://site.example",
            "stylesheet_url": "/assets/custom.css",
            "author_name": "Ada </script><script>alert(1)</script>"
        }));
        let csp = page_csp(&settings);
        assert!(csp.contains("default-src 'none'"));
        assert!(csp.contains("style-src 'unsafe-inline' https://site.example"));
        assert!(!csp.contains("script-src"));

        let ctx = PageContext {
            blog_name: "Blog",
            settings: &settings,
            appearance: None,
        };
        let html = render_post_page(
            &ctx,
            &RenderedPostPage {
                slug: "xss",
                title: "Post </script><script>alert(1)</script>",
                content_html: "<p>Safe</p>",
                excerpt: "Safe",
                cover_image: Some("https://media.example/hero.webp"),
                published_at: 1_700_000_000,
                updated_at: 1_700_000_100,
            },
        );
        assert!(html.contains("<link rel=\"canonical\" href=\"https://site.example/blog/xss\">"));
        assert!(
            html.contains(
                "<link rel=\"stylesheet\" href=\"https://site.example/assets/custom.css\">"
            )
        );
        assert!(!html.contains("<script>alert(1)"));
        assert!(html.contains("\\u003c/script\\u003e"));
    }

    #[test]
    fn sitemap_lastmod_ignores_excluded_posts() {
        let settings = sample_settings(json!({
            "version": 1,
            "site_origin": "https://example.com",
            "base_path": "/blog",
            "excluded_slugs": ["hidden"]
        }));
        let xml = render_sitemap(
            &settings,
            &[
                SitemapEntry {
                    slug: "visible".to_owned(),
                    published_at: 1_700_000_000, // 2023-11-14
                    updated_at: 1_700_000_000,
                },
                SitemapEntry {
                    slug: "hidden".to_owned(),
                    published_at: 1_800_000_000, // 2027-01-15
                    updated_at: 1_800_000_000,
                },
            ],
        );
        assert!(xml.contains("<loc>https://example.com/blog</loc><lastmod>2023-11-14</lastmod>"));
        assert!(!xml.contains("2027-01-15"));
    }
}

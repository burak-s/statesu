use axum::Json;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::blog::appearance as appearance_json;
use crate::blog::pages as pages_json;
use crate::blog::service::public_blog_response;
use crate::error::Error;
use crate::http::AppState;
use crate::http::cache::{EtagHasher, apply_cache_headers, if_none_match_matches, not_modified};
use crate::http::post::parse_pagination_query;
use crate::media::MediaPublicMeta;
use crate::post::service::{ListResponse, PublicPostRecord, PublicPostResponse};
use crate::render::html::{
    IndexPostEntry, PageContext, PageRoute, RenderedPostPage, page_csp, render_blog_index,
    render_not_found_page, render_post_page, render_sitemap, resolve_page_route,
};
use crate::render::{extract_excerpt, extract_summary, render_markdown};

/// Bounded post caps for SSR index and sitemap generation (prevents unbounded
/// memory growth on large blogs).
const SSR_MAX_INDEX_POSTS: u32 = 200;
const SSR_MAX_SITEMAP_POSTS: u32 = 2000;
const REFERRER_POLICY_VALUE: &str = "strict-origin-when-cross-origin";
const FALLBACK_404_CSP: &str =
    "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Public delivery endpoints: unauthenticated reads of one blog's published
/// posts. Privacy comes from publication state, not transport; CORS is
/// handled by the guard middleware per blog.
pub async fn blog(
    State(state): State<AppState>,
    Path(blog_slug): Path<String>,
    headers: HeaderMap,
) -> Result<Response, Error> {
    let row = state.blogs.public_blog_row(&blog_slug).await?;
    let mut hasher = EtagHasher::new("public-blog");
    hasher.update_str(&row.slug);
    hasher.update_str(&row.name);
    hasher.update_opt_str(row.domain.as_deref());
    hasher.update_opt_str(row.embed_appearance.as_deref());
    hasher.update_i64(row.updated_at);
    let etag = hasher.finish();
    if if_none_match_matches(&headers, &etag) {
        return Ok(not_modified(&etag));
    }
    let mut response = Json(public_blog_response(row)).into_response();
    apply_cache_headers(&mut response, &etag);
    Ok(response)
}

pub async fn posts(
    State(state): State<AppState>,
    Path(blog_slug): Path<String>,
    RawQuery(raw_query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, Error> {
    let pagination = parse_pagination_query(raw_query.as_deref());
    let include_html = wants_include_html(raw_query.as_deref());
    let (listing, blog_id) = state
        .posts
        .public_page(
            &blog_slug,
            pagination.page.as_deref(),
            pagination.size.as_deref(),
        )
        .await?;
    // One metadata pass over every item's Markdown; containment filtering
    // stays cheap because the media id scan caps candidates per request.
    let contents: Vec<&str> = listing
        .items
        .iter()
        .map(|record| record.post.content_markdown.as_str())
        .collect();
    let metadata = state.media.public_metadata(&blog_id, &contents).await?;

    let mut hasher = EtagHasher::new("public-posts");
    hasher.update_str(&blog_slug);
    hasher.update_u64(u64::from(listing.page));
    hasher.update_u64(u64::from(listing.size));
    hasher.update_i64(listing.total);
    hasher.update_bool(include_html);
    for record in &listing.items {
        hash_post_record(&mut hasher, record);
    }
    hash_media_metadata(&mut hasher, &metadata);
    let etag = hasher.finish();
    if if_none_match_matches(&headers, &etag) {
        return Ok(not_modified(&etag));
    }

    let items = listing
        .items
        .into_iter()
        .map(|record| build_post_envelope(record.post, &metadata, include_html))
        .collect();
    let mut response = Json(ListResponse {
        items,
        page: listing.page,
        size: listing.size,
        total: listing.total,
    })
    .into_response();
    apply_cache_headers(&mut response, &etag);
    Ok(response)
}

pub async fn post(
    State(state): State<AppState>,
    Path((blog_slug, post_slug)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, Error> {
    let (record, blog_id) = state.posts.public_post(&blog_slug, &post_slug).await?;
    let media = state
        .media
        .public_metadata(&blog_id, &[record.post.content_markdown.as_str()])
        .await?;

    let mut hasher = EtagHasher::new("public-post");
    hasher.update_str(&blog_slug);
    hash_post_record(&mut hasher, &record);
    hash_media_metadata(&mut hasher, &media);
    let etag = hasher.finish();
    if if_none_match_matches(&headers, &etag) {
        return Ok(not_modified(&etag));
    }

    let envelope = build_post_envelope(record.post, &media, true);
    let mut response = Json(envelope).into_response();
    apply_cache_headers(&mut response, &etag);
    Ok(response)
}

/// Proxy-ready SSR HTML endpoint root (`/public/blogs/{blog_slug}/pages`).
pub async fn pages_root(
    State(state): State<AppState>,
    Path(blog_slug): Path<String>,
    headers: HeaderMap,
) -> Result<Response, Error> {
    serve_ssr_page(&state, &blog_slug, None, &headers).await
}

/// Proxy-ready SSR HTML & sitemap endpoint (`/public/blogs/{blog_slug}/pages/{*path}`).
pub async fn pages_path(
    State(state): State<AppState>,
    Path((blog_slug, subpath)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, Error> {
    serve_ssr_page(&state, &blog_slug, Some(subpath.as_str()), &headers).await
}

async fn serve_ssr_page(
    state: &AppState,
    blog_slug: &str,
    subpath: Option<&str>,
    headers: &HeaderMap,
) -> Result<Response, Error> {
    let blog = match state.blogs.public_blog_row(blog_slug).await {
        Ok(row) => row,
        Err(Error::BlogNotFound) => return Ok(plain_not_found_html()),
        Err(err) => return Err(err),
    };
    let Some(raw_settings) = blog.page_settings.as_deref() else {
        return Ok(plain_not_found_html());
    };
    let Some(settings) = pages_json::parse_saved(raw_settings) else {
        return Ok(plain_not_found_html());
    };
    let appearance = blog
        .embed_appearance
        .as_deref()
        .and_then(appearance_json::parse_saved);

    let route = resolve_page_route(subpath, &settings).map_err(|_| Error::InvalidInput)?;
    let ctx = PageContext {
        blog_name: &blog.name,
        settings: &settings,
        appearance: appearance.as_ref(),
    };
    let csp = page_csp(&settings);

    match route {
        PageRoute::NotFound => Ok(html_response(
            StatusCode::NOT_FOUND,
            render_not_found_page(&ctx),
            &csp,
        )),
        PageRoute::Sitemap => {
            let visible: Vec<_> = state
                .posts
                .public_sitemap_entries(&blog.id, SSR_MAX_SITEMAP_POSTS)
                .await?
                .into_iter()
                .filter(|entry| !settings.is_excluded_slug(&entry.slug))
                .collect();
            let mut hasher = EtagHasher::new("ssr-sitemap");
            hasher.update_str(&blog.slug);
            hasher.update_str(raw_settings);
            for entry in &visible {
                hasher.update_str(&entry.slug);
                hasher.update_i64(entry.published_at);
                hasher.update_i64(entry.updated_at);
            }
            let etag = hasher.finish();
            if if_none_match_matches(headers, &etag) {
                return Ok(not_modified(&etag));
            }
            let xml = render_sitemap(&settings, &visible);
            let mut response = (StatusCode::OK, xml).into_response();
            let resp_headers = response.headers_mut();
            resp_headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/xml; charset=utf-8"),
            );
            resp_headers.insert(
                header::REFERRER_POLICY,
                HeaderValue::from_static(REFERRER_POLICY_VALUE),
            );
            apply_cache_headers(&mut response, &etag);
            Ok(response)
        }
        PageRoute::Index => {
            let records = state
                .posts
                .public_index_posts(&blog.id, SSR_MAX_INDEX_POSTS)
                .await?;
            let visible: Vec<PublicPostRecord> = records
                .into_iter()
                .filter(|record| !settings.is_excluded_slug(&record.post.slug))
                .collect();

            let mut hasher = EtagHasher::new("ssr-index");
            hasher.update_str(&blog.slug);
            hasher.update_str(&blog.name);
            hasher.update_str(raw_settings);
            hasher.update_opt_str(blog.embed_appearance.as_deref());
            for record in &visible {
                hash_post_record(&mut hasher, record);
            }
            let etag = hasher.finish();
            if if_none_match_matches(headers, &etag) {
                return Ok(not_modified(&etag));
            }

            let entries: Vec<IndexPostEntry> = visible
                .into_iter()
                .map(|record| {
                    let excerpt =
                        extract_excerpt(&record.post.content_markdown, Some(&record.post.title));
                    IndexPostEntry {
                        slug: record.post.slug,
                        title: record.post.title,
                        excerpt,
                        published_at: record.post.published_at,
                    }
                })
                .collect();
            let html = render_blog_index(&ctx, &entries);
            let mut response = html_response(StatusCode::OK, html, &csp);
            apply_cache_headers(&mut response, &etag);
            Ok(response)
        }
        PageRoute::Post(post_slug) => {
            let record = match state.posts.public_post_for_blog(&blog.id, &post_slug).await {
                Ok(record) => record,
                Err(Error::PostNotFound) => {
                    return Ok(html_response(
                        StatusCode::NOT_FOUND,
                        render_not_found_page(&ctx),
                        &csp,
                    ));
                }
                Err(err) => return Err(err),
            };
            let media = state
                .media
                .public_metadata(&blog.id, &[record.post.content_markdown.as_str()])
                .await?;

            let mut hasher = EtagHasher::new("ssr-post");
            hasher.update_str(&blog.slug);
            hasher.update_str(&blog.name);
            hasher.update_str(raw_settings);
            hasher.update_opt_str(blog.embed_appearance.as_deref());
            hash_post_record(&mut hasher, &record);
            hash_media_metadata(&mut hasher, &media);
            let etag = hasher.finish();
            if if_none_match_matches(headers, &etag) {
                return Ok(not_modified(&etag));
            }

            let rendered = render_markdown(
                &record.post.content_markdown,
                &media,
                Some(&record.post.title),
            );
            let html = render_post_page(
                &ctx,
                &RenderedPostPage {
                    slug: &record.post.slug,
                    title: &record.post.title,
                    content_html: &rendered.html,
                    excerpt: &rendered.excerpt,
                    cover_image: rendered.cover_image.as_deref(),
                    published_at: record.post.published_at,
                    updated_at: record.updated_at,
                },
            );
            let mut response = html_response(StatusCode::OK, html, &csp);
            apply_cache_headers(&mut response, &etag);
            Ok(response)
        }
    }
}

fn html_response(status: StatusCode, body: String, csp: &str) -> Response {
    let mut response = (status, body).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    // Fail closed: never serve SSR HTML without a strict script-free CSP.
    let csp_value =
        HeaderValue::from_str(csp).unwrap_or_else(|_| HeaderValue::from_static(FALLBACK_404_CSP));
    headers.insert(header::CONTENT_SECURITY_POLICY, csp_value);
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static(REFERRER_POLICY_VALUE),
    );
    response
}

fn plain_not_found_html() -> Response {
    html_response(
        StatusCode::NOT_FOUND,
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"robots\" content=\"noindex\"><title>Not Found</title></head><body><h1>Not Found</h1></body></html>\n".to_owned(),
        FALLBACK_404_CSP,
    )
}

/// Public post payload: the stored Markdown plus sanitized HTML (always on
/// single-post reads, opt-in via `?include=html` on listings), plain-text
/// excerpt, optional cover image, and referenced media metadata.
#[derive(Debug, serde::Serialize)]
pub struct PublicPostEnvelope {
    #[serde(flatten)]
    pub post: PublicPostResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_html: Option<String>,
    pub excerpt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_image: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<MediaPublicMeta>,
}

/// Filters metadata to media referenced by this post and renders either the
/// full HTML envelope (`include_html == true`) or the lightweight summary path
/// (`excerpt` + `cover_image` without HTML serialization or sanitization).
fn build_post_envelope(
    post: PublicPostResponse,
    metadata: &[MediaPublicMeta],
    include_html: bool,
) -> PublicPostEnvelope {
    let media: Vec<MediaPublicMeta> = metadata
        .iter()
        .filter(|meta| post.content_markdown.contains(&meta.source_url))
        .cloned()
        .collect();
    if include_html {
        let rendered = render_markdown(&post.content_markdown, &media, Some(&post.title));
        PublicPostEnvelope {
            post,
            content_html: Some(rendered.html),
            excerpt: rendered.excerpt,
            cover_image: rendered.cover_image,
            media,
        }
    } else {
        let summary = extract_summary(&post.content_markdown, Some(&post.title));
        PublicPostEnvelope {
            post,
            content_html: None,
            excerpt: summary.excerpt,
            cover_image: summary.cover_image,
            media,
        }
    }
}

/// Parses `?include=html` (or comma-separated `include` values) from raw query.
fn wants_include_html(raw_query: Option<&str>) -> bool {
    let Some(query) = raw_query else {
        return false;
    };
    form_urlencoded::parse(query.as_bytes()).any(|(key, value)| {
        key == "include" && value.split(',').any(|token| token.trim() == "html")
    })
}

fn hash_post_record(hasher: &mut EtagHasher, record: &PublicPostRecord) {
    hasher.update_str(&record.post.slug);
    hasher.update_str(&record.post.title);
    hasher.update_str(&record.post.content_markdown);
    hasher.update_i64(record.post.published_at);
    hasher.update_i64(record.updated_at);
}

pub(crate) fn hash_media_metadata(hasher: &mut EtagHasher, metadata: &[MediaPublicMeta]) {
    hasher.update_u64(metadata.len() as u64);
    for meta in metadata {
        hasher.update_str(&meta.source_url);
        hasher.update_u64(u64::from(meta.source_width.unwrap_or(0)));
        hasher.update_u64(meta.variants.len() as u64);
        for variant in &meta.variants {
            hasher.update_str(&variant.url);
            hasher.update_u64(u64::from(variant.width.unwrap_or(0)));
        }
    }
}

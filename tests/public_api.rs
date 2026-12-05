mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use serde_json::json;

use common::{
    EMAIL, PASSWORD, TestApp, create_blog, create_post, patch_post, register_token, set_origins,
};

const SITE_ORIGIN: &str = "https://site.example";

async fn seeded_blog_with_published_post(app: &TestApp) {
    let token = register_token(app, EMAIL, PASSWORD).await;
    let blog_id = create_blog(app, &token, "Public Blog", "public-blog")
        .await
        .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    set_origins(app, &token, &blog_id, json!([SITE_ORIGIN])).await;
    create_post(
        app,
        &token,
        &blog_id,
        json!({
            "slug": "public",
            "title": "Public Post",
            "content_markdown": "# Public\n",
            "status": "published"
        }),
    )
    .await
    .status_check(axum::http::StatusCode::CREATED);
}

fn request_with_origin(method: Method, path: &str, origin: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header("origin", origin)
        .body(Body::empty())
        .unwrap()
}

fn preflight(path: &str, origin: &str) -> Request<Body> {
    Request::builder()
        .method(Method::OPTIONS)
        .uri(path)
        .header("origin", origin)
        .header("access-control-request-method", "GET")
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn public_reads_only_show_published_undeleted_posts() {
    let app = TestApp::new().await;
    let token = register_token(&app, EMAIL, PASSWORD).await;
    let blog_id = create_blog(&app, &token, "Blog", "blog").await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    create_post(
        &app,
        &token,
        &blog_id,
        json!({ "slug": "published", "title": "Published", "content_markdown": "one", "status": "published" }),
    )
    .await
    .status_check(StatusCode::CREATED);
    create_post(
        &app,
        &token,
        &blog_id,
        json!({ "slug": "draft", "title": "Draft", "content_markdown": "two" }),
    )
    .await
    .status_check(StatusCode::CREATED);
    let withdrawn = create_post(
        &app,
        &token,
        &blog_id,
        json!({ "slug": "withdrawn", "title": "Withdrawn", "content_markdown": "three", "status": "published" }),
    )
    .await
    .json()["id"]
    .as_str()
    .unwrap()
    .to_owned();
    patch_post(
        &app,
        &token,
        &blog_id,
        &withdrawn,
        json!({ "status": "draft" }),
    )
    .await;
    let deleted = create_post(
        &app,
        &token,
        &blog_id,
        json!({ "slug": "deleted", "title": "Deleted", "content_markdown": "four", "status": "published" }),
    )
    .await
    .json()["id"]
    .as_str()
    .unwrap()
    .to_owned();
    common::authed(
        &app,
        Method::DELETE,
        &format!("/blogs/{blog_id}/posts/{deleted}"),
        &token,
    )
    .await;

    let listed = app
        .send(common::empty(Method::GET, "/public/blogs/blog/posts"))
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text());
    let body = listed.json();
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["slug"], "published");
    assert!(body["items"][0].get("status").is_none());
    assert!(body["items"][0].get("author_id").is_none());

    let post = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/blog/posts/published",
        ))
        .await;
    assert_eq!(post.status, StatusCode::OK);
    let body = post.json();
    assert_eq!(body["title"], "Published");
    assert_eq!(body["content_markdown"], "one");
    assert!(body.get("status").is_none());

    // Drafts, withdrawn posts, deleted posts, unknown slugs are all 404.
    for slug in ["draft", "withdrawn", "deleted", "missing"] {
        app.send(common::empty(
            Method::GET,
            &format!("/public/blogs/blog/posts/{slug}"),
        ))
        .await
        .assert_error(StatusCode::NOT_FOUND, "post not found");
    }

    // Drafts do not appear in supports-page listings for other pages either.
    let page_two = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/blog/posts?page=2",
        ))
        .await;
    assert_eq!(page_two.json()["items"], json!([]));

    // Unknown blog and management-only data.
    app.send(common::empty(Method::GET, "/public/blogs/unknown"))
        .await
        .assert_error(StatusCode::NOT_FOUND, "blog not found");
}

#[tokio::test]
async fn scheduled_post_stays_private_until_the_publisher_runs() {
    let app = TestApp::new().await;
    let token = register_token(&app, EMAIL, PASSWORD).await;
    let blog = create_blog(&app, &token, "Writing", "writing").await.json();
    let blog_id = blog["id"].as_str().unwrap();
    let scheduled_at = common::NOW + 120;
    let created = create_post(
        &app,
        &token,
        blog_id,
        json!({ "slug": "later", "title": "Later", "content_markdown": "not yet", "scheduled_at": common::NOW + 60 }),
    )
    .await;
    created.status_check(StatusCode::CREATED);
    let post = created.json();
    assert_eq!(post["status"], "draft");
    assert_eq!(post["published_at"], serde_json::Value::Null);
    let id = post["id"].as_str().unwrap();
    let edited = patch_post(
        &app,
        &token,
        blog_id,
        id,
        json!({ "scheduled_at": scheduled_at }),
    )
    .await;
    edited.status_check(StatusCode::OK);
    assert_eq!(edited.json()["scheduled_at"], scheduled_at);
    let edited = patch_post(&app, &token, blog_id, id, json!({ "title": "New title" })).await;
    edited.status_check(StatusCode::OK);
    assert_eq!(edited.json()["scheduled_at"], scheduled_at);

    let list = "/public/blogs/writing/posts";
    let detail = "/public/blogs/writing/posts/later";
    app.clock.set(scheduled_at - 1);
    assert_eq!(app.app.state.posts.publish_due().await.unwrap(), 0);
    let listing = app.send(common::empty(Method::GET, list)).await;
    listing.status_check(StatusCode::OK);
    assert_eq!(listing.json()["total"], 0);
    app.send(common::empty(Method::GET, detail))
        .await
        .assert_error(StatusCode::NOT_FOUND, "post not found");

    app.clock.set(scheduled_at);
    let (first, second) = tokio::join!(
        app.app.state.posts.publish_due(),
        app.app.state.posts.publish_due()
    );
    assert_eq!(first.unwrap() + second.unwrap(), 1);
    app.clock.advance(15);
    assert_eq!(app.app.state.posts.publish_due().await.unwrap(), 0);

    // A draft editor's stale cancellation, reschedule or content save must
    // not succeed after the post goes live, even before the UI polls again.
    for body in [
        json!({ "scheduled_at": null, "title": "Stale cancellation" }),
        json!({ "scheduled_at": scheduled_at + 60, "title": "Stale reschedule" }),
        json!({ "if_draft": true, "title": "Unexpected live edit" }),
    ] {
        patch_post(&app, &token, blog_id, id, body)
            .await
            .assert_error(StatusCode::CONFLICT, "post is already published");
    }

    let listing = app.send(common::empty(Method::GET, list)).await;
    listing.status_check(StatusCode::OK);
    assert_eq!(listing.json()["total"], 1);
    let published = app.send(common::empty(Method::GET, detail)).await;
    published.status_check(StatusCode::OK);
    let published = published.json();
    assert_eq!(published["title"], "New title");
    assert_eq!(published["published_at"], scheduled_at);
    assert!(published.get("scheduled_at").is_none());
    let stored = common::authed(
        &app,
        Method::GET,
        &format!("/blogs/{blog_id}/posts/{id}"),
        &token,
    )
    .await
    .json();
    assert_eq!(stored["status"], "published");
    assert_eq!(stored["scheduled_at"], serde_json::Value::Null);
    assert_eq!(stored["updated_at"], scheduled_at);
}

#[tokio::test]
async fn public_blog_profile_is_safe_for_delivery() {
    let app = TestApp::new().await;
    seeded_blog_with_published_post(&app).await;
    let profile = app
        .send(common::empty(Method::GET, "/public/blogs/public-blog"))
        .await;
    assert_eq!(profile.status, StatusCode::OK);
    let body = profile.json();
    assert_eq!(body["name"], "Public Blog");
    assert!(body.get("owner_id").is_none());
    assert!(body.get("origins").is_none());
}

/// The public profile carries the saved embed appearance so embeds can
/// style themselves without any management credentials. Unset blogs omit
/// the field entirely.
#[tokio::test]
async fn public_blog_profile_delivers_saved_appearance() {
    let app = TestApp::new().await;
    let token = register_token(&app, EMAIL, PASSWORD).await;
    let blog_id = create_blog(&app, &token, "Styled Blog", "styled")
        .await
        .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    set_origins(&app, &token, &blog_id, json!([SITE_ORIGIN])).await;

    // Unset: no appearance field at all.
    let unset = app
        .send(common::empty(Method::GET, "/public/blogs/styled"))
        .await;
    assert_eq!(unset.status, StatusCode::OK);
    assert!(unset.json().get("embed_appearance").is_none());

    common::set_appearance(
        &app,
        &token,
        &blog_id,
        json!({
            "embed_appearance": {
                "version": 1,
                "colors": { "text": "#ABCDEF", "link": "#7c3aed" },
                "typography": { "body_size": 110 },
                "markdown": { "code_background": "#ABC", "table_cell_padding": 8,
                    "h2_size": 32, "link_hover_decoration": "underline", "image_width": 75, "image_align": "left" }
            }
        }),
    )
    .await
    .status_check(StatusCode::OK);

    let styled = app
        .send(common::empty(Method::GET, "/public/blogs/styled"))
        .await;
    assert_eq!(styled.status, StatusCode::OK, "{}", styled.text());
    let body = styled.json();
    assert_eq!(body["embed_appearance"]["version"], 1);
    assert_eq!(body["embed_appearance"]["colors"]["text"], "#abcdef");
    assert_eq!(body["embed_appearance"]["typography"]["body_size"], 110);
    assert_eq!(
        body["embed_appearance"]["markdown"]["code_background"],
        "#aabbcc"
    );
    assert_eq!(
        body["embed_appearance"]["markdown"]["table_cell_padding"],
        8
    );
    assert_eq!(body["embed_appearance"]["markdown"]["h2_size"], 32);
    assert_eq!(
        body["embed_appearance"]["markdown"]["link_hover_decoration"],
        "underline"
    );
    assert_eq!(body["embed_appearance"]["markdown"]["image_width"], 75);
    assert_eq!(body["embed_appearance"]["markdown"]["image_align"], "left");
    assert!(body["embed_appearance"]["typography"].get("font").is_none());
    assert!(
        body["embed_appearance"]["typography"]
            .get("google_font")
            .is_none()
    );
    // Management-only data still never reaches delivery.
    assert!(body.get("owner_id").is_none());
    assert!(body.get("origins").is_none());

    // Post and feed payloads stay untouched by appearance.
    create_post(
        &app,
        &token,
        &blog_id,
        json!({
            "slug": "styled-post",
            "title": "Styled",
            "content_markdown": "Hi",
            "status": "published"
        }),
    )
    .await;
    let post = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/styled/posts/styled-post",
        ))
        .await;
    assert!(post.json().get("embed_appearance").is_none());
    let feed = app
        .send(common::empty(Method::GET, "/public/blogs/styled/posts"))
        .await;
    assert!(feed.json().get("embed_appearance").is_none());
}

#[tokio::test]
async fn delivery_cors_matches_exact_blog_origins_only() {
    let app = TestApp::new().await;
    let owner = register_token(&app, EMAIL, PASSWORD).await;
    let first_blog = create_blog(&app, &owner, "First", "first").await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    set_origins(&app, &owner, &first_blog, json!([SITE_ORIGIN])).await;
    let second_blog = create_blog(&app, &owner, "Second", "second").await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    set_origins(&app, &owner, &second_blog, json!(["https://other.example"])).await;

    // Exact origin match wins.
    let allowed = app
        .send(request_with_origin(
            Method::GET,
            "/public/blogs/first",
            SITE_ORIGIN,
        ))
        .await;
    assert_eq!(allowed.status, StatusCode::OK);
    assert_eq!(
        allowed.header("access-control-allow-origin"),
        Some(SITE_ORIGIN)
    );
    assert!(allowed.header("access-control-allow-credentials").is_none());
    assert!(
        allowed
            .header("vary")
            .is_some_and(|value| value.contains("Origin"))
    );

    // A different origin gets no ACAO, even for a valid blog.
    let denied = app
        .send(request_with_origin(
            Method::GET,
            "/public/blogs/first",
            "https://other.example",
        ))
        .await;
    assert_eq!(denied.status, StatusCode::OK);
    assert!(denied.header("access-control-allow-origin").is_none());

    // An origin recorded for another blog grants nothing here.
    let cross = app
        .send(request_with_origin(
            Method::GET,
            "/public/blogs/second",
            SITE_ORIGIN,
        ))
        .await;
    assert_eq!(cross.status, StatusCode::OK);
    assert!(cross.header("access-control-allow-origin").is_none());

    // No Origin header means a plain cross-protocol response without CORS.
    let plain = app
        .send(common::empty(Method::GET, "/public/blogs/first"))
        .await;
    assert!(plain.header("access-control-allow-origin").is_none());
}

#[tokio::test]
async fn delivery_preflights_are_answered_per_blog() {
    let app = TestApp::new().await;
    seeded_blog_with_published_post(&app).await;

    let allowed = app
        .send(preflight(
            "/public/blogs/public-blog/posts/public",
            SITE_ORIGIN,
        ))
        .await;
    assert_eq!(allowed.status, StatusCode::NO_CONTENT);
    assert_eq!(
        allowed.header("access-control-allow-origin"),
        Some(SITE_ORIGIN)
    );
    assert_eq!(
        allowed.header("access-control-allow-methods"),
        Some("GET, HEAD")
    );
    assert!(allowed.header("access-control-allow-credentials").is_none());

    let denied = app
        .send(preflight(
            "/public/blogs/public-blog/posts/public",
            "https://evil.example",
        ))
        .await;
    assert_eq!(denied.status, StatusCode::NO_CONTENT);
    assert!(denied.header("access-control-allow-origin").is_none());

    // Restricting management preflights uses the configured allowlist.
    let management = Request::builder()
        .method(Method::OPTIONS)
        .uri("/blogs")
        .header("origin", common::ALLOWED_ORIGIN)
        .header("access-control-request-method", "POST")
        .body(Body::empty())
        .unwrap();
    let answer = app.send(management).await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert_eq!(
        answer.header("access-control-allow-origin"),
        Some(common::ALLOWED_ORIGIN)
    );
}

#[tokio::test]
async fn public_reads_use_the_general_rate_limiter() {
    let app = TestApp::with_limits(1, 5_000).await;
    let peer: std::net::IpAddr = "192.0.2.10".parse().unwrap();

    assert_eq!(
        app.send_as(common::empty(Method::GET, "/public/blogs/none"), peer)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    app.send_as(common::empty(Method::GET, "/public/blogs/none"), peer)
        .await
        .assert_error(StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded");
}

#[tokio::test]
async fn public_responses_require_revalidation_and_are_nosniffed() {
    let app = TestApp::new().await;
    seeded_blog_with_published_post(&app).await;
    let response = app
        .send(common::empty(Method::GET, "/public/blogs/public-blog"))
        .await;
    assert_eq!(response.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(response.header("cache-control"), Some("public, no-cache"));
    let etag = response.header("etag").expect("weak etag").to_owned();
    assert!(etag.starts_with("W/\""));

    // Matching If-None-Match short-circuits with 304 and an empty body.
    let cached = app
        .send(
            Request::builder()
                .method(Method::GET)
                .uri("/public/blogs/public-blog")
                .header("if-none-match", &etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);
    assert!(cached.body.is_empty());
    assert_eq!(cached.header("etag"), Some(etag.as_str()));
    assert_eq!(cached.header("cache-control"), Some("public, no-cache"));

    // Authorization headers still force no-store even on public delivery routes.
    let authed = app
        .send(
            Request::builder()
                .method(Method::GET)
                .uri("/public/blogs/public-blog")
                .header("authorization", "Bearer dummy")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(authed.header("cache-control"), Some("no-store"));
}
// -------------------------------------------------------------------------
// Public delivery metadata for referenced media
// -------------------------------------------------------------------------

/// 800x400 solid PNG upload fixture for the metadata tests.
async fn upload_media_fixture(app: &TestApp, token: &str, blog_id: &str) -> serde_json::Value {
    let image = image::RgbaImage::from_pixel(800, 400, image::Rgba([34, 99, 200, 255]));
    let mut bytes = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("fixture encode");
    let response = app
        .send(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/blogs/{blog_id}/media"))
                .header("authorization", common::bearer(token))
                .body(Body::from(bytes))
                .unwrap(),
        )
        .await;
    assert_eq!(
        response.status,
        axum::http::StatusCode::CREATED,
        "{}",
        response.text()
    );
    response.json()
}

#[tokio::test]
async fn public_posts_carry_metadata_only_for_referenced_media() {
    let (app, _storage) = TestApp::with_server_storage().await;
    let token = register_token(&app, EMAIL, PASSWORD).await;
    let blog_id = create_blog(&app, &token, "Public Media", "public-media")
        .await
        .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let media = upload_media_fixture(&app, &token, &blog_id).await;
    let referenced_url = media["public_url"].as_str().unwrap().to_owned();

    create_post(
        &app,
        &token,
        &blog_id,
        json!({
            "slug": "with-image",
            "title": "With Image",
            "content_markdown": format!("# Header\n\n![Arka plan]({referenced_url}){{width=640}}"),
            "status": "published"
        }),
    )
    .await
    .status_check(axum::http::StatusCode::CREATED);
    create_post(
        &app,
        &token,
        &blog_id,
        json!({
            "slug": "without-image",
            "title": "Without Image",
            "content_markdown": "no media here",
            "status": "published"
        }),
    )
    .await
    .status_check(axum::http::StatusCode::CREATED);

    // Single post: media metadata rides along only when referenced.
    let single = app
        .send(request_with_origin(
            Method::GET,
            "/public/blogs/public-media/posts/with-image",
            SITE_ORIGIN,
        ))
        .await;
    assert_eq!(single.status, StatusCode::OK, "{}", single.text());
    let body = single.json();
    assert_eq!(body["media"].as_array().unwrap().len(), 1);
    let meta = &body["media"][0];
    assert_eq!(meta["source_url"], referenced_url);
    assert_eq!(meta["source_width"], 800);
    assert_eq!(meta["source_height"], 400);
    // Responsive variants are exposed with their widths.
    let variants = meta["variants"].as_array().unwrap();
    assert_eq!(variants.len(), 1);
    assert_eq!(variants[0]["width"], 640);
    assert!(variants[0]["url"].as_str().unwrap().ends_with("/w640.png"));
    // The inspection surface is the largest variant.
    assert!(meta["zoom_url"].as_str().unwrap().ends_with("/w640.png"));

    // Unreferenced posts carry no media key.
    let plain = app
        .send(request_with_origin(
            Method::GET,
            "/public/blogs/public-media/posts/without-image",
            SITE_ORIGIN,
        ))
        .await;
    assert_eq!(plain.status, StatusCode::OK);
    // Unreferenced posts omit the key altogether.
    assert!(
        plain
            .json()
            .get("media")
            .and_then(|value| value.as_array())
            .is_none_or(|items| items.is_empty())
    );

    // The listing flavor matches: one item enriched, one not.
    let listing = app
        .send(request_with_origin(
            Method::GET,
            "/public/blogs/public-media/posts",
            SITE_ORIGIN,
        ))
        .await;
    assert_eq!(listing.status, StatusCode::OK);
    let items = listing.json()["items"].as_array().unwrap().to_vec();
    assert_eq!(items.len(), 2);
    let enriched: Vec<_> = items
        .iter()
        .filter(|item| {
            item.get("media")
                .and_then(|value| value.as_array())
                .is_some_and(|media| !media.is_empty())
        })
        .collect();
    assert_eq!(enriched.len(), 1);
    assert_eq!(enriched[0]["media"][0]["source_url"], referenced_url);
}

#[tokio::test]
async fn deleted_media_drops_out_of_public_metadata() {
    let (app, _storage) = TestApp::with_server_storage().await;
    let token = register_token(&app, EMAIL, PASSWORD).await;
    let blog_id = create_blog(&app, &token, "Media Gone", "media-gone")
        .await
        .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let media = upload_media_fixture(&app, &token, &blog_id).await;
    let url = media["public_url"].as_str().unwrap().to_owned();
    let media_id = media["id"].as_str().unwrap().to_owned();

    create_post(
        &app,
        &token,
        &blog_id,
        json!({
            "slug": "ghost",
            "title": "Ghost",
            "content_markdown": format!("![ghost]({url})"),
            "status": "published"
        }),
    )
    .await
    .status_check(axum::http::StatusCode::CREATED);

    common::authed(
        &app,
        Method::DELETE,
        &format!("/blogs/{blog_id}/media/{media_id}"),
        &token,
    )
    .await;

    let response = app
        .send(request_with_origin(
            Method::GET,
            "/public/blogs/media-gone/posts/ghost",
            SITE_ORIGIN,
        ))
        .await;
    assert_eq!(response.status, StatusCode::OK);
    // The Markdown is untouched, but there is no metadata to serve anymore.
    assert_eq!(
        response.json()["content_markdown"],
        format!("![ghost]({url})")
    );
    assert!(
        response
            .json()
            .get("media")
            .and_then(|value| value.as_array())
            .is_none_or(|items| items.is_empty())
    );
}

#[tokio::test]
async fn public_json_enriches_posts_with_sanitized_html_excerpt_cover_and_etag() {
    let (app, _storage) = TestApp::with_server_storage().await;
    let token = register_token(&app, EMAIL, PASSWORD).await;
    let blog_id = create_blog(&app, &token, "Rich Blog", "rich").await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let media = upload_media_fixture(&app, &token, &blog_id).await;
    let media_url = media["public_url"].as_str().unwrap().to_owned();

    let post_id = create_post(
        &app,
        &token,
        &blog_id,
        json!({
            "slug": "hello",
            "title": "Hello World",
            "content_markdown": format!(
                "# Intro\n\nWelcome **reader** <script>alert(1)</script> [docs](https://statesu.com).\n\n![Hero]({media_url}){{width=640}}"
            ),
            "status": "published"
        }),
    )
    .await
    .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Single post always ships content_html, excerpt, cover_image, and ETag.
    let single = app
        .send(common::empty(Method::GET, "/public/blogs/rich/posts/hello"))
        .await;
    assert_eq!(single.status, StatusCode::OK, "{}", single.text());
    let etag = single.header("etag").expect("post etag").to_owned();
    assert_eq!(single.header("cache-control"), Some("public, no-cache"));
    let body = single.json();
    let html = body["content_html"].as_str().expect("content_html");
    assert!(html.contains("<strong>reader</strong>"));
    assert!(html.contains("width=\"640\""));
    assert!(html.contains("w640.png 640w"));
    assert!(html.contains("rel=\"noopener noreferrer\""));
    assert!(!html.contains("<script"));
    assert_eq!(body["excerpt"], "Welcome reader docs.");
    assert_eq!(body["cover_image"], media_url);

    // If-None-Match returns 304 until the post changes.
    let cached = app
        .send(
            Request::builder()
                .method(Method::GET)
                .uri("/public/blogs/rich/posts/hello")
                .header("if-none-match", &etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);
    assert!(cached.body.is_empty());

    // Default list omits content_html to stay lean, but includes excerpt & cover_image.
    let list = app
        .send(common::empty(Method::GET, "/public/blogs/rich/posts"))
        .await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.header("cache-control"), Some("public, no-cache"));
    let list_item = &list.json()["items"][0];
    assert!(list_item.get("content_html").is_none());
    assert_eq!(list_item["excerpt"], "Welcome reader docs.");
    assert_eq!(list_item["cover_image"], media_url);

    // ?include=html opts in to rendered HTML on listings.
    let list_html = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/rich/posts?include=html",
        ))
        .await;
    assert_eq!(list_html.status, StatusCode::OK);
    assert!(
        list_html.json()["items"][0]["content_html"]
            .as_str()
            .is_some_and(|h| h.contains("<strong>reader</strong>"))
    );

    // Editing the post invalidates the ETag even without advancing the clock.
    patch_post(
        &app,
        &token,
        &blog_id,
        &post_id,
        json!({ "content_markdown": "Updated paragraph." }),
    )
    .await
    .status_check(StatusCode::OK);

    let refreshed = app
        .send(
            Request::builder()
                .method(Method::GET)
                .uri("/public/blogs/rich/posts/hello")
                .header("if-none-match", &etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(refreshed.status, StatusCode::OK);
    assert_ne!(refreshed.header("etag"), Some(etag.as_str()));
    assert_eq!(refreshed.json()["excerpt"], "Updated paragraph.");
    assert!(refreshed.json().get("cover_image").is_none());
}

#[tokio::test]
async fn ssr_pages_serve_index_posts_sitemap_404s_and_strict_security_headers() {
    let (app, _storage) = TestApp::with_server_storage().await;
    let token = register_token(&app, EMAIL, PASSWORD).await;
    let blog_id = create_blog(&app, &token, "Personal Blog", "burakselcuk")
        .await
        .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let media = upload_media_fixture(&app, &token, &blog_id).await;
    let media_url = media["public_url"].as_str().unwrap().to_owned();

    // Unconfigured blogs return 404 on the SSR pages surface.
    let disabled = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/burakselcuk/pages/blog",
        ))
        .await;
    assert_eq!(disabled.status, StatusCode::NOT_FOUND);

    // Save appearance + root-slug page settings (mirroring a personal site).
    common::set_appearance(
        &app,
        &token,
        &blog_id,
        json!({
            "embed_appearance": {
                "version": 1,
                "colors": { "text": "#111111", "link": "#0f766e" },
                "layout": { "max_width": 680 }
            }
        }),
    )
    .await
    .status_check(StatusCode::OK);

    common::set_pages(
        &app,
        &token,
        &blog_id,
        json!({
            "page_settings": {
                "version": 1,
                "site_origin": "https://burakselcuk.me",
                "base_path": "/",
                "index_path": "/blog",
                "excluded_slugs": ["about", "notes"],
                "lang": "tr",
                "title": "Burak Selçuk",
                "description": "Yazılar ve notlar.",
                "nav_links": [
                    { "label": "Ana Sayfa", "href": "/" },
                    { "label": "Hakkımda", "href": "/about" }
                ],
                "stylesheet_url": "/assets/blog.css",
                "author_name": "Burak Selçuk",
                "author_url": "/about"
            }
        }),
    )
    .await
    .status_check(StatusCode::OK);

    create_post(
        &app,
        &token,
        &blog_id,
        json!({
            "slug": "statesu",
            "title": "Statesu & SSR </script><script>alert(1)</script>",
            "content_markdown": format!(
                "Merhaba **dünya** <script>alert(2)</script>.\n\n![Kapak]({media_url}){{width=640}}"
            ),
            "status": "published"
        }),
    )
    .await
    .status_check(StatusCode::CREATED);
    create_post(
        &app,
        &token,
        &blog_id,
        json!({
            "slug": "about",
            "title": "Should Be Excluded",
            "content_markdown": "Hidden by excluded_slugs",
            "status": "published"
        }),
    )
    .await
    .status_check(StatusCode::CREATED);
    create_post(
        &app,
        &token,
        &blog_id,
        json!({
            "slug": "secret-draft",
            "title": "Draft",
            "content_markdown": "Not published",
            "status": "draft"
        }),
    )
    .await
    .status_check(StatusCode::CREATED);

    // Blog index renders published non-excluded posts with strict CSP & no CORS.
    let index = app
        .send(
            Request::builder()
                .method(Method::GET)
                .uri("/public/blogs/burakselcuk/pages/blog")
                .header("host", "evil.attacker.example")
                .header("x-forwarded-host", "evil.attacker.example")
                .header("origin", "https://burakselcuk.me")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(index.status, StatusCode::OK, "{}", index.text());
    assert_eq!(
        index.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(index.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(
        index.header("referrer-policy"),
        Some("strict-origin-when-cross-origin")
    );
    assert!(index.header("access-control-allow-origin").is_none());
    let csp = index.header("content-security-policy").expect("ssr csp");
    assert!(csp.contains("default-src 'none'"));
    assert!(csp.contains("style-src 'unsafe-inline' https://burakselcuk.me"));
    assert!(!csp.contains("script-src"));
    let index_html = index.text();
    assert!(index_html.contains("<html lang=\"tr\">"));
    assert!(index_html.contains("href=\"https://burakselcuk.me/blog\""));
    assert!(!index_html.contains("evil.attacker.example"));
    assert!(index_html.contains("href=\"/statesu\""));
    assert!(!index_html.contains("Should Be Excluded"));
    assert!(!index_html.contains("secret-draft"));
    // Appearance CSS comes before customer stylesheet override.
    let style_pos = index_html
        .find("--statesu-internal-link: #0f766e;")
        .unwrap();
    let link_pos = index_html
        .find("<link rel=\"stylesheet\" href=\"https://burakselcuk.me/assets/blog.css\">")
        .unwrap();
    assert!(style_pos < link_pos);

    // Single post page: SEO tags, JSON-LD, sanitized HTML, Host immunity, ETag/304.
    let post = app
        .send(
            Request::builder()
                .method(Method::GET)
                .uri("/public/blogs/burakselcuk/pages/statesu")
                .header("host", "poison.example")
                .header("x-forwarded-host", "poison.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(post.status, StatusCode::OK, "{}", post.text());
    assert_eq!(post.header("cache-control"), Some("public, no-cache"));
    let post_etag = post.header("etag").expect("post etag").to_owned();
    let post_html = post.text();
    assert!(post_html.contains("<link rel=\"canonical\" href=\"https://burakselcuk.me/statesu\">"));
    assert!(post_html.contains("property=\"og:type\" content=\"article\""));
    assert!(post_html.contains(&format!("property=\"og:image\" content=\"{media_url}\"")));
    assert!(post_html.contains("application/ld+json"));
    assert!(post_html.contains("\"@type\":\"BlogPosting\""));
    assert!(post_html.contains("<strong>dünya</strong>"));
    assert!(post_html.contains("width=\"640\""));
    assert!(!post_html.contains("<script>alert(1)"));
    assert!(!post_html.contains("<script>alert(2)"));
    assert!(!post_html.contains("poison.example"));

    // Conditional GET returns 304; HEAD returns 200 with empty body.
    let not_mod = app
        .send(
            Request::builder()
                .method(Method::GET)
                .uri("/public/blogs/burakselcuk/pages/statesu")
                .header("if-none-match", &post_etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(not_mod.status, StatusCode::NOT_MODIFIED);
    assert!(not_mod.body.is_empty());
    assert_eq!(not_mod.header("cache-control"), Some("public, no-cache"));

    let head = app
        .send(common::empty(
            Method::HEAD,
            "/public/blogs/burakselcuk/pages/statesu",
        ))
        .await;
    assert_eq!(head.status, StatusCode::OK);
    assert!(head.body.is_empty());
    assert_eq!(head.header("etag"), Some(post_etag.as_str()));

    // Sitemap lists index + published post, excludes excluded_slugs & drafts.
    let sitemap = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/burakselcuk/pages/blog/sitemap.xml",
        ))
        .await;
    assert_eq!(sitemap.status, StatusCode::OK, "{}", sitemap.text());
    assert_eq!(
        sitemap.header("content-type"),
        Some("application/xml; charset=utf-8")
    );
    let xml = sitemap.text();
    assert!(xml.contains("<loc>https://burakselcuk.me/blog</loc>"));
    assert!(xml.contains("<loc>https://burakselcuk.me/statesu</loc>"));
    assert!(!xml.contains("/about</loc>"));
    assert!(!xml.contains("/secret-draft</loc>"));

    // Excluded slugs, drafts, and unknown paths return 404.
    for missing in [
        "/public/blogs/burakselcuk/pages/about",
        "/public/blogs/burakselcuk/pages/secret-draft",
        "/public/blogs/burakselcuk/pages/nonexistent",
        "/public/blogs/burakselcuk/pages",
    ] {
        let resp = app.send(common::empty(Method::GET, missing)).await;
        assert_eq!(resp.status, StatusCode::NOT_FOUND, "{missing}");
        assert_eq!(
            resp.header("content-type"),
            Some("text/html; charset=utf-8")
        );
    }

    // Traversal / double slashes return 400; POST returns 405.
    let bad = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/burakselcuk/pages/blog//statesu",
        ))
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    let method_not_allowed = app
        .send(common::empty(
            Method::POST,
            "/public/blogs/burakselcuk/pages/blog",
        ))
        .await;
    assert_eq!(method_not_allowed.status, StatusCode::METHOD_NOT_ALLOWED);

    // OPTIONS preflights on SSR pages must return 405 (GET/HEAD only) regardless
    // of Access-Control-Request-Method (GET, POST, DELETE, etc.) and emit no CORS.
    for req_method in ["GET", "POST", "PUT", "DELETE"] {
        let req = axum::http::Request::builder()
            .method(Method::OPTIONS)
            .uri("/public/blogs/burakselcuk/pages/blog")
            .header(axum::http::header::ORIGIN, "https://burakselcuk.me")
            .header(
                axum::http::header::ACCESS_CONTROL_REQUEST_METHOD,
                req_method,
            )
            .body(Body::empty())
            .unwrap();
        let ssr_preflight = app.send(req).await;
        assert_eq!(
            ssr_preflight.status,
            StatusCode::METHOD_NOT_ALLOWED,
            "preflight for {req_method}"
        );
        assert!(
            ssr_preflight
                .header("allow")
                .is_some_and(|allow| allow.contains("GET") && allow.contains("HEAD")),
            "missing Allow header for {req_method}"
        );
        assert_eq!(
            ssr_preflight.header("access-control-allow-origin"),
            None,
            "unexpected CORS header on SSR preflight for {req_method}"
        );
    }
}

#[tokio::test]
async fn ssr_pages_handle_root_index_split_non_root_index_and_excluded_sitemap_etag() {
    let app = TestApp::new().await;
    let token = register_token(&app, EMAIL, PASSWORD).await;
    let blog_id = create_blog(&app, &token, "Root & Split", "layouts")
        .await
        .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Malformed IPv6 origin with trailing garbage must be rejected at write time.
    let bad_origin = common::set_pages(
        &app,
        &token,
        &blog_id,
        json!({
            "page_settings": {
                "version": 1,
                "site_origin": "https://[::1];script-src'unsafe-inline'",
                "stylesheet_url": "/site.css"
            }
        }),
    )
    .await;
    assert_eq!(bad_origin.status, StatusCode::BAD_REQUEST);

    let visible_id = create_post(
        &app,
        &token,
        &blog_id,
        json!({
            "slug": "hello",
            "title": "Hello",
            "content_markdown": "Visible post",
            "status": "published"
        }),
    )
    .await
    .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let _ = visible_id;

    let shadowed_id = create_post(
        &app,
        &token,
        &blog_id,
        json!({
            "slug": "news",
            "title": "Shadowed Post",
            "content_markdown": "Should be shadowed by /posts/news index",
            "status": "published"
        }),
    )
    .await
    .json()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Case 1: Both base_path and index_path are "/" — both /pages and /pages/ work.
    common::set_pages(
        &app,
        &token,
        &blog_id,
        json!({
            "page_settings": {
                "version": 1,
                "site_origin": "https://root.example",
                "base_path": "/",
                "index_path": "/",
                "excluded_slugs": ["news"]
            }
        }),
    )
    .await
    .status_check(StatusCode::OK);

    for index_uri in [
        "/public/blogs/layouts/pages",
        "/public/blogs/layouts/pages/",
    ] {
        let resp = app.send(common::empty(Method::GET, index_uri)).await;
        assert_eq!(resp.status, StatusCode::OK, "{index_uri}");
        assert!(resp.text().contains("href=\"/hello\""));
    }

    // Sitemap ETag and XML stay unchanged when an excluded post is edited on a later day.
    let sitemap_before = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/layouts/pages/sitemap.xml",
        ))
        .await;
    assert_eq!(sitemap_before.status, StatusCode::OK);
    let etag_before = sitemap_before.header("etag").unwrap().to_owned();
    let xml_before = sitemap_before.text();

    app.clock.advance(86_400 * 5);
    patch_post(
        &app,
        &token,
        &blog_id,
        &shadowed_id,
        json!({ "content_markdown": "Edited excluded post much later" }),
    )
    .await
    .status_check(StatusCode::OK);

    let sitemap_after = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/layouts/pages/sitemap.xml",
        ))
        .await;
    assert_eq!(sitemap_after.status, StatusCode::OK);
    assert_eq!(sitemap_after.header("etag"), Some(etag_before.as_str()));
    assert_eq!(sitemap_after.text(), xml_before);

    // Case 2: Non-root index shadowing a post under base_path (/posts + /posts/news).
    common::set_pages(
        &app,
        &token,
        &blog_id,
        json!({
            "page_settings": {
                "version": 1,
                "site_origin": "https://split.example",
                "base_path": "/posts",
                "index_path": "/posts/news"
            }
        }),
    )
    .await
    .status_check(StatusCode::OK);

    let split_index = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/layouts/pages/posts/news",
        ))
        .await;
    assert_eq!(split_index.status, StatusCode::OK);
    let split_html = split_index.text();
    assert!(split_html.contains("href=\"/posts/hello\""));
    assert!(!split_html.contains("Shadowed Post"));

    let split_sitemap = app
        .send(common::empty(
            Method::GET,
            "/public/blogs/layouts/pages/posts/news/sitemap.xml",
        ))
        .await;
    assert_eq!(split_sitemap.status, StatusCode::OK);
    let split_xml = split_sitemap.text();
    assert!(split_xml.contains("<loc>https://split.example/posts/news</loc>"));
    assert!(split_xml.contains("<loc>https://split.example/posts/hello</loc>"));
    // Shadowed post must not appear as a duplicate post URL.
    assert_eq!(
        split_xml
            .matches("<loc>https://split.example/posts/news</loc>")
            .count(),
        1
    );
}

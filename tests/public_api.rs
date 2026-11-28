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
async fn public_responses_are_cacheable_but_nosniffed() {
    let app = TestApp::new().await;
    seeded_blog_with_published_post(&app).await;
    let response = app
        .send(common::empty(Method::GET, "/public/blogs/public-blog"))
        .await;
    assert_eq!(response.header("x-content-type-options"), Some("nosniff"));
    assert!(response.header("cache-control").is_none());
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

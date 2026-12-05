# Statesu SSR & Rust Rendering — Implementation Plan

Status: Planned (Stages 1–6).

## 1. Goal and product contract

Statesu's core promise is **a blog for your website without rebuilding your website**. Today, client-side embeds (`/embed/v2.js`) keep that promise, but getting real SSR/SEO forces static-site users to run a separate Node.js + JSDOM server (`web/examples/customer-blog.js`) and gives SSR framework users (Next.js, Astro, TanStack Start, SvelteKit) raw Markdown only—forcing every consumer to re-implement sanitization, `{width=N}` width pins, responsive `srcset`, and excerpts.

This plan removes the separate Node.js server requirement entirely by adding one pure-Rust Markdown-to-HTML pipeline (`pulldown-cmark` + `ammonia`) inside the existing Statesu binary to serve **both** delivery modes at zero extra infrastructure cost:

1. **Enriched public JSON API** (`/public/blogs/{blog}/posts/...`): returns sanitized `content_html`, plain-text `excerpt`, and optional `cover_image` alongside `content_markdown` and `media`. SSR frameworks fetch JSON directly inside their existing server routes—no second server, no rebuilds, no `jsdom` or `markdown-it`.
2. **Proxy-ready SSR HTML pages** (`/public/blogs/{blog}/pages/...`): Statesu's Rust server renders complete, SEO-ready HTML (blog index, individual posts, `sitemap.xml`, real HTTP `404` / `405` / `304`) using the blog's saved appearance and structured page settings. Static-site hosts (Nginx, Caddy, Vercel, Netlify) add a reverse-proxy/rewrite rule instead of running a Node.js container.

Decided constraints:

- **Zero website rebuilds** remain the primary workflow for all supported integrations.
- **No separate Node.js server** and **no paid serverless/edge dependency** are required.
- **Raw HTML in Markdown stays disabled**; no arbitrary `<script>` or raw HTML templates are allowed in SSR pages.
- **Additive API changes**: existing `/public/blogs/...`, `/embed/v1.js`, and `/embed/v2.js` contracts stay backwards-compatible.
- **On-demand rendering with HTTP caching** (no duplicated `content_html` column in SQLite): rendered HTML always reflects the latest `media` metadata (`srcset`/`sizes`) and page/appearance settings without stale-cache invalidation bugs.
- **Never trust `Host` or `X-Forwarded-Host`** for canonical URLs, OpenGraph URLs, or sitemap entries; all public URLs derive strictly from the blog's saved `site_origin`.

Out of scope for initial rollout:

- Custom raw HTML/template uploads (XSS surface on `statesu.com` origin).
- Webhooks / static-site rebuild hooks (explicitly not the target workflow).
- Full custom-domain TLS termination inside Statesu (handled by the customer's Nginx/Caddy/Vercel/Netlify proxy).

---

## 2. Architectural principles and scope control

- Follow the existing repo/service/HTTP layering (`src/blog/`, `src/post/`, `src/http/`, `src/render/`). Keep HTTP handlers thin.
- **SOLID & KISS**: keep Markdown rendering, appearance CSS emission, and HTML document assembly in a self-contained `src/render/` module with no DB or HTTP dependencies so it is pure and trivially unit-testable.
- **DRY**: one Rust Markdown renderer feeds both the JSON API and the SSR HTML endpoint. Share one golden parity test fixture between Rust (`cargo test`) and JS (`npm test`) so Rust and `/embed/v2.js` never drift.
- **Dependencies**: add only `pulldown-cmark` and `ammonia`—both pure Rust, widely audited, and compatible with the existing static `musl` Docker build in `Dockerfile`. No C bindings, no template-engine macro framework needed.
- **No premature schema bloat**: avoid storing derived `content_html` in `posts`; measure render latency under load first (`pulldown-cmark` + `ammonia` renders a typical post in <1 ms, bounded by `MAX_CONTENT_BYTES = 256 KiB` and `concurrency_gate`).
- Extend existing integration test files (`tests/public_api.rs`, `tests/cms_api.rs`, `tests/http_contract.rs`) rather than fragmenting tests.

---

## 3. Existing integration points

- `Cargo.toml`: add `pulldown-cmark` and `ammonia` (pure Rust, minimal feature flags).
- `migrations/`: add `0012_page_settings.sql` (`ALTER TABLE blogs ADD COLUMN page_settings TEXT;`), matching `0007_embed_appearance.sql`.
- `src/blog/`:
  - Add `src/blog/pages.rs` for schema-versioned `PageSettings` validation (mirroring `src/blog/appearance.rs`).
  - Extend `BlogRow`, `BlogResponse`, `PublicBlogResponse`, `BlogRepository`, and `BlogService` with `set_page_settings` and `public_blog_with_pages` (or include `page_settings` in the public blog lookup).
- `src/render/` (new pure module):
  - `src/render/mod.rs` — public exports (`render_markdown`, `render_blog_index`, `render_post_page`, `render_sitemap`, `appearance_css`).
  - `src/render/markdown.rs` — `pulldown-cmark` + `{width=N}` + `media` `srcset` + `ammonia` sanitization + `excerpt` / `cover_image` extraction.
  - `src/render/css.rs` — base SSR stylesheet + CSS custom properties emitted from `EmbedAppearance` (mirroring `web/src/embed/appearance.js`).
  - `src/render/html.rs` — HTML escaping, document shell, OpenGraph / Twitter cards, JSON-LD (`BlogPosting`), blog index, post view, and `sitemap.xml`.
- `src/http/blog.rs` & `src/http/mod.rs`:
  - Add `PUT /blogs/{blog_id}/pages` (management route, `AuthedWriter`, `CMS_BODY_LIMIT`).
  - Add `GET` / `HEAD` `/public/blogs/{blog_slug}/pages` and `/public/blogs/{blog_slug}/pages/{*path}` (`RouteClass::PublicDelivery` or dedicated `PublicPages` class—see Section 6).
- `src/http/public.rs`:
  - Enrich `PublicPostEnvelope` with `content_html`, `excerpt`, and optional `cover_image`.
  - Add SSR HTML handlers delegating to `src/render/`.
- `src/export/`: include `page_settings` in account data export alongside `embed_appearance`.
- `src/cli/`: add `stscli blog pages show|set|clear` (mirroring `stscli blog appearance`).
- `web/src/routes/dashboard/+page.svelte`: add Page Settings editor + copyable Nginx / Caddy / Vercel / Netlify proxy snippets.
- `web/src/routes/docs/integration/+page.svelte` & `web/src/routes/docs/api/+page.svelte`: replace the standalone Node.js server guide with framework recipes (Next.js, Astro, TanStack Start, SvelteKit) and static-site proxy recipes.

---

## 4. Rust Markdown-to-HTML renderer (`src/render/markdown.rs`)

### Pipeline

```text
content_markdown + &[MediaPublicMeta]
  → pulldown_cmark::Parser (TABLES | STRIKETHROUGH)
  → event transform:
      - drop Event::Html / Event::InlineHtml
      - parse `{width=N}` suffix immediately following an image (1..=9999)
      - resolve image src via MediaPublicMeta map → emit <img> with width, srcset, sizes, loading="lazy"
      - simultaneously collect plain-text excerpt (≤160 chars, word-boundary ellipsis) & first valid cover_image URL
  → pulldown_cmark::html::push_html
  → ammonia::Builder::clean (strict allowlist + http/https URL schemes + rel="noopener noreferrer" + target="_blank")
  → RenderedMarkdown { html, excerpt, cover_image }
```

### Parity with `web/src/embed/media-renderer.js`

- **Allowed tags**: `p`, `br`, `hr`, `h1`–`h6`, `ul`, `ol`, `li`, `blockquote`, `pre`, `code`, `em`, `strong`, `del`, `s`, `sup`, `sub`, `table`, `thead`, `tbody`, `tr`, `th`, `td`, `span`, `a`, `img`.
- **Allowed attributes**:
  - `a`: `href`, `title`, `target`, `rel` (forced to `target="_blank"` and `rel="noopener noreferrer"` for `http:`/`https:` links; unsafe schemes stripped while keeping link text).
  - `img`: `src`, `alt`, `title`, `width`, `srcset`, `sizes`, `loading` (`loading="lazy"` forced; `srcset`/`sizes` added *only* when `src` matches a trusted `MediaPublicMeta.source_url` from the blog).
- **Width pin syntax**: `![Alt](url){width=640}` (1–4 digits, `1..=9999`). Ignored inside fenced/inline code blocks and when out of range.
- **No raw HTML escape hatch**: `Event::Html` and `Event::InlineHtml` are discarded before HTML serialization, and `ammonia` runs unconditionally as a second defense layer.
- **No external network calls**: external `https://` image URLs render as plain `<img>` without `srcset`; Statesu never fetches external images.

### Excerpt & cover image rules

- `excerpt`: plain text collected from inline text/inline-code events outside headings/code blocks (fallback to all text, then `post.title`), whitespace-collapsed, truncated at ≤160 Unicode scalar values at a word boundary with `…`.
- `cover_image`: first image `src` passing the `http:`/`https:` URL check (without credentials).

### Shared parity fixture

Create `tests/fixtures/markdown_parity.json` containing test cases for:
- Standard Markdown + GFM tables & strikethrough
- `{width=640}`, invalid `{width=0}` / `{width=99999}`, `{width=640}` inside backticks and code fences
- Trusted Statesu media with responsive variants (`srcset` + `sizes`) vs unknown external image
- Linked images (`[![alt](img)](https://...)`)
- XSS vectors (`<script>`, `<img onerror=...>`, `[x](javascript:alert(1))`, `data:text/html`, nested raw HTML inside blockquotes/tables)

Both `cargo test` and `cd web && npm test` execute against this same fixture file.

---

## 5. Data model: blog page settings (`migrations/0012_page_settings.sql`)

```sql
-- Structured SSR page settings: one nullable, schema-versioned JSON document
-- per blog (see src/blog/pages.rs). NULL disables the SSR pages endpoint (404)
-- so blogs never expose unintended canonical URLs before the owner opts in.
ALTER TABLE blogs ADD COLUMN page_settings TEXT;
```

### Schema (`PageSettings`, `version: 1`)

All fields are strictly validated on write (`PUT /blogs/{blog_id}/pages`, `#[serde(deny_unknown_fields)]`):

| Field | Type | Constraints |
|---|---|---|
| `version` | `u32` | Must be `1`. |
| `site_origin` | `String` | Required. Exact `http://` or `https://` origin (`https://example.com`), no path/query/fragment/credentials. (`http://` allowed only for localhost/127.0.0.1 in dev, or documented clearly.) |
| `base_path` | `String` | Default `"/blog"`. Either `"/"` or single/nested lowercase slug path (`^/[a-z0-9-]+(?:/[a-z0-9-]+)*$`), max 128 bytes. |
| `index_path` | `Option<String>` | Defaults to `base_path`. Allows root-level post slugs (`base_path: "/"`) with index & sitemap at `"/blog"`. |
| `excluded_slugs` | `Vec<String>` | Max 64 entries, each passing `valid_slug`. Excluded posts return `404` on the SSR endpoint and are omitted from the index and sitemap (prevents clashing with `/about`, `/notes`, etc.). |
| `lang` | `String` | Default `"en"`. BCP-47 tag matching `^[a-zA-Z]{2,8}(?:-[a-zA-Z0-9]{1,8})*$`. |
| `title` | `String` | Default = blog's `name`. Single-line printable, max 128 bytes. |
| `description` | `Option<String>` | Single-line printable, max 320 bytes. |
| `nav_links` | `Vec<NavLink>` | Max 12 items. Each `{ label: String (≤48B), href: String (≤256B) }`. `href` must be a root-relative path starting with `/` (not `//`) or an `https://` URL. |
| `stylesheet_url` | `Option<String>` | Optional external CSS link: root-relative path (`/...`, resolved against `site_origin`) or `https://` URL (max 256 bytes, no credentials). |
| `author_name` | `Option<String>` | Optional author display name for JSON-LD `BlogPosting.author` (≤128 bytes). |
| `author_url` | `Option<String>` | Optional `https://` or root-relative author URL for JSON-LD (≤256 bytes). |

Replace semantics match `/blogs/{blog_id}/appearance`:
- `PUT /blogs/{blog_id}/pages` with `{"page_settings": { ... }}` replaces the document.
- `PUT /blogs/{blog_id}/pages` with `{"page_settings": null}` clears it and disables the SSR pages endpoint.
- Management endpoint requires `AuthedWriter` (dashboard session + CSRF, or write-scoped PAT).

---

## 6. HTTP delivery, routing, caching, and security

### A. Enriched public JSON API (for Next.js, Astro, TanStack Start, SvelteKit)

- `GET /public/blogs/{blog_slug}/posts/{post_slug}`:
  - Always includes additive fields:
    - `content_html`: sanitized HTML string
    - `excerpt`: plain-text summary (≤160 chars)
    - `cover_image`: optional string (omitted when absent)
  - Existing fields (`slug`, `title`, `content_markdown`, `published_at`, `media`) stay untouched.
- `GET /public/blogs/{blog_slug}/posts`:
  - Always includes `excerpt` and optional `cover_image` on every item.
  - Includes `content_html` when `?include=html` is passed (keeps default index/sitemap fetches lean while letting feed consumers fetch rendered HTML in one round trip).
- Existing per-blog CORS rules on `/public/blogs/...` remain unchanged.

### B. Proxy-ready SSR HTML endpoint (for static sites via Nginx / Caddy / Vercel / Netlify)

Routes registered in `src/http/mod.rs` (`GET` and `HEAD` only; other methods return `405` with `Allow: GET, HEAD`):

```text
GET/HEAD /public/blogs/{blog_slug}/pages
GET/HEAD /public/blogs/{blog_slug}/pages/{*path}
```

Path resolution rules (matching `web/examples/customer-blog.js` semantics):

1. Load blog + `page_settings`. If the blog does not exist or `page_settings` is `None`, return `404` (`text/html` or plain `404`).
2. Normalize the incoming `{*path}` (strip query string; reject `//` or traversal with `400`).
3. Match against configured routes:
   - `{index_path}/sitemap.xml` (or `/sitemap.xml` when `index_path == "/"`) → `200 application/xml; charset=utf-8` listing index + all non-excluded published posts (fetched via paginated SQLite query capped cleanly, no N+1).
   - `{index_path}` or `{index_path}/` → `200 text/html; charset=utf-8` rendering the blog index (newest first, with dates and excerpts).
   - `{base_path}/{slug}` (or `/{slug}` when `base_path == "/"`) →
     - Reject invalid slugs or slugs in `excluded_slugs` or equal to `index_path` with `404`.
     - Fetch published post + referenced `media` metadata. Missing/draft/deleted → `404`.
     - Render full HTML article with canonical URL `${site_origin}${canonical_path}`, `<meta name="description">`, OpenGraph (`og:type`, `og:title`, `og:description`, `og:url`, `og:image`), Twitter card, JSON-LD `BlogPosting`, nav bar, and back-to-index link.
   - Anything else → `404`.

### Security headers & origin isolation

SSR HTML responses **must never execute JavaScript** and must never touch auth cookies:

- **CSP on `/public/blogs/{blog_slug}/pages*`**:
  ```text
  default-src 'none';
  style-src 'unsafe-inline' [<validated stylesheet origin if configured>];
  img-src https: [http://localhost:* in dev only];
  font-src 'self' https:;
  base-uri 'none';
  form-action 'none';
  frame-ancestors 'none'
  ```
  Note: `'unsafe-inline'` applies **only** to `style-src` for the server-generated `<style>` block (built strictly from typed `EmbedAppearance` tokens—never raw user CSS). `script-src` is omitted and falls back to `default-src 'none'`.
- **Other headers**: `X-Content-Type-Options: nosniff`, `Referrer-Policy: strict-origin-when-cross-origin`.
- **Optional dedicated render origin** (`STATESU_RENDER_ORIGIN` config var, optional): allows self-hosted or `statesu.com` deployments to also serve SSR pages on a cookie-less subdomain (e.g., `render.statesu.com`) completely isolated from dashboard session cookies.
- **No CORS needed** on HTML page navigation/proxying (non-JSON document responses).

### Caching & `ETag`

- Public JSON and SSR HTML responses (when `Authorization` is absent) emit:
  - `Cache-Control: public, max-age=60, stale-while-revalidate=300` (overriding `no-store` only for public delivery; `has_authorization` still forces `no-store`).
  - Weak `ETag` computed from a fast hash of `(renderer_version, post.updated_at, media_ids_hash, appearance_hash, page_settings_hash)` for posts, and `(renderer_version, latest_updated_at, published_count, appearance_hash, page_settings_hash)` for index/sitemap.
  - Matching `If-None-Match` returns `304 Not Modified` without serializing the body.
- This lets customer Nginx (`proxy_cache`), CDNs, and Next.js/Astro fetch caches stay fast while reflecting publishes/edits within seconds—zero rebuilds.

### Appearance CSS parity (`src/render/css.rs`)

- Reuse `src/blog/appearance.rs`'s validated `EmbedAppearance` struct to emit `--statesu-internal-*` custom properties on `:root` / `.statesu-page` plus the base responsive layout stylesheet.
- If `stylesheet_url` is set, emit `<link rel="stylesheet" href="...">` **after** Statesu's base `<style>` so the customer's site CSS can override any `--statesu-*` variable or page styling cleanly (same precedence rule as embed v2: host CSS → saved appearance → built-in defaults).

---

## 7. Real-world integration patterns (what docs will teach)

### A. Static site with Nginx (e.g. `../website`, zero Node.js server)

```nginx
# Serve static pages first; forward blog index, sitemap, and unknown slugs to Statesu.
location = /blog {
    proxy_pass https://statesu.com/public/blogs/burakselcuk/pages/blog;
    proxy_ssl_server_name on;
}

location = /blog/sitemap.xml {
    proxy_pass https://statesu.com/public/blogs/burakselcuk/pages/blog/sitemap.xml;
    proxy_ssl_server_name on;
}

location ~ ^/[a-z0-9]+(?:-[a-z0-9]+)*$ {
    try_files $uri @blog;
}

location @blog {
    proxy_pass https://statesu.com/public/blogs/burakselcuk/pages$uri;
    proxy_ssl_server_name on;
    proxy_intercept_errors on; # renders your local /_pages/404.html on 404
}
```

With `page_settings` configured as `site_origin: "https://burakselcuk.me"`, `base_path: "/"`, `index_path: "/blog"`, `excluded_slugs: ["about", "notes", "kartelam", "willgo", "announced", "notlar", "404"]`, and `nav_links` matching the site header, the separate `blog-ssr` Node container and `blog-server.mjs` are deleted completely.

### B. Caddy / Vercel / Netlify (static sites, $0)

- **Caddy**: `handle /blog* { reverse_proxy https://statesu.com { rewrite /public/blogs/{blog}/pages{uri} } }`
- **Vercel (`vercel.json`)**: `{ "rewrites": [{ "source": "/blog/:path*", "destination": "https://statesu.com/public/blogs/{blog}/pages/blog/:path*" }] }`
- **Netlify (`_redirects`)**: `/blog/* https://statesu.com/public/blogs/{blog}/pages/blog/:splat 200`

### C. SSR frameworks (Next.js, Astro, TanStack Start, SvelteKit)

All four follow the exact same ~20-line pattern using the enriched JSON API (`content_html` + `excerpt` + `cover_image`), zero extra server, zero rebuilds:

- **Next.js App Router**: `app/blog/[slug]/page.tsx` (`fetch(..., { next: { revalidate: 60 } })`, `generateMetadata`, `notFound()`, render `post.content_html`).
- **Astro (Hybrid)**: `src/pages/blog/[slug].astro` with `export const prerender = false`, `fetch(...)`, `Cache-Control: public, s-maxage=60, stale-while-revalidate=300`, `set:html={post.content_html}`.
- **TanStack Start**: `src/routes/blog.$slug.tsx` (`loader` fetching post, `head()` setting title/OG/canonical, throwing `notFound()` on 404).
- **SvelteKit**: `src/routes/blog/[slug]/+page.server.ts` (`load` fetching post, throwing `error(404)`, `{@html data.post.content_html}`).

---

## 8. Optional Stage 6 follow-up: shrinking `/embed/v2.js`

Once `content_html` is proven in production and covered by parity tests:

- `/embed/v2.js` can prefer `post.content_html` when present (falling back to local rendering only for older servers), or stop bundling `marked` altogether to cut embed bundle size and eliminate maintaining two Markdown parsers for public delivery.
- Dashboard live editor preview keeps client-side JS rendering for instant keystroke feedback (aligned via `tests/fixtures/markdown_parity.json`).

---

## 9. Implementation stages

Execute in vertical slices, adding tests at every stage:

1. **Stage 1 — Rust Markdown renderer (`src/render/markdown.rs`) + parity suite**
   - Add `pulldown-cmark` and `ammonia` to `Cargo.toml` and verify `cargo build --release` + `musl` Docker build still succeed cleanly.
   - Implement `render_markdown(markdown, media)` returning `{ html, excerpt, cover_image }`.
   - Create `tests/fixtures/markdown_parity.json` and wire it into both `cargo test` and `web/tests/`.
2. **Stage 2 — Public JSON API enrichment (`src/http/public.rs`)**
   - Add `content_html`, `excerpt`, and `cover_image` to single-post responses; add `excerpt`, `cover_image`, and `?include=html` support to post listings.
   - Add `ETag` / `304` and `Cache-Control` support for unauthenticated public delivery reads.
   - Extend `tests/public_api.rs` and `tests/http_contract.rs`.
3. **Stage 3 — Blog `page_settings` persistence, API & export**
   - Add `migrations/0012_page_settings.sql` and `src/blog/pages.rs` validation.
   - Expose `PUT /blogs/{blog_id}/pages`, return `page_settings` on management `BlogResponse`, and include it in account data export (`src/export/`).
   - Extend `tests/cms_api.rs` (auth, ownership, validation bounds, null-clearing, origin/URL rejection).
4. **Stage 4 — Rust SSR HTML & sitemap endpoint (`src/render/css.rs`, `src/render/html.rs`, `src/http/public.rs`)**
   - Implement appearance-to-CSS emission, HTML templates (index, post, JSON-LD, OG tags, `404`), and `sitemap.xml`.
   - Mount `GET`/`HEAD /public/blogs/{blog_slug}/pages` and `/public/blogs/{blog_slug}/pages/{*path}` with strict script-free CSP, `ETag`/`304`, and `excluded_slugs` handling.
   - Verify end-to-end against `tests/public_api.rs` and `tests/http_contract.rs` (XSS payloads, canonical URLs ignoring `Host`/`X-Forwarded-Host`, root-level vs `/blog` paths, draft/deleted `404`, `HEAD` responses).
5. **Stage 5 — CLI, Dashboard UI & Documentation**
   - Add `stscli blog pages show|set|clear`.
   - Add Page Settings UI + copyable proxy snippets (Nginx, Caddy, Vercel, Netlify) in `web/src/routes/dashboard/+page.svelte`.
   - Rewrite `web/src/routes/docs/integration/+page.svelte`, update `web/src/routes/docs/api/+page.svelte` and `README.md`:
     - SSR Frameworks (Next.js, Astro, TanStack Start, SvelteKit)
     - Static Sites via Reverse Proxy (Nginx, Caddy, Vercel, Netlify)
     - Drop-in Embed (`/embed/v2.js`)
   - Retire `web/examples/customer-blog.js` from the SSR documentation (keep or migrate `/demo/blog` cleanly).
6. **Stage 6 (Optional follow-up) — Embed v2 convergence & dogfooding**
   - Migrate personal site (`../website`) off `blog-server.mjs` onto Nginx `proxy_pass` → Statesu SSR and verify real SEO, 404s, sitemap, and styling.
   - Evaluate consuming `content_html` in `/embed/v2.js` to drop `marked` from the client bundle.

---

## 10. Definition of done per stage

1. `cargo test --all-targets`, `cargo clippy --all-targets`, and `cd web && npm test` pass with zero warnings.
2. All existing public API, management API, embed v1/v2, and auth/CORS contracts remain unbroken.
3. XSS, protocol-smuggling (`javascript:`, `data:`), `Host`-header poisoning, and CSP invariants are covered by automated tests.
4. No unbounded allocations or N+1 DB queries on listing, index, or sitemap generation.
5. `Dockerfile` static musl build succeeds with the new crates.

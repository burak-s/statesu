// Pure helpers for SSR Page Settings form state and reverse-proxy snippets.
// Kept framework-free so they stay directly unit-testable under `node --test`.

import { originFromSiteAddress } from './integration.js';

/**
 * Exact root-path regex matching `src/ids.rs::valid_slug`:
 * 1–63 lowercase ASCII letters, digits, or hyphens (including consecutive
 * hyphens like `release--notes`), never starting or ending with a hyphen.
 */
export const ROOT_SLUG_PATTERN = '^/[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$';

/**
 * Normalizes a route path like `/blog` or `/` for proxy snippet generation.
 * @param {string | undefined | null} input
 * @param {string} fallback
 */
export function normalizePath(input, fallback = '/blog') {
	const trimmed = String(input ?? '').trim();
	if (!trimmed) return fallback;
	if (trimmed === '/') return '/';
	return trimmed.replace(/\/+$/, '');
}

/**
 * Builds the wire-format `page_settings` payload from dashboard form state.
 * Returns `{ payload, error }`.
 * @param {any} form
 */
export function buildPageSettingsPayload(form) {
	const siteOrigin = originFromSiteAddress(form.site_origin);
	if (!siteOrigin) {
		return { payload: null, error: 'Enter a valid site origin such as https://example.com.' };
	}
	const basePath = normalizePath(form.base_path, '/blog');
	const indexPathRaw = String(form.index_path ?? '').trim();
	const indexPath = indexPathRaw ? normalizePath(indexPathRaw, basePath) : null;
	const excludedSlugs = String(form.excluded_slugs ?? '')
		.split(',')
		.map((s) => s.trim())
		.filter(Boolean);
	const navLinks = (form.nav_links ?? [])
		.map((item) => ({
			label: String(item?.label ?? '').trim(),
			href: String(item?.href ?? '').trim()
		}))
		.filter((item) => item.label || item.href);

	/** @type {Record<string, any>} */
	const payload = {
		version: 1,
		site_origin: siteOrigin,
		base_path: basePath,
		lang: String(form.lang ?? 'en').trim() || 'en'
	};
	if (indexPath && indexPath !== basePath) payload.index_path = indexPath;
	if (excludedSlugs.length > 0) payload.excluded_slugs = excludedSlugs;
	if (String(form.title ?? '').trim()) payload.title = String(form.title).trim();
	if (String(form.description ?? '').trim()) payload.description = String(form.description).trim();
	if (navLinks.length > 0) payload.nav_links = navLinks;
	if (String(form.stylesheet_url ?? '').trim()) {
		payload.stylesheet_url = String(form.stylesheet_url).trim();
	}
	if (String(form.author_name ?? '').trim()) payload.author_name = String(form.author_name).trim();
	if (String(form.author_url ?? '').trim()) payload.author_url = String(form.author_url).trim();
	return { payload, error: '' };
}

/**
 * Resolves a route path under `${pagesRoot}` without introducing double slashes.
 * Root `/` maps to `${pagesRoot}` (the router accepts both `…/pages` and `…/pages/`).
 * @param {string} pagesRoot
 * @param {string} routePath
 */
function targetUrl(pagesRoot, routePath) {
	return routePath === '/' ? pagesRoot : `${pagesRoot}${routePath}`;
}

/**
 * Generates copyable Nginx, Caddy, Vercel, and Netlify proxy configs pointing
 * straight at Statesu's Rust SSR endpoint (no separate Node.js server).
 *
 * Handles all path layouts:
 * - Standard prefix (`base_path: "/blog"`, `index_path: "/blog"`)
 * - Split non-root (`base_path: "/posts"`, `index_path: "/news"`)
 * - Root posts with separate index (`base_path: "/"`, `index_path: "/blog"`)
 * - Root index + root posts (`base_path: "/"`, `index_path: "/"`)
 *
 * @param {string} blogSlug
 * @param {{ base_path?: string, index_path?: string | null }} settings
 * @param {string} apiOrigin
 */
export function proxySnippets(blogSlug, settings, apiOrigin = 'https://statesu.com') {
	const slug = blogSlug || 'your-blog';
	const origin = String(apiOrigin || 'https://statesu.com').replace(/\/+$/, '');
	const basePath = normalizePath(settings?.base_path, '/blog');
	const indexPath = normalizePath(settings?.index_path, basePath);
	const pagesPrefix = `/public/blogs/${slug}/pages`;
	const pagesRoot = `${origin}${pagesPrefix}`;
	const sitemapPath = indexPath === '/' ? '/sitemap.xml' : `${indexPath}/sitemap.xml`;
	const indexTarget = targetUrl(pagesRoot, indexPath);
	const sitemapTarget = `${pagesRoot}${sitemapPath}`;
	const indexRewrite = indexPath === '/' ? pagesPrefix : `${pagesPrefix}${indexPath}`;

	if (basePath === '/') {
		const nginx = `# Serve static pages first; forward blog index, sitemap, and unknown slugs to Statesu.
location = ${indexPath} {
    proxy_pass ${indexTarget};
    proxy_ssl_server_name on;
}

location = ${sitemapPath} {
    proxy_pass ${sitemapTarget};
    proxy_ssl_server_name on;
}

location ~ "${ROOT_SLUG_PATTERN}" {
    try_files $uri @statesu_blog;
}

location @statesu_blog {
    proxy_pass ${pagesRoot}$uri;
    proxy_ssl_server_name on;
    proxy_intercept_errors on;
}`;

		const caddy = `# Serve static files first; forward blog index, sitemap, and root post slugs to Statesu.
handle ${indexPath} {
    rewrite * ${indexRewrite}
    reverse_proxy ${origin}
}
handle ${sitemapPath} {
    rewrite * ${pagesPrefix}${sitemapPath}
    reverse_proxy ${origin}
}
@post_slug {
    path_regexp ${ROOT_SLUG_PATTERN}
    not file
}
handle @post_slug {
    rewrite * ${pagesPrefix}{uri}
    reverse_proxy ${origin}
}`;

		const vercel = JSON.stringify(
			{
				rewrites: [
					{ source: indexPath, destination: indexTarget },
					{ source: sitemapPath, destination: sitemapTarget },
					{ source: '/:slug', destination: `${pagesRoot}/:slug` }
				]
			},
			null,
			2
		);

		const netlify = `${indexPath} ${indexTarget} 200
${sitemapPath} ${sitemapTarget} 200
/* ${pagesRoot}/:splat 200`;

		return { nginx, caddy, vercel, netlify, previewUrl: indexTarget };
	}

	const splitIndex = indexPath !== basePath;

	const nginxParts = [];
	if (splitIndex) {
		nginxParts.push(
			`# Blog index and sitemap\nlocation = ${indexPath} {\n    proxy_pass ${indexTarget};\n    proxy_ssl_server_name on;\n}\n\nlocation = ${sitemapPath} {\n    proxy_pass ${sitemapTarget};\n    proxy_ssl_server_name on;\n}`
		);
	}
	nginxParts.push(
		`# Proxy ${basePath} and ${basePath}/* directly to Statesu SSR (zero rebuilds).\nlocation = ${basePath} {\n    proxy_pass ${pagesRoot}${basePath};\n    proxy_ssl_server_name on;\n}\n\nlocation ${basePath}/ {\n    proxy_pass ${pagesRoot}${basePath}/;\n    proxy_ssl_server_name on;\n}`
	);
	const nginx = nginxParts.join('\n\n');

	const caddyParts = [];
	if (splitIndex) {
		caddyParts.push(
			`handle ${indexPath} {\n    rewrite * ${indexRewrite}\n    reverse_proxy ${origin}\n}\nhandle ${sitemapPath} {\n    rewrite * ${pagesPrefix}${sitemapPath}\n    reverse_proxy ${origin}\n}`
		);
	}
	caddyParts.push(
		`@statesu_pages path ${basePath} ${basePath}/*\nhandle @statesu_pages {\n    rewrite * ${pagesPrefix}{uri}\n    reverse_proxy ${origin}\n}`
	);
	const caddy = caddyParts.join('\n');

	const vercelRewrites = [];
	if (splitIndex) {
		vercelRewrites.push(
			{ source: indexPath, destination: indexTarget },
			{ source: sitemapPath, destination: sitemapTarget }
		);
	}
	vercelRewrites.push(
		{ source: basePath, destination: `${pagesRoot}${basePath}` },
		{ source: `${basePath}/:path*`, destination: `${pagesRoot}${basePath}/:path*` }
	);
	const vercel = JSON.stringify({ rewrites: vercelRewrites }, null, 2);

	const netlifyLines = [];
	if (splitIndex) {
		netlifyLines.push(`${indexPath} ${indexTarget} 200`);
		netlifyLines.push(`${sitemapPath} ${sitemapTarget} 200`);
	}
	netlifyLines.push(`${basePath} ${pagesRoot}${basePath} 200`);
	netlifyLines.push(`${basePath}/* ${pagesRoot}${basePath}/:splat 200`);
	const netlify = netlifyLines.join('\n');

	return { nginx, caddy, vercel, netlify, previewUrl: indexTarget };
}

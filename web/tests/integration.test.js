import test from 'node:test';
import assert from 'node:assert/strict';
import { isValidPostPath, originFromSiteAddress } from '../src/lib/integration.js';
import { buildPageSettingsPayload, proxySnippets, ROOT_SLUG_PATTERN } from '../src/lib/pages.js';
import { removeMediaImages } from '../src/lib/media.js';
import { draftProblem, importDraftRows, readMarkdownDraft } from '../src/lib/markdown.js';
import { execFile } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { JSDOM } from 'jsdom';
import { buildMediaRenderer } from '../src/embed/media-renderer.js';
import { createBlogPages } from '../examples/customer-blog.js';
import { demoBlogDev } from '../examples/build-demo-blog.js';

const dashboard = readFileSync(new URL('../src/routes/dashboard/+page.svelte', import.meta.url), 'utf8');

test('translation catalogs cover the same messages and keep ICU argument names', () => {
	const readCatalog = (locale) => JSON.parse(readFileSync(new URL(`../src/lib/i18n/${locale}.json`, import.meta.url), 'utf8'));
	const source = readCatalog('en');
	for (const name of ['api', 'cli', 'integration']) {
		const guide = readFileSync(new URL(`../src/routes/docs/${name}/+page.svelte`, import.meta.url), 'utf8');
		const guideKeys = [...new Set(guide.match(new RegExp(`\\b${name}\\.[a-zA-Z0-9]+\\b`, 'g')))].sort();
		assert.deepEqual(guideKeys, Object.keys(source).filter((id) => id.startsWith(`${name}.`)).sort());
	}
	const args = (message) => [...new Set([...message.matchAll(/\{(\w+)[,}]/g)].map((match) => match[1]))].sort();
	for (const locale of ['tr', 'de', 'fr', 'it']) {
		const catalog = readCatalog(locale);
		assert.deepEqual(Object.keys(catalog).sort(), Object.keys(source).sort(), locale);
		for (const [id, message] of Object.entries(catalog)) {
			assert.ok(message.trim(), `${locale}: ${id}`);
			assert.deepEqual(args(message), args(source[id]), `${locale}: ${id}`);
		}
	}
});

async function deleteDashboardMedia(request, confirmed = true) {
	const source = dashboard.match(/async function deleteMediaEntry\(mediaEntry\) \{[\s\S]*?\n\t\}/)[0];
	const run = new Function('request', 'removeMediaImages', 'confirmed', `
		let selectedBlogId = 'blog';
		let mediaError = '';
		let deletingMediaId = null;
		let uploading = false;
		let mediaNote = '';
		let editor = { content_markdown: 'Before ![photo](https://img.test/source.webp) ![small](https://img.test/small.webp){width=640} After' };
		let media = [{ id: 'image', public_url: 'https://img.test/source.webp', variants: [{ public_url: 'https://img.test/small.webp' }], delete_warned: confirmed }];
		function signedOut() { return false; }
		${source}
		return deleteMediaEntry(media[0]).then(() => ({ media, editor, mediaError, deletingMediaId }));
	`);
	return run(request, removeMediaImages, confirmed);
}

test('deleting media removes source and variant images from the live editor and preview', async () => {
	const state = await deleteDashboardMedia(async () => ({ ok: true }));
	assert.equal(state.media.length, 0);
	assert.equal(state.editor.content_markdown, 'Before   After');
	const dom = new JSDOM('', { url: 'https://dashboard.test' });
	try {
		const render = buildMediaRenderer(dom.window);
		dom.window.document.body.innerHTML = render(state.editor.content_markdown);
		assert.equal(dom.window.document.querySelector('img'), null);
	} finally {
		dom.window.close();
	}
});

test('failed deletion preserves images and releases the pending state', async () => {
	const state = await deleteDashboardMedia(async () => ({ ok: false, error: 'Delete failed' }));
	assert.equal(state.media.length, 1);
	assert.match(state.editor.content_markdown, /!\[photo\]/);
	assert.equal(state.mediaError, 'Delete failed');
	assert.equal(state.deletingMediaId, null);
});

test('media deletion requires confirmation before sending a request', async () => {
	const state = await deleteDashboardMedia(() => { throw new Error('must not request'); }, false);
	assert.equal(state.media[0].delete_warned, true);
	assert.match(state.editor.content_markdown, /!\[photo\]/);
});

test('media removal preserves other images, ordinary links and code examples', () => {
	const url = 'https://img.test/photo.webp';
	const markdown = `![remove](${url})\n\n[download](${url})\n\n\`![example](${url})\`\n\n\`\`\`md\n![example](${url})\n\`\`\`\n\n![keep](https://other.test/photo.webp)`;
	assert.equal(removeMediaImages(markdown, [url]), markdown.replace(`![remove](${url})`, ''));
});

test('Markdown import reads exported metadata and preserves the body without publishing', async () => {
	const body = '\n# Heading\n\n![image](https://example.com/photo.webp)\n';
	const header = [
		'---', 'title: "Notes: \\"A\\" # B"', 'slug: "0"', 'status: published',
		'published_at: 1700000000', '---', ''
	].join('\n');
	const file = new File(['\ufeff', (header + body).replaceAll('\n', '\r\n')], 'export.md');
	assert.deepEqual(await readMarkdownDraft(file), {
		title: 'Notes: "A" # B', slug: '0', content_markdown: body, status: 'draft'
	});
});

test('plain Markdown keeps horizontal rules and uses an editable filename fallback', async () => {
	const markdown = '---\n# A Markdown heading\n\n---\n';
	const draft = await readMarkdownDraft(new File([markdown], 'Café Notes.MARKDOWN'));
	assert.deepEqual(draft, {
		title: 'Café Notes', slug: 'cafe-notes', content_markdown: markdown, status: 'draft'
	});
	assert.equal(draftProblem(draft), '');
	assert.match(draftProblem({ ...draft, slug: 'Not a slug' }), /slug/);
});

test('unreadable or malformed Markdown files fail locally without dropping content', async () => {
	await assert.rejects(readMarkdownDraft(new File(['# Hi'], 'post.txt')), /\.md or \.markdown/);
	await assert.rejects(readMarkdownDraft(new File([Uint8Array.of(0xff)], 'post.md')), /UTF-8/);
	await assert.rejects(readMarkdownDraft(new File(['---\ntitle: Unclosed\n'], 'post.md')), /closing delimiter/);
	await assert.rejects(readMarkdownDraft(new File(['---\ntitle: [not text]\n---\n'], 'post.md')), /title must be text/);
});

test('Markdown bulk import pauses on 429 and leaves remaining files ready to resume', async () => {
	const rows = ['one', 'two', 'three'].map((slug) => ({
		draft: { title: slug, slug, content_markdown: `# ${slug}`, status: /** @type {'draft'} */ ('draft') },
		error: '',
		imported: false
	}));
	/** @type {string[]} */
	const sent = [];
	const firstPass = await importDraftRows(rows, async (draft) => {
		sent.push(draft.slug);
		if (draft.slug === 'two') {
			return { ok: false, error: 'rate limit exceeded', status: 429, retryAfter: 45 };
		}
		return { ok: true, error: null, status: 201, retryAfter: null };
	});
	assert.deepEqual(sent, ['one', 'two']);
	assert.equal(firstPass.aborted, false);
	assert.match(firstPass.rateLimitedError, /Wait 45s.*remaining 2 files/);
	assert.deepEqual(
		rows.map(({ imported, error }) => ({ imported, error })),
		[
			{ imported: true, error: '' },
			{ imported: false, error: '' },
			{ imported: false, error: '' }
		]
	);

	const remaining = rows.filter((row) => !row.imported);
	const secondPass = await importDraftRows(remaining, async (draft) => {
		sent.push(draft.slug);
		return { ok: true, error: null, status: 201, retryAfter: null };
	});
	assert.deepEqual(sent, ['one', 'two', 'two', 'three']);
	assert.equal(secondPass.rateLimitedError, '');
	assert.ok(rows.every((row) => row.imported));
});

// Regression tests for the dashboard's website-integration panel rules: the
// UI keeps its inputs editable and disables copying when these rules fail,
// so the rules themselves must be pinned here.

test('site addresses resolve to origins', () => {
	assert.equal(originFromSiteAddress('burakselcuk.me'), 'https://burakselcuk.me');
	assert.equal(originFromSiteAddress('https://burakselcuk.me'), 'https://burakselcuk.me');
	assert.equal(originFromSiteAddress('http://localhost:5173'), 'http://localhost:5173');
	assert.equal(originFromSiteAddress('  https://Example.com/path  '), 'https://example.com');
	assert.equal(originFromSiteAddress(''), '');
	assert.equal(originFromSiteAddress(null), '');
});

test('unusable site addresses are empty, never partial origins', () => {
	assert.equal(originFromSiteAddress('http://'), '');
	assert.equal(originFromSiteAddress('not a url'), '');
	assert.equal(originFromSiteAddress('javascript:alert(1)'), '', 'non-http schemes are rejected');
});

test('paths are a single segment or the root', () => {
	assert.equal(isValidPostPath('/blog'), true);
	assert.equal(isValidPostPath('/'), true);
	assert.equal(isValidPostPath(''), false, 'empty is not a path');
	assert.equal(isValidPostPath('/blog/posts'), false, 'multi-segment paths are rejected');
	assert.equal(isValidPostPath('/Blog'), false);
	assert.equal(isValidPostPath('blog'), false);
	assert.equal(isValidPostPath('/news/posts'), false);
});

const post = {
	slug: 'hello-world',
	title: 'A title & "quotes" <em>not markup</em>',
	content_markdown: 'A **published** paragraph & "quotes".\n\n![Photo](/images/hello.webp){width=640}\n\n[Unsafe](javascript:alert%281%29)\n\n<script>ignored()</script>\n\n<img src=x onerror=ignored()>'
};
const secondPost = { ...post, slug: 'next-page', title: 'Another post' };

function blogPages(overrides = {}, extraPosts = []) {
	return createBlogPages({
		site: 'https://customer.test', blog: 'writing-desk', api: 'https://api.test',
		fetcher: async (input, options) => {
			const url = new URL(input);
			assert.equal(url.origin, 'https://api.test');
			assert.equal(options.credentials, 'omit');
			assert.equal(options.headers.Authorization, undefined);
			const endpoint = '/public/blogs/writing-desk/posts';
			if (url.pathname === endpoint) {
				const page = Number(url.searchParams.get('page'));
				assert.equal(url.searchParams.get('size'), '100');
				// Force the second page to keep discovery and export pagination covered.
				return Response.json({ items: page === 1 ? [post] : [secondPost, ...extraPosts], page, size: 100, total: 101 + extraPosts.length });
			}
			if (url.pathname === `${endpoint}/${post.slug}`) return Response.json(post);
			if (url.pathname === `${endpoint}/upstream-error`) return new Response(null, { status: 429 });
			return new Response(null, { status: 404 });
		}, ...overrides
	});
}

test('customer post HTML contains the article and escaped SEO metadata before JavaScript', async () => {
	const res = await blogPages({ basePath: '/news', lang: 'tr' }).respond('/news/hello-world/?source=share');
	assert.equal(res.status, 200);
	assert.match(res.headers.get('content-type'), /^text\/html/);
	const html = await res.text();
	assert.match(html, /A <strong>published<\/strong> paragraph/);
	const dom = new JSDOM(html);
	try {
		const { document } = dom.window;
		const canonical = 'https://customer.test/news/hello-world';
		assert.equal(document.documentElement.lang, 'tr');
		assert.equal(document.title, post.title);
		assert.equal(document.querySelector('article h1').textContent, post.title);
		assert.equal(document.querySelector('link[rel="canonical"]').href, canonical);
		assert.equal(document.querySelector('meta[property="og:url"]').content, canonical);
		assert.equal(document.querySelector('meta[property="og:type"]').content, 'article');
		assert.equal(document.querySelector('meta[name="description"]').content, 'A published paragraph & "quotes".');
		assert.equal(document.querySelector('meta[property="og:image"]').content, 'https://customer.test/images/hello.webp');
		assert.equal(document.querySelector('article img').width, 640);
		assert.equal(document.querySelectorAll('article img').length, 1);
		assert.equal(document.querySelector('script, [onerror], article a[href^="javascript:"], h1 em'), null);
	} finally {
		dom.window.close();
	}
});

test('customer index and sitemap link to every published post on the site origin', async () => {
	const pages = blogPages();
	const index = await pages.respond('/blog');
	assert.equal(index.status, 200);
	const html = await index.text();
	assert.match(html, /href="\/blog\/hello-world"/);
	assert.match(html, /href="\/blog\/next-page"/);
	const sitemap = await pages.respond('/blog/sitemap.xml');
	assert.match(sitemap.headers.get('content-type'), /^application\/xml/);
	const xml = await sitemap.text();
	assert.match(xml, /<loc>https:\/\/customer\.test\/blog\/<\/loc>/);
	assert.match(xml, /<loc>https:\/\/customer\.test\/blog\/hello-world<\/loc>/);
	assert.match(xml, /<loc>https:\/\/customer\.test\/blog\/next-page<\/loc>/);
	assert.doesNotMatch(html + xml, /draft|withdrawn|deleted|api\.test/);
});

test('customer routes distinguish unavailable API from missing posts and leave other routes alone', async () => {
	const pages = blogPages();
	for (const path of ['/blog/unknown', '/blog/draft', '/blog/withdrawn', '/blog/deleted', '/blog/not%2Fvalid']) {
		assert.equal((await pages.respond(path)).status, 404, path);
	}
	assert.equal((await pages.respond('/blog/upstream-error')).status, 503);
	assert.equal(await pages.respond('/about'), null);
	assert.equal((await pages.respond('/blog', 'POST')).status, 405);
	const head = await pages.respond('/blog/hello-world', 'HEAD');
	assert.equal(head.status, 200);
	assert.equal(await head.text(), '');
	const offline = blogPages({ fetcher: async () => { throw new Error('network down'); } });
	assert.equal((await offline.respond('/blog/sitemap.xml')).status, 503);
});

test('root posts, blog index and existing site routes stay separate in SSR and export', async () => {
	const pages = blogPages({ basePath: '/', indexPath: '/blog', excludedSlugs: ['about'] }, [
		{ ...post, slug: 'about', title: 'Reserved site page' },
		{ ...post, slug: 'blog', title: 'Conflicting index slug' }
	]);
	assert.equal(await pages.respond('/'), null);
	assert.equal(await pages.respond('/about/?x=1'), null);
	assert.equal((await pages.respond('/missing')).status, 404);
	const article = await pages.respond('/hello-world');
	assert.equal(article.status, 200);
	const html = await article.text();
	assert.match(html, /rel="canonical" href="https:\/\/customer\.test\/hello-world"/);
	assert.match(html, /<nav><a href="\/blog\/">/);
	const index = await pages.respond('/blog');
	assert.equal(index.status, 200);
	const indexHtml = await index.text();
	assert.match(indexHtml, /href="\/hello-world"/);
	assert.doesNotMatch(indexHtml, /Reserved site page|Conflicting index slug/);
	const sitemap = await (await pages.respond('/blog/sitemap.xml')).text();
	assert.match(sitemap, /<loc>https:\/\/customer\.test\/blog\/<\/loc>/);
	assert.match(sitemap, /<loc>https:\/\/customer\.test\/hello-world<\/loc>/);
	assert.doesNotMatch(sitemap, /\/about|\/blog<\/loc>/);

	const temp = await mkdtemp(join(tmpdir(), 'statesu-root-blog-'));
	try {
		const output = join(temp, 'fresh');
		await pages.exportTo(output);
		await assert.rejects(readFile(join(output, 'index.html')), { code: 'ENOENT' });
		await assert.rejects(readFile(join(output, 'about/index.html')), { code: 'ENOENT' });
		assert.match(await readFile(join(output, 'blog/index.html'), 'utf8'), /href="\/hello-world\/"/);
		assert.match(await readFile(join(output, 'blog/sitemap.xml'), 'utf8'), /<loc>https:\/\/customer\.test\/hello-world\/<\/loc>/);
		assert.match(await readFile(join(output, 'hello-world/index.html'), 'utf8'), /rel="canonical" href="https:\/\/customer\.test\/hello-world\/"/);
	} finally {
		await rm(temp, { recursive: true, force: true });
	}
});

test('static export uses directory canonicals and never overwrites existing output', async () => {
	const temp = await mkdtemp(join(tmpdir(), 'statesu-blog-'));
	try {
		const output = join(temp, 'fresh');
		const pages = blogPages();
		await pages.exportTo(output);
		const index = await readFile(join(output, 'blog/index.html'), 'utf8');
		const postHtml = await readFile(join(output, 'blog/hello-world/index.html'), 'utf8');
		const sitemap = await readFile(join(output, 'blog/sitemap.xml'), 'utf8');
		assert.match(index, /href="\/blog\/hello-world\/"/);
		assert.match(postHtml, /rel="canonical" href="https:\/\/customer\.test\/blog\/hello-world\/"/);
		assert.match(sitemap, /<loc>https:\/\/customer\.test\/blog\/next-page\/<\/loc>/);
		await assert.rejects(readFile(join(output, 'blog/withdrawn/index.html')), { code: 'ENOENT' });
		await assert.rejects(pages.exportTo(output), { code: 'EEXIST' });
	} finally {
		await rm(temp, { recursive: true, force: true });
	}
});

test('Vite serves the demo blog, post, and sitemap without a build', async () => {
	const { createServer } = await import('vite');
	const root = await mkdtemp(join(tmpdir(), 'statesu-demo-dev-'));
	const server = await createServer({
		root, configFile: false, envFile: false, plugins: [demoBlogDev()],
		server: { host: '127.0.0.1', port: 0, ws: false },
		optimizeDeps: { noDiscovery: true },
		logLevel: 'silent'
	});
	try {
		await server.listen();
		const base = `http://127.0.0.1:${server.httpServer.address().port}/demo/blog/`;
		const post = 'welcome-to-the-writing-desk/';
		const index = await fetch(base);
		assert.equal(index.status, 200);
		assert.match(await index.text(), /href="\/demo\/blog\/welcome-to-the-writing-desk\/"/);
		const article = await fetch(base + post);
		assert.equal(article.status, 200);
		assert.match(await article.text(), /<article><h1>Welcome to the Writing Desk<\/h1>/);
		const sitemap = await fetch(base + 'sitemap.xml');
		assert.equal(sitemap.status, 200);
		assert.match(await sitemap.text(), /<loc>https:\/\/statesu\.com\/demo\/blog\/welcome-to-the-writing-desk\/<\/loc>/);
		assert.equal((await fetch(base + 'missing/')).status, 404);
	} finally {
		await server.close();
		await rm(root, { recursive: true, force: true });
	}
});

test('the demo build exports a crawlable sample blog at the nested demo path', async () => {
	const temp = await mkdtemp(join(tmpdir(), 'statesu-demo-blog-'));
	try {
		const script = fileURLToPath(new URL('../examples/build-demo-blog.js', import.meta.url));
		await promisify(execFile)(process.execPath, [script], { cwd: temp, env: { ...process.env, STATESU_DEMO_BLOG: '' } });
		const output = join(temp, 'build/demo/blog');
		const slug = 'welcome-to-the-writing-desk';
		const index = await readFile(join(output, 'index.html'), 'utf8');
		const post = await readFile(join(output, slug, 'index.html'), 'utf8');
		const sitemap = await readFile(join(output, 'sitemap.xml'), 'utf8');
		assert.match(index, /sample Statesu API data/);
		assert.match(index, /href="\/demo\/blog\/welcome-to-the-writing-desk\/"/);
		assert.match(post, /rel="canonical" href="https:\/\/statesu\.com\/demo\/blog\/welcome-to-the-writing-desk\/"/);
		assert.match(post, /<article><h1>Welcome to the Writing Desk<\/h1><p>This sample post/);
		assert.match(post, /href="\/docs\/integration#static-export"/);
		assert.doesNotMatch(index + post, /<script\b/);
		assert.match(sitemap, /<loc>https:\/\/statesu\.com\/demo\/blog\/welcome-to-the-writing-desk\/<\/loc>/);
	} finally {
		await rm(temp, { recursive: true, force: true });
	}
});

test('page settings payload builder validates origin and normalizes paths', () => {
	const bad = buildPageSettingsPayload({ site_origin: 'not a url' });
	assert.equal(bad.payload, null);
	assert.ok(bad.error);

	const good = buildPageSettingsPayload({
		site_origin: 'burakselcuk.me',
		base_path: '/',
		index_path: '/blog/',
		lang: 'tr',
		excluded_slugs: 'about, notes , ',
		nav_links: [{ label: 'Home', href: '/' }, { label: '', href: '' }],
		stylesheet_url: '/assets/blog.css'
	});
	assert.equal(good.error, '');
	assert.deepEqual(good.payload, {
		version: 1,
		site_origin: 'https://burakselcuk.me',
		base_path: '/',
		index_path: '/blog',
		lang: 'tr',
		excluded_slugs: ['about', 'notes'],
		nav_links: [{ label: 'Home', href: '/' }],
		stylesheet_url: '/assets/blog.css'
	});
});

test('proxy snippet generator supports both /blog and root-slug layouts', () => {
	const standard = proxySnippets('writing', { base_path: '/blog' }, 'https://statesu.com');
	assert.match(standard.nginx, /proxy_pass https:\/\/statesu\.com\/public\/blogs\/writing\/pages\/blog;/);
	assert.match(standard.caddy, /@statesu_pages path \/blog \/blog\/\*/);
	assert.match(standard.caddy, /handle @statesu_pages \{/);
	assert.doesNotMatch(standard.caddy, /handle \/blog\*/);
	assert.match(standard.caddy, /rewrite \* \/public\/blogs\/writing\/pages\{uri\}/);
	assert.match(standard.vercel, /"source": "\/blog\/:path\*"/);
	assert.match(standard.netlify, /\/blog\/\* https:\/\/statesu\.com\/public\/blogs\/writing\/pages\/blog\/:splat 200/);

	const root = proxySnippets('burak', { base_path: '/', index_path: '/blog' }, 'https://statesu.com');
	assert.match(root.nginx, /location = \/blog/);
	assert.match(root.nginx, /location = \/blog\/sitemap\.xml/);
	assert.match(root.nginx, /proxy_intercept_errors on;/);
	assert.equal(root.previewUrl, 'https://statesu.com/public/blogs/burak/pages/blog');

	// Root Nginx and Caddy regexes match the exact backend slug grammar (including double hyphens and 63-char bound).
	const nginxRegex = root.nginx.match(/location ~ "([^"]+)"/)?.[1];
	const caddyRegex = root.caddy.match(/path_regexp ([^\s]+)/)?.[1];
	assert.equal(nginxRegex, ROOT_SLUG_PATTERN);
	assert.equal(caddyRegex, ROOT_SLUG_PATTERN);
	const slugRe = new RegExp(ROOT_SLUG_PATTERN);
	for (const valid of ['/a', '/0', '/hello-world', '/release--notes', `/${'a'.repeat(63)}`]) {
		assert.equal(slugRe.test(valid), true, `expected root matcher to accept ${valid}`);
	}
	for (const invalid of ['/', '/-lead', '/trail-', '/Upper', '/a/b', '/a.html', `/${'a'.repeat(64)}`]) {
		assert.equal(slugRe.test(invalid), false, `expected root matcher to reject ${invalid}`);
	}

	// Root base_path AND root index_path: targets .../pages cleanly (no trailing-slash miss) + /sitemap.xml.
	const rootBoth = proxySnippets('burak', { base_path: '/', index_path: '/' }, 'https://statesu.com');
	assert.match(rootBoth.nginx, /location = \/ \{\n\s+proxy_pass https:\/\/statesu\.com\/public\/blogs\/burak\/pages;/);
	assert.match(rootBoth.nginx, /location = \/sitemap\.xml/);
	assert.match(rootBoth.caddy, /rewrite \* \/public\/blogs\/burak\/pages\n/);
	assert.match(rootBoth.vercel, /"destination": "https:\/\/statesu\.com\/public\/blogs\/burak\/pages"/);
	assert.match(rootBoth.netlify, /^\/ https:\/\/statesu\.com\/public\/blogs\/burak\/pages 200/m);
	assert.equal(rootBoth.previewUrl, 'https://statesu.com/public/blogs/burak/pages');

	// Split non-root base_path (/posts) and index_path (/news): forwards both /news + /news/sitemap.xml AND /posts.
	const split = proxySnippets('writing', { base_path: '/posts', index_path: '/news' }, 'https://statesu.com');
	assert.match(split.nginx, /location = \/news \{/);
	assert.match(split.nginx, /location = \/news\/sitemap\.xml \{/);
	assert.match(split.nginx, /location \/posts\/ \{/);
	assert.match(split.caddy, /handle \/news \{/);
	assert.match(split.caddy, /handle \/news\/sitemap\.xml \{/);
	assert.match(split.caddy, /@statesu_pages path \/posts \/posts\/\*/);
	assert.doesNotMatch(split.caddy, /handle \/posts\*/);
	assert.match(split.vercel, /"source": "\/news"/);
	assert.match(split.vercel, /"source": "\/news\/sitemap\.xml"/);
	assert.match(split.vercel, /"source": "\/posts\/:path\*"/);
	assert.match(split.netlify, /\/news https:\/\/statesu\.com\/public\/blogs\/writing\/pages\/news 200/);
	assert.match(split.netlify, /\/news\/sitemap\.xml https:\/\/statesu\.com\/public\/blogs\/writing\/pages\/news\/sitemap\.xml 200/);
	assert.match(split.netlify, /\/posts\/\* https:\/\/statesu\.com\/public\/blogs\/writing\/pages\/posts\/:splat 200/);
});

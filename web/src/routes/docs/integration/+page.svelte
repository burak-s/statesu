<script>
	import Message from '#lib/components/Message.svelte';
	import Seo from '#lib/components/Seo.svelte';
	import Terminal from '#lib/components/Terminal.svelte';
	import { useI18n } from '#lib/i18n/index.svelte.js';

	const { t } = useI18n();
	const exampleLabel = $derived(t('integration.codeExample'));
	const noRebuilds = $derived(t('integration.noRebuilds'));
	const astroTitle = $derived(t('integration.astroTitle'));
	const embedScript = '/embed/v2.js';
	const postList = 'GET /public/blogs/{blog}/posts';

	const overrides = $derived(`/* ${t('integration.overrideComment')} */
#statesu-post {
  --statesu-text-color: #171717;
  --statesu-background-color: #ffffff;
  --statesu-link-color: #7c3aed;
  --statesu-muted-color: #6e6e6e;
  --statesu-border-color: #dddddd;
  --statesu-font-family: Georgia, serif;
  --statesu-body-size: 1.05rem;
  --statesu-heading-size: 1.7em;
  --statesu-line-height: 1.75;
  --statesu-max-width: 720px;
  --statesu-padding: 24px;
  --statesu-spacing: 16px;
  --statesu-border-width: 1px;
  --statesu-corner-radius: 12px;
}`);

	const nextjsRecipe = $derived(`// app/blog/[slug]/page.tsx (Next.js App Router — ${noRebuilds})
import { notFound } from 'next/navigation';

const API = 'https://statesu.com/public/blogs/writing-desk';

async function getPost(slug: string) {
  const res = await fetch(\`\${API}/posts/\${encodeURIComponent(slug)}\`, {
    next: { revalidate: 60 }
  });
  if (res.status === 404) return null;
  if (!res.ok) throw new Error('Failed to load post');
  return res.json();
}

export async function generateMetadata({ params }: { params: Promise<{ slug: string }> }) {
  const post = await getPost((await params).slug);
  if (!post) return {};
  return {
    title: post.title,
    description: post.excerpt,
    openGraph: post.cover_image ? { images: [post.cover_image] } : undefined
  };
}

export default async function PostPage({ params }: { params: Promise<{ slug: string }> }) {
  const post = await getPost((await params).slug);
  if (!post) notFound();
  return (
    <article>
      <h1>{post.title}</h1>
      <div dangerouslySetInnerHTML={{ __html: post.content_html }} />
    </article>
  );
}`);

	const astroRecipe = $derived(`---
// src/pages/blog/[slug].astro (${astroTitle} — ${noRebuilds})
export const prerender = false;

const res = await fetch(
  \`https://statesu.com/public/blogs/writing-desk/posts/\${encodeURIComponent(Astro.params.slug ?? '')}\`
);
if (res.status === 404) return new Response('Not Found', { status: 404 });
const post = await res.json();
Astro.response.headers.set('Cache-Control', 'public, s-maxage=60, stale-while-revalidate=300');
---
<article>
  <h1>{post.title}</h1>
  <div set:html={post.content_html} />
</article>`);

	const tanstackRecipe = $derived(`// src/routes/blog.$slug.tsx (TanStack Start — ${noRebuilds})
import { createFileRoute, notFound } from '@tanstack/react-router';

export const Route = createFileRoute('/blog/$slug')({
  loader: async ({ params }) => {
    const res = await fetch(
      \`https://statesu.com/public/blogs/writing-desk/posts/\${encodeURIComponent(params.slug)}\`
    );
    if (res.status === 404) throw notFound();
    return res.json();
  },
  head: ({ loaderData }) => ({
    meta: [
      { title: loaderData.title },
      { name: 'description', content: loaderData.excerpt }
    ]
  }),
  component: () => {
    const post = Route.useLoaderData();
    return (
      <article>
        <h1>{post.title}</h1>
        <div dangerouslySetInnerHTML={{ __html: post.content_html }} />
      </article>
    );
  }
});`);

	const sveltekitRecipe = $derived(`// src/routes/blog/[slug]/+page.server.ts (SvelteKit — ${noRebuilds})
import { error } from '@sveltejs/kit';

export async function load({ params, fetch, setHeaders }) {
  const res = await fetch(
    \`https://statesu.com/public/blogs/writing-desk/posts/\${encodeURIComponent(params.slug)}\`
  );
  if (res.status === 404) error(404, 'Not found');
  setHeaders({ 'cache-control': 'public, max-age=60, stale-while-revalidate=300' });
  return { post: await res.json() };
}
// ${t('integration.svelteViewComment')}: <h1>{data.post.title}</h1> {@html data.post.content_html}`);

	const nginxProxy = $derived(`# ${t('integration.nginxComment')}
location = /blog {
    proxy_pass https://statesu.com/public/blogs/writing-desk/pages/blog;
    proxy_ssl_server_name on;
}

location /blog/ {
    proxy_pass https://statesu.com/public/blogs/writing-desk/pages/blog/;
    proxy_ssl_server_name on;
}`);

	const nginxRootProxy = $derived(`# ${t('integration.nginxRootComment')}
location = /blog {
    proxy_pass https://statesu.com/public/blogs/writing-desk/pages/blog;
    proxy_ssl_server_name on;
}

location = /blog/sitemap.xml {
    proxy_pass https://statesu.com/public/blogs/writing-desk/pages/blog/sitemap.xml;
    proxy_ssl_server_name on;
}

location ~ "^/[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$" {
    try_files $uri @statesu_blog;
}

location @statesu_blog {
    proxy_pass https://statesu.com/public/blogs/writing-desk/pages$uri;
    proxy_ssl_server_name on;
    proxy_intercept_errors on; # ${t('integration.nginxNotFoundComment')}
}`);

	const otherProxies = `# Caddyfile
@statesu_pages path /blog /blog/*
handle @statesu_pages {
    rewrite * /public/blogs/writing-desk/pages{uri}
    reverse_proxy https://statesu.com
}

# vercel.json
{
  "rewrites": [
    { "source": "/blog", "destination": "https://statesu.com/public/blogs/writing-desk/pages/blog" },
    { "source": "/blog/:path*", "destination": "https://statesu.com/public/blogs/writing-desk/pages/blog/:path*" }
  ]
}

# Netlify _redirects
/blog   https://statesu.com/public/blogs/writing-desk/pages/blog 200
/blog/* https://statesu.com/public/blogs/writing-desk/pages/blog/:splat 200`;
</script>

{#snippet zeroRebuilds()}<strong>{noRebuilds}</strong>{/snippet}
{#snippet ssrPages()}<strong>{t('SSR Pages')}</strong>{/snippet}
{#snippet dashboard()}<a href="/dashboard">{t('Dashboard')}</a>{/snippet}
{#snippet appearance()}<strong>{t('Embed appearance')}</strong>{/snippet}

<Seo title={t('integration.heading')} description={t('integration.description')} path="/docs/integration" type="article" />

<section class="intro">
	<p class="eyebrow">{t('Web integration')}</p>
	<h1>{t('integration.heading')}</h1>
	<p class="lead"><Message id="integration.lead" parts={{ zeroRebuilds }} /></p>
	<ul>
		<li><strong>{t('integration.frameworkQuestion')}</strong> <a href="#ssr-frameworks"><Message id="integration.frameworkAnswer" codes={{ html: 'content_html' }} /></a></li>
		<li><strong>{t('integration.proxyQuestion')}</strong> <a href="#reverse-proxy">{t('integration.proxyAnswer')}</a></li>
		<li><strong>{t('integration.embedQuestion')}</strong> <a href="#embed"><Message id="integration.embedAnswer" codes={{ script: embedScript }} /></a></li>
	</ul>
</section>

<section id="ssr-frameworks">
	<h2>{t('integration.frameworkHeading')}</h2>
	<p><Message id="integration.frameworkIntro" codes={{
		parser: 'pulldown-cmark', sanitizer: 'ammonia', html: 'content_html', excerpt: 'excerpt', cover: 'cover_image',
		variants: 'srcset', endpoint: `${postList}/{slug}`, etag: 'ETag', cache: 'Cache-Control: public, max-age=60, stale-while-revalidate=300'
	}} /></p>

	<h3>Next.js (App Router)</h3>
	<Terminal code={nextjsRecipe} language="typescript" {exampleLabel} />

	<h3>{astroTitle}</h3>
	<Terminal code={astroRecipe} language="astro" {exampleLabel} />

	<h3>TanStack Start</h3>
	<Terminal code={tanstackRecipe} language="typescript" {exampleLabel} />

	<h3>SvelteKit</h3>
	<Terminal code={sveltekitRecipe} language="typescript" {exampleLabel} />

	<p><Message id="integration.frameworkIndex" codes={{
		endpoint: postList, slug: 'slug', title: 'title', date: 'published_at', excerpt: 'excerpt', cover: 'cover_image',
		query: '?include=html', html: 'content_html'
	}} /></p>
</section>

<section id="search">
	<h2 id="reverse-proxy">{t('integration.proxyHeading')}</h2>
	<p><Message id="integration.proxySetup" parts={{ ssrPages, dashboard }} codes={{
		command: 'stscli blog pages set --file pages.json', origin: 'site_origin'
	}} /></p>
	<p><Message id="integration.proxyOutput" codes={{
		schema: 'BlogPosting', missing: '404', etag: 'ETag', unchanged: '304', sitemap: 'sitemap.xml', endpoint: '/public/blogs/{blog}/pages/...'
	}} /></p>

	<h3><Message id="integration.nginxHeading" codes={{ path: '/blog' }} /></h3>
	<Terminal code={nginxProxy} language="nginx" {exampleLabel} />

	<h3><Message id="integration.nginxRootHeading" codes={{ example: '/hello-world', index: '/blog' }} /></h3>
	<p><Message id="integration.nginxRootSetup" codes={{
		base: 'base_path: "/"', index: 'index_path: "/blog"', excluded: 'excluded_slugs', example: '["about", "notes"]'
	}} /></p>
	<Terminal code={nginxRootProxy} language="nginx" {exampleLabel} />

	<h3>{t('integration.otherProxies')}</h3>
	<Terminal code={otherProxies} language="text" {exampleLabel} />

	<p><Message id="integration.proxyStylesheet" codes={{
		field: 'stylesheet_url', example: '/assets/blog.css', variable: '--statesu-*', sitemap: 'https://example.com/blog/sitemap.xml'
	}} /></p>
</section>

<section id="embed">
	<h2><Message id="integration.embedHeading" codes={{ script: embedScript }} /></h2>
	<p><Message id="integration.embedSetup" codes={{ origin: 'https://example.com' }} /></p>
	<Terminal code={'<div id="statesu-post"></div>\n<script defer\n  src="https://statesu.com/embed/v2.js"\n  data-blog="writing-desk"\n  data-base-path="/blog"\n  data-target="statesu-post"></script>'} language="html" {exampleLabel} />
	<p><Message id="integration.embedRouting" codes={{ path: '/blog/hello-world', slug: 'hello-world' }} /></p>
	<p><Message id="integration.embedModes" codes={{
		fixed: 'data-post="guncel"', latest: 'data-mode="latest"', hide: 'data-hide-title', feed: 'data-mode="feed"'
	}} /></p>
	<p><Message id="integration.embedRendering" codes={{
		script: embedScript, width: '![Alt](url){width=640}', lightbox: 'data-lightbox="off"'
	}} /></p>
	<p><Message id="integration.embedFallback" codes={{ path: '/blog/*' }} /></p>
	<Terminal code={'# Netlify _redirects\n/blog/*      /blog.html   200\n\n# vercel.json\n{ "rewrites": [{ "source": "/blog/:path*", "destination": "/blog.html" }] }\n\n# Nginx\nlocation /blog/ {\n    try_files $uri /blog.html;\n}'} language="text" {exampleLabel} />
</section>

<section>
	<h2>{t('integration.styleHeading')}</h2>
	<p><Message id="integration.styleSetup" parts={{ appearance }} codes={{ script: embedScript }} /></p>
	<p>{t('integration.styleFonts')}</p>
	<Terminal code={overrides} language="css" {exampleLabel} />
	<p><Message id="integration.stylePrecedence" codes={{
		endpoint: 'POST/GET /blogs/{blogID}/appearance/variants', command: 'stscli blog appearance'
	}} /></p>
</section>

<section>
	<h2>{t('integration.securityHeading')}</h2>
	<ul>
		<li>{t('integration.securityPublic')}</li>
		<li><Message id="integration.securitySanitization" codes={{ html: 'content_html', http: 'http:', https: 'https:' }} /></li>
		<li><Message id="integration.securityProxy" codes={{
			policy: "default-src 'none'", origin: 'site_origin', host: 'Host', forwarded: 'X-Forwarded-Host'
		}} /></li>
		<li><Message id="integration.securityEmbed" codes={{ script: embedScript, scripts: 'script-src', connect: 'connect-src' }} /></li>
	</ul>
</section>

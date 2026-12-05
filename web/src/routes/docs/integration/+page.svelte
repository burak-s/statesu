<script>
	import Seo from '#lib/components/Seo.svelte';
	import Terminal from '#lib/components/Terminal.svelte';

	const overrides = `/* The website always wins over the saved appearance. */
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
}`;

	const nextjsRecipe = `// app/blog/[slug]/page.tsx (Next.js App Router — zero rebuilds)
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
}`;

	const astroRecipe = `---
// src/pages/blog/[slug].astro (Astro Hybrid — zero rebuilds)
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
</article>`;

	const tanstackRecipe = `// src/routes/blog.$slug.tsx (TanStack Start — zero rebuilds)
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
});`;

	const sveltekitRecipe = `// src/routes/blog/[slug]/+page.server.ts (SvelteKit — zero rebuilds)
import { error } from '@sveltejs/kit';

export async function load({ params, fetch, setHeaders }) {
  const res = await fetch(
    \`https://statesu.com/public/blogs/writing-desk/posts/\${encodeURIComponent(params.slug)}\`
  );
  if (res.status === 404) error(404, 'Not found');
  setHeaders({ 'cache-control': 'public, max-age=60, stale-while-revalidate=300' });
  return { post: await res.json() };
}
// In +page.svelte: <h1>{data.post.title}</h1> {@html data.post.content_html}`;

	const nginxProxy = `# Standard /blog setup — zero rebuilds, no Node.js server
location = /blog {
    proxy_pass https://statesu.com/public/blogs/writing-desk/pages/blog;
    proxy_ssl_server_name on;
}

location /blog/ {
    proxy_pass https://statesu.com/public/blogs/writing-desk/pages/blog/;
    proxy_ssl_server_name on;
}`;

	const nginxRootProxy = `# Root-level post URLs (/:slug) with index & sitemap at /blog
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
    proxy_intercept_errors on; # let Nginx render your site's own 404 page
}`;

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

<Seo
	title="How to Add a Blog to an Existing Website"
	description="Keep your existing site with zero rebuilds. Fetch sanitized SSR HTML from the JSON API in Next.js, Astro, TanStack Start or SvelteKit, reverse-proxy complete SSR pages on static hosts, or drop in /embed/v2.js."
	path="/docs/integration"
	type="article"
/>

<section class="intro">
	<p class="eyebrow">Web integration</p>
	<h1>How to add a blog to your existing website</h1>
	<p class="lead">Keep your homepage, host, and deploy pipeline. Publish in Statesu and go live immediately with <strong>zero website rebuilds</strong> and no extra Node.js server.</p>
	<ul>
		<li><strong>Using Next.js, Astro, TanStack Start, or SvelteKit?</strong> <a href="#ssr-frameworks">Fetch sanitized <code>content_html</code> directly from the public JSON API.</a></li>
		<li><strong>Hosting a static site on Nginx, Caddy, Vercel, or Netlify?</strong> <a href="#reverse-proxy">Reverse-proxy Statesu's built-in Rust SSR pages and sitemap.</a></li>
		<li><strong>Want a 5-line drop-in script?</strong> <a href="#embed">Use <code>/embed/v2.js</code> with saved appearance styling.</a></li>
	</ul>
</section>

<section id="ssr-frameworks">
	<h2>Option 1: SSR frameworks (Next.js, Astro, TanStack Start, SvelteKit)</h2>
	<p>Statesu renders and sanitizes Markdown on the server (using pure-Rust <code>pulldown-cmark</code> + <code>ammonia</code>) and ships <code>content_html</code>, plain-text <code>excerpt</code>, optional <code>cover_image</code>, and responsive <code>srcset</code> images directly on <code>GET /public/blogs/&#123;blog&#125;/posts/&#123;slug&#125;</code>. Server-side fetches need no token, no CORS setup, and no Markdown library in your app. Responses include weak <code>ETag</code> and <code>Cache-Control: public, max-age=60, stale-while-revalidate=300</code>.</p>

	<h3>Next.js (App Router)</h3>
	<Terminal code={nextjsRecipe} language="typescript" />

	<h3>Astro (Hybrid SSR)</h3>
	<Terminal code={astroRecipe} language="astro" />

	<h3>TanStack Start</h3>
	<Terminal code={tanstackRecipe} language="typescript" />

	<h3>SvelteKit</h3>
	<Terminal code={sveltekitRecipe} language="typescript" />

	<p>For a blog index or sitemap route, fetch <code>GET /public/blogs/&#123;blog&#125;/posts</code> (every item includes <code>slug</code>, <code>title</code>, <code>published_at</code>, <code>excerpt</code>, and optional <code>cover_image</code>; pass <code>?include=html</code> if you also want <code>content_html</code> in listings).</p>
</section>

<section id="search">
	<h2 id="reverse-proxy">Option 2: Static sites via reverse proxy (SEO with zero Node.js server)</h2>
	<p>If your site is static HTML served by Nginx, Caddy, Vercel, or Netlify, you do not need a separate Node.js server or static rebuild hooks. Enable <strong>SSR Pages</strong> in the <a href="/dashboard">dashboard</a> (or via <code>stscli blog pages set --file pages.json</code>) with your canonical <code>site_origin</code>, paths, language, navigation links, and optional custom stylesheet URL.</p>
	<p>Statesu's Rust server renders complete, SEO-ready HTML (canonical URLs, OpenGraph, Twitter Cards, <code>BlogPosting</code> JSON-LD, your saved appearance CSS, real HTTP <code>404</code>s, <code>ETag</code>/<code>304</code>, and <code>sitemap.xml</code>) under <code>/public/blogs/&#123;blog&#125;/pages/...</code> with a strict script-free Content-Security-Policy.</p>

	<h3>Nginx (<code>/blog</code> prefix)</h3>
	<Terminal code={nginxProxy} language="nginx" />

	<h3>Nginx (root-level post URLs like <code>/hello-world</code>, index at <code>/blog</code>)</h3>
	<p>Set <code>base_path: "/"</code>, <code>index_path: "/blog"</code>, and list your static single-segment pages in <code>excluded_slugs</code> (e.g. <code>["about", "notes"]</code>) so they never clash with posts:</p>
	<Terminal code={nginxRootProxy} language="nginx" />

	<h3>Caddy, Vercel, and Netlify</h3>
	<Terminal code={otherProxies} language="text" />

	<p>Want your site's own CSS to override Statesu's base styles? Set <code>stylesheet_url</code> (for example <code>/assets/blog.css</code>) in SSR Page Settings. Statesu emits your saved appearance tokens first and loads your stylesheet after them so any <code>--statesu-*</code> variable or CSS selector wins cleanly. Submit <code>https://example.com/blog/sitemap.xml</code> to search engines.</p>
</section>

<section id="embed">
	<h2>Option 3: Drop-in embed (<code>/embed/v2.js</code>)</h2>
	<p>Need a quick client-side embed on any page (or homepage announcements without proxy rules)? First add your website's origin (such as <code>https://example.com</code>) in dashboard Settings, then paste the snippet:</p>
	<Terminal code={'<div id="statesu-post"></div>\n<script defer\n  src="https://statesu.com/embed/v2.js"\n  data-blog="writing-desk"\n  data-base-path="/blog"\n  data-target="statesu-post"></script>'} language="html" />
	<p><code>/blog/hello-world</code> displays the published post with slug <code>hello-world</code>. Future posts work the same way; no per-post code changes. Use one embed per page.</p>
	<p>For a fixed announcement on your homepage, add <code>data-post="guncel"</code>. To show only the newest post body, use <code>data-mode="latest"</code> with <code>data-hide-title</code>. For a paginated archive, use <code>data-mode="feed"</code> with <code>data-hide-title</code>.</p>
	<p><code>/embed/v2.js</code> renders inside a shadow DOM, loads responsive media variants, supports <code>![Alt](url)&#123;width=640&#125;</code> width pins, offers click-to-zoom lightbox (disable with <code>data-lightbox="off"</code>), and applies your saved appearance automatically.</p>
	<p>Route unknown URLs under <code>/blog/*</code> to your embed template if you use URL-based routing:</p>
	<Terminal code={'# Netlify _redirects\n/blog/*      /blog.html   200\n\n# vercel.json\n{ "rewrites": [{ "source": "/blog/:path*", "destination": "/blog.html" }] }\n\n# Nginx\nlocation /blog/ {\n    try_files $uri /blog.html;\n}'} language="text" />
</section>

<section>
	<h2>Style once: saved appearance &amp; CSS overrides</h2>
	<p>In the dashboard, open your blog's settings and use <strong>Embed appearance</strong>: pick a preset or edit typed tokens (colors, typography, layout, decoration, and Markdown elements) against a live preview. The same saved appearance applies to both <code>/embed/v2.js</code> and SSR Pages.</p>
	<p>Font families are inherited from your website's CSS (or the browser default). Override any token with CSS custom properties:</p>
	<Terminal code={overrides} language="css" />
	<p>Precedence, strongest first: your website's CSS → the blog's saved appearance → built-in defaults. Manage saved appearance variants via <code>POST/GET /blogs/&#123;blogID&#125;/appearance/variants</code> or <code>stscli blog appearance</code>.</p>
</section>

<section>
	<h2>Security and rendering</h2>
	<ul>
		<li>Published posts are public. Never publish secrets or expose a personal access token in browser code.</li>
		<li>Raw HTML in Markdown is always dropped before sanitization. <code>content_html</code> and SSR pages are scrubbed through a strict tag/attribute allowlist restricted to <code>http:</code> and <code>https:</code> URLs.</li>
		<li>SSR Pages enforce a script-free Content-Security-Policy (<code>default-src 'none'</code>) and derive all canonical URLs strictly from your saved <code>site_origin</code> (incoming <code>Host</code> and <code>X-Forwarded-Host</code> headers are ignored).</li>
		<li>If you use <code>/embed/v2.js</code> on a site with a Content-Security-Policy, allow your Statesu origin in both <code>script-src</code> and <code>connect-src</code>.</li>
	</ul>
</section>

<script>
	import Message from '#lib/components/Message.svelte';
	import Seo from '#lib/components/Seo.svelte';
	import Terminal from '#lib/components/Terminal.svelte';
	import { useI18n } from '#lib/i18n/index.svelte.js';

	const { t } = useI18n();
	const exampleLabel = $derived(t('Code example'));
	const endpoints = [
		['GET', '/blogs', 'api.listBlogs'],
		['POST', '/blogs', 'api.createBlog'],
		['PATCH', '/blogs/{blogID}', 'api.renameBlog'],
		['PUT', '/blogs/{blogID}/origins', 'api.replaceOrigins'],
		['PUT', '/blogs/{blogID}/appearance', 'api.replaceAppearance'],
		['PUT', '/blogs/{blogID}/pages', 'api.replacePages'],
		['GET', '/blogs/{blogID}/posts', 'api.listPosts'],
		['POST', '/blogs/{blogID}/posts', 'api.createPost'],
		['GET', '/blogs/{blogID}/posts/{postID}', 'api.getPost'],
		['PATCH', '/blogs/{blogID}/posts/{postID}', 'api.editPost'],
		['DELETE', '/blogs/{blogID}/posts/{postID}', 'api.deletePost'],
		['POST', '/blogs/{blogID}/media', 'api.uploadImage'],
		['GET', '/blogs/{blogID}/media', 'api.listMedia'],
		['DELETE', '/blogs/{blogID}/media/{mediaID}', 'api.deleteMedia'],
		['GET/POST', '/blogs/{blogID}/storage-connections', 'api.manageBuckets'],
		['PUT', '/blogs/{blogID}/media-storage', 'api.chooseStorage']
	];
	const publicEndpoints = [
		['/public/blogs/{blogSlug}', 'api.publicBlog'],
		['/public/blogs/{blogSlug}/posts', 'api.publicPosts'],
		['/public/blogs/{blogSlug}/posts/{postSlug}', 'api.publicPost'],
		['/public/blogs/{blogSlug}/pages[/{*path}]', 'api.publicPages']
	];
	const accountEndpoints = [
		['GET', '/auth/export/posts', 'api.exportPosts'],
		['POST', '/auth/export/account', 'api.exportAccount'],
		['POST', '/auth/account/delete', 'api.deleteAccount'],
		['POST', '/auth/account/deletion-status', 'api.deletionStatus']
	];
	const setup = `API=https://statesu.com
read -r -s -p 'API token: ' TOKEN && echo`;
	const create = `curl --fail-with-body -sS "$API/blogs" \\
  -H "Authorization: Bearer $TOKEN" \\
  -H 'Content-Type: application/json' \\
  --data-binary '{"name":"Writing desk","slug":"writing-desk"}'`;
	const publish = $derived(`# ${t('api.publishComment')}
curl --fail-with-body -sS "$API/blogs/BLOG_ID/posts" \\
  -H "Authorization: Bearer $TOKEN" \\
  -H 'Content-Type: application/json' \\
  --data-binary '{"slug":"hello-world","title":"Hello world","content_markdown":"# Hello","status":"published"}'`);
	const uploadMedia = $derived(`# ${t('api.uploadComment')}
curl --fail-with-body -sS "$API/blogs/BLOG_ID/media" \\
  -H "Authorization: Bearer $TOKEN" \\
  -H 'Content-Type: image/webp' \\
  --data-binary @photo.webp`);
</script>

{#snippet cli()}<a href="/docs/cli">CLI</a>{/snippet}
{#snippet dashboard()}<a href="/dashboard">{t('Dashboard')}</a>{/snippet}
{#snippet tokens()}<strong>{t('API tokens')}</strong>{/snippet}
{#snippet integration()}<a href="/docs/integration">{t('Web integration')}</a>{/snippet}
{#snippet data()}<strong>{t('Data')}</strong>{/snippet}

<Seo title={t('api.heading')} description={t('api.description')} path="/docs/api" type="article" />

<section class="intro">
	<p class="eyebrow">{t('api.eyebrow')}</p>
	<h1>{t('api.heading')}</h1>
	<p class="lead"><Message id="api.lead" parts={{ cli }} /></p>
</section>

<section>
	<h2>{t('api.authHeading')}</h2>
	<p><Message id="api.authSetup" parts={{ dashboard, tokens }} codes={{ url: 'https://statesu.com' }} /></p>
	<p><Message id="api.authHeaders" codes={{ bearer: 'Authorization: Bearer $TOKEN', json: 'Content-Type: application/json' }} /></p>
	<Terminal code={setup} {exampleLabel} />
	<p><Message id="api.authSessions" codes={{ auth: '/auth' }} /></p>
</section>

<section>
	<h2>{t('api.publishHeading')}</h2>
	<p>{t('api.keepBlogId')}</p>
	<Terminal code={create} {exampleLabel} />
	<Terminal code={publish} {exampleLabel} />
	<p><Message id="api.postLimits" codes={{ status: 'status' }} /></p>

	<h3>{t('api.scheduleHeading')}</h3>
	<p><Message id="api.schedule" codes={{
		field: 'scheduled_at', max: '253402214399', draft: 'status: "draft"', published: 'status: "published"'
	}} /></p>
	<p><Message id="api.schedulePatch" codes={{
		field: 'scheduled_at', cancel: '{"scheduled_at":null}', publish: '{"status":"published"}', recorded: 'published_at'
	}} /></p>
	<p><Message id="api.guardDraft" codes={{
		guard: '{"if_draft":true}', conflict: '409', withdraw: '{"status":"draft","scheduled_at":null}'
	}} /></p>
</section>

<section>
	<h2>{t('api.managementHeading')}</h2>
	<p><Message id="api.managementAccess" codes={{ query: '?page=1&size=20' }} /></p>
	<div class="table-scroll">
		<table>
			<thead><tr><th>{t('api.methodHeader')}</th><th>{t('api.purposeHeader')}</th></tr></thead>
			<tbody>
				{#each endpoints as [method, path, purpose]}
					<tr><td><code>{method} {path}</code></td><td>{t(purpose)}</td></tr>
				{/each}
			</tbody>
		</table>
	</div>
	<p><Message id="api.originsGuide" parts={{ integration }} codes={{ body: '{"origins":["https://example.com"]}' }} /></p>
	<p><Message id="api.appearanceAccess" codes={{ get: 'GET /blogs', put: 'PUT /blogs/{blogID}/appearance' }} /></p>
	<Terminal code={'{\n  "embed_appearance": {\n    "version": 1,\n    "markdown": {\n      "code_background": "#f3f4f6",\n      "code_padding": 16,\n      "quote_border_width": 3,\n      "table_cell_padding": 8\n    }\n  }\n}'} language="json" {exampleLabel} />
	<p><Message id="api.appearanceBody" parts={{ integration }} codes={{
		body: '{"embed_appearance":{"version":1,…}}', clear: '{"embed_appearance":null}', field: 'embed_appearance'
	}} /></p>
</section>

<section>
	<h2>{t('api.mediaHeading')}</h2>
	<p>{t('api.mediaUpload')}</p>
	<Terminal code={uploadMedia} {exampleLabel} />
	<p>{t('api.mediaLimits')}</p>
	<h3>{t('api.bucketHeading')}</h3>
	<p>{t('api.bucketSetup')}</p>
</section>

<section>
	<h2>{t('api.publicHeading')}</h2>
	<p>{t('api.publicAccess')}</p>
	<div class="table-scroll">
		<table>
			<thead><tr><th>{t('api.getHeader')}</th><th>{t('api.purposeHeader')}</th></tr></thead>
			<tbody>
				{#each publicEndpoints as [path, purpose]}
					<tr><td><code>{path}</code></td><td>{t(purpose)}</td></tr>
				{/each}
			</tbody>
		</table>
	</div>
	<Terminal code={'curl --fail-with-body -sS \\\n  https://statesu.com/public/blogs/writing-desk/posts/hello-world'} {exampleLabel} />
	<p><Message id="api.publicCaching" codes={{
		etag: 'ETag', conditional: 'If-None-Match', unchanged: '304 Not Modified', cache: 'Cache-Control: public, max-age=60, stale-while-revalidate=300'
	}} /></p>
	<p><Message id="api.publicFields" codes={{
		html: 'content_html', excerpt: 'excerpt', cover: 'cover_image', markdown: 'content_markdown', media: 'media', query: '?include=html', appearance: 'embed_appearance'
	}} /></p>
	<p><Message id="api.publicProxy" parts={{ integration }} codes={{
		put: 'PUT /blogs/{blogID}/pages', get: 'GET', head: 'HEAD', pages: '/public/blogs/{blogSlug}/pages/...', sitemap: 'sitemap.xml'
	}} /></p>
</section>

<section>
	<h2>{t('api.accountHeading')}</h2>
	<p><Message id="api.accountAccess" parts={{ data }} codes={{ auth: '/auth' }} /></p>
	<div class="table-scroll">
		<table>
			<thead><tr><th>{t('api.methodHeader')}</th><th>{t('api.purposeHeader')}</th></tr></thead>
			<tbody>
				{#each accountEndpoints as [method, path, purpose]}
					<tr><td><code>{method} {path}</code></td><td>{t(purpose)}</td></tr>
				{/each}
			</tbody>
		</table>
	</div>
	<h3>{t('api.markdownHeading')}</h3>
	<p><Message id="api.markdownExport" codes={{
		get: 'GET /auth/export/posts', zip: 'statesu-posts.zip', path: '{blogSlug}/{postSlug}.md'
	}} /></p>
	<p><Message id="api.markdownImport" codes={{ md: '.md', markdown: '.markdown', limited: '429' }} /></p>
	<h3>{t('api.accountExportHeading')}</h3>
	<p><Message id="api.accountExport" codes={{
		post: 'POST /auth/export/account', password: '{"password":"…"}', zip: 'statesu-account.zip'
	}} /></p>
	<p><Message id="api.exportLimits" codes={{ type: 'application/zip', limited: '429', busy: '503', size: '413' }} /></p>
	<h3>{t('api.deletionHeading')}</h3>
	<p><Message id="api.deletionRequest" codes={{
		post: 'POST /auth/account/delete', option: 'delete_custom_bucket_media', enabled: 'true', public: '/public/', accepted: '202 Accepted', receipt: 'su_del_…'
	}} /></p>
	<p>{t('api.deletionCleanup')}</p>
	<p><Message id="api.deletionR2" codes={{ keep: '"delete_custom_bucket_media": false', incomplete: 'external_cleanup_incomplete: true' }} /></p>
	<p><Message id="api.deletionProgress" codes={{
		post: 'POST /auth/account/deletion-status', body: '{"receipt":"su_del_…"}', pending: 'pending', attention: 'needs_attention', complete: 'complete', incomplete: 'external_cleanup_incomplete: true'
	}} /></p>
</section>

<section>
	<h2>{t('api.errorsHeading')}</h2>
	<Terminal code={'{"error":"slug already in use"}'} language="json" {exampleLabel} />
	<ul>
		<li><strong>400 / 413 / 415:</strong> {t('api.errorInput')}</li>
		<li><strong>401 / 403:</strong> {t('api.errorAuth')}</li>
		<li><strong>404 / 409:</strong> {t('api.errorConflict')}</li>
		<li><strong>429:</strong> <Message id="api.errorRate" codes={{ retry: 'Retry-After' }} /></li>
		<li><strong>500 / 503:</strong> {t('api.errorUnavailable')}</li>
	</ul>
	<p>{t('api.removal')}</p>
</section>

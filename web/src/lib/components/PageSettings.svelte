<script>
	import { buildPageSettingsPayload, proxySnippets } from '#lib/pages.js';
	import { useI18n } from '#lib/i18n/index.svelte.js';
	import Message from './Message.svelte';

	const { t } = useI18n();

	/**
	 * `blog` — selected blog object (with optional `page_settings`);
	 * `save` — async (payload | null) => string | null.
	 */
	let { blog, save } = $props();

	let formBlogId = $state('');
	let siteOrigin = $state('');
	let basePath = $state('/blog');
	let indexPath = $state('');
	let lang = $state('en');
	let title = $state('');
	let description = $state('');
	let excludedSlugs = $state('');
	let stylesheetUrl = $state('');
	let authorName = $state('');
	let authorUrl = $state('');
	/** @type {{ label: string, href: string }[]} */
	let navLinks = $state([]);

	let saving = $state(false);
	let error = $state('');
	let notice = $state('');
	let proxyTab = $state('nginx');
	let copied = $state(false);

	$effect(() => {
		if (!blog || blog.id === formBlogId) return;
		formBlogId = blog.id;
		const ps = blog.page_settings;
		siteOrigin = ps?.site_origin ?? (blog.origins?.[0] ?? '');
		basePath = ps?.base_path ?? '/blog';
		indexPath = ps?.index_path ?? '';
		lang = ps?.lang ?? 'en';
		title = ps?.title ?? '';
		description = ps?.description ?? '';
		excludedSlugs = (ps?.excluded_slugs ?? []).join(', ');
		stylesheetUrl = ps?.stylesheet_url ?? '';
		authorName = ps?.author_name ?? '';
		authorUrl = ps?.author_url ?? '';
		navLinks = (ps?.nav_links ?? []).map((item) => ({ ...item }));
		error = '';
		notice = '';
	});

	let apiOrigin = $derived(
		typeof window !== 'undefined' && window.location?.origin
			? window.location.origin
			: 'https://statesu.com'
	);

	let snippets = $derived(
		proxySnippets(
			blog?.slug ?? 'your-blog',
			{ base_path: basePath, index_path: indexPath || null },
			apiOrigin
		)
	);

	function addNavLink() {
		if (navLinks.length >= 12) return;
		navLinks = [...navLinks, { label: '', href: '' }];
	}

	/** @param {number} index */
	function removeNavLink(index) {
		navLinks = navLinks.filter((_, i) => i !== index);
	}

	/** @param {SubmitEvent} event */
	async function handleSave(event) {
		event.preventDefault();
		error = '';
		notice = '';
		const { payload, error: validationError } = buildPageSettingsPayload({
			site_origin: siteOrigin,
			base_path: basePath,
			index_path: indexPath,
			lang,
			title,
			description,
			excluded_slugs: excludedSlugs,
			stylesheet_url: stylesheetUrl,
			author_name: authorName,
			author_url: authorUrl,
			nav_links: navLinks
		});
		if (validationError) {
			error = validationError;
			return;
		}
		saving = true;
		try {
			const result = await save(payload);
			if (result) {
				error = result;
			} else {
				notice = 'SSR page settings saved.';
			}
		} finally {
			saving = false;
		}
	}

	async function handleClear() {
		error = '';
		notice = '';
		saving = true;
		try {
			const result = await save(null);
			if (result) {
				error = result;
			} else {
				notice = 'SSR pages disabled for this blog.';
			}
		} finally {
			saving = false;
		}
	}

	async function copySnippet() {
		const text = snippets[proxyTab];
		try {
			await navigator.clipboard.writeText(text);
			copied = true;
			setTimeout(() => (copied = false), 1800);
		} catch {
			copied = false;
		}
	}
</script>

{#snippet sitemapCode()}<code>sitemap.xml</code>{/snippet}

<div class="pages-settings">
	<div class="pages-head">
		<div>
			<h2>{t('SSR Pages (Reverse Proxy)')}</h2>
			<p class="hint">
				<Message
					id={'Serve complete SEO-ready HTML and {sitemap} straight from Statesu with zero rebuilds and no separate Node.js server.'}
					parts={{ sitemap: sitemapCode }}
				/>
			</p>
		</div>
		{#if blog?.page_settings}
			<a class="preview-link" href={snippets.previewUrl} target="_blank" rel="noopener noreferrer">
				{t('Open SSR preview')} &rarr;
			</a>
		{/if}
	</div>

	<form class="pages-form" onsubmit={handleSave}>
		<div class="grid">
			<label>
				<span>{t('Site origin *')}</span>
				<input type="url" bind:value={siteOrigin} placeholder="https://example.com" required />
			</label>
			<label>
				<span>{t('Post base path')}</span>
				<input type="text" bind:value={basePath} placeholder="/blog" />
			</label>
			<label>
				<span>{t('Index path (optional)')}</span>
				<input type="text" bind:value={indexPath} placeholder={t('/blog (defaults to base path)')} />
			</label>
			<label>
				<span>{t('Language (BCP-47)')}</span>
				<input type="text" bind:value={lang} placeholder="en" />
			</label>
			<label>
				<span>{t('Page title override')}</span>
				<input type="text" bind:value={title} placeholder={blog?.name ?? t('Blog title')} />
			</label>
			<label>
				<span>{t('Description')}</span>
				<input type="text" bind:value={description} placeholder={t('Short summary for search engines')} />
			</label>
			<label>
				<span>{t('Excluded slugs (comma-separated)')}</span>
				<input type="text" bind:value={excludedSlugs} placeholder="about, notes, 404" />
			</label>
			<label>
				<span>{t('Custom stylesheet URL (optional)')}</span>
				<input type="text" bind:value={stylesheetUrl} placeholder={t('/assets/blog.css or https://…')} />
			</label>
			<label>
				<span>{t('Author name (JSON-LD)')}</span>
				<input type="text" bind:value={authorName} placeholder={t('Optional author name')} />
			</label>
			<label>
				<span>{t('Author URL (JSON-LD)')}</span>
				<input type="text" bind:value={authorUrl} placeholder={t('/about or https://…')} />
			</label>
		</div>

		<fieldset class="nav-fieldset">
			<legend>{t('Navigation links')}</legend>
			{#each navLinks as link, index}
				<div class="nav-row">
					<input type="text" bind:value={link.label} placeholder={t('Label (e.g. Home)')} />
					<input type="text" bind:value={link.href} placeholder={t('/ or https://…')} />
					<button type="button" class="secondary" onclick={() => removeNavLink(index)}>{t('Remove')}</button>
				</div>
			{/each}
			{#if navLinks.length < 12}
				<button type="button" class="secondary" onclick={addNavLink}>{t('+ Add nav link')}</button>
			{/if}
		</fieldset>

		{#if error}
			<p class="error" role="alert">{t(error)}</p>
		{/if}
		{#if notice}
			<p class="notice" role="status">{t(notice)}</p>
		{/if}

		<div class="actions">
			<button type="submit" disabled={saving}>
				{saving ? t('Saving…') : t('Save SSR page settings')}
			</button>
			{#if blog?.page_settings}
				<button type="button" class="secondary" disabled={saving} onclick={handleClear}>
					{t('Disable SSR pages')}
				</button>
			{/if}
		</div>
	</form>

	<div class="proxy-box">
		<div class="proxy-bar">
			<div class="tabs" role="tablist" aria-label={t('Reverse proxy host')}>
				{#each [['nginx', 'Nginx'], ['caddy', 'Caddy'], ['vercel', 'Vercel'], ['netlify', 'Netlify']] as [id, label]}
					<button
						type="button"
						role="tab"
						aria-selected={proxyTab === id}
						class:active={proxyTab === id}
						onclick={() => (proxyTab = id)}
					>
						{label}
					</button>
				{/each}
			</div>
			<button type="button" class="secondary" onclick={copySnippet}>
				{copied ? t('Copied!') : t('Copy snippet')}
			</button>
		</div>
		<pre><code>{snippets[proxyTab]}</code></pre>
	</div>
</div>

<style>
	.pages-settings { display: grid; gap: 1rem; }
	.pages-head { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: flex-start; gap: 0.75rem; }
	.pages-head h2 { margin: 0 0 0.25rem; }
	.hint { margin: 0; font-size: 0.9rem; opacity: 0.8; }
	.preview-link { font-size: 0.9rem; white-space: nowrap; }
	.pages-form { display: grid; gap: 1rem; }
	.grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 0.75rem; }
	label { display: grid; gap: 0.3rem; font-size: 0.88rem; }
	label span { font-weight: 500; }
	.nav-fieldset { border: 1px solid var(--border, #d4d4d8); border-radius: 6px; padding: 0.75rem; display: grid; gap: 0.5rem; margin: 0; }
	.nav-row { display: grid; grid-template-columns: 1fr 1.4fr auto; gap: 0.5rem; }
	.actions { display: flex; flex-wrap: wrap; gap: 0.5rem; }
	.error { color: #b91c1c; margin: 0; font-size: 0.9rem; }
	.notice { color: #15803d; margin: 0; font-size: 0.9rem; }
	.proxy-box { display: grid; gap: 0.5rem; }
	.proxy-bar { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 0.5rem; }
	.tabs { display: flex; gap: 0.35rem; }
	.tabs button.active { font-weight: 600; text-decoration: underline; }
	.proxy-box pre { margin: 0; overflow-x: auto; padding: 0.75rem; border-radius: 6px; border: 1px solid var(--border, #d4d4d8); }
</style>

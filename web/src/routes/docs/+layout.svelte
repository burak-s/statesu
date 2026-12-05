<script>
	import LanguageSelect from '#lib/components/LanguageSelect.svelte';
	import { useI18n } from '#lib/i18n/index.svelte.js';
	let { children } = $props();
	const language = useI18n();
	const { t } = language;
</script>

<header class="header">
	<a class="brand" href="/">Statesu</a>
	<nav aria-label={t('Documentation')}>
		<a href="/docs/cli">CLI</a>
		<a href="/docs/api">API</a>
		<a href="/docs/integration">{t('Web integration')}</a>
		<a href="/dashboard">{t('Dashboard')}</a>
		<a href="https://github.com/burak-s/statesu" target="_blank" rel="noopener noreferrer">GitHub</a>
		<LanguageSelect />
	</nav>
</header>

<main>
	{#if language.locale !== 'en'}<p>{t('The documentation is currently available in English.')}</p>{/if}
	<div lang="en">{@render children()}</div>
</main>

<footer>
	<a href="/">← {t('Home')}</a>
	<a href="https://github.com/burak-s/statesu" target="_blank" rel="noopener noreferrer">GitHub</a>
</footer>

<script>
	import { onMount } from 'svelte';
	import { localeNames, useI18n } from '#lib/i18n/index.svelte.js';

	const language = useI18n();
	const { t } = language;
	let ready = $state(false);

	onMount(() => { ready = true; });

	async function changeLanguage(event) {
		const select = event.currentTarget;
		const next = select.value;
		await language.select(next);
		if (select.value === next) select.value = language.locale;
	}
</script>

<span class="language-select">
	<svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
		<circle cx="12" cy="12" r="9" />
		<ellipse cx="12" cy="12" rx="4" ry="9" />
		<path d="M3 12h18" />
	</svg>
	<select id="statesu-language" aria-label={t('Language')} value={language.locale} onchange={changeLanguage} disabled={!ready}>
		{#each Object.entries(localeNames) as [code, name] (code)}
			<option value={code} lang={code}>{name}</option>
		{/each}
	</select>
</span>

<style>
	.language-select { display: inline-flex; align-items: center; justify-self: start; gap: 3px; }
	select { font: inherit; font-size: 13px; color: inherit; min-height: 32px; border: 0; background: transparent; cursor: pointer; }
	select:hover:not(:disabled) { text-decoration: underline; text-underline-offset: 4px; }
</style>

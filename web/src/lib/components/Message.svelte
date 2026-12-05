<script>
	import { useI18n } from '#lib/i18n/index.svelte.js';

	/** @type {{ id: string, parts: Record<string, import('svelte').Snippet> }} */
	let { id, parts } = $props();
	const { t } = useI18n();
	// ICU can reorder these markers; Svelte renders the matching snippets as DOM, not HTML.
	const markers = $derived(Object.fromEntries(Object.keys(parts).map((key) => [key, `\uE000${key}\uE001`])));
	const chunks = $derived(t(id, markers).split(/\uE000([a-zA-Z]+)\uE001/g));
</script>

{#each chunks as chunk, index}
	{#if index % 2 === 0}{chunk}{:else if parts[chunk]}{@render parts[chunk]()}{/if}
{/each}

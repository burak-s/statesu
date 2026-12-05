<script>
	import { useI18n } from '#lib/i18n/index.svelte.js';

	/** @type {{ id: string, parts?: Record<string, import('svelte').Snippet>, codes?: Record<string, string> }} */
	let { id, parts = {}, codes = {} } = $props();
	const { t } = useI18n();
	// ICU can reorder these markers; Svelte renders snippets and code as DOM, not raw HTML.
	const markers = $derived(Object.fromEntries(Object.keys({ ...parts, ...codes }).map((key) => [key, `\uE000${key}\uE001`])));
	const chunks = $derived(t(id, markers).split(/\uE000([a-zA-Z]+)\uE001/g));
</script>

{#each chunks as chunk, index}
	{#if index % 2 === 0}{chunk}{:else if Object.hasOwn(parts, chunk)}{@render parts[chunk]()}{:else if Object.hasOwn(codes, chunk)}<code>{codes[chunk]}</code>{/if}
{/each}

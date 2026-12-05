<script>
	import { onMount } from 'svelte';
	import { provideI18n } from '#lib/i18n/index.svelte.js';
	import '../app.css';

	let { children } = $props();
	const language = provideI18n();

	onMount(language.restore);
	$effect(() => { document.documentElement.lang = language.locale; });
</script>

{@render children()}

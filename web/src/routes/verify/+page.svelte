<script>
	import { request } from '#lib/api.js';
	import Message from '#lib/components/Message.svelte';
	import LanguageSelect from '#lib/components/LanguageSelect.svelte';
	import { useI18n } from '#lib/i18n/index.svelte.js';

	const { t } = useI18n();

	let stage = $state('working'); // working | verified | failed
	let detail = $state('');

	$effect(() => {
		if (stage !== 'working') return;
		const token = new URLSearchParams(window.location.search).get('token') ?? '';
		if (!token) {
			stage = 'failed';
			detail = 'This link does not carry a confirmation token.';
			return;
		}
		confirm(token);
	});

	/** @param {string} token */
	async function confirm(token) {
		const result = await request('/auth/verify', { method: 'POST', body: { token } });
		if (result.ok) {
			stage = 'verified';
		} else {
			stage = 'failed';
			// American-style plain messages for the stable API error strings.
			detail =
				result.error === 'token expired'
					? 'The confirmation link has expired. Request a fresh mail from the dashboard.'
					: result.error === 'invalid token'
						? 'The confirmation link is invalid or was already used. If your mail is older than 30 minutes, request a fresh one.'
						: result.error;
		}
	}
</script>

<svelte:head>
	<title>{t('Statesu — verify email')}</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<main class="narrow">
	<header class="account-header">
		<a class="brand" href="/">Statesu</a>
		<LanguageSelect />
	</header>
	{#if stage === 'working'}
		<h1>{t('Verifying…')}</h1>
		<p role="status">{t('Checking the confirmation link.')}</p>
	{:else if stage === 'verified'}
		<h1>{t('Email verified')}</h1>
		{#snippet signIn()}<a href="/dashboard">{t('Sign in')}</a>{/snippet}
		<p><Message id={'Your address is confirmed. {signIn} to start publishing.'} parts={{ signIn }} /></p>
	{:else}
		<h1>{t('Verification failed')}</h1>
		<p class="error" role="alert">{t(detail)}</p>
		{#snippet dashboard()}<a href="/dashboard">{t('Back to the dashboard')}</a>{/snippet}
		<p><Message id={'{dashboard} to sign in or request a new mail.'} parts={{ dashboard }} /></p>
	{/if}
</main>

<style>
	.narrow { padding-block: 40px 200px; max-width: 640px; margin: 0 auto; }
	.error { color: #171717; background: #f2f2f2; padding: 10px 12px; border-left: 3px solid #171717; }
</style>

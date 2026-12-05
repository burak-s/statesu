<script>
	import Message from '#lib/components/Message.svelte';
	import Seo from '#lib/components/Seo.svelte';
	import Terminal from '#lib/components/Terminal.svelte';
	import { useI18n } from '#lib/i18n/index.svelte.js';

	const { t } = useI18n();
	const exampleLabel = $derived(t('Code example'));
	const install = $derived(`git clone https://github.com/burak-s/statesu.git
cd statesu
cargo build --release --locked --bin stscli

# ${t('cli.installComment')}
mkdir -p ~/.local/bin
cp target/release/stscli ~/.local/bin/
stscli --help`);
	const token = $derived(`export STATESU_TOKEN=…   # ${t('cli.tokenComment')}
stscli whoami`);
</script>

{#snippet git()}<a href="https://git-scm.com/">Git</a>{/snippet}
{#snippet rust()}<a href="https://rustup.rs/">{t('cli.rustLink')}</a>{/snippet}
{#snippet register()}<a href="/dashboard">{t('cli.registerLink')}</a>{/snippet}
{#snippet apiTokens()}<strong>{t('API tokens')}</strong>{/snippet}
{#snippet integration()}<a href="/docs/integration">{t('Web integration')}</a>{/snippet}

<Seo title={t('cli.heading')} description={t('cli.description')} path="/docs/cli" type="article" />

<section class="intro">
	<p class="eyebrow">{t('cli.eyebrow')}</p>
	<h1>{t('cli.heading')}</h1>
	<p class="lead">{t('cli.lead')}</p>
</section>

<section>
	<h2>{t('cli.installHeading')}</h2>
	<p><Message id="cli.install" parts={{ git, rust }} /></p>
	<Terminal code={install} {exampleLabel} />
	<p><Message id="cli.windows" codes={{ binary: 'target/release/stscli.exe' }} /></p>
</section>

<section>
	<h2>{t('cli.connectHeading')}</h2>
	<p><Message id="cli.connect" parts={{ register }} codes={{ login: 'stscli login' }} /></p>
	<Terminal code={'stscli login\nstscli whoami'} {exampleLabel} />
	<p><Message id="cli.legacy" codes={{ command: 'statesu-cli' }} /></p>
	<p><Message id="cli.server" codes={{ server: 'https://statesu.com', flag: '--server https://your-host' }} /></p>
	<p>{t('cli.browserFallback')}</p>
	<h3>{t('cli.automationHeading')}</h3>
	<p><Message id="cli.tokenSetup" parts={{ apiTokens }} /></p>
	<Terminal code={token} {exampleLabel} />
	<p>{t('cli.tokenLifetime')}</p>
</section>

<section>
	<h2>{t('cli.blogHeading')}</h2>
	<Terminal code={'stscli blog create "Writing desk" --slug writing-desk\nstscli blog list\nstscli blog use writing-desk'} {exampleLabel} />
	<h3>{t('cli.appearanceHeading')}</h3>
	<p><Message id="cli.appearance" codes={{ blog: '--blog' }} /></p>
	<Terminal code={'stscli blog appearance get\nstscli blog appearance set --file appearance.json\nstscli blog appearance reset --yes'} {exampleLabel} />
	<p><Message id="cli.appearanceCommands" codes={{ get: 'get', none: 'null', set: 'set', reset: 'reset', yes: '--yes' }} /></p>
	<Terminal code={'{\n  "version": 1,\n  "colors": { "link": "#2563eb" },\n  "markdown": {\n    "code_background": "#f3f4f6",\n    "code_padding": 16,\n    "table_cell_padding": 8,\n    "quote_border_width": 3\n  }\n}'} language="json" {exampleLabel} />
	<p><Message id="cli.appearanceJson" parts={{ integration }} codes={{
		wrapper: 'embed_appearance', inherit: 'inherit', revert: 'revert', current: 'currentcolor', transparent: 'transparent', none: 'none'
	}} /></p>
	<p><Message id="cli.appearanceVariants" codes={{ save: 'save', file: '--file', apply: 'apply', list: 'list', remove: 'delete' }} /></p>
	<Terminal code={'stscli blog appearance save cozy\nstscli blog appearance list\nstscli blog appearance apply cozy\nstscli blog appearance delete cozy --yes'} {exampleLabel} />
	<p><Message id="cli.blogSelection" codes={{ flag: '--blog writing-desk' }} /></p>
</section>

<section>
	<h2>{t('cli.publishHeading')}</h2>
	<p><Message id="cli.editor" codes={{ visual: 'VISUAL', editor: 'EDITOR', publish: '--publish', at: '--at' }} /></p>
	<Terminal code={'stscli post new "Hello world" --slug hello-world\nstscli post list\nstscli post publish hello-world'} {exampleLabel} />
	<p>{t('cli.fileInput')}</p>
	<Terminal code={'stscli post create "From a file" --file post.md --publish\nprintf \'# Hello\\n\\nFirst post.\\n\' | stscli post create "First post" --publish'} {exampleLabel} />
	<h3>{t('cli.scheduleHeading')}</h3>
	<Terminal code={'stscli post create "Release notes" --file notes.md --at 2030-07-01T14:30:00+03:00\nstscli post publish release-notes --at 2030-07-02T11:30:00Z\nstscli post unpublish release-notes'} {exampleLabel} />
	<p><Message id="cli.schedule" codes={{
		at: '--at', new: 'post new', create: 'post create', publish: 'post publish', utc: 'Z', unpublish: 'post unpublish',
		list: 'post list', listJson: 'post list --json', getJson: 'post get --json', scheduled: 'scheduled_at'
	}} /></p>
	<h3>{t('cli.mediaHeading')}</h3>
	<p>{t('cli.media')}</p>
	<Terminal code={'stscli media upload photo.webp\nstscli media list\nstscli media delete <media id>'} {exampleLabel} />
	<p><Message id="cli.integrate" parts={{ integration }} /></p>
</section>

<section>
	<h2>{t('cli.manageHeading')}</h2>
	<Terminal code={'stscli post get hello-world\nstscli post edit hello-world\nstscli post unpublish hello-world\nstscli post delete hello-world'} {exampleLabel} />
	<p><Message id="cli.manage" codes={{ yes: '--yes' }} /></p>
	<h3>{t('cli.automationHeading')}</h3>
	<p><Message id="cli.jsonOutput" codes={{ json: '--json' }} /></p>
	<Terminal code={'stscli --blog writing-desk post create "Release notes" --file notes.md --publish\nstscli --blog writing-desk --json post list'} {exampleLabel} />
	<p><Message id="cli.help" codes={{ help: 'stscli --help', postHelp: 'stscli post --help', logout: 'stscli logout' }} /></p>
</section>

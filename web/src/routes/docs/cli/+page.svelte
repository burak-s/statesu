<script>
	import Seo from '#lib/components/Seo.svelte';
	import Terminal from '#lib/components/Terminal.svelte';

	const install = `git clone https://github.com/burak-s/statesu.git
cd statesu
cargo build --release --locked --bin stscli

# Linux / macOS: ensure ~/.local/bin is on your PATH.
mkdir -p ~/.local/bin
cp target/release/stscli ~/.local/bin/
stscli --help`;
	const token = `export STATESU_TOKEN=…   # dashboard API token; prefer your secret manager
stscli whoami`;
</script>

<Seo
	title="Publish Markdown from Your Terminal"
	description="Install the Statesu CLI (stscli) to write Markdown in your own editor, save drafts, and publish blog posts from the terminal without Git."
	path="/docs/cli"
	type="article"
/>

<section class="intro">
	<p class="eyebrow">CLI guide</p>
	<h1>Publish Markdown from your terminal</h1>
	<p class="lead">Use your favorite editor. Save drafts and publish without Git or a local content repository. Your posts live on the server.</p>
</section>

<section>
	<h2>1. Install</h2>
	<p>Install <a href="https://git-scm.com/">Git</a> and <a href="https://rustup.rs/">Rust with rustup</a>, then build from source. Rustup selects the repository's pinned toolchain automatically. You do not need to run a server.</p>
	<Terminal code={install} />
	<p>On Windows, copy <code>target/release/stscli.exe</code> to a directory on your user PATH instead. To update, pull the repository, rebuild and replace the installed binary.</p>
</section>

<section>
	<h2>2. Connect your account</h2>
	<p><a href="/dashboard">Register in the dashboard</a> and verify your email. Run login to open the website, sign in and approve CLI access. Your browser returns a one-time code to the CLI, which exchanges it for a write-capable token and saves it in your user configuration directory. No password or token is entered in the terminal.</p>
	<Terminal code={'stscli login\nstscli whoami'} />
	<p>The legacy <code>statesu-cli</code> command remains available for compatibility. Both commands share the same saved connection settings.</p>
	<p>The default server is <code>https://statesu.com</code>; pass <code>--server https://your-host</code> to point the CLI elsewhere. Login remembers the chosen server.</p>
	<p>If the browser does not open, visit the printed URL on the same computer within five minutes. Only approve requests you started yourself. SSH use requires forwarding the printed loopback port; otherwise use a provisioned token for automation.</p>
	<h3>Automation</h3>
	<p>For headless tools, create a write-capable token in the dashboard's <strong>API tokens</strong> and provide it through the environment:</p>
	<Terminal code={token} />
	<p>The connection lasts for the current shell session. Keep your token out of shared logs and public code.</p>
</section>

<section>
	<h2>3. Choose a blog</h2>
	<Terminal code={'stscli blog create "Writing desk" --slug writing-desk\nstscli blog list\nstscli blog use writing-desk'} />
	<h3>Blog appearance</h3>
	<p>Manage the same styling as the dashboard. These commands affect every v2 embed for the selected blog, never the Markdown files. Use <code>--blog</code> to target another blog.</p>
	<Terminal code={'stscli blog appearance get\nstscli blog appearance set --file appearance.json\nstscli blog appearance reset --yes'} />
	<p><code>get</code> prints the versioned JSON document, or <code>null</code> for built-in defaults. <code>set</code> replaces the entire document, not individual fields. It requires a write-capable token. <code>reset</code> asks for confirmation unless <code>--yes</code> is supplied.</p>
	<Terminal code={'{\n  "version": 1,\n  "colors": { "link": "#2563eb" },\n  "markdown": {\n    "code_background": "#f3f4f6",\n    "code_padding": 16,\n    "table_cell_padding": 8,\n    "quote_border_width": 3\n  }\n}'} language="json" />
	<p>The file contains the appearance document directly, without the API’s <code>embed_appearance</code> wrapper. You can paste the same document into the dashboard’s JSON editor. All heading, link, code, table and image controls are supported through this command. Fields may also use the keyword defaults the dashboard shows: <code>inherit</code>, <code>revert</code>, <code>currentcolor</code>, <code>transparent</code> and <code>none</code> keep the built-in or website look and are dropped on save, so a file of only defaults clears the appearance. See the <a href="/docs/integration">integration guide</a> for supported tokens and ranges.</p>
	<p>Keep several complete stylings and switch between them. <code>save</code> snapshots the current styling (or <code>--file</code>) under a name, <code>apply</code> persists a saved style to the blog, and <code>list</code>/<code>delete</code> manage the collection:</p>
	<Terminal code={'stscli blog appearance save cozy\nstscli blog appearance list\nstscli blog appearance apply cozy\nstscli blog appearance delete cozy --yes'} />
	<p>The selected blog is saved for future commands. Use <code>--blog writing-desk</code> to override it for one command.</p>
</section>

<section>
	<h2>4. Write and publish</h2>
	<p>Set <code>VISUAL</code> or <code>EDITOR</code> to your preferred editor. New posts are drafts unless you add <code>--publish</code> or <code>--at</code>.</p>
	<Terminal code={'stscli post new "Hello world" --slug hello-world\nstscli post list\nstscli post publish hello-world'} />
	<p>Upload a file or pipe Markdown instead of opening an editor:</p>
	<Terminal code={'stscli post create "From a file" --file post.md --publish\nprintf \'# Hello\\n\\nFirst post.\\n\' | stscli post create "First post" --publish'} />
	<h3>Schedule a draft</h3>
	<Terminal code={'stscli post create "Release notes" --file notes.md --at 2030-07-01T14:30:00+03:00\nstscli post publish release-notes --at 2030-07-02T11:30:00Z\nstscli post unpublish release-notes'} />
	<p>Use <code>--at</code> with <code>post new</code>, <code>post create</code>, or <code>post publish</code>. Specify a future RFC 3339 date and time in whole seconds, with <code>Z</code> or a numeric UTC offset. A scheduled post stays private until publication. Run <code>post publish</code> without <code>--at</code> to publish now, or <code>post unpublish</code> to cancel the schedule and keep it as a draft. <code>post list</code> displays scheduled times in UTC; <code>post list --json</code> and <code>post get --json</code> include pending times as <code>scheduled_at</code> (Unix seconds).</p>
	<h3>Media images</h3>
	<p>Add images to a blog's storage bucket (Statesu's own, or your own Cloudflare R2 bucket connected in Settings): upload the file and paste the printed Markdown reference into any post. The server validates and re-encodes JPEG/PNG/WebP files, generates responsive sizes, and sets an alt text from the file name when you write your own.</p>
	<Terminal code={'stscli media upload photo.webp\nstscli media list\nstscli media delete <media id>'} />
	<p>Ready to show it on your website? Follow the <a href="/docs/integration">web integration guide</a>.</p>
</section>

<section>
	<h2>Edit and manage</h2>
	<Terminal code={'stscli post get hello-world\nstscli post edit hello-world\nstscli post unpublish hello-world\nstscli post delete hello-world'} />
	<p>Commands accept a post ID or slug. Editing a published post changes it live; there is no revision history. Unpublishing returns it to draft. Deleting asks for confirmation; <code>--yes</code> skips the prompt. Deleted slugs stay reserved.</p>
	<h3>Automation</h3>
	<p>Provide the token through your environment or secret manager as shown above. Use <code>--json</code> for machine-readable output.</p>
	<Terminal code={'stscli --blog writing-desk post create "Release notes" --file notes.md --publish\nstscli --blog writing-desk --json post list'} />
	<p>Run <code>stscli --help</code> or <code>stscli post --help</code> for all options. <code>stscli logout</code> revokes the saved token and clears local settings without asking for your password. Revoke environment-provided tokens in the dashboard.</p>
</section>

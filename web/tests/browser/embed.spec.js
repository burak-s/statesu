import { test as base, expect } from '@playwright/test';
import { randomUUID } from 'node:crypto';
import { execFileSync, spawn } from 'node:child_process';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const API = `http://localhost:${process.env.STATESU_BROWSER_API_PORT ?? '4180'}`;
const HOST = `http://127.0.0.1:${process.env.STATESU_BROWSER_HOST_PORT ?? '4181'}`;
const PASSWORD = 'browser password 7';

async function json(response, status = 200) {
	expect(response.status(), await response.text()).toBe(status);
	return response.json();
}

async function registerAccount(request) {
	const email = `browser-${randomUUID()}@example.com`;
	const headers = { Origin: API };
	await json(await request.post(`${API}/auth/register`, {
		headers, data: { email, password: PASSWORD }
	}), 202);
	// Only mail delivery is replaced: registration, verification, sessions,
	// PATs and all content operations still cross the real HTTP API.
	const mailbox = await json(await request.get(`${API}/__test/mail`, { params: { email } }));
	expect(mailbox.links).toHaveLength(1);
	const token = new URL(mailbox.links[0]).searchParams.get('token');
	await json(await request.post(`${API}/auth/verify`, { headers, data: { token } }));
	const login = await request.post(`${API}/auth/login`, {
		headers, data: { email, password: PASSWORD }
	});
	await json(login);
	const cookies = login.headersArray()
		.filter(({ name }) => name.toLowerCase() === 'set-cookie')
		.map(({ value }) => value.split(';')[0]);
	const csrf = cookies.find((cookie) => cookie.startsWith('__Host-statesu_csrf=')).split('=')[1];
	const pat = await json(await request.post(`${API}/auth/pats`, {
		headers: { ...headers, Cookie: cookies.join('; '), 'X-CSRF-Token': csrf },
		data: { name: 'Browser tests', write: true }
	}), 201);
	return { email, token: pat.secret };
}

const test = base.extend({
	account: async ({ request }, use) => {
		const account = await registerAccount(request);
		account.headers = { Authorization: `Bearer ${account.token}` };
		const blog = await json(await request.post(`${API}/blogs`, {
			headers: account.headers,
			data: { name: 'Browser blog', slug: `browser-${randomUUID().slice(0, 8)}` }
		}), 201);
		await json(await request.put(`${API}/blogs/${blog.id}/origins`, {
			headers: account.headers,
			data: { origins: [HOST, 'https://existing.example'] }
		}));
		await use({ ...account, blog });
	}
});

function postUrl(account, slug, options = {}) {
	const url = new URL(options.path ?? `/blog/${slug}`, HOST);
	url.searchParams.set('blog', account.blog.slug);
	for (const [name, value] of Object.entries(options)) {
		if (name !== 'path') url.searchParams.set(name, value);
	}
	return url.href;
}

async function createPost(request, account, slug, overrides = {}) {
	return json(await request.post(`${API}/blogs/${account.blog.id}/posts`, {
		headers: account.headers,
		data: { slug, title: `Post ${slug}`, content_markdown: `# ${slug}\n\n**Published content**`, ...overrides }
	}), 201);
}

async function patchPost(request, account, post, data) {
	return json(await request.patch(`${API}/blogs/${account.blog.id}/posts/${post.id}`, {
		headers: account.headers, data
	}));
}

async function signIn(page, account) {
	await page.goto(`${API}/dashboard`);
	await page.getByLabel('Email', { exact: true }).fill(account.email);
	await page.getByLabel('Password', { exact: true }).fill(PASSWORD);
	await page.getByRole('button', { name: 'Sign in', exact: true }).click();
	await expect(page.getByRole('navigation', { name: 'Account', exact: true })).toBeVisible();
}

test('site languages switch in place and persist across navigation and reloads', async ({ page }) => {
	await page.goto(`${API}/`);
	const picker = page.locator('#statesu-language');
	const html = page.locator('html');
	await expect(page.getByRole('navigation', { name: 'Main navigation' }).getByRole('combobox', { name: 'Language' })).toBeVisible();
	await expect(html).toHaveAttribute('lang', 'en');
	await expect(page.getByRole('heading', { level: 1 })).toHaveText('Add a Markdown blog to your existing website.');

	for (const [locale, heading] of [
		['tr', 'Mevcut web sitenize bir Markdown blogu ekleyin.'],
		['de', 'Ergänzen Sie Ihre Website um einen Markdown-Blog.'],
		['it', 'Aggiungi un blog Markdown al tuo sito esistente.'],
		['fr', 'Ajoutez un blog Markdown à votre site existant.']
	]) {
		await picker.selectOption(locale);
		await expect(html).toHaveAttribute('lang', locale);
		await expect(page.getByRole('heading', { level: 1 })).toHaveText(heading);
	}
	await expect(page.getByRole('link', { name: 'blog de démonstration en HTML statique' })).toHaveAttribute('href', '/demo/blog/');
	await page.getByRole('link', { name: 'Tableau de bord', exact: true }).click();
	await expect(page.getByRole('heading', { name: 'Bon retour' })).toBeVisible();
	await page.reload();
	await expect(page.locator('.account-header').getByRole('combobox', { name: 'Langue' })).toHaveValue('fr');
	await page.getByLabel('Adresse e-mail', { exact: true }).fill('writer@example.com');
	await picker.selectOption('de');
	await expect(page.getByLabel('E-Mail', { exact: true })).toHaveValue('writer@example.com');
	await picker.selectOption('en');
	await expect(page.getByRole('heading', { name: 'Welcome back' })).toBeVisible();
});

test('the integration guide switches language without changing links or code', async ({ page }) => {
	await page.goto(`${API}/docs/integration`);
	const picker = page.locator('#statesu-language');
	const guide = page.locator('main > div[lang]');
	const title = guide.getByRole('heading', { level: 1 });
	await expect(title).toHaveText('How to add a blog to your existing website');

	for (const [locale, heading, security, codeLabel] of [
		['tr', 'Mevcut web sitenize nasıl blog eklersiniz?', 'Güvenlik ve HTML oluşturma', 'Kod örneği'],
		['de', 'So fügen Sie Ihrer bestehenden Website einen Blog hinzu', 'Sicherheit und Rendering', 'Codebeispiel'],
		['it', 'Come aggiungere un blog al tuo sito esistente', 'Sicurezza e rendering', 'Esempio di codice'],
		['fr', 'Ajouter un blog à votre site existant', 'Sécurité et rendu', 'Exemple de code']
	]) {
		await picker.selectOption(locale);
		await expect(guide).toHaveAttribute('lang', locale);
		await expect(title).toHaveText(heading);
		await expect(page).toHaveTitle(`${heading} | Statesu`);
		await expect(guide.getByRole('heading', { name: security })).toBeVisible();
		await expect(guide.getByRole('link', { name: /content_html/ })).toHaveAttribute('href', '#ssr-frameworks');
		await expect(guide.locator('#ssr-frameworks p code').filter({ hasText: 'GET /public/blogs/{blog}/posts/{slug}' })).toBeVisible();
		await expect(guide.getByRole('region', { name: codeLabel }).filter({ hasText: 'data-base-path="/blog"' })).toBeVisible();
		await expect(guide).not.toContainText('integration.');
		await expect(page.locator('main > p')).toHaveCount(0);
	}

	await page.reload();
	await expect(title).toHaveText('Ajouter un blog à votre site existant');
	await page.getByRole('link', { name: 'CLI', exact: true }).click();
	await expect(guide).toHaveAttribute('lang', 'fr');
	await expect(title).toHaveText('Publier du Markdown depuis votre terminal');
	await expect(page.locator('main > p')).toHaveCount(0);
});

test('CLI and API guides translate their prose and preserve commands and endpoints', async ({ page }) => {
	await page.goto(`${API}/docs/cli`);
	const picker = page.locator('#statesu-language');
	const guide = page.locator('main > div[lang]');
	const title = guide.getByRole('heading', { level: 1 });
	const nav = page.locator('header nav');
	await expect(title).toHaveText('Publish Markdown from your terminal');

	for (const [locale, cliTitle, schedule, apiTitle, listBlogs, codeLabel] of [
		['tr', 'Terminalden Markdown yayımlayın', 'Taslağı zamanlayın', 'Markdown blog API başvurusu', 'Bloglarınızı listeleyin.', 'Kod örneği'],
		['de', 'Markdown im Terminal veröffentlichen', 'Entwurf einplanen', 'API-Referenz für Markdown-Blogs', 'Eigene Blogs auflisten.', 'Codebeispiel'],
		['fr', 'Publier du Markdown depuis votre terminal', 'Programmer un brouillon', 'Référence de l’API de blog Markdown', 'Lister vos blogs.', 'Exemple de code'],
		['it', 'Pubblica Markdown dal terminale', 'Programma una bozza', 'Riferimento API per blog Markdown', 'Elenca i tuoi blog.', 'Esempio di codice']
	]) {
		await picker.selectOption(locale);
		await expect(guide).toHaveAttribute('lang', locale);
		await expect(title).toHaveText(cliTitle);
		await expect(page).toHaveTitle(`${cliTitle} | Statesu`);
		await expect(guide.getByRole('heading', { name: schedule })).toBeVisible();
		await expect(guide.getByRole('region', { name: codeLabel }).filter({ hasText: 'cargo build --release --locked --bin stscli' })).toBeVisible();
		await expect(guide).not.toContainText('cli.appearance');

		await nav.getByRole('link', { name: 'API', exact: true }).click();
		await expect(guide).toHaveAttribute('lang', locale);
		await expect(title).toHaveText(apiTitle);
		await expect(page).toHaveTitle(`${apiTitle} | Statesu`);
		const blogsRow = guide.getByRole('row').filter({ has: page.getByRole('cell', { name: 'GET /blogs', exact: true }) });
		await expect(blogsRow.getByRole('cell', { name: listBlogs, exact: true })).toBeVisible();
		await expect(guide.locator('p code').filter({ hasText: '{"scheduled_at":null}' })).toBeVisible();
		await expect(guide).not.toContainText('api.publicFields');
		await expect(page.locator('main > p')).toHaveCount(0);
		await nav.getByRole('link', { name: 'CLI', exact: true }).click();
	}
});

test.describe('supported browser language', () => {
	test.use({ locale: 'de-CH' });

	test('detects the base language but respects an explicit choice after reload', async ({ page }) => {
		await page.goto(`${API}/`);
		const picker = page.locator('#statesu-language');
		await expect(picker).toHaveValue('de');
		await expect(page.locator('html')).toHaveAttribute('lang', 'de');
		await expect(page.getByRole('heading', { level: 1 })).toHaveText('Ergänzen Sie Ihre Website um einen Markdown-Blog.');

		await picker.selectOption('en');
		await expect(page.locator('html')).toHaveAttribute('lang', 'en');
		await page.reload();
		await expect(picker).toBeEnabled();
		await expect(picker).toHaveValue('en');
	});
});

test.describe('unsupported browser language', () => {
	test.use({ locale: 'es-MX' });

	test('falls back to English', async ({ page }) => {
		await page.goto(`${API}/`);
		const picker = page.getByRole('combobox', { name: 'Language' });
		await expect(picker).toBeEnabled();
		await expect(picker).toHaveValue('en');
		await expect(page.locator('html')).toHaveAttribute('lang', 'en');
	});
});

test('switching language preserves a draft and translates the post count', async ({ page, request, account }) => {
	await createPost(request, account, 'example');
	await signIn(page, account);
	await page.getByRole('button', { name: 'Posts', exact: true }).click();
	await expect(page.locator('.list-summary')).toHaveText('1 post');
	await page.getByRole('button', { name: 'New post' }).click();
	await page.getByLabel('Title', { exact: true }).fill('Unsaved title');
	await page.locator('.content-header').getByRole('combobox', { name: 'Language' }).selectOption('de');
	await expect(page.locator('.list-summary')).toHaveText('1 Beitrag');
	await expect(page.getByLabel('Titel', { exact: true })).toHaveValue('Unsaved title');
});

test('CLI login signs in on the website, approves access, exchanges PKCE code and logs out', async ({ page, request, account }) => {
	test.skip(process.platform !== 'linux', 'isolated browser launcher fixture uses xdg-open');
	const directory = await mkdtemp(join(tmpdir(), 'stscli-browser-'));
	const root = fileURLToPath(new URL('../../../', import.meta.url));
	const binary = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'debug/stscli');
	const legacyBinary = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'debug/statesu-cli');
	// Do not launch an external browser: Playwright opens the printed link.
	await writeFile(join(directory, 'xdg-open'), '#!/bin/sh\nexit 0\n', { mode: 0o700 });
	const env = { ...process.env, XDG_CONFIG_HOME: directory, PATH: `${directory}:${process.env.PATH}` };
	delete env.STATESU_TOKEN;
	delete env.STATESU_SERVER;
	const child = spawn(binary, ['login', '--server', API], { env });
	let stderr = '';
	let stdout = '';
	child.stderr.on('data', (chunk) => { stderr += chunk; });
	child.stdout.on('data', (chunk) => { stdout += chunk; });
	const completion = new Promise((resolve, reject) => {
		child.once('error', reject);
		child.once('exit', (code) => resolve(code));
	});
	try {
		await expect.poll(() => stderr.includes('/cli/authorize?')).toBe(true);
		const link = stderr.match(/http:\/\/[^\s]+\/cli\/authorize\?[^\s]+/)[0];
		const authorization = new URL(link);
		const callback = authorization.searchParams.get('redirect_uri');
		// Incorrect state must not finish or consume the pending login.
		const bad = new URL(callback);
		bad.searchParams.set('state', '0'.repeat(64));
		bad.searchParams.set('code', 'su_cli_' + 'a'.repeat(64));
		expect((await request.get(bad.href)).status()).toBe(400);
		await page.goto(link);
		await page.getByRole('link', { name: 'Sign in to continue' }).click();
		await page.getByLabel('Email', { exact: true }).fill(account.email);
		await page.getByLabel('Password', { exact: true }).fill(PASSWORD);
		await page.getByRole('button', { name: 'Sign in', exact: true }).click();
		await expect(page).toHaveURL(link);
		await expect(page.getByText(account.email, { exact: true })).toBeVisible();
		await page.getByRole('button', { name: 'Authorize CLI', exact: true }).click();
		await expect(page.getByRole('heading', { name: 'Authorization received' })).toBeVisible();
		expect(await completion).toBe(0);
		expect(stdout).toContain('Logged in via browser.');
		const settings = JSON.parse(await readFile(join(directory, 'statesu/cli.json'), 'utf8'));
		expect(settings.pat).toMatch(/^su_pat_/);
		expect(stdout).not.toContain(settings.pat);
		expect(stderr).not.toContain(settings.pat);
		const whoami = JSON.parse(execFileSync(binary, ['whoami', '--json'], { env, encoding: 'utf8' }));
		expect(whoami.blogs.some((blog) => blog.id === account.blog.id)).toBe(true);
		const legacyWhoami = JSON.parse(execFileSync(legacyBinary, ['whoami', '--json'], { env, encoding: 'utf8' }));
		expect(legacyWhoami).toEqual(whoami);
		const style = { version: 1, markdown: { h1_size: 40, link_decoration: 'none', image_align: 'right', table_stripe_background: '#aabbcc' } };
		const styleFile = join(directory, 'appearance.json');
		await writeFile(styleFile, JSON.stringify(style));
		const appearanceArgs = ['blog', 'appearance'];
		const runAppearance = (...args) => JSON.parse(execFileSync(binary, [...appearanceArgs, ...args, '--blog', account.blog.id], { env, encoding: 'utf8' }));
		expect(runAppearance('get')).toBeNull();
		expect(runAppearance('set', '--file', styleFile)).toEqual(style);
		expect(runAppearance('get')).toEqual(style);
		const profile = await json(await request.get(`${API}/public/blogs/${account.blog.slug}`));
		expect(profile.embed_appearance).toEqual(style);
		expect(runAppearance('reset', '--yes')).toBeNull();
		expect(runAppearance('get')).toBeNull();
		execFileSync(binary, ['logout'], { env });
		expect((await request.get(`${API}/blogs`, {
			headers: { Authorization: `Bearer ${settings.pat}` }
		})).status()).toBe(401);
	} finally {
		child.kill();
		await rm(directory, { recursive: true, force: true });
	}
});

test('dashboard keeps a single title, sharp unframed sections and a usable layout at every width', async ({ page }) => {
	const blogs = [
		{ id: 'layout-blog-1', name: 'Writing desk', slug: 'writing-desk', domain: 'example.com', origins: [] },
		{ id: 'layout-blog-2', name: 'Changelog', slug: 'changelog', domain: null, origins: [] }
	];
	const errors = [];
	page.on('pageerror', (error) => errors.push(error.message));
	await page.route(`${API}/auth/me`, (route) => route.fulfill({ json: { id: 'layout-user', email: 'writer@example.com' } }));
	await page.route(`${API}/auth/pats`, (route) => route.fulfill({ json: [] }));
	await page.route(`${API}/blogs`, (route) => route.fulfill({ json: blogs }));
	await page.route(`${API}/blogs/*/*`, (route) => {
		const path = new URL(route.request().url()).pathname;
		const data = path.endsWith('/storage-connections') ? []
			: path.endsWith('/media-storage') ? { storage: 'statesu', connection_id: null }
			: { items: [] };
		return route.fulfill({ json: data });
	});
	await page.goto(`${API}/dashboard`);
	const navigation = page.getByRole('navigation', { name: 'Account', exact: true });
	await expect(navigation).toBeVisible();
	// Blog views live in a per-blog navigation that appears once a blog is
	// selected; select one through the workspace switcher.
	const blogNavigation = page.getByRole('navigation', { name: /^Blog: / });
	for (const view of ['Blogs', 'Posts', 'Settings', 'API tokens']) {
		const scope = ['Posts', 'Settings'].includes(view) ? blogNavigation : navigation;
		await scope.getByRole('button', { name: view, exact: true }).click();
		// The appearance preview renders its own sample h1 inside a shadow
		// root; only the content header carries the view title.
		await expect(page.locator('.content-header').getByRole('heading', { level: 1 })).toHaveText(view);
		await expect(scope.getByRole('button', { name: view, exact: true })).toHaveAttribute('aria-current', 'page');
		for (const width of [390, 768, 1024, 1440]) {
			await page.setViewportSize({ width, height: 900 });
			expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
		}
		for (const section of await page.locator('.panel').all()) {
			await expect(section).toHaveCSS('border-top-width', '0px');
			await expect(section).toHaveCSS('border-radius', '0px');
			await expect(section).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
		}
		if (view === 'Settings') {
			await expect(page.getByRole('heading', { name: 'Embed appearance', exact: true })).toHaveCount(1);
			await page.getByLabel('Blog workspace', { exact: true }).selectOption('layout-blog-2');
			await expect(page.getByLabel('Domain (optional)', { exact: true })).toHaveValue('');
			await page.getByRole('link', { name: 'Website integration', exact: true }).click();
			await expect(page).toHaveURL(/#integration$/);
		}
	}
	expect(errors).toEqual([]);
});

test.describe('post scheduling', () => {
	test.use({ timezoneId: 'Europe/Istanbul' });

	test('dashboard schedules in local time, reschedules, cancels, and publishes now', async ({ page, request, account }) => {
		await signIn(page, account);
		await page.getByRole('button', { name: 'Posts', exact: true }).click();
		await page.getByRole('button', { name: 'New post' }).click();
		await page.getByLabel('Slug', { exact: true }).fill('later');
		await page.getByLabel('Title', { exact: true }).fill('Later');
		await page.getByLabel('Markdown', { exact: true }).fill('Only visible after publication.');
		const publishLater = page.getByRole('checkbox', { name: 'Publish later' });
		await publishLater.check();
		await expect(page.getByText('Time zone: Europe/Istanbul.', { exact: false })).toBeVisible();
		const dateInput = page.getByLabel('Publication date and time');
		await dateInput.fill('2000-07-01T14:30');
		await page.getByRole('button', { name: 'Schedule post' }).click();
		await expect(page.getByRole('alert')).toContainText('Choose a future date and time');
		await dateInput.fill('2090-07-01T14:30');
		await page.getByRole('button', { name: 'Schedule post' }).click();
		const row = page.getByRole('row').filter({ hasText: '/later' });
		await expect(row.getByText('Scheduled', { exact: true })).toBeVisible();
		const postsUrl = `${API}/blogs/${account.blog.id}/posts`;
		const publicUrl = `${API}/public/blogs/${account.blog.slug}/posts/later`;
		const { items: [post] } = await json(await request.get(postsUrl, { headers: account.headers }));
		const postUrl = `${postsUrl}/${post.id}`;
		expect(post.scheduled_at).toBe(Date.parse('2090-07-01T11:30:00Z') / 1000);
		expect((await request.get(publicUrl)).status()).toBe(404);

		// The last allowed instant also exercises a nonzero seconds component.
		const lastAllowed = 253_402_214_399;
		await patchPost(request, account, post, { scheduled_at: lastAllowed });
		await page.reload();
		await page.getByRole('button', { name: 'Posts', exact: true }).click();
		await row.getByRole('button', { name: 'Edit' }).click();
		await expect(dateInput).toHaveValue('9999-12-31T02:59');
		await page.getByLabel('Title', { exact: true }).fill('Still later');
		await page.getByRole('button', { name: 'Save changes' }).click();
		await expect(dateInput).not.toBeVisible();
		expect((await json(await request.get(postUrl, { headers: account.headers }))).scheduled_at).toBe(lastAllowed);

		await row.getByRole('button', { name: 'Edit' }).click();
		await dateInput.fill('2090-07-02T14:30');
		await page.getByRole('button', { name: 'Save changes' }).click();
		await expect(dateInput).not.toBeVisible();
		expect((await json(await request.get(postUrl, { headers: account.headers }))).scheduled_at)
			.toBe(Date.parse('2090-07-02T11:30:00Z') / 1000);

		await row.getByRole('button', { name: 'Edit' }).click();
		await publishLater.uncheck();
		await page.getByRole('button', { name: 'Save changes' }).click();
		await expect(row.getByText('draft', { exact: true })).toBeVisible();
		expect((await json(await request.get(postUrl, { headers: account.headers }))).scheduled_at).toBeNull();

		await row.getByRole('button', { name: 'Edit' }).click();
		await publishLater.check();
		await dateInput.fill('2090-07-02T14:30');
		await page.getByRole('button', { name: 'Save changes' }).click();
		await row.getByRole('button', { name: 'Publish now' }).click();
		await expect(row.getByText('published', { exact: true })).toBeVisible();
		const published = await json(await request.get(postUrl, { headers: account.headers }));
		expect(published.scheduled_at).toBeNull();
		expect((await request.get(publicUrl)).status()).toBe(200);
		await row.getByRole('button', { name: 'Edit' }).click();
		await expect(publishLater).toHaveCount(0);
	});
});

test('dashboard rejects a nonexistent DST spring-forward time', async ({ browser, account }) => {
	const context = await browser.newContext({ timezoneId: 'America/New_York' });
	try {
		const page = await context.newPage();
		await page.clock.setFixedTime(new Date('2090-01-01T00:00:00Z'));
		await signIn(page, account);
		await page.getByRole('button', { name: 'Posts', exact: true }).click();
		await page.getByRole('button', { name: 'New post' }).click();
		await page.getByLabel('Slug', { exact: true }).fill('spring-forward');
		await page.getByLabel('Title', { exact: true }).fill('Spring forward');
		await page.getByRole('checkbox', { name: 'Publish later' }).check();
		await page.getByLabel('Publication date and time').fill('2090-03-12T02:30');
		await page.getByRole('button', { name: 'Schedule post' }).click();
		await expect(page.getByRole('alert')).toContainText('That time does not exist in your time zone');
	} finally {
		await context.close();
	}
});

test('a stale dashboard save does not cancel publication or edit live content without confirmation', async ({ page, request, account }) => {
	const post = await createPost(request, account, 'stale', { scheduled_at: Math.floor(Date.now() / 1000) + 86400 });
	await signIn(page, account);
	await page.getByRole('button', { name: 'Posts', exact: true }).click();
	await page.getByRole('button', { name: 'Edit', exact: true }).click();
	await page.getByRole('checkbox', { name: 'Publish later' }).uncheck();
	await page.getByLabel('Title', { exact: true }).fill('Unsaved title');
	await patchPost(request, account, post, { status: 'published' });
	await page.getByRole('button', { name: 'Save changes' }).click();
	await expect(page.getByRole('status')).toContainText('This post was published while you were editing');
	await expect(page.getByRole('checkbox', { name: 'Publish later' })).toHaveCount(0);
	const url = `${API}/public/blogs/${account.blog.slug}/posts/stale`;
	expect((await json(await request.get(url))).title).toBe('Post stale');
	await expect(page.getByLabel('Title', { exact: true })).toHaveValue('Unsaved title');
	await page.getByRole('button', { name: 'Save live changes' }).click();
	await expect(page.getByRole('button', { name: 'Unsaved title' })).toBeVisible();
	expect((await json(await request.get(url))).title).toBe('Unsaved title');
});

test('due-post polling updates an open editor and stops after the session expires', async ({ page, request, account }) => {
	const now = Math.floor(Date.now() / 1000);
	const post = await createPost(request, account, 'due', { scheduled_at: now + 86400 });
	await createPost(request, account, 'next', { scheduled_at: now + 172800 });
	await page.clock.install();
	await signIn(page, account);
	await page.getByRole('button', { name: 'Posts', exact: true }).click();
	const row = page.getByRole('row').filter({ hasText: '/due' });
	await row.getByRole('button', { name: 'Edit' }).click();
	await page.getByLabel('Title', { exact: true }).fill('Keep these edits');
	await patchPost(request, account, post, { status: 'published' });
	await page.clock.setSystemTime((now + 86401) * 1000);
	await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
	await expect(row.getByText('published', { exact: true })).toBeVisible();
	await expect(page.getByRole('status')).toContainText('Saving now updates the live post');
	await expect(page.getByLabel('Title', { exact: true })).toHaveValue('Keep these edits');

	let unauthorizedRequests = 0;
	await page.route(`${API}/blogs/${account.blog.id}/posts`, (route) => {
		unauthorizedRequests++;
		return route.fulfill({ status: 401, json: { error: 'invalid token' } });
	});
	await page.clock.setSystemTime((now + 172801) * 1000);
	await page.clock.runFor(15_000);
	await expect(page.getByRole('button', { name: 'Sign in', exact: true })).toBeVisible();
	await page.clock.runFor(45_000);
	expect(unauthorizedRequests).toBe(1);
});

test('CLI schedules with an explicit offset, reports dates, reschedules, and cancels', async ({ request, account }) => {
	const root = fileURLToPath(new URL('../../../', import.meta.url));
	const binary = resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'debug/stscli');
	const env = { ...process.env, STATESU_TOKEN: account.token };
	const run = (...args) => execFileSync(binary, ['--server', API, '--blog', account.blog.id, ...args], {
		env, input: '# CLI scheduled post', encoding: 'utf8'
	});
	const created = JSON.parse(run('--json', 'post', 'create', 'CLI scheduled', '--at', '2090-07-01T14:30:00+03:00'));
	expect(created.scheduled_at).toBe(Date.parse('2090-07-01T11:30:00Z') / 1000);
	expect(run('post', 'list')).toContain('scheduled 2090-07-01T11:30:00Z');
	expect(JSON.parse(run('--json', 'post', 'list')).items[0].scheduled_at).toBe(created.scheduled_at);
	expect(JSON.parse(run('--json', 'post', 'get', created.slug)).scheduled_at).toBe(created.scheduled_at);
	const updated = JSON.parse(run('--json', 'post', 'publish', created.slug, '--at', '2090-07-01T12:30:00Z'));
	expect(updated.scheduled_at).toBe(created.scheduled_at + 3600);
	expect(run('post', 'unpublish', created.slug)).toContain('[draft]');
	const cancelled = await json(await request.get(`${API}/blogs/${account.blog.id}/posts/${created.id}`, { headers: account.headers }));
	expect(cancelled.scheduled_at).toBeNull();
	expect(cancelled.status).toBe('draft');
});

test('dashboard imports Markdown as drafts without overwriting and downloads a ZIP', async ({ page, request, account }) => {
	await createPost(request, account, 'taken');
	await signIn(page, account);
	await page.getByRole('button', { name: 'Data', exact: true }).click();
	await expect(page.getByLabel('Import drafts into')).toHaveValue(account.blog.id);
	await page.getByLabel('Markdown files').setInputFiles([
		{ name: 'taken.md', mimeType: 'text/markdown', buffer: Buffer.from('# Replacement') },
		{ name: 'export.md', mimeType: 'text/markdown', buffer: Buffer.from('---\ntitle: An exported post\nslug: imported\nstatus: published\n---\n# Imported body') }
	]);
	await expect(page.getByLabel('Title for export.md')).toHaveValue('An exported post');
	await page.getByRole('button', { name: 'Import drafts (2)', exact: true }).click();
	await expect(page.getByText('slug already in use', { exact: true })).toBeVisible();
	await expect(page.getByRole('status')).toContainText('1 of 2 imported');

	await page.getByLabel('Slug for taken.md').fill('new-slug');
	await page.getByRole('button', { name: 'Import drafts (1)', exact: true }).click();
	await expect(page.getByRole('status')).toContainText('2 of 2 imported');

	const { items } = await json(await request.get(`${API}/blogs/${account.blog.id}/posts`, { headers: account.headers }));
	expect(items).toEqual(expect.arrayContaining([
		expect.objectContaining({ slug: 'taken', title: 'Post taken' }),
		expect.objectContaining({ slug: 'new-slug', status: 'draft', content_markdown: '# Replacement' }),
		expect.objectContaining({ slug: 'imported', status: 'draft', content_markdown: '# Imported body' })
	]));

	const [download] = await Promise.all([
		page.waitForEvent('download'),
		page.getByRole('button', { name: 'Download Markdown ZIP' }).click()
	]);
	expect(download.suggestedFilename()).toBe('statesu-posts.zip');
	const bytes = await readFile(await download.path());
	expect(bytes.subarray(0, 4)).toEqual(Buffer.from([0x50, 0x4b, 3, 4]));
});

test('account export asks for the current password and downloads a separate ZIP', async ({ page, account }) => {
	await signIn(page, account);
	await page.getByRole('button', { name: 'Data', exact: true }).click();
	const password = page.getByLabel('Password for account export');
	const downloadButton = page.getByRole('button', { name: 'Download account ZIP' });
	await expect(downloadButton).toBeDisabled();
	await password.fill('wrong password');
	await downloadButton.click();
	await expect(page.getByRole('alert')).toHaveText('The current password is incorrect.');
	await expect(password).toHaveValue('');
	await password.fill(PASSWORD);
	const [download] = await Promise.all([page.waitForEvent('download'), downloadButton.click()]);
	expect(download.suggestedFilename()).toBe('statesu-account.zip');
	const bytes = await readFile(await download.path());
	expect(bytes.subarray(0, 4)).toEqual(Buffer.from([0x50, 0x4b, 3, 4]));
	expect(bytes.includes(Buffer.from('account.json'))).toBe(true);
	await expect(password).toHaveValue('');
});

test('dashboard requires explicit account deletion confirmation and shows a receipt after sign-out', async ({ page, request, account }) => {
	await createPost(request, account, 'disappears', { status: 'published' });
	await signIn(page, account);
	await page.getByRole('button', { name: 'Data', exact: true }).click();
	await page.getByRole('button', { name: 'Review account deletion' }).click();
	await expect(page.getByLabel('Also delete uploaded images from my connected R2 buckets')).toBeChecked();
	const destroy = page.getByRole('button', { name: 'Permanently delete account' });
	await expect(destroy).toBeDisabled();
	await page.getByLabel('Current password', { exact: true }).fill('wrong password');
	await page.getByLabel('Type DELETE to confirm').fill('DELETE');
	await destroy.click();
	await expect(page.getByRole('alert')).toHaveText('The current password is incorrect.');
	await expect(page.getByRole('navigation', { name: 'Account', exact: true })).toBeVisible();

	await page.getByLabel('Current password', { exact: true }).fill(PASSWORD);
	await destroy.click();
	await expect(page.getByRole('heading', { name: 'Account deletion status' })).toBeVisible();
	await expect(page.getByRole('status')).toContainText('Deletion requested.');
	const receipt = await page.getByLabel('Deletion receipt').inputValue();
	expect(receipt).toMatch(/^su_del_[0-9a-f]{64}$/);
	expect((await request.get(`${API}/public/blogs/${account.blog.slug}/posts/disappears`)).status()).toBe(404);
	expect((await request.get(`${API}/blogs`, { headers: account.headers })).status()).toBe(401);

	await page.reload();
	await page.getByRole('button', { name: 'Check account deletion status' }).click();
	await page.getByLabel('Deletion receipt').fill(receipt);
	await page.getByRole('button', { name: 'Check status', exact: true }).click();
	await expect(page.getByRole('status')).toContainText('Deletion requested.');
});

test('dashboard makes token revocation confirmation explicit and revokes access immediately', async ({ page, request, account }) => {
	await signIn(page, account);
	await page.getByRole('button', { name: 'API tokens', exact: true }).click();
	const row = page.getByRole('row').filter({ hasText: 'Browser tests' });
	await row.getByRole('button', { name: 'Revoke', exact: true }).click();
	await expect(page.getByRole('alert')).toContainText('Clients using it stop working immediately.');
	expect((await request.get(`${API}/blogs`, { headers: account.headers })).status()).toBe(200);
	await expect(row.getByRole('button', { name: 'Confirm revocation', exact: true })).toBeVisible();
	await row.getByRole('button', { name: 'Cancel', exact: true }).click();
	await expect(page.getByRole('alert')).toHaveCount(0);
	await row.getByRole('button', { name: 'Revoke', exact: true }).click();
	await row.getByRole('button', { name: 'Confirm revocation', exact: true }).click();
	await expect(row).toHaveCount(0);
	expect((await request.get(`${API}/blogs`, { headers: account.headers })).status()).toBe(401);
});

test('CLI authorization rejects external callbacks before offering sign-in', async ({ page }) => {
	await page.goto(`${API}/cli/authorize?redirect_uri=https://evil.example/callback&code_challenge=${'a'.repeat(43)}&state=${'b'.repeat(64)}`);
	await expect(page.getByRole('alert')).toContainText('Invalid CLI authorization link');
	await expect(page.getByRole('link', { name: 'Sign in to continue' })).toHaveCount(0);
});

test('real bundle resolves deep links, refresh, future posts and the root prefix across origins', async ({ page, context, request, account }) => {
	await createPost(request, account, 'test', { status: 'published' });
	await createPost(request, account, 'deneme', { status: 'published' });
	await context.addCookies([{ name: 'must-not-send', value: 'secret', url: API }]);
	const deliveries = [];
	page.on('request', (request) => {
		if (request.url().includes('/public/blogs/')) deliveries.push(request);
	});
	for (const slug of ['test', 'deneme']) {
		await page.goto(postUrl(account, slug));
		await expect(page.locator('.statesu-title')).toHaveText(`Post ${slug}`);
		await expect(page.locator('.statesu-body strong')).toHaveText('Published content');
		await page.reload();
		await expect(page.locator('.statesu-title')).toHaveText(`Post ${slug}`);
	}
	await createPost(request, account, 'future', { status: 'published' });
	await page.goto(postUrl(account, 'future'));
	await expect(page.locator('.statesu-title')).toHaveText('Post future');
	await page.goto(postUrl(account, 'test', { path: '/test', base: '/' }));
	await expect(page.locator('.statesu-title')).toHaveText('Post test');
	await expect(page.locator('#host-header')).toHaveText('Host navigation');
	await expect(page.locator('#host-footer')).toHaveText('Host footer');
	expect(deliveries.length).toBeGreaterThanOrEqual(6);
	for (const delivery of deliveries) {
		const headers = await delivery.allHeaders();
		expect(headers.origin).toBe(HOST);
		expect(headers.authorization).toBeUndefined();
		expect(headers.cookie).toBeUndefined();
		const response = await delivery.response();
		expect(response.status()).toBe(200);
		expect(response.headers()['access-control-allow-origin']).toBe(HOST);
	}
});

test('saved appearance styles the v2 embed while v1 and host overrides keep their rules', async ({ page, request, account }) => {
	await createPost(request, account, 'styled', {
		status: 'published',
		content_markdown: 'Text with a [link](https://example.com) inside.\n\n# Styled heading\n\nA paragraph for the rhythm.'
	});
	await json(await request.put(`${API}/blogs/${account.blog.id}/appearance`, {
		headers: account.headers,
		data: {
			embed_appearance: {
				version: 1,
				colors: { text: '#123456', link: '#ff0000' },
				typography: { heading_scale: 200 },
				layout: { spacing: 32 }
			}
		}
	}));

	// The saved appearance applies inside the shadow root.
	await page.goto(postUrl(account, 'styled', { v: '2', style: '#statesu-post { font-family: Georgia, serif; }' }));
	const title = page.locator('.statesu-title');
	await expect(title).toHaveText('Post styled');
	await expect.poll(() => title.evaluate((el) => getComputedStyle(el).color)).toBe('rgb(18, 52, 86)');
	const link = page.locator('.statesu-body a');
	await expect(link).toHaveText('link');
	await expect.poll(() => link.evaluate((el) => getComputedStyle(el).color)).toBe('rgb(255, 0, 0)');
	const fontFamily = await title.evaluate((el) => getComputedStyle(el).fontFamily);
	expect(fontFamily).toContain('Georgia');
	// Heading scale multiplies every Markdown heading, and the spacing
	// token drives the paragraph rhythm.
	const heading = page.locator('.statesu-body h1');
	await expect(heading).toHaveText('Styled heading');
	await expect.poll(() => heading.evaluate((el) => getComputedStyle(el).fontSize)).toBe('64px');
	const paragraph = page.locator('.statesu-body p').last();
	await expect.poll(() => paragraph.evaluate((el) => getComputedStyle(el).marginBlockStart)).toBe('32px');

	// Documented host-page overrides beat the saved appearance.
	await page.goto(postUrl(account, 'styled', {
		v: '2',
		style: '#statesu-post { --statesu-link-color: #00ff00; --statesu-font-family: monospace; }'
	}));
	const overridden = page.locator('.statesu-body a');
	await expect(overridden).toHaveText('link');
	await expect(page.locator('.statesu-title')).toHaveCSS('font-family', 'monospace');
	await expect.poll(() => overridden.evaluate((el) => getComputedStyle(el).color)).toBe('rgb(0, 255, 0)');

	// v1 embeds ignore the appearance: their look stays host-page-driven.
	await page.goto(postUrl(account, 'styled'));
	const v1Title = page.locator('.statesu-title');
	await expect(v1Title).toHaveText('Post styled');
	await expect.poll(() => v1Title.evaluate((el) => getComputedStyle(el).color)).not.toBe('rgb(18, 52, 86)');
});

test('the appearance editor saves typed values and the preview matches the embed', async ({ page, request, account }) => {
	await signIn(page, account);
	await page.getByRole('button', { name: 'Settings for Browser blog', exact: true }).click();
	const section = page.locator('.appearance');
	await expect(section).toBeVisible();

	// Presets work: Editorial fills the draft without crashing.
	await section.getByRole('button', { name: 'Editorial', exact: true }).click();
	await expect(section.getByLabel('Body size (%)', { exact: true })).toHaveValue('');

	// Numeric tokens are submitted as numbers; the backend rejects strings.
	await section.locator('summary').filter({ hasText: /^Typography$/ }).click();
	const bodySize = section.getByLabel('Body size (%)', { exact: true });
	await bodySize.fill('110');
	const textColor = section.locator('#appearance-text');
	await textColor.fill('#123456');
	await section.locator('summary').filter({ hasText: /^Code blocks$/ }).click();
	await section.locator('#appearance-code_background').fill('#eeeeee');
	await section.locator('#appearance-code_padding').fill('16');
	await expect.poll(() => section.locator('.preview-host pre').evaluate((el) => getComputedStyle(el).padding)).toBe('16px');
	await expect(section.getByRole('button', { name: 'Save appearance' })).toBeEnabled();
	await section.getByRole('button', { name: 'Save appearance', exact: true }).click();
	await expect(section.getByRole('status')).toContainText('Appearance saved');

	const saved = await json(await request.get(`${API}/blogs`, { headers: account.headers }));
	const appearance = saved.find((blog) => blog.id === account.blog.id).embed_appearance;
	expect(appearance.typography.body_size).toBe(110);
	expect(appearance.colors.text).toBe('#123456');
	expect(appearance.markdown).toEqual({ code_background: '#eeeeee', code_padding: 16 });
	expect(appearance.typography.font).toBeUndefined();
	expect(appearance.typography.google_font).toBeUndefined();
	await expect(section.locator('select[id*="font"]')).toHaveCount(0);

	// The preview renders through the embed's own stylesheet inside a shadow
	// root: the saved tokens are visible there immediately.
	const previewTitle = section.locator('.preview-host .statesu-title');
	await expect(previewTitle).toHaveText('Sample post');
	await expect.poll(() => previewTitle.evaluate((el) => getComputedStyle(el).color)).toBe('rgb(18, 52, 86)');
	await expect(section.locator('.preview-host .statesu-body h2')).toHaveText('Section heading');
	const previewImage = section.locator('.preview-host .statesu-body img');
	await previewImage.scrollIntoViewIfNeeded();
	await expect.poll(() => previewImage.evaluate((image) => image.complete && image.naturalWidth > 0)).toBe(true);

	// The feed sample renders announcement entries with the divider.
	await section.getByRole('button', { name: 'Feed', exact: true }).click();
	await expect(section.locator('.preview-host .statesu-announcement')).toHaveCount(2);
	await section.getByRole('button', { name: 'Post', exact: true }).click();
	await expect(section.locator('.preview-host .statesu-body img')).toHaveCount(1);

	// Discard returns to the saved state; unsetting everything clears the
	// saved appearance via the Default preset.
	await section.getByRole('button', { name: 'Default', exact: true }).click();
	await section.getByRole('button', { name: 'Save appearance', exact: true }).click();
	await expect(section.getByRole('status')).toContainText('Appearance saved');
	const cleared = await json(await request.get(`${API}/blogs`, { headers: account.headers }));
	expect(cleared.find((blog) => blog.id === account.blog.id).embed_appearance).toBeUndefined();
});

test('appearance JSON and fields share a draft, reject invalid input and preview real posts on mobile', async ({ page, request, account }) => {
	await createPost(request, account, 'preview-draft', { title: 'My draft preview', content_markdown: '# Real heading\n\nDraft body', status: 'draft' });
	await signIn(page, account);
	await page.getByRole('button', { name: 'Settings for Browser blog', exact: true }).click();
	const section = page.locator('.appearance');
	const save = section.getByRole('button', { name: 'Save appearance', exact: true });
	await section.getByRole('button', { name: 'JSON', exact: true }).click();
	const editor = section.getByLabel('Appearance JSON', { exact: true });
	const defaults = JSON.parse(await editor.inputValue());
	expect(defaults.colors.text).toBe('inherit');
	expect(defaults.colors.link).toBe('revert');
	expect(defaults.markdown.h6_weight).toBe(700);
	expect(defaults.markdown.image_align).toBe('center');
	expect(defaults.markdown.code_background).toBe('transparent');
	await section.getByRole('button', { name: 'Format JSON', exact: true }).click();
	await expect(save).toBeDisabled();
	await editor.fill(JSON.stringify(defaults));
	await expect(save).toBeEnabled();
	await save.click();
	await expect(save).toBeDisabled();
	const templateSaved = await json(await request.get(`${API}/blogs`, { headers: account.headers }));
	expect(templateSaved.find((blog) => blog.id === account.blog.id).embed_appearance.colors).toEqual({
		background: 'transparent', border: '#00000026'
	});
	expect(templateSaved.find((blog) => blog.id === account.blog.id).embed_appearance.colors.text).toBeUndefined();
	await editor.fill(JSON.stringify({ version: 1, markdown: { h1_size: 48, h1_weight: 600, link_decoration: 'none', image_align: 'right' } }));
	await expect(section.locator('.preview-host .statesu-body h1')).toHaveCSS('font-size', '48px');
	await editor.fill('{');
	await expect(save).toBeDisabled();
	await expect(section.getByRole('button', { name: 'Fields', exact: true })).toBeDisabled();
	await expect(section.locator('.preview-host .statesu-body h1')).toHaveCSS('font-size', '48px');
	await editor.fill(JSON.stringify({ version: 1, markdown: { h1_size: 42, image_align: 'left' } }));
	await section.getByRole('button', { name: 'Fields', exact: true }).click();
	await section.locator('summary').filter({ hasText: /^H1$/ }).click();
	await expect(section.locator('#appearance-h1_size')).toHaveValue('42');
	await section.getByRole('button', { name: 'Reset H1: Font size', exact: true }).click();
	await expect(section.locator('#appearance-h1_size')).toHaveValue('');
	await section.locator('#appearance-h1_size').fill('36');
	page.once('dialog', (dialog) => dialog.dismiss());
	await section.getByRole('button', { name: 'Default', exact: true }).click();
	await expect(section.locator('#appearance-h1_size')).toHaveValue('36');
	await section.getByRole('button', { name: 'JSON', exact: true }).click();
	expect(JSON.parse(await editor.inputValue()).markdown.h1_size).toBe(36);
	await save.click();
	await expect(save).toBeDisabled();
	const saved = await json(await request.get(`${API}/blogs`, { headers: account.headers }));
	expect(saved.find((blog) => blog.id === account.blog.id).embed_appearance.markdown.h1_size).toBe(36);
	await section.getByRole('button', { name: 'Load my posts', exact: true }).click();
	await section.getByLabel('Preview content').selectOption({ label: 'My draft preview (draft)' });
	await expect(section.locator('.preview-host .statesu-title')).toHaveText('My draft preview');
	await expect(section.locator('.preview-host .statesu-body h1')).toHaveText('Real heading');
	await page.setViewportSize({ width: 390, height: 844 });
	await section.getByRole('button', { name: 'See preview', exact: true }).click();
	await expect(section.locator('.preview')).toBeVisible();
	await expect(editor).toBeHidden();
	await section.getByRole('button', { name: 'Edit styles', exact: true }).click();
	await expect(editor).toBeVisible();
	await editor.fill('null');
	await save.click();
	await expect(save).toBeDisabled();

	// Named styles: snapshot the draft, switch away, apply, delete.
	await editor.fill(JSON.stringify({ version: 1, colors: { link: '#112233' } }));
	await save.click();
	await expect(save).toBeDisabled();
	await section.getByLabel('Style name').fill('Cozy');
	await section.getByRole('button', { name: 'Save current as style' }).click();
	await expect(section.locator('.variant-list li')).toHaveCount(1);
	await editor.fill(JSON.stringify({ version: 1, colors: { link: '#445566' } }));
	await expect(section.locator('.variant-list li')).toBeVisible();
	page.once('dialog', (dialog) => dialog.accept());
	await section.locator('.variant-list li').filter({ hasText: 'Cozy' }).getByRole('button', { name: 'Apply' }).click();
	await expect(section.getByLabel('Appearance JSON', { exact: true })).toHaveValue(/#112233/);
	page.once('dialog', (dialog) => dialog.accept());
	await section.locator('.variant-list li').filter({ hasText: 'Cozy' }).getByRole('button', { name: 'Delete' }).click();
	await expect(section.locator('.variant-list li')).toHaveCount(0);
	await editor.fill('null');
	await save.click();
	await expect(save).toBeDisabled();
});

test('inherited typography stays clean after opening and discarding edits', async ({ page, request, account }) => {
	await signIn(page, account);
	for (const typography of [{}, { body_size: 110 }]) {
		await json(await request.put(`${API}/blogs/${account.blog.id}/appearance`, {
			headers: account.headers,
			data: { embed_appearance: { version: 1, typography } }
		}));
		await page.goto(`${API}/dashboard`);
		await page.getByRole('button', { name: 'Settings for Browser blog', exact: true }).click();
		const section = page.locator('.appearance');
		const save = section.getByRole('button', { name: 'Save appearance', exact: true });
		const discard = section.getByRole('button', { name: 'Discard changes', exact: true });
		await expect(save).toBeDisabled();
		await expect(discard).toBeDisabled();
		await section.locator('summary').filter({ hasText: /^Typography$/ }).click();
		const size = section.getByLabel('Body size (%)', { exact: true });
		await size.fill('125');
		await expect(save).toBeEnabled();
		await discard.click();
		await expect(size).toHaveValue(typography.body_size ? '110' : '');
		await expect(save).toBeDisabled();
		await expect(discard).toBeDisabled();
		await expect(section.getByText('Unsaved changes', { exact: true })).toHaveCount(0);
	}
});

test('unconfigured v2 lists keep native nested spacing and configured links cover both states', async ({ page, request, account }) => {
	await createPost(request, account, 'nested', {
		status: 'published',
		content_markdown: '- Parent\n  - Child\n\n1. Parent\n   1. Child\n\n[Link](https://example.com)'
	});
	await page.goto(postUrl(account, 'nested', { v: '2' }));
	const nested = page.locator('.statesu-body ul ul, .statesu-body ol ol');
	await expect(nested).toHaveCount(2);
	for (const list of await nested.all()) {
		await expect(list).toHaveCSS('margin-block-start', '0px');
		await expect(list).toHaveCSS('margin-block-end', '0px');
	}
	const link = page.locator('.statesu-body a');
	await expect(link).toHaveCSS('color', 'rgb(0, 0, 238)');
	// Browser privacy deliberately hides visited colors from computed style.
	// Check the actual rule covers :any-link (both :link and :visited), then
	// verify that rule's saved color and host override in the real bundle.
	const selector = await link.evaluate((element) => {
		const sheet = element.getRootNode().querySelector('style').sheet;
		return [...sheet.cssRules].find((rule) => rule.style?.color.includes('--statesu-link-color'))?.selectorText;
	});
	expect(selector).toBe('.statesu-v2 .statesu-body a:any-link');
	await json(await request.put(`${API}/blogs/${account.blog.id}/appearance`, {
		headers: account.headers,
		data: { embed_appearance: { version: 1, colors: { link: '#123456' }, layout: { spacing: 24 } } }
	}));
	await page.reload();
	await expect(link).toHaveCSS('color', 'rgb(18, 52, 86)');
	for (const list of await nested.all()) await expect(list).toHaveCSS('margin-block-start', '24px');
	await page.goto(postUrl(account, 'nested', { v: '2', style: '#statesu-post { --statesu-link-color: #00ff00; }' }));
	await expect(link).toHaveCSS('color', 'rgb(0, 255, 0)');
});

test('the dashboard preview and the real embed share one computed style', async ({ page, request, account }) => {
	await json(await request.put(`${API}/blogs/${account.blog.id}/appearance`, {
		headers: account.headers,
		data: {
			embed_appearance: {
				version: 1,
				colors: { text: '#1a2b3c', link: '#7c3aed', muted: '#6e6e6e', background: '#ffffff' },
				typography: { body_size: 110, heading_scale: 120, line_height: 180 },
				layout: { max_width: 720, padding: 24, spacing: 16 },
				decoration: { border_width: 1, corner_radius: 8 }
			}
		}
	}));
	// The created post mirrors the editor's sample structures exactly, so
	// both surfaces render the same elements under the same tokens.
	await createPost(request, account, 'parity', {
		status: 'published',
		content_markdown:
			'A paragraph with a [link](https://example.com), some **bold** and *emphasis* text.\n\n' +
			'## Section heading\n\n' +
			'- First list item\n- Second list item\n\n' +
			'> A quoted line of text\n\n' +
			'```js\nconst ready = true;\n```\n\n' +
			`![Sample image](${API}/embed-preview.svg)`
	});

	const selectors = [
		'.statesu-title', '.statesu-body p', '.statesu-body ul', '.statesu-body blockquote',
		'.statesu-body pre', '.statesu-body a', '.statesu-body img'
	];
	const properties = ['color', 'fontFamily', 'fontSize', 'lineHeight', 'marginTop', 'marginBottom', 'paddingTop', 'maxWidth', 'borderRadius'];
	async function capture(locator) {
		return locator.evaluate((host, { selectors, properties }) => {
			const read = (element) => {
				const style = getComputedStyle(element);
				return Object.fromEntries(properties.map((name) => [name, style[name]]));
			};
			return Object.fromEntries(selectors.map((selector) => {
				const element = host.shadowRoot.querySelector(selector);
				return [selector, element ? read(element) : null];
			}));
		}, { selectors, properties });
	}

	await signIn(page, account);
	await page.getByRole('button', { name: 'Settings for Browser blog', exact: true }).click();
	// The preview shadow tree is built in an effect after mount; wait for
	// its content before measuring.
	await expect(page.locator('.preview-host .statesu-title')).toHaveText('Sample post');
	// Family is now inherited, so compare the two surfaces under the same host CSS.
	await page.locator('.preview-host').evaluate((host) => { host.style.fontFamily = 'Georgia, serif'; });
	const previewStyles = await capture(page.locator('.preview-host'));

	await page.goto(postUrl(account, 'parity', { v: '2', style: '#statesu-post { font-family: Georgia, serif; }' }));
	// The shadow root lives on the embed's host child, not on the target.
	await expect(page.locator('.statesu-title')).toHaveText('Post parity');
	const embedStyles2 = await capture(page.locator('[data-statesu-v2-host]'));
	expect(embedStyles2).toEqual(previewStyles);

	// Shadow isolation: a host rule targeting the embed's internals cannot
	// pierce the shadow root, while a variable on the target still inherits.
	await page.goto(postUrl(account, 'parity', {
		v: '2',
		style: '#statesu-post { --statesu-text-color: #00aa00; } #statesu-post p { color: #ff00ff !important; }'
	}));
	const paragraph = page.locator('.statesu-body p').first();
	await expect(paragraph).toHaveText(/A paragraph/);
	await expect.poll(() => paragraph.evaluate((el) => getComputedStyle(el).color)).toBe('rgb(0, 170, 0)');
});

test('the themed embed holds together on narrow viewports', async ({ page, request, account }) => {
	await json(await request.put(`${API}/blogs/${account.blog.id}/appearance`, {
		headers: account.headers,
		data: {
			embed_appearance: {
				version: 1,
				layout: { max_width: 720, padding: 24, spacing: 16 },
				decoration: { border_width: 1, corner_radius: 8 }
			}
		}
	}));
	await createPost(request, account, 'narrow', {
		status: 'published',
		content_markdown: `![Sample image](${API}/embed-preview.svg)\n\n- First list item\n- Second list item`
	});
	await page.setViewportSize({ width: 360, height: 720 });
	await page.goto(postUrl(account, 'narrow', { v: '2' }));
	const frame = page.locator('.statesu-v2');
	await expect(frame.locator('img')).toHaveCount(1);
	await expect.poll(() => frame.evaluate((element) => ({
		scroll: element.scrollWidth,
		client: element.clientWidth,
		padding: getComputedStyle(element).paddingLeft
	}))).toEqual({ scroll: expect.any(Number), client: expect.any(Number), padding: '24px' });
	const overflow = await frame.evaluate((element) => element.scrollWidth - element.clientWidth);
	expect(overflow).toBeLessThanOrEqual(1);
	const image = frame.locator('img');
	await image.scrollIntoViewIfNeeded();
	await expect.poll(() => image.evaluate((img) => img.naturalWidth > 0)).toBe(true);
	await expect.poll(() => image.evaluate((img) => img.clientWidth <= img.closest('article').clientWidth)).toBe(true);
});

test('authenticated stored XSS stays inert through update, publish, dashboard and embed', async ({ page, context, request, account }) => {
	const dialogs = [];
	const trackers = [];
	const errors = [];
	await context.addInitScript(() => { window.__xss = false; });
	page.on('dialog', async (dialog) => { dialogs.push(dialog.message()); await dialog.dismiss(); });
	page.on('pageerror', (error) => errors.push(error.message));
	context.on('request', (request) => {
		if (new URL(request.url()).pathname === '/tracker') trackers.push(request.url());
	});
	const payload = `# Safe heading

<script>window.__xss = true; alert('stored-xss')</script>
<img src="${HOST}/tracker" onerror="window.__xss=true">
<svg onload="window.__xss=true"><script>alert('svg')</script></svg>
<math><mtext><img src="${HOST}/tracker" onerror="window.__xss=true"></mtext></math>
<iframe src="${HOST}/tracker"></iframe>
<form id="statesu-post" name="__STATESU_EMBED_V1__"><input autofocus onfocus="window.__xss=true"></form>
<style>body{background:url('${HOST}/tracker')}</style>

[bad](javascript:alert%281%29) [entity](java&#115;cript:alert%281%29)
[data](data:text/html,boom) [contact](mailto:help@example.com)
![tracker](${HOST}/tracker)

[Safe link](/about) **normal formatting**`;
	const title = '<img src=x onerror="window.__xss=true">';
	const post = await createPost(request, account, 'stored-xss', { title, content_markdown: payload });
	const updated = `${payload}\n\nUpdated through the API.`;
	await patchPost(request, account, post, { content_markdown: updated });
	await patchPost(request, account, post, { status: 'published' });
	const publicPost = await json(await request.get(`${API}/public/blogs/${account.blog.slug}/posts/stored-xss`));
	expect(publicPost.content_markdown).toBe(updated);

	await signIn(page, account);
	await page.getByRole('button', { name: 'Browser blog', exact: true }).click();
	const row = page.getByRole('row').filter({ hasText: 'stored-xss' });
	await expect(row).toContainText(title);
	await row.getByRole('button', { name: 'Edit', exact: true }).click();
	await expect(page.getByLabel('Title', { exact: true })).toHaveValue(title);
	await expect(page.getByLabel('Markdown', { exact: true })).toHaveValue(updated);
	// The media renderer makes dashboard previews legitimate user content:
	// hostile Markdown still yields zero script-bearing elements in the
	// editor's rendered preview, and any image is sanitized by the shared
	// allowlist contract. App chrome (the blog-switcher chevron svg) sits
	// outside the editor, so scoping keeps the assertion about content.
	await expect(page.locator('.editor svg, .editor math, .editor iframe')).toHaveCount(0);
	const previewImages = page.locator('.editor img, .statesu-body img');
	const preview = await previewImages.evaluateAll((images) =>
		images.map((img) => ({
			handlers: [...img.attributes].some((attribute) => attribute.name.toLowerCase().startsWith('on')),
			loading: img.getAttribute('loading')
		})));
	for (const image of preview) {
		expect(image.handlers).toBe(false);
		expect(image.loading).toBe('lazy');
	}
	expect(await page.evaluate(() => window.__xss)).toBe(false);

	await page.goto(postUrl(account, 'stored-xss'));
	await expect(page.locator('.statesu-title')).toHaveText(title);
	await expect(page.locator('.statesu-body')).toContainText('Updated through the API.');
	await expect(page.locator('.statesu-body strong')).toHaveText('normal formatting');
	await expect(page.locator('.statesu-body')).toContainText('contact');
	const body = page.locator('.statesu-body');
	await expect(body.locator('script, img, svg, math, iframe, form, input, style, [id], [name]')).toHaveCount(0);
	const attributes = await body.locator('*').evaluateAll((nodes) => nodes.flatMap((node) => node.getAttributeNames()));
	expect(attributes.every((name) => ['href', 'title', 'target', 'rel'].includes(name))).toBe(true);
	const links = await body.locator('a').evaluateAll((nodes) => nodes.map((node) => ({
		href: node.href, target: node.target, rel: node.rel
	})));
	expect(links).toEqual([{ href: `${HOST}/about`, target: '_blank', rel: 'noopener noreferrer' }]);
	expect(await page.evaluate(() => window.__xss)).toBe(false);
	// Tracker requests now come exclusively from the media preview's
	// sanitized <img> elements: script, style, iframe and handler-driven
	// loaders never leave the page (window.__xss stays false above).
	expect(dialogs).toEqual([]);
	expect(trackers.every((url) => url === `${HOST}/tracker`)).toBe(true);
	expect(trackers.length).toBeGreaterThan(0);
	expect(errors).toEqual([]);
});

test('dashboard keeps invalid inputs editable, gates copying and adds origins only on Save', async ({ page, context, request, account }) => {
	await signIn(page, account);
	await page.getByRole('button', { name: 'Settings for Browser blog', exact: true }).click();
	const origin = page.getByLabel('Website address', { exact: true });
	const path = page.getByLabel('Posts path', { exact: true });
	const copy = page.getByRole('button', { name: 'Copy code', exact: true });
	await origin.fill('http://');
	await expect(page.getByRole('alert')).toContainText('Enter a valid site address');
	await expect(origin).toBeVisible();
	await expect(origin).toBeEditable();
	await expect(copy).toBeDisabled();
	await origin.fill(HOST);
	await path.fill('/news/posts');
	await expect(page.getByRole('alert')).toContainText('single lowercase segment');
	await expect(path).toBeEditable();
	await expect(copy).toBeDisabled();
	await path.fill('/');
	await expect(copy).toBeEnabled();
	await page.getByText('Copyable integration code', { exact: true }).click();
	const snippet = page.locator('.details-body pre code');
	await expect(snippet).toContainText(`src="${API}/embed/v2.js"`);
	await expect(snippet).toContainText('data-base-path="/"');
	await expect(snippet).toContainText(`data-blog="${account.blog.slug}"`);
	await context.grantPermissions(['clipboard-read', 'clipboard-write']);
	await copy.click();
	await expect(page.getByRole('button', { name: 'Copied!', exact: true })).toBeVisible();
	expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(await snippet.textContent());

	await origin.fill('https://new.example');
	await page.getByRole('button', { name: 'Add site origin to the list', exact: true }).click();
	const origins = page.getByLabel('Allowed origins', { exact: true });
	await expect(origins).toHaveValue(`${HOST}\nhttps://existing.example\nhttps://new.example`);
	const before = await json(await request.get(`${API}/blogs`, { headers: account.headers }));
	expect(before.find((blog) => blog.id === account.blog.id).origins).not.toContain('https://new.example');
	await page.getByRole('button', { name: 'Save settings', exact: true }).click();
	await expect(page.getByText('Settings saved.', { exact: true })).toBeVisible();
	const saved = await json(await request.get(`${API}/blogs`, { headers: account.headers }));
	expect(saved.find((blog) => blog.id === account.blog.id).origins).toEqual(expect.arrayContaining([HOST, 'https://existing.example', 'https://new.example']));
});

test('unsupported sanitizer renders the stored Markdown as text, never HTML', async ({ page, request, account }) => {
	const markdown = '# Not HTML\n\n[click](javascript:alert%281%29)\n\n<img src=x onerror="window.__xss=true">';
	await createPost(request, account, 'unsupported', { content_markdown: markdown, status: 'published' });
	await page.addInitScript(() => { window.__xss = false; });
	await page.goto(postUrl(account, 'unsupported', { unsupported: '1' }));
	const fallback = page.locator('pre.statesu-embed-fallback');
	await expect(fallback).toHaveText(markdown);
	await expect(fallback.locator('*')).toHaveCount(0);
	await expect(page.locator('#statesu-post a, #statesu-post img')).toHaveCount(0);
	expect(await page.evaluate(() => window.__xss)).toBe(false);
});

test('drafts, withdrawn and deleted posts stay private and foreign mutations are rejected', async ({ page, request, account }) => {
	const post = await createPost(request, account, 'lifecycle');
	const publicUrl = `${API}/public/blogs/${account.blog.slug}/posts/lifecycle`;
	expect((await request.get(publicUrl)).status()).toBe(404);
	const shell = await page.goto(postUrl(account, 'lifecycle'));
	expect(shell.status()).toBe(200); // A client-side 404 cannot change the host's HTTP status.
	await expect(page.getByRole('status')).toHaveText('No published post at this address.');
	await patchPost(request, account, post, { status: 'published' });
	await page.reload();
	await expect(page.locator('.statesu-title')).toHaveText('Post lifecycle');

	const outsider = await registerAccount(request);
	const foreignHeaders = { Authorization: `Bearer ${outsider.token}` };
	expect((await request.get(`${API}/blogs/${account.blog.id}/posts`, { headers: foreignHeaders })).status()).toBe(404);
	expect((await request.patch(`${API}/blogs/${account.blog.id}/posts/${post.id}`, {
		headers: foreignHeaders, data: { status: 'draft', title: 'Stolen' }
	})).status()).toBe(404);
	expect((await request.delete(`${API}/blogs/${account.blog.id}/posts/${post.id}`, { headers: foreignHeaders })).status()).toBe(404);
	expect((await json(await request.get(publicUrl))).title).toBe('Post lifecycle');

	await patchPost(request, account, post, { status: 'draft' });
	expect((await request.get(publicUrl)).status()).toBe(404);
	await page.reload();
	await expect(page.getByRole('status')).toHaveText('No published post at this address.');
	await patchPost(request, account, post, { status: 'published' });
	// Load the republished post before deleting so this also tests a warm cache.
	await page.reload();
	await expect(page.locator('.statesu-title')).toHaveText('Post lifecycle');
	expect((await request.delete(`${API}/blogs/${account.blog.id}/posts/${post.id}`, { headers: account.headers })).status()).toBe(204);
	expect((await request.get(publicUrl)).status()).toBe(404);
	await page.reload();
	await expect(page.getByRole('status')).toHaveText('No published post at this address.');
});

test('invalid URLs never fetch and pages outside the prefix remain untouched', async ({ page, account }) => {
	const deliveries = [];
	page.on('request', (request) => {
		if (request.url().includes('/public/blogs/')) deliveries.push(request.url());
	});
	for (const path of ['/blog/a/b', '/blog/a%2Fb', '/blog/%252F', '/blog/%E2%28', '/blog/Test', '/blog/test//']) {
		await page.goto(postUrl(account, '', { path }));
		await expect(page.getByRole('alert')).toHaveText('This URL is not a valid blog post address.');
	}
	await page.goto(postUrl(account, '', { path: '/blog' }));
	await expect(page.getByRole('status')).toContainText('This page hosts blog posts.');
	for (const path of ['/blogger', '/outside/page']) {
		await page.goto(postUrl(account, '', { path }));
		await expect(page.locator('#statesu-post')).toHaveText('Host placeholder');
		await expect(page.locator('.statesu-embed, style[data-statesu]')).toHaveCount(0);
	}
	expect(deliveries).toEqual([]);
});

test('the browser enforces exact-origin CORS and missing targets do not mutate the host', async ({ page, request, account }) => {
	await createPost(request, account, 'cors', { status: 'published' });
	await json(await request.put(`${API}/blogs/${account.blog.id}/origins`, {
		headers: account.headers, data: { origins: ['http://127.0.0.1:1'] }
	}));
	await page.goto(postUrl(account, 'cors'));
	await expect(page.getByRole('alert')).toContainText('could not be reached');
	await expect(page.getByRole('alert')).toContainText('site origin must be allowed');
	await expect(page.locator('.statesu-title')).toHaveCount(0);
	await json(await request.put(`${API}/blogs/${account.blog.id}/origins`, {
		headers: account.headers, data: { origins: [HOST] }
	}));
	await page.reload();
	await expect(page.locator('.statesu-title')).toHaveText('Post cors');
	const deliveries = [];
	page.on('request', (request) => {
		if (request.url().includes('/public/blogs/')) deliveries.push(request.url());
	});
	await page.goto(postUrl(account, 'cors', { target: 'missing' }));
	await expect(page.locator('#statesu-post')).toHaveText('Host placeholder');
	await expect(page.locator('.statesu-embed')).toHaveCount(0);
	expect(deliveries).toEqual([]);
});

test('network failure is safe and the production deadline cancels a stalled browser request', async ({ page, account }) => {
	// Fault injection at the HTTP boundary, never at window.fetch or init().
	const delivery = `${API}/public/blogs/${account.blog.slug}/posts/network`;
	await page.route(delivery, (route) => route.abort('failed'));
	await page.goto(postUrl(account, 'network'));
	await expect(page.getByRole('alert')).toContainText('could not be reached');
	await page.unroute(delivery);
	await page.route(delivery, () => {}); // No response: leave the real fetch pending.
	const cancelled = page.waitForEvent('requestfailed', {
		predicate: (request) => request.url() === delivery
	});
	await page.reload();
	await expect(page.getByRole('status')).toHaveText('Loading post…');
	await expect(page.getByRole('alert')).toContainText('did not answer in time', { timeout: 15_000 });
	expect((await cancelled).failure().errorText).toContain('ERR_ABORTED');
	await expect(page.locator('.statesu-title')).toHaveCount(0);
});

test('SSR image width pins render at the pinned width in Chromium and respect appearance overrides', async ({ page, request, account }) => {
	const wideSvg = '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="160" viewBox="0 0 320 160"><rect width="320" height="160" fill="#2563eb"/></svg>';
	await page.route('https://img.example/wide.svg', (route) =>
		route.fulfill({ status: 200, contentType: 'image/svg+xml', body: wideSvg })
	);

	await json(await request.put(`${API}/blogs/${account.blog.id}/pages`, {
		headers: account.headers,
		data: {
			page_settings: {
				version: 1,
				site_origin: 'https://customer.example',
				base_path: '/blog'
			}
		}
	}));
	await createPost(request, account, 'pinned-img', {
		status: 'published',
		content_markdown: '![Pinned](https://img.example/wide.svg){width=64}\n\n![Unpinned](https://img.example/wide.svg)'
	});

	const pageUrl = `${API}/public/blogs/${account.blog.slug}/pages/blog/pinned-img`;
	await page.goto(pageUrl);

	const pinned = page.locator('.statesu-body img[alt="Pinned"]');
	const unpinned = page.locator('.statesu-body img[alt="Unpinned"]');
	await expect(pinned).toBeVisible();
	await expect(unpinned).toBeVisible();

	const defaultMetrics = await page.evaluate(() => {
		const p = document.querySelector('.statesu-body img[alt="Pinned"]');
		const u = document.querySelector('.statesu-body img[alt="Unpinned"]');
		return {
			pinnedNatural: p.naturalWidth,
			pinnedWidth: Math.round(p.getBoundingClientRect().width),
			unpinnedWidth: Math.round(u.getBoundingClientRect().width)
		};
	});
	expect(defaultMetrics.pinnedNatural).toBe(320);
	expect(defaultMetrics.pinnedWidth).toBe(64);
	expect(defaultMetrics.unpinnedWidth).toBe(320);

	// On a narrow viewport (240px), max-width: 100% still constrains unpinned 320px images.
	await page.setViewportSize({ width: 240, height: 600 });
	const narrowWidth = await unpinned.evaluate((el) => Math.round(el.getBoundingClientRect().width));
	expect(narrowWidth).toBeLessThanOrEqual(240);

	// An explicit appearance image_width override applies across SSR images.
	await page.setViewportSize({ width: 1000, height: 800 });
	await json(await request.put(`${API}/blogs/${account.blog.id}/appearance`, {
		headers: account.headers,
		data: {
			embed_appearance: {
				version: 1,
				markdown: { image_width: 50 }
			}
		}
	}));
	await page.reload();
	const overrideWidth = await pinned.evaluate((el) => Math.round(el.getBoundingClientRect().width));
	expect(overrideWidth).toBeGreaterThan(200);
});

test('SSR page settings UI translates when switching dashboard language', async ({ page, account }) => {
	await signIn(page, account);
	await page.getByRole('button', { name: 'Settings for Browser blog', exact: true }).click();
	const pagesSection = page.locator('#pages');
	await expect(pagesSection.getByRole('heading', { name: 'SSR Pages (Reverse Proxy)' })).toBeVisible();

	await page.locator('.content-header').getByRole('combobox', { name: 'Language' }).selectOption('tr');
	await expect(pagesSection).toHaveAttribute('aria-label', 'SSR Sayfaları');
	await expect(pagesSection.getByRole('heading', { name: 'SSR Sayfaları (Ters Vekil)' })).toBeVisible();
	await expect(pagesSection.getByRole('button', { name: 'SSR sayfa ayarlarını kaydet' })).toBeVisible();

	await page.locator('.content-header').getByRole('combobox', { name: 'Dil' }).selectOption('de');
	await expect(pagesSection).toHaveAttribute('aria-label', 'SSR-Seiten');
	await expect(pagesSection.getByRole('heading', { name: 'SSR-Seiten (Reverse-Proxy)' })).toBeVisible();
});

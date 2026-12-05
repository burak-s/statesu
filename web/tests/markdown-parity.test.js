import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { JSDOM } from 'jsdom';

const fixture = JSON.parse(
	fs.readFileSync(new URL('../../tests/fixtures/markdown_parity.json', import.meta.url), 'utf8')
);

const dom = new JSDOM('<!doctype html><html><body></body></html>', {
	url: 'https://site.example/blog/post'
});
globalThis.window = dom.window;

const { buildMediaRenderer } = await import('../src/embed/media-renderer.js');
const mediaByUrl = new Map(fixture.media.map((item) => [item.source_url, item]));
const render = buildMediaRenderer(globalThis.window, mediaByUrl);
assert.ok(render, 'media renderer must be available under jsdom');

for (const entry of fixture.cases) {
	test(`markdown parity: ${entry.name}`, () => {
		const html = render(entry.markdown);
		for (const needle of entry.must_contain) {
			assert.ok(
				html.includes(needle),
				`case "${entry.name}" missing ${JSON.stringify(needle)}\nactual:\n${html}`
			);
		}
		for (const forbidden of entry.must_not_contain) {
			assert.ok(
				!html.includes(forbidden),
				`case "${entry.name}" unexpectedly contained ${JSON.stringify(forbidden)}\nactual:\n${html}`
			);
		}
	});
}

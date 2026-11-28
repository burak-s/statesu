import { MAX_SLUG_LENGTH, SLUG_PATTERN } from '../embed/url.js';

// Bound local reads; leave room for front matter on top of the Markdown body.
const MAX_FILE_BYTES = 272 * 1024;
const EXTENSION = /\.(md|markdown)$/i;

/** @typedef {{ title: string, slug: string, content_markdown: string, status: 'draft' }} Draft */

/** @param {File} file @returns {Promise<Draft>} */
export async function readMarkdownDraft(file) {
	if (!EXTENSION.test(file.name)) throw new Error('Choose a .md or .markdown file.');
	if (file.size > MAX_FILE_BYTES) throw new Error('This Markdown file is too large.');
	let markdown;
	try {
		markdown = new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer());
	} catch {
		throw new Error('Could not read this file as UTF-8.');
	}

	const { title, slug, body } = await splitFrontMatter(markdown.replace(/\r\n?/g, '\n'));
	const stem = file.name.replace(EXTENSION, '');
	return {
		title: title ?? stem.replace(/[-_]+/g, ' ').trim(),
		slug: slug ?? stem.normalize('NFKD').replace(/\p{M}/gu, '').toLowerCase()
			.replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, ''),
		content_markdown: body,
		status: 'draft'
	};
}

/** @param {Pick<Draft, 'title' | 'slug'>} draft */
export function draftProblem(draft) {
	if (!draft.title.trim()) return 'Enter a title.';
	if (draft.slug.length > MAX_SLUG_LENGTH || !SLUG_PATTERN.test(draft.slug)) {
		return 'Use up to 63 lowercase letters, digits and hyphens for the slug.';
	}
	return '';
}

/**
 * Imports ready draft rows sequentially, stopping immediately on HTTP 429 so
 * remaining files stay untouched and ready to resume after the rate-limit window.
 *
 * @param {{ draft: Draft | null, error: string, imported: boolean }[]} rows
 * @param {(draft: Draft) => Promise<{ ok: boolean, error?: string | null, status?: number, retryAfter?: number | null }>} send
 * @param {(result: any) => boolean} [shouldAbort]
 * @returns {Promise<{ aborted: boolean, rateLimitedError: string }>}
 */
export async function importDraftRows(rows, send, shouldAbort = () => false) {
	for (let index = 0; index < rows.length; index++) {
		const row = rows[index];
		if (!row.draft) continue;
		const result = await send(row.draft);
		if (shouldAbort(result)) return { aborted: true, rateLimitedError: '' };
		if (result.status === 429) {
			const remaining = rows.length - index;
			const wait = result.retryAfter ? `Wait ${result.retryAfter}s` : 'Wait a moment';
			const noun = remaining === 1 ? 'file' : 'files';
			return {
				aborted: false,
				rateLimitedError: `Rate limit reached. ${wait} and click Import drafts again to finish the remaining ${remaining} ${noun}.`
			};
		}
		row.imported = result.ok;
		row.error = result.error ?? '';
	}
	return { aborted: false, rateLimitedError: '' };
}

/** @param {string} markdown */
async function splitFrontMatter(markdown) {
	const opening = /^---[ \t]*\n/.exec(markdown);
	if (!opening) return { body: markdown };
	const rest = markdown.slice(opening[0].length);
	const closing = /^(?:---|\.\.\.)[ \t]*(?:\n|$)/m.exec(rest);
	const header = closing ? rest.slice(0, closing.index) : rest;
	// A Markdown horizontal rule at the start of a file isn't front matter
	// unless what follows looks like a YAML mapping.
	const hasFields = /^(?:[ \t]*(?:#[^\n]*)?\n)*[ \t]*(?:[\w.-]+|"[^"\n]+"|'[^'\n]+')[ \t]*:/.test(header);
	if (!closing) {
		if (hasFields) throw new Error('Front matter is missing its closing delimiter.');
		return { body: markdown };
	}
	const { isMap, parseDocument } = await import('yaml');
	const document = parseDocument(header);
	if (!hasFields && !isMap(document.contents)) return { body: markdown };
	if (document.errors.length || !isMap(document.contents)) throw new Error('Invalid YAML front matter.');
	return {
		title: textField(document.get('title'), 'title'),
		slug: textField(document.get('slug'), 'slug'),
		body: rest.slice(closing.index + closing[0].length)
	};
}

/** @param {unknown} value @param {string} key */
function textField(value, key) {
	if (value === undefined) return undefined;
	if (typeof value !== 'string') throw new Error(`Front matter ${key} must be text.`);
	return value.trim();
}

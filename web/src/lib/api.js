// Thin fetch client for the Statesu API. Browser sessions ride HttpOnly
// cookies; no token is ever stored in JavaScript persistence. Unsafe requests
// echo the readable CSRF cookie back as `X-CSRF-Token`. Responses use
// `{"error": "..."}` bodies, which surface directly in the UI.

const CSRF_COOKIE = '__Host-statesu_csrf';
const CSRF_HEADER = 'x-csrf-token';

/** @param {string} input */
export function isEmail(input) {
	return /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(input);
}

function readCsrfToken() {
	if (typeof document === 'undefined') return '';
	for (const pair of document.cookie.split(';')) {
		const [name, ...rest] = pair.trim().split('=');
		if (name === CSRF_COOKIE) return rest.join('=');
	}
	return '';
}

export const UNSAFE_METHODS = new Set(['POST', 'PUT', 'PATCH', 'DELETE']);

/**
 * @typedef {{ ok: true, data: any | null, error: null, unauthorized: false, status: number, retryAfter: null }} OkResult
 * @typedef {{ ok: false, data: any | null, error: string, unauthorized: boolean, status: number, retryAfter: number | null }} ErrResult
 * @typedef {OkResult | ErrResult} Result
 */

/**
 * @param {string} path
 * @param {{ method?: string, body?: unknown, responseType?: 'json' | 'blob' }} [options]
 * @returns {Promise<Result>}
 */
export async function request(path, { method = 'GET', body, responseType = 'json' } = {}) {
	const unsafe = UNSAFE_METHODS.has(method.toUpperCase());
	let response;
	try {
		/** @type {{ [key: string]: string }} */
		const headers = {};
		if (unsafe) headers[CSRF_HEADER] = readCsrfToken();
		if (body !== undefined) headers['Content-Type'] = 'application/json';
		response = await fetch(path, {
			method,
			headers,
			credentials: 'same-origin',
			body: body === undefined ? undefined : JSON.stringify(body)
		});
	} catch {
		return { ok: false, data: null, error: 'network error — is the API running?', unauthorized: false, status: 0, retryAfter: null };
	}

	return readResponse(response, responseType);
}

/**
 * @param {string} path
 * @param {{ body: Blob | File | ArrayBuffer | Uint8Array }} options Raw binary
 * (media upload). Session and CSRF semantics mirror `request`.
 * @returns {Promise<Result>}
 */
export async function requestRaw(path, { method = 'POST', body } = {}) {
	let response;
	try {
		response = await fetch(path, {
			method: method.toUpperCase(),
			headers: { [CSRF_HEADER]: readCsrfToken() },
			credentials: 'same-origin',
			body
		});
	} catch {
		return { ok: false, data: null, error: 'network error — is the API running?', unauthorized: false, status: 0, retryAfter: null };
	}
	return readResponse(response, 'json');
}

/** @param {Response} response @param {'json' | 'blob'} responseType @returns {Promise<Result>} */
async function readResponse(response, responseType) {
	const retryHeader = response.headers?.get('retry-after');
	const retryAfter = retryHeader && /^\d+$/.test(retryHeader.trim()) ? Number(retryHeader.trim()) : null;
	let data = null;
	try {
		data = await (response.ok && responseType === 'blob' ? response.blob() : response.json());
	} catch {
		if (response.ok && responseType === 'blob') {
			return { ok: false, data, error: 'The download was interrupted. Try again.', unauthorized: false, status: response.status, retryAfter: null };
		}
		// Some JSON responses (including 204) have no body.
	}
	if (response.status === 401) {
		return { ok: false, data, error: data?.error ?? 'unauthorized', unauthorized: true, status: response.status, retryAfter };
	}
	if (!response.ok) {
		return { ok: false, data, error: data?.error ?? `request failed with ${response.status}`, unauthorized: false, status: response.status, retryAfter };
	}
	return { ok: true, data, error: null, unauthorized: false, status: response.status, retryAfter: null };
}

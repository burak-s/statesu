import { setupI18n } from '@lingui/core';
import { getContext, setContext } from 'svelte';
import { messages as en } from './en.json?lingui';

const context = Symbol('i18n');
const storageKey = 'statesu_locale';
const loadCatalog = {
	tr: () => import('./tr.json?lingui'),
	de: () => import('./de.json?lingui'),
	fr: () => import('./fr.json?lingui'),
	it: () => import('./it.json?lingui')
};
export const localeNames = { en: 'English', tr: 'Türkçe', de: 'Deutsch', fr: 'Français', it: 'Italiano' };

export function provideI18n() {
	// Each layout owns its instance: prerender and hydration start in English.
	const catalogs = { en };
	const i18n = setupI18n({ locale: 'en', messages: catalogs });
	let locale = $state('en');
	let selection = 0;

	async function activate(next) {
		if (!Object.hasOwn(localeNames, next)) return false;
		const pending = ++selection;
		try {
			const messages = catalogs[next] ?? (await loadCatalog[next]()).messages;
			if (pending !== selection) return false;
			catalogs[next] = messages;
			i18n.loadAndActivate({ locale: next, messages });
			locale = next;
			return true;
		} catch {
			// A catalog fetch can fail offline; keep the current language.
			return false;
		}
	}

	return setContext(context, {
		get locale() { return locale; },
		t(id, values) {
			// Track the locale in Svelte when a translation is rendered or derived.
			if (!id) return '';
			return Object.hasOwn(catalogs[locale], id) ? i18n._(id, values) : id;
		},
		restore() {
			let saved;
			try { saved = localStorage.getItem(storageKey); } catch { /* storage is optional */ }
			if (Object.hasOwn(localeNames, saved)) {
				void activate(saved);
				return;
			}

			// Browser tags such as fr-CA use the matching base-language catalog.
			const preferences = navigator.languages?.length ? navigator.languages : [navigator.language];
			const detected = preferences.map((tag) => tag.toLowerCase().split('-')[0])
				.find((code) => Object.hasOwn(localeNames, code));
			if (detected) void activate(detected);
			// Without a match, keep the prerendered English locale.
		},
		async select(next) {
			if (!await activate(next)) return;
			try { localStorage.setItem(storageKey, next); } catch { /* storage is optional */ }
		}
	});
}

export function useI18n() {
	return getContext(context);
}

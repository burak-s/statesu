import { formatter } from '@lingui/format-json';

export default {
	sourceLocale: 'en',
	locales: ['en', 'tr', 'de', 'fr', 'it'],
	catalogs: [{ path: '<rootDir>/src/lib/i18n/{locale}' }],
	format: formatter({ style: 'minimal' })
};

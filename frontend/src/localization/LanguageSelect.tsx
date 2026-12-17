import { useSyncExternalStore } from 'react';
import { getLocale, setLocale, subscribeLocale, t, type Locale } from './index';
export function LanguageSelect() {
  const locale = useSyncExternalStore(subscribeLocale, getLocale, getLocale);
  return <select aria-label={t('Language')} value={locale}
    onChange={event => setLocale(event.target.value as Locale)}
    className="rounded border border-gray-300 bg-white p-1 text-sm text-gray-800 dark:border-gray-600 dark:bg-gray-800 dark:text-white">
    <option value="en">English</option><option value="es">Español</option><option value="de">Deutsch</option>
  </select>;
}

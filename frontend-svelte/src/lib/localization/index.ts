import messages from './messages.json';

export type Locale = 'en' | 'es' | 'de';
const listeners = new Set<(locale: Locale) => void>();
let current: Locale = 'en';
try {
  const saved = typeof localStorage !== 'undefined' ? localStorage.getItem('fusionpanel-locale') : null;
  if (saved === 'en' || saved === 'es' || saved === 'de') current = saved;
} catch {
  /* Storage can be disabled. */
}
if (typeof document !== 'undefined') document.documentElement.lang = current;

export const getLocale = (): Locale => current;

export const subscribeLocale = (listener: (locale: Locale) => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

export const locale = {
  subscribe(run: (value: Locale) => void) {
    run(current);
    return subscribeLocale(run);
  },
};

export function setLocale(next: Locale): void {
  current = next;
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('fusionpanel-locale', next);
    }
  } catch {
    /* Storage can be disabled. */
  }
  if (typeof document !== 'undefined') document.documentElement.lang = next;
  listeners.forEach((listener) => listener(current));
}

export function t(english: string, activeLocale: Locale = current): string {
  const translations = (messages as Record<string, string[]>)[english];
  return activeLocale === 'en' || !translations
    ? english
    : (translations[activeLocale === 'es' ? 0 : 1] ?? english);
}

import messages from './messages.json';

export type Locale = 'en' | 'es' | 'de';
const listeners = new Set<() => void>();
let current: Locale = 'en';
try {
  const saved = typeof localStorage !== 'undefined' ? localStorage.getItem('fusionpanel-locale') : null;
  if (saved === 'en' || saved === 'es' || saved === 'de') current = saved;
} catch { /* Storage can be disabled. */ }
if (typeof document !== 'undefined') document.documentElement.lang = current;
export const getLocale = () => current;
export const subscribeLocale = (listener: () => void) => {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
};
export function setLocale(locale: Locale) {
  current = locale;
  try { localStorage.setItem('fusionpanel-locale', locale); } catch { /* Storage can be disabled. */ }
  if (typeof document !== 'undefined') document.documentElement.lang = locale;
  listeners.forEach(listener => listener());
}
export function t(english: string): string {
  const translations = (messages as Record<string, string[]>)[english];
  return current === 'en' || !translations ? english : translations[current === 'es' ? 0 : 1] ?? english;
}

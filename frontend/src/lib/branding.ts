import type { WhiteLabelProfile } from './types/admin_ext';

export type Brand = Pick<
  WhiteLabelProfile,
  'brand_name' | 'logo_url' | 'primary_color' | 'custom_domain' | 'footer_text'
>;

export interface AccentPreset {
  id: string;
  label: string;
  hex: string;
}

export const ACCENT_STORAGE_KEY = 'fusionpanel_accent_color';
export const DEFAULT_ACCENT_COLOR = '#1d4ed8';

export const ACCENT_PRESETS: readonly AccentPreset[] = [
  { id: 'blue', label: 'Blue', hex: '#1d4ed8' },
  { id: 'emerald', label: 'Emerald', hex: '#059669' },
  { id: 'violet', label: 'Violet', hex: '#7c3aed' },
  { id: 'amber', label: 'Amber', hex: '#d97706' },
  { id: 'rose', label: 'Rose', hex: '#e11d48' },
] as const;

const HEX_COLOR_RE = /^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/i;

const fallback: Brand = {
  brand_name: 'FusionPanel',
  logo_url: null,
  primary_color: DEFAULT_ACCENT_COLOR,
  custom_domain: null,
  footer_text: null,
};

const listeners = new Set<(value: Brand) => void>();
const accentListeners = new Set<(value: string) => void>();

export function isValidHexColor(value: unknown): value is string {
  return typeof value === 'string' && HEX_COLOR_RE.test(value.trim());
}

export function normalizeHexColor(hex: string): string {
  const trimmed = hex.trim().toLowerCase();
  if (trimmed.length === 4) {
    return `#${trimmed[1]}${trimmed[1]}${trimmed[2]}${trimmed[2]}${trimmed[3]}${trimmed[3]}`;
  }
  return trimmed;
}

function parseHexRgb(hex: string): [number, number, number] | null {
  if (!isValidHexColor(hex)) return null;
  const norm = normalizeHexColor(hex);
  const r = parseInt(norm.slice(1, 3), 16);
  const g = parseInt(norm.slice(3, 5), 16);
  const b = parseInt(norm.slice(5, 7), 16);
  return [r, g, b];
}

function srgbToLinear(channel: number): number {
  const c = channel / 255;
  return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
}

export function getRelativeLuminance(hex: string): number {
  const rgb = parseHexRgb(hex);
  if (!rgb) return 0;
  const [r, g, b] = rgb.map(srgbToLinear);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function getContrastRatio(hexA: string, hexB: string): number {
  const lumA = getRelativeLuminance(hexA);
  const lumB = getRelativeLuminance(hexB);
  const lighter = Math.max(lumA, lumB);
  const darker = Math.min(lumA, lumB);
  return (lighter + 0.05) / (darker + 0.05);
}

export function getAccessibleForeground(bgHex: string): '#ffffff' | '#000000' {
  const whiteContrast = getContrastRatio(bgHex, '#ffffff');
  const blackContrast = getContrastRatio(bgHex, '#000000');
  return whiteContrast >= blackContrast ? '#ffffff' : '#000000';
}

function readSavedAccent(): string | null {
  try {
    if (typeof localStorage !== 'undefined') {
      const saved = localStorage.getItem(ACCENT_STORAGE_KEY);
      if (isValidHexColor(saved)) {
        return normalizeHexColor(saved);
      }
    }
  } catch {
    /* Storage can be disabled. */
  }
  return null;
}

function safeBrand(value: Brand): Brand {
  const logo = value.logo_url;
  let safeLogo: string | null = null;
  if (typeof logo === 'string' && typeof window !== 'undefined') {
    try {
      const url = new URL(logo, window.location.origin);
      if ((url.protocol === 'https:' || url.origin === window.location.origin) && !url.username && !url.password) {
        safeLogo = url.href;
      }
    } catch {
      /* Invalid logo URL. */
    }
  }
  return {
    brand_name:
      typeof value.brand_name === 'string' && value.brand_name.trim()
        ? value.brand_name.trim().slice(0, 100)
        : fallback.brand_name,
    primary_color: isValidHexColor(value.primary_color)
      ? normalizeHexColor(value.primary_color)
      : fallback.primary_color,
    logo_url: safeLogo,
    custom_domain: value.custom_domain || null,
    footer_text: typeof value.footer_text === 'string' ? value.footer_text.slice(0, 500) : null,
  };
}

let currentBrand: Brand = fallback;
let customAccent: string | null = readSavedAccent();

try {
  if (typeof localStorage !== 'undefined' && typeof window !== 'undefined') {
    const cached = JSON.parse(localStorage.getItem('fusionpanel-domain-brand') || 'null') as Brand | null;
    if (cached?.custom_domain && cached.custom_domain.toLowerCase() === window.location.hostname.toLowerCase()) {
      currentBrand = safeBrand(cached);
    }
  }
} catch {
  /* No trusted domain-specific cache. */
}

export function getAccentColor(): string {
  const saved = readSavedAccent();
  if (saved) {
    customAccent = saved;
    return saved;
  }
  customAccent = null;
  return currentBrand.primary_color;
}

function applyStyle() {
  if (typeof document === 'undefined') return;
  const effectiveAccent = getAccentColor();
  const fg = getAccessibleForeground(effectiveAccent);
  document.documentElement.style.setProperty('--brand-primary', effectiveAccent);
  document.documentElement.style.setProperty('--brand-primary-fg', fg);
  document.title = currentBrand.brand_name;
}

applyStyle();

export function setAccentColor(hex: string): string {
  if (!isValidHexColor(hex)) {
    return getAccentColor();
  }
  const normalized = normalizeHexColor(hex);
  customAccent = normalized;
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(ACCENT_STORAGE_KEY, normalized);
    }
  } catch {
    /* Storage can be disabled. */
  }
  applyStyle();
  accentListeners.forEach((listener) => listener(normalized));
  return normalized;
}

export function resetAccentColor(): void {
  customAccent = null;
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.removeItem(ACCENT_STORAGE_KEY);
    }
  } catch {
    /* Storage can be disabled. */
  }
  applyStyle();
  accentListeners.forEach((listener) => listener(getAccentColor()));
}

export function applyBrand(profile: Brand): void {
  currentBrand = safeBrand(profile);
  try {
    if (typeof localStorage !== 'undefined' && typeof window !== 'undefined') {
      if (currentBrand.custom_domain?.toLowerCase() === window.location.hostname.toLowerCase()) {
        localStorage.setItem('fusionpanel-domain-brand', JSON.stringify(currentBrand));
      } else {
        localStorage.removeItem('fusionpanel-domain-brand');
      }
    }
  } catch {
    /* Storage can be disabled. */
  }
  applyStyle();
  listeners.forEach((listener) => listener(currentBrand));
  accentListeners.forEach((listener) => listener(getAccentColor()));
}

export function resetBrand(): void {
  currentBrand = fallback;
  customAccent = readSavedAccent();
  try {
    if (typeof localStorage !== 'undefined' && typeof window !== 'undefined') {
      const cached = JSON.parse(localStorage.getItem('fusionpanel-domain-brand') || 'null') as Brand | null;
      if (cached?.custom_domain?.toLowerCase() === window.location.hostname.toLowerCase()) {
        currentBrand = safeBrand(cached);
      }
    }
  } catch {
    /* No domain-specific cache. */
  }
  applyStyle();
  listeners.forEach((listener) => listener(currentBrand));
  accentListeners.forEach((listener) => listener(getAccentColor()));
}

export function getBrand(): Brand {
  return currentBrand;
}

export const subscribeBrand = (listener: (value: Brand) => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

export const brandStore = {
  subscribe(run: (value: Brand) => void) {
    run(currentBrand);
    return subscribeBrand(run);
  },
};

export const accentStore = {
  subscribe(run: (value: string) => void) {
    run(getAccentColor());
    accentListeners.add(run);
    return () => {
      accentListeners.delete(run);
    };
  },
};

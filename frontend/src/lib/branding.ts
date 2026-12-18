import type { WhiteLabelProfile } from './types/admin_ext';

export type Brand = Pick<
  WhiteLabelProfile,
  'brand_name' | 'logo_url' | 'primary_color' | 'custom_domain' | 'footer_text'
>;

const fallback: Brand = {
  brand_name: 'FusionPanel',
  logo_url: null,
  primary_color: '#2563eb',
  custom_domain: null,
  footer_text: null,
};

const listeners = new Set<(value: Brand) => void>();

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
    primary_color: /^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/i.test(value.primary_color)
      ? value.primary_color
      : fallback.primary_color,
    logo_url: safeLogo,
    custom_domain: value.custom_domain || null,
    footer_text: typeof value.footer_text === 'string' ? value.footer_text.slice(0, 500) : null,
  };
}

let currentBrand: Brand = fallback;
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

function applyStyle() {
  if (typeof document === 'undefined') return;
  document.documentElement.style.setProperty('--brand-primary', currentBrand.primary_color);
  document.title = currentBrand.brand_name;
}

applyStyle();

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
}

export function resetBrand(): void {
  currentBrand = fallback;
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

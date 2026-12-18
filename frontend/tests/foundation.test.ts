import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { get } from 'svelte/store';
import { getLocale, setLocale, subscribeLocale, t } from '$lib/localization';
import { applyBrand, resetBrand, brandStore } from '$lib/branding';
import { SessionManager } from '$lib/auth/session';
import LanguageSelect from '$lib/localization/LanguageSelect.svelte';
import DashboardLayout from '$lib/components/layout/DashboardLayout.svelte';
import { goto } from '$app/navigation';
import { api } from '$lib/api';

describe('localization', () => {
  beforeEach(() => {
    localStorage.clear();
    setLocale('en');
  });

  it('returns English by default and translates to es and de', () => {
    expect(getLocale()).toBe('en');
    expect(t('Dashboard')).toBe('Dashboard');

    setLocale('es');
    expect(getLocale()).toBe('es');
    expect(document.documentElement.lang).toBe('es');
    expect(t('Dashboard')).toBe('Panel');

    setLocale('de');
    expect(getLocale()).toBe('de');
    expect(document.documentElement.lang).toBe('de');
    expect(t('Dashboard')).toBe('Übersicht');
  });

  it('falls back to English for unknown keys and notifies subscribers', () => {
    expect(t('NonExistentKey123')).toBe('NonExistentKey123');

    const listener = vi.fn();
    const unsub = subscribeLocale(listener);
    setLocale('es');
    expect(listener).toHaveBeenCalledWith('es');
    unsub();
    setLocale('en');
    expect(listener).toHaveBeenCalledTimes(1);
  });
});

describe('branding', () => {
  beforeEach(() => {
    localStorage.clear();
    resetBrand();
  });

  it('applies brand styles, title, and sanitizes unsafe values', () => {
    applyBrand({
      brand_name: 'AcmeHost',
      primary_color: '#10b981',
      logo_url: 'https://cdn.example.com/logo.png',
      custom_domain: null,
      footer_text: 'Powered by Acme',
    });

    const current = get(brandStore);
    expect(current.brand_name).toBe('AcmeHost');
    expect(current.primary_color).toBe('#10b981');
    expect(current.logo_url).toBe('https://cdn.example.com/logo.png');
    expect(document.title).toBe('AcmeHost');
    expect(document.documentElement.style.getPropertyValue('--brand-primary')).toBe('#10b981');

    applyBrand({
      brand_name: '   ',
      primary_color: 'red;alert(1)',
      logo_url: 'javascript:alert(1)',
      custom_domain: null,
      footer_text: null,
    });
    const sanitized = get(brandStore);
    expect(sanitized.brand_name).toBe('FusionPanel');
    expect(sanitized.primary_color).toBe('#1d4ed8');
    expect(sanitized.logo_url).toBeNull();
  });

  it('resets back to default FusionPanel brand', () => {
    applyBrand({
      brand_name: 'Custom',
      primary_color: '#ff0000',
      logo_url: null,
      custom_domain: null,
      footer_text: null,
    });
    resetBrand();
    expect(get(brandStore).brand_name).toBe('FusionPanel');
    expect(document.title).toBe('FusionPanel');
  });
});

describe('SessionManager', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('tracks authentication marker in localStorage', () => {
    expect(SessionManager.isAuthenticated()).toBe(false);
    SessionManager.markAuthenticated();
    expect(SessionManager.isAuthenticated()).toBe(true);
    SessionManager.clear();
    expect(SessionManager.isAuthenticated()).toBe(false);
  });
});

describe('LanguageSelect.svelte', () => {
  beforeEach(() => {
    localStorage.clear();
    setLocale('en');
  });

  it('renders language options and updates locale on change', async () => {
    render(LanguageSelect);
    const select = screen.getByLabelText('Language') as HTMLSelectElement;
    expect(select.value).toBe('en');

    await fireEvent.change(select, { target: { value: 'de' } });
    expect(getLocale()).toBe('de');
    expect(select.value).toBe('de');
  });
});

describe('DashboardLayout.svelte', () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.classList.remove('dark');
    setLocale('en');
    resetBrand();
    vi.restoreAllMocks();
    vi.spyOn(api, 'getWhiteLabelProfile').mockRejectedValue(new Error('offline'));
    vi.spyOn(api, 'logout').mockResolvedValue(undefined);
  });

  it('renders brand name and navigation links', () => {
    render(DashboardLayout);
    expect(screen.getByText('FusionPanel')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Dashboard' })).toHaveAttribute('href', '/');
    expect(screen.getByRole('link', { name: 'Websites' })).toHaveAttribute('href', '/websites');
    expect(screen.getByRole('link', { name: 'Observability' })).toHaveAttribute('href', '/observability');
  });

  it('toggles dark mode and handles logout', async () => {
    SessionManager.markAuthenticated();
    render(DashboardLayout);

    expect(document.documentElement.classList.contains('dark')).toBe(true);
    expect(localStorage.getItem('theme')).toBe('dark');

    const toggle = screen.getByRole('button', { name: 'Toggle dark mode' });
    await fireEvent.click(toggle);
    expect(document.documentElement.classList.contains('dark')).toBe(false);
    expect(localStorage.getItem('theme')).toBe('light');

    await fireEvent.click(toggle);
    expect(document.documentElement.classList.contains('dark')).toBe(true);
    expect(localStorage.getItem('theme')).toBe('dark');

    const logoutBtn = screen.getByRole('button', { name: 'Logout' });
    await fireEvent.click(logoutBtn);

    await waitFor(() => {
      expect(SessionManager.isAuthenticated()).toBe(false);
      expect(goto).toHaveBeenCalledWith('/login');
    });
  });
});

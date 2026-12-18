import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { get } from 'svelte/store';
import DashboardLayout from '$lib/components/layout/DashboardLayout.svelte';
import {
  ACCENT_PRESETS,
  ACCENT_STORAGE_KEY,
  DEFAULT_ACCENT_COLOR,
  accentStore,
  getAccessibleForeground,
  getContrastRatio,
  resetAccentColor,
  resetBrand,
  setAccentColor,
} from '$lib/branding';
import { setLocale } from '$lib/localization';
import { api } from '$lib/api';

describe('Sprint 132: Black Theme Default, Accent Customization & Modern UI Tokens', () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.classList.remove('dark');
    document.documentElement.style.removeProperty('--brand-primary');
    document.documentElement.style.removeProperty('--brand-primary-fg');
    setLocale('en');
    resetBrand();
    resetAccentColor();
    vi.restoreAllMocks();
    vi.spyOn(api, 'getWhiteLabelProfile').mockRejectedValue(new Error('offline'));
    vi.spyOn(api, 'logout').mockResolvedValue(undefined);
  });

  it('defaults to pure black dark theme when no theme preference is saved', () => {
    const { container } = render(DashboardLayout);

    expect(document.documentElement.classList.contains('dark')).toBe(true);
    expect(localStorage.getItem('theme')).toBe('dark');
    expect(container.querySelector('.dark\\:bg-black')).not.toBeNull();
  });

  it('respects saved light theme preference and toggles cleanly between dark and light', async () => {
    localStorage.setItem('theme', 'light');
    render(DashboardLayout);

    expect(document.documentElement.classList.contains('dark')).toBe(false);
    expect(localStorage.getItem('theme')).toBe('light');

    const toggle = screen.getByRole('button', { name: 'Toggle dark mode' });
    await fireEvent.click(toggle);
    expect(document.documentElement.classList.contains('dark')).toBe(true);
    expect(localStorage.getItem('theme')).toBe('dark');

    await fireEvent.click(toggle);
    expect(document.documentElement.classList.contains('dark')).toBe(false);
    expect(localStorage.getItem('theme')).toBe('light');
  });

  it('renders accent color customization popover with all presets and persists selection in localStorage', async () => {
    render(DashboardLayout);

    expect(get(accentStore)).toBe(DEFAULT_ACCENT_COLOR);

    const customizeBtn = screen.getByRole('button', { name: 'Customize accent color' });
    await fireEvent.click(customizeBtn);

    const dialog = screen.getByRole('dialog', { name: 'Accent Color' });
    expect(dialog).toBeInTheDocument();
    expect(screen.getByText('Live Preview')).toBeInTheDocument();

    for (const preset of ACCENT_PRESETS) {
      expect(screen.getByRole('button', { name: preset.label })).toBeInTheDocument();
    }

    const violetBtn = screen.getByRole('button', { name: 'Violet' });
    await fireEvent.click(violetBtn);

    expect(localStorage.getItem(ACCENT_STORAGE_KEY)).toBe('#7c3aed');
    expect(get(accentStore)).toBe('#7c3aed');
    expect(document.documentElement.style.getPropertyValue('--brand-primary')).toBe('#7c3aed');
    expect(document.documentElement.style.getPropertyValue('--brand-primary-fg')).toBe('#ffffff');
    expect(violetBtn).toHaveAttribute('aria-pressed', 'true');

    const resetBtn = screen.getByRole('button', { name: 'Reset' });
    await fireEvent.click(resetBtn);
    expect(localStorage.getItem(ACCENT_STORAGE_KEY)).toBeNull();
    expect(get(accentStore)).toBe(DEFAULT_ACCENT_COLOR);
  });

  it('restores persisted accent color from localStorage and guarantees WCAG AA contrast for all presets', () => {
    localStorage.setItem(ACCENT_STORAGE_KEY, '#d97706');
    resetBrand();

    expect(get(accentStore)).toBe('#d97706');
    expect(document.documentElement.style.getPropertyValue('--brand-primary')).toBe('#d97706');
    expect(document.documentElement.style.getPropertyValue('--brand-primary-fg')).toBe('#000000');

    for (const preset of ACCENT_PRESETS) {
      const applied = setAccentColor(preset.hex);
      const fg = getAccessibleForeground(applied);
      const ratio = getContrastRatio(applied, fg);
      expect(ratio).toBeGreaterThanOrEqual(4.5);
      expect(document.documentElement.style.getPropertyValue('--brand-primary-fg')).toBe(fg);
    }
  });

  it('defines black theme tokens and reusable modern form/modal utility classes in app.css', async () => {
    // @ts-expect-error node:fs is available in the Vitest Node runtime
    const { readFileSync } = await import('node:fs');
    // @ts-expect-error node:path is available in the Vitest Node runtime
    const { resolve } = await import('node:path');
    // @ts-expect-error process is available in the Vitest Node runtime
    const appCss = readFileSync(resolve(process.cwd(), 'src/app.css'), 'utf-8') as string;

    expect(appCss).toContain('--fp-bg-canvas: #000000');
    expect(appCss).toContain('--fp-bg-surface: #09090b');
    expect(appCss).toContain('--brand-primary:');
    expect(appCss).toContain('--brand-primary-fg:');

    const requiredClasses = [
      '.fp-input',
      '.fp-select',
      '.fp-btn-primary',
      '.fp-btn-secondary',
      '.fp-modal-surface',
      '.fp-card',
    ];
    for (const cls of requiredClasses) {
      expect(appCss).toContain(cls);
    }

    expect(appCss).toContain('rounded-lg');
    expect(appCss).toContain('focus-visible:ring-2');
    expect(appCss).toContain('disabled:');
  });
});

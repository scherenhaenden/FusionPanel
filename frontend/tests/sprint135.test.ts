import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { SessionManager } from '$lib/auth/session';
import { resetBrand } from '$lib/branding';
import { setLocale } from '$lib/localization';
import LoginPage from '../src/routes/login/+page.svelte';

describe('Sprint 135: Login & CLI Bootstrap Onboarding Clarity', () => {
  beforeEach(() => {
    localStorage.clear();
    SessionManager.clear();
    setLocale('en');
    resetBrand();
    vi.restoreAllMocks();
  });

  it('renders login form with Sprint 132 black-theme-first tokens and accessible inputs', () => {
    const { container } = render(LoginPage);

    const root = container.firstElementChild as HTMLElement;
    expect(root.className).toContain('dark:bg-black');
    expect(root.className).toContain('bg-slate-50');

    const usernameInput = screen.getByPlaceholderText('Username');
    const passwordInput = screen.getByPlaceholderText('Password');
    const submitButton = screen.getByRole('button', { name: /sign in/i });

    expect(usernameInput).toHaveClass('fp-input');
    expect(passwordInput).toHaveClass('fp-input');
    expect(submitButton).toHaveClass('fp-btn-primary');
    expect(usernameInput.closest('.fp-card')).not.toBeNull();
  });

  it('renders collapsible First-Time Operator Onboarding box with CLI bootstrap command', async () => {
    render(LoginPage);

    const summary = screen.getByText('First-Time Operator Onboarding');
    const details = summary.closest('details') as HTMLDetailsElement;
    expect(details).not.toBeNull();
    expect(details).toHaveClass('fp-card');
    expect(details.open).toBe(false);

    await fireEvent.click(summary);
    expect(details.open).toBe(true);

    expect(screen.getByText('/etc/fusionpanel/initial-credentials.txt')).toBeInTheDocument();
    expect(screen.getByText('API Admin Token')).toBeInTheDocument();
    expect(screen.getByText('Bearer')).toBeInTheDocument();
    expect(screen.getByText('operator username & password')).toBeInTheDocument();
    expect(
      screen.getByText('fusionpanel-cli bootstrap operator --username admin --password <PASSWORD>')
    ).toBeInTheDocument();
  });
});

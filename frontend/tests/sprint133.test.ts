import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import DatabasesPage from '../src/routes/databases/+page.svelte';
import CreateSiteModal from '../src/routes/websites/CreateSiteModal.svelte';
import BackupModal from '../src/routes/backups/BackupModal.svelte';
import RestoreWizard from '../src/routes/backups/RestoreWizard.svelte';
import { setLocale } from '$lib/localization';
import { api } from '$lib/api';

describe('Sprint 133: Create Database Modal & Dialog Contrast (Light + Black Themes)', () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.classList.add('dark');
    setLocale('en');
    vi.restoreAllMocks();
    vi.spyOn(api, 'getDatabases').mockResolvedValue([]);
    vi.spyOn(api, 'getCapabilities').mockResolvedValue({
      capabilities: {
        'database.backup': { available: false, reason: 'not_implemented' },
        'database.restore': { available: false, reason: 'not_implemented' },
      },
    } as never);
  });

  it('renders Create Database modal with fp-modal-surface, fp-input, fp-select, and proper enabled/disabled buttons', async () => {
    render(DatabasesPage);

    const openBtn = await screen.findByRole('button', { name: 'Create Database' });
    await fireEvent.click(openBtn);

    const dialog = screen.getByRole('dialog');
    expect(dialog).toBeInTheDocument();

    const surface = dialog.querySelector('.fp-modal-surface');
    expect(surface).not.toBeNull();
    expect(surface?.className).not.toContain('bg-white');

    const heading = screen.getByRole('heading', { name: 'Create New Database' });
    expect(heading.className).toContain('text-gray-900');
    expect(heading.className).toContain('dark:text-zinc-100');

    const engineSelect = screen.getByLabelText('Engine:') as HTMLSelectElement;
    expect(engineSelect.className).toContain('fp-select');

    const nameInput = screen.getByLabelText('Database Name:') as HTMLInputElement;
    expect(nameInput.className).toContain('fp-input');

    const cancelBtn = screen.getByRole('button', { name: 'Cancel' });
    expect(cancelBtn.className).toContain('fp-btn-secondary');

    const createBtn = screen.getByRole('button', { name: 'Create' }) as HTMLButtonElement;
    expect(createBtn.className).toContain('fp-btn-primary');
    expect(createBtn.className).toContain('disabled:opacity-50');
    expect(createBtn.disabled).toBe(true);

    await fireEvent.input(nameInput, { target: { value: 'app_db' } });
    expect(createBtn.disabled).toBe(false);
  });

  it('renders CreateSiteModal with fp-modal-surface, fp-input, fp-select, and preserves selectors', async () => {
    render(CreateSiteModal, {
      props: {
        isOpen: true,
        isSubmitting: false,
        submitError: null,
        onClose: vi.fn(),
        onSubmit: vi.fn(),
      },
    });

    const dialog = screen.getByRole('dialog');
    expect(dialog.className).toContain('fp-modal-surface');
    expect(dialog.className).not.toContain('bg-white');

    const domainInput = screen.getByLabelText('Domain name') as HTMLInputElement;
    expect(domainInput.className).toContain('fp-input');
    expect(domainInput.disabled).toBe(false);

    const runtimeRadio = screen.getByLabelText('Managed runtime (Node.js / Python)');
    await fireEvent.click(runtimeRadio);

    const runtimeSelect = screen.getByLabelText('Runtime') as HTMLSelectElement;
    expect(runtimeSelect.className).toContain('fp-select');

    const cancelBtn = screen.getByRole('button', { name: 'Cancel' });
    expect(cancelBtn.className).toContain('fp-btn-secondary');

    const submitBtn = screen.getByRole('button', { name: 'Create website' });
    expect(submitBtn.className).toContain('fp-btn-primary');
  });

  it('disables CreateSiteModal inputs and buttons cleanly when isSubmitting is true', () => {
    render(CreateSiteModal, {
      props: {
        isOpen: true,
        isSubmitting: true,
        submitError: null,
        onClose: vi.fn(),
        onSubmit: vi.fn(),
      },
    });

    const domainInput = screen.getByLabelText('Domain name') as HTMLInputElement;
    expect(domainInput.disabled).toBe(true);

    const cancelBtn = screen.getByRole('button', { name: 'Cancel' }) as HTMLButtonElement;
    expect(cancelBtn.disabled).toBe(true);

    const submitBtn = screen.getByRole('button', { name: 'Submitting…' }) as HTMLButtonElement;
    expect(submitBtn.disabled).toBe(true);
    expect(submitBtn.className).toContain('disabled:opacity-50');
  });

  it('renders BackupModal and RestoreWizard with theme-adaptive fp-modal-surface and fp-input classes', () => {
    const { unmount } = render(BackupModal, {
      props: {
        isOpen: true,
        sites: [],
        databases: [],
        onClose: vi.fn(),
        onCreate: vi.fn(),
      },
    });

    const backupDialog = screen.getByRole('dialog');
    expect(backupDialog.querySelector('.fp-modal-surface')).not.toBeNull();
    expect(screen.getByLabelText('Target Scope').className).toContain('fp-select');
    expect(screen.getByLabelText('Base Directory').className).toContain('fp-input');
    expect(screen.getByRole('button', { name: 'Cancel' }).className).toContain('fp-btn-secondary');
    expect(screen.getByRole('button', { name: 'Start Backup' }).className).toContain('fp-btn-primary');
    unmount();

    render(RestoreWizard, {
      props: {
        backup: {
          id: 'b-1',
          archive_key: 'app-2026.tar.zst',
          target: { kind: 'database', id: 'db-1' },
          destination_kind: 'local',
          destination_summary: '/var/backups/fusionpanel/app-2026.tar.zst',
          state: 'completed',
          created_at: '2026-01-01T00:00:00Z',
        } as never,
        sites: [],
        databases: [],
        onClose: vi.fn(),
        onConfirmRestore: vi.fn(),
      },
    });

    const restoreDialog = screen.getByRole('dialog');
    expect(restoreDialog.querySelector('.fp-modal-surface')).not.toBeNull();
    const confirmBtn = screen.getByRole('button', { name: 'Confirm Restore' }) as HTMLButtonElement;
    expect(confirmBtn.disabled).toBe(true);
    expect(confirmBtn.className).toContain('disabled:opacity-50');
  });

  it('audits all target route/modal files so no unstyled bg-white appears without dark-mode styling', async () => {
    // @ts-expect-error node:fs is available in the Vitest Node runtime
    const { readFileSync } = await import('node:fs');
    // @ts-expect-error node:path is available in the Vitest Node runtime
    const { resolve } = await import('node:path');

    const auditedFiles = [
      'src/routes/databases/+page.svelte',
      'src/routes/websites/CreateSiteModal.svelte',
      'src/routes/containers/+page.svelte',
      'src/routes/backups/BackupModal.svelte',
      'src/routes/backups/RestoreWizard.svelte',
      'src/routes/mail/+page.svelte',
      'src/routes/dns/+page.svelte',
      'src/routes/cron/+page.svelte',
    ];

    for (const relPath of auditedFiles) {
      // @ts-expect-error process is available in the Vitest Node runtime
      const content = readFileSync(resolve(process.cwd(), relPath), 'utf-8') as string;
      const lines = content.split('\n');
      for (const line of lines) {
        if (line.includes('bg-white')) {
          expect(line, `${relPath} has bg-white without dark: class`).toMatch(/dark:bg-/);
        }
      }

      if (relPath.endsWith('cron/+page.svelte')) {
        expect(content).toContain('fp-card');
      } else {
        expect(content).toContain('fp-modal-surface');
      }
      expect(content).toContain('fp-input');
      expect(content).toContain('fp-btn-secondary');
    }
  });
});

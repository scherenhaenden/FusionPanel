import React from 'react';
import { render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { PluginExtensions } from '../components/PluginExtensions';
import { getPluginExtensions } from '../api/pluginExtensions';

jest.mock('../api/pluginExtensions', () => ({ getPluginExtensions: jest.fn() }));
const load = jest.mocked(getPluginExtensions);

beforeEach(() => load.mockReset());

it('renders labels as text and filters extensions for other slots', async () => {
  load.mockResolvedValue([
    { plugin_id: 'p1', plugin_name: 'Example', slot: 'dashboard', label: '<img src=x>' },
    { plugin_id: 'p2', plugin_name: 'Other', slot: 'site_details', label: 'Hidden' },
  ]);
  const { container } = render(<PluginExtensions slot="dashboard" />);
  expect(await screen.findByText('<img src=x>')).toBeInTheDocument();
  expect(container.querySelector('img')).toBeNull();
  expect(screen.queryByText('Hidden')).not.toBeInTheDocument();
});

it('does not request a site extension without a site ID', () => {
  render(<PluginExtensions slot="site_details" />);
  expect(load).not.toHaveBeenCalled();
});

it('clears the previous site while the new scope loads', async () => {
  load.mockResolvedValueOnce([
    { plugin_id: 'p1', plugin_name: 'Example', slot: 'site_details', label: 'First site' },
  ]).mockRejectedValueOnce(new Error('Forbidden'));
  const { rerender } = render(<PluginExtensions slot="site_details" siteId="site-1" />);
  expect(await screen.findByText('First site')).toBeInTheDocument();
  rerender(<PluginExtensions slot="site_details" siteId="site-2" />);
  expect(screen.queryByText('First site')).not.toBeInTheDocument();
  await waitFor(() => expect(load).toHaveBeenLastCalledWith('site_details', 'site-2'));
});

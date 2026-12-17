import React from 'react';
import { act, fireEvent, render, screen } from '@testing-library/react';
import '@testing-library/jest-dom';
import { BuildLogStream } from '../components/BuildLogStream';

class TestEventSource {
  static instances: TestEventSource[] = [];
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  close = jest.fn();
  listeners: Record<string, (event: { data: string }) => void> = {};
  constructor(public url: string) { TestEventSource.instances.push(this); }
  addEventListener(name: string, callback: (event: { data: string }) => void) {
    this.listeners[name] = callback;
  }
  emit(name: string, data: unknown) {
    this.listeners[name]({ data: JSON.stringify(data) });
  }
}

const original = global.EventSource;
beforeEach(() => {
  TestEventSource.instances = [];
  global.EventSource = TestEventSource as unknown as typeof EventSource;
});
afterEach(() => { global.EventSource = original; });

it('streams only the requested build job, deduplicates replay and closes on completion', () => {
  const done = jest.fn();
  const view = render(<BuildLogStream jobId="job-1" onDone={done} />);
  const source = TestEventSource.instances[0];
  expect(source.url).toBe('/v1/realtime/build-jobs/job-1');
  act(() => {
    source.emit('build-job', { state: 'running', done: false, logs: [{ sequence: 1, text: 'first' }] });
    source.emit('build-job', { state: 'succeeded', done: true, logs: [
      { sequence: 1, text: 'first' }, { sequence: 2, text: ' second' },
    ] });
  });
  expect(screen.getByText('first second')).toBeInTheDocument();
  expect(screen.getByRole('status')).toHaveTextContent('succeeded');
  expect(source.close).toHaveBeenCalled();
  expect(done).toHaveBeenCalledTimes(1);
  view.unmount();
});

it('preserves the existing build stream and closes on change', () => {
  const view = render(<BuildLogStream id="build-1" />);
  const source = TestEventSource.instances[0];
  expect(source.url).toBe('/v1/realtime/builds/build-1');
  act(() => source.emit('build', { reset: true, text: 'legacy' }));
  expect(screen.getByText('legacy')).toBeInTheDocument();
  view.rerender(<BuildLogStream jobId="job-2" />);
  expect(source.close).toHaveBeenCalled();
  expect(TestEventSource.instances[1].url).toBe('/v1/realtime/build-jobs/job-2');
});


it('reconnects a closed stream and replaces replayed logs without duplication', () => {
  render(<BuildLogStream jobId="job-1" />);
  const first = TestEventSource.instances[0];
  act(() => {
    first.emit('build-job', { state: 'running', done: false, logs: [{ sequence: 1, text: 'first' }] });
    first.onerror?.();
  });
  fireEvent.click(screen.getByRole('button', { name: 'Reconnect logs' }));
  expect(first.close).toHaveBeenCalled();
  const second = TestEventSource.instances[1];
  expect(second.url).toBe(first.url);
  act(() => second.emit('build-job', { state: 'succeeded', done: true, logs: [
    { sequence: 1, text: 'first' }, { sequence: 2, text: ' second' },
  ] }));
  expect(screen.getByText('first second')).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'Reconnect logs' })).not.toBeInTheDocument();
});

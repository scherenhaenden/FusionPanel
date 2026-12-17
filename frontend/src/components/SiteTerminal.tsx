import React, { useEffect, useRef, useState } from 'react';
import { Terminal } from '@xterm/xterm';
import '@xterm/xterm/css/xterm.css';

export const SiteTerminal: React.FC<{ siteId: string }> = ({ siteId }) => {
  const container = useRef<HTMLDivElement>(null);
  const [status, setStatus] = useState('Connecting');
  useEffect(() => {
    if (!container.current) return;
    const terminal = new Terminal({ cols: 80, rows: 24, cursorBlink: true });
    terminal.open(container.current);
    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const socket = new WebSocket(`${protocol}//${window.location.host}/v1/realtime/sites/${encodeURIComponent(siteId)}/ssh`);
    socket.binaryType = 'arraybuffer';
    socket.onopen = () => { setStatus('Connected'); terminal.focus(); };
    socket.onmessage = (event) => {
      if (event.data instanceof ArrayBuffer) terminal.write(new Uint8Array(event.data));
      else if (typeof event.data === 'string') terminal.write(event.data);
    };
    socket.onerror = () => setStatus('Connection failed');
    socket.onclose = () => setStatus('Disconnected');
    const input = terminal.onData((data) => {
      if (socket.readyState === WebSocket.OPEN) socket.send(new TextEncoder().encode(data));
    });
    return () => { input.dispose(); socket.close(); terminal.dispose(); };
  }, [siteId]);
  return <section className="mb-4 overflow-auto bg-black p-2 text-white"><p role="status">{status}</p><div ref={container} /></section>;
};

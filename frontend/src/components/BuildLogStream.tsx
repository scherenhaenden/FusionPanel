import React, { useEffect, useState } from 'react';

export const BuildLogStream: React.FC<{ id: string }> = ({ id }) => {
  const [text, setText] = useState('');
  const [connection, setConnection] = useState('Connecting');
  useEffect(() => {
    setText('');
    if (typeof EventSource === 'undefined') { setConnection('Streaming unavailable'); return; }
    const stream = new EventSource(`/v1/realtime/builds/${encodeURIComponent(id)}`);
    stream.onopen = () => setConnection('Connected');
    stream.onerror = () => setConnection('Disconnected');
    stream.addEventListener('build', (event) => {
      try {
        const data = JSON.parse((event as MessageEvent).data) as { reset: boolean; text: string };
        setText((previous) => (data.reset ? data.text : previous + data.text).slice(-65536));
      } catch { setConnection('Invalid stream data'); }
    });
    return () => stream.close();
  }, [id]);
  return <div><p role="status">{connection}</p><pre className="max-h-80 overflow-auto whitespace-pre-wrap">{text}</pre></div>;
};

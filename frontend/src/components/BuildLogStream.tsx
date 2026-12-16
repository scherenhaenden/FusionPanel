import React, { useEffect, useRef, useState } from 'react';

type BuildLogStreamProps = {
  id?: string;
  jobId?: string;
  onDone?: () => void;
};

export const BuildLogStream: React.FC<BuildLogStreamProps> = ({ id, jobId, onDone }) => {
  const [text, setText] = useState('');
  const [connection, setConnection] = useState('Connecting');
  const [attempt, setAttempt] = useState(0);
  const [disconnected, setDisconnected] = useState(false);
  const doneCallback = useRef(onDone);
  useEffect(() => { doneCallback.current = onDone; }, [onDone]);
  useEffect(() => {
    setText('');
    setConnection('Connecting');
    setDisconnected(false);
    if ((!id && !jobId) || typeof EventSource === 'undefined') {
      setConnection('Streaming unavailable');
      return;
    }
    const url = jobId
      ? `/v1/realtime/build-jobs/${encodeURIComponent(jobId)}`
      : `/v1/realtime/builds/${encodeURIComponent(id!)}`;
    const stream = new EventSource(url);
    let lastSequence = 0;
    stream.onopen = () => { setDisconnected(false); setConnection('Connected'); };
    stream.onerror = () => { setDisconnected(true); setConnection('Disconnected'); };
    stream.addEventListener('build', (event) => {
      try {
        const data = JSON.parse((event as MessageEvent).data) as { reset: boolean; text: string };
        if (typeof data.text !== 'string' || typeof data.reset !== 'boolean') throw new Error();
        setText((previous) => (data.reset ? data.text : previous + data.text).slice(-65536));
      } catch { setConnection('Invalid stream data'); }
    });
    stream.addEventListener('build-job', (event) => {
      try {
        const data = JSON.parse((event as MessageEvent).data) as {
          state: string; done: boolean; logs: { sequence: number; text: string }[];
        };
        if (!Array.isArray(data.logs) || typeof data.state !== 'string') throw new Error();
        const additions: string[] = [];
        for (const log of data.logs) {
          if (!Number.isSafeInteger(log.sequence) || typeof log.text !== 'string') throw new Error();
          if (log.sequence > lastSequence) {
            lastSequence = log.sequence;
            additions.push(log.text);
          }
        }
        setText((previous) => (previous + additions.join('')).slice(-65536));
        setDisconnected(false);
        setConnection(data.state);
        if (data.done) {
          stream.close();
          doneCallback.current?.();
        }
      } catch { setConnection('Invalid stream data'); }
    });
    return () => stream.close();
  }, [id, jobId, attempt]);
  return <div><p role="status">{connection}</p>{disconnected && (
    <button type="button" className="underline" onClick={() => setAttempt((value) => value + 1)}>Reconnect logs</button>
  )}<pre className="max-h-80 overflow-auto whitespace-pre-wrap">{text}</pre></div>;
};

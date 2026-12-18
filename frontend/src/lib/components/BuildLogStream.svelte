<script lang="ts">
  interface Props {
    id?: string;
    jobId?: string;
    onDone?: () => void;
  }

  let { id, jobId, onDone }: Props = $props();

  let text = $state('');
  let connection = $state('Connecting');
  let attempt = $state(0);
  let disconnected = $state(false);

  $effect(() => {
    // Track id, jobId, and attempt
    const currentId = id;
    const currentJobId = jobId;
    void attempt;

    text = '';
    connection = 'Connecting';
    disconnected = false;

    if ((!currentId && !currentJobId) || typeof EventSource === 'undefined') {
      connection = 'Streaming unavailable';
      return;
    }

    const url = currentJobId
      ? `/v1/realtime/build-jobs/${encodeURIComponent(currentJobId)}`
      : `/v1/realtime/builds/${encodeURIComponent(currentId!)}`;
    const stream = new EventSource(url);
    let lastSequence = 0;

    stream.onopen = () => {
      disconnected = false;
      connection = 'Connected';
    };
    stream.onerror = () => {
      disconnected = true;
      connection = 'Disconnected';
    };

    stream.addEventListener('build', (event) => {
      try {
        const data = JSON.parse((event as MessageEvent).data) as { reset: boolean; text: string };
        if (typeof data.text !== 'string' || typeof data.reset !== 'boolean') throw new Error();
        text = (data.reset ? data.text : text + data.text).slice(-65536);
      } catch {
        connection = 'Invalid stream data';
      }
    });

    stream.addEventListener('build-job', (event) => {
      try {
        const data = JSON.parse((event as MessageEvent).data) as {
          state: string;
          done: boolean;
          logs: { sequence: number; text: string }[];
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
        text = (text + additions.join('')).slice(-65536);
        disconnected = false;
        connection = data.state;
        if (data.done) {
          stream.close();
          onDone?.();
        }
      } catch {
        connection = 'Invalid stream data';
      }
    });

    return () => {
      stream.close();
    };
  });
</script>

<div>
  <p role="status">{connection}</p>
  {#if disconnected}
    <button type="button" class="underline" onclick={() => (attempt += 1)}>Reconnect logs</button>
  {/if}
  <pre class="max-h-80 overflow-auto whitespace-pre-wrap">{text}</pre>
</div>

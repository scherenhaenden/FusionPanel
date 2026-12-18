<script lang="ts">
  import { Terminal } from '@xterm/xterm';
  import '@xterm/xterm/css/xterm.css';

  interface Props {
    siteId: string;
  }

  let { siteId }: Props = $props();

  let container: HTMLDivElement | undefined = $state();
  let status = $state('Connecting');

  $effect(() => {
    const target = container;
    const currentSiteId = siteId;
    if (!target) return;

    const terminal = new Terminal({ cols: 80, rows: 24, cursorBlink: true });
    terminal.open(target);
    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const socket = new WebSocket(
      `${protocol}//${window.location.host}/v1/realtime/sites/${encodeURIComponent(currentSiteId)}/ssh`
    );
    socket.binaryType = 'arraybuffer';
    socket.onopen = () => {
      status = 'Connected';
      terminal.focus();
    };
    socket.onmessage = (event) => {
      if (event.data instanceof ArrayBuffer) terminal.write(new Uint8Array(event.data));
      else if (typeof event.data === 'string') terminal.write(event.data);
    };
    socket.onerror = () => {
      status = 'Connection failed';
    };
    socket.onclose = () => {
      status = 'Disconnected';
    };
    const input = terminal.onData((data) => {
      if (socket.readyState === WebSocket.OPEN) socket.send(new TextEncoder().encode(data));
    });

    return () => {
      input.dispose();
      socket.close();
      terminal.dispose();
    };
  });
</script>

<section class="mb-4 overflow-auto bg-black p-2 text-white">
  <p role="status">{status}</p>
  <div bind:this={container}></div>
</section>

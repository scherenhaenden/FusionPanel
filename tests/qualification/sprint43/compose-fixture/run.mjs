import { execFile, execFileSync } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { promisify } from 'node:util';
import { createServer } from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

if (process.env.GITHUB_ACTIONS !== 'true' || process.env.RUNNER_ENVIRONMENT !== 'github-hosted')
  throw new Error('Requires a disposable GitHub-hosted runner');
const binary = process.env.FP_S43_BINARY;
if (!binary || !fs.existsSync(binary)) throw new Error('Missing compiled harness');
const here = path.dirname(fileURLToPath(import.meta.url));
const project = randomUUID();
const projectName = 'fp-' + project;
const owner = project;
const app = 'fp-s43-' + owner;
const network = app + '-net';
const image = 'fp-s43-fixture:' + owner;
const token = randomBytes(32).toString('hex');
const scratch = fs.mkdtempSync(path.join(process.env.RUNNER_TEMP || os.tmpdir(), 'fp-s43-compose-'));
const composeFile = path.join(scratch, 'compose.yml');
const commands = [
  ['config', '--quiet'], ['ps', '--all', '--quiet'], ['ps', '--status', 'running', '--quiet'],
  ['up', '--detach', '--wait', '--wait-timeout', '120'], ['stop', '--timeout', '30'],
  ['start'], ['ps', '--all', '--format', 'json'], ['down', '--remove-orphans'],
];
const valid = new Set(commands.map(c => JSON.stringify(c)));
const prefix = ['compose', '--env-file', '/dev/null', '--project-name', projectName, '--file', '/opt/fp-s43/compose.yml'];
const runAsync = promisify(execFile);
const docker = (...args) => execFileSync('docker', args, {
  encoding: 'utf8', timeout: 180000, maxBuffer: 1048576, stdio: ['pipe', 'pipe', 'pipe'],
}).trim();
const composeArgs = tail => ['compose', '--env-file', '/dev/null', '--project-name', projectName, '--file', composeFile, ...tail];
function ownedContainers() {
  const ids = docker('ps', '-aq', '--filter', 'label=com.docker.compose.project=' + projectName).split('\n').filter(Boolean);
  for (const id of ids) {
    if (docker('inspect', '-f', '{{ index .Config.Labels "fp.s43.owner" }}', id) !== owner)
      throw new Error('Refusing to alter a foreign container');
  }
  return ids;
}
let server;
let busy = false;
let pulledImage;
try {
  const compose = { services: { web: {
    image: 'busybox:1.36.1', pull_policy: 'never', network_mode: 'none',
    command: ['sh', '-c', 'while :; do sleep 60; done'],
    user: '65534:65534', read_only: true, cap_drop: ['ALL'],
    security_opt: ['no-new-privileges:true'], mem_limit: '64m', cpus: 0.25, pids_limit: 32,
    labels: { 'fp.s43.owner': owner },
    healthcheck: { test: ['CMD', 'sh', '-c', 'test -x /bin/sh'], interval: '1s', timeout: '2s', retries: 5 },
  } } };
  fs.writeFileSync(composeFile, JSON.stringify(compose), { mode: 0o600 });
  let existingImage;
  try { existingImage = docker('image', 'inspect', '-f', '{{.Id}}', 'busybox:1.36.1'); } catch {}
  if (!existingImage) {
    docker('pull', 'busybox:1.36.1');
    pulledImage = docker('image', 'inspect', '-f', '{{.Id}}', 'busybox:1.36.1');
  }
  docker('build', '--label', 'fp.s43.owner=' + owner, '-t', image, here);
  docker('network', 'create', '--internal', '--label', 'fp.s43.owner=' + owner, network);
  const gateway = docker('network', 'inspect', '-f', '{{ (index .IPAM.Config 0).Gateway }}', network);
  if (!/^\d+\.\d+\.\d+\.\d+$/.test(gateway)) throw new Error('Invalid gateway');
  server = createServer(async (req, res) => {
    if (req.method !== 'POST' || req.headers.authorization !== 'Bearer ' + token || busy) {
      res.writeHead(403).end(); return;
    }
    busy = true;
    try {
      let body = '';
      for await (const chunk of req) {
        body += chunk;
        if (body.length > 8192) throw new Error('Request too large');
      }
      const args = JSON.parse(body);
      if (!Array.isArray(args) || JSON.stringify(args.slice(0, prefix.length)) !== JSON.stringify(prefix))
        throw new Error('Invalid prefix');
      const tail = args.slice(prefix.length);
      if (!valid.has(JSON.stringify(tail))) throw new Error('Invalid operation');
      ownedContainers();
      const { stdout } = await runAsync('docker', composeArgs(tail), {
        timeout: 170000, maxBuffer: 1048576,
        env: { PATH: process.env.PATH, HOME: process.env.HOME },
      });
      res.writeHead(200, { 'Content-Type': 'text/plain' }).end(stdout);
    } catch (error) {
      console.error('Scoped Compose operation failed:', String(error.stderr || '').slice(-1500));
      res.writeHead(500).end('Compose operation failed');
    } finally { busy = false; }
  });
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, gateway, resolve);
  });
  const broker = path.join(scratch, 'broker.json');
  fs.writeFileSync(broker, JSON.stringify({ url: `http://${gateway}:${server.address().port}/`, token }), { mode: 0o600 });
  docker('run', '-d', '--name', app, '--label', 'fp.s43.owner=' + owner, '--network', network,
    '--cap-drop=ALL', '--security-opt=no-new-privileges', '--memory=1g', '--cpus=1', '--pids-limit=128', image);
  docker('cp', binary, app + ':/opt/fp-s43/harness');
  // Create protected files inside the container as root, without adding capabilities.
  for (const [source, target] of [[composeFile, 'compose.yml'], [broker, 'broker.json']]) {
    execFileSync('docker', ['exec', '-i', app, 'sh', '-ec', `umask 077; cat > /opt/fp-s43/${target}`], {
      input: fs.readFileSync(source), timeout: 10000, stdio: ['pipe', 'pipe', 'pipe'],
    });
  }
  const result = await runAsync('docker', ['exec', '-e', 'GITHUB_ACTIONS=true', '-e',
    'RUNNER_ENVIRONMENT=github-hosted', '-e', 'FP_S43_PROJECT=' + project, app, '/opt/fp-s43/harness'], {
    timeout: 480000, maxBuffer: 1048576,
  });
  process.stdout.write(result.stdout);
  const ids = ownedContainers();
  if (ids.length !== 1) throw new Error('Expected exactly one fixture container');
  const state = docker('inspect', '-f', '{{.State.Status}}', ids[0]);
  if (state !== 'running') throw new Error('Wake did not leave the service running');
  docker(...composeArgs(['down', '--remove-orphans']));
  if (ownedContainers().length !== 0) throw new Error('Compose cleanup incomplete');
  console.log('Scoped Compose cleanup verified.');
} finally {
  if (server) await new Promise(resolve => server.close(resolve));
  try {
    if (ownedContainers().length) docker(...composeArgs(['down', '--remove-orphans']));
  } catch { console.error('Scoped Compose cleanup could not be confirmed'); process.exitCode = 1; }
  for (const [kind, name] of [['container', app], ['network', network], ['image', image]]) {
    try {
      const label = docker(kind, 'inspect', '-f', kind === 'network'
        ? '{{ index .Labels "fp.s43.owner" }}' : kind === 'image'
        ? '{{ index .Config.Labels "fp.s43.owner" }}' : '{{ index .Config.Labels "fp.s43.owner" }}', name);
      if (label === owner) docker(...(kind === 'container' ? ['rm', '-f', '-v', name] : [kind, 'rm', name]));
    } catch { /* Resource may not have been created. */ }
  }
  if (pulledImage) {
    try {
      if (docker('image', 'inspect', '-f', '{{.Id}}', 'busybox:1.36.1') === pulledImage)
        docker('image', 'rm', 'busybox:1.36.1');
    } catch { console.error('Fixture image cleanup could not be confirmed'); process.exitCode = 1; }
  }
  fs.rmSync(scratch, { recursive: true, force: true });
}

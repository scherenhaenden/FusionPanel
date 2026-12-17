#!/usr/bin/env bash
set -euo pipefail
umask 077
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/fp-s43.XXXXXX")
receiver_pid=
cleanup() {
  local status=$?
  if [[ -n "$receiver_pid" ]]; then
    kill "$receiver_pid" 2>/dev/null || true
    wait "$receiver_pid" 2>/dev/null || true
  fi
  rm -rf -- "$tmp"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
python3 "$here/receiver.py" "$tmp" &
receiver_pid=$!
for _ in $(seq 1 30); do
  [[ -s "$tmp/port" ]] && break
  kill -0 "$receiver_pid"
  sleep 1
done
[[ -s "$tmp/port" ]]
export FP_OTLP="http://127.0.0.1:$(cat "$tmp/port")"
export NO_PROXY=127.0.0.1
timeout 45 "${FP_BIN:?}"
python3 - "$tmp" <<'PY'
import json,pathlib,sys
p=pathlib.Path(sys.argv[1])
m=json.loads((p/'metrics.json').read_text())
t=json.loads((p/'traces.json').read_text())
assert m['traceparent']==t['traceparent'] and m['traceparent'].startswith('00-12345678901234567890123456789012-')
metrics=m['body']['resourceMetrics'][0]['scopeMetrics'][0]['metrics']
assert len(metrics)==2 and all(x['sum']['dataPoints'] for x in metrics)
span=t['body']['resourceSpans'][0]['scopeSpans'][0]['spans'][0]
assert span['parentSpanId']=='1234567890123456' and span['traceId']=='12345678901234567890123456789012'
print('Real loopback OTLP metrics and linked span verified.')
PY
echo 'BLOCKED: live Git builds, Compose lifecycle, GPU and CloudPanel migration require an isolated provisioned host.'

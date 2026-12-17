#!/usr/bin/env bash
# Run only on a disposable hosted runner with extracted BIND binaries.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" -ne 0
test -x "${FP_BIND_ROOT:?}/usr/sbin/named"
scratch=$(mktemp -d "${RUNNER_TEMP:?}/s50-probe.XXXXXXXX")
pid=
cleanup() {
    local rc=$?
    trap - EXIT
    if test -n "$pid"; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    if test "$rc" -ne 0; then tail -35 "$scratch/named.log" 2>/dev/null || true; fi
    rm -rf -- "$scratch"
    exit "$rc"
}
trap cleanup EXIT
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')
cat > "$scratch/named.conf" <<CONF
options {
    directory "$scratch";
    pid-file "$scratch/named.pid";
    session-keyfile "$scratch/session.key";
    managed-keys-directory "$scratch";
    listen-on port $port { 127.0.0.1; };
    listen-on-v6 { none; };
    recursion no;
    dnssec-validation no;
};
controls {};
zone "example.test" { type primary; file "$scratch/example.test.zone"; };
CONF
cat > "$scratch/example.test.zone" <<'ZONE'
$ORIGIN example.test.
$TTL 60
@ IN SOA ns.example.test. hostmaster.example.test. (2026010101 60 60 3600 60)
@ IN NS ns.example.test.
ns IN A 192.0.2.53
www IN A 192.0.2.10
www IN AAAA 2001:db8::10
alias IN CNAME www.example.test.
@ IN MX 10 mail.example.test.
mail IN A 192.0.2.25
default._domainkey IN TXT "v=DKIM1; k=rsa; p=TEST"
ZONE
export LD_LIBRARY_PATH="${FP_BIND_LIBS:?}"
"$FP_BIND_ROOT/usr/sbin/named" -g -n 2 -c "$scratch/named.conf" > "$scratch/named.log" 2>&1 &
pid=$!
ready=0
for _ in $(seq 1 30); do
    kill -0 "$pid" 2>/dev/null || break
    if "$FP_BIND_ROOT/usr/bin/dig" @127.0.0.1 -p "$port" www.example.test. A +short 2>/dev/null | grep -qx '192.0.2.10'; then
        ready=1; break
    fi
    sleep 1
done
test "$ready" = 1 || { echo "BIND did not start" >&2; exit 1; }
export FUSIONPANEL_DNS_PROBE_ADDR="127.0.0.1:$port"
timeout 20m cargo test --locked --manifest-path crates/agent/Cargo.toml --lib \
    dns_driver::tests:: -- --include-ignored --test-threads=1

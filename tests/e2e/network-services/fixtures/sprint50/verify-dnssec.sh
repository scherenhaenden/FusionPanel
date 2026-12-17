#!/bin/sh
set -eu
base=/tmp/fp-dnssec
query() {
    delv @127.0.0.1 -p 5354 -a "$base/anchor.conf" +root=test. www.example.test. A
}
valid() {
    output=$(query 2>&1) || return 1
    printf '%s\n' "$output" | grep -q 'fully validated' &&
        printf '%s\n' "$output" | grep -q '192.0.2.10'
}
ready=0
for _ in $(seq 1 30); do
    if valid; then ready=1; break; fi
    sleep 1
done
test "$ready" = 1 || {
    echo "DNSSEC chain did not validate" >&2
    query >&2 || true
    dig @127.0.0.1 -p 5354 test. DNSKEY +dnssec >&2 || true
    dig @127.0.0.1 -p 5354 example.test. DS +dnssec >&2 || true
    exit 1
}
sed 's/192.0.2.10/192.0.2.99/' "$base/child.original" > "$base/child.signed"
if dnssec-verify -o example.test. "$base/child.signed" >/dev/null 2>&1; then
    echo "Tampered zone passed DNSSEC verification" >&2; exit 1
fi
kill -HUP "$(cat /tmp/fp-dnssec-named.pid)"
changed=0
for _ in $(seq 1 30); do
    if dig @127.0.0.1 -p 5354 www.example.test. A +short | grep -q '192.0.2.99'; then
        changed=1; break
    fi
    sleep 1
done
test "$changed" = 1 || { echo "Tampered zone was not loaded" >&2; exit 1; }
output=$(query 2>&1 || true)
if printf '%s\n' "$output" | grep -q 'fully validated'; then
    echo "Tampered DNS response validated" >&2; exit 1
fi
printf '%s\n' "$output" | grep -Eqi 'validation failure|broken trust chain|no valid signature|resolution failed' || {
    echo "Expected DNSSEC validation failure was not observed" >&2; exit 1;
}
cp "$base/child.original" "$base/child.signed"
kill -HUP "$(cat /tmp/fp-dnssec-named.pid)"
ready=0
for _ in $(seq 1 30); do
    if valid; then ready=1; break; fi
    sleep 1
done
test "$ready" = 1 || { echo "Restored DNSSEC chain did not validate" >&2; exit 1; }
echo "Local DNSSEC parent DS, child signatures, tamper rejection and restoration verified"

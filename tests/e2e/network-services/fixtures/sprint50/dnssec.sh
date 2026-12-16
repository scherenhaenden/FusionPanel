#!/bin/sh
set -eu
umask 022
base=/tmp/fp-dnssec
mkdir -p "$base/keys"
chmod 700 "$base/keys"
cd "$base"
parent_ksk=$(dnssec-keygen -q -a ECDSAP256SHA256 -f KSK -K "$base/keys" test.)
dnssec-keygen -q -a ECDSAP256SHA256 -K "$base/keys" test. >/dev/null
child_ksk=$(dnssec-keygen -q -a ECDSAP256SHA256 -f KSK -K "$base/keys" example.test.)
dnssec-keygen -q -a ECDSAP256SHA256 -K "$base/keys" example.test. >/dev/null
cat > parent.zone <<'ZONE'
$ORIGIN test.
$TTL 60
@ IN SOA ns.test. hostmaster.test. (2026010101 60 60 3600 60)
@ IN NS ns.test.
ns IN A 192.0.2.53
example IN NS ns.example.test.
ns.example IN A 192.0.2.54
ZONE
dnssec-dsfromkey -2 "$base/keys/$child_ksk.key" >> parent.zone
cat > child.zone <<'ZONE'
$ORIGIN example.test.
$TTL 60
@ IN SOA ns.example.test. hostmaster.example.test. (2026010101 60 60 3600 60)
@ IN NS ns.example.test.
ns IN A 192.0.2.54
www IN A 192.0.2.10
ZONE
dnssec-signzone -S -n 2 -K "$base/keys" -o test. -f parent.signed parent.zone >/dev/null
dnssec-signzone -S -n 2 -K "$base/keys" -o example.test. -f child.signed child.zone >/dev/null
dnssec-verify -o test. parent.signed >/dev/null
dnssec-verify -o example.test. child.signed >/dev/null
cp child.signed child.original
python3 - "$base/keys/$parent_ksk.key" > anchor.conf <<'PY'
import sys
from pathlib import Path
lines = Path(sys.argv[1]).read_text().splitlines()
line = next(line for line in lines if " IN DNSKEY " in line)
fields = line.split()
i = fields.index("DNSKEY")
assert fields[i+1:i+4] == ["257", "3", "13"]
key = "".join(fields[i+4:])
print(f'trust-anchors {{ "test." static-key 257 3 13 "{key}"; }};')
PY
cat > named.conf <<'CONF'
options {
    directory "/tmp";
    pid-file "/tmp/fp-dnssec-named.pid";
    session-keyfile "/tmp/fp-dnssec-session.key";
    managed-keys-directory "/tmp";
    listen-on port 5354 { any; };
    listen-on-v6 { none; };
    recursion no;
    dnssec-validation no;
};
controls {};
zone "test" { type primary; file "/tmp/fp-dnssec/parent.signed"; };
zone "example.test" { type primary; file "/tmp/fp-dnssec/child.signed"; };
CONF
exec /usr/sbin/named -g -c "$base/named.conf" -u bind

#!/usr/bin/env bash
# Run only on a disposable GitHub-hosted runner. No host service changes.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
test "${RUNNER_ENVIRONMENT:-}" = github-hosted
test "$(id -u)" -ne 0
test "$(uname -m)" = x86_64
for tool in docker python3 openssl; do
    command -v "$tool" >/dev/null || { echo "BLOCKED: missing $tool" >&2; exit 1; }
done
docker_root=$(docker info --format '{{.DockerRootDir}}')
test -n "$docker_root"
df -h / /tmp "${RUNNER_TEMP:?}" "$docker_root"
for location in /tmp "$RUNNER_TEMP" "$docker_root"; do
    test "$(df -Pk "$location" | awk 'NR==2 {print $4}')" -ge 10485760
done
docker system df
id="${GITHUB_RUN_ID:?}-${GITHUB_RUN_ATTEMPT:?}"
[[ "$id" =~ ^[0-9]+-[0-9]+$ ]]
label="fusionpanel.s50.fixture=$id"
mail="fp-s50-mail-$id"
dns="fp-s50-dns-$id"
net="fp-s50-net-$id"
image="fp-s50-mail:$id"
signed="fp-s50-dnssec-$id"
for name in "$mail" "$dns" "$signed"; do
    if docker container inspect "$name" >/dev/null 2>&1; then echo "Container name collision" >&2; exit 1; fi
done
if docker network inspect "$net" >/dev/null 2>&1 || docker image inspect "$image" >/dev/null 2>&1; then
    echo "Fixture name collision" >&2; exit 1
fi
scratch=$(mktemp -d "$RUNNER_TEMP/s50-dns-mail.XXXXXXXX")
cleanup() {
    local rc=$?
    trap - EXIT
    if test "$rc" -ne 0; then
        echo "DNSSEC fixture diagnostics" >&2
        docker logs --tail 35 "$signed" 2>&1 || true
        echo "Mail service diagnostics" >&2
        docker exec "$mail" sh -c 'tail -30 /tmp/opendkim-fixture.log 2>/dev/null || true; grep -Ei "warning|fatal|error|TLS|SSL" /var/log/mail.log | tail -8 || true' >&2 || true
    fi
    for name in "$mail" "$dns" "$signed"; do
        if test "$(docker container inspect --format '{{index .Config.Labels "fusionpanel.s50.fixture"}}' "$name" 2>/dev/null || true)" = "$id"; then
            docker container rm -f "$name" >/dev/null || rc=1
        fi
    done
    if test "$(docker network inspect --format '{{index .Labels "fusionpanel.s50.fixture"}}' "$net" 2>/dev/null || true)" = "$id"; then
        docker network rm "$net" >/dev/null || rc=1
    fi
    if test "$(docker image inspect --format '{{index .Config.Labels "fusionpanel.s50.fixture"}}' "$image" 2>/dev/null || true)" = "$id"; then
        docker image rm "$image" >/dev/null || rc=1
    fi
    rm -rf -- "$scratch"
    docker system df || true
    exit "$rc"
}
trap cleanup EXIT
mkdir "$scratch/dns"
chmod 755 "$scratch/dns"
cat > "$scratch/dns/named.conf" <<'CONF'
options {
    directory "/tmp";
    pid-file "/tmp/named.pid";
    listen-on port 5353 { any; };
    listen-on-v6 { none; };
    recursion no;
    dnssec-validation no;
};
controls {};
zone "example.test" { type primary; file "/fixture/example.test.zone"; };
zone "mail-e2e.local" { type primary; file "/fixture/mail-e2e.local.zone"; };
CONF
cat > "$scratch/dns/example.test.zone" <<'ZONE'
$ORIGIN example.test.
$TTL 60
@ IN SOA ns.example.test. hostmaster.example.test. (2026010101 60 60 3600 60)
@ IN NS ns.example.test.
ns IN A 192.0.2.53
www IN A 192.0.2.10
ZONE
# Ephemeral DKIM key stays in the private scratch directory and mail container.
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out "$scratch/dkim-private.pem" 2>/dev/null
chmod 600 "$scratch/dkim-private.pem"
python3 - "$scratch" <<'PYDNS'
import base64
from pathlib import Path
import subprocess
import sys
scratch = Path(sys.argv[1])
public = subprocess.run(["openssl", "pkey", "-in", str(scratch / "dkim-private.pem"),
                         "-pubout", "-outform", "DER"], check=True, stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE).stdout
key = base64.b64encode(public).decode()
chunks = ' '.join('"' + key[i:i+180] + '"' for i in range(0, len(key), 180))
(scratch / "dns/mail-e2e.local.zone").write_text(
    '$ORIGIN mail-e2e.local.\n$TTL 60\n'
    '@ IN SOA ns.mail-e2e.local. hostmaster.mail-e2e.local. (2026010101 60 60 3600 60)\n'
    '@ IN NS ns.mail-e2e.local.\nns IN A 192.0.2.53\n'
    'default._domainkey IN TXT ("v=DKIM1; k=rsa; p=" ' + chunks + ')\n')
PYDNS
chmod 644 "$scratch/dns/"*
docker network create --internal --label "$label" "$net" >/dev/null
fixture_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
docker build --label "$label" --tag "$image" --file "$fixture_dir/sprint50/Dockerfile" "$fixture_dir"
docker run -d --name "$mail" --label "$label" --network "$net" --memory 384m --memory-swap 384m \
    --cpus 0.75 --pids-limit 256 "$image" >/dev/null
docker run -d --name "$dns" --label "$label" --network "$net" --memory 192m --memory-swap 192m \
    --cpus 0.5 --pids-limit 128 \
    --mount "type=bind,src=$scratch/dns,dst=/fixture,readonly" \
    --entrypoint /usr/sbin/named "$image" -g -c /fixture/named.conf -u bind >/dev/null
docker create --name "$signed" --label "$label" --network "$net" --memory 192m --memory-swap 192m \
    --cpus 0.5 --pids-limit 128 --entrypoint /bin/sh "$image" /tmp/dnssec.sh >/dev/null
docker cp "$fixture_dir/sprint50/dnssec.sh" "$signed:/tmp/dnssec.sh"
docker cp "$fixture_dir/sprint50/verify-dnssec.sh" "$signed:/tmp/verify-dnssec.sh"
docker start "$signed" >/dev/null
ready=0
for _ in $(seq 1 60); do
    if docker exec "$mail" postfix status >/dev/null 2>&1 && docker exec "$mail" doveadm status 2>/dev/null >/dev/null; then
        ready=1; break
    fi
    # doveadm status requires a mailbox argument on some versions.
    if docker exec "$mail" test -S /var/run/dovecot/login/imap && docker exec "$mail" postfix status >/dev/null 2>&1; then
        ready=1; break
    fi
    sleep 1
done
test "$ready" = 1 || { echo "BLOCKED: mail services did not start" >&2; exit 1; }
docker exec -i "$mail" sh -ec '
    root=/var/lib/fusionpanel/mail/dkim
    umask 077
    cat > "$root/keys/default.private"
    chown opendkim:opendkim "$root/keys/default.private"
    printf "%s\n" "default._domainkey.mail-e2e.local mail-e2e.local:default:$root/keys/default.private" > "$root/KeyTable"
    printf "%s\n" "*@mail-e2e.local default._domainkey.mail-e2e.local" > "$root/SigningTable"
    chmod 644 "$root/KeyTable" "$root/SigningTable"
    kill "$(cat /run/opendkim/opendkim.pid)"
    sleep 1
' < "$scratch/dkim-private.pem"
docker exec -d "$mail" sh -c 'exec /usr/sbin/opendkim -f -x /etc/opendkim.conf > /tmp/opendkim-fixture.log 2>&1'
ready=0
for _ in $(seq 1 15); do
    if docker exec "$mail" python3 -c 'import socket; socket.create_connection(("127.0.0.1", 8891), 1).close()' >/dev/null 2>&1; then
        ready=1; break
    fi
    sleep 1
done
test "$ready" = 1 || { echo "OpenDKIM did not start" >&2; exit 1; }
docker exec "$signed" sh /tmp/verify-dnssec.sh
docker exec "$mail" postconf mail_version
docker exec "$mail" dovecot --version
docker exec "$dns" /usr/sbin/named -v
export FP_S50_MAIL="$mail" FP_S50_DNS="$dns" FP_S50_SCRATCH="$scratch"
# Docker does not publish ports on an internal network. The Linux runner
# reaches the private bridge addresses directly without external exposure.
export FP_S50_MAIL_HOST="$(docker inspect --format "{{(index .NetworkSettings.Networks \"$net\").IPAddress}}" "$mail")"
export FP_S50_DNS_HOST="$(docker inspect --format "{{(index .NetworkSettings.Networks \"$net\").IPAddress}}" "$dns")"
test -n "$FP_S50_MAIL_HOST"
test -n "$FP_S50_DNS_HOST"
python3 "$(dirname -- "${BASH_SOURCE[0]}")/roundtrip.py"

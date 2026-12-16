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
bind_image="ubuntu/bind9:9.18-22.04_beta"
for name in "$mail" "$dns"; do
    if docker container inspect "$name" >/dev/null 2>&1; then echo "Container name collision" >&2; exit 1; fi
done
if docker network inspect "$net" >/dev/null 2>&1 || docker image inspect "$image" >/dev/null 2>&1; then
    echo "Fixture name collision" >&2; exit 1
fi
scratch=$(mktemp -d "$RUNNER_TEMP/s50-dns-mail.XXXXXXXX")
cleanup() {
    local rc=$?
    trap - EXIT
    for name in "$mail" "$dns"; do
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
CONF
cat > "$scratch/dns/example.test.zone" <<'ZONE'
$ORIGIN example.test.
$TTL 60
@ IN SOA ns.example.test. hostmaster.example.test. (2026010101 60 60 3600 60)
@ IN NS ns.example.test.
ns IN A 192.0.2.53
www IN A 192.0.2.10
ZONE
chmod 644 "$scratch/dns/"*
docker network create --internal --label "$label" "$net" >/dev/null
fixture_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../sprint11" && pwd)
docker build --label "$label" --tag "$image" --file "$fixture_dir/Dockerfile.mail" "$fixture_dir"
docker run -d --name "$mail" --label "$label" --network "$net" --memory 384m --memory-swap 384m \
    --cpus 0.75 --pids-limit 256 "$image" >/dev/null
docker run -d --name "$dns" --label "$label" --network "$net" --memory 192m --memory-swap 192m \
    --cpus 0.5 --pids-limit 128 \
    --mount "type=bind,src=$scratch/dns,dst=/fixture,readonly" \
    --entrypoint /usr/sbin/named "$bind_image" -g -c /fixture/named.conf -u bind >/dev/null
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

#!/usr/bin/env bash
# Disposable GitHub-hosted CI infrastructure qualification. Never targets an
# existing database, publishes ports, mounts host paths, or uses privileged mode.
set -euo pipefail

[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]] || {
    echo 'BLOCKED: GitHub-hosted Actions runner required' >&2; exit 2;
}
[[ ${1:-} == --ci && ${2:-} == --output && $# == 3 ]] || {
    echo 'Usage: chaos-postgres.sh --ci --output RUNNER_TEMP/NEW_DIRECTORY' >&2; exit 2;
}
[[ ${GITHUB_SHA:-} =~ ^[0-9a-f]{40}$ && ${GITHUB_RUN_ID:-} =~ ^[0-9]+$ && -n ${RUNNER_TEMP:-} ]] || exit 2
[[ -z ${DOCKER_HOST:-} && -z ${DOCKER_CONTEXT:-} ]] || { echo 'Custom Docker endpoint refused' >&2; exit 2; }
[[ $(docker context show) == default ]] || { echo 'Default local Docker context required' >&2; exit 2; }
[[ $(docker context inspect default --format '{{.Endpoints.docker.Host}}') == unix:///var/run/docker.sock ]] || exit 2
root=$(git rev-parse --show-toplevel)
[[ $(git -C "$root" rev-parse HEAD) == "$GITHUB_SHA" ]] || { echo 'Commit mismatch' >&2; exit 2; }
[[ -z $(git -C "$root" status --porcelain --untracked-files=normal) ]] || { echo 'Clean checkout required' >&2; exit 2; }
out=$3
[[ $(realpath -m -- "$(dirname -- "$out")") == "$(realpath -- "$RUNNER_TEMP")" && ! -e "$out" && ! -L "$out" ]] || exit 2
mkdir -m 0700 -- "$out"

run_id="fpq-${GITHUB_RUN_ID}-$(cat /proc/sys/kernel/random/uuid)"
net="$run_id-net"
primary="$run_id-primary"
replica="$run_id-replica"
restore="$run_id-restore"
pv="$run_id-pv"
rv="$run_id-rv"
dv="$run_id-dv"
label="fusionpanel.qualification=$run_id"
current=setup
image='postgres:16'
image_id=''
export PGPASSWORD
PGPASSWORD=$(openssl rand -hex 24)
export POSTGRES_PASSWORD="$PGPASSWORD"

record() {
    python3 - "$out/chaos-postgres.json" "$GITHUB_SHA" "$image_id" "$1" "$2" "$3" <<'PY'
import datetime, json, os, sys
from pathlib import Path
path, sha, image, gate, status, detail = sys.argv[1:]
p = Path(path)
report = json.loads(p.read_text()) if p.exists() else {
    'commit': sha, 'scope': 'isolated PostgreSQL infrastructure; manual promotion',
    'utc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
    'image_id': image,
    'gates': {n: {'status': 'blocked', 'detail': 'not reached'} for n in
       ('chaos_partition','chaos_node_kill','database_failover','disaster_recovery','chaos_disk_full')}
}
report['image_id'] = image
report['gates'][gate] = {'status': status, 'detail': detail}
tmp = p.with_suffix('.tmp')
tmp.write_text(json.dumps(report, indent=2) + '\n')
os.replace(tmp, p)
PY
}
owned_container() {
    [[ $(docker inspect --type container --format '{{ index .Config.Labels "fusionpanel.qualification" }}' "$1" 2>/dev/null || true) == "$run_id" ]]
}
owned_volume() {
    [[ $(docker volume inspect --format '{{ index .Labels "fusionpanel.qualification" }}' "$1" 2>/dev/null || true) == "$run_id" ]]
}
cleanup() {
    rc=$?
    trap - EXIT
    set +e
    if (( rc != 0 )); then record "$current" fail 'fixture failed; subsequent gates remain blocked'; fi
    cleanup_failed=0
    for name in "$primary" "$replica" "$restore"; do
        if owned_container "$name"; then docker rm -f "$name" >/dev/null || cleanup_failed=1; fi
    done
    for volume in "$pv" "$rv" "$dv"; do
        if owned_volume "$volume"; then docker volume rm "$volume" >/dev/null || cleanup_failed=1; fi
    done
    if [[ $(docker network inspect --format '{{ index .Labels "fusionpanel.qualification" }}' "$net" 2>/dev/null || true) == "$run_id" ]]; then
        docker network rm "$net" >/dev/null || cleanup_failed=1
    fi
    rm -f -- "$out/backup.dump" "$out/disk.stdout" "$out/disk.stderr"
    unset PGPASSWORD POSTGRES_PASSWORD
    if (( cleanup_failed )); then
        record cleanup fail 'one or more task-owned resources could not be removed'
        rc=1
    else
        record cleanup pass 'task-owned containers, volumes and network removed'
    fi
    exit "$rc"
}
trap cleanup EXIT
record setup pass 'GitHub-hosted runner and exact clean commit verified'
timeout 120 docker pull "$image" >/dev/null
image_id=$(docker image inspect --format '{{.Id}}' "$image")
docker network create --internal --label "$label" "$net" >/dev/null
[[ $(docker network inspect --format '{{ index .Labels "fusionpanel.qualification" }}' "$net") == "$run_id" ]]
for volume in "$pv" "$rv" "$dv"; do
    docker volume create --label "$label" "$volume" >/dev/null
    owned_volume "$volume" || { echo 'Volume ownership mismatch' >&2; exit 1; }
done
limits=(--memory=512m --cpus=1 --pids-limit=128 --security-opt=no-new-privileges)
docker run -d --name "$primary" --label "$label" --network "$net" --network-alias primary \
    "${limits[@]}" -e POSTGRES_PASSWORD -v "$pv:/var/lib/postgresql/data" \
    "$image" postgres -c listen_addresses='*' -c wal_level=replica -c max_wal_senders=5 >/dev/null
wait_ready() {
    local name=$1
    for _ in {1..60}; do
        if [[ $(docker inspect --format '{{.State.Running}}' "$name") != true ]]; then
            docker logs "$name" >&2
            echo 'PostgreSQL container stopped during startup' >&2
            return 1
        fi
        if docker exec --user postgres "$name" pg_isready -h 127.0.0.1 -U postgres -q 2>/dev/null; then return 0; fi
        sleep 1
    done
    echo 'PostgreSQL readiness timeout' >&2; return 1
}
sql() {
    timeout 30 docker exec --user postgres "$1" psql -X -v ON_ERROR_STOP=1 -At -U postgres -d postgres -c "$2"
}
wait_ready "$primary"
# Permit only the isolated network's replication connection.
docker exec --user postgres "$primary" sh -ec \
    'printf "\nhost replication postgres 0.0.0.0/0 scram-sha-256\n" >> "$PGDATA/pg_hba.conf"; pg_ctl -D "$PGDATA" reload' >/dev/null
primary_ip=$(docker inspect --format "{{(index .NetworkSettings.Networks \"$net\").IPAddress}}" "$primary")
[[ -n "$primary_ip" ]]
docker run -d --name "$replica" --label "$label" --network "$net" \
    "${limits[@]}" -e PGPASSWORD -e PGDATA=/var/lib/postgresql/data \
    -v "$rv:/var/lib/postgresql/data" --entrypoint sh "$image" -ec \
    'chown postgres:postgres "$PGDATA"; chmod 0700 "$PGDATA"; gosu postgres pg_basebackup -d "host=primary user=postgres application_name=fp_replica" -D "$PGDATA" -R -X stream; exec gosu postgres postgres -c listen_addresses="*"' >/dev/null
wait_ready "$replica"
streaming=0
for _ in {1..60}; do
    if [[ $(sql "$primary" "SELECT count(*) FROM pg_stat_replication WHERE application_name='fp_replica' AND state='streaming'") == 1 ]]; then streaming=1; break; fi
    sleep 1
done
(( streaming )) || { echo 'Streaming replication not established' >&2; exit 1; }
[[ $(sql "$replica" 'SELECT pg_is_in_recovery()') == t ]]
sql "$primary" "ALTER SYSTEM SET synchronous_standby_names = 'FIRST 1 (fp_replica)'" >/dev/null
sql "$primary" 'SELECT pg_reload_conf()' >/dev/null
sync=0
for _ in {1..30}; do
    if [[ $(sql "$primary" "SELECT count(*) FROM pg_stat_replication WHERE sync_state='sync'") == 1 ]]; then sync=1; break; fi
    sleep 1
done
(( sync )) || { echo 'Synchronous standby not established' >&2; exit 1; }
sql "$primary" "SET synchronous_commit=remote_apply; CREATE TABLE qualification_data(id int PRIMARY KEY, value text NOT NULL); INSERT INTO qualification_data VALUES (1,'before-partition'),(2,'replicated')" >/dev/null
[[ $(sql "$replica" 'SELECT count(*) FROM qualification_data') == 2 ]]

current=chaos_partition
docker network disconnect "$net" "$primary"
if timeout 5 docker exec --user postgres "$replica" pg_isready -h "$primary_ip" -t 2 -q; then
    echo 'Primary remains reachable after network disconnect' >&2; exit 1
fi
[[ $(sql "$replica" 'SELECT pg_is_in_recovery()') == t ]]
record "$current" pass 'Primary detached from isolated network; replica could not reach primary TCP'

current=chaos_node_kill
docker kill --signal KILL "$primary" >/dev/null
[[ $(docker inspect --format '{{.State.Running}}' "$primary") == false ]]
record "$current" pass 'Primary database container killed and confirmed stopped'

current=database_failover
docker exec --user postgres "$replica" sh -ec 'pg_ctl -D "$PGDATA" promote -w -t 30' >/dev/null
[[ $(sql "$replica" 'SELECT pg_is_in_recovery()') == f ]]
[[ $(sql "$replica" "SELECT count(*) FROM qualification_data WHERE (id=1 AND value='before-partition') OR (id=2 AND value='replicated')") == 2 ]]
sql "$replica" "INSERT INTO qualification_data VALUES (3,'after-promotion')" >/dev/null
[[ $(sql "$replica" 'SELECT count(*) FROM qualification_data') == 3 ]]
record "$current" pass 'Standby manually promoted after fencing; pre-failure rows and new write verified'

current=disaster_recovery
umask 077
timeout 60 docker exec --user postgres "$replica" pg_dump -U postgres -d postgres -Fc > "$out/backup.dump"
[[ -s "$out/backup.dump" ]]
docker run -d --name "$restore" --label "$label" --network "$net" "${limits[@]}" \
    --tmpfs /scratch:rw,size=16m,mode=0777 -e POSTGRES_PASSWORD \
    -v "$dv:/var/lib/postgresql/data" "$image" postgres -c listen_addresses='*' >/dev/null
wait_ready "$restore"
timeout 60 docker exec -i --user postgres "$restore" pg_restore -U postgres -d postgres --exit-on-error < "$out/backup.dump"
before=$(sql "$replica" "SELECT md5(string_agg(id::text || ':' || value, ',' ORDER BY id)) FROM qualification_data")
after=$(sql "$restore" "SELECT md5(string_agg(id::text || ':' || value, ',' ORDER BY id)) FROM qualification_data")
[[ -n "$before" && "$before" == "$after" ]]
record "$current" pass 'Logical backup restored to an independent PostgreSQL instance; row checksum matched'

current=chaos_disk_full
docker exec --user postgres "$restore" mkdir /scratch/pgspace
sql "$restore" "CREATE TABLESPACE fp_full LOCATION '/scratch/pgspace'" >/dev/null
sql "$restore" 'CREATE TABLE disk_pressure(payload text) TABLESPACE fp_full' >/dev/null
# A separate 16 MiB tmpfs bounds the failure; never fill the runner's disk.
if timeout 40 docker exec --user postgres "$restore" psql -X -v ON_ERROR_STOP=1 -At -U postgres -d postgres \
    -c "SET statement_timeout='30s'" -c '\set VERBOSITY verbose' \
    -c "INSERT INTO disk_pressure SELECT (SELECT string_agg(md5((i*1000+j)::text),'') FROM generate_series(1,32) j) FROM generate_series(1,30000) i" \
    > "$out/disk.stdout" 2> "$out/disk.stderr"; then
    echo 'Expected bounded filesystem exhaustion did not occur' >&2; exit 1
fi
grep -q '53100' "$out/disk.stderr" || { echo 'Expected SQLSTATE 53100 not observed' >&2; exit 1; }
[[ $(sql "$restore" 'SELECT count(*) FROM qualification_data') == 3 ]]
[[ $(sql "$restore" 'SELECT count(*) FROM disk_pressure') == 0 ]]
sql "$restore" 'DROP TABLE disk_pressure' >/dev/null
sql "$restore" 'DROP TABLESPACE fp_full' >/dev/null
record "$current" pass 'PostgreSQL received ENOSPC on isolated 16 MiB tmpfs; failed transaction rolled back and existing data remained readable'
rm -f -- "$out/disk.stdout" "$out/disk.stderr"
current=complete
record complete pass 'All infrastructure checks completed; application-level failover remains unverified'

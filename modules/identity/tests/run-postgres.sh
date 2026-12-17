#!/usr/bin/env bash
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(id -u) != 0 ]] || {
  echo 'Requires an unprivileged GitHub-hosted runner' >&2
  exit 1
}
bindir=$(pg_config --bindir)
for binary in initdb pg_ctl createdb; do
  [[ -x "$bindir/$binary" ]] || { echo "Missing PostgreSQL server tool $binary" >&2; exit 1; }
done
umask 077
scratch=$(mktemp -d "${RUNNER_TEMP:?}/fp-s46-identity-pg.XXXXXXXX")
cleanup() {
  if [[ -f "$scratch/data/postmaster.pid" ]]; then
    "$bindir/pg_ctl" -D "$scratch/data" -m fast -w stop >/dev/null 2>&1 || true
  fi
  rm -rf -- "$scratch"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj '/CN=FP identity CA' \
  -keyout "$scratch/ca.key" -out "$scratch/ca.crt" >/dev/null 2>&1
openssl req -new -newkey rsa:2048 -nodes -subj '/CN=localhost' \
  -keyout "$scratch/server.key" -out "$scratch/server.csr" >/dev/null 2>&1
printf 'subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\n' > "$scratch/server.ext"
openssl x509 -req -in "$scratch/server.csr" -CA "$scratch/ca.crt" -CAkey "$scratch/ca.key" \
  -CAcreateserial -days 1 -extfile "$scratch/server.ext" -out "$scratch/server.crt" >/dev/null 2>&1
openssl x509 -in "$scratch/ca.crt" -outform DER -out "$scratch/ca.der"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj '/CN=Wrong CA' \
  -keyout "$scratch/wrong.key" -out "$scratch/wrong.crt" >/dev/null 2>&1
openssl x509 -in "$scratch/wrong.crt" -outform DER -out "$scratch/wrong.der"
password=$(openssl rand -hex 24)
printf '%s\n' "$password" > "$scratch/password"
port=$(python3 - <<'PY'
import socket
with socket.socket() as sock:
    sock.bind(("127.0.0.1", 0))
    print(sock.getsockname()[1])
PY
)
"$bindir/initdb" -D "$scratch/data" --username=fp --pwfile="$scratch/password" \
  --auth-local=trust --auth-host=scram-sha-256 >/dev/null
"$bindir/pg_ctl" -D "$scratch/data" -l "$scratch/postgres.log" -w start \
  -o "-h 127.0.0.1 -p $port -c unix_socket_directories=$scratch -c ssl=on -c ssl_cert_file=$scratch/server.crt -c ssl_key_file=$scratch/server.key" >/dev/null
PGPASSWORD="$password" "$bindir/createdb" -h 127.0.0.1 -p "$port" -U fp fp
PGPASSWORD="$password" "$bindir/createdb" -h 127.0.0.1 -p "$port" -U fp fp_recovery
export FP_S46_IDENTITY_PG_DSN="host=localhost hostaddr=127.0.0.1 port=$port user=fp password=$password dbname=fp"
export FP_S46_IDENTITY_RECOVERY_DSN="host=localhost hostaddr=127.0.0.1 port=$port user=fp password=$password dbname=fp_recovery"
export FP_S46_IDENTITY_PG_CA="$scratch/ca.der" FP_S46_IDENTITY_PG_WRONG_CA="$scratch/wrong.der"
if [[ ${FP_S46_DATABASES_TEST:-0} == 1 ]]; then
  python3 -B tests/e2e/sprint46/databases-postgres.py
elif [[ ${FP_S46_WEBSITES_TEST:-0} == 1 ]]; then
  python3 -B tests/e2e/sprint46/websites-postgres.py
elif [[ ${FP_S46_CRON_TEST:-0} == 1 ]]; then
  python3 -B tests/e2e/sprint46/cron-postgres.py
elif [[ ${FP_S46_FAILOVER_TEST:-0} == 1 ]]; then
  python3 -B tests/qualification/s46-api-failover-mtls.py
elif [[ ${FP_S46_IDENTITY_API_TEST:-0} == 1 ]]; then
  PGPASSWORD="$password" "$bindir/createdb" -h 127.0.0.1 -p "$port" -U fp fp_api
  export FUSIONPANEL_IDENTITY_POSTGRES_DSN="host=localhost hostaddr=127.0.0.1 port=$port user=fp password=$password dbname=fp_api"
  export FUSIONPANEL_IDENTITY_POSTGRES_CA_DER="$scratch/ca.der"
  cargo test --locked -p fusionpanel-api --bin fusionpanel-api postgres_identity_api_auth -- --ignored --test-threads=1
else
  cargo test --locked -p identity --test postgres_identity_live -- --ignored --test-threads=1
  cargo test --locked -p identity --lib postgres_identity_recovers_after_fence -- --ignored --test-threads=1
fi

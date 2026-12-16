#!/usr/bin/env bash
set -euo pipefail

if [[ ${GITHUB_ACTIONS:-} != true || ${RUNNER_ENVIRONMENT:-} != github-hosted ]]; then
  echo 'Requires a disposable GitHub-hosted runner' >&2
  exit 1
fi

scratch=$(mktemp -d "${RUNNER_TEMP:-/tmp}/fp-s46-pg.XXXXXXXX")
name="fp-s46-pg-${GITHUB_RUN_ID:?}-${GITHUB_RUN_ATTEMPT:?}"
owner="${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
created=false
cleanup() {
  if [[ $created == true ]]; then
    actual=$(docker inspect -f '{{ index .Config.Labels "fp.s46.owner" }}' "$name" 2>/dev/null || true)
    if [[ $actual == "$owner" ]]; then docker rm -f -v "$name" >/dev/null || true; fi
  fi
  rm -rf -- "$scratch"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
umask 077
mkdir "$scratch/tls"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj '/CN=FP S46 Test CA' \
  -keyout "$scratch/ca.key" -out "$scratch/ca.crt" >/dev/null 2>&1
openssl req -new -newkey rsa:2048 -nodes -subj '/CN=localhost' \
  -keyout "$scratch/tls/server.key" -out "$scratch/server.csr" >/dev/null 2>&1
printf 'subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\n' > "$scratch/server.ext"
openssl x509 -req -in "$scratch/server.csr" -CA "$scratch/ca.crt" -CAkey "$scratch/ca.key" \
  -CAcreateserial -days 1 -extfile "$scratch/server.ext" -out "$scratch/tls/server.crt" >/dev/null 2>&1
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj '/CN=FP S46 Wrong CA' \
  -keyout "$scratch/wrong.key" -out "$scratch/wrong.crt" >/dev/null 2>&1
openssl x509 -in "$scratch/ca.crt" -outform DER -out "$scratch/ca.der"
openssl x509 -in "$scratch/wrong.crt" -outform DER -out "$scratch/wrong.der"
password=$(openssl rand -hex 24)
docker create --name "$name" --label "fp.s46.owner=$owner" \
  --memory=1g --cpus=2 --pids-limit=200 -p 127.0.0.1::5432 \
  -e "POSTGRES_PASSWORD=$password" -e POSTGRES_USER=fp -e POSTGRES_DB=fp \
  postgres:16 sh -ec '
    chmod 755 /run/fp-tls
    chmod 644 /run/fp-tls/server.crt
    chown postgres:postgres /run/fp-tls/server.key
    chmod 600 /run/fp-tls/server.key
    exec docker-entrypoint.sh postgres -c ssl=on -c ssl_cert_file=/run/fp-tls/server.crt -c ssl_key_file=/run/fp-tls/server.key
  ' >/dev/null
created=true
docker cp "$scratch/tls" "$name:/run/fp-tls"
docker start "$name" >/dev/null
ready=false
for _ in $(seq 1 60); do
  if docker exec "$name" pg_isready -h 127.0.0.1 -U fp -d fp >/dev/null 2>&1; then ready=true; break; fi
  sleep 1
done
if [[ $ready != true ]]; then echo 'PostgreSQL did not become ready' >&2; exit 1; fi
port=$(docker port "$name" 5432/tcp | sed 's/.*://')
[[ $port =~ ^[0-9]+$ ]]
export FP_S46_PG_DSN="host=localhost hostaddr=127.0.0.1 port=$port user=fp password=$password dbname=fp"
export FP_S46_PG_WRONG_HOST_DSN="host=127.0.0.1 port=$port user=fp password=$password dbname=fp"
export FP_S46_PG_CA_DER="$scratch/ca.der" FP_S46_PG_WRONG_CA_DER="$scratch/wrong.der"
cargo test --locked -p fusionpanel-control-store --test postgres_live_s46 -- --ignored

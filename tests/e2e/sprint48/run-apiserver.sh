#!/usr/bin/env bash
set -euo pipefail
if [[ ${GITHUB_ACTIONS:-} != true || ${RUNNER_ENVIRONMENT:-} != github-hosted ]]; then
  echo 'Requires a disposable GitHub-hosted runner' >&2
  exit 1
fi
[[ $(uname -m) == x86_64 ]]
root=$(cd "$(dirname "$0")/../../.." && pwd)
scratch=$(mktemp -d "${RUNNER_TEMP:?}/fp-s48.XXXXXXXX")
owner="${GITHUB_RUN_ID:?}-${GITHUB_RUN_ATTEMPT:?}"
prefix="fp-s48-$owner"
network="$prefix-net"
image="fp-s48-fixture:$owner"
containers=("$prefix-app" "$prefix-api" "$prefix-etcd")
cleanup() {
  for name in "${containers[@]}"; do
    label=$(docker inspect -f '{{ index .Config.Labels "fp.s48.owner" }}' "$name" 2>/dev/null || true)
    if [[ $label == "$owner" ]]; then docker rm -f -v "$name" >/dev/null || true; fi
  done
  label=$(docker network inspect -f '{{ index .Labels "fp.s48.owner" }}' "$network" 2>/dev/null || true)
  if [[ $label == "$owner" ]]; then docker network rm "$network" >/dev/null || true; fi
  label=$(docker image inspect -f '{{ index .Config.Labels "fp.s48.owner" }}' "$image" 2>/dev/null || true)
  if [[ $label == "$owner" ]]; then docker image rm "$image" >/dev/null || true; fi
  rm -rf -- "$scratch"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
umask 077
mkdir "$scratch/pki"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj '/CN=FP S48 CA' \
  -keyout "$scratch/ca.key" -out "$scratch/ca.crt" >/dev/null 2>&1
openssl req -new -newkey rsa:2048 -nodes -subj '/CN=apiserver' \
  -keyout "$scratch/pki/server.key" -out "$scratch/server.csr" >/dev/null 2>&1
printf 'subjectAltName=DNS:apiserver\nextendedKeyUsage=serverAuth\n' > "$scratch/server.ext"
openssl x509 -req -in "$scratch/server.csr" -CA "$scratch/ca.crt" -CAkey "$scratch/ca.key" \
  -CAcreateserial -days 1 -extfile "$scratch/server.ext" -out "$scratch/pki/server.crt" >/dev/null 2>&1
cp "$scratch/ca.crt" "$scratch/pki/ca.crt"
token=$(openssl rand -hex 32)
printf '%s,fp-s48,fp-s48,"system:masters"\n' "$token" > "$scratch/pki/tokens.csv"

curl --fail --silent --show-error --location --retry 3 --max-time 120 \
  https://dl.k8s.io/release/v1.32.0/bin/linux/amd64/kubectl -o "$scratch/kubectl"
curl --fail --silent --show-error --location --retry 3 --max-time 60 \
  https://dl.k8s.io/release/v1.32.0/bin/linux/amd64/kubectl.sha256 -o "$scratch/kubectl.sha256"
printf '%s  %s\n' "$(cat "$scratch/kubectl.sha256")" "$scratch/kubectl" | sha256sum --check --status
chmod 755 "$scratch/kubectl"

docker network create --internal --subnet 10.248.48.0/24 --label "fp.s48.owner=$owner" "$network" >/dev/null
subnet=$(docker network inspect -f '{{ (index .IPAM.Config 0).Subnet }}' "$network")
api_ip=$(python3 -c 'import ipaddress,sys; print(ipaddress.ip_network(sys.argv[1]).network_address + 10)' "$subnet")
docker run -d --name "$prefix-etcd" --label "fp.s48.owner=$owner" --network "$network" --network-alias etcd \
  --user 0:0 --security-opt=no-new-privileges --memory=512m --cpus=1 --pids-limit=128 \
  --entrypoint /usr/local/bin/etcd registry.k8s.io/etcd:3.5.16-0 \
  --name=default --listen-client-urls=http://0.0.0.0:2379 --advertise-client-urls=http://etcd:2379 \
  --listen-peer-urls=http://0.0.0.0:2380 --initial-advertise-peer-urls=http://etcd:2380 \
  --initial-cluster=default=http://etcd:2380 >/dev/null
# Copy only the server material into the API server, never the CA private key.
docker create --name "$prefix-api" --label "fp.s48.owner=$owner" --network "$network" --network-alias apiserver --ip "$api_ip" \
  --user 0:0 --security-opt=no-new-privileges --memory=1536m --cpus=1 --pids-limit=256 \
  --entrypoint /usr/local/bin/kube-apiserver registry.k8s.io/kube-apiserver:v1.32.0 \
  --etcd-servers=http://etcd:2379 --bind-address=0.0.0.0 --advertise-address="$api_ip" --secure-port=6443 \
  --tls-cert-file=/pki/server.crt --tls-private-key-file=/pki/server.key \
  --client-ca-file=/pki/ca.crt --token-auth-file=/pki/tokens.csv --anonymous-auth=false \
  --authorization-mode=RBAC --service-cluster-ip-range=10.96.0.0/12 \
  --service-account-issuer=https://kubernetes.default.svc \
  --service-account-signing-key-file=/pki/server.key --service-account-key-file=/pki/server.key >/dev/null
docker cp "$scratch/pki" "$prefix-api:/pki"
docker start "$prefix-api" >/dev/null

docker build --label "fp.s48.owner=$owner" -t "$image" -f "$root/tests/e2e/sprint48/Dockerfile" "$root/tests/e2e/sprint48"
docker run -d --name "$prefix-app" --label "fp.s48.owner=$owner" --network "$network" \
  --security-opt=no-new-privileges --memory=1536m --cpus=1 --pids-limit=256 -p 127.0.0.1::8080 "$image" >/dev/null
docker cp "$root/target/debug/fusionpanel-api" "$prefix-app:/opt/fp-s48/api"
docker cp "$root/target/debug/fusionpanel-cli" "$prefix-app:/opt/fp-s48/cli"
docker cp "$scratch/kubectl" "$prefix-app:/usr/bin/kubectl"
# The kubeconfig is root-owned and protected inside the disposable app container.
ca=$(base64 -w0 "$scratch/ca.crt")
cat > "$scratch/kubeconfig" <<CONFIG
apiVersion: v1
kind: Config
clusters:
- name: smoke
  cluster:
    server: https://apiserver:6443
    certificate-authority-data: $ca
users:
- name: smoke
  user:
    token: $token
contexts:
- name: s48
  context:
    cluster: smoke
    user: smoke
    namespace: tenant-s48
current-context: s48
CONFIG
docker cp "$scratch/kubeconfig" "$prefix-app:/opt/fp-s48/kubeconfig"
ready=false
for _ in $(seq 1 90); do
  if docker exec "$prefix-app" /usr/bin/kubectl --kubeconfig=/opt/fp-s48/kubeconfig --request-timeout=3s get --raw=/readyz >/dev/null 2>&1; then ready=true; break; fi
  sleep 2
done
if [[ $ready != true ]]; then echo 'Kubernetes API did not become ready' >&2; exit 1; fi
docker exec "$prefix-app" /usr/bin/kubectl --kubeconfig=/opt/fp-s48/kubeconfig --request-timeout=10s create namespace tenant-s48 >/dev/null
export FP_S48_APP="$prefix-app"
node "$root/tests/e2e/sprint48/smoke.mjs"

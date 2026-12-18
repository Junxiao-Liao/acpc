#!/bin/bash
set -euo pipefail

test ! -e deploy/auth.json && test ! -L deploy/auth.json
test ! -e deploy/host.env && test ! -L deploy/host.env
project="$(mktemp -d)"
export COMPOSE_PROJECT_NAME="acpc-tunnel-ci-$$"
export COMPOSE_FILE=deploy/compose.tunnel.yml
export PODMAN_COMPOSE_PROVIDER="${PODMAN_COMPOSE_PROVIDER:-podman-compose}"
export ACPC_HOST_BINARY=target/debug/acpc-host
export CLOUDFLARED_IMAGE=docker.io/cloudflare/cloudflared:2026.12.0
export ACPC_TUNNEL_TOKEN_FILE="$project/tunnel-token"
trap 'podman compose down --volumes >/dev/null || true; rm -f -- deploy/auth.json deploy/host.env "$ACPC_TUNNEL_TOKEN_FILE"; rmdir -- "$project"' EXIT

cp deploy/auth.example.json deploy/auth.json
printf 'fixture-not-a-token\n' > "$ACPC_TUNNEL_TOKEN_FILE"
printf 'ACPC_SIGNING_KEY=%064d\nACPC_RESEND_API_KEY=fixture-not-a-key\n' 1 > deploy/host.env

podman compose config --quiet
podman compose up -d --build host
container="$(podman ps -q --filter "label=com.docker.compose.project=$COMPOSE_PROJECT_NAME" --filter "label=com.docker.compose.service=host")"
test -n "$container"
test -z "$(podman port "$container")"
podman run --rm "$CLOUDFLARED_IMAGE" tunnel run --help | grep -- --token-file
address="$(podman inspect "$container" --format '{{.NetworkSettings.IPAddress}}')"
if test -z "$address"; then
    pod="$(podman inspect "$container" --format '{{.Pod}}')"
    test -n "$pod"
    address="$(podman pod inspect "$pod" --format '{{.InfraContainerID}}' | xargs podman inspect --format '{{.NetworkSettings.IPAddress}}')"
fi
test -n "$address"
ACPC_PROBE_ADDRESS="$address" python3 - <<'PY'
import http.client
import os

def request(headers):
    connection = http.client.HTTPConnection(os.environ["ACPC_PROBE_ADDRESS"], 8080, timeout=5)
    try:
        connection.request("GET", "/api/cloud/chats", headers=headers)
        response = connection.getresponse()
        response.read()
        return response.status
    finally:
        connection.close()

host = {"Host": "acpc.example.com"}
assert request(host) == 401
assert request({**host, "Origin": "https://other.example.com"}) == 403
assert request({"Host": "other.example.com"}) == 400
PY
podman exec "$container" sh -ec '
    test "$(id -u)" = 65532
    test "$(stat -c %a /var/lib/acpc)" = 700
    test -f /var/lib/acpc/cloud.sqlite3
'

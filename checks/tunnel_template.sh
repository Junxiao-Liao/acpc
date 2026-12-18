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
cat > "$project/probe.py" <<'PY'
import http.client

def request(headers):
    connection = http.client.HTTPConnection("127.0.0.1", 8080, timeout=5)
    try:
        connection.request("GET", "/api/cloud/chats", headers=headers)
        response = connection.getresponse()
        response.read()
        return response.status
    finally:
        connection.close()

try:
    host = {"Host": "acpc.example.com"}
    assert request(host) == 401, request(host)
    assert request({**host, "Origin": "https://other.example.com"}) == 403
    assert request({"Host": "other.example.com"}) == 400
except (ConnectionError, OSError):
    raise SystemExit(75)
PY
probe() {
    if test -n "$pod"; then
        podman run --rm --pod "$pod" -v "$project/probe.py:/probe.py:ro" docker.io/library/python:3.12-alpine python /probe.py
    else
        podman run --rm --network "container:$container" -v "$project/probe.py:/probe.py:ro" docker.io/library/python:3.12-alpine python /probe.py
    fi
}
pod="$(podman inspect "$container" --format '{{.Pod}}')"
ready=""
for _ in $(seq 1 20); do
    if probe; then
        ready=yes
        break
    else
        status=$?
    fi
    if test "$status" != 75; then
        echo "probe failed with unexpected status $status" >&2
        break
    fi
    sleep 1
done
if test -z "$ready"; then
    podman ps -a >&2 || true
    podman logs "$container" >&2 || true
    exit 1
fi
podman exec "$container" sh -ec '
    test "$(id -u)" = 65532
    test "$(stat -c %a /var/lib/acpc)" = 700
    test -f /var/lib/acpc/cloud.sqlite3
'

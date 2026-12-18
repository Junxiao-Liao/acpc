#!/bin/bash
set -euo pipefail

test ! -e deploy/auth.json && test ! -L deploy/auth.json
test ! -e deploy/host.env && test ! -L deploy/host.env
project="$(mktemp -d)"
export COMPOSE_PROJECT_NAME="acpc-tunnel-ci-$$"
export PODMAN_COMPOSE_PROVIDER="${PODMAN_COMPOSE_PROVIDER:-podman-compose}"
export ACPC_HOST_BINARY=target/debug/acpc-host
export CLOUDFLARED_IMAGE=docker.io/cloudflare/cloudflared:2026.12.0
export ACPC_TUNNEL_TOKEN_FILE="$project/tunnel-token"
export ACPC_PROBE_SCRIPT="$project/probe.py"
compose() {
    podman compose -f deploy/compose.tunnel.yml -f checks/compose.tunnel-probe.yml "$@"
}
trap 'compose down --volumes >/dev/null || true; rm -rf -- "$project"; rm -f -- deploy/auth.json deploy/host.env' EXIT

cp deploy/auth.example.json deploy/auth.json
printf 'fixture-not-a-token\n' > "$ACPC_TUNNEL_TOKEN_FILE"
printf 'ACPC_SIGNING_KEY=%064d\nACPC_RESEND_API_KEY=fixture-not-a-key\n' 1 > deploy/host.env

compose config --quiet
compose up -d --build host
container="$(podman ps -q --filter "label=com.docker.compose.project=$COMPOSE_PROJECT_NAME" --filter "label=com.docker.compose.service=host")"
test -n "$container"
test -z "$(podman port "$container")"
podman run --rm "$CLOUDFLARED_IMAGE" tunnel run --help | grep -- --token-file
cat > "$project/probe.py" <<'PY'
import http.client
import time

def request(headers):
    connection = http.client.HTTPConnection("127.0.0.1", 8080, timeout=5)
    try:
        connection.request("GET", "/api/cloud/chats", headers=headers)
        response = connection.getresponse()
        response.read()
        return response.status
    finally:
        connection.close()

deadline = time.monotonic() + 30
while True:
    try:
        host = {"Host": "acpc.example.com"}
        statuses = [
            request(host),
            request({**host, "Origin": "https://other.example.com"}),
            request({"Host": "other.example.com"}),
        ]
        break
    except (ConnectionError, OSError):
        if time.monotonic() >= deadline:
            raise
        time.sleep(0.5)

assert statuses[0] == 401, statuses
assert statuses[1] == 403, statuses
assert statuses[2] == 400, statuses
PY
compose up -d probe
probe_container="$(podman ps -aq --filter "label=com.docker.compose.project=$COMPOSE_PROJECT_NAME" --filter "label=com.docker.compose.service=probe")"
test -n "$probe_container"
for _ in $(seq 1 40); do
    state="$(podman inspect "$probe_container" --format '{{.State.Status}}')"
    if test "$state" = "exited" || test "$state" = "stopped"; then
        break
    fi
    sleep 1
done
probe_logs="$(podman logs "$probe_container" 2>&1)"
probe_exit="$(podman inspect "$probe_container" --format '{{.State.ExitCode}}')"
if test "$probe_exit" != 0; then
    echo "probe container failed with exit $probe_exit" >&2
    echo "$probe_logs" >&2
    podman ps -a >&2 || true
    podman logs "$container" >&2 || true
    exit 1
fi
podman exec "$container" sh -ec '
    test "$(id -u)" = 65532
    test "$(stat -c %a /var/lib/acpc)" = 700
    test -f /var/lib/acpc/cloud.sqlite3
'

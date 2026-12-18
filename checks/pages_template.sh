#!/bin/bash
set -euo pipefail

test ! -e deploy/auth.json && test ! -L deploy/auth.json
test ! -e deploy/host.env && test ! -L deploy/host.env
project="$(mktemp -d)"
export COMPOSE_PROJECT_NAME="acpc-pages-ci-$$"
export COMPOSE_FILE="deploy/compose.pages.yml:$project/compose.test.yml"
export PODMAN_COMPOSE_PROVIDER="${PODMAN_COMPOSE_PROVIDER:-podman-compose}"
export ACPC_HOST_BINARY=target/debug/acpc-host
export CADDY_IMAGE=docker.io/library/caddy:2.11-alpine
export ACPC_ORIGIN_HOST=origin.example.test
export ACPC_PUBLIC_HOST=acpc.example.com
export ACPC_ORIGIN_SECRET="$(printf '%064d' 2)"

trap 'podman compose down --volumes >/dev/null || true; rm -f -- deploy/auth.json deploy/host.env "$project"/{compose.test.yml,Caddyfile,origin.pem,origin.key}; rmdir -- "$project"' EXIT
cp deploy/auth.example.json deploy/auth.json
printf 'ACPC_SIGNING_KEY=%064d\nACPC_RESEND_API_KEY=fixture-not-a-key\n' 1 > deploy/host.env
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=$ACPC_ORIGIN_HOST" \
    -addext "subjectAltName=DNS:$ACPC_ORIGIN_HOST" -keyout "$project/origin.key" \
    -out "$project/origin.pem" 2>/dev/null
# The temporary directory stays private; Caddy must be able to read the mounted fixture key.
chmod 0644 "$project/origin.key"
sed '/^{\$ACPC_ORIGIN_HOST} {/a\    tls /fixture/origin.pem /fixture/origin.key' \
    deploy/Caddyfile > "$project/Caddyfile"
cat > "$project/compose.test.yml" <<YAML
services:
  host:
    ports: !override
      - "127.0.0.1::443"
  caddy:
    volumes:
      - "$project/Caddyfile:/etc/caddy/Caddyfile:ro"
      - "$project/origin.pem:/fixture/origin.pem:ro"
      - "$project/origin.key:/fixture/origin.key:ro"
YAML

podman compose config --quiet
podman compose up --build -d
container="$(podman ps -q --filter "label=com.docker.compose.project=$COMPOSE_PROJECT_NAME" --filter "label=com.docker.compose.service=host")"
test -n "$container"
address="$(podman port "$container" 443)"
port="${address##*:}"
url="https://$ACPC_ORIGIN_HOST:$port"
status() {
    curl --silent --show-error --cacert "$project/origin.pem" --max-time 5 \
        --noproxy '*' --resolve "$ACPC_ORIGIN_HOST:$port:127.0.0.1" \
        --output /dev/null --write-out '%{http_code}' "$@"
}
ready=0
for _ in {1..20}; do
    if [[ "$(status "$url/api/cloud/chats" 2>/dev/null)" = 404 ]]; then
        ready=1
        break
    fi
    sleep 0.5
done
if [[ "$ready" = 0 ]]; then
    podman compose logs --tail 20
    exit 1
fi
origin_secret="X-Acpc-Origin-Secret: $ACPC_ORIGIN_SECRET"
test "$(status -H 'X-Acpc-Origin-Secret: wrong' "$url/api/cloud/chats")" = 404
test "$(status -H "$origin_secret" "$url/")" = 404
test "$(status -H "$origin_secret" "$url/api/cloud/chats")" = 401
test "$(status -H "$origin_secret" -H 'Origin: https://other.example.test' "$url/api/cloud/chats")" = 403

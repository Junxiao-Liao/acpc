#!/bin/bash
set -euo pipefail

repo="$(git rev-parse --show-toplevel)"
fixture="$(mktemp -d)"
trap 'rm -r -- "$fixture"' EXIT

mkdir -p "$fixture"/{bin,deploy/tofu,target/debug,web/dist}
cp "$repo"/deploy/tofu/{deployment.tf,variables.tf} "$fixture/deploy/tofu/"
cp "$repo"/deploy/{Dockerfile,Dockerfile.dockerignore,Caddyfile,compose.tunnel.yml,compose.pages.yml,compose.build.yml} "$fixture/deploy/"
printf 'fixture-page\n' > "$fixture/web/dist/index.html"
printf 'fixture-binary\n' > "$fixture/target/debug/acpc-host"
printf 'fixture-not-in-state\n' > "$fixture/deploy/.env"
printf 'fixture-not-in-state\n' > "$fixture/deploy/.env.pages"
printf 'fixture-not-in-state\n' > "$fixture/deploy/auth.json"
printf 'fixture-not-in-state\n' > "$fixture/deploy/host.env"
cat > "$fixture/bin/podman" <<'SH'
#!/bin/bash
set -euo pipefail
test "$PWD" = "$FIXTURE_DEPLOY"
test -z "${ACPC_ORIGIN_SECRET:-}${ACPC_HOST_IMAGE:-}"
if [[ "$*" == *compose.build.yml* ]]; then
    test "$ACPC_HOST_BINARY" = target/debug/acpc-host
fi
printf '%s\n' "$*" >> "$COMPOSE_CALLS"
SH
chmod +x "$fixture/bin/podman"
export PATH="$fixture/bin:$PATH"
export FIXTURE_DEPLOY="$fixture/deploy"
export COMPOSE_CALLS="$fixture/compose.calls"
export ACPC_ORIGIN_SECRET=fixture-inherited-secret
export ACPC_HOST_IMAGE=fixture-inherited-image
export TF_IN_AUTOMATION=1

cd "$fixture/deploy/tofu"
iac="${ACPC_IAC:-tofu}"
"$iac" fmt -check
"$iac" init -backend=false -input=false
"$iac" validate

if "$iac" plan -input=false -var='ingress_mode=other' -var='build_profile=debug' >/dev/null 2>&1; then
    printf '%s\n' 'Invalid ingress mode was accepted.' >&2
    exit 1
fi
test ! -e "$COMPOSE_CALLS"

"$iac" apply -input=false -auto-approve -var='ingress_mode=tunnel'
"$iac" plan -input=false -detailed-exitcode -var='ingress_mode=tunnel'
"$iac" apply -input=false -auto-approve -var='ingress_mode=pages' -var='build_profile=debug'
printf 'updated-fixture-binary\n' > "$fixture/target/debug/acpc-host"
"$iac" apply -input=false -auto-approve -var='ingress_mode=pages' -var='build_profile=debug'
"$iac" apply -destroy -input=false -auto-approve -var='ingress_mode=pages' -var='build_profile=debug'

diff -u - "$COMPOSE_CALLS" <<'EOF'
compose --project-name acpc --env-file .env --file compose.tunnel.yml config --quiet
compose --project-name acpc --env-file .env --file compose.tunnel.yml up -d --remove-orphans --force-recreate
compose --project-name acpc --env-file .env.pages --file compose.pages.yml --file compose.build.yml config --quiet
compose --project-name acpc --env-file .env.pages --file compose.pages.yml --file compose.build.yml up -d --build --remove-orphans --force-recreate
compose --project-name acpc --env-file .env.pages --file compose.pages.yml --file compose.build.yml config --quiet
compose --project-name acpc --env-file .env.pages --file compose.pages.yml --file compose.build.yml up -d --build --remove-orphans --force-recreate
EOF
if rg -q 'fixture-not-in-state|fixture-inherited-secret' terraform.tfstate*; then
    printf '%s\n' 'Fixture credentials were found in infrastructure state.' >&2
    exit 1
fi

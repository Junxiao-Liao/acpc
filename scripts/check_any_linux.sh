#!/bin/sh
set -eu

[ "$#" -gt 0 ] || { echo "usage: $0 <acpc or acpc-host>..." >&2; exit 2; }

programs="$(mktemp -d)"
trap 'rm -rf "$programs"' EXIT
chmod 0755 "$programs"
cp "$@" "$programs/"

start_each='
mkdir /work
if [ -e /programs/acpc ]; then
  /programs/acpc --version
  /programs/acpc harness add check /programs/acpc --data-dir /work/acpc
  /programs/acpc harness list --data-dir /work/acpc | grep check
fi
if [ -e /programs/acpc-host ]; then
  /programs/acpc-host --version
  printf "%064d\n" 0 \
    | /programs/acpc-host --workspace-root /work --data-dir /work/host --shutdown-on-stdin-eof \
    | grep "^Listening: http"
fi
'

for image in alpine:3 debian:11-slim ubuntu:20.04 rockylinux:8; do
  echo "== $image"
  "${CONTAINER_ENGINE:-docker}" run --rm --volume "$programs:/programs:ro" \
    "docker.io/library/$image" /bin/sh -euc "$start_each"
done

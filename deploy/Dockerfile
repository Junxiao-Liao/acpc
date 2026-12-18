FROM docker.io/library/debian:trixie-slim

ARG HOST_BINARY=target/release/acpc-host

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

RUN install -d -m 0700 -o 65532 -g 65532 /var/lib/acpc

COPY --chmod=0755 ${HOST_BINARY} /usr/local/bin/acpc-host

USER 65532:65532

ENTRYPOINT ["/usr/local/bin/acpc-host"]
CMD ["--auth-config", "/etc/acpc/auth.json", "--port", "8080"]

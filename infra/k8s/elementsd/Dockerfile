# syntax=docker/dockerfile:1
#
# elementsd image for the ember-nodes cluster: the single shared Liquid node
# every CLN pod ember-server creates talks to over RPC (see this directory's
# deployment.yaml and the root infra/README.md's "bitcoind-credentials"
# secret). Pinned release binary, checked against the release's own
# SHA256SUMS -- same approach as liquid-merged's contrib/liquid-poc/Dockerfile.

ARG ELEMENTS_VERSION=23.3.4

FROM debian:bookworm-slim AS elements
ARG ELEMENTS_VERSION
ARG TARGETARCH
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /tmp/elements
RUN set -e; \
    case "${TARGETARCH}" in \
      amd64) triple=x86_64-linux-gnu ;; \
      arm64) triple=aarch64-linux-gnu ;; \
      *) echo "unsupported architecture ${TARGETARCH}"; exit 1 ;; \
    esac; \
    tarball="elements-${ELEMENTS_VERSION}-${triple}.tar.gz"; \
    base="https://github.com/ElementsProject/elements/releases/download/elements-${ELEMENTS_VERSION}"; \
    curl -fsSLO "${base}/${tarball}"; \
    curl -fsSLO "${base}/SHA256SUMS"; \
    grep " ${tarball}\$" SHA256SUMS | sha256sum -c -; \
    tar xzf "${tarball}" --strip-components=1; \
    install -m 755 bin/elementsd bin/elements-cli /usr/local/bin/

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=elements /usr/local/bin/elementsd /usr/local/bin/elements-cli /usr/local/bin/
VOLUME /data
# P2P and RPC ports are passed explicitly via -port/-rpcport in
# deployment.yaml rather than relying on chain defaults -- keep EXPOSE here
# in sync with whatever this image's StatefulSet actually passes.
EXPOSE 7040 7041
ENTRYPOINT ["elementsd"]

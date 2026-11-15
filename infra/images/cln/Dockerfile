# syntax=docker/dockerfile:1
#
# ember's CLN image, built from source from a pinned commit of a fork that adds
# Liquid/Elements chain support (confirmed: upstream Core Lightning has no Liquid
# chainparams at all -- `elementsproject/lightningd:v26.06.10 --network=liquid-regtest`
# fails outright with "Unknown network name"). The build/runtime shape below mirrors
# that fork's own root Dockerfile, which is itself the real recipe upstream CLN
# images are built from.
#
#   git@github.com:MarkCherepovskyi/lightning.git, branch master
#
# NOT the same repo's `liquid-merged` branch: that branch's own asset-channel work
# (an unrelated multi-asset feature ember doesn't use) turned out to carry several
# independent, build- and startup-breaking bugs in the one commit tried here -
# including a DB table a core wallet-init path queries unconditionally on every
# startup, with no migration anywhere in that branch's history to create it. `master`
# already has the Liquid chainparams support ember actually needs, without that
# branch's asset-channel wallet-tracking code path at all.

ARG LIGHTNING_FORK_COMMIT=e3d237736c19e8104fec37d97a6a95d307b2f394
ARG ELEMENTS_VERSION=23.3.4

# --- elements-cli: the fork's bcli plugin invokes this (not bitcoin-cli) once
# chainparams->is_elements is true for a Liquid network. Same pinned-release,
# checksum-verified approach as ../../k8s/elementsd/Dockerfile.
FROM debian:bookworm-slim AS elements-cli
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
    install -m 755 bin/elements-cli /usr/local/bin/

# --- lightningd: built from source from the pinned fork commit. Package list and
# build commands mirror that fork's own root Dockerfile exactly (its "builder" stage),
# minus the cross-compilation machinery ember's other images don't use either.
FROM debian:bookworm-slim AS builder
RUN apt-get update && \
    apt-get install -qq -y --no-install-recommends \
        build-essential \
        ca-certificates \
        wget \
        git \
        autoconf \
        automake \
        bison \
        flex \
        jq \
        libtool \
        gettext \
        python3-dev \
        lowdown \
        pkg-config \
        libffi-dev \
        libicu-dev \
        zlib1g-dev \
        libsqlite3-dev \
        libpq-dev \
        libsodium-dev && \
    rm -rf /var/lib/apt/lists/*

WORKDIR /opt
ADD --chmod=750 https://astral.sh/uv/install.sh      install-uv.sh
ADD --chmod=750 https://sh.rustup.rs                 install-rust.sh
RUN ./install-uv.sh -q
RUN ./install-rust.sh -y -q --profile minimal --component rustfmt
ENV PATH="/root/.cargo/bin:/root/.local/bin:${PATH}"

ARG LIGHTNING_FORK_COMMIT
WORKDIR /opt/lightningd
RUN git clone https://github.com/MarkCherepovskyi/lightning.git . && \
    git checkout "${LIGHTNING_FORK_COMMIT}" && \
    git submodule update --init --recursive --depth 1

RUN ./configure --prefix=/tmp/lightning_install --enable-static --disable-compat --disable-valgrind
RUN uv run make install-program -j$(nproc)

RUN find /tmp/lightning_install -type f -executable -exec file {} + | \
    awk -F: '/ELF/ {print $1}' | \
    xargs -r strip --strip-unneeded

# --- runtime image
FROM debian:bookworm-slim
RUN apt-get update && \
    apt-get install -qq -y --no-install-recommends \
        inotify-tools \
        socat \
        jq \
        libpq5 \
        libsqlite3-0 \
        libsodium23 && \
    apt-get clean && \
    rm -rf /var/lib/apt/lists/*

COPY --from=elements-cli /usr/local/bin/elements-cli  /usr/local/bin/
COPY --from=builder      /tmp/lightning_install/       /usr/local/
# The exact entrypoint already baked into elementsproject/lightningd images
# (verified byte-for-byte against the real v26.06.10 image) -- building from
# source ourselves means we no longer inherit it for free, so vendor it from
# the same source tree instead of rewriting it.
COPY --from=builder      /opt/lightningd/tools/docker-entrypoint.sh /entrypoint.sh
RUN chmod +x /entrypoint.sh

EXPOSE 9735 9736 9835

COPY entrypoint.sh /usr/local/bin/ember-entrypoint.sh
RUN chmod +x /usr/local/bin/ember-entrypoint.sh

ENTRYPOINT ["/usr/local/bin/ember-entrypoint.sh"]

# syntax=docker/dockerfile:1
#
# ember's CLN image, built from source from a pinned commit of a fork that adds
# Liquid/Elements chain support (confirmed: upstream Core Lightning has no Liquid
# chainparams at all -- `elementsproject/lightningd:v26.06.10 --network=liquid-regtest`
# fails outright with "Unknown network name"). The build/runtime shape below mirrors
# that fork's own root Dockerfile, which is itself the real recipe upstream CLN
# images are built from.
#
#   core:    https://github.com/liquid-lightning/lightning
#   plugins: https://github.com/liquid-lightning/cln-plugins
#
# One shared image for every role (ordinary per-user nodes AND the swap-service
# node, cln-swap in the infra repo) -- which plugins actually load is runtime config
# (entrypoint.sh's ASSETSWAP_MODE/ASSETSWAP_PROVIDER/PRICETIERS_EMBER_URL/ASSETCHAN_ASSETS), not a
# build-time choice. The core only knows asset channels' transactions and keeps asset
# coins in the node's wallet; it is feature-bit-gated, so it's inert on a node that
# never negotiates an asset channel. Policy, invoices, routing and sends are the
# plugin's (liquid-plugin/plugin/assetchan/DESIGN.md in cln-plugins).
#
# Both must be commits on a pushed branch: the build clones them. cln-plugins'
# ci/lightning-fork.env pins the core its plugins are built and tested against:
# keep LIGHTNING_FORK_COMMIT the same as there.

ARG LIGHTNING_FORK_COMMIT=95cd625bb7c6ddce1e2e8d779537f6291fd96bb9
ARG ELEMENTS_VERSION=23.3.4
# assetchan.py, assetswap-plugin, pricetiers-plugin and wakeup-plugin.
ARG CLN_PLUGINS_COMMIT=76e2d7aa1a858fe27e9555856ba3e5c64fd12de0

# --- elements-cli: the fork's bcli plugin invokes this (not bitcoin-cli) once
# chainparams->is_elements is true for a Liquid network. Same pinned-release,
# checksum-verified approach as ../elementsd/Dockerfile.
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
RUN git clone https://github.com/liquid-lightning/lightning.git . && \
    git checkout "${LIGHTNING_FORK_COMMIT}" && \
    git submodule update --init --recursive --depth 1

RUN ./configure --prefix=/tmp/lightning_install --enable-static --disable-compat --disable-valgrind
RUN uv run make install-program -j$(nproc)
# Takes a node's database back to what an older image can open. `make
# install-program` leaves it out.
RUN uv run make tools/lightning-downgrade -j$(nproc) && \
    install -m 755 tools/lightning-downgrade /tmp/lightning_install/bin/

# assetswap-plugin (swap-plugin/) and pricetiers-plugin (pricetier-plugin/) come
# from liquid-lightning/cln-plugins. Each is a crate of its own, built against this
# checkout's cln-plugin/cln-rpc crates (the published 0.7 crates lack the fork's
# fields) - the --config patch the plugins' own Cargo.toml describes.
# assetswap-plugin also serves the cln.assetswap.v1.AssetSwap gRPC service
# (entrypoint.sh's ASSETSWAP_GRPC_PORT) on cln-grpc's certificates, so cln-grpc
# itself is stock. Loaded on every node, payer and provider alike (entrypoint.sh):
# neither needs an asset-aware core RPC field, so this is safe on a node that never
# holds an asset channel.
# wakeup-plugin (wakeup-plugin/) is built the same way. entrypoint.sh loads it
# only where WAKEUP_URL is set, i.e. on the swap provider.
ARG CLN_PLUGINS_COMMIT
WORKDIR /opt/cln-plugins
RUN git clone https://github.com/liquid-lightning/cln-plugins.git . && \
    git checkout "${CLN_PLUGINS_COMMIT}"
RUN set -e; \
    for dir in swap-plugin pricetier-plugin wakeup-plugin; do \
      cargo build --release --manifest-path "${dir}/Cargo.toml" \
        --config 'patch.crates-io.cln-plugin.path="/opt/lightningd/plugins"' \
        --config 'patch.crates-io.cln-rpc.path="/opt/lightningd/cln-rpc"'; \
    done; \
    install -m 755 swap-plugin/target/release/assetswap-plugin \
        pricetier-plugin/target/release/pricetiers-plugin \
        wakeup-plugin/target/release/wakeup-plugin \
        /tmp/lightning_install/libexec/c-lightning/plugins/
WORKDIR /opt/lightningd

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
        libsodium23 \
        python3 \
        python3-pip && \
    apt-get clean && \
    rm -rf /var/lib/apt/lists/*

COPY --from=elements-cli /usr/local/bin/elements-cli  /usr/local/bin/
COPY --from=builder      /tmp/lightning_install/       /usr/local/
# cln-plugins' liquid-plugin: opens asset channels, sends and invoices assets.
# Loaded where ASSETCHAN_ASSETS is set (entrypoint.sh). elements.py and pset.py are
# imported by plain `from elements import ...`, not a package import, so they have
# to land in the same directory as assetchan.py -- Python puts a script's own
# directory on sys.path automatically.
COPY --from=builder      /opt/cln-plugins/liquid-plugin/plugin/assetchan/assetchan.py \
                          /opt/cln-plugins/liquid-plugin/plugin/assetchan/elements.py \
                          /opt/cln-plugins/liquid-plugin/plugin/assetchan/pset.py \
                          /usr/local/libexec/c-lightning/plugins/
# A standard pyln-client CLN plugin; installed from this same checkout's vendored
# contrib/pyln-client, not PyPI, so the version actually matches this commit's own
# wire/plugin-protocol expectations. --break-system-packages: there's no venv here
# for assetchan.py's own `#!/usr/bin/env python3` shebang to resolve into.
COPY --from=builder      /opt/lightningd/contrib/pyln-client /tmp/pyln-client
RUN pip install --no-cache-dir --break-system-packages /tmp/pyln-client && \
    rm -rf /tmp/pyln-client
# The exact entrypoint already baked into elementsproject/lightningd images
# (verified byte-for-byte against the real v26.06.10 image) -- building from
# source ourselves means we no longer inherit it for free, so vendor it from
# the same source tree instead of rewriting it.
COPY --from=builder      /opt/lightningd/tools/docker-entrypoint.sh /entrypoint.sh
RUN chmod +x /entrypoint.sh

EXPOSE 19735 19736 19737 9835

COPY entrypoint.sh /usr/local/bin/ember-entrypoint.sh
RUN chmod +x /usr/local/bin/ember-entrypoint.sh

ENTRYPOINT ["/usr/local/bin/ember-entrypoint.sh"]

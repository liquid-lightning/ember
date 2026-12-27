# syntax=docker/dockerfile:1
#
# ember's CLN image, built from source from a pinned commit of a fork that adds
# Liquid/Elements chain support (confirmed: upstream Core Lightning has no Liquid
# chainparams at all -- `elementsproject/lightningd:v26.06.10 --network=liquid-regtest`
# fails outright with "Unknown network name"). The build/runtime shape below mirrors
# that fork's own root Dockerfile, which is itself the real recipe upstream CLN
# images are built from.
#
#   git@github.com:MarkCherepovskyi/lightning.git, branch liquid-evm-swap-dual-fund
#   (liquid-evm-swap plus dual-funded channels on Liquid, asset channels too)
#
# One shared image for every role (ordinary per-user nodes AND the swap-service
# node, cln-swap in the infra repo) -- which plugins actually load is runtime config
# (entrypoint.sh's ASSETSWAP_MODE/ASSETSWAP_PROVIDER/PRICETIERS_EMBER_URL/ASSETCHAN_ASSETS), not a
# build-time choice. This branch's own design doc (contrib/assetchan/DESIGN.md)
# deliberately keeps the core C delta for asset channels minimal (one feature bit
# plus two wire TLVs, confirmed wired into common/features.h, openingd/openingd.c,
# lightningd/channel_control.c) and feature-bit-gated, so it's inert on a node that
# never negotiates an asset channel -- safe to ship to every node, not just the one
# that actually holds one.
#
# NOT `master`: upstream has no Liquid chainparams at all. NOT this fork's own
# `master`, either, even though `plugins/assetswap-plugin`/`pricetiers-plugin` are
# present there -- confirmed directly (not guessed) that master's tree copied those
# plugin directories in without wiring them into the root Cargo.toml workspace
# (`cargo build -p cln-assetswap` fails outright: "did not match any packages"), and
# its own `cln-rpc::XpayRequest` still has no `asset` field the plugin's own
# pay.rs/htlc.rs construct one with. NOT the older `liquid-merged` branch either:
# that branch's asset-channel work (+4,370 core lines, no small-delta discipline)
# carried several independent, build- and startup-breaking bugs in the one commit
# tried against it, including a DB table a core wallet-init path queries
# unconditionally with no migration anywhere in that branch's history to create it.
# `liquid-evm-swap` is this fork's third, from-scratch attempt at asset channels,
# and the first one that actually builds clean end-to-end (verified directly: a
# full clone+submodules+build of lightningd from this exact
# pinned commit).

ARG LIGHTNING_FORK_COMMIT=94ca7a3628a3ec8fa1621aecde7d77b9a2af0562
ARG ELEMENTS_VERSION=23.3.4
# liquid-lightning/cln-plugins: assetswap-plugin, pricetiers-plugin and
# wakeup-plugin. Must be a commit on a pushed branch: the build clones it.
ARG CLN_PLUGINS_COMMIT=defbee7d983b674179b8e3505693ebb77c9e1553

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
RUN git clone https://github.com/MarkCherepovskyi/lightning.git . && \
    git checkout "${LIGHTNING_FORK_COMMIT}" && \
    git submodule update --init --recursive --depth 1

RUN ./configure --prefix=/tmp/lightning_install --enable-static --disable-compat --disable-valgrind
RUN uv run make install-program -j$(nproc)
# Takes a node's database back to what an older image can open. `make
# install-program` leaves it out.
RUN uv run make tools/lightning-downgrade -j$(nproc) && \
    install -m 755 tools/lightning-downgrade /tmp/lightning_install/bin/

# assetswap-plugin and pricetiers-plugin come from liquid-lightning/cln-plugins
# (swap-plugin/, pricetier-plugin/), not from this fork's plugins/ copies. Each
# is a repository of its own, built against this checkout's cln-plugin/cln-rpc
# crates (the published 0.7 crates lack the fork's fields) - the --config
# patch the plugins' own Cargo.toml describes. assetswap-plugin also serves the
# cln.assetswap.v1.AssetSwap gRPC service (entrypoint.sh's ASSETSWAP_GRPC_PORT)
# on cln-grpc's certificates, so cln-grpc itself is stock. Loaded on every node,
# payer and provider alike (entrypoint.sh): neither needs an asset-aware core
# RPC field, so this is safe on a node that never holds an asset channel.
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
# contrib/assetchan (assetchan.py + elements.py): the plugin that actually
# opens/holds/issues asset channels -- only cln-swap loads it (entrypoint.sh's
# ASSETCHAN_ASSETS), everyone else degrades gracefully without it (confirmed:
# assetswap-plugin's asset_layers() catches assetchan-listchannels' "method not
# found" and just returns no layers unless the caller tries to pay in an issued
# asset directly). elements.py is imported by plain `from elements import ...`, not
# a package import, so it has to land in the same directory as assetchan.py --
# Python puts a script's own directory on sys.path automatically.
COPY --from=builder      /opt/lightningd/contrib/assetchan/assetchan.py /opt/lightningd/contrib/assetchan/elements.py \
                          /opt/lightningd/contrib/assetchan/pset.py \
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

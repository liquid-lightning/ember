# syntax=docker/dockerfile:1
#
# The swap-service CLN image: a single, shared node that performs
# cross-asset payments (pay an asset-B invoice while only holding asset-A
# channels) by acting as the "Carol" in a two-leg submarine swap - see
# CROSS_ASSET_SWAP.md in the fork below for the full design. This is NOT the
# image every ordinary per-user node runs (../../images/cln/Dockerfile,
# built from this same fork's plain `master` branch): asset swaps need
# multi-asset channel support that `master` deliberately doesn't carry (see
# that Dockerfile's own header comment on why), so this image is built from
# a different branch of the same fork, with two extra Rust plugins on top.
#
#   git@github.com:MarkCherepovskyi/lightning.git, branch liquid/asset-swap-service
#
# Verified directly before pinning this commit (not assumed): a full
# clone+submodules+build of lightningd at this commit succeeds, both plugin
# crates (`cln-assetswap`, `cln-pricetiers`) build clean, and - contrary to
# contrib/liquid-poc/Dockerfile's own comment claiming dropping them into
# the default plugins directory is enough - lightningd's "default plugins"
# auto-load is actually a list compiled in from plugins/Makefile's
# RUST_PLUGIN_NAMES (see lightningd/plugin.c's list_of_builtin_plugins),
# which this fork never adds these two to. A plugin binary just sitting in
# that directory is never exec'd on its own. The entrypoint below loads them
# the way CLN actually supports loading a third-party plugin: explicit
# `important-plugin=` config lines (confirmed these start cleanly and in the
# same early startup phase as the builtin ones, which is what the design's
# "restart idempotency" section actually needs - not the directory itself).

ARG LIGHTNING_FORK_COMMIT=e8879d8e799843b3ab22bb5f9801046993aa7808
ARG ELEMENTS_VERSION=23.3.4

# --- elements-cli: this fork's bcli plugin invokes this (not bitcoin-cli)
# once chainparams->is_elements is true for a Liquid network. Same
# pinned-release, checksum-verified approach as ../elementsd/Dockerfile.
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

# --- lightningd + the two swap plugins, built from the pinned fork commit.
# Package list and the lightningd build commands mirror
# ../../images/cln/Dockerfile exactly; the only addition is building and
# installing cln-assetswap/cln-pricetiers alongside it, from the same
# checkout and the same Rust toolchain (confirmed this same toolchain
# already builds this fork's own built-in Rust plugins, e.g. cln-grpc, so
# no separate Rust stage/version is needed for these two either).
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

# cln-assetswap/cln-pricetiers are plain workspace members (plugins/*), not
# wired into the C build's RUST_PLUGIN_NAMES list above (see this
# Dockerfile's header comment) -- build and place them separately.
RUN cargo build --release -p cln-assetswap -p cln-pricetiers
RUN install -m 755 target/release/assetswap-plugin target/release/pricetiers-plugin \
        /tmp/lightning_install/libexec/c-lightning/plugins/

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
# Same vendored entrypoint as ../../images/cln/Dockerfile - see that file's
# comment on why it's copied from the source tree rather than rewritten.
COPY --from=builder      /opt/lightningd/tools/docker-entrypoint.sh /entrypoint.sh
RUN chmod +x /entrypoint.sh

EXPOSE 9735 9736 9835

COPY entrypoint.sh /usr/local/bin/swap-entrypoint.sh
RUN chmod +x /usr/local/bin/swap-entrypoint.sh

ENTRYPOINT ["/usr/local/bin/swap-entrypoint.sh"]

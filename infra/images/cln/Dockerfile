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
# node, infra/k8s/cln-swap/) -- which plugins actually load is runtime config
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
# full clone+submodules+build of lightningd plus both Rust plugins from this exact
# pinned commit).

ARG LIGHTNING_FORK_COMMIT=e63b746303d4a69683d1886d7bd40603b56417ef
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

# A small, separate grpc service (cln.assetswap.v1.AssetSwap) alongside
# cln-grpc's own built-in cln.Node, reaching assetswap-plugin's
# plugin-registered RPCs via ClnRpc::call_raw - see
# patches/cln-grpc/assetswap_server.rs's own header comment for why this
# needs patching cln-grpc at all (no generic/dynamic passthrough exists for
# plugin methods) and why it's an append + 3 tiny insertions rather than a
# line-numbered patch (appends/anchored insertions survive upstream
# reformatting; line numbers don't - see this image's own git history for
# a real case of that going wrong).
#
# Applied AFTER install-program, not before: cln-grpc/src/server.rs (along
# with convert.rs and proto/node.proto) is itself a *generated* file in
# this build system (cln-grpc/Makefile's CLN_GRPC_GENALL, regenerated from
# contrib/msggen's schema.json as part of `make install-program`'s own
# dependency graph) - confirmed directly with `make -n`: patching it
# beforehand gets silently overwritten the moment `make` decides it's out
# of date. Rebuilding just the one binary afterwards and reinstalling it
# over install-program's own copy sidesteps that entirely, and is also
# simply faster (incremental, not a full rebuild).
COPY patches/cln-grpc/assetswap.proto cln-grpc/proto/assetswap.proto
COPY patches/cln-grpc/assetswap_server.rs /tmp/assetswap_server.rs
RUN cat /tmp/assetswap_server.rs >> cln-grpc/src/server.rs && rm /tmp/assetswap_server.rs
RUN python3 - <<'PYEOF'
import pathlib

def patch(path, old, new):
    p = pathlib.Path(path)
    text = p.read_text()
    assert old in text, f"{path}: anchor text not found - upstream changed shape, re-check this patch"
    assert text.count(old) == 1, f"{path}: anchor text is not unique"
    p.write_text(text.replace(old, new, 1))

patch(
    "cln-grpc/src/pb.rs",
    'tonic::include_proto!("cln");',
    'tonic::include_proto!("cln");\n\npub mod assetswap {\n    tonic::include_proto!("cln.assetswap.v1");\n}',
)
patch(
    "cln-grpc/build.rs",
    '.compile_protos(&["proto/node.proto"], &["proto"])',
    '.compile_protos(&["proto/node.proto", "proto/assetswap.proto"], &["proto"])',
)
patch(
    "plugins/grpc-plugin/src/main.rs",
    "use cln_grpc::pb::node_server::NodeServer;",
    "use cln_grpc::pb::node_server::NodeServer;\nuse cln_grpc::pb::assetswap::asset_swap_server::AssetSwapServer;",
)
patch(
    "plugins/grpc-plugin/src/main.rs",
    '''    let server = tonic::transport::Server::builder()
        .tls_config(tls)
        .context("configuring tls")?
        .add_service(NodeServer::new(
            cln_grpc::Server::new(&state.rpc_path, state.events.clone())
                .await
                .context("creating NodeServer instance")?,
        ))
        .serve(bind_addr);''',
    '''    let grpc_server = cln_grpc::Server::new(&state.rpc_path, state.events.clone())
        .await
        .context("creating NodeServer instance")?;
    let server = tonic::transport::Server::builder()
        .tls_config(tls)
        .context("configuring tls")?
        .add_service(NodeServer::new(grpc_server.clone()))
        .add_service(AssetSwapServer::new(grpc_server))
        .serve(bind_addr);''',
)
PYEOF
# Same cargo invocation cln-grpc/Makefile's own rule uses
# ($(CARGO) build ${CARGO_OPTS} --bin cln-grpc, RUST_PROFILE=debug's
# CARGO_OPTS), just run directly instead of through `make` - incremental,
# reuses every already-compiled dependency from install-program above.
RUN cargo build --quiet --bin cln-grpc && \
    install -m 755 target/debug/cln-grpc /tmp/lightning_install/libexec/c-lightning/plugins/cln-grpc

# cln-assetswap/cln-pricetiers (plugins/assetswap-plugin, plugins/pricetiers-plugin):
# plain workspace members on this branch, not wired into the C build above --
# build and place them separately. Loaded unconditionally on every node,
# payer and provider alike (entrypoint.sh) - neither needs any asset-aware
# core RPC field (confirmed: channel_asset() reads listpeerchannels' raw
# JSON via call_raw, not a typed struct field), so this is safe even on a
# node that never holds an asset channel itself.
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

EXPOSE 19735 19736 9835

COPY entrypoint.sh /usr/local/bin/ember-entrypoint.sh
RUN chmod +x /usr/local/bin/ember-entrypoint.sh

ENTRYPOINT ["/usr/local/bin/ember-entrypoint.sh"]

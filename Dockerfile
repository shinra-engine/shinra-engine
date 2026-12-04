# Stages:
#   test     runs scripts/ci.sh:  docker buildx build --target test .
#   export   the release package, taken out with
#            docker buildx build --target export --output type=local,dest=./out .
#   dev      the default: the image docker-compose builds and runs from.
#
# `dev` keeps the toolchain in it so the engine is built *and* run from the same
# container: edit a crate, hit the command again, and only what changed
# recompiles.
#
# Pinned to the toolchain this is developed against. Do not lower it to a
# guessed MSRV: the graphics stack pulls transitive crates that raise their
# own floor between patch releases (ordered-float wanted 1.90 the first time
# this image was built against 1.88), and finding that out is a container
# rebuild each time.
FROM rust:1.93-bookworm AS base

# Game modules are wasm: se-cli builds the engine's `se` crate and every bundle
# for wasm32-unknown-unknown, so ide, shot and build-examples all need it.
RUN rustup target add wasm32-unknown-unknown

# mesa-vulkan-drivers + libvulkan1 give lavapipe: software Vulkan, so wgpu
# renders with no GPU and no /dev/dri. This is a supported configuration for
# this engine, not a fallback — it never opens a window.
# pkg-config/cmake cover native deps pulled in by the graphics stack.
RUN apt-get update && apt-get install -y --no-install-recommends \
      cmake \
      pkg-config \
      mesa-vulkan-drivers \
      libvulkan1 \
    && rm -rf /var/lib/apt/lists/*

FROM base AS test
# Tests that load a real game read it from the examples, a sibling checkout.
RUN git clone --depth 1 https://github.com/shinra-engine/shinra-examples.git /app/shinra-examples
WORKDIR /app/shinra-engine
COPY . .
RUN SHINRA_ENGINE=/app/shinra-engine bash scripts/ci.sh

FROM base AS builder
ARG VERSION=dev
WORKDIR /app
COPY . .
RUN sh scripts/release.sh "${VERSION}"

FROM scratch AS export
COPY --from=builder /app/dist/shinra-linux-x86_64.tar.gz /

# Last, so a plain `docker build` and docker-compose get this one.
FROM base AS dev
# Both are bind-mounted at run time; cargo builds into /engine/target on the
# mount, so the build cache survives `docker compose down` and an engine edit
# recompiles one crate rather than the world.
ENV CARGO_HOME=/cargo \
    SHINRA_ENGINE=/engine \
    CARGO_TERM_COLOR=always
WORKDIR /engine

# The IDE is a terminal program: it needs a tty, which compose grants.
CMD ["cargo", "run", "-q", "-p", "se-cli", "--", "run", "/examples"]

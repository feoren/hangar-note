# The machine of the Linux and macOS part of tools/check_all.py. It holds tools only: the project
# comes in as a stream at each run, and everything built stays in the volume at /cache.
FROM node:24-bookworm-slim AS node

FROM rust:1-bookworm
# The packages of the step "Linux dependencies" in .github/workflows/ci.yml; tests keep them equal.
RUN apt-get update && apt-get install -y libwebkit2gtk-4.1-dev build-essential curl wget file \
      libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev \
      cmake clang libclang-dev libasound2-dev git tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add rustfmt clippy \
    && rustup target add aarch64-apple-darwin
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/corepack/dist/corepack.js /usr/local/bin/corepack && corepack enable
# Not root: tests of read-only files and folders would pass for the wrong reason.
RUN useradd -m checker && mkdir /work /cache && chown checker /work /cache
USER checker
WORKDIR /work
ENV CARGO_HOME=/cache/cargo COREPACK_HOME=/cache/corepack COREPACK_ENABLE_DOWNLOAD_PROMPT=0 \
    CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CI=true

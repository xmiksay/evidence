# syntax=docker/dockerfile:1

# --- web UI -------------------------------------------------------------------
FROM node:22-alpine AS web
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

# --- binary (embeds web/dist) -------------------------------------------------
FROM rust:1-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends libssl-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
# dependencies first so they are cached independently of the sources
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked && rm -rf src
COPY src ./src
COPY --from=web /web/dist ./web/dist
# release version reported by `evidence --version`, the logs and MCP
ARG VERSION=dev
ENV EVIDENCE_VERSION=${VERSION}
RUN touch src/main.rs && cargo build --release --locked

# --- runtime ------------------------------------------------------------------
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3 fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 evidence
COPY --from=build /src/target/release/evidence /usr/local/bin/evidence
# last, so the per-build values do not invalidate the cached layers above
ARG VERSION=dev
ARG REVISION=unknown
ARG CREATED=unknown
LABEL org.opencontainers.image.title="evidence" \
      org.opencontainers.image.description="Evidence výroby – číselné řady, zařízení, štítky" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.created="${CREATED}"
USER 10001
ENV EVIDENCE_BIND=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["evidence"]
CMD ["serve"]

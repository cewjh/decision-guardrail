# syntax=docker/dockerfile:1.7

FROM lukemathwalker/cargo-chef:latest-rust-1-bookworm AS chef
WORKDIR /app

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY config ./config
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --locked --package guardrail-server --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY config ./config
RUN cargo build --release --locked --package guardrail-server \
    && strip /app/target/release/guardrail-server

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --home-dir /app guardrail

WORKDIR /app
COPY --from=builder /app/target/release/guardrail-server /usr/local/bin/guardrail-server
COPY --chown=guardrail:guardrail config/policies.toml /app/config/policies.toml

ENV HOST=0.0.0.0
ENV PORT=8080
ENV POLICY_PATH=/app/config/policies.toml
ENV PROVIDER=mock

EXPOSE 8080
USER guardrail
ENTRYPOINT ["/usr/local/bin/guardrail-server"]

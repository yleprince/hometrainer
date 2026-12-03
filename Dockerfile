# syntax=docker/dockerfile:1

# ---- 1. Rust build -----------------------------------------------------------
# Same Debian release as the runtime image, so the binary's glibc matches.
FROM rust:1-slim-trixie AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY templates templates
COPY migrations migrations
COPY build.rs ./
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked \
    && cp target/release/hometrainer /hometrainer

# ---- 2. Stylesheet (Tailwind standalone CLI + daisyUI, no Node) ---------------
FROM debian:trixie-slim AS css
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY scripts/fetch-tools.sh scripts/
RUN ./scripts/fetch-tools.sh
COPY styles/app.css styles/
COPY templates templates
COPY migrations migrations
COPY build.rs ./
COPY static static
RUN .tools/tailwindcss --input styles/app.css --output static/css/app.css --minify

# ---- 3. Runtime ----------------------------------------------------------------
FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /hometrainer /usr/local/bin/hometrainer
COPY --from=css /src/static static
ENV BIND=0.0.0.0:8080 \
    DATABASE_URL=sqlite:///data/hometrainer.db
# Non-root; docker-compose.yml can override the uid/gid to match the ./data owner.
USER 1000:1000
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/healthz || exit 1
CMD ["hometrainer"]

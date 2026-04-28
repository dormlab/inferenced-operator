# Multi-stage build for inferenced-operator.
#
#   docker buildx build --platform linux/amd64,linux/arm64 \
#     -t ghcr.io/dormlab/inferenced-operator:latest \
#     --push .

FROM rust:1.85-slim AS builder
WORKDIR /src
RUN apt-get update && \
    apt-get install -y --no-install-recommends pkg-config libssl-dev ca-certificates && \
    rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
RUN cargo build --release && \
    strip target/release/inferenced-operator

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=builder /src/target/release/inferenced-operator /usr/local/bin/inferenced-operator
USER nonroot:nonroot
ENTRYPOINT ["/usr/local/bin/inferenced-operator"]

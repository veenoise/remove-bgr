# syntax=docker/dockerfile:1

FROM rust:1-trixie AS builder
WORKDIR /build

# Cache dependencies first
COPY Cargo.toml Cargo.lock* build.rs ./
RUN mkdir -p src && echo "fn main() {}" > src/main.rs && cargo build --release && rm -rf src

# Build the actual binary
COPY src ./src
RUN touch src/main.rs && cargo build --release

# Collect any downloaded ONNX Runtime shared libraries produced by `ort`
RUN mkdir -p /out/models && \
    cp target/release/removebgr-api /out/removebgr-api && \
    find target/release -maxdepth 3 -name "libonnxruntime*.so*" -exec cp -P {} /out/ \; || true

# Bake the Apache-2.0 IS-Net model into the image so the container works out of the box
RUN curl -fsSL --retry 3 --retry-delay 2 \
    -o /out/models/isnet-general-use.onnx \
    "https://github.com/danielgatis/rembg/releases/download/v0.0.0/isnet-general-use.onnx"

FROM debian:trixie-slim AS runtime

RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates libstdc++6 && \
    rm -rf /var/lib/apt/lists/* && \
    groupadd --gid 10001 app && \
    useradd --uid 10001 --gid 10001 --shell /usr/sbin/nologin --no-create-home app

COPY --from=builder /out/ /usr/local/lib/removebgr/
RUN mv /usr/local/lib/removebgr/removebgr-api /usr/local/bin/removebgr-api && \
    mv /usr/local/lib/removebgr/models /models && \
    chmod 0755 /usr/local/bin/removebgr-api && \
    chmod 0444 /models/isnet-general-use.onnx && \
    ldconfig /usr/local/lib/removebgr || true

ENV LD_LIBRARY_PATH=/usr/local/lib/removebgr \
    HOST=0.0.0.0 \
    PORT=8080 \
    MODEL_PATH=/models/isnet-general-use.onnx

USER 10001:10001
EXPOSE 8080

ENTRYPOINT ["/usr/local/bin/removebgr-api"]

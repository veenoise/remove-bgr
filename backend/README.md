# removebgr-api

High-performance, security-hardened, open-source background-removal API written in Rust using **Axum** and **ONNX Runtime (`ort`)** with the **IS-Net (`isnet-general-use`, Apache-2.0)** segmentation model.

## Architecture

```text
Client
  │  (HTTPS, multipart/form-data or raw image body)
  ▼
Reverse Proxy (Cloudflare / Caddy / Nginx)
  │
  ▼
removebgr-api (Stateless Rust binary, zero disk I/O)
  ├── HTTP & Abuse Layer (axum + tower-http + tower_governor)
  │     • Hard body limit, per-IP rate limiting, timeout, security headers
  ├── Strict Image Validation Layer
  │     • Magic-byte sniffing (PNG, JPEG, WebP only)
  │     • Header-only dimension check + memory allocation caps
  ├── Concurrency & Demo Gate (tokio::sync::Semaphore)
  │     • Production: configurable MAX_CONCURRENT_JOBS
  │     • Demo (--demo / DEMO_MODE=true): locked to 1 image at a time + bounded queue
  └── Inference & Image Pipeline (spawn_blocking)
        • SIMD resize (fast_image_resize) -> ONNX Runtime (ort) -> fresh PNG/WebP encode
```

## Quick Start

### 1. Download the IS-Net Model (Apache-2.0)

```bash
./scripts/download-model.sh
```

### 2. Run Locally

```bash
# Production mode (default 2 concurrent jobs)
cargo run --release

# Public demo mode (1 image at a time, stricter upload/dimension/rate limits)
cargo run --release -- --demo
```

### 3. Run with Docker

```bash
# Production
docker compose up --build

# Public demo mode (1 image at a time)
docker compose --profile demo up --build api-demo
```

## API Endpoints

- `GET /healthz` — Liveness probe (`200 {"status":"ok"}`)
- `GET /readyz` — Readiness probe (`200 {"status":"ready"}`)
- `GET /v1/info` — Current mode (`demo` or `production`), limits, and live queue stats
- `POST /v1/remove-bg?format=png|webp` — Accepts a single image (raw body or `multipart/form-data` field `image` / `file`) and returns a transparent PNG or WebP.

### Example Requests

```bash
# Multipart upload
curl -X POST http://localhost:8080/v1/remove-bg \
  -F "image=@photo.jpg" \
  --output removed-bg.png

# Raw image body with WebP output
curl -X POST "http://localhost:8080/v1/remove-bg?format=webp" \
  -H "Content-Type: image/jpeg" \
  --data-binary @photo.jpg \
  --output removed-bg.webp
```

## Demo Mode (`--demo` / `DEMO_MODE=true`)

| Setting | Production Default | Demo Mode (`--demo`) |
| --- | --- | --- |
| `max_concurrent_jobs` | `2` (configurable) | **`1` (locked)** |
| `queue_wait_secs` | `10` | `10` (`503` + `Retry-After` on timeout) |
| `max_queue_depth` | `32` | `8` |
| `max_upload_bytes` | `10 MiB` | `4 MiB` |
| `max_dimension` | `4096 px` | `2048 px` |
| `max_pixels` | `16,000,000` | `4,000,000` |
| Rate limit | `2 req/s` (burst `10`) | `1 req / 5s` (burst `2`) |

When running behind a reverse proxy in production or demo mode, pass `--trust-proxy` (or `TRUST_PROXY=true`) so per-IP rate limiting reads `X-Forwarded-For` / `Forwarded`.

## License

Apache-2.0 — see [LICENSE](LICENSE).

# Remove BGR

Open-source background removal app with a Rust API and a Next.js web interface.

## Repository layout

- `backend/` contains the Rust Axum and ONNX Runtime API (`isnet-general-use.onnx`, Apache-2.0).
- `frontend/` contains the Next.js TypeScript web app (`pnpm`).

## Quick start with Docker

The prebuilt images on Quay.io include the IS-Net model, so no local build or model download is required.

```bash
# Production mode (multiple photos at once)
docker compose up

# Public demo mode (one photo at a time)
docker compose --profile demo up
```

Open `http://localhost:3000` in your browser.

To build from source instead of pulling `quay.io/veenoise/remove-bgr-api` and `quay.io/veenoise/remove-bgr`, swap `image:` for `build:` in [docker-compose.yml](docker-compose.yml).

## Run locally for development

### 1. Backend

```bash
cd backend
./scripts/download-model.sh
cargo run --release -- --demo
```

The API listens on `http://127.0.0.1:8080`.

### 2. Frontend

```bash
cd frontend
pnpm install
pnpm dev
```

Open `http://localhost:3000`. By default the Next.js proxy routes `/api/info` and `/api/remove-bg` to `http://127.0.0.1:8080`.

Frontend environment variables:
- `BACKEND_URL` points to the Rust API (default `http://127.0.0.1:8080`).
- `DEMO_MODE=true` locks the UI to one photo at a time. When `DEMO_MODE` is `false` (or unset, and the backend is not in `--demo` mode), users can upload and process multiple photos at once.

## Demo mode limits

| Setting | Production default | Demo mode (`--demo`) |
| --- | --- | --- |
| Concurrent jobs | `2` (configurable) | `1` (locked) |
| Queue wait | `10` seconds | `10` seconds |
| Max upload size | `20 MB` | `10 MB` |
| Max side length (decode cap) | `8192 px` | `8192 px` |
| Max total pixels (decode cap) | `48,000,000` | `48,000,000` |
| Auto-downscale output | Original size | `1600 px` longest side |
| Rate limit | `2 req/s` (burst `10`) | `1 req / 2s` (burst `6`, or disabled via `--disable-rate-limit`) |

When hosting behind Cloudflare Tunnel with Cloudflare rate limiting rules at the edge, pass `--disable-rate-limit` (or `DISABLE_RATE_LIMIT=true`) on the backend so visitors are not double-throttled. The `demo` profile in `docker-compose.yml` sets this automatically.

## CI and container releases

GitHub Actions workflows live in `.github/workflows/`:

- `backend-ci.yml` runs `cargo fmt --check`, `cargo clippy`, and `cargo test` when `backend/` changes.
- `frontend-ci.yml` runs `pnpm run lint` and `pnpm run build` when `frontend/` changes.
- `release-images.yml` builds `linux/amd64` images on pushes to `main` and `v*.*.*` tags, pushing to `quay.io/veenoise/remove-bgr-api` and `quay.io/veenoise/remove-bgr`.

Add `QUAY_USERNAME` and `QUAY_PASSWORD` (a Quay.io robot account name and token with write access to both repositories) under repository Settings, Secrets and variables, Actions.

## License

Apache-2.0. See [LICENSE](LICENSE).

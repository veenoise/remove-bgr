# Remove BGR

Open-source background removal app with a Rust API and a Next.js web interface.

## Repository layout

- `backend/` contains the Rust Axum and ONNX Runtime API (`isnet-general-use.onnx`, Apache-2.0).
- `frontend/` contains the Next.js TypeScript web app (`pnpm`).

## Quick start with Docker

1. Download the IS-Net model:

```bash
./backend/scripts/download-model.sh ./backend/models
```

2. Start the full app:

```bash
# Production mode
docker compose up --build

# Public demo mode (one photo at a time)
docker compose --profile demo up --build
```

Open `http://localhost:3000` in your browser.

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
| Max upload size | `10 MB` | `4 MB` |
| Max side length | `4096 px` | `2048 px` |
| Max total pixels | `16,000,000` | `4,000,000` |
| Rate limit | `2 req/s` (burst `10`) | `1 req / 2s` (burst `6`, or disabled via `--disable-rate-limit`) |

When hosting behind Cloudflare Tunnel with Cloudflare rate limiting rules at the edge, pass `--disable-rate-limit` (or `DISABLE_RATE_LIMIT=true`) on the backend so visitors are not double-throttled. The `demo` profile in `docker-compose.yml` sets this automatically.

## License

Apache-2.0. See [LICENSE](LICENSE).

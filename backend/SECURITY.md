# Security Policy

## Threat Model & Built-in Defenses

`removebgr-api` is designed to process untrusted image uploads from the public internet:

1. **Zero Disk I/O**: Uploaded bytes and decoded pixels are processed strictly in bounded memory buffers—no temporary files, no path traversal, no disk exhaustion.
2. **Strict Format Allowlist**: Only PNG, JPEG, and WebP are accepted, verified via magic-byte inspection (`infer`). `Content-Type` headers and filenames are ignored. SVG, GIF, TIFF, HTML, and arbitrary binaries are rejected with `415 Unsupported Media Type`.
3. **Decompression Bomb Protection**: Image dimensions are read from the header before pixel allocation, enforcing `max_dimension`, `max_pixels`, and `image::Limits::max_alloc`.
4. **Metadata & Polyglot Stripping**: Output images are freshly encoded from raw RGBA pixels, stripping EXIF/GPS/XMP/ICC metadata and neutralizing trailing polyglot payloads.
5. **DoS & Resource Bounds**:
   - Hard request body limit (`DefaultBodyLimit`)
   - Per-IP token-bucket rate limiting (`tower_governor`)
   - Global request timeout (`TimeoutLayer`)
   - Bounded concurrency & queue depth (`ConcurrencyGate`)
   - `--demo` mode locks inference to **1 image at a time** with tighter limits.
6. **Container Hardening**: Docker runs as non-root UID `10001` with `read_only: true`, `cap_drop: [ALL]`, and `no-new-privileges:true`.

## Reporting a Vulnerability

Please do not open public issues for security vulnerabilities. Report them privately to the repository maintainers with reproduction steps and impact details.

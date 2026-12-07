# Security policy

## Threat model and built-in defenses

`remove-bgr` processes untrusted image uploads from the public internet.

1. No disk writes for uploads. The Rust backend holds uploaded bytes and decoded pixels in bounded memory buffers and deletes them when the request finishes.
2. Strict file signature checks. The backend checks magic bytes with `infer` and accepts only PNG, JPEG, and WebP. It ignores `Content-Type` headers and filenames. SVG, GIF, TIFF, HTML, and other binaries receive `415 Unsupported Media Type`.
3. Decompression bomb protection. The backend reads image dimensions from the header before allocating pixel memory, enforcing `max_dimension`, `max_pixels`, and `image::Limits::max_alloc`.
4. Metadata and trailing payload removal. Output images are encoded fresh from raw RGBA pixels, which strips EXIF, GPS, XMP, ICC, and any trailing bytes.
5. Resource and abuse limits.
   - Request body size limit (`DefaultBodyLimit`)
   - Per-IP token-bucket rate limiting (`tower_governor`)
   - Global request timeout (`TimeoutLayer`)
   - Bounded concurrency and queue depth (`ConcurrencyGate`)
   - Demo mode (`--demo`) locks inference to one image at a time with tighter limits.
6. Next.js server proxy. Browser uploads go to Next.js `/api/remove-bg` on the same origin, so the backend URL stays internal and no CORS wildcard is needed.
7. Container hardening. Both Docker images run as non-root UID `10001`. The backend containers run with `read_only: true`, `cap_drop: [ALL]`, and `no-new-privileges:true`.

## Reporting a vulnerability

Do not open a public issue for security vulnerabilities. Report them privately to the repository maintainers with reproduction steps and impact details.

use clap::Parser;
use serde::Serialize;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Parser)]
#[command(
    name = "removebgr-api",
    version,
    about = "High-performance, security-hardened background removal API"
)]
pub struct Config {
    /// Host address to bind to
    #[arg(long, env = "HOST", default_value = "0.0.0.0")]
    pub host: String,

    /// Port to listen on
    #[arg(long, env = "PORT", default_value_t = 8080)]
    pub port: u16,

    /// Path to the ONNX model file (IS-Net)
    #[arg(
        long,
        env = "MODEL_PATH",
        default_value = "models/isnet-general-use.onnx"
    )]
    pub model_path: PathBuf,

    /// Enable public demo mode (forces 1 image at a time + stricter security limits)
    #[arg(long, env = "DEMO_MODE", default_value_t = false)]
    pub demo: bool,

    /// Maximum concurrent inference jobs in production mode (ignored in --demo mode, forced to 1)
    #[arg(long, env = "MAX_CONCURRENT_JOBS", default_value_t = 2)]
    pub max_concurrent_jobs: usize,

    /// Maximum seconds a request waits in queue for an inference slot before returning 503
    #[arg(long, env = "QUEUE_WAIT_SECS", default_value_t = 10)]
    pub queue_wait_secs: u64,

    /// Maximum number of requests allowed to wait in queue (default: 8 in demo, 32 in prod)
    #[arg(long, env = "MAX_QUEUE_DEPTH")]
    pub max_queue_depth: Option<usize>,

    /// Maximum upload body size in bytes (default: 10 MiB in demo, 20 MiB in prod)
    #[arg(long, env = "MAX_UPLOAD_BYTES")]
    pub max_upload_bytes: Option<usize>,

    /// Hard decode limit for image width or height in pixels (default: 8192)
    #[arg(long, env = "MAX_DIMENSION")]
    pub max_dimension: Option<u32>,

    /// Hard decode limit for total pixels (width * height) (default: 48M)
    #[arg(long, env = "MAX_PIXELS")]
    pub max_pixels: Option<u64>,

    /// Automatically downscale output so longest side is at most this many pixels (default: 1600 in demo, unlimited in prod)
    #[arg(long, env = "MAX_OUTPUT_DIMENSION")]
    pub max_output_dimension: Option<u32>,

    /// ONNX Runtime intra-op threads per session
    #[arg(long, env = "ORT_INTRA_THREADS", default_value_t = 4)]
    pub ort_intra_threads: usize,

    /// ONNX Runtime inter-op threads per session
    #[arg(long, env = "ORT_INTER_THREADS", default_value_t = 1)]
    pub ort_inter_threads: usize,

    /// Global HTTP request timeout in seconds
    #[arg(long, env = "REQUEST_TIMEOUT_SECS", default_value_t = 30)]
    pub request_timeout_secs: u64,

    /// Trust X-Forwarded-For / Forwarded headers for per-IP rate limiting (use only behind a trusted proxy)
    #[arg(long, env = "TRUST_PROXY", default_value_t = false)]
    pub trust_proxy: bool,

    /// Comma-separated list of allowed CORS origins (disabled if empty)
    #[arg(long, env = "CORS_ORIGINS", value_delimiter = ',')]
    pub cors_origins: Vec<String>,

    /// Rate limit replenishment period in milliseconds per token (default: 2000ms in demo, 500ms in prod)
    #[arg(long, env = "RATE_LIMIT_PERIOD_MS")]
    pub rate_limit_period_ms: Option<u64>,

    /// Rate limit burst size per IP (default: 6 in demo, 10 in prod)
    #[arg(long, env = "RATE_LIMIT_BURST")]
    pub rate_limit_burst: Option<u32>,

    /// Disable built-in IP rate limiting (use only behind Cloudflare Tunnel or another trusted edge WAF)
    #[arg(long, env = "DISABLE_RATE_LIMIT", default_value_t = false)]
    pub disable_rate_limit: bool,

    /// Emit structured JSON logs
    #[arg(long, env = "LOG_JSON", default_value_t = false)]
    pub log_json: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct EffectiveConfig {
    pub host: String,
    pub port: u16,
    pub model_path: PathBuf,
    pub demo: bool,
    pub max_concurrent_jobs: usize,
    pub queue_wait_secs: u64,
    pub max_queue_depth: usize,
    pub max_upload_bytes: usize,
    pub max_dimension: u32,
    pub max_pixels: u64,
    pub max_output_dimension: Option<u32>,
    pub max_decode_alloc_bytes: u64,
    pub ort_intra_threads: usize,
    pub ort_inter_threads: usize,
    pub request_timeout_secs: u64,
    pub trust_proxy: bool,
    pub cors_origins: Vec<String>,
    pub rate_limit_period_ms: u64,
    pub rate_limit_burst: u32,
    pub disable_rate_limit: bool,
    pub log_json: bool,
}

impl Config {
    pub fn effective(&self) -> EffectiveConfig {
        let (
            max_concurrent_jobs,
            default_queue_depth,
            default_upload_bytes,
            default_dimension,
            default_pixels,
            default_rate_period_ms,
            default_rate_burst,
            default_output_dim,
        ) = if self.demo {
            // Public demo mode locks concurrency to 1 and auto-downscales output to 1600px.
            (
                1,
                8,
                10 * 1024 * 1024,
                8192,
                48_000_000,
                2_000,
                6,
                Some(1600),
            )
        } else {
            (
                self.max_concurrent_jobs.max(1),
                32,
                20 * 1024 * 1024,
                8192,
                48_000_000,
                500,
                10,
                None,
            )
        };

        let max_pixels = self.max_pixels.unwrap_or(default_pixels).max(1);
        // Cap decode allocation to ~4 bytes/pixel + 32 MiB headroom to block decompression bombs.
        let max_decode_alloc_bytes = max_pixels
            .saturating_mul(4)
            .saturating_add(32 * 1024 * 1024);

        EffectiveConfig {
            host: self.host.clone(),
            port: self.port,
            model_path: self.model_path.clone(),
            demo: self.demo,
            max_concurrent_jobs,
            queue_wait_secs: self.queue_wait_secs.max(1),
            max_queue_depth: self.max_queue_depth.unwrap_or(default_queue_depth).max(1),
            max_upload_bytes: self
                .max_upload_bytes
                .unwrap_or(default_upload_bytes)
                .max(1024),
            max_dimension: self.max_dimension.unwrap_or(default_dimension).max(64),
            max_pixels,
            max_output_dimension: self.max_output_dimension.or(default_output_dim),
            max_decode_alloc_bytes,
            ort_intra_threads: self.ort_intra_threads.max(1),
            ort_inter_threads: self.ort_inter_threads.max(1),
            request_timeout_secs: self.request_timeout_secs.max(1),
            trust_proxy: self.trust_proxy,
            cors_origins: self
                .cors_origins
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            rate_limit_period_ms: self
                .rate_limit_period_ms
                .unwrap_or(default_rate_period_ms)
                .max(10),
            rate_limit_burst: self.rate_limit_burst.unwrap_or(default_rate_burst).max(1),
            disable_rate_limit: self.disable_rate_limit,
            log_json: self.log_json,
        }
    }
}

impl EffectiveConfig {
    pub fn queue_wait(&self) -> Duration {
        Duration::from_secs(self.queue_wait_secs)
    }

    pub fn request_timeout(&self) -> Duration {
        Duration::from_secs(self.request_timeout_secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_mode_forces_single_concurrency_and_tighter_defaults() {
        let cfg = Config::parse_from(["removebgr-api", "--demo", "--max-concurrent-jobs", "16"]);
        let eff = cfg.effective();

        assert!(eff.demo);
        assert_eq!(eff.max_concurrent_jobs, 1);
        assert_eq!(eff.max_upload_bytes, 10 * 1024 * 1024);
        assert_eq!(eff.max_dimension, 8192);
        assert_eq!(eff.max_pixels, 48_000_000);
        assert_eq!(eff.max_output_dimension, Some(1600));
        assert_eq!(eff.max_queue_depth, 8);
    }

    #[test]
    fn prod_mode_respects_concurrency_and_defaults() {
        let cfg = Config::parse_from(["removebgr-api", "--max-concurrent-jobs", "4"]);
        let eff = cfg.effective();

        assert!(!eff.demo);
        assert_eq!(eff.max_concurrent_jobs, 4);
        assert_eq!(eff.max_upload_bytes, 20 * 1024 * 1024);
        assert_eq!(eff.max_dimension, 8192);
        assert_eq!(eff.max_pixels, 48_000_000);
        assert_eq!(eff.max_output_dimension, None);
        assert!(!eff.disable_rate_limit);
    }

    #[test]
    fn disable_rate_limit_flag_is_respected() {
        let cfg = Config::parse_from(["removebgr-api", "--demo", "--disable-rate-limit"]);
        let eff = cfg.effective();
        assert!(eff.demo);
        assert!(eff.disable_rate_limit);
        assert_eq!(eff.max_concurrent_jobs, 1);
    }
}

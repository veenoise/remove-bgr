use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use clap::Parser;
use http_body_util::BodyExt;
use image::{DynamicImage, ImageBuffer, ImageFormat, Rgb};
use removebgr_api::config::Config;
use removebgr_api::error::ApiError;
use removebgr_api::http::{build_router, AppState};
use removebgr_api::inference::BackgroundRemover;
use removebgr_api::limiter::ConcurrencyGate;
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

struct MockRemover {
    delay: Duration,
    active: AtomicUsize,
    peak_active: AtomicUsize,
}

impl MockRemover {
    fn new(delay: Duration) -> Self {
        Self {
            delay,
            active: AtomicUsize::new(0),
            peak_active: AtomicUsize::new(0),
        }
    }
}

impl BackgroundRemover for MockRemover {
    fn predict_mask(&self, _input_nchw: Vec<f32>, size: u32) -> Result<Vec<f32>, ApiError> {
        let cur = self.active.fetch_add(1, Ordering::AcqRel) + 1;
        self.peak_active.fetch_max(cur, Ordering::AcqRel);
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        self.active.fetch_sub(1, Ordering::AcqRel);

        let len = (size as usize) * (size as usize);
        let mut mask = vec![0.0_f32; len];
        for (i, v) in mask.iter_mut().enumerate() {
            if i % 2 == 0 {
                *v = 1.0;
            }
        }
        Ok(mask)
    }
}

fn make_png(width: u32, height: u32) -> Vec<u8> {
    let img: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_fn(width, height, |x, y| {
        Rgb([(x % 255) as u8, (y % 255) as u8, 200])
    });
    let mut buf = Vec::new();
    DynamicImage::ImageRgb8(img)
        .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .unwrap();
    buf
}

fn make_demo_app(
    delay: Duration,
    queue_wait_secs: u64,
    max_queue_depth: usize,
) -> (axum::Router, Arc<MockRemover>) {
    let cfg = Config::parse_from([
        "removebgr-api",
        "--demo",
        "--queue-wait-secs",
        &queue_wait_secs.to_string(),
        "--max-queue-depth",
        &max_queue_depth.to_string(),
    ])
    .effective();

    let remover = Arc::new(MockRemover::new(delay));
    let gate = Arc::new(ConcurrencyGate::new(
        cfg.max_concurrent_jobs,
        cfg.max_queue_depth,
        cfg.queue_wait(),
    ));
    let mut state = AppState::new(remover.clone(), gate, cfg);
    state.model_size = 32;

    (build_router(state, false), remover)
}

#[tokio::test]
async fn health_and_info_endpoints_expose_demo_limits_and_security_headers() {
    let (app, _) = make_demo_app(Duration::ZERO, 5, 4);

    let health = app
        .clone()
        .oneshot(Request::get("/healthz").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(
        health
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .unwrap(),
        "nosniff"
    );
    assert_eq!(
        health.headers().get(header::X_FRAME_OPTIONS).unwrap(),
        "DENY"
    );

    let info = app
        .oneshot(Request::get("/v1/info").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(info.status(), StatusCode::OK);
    let body = info.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["mode"], "demo");
    assert_eq!(json["max_concurrent_jobs"], 1);
}

#[tokio::test]
async fn demo_mode_processes_single_image_and_serializes_concurrent_requests() {
    let (app, remover) = make_demo_app(Duration::from_millis(60), 5, 4);
    let png = make_png(24, 24);

    let req1 = Request::post("/v1/remove-bg")
        .header(header::CONTENT_TYPE, "image/png")
        .body(Body::from(png.clone()))
        .unwrap();
    let req2 = Request::post("/v1/remove-bg?format=webp")
        .header(header::CONTENT_TYPE, "image/png")
        .body(Body::from(png))
        .unwrap();

    let (res1, res2) = tokio::join!(app.clone().oneshot(req1), app.oneshot(req2));
    let res1 = res1.unwrap();
    let res2 = res2.unwrap();

    assert_eq!(res1.status(), StatusCode::OK);
    assert_eq!(
        res1.headers().get(header::CONTENT_TYPE).unwrap(),
        "image/png"
    );
    assert_eq!(res2.status(), StatusCode::OK);
    assert_eq!(
        res2.headers().get(header::CONTENT_TYPE).unwrap(),
        "image/webp"
    );

    // Demo mode must never exceed 1 concurrent inference job.
    assert_eq!(remover.peak_active.load(Ordering::Acquire), 1);
}

#[tokio::test]
async fn rejects_svg_spoofed_as_png() {
    let (app, _) = make_demo_app(Duration::ZERO, 5, 4);
    let req = Request::post("/v1/remove-bg")
        .header(header::CONTENT_TYPE, "image/png")
        .body(Body::from("<svg><script>alert(1)</script></svg>"))
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn rejects_multipart_with_multiple_images_in_demo_mode() {
    let (app, _) = make_demo_app(Duration::ZERO, 5, 4);
    let png = make_png(16, 16);
    let boundary = "----RemoveBgBoundary123";

    let mut body = Vec::new();
    for name in ["image", "image"] {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{name}\"; filename=\"test.png\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(&png);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let req = Request::post("/v1/remove-bg")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn accepts_image_and_guide_mask_in_demo_mode() {
    let (app, _) = make_demo_app(Duration::ZERO, 5, 4);
    let png = make_png(16, 16);
    let guide = make_png(16, 16);
    let boundary = "----RemoveBgGuideBoundary";

    let mut body = Vec::new();
    for (name, bytes) in [("image", &png), ("guide_mask", &guide)] {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{name}\"; filename=\"{name}.png\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    let req = Request::post("/v1/remove-bg")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers().get(header::CONTENT_TYPE).unwrap(),
        "image/png"
    );
}

#[tokio::test]
async fn demo_mode_auto_downscales_large_photos_like_remove_bg() {
    let cfg =
        Config::parse_from(["removebgr-api", "--demo", "--max-output-dimension", "64"]).effective();

    let remover = Arc::new(MockRemover::new(Duration::ZERO));
    let gate = Arc::new(ConcurrencyGate::new(
        cfg.max_concurrent_jobs,
        cfg.max_queue_depth,
        cfg.queue_wait(),
    ));
    let mut state = AppState::new(remover, gate, cfg);
    state.model_size = 32;
    let app = build_router(state, false);

    let large_png = make_png(200, 100);
    let req = Request::post("/v1/remove-bg")
        .header(header::CONTENT_TYPE, "image/png")
        .body(Body::from(large_png))
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let out_bytes = res.into_body().collect().await.unwrap().to_bytes();
    let out_img = image::load_from_memory(&out_bytes).unwrap();
    assert_eq!(out_img.width(), 64);
    assert_eq!(out_img.height(), 32);
}

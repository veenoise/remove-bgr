use crate::config::EffectiveConfig;
use crate::error::ApiError;
use crate::image_ops::{
    apply_mask_with_guide_and_encode, downscale_to_max_dimension, preprocess_isnet,
    validate_and_decode, ImageLimits, OutputFormat,
};
use crate::inference::{BackgroundRemover, ISNET_INPUT_SIZE};
use crate::limiter::ConcurrencyGate;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tower_governor::governor::GovernorConfigBuilder;
use tower_governor::key_extractor::{PeerIpKeyExtractor, SmartIpKeyExtractor};
use tower_governor::GovernorLayer;
use tower_http::cors::CorsLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

#[derive(Clone)]
pub struct AppState {
    pub remover: Arc<dyn BackgroundRemover>,
    pub gate: Arc<ConcurrencyGate>,
    pub config: EffectiveConfig,
    pub model_size: u32,
}

impl AppState {
    pub fn new(
        remover: Arc<dyn BackgroundRemover>,
        gate: Arc<ConcurrencyGate>,
        config: EffectiveConfig,
    ) -> Self {
        Self {
            remover,
            gate,
            config,
            model_size: ISNET_INPUT_SIZE,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct RemoveBgQuery {
    pub format: Option<String>,
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
}

#[derive(Debug, Serialize)]
struct InfoResponse {
    mode: &'static str,
    max_concurrent_jobs: usize,
    max_upload_bytes: usize,
    max_dimension: u32,
    max_pixels: u64,
    max_output_dimension: Option<u32>,
    queue_wait_secs: u64,
    max_queue_depth: usize,
    in_flight: usize,
    waiting: usize,
    allowed_input_formats: [&'static str; 3],
    output_formats: [&'static str; 2],
}

pub fn build_router(state: AppState, enable_rate_limit: bool) -> Router {
    let config = state.config.clone();

    let health_routes = Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/v1/info", get(info));

    let api_routes = Router::new().route("/v1/remove-bg", post(remove_bg));

    let api_routes = if enable_rate_limit {
        let period = Duration::from_millis(config.rate_limit_period_ms);
        let burst = config.rate_limit_burst;
        if config.trust_proxy {
            let gov_conf = GovernorConfigBuilder::default()
                .per_millisecond(period.as_millis().max(1) as u64)
                .burst_size(burst)
                .key_extractor(SmartIpKeyExtractor)
                .finish()
                .expect("valid governor config");
            api_routes.layer(GovernorLayer::new(gov_conf))
        } else {
            let gov_conf = GovernorConfigBuilder::default()
                .per_millisecond(period.as_millis().max(1) as u64)
                .burst_size(burst)
                .key_extractor(PeerIpKeyExtractor)
                .finish()
                .expect("valid governor config");
            api_routes.layer(GovernorLayer::new(gov_conf))
        }
    } else {
        api_routes
    };

    let x_request_id = HeaderName::from_static("x-request-id");
    let body_limit = config
        .max_upload_bytes
        .saturating_mul(2)
        .saturating_add(64 * 1024);

    let mut router = Router::new()
        .merge(health_routes)
        .merge(api_routes)
        .with_state(state)
        .layer(DefaultBodyLimit::max(body_limit))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            config.request_timeout(),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(PropagateRequestIdLayer::new(x_request_id.clone()))
        .layer(TraceLayer::new_for_http())
        .layer(SetRequestIdLayer::new(x_request_id, MakeRequestUuid));

    if !config.cors_origins.is_empty() {
        let origins: Vec<HeaderValue> = config
            .cors_origins
            .iter()
            .filter_map(|o| HeaderValue::from_str(o).ok())
            .collect();
        if !origins.is_empty() {
            let cors = CorsLayer::new()
                .allow_origin(origins)
                .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
                .allow_headers([header::CONTENT_TYPE, header::ACCEPT]);
            router = router.layer(cors);
        }
    }

    router
}

async fn healthz() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

async fn readyz() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ready" })
}

async fn info(State(state): State<AppState>) -> Json<InfoResponse> {
    Json(InfoResponse {
        mode: if state.config.demo {
            "demo"
        } else {
            "production"
        },
        max_concurrent_jobs: state.config.max_concurrent_jobs,
        max_upload_bytes: state.config.max_upload_bytes,
        max_dimension: state.config.max_dimension,
        max_pixels: state.config.max_pixels,
        max_output_dimension: state.config.max_output_dimension,
        queue_wait_secs: state.config.queue_wait_secs,
        max_queue_depth: state.config.max_queue_depth,
        in_flight: state.gate.in_flight(),
        waiting: state.gate.waiting(),
        allowed_input_formats: ["image/png", "image/jpeg", "image/webp"],
        output_formats: ["png", "webp"],
    })
}

async fn remove_bg(
    State(state): State<AppState>,
    Query(query): Query<RemoveBgQuery>,
    headers: HeaderMap,
    req: Request,
) -> Result<Response, ApiError> {
    let output_format = OutputFormat::from_query(query.format.as_deref())?;
    let (image_bytes, guide_bytes) = extract_image_and_guide(&state, &headers, req).await?;

    // Acquire concurrency slot (1 at a time in --demo mode, bounded queue).
    let _permit = state.gate.acquire().await?;

    let limits = ImageLimits {
        max_upload_bytes: state.config.max_upload_bytes,
        max_dimension: state.config.max_dimension,
        max_pixels: state.config.max_pixels,
        max_alloc_bytes: state.config.max_decode_alloc_bytes,
    };

    let remover = Arc::clone(&state.remover);
    let model_size = state.model_size;
    let max_output_dim = state.config.max_output_dimension;

    let output_bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, ApiError> {
        let mut decoded = validate_and_decode(&image_bytes, &limits)?;
        if let Some(max_out) = max_output_dim {
            decoded = downscale_to_max_dimension(decoded, max_out)?;
        }
        let decoded_guide = match guide_bytes {
            Some(ref gb) => Some(validate_and_decode(gb, &limits)?),
            None => None,
        };
        let input_tensor = preprocess_isnet(&decoded, model_size)?;
        let mask = remover.predict_mask(input_tensor, model_size)?;
        apply_mask_with_guide_and_encode(
            &decoded,
            &mask,
            model_size,
            decoded_guide.as_ref(),
            output_format,
        )
    })
    .await
    .map_err(|e| ApiError::InferenceFailed(format!("worker task panicked or cancelled: {e}")))??;

    let disposition = format!(
        "inline; filename=\"removed-bg.{}\"",
        output_format.extension()
    );

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, output_format.content_type()),
            (header::CONTENT_DISPOSITION, disposition.as_str()),
        ],
        output_bytes,
    )
        .into_response())
}

async fn extract_image_and_guide(
    state: &AppState,
    headers: &HeaderMap,
    req: Request,
) -> Result<(Bytes, Option<Bytes>), ApiError> {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    if content_type.starts_with("multipart/form-data") {
        let mut multipart = Multipart::from_request(req, state)
            .await
            .map_err(|e| ApiError::BadRequest(format!("invalid multipart payload: {e}")))?;

        let mut selected: Option<Bytes> = None;
        let mut guide_mask: Option<Bytes> = None;

        while let Some(field) = multipart.next_field().await.map_err(|e| {
            let msg = e.to_string();
            if msg.contains("length limit exceeded") {
                ApiError::PayloadTooLarge {
                    max_bytes: state.config.max_upload_bytes,
                }
            } else {
                ApiError::BadRequest(format!("malformed multipart field: {msg}"))
            }
        })? {
            let field_name = field.name().unwrap_or("");
            let is_guide_field = matches!(field_name, "guide_mask" | "mask");
            let is_file_field =
                field.file_name().is_some() || matches!(field_name, "image" | "file");

            if !is_guide_field && !is_file_field {
                continue;
            }

            if is_guide_field {
                if guide_mask.is_some() {
                    return Err(ApiError::BadRequest(
                        "only 1 guide_mask per request is supported".to_string(),
                    ));
                }
                let data = field.bytes().await.map_err(|e| {
                    ApiError::BadRequest(format!("failed to read guide_mask field: {e}"))
                })?;
                if data.len() > state.config.max_upload_bytes {
                    return Err(ApiError::PayloadTooLarge {
                        max_bytes: state.config.max_upload_bytes,
                    });
                }
                guide_mask = Some(data);
                continue;
            }

            if selected.is_some() {
                return Err(if state.config.demo {
                    ApiError::DemoSingleImageOnly
                } else {
                    ApiError::BadRequest("only 1 image per request is supported".to_string())
                });
            }

            let data = field.bytes().await.map_err(|e| {
                ApiError::BadRequest(format!("failed to read multipart image field: {e}"))
            })?;

            if data.len() > state.config.max_upload_bytes {
                return Err(ApiError::PayloadTooLarge {
                    max_bytes: state.config.max_upload_bytes,
                });
            }

            selected = Some(data);
        }

        let image = selected.ok_or_else(|| {
            ApiError::BadRequest(
                "missing image file in multipart form (use field name 'image' or 'file')"
                    .to_string(),
            )
        })?;
        Ok((image, guide_mask))
    } else {
        let body = Bytes::from_request(req, state).await.map_err(|e| {
            let msg = e.to_string();
            if msg.contains("length limit exceeded") {
                ApiError::PayloadTooLarge {
                    max_bytes: state.config.max_upload_bytes,
                }
            } else {
                ApiError::BadRequest(format!("failed to read request body: {msg}"))
            }
        })?;

        if body.len() > state.config.max_upload_bytes {
            return Err(ApiError::PayloadTooLarge {
                max_bytes: state.config.max_upload_bytes,
            });
        }

        Ok((body, None))
    }
}

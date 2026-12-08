use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("bad request: {0}")]
    BadRequest(String),

    #[error("demo mode only allows 1 image per request")]
    DemoSingleImageOnly,

    #[error("payload exceeds maximum size of {max_bytes} bytes")]
    PayloadTooLarge { max_bytes: usize },

    #[error("unsupported media type: {0}")]
    UnsupportedMediaType(String),

    #[error("invalid or corrupted image: {0}")]
    InvalidImage(String),

    #[error(
        "image dimensions {width}x{height} exceed limits (max {max_dimension}px per side, {max_pixels} total pixels)"
    )]
    ImageDimensionsExceeded {
        width: u32,
        height: u32,
        max_dimension: u32,
        max_pixels: u64,
    },

    #[error("server queue is full; try again shortly")]
    QueueFull { retry_after_secs: u64 },

    #[error("timed out waiting for an available inference slot")]
    QueueTimeout { retry_after_secs: u64 },

    #[error("inference failed: {0}")]
    InferenceFailed(String),
}

#[derive(Serialize)]
struct ErrorEnvelope<'a> {
    error: ErrorBody<'a>,
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    code: &'a str,
    message: &'a str,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, public_message, retry_after) = match &self {
            ApiError::BadRequest(msg) => {
                (StatusCode::BAD_REQUEST, "BAD_REQUEST", msg.clone(), None)
            }
            ApiError::DemoSingleImageOnly => (
                StatusCode::BAD_REQUEST,
                "DEMO_SINGLE_IMAGE_ONLY",
                self.to_string(),
                None,
            ),
            ApiError::PayloadTooLarge { .. } => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "PAYLOAD_TOO_LARGE",
                self.to_string(),
                None,
            ),
            ApiError::UnsupportedMediaType(_) => (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "UNSUPPORTED_MEDIA_TYPE",
                self.to_string(),
                None,
            ),
            ApiError::InvalidImage(_) => (
                StatusCode::BAD_REQUEST,
                "INVALID_IMAGE",
                self.to_string(),
                None,
            ),
            ApiError::ImageDimensionsExceeded { .. } => (
                StatusCode::BAD_REQUEST,
                "IMAGE_DIMENSIONS_EXCEEDED",
                self.to_string(),
                None,
            ),
            ApiError::QueueFull { retry_after_secs } => (
                StatusCode::SERVICE_UNAVAILABLE,
                "QUEUE_FULL",
                self.to_string(),
                Some(*retry_after_secs),
            ),
            ApiError::QueueTimeout { retry_after_secs } => (
                StatusCode::SERVICE_UNAVAILABLE,
                "QUEUE_TIMEOUT",
                self.to_string(),
                Some(*retry_after_secs),
            ),
            ApiError::InferenceFailed(internal) => {
                tracing::error!(error = %internal, "internal inference error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INTERNAL_ERROR",
                    "failed to process image".to_string(),
                    None,
                )
            }
        };

        let mut response = (
            status,
            Json(ErrorEnvelope {
                error: ErrorBody {
                    code,
                    message: &public_message,
                },
            }),
        )
            .into_response();

        if let Some(secs) = retry_after {
            if let Ok(val) = HeaderValue::from_str(&secs.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, val);
            }
        }

        response
    }
}

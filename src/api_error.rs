use axum::Json;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

#[derive(Clone, Copy, Debug, thiserror::Error)]
pub(crate) enum ApiError {
    #[error("Invalid chat request.")]
    InvalidRequest,
    #[error("Invalid Idempotency-Key header.")]
    InvalidGuard,
    #[error("This identifier is already in use. Responses cannot be replayed.")]
    Duplicate,
    #[error("Dispatch guard capacity is exhausted for this credential.")]
    GuardCapacity,
    #[error("Gateway credential is missing or invalid.")]
    Unauthorized,
    #[error("Gateway credential cannot use this model.")]
    Forbidden,
    #[error("Unknown model alias.")]
    UnknownModel,
    #[error("Unknown API endpoint.")]
    NotFound,
    #[error("HTTP method is unsupported for this endpoint.")]
    Method,
    #[error("Request body exceeds the configured size limit.")]
    TooLarge,
    #[error("Request timed out.")]
    RequestTimeout,
    #[error("The upstream returned an unusable response.")]
    UpstreamResponse,
    #[error("The upstream is unavailable.")]
    UpstreamUnavailable,
    #[error("The upstream timed out.")]
    UpstreamTimeout,
    #[error("Gateway request capacity is exhausted.")]
    Capacity,
    #[error("Gateway credential concurrency capacity is exhausted.")]
    KeyCapacity,
    #[error("Tenant request capacity is exhausted.")]
    TenantCapacity,
    #[error("Gateway credential rate limit is exhausted.")]
    RateLimited(u64),
    #[error("An internal gateway error occurred.")]
    Internal,
    #[error("Budget exceeded.")]
    BudgetExceeded,
    #[error("The accounting ledger is unavailable.")]
    LedgerUnavailable,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        use StatusCode as S;
        let (status, code) = match self {
            Self::InvalidGuard => (S::BAD_REQUEST, "invalid_idempotency_key"),
            Self::Duplicate => (S::CONFLICT, "duplicate_request"),
            Self::GuardCapacity => (S::SERVICE_UNAVAILABLE, "idempotency_capacity_exhausted"),
            Self::InvalidRequest => (S::BAD_REQUEST, "invalid_request"),
            Self::Unauthorized => (S::UNAUTHORIZED, "invalid_api_key"),
            Self::Forbidden => (S::FORBIDDEN, "model_forbidden"),
            Self::UnknownModel => (S::NOT_FOUND, "model_not_found"),
            Self::NotFound => (S::NOT_FOUND, "not_found"),
            Self::Method => (S::METHOD_NOT_ALLOWED, "method_not_allowed"),
            Self::TooLarge => (S::PAYLOAD_TOO_LARGE, "request_too_large"),
            Self::RequestTimeout => (S::REQUEST_TIMEOUT, "request_timeout"),
            Self::UpstreamResponse => (S::BAD_GATEWAY, "upstream_response"),
            Self::UpstreamUnavailable => (S::SERVICE_UNAVAILABLE, "upstream_unavailable"),
            Self::UpstreamTimeout => (S::GATEWAY_TIMEOUT, "upstream_timeout"),
            Self::Capacity => (S::SERVICE_UNAVAILABLE, "capacity_exhausted"),
            Self::TenantCapacity => (S::TOO_MANY_REQUESTS, "tenant_capacity_exhausted"),
            Self::KeyCapacity => (S::TOO_MANY_REQUESTS, "key_capacity_exhausted"),
            Self::RateLimited(_) => (S::TOO_MANY_REQUESTS, "rate_limit_exhausted"),
            Self::Internal => (S::INTERNAL_SERVER_ERROR, "internal_error"),
            Self::BudgetExceeded => (S::FORBIDDEN, "budget_exceeded"),
            Self::LedgerUnavailable => (S::SERVICE_UNAVAILABLE, "ledger_unavailable"),
        };
        let error_type = if status.is_client_error() {
            "invalid_request_error"
        } else {
            "server_error"
        };
        let mut response = (
            status,
            Json(json!({"error": {
                "message": self.to_string(), "type": error_type, "param": null, "code": code
            }})),
        )
            .into_response();
        // A 5xx does not imply a safe replay. SDKs that honor this signal
        // should leave any retry decision to the application.
        if status.is_server_error() || matches!(status, S::REQUEST_TIMEOUT | S::CONFLICT) {
            response
                .headers_mut()
                .insert("x-should-retry", header::HeaderValue::from_static("false"));
        }
        if status == S::UNAUTHORIZED {
            response.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                header::HeaderValue::from_static("Bearer"),
            );
        }
        if let Self::RateLimited(seconds) = self
            && let Ok(value) = header::HeaderValue::from_str(&seconds.to_string())
        {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
        response
    }
}

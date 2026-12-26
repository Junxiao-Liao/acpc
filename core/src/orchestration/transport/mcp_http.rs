use std::error::Error as _;
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{Router, any};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::orchestration::control::ControlShared;
use crate::orchestration::mcp_http_policy::{
    accepts_streamable_response, allowed_local_origin, bearer_token_matches,
};
use crate::orchestration::mcp_messages::{MCP_PROTOCOL_VERSIONS, handle_mcp_message};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;

struct ParsedRequest {
    method: Method,
    path: String,
    headers: HeaderMap,
    content_length: usize,
    invalid_headers: bool,
    invalid_origin: bool,
    unsupported_protocol: bool,
    accept_seen: bool,
    accept_allowed: bool,
    authorized: bool,
    json_content: bool,
}

pub(crate) async fn start_http(
    shared: Arc<ControlShared>,
) -> anyhow::Result<(String, JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let url = format!("http://127.0.0.1:{port}/mcp");
    crate::diagnostics::log(
        crate::diagnostics::LogLevel::Info,
        "mcp_bridge",
        "server_started",
        format!("MCP subagent bridge listening on port {port}"),
        &crate::diagnostics::LogFields::new().details(json!({"port": port, "url": url})),
    );
    let task = tokio::spawn(async move {
        let _ = serve(listener, shared).await;
    });
    Ok((url, task))
}

async fn serve(listener: TcpListener, shared: Arc<ControlShared>) -> anyhow::Result<()> {
    let router = Router::new()
        .route("/mcp", any(handle_http_request))
        .fallback(handle_http_request)
        .with_state(shared);
    axum::serve(listener, router).await?;
    Ok(())
}

fn parse_headers(request: &Request, token: &str) -> ParsedRequest {
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let headers = request.headers().clone();
    let mut content_length = 0usize;
    let mut invalid_headers = false;
    let content_length_values: Vec<_> = headers.get_all(header::CONTENT_LENGTH).iter().collect();
    for value in &content_length_values {
        match value
            .to_str()
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
        {
            Some(length) => content_length = length,
            None => invalid_headers = true,
        }
    }
    let chunked_encoding = headers
        .get_all(header::TRANSFER_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|value| {
            value
                .split(',')
                .any(|token| token.trim().eq_ignore_ascii_case("chunked"))
        });
    let content_type_values: Vec<_> = headers.get_all(header::CONTENT_TYPE).iter().collect();
    let json_content = content_type_values
        .first()
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value.split(';').next().is_some_and(|media_type| {
                media_type.trim().eq_ignore_ascii_case("application/json")
            })
        });
    let origin_values: Vec<_> = headers.get_all(header::ORIGIN).iter().collect();
    let invalid_origin = origin_values.iter().any(|value| {
        value
            .to_str()
            .ok()
            .is_none_or(|origin| !allowed_local_origin(origin))
    });
    let protocol_values: Vec<_> = headers.get_all("mcp-protocol-version").iter().collect();
    let unsupported_protocol = protocol_values.iter().any(|value| {
        value
            .to_str()
            .ok()
            .is_none_or(|version| !MCP_PROTOCOL_VERSIONS.contains(&version))
    });
    let mut accept_seen = false;
    let mut accept_allowed = false;
    for value in headers.get_all(header::ACCEPT) {
        accept_seen = true;
        if let Ok(accept) = value.to_str() {
            accept_allowed |= accepts_streamable_response(accept);
        }
    }
    let authorization_values: Vec<_> = headers.get_all(header::AUTHORIZATION).iter().collect();
    let authorized = matches!(authorization_values.as_slice(), [value] if value
        .to_str()
        .ok()
        .is_some_and(|value| bearer_token_matches(value, token)));
    let bad_framing = if method == Method::POST {
        if chunked_encoding {
            !content_length_values.is_empty()
        } else {
            content_length_values.len() != 1
        }
    } else {
        content_length_values.len() > 1
    };
    if bad_framing
        || content_type_values.len() > 1
        || authorization_values.len() > 1
        || origin_values.len() > 1
        || protocol_values.len() > 1
    {
        invalid_headers = true;
    }
    ParsedRequest {
        method,
        path,
        headers,
        content_length,
        invalid_headers,
        invalid_origin,
        unsupported_protocol,
        accept_seen,
        accept_allowed,
        authorized,
        json_content,
    }
}

fn validate_request(parsed: &ParsedRequest) -> Option<Response> {
    if parsed.invalid_headers {
        return Some(rejection(
            StatusCode::BAD_REQUEST,
            crate::diagnostics::LogLevel::Error,
        ));
    }
    if parsed.invalid_origin {
        return Some(rejection(
            StatusCode::FORBIDDEN,
            crate::diagnostics::LogLevel::Error,
        ));
    }
    if parsed.unsupported_protocol {
        return Some(rejection(
            StatusCode::BAD_REQUEST,
            crate::diagnostics::LogLevel::Debug,
        ));
    }
    if parsed.accept_seen && !parsed.accept_allowed {
        return Some(rejection(
            StatusCode::NOT_ACCEPTABLE,
            crate::diagnostics::LogLevel::Error,
        ));
    }
    if parsed.path != "/mcp" {
        return Some(rejection(
            StatusCode::NOT_FOUND,
            crate::diagnostics::LogLevel::Debug,
        ));
    }
    if !parsed.authorized {
        return Some(rejection(
            StatusCode::UNAUTHORIZED,
            crate::diagnostics::LogLevel::Error,
        ));
    }
    if parsed.method != Method::POST {
        return Some(rejection(
            StatusCode::METHOD_NOT_ALLOWED,
            crate::diagnostics::LogLevel::Error,
        ));
    }
    if !parsed.json_content {
        return Some(rejection(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            crate::diagnostics::LogLevel::Error,
        ));
    }
    None
}

async fn dispatch_jsonrpc(shared: &Arc<ControlShared>, body: &[u8]) -> Option<Value> {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Array(messages)) => {
            if messages.is_empty() {
                Some(json!({
                    "jsonrpc":"2.0",
                    "id":Value::Null,
                    "error":{"code":-32600,"message":"Invalid Request"}
                }))
            } else {
                let mut responses = Vec::new();
                for message in messages {
                    if let Some(response) = handle_mcp_message(shared, &message).await {
                        responses.push(response);
                    }
                }
                (!responses.is_empty()).then_some(Value::Array(responses))
            }
        }
        Ok(message) => handle_mcp_message(shared, &message).await,
        Err(_) => Some(json!({
            "jsonrpc":"2.0",
            "id":Value::Null,
            "error":{"code":-32700,"message":"Parse error"}
        })),
    }
}

async fn handle_http_request(
    State(shared): State<Arc<ControlShared>>,
    request: Request,
) -> Response {
    let parsed = parse_headers(&request, &shared.token);
    if header_bytes(&parsed.headers) > MAX_HEADER_BYTES {
        return rejection(
            StatusCode::PAYLOAD_TOO_LARGE,
            crate::diagnostics::LogLevel::Error,
        );
    }
    if parsed.content_length > MAX_BODY_BYTES {
        return rejection(
            StatusCode::PAYLOAD_TOO_LARGE,
            crate::diagnostics::LogLevel::Error,
        );
    }
    let body = match to_bytes(request.into_body(), MAX_BODY_BYTES).await {
        Ok(body) => body,
        Err(error) => {
            let status = if error
                .source()
                .is_some_and(|source| source.is::<http_body_util::LengthLimitError>())
            {
                StatusCode::PAYLOAD_TOO_LARGE
            } else {
                StatusCode::BAD_REQUEST
            };
            return rejection(status, crate::diagnostics::LogLevel::Error);
        }
    };
    if let Some(response) = validate_request(&parsed) {
        return response;
    }
    match dispatch_jsonrpc(&shared, &body).await {
        Some(response) => {
            let body = serde_json::to_vec(&response).unwrap_or_else(|_| b"{}".to_vec());
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/json")],
                body,
            )
                .into_response()
        }
        None => (
            StatusCode::ACCEPTED,
            [(header::CONTENT_TYPE, "application/json")],
            Body::empty(),
        )
            .into_response(),
    }
}

fn header_bytes(headers: &HeaderMap) -> usize {
    headers
        .iter()
        .map(|(name, value)| name.as_str().len() + value.as_bytes().len() + 4)
        .sum()
}

fn rejection(status: StatusCode, level: crate::diagnostics::LogLevel) -> Response {
    let reason = status.canonical_reason().unwrap_or_default();
    crate::diagnostics::log(
        level,
        "mcp_bridge",
        "http_rejection",
        format!("MCP HTTP request rejected with {status}"),
        &crate::diagnostics::LogFields::new()
            .details(json!({"status": status.as_u16(), "reason": reason})),
    );
    (status, [(header::CONTENT_TYPE, "application/json")], "{}").into_response()
}

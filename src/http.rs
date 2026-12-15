//! WASI HTTP entry point: OAuth endpoints, plus `POST` of one JSON-RPC message per request.

use crate::protocol::Headers;
use crate::{oauth, server};
use wstd::http::{Body, Error, Method, Request, Response, StatusCode};

const MAX_BODY_BYTES: u64 = 1024 * 1024;

#[wstd::http_server]
async fn main(mut request: Request<Body>) -> Result<Response<Body>, Error> {
    let is_post = request.method() == Method::POST;
    if is_post && request.body().content_length().is_some_and(|n| n > MAX_BODY_BYTES) {
        return Ok(empty(StatusCode::PAYLOAD_TOO_LARGE));
    }
    let body = if is_post { request.body_mut().contents().await?.to_vec() } else { Vec::new() };
    if body.len() as u64 > MAX_BODY_BYTES {
        return Ok(empty(StatusCode::PAYLOAD_TOO_LARGE));
    }

    let base_url = base_url(&request);
    let oauth_request = oauth::Request {
        method: request.method().as_str(),
        path: request.uri().path(),
        query: request.uri().query(),
        body: &body,
        base_url: &base_url,
    };
    if let Some(reply) = oauth::route(&oauth_request) {
        return oauth_response(reply);
    }

    if !is_post {
        let mut response = empty(StatusCode::METHOD_NOT_ALLOWED);
        insert_header(&mut response, "allow", "POST");
        return Ok(response);
    }
    if !oauth::is_authorized(header_value(&request, "authorization").as_deref()) {
        let mut response = empty(StatusCode::UNAUTHORIZED);
        insert_header(&mut response, "www-authenticate", &oauth::challenge(&base_url));
        return Ok(response);
    }
    if !is_json(&request) {
        return Ok(empty(StatusCode::UNSUPPORTED_MEDIA_TYPE));
    }
    let headers = Headers {
        protocol_version: header_value(&request, "mcp-protocol-version"),
        method: header_value(&request, "mcp-method"),
    };
    let reply = server::handle(&headers, &body);
    let status = StatusCode::from_u16(reply.status).expect("statuses are valid");
    json_response(status, reply.body, &[])
}

fn oauth_response(reply: oauth::Response) -> Result<Response<Body>, Error> {
    let status = StatusCode::from_u16(reply.status).expect("statuses are valid");
    json_response(status, reply.body, &reply.headers)
}

fn json_response(
    status: StatusCode,
    body: Option<serde_json::Value>,
    headers: &[(&'static str, String)],
) -> Result<Response<Body>, Error> {
    let mut response = match body {
        Some(json) => {
            let mut response = Response::new(Body::from_json(&json).map_err(Error::from)?);
            insert_header(&mut response, "content-type", "application/json");
            response
        }
        None => empty(status),
    };
    *response.status_mut() = status;
    headers.iter().for_each(|(name, value)| insert_header(&mut response, name, value));
    Ok(response)
}

/// Origin as the client sees it, used in OAuth metadata and redirects.
fn base_url(request: &Request<Body>) -> String {
    let scheme = header_value(request, "x-forwarded-proto").unwrap_or_else(|| "http".into());
    let host = request
        .uri()
        .authority()
        .map(ToString::to_string)
        .or_else(|| header_value(request, "host"))
        .unwrap_or_else(|| "localhost".into());
    format!("{scheme}://{host}")
}

fn header_value(request: &Request<Body>, name: &str) -> Option<String> {
    request.headers().get(name).and_then(|v| v.to_str().ok()).map(String::from)
}

fn insert_header(response: &mut Response<Body>, name: &'static str, value: &str) {
    let value = value.parse().expect("header values are ASCII");
    response.headers_mut().insert(name, value);
}

fn empty(code: StatusCode) -> Response<Body> {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = code;
    response
}

fn is_json(request: &Request<Body>) -> bool {
    header_value(request, "content-type").is_some_and(|v| v.starts_with("application/json"))
}

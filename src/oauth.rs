//! Placeholder OAuth 2.1 authorization server: every client is registered and every user is
//! logged in. It is stateless and performs no real authentication; replace it before
//! exposing the component to anyone.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const ACCESS_TOKEN: &str = "placeholder-access-token";
const REFRESH_TOKEN: &str = "placeholder-refresh-token";
const CLIENT_ID: &str = "placeholder-client";
const CODE_PREFIX: &str = "placeholder-code.";
const TOKEN_TTL_SECS: u64 = 3600;
const RESOURCE_METADATA_PATH: &str = "/.well-known/oauth-protected-resource";
const SERVER_METADATA_PATH: &str = "/.well-known/oauth-authorization-server";

pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub query: Option<&'a str>,
    pub body: &'a [u8],
    /// Origin the client used, e.g. `http://127.0.0.1:8080`.
    pub base_url: &'a str,
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Value>,
}

impl Response {
    fn json(status: u16, body: Value) -> Self {
        Self { status, headers: Vec::new(), body: Some(body) }
    }

    fn error(error: &str, description: &str) -> Self {
        Self::json(400, json!({ "error": error, "error_description": description }))
    }
}

/// `WWW-Authenticate` value that points clients at the protected-resource metadata.
pub fn challenge(base_url: &str) -> String {
    format!("Bearer resource_metadata=\"{base_url}{RESOURCE_METADATA_PATH}\"")
}

pub fn is_authorized(authorization: Option<&str>) -> bool {
    authorization
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|token| token == ACCESS_TOKEN)
}

/// Answers OAuth endpoints; `None` when the request is not for one.
pub fn route(request: &Request) -> Option<Response> {
    let path = request.path;
    let response = match (request.method, path) {
        ("GET", p) if p.starts_with(RESOURCE_METADATA_PATH) => resource_metadata(request),
        ("GET", p) if p.starts_with(SERVER_METADATA_PATH) => server_metadata(request),
        ("POST", "/register") => register(request),
        ("GET", "/authorize") => authorize(request),
        ("POST", "/token") => token(request),
        _ => return None,
    };
    Some(response)
}

fn resource_metadata(request: &Request) -> Response {
    Response::json(
        200,
        json!({
            "resource": format!("{}/", request.base_url),
            "authorization_servers": [request.base_url],
            "bearer_methods_supported": ["header"],
        }),
    )
}

fn server_metadata(request: &Request) -> Response {
    let base = request.base_url;
    Response::json(
        200,
        json!({
            "issuer": base,
            "authorization_endpoint": format!("{base}/authorize"),
            "token_endpoint": format!("{base}/token"),
            "registration_endpoint": format!("{base}/register"),
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["none"],
        }),
    )
}

fn register(request: &Request) -> Response {
    let Ok(Value::Object(mut metadata)) = serde_json::from_slice(request.body) else {
        return Response::error("invalid_client_metadata", "body must be a JSON object");
    };
    metadata.insert("client_id".into(), json!(CLIENT_ID));
    metadata.insert("token_endpoint_auth_method".into(), json!("none"));
    metadata.insert("grant_types".into(), json!(["authorization_code", "refresh_token"]));
    metadata.insert("response_types".into(), json!(["code"]));
    Response::json(201, Value::Object(metadata))
}

fn query_params(raw: &str) -> impl Iterator<Item = (String, String)> + '_ {
    form_urlencoded::parse(raw.as_bytes()).map(|(k, v)| (k.into_owned(), v.into_owned()))
}

fn param(raw: &str, key: &str) -> Option<String> {
    query_params(raw).find(|(k, _)| k == key).map(|(_, v)| v)
}

/// Approves immediately and redirects back with a code that embeds the PKCE challenge.
fn authorize(request: &Request) -> Response {
    let query = request.query.unwrap_or("");
    let Some(redirect_uri) = param(query, "redirect_uri").filter(|u| is_http_url(u)) else {
        return Response::error("invalid_request", "redirect_uri must be an http(s) URL");
    };
    if param(query, "response_type").as_deref() != Some("code") {
        return Response::error("unsupported_response_type", "response_type must be `code`");
    }
    let Some(challenge) = param(query, "code_challenge").filter(|c| !c.is_empty()) else {
        return Response::error("invalid_request", "code_challenge is required");
    };
    if param(query, "code_challenge_method").as_deref() != Some("S256") {
        return Response::error("invalid_request", "code_challenge_method must be `S256`");
    }

    let mut redirect = form_urlencoded::Serializer::new(String::new());
    redirect.append_pair("code", &format!("{CODE_PREFIX}{challenge}"));
    if let Some(state) = param(query, "state") {
        redirect.append_pair("state", &state);
    }
    let separator = if redirect_uri.contains('?') { '&' } else { '?' };
    Response {
        status: 302,
        headers: vec![("location", format!("{redirect_uri}{separator}{}", redirect.finish()))],
        body: None,
    }
}

fn is_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

fn token(request: &Request) -> Response {
    let form = String::from_utf8_lossy(request.body);
    match param(&form, "grant_type").as_deref() {
        Some("authorization_code") => exchange_code(&form),
        Some("refresh_token") if param(&form, "refresh_token").as_deref() == Some(REFRESH_TOKEN) => {
            token_response()
        }
        Some("refresh_token") => Response::error("invalid_grant", "unknown refresh token"),
        _ => Response::error("unsupported_grant_type", "use authorization_code or refresh_token"),
    }
}

/// Verifies the PKCE verifier against the challenge embedded in the code.
fn exchange_code(form: &str) -> Response {
    let challenge = param(form, "code").and_then(|c| c.strip_prefix(CODE_PREFIX).map(String::from));
    let (Some(challenge), Some(verifier)) = (challenge, param(form, "code_verifier")) else {
        return Response::error("invalid_grant", "code and code_verifier are required");
    };
    if URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())) != challenge {
        return Response::error("invalid_grant", "code_verifier does not match code_challenge");
    }
    token_response()
}

fn token_response() -> Response {
    Response {
        status: 200,
        headers: vec![("cache-control", "no-store".into())],
        body: Some(json!({
            "access_token": ACCESS_TOKEN,
            "token_type": "Bearer",
            "expires_in": TOKEN_TTL_SECS,
            "refresh_token": REFRESH_TOKEN,
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "http://127.0.0.1:8080";
    const VERIFIER: &str = "verifier-123";

    fn request<'a>(method: &'a str, path: &'a str, query: Option<&'a str>, body: &'a [u8]) -> Request<'a> {
        Request { method, path, query, body, base_url: BASE }
    }

    fn pkce_challenge() -> String {
        URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes()))
    }

    fn authorize_url(challenge: &str) -> String {
        format!(
            "response_type=code&client_id=c&redirect_uri=http%3A%2F%2Flocalhost%3A1%2Fcb&state=s%201&code_challenge={challenge}&code_challenge_method=S256"
        )
    }

    fn issued_code() -> String {
        let query = authorize_url(&pkce_challenge());
        let response = route(&request("GET", "/authorize", Some(&query), b"")).unwrap();
        let location = &response.headers[0].1;
        param(location.split_once('?').unwrap().1, "code").unwrap()
    }

    #[test]
    fn unrelated_paths_are_not_oauth() {
        assert!(route(&request("POST", "/mcp", None, b"")).is_none());
        assert!(route(&request("GET", "/token", None, b"")).is_none());
    }

    #[test]
    fn challenge_and_bearer_check() {
        assert_eq!(
            challenge(BASE),
            "Bearer resource_metadata=\"http://127.0.0.1:8080/.well-known/oauth-protected-resource\""
        );
        assert!(is_authorized(Some("Bearer placeholder-access-token")));
        assert!(!is_authorized(Some("Bearer other")));
        assert!(!is_authorized(Some("placeholder-access-token")));
        assert!(!is_authorized(None));
    }

    #[test]
    fn metadata_documents_point_at_this_origin() {
        let resource = route(&request("GET", RESOURCE_METADATA_PATH, None, b"")).unwrap().body.unwrap();
        assert_eq!(resource["authorization_servers"][0], BASE);
        let server = route(&request("GET", "/.well-known/oauth-authorization-server", None, b""))
            .unwrap()
            .body
            .unwrap();
        assert_eq!(server["token_endpoint"], "http://127.0.0.1:8080/token");
        assert_eq!(server["code_challenge_methods_supported"], json!(["S256"]));
    }

    #[test]
    fn registration_echoes_metadata_with_client_id() {
        let body = br#"{"client_name":"x","redirect_uris":["http://localhost:1/cb"]}"#;
        let response = route(&request("POST", "/register", None, body)).unwrap();
        assert_eq!(response.status, 201);
        let out = response.body.unwrap();
        assert_eq!((out["client_id"].as_str(), out["client_name"].as_str()), (Some(CLIENT_ID), Some("x")));
        let bad = route(&request("POST", "/register", None, b"[1]")).unwrap();
        assert_eq!(bad.status, 400);
    }

    #[test]
    fn authorize_redirects_with_code_and_state() {
        let query = authorize_url(&pkce_challenge());
        let response = route(&request("GET", "/authorize", Some(&query), b"")).unwrap();
        assert_eq!(response.status, 302);
        let location = &response.headers[0].1;
        assert!(location.starts_with("http://localhost:1/cb?code=placeholder-code."));
        assert!(location.ends_with("&state=s+1"));
    }

    #[test]
    fn authorize_rejects_bad_requests() {
        let good = authorize_url("abc");
        let cases = [
            good.replace("redirect_uri=http", "redirect_uri=ftp"),
            good.replace("response_type=code", "response_type=token"),
            good.replace("S256", "plain"),
            good.replace("&code_challenge=abc", ""),
        ];
        cases.iter().for_each(|query| {
            let response = route(&request("GET", "/authorize", Some(query), b"")).unwrap();
            assert_eq!(response.status, 400, "{query}");
        });
    }

    #[test]
    fn code_exchange_requires_matching_verifier() {
        let code = issued_code();
        let ok = format!("grant_type=authorization_code&code={code}&code_verifier={VERIFIER}");
        let response = route(&request("POST", "/token", None, ok.as_bytes())).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body.unwrap()["access_token"], ACCESS_TOKEN);

        let wrong = format!("grant_type=authorization_code&code={code}&code_verifier=nope");
        let response = route(&request("POST", "/token", None, wrong.as_bytes())).unwrap();
        assert_eq!(response.body.unwrap()["error"], "invalid_grant");
        let forged = format!("grant_type=authorization_code&code=guess&code_verifier={VERIFIER}");
        assert_eq!(route(&request("POST", "/token", None, forged.as_bytes())).unwrap().status, 400);
    }

    #[test]
    fn refresh_and_unknown_grants() {
        let refresh = b"grant_type=refresh_token&refresh_token=placeholder-refresh-token";
        assert_eq!(route(&request("POST", "/token", None, refresh)).unwrap().status, 200);
        let bad = b"grant_type=refresh_token&refresh_token=x";
        assert_eq!(route(&request("POST", "/token", None, bad)).unwrap().body.unwrap()["error"], "invalid_grant");
        let other = b"grant_type=password";
        assert_eq!(
            route(&request("POST", "/token", None, other)).unwrap().body.unwrap()["error"],
            "unsupported_grant_type"
        );
    }
}

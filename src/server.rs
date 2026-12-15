//! JSON-RPC dispatch for the MCP methods this server supports.

use crate::protocol::{self, Headers, META_SERVER_INFO, SUPPORTED_VERSIONS};
use crate::registry::Registry;
use crate::rpc::{self, RpcError};
use crate::skills_api::{self, EXTENSION_ID};
use crate::tools;
use serde_json::{Value, json};

const TTL_MS: u64 = 3_600_000;

/// What to send back: an HTTP status and, unless it is a notification, a JSON-RPC body.
pub struct Reply {
    pub status: u16,
    pub body: Option<Value>,
}

impl Reply {
    fn error(id: &Value, error: &RpcError) -> Self {
        Self {
            status: error.status,
            body: Some(rpc::failure(id, error)),
        }
    }
}

/// Handles one raw JSON-RPC message.
pub fn handle(headers: &Headers, body: &[u8]) -> Reply {
    let message: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => {
            let error = RpcError::bad_request(rpc::PARSE_ERROR, e.to_string());
            return Reply::error(&Value::Null, &error);
        }
    };
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        let error = RpcError::bad_request(rpc::INVALID_REQUEST, "expected a JSON-RPC request object");
        return Reply::error(&Value::Null, &error);
    };
    let Some(id) = message.get("id") else {
        return Reply { status: 202, body: None };
    };
    let params = message.get("params");
    match protocol::validate(headers, method, params).and_then(|()| dispatch(method, params)) {
        Ok(result) => Reply {
            status: 200,
            body: Some(rpc::success(id, with_result_type(result))),
        },
        Err(error) => Reply::error(id, &error),
    }
}

/// Every result of the 2026-07-28 revision carries `resultType`.
fn with_result_type(mut result: Value) -> Value {
    if let Some(object) = result.as_object_mut() {
        object.entry("resultType").or_insert_with(|| json!("complete"));
    }
    result
}

fn dispatch(method: &str, params: Option<&Value>) -> Result<Value, RpcError> {
    match method {
        "initialize" => Ok(initialize(params)),
        "server/discover" => Ok(discover()),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tools::list()),
        "tools/call" => tools::call(params),
        _ => {
            let registry = Registry::embedded().map_err(RpcError::internal)?;
            match method {
                "skills/list" => Ok(skills_api::list(registry)),
                "skills/get" => skills_api::get(registry, params),
                "resources/list" => Ok(skills_api::resources_list(registry)),
                "resources/read" => skills_api::resources_read(registry, params),
                "resources/directory/read" => skills_api::directory_read(registry, params),
                _ => Err(RpcError::new(rpc::METHOD_NOT_FOUND, format!("method not found: {method}"))),
            }
        }
    }
}

fn capabilities() -> Value {
    json!({
        "tools": {},
        "resources": {},
        "extensions": { EXTENSION_ID: { "directoryRead": true } },
    })
}

fn server_info() -> Value {
    json!({ "name": env!("CARGO_PKG_NAME"), "version": env!("CARGO_PKG_VERSION") })
}

fn initialize(params: Option<&Value>) -> Value {
    let version = params
        .and_then(|p| p.get("protocolVersion"))
        .and_then(Value::as_str)
        .unwrap_or(SUPPORTED_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": capabilities(),
        "serverInfo": server_info(),
    })
}

fn discover() -> Value {
    json!({
        "supportedVersions": SUPPORTED_VERSIONS,
        "capabilities": capabilities(),
        "_meta": { META_SERVER_INFO: server_info() },
        "ttlMs": TTL_MS,
        "cacheScope": "public",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{META_CAPABILITIES, META_VERSION};

    fn call(request: Value) -> Reply {
        handle(&Headers::default(), request.to_string().as_bytes())
    }

    fn body(request: Value) -> Value {
        call(request).body.unwrap()
    }

    fn modern_meta() -> Value {
        json!({ META_VERSION: "2026-07-28", META_CAPABILITIES: {} })
    }

    #[test]
    fn initialize_declares_resources_and_skills_extension() {
        let out = body(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" } }));
        assert_eq!(out["result"]["protocolVersion"], "2025-06-18");
        let caps = &out["result"]["capabilities"];
        assert!(caps["resources"].is_object());
        assert_eq!(caps["extensions"][EXTENSION_ID]["directoryRead"], true);
    }

    #[test]
    fn discover_returns_versions_capabilities_and_server_info() {
        let out = body(json!({ "jsonrpc": "2.0", "id": 1, "method": "server/discover",
            "params": { "_meta": modern_meta() } }));
        let result = &out["result"];
        assert_eq!(result["resultType"], "complete");
        assert_eq!(result["supportedVersions"], json!(["2026-07-28"]));
        assert_eq!(result["capabilities"], capabilities());
        assert_eq!(result["_meta"][META_SERVER_INFO]["name"], env!("CARGO_PKG_NAME"));
        assert_eq!(result["cacheScope"], "public");
    }

    #[test]
    fn every_result_has_a_result_type() {
        ["ping", "tools/list", "resources/list"].iter().for_each(|method| {
            let out = body(json!({ "jsonrpc": "2.0", "id": 1, "method": method }));
            assert_eq!(out["result"]["resultType"], "complete", "{method}");
        });
    }

    #[test]
    fn notifications_get_no_body() {
        let reply = call(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        assert_eq!((reply.status, reply.body), (202, None));
    }

    #[test]
    fn skills_methods_are_routed() {
        let out = body(json!({ "jsonrpc": "2.0", "id": "a", "method": "skills/list",
            "params": { "_meta": modern_meta() } }));
        assert_eq!(out["id"], "a");
        assert_eq!(out["result"]["skills"][0]["frontmatter"]["name"], "example-skill");
        let out = body(json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/read",
            "params": { "uri": "skill://example-skill/SKILL.md" } }));
        assert!(out["result"]["contents"][0]["text"].as_str().unwrap().contains("Example skill"));
    }

    #[test]
    fn tools_are_routed() {
        let out = body(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
        assert_eq!(out["result"]["tools"][0]["name"], "echo");
    }

    #[test]
    fn unsupported_version_is_a_400() {
        let reply = call(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping",
            "params": { "_meta": { META_VERSION: "1900-01-01", META_CAPABILITIES: {} } } }));
        assert_eq!(reply.status, 400);
        assert_eq!(reply.body.unwrap()["error"]["code"], rpc::UNSUPPORTED_PROTOCOL_VERSION);
    }

    #[test]
    fn errors_map_to_json_rpc_codes_and_statuses() {
        let unknown = call(json!({ "jsonrpc": "2.0", "id": 1, "method": "nope" }));
        assert_eq!(unknown.status, 200);
        assert_eq!(unknown.body.unwrap()["error"]["code"], rpc::METHOD_NOT_FOUND);
        let bad = call(json!({ "jsonrpc": "2.0", "id": 1, "method": "skills/get", "params": {} }));
        assert_eq!(bad.body.unwrap()["error"]["code"], rpc::INVALID_PARAMS);
        let parse = handle(&Headers::default(), b"{");
        assert_eq!(parse.status, 400);
        assert_eq!(parse.body.unwrap()["error"]["code"], rpc::PARSE_ERROR);
        let invalid = call(json!([1]));
        assert_eq!(invalid.status, 400);
        assert_eq!(invalid.body.unwrap()["error"]["code"], rpc::INVALID_REQUEST);
    }
}

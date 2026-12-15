//! JSON-RPC 2.0 envelope types and error codes.

use serde_json::{Value, json};

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;
pub const HEADER_MISMATCH: i64 = -32020;
pub const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32022;

#[derive(Debug, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
    /// HTTP status of the response carrying this error.
    pub status: u16,
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
            status: 200,
        }
    }

    /// A malformed request: rejected with HTTP 400.
    pub fn bad_request(code: i64, message: impl Into<String>) -> Self {
        Self {
            status: 400,
            ..Self::new(code, message)
        }
    }

    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(INVALID_PARAMS, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(INTERNAL_ERROR, message)
    }
}

pub fn success(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn failure(id: &Value, error: &RpcError) -> Value {
    let mut body = json!({ "code": error.code, "message": error.message });
    if let Some(data) = &error.data {
        body["data"] = data.clone();
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": body })
}

/// Reads the required string param `key` from `params`.
pub fn string_param<'a>(params: Option<&'a Value>, key: &str) -> Result<&'a str, RpcError> {
    params
        .and_then(|p| p.get(key))
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params(format!("missing string param `{key}`")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_param_reads_value() {
        let params = json!({ "uri": "skill://a/SKILL.md" });
        assert_eq!(string_param(Some(&params), "uri"), Ok("skill://a/SKILL.md"));
    }

    #[test]
    fn string_param_rejects_missing_and_wrong_type() {
        let params = json!({ "uri": 5 });
        assert_eq!(string_param(Some(&params), "uri").unwrap_err().code, INVALID_PARAMS);
        assert_eq!(string_param(None, "uri").unwrap_err().code, INVALID_PARAMS);
    }

    #[test]
    fn failure_carries_code_and_id() {
        let out = failure(&json!(7), &RpcError::new(METHOD_NOT_FOUND, "nope"));
        assert_eq!(out["id"], 7);
        assert_eq!(out["error"]["code"], METHOD_NOT_FOUND);
        assert!(out["error"].get("data").is_none());
    }

    #[test]
    fn failure_includes_data_and_bad_request_status() {
        let error = RpcError::bad_request(HEADER_MISMATCH, "x").with_data(json!({ "a": 1 }));
        assert_eq!(error.status, 400);
        assert_eq!(failure(&json!(1), &error)["error"]["data"]["a"], 1);
    }
}

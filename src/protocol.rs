//! Per-request protocol checks for revision 2026-07-28: `_meta` version and HTTP headers.
//! Requests without any version information are served as legacy (pre-2026) requests.

use crate::rpc::{self, RpcError};
use serde_json::{Value, json};

pub const SUPPORTED_VERSIONS: [&str; 1] = ["2026-07-28"];
pub const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
pub const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
pub const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

/// The request headers the protocol checks, already extracted from the transport.
#[derive(Default)]
pub struct Headers {
    pub protocol_version: Option<String>,
    pub method: Option<String>,
}

pub fn validate(headers: &Headers, method: &str, params: Option<&Value>) -> Result<(), RpcError> {
    if headers.method.as_deref().is_some_and(|m| m != method) {
        return Err(mismatch("Mcp-Method does not match the request method"));
    }
    let meta = params.and_then(|p| p.get("_meta"));
    let version = meta.and_then(|m| m.get(META_VERSION));
    match (meta, version, &headers.protocol_version) {
        (None, _, None) => Ok(()),
        (None, _, Some(_)) => Err(mismatch("MCP-Protocol-Version requires _meta protocolVersion")),
        (Some(_), None, _) => Err(invalid(format!("_meta requires `{META_VERSION}`"))),
        (Some(meta), Some(version), header) => {
            let version = version
                .as_str()
                .ok_or_else(|| invalid(format!("`{META_VERSION}` must be a string")))?;
            if header.as_deref().is_some_and(|h| h != version) {
                return Err(mismatch("MCP-Protocol-Version does not match _meta protocolVersion"));
            }
            if !SUPPORTED_VERSIONS.contains(&version) {
                return Err(RpcError::bad_request(
                    rpc::UNSUPPORTED_PROTOCOL_VERSION,
                    "Unsupported protocol version",
                )
                .with_data(json!({ "supported": SUPPORTED_VERSIONS, "requested": version })));
            }
            if !meta.get(META_CAPABILITIES).is_some_and(Value::is_object) {
                return Err(invalid(format!("_meta requires an object `{META_CAPABILITIES}`")));
            }
            Ok(())
        }
    }
}

fn mismatch(message: &str) -> RpcError {
    RpcError::bad_request(rpc::HEADER_MISMATCH, format!("Header mismatch: {message}"))
}

fn invalid(message: String) -> RpcError {
    RpcError::bad_request(rpc::INVALID_PARAMS, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modern(version: &str) -> Value {
        json!({ "_meta": { META_VERSION: version, META_CAPABILITIES: {} } })
    }

    fn headers(version: Option<&str>, method: Option<&str>) -> Headers {
        Headers {
            protocol_version: version.map(String::from),
            method: method.map(String::from),
        }
    }

    #[test]
    fn legacy_request_without_version_info_passes() {
        assert!(validate(&Headers::default(), "tools/list", None).is_ok());
        assert!(validate(&Headers::default(), "tools/list", Some(&json!({}))).is_ok());
    }

    #[test]
    fn supported_version_with_matching_headers_passes() {
        let h = headers(Some("2026-07-28"), Some("skills/list"));
        assert!(validate(&h, "skills/list", Some(&modern("2026-07-28"))).is_ok());
    }

    #[test]
    fn unsupported_version_reports_supported_list() {
        let err = validate(&Headers::default(), "ping", Some(&modern("1900-01-01"))).unwrap_err();
        assert_eq!(err.code, rpc::UNSUPPORTED_PROTOCOL_VERSION);
        assert_eq!(err.status, 400);
        let data = err.data.unwrap();
        assert_eq!(data["supported"], json!(["2026-07-28"]));
        assert_eq!(data["requested"], "1900-01-01");
    }

    #[test]
    fn header_mismatches_are_rejected() {
        let wrong_version = headers(Some("2025-11-25"), None);
        let err = validate(&wrong_version, "ping", Some(&modern("2026-07-28"))).unwrap_err();
        assert_eq!(err.code, rpc::HEADER_MISMATCH);
        let wrong_method = headers(None, Some("tools/list"));
        let err = validate(&wrong_method, "ping", Some(&modern("2026-07-28"))).unwrap_err();
        assert_eq!(err.code, rpc::HEADER_MISMATCH);
        let orphan = headers(Some("2026-07-28"), None);
        assert_eq!(validate(&orphan, "ping", None).unwrap_err().code, rpc::HEADER_MISMATCH);
    }

    #[test]
    fn malformed_meta_is_invalid_params() {
        let no_version = json!({ "_meta": { META_CAPABILITIES: {} } });
        let non_string = json!({ "_meta": { META_VERSION: 5, META_CAPABILITIES: {} } });
        let no_caps = json!({ "_meta": { META_VERSION: "2026-07-28" } });
        [no_version, non_string, no_caps].iter().for_each(|params| {
            let err = validate(&Headers::default(), "ping", Some(params)).unwrap_err();
            assert_eq!((err.code, err.status), (rpc::INVALID_PARAMS, 400));
        });
    }
}

//! Tools exposed through `tools/list` and `tools/call`.

use crate::rpc::{RpcError, string_param};
use serde_json::{Value, json};

pub fn list() -> Value {
    json!({
        "tools": [{
            "name": "echo",
            "description": "Returns the given text unchanged.",
            "inputSchema": {
                "type": "object",
                "properties": { "text": { "type": "string" } },
                "required": ["text"],
            },
        }]
    })
}

pub fn call(params: Option<&Value>) -> Result<Value, RpcError> {
    match string_param(params, "name")? {
        "echo" => {
            let arguments = params.and_then(|p| p.get("arguments"));
            match string_param(arguments, "text") {
                Ok(text) => Ok(text_result(text, false)),
                Err(e) => Ok(text_result(&e.message, true)),
            }
        }
        other => Err(RpcError::invalid_params(format!("unknown tool `{other}`"))),
    }
}

fn text_result(text: &str, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echo_returns_text() {
        let out = call(Some(&json!({ "name": "echo", "arguments": { "text": "hi" } }))).unwrap();
        assert_eq!(out["content"][0]["text"], "hi");
        assert_eq!(out["isError"], false);
    }

    #[test]
    fn echo_with_bad_arguments_is_a_tool_error() {
        let out = call(Some(&json!({ "name": "echo", "arguments": {} }))).unwrap();
        assert_eq!(out["isError"], true);
    }

    #[test]
    fn unknown_tool_is_a_protocol_error() {
        assert!(call(Some(&json!({ "name": "nope" }))).is_err());
        assert!(call(None).is_err());
    }

    #[test]
    fn list_names_every_callable_tool() {
        assert_eq!(list()["tools"][0]["name"], "echo");
    }
}

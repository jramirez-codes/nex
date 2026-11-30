//! The JSON-RPC 2.0 and MCP message shapes.

use serde_json::{Value, json};

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;

/// Protocol versions this server accepts from a client, newest first.
pub const SUPPORTED_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// A request, or (without an `id`) a notification.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub id: Option<Value>,
    pub method: String,
    /// `Value::Null` when absent.
    pub params: Value,
}

/// One line → a request, or the error response to send back.
pub fn parse(line: &str) -> std::result::Result<Request, Value> {
    let invalid = |message: &str| error_response(Value::Null, INVALID_REQUEST, message);
    let value: Value = serde_json::from_str(line).map_err(|e| error_response(Value::Null, PARSE_ERROR, &format!("parse error: {e}")))?;
    let Value::Object(mut message) = value else {
        return Err(invalid("a request must be a JSON object"));
    };
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(invalid("jsonrpc must be \"2.0\""));
    }
    let Some(Value::String(method)) = message.remove("method") else {
        return Err(invalid("method must be a string"));
    };
    Ok(Request { id: message.remove("id"), method, params: message.remove("params").unwrap_or(Value::Null) })
}

/// A successful response.
pub fn response(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// An error response.
pub fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_requests_and_notifications() {
        let req = parse(r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"x"}}"#).unwrap();
        assert_eq!(req, Request { id: Some(json!(7)), method: "tools/call".into(), params: json!({"name": "x"}) });
        let note = parse(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).unwrap();
        assert_eq!(note, Request { id: None, method: "notifications/initialized".into(), params: Value::Null });
        let odd = parse(r#"{"jsonrpc":"2.0","id":"a","method":"ping","params":3}"#).unwrap();
        assert_eq!((odd.id, odd.params), (Some(json!("a")), json!(3)));
    }

    #[test]
    fn bad_json_is_a_parse_error() {
        for line in ["{", "nope", r#"{"jsonrpc":"2.0",}"#] {
            let err = parse(line).unwrap_err();
            assert_eq!(err["error"]["code"], PARSE_ERROR, "{line}");
            assert_eq!(err["id"], Value::Null);
        }
    }

    #[test]
    fn bad_requests_are_invalid() {
        for line in [
            "[]",
            r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#,
            "42",
            r#"{"jsonrpc":"2.0","id":1}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":5}"#,
            r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
            r#"{"id":1,"method":"ping"}"#,
        ] {
            let err = parse(line).unwrap_err();
            assert_eq!(err["error"]["code"], INVALID_REQUEST, "{line}");
            assert_eq!(err["id"], Value::Null);
        }
    }

    #[test]
    fn response_shapes() {
        assert_eq!(response(json!(1), json!({})), json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
        assert_eq!(error_response(json!(2), INTERNAL_ERROR, "m"), json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -32603, "message": "m"}}));
    }
}

//! The MCP server: newline-delimited JSON-RPC 2.0 over stdin/stdout, synchronous (serde_json
//! only, no async runtime). Each `tools/call` goes dispatch → tool → encoder → reply → savings hook.
//!
//! ```text
//! mcp/
//!   mod.rs       serve: the read-dispatch-write loop
//!   protocol.rs  the JSON-RPC and MCP message shapes
//!   dispatch.rs  one request → its response
//! ```

pub mod dispatch;
pub mod protocol;

use std::io::{BufRead, Write};

use crate::Result;
use crate::ctx::Ctx;
use crate::tools::registry::Registry;

/// The MCP protocol version this server speaks when the client asks for one it doesn't know.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// Serve MCP on `input`/`output` until `input` ends.
pub fn serve(ctx: Ctx, input: impl BufRead, output: impl Write) -> Result<()> {
    serve_with(ctx, &Registry::all(), input, output)
}

/// [`serve`] with the tools in `registry`. Only protocol messages are written to `output`.
pub fn serve_with(mut ctx: Ctx, registry: &Registry, input: impl BufRead, mut output: impl Write) -> Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let (reply, booking) = match protocol::parse(&line) {
            Ok(req) => dispatch::handle_deferred(&mut ctx, registry, req),
            Err(error) => (Some(error), None),
        };
        if let Some(reply) = reply {
            let mut message = serde_json::to_string(&reply)?;
            message.push('\n');
            output.write_all(message.as_bytes())?;
            output.flush()?;
        }
        if let Some(booking) = booking {
            dispatch::book(&mut ctx, booking);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::dispatch::tests::{Echo, ctx};
    use crate::savings::{CallRecord, Credit, FileTokens, Ledger};
    use crate::{Error, Session};
    use serde_json::{Value, json};
    use std::io::Cursor;
    use std::sync::{Arc, Mutex};

    fn echo_registry() -> Registry {
        Registry::from_vec(vec![Box::new(Echo)])
    }

    #[test]
    fn serves_a_session() {
        let input = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "  ",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            "{bad",
            r#"{"jsonrpc":"2.0","id":"three","method":"tools/call","params":{"name":"echo"}}"#,
        ]
        .join("\n");
        let mut output = Vec::new();
        serve_with(ctx(), &echo_registry(), Cursor::new(input), &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.ends_with('\n'));
        let replies: Vec<Value> = output.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(replies.len(), 4);
        let ids: Vec<&Value> = replies.iter().map(|r| &r["id"]).collect();
        assert_eq!(ids, [&json!(1), &json!(2), &Value::Null, &json!("three")]);
        assert_eq!(replies[0]["result"]["serverInfo"]["name"], "nex-context");
        assert_eq!(replies[1]["result"]["tools"][0]["name"], "echo");
        assert_eq!(replies[2]["error"]["code"], protocol::PARSE_ERROR);
        assert_eq!(replies[3]["result"]["isError"], false);
    }

    /// Output that stays visible while the server holds it.
    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Notes how much had been written each time a call was booked.
    struct WrittenAtBooking {
        output: Shared,
        lengths: Arc<Mutex<Vec<usize>>>,
    }

    impl Ledger for WrittenAtBooking {
        fn record(&mut self, _session: &Session, _call: &CallRecord<'_>, _file_tokens: &FileTokens<'_>) -> Result<Credit> {
            self.lengths.lock().unwrap().push(self.output.0.lock().unwrap().len());
            Ok(Credit::default())
        }
    }

    #[test]
    fn the_reply_is_written_before_the_savings_are_booked() {
        let output = Shared::default();
        let lengths = Arc::new(Mutex::new(Vec::new()));
        let mut ctx = ctx();
        ctx.ledger = Box::new(WrittenAtBooking { output: output.clone(), lengths: lengths.clone() });
        let input = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"echo"}}"#;
        serve_with(ctx, &echo_registry(), Cursor::new(input), output.clone()).unwrap();
        let written = output.0.lock().unwrap().len();
        assert!(written > 0);
        assert_eq!(*lengths.lock().unwrap(), [written]);
    }

    #[test]
    fn io_errors_end_the_session() {
        let mut output = Vec::new();
        let result = serve_with(ctx(), &echo_registry(), Cursor::new(b"\xff\n"), &mut output);
        assert!(matches!(result, Err(Error::Io(_))));
        assert!(output.is_empty());
    }

    #[test]
    fn serve_ends_with_its_input() {
        let mut output = Vec::new();
        serve(ctx(), Cursor::new(""), &mut output).unwrap();
        assert!(output.is_empty());
    }
}

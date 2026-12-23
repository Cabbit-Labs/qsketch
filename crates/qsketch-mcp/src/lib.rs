//! qsketch's MCP server (`qsketch --mcp`, or the `qsketch-mcp` program): the Model Context Protocol over standard
//! input and output, a line a message (JSON-RPC 2.0), so that an agent can make a picture, look at it and refine it
//! with no window. It holds one document in memory (a [`Session`]) and edits it with `qsketch-core`'s own calls, the
//! same ones the window's tools make. `tools.rs` has the tools, `filters.rs` the filters and their limits, `render.rs`
//! the pictures an agent is given to look at, `guide.md` what an agent is told about them.
//!
//! The protocol's part here is small: `initialize`, `ping`, `tools/list`, `tools/call`. A tool that fails answers with
//! `isError` and a sentence that says what was wrong and what would be right, and leaves the document as it was.

mod filters;
mod render;
mod session;
mod tools;

use std::io::{BufRead, Write};

use serde_json::{json, Value};

pub use session::{Reply, Session};

/// The protocol versions this server speaks, newest first: the client's own when it is one of them.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub const GUIDE: &str = include_str!("guide.md");

/// What a client is told when it connects: the short of `guide.md` (its first section).
fn instructions() -> String {
    GUIDE.split("\n## ").next().unwrap_or(GUIDE).trim().to_string()
}

/// Serves until `input` ends.
pub fn serve(input: impl BufRead, mut output: impl Write) -> anyhow::Result<()> {
    let mut session = Session::default();
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let answers: Vec<Value> = batch.iter().filter_map(|m| handle(&mut session, m)).collect();
                (!answers.is_empty()).then_some(Value::Array(answers))
            }
            Ok(message) => handle(&mut session, &message),
            Err(e) => {
                let error = json!({"code": -32700, "message": format!("not JSON: {e}")});
                Some(json!({"jsonrpc": "2.0", "id": null, "error": error}))
            }
        };
        if let Some(answer) = answer {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// One message's answer; none for a notification.
pub fn handle(session: &mut Session, message: &Value) -> Option<Value> {
    // (a notification, or a client's answer to something: nothing is said back)
    let id = message.get("id").cloned()?;
    let method = message.get("method").and_then(Value::as_str)?;
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "qsketch", "title": "qSketch", "version": env!("CARGO_PKG_VERSION")},
                "instructions": instructions(),
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools::list()})),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            Ok(match session.call(name, &arguments) {
                Ok(reply) => {
                    let mut content = vec![json!({"type": "text", "text": reply.text})];
                    content.extend(reply.images.iter().map(|png| {
                        json!({"type": "image", "data": data_encoding::BASE64.encode(png), "mimeType": "image/png"})
                    }));
                    json!({"content": content, "isError": false})
                }
                Err(e) => json!({"content": [{"type": "text", "text": format!("{e:#}")}], "isError": true}),
            })
        }
        "resources/list" => Ok(json!({"resources": []})),
        "prompts/list" => Ok(json!({"prompts": []})),
        other => Err(json!({"code": -32601, "message": format!("no method {other}")})),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
    })
}

#[cfg(test)]
mod tests;

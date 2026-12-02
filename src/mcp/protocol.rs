//! JSON-RPC 2.0 messages of the Model Context Protocol.

use serde_json::{Value, json};

use super::Ui;
use super::tools;

/// Protocol revisions understood, newest first.
pub const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;

const INSTRUCTIONS: &str = "Editify is a video editor running on the user's computer; these tools \
control the open editor window live, and every change can be undone (the `undo` tool or Cmd/Ctrl+Z). \
Start with `get_project_state` to see the timeline: clips play one after another (magnetic timeline), \
while titles, picture-in-pictures (pips) and speech takes sit at timeline times. Times are in seconds. \
Items are addressed by the `id` values in the state (ids last for this session only). \
File paths must be absolute paths on the user's computer. \
Long jobs (subtitles, auto-cut, export, audio sync) run in the background: check them with `get_jobs` \
or wait with `wait_for_jobs`. Use `render_frame` to look at the result at a timeline time.";

pub fn response(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

pub fn error(id: &Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

/// What to do with a message without the editor's help.
pub enum Local {
    /// Send this back.
    Reply(Value),
    /// A notification or a response: nothing to send.
    Nothing,
    /// A tool call: needs the editor.
    ToolCall {
        id: Value,
        name: String,
        args: Value,
    },
}

/// Handles everything but tool calls (so `editify mcp` can answer the
/// handshake and the tool list before Editify is even open).
pub fn handle_local(msg: &Value) -> Local {
    let Some(obj) = msg.as_object() else {
        return Local::Reply(error(
            &Value::Null,
            INVALID_REQUEST,
            "expected a JSON object",
        ));
    };
    let method = obj.get("method").and_then(Value::as_str);
    let Some(id) = obj.get("id").cloned() else {
        return Local::Nothing; // a notification
    };
    let Some(method) = method else {
        // A response to something we never ask (we send no requests).
        return Local::Nothing;
    };
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    match method {
        "initialize" => {
            let asked = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(VERSIONS[0]);
            let version = VERSIONS
                .iter()
                .find(|v| **v == asked)
                .copied()
                .unwrap_or(VERSIONS[0]);
            Local::Reply(response(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {
                        "name": "editify",
                        "title": "Editify",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "instructions": INSTRUCTIONS,
                }),
            ))
        }
        "ping" => Local::Reply(response(&id, json!({}))),
        "tools/list" => Local::Reply(response(&id, json!({"tools": tools::list()}))),
        "resources/list" => Local::Reply(response(&id, json!({"resources": []}))),
        "resources/templates/list" => Local::Reply(response(&id, json!({"resourceTemplates": []}))),
        "prompts/list" => Local::Reply(response(&id, json!({"prompts": []}))),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Local::Reply(error(&id, INVALID_PARAMS, "missing tool name"));
            };
            let args = params
                .get("arguments")
                .cloned()
                .filter(|a| !a.is_null())
                .unwrap_or_else(|| json!({}));
            if !args.is_object() {
                return Local::Reply(error(&id, INVALID_PARAMS, "arguments must be an object"));
            }
            if !tools::exists(name) {
                return Local::Reply(error(&id, INVALID_PARAMS, format!("unknown tool: {name}")));
            }
            Local::ToolCall {
                id,
                name: name.into(),
                args,
            }
        }
        other => Local::Reply(error(
            &id,
            METHOD_NOT_FOUND,
            format!("method not found: {other}"),
        )),
    }
}

/// Handles one message (or a batch); `None` when nothing is sent back.
pub fn handle(msg: &Value, ui: &Ui) -> Option<Value> {
    if let Some(batch) = msg.as_array() {
        let replies: Vec<Value> = batch.iter().filter_map(|m| handle(m, ui)).collect();
        return (!replies.is_empty()).then_some(Value::Array(replies));
    }
    if msg.get("method").and_then(Value::as_str) == Some("initialize")
        && let Some(name) = msg
            .pointer("/params/clientInfo/name")
            .and_then(Value::as_str)
        && let Ok(mut c) = ui.activity.client.lock()
    {
        *c = Some(name.to_string());
    }
    match handle_local(msg) {
        Local::Reply(v) => Some(v),
        Local::Nothing => None,
        Local::ToolCall { id, name, args } => {
            if let Ok(mut last) = ui.activity.last.lock() {
                *last = Some((std::time::Instant::now(), name.clone()));
            }
            Some(response(&id, tools::call(&name, &args, ui)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(msg: Value) -> Value {
        match handle_local(&msg) {
            Local::Reply(v) => v,
            Local::Nothing => panic!("no reply"),
            Local::ToolCall { .. } => panic!("tool call"),
        }
    }

    #[test]
    fn initialize_negotiates_the_version() {
        let r = reply(json!({"jsonrpc":"2.0","id":1,"method":"initialize",
            "params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}));
        assert_eq!(r["id"], 1);
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(r["result"]["serverInfo"]["name"], "editify");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        // Unknown versions get the newest one.
        let r = reply(json!({"jsonrpc":"2.0","id":2,"method":"initialize",
            "params":{"protocolVersion":"1999-01-01"}}));
        assert_eq!(r["result"]["protocolVersion"], VERSIONS[0]);
    }

    #[test]
    fn tools_are_listed_with_schemas() {
        let r = reply(json!({"jsonrpc":"2.0","id":"a","method":"tools/list"}));
        let tools = r["result"]["tools"].as_array().unwrap();
        assert!(tools.len() > 30);
        let mut names = std::collections::HashSet::new();
        for t in tools {
            let name = t["name"].as_str().unwrap();
            assert!(names.insert(name.to_string()), "duplicate tool {name}");
            assert!(!t["description"].as_str().unwrap().is_empty());
            assert_eq!(t["inputSchema"]["type"], "object", "{name}");
        }
        assert!(names.contains("get_project_state"));
        assert!(names.contains("render_frame"));
    }

    #[test]
    fn notifications_get_no_reply_and_unknown_methods_an_error() {
        assert!(matches!(
            handle_local(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})),
            Local::Nothing
        ));
        let r = reply(json!({"jsonrpc":"2.0","id":3,"method":"nope"}));
        assert_eq!(r["error"]["code"], METHOD_NOT_FOUND);
        let r =
            reply(json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"nope"}}));
        assert_eq!(r["error"]["code"], INVALID_PARAMS);
        let r = reply(json!({"jsonrpc":"2.0","id":5,"method":"ping"}));
        assert_eq!(r["result"], json!({}));
    }

    #[test]
    fn tool_calls_are_passed_on() {
        match handle_local(&json!({"jsonrpc":"2.0","id":6,"method":"tools/call",
            "params":{"name":"get_project_state"}}))
        {
            Local::ToolCall { id, name, args } => {
                assert_eq!(id, 6);
                assert_eq!(name, "get_project_state");
                assert_eq!(args, json!({}));
            }
            _ => panic!("expected a tool call"),
        }
    }
}

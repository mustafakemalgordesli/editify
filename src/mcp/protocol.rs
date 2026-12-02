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
pub const RESOURCE_NOT_FOUND: i64 = -32002;

const INSTRUCTIONS: &str = "Editify is a video editor running on the user's computer; these tools \
control the open editor window live, and every change can be undone (the `undo` tool or Cmd/Ctrl+Z). \
Start with `get_project_state` to see the timeline: clips play one after another (magnetic timeline), \
while titles, picture-in-pictures (pips) and speech takes sit at timeline times. Times are in seconds. \
Items are addressed by the `id` values in the state (ids last for this session only). \
File paths must be absolute paths on the user's computer. \
Long jobs (subtitles, auto-cut, export, audio sync) run in the background: check them with `get_jobs` \
or wait with `wait_for_jobs`. Use `render_frame` to look at the result at a timeline time, and \
`preview_media` to look at footage before using it. `get_app_info` says whether a dialog in the window \
is waiting for the user (edits are refused until it's closed); `list_options` lists every accepted value. \
Ask the user before discarding their unsaved work, deleting many items or overwriting files. \
Read `get_editing_guide` (or the editify://guide resource) for the full workflow and common tasks.";

/// How to edit with these tools, for AI clients.
pub const GUIDE: &str = include_str!("guide.md");

/// Read-only views of the editor, as MCP resources.
const RESOURCES: &[(&str, &str, &str)] = &[
    (
        "editify://project/state",
        "Project state",
        "The open project: clips, titles, PiPs, speech takes, music, settings, selection and jobs (same as get_project_state).",
    ),
    (
        "editify://project/subtitles",
        "Subtitles",
        "All subtitles in timeline time.",
    ),
    (
        "editify://jobs",
        "Background jobs",
        "Export, subtitles, auto-cut and other running work.",
    ),
    (
        "editify://app",
        "Editify",
        "Version, settings, undo steps and any dialog waiting for the user.",
    ),
    (
        "editify://guide",
        "Editing guide",
        "How to edit with these tools: the timeline, a good workflow, common tasks and rules.",
    ),
];

fn resource_list() -> Value {
    RESOURCES
        .iter()
        .map(|(uri, name, desc)| {
            let mime = if *uri == "editify://guide" {
                "text/markdown"
            } else {
                "application/json"
            };
            json!({"uri": uri, "name": name, "title": name, "description": desc, "mimeType": mime})
        })
        .collect()
}

/// Reads a resource from the editor.
fn read_resource(uri: &str, ui: &Ui) -> anyhow::Result<Value> {
    let uri = uri.to_string();
    let v = ui.read(move |app| {
        Ok(match uri.as_str() {
            "editify://project/state" => super::state::project_state(app),
            "editify://project/subtitles" => app
                .project
                .timeline_captions()
                .into_iter()
                .map(|(s, e, t)| json!({"start": s, "end": e, "text": t}))
                .collect(),
            "editify://jobs" => super::state::jobs(app),
            "editify://app" => {
                let (undo, redo) = app.history.steps();
                json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "project_file": app.project_path,
                    "undo_steps": undo,
                    "redo_steps": redo,
                    "open_dialog": super::tools_extra::open_dialog(app),
                })
            }
            other => anyhow::bail!("unknown resource {other}"),
        })
    })?;
    Ok(v)
}

/// Ready-made requests for common jobs, as MCP prompts:
/// (name, title, description, arguments as (name, description, required)).
type PromptArg = (&'static str, &'static str, bool);
const PROMPTS: &[(&str, &str, &str, &[PromptArg])] = &[
    (
        "vertical_short",
        "Make a vertical short",
        "Turn footage into a 9:16 short with subtitles, a title and music.",
        &[
            (
                "files",
                "Absolute paths of the footage, separated by commas.",
                true,
            ),
            ("music", "Absolute path of a music file (optional).", false),
            ("title", "Text for the opening title (optional).", false),
        ],
    ),
    (
        "clean_up_talking_video",
        "Clean up a talking video",
        "Remove pauses and filler words, enhance the voice and add subtitles.",
        &[("file", "Absolute path of the video.", true)],
    ),
    (
        "review_edit",
        "Review the edit",
        "Look through the timeline and point out problems before exporting.",
        &[],
    ),
];

fn prompt_list() -> Value {
    PROMPTS
        .iter()
        .map(|(name, title, desc, args)| {
            json!({
                "name": name,
                "title": title,
                "description": desc,
                "arguments": args.iter().map(|(n, d, r)| json!({"name": n, "description": d, "required": r})).collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn prompt_text(name: &str, args: &Value) -> Option<String> {
    let arg = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string()
    };
    Some(match name {
        "vertical_short" => {
            let mut t = format!(
                "In Editify, make a vertical short from these files: {}.\n\
                 1. Look at the footage with preview_media and add the usable parts with add_to_timeline (role video).\n\
                 2. set_project_settings format Vertical (fill Blur if the footage is landscape).\n\
                 3. Trim weak parts (update_clip in_s/out_s, split, delete_item); keep it under 60 seconds.\n\
                 4. generate_captions, wait_for_jobs, then update_caption_style mode Highlight.\n",
                arg("files")
            );
            let music = arg("music");
            if !music.is_empty() {
                t += &format!("5. Add {music} with add_to_timeline role music and lower it with update_music.\n");
            }
            let title = arg("title");
            if !title.is_empty() {
                t += &format!("6. Add the title \"{title}\" at the start with add_title (a template from list_title_templates).\n");
            }
            t += "Finally check a few moments with render_frame and tell me what you did. Don't export unless I ask.";
            t
        }
        "clean_up_talking_video" => format!(
            "In Editify, clean up the talking video {}:\n\
             1. Add it with add_to_timeline (role video).\n\
             2. Turn on speech enhancement with update_clip (enhance: true).\n\
             3. Run auto_cut with remove_fillers true and wait_for_jobs.\n\
             4. generate_captions, wait_for_jobs, and fix obvious recognition mistakes with get_captions / edit_caption.\n\
             5. Check the result with render_frame and whats_at, then summarise what was removed.",
            arg("file")
        ),
        "review_edit" => "Review the open Editify project: read get_project_state and get_export_estimate,              look at the start, each cut and the end with render_frame, read the subtitles with get_captions,              and list problems (jump cuts, text off screen, typos, levels, things that block export) with              suggested fixes. Don't change anything yet."
            .to_string(),
        _ => return None,
    })
}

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
    /// Reading a resource: needs the editor.
    ReadResource { id: Value, uri: String },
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
                    "capabilities": {
                        "tools": {"listChanged": false},
                        "resources": {"listChanged": false, "subscribe": false},
                        "prompts": {"listChanged": false},
                    },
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
        "resources/list" => Local::Reply(response(&id, json!({"resources": resource_list()}))),
        "resources/read" => match params.get("uri").and_then(Value::as_str) {
            // Needs nothing from the editor, so it works before Editify is open.
            Some(uri @ "editify://guide") => Local::Reply(response(
                &id,
                json!({"contents": [{"uri": uri, "mimeType": "text/markdown", "text": GUIDE}]}),
            )),
            Some(uri) if RESOURCES.iter().any(|r| r.0 == uri) => Local::ReadResource {
                id,
                uri: uri.to_string(),
            },
            Some(uri) => Local::Reply(error(
                &id,
                RESOURCE_NOT_FOUND,
                format!("resource not found: {uri}"),
            )),
            None => Local::Reply(error(&id, INVALID_PARAMS, "missing uri")),
        },
        "resources/templates/list" => Local::Reply(response(&id, json!({"resourceTemplates": []}))),
        "prompts/list" => Local::Reply(response(&id, json!({"prompts": prompt_list()}))),
        "prompts/get" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or(Value::Null);
            match (
                PROMPTS.iter().find(|p| p.0 == name),
                prompt_text(name, &args),
            ) {
                (Some(p), Some(text)) => {
                    let missing: Vec<&str> =
                        p.3.iter()
                            .filter(|(n, _, req)| {
                                *req && args
                                    .get(n)
                                    .and_then(Value::as_str)
                                    .is_none_or(|v| v.trim().is_empty())
                            })
                            .map(|(n, ..)| *n)
                            .collect();
                    if missing.is_empty() {
                        Local::Reply(response(
                            &id,
                            json!({
                                "description": p.2,
                                "messages": [{"role": "user", "content": {"type": "text", "text": text}}],
                            }),
                        ))
                    } else {
                        Local::Reply(error(
                            &id,
                            INVALID_PARAMS,
                            format!("missing arguments: {}", missing.join(", ")),
                        ))
                    }
                }
                _ => Local::Reply(error(
                    &id,
                    INVALID_PARAMS,
                    format!("unknown prompt: {name}"),
                )),
            }
        }
        "logging/setLevel" => Local::Reply(response(&id, json!({}))),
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
        Local::ReadResource { id, uri } => Some(match read_resource(&uri, ui) {
            Ok(v) => response(
                &id,
                json!({"contents": [{
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": serde_json::to_string_pretty(&v).unwrap_or_default(),
                }]}),
            ),
            Err(e) => error(&id, INTERNAL_ERROR, format!("{e:#}")),
        }),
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
            Local::ToolCall { .. } | Local::ReadResource { .. } => panic!("needs the editor"),
        }
    }

    #[test]
    fn resources_and_prompts_are_listed() {
        let r = reply(json!({"jsonrpc":"2.0","id":1,"method":"resources/list"}));
        assert!(r["result"]["resources"].as_array().unwrap().len() >= 3);
        assert!(matches!(
            handle_local(
                &json!({"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":"editify://jobs"}})
            ),
            Local::ReadResource { .. }
        ));
        let r = reply(
            json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"editify://nope"}}),
        );
        assert_eq!(r["error"]["code"], RESOURCE_NOT_FOUND);
        let r = reply(json!({"jsonrpc":"2.0","id":4,"method":"prompts/list"}));
        assert_eq!(
            r["result"]["prompts"].as_array().unwrap().len(),
            PROMPTS.len()
        );
        let r = reply(json!({"jsonrpc":"2.0","id":5,"method":"prompts/get",
            "params":{"name":"clean_up_talking_video","arguments":{"file":"/v.mp4"}}}));
        let text = r["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap();
        assert!(text.contains("/v.mp4"));
        let r = reply(
            json!({"jsonrpc":"2.0","id":6,"method":"prompts/get","params":{"name":"vertical_short"}}),
        );
        assert_eq!(r["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn guide_is_served_locally_and_names_real_tools() {
        let r = reply(
            json!({"jsonrpc":"2.0","id":1,"method":"resources/read","params":{"uri":"editify://guide"}}),
        );
        assert_eq!(r["result"]["contents"][0]["text"], GUIDE);
        // Every `snake_case` name in the guide and instructions is a tool or a known field.
        let fields = ["in_s", "out_s", "discard_changes", "voiceover_duck"];
        for text in [GUIDE, INSTRUCTIONS] {
            for (i, word) in text.split('`').enumerate() {
                if i % 2 == 1
                    && word.contains('_')
                    && word.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                {
                    assert!(
                        tools::exists(word) || fields.contains(&word),
                        "unknown name `{word}`"
                    );
                }
            }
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

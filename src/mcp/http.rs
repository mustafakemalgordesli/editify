//! The Streamable HTTP transport: JSON-RPC over `POST /mcp` on 127.0.0.1,
//! answered with a single JSON response (no event streams).

use std::io::Read;
use std::sync::Arc;

use serde_json::Value;
use tiny_http::{Header, Request, Response, Server};

use super::Ui;
use super::protocol;

/// Largest request body accepted.
const MAX_BODY: u64 = 16 << 20;

pub fn serve(server: Arc<Server>, token: String, ui: Ui) {
    for req in server.incoming_requests() {
        let (token, ui) = (token.clone(), ui.clone());
        // Each request on its own thread: a long `wait_for_jobs` mustn't hold others up.
        let _ = std::thread::Builder::new()
            .name("mcp-request".into())
            .spawn(move || handle(req, &token, &ui));
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
}

fn header_value<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

/// Whether a host name (with or without a port) is this computer.
fn is_local_host(host: &str) -> bool {
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']')
            .next()
            .map(|h| format!("[{h}]"))
            .unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default().to_string()
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "[::1]"
    )
}

/// Browsers send an Origin; only pages served from this computer may call
/// (guards against DNS rebinding from a website).
fn origin_allowed(origin: Option<&str>) -> bool {
    match origin {
        None | Some("null") => origin.is_none(),
        Some(o) => o
            .strip_prefix("http://")
            .or_else(|| o.strip_prefix("https://"))
            .is_some_and(is_local_host),
    }
}

/// Compares without stopping at the first difference.
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// Checks a request's headers; the error is the HTTP status and message.
fn check(req: &Request, token: &str) -> Result<(), (u16, &'static str)> {
    let path = req.url().split('?').next().unwrap_or_default();
    if path != "/mcp" {
        return Err((404, "not found; the MCP endpoint is /mcp"));
    }
    if !header_value(req, "Host").is_some_and(is_local_host) {
        return Err((403, "forbidden host"));
    }
    if !origin_allowed(header_value(req, "Origin")) {
        return Err((403, "forbidden origin"));
    }
    let given = header_value(req, "Authorization")
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
        .map(str::trim);
    if !given.is_some_and(|g| same_secret(g, token)) {
        return Err((
            401,
            "missing or wrong token (Authorization: Bearer <token>)",
        ));
    }
    Ok(())
}

fn json_response(status: u16, body: &Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(serde_json::to_vec(body).unwrap_or_default())
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json"))
}

fn handle(mut req: Request, token: &str, ui: &Ui) {
    if let Err((status, msg)) = check(&req, token) {
        let _ = req.respond(Response::from_string(msg).with_status_code(status));
        return;
    }
    match req.method() {
        tiny_http::Method::Post => {}
        tiny_http::Method::Delete => {
            let _ = req.respond(Response::empty(200));
            return;
        }
        _ => {
            // No server-to-client event stream is offered.
            let _ = req.respond(
                Response::from_string("use POST")
                    .with_status_code(405)
                    .with_header(header("Allow", "POST, DELETE")),
            );
            return;
        }
    }
    let mut body = Vec::new();
    if req
        .as_reader()
        .take(MAX_BODY)
        .read_to_end(&mut body)
        .is_err()
    {
        let _ = req.respond(Response::empty(400));
        return;
    }
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            let err = protocol::error(&Value::Null, protocol::PARSE_ERROR, e.to_string());
            let _ = req.respond(json_response(400, &err));
            return;
        }
    };
    let initialize = msg.get("method").and_then(Value::as_str) == Some("initialize");
    match protocol::handle(&msg, ui) {
        None => {
            let _ = req.respond(Response::empty(202));
        }
        Some(reply) => {
            let mut resp = json_response(200, &reply);
            if initialize {
                resp = resp.with_header(header("Mcp-Session-Id", &super::new_token()[..32]));
            }
            let _ = req.respond(resp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_hosts_and_origins() {
        assert!(is_local_host("127.0.0.1:47160"));
        assert!(is_local_host("localhost"));
        assert!(is_local_host("[::1]:80"));
        assert!(!is_local_host("evil.example:47160"));
        assert!(!is_local_host("127.0.0.1.evil.example"));
        assert!(origin_allowed(None));
        assert!(origin_allowed(Some("http://localhost:3000")));
        assert!(!origin_allowed(Some("https://evil.example")));
        assert!(!origin_allowed(Some("null")));
    }

    #[test]
    fn secrets_compare_exactly() {
        assert!(same_secret("abc", "abc"));
        assert!(!same_secret("abc", "abd"));
        assert!(!same_secret("abc", "abcd"));
    }

    /// A server with no editor behind it still answers the handshake and
    /// turns away requests without the token.
    #[test]
    fn serves_over_http_with_a_token() {
        let (server, port) = super::super::bind(0).unwrap();
        let server = Arc::new(server);
        let (tx, _rx) = crossbeam_channel::unbounded();
        let ui = Ui {
            tx,
            ctx: eframe::egui::Context::default(),
            activity: Default::default(),
        };
        let s = server.clone();
        let t = std::thread::spawn(move || serve(s, "secret".into(), ui));
        let url = format!("http://127.0.0.1:{port}/mcp");
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let r = agent.post(&url).send(body).unwrap();
        assert_eq!(r.status(), 401);

        let mut r = agent
            .post(&url)
            .header("Authorization", "Bearer secret")
            .header("Content-Type", "application/json")
            .send(body)
            .unwrap();
        assert_eq!(r.status(), 200);
        let v: Value = serde_json::from_str(&r.body_mut().read_to_string().unwrap()).unwrap();
        assert_eq!(v["id"], 1);

        let r = agent
            .post(&url)
            .header("Authorization", "Bearer secret")
            .header("Origin", "https://evil.example")
            .send(body)
            .unwrap();
        assert_eq!(r.status(), 403);

        let r = agent
            .post(&url)
            .header("Authorization", "Bearer secret")
            .send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .unwrap();
        assert_eq!(r.status(), 202);

        server.unblock();
        t.join().unwrap();
    }
}

//! `editify mcp`: an MCP server on stdin/stdout for AI clients that launch
//! their servers as commands (Claude Desktop, Claude Code, Cursor…).
//!
//! The handshake and the tool list are answered right here; tool calls are
//! forwarded to the open editor's local HTTP server. If Editify isn't open,
//! the first tool call starts it with AI control on.

use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use serde_json::Value;

use super::protocol::{self, Local};
use super::{Discovery, read_discovery};

/// How long to wait for a freshly started editor.
const LAUNCH_WAIT: Duration = Duration::from_secs(40);

pub fn run(args: &[String]) -> Result<()> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        eprintln!(
            "Usage: editify mcp\n\nRuns an MCP server on stdin/stdout that controls the open \
             Editify window (starting Editify if needed). Add it to an AI client, e.g.:\n  \
             claude mcp add editify -- \"{}\" mcp",
            std::env::current_exe().unwrap_or_default().display()
        );
        return Ok(());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        // Tool calls like `wait_for_jobs` may take a while.
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .into();
    let mut conn: Option<Discovery> = None;
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Err(e) => Some(protocol::error(
                &Value::Null,
                protocol::PARSE_ERROR,
                e.to_string(),
            )),
            Ok(msg) => handle(&agent, &mut conn, &msg, &line),
        };
        if let Some(r) = reply {
            writeln!(out, "{r}")?;
            out.flush()?;
        }
    }
    Ok(())
}

fn handle(
    agent: &ureq::Agent,
    conn: &mut Option<Discovery>,
    msg: &Value,
    raw: &str,
) -> Option<Value> {
    // Batches (older protocol revisions) are simply forwarded whole.
    let local = if msg.is_array() {
        Local::ToolCall {
            id: Value::Null,
            name: String::new(),
            args: Value::Null,
        }
    } else {
        protocol::handle_local(msg)
    };
    match local {
        Local::Reply(v) => Some(v),
        Local::Nothing => None,
        Local::ToolCall { id, .. } | Local::ReadResource { id, .. } => {
            match forward(agent, conn, raw) {
                Ok(v) => v,
                Err(e) => Some(protocol::error(
                    &id,
                    protocol::INTERNAL_ERROR,
                    format!("{e:#}"),
                )),
            }
        }
    }
}

/// Sends a raw message to the editor; reconnects (or starts it) once.
fn forward(agent: &ureq::Agent, conn: &mut Option<Discovery>, raw: &str) -> Result<Option<Value>> {
    for attempt in 0..2 {
        if conn.is_none() {
            *conn = Some(connect()?);
        }
        let d = conn.as_ref().expect("just set");
        let (Some(port), Some(token)) = (d.port, d.token.as_deref()) else {
            *conn = None;
            bail!(off_message());
        };
        let sent = agent
            .post(format!("http://127.0.0.1:{port}/mcp"))
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .send(raw);
        match sent {
            Ok(mut r) if r.status() == 200 => {
                let body = r
                    .body_mut()
                    .with_config()
                    .limit(64 << 20)
                    .read_to_string()?;
                return Ok(Some(serde_json::from_str(&body)?));
            }
            Ok(r) if r.status() == 202 => return Ok(None),
            // A stale token (Editify restarted): read the file again.
            Ok(r) if r.status() == 401 && attempt == 0 => *conn = None,
            Ok(r) => bail!("Editify answered HTTP {}", r.status()),
            // Not listening any more (closed or turned off): look again.
            Err(_) if attempt == 0 => *conn = None,
            Err(e) => return Err(anyhow!("couldn't reach Editify: {e}")),
        }
    }
    bail!("couldn't reach Editify")
}

fn off_message() -> &'static str {
    "Editify is open but AI control is turned off. Ask the user to turn it on in Editify: \
     Project menu → AI control (MCP)."
}

fn reachable(d: &Discovery) -> bool {
    d.port.is_some_and(|p| {
        std::net::TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], p)),
            Duration::from_millis(500),
        )
        .is_ok()
    })
}

/// Finds the running editor, or starts one with AI control on.
fn connect() -> Result<Discovery> {
    if let Some(d) = read_discovery() {
        if reachable(&d) {
            return Ok(d);
        }
        if d.port.is_none() && process_alive(d.pid) {
            bail!(off_message());
        }
    }
    let exe = std::env::current_exe()?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--mcp")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // Its own process group, so it stays open when the AI client (and this
    // bridge) exits.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    let spawned = {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB)
            .spawn()
            // Not allowed to leave the client's job: start it inside.
            .or_else(|_| cmd.creation_flags(DETACHED_PROCESS).spawn())
    };
    #[cfg(not(windows))]
    let spawned = cmd.spawn();
    spawned.map_err(|e| anyhow!("couldn't start Editify: {e}"))?;
    let started = Instant::now();
    while started.elapsed() < LAUNCH_WAIT {
        std::thread::sleep(Duration::from_millis(250));
        if let Some(d) = read_discovery().filter(reachable) {
            return Ok(d);
        }
    }
    bail!("Editify was started but didn't turn on AI control in time")
}

/// Whether a process with this id is running.
fn process_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("tasklist")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string()))
    }
}

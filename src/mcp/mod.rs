//! AI remote control over the Model Context Protocol (MCP).
//!
//! While the editor runs with "AI control" on, a small HTTP server listens on
//! `127.0.0.1` (Streamable HTTP transport, JSON responses). AI clients that
//! speak stdio run `editify mcp` instead, which forwards to that server and
//! starts Editify if it isn't open ([`bridge`]).
//!
//! Requests are answered on server threads, but everything that touches the
//! project runs on the UI thread: a tool sends a closure over a channel, the
//! editor runs one per frame in [`EditorApp::drain_mcp`] and replies. So each
//! tool call that changes the project is exactly one undo step, and the
//! change shows on screen right away.

pub mod bridge;
mod http;
mod protocol;
mod render;
mod state;
mod tools;
mod tools_extra;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::EditorApp;
use crate::i18n::l;

/// Port tried first; the next free one is used if it's taken.
pub const DEFAULT_PORT: u16 = 47160;
/// How long a tool waits for the editor to run its step.
const UI_TIMEOUT: Duration = Duration::from_secs(60);

type Job = Box<dyn FnOnce(&mut EditorApp) -> Result<Value> + Send>;

/// A step for the UI thread and where its result goes.
pub(crate) struct Call {
    job: Job,
    /// Changes the project (refused while a dialog waits for the user).
    edit: bool,
    reply: Sender<Result<Value>>,
}

/// What the editor shows about AI activity.
#[derive(Default)]
pub(crate) struct Activity {
    /// When the last tool ran, and its name.
    pub last: Mutex<Option<(Instant, String)>>,
    /// The client named in the last `initialize`.
    pub client: Mutex<Option<String>>,
}

/// Runs steps on the UI thread, from any thread.
#[derive(Clone)]
pub(crate) struct Ui {
    tx: Sender<Call>,
    ctx: egui::Context,
    pub activity: Arc<Activity>,
}

impl Ui {
    /// Runs `f` on the UI thread without changing the project.
    pub fn read(
        &self,
        f: impl FnOnce(&mut EditorApp) -> Result<Value> + Send + 'static,
    ) -> Result<Value> {
        self.call(false, Box::new(f))
    }

    /// Runs `f` on the UI thread as one undoable edit.
    pub fn edit(
        &self,
        f: impl FnOnce(&mut EditorApp) -> Result<Value> + Send + 'static,
    ) -> Result<Value> {
        self.call(true, Box::new(f))
    }

    fn call(&self, edit: bool, job: Job) -> Result<Value> {
        let (reply, rx) = bounded(1);
        self.tx
            .send(Call { job, edit, reply })
            .map_err(|_| anyhow!("Editify is closing"))?;
        self.ctx.request_repaint();
        rx.recv_timeout(UI_TIMEOUT)
            .map_err(|_| anyhow!("the editor didn't respond in time"))?
    }
}

/// Where a running editor's server can be found: `<data dir>/Editify/mcp.json`.
/// `port` is `None` while Editify is open with AI control off.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Discovery {
    pub pid: u32,
    pub port: Option<u16>,
    pub token: Option<String>,
}

pub fn discovery_path() -> PathBuf {
    crate::autosave::data_dir().join("mcp.json")
}

pub fn read_discovery() -> Option<Discovery> {
    let s = std::fs::read_to_string(discovery_path()).ok()?;
    serde_json::from_str(&s).ok()
}

/// Notes this process in the discovery file (readable by the user only).
pub fn write_discovery(port: Option<u16>, token: Option<&str>) {
    let d = Discovery {
        pid: std::process::id(),
        port,
        token: token.map(String::from),
    };
    let path = discovery_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(json) = serde_json::to_string(&d) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    #[cfg(unix)]
    let written = {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .and_then(|mut f| f.write_all(json.as_bytes()))
    };
    #[cfg(not(unix))]
    let written = std::fs::write(&tmp, json);
    if written.is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Removes the discovery file if this process wrote it.
pub fn clear_discovery() {
    if read_discovery().is_some_and(|d| d.pid == std::process::id()) {
        let _ = std::fs::remove_file(discovery_path());
    }
}

/// A random secret for the HTTP server (64 hex digits).
fn new_token() -> String {
    use sha2::{Digest, Sha256};
    use std::hash::{BuildHasher, Hasher};
    let mut h = Sha256::new();
    #[cfg(unix)]
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let mut buf = [0u8; 32];
        if f.read_exact(&mut buf).is_ok() {
            h.update(buf);
        }
    }
    // `RandomState` keys come from the OS's random source.
    for i in 0..8u64 {
        let mut x = std::collections::hash_map::RandomState::new().build_hasher();
        x.write_u64(i);
        h.update(x.finish().to_le_bytes());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    h.update(now.as_nanos().to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The running server. Dropping it stops the server.
pub struct Handle {
    pub port: u16,
    pub token: String,
    rx: Receiver<Call>,
    server: Arc<tiny_http::Server>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub(crate) activity: Arc<Activity>,
}

impl Handle {
    /// Starts listening on `127.0.0.1`, from `port` up to the next free one.
    pub fn start(ctx: egui::Context, port: u16) -> Result<Self> {
        let (server, port) = bind(port)?;
        let server = Arc::new(server);
        let token = new_token();
        let (tx, rx) = unbounded();
        let activity = Arc::new(Activity::default());
        let ui = Ui {
            tx,
            ctx,
            activity: activity.clone(),
        };
        let (s, t) = (server.clone(), token.clone());
        let thread = std::thread::Builder::new()
            .name("mcp-server".into())
            .spawn(move || http::serve(s, t, ui))?;
        write_discovery(Some(port), Some(&token));
        crate::logs::info(&format!("AI control (MCP) listening on 127.0.0.1:{port}"));
        Ok(Self {
            port,
            token,
            rx,
            server,
            thread: Some(thread),
            activity,
        })
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        write_discovery(None, None);
        crate::logs::info("AI control (MCP) stopped");
    }
}

fn bind(port: u16) -> Result<(tiny_http::Server, u16)> {
    let mut last = None;
    for p in port..port.saturating_add(20) {
        match tiny_http::Server::http(("127.0.0.1", p)) {
            Ok(s) => {
                let actual = s.server_addr().to_ip().map_or(p, |a| a.port());
                return Ok((s, actual));
            }
            Err(e) => last = Some(e),
        }
        if port == 0 {
            break;
        }
    }
    Err(anyhow!(
        "{}: {}",
        l("Port açılamadı", "Couldn't open a port"),
        last.map(|e| e.to_string()).unwrap_or_default()
    ))
}

impl EditorApp {
    /// Turns the server on or off (and remembers the choice when `save`).
    pub(crate) fn set_mcp(&mut self, on: bool, save: bool) {
        if save {
            self.settings.mcp_enabled = on;
            self.settings.save();
        }
        if on == self.mcp.is_some() {
            return;
        }
        if on {
            match Handle::start(self.ctx.clone(), self.settings.mcp_port) {
                Ok(h) => {
                    self.info(t!(
                        "Yapay zekâ kontrolü açık: {}",
                        "AI control is on: {}",
                        h.url()
                    ));
                    self.mcp = Some(h);
                }
                Err(e) => self.error(t!(
                    "Yapay zekâ kontrolü başlatılamadı: {e:#}",
                    "Couldn't start AI control: {e:#}"
                )),
            }
        } else {
            self.mcp = None;
            self.info(l("Yapay zekâ kontrolü kapalı", "AI control is off"));
        }
    }

    /// Why edits can't be made right now (a dialog is waiting for the user).
    fn blocking_dialog(&self) -> Option<&'static str> {
        (self.confirm.is_some()
            || self.relink.is_some()
            || self.recovery_offer.is_some()
            || self.audio_choice.is_some()
            || self.file_confirm.is_some())
        .then_some(
            "Editify is waiting for the user to answer a dialog in its window \
             (get_app_info shows which). A \"files not found\" dialog can be answered \
             with relink_media; otherwise ask the user to close it, then try again",
        )
    }

    /// Runs the next waiting tool step (one per frame, so each edit is its
    /// own undo step). Returns whether it was an edit.
    pub(crate) fn drain_mcp(&mut self) -> bool {
        let Some(call) = self.mcp.as_ref().and_then(|h| h.rx.try_recv().ok()) else {
            return false;
        };
        let edit = call.edit;
        let result = match (call.edit, self.blocking_dialog()) {
            (true, Some(why)) => Err(anyhow!(why)),
            _ => {
                let before = call
                    .edit
                    .then(|| (self.project.snapshot(), self.project.revision));
                let job = call.job;
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(self)))
                    .unwrap_or_else(|_| Err(anyhow!("internal error while running the tool")));
                // Make sure the change is recorded as an undo step.
                if let Some((snap, rev)) = before
                    && self.project.revision == rev
                    && !crate::history::same_edits(&snap, &self.project.snapshot())
                {
                    self.project.touch();
                }
                r
            }
        };
        let _ = call.reply.send(result);
        if self.mcp.as_ref().is_some_and(|h| !h.rx.is_empty()) {
            self.ctx.request_repaint();
        }
        edit
    }

    /// The tool an AI client ran in the last few seconds, if any.
    pub(crate) fn mcp_recent_tool(&self) -> Option<String> {
        let h = self.mcp.as_ref()?;
        let last = h.activity.last.lock().ok()?.clone()?;
        (last.0.elapsed() < Duration::from_secs(3)).then_some(last.1)
    }
}

use std::env;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::{Arc, Mutex};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use memc::protocol::SampleTargets;
use memc::{ALLOC_LIB_PATH, LINKED_LIST_TARGET_PATH, SAMPLE_TARGET_PATH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::TcpListener;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

const RESET_REQUEST_ID: u64 = u64::MAX;

struct BackendProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
    stderr_task: tokio::task::JoinHandle<()>,
}

impl BackendProcess {
    fn spawn(backend_cmd: &Path) -> std::io::Result<Self> {
        let mut child = Command::new(backend_cmd)
            .env_remove("DEBUGINFOD_URLS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;

        let stdin = child.stdin.take().ok_or_else(|| {
            std::io::Error::other("failed to capture backend stdin")
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            std::io::Error::other("failed to capture backend stdout")
        })?;
        let stderr = child.stderr.take().ok_or_else(|| {
            std::io::Error::other("failed to capture backend stderr")
        })?;

        let stderr_task = tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                eprintln!("[memc stderr] {line}");
            }
        });

        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout).lines(),
            stderr_task,
        })
    }

    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Kill any active inferior and drain stdout back to a clean idle state so
    /// this warm `memc` process can be reused by the next WebSocket client.
    async fn reset(&mut self) -> bool {
        if !self.is_alive() {
            return false;
        }
        let req = format!("{{\"id\":{RESET_REQUEST_ID},\"cmd\":\"kill\"}}\n");
        if self.stdin.write_all(req.as_bytes()).await.is_err()
            || self.stdin.flush().await.is_err()
        {
            return false;
        }
        let marker = format!("\"id\":{RESET_REQUEST_ID}");
        while let Ok(Some(line)) = self.stdout.next_line().await {
            if line.contains(&marker) {
                return true;
            }
        }
        false
    }
}

impl Drop for BackendProcess {
    fn drop(&mut self) {
        self.stderr_task.abort();
    }
}

struct AppState {
    backend_cmd: PathBuf,
    warm_backend: Mutex<Option<BackendProcess>>,
}

impl AppState {
    fn prewarm(&self) {
        let needs_spawn = self
            .warm_backend
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none();
        if !needs_spawn {
            return;
        }
        match BackendProcess::spawn(&self.backend_cmd) {
            Ok(backend) => {
                let mut slot =
                    self.warm_backend.lock().unwrap_or_else(|e| e.into_inner());
                if slot.is_none() {
                    *slot = Some(backend);
                }
            }
            Err(err) => {
                eprintln!("[memc-ws] failed to pre-warm backend: {err}");
            }
        }
    }

    fn take_or_spawn_backend(&self) -> std::io::Result<(BackendProcess, bool)> {
        if let Some(mut backend) = self
            .warm_backend
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            && backend.is_alive()
        {
            return Ok((backend, true));
        }
        Ok((BackendProcess::spawn(&self.backend_cmd)?, false))
    }

    fn return_warm_backend(&self, backend: BackendProcess) {
        let mut slot =
            self.warm_backend.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(backend);
        }
    }
}

fn default_backend_path() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("memc")))
        .unwrap_or_else(|| PathBuf::from("memc"))
}

fn parse_args() -> Result<Option<(SocketAddr, PathBuf)>, String> {
    let mut addr: SocketAddr = env::var("MEMC_WS_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:9001".to_string())
        .parse()
        .map_err(|err| format!("invalid bind address: {err}"))?;
    let mut backend_cmd = default_backend_path();

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!(
                    "Usage: memc-ws [--addr <ip:port>] [--backend <path>]\n\n\
                     WebSocket bridge spawning the `memc` JSON-RPC backend per client.\n\
                     Defaults: --addr 127.0.0.1:9001, sibling `memc` binary."
                );
                return Ok(None);
            }
            "--addr" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--addr requires <ip:port>".to_string())?;
                addr = raw
                    .parse()
                    .map_err(|err| format!("invalid address '{raw}': {err}"))?;
            }
            "--backend" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--backend requires a path".to_string())?;
                backend_cmd = PathBuf::from(raw);
            }
            other => return Err(format!("unknown option '{other}'")),
        }
    }

    Ok(Some((addr, backend_cmd)))
}

async fn api_targets() -> Json<SampleTargets> {
    Json(SampleTargets {
        sample: SAMPLE_TARGET_PATH.to_string(),
        linked_list: LINKED_LIST_TARGET_PATH.to_string(),
        alloc_lib: ALLOC_LIB_PATH.to_string(),
    })
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(mut socket: WebSocket, state: Arc<AppState>) {
    let (mut backend, reused) = match state.take_or_spawn_backend() {
        Ok(pair) => pair,
        Err(err) => {
            eprintln!("[memc-ws] failed to spawn backend: {err}");
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
    };
    if reused {
        eprintln!("[memc-ws] client connected (reusing warm backend)");
    } else {
        eprintln!(
            "[memc-ws] client connected (spawning {})",
            state.backend_cmd.display()
        );
    }

    let mut backend_exited = false;
    loop {
        tokio::select! {
            line_res = backend.stdout.next_line() => {
                match line_res {
                    Ok(Some(line)) => {
                        if line.trim().is_empty() {
                            continue;
                        }
                        if socket.send(Message::Text(line.into())).await.is_err() {
                            break;
                        }
                    }
                    Ok(None) | Err(_) => {
                        backend_exited = true;
                        break;
                    }
                }
            }
            ws_msg = socket.recv() => {
                match ws_msg {
                    Some(Ok(Message::Text(text))) => {
                        if backend.stdin.write_all(text.as_bytes()).await.is_err()
                            || backend.stdin.write_all(b"\n").await.is_err()
                            || backend.stdin.flush().await.is_err()
                        {
                            backend_exited = true;
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                }
            }
        }
    }

    if !backend_exited && backend.reset().await {
        state.return_warm_backend(backend);
        eprintln!("[memc-ws] client disconnected (kept warm backend)");
    } else {
        drop(backend);
        state.prewarm();
        eprintln!("[memc-ws] client disconnected (pre-warming fresh backend)");
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let (addr, backend_cmd) = match parse_args() {
        Ok(Some(cfg)) => cfg,
        Ok(None) => return ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let state = Arc::new(AppState {
        backend_cmd,
        warm_backend: Mutex::new(None),
    });
    state.prewarm();

    let app = Router::new()
        .route("/ws", get(ws_handler))
        .route("/api/targets", get(api_targets))
        .with_state(state);

    let listener = match TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("error: failed to bind {addr}: {err}");
            return ExitCode::FAILURE;
        }
    };

    eprintln!(
        "memc-ws listening on http://{addr} (WebSocket at ws://{addr}/ws)"
    );
    if let Err(err) = axum::serve(listener, app).await {
        eprintln!("error: server failed: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{ExitCode, Stdio};
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use memc::protocol::SampleTargets;
use memc::{ALLOC_LIB_PATH, LINKED_LIST_TARGET_PATH, SAMPLE_TARGET_PATH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::Command;

struct AppState {
    backend_cmd: PathBuf,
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
    eprintln!(
        "[memc-ws] client connected, spawning {}",
        state.backend_cmd.display()
    );

    let mut child = match Command::new(&state.backend_cmd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            eprintln!("[memc-ws] failed to spawn backend: {err}");
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
    };

    let Some(mut backend_in) = child.stdin.take() else {
        return;
    };
    let Some(backend_out) = child.stdout.take() else {
        return;
    };
    let Some(backend_err) = child.stderr.take() else {
        return;
    };

    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(backend_err).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            eprintln!("[memc stderr] {line}");
        }
    });

    let mut stdout_lines = BufReader::new(backend_out).lines();

    loop {
        tokio::select! {
            line_res = stdout_lines.next_line() => {
                match line_res {
                    Ok(Some(line)) => {
                        if line.trim().is_empty() {
                            continue;
                        }
                        if socket.send(Message::Text(line.into())).await.is_err() {
                            break;
                        }
                    }
                    Ok(None) | Err(_) => break,
                }
            }
            ws_msg = socket.recv() => {
                match ws_msg {
                    Some(Ok(Message::Text(text))) => {
                        if backend_in.write_all(text.as_bytes()).await.is_err()
                            || backend_in.write_all(b"\n").await.is_err()
                            || backend_in.flush().await.is_err()
                        {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                }
            }
        }
    }

    drop(backend_in);
    let _ = child.kill().await;
    stderr_task.abort();
    eprintln!("[memc-ws] client disconnected");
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

    let state = Arc::new(AppState { backend_cmd });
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

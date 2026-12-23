use futures::channel::mpsc::{self, UnboundedSender};
use futures::{SinkExt, StreamExt};
use gloo_net::websocket::futures::WebSocket;
use gloo_net::websocket::Message;
use leptos::prelude::*;
use memc_protocol::{Command, Request, ServerMessage};
use wasm_bindgen_futures::spawn_local;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Connected,
    Disconnected,
    Error(String),
}

/// Thin client transport handle for sending JSON-RPC [`Command`]s to the backend.
///
/// Currently backed by WebSocket (`ws://<host>/ws`). When targeting a VS Code
/// Webview later, add an alternative constructor backed by
/// `acquireVsCodeApi().postMessage(...)` + `window` `"message"` events without
/// changing any UI components.
#[derive(Clone, Copy)]
pub struct Transport {
    pub state: ReadSignal<ConnectionState>,
    tx: StoredValue<Option<UnboundedSender<String>>>,
    next_id: RwSignal<u64>,
}

impl Transport {
    pub fn connect_websocket<F>(url: String, on_message: F) -> Self
    where
        F: Fn(ServerMessage) + 'static,
    {
        let (state, set_state) = signal(ConnectionState::Connecting);
        let tx_store = StoredValue::new(None::<UnboundedSender<String>>);
        let next_id = RwSignal::new(1u64);

        match WebSocket::open(&url) {
            Ok(ws) => {
                let (mut ws_write, mut ws_read) = ws.split();
                let (out_tx, mut out_rx) = mpsc::unbounded::<String>();
                tx_store.set_value(Some(out_tx));
                set_state.set(ConnectionState::Connected);

                spawn_local(async move {
                    while let Some(payload) = out_rx.next().await {
                        if ws_write.send(Message::Text(payload)).await.is_err()
                        {
                            break;
                        }
                    }
                });

                spawn_local(async move {
                    while let Some(item) = ws_read.next().await {
                        match item {
                            Ok(Message::Text(text)) => {
                                match serde_json::from_str::<ServerMessage>(
                                    &text,
                                ) {
                                    Ok(msg) => on_message(msg),
                                    Err(err) => on_message(
                                        ServerMessage::Error {
                                            message: format!(
                                                "protocol parse error: {err} (raw: {text})"
                                            ),
                                        },
                                    ),
                                }
                            }
                            Ok(Message::Bytes(_)) => {}
                            Err(err) => {
                                set_state.set(ConnectionState::Error(
                                    err.to_string(),
                                ));
                                return;
                            }
                        }
                    }
                    set_state.set(ConnectionState::Disconnected);
                });
            }
            Err(err) => {
                set_state.set(ConnectionState::Error(err.to_string()));
            }
        }

        Self {
            state,
            tx: tx_store,
            next_id,
        }
    }

    pub fn send(&self, cmd: Command) -> Result<u64, String> {
        let id = self.next_id.get_untracked();
        self.next_id.set(id + 1);

        let req = Request { id, cmd };
        let json = serde_json::to_string(&req)
            .map_err(|err| format!("failed to serialize request: {err}"))?;

        self.tx.with_value(|maybe_tx| {
            let Some(tx) = maybe_tx else {
                return Err("transport is not connected".to_string());
            };
            tx.unbounded_send(json)
                .map_err(|err| format!("failed to send request: {err}"))
        })?;

        Ok(id)
    }
}

pub fn default_ws_url() -> String {
    let Some(window) = web_sys::window() else {
        return "ws://127.0.0.1:9001/ws".to_string();
    };
    let loc = window.location();
    let proto = if loc.protocol().ok().as_deref() == Some("https:") {
        "wss"
    } else {
        "ws"
    };
    let host = loc
        .host()
        .ok()
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "127.0.0.1:9001".to_string());
    format!("{proto}://{host}/ws")
}

mod transport;

use gloo_net::http::Request as HttpRequest;
use leptos::prelude::*;
use memc_protocol::{Command, SampleTargets};
use wasm_bindgen_futures::spawn_local;

use crate::transport::{default_ws_url, ConnectionState, Transport};

#[component]
fn App() -> impl IntoView {
    let (messages, set_messages) = signal(Vec::<String>::new());
    let (targets, set_targets) = signal(None::<SampleTargets>);

    let push_log = move |line: String| {
        set_messages.update(|log| log.push(line));
    };

    let transport =
        Transport::connect_websocket(default_ws_url(), move |msg| {
            let formatted = serde_json::to_string_pretty(&msg)
                .unwrap_or_else(|_| format!("{msg:?}"));
            push_log(format!("<- {formatted}"));
        });

    // Fetch built-in sample target paths from `memc-ws` (`GET /api/targets`).
    spawn_local(async move {
        if let Ok(resp) = HttpRequest::get("/api/targets").send().await
            && let Ok(parsed) = resp.json::<SampleTargets>().await
        {
            set_targets.set(Some(parsed));
        }
    });

    let send_cmd = move |cmd: Command| {
        let label = format!("{cmd:?}");
        match transport.send(cmd) {
            Ok(id) => push_log(format!("-> [#{id}] {label}")),
            Err(err) => push_log(format!("!! send error: {err}")),
        }
    };

    let is_connected =
        move || matches!(transport.state.get(), ConnectionState::Connected);

    let launch_linked_list = move |_| {
        let Some(t) = targets.get() else {
            push_log("!! sample targets not loaded from /api/targets".into());
            return;
        };
        send_cmd(Command::Launch {
            executable: t.linked_list,
            args: Vec::new(),
            preload: Some(t.alloc_lib),
            breakpoints: Vec::new(),
        });
    };

    view! {
        <header>
            <strong>"memc"</strong>
            <span>
                {move || match transport.state.get() {
                    ConnectionState::Connecting => view! { <span>"connecting..."</span> }.into_any(),
                    ConnectionState::Connected => view! { <span class="status-ok">"connected"</span> }.into_any(),
                    ConnectionState::Disconnected => view! { <span class="status-err">"disconnected"</span> }.into_any(),
                    ConnectionState::Error(err) => view! { <span class="status-err">{format!("error: {err}")}</span> }.into_any(),
                }}
            </span>
        </header>

        <div class="controls">
            <button
                disabled=move || !is_connected() || targets.get().is_none()
                on:click=launch_linked_list
            >
                "Launch linked_list"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| send_cmd(Command::GetSourceLocation)
            >
                "Location"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| send_cmd(Command::StepOver)
            >
                "Step Over"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| send_cmd(Command::Snapshot { max_pointees: None })
            >
                "Snapshot"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| send_cmd(Command::Continue)
            >
                "Continue"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| send_cmd(Command::Kill)
            >
                "Kill"
            </button>
            <button on:click=move |_| set_messages.set(Vec::new())>
                "Clear Log"
            </button>
        </div>

        <pre class="log">
            {move || {
                let log = messages.get();
                if log.is_empty() {
                    "Ready. Start `cargo run --bin memc-ws` and click \"Launch linked_list\" to verify JSON-RPC over WebSocket.".to_string()
                } else {
                    log.join("\n\n")
                }
            }}
        </pre>
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}

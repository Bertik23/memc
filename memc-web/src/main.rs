mod arrows;
mod memory_view;
mod source_view;
mod transport;

use std::collections::{HashMap, HashSet};

use gloo_net::http::Request as HttpRequest;
use leptos::prelude::*;
use memc_protocol::{
    Address, BreakpointSpec, Command, MemorySnapshot, SampleTargets,
    SourceLocation,
};
use wasm_bindgen_futures::spawn_local;

use crate::memory_view::MemoryView;
use crate::source_view::SourceView;
use crate::transport::{default_ws_url, ConnectionState, Transport};

#[component]
fn App() -> impl IntoView {
    let (messages, set_messages) = signal(Vec::<String>::new());
    let (targets, set_targets) = signal(None::<SampleTargets>);

    let push_log = move |line: String| {
        set_messages.update(|log| log.push(line));
    };

    // Signals
    let (snapshot, set_snapshot) = signal(None::<MemorySnapshot>);
    let (location, set_location) = signal(None::<SourceLocation>);
    let (sources, set_sources) = signal(HashMap::<String, String>::new());
    let (breakpoints, set_breakpoints) =
        signal(HashSet::<(String, u32)>::new());
    let (hovered_addr, set_hovered_addr) = signal(None::<Address>);

    let transport =
        Transport::connect_websocket(default_ws_url(), move |msg| {
            let formatted = serde_json::to_string_pretty(&msg)
                .unwrap_or_else(|_| format!("{msg:?}"));
            push_log(format!("<- {formatted}"));
            if let memc_protocol::ServerMessage::Response { body: resp, .. } =
                &msg
                && let memc_protocol::ResponseBody::Ok { data: resp, .. } = resp
            {
                match resp {
                    memc_protocol::ResponseData::Snapshot { snapshot } => {
                        set_snapshot.set(Some(snapshot.clone()));
                    }
                    memc_protocol::ResponseData::SourceLocation {
                        location,
                    } => {
                        set_location.set(location.clone());
                    }
                    memc_protocol::ResponseData::SourceCode {
                        path,
                        content,
                    } => {
                        set_sources.update(|map| {
                            map.insert(path.clone(), content.clone());
                        });
                    }
                    _ => {}
                }
            }
        });

    // Auto-fetch source files the first time we stop in a given file path.
    Effect::new(move |_| {
        if let Some(loc) = location.get() {
            let cached = sources.with_untracked(|m| m.contains_key(&loc.file));
            if !cached {
                let _ = transport.send(Command::ReadSource { path: loc.file });
            }
        }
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

    let send_cmd_with_reload = move |cmd: Command| {
        send_cmd(cmd);
        send_cmd(Command::Snapshot { max_pointees: None });
        send_cmd(Command::GetSourceLocation);
    };

    let is_connected =
        move || matches!(transport.state.get(), ConnectionState::Connected);

    let launch_sample = move |_| {
        let Some(t) = targets.get() else {
            push_log("!! sample targets not loaded from /api/targets".into());
            return;
        };
        send_cmd_with_reload(Command::Launch {
            executable: t.sample,
            args: Vec::new(),
            preload: Some(t.alloc_lib),
            breakpoints: Vec::new(),
        });
    };

    let launch_linked_list = move |_| {
        let Some(t) = targets.get() else {
            push_log("!! sample targets not loaded from /api/targets".into());
            return;
        };
        send_cmd_with_reload(Command::Launch {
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
            <span class="location-badge">
                {move || match location.get() {
                    Some(loc) => {
                        let name = loc.file.rsplit('/').next().unwrap_or(&loc.file);
                        format!("{name}:{}", loc.line)
                    }
                    None => String::new(),
                }}
            </span>
        </header>

        <div class="controls">
            <button
                disabled=move || !is_connected() || targets.get().is_none()
                on:click=launch_sample
            >
                "Launch sample"
            </button>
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
                on:click=move |_| send_cmd_with_reload(Command::StepOver)
            >
                "Next (Step Over)"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| send_cmd_with_reload(Command::StepInto)
            >
                "Step Into"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| send_cmd_with_reload(Command::StepOut)
            >
                "Step Out"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| send_cmd(Command::Snapshot { max_pointees: None })
            >
                "Snapshot"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| send_cmd_with_reload(Command::Continue)
            >
                "Continue"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| {
                    send_cmd(Command::Kill);
                    set_snapshot.set(None);
                    set_location.set(None);
                    set_breakpoints.set(HashSet::new());
                }
            >
                "Kill"
            </button>
            <button
                disabled=move || !is_connected()
                on:click=move |_| send_cmd(Command::Shutdown)
            >
                "Shutdown"
            </button>
            <button on:click=move |_| set_messages.set(Vec::new())>
                "Clear Log"
            </button>
        </div>

        <div class="workspace">
            <SourceView
                location=location
                sources=sources
                breakpoints=breakpoints
                on_set_breakpoint=move |file, line| {
                    set_breakpoints.update(|bps| {
                        bps.insert((file.clone(), line));
                    });
                    send_cmd(Command::SetBreakpoint {
                        spec: BreakpointSpec::Location { file, line },
                    });
                }
            />
            <MemoryView
                snapshot=snapshot
                hovered_addr=hovered_addr
                set_hovered_addr=set_hovered_addr
            />
        </div>

        <details class="log-panel">
            <summary>"Wire Log"</summary>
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
        </details>
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}

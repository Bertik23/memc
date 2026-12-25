use leptos::html;
use leptos::prelude::*;
use memc_protocol::{
    Address, AllocStatus, HeapBlock, MemorySnapshot, StackFrame, Value,
    Variable,
};

use crate::arrows::ArrowOverlay;

#[component]
pub fn MemoryView(
    snapshot: ReadSignal<Option<MemorySnapshot>>,
    hovered_addr: ReadSignal<Option<Address>>,
    set_hovered_addr: WriteSignal<Option<Address>>,
) -> impl IntoView {
    let (show_system_frames, set_show_system_frames) = signal(false);
    let stage_ref = NodeRef::<html::Div>::new();

    view! {
        <section class="memory-section">
            <div class="memory-toolbar">
                <label class="toggle">
                    <input
                        type="checkbox"
                        prop:checked=move || show_system_frames.get()
                        on:change=move |ev| {
                            set_show_system_frames.set(event_target_checked(&ev));
                        }
                    />
                    " Show system frames (libc / _start)"
                </label>
            </div>

            <div class="stage-wrap" node_ref=stage_ref>
                {move || match snapshot.get() {
                    None => view! {
                        <div class="empty-state">
                            "No snapshot yet — launch a target to inspect stack and heap."
                        </div>
                    }.into_any(),
                    Some(snap) => {
                        let include_sys = show_system_frames.get();
                        let frames: Vec<(usize, StackFrame)> = snap
                            .frames
                            .into_iter()
                            .enumerate()
                            .filter(|(_, f)| include_sys || f.file.is_some())
                            .collect();
                        let heap_blocks: Vec<HeapBlock> =
                            snap.heap.into_values().collect();
                        let truncated = snap.truncated;

                        view! {
                            <div class="stage">
                                <div class="column">
                                    <h3>{format!("Stack ({})", frames.len())}</h3>
                                    {frames
                                        .into_iter()
                                        .map(|(idx, frame)| {
                                            view! {
                                                <FrameCard
                                                    index=idx
                                                    frame=frame
                                                    hovered_addr=hovered_addr
                                                    set_hovered_addr=set_hovered_addr
                                                />
                                            }
                                        })
                                        .collect_view()}
                                </div>

                                <div class="column">
                                    <h3>
                                        {format!(
                                            "Heap ({}{})",
                                            heap_blocks.len(),
                                            if truncated { ", truncated" } else { "" }
                                        )}
                                    </h3>
                                    {if heap_blocks.is_empty() {
                                        view! {
                                            <div class="empty-state">"No heap objects"</div>
                                        }.into_any()
                                    } else {
                                        heap_blocks
                                            .into_iter()
                                            .map(|block| {
                                                view! {
                                                    <HeapCard
                                                        block=block
                                                        hovered_addr=hovered_addr
                                                        set_hovered_addr=set_hovered_addr
                                                    />
                                                }
                                            })
                                            .collect_view()
                                            .into_any()
                                    }}
                                </div>
                            </div>
                        }.into_any()
                    }
                }}
                <ArrowOverlay
                    stage_ref=stage_ref
                    snapshot=snapshot
                    show_system_frames=show_system_frames
                    hovered_addr=hovered_addr
                />
            </div>
        </section>
    }
}

#[component]
fn FrameCard(
    index: usize,
    frame: StackFrame,
    hovered_addr: ReadSignal<Option<Address>>,
    set_hovered_addr: WriteSignal<Option<Address>>,
) -> impl IntoView {
    let loc = match (&frame.file, frame.line) {
        (Some(f), Some(l)) => {
            let short = f.rsplit('/').next().unwrap_or(f);
            format!("{short}:{l}")
        }
        (Some(f), None) => f.rsplit('/').next().unwrap_or(f).to_string(),
        _ => "<no debug info>".to_string(),
    };

    view! {
        <div class="card">
            <div class="card-header">
                <span class="card-title">{format!("#{index} {}", frame.function)}</span>
                <span class="muted">{loc}</span>
            </div>
            <div class="card-meta muted">
                {format!("sp={}  fp={}  pc={}", frame.sp, frame.fp, frame.pc)}
            </div>
            <div class="card-body">
                {if frame.variables.is_empty() {
                    view! { <div class="muted">"(no local variables)"</div> }.into_any()
                } else {
                    frame
                        .variables
                        .into_iter()
                        .map(|var| {
                            view! {
                                <VariableRow
                                    var=var
                                    hovered_addr=hovered_addr
                                    set_hovered_addr=set_hovered_addr
                                />
                            }
                        })
                        .collect_view()
                        .into_any()
                }}
            </div>
        </div>
    }
}

#[component]
fn HeapCard(
    block: HeapBlock,
    hovered_addr: ReadSignal<Option<Address>>,
    set_hovered_addr: WriteSignal<Option<Address>>,
) -> impl IntoView {
    let addr = block.address;
    let status_class = match block.status {
        AllocStatus::Live => "badge badge-live",
        AllocStatus::Lost => "badge badge-lost",
        AllocStatus::Freed => "badge badge-freed",
        AllocStatus::Unknown => "badge badge-unknown",
    };
    let status_label = format!("{:?}", block.status).to_lowercase();

    view! {
        <div
            class="card"
            class:highlighted=move || hovered_addr.get() == Some(addr)
            data-addr=addr.to_string()
            on:mouseenter=move |_| set_hovered_addr.set(Some(addr))
            on:mouseleave=move |_| set_hovered_addr.set(None)
        >
            <div class="card-header">
                <span class="card-title">{addr.to_string()}</span>
                <span class="card-title">{block.type_name.unwrap_or("idk".into())}</span>
                <span class="card-tags">
                    <span class="muted">{format!("{}B", block.size)}</span>
                    <span class=status_class>{status_label}</span>
                </span>
            </div>
            <div class="card-body">
                {match block.value {
                    Some(val) => view! {
                        <ValueView
                            value=val
                            hovered_addr=hovered_addr
                            set_hovered_addr=set_hovered_addr
                        />
                    }.into_any(),
                    None => view! {
                        <span class="muted">{format!("{} raw bytes", block.data.len())}</span>
                    }.into_any(),
                }}
            </div>
        </div>
    }
}

#[component]
fn VariableRow(
    var: Variable,
    hovered_addr: ReadSignal<Option<Address>>,
    set_hovered_addr: WriteSignal<Option<Address>>,
) -> impl IntoView {
    let addr = var.address;
    let addr_attr = addr.map(|a| a.to_string());
    let addr_label = addr
        .map(|a| a.to_string())
        .unwrap_or_else(|| "reg".to_string());

    view! {
        <div
            class="var-row"
            class:highlighted=move || addr.is_some() && hovered_addr.get() == addr
            data-addr=addr_attr
        >
            <div class="var-meta">
                <span class="var-name">{var.name}</span>
                <span class="muted">{format!("@ {addr_label} ({}B)", var.size)}</span>
            </div>
            <div class="var-val">
                <ValueView
                    value=var.value
                    hovered_addr=hovered_addr
                    set_hovered_addr=set_hovered_addr
                />
            </div>
        </div>
    }
}

#[component]
fn ValueView(
    value: Value,
    hovered_addr: ReadSignal<Option<Address>>,
    set_hovered_addr: WriteSignal<Option<Address>>,
) -> AnyView {
    match value {
        Value::Primitive { value } => {
            view! { <span class="val-prim">{value}</span> }.into_any()
        }
        Value::Pointer {
            target,
            pointee_type,
        } => {
            if target.0 == 0 {
                view! {
                    <span class="val-null">{format!("NULL ({pointee_type}*)")}</span>
                }
                .into_any()
            } else {
                view! {
                    <span
                        class="val-ptr"
                        class:highlighted=move || hovered_addr.get() == Some(target)
                        data-ptr-target=target.to_string()
                        on:mouseenter=move |_| set_hovered_addr.set(Some(target))
                        on:mouseleave=move |_| set_hovered_addr.set(None)
                    >
                        {format!("● {target} ({pointee_type}*)")}
                    </span>
                }
                .into_any()
            }
        }
        Value::Struct { fields } => view! {
            <div class="val-struct">
                {fields
                    .into_iter()
                    .map(|field| {
                        view! {
                            <div class="field-row">
                                <span class="field-name">{field.name}</span>
                                <ValueView
                                    value=field.value
                                    hovered_addr=hovered_addr
                                    set_hovered_addr=set_hovered_addr
                                />
                            </div>
                        }
                    })
                    .collect_view()}
            </div>
        }
        .into_any(),
        Value::Array { elements } => view! {
            <div class="val-array">
                {elements
                    .into_iter()
                    .enumerate()
                    .map(|(i, el)| {
                        view! {
                            <div class="array-cell">
                                <span class="cell-idx muted">{format!("[{i}]")}</span>
                                <ValueView
                                    value=el.value
                                    hovered_addr=hovered_addr
                                    set_hovered_addr=set_hovered_addr
                                />
                            </div>
                        }
                    })
                    .collect_view()}
            </div>
        }
        .into_any(),
        Value::Raw { bytes } => view! {
            <span class="muted">{format!("raw({} bytes)", bytes.len())}</span>
        }
        .into_any(),
    }
}

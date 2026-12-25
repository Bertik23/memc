use std::collections::{HashMap, HashSet};

use leptos::prelude::*;
use memc_protocol::SourceLocation;

#[component]
pub fn SourceView<F>(
    location: ReadSignal<Option<SourceLocation>>,
    sources: ReadSignal<HashMap<String, String>>,
    breakpoints: ReadSignal<HashSet<(String, u32)>>,
    on_set_breakpoint: F,
) -> impl IntoView
where
    F: Fn(String, u32) + Copy + Send + Sync + 'static,
{
    view! {
        <section class="source-panel">
            <h3>"Source"</h3>
            {move || {
                let Some(loc) = location.get() else {
                    return view! {
                        <div class="empty-state">"No active source location"</div>
                    }.into_any();
                };

                let full_path = loc.file.clone();
                let short_name = full_path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&full_path)
                    .to_string();
                let active_line = loc.line;
                let content = sources.with(|m| m.get(&full_path).cloned());

                match content {
                    None => view! {
                        <div class="empty-state">
                            {format!("Loading {short_name}...")}
                        </div>
                    }.into_any(),
                    Some(text) => view! {
                        <div class="card source-card">
                            <div class="card-header">
                                <span class="card-title" title=full_path.clone()>
                                    {short_name}
                                </span>
                                <span class="muted">
                                    {format!("line {active_line} (click line # for BP)")}
                                </span>
                            </div>
                            <div class="code-lines">
                                {text
                                    .lines()
                                    .enumerate()
                                    .map(|(idx, line_text)| {
                                        let num = (idx + 1) as u32;
                                        let is_current = num == active_line;
                                        let path_for_bp = full_path.clone();
                                        let path_for_gutter = full_path.clone();
                                        let path_for_num = full_path.clone();
                                        let has_bp = move || {
                                            breakpoints.with(|bps| {
                                                bps.contains(&(
                                                    path_for_bp.clone(),
                                                    num,
                                                ))
                                            })
                                        };
                                        let has_bp_glyph = has_bp.clone();

                                        view! {
                                            <div
                                                class="code-line"
                                                class:current-line=is_current
                                            >
                                                <span
                                                    class="line-gutter"
                                                    class:bp-dot=has_bp
                                                    title="Click to set breakpoint"
                                                    on:click=move |_| {
                                                        on_set_breakpoint(
                                                            path_for_gutter.clone(),
                                                            num,
                                                        );
                                                    }
                                                >
                                                    {move || {
                                                        if is_current {
                                                            "▶"
                                                        } else if has_bp_glyph() {
                                                            "●"
                                                        } else {
                                                            " "
                                                        }
                                                    }}
                                                </span>
                                                <span
                                                    class="line-num"
                                                    on:click=move |_| {
                                                        on_set_breakpoint(
                                                            path_for_num.clone(),
                                                            num,
                                                        );
                                                    }
                                                >
                                                    {num}
                                                </span>
                                                <span class="line-text">
                                                    {line_text.to_string()}
                                                </span>
                                            </div>
                                        }
                                    })
                                    .collect_view()}
                            </div>
                        </div>
                    }.into_any(),
                }
            }}
        </section>
    }
}

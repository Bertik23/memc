use std::collections::HashMap;

use leptos::ev;
use leptos::html;
use leptos::prelude::*;
use memc_protocol::{Address, MemorySnapshot};
use wasm_bindgen::JsCast;
use web_sys::{DomRect, Element};

#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

#[allow(dead_code)]
impl Rect {
    fn from_dom(rect: &DomRect, origin: &DomRect) -> Self {
        Self {
            left: rect.left() - origin.left(),
            top: rect.top() - origin.top(),
            width: rect.width(),
            height: rect.height(),
        }
    }

    fn right(&self) -> f64 {
        self.left + self.width
    }

    fn bottom(&self) -> f64 {
        self.top + self.height
    }

    fn mid_x(&self) -> f64 {
        self.left + self.width * 0.5
    }

    fn mid_y(&self) -> f64 {
        self.top + self.height * 0.5
    }
}

/// A single pointer -> target pair to connect, in stage-local pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(dead_code)]
struct Connection {
    target: Address,
    /// Default anchor on the pointer pill (right-middle).
    from: Point,
    /// Default anchor on the target box (left-middle).
    to: Point,
    /// Full bounding box of the pointer pill, in stage-local coordinates.
    src_rect: Rect,
    /// Full bounding box of the target box, in stage-local coordinates.
    dst_rect: Rect,
    direction: ArrowDirection,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ArrowDirection {
    LeftToLeft,
    LeftToRight,
    RightToLeft,
    RightToRight,
}

#[derive(Debug, Clone, PartialEq)]
struct Arrow {
    id: usize,
    target: Address,
    path: String,
    start: Point,
}

/// Stage 1: query the DOM and collect all `(from, to)` pointer connections
/// in stage-local coordinates.
fn collect_connections(stage: &Element) -> (f64, f64, Vec<Connection>) {
    let stage_rect = stage.get_bounding_client_rect();
    let width = stage_rect.width().max(1.0);
    let height = stage_rect.height().max(1.0);

    // 1. Collect all addressable boxes (stack variable rows + heap cards).
    let mut targets: HashMap<String, Rect> = HashMap::new();
    if let Ok(nodes) = stage.query_selector_all("[data-addr]") {
        for i in 0..nodes.length() {
            if let Some(node) = nodes.item(i)
                && let Ok(el) = node.dyn_into::<Element>()
                && let Some(addr) = el.get_attribute("data-addr")
            {
                let rect =
                    Rect::from_dom(&el.get_bounding_client_rect(), &stage_rect);
                targets.insert(addr, rect);
            }
        }
    }

    // 2. Match every non-null pointer pill with its target box.
    let mut connections = Vec::new();
    if let Ok(nodes) = stage.query_selector_all("[data-ptr-target]") {
        for i in 0..nodes.length() {
            let Some(node) = nodes.item(i) else {
                continue;
            };
            let Ok(el) = node.dyn_into::<Element>() else {
                continue;
            };
            let Some(target_str) = el.get_attribute("data-ptr-target") else {
                continue;
            };
            let Ok(target) = Address::parse(&target_str) else {
                continue;
            };
            let Some(&dst_rect) = targets.get(&target_str) else {
                continue;
            };

            let src_rect =
                Rect::from_dom(&el.get_bounding_client_rect(), &stage_rect);
            // Stack -> Stack - right-middle to right-middle
            // Stack -> Heap - right-middle to left-middle
            // Heap -> Stack - right-middle to left-middle
            // Heap -> Heap - right-middle to right-middle
            let from = Point {
                x: src_rect.right(),
                y: src_rect.mid_y(),
            };
            let to = Point {
                x: if dst_rect.left > src_rect.right() {
                    dst_rect.left
                } else {
                    dst_rect.right()
                },
                y: dst_rect.mid_y(),
            };

            connections.push(Connection {
                target,
                from,
                to,
                src_rect,
                dst_rect,
                direction: if dst_rect.left > src_rect.right() {
                    ArrowDirection::LeftToRight
                } else {
                    ArrowDirection::RightToRight
                },
            });
        }
    }

    (width, height, connections)
}

/// Stage 2: turn the collected connection pairs into SVG `<path d="...">` strings.
///
/// Replace the body of this function with your arrow routing algorithm.
fn route_arrows(
    _width: f64,
    _height: f64,
    connections: &[Connection],
) -> Vec<Arrow> {
    let space = 64.0 - 10.0; // Space between the stack and the heap in pixels.
    let buffer = space / connections.len().max(2) as f64; // Space between arrows in pixels.
    connections
        .iter()
        .enumerate()
        .map(|(id, conn)| {
            // Make the arrow with three straight segments: horizontal from the pointer pill, vertical to the target box, then horizontal into the target box.
            // Case 1, left to left arrow
            let id = id+1;
            let path = match conn.direction {
                ArrowDirection::LeftToRight => {
                format!(
                    "M {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1}",
                    conn.from.x,
                    conn.from.y,
                    conn.to.x - 5.0 - buffer * id as f64,
                    conn.from.y,
                    conn.to.x - 5.0 - buffer * id as f64,
                    conn.to.y,
                    conn.to.x,
                    conn.to.y
                )
                }
                ArrowDirection::RightToRight => {
                format!(
                    "M {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1}",
                    conn.from.x,
                    conn.from.y,
                    conn.to.x + 5.0 + buffer * id as f64,
                    conn.from.y,
                    conn.to.x + 5.0 + buffer * id as f64,
                    conn.to.y,
                    conn.to.x,
                    conn.to.y
                )
            },
                dir => unreachable!("Arrow routing algorithm not implemented for {:?} case as it should not happen in the current memory view layout.", dir),
            };
            Arrow {
                id,
                target: conn.target,
                path,
                start: conn.from,
            }
        })
        .collect()
}

#[component]
pub fn ArrowOverlay(
    stage_ref: NodeRef<html::Div>,
    snapshot: ReadSignal<Option<MemorySnapshot>>,
    show_system_frames: ReadSignal<bool>,
    hovered_addr: ReadSignal<Option<Address>>,
) -> impl IntoView {
    let (arrows, set_arrows) = signal(Vec::<Arrow>::new());
    let (size, set_size) = signal((1.0f64, 1.0f64));
    let (resize_tick, set_resize_tick) = signal(0u64);

    // Recompute arrows on browser window resize (auto-cleaned on unmount).
    let _resize_handle = window_event_listener(ev::resize, move |_| {
        set_resize_tick.update(|n| *n += 1);
    });

    // Recompute arrows after DOM paints whenever snapshot, system-frame filter, or size changes.
    Effect::new(move |_| {
        let _ = snapshot.get();
        let _ = show_system_frames.get();
        let _ = resize_tick.get();

        request_animation_frame(move || {
            let Some(stage_div) = stage_ref.get_untracked() else {
                set_arrows.set(Vec::new());
                return;
            };
            let stage_el: &Element = stage_div.as_ref();
            let (w, h, connections) = collect_connections(stage_el);
            let computed = route_arrows(w, h, &connections);
            set_size.set((w, h));
            set_arrows.set(computed);
        });
    });

    view! {
        <svg
            class="arrow-overlay"
            width=move || format!("{:.0}", size.get().0)
            height=move || format!("{:.0}", size.get().1)
        >
            <defs>
                <marker
                    id="memc-arrowhead"
                    viewBox="0 0 10 10"
                    refX="9"
                    refY="5"
                    markerWidth="6"
                    markerHeight="6"
                    orient="auto"
                >
                    <path d="M 0 1 L 10 5 L 0 9 z" fill="#5e81ac" />
                </marker>
                <marker
                    id="memc-arrowhead-active"
                    viewBox="0 0 10 10"
                    refX="9"
                    refY="5"
                    markerWidth="7"
                    markerHeight="7"
                    orient="auto"
                >
                    <path d="M 0 1 L 10 5 L 0 9 z" fill="#88c0d0" />
                </marker>
            </defs>

            {move || {
                let hovered = hovered_addr.get();
                arrows
                    .get()
                    .into_iter()
                    .map(|arrow| {
                        let is_active = hovered == Some(arrow.target);
                        let is_dimmed = hovered.is_some() && !is_active;
                        let marker = if is_active {
                            "url(#memc-arrowhead-active)"
                        } else {
                            "url(#memc-arrowhead)"
                        };

                        view! {
                            <g
                                class="arrow-group"
                                class:arrow-active=is_active
                                class:arrow-dimmed=is_dimmed
                            >
                                <path
                                    class="arrow-path"
                                    d=arrow.path
                                    marker-end=marker
                                />
                                <circle
                                    class="arrow-origin"
                                    cx=format!("{:.1}", arrow.start.x)
                                    cy=format!("{:.1}", arrow.start.y)
                                    r="3"
                                />
                            </g>
                        }
                    })
                    .collect_view()
            }}
        </svg>
    }
}

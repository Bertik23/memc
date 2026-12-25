use std::path::Path;

use memc::{ALLOC_LIB_PATH, LINKED_LIST_TARGET_PATH, SAMPLE_TARGET_PATH};
use memc_lldb::{Debugger, LaunchOptions};

#[test]
fn native_artifacts_are_built() {
    assert!(
        Path::new(ALLOC_LIB_PATH).exists(),
        "expected libmemc_alloc.so at {ALLOC_LIB_PATH}"
    );
    assert!(
        Path::new(SAMPLE_TARGET_PATH).exists(),
        "expected sample_target at {SAMPLE_TARGET_PATH}"
    );
    assert!(
        Path::new(LINKED_LIST_TARGET_PATH).exists(),
        "expected linked_list_target at {LINKED_LIST_TARGET_PATH}"
    );
}

#[test]
fn launches_sample_target_with_preload() {
    let mut debugger =
        Debugger::new().expect("failed to initialize LLDB debugger");
    let options =
        LaunchOptions::new(SAMPLE_TARGET_PATH).with_ld_preload(ALLOC_LIB_PATH);

    let mut process = debugger
        .launch(&options)
        .expect("failed to launch sample_target under LLDB");

    assert!(process.pid() > 0, "expected valid inferior PID");
    process
        .cont()
        .expect("failed to continue sample_target from main");
    assert_eq!(process.exit_status(), 0, "expected sample_target to exit 0");
}

#[test]
fn snapshots_linked_list_at_breakpoint() {
    let mut debugger =
        Debugger::new().expect("failed to initialize LLDB debugger");
    let options = LaunchOptions::new(LINKED_LIST_TARGET_PATH)
        .with_ld_preload(ALLOC_LIB_PATH);

    let mut process = debugger
        .launch(&options)
        .expect("failed to launch linked_list_target under LLDB");

    process
        .set_breakpoint("linked_list.c", 27)
        .expect("failed to set breakpoint at linked_list.c:27");
    process
        .cont()
        .expect("failed to continue to linked_list.c:27");

    let loc = process
        .current_location()
        .expect("failed to query current location")
        .expect("expected valid source location at breakpoint");
    assert!(
        loc.file.ends_with("linked_list.c"),
        "expected path ending in linked_list.c, got '{}'",
        loc.file
    );
    assert_eq!(loc.line, 27);

    let snapshot = process
        .memory_snapshot()
        .expect("failed to capture memory snapshot");

    assert!(
        snapshot.frames.iter().any(|f| f.function == "inspect_list"),
        "expected inspect_list frame in snapshot"
    );
    assert!(
        snapshot.frames.iter().any(|f| f.function == "main"),
        "expected main frame in snapshot"
    );
    assert_eq!(
        snapshot.globals.len(),
        5,
        "expected 5 reachable heap Node pointees (3 list + 2 cycle)"
    );
}

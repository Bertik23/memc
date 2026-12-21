use std::path::Path;

use memc::{ALLOC_LIB_PATH, SAMPLE_TARGET_PATH};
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
}

#[test]
fn launches_sample_target_with_preload() {
    let mut debugger = Debugger::new().expect("failed to initialize LLDB debugger");
    let options = LaunchOptions::new(SAMPLE_TARGET_PATH).with_ld_preload(ALLOC_LIB_PATH);

    let outcome = debugger
        .launch_and_wait(&options)
        .expect("failed to launch sample_target under LLDB");

    assert!(outcome.pid > 0, "expected valid inferior PID");
    assert_eq!(outcome.exit_status, 0, "expected sample_target to exit 0");
}

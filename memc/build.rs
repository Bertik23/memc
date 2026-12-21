use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run_cc(cc: &str, args: &[&str], label: &str) {
    let status = Command::new(cc).args(args).status().unwrap_or_else(|err| {
        panic!("failed to invoke C compiler '{cc}' for {label}: {err}")
    });

    if !status.success() {
        panic!("C compiler '{cc}' failed while building {label} (exit status: {status})");
    }
}

fn path_str(path: &Path) -> &str {
    path.to_str()
        .unwrap_or_else(|| panic!("non-UTF-8 path: {}", path.display()))
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());

    let alloc_include = manifest_dir.join("../memc-alloc/include");
    let alloc_header = alloc_include.join("memc_alloc.h");
    let alloc_src = manifest_dir.join("../memc-alloc/src/memc_alloc.c");
    let sample_src = manifest_dir.join("tests/fixtures/sample.c");
    let linked_list_src = manifest_dir.join("tests/fixtures/linked_list.c");

    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-changed={}", alloc_header.display());
    println!("cargo:rerun-if-changed={}", alloc_src.display());
    println!("cargo:rerun-if-changed={}", sample_src.display());
    println!("cargo:rerun-if-changed={}", linked_list_src.display());

    let alloc_so = out_dir.join("libmemc_alloc.so");
    run_cc(
        &cc,
        &[
            "-shared",
            "-fPIC",
            "-g",
            "-O0",
            "-Wall",
            "-Wextra",
            "-I",
            path_str(&alloc_include),
            path_str(&alloc_src),
            "-o",
            path_str(&alloc_so),
        ],
        "libmemc_alloc.so",
    );

    let sample_bin = out_dir.join("sample_target");
    run_cc(
        &cc,
        &[
            "-g",
            "-O0",
            "-Wall",
            "-Wextra",
            path_str(&sample_src),
            "-o",
            path_str(&sample_bin),
        ],
        "sample_target",
    );

    let linked_list_bin = out_dir.join("linked_list_target");
    run_cc(
        &cc,
        &[
            "-g",
            "-O0",
            "-Wall",
            "-Wextra",
            path_str(&linked_list_src),
            "-o",
            path_str(&linked_list_bin),
        ],
        "linked_list_target",
    );

    println!("cargo:rustc-env=MEMC_ALLOC_LIB={}", alloc_so.display());
    println!(
        "cargo:rustc-env=MEMC_SAMPLE_TARGET={}",
        sample_bin.display()
    );
    println!(
        "cargo:rustc-env=MEMC_LINKED_LIST_TARGET={}",
        linked_list_bin.display()
    );
}

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn llvm_config(flag: &str) -> Option<PathBuf> {
    let output = Command::new("llvm-config").arg(flag).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let path = String::from_utf8(output.stdout).ok()?.trim().to_string();
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

fn find_lldb_include_dir() -> PathBuf {
    if let Ok(dir) = env::var("LLDB_INCLUDE_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = llvm_config("--includedir")
        && dir.join("lldb/API/LLDB.h").exists()
    {
        return dir;
    }
    PathBuf::from("/usr/include")
}

fn find_lldb_lib_dir() -> PathBuf {
    if let Ok(dir) = env::var("LLDB_LIB_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = llvm_config("--libdir") {
        return dir;
    }
    PathBuf::from("/usr/lib")
}

fn main() {
    println!("cargo:rerun-if-env-changed=LLDB_INCLUDE_DIR");
    println!("cargo:rerun-if-env-changed=LLDB_LIB_DIR");
    println!("cargo:rerun-if-changed=src/bridge.rs");
    println!("cargo:rerun-if-changed=cpp/lldb_bridge.hpp");
    println!("cargo:rerun-if-changed=cpp/lldb_bridge.cpp");

    let include_dir = find_lldb_include_dir();
    let lib_dir = find_lldb_lib_dir();

    let lldb_header = include_dir.join("lldb/API/LLDB.h");
    if !lldb_header.exists() {
        panic!(
            "Could not find LLDB headers at '{}'.\n\
             Install LLDB development headers (on Arch Linux: `sudo pacman -S lldb`), \
             or set LLDB_INCLUDE_DIR and LLDB_LIB_DIR.",
            lldb_header.display()
        );
    }

    cxx_build::bridge("src/bridge.rs")
        .file("cpp/lldb_bridge.cpp")
        .include("cpp")
        .include(&include_dir)
        .std("c++20")
        .compile("memc_lldb_bridge");

    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=dylib=lldb");
}

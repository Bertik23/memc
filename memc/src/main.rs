use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use memc::{ALLOC_LIB_PATH, LINKED_LIST_TARGET_PATH, SAMPLE_TARGET_PATH};
use memc_lldb::{Debugger, LaunchOptions};

fn print_usage() {
    eprintln!(
        "Usage:\n  \
         memc --version\n  \
         memc --sample\n  \
         memc --linked-list\n  \
         memc [--preload <path.so>] <target-binary> [args...]"
    );
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let mut preload: Option<PathBuf> = None;
    let mut target: Option<PathBuf> = None;
    let mut target_args: Vec<String> = Vec::new();

    while let Some(arg) = args.next() {
        if target.is_some() {
            target_args.push(arg);
            continue;
        }

        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(());
            }
            "-V" | "--version" => {
                println!(
                    "memc {} ({})",
                    env!("CARGO_PKG_VERSION"),
                    memc_lldb::lldb_version()
                );
                return Ok(());
            }
            "--sample" => {
                target = Some(PathBuf::from(SAMPLE_TARGET_PATH));
                preload = Some(PathBuf::from(ALLOC_LIB_PATH));
            }
            "--linked-list" => {
                target = Some(PathBuf::from(LINKED_LIST_TARGET_PATH));
                preload = Some(PathBuf::from(ALLOC_LIB_PATH));
            }
            "--preload" => {
                let path = args.next().ok_or_else(|| {
                    "--preload requires a path to a shared library".to_string()
                })?;
                preload = Some(PathBuf::from(path));
            }
            _ if arg.starts_with('-') => {
                return Err(format!("unknown option '{arg}'"));
            }
            _ => {
                target = Some(PathBuf::from(arg));
            }
        }
    }

    let Some(executable) = target else {
        print_usage();
        return Err("missing target binary".to_string());
    };

    let mut options = LaunchOptions::new(executable).with_args(target_args);
    if let Some(lib) = preload {
        options = options.with_ld_preload(lib);
    }

    let mut debugger = Debugger::new().map_err(|err| err.to_string())?;
    let outcome = debugger.launch(&options).map_err(|err| err.to_string())?;

    dbg!(outcome.memory_snapshot());

    println!(
        "Process {} exited with status {}",
        outcome.pid(),
        outcome.exit_status()
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

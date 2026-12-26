use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

mod jrpc;
use memc::protocol;
// use memc::{ALLOC_LIB_PATH, LINKED_LIST_TARGET_PATH, SAMPLE_TARGET_PATH};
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

fn handle_launch(
    state: &mut State,
    executable: &mut String,
    args: Vec<String>,
    preload: Option<String>,
) -> Result<protocol::ResponseData, String> {
    if let State::Started = state {
        if executable.ends_with(".c") || executable.ends_with(".cpp") {
            // Compile the source file to an executable in a temporary directory
            let tempdir = std::env::temp_dir();
            let outpath = tempdir.join(format!(
                "memc_temp_{}_executable",
                executable.replace("/", "_")
            ));
            let compiler = if executable.ends_with(".c") {
                "gcc"
            } else {
                "g++"
            };
            let compile_output = std::process::Command::new(compiler)
                .arg(&executable)
                .arg("-o")
                .arg(&outpath)
                .arg("-g")
                .arg("-O0")
                .output()
                .map_err(|err| format!("failed to execute compiler: {err}"))?;
            if !compile_output.status.success() {
                let stderr = String::from_utf8_lossy(&compile_output.stderr);
                return Err(format!("compilation failed:\n{}", stderr));
            }
            *executable = outpath.to_string_lossy().to_string();
        }
        let mut options = LaunchOptions::new(&executable).with_args(args);
        if let Some(preload) = preload {
            options = options.with_ld_preload(PathBuf::from(preload));
        }
        let mut debugger = Debugger::new().map_err(|err| err.to_string())?;
        let out = debugger.launch(&options).map_err(|err| err.to_string())?;
        let pid = out.pid();
        *state = State::Launched(out, debugger);
        Ok(protocol::ResponseData::Launched { pid })
    } else {
        Err("process already launched".to_string())
    }
}

enum State {
    Started,
    Launched(memc_lldb::DebuggingProcess, Debugger),
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);

    if let Some(arg) = args.next() {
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
            // "--sample" => {
            //     target = Some(PathBuf::from(SAMPLE_TARGET_PATH));
            //     preload = Some(PathBuf::from(ALLOC_LIB_PATH));
            // }
            // "--linked-list" => {
            //     target = Some(PathBuf::from(LINKED_LIST_TARGET_PATH));
            //     preload = Some(PathBuf::from(ALLOC_LIB_PATH));
            // }
            // "--preload" => {
            //     let path = args.next().ok_or_else(|| {
            //         "--preload requires a path to a shared library".to_string()
            //     })?;
            //     preload = Some(PathBuf::from(path));
            // }
            _ if arg.starts_with('-') => {
                return Err(format!("unknown option '{arg}'"));
            }
            _ => {}
        }
    }

    // Pre-warm LLDB on a background thread so SBDebugger::Initialize() finishes
    // while the server is idle instead of blocking the first Launch request.
    let init_handle = std::thread::spawn(|| {
        let _ = memc_lldb::lldb_version();
    });

    let input = &mut std::io::stdin().lock();
    let server = jrpc::command_stream(input);

    let mut state = State::Started;

    for request in server.filter_map(|res| match res {
        Ok(rq) => Some(rq),
        Err(err) => {
            jrpc::send_error(&mut std::io::stdout(), err.to_string()).ok();
            None
        }
    }) {
        use protocol::Command::*;
        let mut out = std::io::stdout();
        let response: Result<protocol::ResponseData, String> = match request.cmd
        {
            Launch {
                mut executable,
                args,
                preload,
                ..
            } => handle_launch(&mut state, &mut executable, args, preload),
            Shutdown => {
                let _ = jrpc::send_ok_response(
                    &mut out,
                    request.id,
                    protocol::ResponseData::Ack,
                );
                break;
            }
            ReadSource { path } => match std::fs::read_to_string(&path) {
                Ok(content) => {
                    Ok(protocol::ResponseData::SourceCode { path, content })
                }
                Err(err) => Err(format!("failed to read '{path}': {err}")),
            },
            command => match &mut state {
                State::Started => Err(format!(
                    "cannot execute command {command:?} before launch"
                )),
                State::Launched(outcome, _) => match command {
                    Continue => outcome
                        .cont()
                        .map(|()| protocol::ResponseData::Ack)
                        .map_err(|err| err.to_string()),
                    StepOver => outcome
                        .step_over()
                        .map(|()| protocol::ResponseData::Ack)
                        .map_err(|err| err.to_string()),
                    StepInto => outcome
                        .step_into()
                        .map(|()| protocol::ResponseData::Ack)
                        .map_err(|err| err.to_string()),
                    StepOut => outcome
                        .step_out()
                        .map(|()| protocol::ResponseData::Ack)
                        .map_err(|err| err.to_string()),
                    Snapshot { .. } => outcome
                        .memory_snapshot()
                        .map(|snapshot| protocol::ResponseData::Snapshot {
                            snapshot: memc::convert::snapshot_to_protocol(
                                snapshot,
                            ),
                        })
                        .map_err(|err| err.to_string()),
                    ReadMemory { address, size } => outcome
                        .read_memory(address.0, size)
                        .map(|bytes| protocol::ResponseData::Memory {
                            address,
                            bytes,
                        })
                        .map_err(|err| err.to_string()),
                    GetSourceLocation => outcome
                        .current_location()
                        .map(|loc| protocol::ResponseData::SourceLocation {
                            location: loc.map(|loc| protocol::SourceLocation {
                                file: loc.file,
                                line: loc.line,
                            }),
                        })
                        .map_err(|err| err.to_string()),
                    Kill => {
                        state = State::Started;
                        Ok(protocol::ResponseData::Ack)
                    }
                    SetBreakpoint { spec } => match spec {
                        protocol::BreakpointSpec::Location { file, line } => {
                            outcome
                                .set_breakpoint(&file, line)
                                .map(|()| protocol::ResponseData::Ack)
                                .map_err(|err| err.to_string())
                        }
                        protocol::BreakpointSpec::Symbol { symbol } => Err(
                            format!(
                                "symbol breakpoints not implemented yet: {symbol}"
                            ),
                        ),
                    },
                    command => Err(format!("not implemented: {command:?}")),
                },
            },
        };

        let send_res = match response {
            Ok(data) => jrpc::send_ok_response(&mut out, request.id, data),
            Err(err) => jrpc::send_err_response(&mut out, request.id, err),
        };
        send_res.map_err(|err| err.to_string())?;
    }

    // println!(
    //     "Process {} exited with status {}",
    //     outcome.pid(),
    //     outcome.exit_status()
    // );
    let _ = init_handle.join();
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

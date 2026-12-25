use std::env;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command as ProcessCommand, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use memc::protocol::{
    Address, BreakpointSpec, Command, Event, HeapBlock, MemorySnapshot,
    OutputStream, Request, ResponseBody, ResponseData, ServerMessage,
    StopReason, Value, Variable,
};
use memc::{ALLOC_LIB_PATH, LINKED_LIST_TARGET_PATH, SAMPLE_TARGET_PATH};

struct ClientArgs {
    backend_cmd: PathBuf,
    backend_args: Vec<String>,
    show_raw: bool,
}

fn default_backend_path() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("memc")))
        .unwrap_or_else(|| PathBuf::from("memc"))
}

fn parse_args() -> Result<Option<ClientArgs>, String> {
    let mut args = env::args().skip(1);
    let mut backend_cmd = default_backend_path();
    let mut backend_args = vec![];
    let mut show_raw = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!(
                    "Usage: memc-client [--raw] [--backend <path> [args...]]\n\n\
                     Interactive JSON-RPC test client for the memc backend.\n\
                     By default, spawns the sibling `memc --jrpc` binary."
                );
                return Ok(None);
            }
            "--raw" => show_raw = true,
            "--backend" => {
                let cmd = args.next().ok_or_else(|| {
                    "--backend requires a command path".to_string()
                })?;
                backend_cmd = PathBuf::from(cmd);
                backend_args = args.collect();
                break;
            }
            other => return Err(format!("unknown option '{other}'")),
        }
    }

    Ok(Some(ClientArgs {
        backend_cmd,
        backend_args,
        show_raw,
    }))
}

fn print_help() {
    println!(
        "\
Commands:
  launch --sample [bp...]          Launch built-in sample.c (with preload)
  launch --linked-list [bp...]     Launch built-in linked_list.c (with preload)
  launch <exe> [--preload <so>]    Launch a custom binary
  bp <file:line | symbol>          Set a breakpoint
  rmbp <id>                        Remove breakpoint by ID
  c | continue                     Continue execution
  n | step                         Step over
  si | step-in                     Step into
  so | step-out                    Step out
  snap [max_pointees]              Request and display a MemorySnapshot
  mem <0xaddr> <size>              Read raw memory and print hex dump
  kill                             Kill active inferior process
  raw                              Toggle printing raw JSON-RPC wire lines
  help                             Show this help
  q | quit                         Send shutdown and exit"
    );
}

fn format_value(value: &Value, indent: usize) -> String {
    let pad = " ".repeat(indent);
    match value {
        Value::Primitive { value } => value.clone(),
        Value::Pointer {
            target,
            pointee_type,
        } => {
            if target.0 == 0 {
                format!("NULL ({pointee_type}*)")
            } else {
                format!("{target} -> {pointee_type}")
            }
        }
        Value::Struct { fields } => {
            let mut out = String::from("{\n");
            for field in fields {
                out.push_str(&format!(
                    "{pad}  {}: {}\n",
                    field.name,
                    format_value(&field.value, indent + 2)
                ));
            }
            out.push_str(&format!("{pad}}}"));
            out
        }
        Value::Array { elements } => {
            let items: Vec<String> = elements
                .iter()
                .map(|el| format_value(&el.value, indent + 2))
                .collect();
            format!("[{}]", items.join(", "))
        }
        Value::Raw { bytes } => format!("raw({} bytes)", bytes.len()),
    }
}

fn print_variable(var: &Variable, indent: usize) {
    let pad = " ".repeat(indent);
    let addr = match var.address {
        Some(a) => a.to_string(),
        None => "reg".to_string(),
    };
    let ty = var
        .type_name
        .as_deref()
        .map(|t| format!(": {t}"))
        .unwrap_or_default();
    println!(
        "{pad}{name}{ty} @ {addr} ({size}B) = {val}",
        name = var.name,
        size = var.size,
        val = format_value(&var.value, indent),
    );
}

fn print_heap_block(block: &HeapBlock) {
    let ty = block
        .type_name
        .as_deref()
        .map(|t| format!(" ({t})"))
        .unwrap_or_default();
    print!(
        "  {} [{}B, {:?}]{ty}",
        block.address, block.size, block.status
    );
    if let Some(val) = &block.value {
        println!(" = {}", format_value(val, 2));
    } else if !block.data.is_empty() {
        println!(" = {} raw bytes", block.data.len());
    } else {
        println!();
    }
}

fn print_snapshot(snap: &MemorySnapshot) {
    println!("=== STACK ({} frames) ===", snap.frames.len());
    for (idx, frame) in snap.frames.iter().enumerate() {
        let loc = match (&frame.file, frame.line) {
            (Some(f), Some(l)) => format!(" ({f}:{l})"),
            (Some(f), None) => format!(" ({f})"),
            _ => String::new(),
        };
        println!(
            "#{idx} {}{loc}  [sp={} fp={} pc={}]",
            frame.function, frame.sp, frame.fp, frame.pc
        );
        for var in &frame.variables {
            print_variable(var, 4);
        }
    }

    if !snap.globals.is_empty() {
        println!("=== GLOBALS ({}) ===", snap.globals.len());
        for var in &snap.globals {
            print_variable(var, 2);
        }
    }

    println!(
        "=== HEAP ({} blocks{}) ===",
        snap.heap.len(),
        if snap.truncated { ", TRUNCATED" } else { "" }
    );
    for block in snap.heap.values() {
        print_heap_block(block);
    }
}

fn print_hexdump(base: Address, bytes: &[u8]) {
    for (row, chunk) in bytes.chunks(16).enumerate() {
        let addr = Address(base.0 + (row * 16) as u64);
        print!("{addr}: ");
        for b in chunk {
            print!("{b:02x} ");
        }
        for _ in chunk.len()..16 {
            print!("   ");
        }
        print!(" |");
        for &b in chunk {
            let ch = if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '.'
            };
            print!("{ch}");
        }
        println!("|");
    }
}

fn print_server_message(msg: &ServerMessage) {
    match msg {
        ServerMessage::Response { id, body } => match body {
            ResponseBody::Err { error, .. } => {
                println!("[resp #{id}] ERROR: {error}");
            }
            ResponseBody::Ok { data, .. } => match data {
                ResponseData::Ack => println!("[resp #{id}] ok"),
                ResponseData::Launched { pid } => {
                    println!("[resp #{id}] launched pid={pid}");
                }
                ResponseData::BreakpointSet {
                    id: bp_id,
                    locations,
                } => {
                    println!(
                        "[resp #{id}] breakpoint #{bp_id} set ({locations} location(s))"
                    );
                }
                ResponseData::Snapshot { snapshot } => {
                    println!("[resp #{id}] snapshot:");
                    print_snapshot(snapshot);
                }
                ResponseData::Memory { address, bytes } => {
                    println!("[resp #{id}] memory ({} bytes):", bytes.len());
                    print_hexdump(*address, bytes);
                }
                ResponseData::SourceLocation { location } => match location {
                    Some(loc) => {
                        println!(
                            "[resp #{id}] source location: {}:{}",
                            loc.file, loc.line
                        );
                    }
                    None => {
                        println!("[resp #{id}] source location: <unknown>");
                    }
                },
                ResponseData::SourceCode { path, content } => {
                    println!(
                        "[resp #{id}] source '{path}' ({} lines)",
                        content.lines().count()
                    );
                }
            },
        },
        ServerMessage::Event { event } => match event {
            Event::Ready {
                memc_version,
                lldb_version,
            } => {
                println!("[event] ready: memc {memc_version} ({lldb_version})");
            }
            Event::Stopped {
                pid,
                reason,
                function,
                file,
                line,
                pc,
            } => {
                let why = match reason {
                    StopReason::Breakpoint { id } => {
                        format!("breakpoint #{id}")
                    }
                    StopReason::Step => "step".into(),
                    StopReason::Signal { number } => format!("signal {number}"),
                    StopReason::Exception => "exception".into(),
                    StopReason::Other => "other".into(),
                };
                let func = function.as_deref().unwrap_or("<unknown>");
                let loc = match (file.as_deref(), line) {
                    (Some(f), Some(l)) => format!(" at {f}:{l}"),
                    _ => String::new(),
                };
                println!(
                    "[event] stopped (pid {pid}, {why}) in {func}{loc} [{pc}]"
                );
            }
            Event::Exited { pid, exit_status } => {
                println!(
                    "[event] process {pid} exited with status {exit_status}"
                );
            }
            Event::Output { stream, text } => {
                let tag = match stream {
                    OutputStream::Stdout => "target stdout",
                    OutputStream::Stderr => "target stderr",
                };
                print!("[{tag}] {text}");
                let _ = io::stdout().flush();
            }
        },
        ServerMessage::Error { message } => {
            println!("[backend error] {message}");
        }
    }
}

fn parse_repl_command(line: &str) -> Result<Option<Command>, String> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    let Some((&head, rest)) = parts.split_first() else {
        return Ok(None);
    };

    match head {
        "launch" => {
            if rest.is_empty() {
                return Err(
                    "usage: launch <--sample | --linked-list | <exe>> [bp...]"
                        .into(),
                );
            }
            let (executable, mut preload, tail) = match rest[0] {
                "--sample" => (
                    SAMPLE_TARGET_PATH.to_string(),
                    Some(ALLOC_LIB_PATH.to_string()),
                    &rest[1..],
                ),
                "--linked-list" => (
                    LINKED_LIST_TARGET_PATH.to_string(),
                    Some(ALLOC_LIB_PATH.to_string()),
                    &rest[1..],
                ),
                exe => (exe.to_string(), None, &rest[1..]),
            };

            let mut breakpoints = Vec::new();
            let mut i = 0;
            while i < tail.len() {
                if tail[i] == "--preload" {
                    let lib =
                        tail.get(i + 1).ok_or("--preload requires a path")?;
                    preload = Some((*lib).to_string());
                    i += 2;
                } else {
                    breakpoints.push(BreakpointSpec::parse(tail[i])?);
                    i += 1;
                }
            }

            Ok(Some(Command::Launch {
                executable,
                args: Vec::new(),
                preload,
                breakpoints,
            }))
        }
        "bp" => {
            let spec = rest.first().ok_or("usage: bp <file:line | symbol>")?;
            Ok(Some(Command::SetBreakpoint {
                spec: BreakpointSpec::parse(spec)?,
            }))
        }
        "rmbp" => {
            let id_str = rest.first().ok_or("usage: rmbp <id>")?;
            let id = id_str
                .parse::<i32>()
                .map_err(|_| format!("invalid breakpoint id '{id_str}'"))?;
            Ok(Some(Command::RemoveBreakpoint { id }))
        }
        "c" | "continue" => Ok(Some(Command::Continue)),
        "n" | "step" => Ok(Some(Command::StepOver)),
        "si" | "step-in" => Ok(Some(Command::StepInto)),
        "so" | "step-out" => Ok(Some(Command::StepOut)),
        "loc" => Ok(Some(Command::GetSourceLocation)),
        "snap" | "snapshot" => {
            let max_pointees = match rest.first() {
                Some(n) => Some(
                    n.parse::<usize>()
                        .map_err(|_| format!("invalid number '{n}'"))?,
                ),
                None => None,
            };
            Ok(Some(Command::Snapshot { max_pointees }))
        }
        "mem" => {
            if rest.len() < 2 {
                return Err("usage: mem <0xaddr> <size>".into());
            }
            let address = Address::parse(rest[0])?;
            let size = rest[1]
                .parse::<usize>()
                .map_err(|_| format!("invalid size '{}'", rest[1]))?;
            Ok(Some(Command::ReadMemory { address, size }))
        }
        "kill" => Ok(Some(Command::Kill)),
        _ => Err(format!("unknown command '{head}' (type 'help')")),
    }
}

fn run_client(cfg: ClientArgs) -> Result<(), String> {
    println!(
        "Spawning backend: {} {}",
        cfg.backend_cmd.display(),
        cfg.backend_args.join(" ")
    );

    let mut child: Child = ProcessCommand::new(&cfg.backend_cmd)
        .args(&cfg.backend_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            format!(
                "failed to spawn backend '{}': {err}",
                cfg.backend_cmd.display()
            )
        })?;

    let mut backend_in =
        child.stdin.take().ok_or("failed to open backend stdin")?;
    let backend_out =
        child.stdout.take().ok_or("failed to open backend stdout")?;
    let backend_err =
        child.stderr.take().ok_or("failed to open backend stderr")?;

    let show_raw = Arc::new(AtomicBool::new(cfg.show_raw));

    // Forward backend stdout (JSON-RPC lines)
    let raw_for_out = Arc::clone(&show_raw);
    let out_thread = thread::spawn(move || {
        let reader = BufReader::new(backend_out);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            if raw_for_out.load(Ordering::Relaxed) {
                println!("<- {line}");
            }
            match serde_json::from_str::<ServerMessage>(&line) {
                Ok(msg) => print_server_message(&msg),
                Err(err) => {
                    println!("[protocol parse error] {err}\n  raw: {line}");
                }
            }
        }
    });

    // Forward backend stderr (debug logs)
    let err_thread = thread::spawn(move || {
        let reader = BufReader::new(backend_err);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            eprintln!("[backend stderr] {line}");
        }
    });

    println!("Type 'help' for commands, 'raw' to toggle JSON wire view, 'quit' to exit.");

    let stdin = io::stdin();
    let mut next_id: u64 = 1;

    loop {
        print!("memc> ");
        let _ = io::stdout().flush();

        let mut input = String::new();
        let bytes = stdin
            .read_line(&mut input)
            .map_err(|err| format!("failed reading stdin: {err}"))?;
        if bytes == 0 {
            break;
        }

        let trimmed = input.trim();
        if trimmed.is_empty() {
            continue;
        }

        match trimmed {
            "help" | "?" => {
                print_help();
                continue;
            }
            "raw" => {
                let now = !show_raw.load(Ordering::Relaxed);
                show_raw.store(now, Ordering::Relaxed);
                println!(
                    "Raw JSON wire logging: {}",
                    if now { "ON" } else { "OFF" }
                );
                continue;
            }
            "q" | "quit" | "exit" => {
                let req = Request {
                    id: next_id,
                    cmd: Command::Shutdown,
                };
                if let Ok(json) = serde_json::to_string(&req) {
                    if show_raw.load(Ordering::Relaxed) {
                        println!("-> {json}");
                    }
                    let _ = writeln!(backend_in, "{json}");
                    let _ = backend_in.flush();
                }
                break;
            }
            _ => {}
        }

        let cmd = match parse_repl_command(trimmed) {
            Ok(Some(cmd)) => cmd,
            Ok(None) => continue,
            Err(err) => {
                eprintln!("input error: {err}");
                continue;
            }
        };

        let req = Request { id: next_id, cmd };
        next_id += 1;

        let json = serde_json::to_string(&req)
            .map_err(|err| format!("failed to serialize request: {err}"))?;
        if show_raw.load(Ordering::Relaxed) {
            println!("-> {json}");
        }
        if let Err(err) =
            writeln!(backend_in, "{json}").and_then(|()| backend_in.flush())
        {
            eprintln!(
                "failed writing to backend stdin (did backend exit?): {err}"
            );
            break;
        }
    }

    drop(backend_in);
    let _ = child.wait();
    let _ = out_thread.join();
    let _ = err_thread.join();
    Ok(())
}

fn main() -> ExitCode {
    match parse_args() {
        Ok(Some(cfg)) => match run_client(cfg) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        },
        Ok(None) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

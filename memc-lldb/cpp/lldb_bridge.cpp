#include "memc-lldb/src/bridge.rs.h"

#include <algorithm>
#include <iterator>
#include <lldb/API/LLDB.h>
#include <lldb/lldb-enumerations.h>
#include <mutex>
#include <queue>
#include <stdexcept>
#include <string>
#include <unordered_set>
#include <vector>

namespace memc {

namespace {

void ensure_lldb_initialized() {
    static std::once_flag init_flag;
    std::call_once(init_flag, []() { lldb::SBDebugger::Initialize(); });
}

std::string error_message(const lldb::SBError &err, const char *fallback) {
    const char *msg = err.GetCString();
    return (msg != nullptr && msg[0] != '\0') ? std::string(msg)
                                              : std::string(fallback);
}

rust::String to_rust_string(const char *s) {
    return rust::String(s != nullptr ? s : "");
}

rust::String file_spec_path(const lldb::SBFileSpec &fs) {
    if (!fs.IsValid()) {
        return rust::String("");
    }
    char buf[4096];
    uint32_t len = fs.GetPath(buf, sizeof(buf));
    if (len == 0) {
        return rust::String("");
    }
    return rust::String(buf, std::min<size_t>(len, sizeof(buf) - 1));
}

RawVariable to_raw_variable(lldb::SBValue &var,
                            std::unordered_set<uint64_t> &visited,
                            std::queue<lldb::SBValue> &worklist) {
    RawVariable raw_var;
    raw_var.name = to_rust_string(var.GetName());
    raw_var.address = var.GetLoadAddress();
    raw_var.size = var.GetByteSize();
    auto ty = var.GetType();

    visited.insert(raw_var.address);
    if (ty.IsPointerType()) {
        auto pointee_ty = ty.GetPointeeType().GetCanonicalType();
        raw_var.kind = RawValueKind::Pointer;
        raw_var.pointer_target = var.GetValueAsUnsigned();
        raw_var.pointer_pointee_type = to_rust_string(pointee_ty.GetName());

        if (raw_var.pointer_target != 0 && pointee_ty.IsValid()
            && pointee_ty.GetBasicType() != lldb::eBasicTypeVoid
            && !pointee_ty.IsFunctionType()) {
            worklist.push(var.Dereference());
        }
    } else
        switch (ty.GetCanonicalType().GetTypeClass()) {
        case lldb::eTypeClassBuiltin:
        case lldb::eTypeClassEnumeration:
            raw_var.kind = RawValueKind::Primitive;
            raw_var.primitive = to_rust_string(var.GetValue());
            break;
        case lldb::eTypeClassStruct:
        case lldb::eTypeClassClass:
        case lldb::eTypeClassUnion: {
            constexpr uint32_t kMaxChildren = 256;
            const uint32_t count = var.GetNumChildren(kMaxChildren);
            raw_var.kind = RawValueKind::Struct;
            raw_var.struct_fields.reserve(count);
            for (uint32_t i = 0; i < count; ++i) {
                lldb::SBValue field = var.GetChildAtIndex(i);
                if (!field.IsValid()) {
                    throw std::runtime_error("failed to get field at index "
                                             + std::to_string(i));
                }
                raw_var.struct_fields.push_back(
                    to_raw_variable(field, visited, worklist));
            }
            break;
        }
        case lldb::eTypeClassArray: {
            constexpr uint32_t kMaxChildren = 256;
            const uint32_t count = var.GetNumChildren(kMaxChildren);
            raw_var.kind = RawValueKind::Array;
            raw_var.array_elements.reserve(count);
            for (uint32_t i = 0; i < count; ++i) {
                lldb::SBValue element = var.GetChildAtIndex(i);
                if (!element.IsValid()) {
                    throw std::runtime_error(
                        "failed to get array element at index "
                        + std::to_string(i));
                }
                raw_var.array_elements.push_back(
                    to_raw_variable(element, visited, worklist));
            }
            break;
        }
        default: {
            raw_var.kind = RawValueKind::Raw;
            const size_t byte_size = var.GetByteSize();
            if (byte_size > 0) {
                std::vector<uint8_t> tmp(byte_size);
                lldb::SBError err;
                const size_t bytes_read
                    = var.GetData().ReadRawData(err, 0, tmp.data(), byte_size);
                if (err.Success() && bytes_read > 0) {
                    raw_var.raw_bytes.reserve(bytes_read);
                    std::copy_n(tmp.begin(), bytes_read,
                                std::back_inserter(raw_var.raw_bytes));
                }
            }
            break;
        }
        }

    return raw_var;
}
} // namespace

DebugSession::DebugSession() {
    ensure_lldb_initialized();
    debugger_ = lldb::SBDebugger::Create(/*source_init_files=*/false);
    if (!debugger_.IsValid()) {
        throw std::runtime_error("failed to create lldb::SBDebugger");
    }
    debugger_.SetAsync(false);
    // Avoid network stalls querying Arch/distro debuginfod servers for libc/ld
    // symbols on every target launch.
    lldb::SBCommandReturnObject cmd_res;
    debugger_.GetCommandInterpreter().HandleCommand(
        "settings clear plugin.symbol-locator.debuginfod.server-urls", cmd_res);
}

DebugSession::~DebugSession() {
    if (debugger_.IsValid()) {
        lldb::SBDebugger::Destroy(debugger_);
    }
}

std::unique_ptr<DebuggingProcess>
DebugSession::launch(rust::Str exe_path, rust::Slice<const rust::String> args,
                     rust::Str ld_preload) {
    std::string exe(exe_path.data(), exe_path.size());

    lldb::SBError err;
    lldb::SBTarget target
        = debugger_.CreateTarget(exe.c_str(),
                                 /*target_triple=*/nullptr,
                                 /*platform_name=*/nullptr,
                                 /*add_dependent_modules=*/true, err);
    if (err.Fail() || !target.IsValid()) {
        throw std::runtime_error("failed to create target '" + exe
                                 + "': " + error_message(err, "unknown error"));
    }

    std::vector<std::string> owned_args;
    owned_args.reserve(args.size());
    std::vector<const char *> argv_ptrs;
    argv_ptrs.reserve(args.size() + 1);
    for (const auto &arg : args) {
        owned_args.emplace_back(arg.data(), arg.size());
        argv_ptrs.push_back(owned_args.back().c_str());
    }
    argv_ptrs.push_back(nullptr);

    lldb::SBLaunchInfo launch_info(args.empty() ? nullptr : argv_ptrs.data());

    if (!ld_preload.empty()) {
        std::string preload_env
            = "LD_PRELOAD=" + std::string(ld_preload.data(), ld_preload.size());
        const char *envp[] = {preload_env.c_str(), nullptr};
        launch_info.SetEnvironmentEntries(envp, /*append=*/true);
    }

    target.BreakpointCreateByName("main", /*module_name=*/nullptr);

    lldb::SBProcess process = target.Launch(launch_info, err);
    if (err.Fail() || !process.IsValid()) {
        debugger_.DeleteTarget(target);
        throw std::runtime_error("failed to launch '" + exe
                                 + "': " + error_message(err, "unknown error"));
    }

    return std::make_unique<DebuggingProcess>(debugger_, target, process);
}

DebuggingProcess::~DebuggingProcess() {
    const lldb::StateType final_state = process_.GetState();
    if (final_state != lldb::eStateExited
        && final_state != lldb::eStateDetached) {
        process_.Kill();
        process_.Destroy();
    }
    const int32_t exit_status = process_.GetExitStatus();
    debugger_.DeleteTarget(target_);
}

void DebuggingProcess::step_over() {
    lldb::SBThread thread = process_.GetSelectedThread();
    if (!thread.IsValid()) {
        throw std::runtime_error("failed to step over: no selected thread");
    }
    lldb::SBError err;
    thread.StepOver(lldb::eOnlyDuringStepping, err);
    if (err.Fail()) {
        throw std::runtime_error("failed to step over: "
                                 + error_message(err, "unknown error"));
    }
}

void DebuggingProcess::step_into() {
    lldb::SBThread thread = process_.GetSelectedThread();
    if (!thread.IsValid()) {
        throw std::runtime_error("failed to step into: no selected thread");
    }
    lldb::SBError err;
    thread.StepInto(nullptr, LLDB_INVALID_LINE_NUMBER, err);
    if (err.Fail()) {
        throw std::runtime_error("failed to step into: "
                                 + error_message(err, "unknown error"));
    }
}

void DebuggingProcess::step_out() {
    lldb::SBThread thread = process_.GetSelectedThread();
    if (!thread.IsValid()) {
        throw std::runtime_error("failed to step out: no selected thread");
    }
    lldb::SBError err;
    thread.StepOut(err);
    if (err.Fail()) {
        throw std::runtime_error("failed to step out: "
                                 + error_message(err, "unknown error"));
    }
}

void DebuggingProcess::cont() {
    lldb::SBError err = process_.Continue();
    if (err.Fail()) {
        throw std::runtime_error("failed to continue: "
                                 + error_message(err, "unknown error"));
    }
}

void DebuggingProcess::set_breakpoint(rust::Str file, uint32_t line) {
    std::string filename(file.data(), file.size());
    lldb::SBBreakpoint bp
        = target_.BreakpointCreateByLocation(filename.c_str(), line);
    if (!bp.IsValid()) {
        throw std::runtime_error("failed to set breakpoint at " + filename + ":"
                                 + std::to_string(line));
    }
}

void DebuggingProcess::remove_breakpoint(rust::Str file, uint32_t line) {
    // TODO: LLDB does not provide a direct way to remove a breakpoint by file
    // and line.
    throw std::runtime_error(
        "removing breakpoints by file and line is not implemented yet");
}

SourceLocation DebuggingProcess::current_location() const {
    lldb::SBThread thread = process_.GetSelectedThread();
    if (!thread.IsValid()) {
        throw std::runtime_error("failed to get current location: no selected "
                                 "thread");
    }
    lldb::SBFrame frame = thread.GetFrameAtIndex(0);
    if (!frame.IsValid()) {
        throw std::runtime_error("failed to get current location: no frame at "
                                 "index 0");
    }
    lldb::SBLineEntry le = frame.GetLineEntry();
    if (!le.IsValid()) {
        throw std::runtime_error(
            "failed to get current location: invalid line entry");
    }
    SourceLocation loc;
    loc.file = file_spec_path(le.GetFileSpec());
    loc.line = le.GetLine();
    return loc;
}

rust::Vec<uint8_t> DebuggingProcess::read_memory(uint64_t address,
                                                 size_t size) const {
    std::vector<uint8_t> buffer(size);
    lldb::SBError err;
    size_t bytes_read = process_.ReadMemory(address, buffer.data(), size, err);
    if (err.Fail()) {
        throw std::runtime_error("failed to read memory at 0x"
                                 + std::to_string(address) + ": "
                                 + error_message(err, "unknown error"));
    }
    rust::Vec<uint8_t> rust_buffer;
    rust_buffer.reserve(bytes_read);
    std::copy_n(buffer.begin(), bytes_read, std::back_inserter(rust_buffer));
    return rust_buffer;
}
rust::Vec<RawFrame> DebuggingProcess::stack_frames() const {
    std::unordered_set<uint64_t> visited_addresses;
    std::queue<lldb::SBValue> worklist;
    return stack_frames(visited_addresses, worklist);
}

rust::Vec<RawFrame>
DebuggingProcess::stack_frames(std::unordered_set<uint64_t> &visited,
                               std::queue<lldb::SBValue> &worklist) const {
    std::vector<lldb::SBFrame> frames;
    lldb::SBThread thread = process_.GetSelectedThread();
    if (!thread.IsValid()) {
        throw std::runtime_error("failed to get selected thread");
    }
    const uint32_t frame_count = thread.GetNumFrames();
    frames.reserve(frame_count);
    for (uint32_t i = 0; i < frame_count; ++i) {
        lldb::SBFrame frame = thread.GetFrameAtIndex(i);
        if (!frame.IsValid()) {
            throw std::runtime_error("failed to get frame at index "
                                     + std::to_string(i));
        }
        frames.emplace_back(frame);
    }
    rust::Vec<RawFrame> rust_frames;
    rust_frames.reserve(frames.size());
    for (auto &frame : frames) {
        RawFrame raw_frame;
        raw_frame.function = to_rust_string(frame.GetFunctionName());
        lldb::SBLineEntry le = frame.GetLineEntry();
        if (le.IsValid()) {
            raw_frame.file = file_spec_path(le.GetFileSpec());
            raw_frame.line = le.GetLine();
        } else {
            raw_frame.line = 0;
        }
        raw_frame.pc = frame.GetPC();
        raw_frame.sp = frame.GetSP();
        raw_frame.fp = frame.GetFP();

        auto vars
            = frame.GetVariables(/*arguments=*/true, /*locals=*/true,
                                 /*statics=*/false, /*in_scope_only=*/true);
        for (uint32_t i = 0; i < vars.GetSize(); ++i) {
            lldb::SBValue var = vars.GetValueAtIndex(i);
            if (!var.IsValid()) {
                throw std::runtime_error("failed to get variable at index "
                                         + std::to_string(i));
            }
            raw_frame.variables.push_back(
                to_raw_variable(var, visited, worklist));
        }

        rust_frames.push_back(std::move(raw_frame));
    }
    return rust_frames;
}

RawMemorySnapshot DebuggingProcess::memory_snapshot() const {
    RawMemorySnapshot snap;
    std::unordered_set<uint64_t> visited;
    std::queue<lldb::SBValue> worklist;
    snap.frames = stack_frames(visited, worklist);
    while (!worklist.empty()) {
        lldb::SBValue deref = worklist.front();
        worklist.pop();
        if (!deref.IsValid())
            continue;

        uint64_t addr = deref.GetLoadAddress();
        if (addr == 0 || addr == LLDB_INVALID_ADDRESS)
            continue;
        if (!visited.insert(addr).second)
            continue; // already visited (handles cycles!)

        // Important LLDB gotcha: SBValue::Dereference() is lazy, so probe 1
        // byte with ReadMemory to skip uninitialized / dangling / unmapped
        // pointers cleanly.
        uint8_t probe = 0;
        lldb::SBError probe_err;
        if (process_.ReadMemory(addr, &probe, 1, probe_err) != 1
            || probe_err.Fail()) {
            continue;
        }

        RawVariable obj = to_raw_variable(deref, visited, worklist);
        if (deref.GetError().Success()) {
            snap.pointees.push_back(std::move(obj));
        }
    }
    return snap;
}

rust::String lldb_version() {
    ensure_lldb_initialized();
    const char *version = lldb::SBDebugger::GetVersionString();
    return rust::String(version != nullptr ? version : "");
}

std::unique_ptr<DebugSession> create_session() {
    return std::make_unique<DebugSession>();
}

} // namespace memc

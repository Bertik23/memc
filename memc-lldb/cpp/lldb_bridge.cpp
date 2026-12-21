#include "memc-lldb/src/bridge.rs.h"

#include <lldb/API/LLDB.h>
#include <mutex>
#include <stdexcept>
#include <string>
#include <vector>

namespace memc {

namespace {

void ensure_lldb_initialized() {
    static std::once_flag init_flag;
    std::call_once(init_flag, []() { lldb::SBDebugger::Initialize(); });
}

std::string error_message(const lldb::SBError& err, const char* fallback) {
    const char* msg = err.GetCString();
    return (msg != nullptr && msg[0] != '\0') ? std::string(msg) : std::string(fallback);
}

} // namespace

DebugSession::DebugSession() {
    ensure_lldb_initialized();
    debugger_ = lldb::SBDebugger::Create(/*source_init_files=*/false);
    if (!debugger_.IsValid()) {
        throw std::runtime_error("failed to create lldb::SBDebugger");
    }
    debugger_.SetAsync(false);
}

DebugSession::~DebugSession() {
    if (debugger_.IsValid()) {
        lldb::SBDebugger::Destroy(debugger_);
    }
}

LaunchResult DebugSession::launch_and_wait(
    rust::Str exe_path,
    rust::Slice<const rust::String> args,
    rust::Str ld_preload) {
    std::string exe(exe_path.data(), exe_path.size());

    lldb::SBError err;
    lldb::SBTarget target = debugger_.CreateTarget(
        exe.c_str(),
        /*target_triple=*/nullptr,
        /*platform_name=*/nullptr,
        /*add_dependent_modules=*/true,
        err);
    if (err.Fail() || !target.IsValid()) {
        throw std::runtime_error(
            "failed to create target '" + exe + "': " + error_message(err, "unknown error"));
    }

    std::vector<std::string> owned_args;
    owned_args.reserve(args.size());
    std::vector<const char*> argv_ptrs;
    argv_ptrs.reserve(args.size() + 1);
    for (const auto& arg : args) {
        owned_args.emplace_back(arg.data(), arg.size());
        argv_ptrs.push_back(owned_args.back().c_str());
    }
    argv_ptrs.push_back(nullptr);

    lldb::SBLaunchInfo launch_info(args.empty() ? nullptr : argv_ptrs.data());

    if (!ld_preload.empty()) {
        std::string preload_env = "LD_PRELOAD=" + std::string(ld_preload.data(), ld_preload.size());
        const char* envp[] = {preload_env.c_str(), nullptr};
        launch_info.SetEnvironmentEntries(envp, /*append=*/true);
    }

    lldb::SBProcess process = target.Launch(launch_info, err);
    if (err.Fail() || !process.IsValid()) {
        debugger_.DeleteTarget(target);
        throw std::runtime_error(
            "failed to launch '" + exe + "': " + error_message(err, "unknown error"));
    }

    const uint64_t pid = static_cast<uint64_t>(process.GetProcessID());

    while (process.GetState() == lldb::eStateStopped) {
        lldb::SBError cont_err = process.Continue();
        if (cont_err.Fail()) {
            debugger_.DeleteTarget(target);
            throw std::runtime_error(
                "failed to continue process: " + error_message(cont_err, "unknown error"));
        }
    }

    const lldb::StateType final_state = process.GetState();
    const int32_t exit_status = process.GetExitStatus();
    debugger_.DeleteTarget(target);

    if (final_state != lldb::eStateExited) {
        throw std::runtime_error(
            std::string("process ended in unexpected state: ") +
            lldb::SBDebugger::StateAsCString(final_state));
    }

    return LaunchResult{pid, exit_status};
}

rust::String lldb_version() {
    ensure_lldb_initialized();
    const char* version = lldb::SBDebugger::GetVersionString();
    return rust::String(version != nullptr ? version : "");
}

std::unique_ptr<DebugSession> create_session() {
    return std::make_unique<DebugSession>();
}

} // namespace memc

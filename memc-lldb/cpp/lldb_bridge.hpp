#pragma once

#include <lldb/API/SBDebugger.h>
#include <memory>
#include <queue>
#include <unordered_set>

#include "rust/cxx.h"

namespace memc {

struct LaunchResult;
struct RawFrame;
struct RawMemorySnapshot;
struct SourceLocation;

class DebuggingProcess {
  public:
    DebuggingProcess(lldb::SBDebugger debugger, lldb::SBTarget target,
                     lldb::SBProcess process)
        : debugger_(debugger), target_(target), process_(process) {}
    ~DebuggingProcess();

    DebuggingProcess(const DebuggingProcess &) = delete;
    DebuggingProcess &operator=(const DebuggingProcess &) = delete;

    uint64_t pid() const { return process_.GetProcessID(); }
    int32_t exit_status() const { return process_.GetExitStatus(); }

    void step_over();
    void step_into();
    void step_out();
    void cont();
    void set_breakpoint(rust::Str file, uint32_t line);
    void remove_breakpoint(rust::Str file, uint32_t line);

    SourceLocation current_location() const;

    rust::Vec<uint8_t> read_memory(uint64_t address, size_t size) const;
    rust::Vec<RawFrame> stack_frames() const;
    RawMemorySnapshot memory_snapshot() const;

  private:
    lldb::SBDebugger debugger_;
    lldb::SBTarget target_;
    mutable lldb::SBProcess process_;

    rust::Vec<RawFrame> stack_frames(std::unordered_set<uint64_t> &,
                                     std::queue<lldb::SBValue> &) const;
};

class DebugSession {
  public:
    DebugSession();
    ~DebugSession();

    DebugSession(const DebugSession &) = delete;
    DebugSession &operator=(const DebugSession &) = delete;

    std::unique_ptr<DebuggingProcess>
    launch(rust::Str exe_path, rust::Slice<const rust::String> args,
           rust::Str ld_preload);

  private:
    lldb::SBDebugger debugger_;
};

rust::String lldb_version();
std::unique_ptr<DebugSession> create_session();

} // namespace memc

#pragma once

#include <lldb/API/SBDebugger.h>
#include <memory>

#include "rust/cxx.h"

namespace memc {

struct LaunchResult;

class DebugSession {
public:
    DebugSession();
    ~DebugSession();

    DebugSession(const DebugSession&) = delete;
    DebugSession& operator=(const DebugSession&) = delete;

    LaunchResult launch_and_wait(
        rust::Str exe_path,
        rust::Slice<const rust::String> args,
        rust::Str ld_preload);

private:
    lldb::SBDebugger debugger_;
};

rust::String lldb_version();
std::unique_ptr<DebugSession> create_session();

} // namespace memc

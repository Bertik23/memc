mod bridge;
pub mod memory;

use std::fmt;
use std::path::{Path, PathBuf};

use cxx::UniquePtr;

use crate::bridge::ffi;

/// Error returned by LLDB operations.
#[derive(Debug)]
pub struct LldbError {
    message: String,
}

impl LldbError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for LldbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LldbError {}

impl From<cxx::Exception> for LldbError {
    fn from(err: cxx::Exception) -> Self {
        Self::new(err.what())
    }
}

/// Configuration for launching a target executable under LLDB.
#[derive(Debug, Clone)]
pub struct LaunchOptions {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub ld_preload: Option<PathBuf>,
}

impl LaunchOptions {
    pub fn new(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            args: Vec::new(),
            ld_preload: None,
        }
    }

    pub fn with_args(mut self, args: Vec<String>) -> Self {
        self.args = args;
        self
    }

    pub fn with_ld_preload(mut self, library: impl Into<PathBuf>) -> Self {
        self.ld_preload = Some(library.into());
        self
    }
}

/// Summary of a launched target that ran to completion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchOutcome {
    pub pid: u64,
    pub exit_status: i32,
}

pub struct DebuggingProcess {
    inner: UniquePtr<bridge::ffi::DebuggingProcess>,
}

impl DebuggingProcess {
    pub fn pid(&self) -> u64 {
        self.inner.pid()
    }

    pub fn exit_status(&self) -> i32 {
        self.inner.exit_status()
    }

    pub fn cont(&mut self) -> Result<(), LldbError> {
        self.inner.pin_mut().cont()?;
        Ok(())
    }

    pub fn step_over(&mut self) -> Result<(), LldbError> {
        self.inner.pin_mut().step_over()?;
        Ok(())
    }

    pub fn step_into(&mut self) -> Result<(), LldbError> {
        self.inner.pin_mut().step_into()?;
        Ok(())
    }

    pub fn step_out(&mut self) -> Result<(), LldbError> {
        self.inner.pin_mut().step_out()?;
        Ok(())
    }

    pub fn set_breakpoint(
        &mut self,
        file: &str,
        line: u32,
    ) -> Result<(), LldbError> {
        self.inner.pin_mut().set_breakpoint(file, line)?;
        Ok(())
    }

    pub fn current_location(
        &self,
    ) -> Result<Option<ffi::SourceLocation>, LldbError> {
        let loc = self.inner.current_location()?;
        if loc.file.is_empty() && loc.line == 0 {
            Ok(None)
        } else {
            Ok(Some(loc))
        }
    }
    pub fn read_memory(
        &self,
        address: u64,
        size: usize,
    ) -> Result<Vec<u8>, LldbError> {
        Ok(self.inner.read_memory(address, size)?)
    }

    pub fn stack_frames(&self) -> Result<Vec<memory::StackFrame>, LldbError> {
        let raw_frames = self.inner.stack_frames()?;
        Ok(raw_frames.into_iter().map(Into::into).collect())
    }

    pub fn memory_snapshot(&self) -> Result<memory::MemorySnapshot, LldbError> {
        let raw_snapshot = self.inner.memory_snapshot()?;
        Ok(raw_snapshot.into())
    }
}

impl fmt::Debug for DebuggingProcess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DebuggingProcess")
            .field("pid", &self.pid())
            .field("exit_status", &self.exit_status())
            .finish()
    }
}

/// Safe Rust wrapper around an `lldb::SBDebugger` session.
pub struct Debugger {
    session: UniquePtr<bridge::ffi::DebugSession>,
}

impl Debugger {
    pub fn new() -> Result<Self, LldbError> {
        let session = bridge::ffi::create_session()?;
        Ok(Self { session })
    }

    pub fn launch(
        &mut self,
        options: &LaunchOptions,
    ) -> Result<DebuggingProcess, LldbError> {
        let exe = path_to_str(&options.executable, "executable path")?;
        let ld_preload = match &options.ld_preload {
            Some(path) => path_to_str(path, "LD_PRELOAD path")?,
            None => "",
        };

        let result =
            self.session
                .pin_mut()
                .launch(exe, &options.args, ld_preload)?;

        Ok(DebuggingProcess { inner: result })
    }
}

/// Returns the version string of the linked `liblldb` library.
pub fn lldb_version() -> String {
    bridge::ffi::lldb_version()
}

fn path_to_str<'a>(path: &'a Path, label: &str) -> Result<&'a str, LldbError> {
    path.to_str().ok_or_else(|| {
        LldbError::new(format!(
            "{label} is not valid UTF-8: {}",
            path.display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_non_empty_lldb_version() {
        let version = lldb_version();
        assert!(
            !version.trim().is_empty(),
            "expected non-empty LLDB version"
        );
    }

    #[test]
    fn fails_cleanly_for_missing_target() {
        let mut dbg = Debugger::new().expect("failed to create Debugger");
        let opts = LaunchOptions::new("/nonexistent/memc_missing_target");
        let err = dbg
            .launch(&opts)
            .expect_err("expected error for nonexistent target");
        assert!(!err.to_string().is_empty());
    }
}

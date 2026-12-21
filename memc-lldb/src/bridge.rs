#[cxx::bridge(namespace = "memc")]
pub(crate) mod ffi {
    pub(crate) struct LaunchResult {
        pub pid: u64,
        pub exit_status: i32,
    }

    unsafe extern "C++" {
        include!("lldb_bridge.hpp");

        type DebugSession;

        fn lldb_version() -> String;
        fn create_session() -> Result<UniquePtr<DebugSession>>;
        fn launch_and_wait(
            self: Pin<&mut DebugSession>,
            exe_path: &str,
            args: &[String],
            ld_preload: &str,
        ) -> Result<LaunchResult>;
    }
}

#[cxx::bridge(namespace = "memc")]
pub(crate) mod ffi {
    pub(crate) struct RawFrame {
        pub function: String,
        pub file: String,
        pub line: u32,
        pub sp: u64,
        pub fp: u64,
        pub pc: u64,
        pub variables: Vec<RawVariable>,
    }

    pub(crate) struct RawVariable {
        pub name: String,
        pub address: u64,
        pub size: usize,
        pub kind: RawValueKind,
        pub primitive: String,
        pub pointer_target: u64,
        pub pointer_pointee_type: String,
        pub struct_fields: Vec<RawVariable>,
        pub array_elements: Vec<RawVariable>,
        pub raw_bytes: Vec<u8>,
        pub children: Vec<u32>,
    }

    pub(crate) enum RawValueKind {
        Primitive,
        Pointer,
        Struct,
        Array,
        Raw,
    }

    pub(crate) struct RawMemorySnapshot {
        pub frames: Vec<RawFrame>,
        pub pointees: Vec<RawVariable>,
    }

    pub(crate) struct SourceLocation {
        pub file: String,
        pub line: u32,
    }

    unsafe extern "C++" {
        include!("lldb_bridge.hpp");

        type DebugSession;
        type DebuggingProcess;

        fn lldb_version() -> String;
        fn create_session() -> Result<UniquePtr<DebugSession>>;
        fn launch(
            self: Pin<&mut DebugSession>,
            exe_path: &str,
            args: &[String],
            ld_preload: &str,
        ) -> Result<UniquePtr<DebuggingProcess>>;

        fn pid(self: &DebuggingProcess) -> u64;
        fn exit_status(self: &DebuggingProcess) -> i32;

        fn step_over(self: Pin<&mut DebuggingProcess>) -> Result<()>;
        fn step_into(self: Pin<&mut DebuggingProcess>) -> Result<()>;
        fn step_out(self: Pin<&mut DebuggingProcess>) -> Result<()>;
        fn cont(self: Pin<&mut DebuggingProcess>) -> Result<()>;
        fn set_breakpoint(
            self: Pin<&mut DebuggingProcess>,
            file: &str,
            line: u32,
        ) -> Result<()>;

        fn remove_breakpoint(
            self: Pin<&mut DebuggingProcess>,
            file: &str,
            line: u32,
        ) -> Result<()>;

        fn current_location(self: &DebuggingProcess) -> Result<SourceLocation>;

        fn read_memory(
            self: &DebuggingProcess,
            address: u64,
            size: usize,
        ) -> Result<Vec<u8>>;
        fn stack_frames(self: &DebuggingProcess) -> Result<Vec<RawFrame>>;

        fn memory_snapshot(
            self: &DebuggingProcess,
        ) -> Result<RawMemorySnapshot>;
    }
}

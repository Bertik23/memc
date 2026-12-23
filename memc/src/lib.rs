pub mod convert;

pub use memc_lldb;
pub use memc_protocol as protocol;

/// Absolute path to the compiled `libmemc_alloc.so` LD_PRELOAD stub.
pub const ALLOC_LIB_PATH: &str = env!("MEMC_ALLOC_LIB");

/// Absolute path to the compiled sample C target binary (`sample_target`).
pub const SAMPLE_TARGET_PATH: &str = env!("MEMC_SAMPLE_TARGET");

/// Absolute path to the compiled linked-list C target binary (`linked_list_target`).
pub const LINKED_LIST_TARGET_PATH: &str = env!("MEMC_LINKED_LIST_TARGET");

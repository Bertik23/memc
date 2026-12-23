//! JSON-RPC wire protocol (NDJSON: one JSON object per line over stdin/stdout).
//!
//! - Frontend -> Backend: [`Request`] (`{"id": 1, "cmd": "...", ...}`)
//! - Backend -> Frontend: [`ServerMessage`]
//!   - [`ServerMessage::Response`] echoing the request `id`
//!   - [`ServerMessage::Event`] for unsolicited pushes (`ready`, `stopped`, `exited`, `output`)
//!
//! Example session:
//! ```json
//! <- {"kind":"event","event":"ready","memc_version":"0.1.0","lldb_version":"lldb version 23.1.7"}
//! -> {"id":1,"cmd":"launch","executable":"/path/to/bin","args":[],"preload":"/path/to/libmemc_alloc.so","breakpoints":[{"file":"linked_list.c","line":27}]}
//! <- {"kind":"response","id":1,"ok":true,"data":{"type":"launched","pid":12345}}
//! <- {"kind":"event","event":"stopped","pid":12345,"reason":{"type":"breakpoint","id":1},"function":"inspect_list","file":"linked_list.c","line":27,"pc":"0x555555555210"}
//! -> {"id":2,"cmd":"snapshot"}
//! <- {"kind":"response","id":2,"ok":true,"data":{"type":"snapshot","snapshot":{...}}}
//! -> {"id":3,"cmd":"continue"}
//! <- {"kind":"response","id":3,"ok":true,"data":{"type":"ack"}}
//! <- {"kind":"event","event":"exited","pid":12345,"exit_status":0}
//! ```

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 64-bit target address serialized as a `"0x..."` hex string to stay readable
/// and avoid IEEE-754 precision loss in JavaScript frontends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Address(pub u64);

impl Address {
    pub fn parse(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        let value = if let Some(hex) = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"))
        {
            u64::from_str_radix(hex, 16)
        } else {
            trimmed.parse::<u64>()
        };
        value
            .map(Address)
            .map_err(|_| format!("invalid address '{input}'"))
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

impl Serialize for Address {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("{:#x}", self.0))
    }
}

impl<'de> Deserialize<'de> for Address {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Address::parse(&s).map_err(serde::de::Error::custom)
    }
}

// ---------------------------------------------------------------------------
// Frontend -> Backend
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub cmd: Command,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    Launch {
        executable: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        preload: Option<String>,
        #[serde(default)]
        breakpoints: Vec<BreakpointSpec>,
    },
    SetBreakpoint {
        spec: BreakpointSpec,
    },
    RemoveBreakpoint {
        id: i32,
    },
    Continue,
    StepOver,
    StepInto,
    StepOut,
    Snapshot {
        #[serde(default)]
        max_pointees: Option<usize>,
    },
    ReadMemory {
        address: Address,
        size: usize,
    },
    Kill,
    Shutdown,

    GetSourceLocation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BreakpointSpec {
    Location { file: String, line: u32 },
    Symbol { symbol: String },
}

impl BreakpointSpec {
    pub fn parse(spec: &str) -> Result<Self, String> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Err("breakpoint spec cannot be empty".to_string());
        }
        if let Some((file, line_str)) = trimmed.rsplit_once(':')
            && !file.is_empty()
            && !file.ends_with(':')
            && let Ok(line) = line_str.parse::<u32>()
            && line > 0
        {
            return Ok(Self::Location {
                file: file.to_string(),
                line,
            });
        }
        Ok(Self::Symbol {
            symbol: trimmed.to_string(),
        })
    }
}

impl fmt::Display for BreakpointSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Location { file, line } => write!(f, "{file}:{line}"),
            Self::Symbol { symbol } => f.write_str(symbol),
        }
    }
}

// ---------------------------------------------------------------------------
// Backend -> Frontend
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerMessage {
    Response {
        id: u64,
        #[serde(flatten)]
        body: ResponseBody,
    },
    Event {
        #[serde(flatten)]
        event: Event,
    },

    Error {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ResponseBody {
    Ok { ok: bool, data: ResponseData },
    Err { ok: bool, error: String },
}

impl ResponseBody {
    pub fn ok(data: ResponseData) -> Self {
        Self::Ok { ok: true, data }
    }

    pub fn err(error: impl Into<String>) -> Self {
        Self::Err {
            ok: false,
            error: error.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResponseData {
    Ack,
    Launched { pid: u64 },
    BreakpointSet { id: i32, locations: u32 },
    Snapshot { snapshot: MemorySnapshot },
    Memory { address: Address, bytes: Vec<u8> },
    SourceLocation { location: Option<SourceLocation> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub struct SourceLocation {
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Ready {
        memc_version: String,
        lldb_version: String,
    },
    Stopped {
        pid: u64,
        reason: StopReason,
        function: Option<String>,
        file: Option<String>,
        line: Option<u32>,
        pc: Address,
    },
    Exited {
        pid: u64,
        exit_status: i32,
    },
    Output {
        stream: OutputStream,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StopReason {
    Breakpoint { id: i32 },
    Step,
    Signal { number: i32 },
    Exception,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputStream {
    Stdout,
    Stderr,
}

// ---------------------------------------------------------------------------
// Memory Snapshot DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemorySnapshot {
    pub frames: Vec<StackFrame>,
    #[serde(default)]
    pub globals: Vec<Variable>,
    #[serde(default)]
    pub heap: BTreeMap<Address, HeapBlock>,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackFrame {
    pub function: String,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub sp: Address,
    pub fp: Address,
    pub pc: Address,
    pub variables: Vec<Variable>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    #[serde(default)]
    pub type_name: Option<String>,
    pub address: Option<Address>,
    pub size: usize,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Value {
    Primitive {
        value: String,
    },
    Pointer {
        target: Address,
        pointee_type: String,
    },
    Struct {
        fields: Vec<Variable>,
    },
    Array {
        elements: Vec<Variable>,
    },
    Raw {
        bytes: Vec<u8>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AllocStatus {
    Live,
    Lost,
    Freed,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeapBlock {
    pub address: Address,
    pub size: usize,
    pub status: AllocStatus,
    #[serde(default)]
    pub type_name: Option<String>,
    #[serde(default)]
    pub value: Option<Value>,
    #[serde(default)]
    pub data: Vec<u8>,
}

impl From<memc_lldb::memory::Value> for Value {
    fn from(val: memc_lldb::memory::Value) -> Self {
        match val {
            memc_lldb::memory::Value::Primitive(value) => {
                Self::Primitive { value }
            }
            memc_lldb::memory::Value::Pointer {
                target,
                pointee_type,
            } => Self::Pointer {
                target: Address(target),
                pointee_type,
            },
            memc_lldb::memory::Value::Struct { fields } => Self::Struct {
                fields: fields.into_iter().map(Into::into).collect(),
            },
            memc_lldb::memory::Value::Array { elements } => Self::Array {
                elements: elements.into_iter().map(Into::into).collect(),
            },
            memc_lldb::memory::Value::Raw(bytes) => Self::Raw { bytes },
        }
    }
}

impl From<memc_lldb::memory::Variable> for Variable {
    fn from(var: memc_lldb::memory::Variable) -> Self {
        let address = (var.address != u64::MAX).then_some(Address(var.address));
        Self {
            name: var.name,
            type_name: None,
            address,
            size: var.size,
            value: var.value.into(),
        }
    }
}

impl From<memc_lldb::memory::StackFrame> for StackFrame {
    fn from(frame: memc_lldb::memory::StackFrame) -> Self {
        Self {
            function: frame.function,
            file: frame.file,
            line: frame.line,
            sp: Address(frame.sp),
            fp: Address(frame.fp),
            pc: Address(frame.pc),
            variables: frame.variables.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<memc_lldb::memory::MemorySnapshot> for MemorySnapshot {
    fn from(snap: memc_lldb::memory::MemorySnapshot) -> Self {
        let frames = snap.frames.into_iter().map(Into::into).collect();
        let mut heap: BTreeMap<Address, HeapBlock> = snap
            .heap
            .into_iter()
            .map(|(addr, block)| {
                let address = Address(addr);
                (
                    address,
                    HeapBlock {
                        address,
                        size: block.size,
                        status: AllocStatus::Unknown,
                        type_name: None,
                        value: None,
                        data: block.data,
                    },
                )
            })
            .collect();

        // Pointees currently collected into `snap.globals` are dereferenced heap objects.
        for pointee in snap.globals {
            let address = Address(pointee.address);
            let block = HeapBlock {
                address,
                size: pointee.size,
                status: AllocStatus::Unknown,
                type_name: None,
                value: Some(pointee.value.into()),
                data: Vec::new(),
            };
            heap.insert(address, block);
        }

        Self {
            frames,
            globals: Vec::new(),
            heap,
            truncated: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_serializes_as_hex_string() {
        let addr = Address(0x7fff_ffff_e380);
        let json = serde_json::to_string(&addr).unwrap();
        assert_eq!(json, "\"0x7fffffffe380\"");
        let parsed: Address = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, addr);
    }

    #[test]
    fn request_and_response_round_trip() {
        let req = Request {
            id: 7,
            cmd: Command::Launch {
                executable: "/tmp/a.out".into(),
                args: vec!["--flag".into()],
                preload: None,
                breakpoints: vec![
                    BreakpointSpec::parse("linked_list.c:27").unwrap(),
                    BreakpointSpec::parse("main").unwrap(),
                ],
            },
        };
        let line = serde_json::to_string(&req).unwrap();
        let decoded: Request = serde_json::from_str(&line).unwrap();
        assert_eq!(decoded, req);

        let resp = ServerMessage::Response {
            id: 7,
            body: ResponseBody::ok(ResponseData::Launched { pid: 42 }),
        };
        let resp_line = serde_json::to_string(&resp).unwrap();
        let decoded_resp: ServerMessage =
            serde_json::from_str(&resp_line).unwrap();
        assert_eq!(decoded_resp, resp);
    }
}

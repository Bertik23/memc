use crate::bridge::ffi;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct MemorySnapshot {
    pub frames: Vec<StackFrame>,
    pub globals: Vec<Variable>,
    pub heap: BTreeMap<u64, HeapBlock>,
}

#[derive(Debug, Clone)]
pub struct StackFrame {
    pub function: String,
    pub file: Option<String>,
    pub variables: Vec<Variable>,
    pub line: Option<u32>,
    pub sp: u64,
    pub fp: u64,
    pub pc: u64,
}

#[derive(Debug, Clone)]
pub struct Variable {
    pub name: String,
    pub address: u64,
    // Size in bytes
    pub size: usize,
    pub value: Value,
}

#[derive(Debug, Clone)]
pub enum Value {
    Primitive(String),
    Pointer { target: u64, pointee_type: String },
    Struct { fields: Vec<Variable> },
    Array { elements: Vec<Variable> },
    Raw(Vec<u8>),
}

#[derive(Debug, Clone)]
pub struct HeapBlock {
    pub address: u64,
    pub size: usize,
    pub data: Vec<u8>,
}

impl From<ffi::RawFrame> for StackFrame {
    fn from(raw: ffi::RawFrame) -> Self {
        Self {
            function: raw.function,
            file: if raw.file.is_empty() {
                None
            } else {
                Some(raw.file)
            },
            variables: raw.variables.into_iter().map(Variable::from).collect(),
            line: if raw.line == 0 { None } else { Some(raw.line) },
            sp: raw.sp,
            fp: raw.fp,
            pc: raw.pc,
        }
    }
}

impl From<ffi::RawVariable> for Variable {
    fn from(raw: ffi::RawVariable) -> Self {
        let value = match raw.kind {
            ffi::RawValueKind::Primitive => Value::Primitive(raw.primitive),
            ffi::RawValueKind::Pointer => Value::Pointer {
                target: raw.pointer_target,
                pointee_type: raw.pointer_pointee_type,
            },
            ffi::RawValueKind::Struct => Value::Struct {
                fields: raw
                    .struct_fields
                    .into_iter()
                    .map(Variable::from)
                    .collect(),
            },
            ffi::RawValueKind::Array => Value::Array {
                elements: raw
                    .array_elements
                    .into_iter()
                    .map(Variable::from)
                    .collect(),
            },
            ffi::RawValueKind::Raw => Value::Raw(raw.raw_bytes),
            ffi::RawValueKind { repr: _ } => Value::Raw(raw.raw_bytes), // Fallback for unknown kinds
        };

        Self {
            name: raw.name,
            address: raw.address,
            size: raw.size,
            value,
        }
    }
}

impl From<ffi::RawMemorySnapshot> for MemorySnapshot {
    fn from(raw: ffi::RawMemorySnapshot) -> Self {
        let frames = raw.frames.into_iter().map(StackFrame::from).collect();
        let globals = raw.pointees.into_iter().map(Variable::from).collect();
        let heap = BTreeMap::new(); // Placeholder, as heap blocks are not provided in RawMemorySnapshot

        Self {
            frames,
            globals,
            heap,
        }
    }
}

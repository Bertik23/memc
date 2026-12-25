use std::collections::BTreeMap;

use memc_protocol::{
    Address, AllocStatus, HeapBlock, MemorySnapshot, StackFrame, Value,
    Variable,
};

pub fn value_to_protocol(val: memc_lldb::memory::Value) -> Value {
    match val {
        memc_lldb::memory::Value::Primitive(value) => {
            Value::Primitive { value }
        }
        memc_lldb::memory::Value::Pointer {
            target,
            pointee_type,
        } => Value::Pointer {
            target: Address(target),
            pointee_type,
        },
        memc_lldb::memory::Value::Struct { fields } => Value::Struct {
            fields: fields.into_iter().map(variable_to_protocol).collect(),
        },
        memc_lldb::memory::Value::Array { elements } => Value::Array {
            elements: elements.into_iter().map(variable_to_protocol).collect(),
        },
        memc_lldb::memory::Value::Raw(bytes) => Value::Raw { bytes },
    }
}

pub fn variable_to_protocol(var: memc_lldb::memory::Variable) -> Variable {
    let address = (var.address != u64::MAX).then_some(Address(var.address));
    Variable {
        name: var.name,
        type_name: None,
        address,
        size: var.size,
        value: value_to_protocol(var.value),
    }
}

pub fn frame_to_protocol(frame: memc_lldb::memory::StackFrame) -> StackFrame {
    StackFrame {
        function: frame.function,
        file: frame.file,
        line: frame.line,
        sp: Address(frame.sp),
        fp: Address(frame.fp),
        pc: Address(frame.pc),
        variables: frame
            .variables
            .into_iter()
            .map(variable_to_protocol)
            .collect(),
    }
}

pub fn snapshot_to_protocol(
    snap: memc_lldb::memory::MemorySnapshot,
) -> MemorySnapshot {
    let frames = snap.frames.into_iter().map(frame_to_protocol).collect();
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
            value: Some(value_to_protocol(pointee.value)),
            data: Vec::new(),
        };
        // TODO: This is bulshit, that AI wrote, need to fix
        heap.insert(address, block);
    }

    MemorySnapshot {
        frames,
        globals: Vec::new(),
        heap,
        truncated: false,
    }
}

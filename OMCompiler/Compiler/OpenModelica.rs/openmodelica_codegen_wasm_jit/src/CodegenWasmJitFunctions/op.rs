//! The instruction and value types of generated code: wasm instructions, plus
//! the operations and the type whose width follows the target's pointers.

use super::*;

/// `Ptr` is an address or a heap handle: an `i32` in wasm, pointer-sized in a
/// native target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum VTy {
    I32,
    F64,
    Ptr,
}

impl VTy {
    pub(crate) fn val(self) -> we::ValType {
        match self {
            VTy::I32 | VTy::Ptr => we::ValType::I32,
            VTy::F64 => we::ValType::F64,
        }
    }
}

impl From<WTy> for VTy {
    fn from(w: WTy) -> Self {
        match w {
            WTy::I32 => VTy::I32,
            WTy::F64 => VTy::F64,
        }
    }
}

pub(crate) trait SigVTy {
    fn vty(&self) -> VTy;
}

impl SigVTy for SigTy {
    fn vty(&self) -> VTy {
        match self {
            SigTy::Real => VTy::F64,
            SigTy::Int | SigTy::Bool => VTy::I32,
            SigTy::Str | SigTy::Array { .. } | SigTy::Record { .. } | SigTy::Ptr | SigTy::Func { .. } => VTy::Ptr,
        }
    }
}

/// A function of the C simulation runtime.
#[derive(Debug)]
pub(crate) struct CFn {
    pub(crate) name: &'static str,
    pub(crate) params: &'static [VTy],
    pub(crate) result: Option<VTy>,
}

#[derive(Clone, Debug)]
pub(crate) enum Op {
    Wasm(we::Instruction<'static>),
    /// Load a `Ptr` from the address on the stack plus the byte offset.
    PtrLoad(u32),
    /// Store a `Ptr` at the address plus the byte offset: `[address, value]`.
    PtrStore(u32),
    /// Native code only: call a function of the C runtime.
    CCall(&'static CFn),
    /// Native code only: push the address of a constant C string.
    CStr(Arc<str>),
    /// Native code only: push the address of a constant `int` array.
    CInts(Arc<[i32]>),
}

impl From<we::Instruction<'static>> for Op {
    fn from(i: we::Instruction<'static>) -> Self {
        Op::Wasm(i)
    }
}

impl Op {
    pub(crate) fn wasm(self) -> we::Instruction<'static> {
        match self {
            Op::Wasm(i) => i,
            Op::PtrLoad(off) => we::Instruction::I32Load(mem_arg(off, 2)),
            Op::PtrStore(off) => we::Instruction::I32Store(mem_arg(off, 2)),
            Op::CCall(_) | Op::CStr(_) | Op::CInts(_) => unreachable!("native operation in a wasm module"),
        }
    }
}

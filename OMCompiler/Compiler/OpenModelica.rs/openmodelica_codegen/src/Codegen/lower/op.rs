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

/// A C function: of the simulation runtime, or a generated Modelica function.
#[derive(Debug)]
pub(crate) struct CFn {
    pub(crate) name: std::borrow::Cow<'static, str>,
    pub(crate) params: std::borrow::Cow<'static, [VTy]>,
    pub(crate) result: Option<VTy>,
    /// The structs passed by value.
    pub(crate) agg: Option<Arc<CAggSig>>,
}

/// A C struct: its size and the offsets and types of its scalar members.
#[derive(Debug, PartialEq)]
pub(crate) struct CAgg {
    pub(crate) size: u32,
    pub(crate) fields: Vec<(u32, VTy)>,
}

/// The structs of a C signature that pass by value. A `Ptr` parameter with a
/// struct points at it; with a struct result, parameter 0 points at where the
/// result goes and the function has no other result.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct CAggSig {
    pub(crate) params: Vec<Option<Arc<CAgg>>>,
    pub(crate) result: Option<Arc<CAgg>>,
    /// In a definition: the pointer parameters to a struct that nothing changes
    /// during the call, and its size.
    pub(crate) inputs: Vec<(usize, u32)>,
}

impl CFn {
    /// [`Self::runtime`] with parameter types known only at compile time.
    pub(crate) fn runtime_owned(name: &'static str, params: &[VTy], result: Option<VTy>) -> Self {
        CFn {
            name: std::borrow::Cow::Borrowed(name),
            params: params.to_vec().into(),
            result,
            agg: None,
        }
    }

    pub(crate) const fn runtime(name: &'static str, params: &'static [VTy], result: Option<VTy>) -> Self {
        CFn {
            name: std::borrow::Cow::Borrowed(name),
            params: std::borrow::Cow::Borrowed(params),
            result,
            agg: None,
        }
    }
}

/// `x * y + z` with one rounding if the CPU can, with the signs of `x * y` and
/// `z`. The operands are `[x, y, z]`, or `[z, x, y]`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct MulAdd {
    pub(crate) addend_first: bool,
    pub(crate) neg_product: bool,
    pub(crate) neg_addend: bool,
}

/// The `base_array_t` of a constant array, which owns nothing.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) struct CArray {
    pub(crate) ndims: u32,
    /// The block of the sizes, which starts with its reference count.
    pub(crate) sizes: Arc<[u8]>,
    pub(crate) data: Arc<[u8]>,
}

impl CArray {
    /// The addresses in the struct: their offset, the constant bytes that they
    /// point into, and where.
    pub(crate) fn addresses(&self) -> [(u32, &Arc<[u8]>, u32); 2] {
        [
            (c_arrays::dim_size_off(), &self.sizes, c_layout::ptr_size()),
            (c_arrays::data_off(), &self.data, 0),
        ]
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Op {
    Wasm(we::Instruction<'static>),
    /// Load a `Ptr` from the address on the stack plus the byte offset.
    PtrLoad(u32),
    /// Store a `Ptr` at the address plus the byte offset: `[address, value]`.
    PtrStore(u32),
    /// Call a C function.
    CCall(Arc<CFn>),
    /// Call the C function whose address is on the stack, above its arguments.
    CCallPtr(Arc<CFn>),
    /// Push the address of a constant C string.
    CStr(Arc<str>),
    /// Push the address of a constant `int` array.
    CInts(Arc<[i32]>),
    /// Push the address of constant bytes, aligned to 8.
    CConst(Arc<[u8]>),
    /// Push the address of a constant `base_array_t`.
    CArray(Arc<CArray>),
    /// Push the address of a variable of the C runtime.
    CSymbol(&'static str),
    /// Push the address of the constant with this name.
    CNamed(Arc<str>),
    /// `[address, index]` to `address + index * scale`.
    PtrIndex(u32),
    F64MulAdd(MulAdd),
    /// Push a C `long`.
    CLong(i32),
    /// Push a C `size_t`.
    CSize(u32),
    /// Push the address of a C function.
    CFnAddr(Arc<CFn>),
    /// Push the address of this many bytes of the stack frame.
    CScratch(u32),
    /// Push the address of the `int` with this number, which starts at 0 and
    /// lives as long as the program.
    CStatic(u32),
}

impl From<we::Instruction<'static>> for Op {
    fn from(i: we::Instruction<'static>) -> Self {
        Op::Wasm(i)
    }
}

thread_local! {
    static DECLINE_DETAIL: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Say what the lowering could not lower, for the error message.
pub(crate) fn note_decline(detail: impl FnOnce() -> String) {
    DECLINE_DETAIL.with(|d| *d.borrow_mut() = Some(detail()));
}

/// Add the function that the note is about.
pub(crate) fn note_decline_in(function: &str) {
    DECLINE_DETAIL.with(|d| {
        let mut d = d.borrow_mut();
        *d = Some(match d.take() {
            Some(detail) => format!("{detail} in {function}"),
            None => format!("in {function}"),
        });
    });
}

pub(crate) fn take_decline_detail() -> Option<String> {
    DECLINE_DETAIL.with(|d| d.borrow_mut().take())
}

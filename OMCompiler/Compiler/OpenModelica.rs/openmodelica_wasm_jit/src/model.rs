//! The prepared model the codegen hands to the engine, and the driver-selection
//! knobs. `SimModel` is built by the codegen and consumed by [`crate::sim_runtime`].

use openmodelica_sim_meta::WTy;

#[cfg(target_arch = "wasm32")]
pub type ModelCompileJob = Result<crate::sim_runtime::Module, String>;

/// One resolved `external "C"` library, read at codegen time so a run needs no
/// filesystem.
#[derive(Clone)]
pub struct ExtLibrary {
    pub name: String,
    pub bytes: Vec<u8>,
    /// A prebuilt library a `Library` annotation named, so every run loads the same
    /// bytes: worth an on-disk AOT artifact. False for one compiled out of a
    /// model's own `Include` sources.
    pub fixed: bool,
}

/// A user-settable parameter (an editable initial condition): display name, unit,
/// and `SimData` slot so an `-override=name=value` can write it.
#[derive(Clone)]
pub struct EditableParam {
    pub name: String,
    pub comment: String,
    pub unit: String,
    /// The unit it is preferably shown and typed in, a display unit of `unit`.
    pub display_unit: String,
    /// FMI's `relativeQuantity`: a difference in the unit, so a conversion to a
    /// display unit scales it but adds no offset.
    pub relative_quantity: bool,
    pub off: u32,
    pub wty: WTy,
    /// A state's start value (vs. a plain parameter): overridden after `functionInitStartValues`.
    pub is_start: bool,
    /// A Boolean quantity: reads an `-override` value C's `read_value_bool` way.
    pub is_bool: bool,
    /// A String quantity: `off` holds a runtime-String handle, so an `-override`
    /// value is assigned as bytes rather than read as a number.
    pub is_string: bool,
    /// Enumeration literal names (1-based index → name), empty for non-enum.
    pub enum_names: Vec<String>,
}

#[cfg(feature = "jit")]
static SINGLE_THREADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The largest function body in a wasm module and the size of its code; see
/// `sim_runtime::select_engine_for`. Walks the code section's length prefixes
/// only. An unparsable module reports 0 and leaves the compiler to report the
/// real problem.
pub fn code_size(wasm: &[u8]) -> (usize, usize) {
    fn uleb(b: &[u8], i: &mut usize) -> Option<usize> {
        let (mut v, mut shift) = (0usize, 0u32);
        loop {
            let byte = *b.get(*i)?;
            *i += 1;
            v |= ((byte & 0x7f) as usize) << shift;
            if byte & 0x80 == 0 {
                return Some(v);
            }
            shift += 7;
            if shift > 63 {
                return None;
            }
        }
    }
    fn scan(wasm: &[u8]) -> Option<(usize, usize)> {
        let mut i = 8; // magic + version
        while i < wasm.len() {
            let id = *wasm.get(i)?;
            i += 1;
            let size = uleb(wasm, &mut i)?;
            if id != 10 {
                i = i.checked_add(size)?;
                continue;
            }
            let mut max = 0;
            let n = uleb(wasm, &mut i)?;
            for _ in 0..n {
                let body = uleb(wasm, &mut i)?;
                max = max.max(body);
                i = i.checked_add(body)?;
            }
            return Some((max, size));
        }
        Some((0, 0))
    }
    scan(wasm).unwrap_or((0, 0))
}

/// Set from `-n`: one processor means no parallel module compilation. Library
/// testing runs many omc processes at once with `-n=1`, each under a limit on
/// its address space.
#[cfg(feature = "jit")]
pub fn set_single_threaded(on: bool) {
    SINGLE_THREADED.store(on, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "jit")]
pub fn single_threaded() -> bool {
    SINGLE_THREADED.load(std::sync::atomic::Ordering::Relaxed)
}

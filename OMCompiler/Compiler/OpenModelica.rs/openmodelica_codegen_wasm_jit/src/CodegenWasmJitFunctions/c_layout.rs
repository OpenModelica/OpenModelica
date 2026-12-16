//! The layout of the C runtime's structs for a target: the offsets that
//! `offset_of!` on the mirror `abi.rs` gives for the host, computed from the C
//! types of the fields (`build.rs`) and a description of the target.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::LazyLock;

use super::c_data::abi;

include!(concat!(env!("OUT_DIR"), "/c_layout_defs.rs"));

/// The C type of a field.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Ty {
    /// A number of this many bytes, aligned to its size.
    Fixed(u32),
    Ptr,
    /// `size_t`.
    Size,
    /// `long`.
    Long,
    /// A type the target describes.
    Opaque(&'static str),
    Struct(&'static str),
    Array(&'static Ty, u32),
}

/// When a struct or field exists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Gate {
    Always,
    /// Not in an FMU's minimal runtime.
    NotFmi,
}

/// A target: the widths of the values in its pointers and `long`s, and
/// whether it has the FMU runtime's structs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Target {
    pub ptr: u32,
    pub long: u32,
    pub fmi: bool,
}

pub(crate) const HOST: Target = Target {
    ptr: size_of::<usize>() as u32,
    long: size_of::<core::ffi::c_long>() as u32,
    fmi: cfg!(omc_fmi_runtime),
};

/// wasm32-wasip1 with wasi-libc.
pub(crate) const WASM32_WASIP1: Target = Target {
    ptr: 4,
    long: 4,
    fmi: false,
};

/// The offsets of the fields of a struct, its size and its alignment.
#[derive(Debug)]
pub(crate) struct Layout {
    pub size: u32,
    pub align: u32,
    pub fields: HashMap<&'static str, (u32, Ty)>,
}

fn present(gate: Gate, target: &Target) -> bool {
    match gate {
        Gate::Always => true,
        Gate::NotFmi => !target.fmi,
    }
}

fn round_up(n: u32, align: u32) -> u32 {
    n.div_ceil(align) * align
}

fn size_align(ty: &Ty, target: &Target, layouts: &mut HashMap<&'static str, Layout>) -> Option<(u32, u32)> {
    Some(match ty {
        Ty::Fixed(n) => (*n, *n),
        // `OMC_W` and `OMC_W16` (util/omc_abi.h).
        Ty::Ptr | Ty::Size | Ty::Long => (8, 8),
        Ty::Opaque("rtclock_t") => (16, 8),
        Ty::Opaque(_) => return None,
        Ty::Struct(name) => {
            let l = layout_of(name, target, layouts)?;
            (l.size, l.align)
        }
        Ty::Array(elem, n) => {
            let (size, align) = size_align(elem, target, layouts)?;
            (size * n, align)
        }
    })
}

fn layout_of<'a>(
    name: &'static str,
    target: &Target,
    layouts: &'a mut HashMap<&'static str, Layout>,
) -> Option<&'a Layout> {
    if !layouts.contains_key(name) {
        let (_, gate, fields) = STRUCTS.iter().find(|(n, ..)| *n == name)?;
        if !present(*gate, target) {
            return None;
        }
        let (mut offset, mut align) = (0, 1);
        let mut out = HashMap::new();
        for (field, ty, gate) in fields.iter() {
            if !present(*gate, target) {
                continue;
            }
            let (size, a) = size_align(ty, target, layouts)?;
            offset = round_up(offset, a);
            out.insert(*field, (offset, *ty));
            offset += size;
            align = align.max(a);
        }
        layouts.insert(
            name,
            Layout {
                size: round_up(offset, align),
                align,
                fields: out,
            },
        );
    }
    layouts.get(name)
}

/// A struct of `abi.rs`.
pub(crate) trait CStruct {
    const NAME: &'static str;
}

/// The layouts of all structs for a target.
pub(crate) struct Layouts(HashMap<&'static str, Layout>, Target);

impl Layouts {
    fn new(target: &Target) -> Self {
        let mut layouts = HashMap::new();
        for (name, ..) in STRUCTS {
            layout_of(name, target, &mut layouts);
        }
        Layouts(layouts, *target)
    }

    /// The offset of `path` (a field, then members of nested structs) in struct
    /// `name`, `None` if the target does not have it.
    pub(crate) fn offset(&self, name: &'static str, path: &[&str]) -> Option<u32> {
        let mut name = name;
        let mut total = 0;
        for part in path {
            let (offset, ty) = *self.0.get(name)?.fields.get(part)?;
            total += offset;
            if let Ty::Struct(inner) = ty {
                name = inner;
            }
        }
        Some(total)
    }

    pub(crate) fn size(&self, name: &'static str) -> Option<u32> {
        self.0.get(name).map(|l| l.size)
    }
}

static HOST_LAYOUTS: LazyLock<Layouts> = LazyLock::new(|| Layouts::new(&HOST));
pub(crate) static WASM32_LAYOUTS: LazyLock<Layouts> = LazyLock::new(|| Layouts::new(&WASM32_WASIP1));
/// The FMU runtime of a 64-bit target with an 8-byte `long`.
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub(crate) static FMU_LP64_LAYOUTS: LazyLock<Layouts> = LazyLock::new(|| {
    Layouts::new(&Target {
        ptr: 8,
        long: 8,
        fmi: true,
    })
});
/// The FMU runtime of 64-bit Windows.
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub(crate) static FMU_LLP64_LAYOUTS: LazyLock<Layouts> = LazyLock::new(|| {
    Layouts::new(&Target {
        ptr: 8,
        long: 4,
        fmi: true,
    })
});

thread_local! {
    static CURRENT: Cell<&'static Layouts> = Cell::new(&HOST_LAYOUTS);
}

/// Runs `f` with the layouts of the target the code is generated for.
pub(crate) fn with_target<R>(layouts: &'static Layouts, f: impl FnOnce() -> R) -> R {
    struct Restore(&'static Layouts);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(self.0);
        }
    }
    let _restore = Restore(CURRENT.replace(layouts));
    f()
}

/// The layouts of the target the code is generated for.
pub(crate) fn current() -> &'static Layouts {
    CURRENT.get()
}

/// Whether the code is for wasm32.
pub(crate) fn is_wasm32() -> bool {
    std::ptr::eq(CURRENT.get(), &*WASM32_LAYOUTS)
}

/// Whether the code is for the minimal runtime of an FMU.
pub(crate) fn is_fmi() -> bool {
    CURRENT.get().1.fmi
}

/// `sizeof(void*)` of the target the code is generated for.
pub(crate) fn ptr_size() -> u32 {
    CURRENT.get().1.ptr
}

/// `sizeof(long)` of the target the code is generated for.
pub(crate) fn long_size() -> u32 {
    CURRENT.get().1.long
}

/// A pointer-sized integer as the target stores it.
pub(crate) fn word_bytes(v: i64) -> Vec<u8> {
    v.to_le_bytes()[..ptr_size() as usize].to_vec()
}

/// A C `long` as the target stores it.
pub(crate) fn long_bytes(v: i64) -> Vec<u8> {
    v.to_le_bytes()[..long_size() as usize].to_vec()
}

pub(crate) fn offset<T: CStruct>(path: &[&str]) -> usize {
    CURRENT
        .get()
        .offset(T::NAME, path)
        .unwrap_or_else(|| panic!("{}.{} is not in the target's layout", T::NAME, path.join("."))) as usize
}

pub(crate) fn c_size<T: CStruct>() -> usize {
    CURRENT
        .get()
        .size(T::NAME)
        .unwrap_or_else(|| panic!("{} is not in the target's layout", T::NAME)) as usize
}

/// `offset_of!` for the target the code is generated for.
macro_rules! c_offset {
    ($t:ty, $($f:ident).+) => {{
        let _ = ::core::mem::offset_of!($t, $($f).+);
        $crate::CodegenWasmJitFunctions::c_layout::offset::<$t>(&[$(stringify!($f)),+])
    }};
}
pub(crate) use c_offset;

/// Every struct with its size and fields, for a check against a C compiler.
#[cfg(test)]
fn all(layouts: &Layouts) -> Vec<(&'static str, u32, Vec<(&'static str, u32)>)> {
    STRUCTS
        .iter()
        .filter_map(|(name, ..)| {
            let l = layouts.0.get(name)?;
            let mut fields: Vec<(&'static str, u32)> = l.fields.iter().map(|(f, (o, _))| (*f, *o)).collect();
            fields.sort_by_key(|(_, o)| *o);
            Some((*name, l.size, fields))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_layout_is_offset_of() {
        let mut wrong = Vec::new();
        for (name, field, value) in host() {
            let computed = match field {
                "" => HOST_LAYOUTS.size(name),
                _ => HOST_LAYOUTS.offset(name, &field.split('.').collect::<Vec<_>>()),
            };
            if computed != Some(value as u32) {
                wrong.push(format!("{name}.{field}: {computed:?} != {value}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// `OMC_W` gives every target the same layout.
    #[test]
    fn layout_is_the_same_for_every_target() {
        let windows = Layouts::new(&Target {
            ptr: 8,
            long: 4,
            fmi: false,
        });
        let mut wrong = Vec::new();
        for other in [&*WASM32_LAYOUTS, &windows] {
            for (name, size, fields) in all(&HOST_LAYOUTS) {
                for (field, offset) in fields {
                    let theirs = other.offset(name, &[field]);
                    if theirs.is_some_and(|o| o != offset) {
                        wrong.push(format!("{name}.{field}: {offset} != {theirs:?}"));
                    }
                }
                if other.size(name) != Some(size) {
                    wrong.push(format!("sizeof({name}): {size} != {:?}", other.size(name)));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn c_offset_follows_the_target() {
        let host = c_offset!(abi::DATA, simulationInfo);
        let wasm = with_target(&WASM32_LAYOUTS, || c_offset!(abi::DATA, simulationInfo));
        assert_eq!(host, core::mem::offset_of!(abi::DATA, simulationInfo));
        assert_eq!(Some(wasm as u32), WASM32_LAYOUTS.offset("DATA", &["simulationInfo"]));
        assert_eq!(c_offset!(abi::DATA, simulationInfo), host);
    }

    /// `cargo test print_wasm32_asserts -- --ignored --nocapture` prints
    /// `_Static_assert`s to compile with `clang --target=wasm32-wasip1`.
    #[test]
    #[ignore]
    fn print_wasm32_asserts() {
        for (name, size, fields) in all(&WASM32_LAYOUTS) {
            let c = match name {
                "OpenModelicaGeneratedFunctionCallbacks" => format!("struct {name}"),
                _ => name.to_string(),
            };
            println!("_Static_assert(sizeof({c}) == {size}, \"{name}\");");
            for (field, offset) in fields {
                let field = if field == "ty" { "type" } else { field };
                println!("_Static_assert(offsetof({c}, {field}) == {offset}, \"{name}.{field}\");");
            }
        }
    }
}

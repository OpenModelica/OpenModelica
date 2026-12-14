//! Array objects: element addressing, literals, constant runs, ranges.

use super::*;

/// The constant per-axis sizes of an array `DAE.Type`, flattening nested
/// `T_ARRAY`s (a rectangular array may be one `T_ARRAY` with several `dims` or a
/// nest of `T_ARRAY`s). Fails on a non-constant dimension (`:` / expression).
pub(super) fn const_dims(ty: &DAE::Type) -> Result<Vec<u32>> {
    let DAE::Type::T_ARRAY { ty: elem, dims } = ty else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for d in &**dims {
        match &**d {
            DAE::Dimension::DIM_INTEGER { integer } if *integer >= 0 => out.push(*integer as u32),
            _other => return Err("CodegenWasmJit: array construction needs constant dimensions"),
        }
    }
    out.extend(const_dims(elem)?);
    Ok(out)
}

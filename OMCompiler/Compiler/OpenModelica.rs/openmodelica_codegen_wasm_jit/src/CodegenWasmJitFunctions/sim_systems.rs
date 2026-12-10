//! Torn linear/nonlinear *simulation-equation* system lowering, split out of the
//! function-body lowering in the parent module. A child module of
//! `CodegenWasmJitFunctions`, so it reaches the
//! shared lowering primitives (`FnCtx`, `compile_exp`, `coerce`, `mem_arg`, …)
//! through `super::*` without widening their visibility.

use metamodelica::Result;

use openmodelica_frontend_types::DAE;
use wasm_encoder as we;

use super::*;

/// C's `OLD_<i>` backup of the outputs an inverse algorithm must not change.
pub(crate) fn backup_known_outputs(
    ctx: &mut FnCtx,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
) -> Result<Vec<(u32, WTy)>> {
    let mut saved = Vec::with_capacity(crefs.len());
    for cr in crefs {
        let wty = compile_sim_cref_read(ctx, cr)?
            .ok_or("CodegenWasmJit: inverse-algorithm output is not a simulation variable")?;
        let t = ctx.alloc_temp(wty);
        ctx.emit(we::Instruction::LocalSet(t));
        saved.push((t, wty));
    }
    Ok(saved)
}

/// Put the [`backup_known_outputs`] values back.
pub(crate) fn restore_known_outputs(
    ctx: &mut FnCtx,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
    saved: &[(u32, WTy)],
) -> Result<()> {
    for (cr, &(local, wty)) in crefs.iter().zip(saved) {
        if !compile_sim_cref_assign(ctx, cr, RhsSource::Temp { local, wty })? {
            return Err("CodegenWasmJit: inverse-algorithm output is not a simulation variable");
        }
    }
    Ok(())
}

//! Modelica functions with the ABI of `_functions.c`: `omc_<path>(threadData,
//! inputs, pointers to the outputs after the first)` returns the first output.

use super::*;

/// What the body of a function of `_functions.c` needs.
pub(crate) struct NativeFn {
    /// The level of the block whose end is C's `_return:`.
    pub(super) return_level: u32,
    /// The generated functions a call can reach.
    pub(super) functions: Arc<HashMap<String, c_runtime::CFunction>>,
}

pub(crate) struct NativeFunction {
    pub(crate) name: String,
    pub(crate) params: Vec<VTy>,
    pub(crate) result: Option<VTy>,
    pub(crate) locals: Vec<VTy>,
    pub(crate) ops: Vec<Op>,
}

const NOT_SCALAR: &str = "CodegenNative: function with a variable that is not a scalar";

pub(crate) fn compile_native_function(
    f: &SimCodeFunction::Function::Function,
    functions: &Arc<HashMap<String, c_runtime::CFunction>>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<NativeFunction> {
    use we::Instruction as I;
    let SimCodeFunction::Function::Function::FUNCTION {
        name,
        outVars,
        functionArguments,
        variableDeclarations,
        body,
        ..
    } = f
    else {
        return Err("CodegenNative: only a function with an algorithm is lowered");
    };
    let scalar = |t: &SigTy| matches!(t, SigTy::Real | SigTy::Int | SigTy::Bool);
    let mut locals: HashMap<String, (u32, SigTy)> = HashMap::default();
    let mut params = vec![VTy::Ptr];
    for v in &**functionArguments {
        let (n, t) = var_name_ty(v)?;
        if !scalar(&t) {
            return Err(NOT_SCALAR);
        }
        locals.insert(n, (params.len() as u32, t.clone()));
        params.push(t.vty());
    }
    let outs = (&**outVars)
        .into_iter()
        .map(|v| var_name_ty(v))
        .collect::<Result<Vec<_>>>()?;
    let mut out_ptrs = Vec::new();
    for _ in outs.iter().skip(1) {
        out_ptrs.push(params.len() as u32);
        params.push(VTy::Ptr);
    }
    let n_params = params.len() as u32;
    let mut extra_locals = Vec::new();
    let mut local = |n: &str, t: &SigTy, locals: &mut HashMap<String, (u32, SigTy)>| -> Result<u32> {
        if !scalar(t) {
            return Err(NOT_SCALAR);
        }
        if let Some((slot, _)) = locals.get(n) {
            return Ok(*slot);
        }
        let slot = n_params + extra_locals.len() as u32;
        extra_locals.push(t.vty());
        locals.insert(n.to_string(), (slot, t.clone()));
        Ok(slot)
    };
    let mut outputs = Vec::new();
    for (n, t) in &outs {
        outputs.push((local(n, t, &mut locals)?, t.clone()));
    }
    for v in &**variableDeclarations {
        let (n, t) = var_name_ty(v)?;
        local(&n, &t, &mut locals)?;
    }
    let mut ctx = FnCtx {
        locals,
        extra_locals,
        n_params,
        outputs,
        by_name,
        literals,
        instrs: Vec::new(),
        ctrl_depth: 0,
        loops: Vec::new(),
        borrowed_locals: Vec::new(),
        null_locals: Vec::new(),
        elem_ptr_tmp: None,
        src_loc: None,
        eq: 0,
        sim: None,
        assert_fn: Some((function_path(f), assert_inputs(functionArguments))),
        dt_local_cons: false,
        dt_fallback: None,
        flat: HashMap::default(),
        flat_outs: Vec::new(),
        flat_results: false,
        size_locals: Default::default(),
        thread_data: 0,
        native_fn: None,
    };
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.native_fn = Some(NativeFn {
        return_level: ctx.ctrl_depth,
        functions: functions.clone(),
    });
    // C's `varInitLocal`: the bindings, in the order of the declarations.
    for v in &**variableDeclarations {
        let SimCodeFunction::Variable::Variable::VARIABLE {
            name,
            ty,
            value: Some(value),
            bind_from_outside: false,
            ..
        } = &**v
        else {
            continue;
        };
        let lhs = DAE::Exp::CREF {
            componentRef: name.clone(),
            ty: ty.clone(),
        };
        compile_assign(&mut ctx, &lhs, value)?;
    }
    compile_stmts(&mut ctx, body)?;
    ctx.emit(I::End);
    // `_return:`
    for (k, ptr) in out_ptrs.iter().enumerate() {
        let (slot, t) = ctx.outputs[k + 1].clone();
        ctx.emit(I::LocalGet(*ptr));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::I32Eqz);
        ctx.emit(I::If(we::BlockType::Empty));
        ctx.emit(I::LocalGet(*ptr));
        ctx.emit(I::LocalGet(slot));
        ctx.emit(match t.vty() {
            VTy::F64 => I::F64Store(mem_arg(0, 3)),
            _ => I::I32Store(mem_arg(0, 2)),
        });
        ctx.emit(I::End);
    }
    let result = ctx.outputs.first().map(|(slot, t)| (*slot, t.vty()));
    if let Some((slot, _)) = result {
        ctx.emit(I::LocalGet(slot));
    }
    let (locals, ops) = ctx.finish_native();
    let mut c_name = String::from("omc_");
    c_runtime::underscore_path(name, &mut c_name);
    Ok(NativeFunction {
        name: c_name,
        params,
        result: result.map(|(_, t)| t),
        locals,
        ops,
    })
}

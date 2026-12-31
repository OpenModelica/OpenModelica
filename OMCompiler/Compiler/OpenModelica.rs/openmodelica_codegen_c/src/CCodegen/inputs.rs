//! Inputs, outputs and structural parameters.

use super::prelude::*;
use openmodelica_simcode_util::SimCodeUtilShared;

/// The alias tables the FMI value references resolve through; see
/// OpenModelicaGeneratedFunctionCallbacks.
pub(crate) fn fmi_alias_index_tables(
    w: &mut W,
    sc: &Ref<SimCode::SimCode>,
    model_info: &SimCode::ModelInfo,
    prefix: &str,
) -> Result<()> {
    wr!(w;
        @fmi_alias_index_table(sc, prefix, "Real", model_info.varInfo.numAlgAliasVars, &model_info.vars.aliasVars),
        SNL,
        @fmi_alias_index_table(
            sc, prefix, "Integer", model_info.varInfo.numIntAliasVars, &model_info.vars.intAliasVars
        ),
        SNL,
        @fmi_alias_index_table(
            sc, prefix, "Boolean", model_info.varInfo.numBoolAliasVars, &model_info.vars.boolAliasVars
        ),
        SNL
    );
    fmi_alias_index_table(
        w,
        sc,
        prefix,
        "String",
        model_info.varInfo.numStringAliasVars,
        &model_info.vars.stringAliasVars,
    )
}

pub(crate) fn fmi_alias_index_table(
    w: &mut W,
    sc: &Ref<SimCode::SimCode>,
    prefix: &str,
    ty: &str,
    n: i32,
    alias_vars: &List<Ref<SimVar>>,
) -> Result<()> {
    if U::isFMUSimCode(sc) && n > 0 {
        wr!(w;
            "static const int ", symbol_name(prefix, &cat!("fmi", ty, "AliasIndexes")), "[", n, "] = {\n",
            in 2 { join(alias_vars.iter(), ", ", |it| fmi_alias_indexes(sc, it))?, SNL },
            "};\n"
        );
    }
    Ok(())
}

/// One index for each scalar of `v`.
pub(crate) fn fmi_alias_indexes(sc: &Ref<SimCode::SimCode>, v: &Ref<SimVar>) -> Result<String> {
    let (name, negated) = match &v.aliasvar {
        AliasVariable::NOALIAS { .. } => return error("fmiAliasIndexes expected an alias"),
        AliasVariable::ALIAS { varName } => (varName, false),
        AliasVariable::NEGATEDALIAS { varName } => (varName, true),
    };
    let first = U::lookupVR(name.clone(), sc)?;
    let indexes: Vec<String> = (first..first + SimCodeUtilShared::getNumElems(v)?)
        .map(|i| istr(if negated { -1 - i } else { i }))
        .collect();
    Ok(indexes.join(", "))
}

pub(crate) fn has_dimension_parameters(int_param_vars: &List<Ref<SimVar>>) -> Result<bool> {
    any(int_param_vars.iter(), U::isStructuralParameter)
}

pub(crate) fn has_structural_update(
    int_param_vars: &List<Ref<SimVar>>,
    input_vars: &List<Ref<SimVar>>,
) -> Result<bool> {
    Ok(has_dimension_parameters(int_param_vars)? || U::hasSymbolicDims(input_vars)?)
}

/// The size parameters $DIM_k of derived dimensions of resizable arrays (N-1), the calculated
/// size parameters (s.n = N), and the number of scalar inputs if an input is a resizable array.
/// The runtime calls it after reading the init file, before it computes the sizes of the arrays
/// and allocates them: only the start attributes of the parameters exist, possibly changed with
/// -override, so they are what it reads and writes.
pub(crate) fn function_update_structural_parameters(
    w: &mut W,
    int_param_vars: &List<Ref<SimVar>>,
    input_vars: &List<Ref<SimVar>>,
    prefix: &str,
) -> Result<()> {
    if has_structural_update(int_param_vars, input_vars)? {
        let body = text(|w| {
            w.try_lines(int_param_vars.iter(), |w, v| {
                if let Some(e) = &v.initialValue {
                    if U::isStructuralParameter(v)? {
                        wr!(w;
                            structural_parameter_start(v)?, " = ", structural_parameter_exp(e)?, "; /* ",
                            U::crefStrNoUnderscore(v.name.clone())?, " */"
                        );
                    }
                }
                Ok(())
            })
        })?;
        let inputs = if U::hasSymbolicDims(input_vars)? {
            cat!(
                "data->modelData->nInputVars = ",
                structural_parameter_exp(&U::numScalarElemsBeforeExp(input_vars.clone(), input_vars.len())?)?,
                ";"
            )
        } else {
            String::new()
        };
        wr!(w;
            "static void ", symbol_name(prefix, "updateStructuralParameters"),
            "(DATA *data, threadData_t *threadData)\n"
            "{\n",
            in 2 {
                &body, SNL,
                &inputs, SNL
            },
            "}"
        );
    }
    Ok(())
}

/// The start attribute of a scalar Integer parameter.
pub(crate) fn structural_parameter_start(var: &Ref<SimVar>) -> Result<String> {
    if let VarKind::PARAM { .. } = &var.varKind {
        Ok(cat!(
            "((modelica_integer*)(data->modelData->integerParameterData[",
            var.index,
            "].attribute.start.data))[0]"
        ))
    } else {
        error("structuralParameterStart: no parameter")
    }
}

/// A dimension expression of Integer parameters in terms of their start attributes.
pub(crate) fn structural_parameter_exp(exp: &Ref<E>) -> Result<String> {
    match &**exp {
        E::ICONST { integer } => Ok(cat!("((modelica_integer) ", *integer, ")")),
        E::CREF { componentRef: cr, .. } => {
            let simvar = U::cref2simvar(cr.clone(), &U::getSimCode()?)?;
            if let VarKind::PARAM { .. } = &simvar.varKind
                && let T::T_INTEGER { .. } = &*simvar.type_
            {
                structural_parameter_start(&simvar)
            } else {
                error(&cat!(
                    "structuralParameterExp: ",
                    U::cref_str(cr)?,
                    " is no Integer parameter"
                ))
            }
        }
        E::BINARY {
            operator: Op::ADD { .. },
            exp1,
            exp2,
        } => Ok(cat!(
            "(",
            structural_parameter_exp(exp1)?,
            " + ",
            structural_parameter_exp(exp2)?,
            ")"
        )),
        E::BINARY {
            operator: Op::SUB { .. },
            exp1,
            exp2,
        } => Ok(cat!(
            "(",
            structural_parameter_exp(exp1)?,
            " - ",
            structural_parameter_exp(exp2)?,
            ")"
        )),
        E::BINARY {
            operator: Op::MUL { .. },
            exp1,
            exp2,
        } => Ok(cat!(
            "(",
            structural_parameter_exp(exp1)?,
            " * ",
            structural_parameter_exp(exp2)?,
            ")"
        )),
        E::UNARY {
            operator: Op::UMINUS { .. },
            exp,
        } => Ok(cat!("(-", structural_parameter_exp(exp)?, ")")),
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "max"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let a = structural_parameter_exp(e1)?;
            let b = structural_parameter_exp(e2)?;
            Ok(cat!("(", &a, " > ", &b, " ? ", &a, " : ", &b, ")"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "min"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            let a = structural_parameter_exp(e1)?;
            let b = structural_parameter_exp(e2)?;
            Ok(cat!("(", &a, " < ", &b, " ? ", &a, " : ", &b, ")"))
        }
        E::CALL { path, expLst, .. }
            if let Path::IDENT { name } = &**path
                && name == "div"
                && let Some([e1, e2]) = elems(expLst) =>
        {
            Ok(cat!(
                "(",
                structural_parameter_exp(e1)?,
                " / ",
                structural_parameter_exp(e2)?,
                ")"
            ))
        }
        _ => error(&cat!(
            "structuralParameterExp: dimension expression ",
            exp_str(exp)?,
            " is not supported"
        )),
    }
}

pub(crate) fn fmi_alias_index_table_refs(
    w: &mut W,
    sc: &Ref<SimCode::SimCode>,
    model_info: &SimCode::ModelInfo,
    prefix: &str,
) -> Result<()> {
    wr!(w;
        fmi_alias_index_table_ref(sc, prefix, "Real", model_info.varInfo.numAlgAliasVars)?, ",\n",
        fmi_alias_index_table_ref(sc, prefix, "Integer", model_info.varInfo.numIntAliasVars)?, ",\n",
        fmi_alias_index_table_ref(sc, prefix, "Boolean", model_info.varInfo.numBoolAliasVars)?, ",\n",
        fmi_alias_index_table_ref(sc, prefix, "String", model_info.varInfo.numStringAliasVars)?
    );
    Ok(())
}

pub(crate) fn fmi_alias_index_table_ref(sc: &Ref<SimCode::SimCode>, prefix: &str, ty: &str, n: i32) -> Result<Str> {
    if U::isFMUSimCode(sc) && n > 0 {
        Ok(symbol_name(prefix, &cat!("fmi", ty, "AliasIndexes")).into())
    } else {
        Ok("NULL".into())
    }
}

/// data->simulationInfo->inputVars holds one value per scalar input. The elements of an array input
/// are stored consecutively.
pub(crate) fn function_input(
    w: &mut W,
    sc: &Ref<SimCode::SimCode>,
    input_vars: &List<Ref<SimVar>>,
    prefix: &str,
) -> Result<()> {
    wr!(w;
        "int ", symbol_name(prefix, "input_function"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.try_iter_idx(input_vars.iter(), 0, "\n", |w, i0, it| {
            let offset = input_offset(input_vars, i0)?;
            let simvar = U::cref2simvar(it.name.clone(), sc)?;
            if let T::T_ARRAY { .. } = &*simvar.type_ {
                wr!(w;
                    "for (size_t k = 0; k < ", input_count(&simvar)?, "; k++) {\n",
                    in 2 {
                        input_value(&simvar, "k")?, " = data->simulationInfo->inputVars[", &offset, " + k];\n"
                    },
                    "}"
                );
            } else {
                wr!(w; cref(&it.name, "")?, " = data->simulationInfo->inputVars[", &offset, "];");
            }
            Ok(())
        })?;
        wr!(w; SNL, "\n" "return 0;\n");
        Ok(())
    })?;
    wr!(w;
        "}\n"
        "\n"
        "int ", symbol_name(prefix, "input_function_init"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.try_iter_idx(input_vars.iter(), 0, "\n", |w, i0, it| {
            let offset = input_offset(input_vars, i0)?;
            let simvar = U::cref2simvar(it.name.clone(), sc)?;
            if let AliasVariable::NOALIAS { .. } = &simvar.aliasvar {
                let ty = exp_type_short(&simvar.type_)?;
                let start = cat!(input_data(&simvar)?, "[", simvar.index, "].attribute.start");
                wr!(w;
                    "for (size_t k = 0; k < ", input_count(&simvar)?, "; k++) {\n",
                    in 2 {
                        "data->simulationInfo->inputVars[", &offset, " + k] = ", &ty, "_get(", &start,
                        ", base_array_nr_of_elements(", &start, ") == 1 ? 0 : k);\n"
                    },
                    "}"
                );
            } else {
                wr!(w;
                    error(
                        &cat!(
                            "Cannot get attributes of alias variable ", U::cref_str(&it.name)?,
                            ". Alias variables should have been replaced by the compiler before SimCode"
                        )
                    )?
                );
            }
            Ok(())
        })?;
        wr!(w; SNL, "\n" "return 0;\n");
        Ok(())
    })?;
    wr!(w;
        "}\n"
        "\n"
        "int ", symbol_name(prefix, "input_function_updateStartValues"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.try_iter_idx(input_vars.iter(), 0, "\n", |w, i0, it| {
            let offset = input_offset(input_vars, i0)?;
            let simvar = U::cref2simvar(it.name.clone(), sc)?;
            if let AliasVariable::NOALIAS { .. } = &simvar.aliasvar {
                let ty = exp_type_short(&simvar.type_)?;
                let start = cat!(input_data(&simvar)?, "[", simvar.index, "].attribute.start");
                wr!(w;
                    ensure_size_function(&ty)?, "(&", &start, ", ", input_count(&simvar)?, ");\n"
                    "for (size_t k = 0; k < ", input_count(&simvar)?, "; k++) {\n",
                    in 2 {
                        "put_", &ty, "_element(data->simulationInfo->inputVars[", &offset, " + k], k, &", &start,
                        ");\n"
                    },
                    "}"
                );
            } else {
                wr!(w;
                    error(
                        &cat!(
                            "Cannot get attributes of alias variable ", U::cref_str(&it.name)?,
                            ". Alias variables should have been replaced by the compiler before SimCode"
                        )
                    )?
                );
            }
            Ok(())
        })?;
        wr!(w; SNL, "\n" "return 0;\n");
        Ok(())
    })?;
    wr!(w;
        "}\n"
        "\n"
        "int ", symbol_name(prefix, "inputNames"), "(DATA *data, char ** names){\n"
    );
    w.try_indent(2, |w| {
        w.try_iter_idx(input_vars.iter(), 0, "\n", |w, i0, sim_var| {
            let offset = input_offset(input_vars, i0)?;
            let simvar = U::cref2simvar(sim_var.name.clone(), sc)?;
            if let AliasVariable::NOALIAS { .. } = &simvar.aliasvar
                && let T::T_ARRAY { .. } = &*simvar.type_
            {
                if U::isSymbolicArrayVar(&simvar)? {
                    input_names_resizable(w, &simvar, &offset)?;
                } else {
                    w.try_iter_idx(
                        U::arrayElementSubscripts(&simvar)?.iter(),
                        0,
                        "\n",
                        |w, k, subscript| {
                            wr!(w;
                                "names[", U::numScalarElemsBefore(input_vars.clone(), i0)? + k, "] = (char *) \"",
                                Util::escapeModelicaStringToCString(U::crefStrNoUnderscore(sim_var.name.clone())?), "[",
                                subscript, "]\";"
                            );
                            Ok(())
                        },
                    )?;
                }
            } else if let AliasVariable::NOALIAS { .. } = &simvar.aliasvar {
                wr!(w;
                    "names[", &offset, "] = (char *) ", input_data(sim_var)?, "[", simvar.index, "].info.name;"
                );
            } else {
                wr!(w;
                    error(
                        &cat!(
                            "Cannot get attributes of alias variable ", U::cref_str(&sim_var.name)?,
                            ". Alias variables should have been replaced by the compiler before SimCode"
                        )
                    )?
                );
            }
            Ok(())
        })?;
        wr!(w; SNL, "\n" "return 0;\n");
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

/// The scalar offset of the i0-th input in data->simulationInfo->inputVars, an expression of the
/// size parameters if an input is a resizable array.
pub(crate) fn input_offset(input_vars: &List<Ref<SimVar>>, i0: i32) -> Result<String> {
    if U::hasSymbolicDims(input_vars)? {
        structural_parameter_exp(&U::numScalarElemsBeforeExp(input_vars.clone(), i0)?)
    } else {
        Ok(istr(U::numScalarElemsBefore(input_vars.clone(), i0)?))
    }
}

/// The number of scalar elements of an input.
pub(crate) fn input_count(var: &Ref<SimVar>) -> Result<String> {
    if U::isSymbolicArrayVar(var)? {
        structural_parameter_exp(&U::simVarSizeExp(var)?)
    } else {
        Ok(istr(U::numScalarElemsVar(var)?))
    }
}

/// The names of the elements of an input that is a resizable array, built at runtime in row-major
/// order like arrayElementSubscripts, e.g. u[1,2].
pub(crate) fn input_names_resizable(w: &mut W, var: &Ref<SimVar>, offset: &str) -> Result<()> {
    let dims = join(U::simVarDimExps(var)?.iter(), ", ", |d_| structural_parameter_exp(d_))?;
    let ndims = U::simVarDimExps(var)?.len();
    wr!(w;
        "{\n",
        in 2 {
            "const modelica_integer dims[", ndims, "] = {", &dims, "};\n"
            "size_t n = 1, k, rest;\n"
            "int j, pos;\n"
            "long idx[", ndims, "];\n"
            "char buf[1024];\n"
            "for (j = 0; j < ", ndims, "; j++) n *= (size_t) dims[j];\n"
            "for (k = 0; k < n; k++) {\n"
            "  rest = k;\n",
            in 2 {
                "for (j = ", ndims,
                " - 1; j >= 0; j--) { idx[j] = (long) (rest % (size_t) dims[j]) + 1; rest /= (size_t) dims[j]; }\n"
                "pos = snprintf(buf, sizeof(buf), \"%s[\", \"",
                Util::escapeModelicaStringToCString(U::crefStrNoUnderscore(var.name.clone())?), "\");\n"
                "for (j = 0; j < ", ndims,
                " && pos < (int) sizeof(buf); j++) pos += snprintf(buf + pos, sizeof(buf) - pos, j ? \",%ld\" : "
                "\"%ld\", idx[j]);\n"
                "if (pos < (int) sizeof(buf)) snprintf(buf + pos, sizeof(buf) - pos, \"]\");\n"
                "names[", offset, " + k] = strdup(buf);\n"
            },
            "}\n"
        },
        "}"
    );
    Ok(())
}

pub(crate) fn input_data(var: &Ref<SimVar>) -> Result<String> {
    if let VarKind::PARAM { .. } = &var.varKind {
        Ok(cat!("data->modelData->", exp_type_short(&var.type_)?, "ParameterData"))
    } else {
        Ok(cat!("data->modelData->", exp_type_short(&var.type_)?, "VarsData"))
    }
}

/// Value of element k of an array input variable.
pub(crate) fn input_value(var: &Ref<SimVar>, k: &str) -> Result<String> {
    if let VarKind::PARAM { .. } = &var.varKind {
        let ty = exp_type_short(&var.type_)?;
        Ok(cat!(
            "data->simulationInfo->",
            &ty,
            "Parameter[data->simulationInfo->",
            &ty,
            "ParamsIndex[",
            var.index,
            "] + ",
            k,
            "]"
        ))
    } else {
        let ty = exp_type_short(&var.type_)?;
        Ok(cat!(
            "data->localData[0]->",
            &ty,
            "Vars[data->simulationInfo->",
            &ty,
            "VarsIndex[",
            var.index,
            "] + ",
            k,
            "]"
        ))
    }
}

pub(crate) fn ensure_size_function(ty: &str) -> Result<String> {
    match ty {
        "real" | "integer" | "boolean" => Ok(cat!(ty, "_array_ensure_size")),
        _ => error(&cat!("Inputs of type ", ty, " are not supported.")),
    }
}

pub(crate) fn function_data_input(
    w: &mut W,
    sc: &Ref<SimCode::SimCode>,
    model_info: &SimCode::ModelInfo,
    prefix: &str,
) -> Result<()> {
    wr!(w;
        "int ", symbol_name(prefix, "data_function"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.try_iter_idx(model_info.vars.dataReconinputVars.iter(), 0, "\n", |w, i0, it| {
            if let T::T_REAL { .. } = &*it.type_ {
                wr!(w; cref(&it.name, "")?, " = data->simulationInfo->datainputVars[", i0, "];");
            }
            Ok(())
        })?;
        wr!(w; SNL, "return 0;\n");
        Ok(())
    })?;
    wr!(w;
        "}\n"
        "\n"
        "int ", symbol_name(prefix, "dataReconciliationInputNames"), "(DATA *data, char ** names){\n"
    );
    w.try_indent(2, |w| {
        w.try_iter_idx(model_info.vars.dataReconinputVars.iter(), 0, "\n", |w, i0, it| {
            let simvar = U::cref2simvar(it.name.clone(), sc)?;
            if let AliasVariable::NOALIAS { .. } = &simvar.aliasvar {
                wr!(w;
                    "names[", i0, "] = (char *) data->modelData->", exp_type_short(&simvar.type_)?, "VarsData[",
                    simvar.index, "].info.name;"
                );
            } else {
                wr!(w;
                    error(
                        &cat!(
                            "Cannot get attributes of alias variable ", U::cref_str(&it.name)?,
                            ". Alias variables should have been replaced by the compiler before SimCode"
                        )
                    )?
                );
            }
            Ok(())
        })?;
        wr!(w; SNL, "\n" "return 0;\n");
        Ok(())
    })?;
    wr!(w;
        "}\n"
        "\n"
        "int ", symbol_name(prefix, "dataReconciliationUnmeasuredVariables"), "(DATA *data, char ** names)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.try_iter_idx(model_info.vars.dataReconSetBVars.iter(), 0, "\n", |w, i0, it| {
            let simvar = U::cref2simvar(it.name.clone(), sc)?;
            if let AliasVariable::NOALIAS { .. } = &simvar.aliasvar {
                wr!(w;
                    "names[", i0, "] = (char *) data->modelData->", exp_type_short(&simvar.type_)?, "VarsData[",
                    simvar.index, "].info.name;"
                );
            } else {
                wr!(w;
                    error(
                        &cat!(
                            "Cannot get attributes of alias variable ", U::cref_str(&it.name)?,
                            ". Alias variables should have been replaced by the compiler before SimCode"
                        )
                    )?
                );
            }
            Ok(())
        })?;
        wr!(w; SNL, "\n" "return 0;\n");
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

pub(crate) fn function_output(w: &mut W, model_info: &SimCode::ModelInfo, prefix: &str) -> Result<()> {
    wr!(w;
        "int ", symbol_name(prefix, "output_function"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.try_iter_idx(model_info.vars.outputVars.iter(), 0, "\n", |w, i0, it| {
            if let T::T_REAL { .. } = &*it.type_ {
                wr!(w; "data->simulationInfo->outputVars[", i0, "] = ", cref(&it.name, "")?, ";");
            }
            Ok(())
        })?;
        wr!(w; SNL, "\n" "return 0;\n");
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

pub(crate) fn function_set_c(w: &mut W, model_info: &SimCode::ModelInfo, prefix: &str) -> Result<()> {
    wr!(w;
        "int ", symbol_name(prefix, "setc_function"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.try_iter_idx(model_info.vars.dataReconSetcVars.iter(), 0, "\n", |w, i0, it| {
            if let T::T_REAL { .. } = &*it.type_ {
                wr!(w; "data->simulationInfo->setcVars[", i0, "] = ", cref(&it.name, "")?, ";");
            }
            Ok(())
        })?;
        wr!(w; SNL, "\n" "return 0;\n");
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

pub(crate) fn function_set_b(w: &mut W, model_info: &SimCode::ModelInfo, prefix: &str) -> Result<()> {
    wr!(w;
        "int ", symbol_name(prefix, "setb_function"), "(DATA *data, threadData_t *threadData)\n"
        "{\n"
    );
    w.try_indent(2, |w| {
        w.try_iter_idx(model_info.vars.dataReconSetBVars.iter(), 0, "\n", |w, i0, it| {
            if let T::T_REAL { .. } = &*it.type_ {
                wr!(w; "data->simulationInfo->setbVars[", i0, "] = ", cref(&it.name, "")?, ";");
            }
            Ok(())
        })?;
        wr!(w; SNL, "\n" "return 0;\n");
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

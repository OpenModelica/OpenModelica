//! Record types and their constructors and copies.

use super::prelude::*;

pub(crate) fn record_declaration(w: &mut W, rec_decl: &RecordDeclaration) -> Result<()> {
    match rec_decl {
        RecordDeclaration::RECORD_DECL_FULL {
            defPath,
            variables,
            name,
            externalStruct,
            ..
        } => {
            let txt_ = dot_path(defPath);
            let txt2 = underscore_path(defPath);
            let txt3 = join(variables.iter(), ",", |it| {
                if let Variable::VARIABLE { name, .. } = &**it {
                    Ok(cat!("\"", U::cref_str(name)?, "\""))
                } else {
                    Ok(String::new())
                }
            })?;
            wr!(w;
                @record_definition(&txt_, &txt2, &txt3, variables.len()), SNL,
                NL,
                @record_constructor_def(name, name, variables), SNL,
                @record_create_from_vars_def(name, variables), SNL,
                NL,
                @record_copy_def(name, variables), SNL,
                when (!F::isTrivialRecord(name.clone())) {
                    @record_release_def(name, variables), SNL,
                    @record_retain_def(name, variables), SNL,
                    @record_disown_def(name, variables)
                },
                SNL
            );
            if let Some(ext_struct) = externalStruct {
                record_copy_external_defs(w, name, variables, &ext_struct.memberNames)?;
            }
        }
        RecordDeclaration::RECORD_DECL_ADD_CONSTRCTOR {
            ctor_name,
            name,
            variables,
            ..
        } => {
            record_constructor_def(w, ctor_name, name, variables)?;
        }
        RecordDeclaration::RECORD_DECL_DEF { path, fieldNames } => {
            let txt_ = dot_path(path);
            let txt2 = underscore_path(path);
            let txt3 = join(fieldNames.iter(), ",", |fname| Ok(cat!("\"", fname, "\"")))?;
            record_definition(w, &txt_, &txt2, &txt3, fieldNames.len())?;
        }
    }
    Ok(())
}

pub(crate) fn record_declaration_header(w: &mut W, rec_decl: &RecordDeclaration) -> Result<()> {
    match rec_decl {
        RecordDeclaration::RECORD_DECL_FULL { .. } => {
            record_declaration_full_header(w, rec_decl)?;
        }
        RecordDeclaration::RECORD_DECL_ADD_CONSTRCTOR { .. } => {
            record_declaration_extra_ctor(w, rec_decl)?;
        }
        RecordDeclaration::RECORD_DECL_DEF { path, .. } => {
            wr!(w; "extern struct record_description ", underscore_path(path), "__desc;\n");
        }
    }
    Ok(())
}

/// A constructor that takes only some of the members, for a declaration that modifies them:
/// `R r1(a=2)` calls R_1_construct(r1, 2).
pub(crate) fn record_declaration_extra_ctor(w: &mut W, rec_decl: &RecordDeclaration) -> Result<()> {
    if let RecordDeclaration::RECORD_DECL_ADD_CONSTRCTOR {
        ctor_name,
        name,
        variables,
        ..
    } = rec_decl
    {
        let ctor_name = ctor_name.clone();
        let rec_name = name.clone();
        let ctor_macro_name = cat!(&ctor_name, "_construct");
        let ctor_macro_additional_inputs = join(variables.iter(), "", |it| {
            if let Variable::VARIABLE {
                bind_from_outside,
                name,
                ..
            } = &**it
            {
                if *bind_from_outside {
                    Ok(cat!(", in_", U::cref_str(name)?))
                } else {
                    Ok(String::new())
                }
            } else {
                Ok(String::new())
            }
        })?;
        let ctor_func_name = cat!(&ctor_macro_name, "_p");
        let ctor_additional_inputs = join(variables.iter(), "", |var| {
            if let Variable::VARIABLE {
                bind_from_outside,
                name,
                ..
            } = &**var
            {
                if *bind_from_outside {
                    Ok(cat!(", ", var_type(var)?, " in_", U::cref_str(name)?))
                } else {
                    Ok(String::new())
                }
            } else {
                Ok(String::new())
            }
        })?;
        wr!(w;
            "void ", &ctor_func_name, "(threadData_t *threadData, void* v_ths ", &ctor_additional_inputs, ");\n"
            "#define ", &ctor_macro_name, "(td, ths ", &ctor_macro_additional_inputs, ") ", &ctor_func_name,
            "(td, &ths ", &ctor_macro_additional_inputs, ")\n"
            "\n"
            "#define alloc_", &ctor_name, "_array(dst,ndims,...) generic_array_create(threadData, dst, ",
            &ctor_func_name, ", ndims, sizeof(", &rec_name, "), __VA_ARGS__)"
        );
    }
    Ok(())
}

pub(crate) fn record_declaration_full_header(w: &mut W, rec_decl: &RecordDeclaration) -> Result<()> {
    if let RecordDeclaration::RECORD_DECL_FULL {
        name,
        variables,
        aliasName,
        externalStruct,
        defPath,
    } = rec_decl
    {
        let rec_name = name.clone();
        let ctor_macro_name = cat!(&rec_name, "_construct");
        let ctor_macro_additional_inputs = join(variables.iter(), "", |it| {
            if let Variable::VARIABLE {
                bind_from_outside,
                name,
                ..
            } = &**it
            {
                if *bind_from_outside {
                    Ok(cat!(", in_", U::cref_str(name)?))
                } else {
                    Ok(String::new())
                }
            } else {
                Ok(String::new())
            }
        })?;
        let ctor_func_name = cat!(&ctor_macro_name, "_p");
        let ctor_additional_inputs = join(variables.iter(), "", |var| {
            if let Variable::VARIABLE {
                bind_from_outside,
                name,
                ..
            } = &**var
            {
                if *bind_from_outside {
                    Ok(cat!(", ", var_type(var)?, " in_", U::cref_str(name)?))
                } else {
                    Ok(String::new())
                }
            } else {
                Ok(String::new())
            }
        })?;
        let cpy_macro_name = cat!(&rec_name, "_copy");
        let cpy_func_name = cat!(&cpy_macro_name, "_p");
        let release_macro_name = cat!(&rec_name, "_release");
        let release_func_name = cat!(&release_macro_name, "_p");
        let retain_macro_name = cat!(&rec_name, "_retain");
        let retain_func_name = cat!(&retain_macro_name, "_p");
        let disown_macro_name = cat!(&rec_name, "_disown");
        let disown_func_name = cat!(&disown_macro_name, "_p");
        let cpy_to_external_macro_name = cat!(&rec_name, "_copy_to_external");
        let cpy_to_external_func_name = cat!(&cpy_to_external_macro_name, "_p");
        let cpy_from_external_macro_name = cat!(&rec_name, "_copy_from_external");
        let cpy_from_external_func_name = cat!(&cpy_from_external_macro_name, "_p");
        let copy_to_vars_name = cat!(&rec_name, "_copy_to_vars");
        let copy_to_vars_name_p = cat!(&copy_to_vars_name, "_p");
        let copy_to_vars_inputs = join(variables.iter(), "", |var| {
            if let Variable::VARIABLE { name, .. } = &**var {
                Ok(cat!(", ", var_type(var)?, "* in_", U::cref_str(name)?))
            } else {
                Ok(String::new())
            }
        })?;
        let wrap_vars_macro_name = cat!(&rec_name, "_wrap_vars");
        let wrap_vars_func_name = cat!(&wrap_vars_macro_name, "_p");
        let wrap_vars_macro_inputs = join(variables.iter(), "", |it| {
            if let Variable::VARIABLE { name, .. } = &**it {
                Ok(cat!(", in_", U::cref_str(name)?))
            } else {
                Ok(String::new())
            }
        })?;
        let wrap_vars_func_inputs = join(variables.iter(), "", |var| {
            if let Variable::VARIABLE { name, .. } = &**var {
                Ok(cat!(", ", var_type(var)?, " in_", U::cref_str(name)?))
            } else {
                Ok(String::new())
            }
        })?;
        if let Some(str_) = aliasName {
            wr!(w; "typedef ", str_, " ", &rec_name, ";");
        } else {
            w.lit("typedef struct {\n");
            w.try_indent(2, |w| {
                w.try_lines(variables.iter(), |w, var| {
                    if let Variable::VARIABLE { name, .. } = &**var {
                        wr!(w; var_type(var)?, " _", U::cref_str(name)?, ";");
                    }
                    Ok(())
                })?;
                w.soft_nl();
                Ok(())
            })?;
            wr!(w; "} ", &rec_name, ";");
        }
        w.soft_nl();
        if let Some(ext_struct) = externalStruct {
            external_struct_declaration(w, &rec_name, variables, ext_struct)?;
        }
        wr!(w;
            SNL,
            "extern struct record_description ", underscore_path(defPath), "__desc;\n"
            "\n"
            "void ", &ctor_func_name, "(threadData_t *threadData, void* v_ths ", &ctor_additional_inputs, ");\n"
            "#define ", &ctor_macro_name, "(td, ths ", &ctor_macro_additional_inputs, ") ", &ctor_func_name,
            "(td, &ths ", &ctor_macro_additional_inputs, ")\n"
            "void ", &cpy_func_name, "(void* v_src, void* v_dst);\n"
            "#define ", &cpy_macro_name, "(src,dst) ", &cpy_func_name, "(&src, &dst)\n"
            "\n"
        );
        if externalStruct.is_some() {
            wr!(w;
                "void ", &cpy_to_external_func_name, "(void* v_src, void* v_dst);\n"
                "#define ", &cpy_to_external_macro_name, "(src,dst) ", &cpy_to_external_func_name, "(&src, &dst)\n"
                "void ", &cpy_from_external_func_name, "(void* v_src, void* v_dst);\n"
                "#define ", &cpy_from_external_macro_name, "(src,dst) ", &cpy_from_external_func_name,
                "(&src, &dst)"
            );
        }
        wr!(w;
            SNL,
            "\n"
            "void ", &wrap_vars_func_name, "(threadData_t *threadData , void* v_dst ", &wrap_vars_func_inputs,
            ");\n"
            "#define ", &wrap_vars_macro_name, "(td, dst ", &wrap_vars_macro_inputs, ") ", &wrap_vars_func_name,
            "(td, &dst ", &wrap_vars_macro_inputs, ")\n"
            "\n"
        );
        if F::isTrivialRecord(rec_name.clone()) {
            wr!(w;
                "#define ", &release_macro_name, "(ths) ((void)0)\n"
                "#define ", &retain_macro_name, "(ths) ((void)0)\n"
                "#define ", &disown_macro_name, "(ths) ((void)0)"
            );
        } else {
            wr!(w;
                "void ", &release_func_name, "(void* v_ths);\n"
                "#define ", &release_macro_name, "(ths) ", &release_func_name, "(&ths)\n"
                "void ", &retain_func_name, "(void* v_ths);\n"
                "#define ", &retain_macro_name, "(ths) ", &retain_func_name, "(&ths)\n"
                "void ", &disown_func_name, "(void* v_ths);\n"
                "#define ", &disown_macro_name, "(ths) ", &disown_func_name, "(&ths)"
            );
        }
        wr!(w;
            SNL,
            "\n"
            "// This function is not needed anymore. If you want to know how a record\n"
            "// is 'assigned to' in simulation context see assignRhsExpToRecordCrefSimContext and\n"
            "// splitRecordAssignmentToMemberAssignments (simCode). Basically the record is\n"
            "// split up assignments generated for each member individually.\n"
            "// void ", &copy_to_vars_name_p, "(void* v_src ", &copy_to_vars_inputs, ");\n"
            "// #define ", &copy_to_vars_name, "(src,...) ", &copy_to_vars_name_p, "(&src, __VA_ARGS__)\n"
            "\n"
            "typedef base_array_t ", &rec_name, "_array;\n"
            "#define alloc_", &rec_name, "_array(dst,ndims,...) generic_array_create(threadData, dst, ",
            &ctor_func_name, ", ndims, sizeof(", &rec_name, "), __VA_ARGS__)\n"
            "#define ", &rec_name, "_array_copy_data(src,dst)   generic_array_copy_data(src, &dst, ",
            &cpy_func_name, ", sizeof(", &rec_name, "))\n"
            "#define ", &rec_name, "_array_alloc_copy(src,dst)  generic_array_alloc_copy(src, &dst, ",
            &cpy_func_name, ", sizeof(", &rec_name, "))\n"
            "#define copy_", &rec_name, "_array(src,dst)  generic_array_alloc_copy(src, dst, ",
            &cpy_func_name, ", sizeof(", &rec_name, "))\n"
            "#define ", &rec_name, "_array_get(src,ndims,...)   (*(", &rec_name,
            "*)(generic_array_get(&src, sizeof(", &rec_name, "), __VA_ARGS__)))\n"
            "#define ", &rec_name, "_array_get1(src,ndims,dim1) (((", &rec_name,
            "*)(src).data)[omc_array_index1((src), (dim1))])\n"
            "#define ", &rec_name, "_array_get2(src,ndims,dim1,dim2) (((", &rec_name,
            "*)(src).data)[omc_array_index2((src), (dim1), (dim2))])\n"
            "#define ", &rec_name, "_set(dst,val,...)           generic_array_set(&dst, &val, ", &cpy_func_name,
            ", sizeof(", &rec_name, "), __VA_ARGS__)\n"
            "#define ", &rec_name, "_array_release(dst)         "
        );
        if F::isTrivialRecord(rec_name.clone()) {
            w.lit("omc_array_release(&dst)");
        } else {
            wr!(w; "omc_record_array_release(&dst, ", &release_func_name, ", sizeof(", &rec_name, "))");
        }
    }
    Ok(())
}

pub(crate) fn record_copy_def(w: &mut W, rec_name: &str, variables: &List<Ref<Variable>>) -> Result<()> {
    let mut var_copies = W::buffer();
    let mut aux_function = W::buffer();
    for var in variables.iter() {
        record_member_copy(var, "src->", "dst->", &mut var_copies, &mut aux_function)?;
    }
    wr!(w;
        "void ", rec_name, "_copy_p(void* v_src, void* v_dst) {\n",
        in 2 {
            rec_name, "* src = (", rec_name, "*)(v_src);\n",
            rec_name, "* dst = (", rec_name, "*)(v_dst);\n",
            &var_copies, SNL
        },
        "}"
    );
    Ok(())
}

/// Drops the references the members hold. Empty for a record of scalars.
pub(crate) fn record_release_def(w: &mut W, rec_name: &str, variables: &List<Ref<Variable>>) -> Result<()> {
    let body = text(|w| {
        for var in variables.iter() {
            if let Variable::VARIABLE { name, .. } = &**var {
                rc_release(
                    w,
                    &var_type(var)?,
                    &cat!(
                        "ths->",
                        context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut W::buffer())?
                    ),
                )?;
            }
        }
        Ok(())
    })?;
    wr!(w; "void ", rec_name, "_release_p(void* v_ths) {\n");
    w.try_indent(2, |w| {
        if !body.is_empty() {
            wr!(w; rec_name, "* ths = (", rec_name, "*)(v_ths);\n", &body);
        } else {
            w.lit("(void) v_ths;");
        }
        w.soft_nl();
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

/// One more owner of every member. Empty for a record of scalars.
pub(crate) fn record_retain_def(w: &mut W, rec_name: &str, variables: &List<Ref<Variable>>) -> Result<()> {
    let body = text(|w| {
        for var in variables.iter() {
            if let Variable::VARIABLE { name, .. } = &**var {
                rc_retain(
                    w,
                    &var_type(var)?,
                    &cat!(
                        "ths->",
                        context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut W::buffer())?
                    ),
                )?;
            }
        }
        Ok(())
    })?;
    wr!(w; "void ", rec_name, "_retain_p(void* v_ths) {\n");
    w.try_indent(2, |w| {
        if !body.is_empty() {
            wr!(w; rec_name, "* ths = (", rec_name, "*)(v_ths);\n", &body);
        } else {
            w.lit("(void) v_ths;");
        }
        w.soft_nl();
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

/// See omc_string_disown: the caller took the record, so the release at _return: must not find
/// its members here.
pub(crate) fn record_disown_def(w: &mut W, rec_name: &str, variables: &List<Ref<Variable>>) -> Result<()> {
    let body = text(|w| {
        for var in variables.iter() {
            if let Variable::VARIABLE { name, .. } = &**var {
                rc_disown(
                    w,
                    &var_type(var)?,
                    &cat!(
                        "ths->",
                        context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut W::buffer())?
                    ),
                )?;
            }
        }
        Ok(())
    })?;
    wr!(w; "void ", rec_name, "_disown_p(void* v_ths) {\n");
    w.try_indent(2, |w| {
        if !body.is_empty() {
            wr!(w; rec_name, "* ths = (", rec_name, "*)(v_ths);\n", &body);
        } else {
            w.lit("(void) v_ths;");
        }
        w.soft_nl();
        Ok(())
    })?;
    w.lit("}");
    Ok(())
}

/// The C struct of a record that an external function takes (MLS 3.7, section 12.9.1.3),
/// <rec_name>_external as its name in the generated code, and <rec_name>_external_ptr as the
/// pointer the function gets: void* for a struct with no tag, which the external code may define
/// with any name.
pub(crate) fn external_struct_declaration(
    w: &mut W,
    rec_name: &str,
    variables: &List<Ref<Variable>>,
    ext_struct: &SimCodeFunction::ExternalStruct,
) -> Result<()> {
    let members = text(|w| {
        w.try_iter(
            variables.iter().zip(ext_struct.memberNames.iter()),
            "\n",
            |w, (it, name)| {
                if let Variable::VARIABLE { ty, .. } = &**it {
                    wr!(w; ext_type(ty, true, false)?, " ", name, ";");
                }
                Ok(())
            },
        )
    })?;
    if ext_struct.tag.as_str().is_empty() {
        wr!(w;
            "typedef struct {\n",
            in 2 { &members, SNL },
            "} ", rec_name, "_external;\n"
            "typedef void *", rec_name, "_external_ptr;"
        );
    } else {
        wr!(w;
            when (ext_struct.define) {
                "struct ", &ext_struct.tag, " {\n",
                in 2 { &members, SNL },
                "};"
            },
            SNL
        );
        w.try_lines(ext_struct.includes.iter(), |w, it| {
            wr!(w; it);
            Ok(())
        })?;
        wr!(w;
            SNL,
            "typedef struct ", &ext_struct.tag, " ", rec_name, "_external;\n"
            "typedef ", rec_name, "_external *", rec_name, "_external_ptr;"
        );
    }
    Ok(())
}

/// Copies a record to and from its C struct. The members of the struct have the C types of the
/// Modelica specification, e.g. int for an Integer; the assignments convert the values (#8591).
pub(crate) fn record_copy_external_defs(
    w: &mut W,
    rec_name: &str,
    variables: &List<Ref<Variable>>,
    member_names: &List<ArcStr>,
) -> Result<()> {
    let mut aux_function = W::buffer();
    let var_copies_to = text(|w| {
        w.try_iter(variables.iter().zip(member_names.iter()), "\n", |w, (var, name)| {
            wr!(w;
                record_member_copy_to_from_external(
                    var, name, "src->", "dst->", true, &mut aux_function
                )?
            );
            Ok(())
        })
    })?;
    let var_copies_from = text(|w| {
        w.try_iter(variables.iter().zip(member_names.iter()), "\n", |w, (var, name)| {
            wr!(w;
                record_member_copy_to_from_external(
                    var, name, "src->", "dst->", false, &mut aux_function
                )?
            );
            Ok(())
        })
    })?;
    wr!(w;
        "void ", rec_name, "_copy_to_external_p(void* v_src, void* v_dst) {\n",
        in 2 {
            rec_name, "* src = (", rec_name, "*)(v_src);\n",
            rec_name, "_external* dst = (", rec_name, "_external*)(v_dst);\n",
            &var_copies_to, SNL
        },
        "}\n"
        "void ", rec_name, "_copy_from_external_p(void* v_src, void* v_dst) {\n",
        in 2 {
            rec_name, "_external* src = (", rec_name, "_external*)(v_src);\n",
            rec_name, "* dst = (", rec_name, "*)(v_dst);\n",
            &var_copies_from, SNL
        },
        "}"
    );
    Ok(())
}

/// Makes a record from the variables of the simulation that are its members, to pass it to a
/// function. The members already have their values and are not copied.
pub(crate) fn record_create_from_vars_def(w: &mut W, rec_name: &str, variables: &List<Ref<Variable>>) -> Result<()> {
    let mut aux_function = W::buffer();
    let var_copies = text(|w| {
        for var in variables.iter() {
            if let Variable::VARIABLE { name, .. } = &**var {
                let dst_name = cat!(
                    "dst->",
                    context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut aux_function)?
                );
                let src_name = cat!(
                    "in",
                    context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut aux_function)?
                );
                // The wrapper outlives the expression that built it, so it takes its own
                // references.
                if !rc_kind(rec_name)?.is_empty() {
                    rc_assign_retain(w, &var_type(var)?, &dst_name, &src_name)?;
                } else {
                    wr!(w; &dst_name, " = ", &src_name, ";\n");
                }
            } else {
                wr!(w; error("recordCreateFromVarsDef: Unhandled variable type")?);
            }
        }
        Ok(())
    })?;
    let fn_inputs = join(variables.iter(), "", |var| {
        if let Variable::VARIABLE { name, .. } = &**var {
            Ok(cat!(
                ", ",
                var_type(var)?,
                " ",
                "in",
                context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut aux_function)?
            ))
        } else {
            Ok(String::new())
        }
    })?;
    wr!(w;
        "void ", rec_name, "_wrap_vars_p(threadData_t *threadData, void* v_dst ", &fn_inputs, ") {\n",
        in 2 {
            rec_name, "* dst = (", rec_name, "*)(v_dst);\n",
            &var_copies, SNL
        },
        "}"
    );
    Ok(())
}

/// The member itself has a prefix such as `src->`, and so do the other members that its code
/// refers to.
pub(crate) fn record_member_copy(
    var: &Ref<Variable>,
    src_pref: &str,
    dst_pref: &str,
    var_copies: &mut W,
    aux_function: &mut W,
) -> Result<bool> {
    if let Variable::VARIABLE { name, ty, .. } = &**var {
        let dst_name = cat!(
            dst_pref,
            context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), aux_function)?
        );
        let src_name = cat!(
            src_pref,
            context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), aux_function)?
        );
        match &**ty {
            T::T_ARRAY { .. } => {
                wr!(var_copies; exp_type_short(ty)?, "_array_copy_data(", &src_name, ", ", &dst_name, ");\n");
            }
            T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } => {
                wr!(var_copies; exp_type_short(ty)?, "_copy(", &src_name, ", ", &dst_name, ");\n");
            }
            _ => {
                rc_assign_retain(var_copies, &var_type(var)?, &dst_name, &src_name)?;
            }
        }
    }
    Ok(false)
}

pub(crate) fn record_member_copy_to_from_external(
    var: &Ref<Variable>,
    c_name: &str,
    src_pref: &str,
    dst_pref: &str,
    copy_to: bool,
    aux_function: &mut W,
) -> Result<String> {
    if let Variable::VARIABLE { name, ty, .. } = &**var {
        let member_name = context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), aux_function)?;
        let dst_name = text(|w| {
            wr!(w; dst_pref);
            if copy_to {
                wr!(w; c_name);
            } else {
                wr!(w; &member_name);
            }
            Ok(())
        })?
        .into_string();
        let src_name = text(|w| {
            wr!(w; src_pref);
            if copy_to {
                wr!(w; &member_name);
            } else {
                wr!(w; c_name);
            }
            Ok(())
        })?
        .into_string();
        match &**ty {
            T::T_ARRAY { .. } => error(&cat!(
                "Record member ",
                U::cref_str(name)?,
                " is an array, which an external function cannot take."
            )),
            T::T_STRING { .. } => {
                if copy_to {
                    Ok(cat!(&dst_name, " = omc_string_data(", &src_name, ");"))
                } else {
                    Ok(cat!(
                        "omc_string_move(&",
                        &dst_name,
                        ", omc_string_new(",
                        &src_name,
                        " ? ",
                        &src_name,
                        " : \"\"));"
                    ))
                }
            }
            T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } => {
                let rec_type = exp_type_short(ty)?;
                if copy_to {
                    Ok(cat!(&rec_type, "_copy_to_external(", &src_name, ", ", &dst_name, ");"))
                } else {
                    Ok(cat!(
                        &rec_type,
                        "_copy_from_external(",
                        &src_name,
                        ", ",
                        &dst_name,
                        ");"
                    ))
                }
            }
            _ => Ok(cat!(&dst_name, " = ", &src_name, ";")),
        }
    } else {
        Ok(String::new())
    }
}

/// Allocates the members and sets their default values. The type of a derived record
/// (`record A = B(c=exp)`) gets exp as an argument, see markDerivedRecordOutsideBindings (old
/// frontend) and makeTypeRecordVar (NF).
pub(crate) fn record_constructor_def(
    w: &mut W,
    ctor_name: &str,
    rec_name: &str,
    variables: &List<Ref<Variable>>,
) -> Result<()> {
    let mut l = Locals::default();
    let ctor_additional_inputs = join(variables.iter(), "", |var| {
        if let Variable::VARIABLE {
            bind_from_outside,
            name,
            ..
        } = &**var
        {
            if *bind_from_outside {
                Ok(cat!(
                    ", ",
                    var_type(var)?,
                    " in",
                    context_cref_no_prev_exp(name, &SimCodeFunction::contextFunction(), &mut l.aux)?
                ))
            } else {
                Ok(String::new())
            }
        } else {
            Ok(String::new())
        }
    })?;
    let var_inits = text(|w| {
        let members: Vec<_> = variables.iter().collect();
        for k in U::record_init_order(variables)? {
            let var = members[k];
            record_member_alloc_init(
                w,
                var,
                &F::appendCurrentCrefPrefix(&SimCodeFunction::contextFunction(), &literal!("ths->"))?,
                &mut l.d(),
            )?;
        }
        Ok(())
    })?;
    wr!(w;
        &l.aux, SNL,
        "void ", ctor_name, "_construct_p(threadData_t *threadData, void* v_ths ", &ctor_additional_inputs, ") {\n",
        in 2 {
            rec_name, "* ths = (", rec_name, "*)(v_ths);\n",
            &l.vars, SNL,
            &var_inits, SNL,
            "_return: OMC_LABEL_UNUSED ;\n",
            &l.frees, SNL
        },
        "}"
    );
    Ok(())
}

pub(crate) fn record_member_alloc_init(w: &mut W, var: &Ref<Variable>, ctx: &Context, d: &mut Decls) -> Result<()> {
    if let Variable::VARIABLE {
        ty,
        name,
        value,
        bind_from_outside,
        kind,
        ..
    } = &**var
    {
        match &**ty {
            T::T_ARRAY { dims, .. } => array_var_alloc_init(w, name, ty, dims, value, *bind_from_outside, kind, ctx, d),
            T::T_COMPLEX {
                complexClassType: State::RECORD { .. },
                ..
            } => record_var_alloc_init(w, value, name, *bind_from_outside, ty, ctx, d),
            _ => {
                // Unlike a local, a member is not declared with an initializer, so the store below
                // would release whatever the stack left in the slot.
                rc_zero_assign(w, &var_type(var)?, &context_cref_no_prev_exp(name, ctx, d.aux)?)?;
                simple_var_init(w, &var_type(var)?, value, name, *bind_from_outside, ctx, d)
            }
        }
    } else {
        Ok(())
    }
}

pub(crate) fn simple_var_init(
    w: &mut W,
    ty: &str,
    value: &Option<Ref<E>>,
    var_cref: &Ref<Cr>,
    bind_outside: bool,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    let var_name = context_cref_no_prev_exp(var_cref, ctx, d.aux)?;
    match value {
        Some(rhs_exp) => {
            let mut pre = W::buffer();
            let rhs = if bind_outside {
                cat!(
                    "in",
                    context_cref_no_prev_exp(var_cref, &SimCodeFunction::contextFunction(), d.aux)?
                )
            } else {
                dae_exp(rhs_exp, ctx, &mut pre, d)?
            };
            wr!(w; &pre, SNL, @rc_assign_retain(ty, &var_name, &rhs));
        }
        None => {
            wr!(w; "// ", &var_name, " has no default value.\n");
        }
    }
    Ok(())
}

pub(crate) fn record_var_alloc_init(
    w: &mut W,
    value: &Option<Ref<E>>,
    var_cref: &Ref<Cr>,
    bind_outside: bool,
    var_type_: &Ref<T>,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    let mut pre = W::buffer();
    let mut ctor_suffix = W::buffer();
    let type_name = exp_type_short(var_type_)?;
    let var_name = context_cref_no_prev_exp(var_cref, ctx, d.aux)?;
    let ctor_additional_inputs = if let T::T_COMPLEX { varLst, .. } = &**var_type_ {
        text(|w| {
            w.try_iter_empty(varLst.iter().zip(1..), None, |w, (sv, i1)| {
                wr!(w; record_init_outside_bindings(sv, i1, &mut ctor_suffix, ctx, &mut pre, d)?);
                Ok(())
            })
        })?
        .into_string()
    } else {
        String::new()
    };
    let allocation = cat!(
        &type_name,
        &ctor_suffix,
        "_construct(threadData, ",
        &var_name,
        &ctor_additional_inputs,
        ");"
    );
    match value {
        Some(rhs_exp) => {
            let mut pre_exp1 = W::buffer();
            let copy_stmt = if bind_outside {
                let in_var_name = cat!(
                    "in",
                    context_cref_no_prev_exp(var_cref, &SimCodeFunction::contextFunction(), d.aux)?
                );
                txt!(&type_name, "_copy(", &in_var_name, ", ", &var_name, ");")
            } else {
                text(|w| assign_rhs_exp_to_record_cref(w, var_cref, rhs_exp, var_type_, ctx, &mut pre_exp1, d))?
            };
            wr!(w;
                &pre, SNL,
                &allocation, SNL,
                &pre_exp1, SNL,
                &copy_stmt, ";\n"
                "\n"
            );
        }
        None => {
            wr!(w;
                &pre, SNL,
                &allocation, " // ", &var_name, " has no default value.\n"
            );
        }
    }
    Ok(())
}

pub(crate) fn record_init_outside_bindings(
    subvar: &Ref<DAE::Var>,
    ix: i32,
    ctor_suffix: &mut W,
    ctx: &Context,
    pre: &mut W,
    d: &mut Decls,
) -> Result<String> {
    if let DAE::Binding::EQBOUND { exp, .. } = &*subvar.binding
        && subvar.bind_from_outside
    {
        wr!(ctor_suffix; "_", ix);
        Ok(cat!(", ", dae_exp(exp, ctx, pre, d)?))
    } else if subvar.bind_from_outside {
        error("Record has binding from outside but found a non EQBOUND binding. Implement me.")
    } else {
        Ok(String::new())
    }
}

/// A Modelica `constant` array bound to a shared literal can never be assigned, so it can point
/// straight at the literal instead of allocating a fresh copy of it on every call. Restricted to
/// CONST on purpose: any other variability may be written to, and writing through a shared
/// literal would hit read-only memory. elaborateFunction makes a local that is never assigned
/// CONST.
pub(crate) fn array_var_const_literal_alias(
    w: &mut W,
    var_kind: &DAE::VarKind,
    value: &Option<Ref<E>>,
    bind_outside: bool,
    var_name: &str,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    if let DAE::VarKind::CONST { .. } = var_kind {
        if !bind_outside {
            if let Some(lit) = value
                && let E::SHARED_LITERAL { .. } = &**lit
            {
                let mut pre = W::buffer();
                let lit_exp = dae_exp(lit, ctx, &mut pre, d)?;
                wr!(w;
                    var_name, " = ", &lit_exp, "; /* constant: alias the shared literal, no copy needed */\n"
                );
            }
        }
    }
    Ok(())
}

pub(crate) fn array_var_alloc_init(
    w: &mut W,
    var_cref: &Ref<Cr>,
    var_type_: &Ref<T>,
    var_dims: &List<Ref<Dimension>>,
    value: &Option<Ref<E>>,
    bind_outside: bool,
    var_kind: &DAE::VarKind,
    ctx: &Context,
    d: &mut Decls,
) -> Result<()> {
    let type_name = exp_type_short(var_type_)?;
    let var_name = context_cref_no_prev_exp(var_cref, ctx, d.aux)?;
    let const_alias = text(|w| array_var_const_literal_alias(w, var_kind, value, bind_outside, &var_name, ctx, d))?;
    if !const_alias.is_empty() {
        wr!(w; &const_alias);
    } else {
        match value {
            Some(rhs_exp) => {
                let mut pre_exp_bind = W::buffer();
                let rhs = if bind_outside {
                    cat!(
                        "in",
                        context_cref_no_prev_exp(var_cref, &SimCodeFunction::contextFunction(), d.aux)?
                    )
                } else {
                    dae_exp(rhs_exp, ctx, &mut pre_exp_bind, d)?
                };
                if Expression::hasUnknownDims(var_dims)? {
                    wr!(w;
                        &pre_exp_bind, SNL,
                        &type_name, "_array_alloc_copy(", &rhs, ", ", &var_name, ");\n"
                        "\n"
                    );
                } else {
                    let mut pre_exp_alloc = W::buffer();
                    let dims_str = join(var_dims.iter(), ", ", |dim| {
                        Ok(cat!("(_index_t)", dimension(dim, ctx, &mut pre_exp_alloc, d)?))
                    })?;
                    wr!(w;
                        &pre_exp_alloc, SNL,
                        array_alloc(&type_name, &cat!("&(", &var_name, ")"), var_dims.len(), &dims_str)?, SNL,
                        &pre_exp_bind, SNL,
                        &type_name, "_array_copy_data(", &rhs, ", ", &var_name, ");\n"
                        "\n"
                    );
                }
            }
            None => {
                if Expression::hasUnknownDims(var_dims)? {
                    wr!(w;
                        "generic_array_create_flexible(&", &var_name, ", ", var_dims.len(), "); // ", &var_name,
                        " has unknown size and no default value. It is flexible.\n"
                    );
                } else {
                    let mut pre_exp_alloc = W::buffer();
                    let dims_str = join(var_dims.iter(), ", ", |dim| {
                        Ok(cat!("(_index_t)", dimension(dim, ctx, &mut pre_exp_alloc, d)?))
                    })?;
                    wr!(w;
                        &pre_exp_alloc, SNL,
                        array_alloc(&type_name, &cat!("&(", &var_name, ")"), var_dims.len(), &dims_str)?, " // ",
                        &var_name, " has no default value.\n"
                    );
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn record_definition(
    w: &mut W,
    orig_name: &str,
    enc_name: &str,
    field_names: &str,
    num_fields: i32,
) -> Result<()> {
    if enc_name != "SourceInfo_SOURCEINFO" {
        let fields_description = match num_fields {
            0 => cat!("const char* ", enc_name, "__desc__fields[1] = {\"no fields\"};"),
            _ => cat!(
                "const char* ",
                enc_name,
                "__desc__fields[",
                num_fields,
                "] = {",
                field_names,
                "};"
            ),
        };
        wr!(w;
            "#define ", enc_name, "__desc_added 1\n",
            &fields_description, SNL,
            "struct record_description ", enc_name, "__desc = {\n",
            in 2 {
                "\"", enc_name, "\", /* package_record__X */\n"
                "\"", orig_name, "\", /* package.record_X */\n",
                enc_name, "__desc__fields\n"
            },
            "};"
        );
    }
    Ok(())
}

pub(crate) fn records_file(
    w: &mut W,
    file_prefix: &str,
    record_decls: &List<RecordDeclaration>,
    is_simulation: bool,
) -> Result<()> {
    let rec_decls_file = if is_simulation {
        cat!(file_prefix, "_functions.h")
    } else {
        cat!(file_prefix, ".h")
    };
    wr!(w;
        "/* Additional record code for ", file_prefix, " generated by the OpenModelica Compiler ",
        Settings::getVersionNr(), ". */\n"
        "\n"
        "#include \"omc_simulation_settings.h\"\n"
        "#include \"", &rec_decls_file, "\"\n"
        "\n"
        "#ifdef __cplusplus\n"
        "extern \"C\" {\n"
        "#endif\n"
        "\n"
    );
    w.try_iter(record_decls.iter(), "\n\n", |w, rd| record_declaration(w, rd))?;
    wr!(w; SNL, "\n" "#ifdef __cplusplus\n" "}\n" "#endif\n" "\n");
    Ok(())
}

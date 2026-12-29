//! Records: declared record fields, object layout, construction, defaults,
//! field access and assignment, qualified crefs, element addresses.

use super::*;

/// One field of a record *declaration* (C's `RECORD_DECL_FULL` variables), which
/// the default constructor is built from.
pub(crate) struct RecDeclField {
    pub(super) name: ArcStr,
    pub(super) ty: metamodelica::Ref<DAE::Type>,
    /// The declared binding, evaluated in the record's own scope.
    value: Option<metamodelica::Ref<DAE::Exp>>,
    /// The binding came from a derived record (`record A = B(k=exp)`) and is
    /// evaluated in the using scope instead.
    pub(super) bind_outside: bool,
}

std::thread_local! {
    /// One field list per record class (the C target's one `<Rec>` struct), keyed
    /// by definition path. A record *expression*'s `T_COMPLEX` can disagree with
    /// its consumer's about a field type, which would give the two ends different
    /// field offsets; the declaration decides for both.
    static RECORD_DECLS: std::cell::RefCell<HashMap<String, Arc<Vec<RecDeclField>>>> =
        std::cell::RefCell::new(HashMap::default());
}

/// Install the module's record declarations (see [`RECORD_DECLS`]).
pub(crate) fn set_record_decls(decls: &List<SimCodeFunction::RecordDeclaration>) -> Result<()> {
    let mut map = HashMap::default();
    for d in decls {
        // Only `RECORD_DECL_FULL` declares a layout.
        let SimCodeFunction::RecordDeclaration::RECORD_DECL_FULL { defPath, variables, .. } = d else {
            continue;
        };
        let path = AbsynUtil::pathString(defPath.clone(), arcstr::literal!("."), true, false)?;
        let mut fields = Vec::new();
        for v in &**variables {
            let SimCodeFunction::Variable::Variable::VARIABLE {
                name,
                ty,
                value,
                bind_from_outside,
                ..
            } = &**v
            else {
                continue;
            };
            fields.push(RecDeclField {
                name: ArcStr::from(cref_ident(name)?),
                ty: ty.clone(),
                value: value.clone(),
                bind_outside: *bind_from_outside,
            });
        }
        map.insert(path.to_string(), Arc::new(fields));
    }
    RECORD_DECLS.with(|r| *r.borrow_mut() = map);
    Ok(())
}

pub(super) fn record_decl_fields(path: &str) -> Option<Arc<Vec<RecDeclField>>> {
    RECORD_DECLS.with(|r| r.borrow().get(path).cloned())
}

/// The declaration of record type `ty`, if the module declares one.
fn record_decl_of(ty: &DAE::Type) -> Result<Option<Arc<Vec<RecDeclField>>>> {
    let DAE::Type::T_COMPLEX {
        complexClassType: ClassInf::State::RECORD { path },
        ..
    } = ty
    else {
        return Ok(None);
    };
    let path_str = AbsynUtil::pathString(path.clone(), arcstr::literal!("."), true, false)?;
    Ok(record_decl_fields(&path_str))
}

/// The C a unit built from `Include` sources needs for the records its externals
/// take (MLS 3.7, section 12.9.1.3).
pub struct ExternalStructSources {
    /// Ahead of the sources: the structs the code generator defines, and the
    /// records' own `Include` annotations, which define the others.
    pub prelude: String,
    /// After the sources: an [`openmodelica_external_c::EXT_REC_PREFIX`] wrapper
    /// for each external whose records come in a struct an `Include` defines.
    pub wrappers: String,
    /// The externals the wrappers are for.
    pub wrapped: Vec<String>,
}

enum CMember {
    Scalar(&'static str),
    Record(String),
}

struct CStruct {
    tag: String,
    /// The record has no tag, so the external code may define the struct under
    /// any name and gets a `void*`.
    untagged: bool,
    /// C name and type, in declaration order.
    members: Vec<(String, CMember)>,
}

fn c_member(ty: &DAE::Type) -> Result<CMember> {
    Ok(match ty {
        DAE::Type::T_REAL { .. } => CMember::Scalar("double"),
        DAE::Type::T_STRING { .. } => CMember::Scalar("const char*"),
        DAE::Type::T_COMPLEX {
            complexClassType: ClassInf::State::RECORD { path },
            ..
        } => CMember::Record(AbsynUtil::pathString(path.clone(), arcstr::literal!("."), true, false)?.to_string()),
        _ => CMember::Scalar("int"),
    })
}

/// The C of [`ExternalStructSources`]. The hosts marshal a record as the struct of
/// its members in declaration order; a wrapper converts that one by member name to
/// the struct an `Include` defines, which may order them differently.
pub fn external_struct_sources(
    decls: &List<SimCodeFunction::RecordDeclaration>,
    sigs: &[ExtCallSig],
) -> Result<ExternalStructSources> {
    use std::fmt::Write;
    let mut structs: HashMap<String, CStruct> = HashMap::default();
    let mut generated: HashSet<String> = HashSet::default();
    let mut prelude = String::new();
    for d in decls {
        let SimCodeFunction::RecordDeclaration::RECORD_DECL_FULL {
            name,
            defPath,
            variables,
            externalStruct: Some(ext),
            ..
        } = d
        else {
            continue;
        };
        let SimCodeFunction::ExternalStruct {
            tag,
            memberNames,
            includes,
            define,
        } = ext;
        let mut members = Vec::new();
        for (v, cname) in variables.iter().zip(memberNames.iter()) {
            let SimCodeFunction::Variable::Variable::VARIABLE { ty, .. } = &**v else {
                continue;
            };
            members.push((cname.to_string(), c_member(&ty)?));
        }
        let untagged = tag.is_empty();
        let tag = if untagged {
            format!("omc_ext_{name}")
        } else {
            tag.to_string()
        };
        if *define {
            let _ = writeln!(prelude, "struct {tag} {{");
            for (cname, m) in &members {
                match m {
                    CMember::Scalar(t) => {
                        let _ = writeln!(prelude, "  {t} {cname};");
                    }
                    CMember::Record(p) => {
                        let inner = structs.get(p.as_str()).map(|s| s.tag.as_str()).unwrap_or(p.as_str());
                        let _ = writeln!(prelude, "  struct {inner} {cname};");
                    }
                }
            }
            prelude.push_str("};\n");
            generated.insert(tag.clone());
        }
        for i in includes.iter() {
            prelude.push_str(i);
            prelude.push('\n');
        }
        let path = AbsynUtil::pathString(defPath.clone(), arcstr::literal!("."), true, false)?;
        structs.insert(path.to_string(), CStruct { tag, untagged, members });
    }

    fn converts(path: &str, structs: &HashMap<String, CStruct>, generated: &HashSet<String>) -> bool {
        structs.get(path).is_some_and(|s| {
            !generated.contains(&s.tag)
                || s.members.iter().any(|(_, m)| match m {
                    CMember::Record(p) => converts(p, structs, generated),
                    CMember::Scalar(_) => false,
                })
        })
    }
    fn record_path(t: &SigTy) -> Option<&str> {
        match t {
            SigTy::Record { path, .. } => Some(path.as_str()),
            SigTy::Array { elem, .. } => record_path(elem),
            _ => None,
        }
    }

    let prefix = openmodelica_external_c::EXT_REC_PREFIX;
    let mut wrappers = String::new();
    let mut wrapped = Vec::new();
    let mut canon: HashMap<String, usize> = HashMap::default();
    for sig in sigs {
        let mut records = sig
            .args
            .iter()
            .map(|(t, _)| t)
            .chain(sig.ret.iter())
            .filter_map(record_path);
        if sig.lang != ExtLang::C
            || !records.clone().any(|p| converts(p, &structs, &generated))
            || !records.all(|p| structs.contains_key(p))
        {
            continue;
        }
        let mut body = String::new();
        let mut params = Vec::new();
        let mut proto = Vec::new();
        let mut call = Vec::new();
        let mut post = String::new();
        for (j, (ty, is_out)) in sig.args.iter().enumerate() {
            let rec = record_path(ty).map(|p| define_canon(p, &structs, &mut canon, &mut wrappers));
            match (ty, rec) {
                (SigTy::Record { path, .. }, Some(i)) => {
                    let s = &structs[path.as_str()];
                    let tag = &s.tag;
                    params.push(format!("void* a{j}"));
                    proto.push(c_pointer(s, *is_out));
                    let _ = writeln!(body, "  struct {tag} u{j};");
                    if *is_out {
                        let _ = writeln!(body, "  memset(&u{j}, 0, sizeof(u{j}));");
                        let _ = writeln!(post, "  omc_ext_from_{i}((struct omc_ext_canon_{i}*) a{j}, &u{j});");
                    } else {
                        let _ = writeln!(body, "  omc_ext_to_{i}(&u{j}, (const struct omc_ext_canon_{i}*) a{j});");
                    }
                    call.push(format!("{}&u{j}", if s.untagged { "(void*) " } else { "" }));
                }
                (SigTy::Array { elem, .. }, Some(i)) => {
                    let Some(path) = record_path(elem) else {
                        return Err("Codegen: array of records without a record type");
                    };
                    let s = &structs[path];
                    let tag = &s.tag;
                    params.push(format!("void* a{j}"));
                    proto.push(c_pointer(s, *is_out));
                    // The hosts put the element count ahead of the elements.
                    let _ = writeln!(
                        body,
                        "  size_t n{j} = (size_t) ((const unsigned long long*) a{j})[-1], k{j};\n  struct {tag}* u{j} = (struct {tag}*) calloc(n{j} ? n{j} : 1, sizeof(struct {tag}));"
                    );
                    if *is_out {
                        let _ = writeln!(
                            post,
                            "  for (k{j} = 0; k{j} < n{j}; k{j}++) omc_ext_from_{i}(&((struct omc_ext_canon_{i}*) a{j})[k{j}], &u{j}[k{j}]);"
                        );
                    } else {
                        let _ = writeln!(
                            body,
                            "  for (k{j} = 0; k{j} < n{j}; k{j}++) omc_ext_to_{i}(&u{j}[k{j}], &((const struct omc_ext_canon_{i}*) a{j})[k{j}]);"
                        );
                    }
                    let _ = writeln!(post, "  free(u{j});");
                    call.push(format!("{}u{j}", if s.untagged { "(void*) " } else { "" }));
                }
                _ => {
                    let ptr = *is_out || sig.passes_by_ref(j, ty) || matches!(ty, SigTy::Array { .. });
                    let Some(t) = openmodelica_external_c::ext_c_type(ty) else {
                        return Err("Codegen: external argument without a C type");
                    };
                    let t = format!("{t}{}", if ptr { "*" } else { "" });
                    params.push(format!("{t} a{j}"));
                    proto.push(t);
                    call.push(format!("a{j}"));
                }
            }
        }
        let name = &sig.name;
        let args = call.join(", ");
        let (ret, proto_ret) = match &sig.ret {
            Some(t @ SigTy::Record { path, .. }) if record_path(t).is_some() => {
                let i = define_canon(path, &structs, &mut canon, &mut wrappers);
                let tag = &structs[path.as_str()].tag;
                let _ = writeln!(body, "  struct {tag} r_ = {name}({args});");
                let _ = writeln!(
                    post,
                    "  struct omc_ext_canon_{i} c_;\n  omc_ext_from_{i}(&c_, &r_);\n  return c_;"
                );
                (format!("struct omc_ext_canon_{i}"), format!("struct {tag}"))
            }
            Some(t) => {
                let Some(ct) = openmodelica_external_c::ext_c_type(t) else {
                    return Err("Codegen: external result without a C type");
                };
                let _ = writeln!(body, "  {ct} r_ = {name}({args});");
                post.push_str("  return r_;\n");
                (ct.to_string(), ct.to_string())
            }
            None => {
                let _ = writeln!(body, "  {name}({args});");
                ("void".to_string(), "void".to_string())
            }
        };
        if sig.declare {
            let p = if proto.is_empty() {
                "void".to_string()
            } else {
                proto.join(", ")
            };
            let _ = writeln!(wrappers, "extern {proto_ret} {name}({p});");
        }
        let p = if params.is_empty() {
            "void".to_string()
        } else {
            params.join(", ")
        };
        let _ = write!(wrappers, "{ret} {prefix}{name}({p})\n{{\n{body}{post}}}\n");
        wrapped.push(name.clone());
    }
    if !wrappers.is_empty() {
        wrappers.insert_str(0, "#include <stdlib.h>\n#include <string.h>\n");
    }
    Ok(ExternalStructSources {
        prelude,
        wrappers,
        wrapped,
    })
}

fn c_pointer(s: &CStruct, is_out: bool) -> String {
    let c = if is_out { "" } else { "const " };
    if s.untagged {
        format!("{c}void*")
    } else {
        format!("{c}struct {}*", s.tag)
    }
}

/// The declaration-order struct of the record at `path` (as the hosts lay it out)
/// and the conversions between it and the record's own struct, once each; returns
/// their index.
fn define_canon(
    path: &str,
    structs: &HashMap<String, CStruct>,
    canon: &mut HashMap<String, usize>,
    out: &mut String,
) -> usize {
    use std::fmt::Write;
    if let Some(i) = canon.get(path) {
        return *i;
    }
    let s = &structs[path];
    let nested: Vec<Option<usize>> = s
        .members
        .iter()
        .map(|(_, m)| match m {
            CMember::Record(p) => Some(define_canon(p, structs, canon, out)),
            CMember::Scalar(_) => None,
        })
        .collect();
    let i = canon.len();
    canon.insert(path.to_string(), i);
    let tag = &s.tag;
    let _ = writeln!(out, "struct omc_ext_canon_{i} {{");
    for (k, (_, m)) in s.members.iter().enumerate() {
        match (m, nested[k]) {
            (CMember::Scalar(t), _) => {
                let _ = writeln!(out, "  {t} m{k};");
            }
            (CMember::Record(_), Some(n)) => {
                let _ = writeln!(out, "  struct omc_ext_canon_{n} m{k};");
            }
            (CMember::Record(_), None) => {}
        }
    }
    out.push_str("};\n");
    let mut to = String::new();
    let mut from = String::new();
    for (k, (cname, _)) in s.members.iter().enumerate() {
        match nested[k] {
            Some(n) => {
                let _ = writeln!(to, "  omc_ext_to_{n}(&u->{cname}, &c->m{k});");
                let _ = writeln!(from, "  omc_ext_from_{n}(&c->m{k}, &u->{cname});");
            }
            None => {
                let _ = writeln!(to, "  u->{cname} = c->m{k};");
                let _ = writeln!(from, "  c->m{k} = u->{cname};");
            }
        }
    }
    let _ = write!(
        out,
        "static void omc_ext_to_{i}(struct {tag}* u, const struct omc_ext_canon_{i}* c)\n{{\n{to}}}\n\
         static void omc_ext_from_{i}(struct omc_ext_canon_{i}* c, const struct {tag}* u)\n{{\n{from}}}\n"
    );
    i
}

pub(crate) fn mem_arg(offset: u32, align_log2: u32) -> we::MemArg {
    we::MemArg {
        offset: offset as u64,
        align: align_log2,
        target: we::MemArgTarget::Memory(0),
        ordering: None,
    }
}

/// The class default of record field `v` — the C target's `<Rec>_construct_p`
/// field init plus `recordInitOutsideBindings`. A binding synthesized from a
/// variable's own submods (`R r(i=2)`) is applied at its declaration, not here.
fn record_field_default(v: &DAE::Var) -> Option<metamodelica::Ref<DAE::Exp>> {
    match &*v.binding {
        DAE::Binding::EQBOUND {
            source: DAE::BindingSource::BINDING_FROM_RECORD_SUBMODS,
            ..
        } if !v.bind_from_outside => None,
        DAE::Binding::EQBOUND { exp, .. } => Some(exp.clone()),
        _ => None,
    }
}

/// The value of the constant member `cref` of the record type `ty`, if it has no
/// variable in the model (`constVarOrDaeExp`). In an array of components, the
/// binding in the type can be the one of the whole array.
pub(super) fn constant_member(
    ctx: &FnCtx,
    cref: &DAE::ComponentRef,
    ty: &DAE::Type,
    name: &str,
) -> Option<metamodelica::Ref<DAE::Exp>> {
    let DAE::Type::T_COMPLEX { varLst, .. } = ty else {
        return None;
    };
    let v = (&**varLst).into_iter().find(|v| v.name.as_str() == name)?;
    match (&v.attributes.variability, &*v.binding) {
        (openmodelica_frontend_types::SCode::Variability::CONST, DAE::Binding::EQBOUND { exp, .. })
            if !ctx.sim.as_ref().is_some_and(|sim| has_sim_var(sim, cref)) =>
        {
            Some(exp.clone())
        }
        _ => None,
    }
}

/// A record field: the list comes from the declaration (see [`RECORD_DECLS`]) so
/// every site lays the record out alike, the default from the type's `varLst`.
pub(super) struct RecField {
    pub(super) name: ArcStr,
    pub(super) sig: SigTy,
    pub(super) ty: metamodelica::Ref<DAE::Type>,
    default: Option<metamodelica::Ref<DAE::Exp>>,
    /// This use site binds the field from outside, so `default` belongs to the
    /// using scope (see [`RecDeclField::bind_outside`]).
    bind_outside: bool,
}

/// The canonical fields of record type `ty`, or `None` if `ty` is not a record.
pub(super) fn record_fields(ty: &DAE::Type) -> Result<Option<Vec<RecField>>> {
    let DAE::Type::T_COMPLEX {
        complexClassType: ClassInf::State::RECORD { path },
        varLst,
        ..
    } = ty
    else {
        return Ok(None);
    };
    let path_str = AbsynUtil::pathString(path.clone(), arcstr::literal!("."), true, false)?;
    let vars: Vec<&metamodelica::Ref<DAE::Var>> = (&**varLst).into_iter().collect();
    let declared: Vec<(ArcStr, metamodelica::Ref<DAE::Type>)> = match record_decl_fields(&path_str) {
        Some(d) => d.iter().map(|f| (f.name.clone(), f.ty.clone())).collect(),
        None => vars.iter().map(|v| (v.name.clone(), v.ty.clone())).collect(),
    };
    let mut out = Vec::with_capacity(declared.len());
    for (name, fty) in declared {
        let var = vars.iter().find(|v| v.name == name);
        // A `[:,:]` or `[size(y, 1)]` field has its shape only at the use site,
        // which is where C reads it (`var_lst |> v => constVarOrDaeExp(v, ...)`).
        let fty = match var {
            Some(v) if use_site_dims(&fty, &v.ty) => v.ty.clone(),
            _ => fty,
        };
        out.push(RecField {
            sig: sig_ty(&fty)?,
            default: var.and_then(|v| record_field_default(v)),
            bind_outside: var.is_some_and(|v| v.bind_from_outside),
            ty: fty,
            name,
        });
    }
    Ok(Some(out))
}

/// Whether a field declared with type `declared` takes the type `used` of its
/// use site: always for an unknown dimension, and for another non-constant
/// dimension if the use site has the same rank with constant dimensions.
fn use_site_dims(declared: &DAE::Type, used: &DAE::Type) -> bool {
    let (d, u) = (type_array_dims(declared), type_array_dims(used));
    let constant = |x: &metamodelica::Ref<DAE::Dimension>| matches!(&**x, DAE::Dimension::DIM_INTEGER { .. });
    d.iter().any(|x| matches!(&**x, DAE::Dimension::DIM_UNKNOWN))
        || (!d.iter().all(constant) && d.len() == u.len() && u.iter().all(constant))
}

/// The field values of a record's default constructor, one owned value per field
/// in a fresh local. A declared field binding is evaluated in the record's own scope
/// (C's `ths->_x`), a `bind_from_outside` one in this scope; the constructor is
/// inlined here, so the first scope is made by binding each finished field under
/// its own name.
pub(super) fn record_default_values(ctx: &mut FnCtx, ty: &DAE::Type) -> Result<(Vec<RecField>, Vec<u32>)> {
    let Some(fields) = record_fields(ty)? else {
        return Err("Codegen: default construction of a non-record type");
    };
    let decl = record_decl_of(ty)?;
    let decl_of = |name: &ArcStr| decl.as_ref().and_then(|d| d.iter().find(|f| &f.name == name));
    // Evaluated before any field name is shadowed below.
    let mut outside: Vec<Option<u32>> = Vec::with_capacity(fields.len());
    for f in &fields {
        outside.push(match (f.bind_outside, &f.default) {
            (true, Some(exp)) => {
                emit_field_value(ctx, &f.sig, exp)?;
                let t = ctx.alloc_temp(f.sig.vty());
                ctx.emit(we::Instruction::LocalSet(t));
                Some(t)
            }
            _ => None,
        });
    }
    // A record with no declaration has only the use site's binding.
    let bound = |f: &RecField| match decl_of(&f.name) {
        Some(d) if !d.bind_outside => d.value.clone().or_else(|| f.default.clone()),
        _ => f.default.clone(),
    };
    let defaults: Vec<_> = fields
        .iter()
        .zip(&outside)
        .map(|(f, outside)| {
            let default = if outside.is_some() { None } else { bound(f) };
            (f.name.clone(), default.into_iter().collect())
        })
        .collect();
    let mut vals = vec![0; fields.len()];
    let mut shadowed: Vec<(String, Option<(u32, SigTy)>)> = Vec::new();
    let result = (|ctx: &mut FnCtx| -> Result<()> {
        for i in openmodelica_codegen_util::SimCodeCodegenUtil::default_init_order(&defaults)? {
            let f = &fields[i];
            let fty = f.sig.clone();
            match (outside[i], &bound(f)) {
                (Some(t), _) => ctx.emit(we::Instruction::LocalGet(t)),
                (None, Some(exp)) => {
                    let _g = PartGuard::new(format!("the default of record field `{}`", f.name));
                    emit_field_value(ctx, &fty, exp)?;
                }
                (None, None) => emit_type_default(ctx, &f.ty)?,
            }
            let vt = ctx.alloc_temp(fty.vty());
            ctx.emit(we::Instruction::LocalSet(vt));
            vals[i] = vt;
            let name = f.name.to_string();
            let prev = ctx.locals.insert(name.clone(), (vt, fty));
            shadowed.push((name, prev));
        }
        Ok(())
    })(ctx);
    for (name, prev) in shadowed {
        match prev {
            Some(v) => ctx.locals.insert(name, v),
            None => ctx.locals.remove(&name),
        };
    }
    result?;
    Ok((fields, vals))
}

/// One record-field binding.
fn emit_field_value(ctx: &mut FnCtx, fty: &SigTy, exp: &DAE::Exp) -> Result<()> {
    let w = compile_exp(ctx, exp)?;
    coerce(ctx, w, fty.wty());
    Ok(())
}

/// The value a scalar variable of type `ty` has before anything is assigned to it.
fn emit_type_default(ctx: &mut FnCtx, ty: &DAE::Type) -> Result<()> {
    match ty {
        DAE::Type::T_REAL { .. } => ctx.emit(we::Instruction::F64Const(0.0f64.into())),
        DAE::Type::T_STRING { .. }
        | DAE::Type::T_ARRAY { .. }
        | DAE::Type::T_COMPLEX {
            complexClassType: ClassInf::State::RECORD { .. },
            ..
        } => {
            return crate::Codegen::lower::unsupported("a String, array or record default here");
        }
        _ => ctx.emit(we::Instruction::I32Const(0)),
    }
    Ok(())
}

/// A `METARECORDCALL` carries no `T_COMPLEX`, so its layout comes from the
/// module's record declarations.
pub(super) fn metarecord_sigty(path: &metamodelica::Ref<Absyn::Path>) -> Result<SigTy> {
    let path_str = AbsynUtil::pathString(path.clone(), arcstr::literal!("."), true, false)?;
    let Some(declared) = record_decl_fields(&path_str) else {
        crate::Codegen::record_error(format!(
            "Codegen: boxed record constructor for undeclared record `{path_str}`"
        ));
        return Err("Codegen: boxed record constructor for an undeclared record");
    };
    let mut fields = Vec::with_capacity(declared.len());
    for f in declared.iter() {
        fields.push((f.name.clone(), sig_ty(&f.ty)?));
    }
    Ok(SigTy::Record {
        path: path_str,
        fields: Arc::new(fields),
    })
}

/// The sizes of an array type when every one is a literal, i.e. its layout is
/// known at compile time.
pub(super) fn static_dims(ty: &DAE::Type) -> Option<Vec<i32>> {
    let dims = type_array_dims(ty);
    if dims.is_empty() {
        return None;
    }
    dims.iter()
        .map(|d| match &**d {
            DAE::Dimension::DIM_INTEGER { integer } => Some(*integer),
            DAE::Dimension::DIM_BOOLEAN => Some(2),
            DAE::Dimension::DIM_ENUM { size, .. } => Some(*size),
            _ => None,
        })
        .collect()
}

/// Evaluate a call for its side effects and discard any results. Shared by
/// `STMT_NORETCALL` and the `when`-body `NORETCALL` operator.
pub(super) fn emit_noretcall(ctx: &mut FnCtx, exp: &DAE::Exp) -> Result<()> {
    // A literal as a statement, which `algStmtNoretcall` makes no code for.
    if matches!(exp, DAE::Exp::SHARED_LITERAL { .. })
        || matches!(exp, DAE::Exp::ARRAY { array, .. } if array.is_empty())
    {
        return Ok(());
    }
    if c_runtime::emit_noretcall(ctx, exp)? {
        return Ok(());
    }
    let results = compile_call_drop(ctx, exp)?;
    for sty in results.iter().rev() {
        if sty.is_heap() {
            return crate::Codegen::lower::unsupported("a String, array or record result dropped here");
        }
        ctx.emit(we::Instruction::Drop);
    }
    Ok(())
}

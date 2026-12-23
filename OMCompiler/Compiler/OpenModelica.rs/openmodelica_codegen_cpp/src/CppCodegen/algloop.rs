//! The algebraic loops: OMCpp<prefix>Algloop<N>.{cpp,h} and AlgLoopMain.cpp.

use super::common::*;
use super::model::flag;
use arcstr::literal;
use metamodelica::{List, Ref, Result};
use openmodelica_backend_types::BackendDAE;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_frontend_base::{ComponentReference, Expression};
use openmodelica_frontend_dump::ComponentReferenceBasics as CRB;
use openmodelica_frontend_types::DAE;
use openmodelica_simcode_types::HashTableCrefSimVar::HashTable;
use openmodelica_simcode_types::SimCode::{Dependency, SimEqSystem, Sparsity, SparsityRow};
use openmodelica_simcode_types::SimCodeFunction::Context;
use openmodelica_simcode_types::SimCodeVar::SimVar;
use openmodelica_simcode_util::SimCodeFunctionUtil as F;
use openmodelica_text_writer::{TextWriter, wr, write_file};
use openmodelica_util::{Flags, System};

type W = TextWriter;
type Cr = DAE::ComponentRef;

const NOT_SUPPORTED: &str = "A matrix type is not supported";

const METHOD_DECLS: &str = concat!(
    "/// Provide index of equation\n",
    "virtual int getEquationIndex() const;\n",
    "/// Provide number (dimension) of variables according to data type\n",
    "virtual int getDimReal() const;\n",
    "/*/// Provide number (dimension) of residuals according to data type\n",
    "virtual int getDimRHS() const;test*/\n",
    " /// (Re-) initialize the system of equations\n",
    "virtual void initialize();\n",
    "\n",
    "/// Provide names of alg loop variables\n",
    "virtual void getNamesReal(const char** names) const;\n",
    "/// Provide nominal values for alg loop variables\n",
    "virtual void getNominalReal(double* nominals) const;\n",
    "/// Provide min values for alg loop variables\n",
    "virtual void getMinReal(double* mins) const;\n",
    "/// Provide max values for alg loop variables\n",
    "virtual void getMaxReal(double* maxs) const;\n",
    "\n",
    "/// Return simulation time\n",
    "virtual double getSimTime() const;\n",
    "/// Provide variables with given index to the system\n",
    "virtual void getReal(double* vars) const;\n",
    "/// Set variables with given index to the system\n",
    "virtual void setReal(const double* vars);\n",
    "virtual void getRealStartValues(double* vars) const;\n",
    "virtual void setRealStartValues();\n",
    "/// Evaluate equations for given variables\n",
    "virtual void evaluate();\n",
    "virtual bool isLinearTearing();\n",
    "virtual bool isConsistent();"
);

fn matrix_format() -> Result<arcstr::ArcStr> {
    Flags::getConfigString(Flags::MATRIX_FORMAT.clone())
}

fn is_jacobian(ctx: &Context) -> bool {
    matches!(
        ctx,
        Context::ALGLOOP_CONTEXT {
            genInitialisation: false,
            genJacobian: true
        }
    )
}

fn has_array_vars(crefs: &List<Ref<Cr>>) -> Result<bool> {
    let mut any = false;
    for cr in crefs.iter() {
        any |= U::isWholeArrayCref(cr)?;
    }
    Ok(any)
}

fn files_index(eq: &SimEqSystem) -> String {
    match eq {
        SimEqSystem::SES_LINEAR { lSystem, .. } => istr(lSystem.index),
        SimEqSystem::SES_NONLINEAR { nlSystem, .. } => istr(nlSystem.index),
        SimEqSystem::SES_MIXED { index, .. } => istr(*index),
        _ => " ".into(),
    }
}

fn main_include(w: &mut W, eq: &SimEqSystem, prefix: &str) {
    let i = match eq {
        SimEqSystem::SES_LINEAR { lSystem, .. } => lSystem.index,
        SimEqSystem::SES_NONLINEAR { nlSystem, .. } => nlSystem.index,
        _ => return,
    };
    wr!(w; "#include \"OMCpp", prefix, "Algloop", i, ".h\"\n#include \"OMCpp", prefix, "Algloop", i, ".cpp\"");
    w.nl();
}

fn no_sparsity(w: &mut W, m: &str, i: i32) {
    wr!(w; "bool ", m, "Algloop", i, "::getSparsityPattern(std::vector<std::pair<int, int> >& entries)\n{\n  return false;\n}");
}

fn entry(w: &mut W, col: &str) {
    wr!(w; "{ const int _col = ", col, "; if (_col >= 0 && _col < nCols) entries.push_back(std::make_pair(_row, _col)); }");
}

fn element_loop(name: String, size: &str, loops: &mut W, tails: &mut W) -> String {
    wr!(loops; "for (int ", name, " = 0; ", name, " < (int)(", size, "); ", name, "++) {");
    loops.nl();
    tails.lit("}");
    tails.nl();
    name
}

fn is_wholedim(s: &DAE::Subscript) -> bool {
    matches!(s, DAE::Subscript::WHOLEDIM)
}

fn regular_dependency(seed: &Ref<Cr>, dep: &Dependency) -> Result<bool> {
    Ok(match dep.kinds.iter().next() {
        None | Some(true) => false,
        Some(false) => {
            let subs = CRB::crefSubs(seed)?;
            subs.len() == 1 && subs.iter().all(|s| is_wholedim(s))
        }
    })
}

fn no_underscore(cr: &Ref<Cr>) -> Result<String> {
    Ok(U::crefStrNoUnderscore(cr.clone())?.to_string())
}

impl Gen<'_> {
    pub(crate) fn algloop_files<'e>(
        &self,
        eqs: impl IntoIterator<Item = &'e Ref<SimEqSystem>>,
        ctx: &Context,
        clock: i32,
    ) -> Result<()> {
        let prefix = &self.sc.fileNamePrefix;
        for eq in eqs {
            let (eq, num) = match &**eq {
                SimEqSystem::SES_LINEAR { lSystem, .. } => (&**eq, istr(lSystem.index)),
                SimEqSystem::SES_NONLINEAR { nlSystem, .. } => (&**eq, istr(nlSystem.index)),
                SimEqSystem::SES_MIXED { cont, .. } => (&**cont, files_index(cont)),
                _ => continue,
            };
            let mut a = self.with_buffers("");
            let cpp = a.algloop_cpp_file(eq, ctx, clock)?;
            write_file(&format!("OMCpp{prefix}Algloop{num}.cpp"), cpp)?;
            let h = a.algloop_header_file(eq, ctx)?;
            write_file(&format!("OMCpp{prefix}Algloop{num}.h"), h)?;
        }
        Ok(())
    }

    pub(crate) fn algloop_main_file(&self) -> Result<String> {
        let sc = self.sc;
        let prefix = &*sc.fileNamePrefix;
        let mut jac = W::buffer();
        for m in sc.jacobianMatrices.iter() {
            for c in m.columns.iter() {
                jac.iter(c.columnEqns.iter(), "\n", |w, eq| main_include(w, eq, prefix));
            }
        }
        let parts = U::getSubPartitions(sc.clockedPartitions.clone())?;
        let clocked = U::getClockedEquations(&parts);
        let mut files = W::buffer();
        files.iter(
            sc.allEquations
                .iter()
                .chain(sc.initialEquations.iter())
                .chain(clocked.iter()),
            "\n",
            |w, eq| main_include(w, eq, prefix),
        );
        let mut out = W::with_capacity(1 << 10);
        let w = &mut out;
        w.lit(concat!(
            "/*****************************************************************************\n",
            "*\n",
            "* Helper file that includes all alg-loop files.\n",
            "* This file is generated by the OpenModelica Compiler and produced to speed-up the compile time.\n",
            "*\n",
            "*****************************************************************************/\n",
            "#include <Core/System/LinearAlgLoopDefaultImplementation.h>\n",
            "#include <Core/System/NonLinearAlgLoopDefaultImplementation.h>\n",
            "//jac files\n"
        ));
        w.put(&jac);
        w.soft_nl();
        w.lit("//alg loop files\n");
        w.put(&files);
        Ok(out.into_string())
    }

    fn algloop_cpp_file(&mut self, eq: &SimEqSystem, ctx: &Context, clock: i32) -> Result<String> {
        let m = self.class_name().to_string();
        let sys = if is_jacobian(ctx) {
            format!("{m}Jacobian")
        } else {
            m.clone()
        };
        let mut out = W::with_capacity(1 << 13);
        let w = &mut out;
        match eq {
            SimEqSystem::SES_LINEAR { lSystem: ls, .. } => {
                let i = ls.index;
                w.nl();
                wr!(w; m, "Algloop", i, "::", m, "Algloop", i, "(", sys, concat!(
                    "* system, double* z, double* zDot, bool* conditions, shared_ptr<DiscreteEvents> discrete_events)\n",
                    "    : LinearAlgLoopDefaultImplementation()\n",
                    "    , _system(system)\n",
                    "    , __z(z)\n",
                    "    , __zDot(zDot)\n",
                    "\n"
                ));
                let size = ls.vars.len();
                let mut inits = W::buffer();
                let format = matrix_format()?;
                let sparse = match &*format {
                    "dense" => Some(false),
                    "sparse" => Some(true),
                    _ => None,
                };
                if let Some(sparse) = sparse {
                    if sparse {
                        wr!(&mut inits; ",__A(", size, ",", size, ",", ls.simJac.len(), ")");
                    } else {
                        wr!(&mut inits; ",__A(ublas::zero_matrix<double>(", size, ",", size, "))");
                    }
                    wr!(&mut inits; "\n, _conditions(conditions)\n, _discrete_events(discrete_events)\n, _functions(system->_functions)\n{\n  _useSparseFormat=",
                        if sparse { "true" } else { "false" }, ";\n");
                    inits.indent(2, |w| -> Result<()> {
                        self.init_dimension(w, eq, ctx)?;
                        w.soft_nl();
                        w.nl();
                        Ok(())
                    })?;
                } else {
                    inits.lit(NOT_SUPPORTED);
                }
                w.put(&inits);
                w.soft_nl();
                w.indent(3, |w| wr!(w; "_dimZeroFunc = ", zero_cross_length(self.sc), ";\n"));
                w.indent(2, |w| self.init_var_attributes(w, eq, ctx))?;
                w.soft_nl();
                let p = format!("{m}Algloop{i}");
                wr!(w; "}\n\n", p, "::~", p, "()\n{\n\n}\nint ", p, "::getDimZeroFunc() const\n{\n   return _dimZeroFunc;\n}\nbool ", p,
                    "::getFreeVariablesLock()\n{\n  return _system->getFreeVariablesLock();\n}\n\nbool ", p,
                    "::getUseSparseFormat()\n{\n  return LinearAlgLoopDefaultImplementation::getUseSparseFormat();\n}\n\nvoid ", p,
                    "::setUseSparseFormat(bool value)\n{\n  LinearAlgLoopDefaultImplementation::setUseSparseFormat(value);\n}\n\n");
                self.rhs_code(w, eq);
                w.soft_nl();
                w.lit("/*");
                if flag(&Flags::WRITE_TO_BUFFER)? {
                    self.residuals_code(w, eq);
                } else {
                    self.rhs_code(w, eq);
                }
                w.lit("*/\n");
                self.init_algloop(w, eq, ctx, clock)?;
                w.soft_nl();
                self.query_density(w, eq);
                w.soft_nl();
                self.update_linear(w, eq, ctx, clock)?;
                w.soft_nl();
                w.soft_nl();
                w.nl();
                self.default_implementation(w, eq, ctx)?;
                w.soft_nl();
                self.a_matrix_code(w, eq)?;
                w.soft_nl();
                self.linear_tearing_code(w, eq);
                w.soft_nl();
                w.lit("\n/*Additional member functions*/\n");
                w.put(&self.funcs);
            }
            SimEqSystem::SES_NONLINEAR { nlSystem: nls, .. } => {
                let i = nls.index;
                w.nl();
                wr!(w; m, "Algloop", i, "::", m, "Algloop", i, "(", sys, concat!(
                    "* system, double* z, double* zDot, bool* conditions, shared_ptr<DiscreteEvents> discrete_events)\n",
                    "    : NonLinearAlgLoopDefaultImplementation()\n",
                    "    , _system(system)\n",
                    "    , __z(z)\n",
                    "    , __zDot(zDot)\n",
                    "    , _conditions(conditions)\n",
                    "    , _discrete_events(discrete_events)\n",
                    "    , _functions(system->_functions)\n",
                    "\n",
                    "{\n",
                    "  _useSparseFormat=false;\n"
                ));
                w.indent(2, |w| -> Result<()> {
                    self.init_dimension(w, eq, ctx)?;
                    w.soft_nl();
                    wr!(w; "_dimZeroFunc = ", zero_cross_length(self.sc), ";\n");
                    if !has_array_vars(&nls.crefs)? {
                        self.init_var_attributes(w, eq, ctx)?;
                    }
                    w.soft_nl();
                    Ok(())
                })?;
                let p = format!("{m}Algloop{i}");
                wr!(w; "}\n\n", p, "::~", p, "()\n{\n\n}\n\nint ", p, "::getDimZeroFunc() const\n{\n   return _dimZeroFunc;\n}\n\nbool ", p,
                    "::getUseSparseFormat()\n{\n  return NonLinearAlgLoopDefaultImplementation::getUseSparseFormat();\n}\n\nvoid ", p,
                    "::setUseSparseFormat(bool value)\n{\n  NonLinearAlgLoopDefaultImplementation::setUseSparseFormat(value);\n}\n");
                self.rhs_code(w, eq);
                w.soft_nl();
                w.lit("/*");
                if flag(&Flags::WRITE_TO_BUFFER)? {
                    self.residuals_code(w, eq);
                } else {
                    self.rhs_code(w, eq);
                }
                w.lit("*/\n");
                self.init_algloop(w, eq, ctx, clock)?;
                w.soft_nl();
                w.nl();
                self.query_density(w, eq);
                w.soft_nl();
                w.soft_nl();
                self.update_nonlinear(w, eq, ctx, clock)?;
                w.soft_nl();
                self.sparsity_pattern(w, eq, ctx)?;
                w.soft_nl();
                w.nl();
                self.default_implementation(w, eq, ctx)?;
                w.soft_nl();
                self.a_matrix_code(w, eq)?;
                w.soft_nl();
                self.linear_tearing_code(w, eq);
                w.soft_nl();
                w.lit("\n/*Additional member functions*/\n");
                w.put(&self.funcs);
            }
            _ => {}
        }
        Ok(out.into_string())
    }

    fn algloop_header_file(&self, eq: &SimEqSystem, ctx: &Context) -> Result<String> {
        let m = self.class_name();
        let sys = if is_jacobian(ctx) {
            format!("{m}Jacobian")
        } else {
            m.to_string()
        };
        let mut out = W::with_capacity(1 << 12);
        let w = &mut out;
        wr!(w; concat!(
            "#pragma once\n",
            "#if defined(__TRICORE__)\n",
            "  #define BOOST_EXTENSION_ALGLOOPDEFAULTIMPL_DECL\n",
            "  #define BOOST_EXTENSION_EVENTHANDLING_DECL\n",
            "#endif\n",
            "\n",
            "//class EventHandling;\n",
            "class "
        ), sys, ";\nclass Functions;");
        w.soft_nl();
        match eq {
            SimEqSystem::SES_LINEAR { lSystem: ls, .. } => {
                let mut amatrix = W::buffer();
                let size = ls.vars.len();
                match &*matrix_format()? {
                    "dense" => {
                        amatrix.lit(" matrix_t __A; //dense\n\n //b vector\n");
                        amatrix.indent(1, |w| wr!(w; "StatArrayDim1<double,", size, "> __b;"));
                    }
                    "sparse" => {
                        amatrix.lit(" sparsematrix_t __A; //sparse\n\n //b vector\n");
                        amatrix.indent(1, |w| wr!(w; "StatArrayDim1<double,", size, "> __b;"));
                    }
                    _ => amatrix.lit(NOT_SUPPORTED),
                }
                let i = ls.index;
                wr!(w; "class ", m, "Algloop", i, ": public ILinearAlgLoop, public LinearAlgLoopDefaultImplementation\n{\n public:\n");
                w.indent(2, |w| {
                    wr!(w; m, "Algloop", i, "(", sys, concat!(
                        "* system,\n",
                        "                                 double* z, double* zDot, bool* conditions,\n",
                        "                                 shared_ptr<DiscreteEvents> discrete_events);\n",
                        "virtual ~"
                    ), m, "Algloop", i, "();\n\n");
                    w.lit(METHOD_DECLS);
                    w.soft_nl();
                    w.lit(concat!(
                        "\n",
                        "/// Provide the right hand side (residuals)\n",
                        "virtual void getb(double* vars) const;\n",
                        "virtual const matrix_t& getAMatrix() ;\n",
                        "virtual sparsematrix_t& getSparseAMatrix() ;\n",
                        "\n",
                        "bool getFreeVariablesLock();\n",
                        "bool getUseSparseFormat();\n",
                        "\n",
                        "void setUseSparseFormat(bool value);\n",
                        "float queryDensity();\n",
                        "virtual int getDimZeroFunc() const;\n"
                    ));
                });
                w.lit(" private:\n");
                w.indent(2, |w| {
                    wr!(w; "AlgloopVarAttributes _vars[", size,
                        "];\nFunctions* _functions;\n//states\ndouble* __z;\n//state derivatives\ndouble* __zDot;\n// A matrix\n");
                    w.put(&amatrix);
                    w.soft_nl();
                    wr!(w; "bool* _conditions;\nshared_ptr<DiscreteEvents> _discrete_events;\n", sys, "* _system;\n/*Additional member functions*/\n");
                    w.put(&self.decl);
                    w.soft_nl();
                });
                w.lit("};");
            }
            SimEqSystem::SES_NONLINEAR { nlSystem: nls, .. } => {
                let i = nls.index;
                wr!(w; "class ", m, "Algloop", i, ": public INonLinearAlgLoop, public NonLinearAlgLoopDefaultImplementation\n{\n public:\n");
                w.indent(2, |w| {
                    wr!(w; m, "Algloop", i, "(", sys, concat!(
                        "* system,\n",
                        "                                  double* z,double* zDot, bool* conditions,\n",
                        "                                  shared_ptr<DiscreteEvents> discrete_events);\n",
                        "virtual ~"
                    ), m, "Algloop", i, "();\n\n");
                    w.lit(METHOD_DECLS);
                    w.soft_nl();
                    w.lit(concat!(
                        "\n",
                        "/// Provide the right hand side (residuals)\n",
                        "virtual void getRHS(double* vars) const;\n",
                        "virtual const matrix_t& getSystemMatrix() ;\n",
                        "virtual sparsematrix_t& getSystemSparseMatrix() ;\n",
                        "virtual bool getSparsityPattern(std::vector<std::pair<int, int> >& entries);\n",
                        "\n",
                        "bool getUseSparseFormat();\n",
                        "void setUseSparseFormat(bool value);\n",
                        "float queryDensity();\n",
                        "virtual int getDimZeroFunc() const;\n"
                    ));
                });
                w.lit(concat!(
                    "private:\n",
                    "  std::vector<AlgloopVarAttributes> _vars;\n",
                    "  Functions* _functions;\n",
                    "  //states\n",
                    "  double* __z;\n",
                    "  //state derivatives\n",
                    "  double* __zDot;\n",
                    "  bool* _conditions;\n",
                    "  shared_ptr<DiscreteEvents> _discrete_events;\n"
                ));
                w.indent(2, |w| {
                    wr!(w; sys, "* _system;\n/*Additional member functions*/\n");
                    w.put(&self.decl);
                    w.soft_nl();
                });
                w.lit(" };");
            }
            _ => {}
        }
        Ok(out.into_string())
    }

    fn init_dimension(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context) -> Result<()> {
        match eq {
            SimEqSystem::SES_NONLINEAR { nlSystem: nls, .. } => {
                if !has_array_vars(&nls.crefs)? {
                    wr!(w; "_dimAEq = ", nls.crefs.len(), ";\nNonLinearAlgLoopDefaultImplementation::initialize();");
                } else {
                    w.lit("_dimAEq = ");
                    self.array_size(w, &nls.crefs, ctx)?;
                    w.lit(";\nif (_dimAEq > 0)\n  NonLinearAlgLoopDefaultImplementation::initialize();");
                }
            }
            SimEqSystem::SES_LINEAR { lSystem: ls, .. } => {
                let size = ls.vars.len();
                if ls.jacobianMatrix.is_some() {
                    wr!(w; "// Number of unknowns equations\n_dimAEq = ", size, ";\nLinearAlgLoopDefaultImplementation::initialize();");
                } else {
                    wr!(w; "// Number of unknowns/equations according to type (0: double, 1: int, 2: bool)\n_dimAEq = ", size,
                        ";\nLinearAlgLoopDefaultImplementation::initialize();\nfill_array(__b, 0.0);");
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn array_size(&mut self, w: &mut W, crefs: &List<Ref<Cr>>, ctx: &Context) -> Result<()> {
        let mut decls = W::buffer();
        w.try_iter(crefs.iter(), " + ", |w, cr| {
            if U::isWholeArrayCref(cr)? {
                let mut pre = W::buffer();
                let name = self.lhs_cref(cr, ctx, &mut pre, &mut decls)?;
                wr!(w; name, ".getNumElems()");
            } else {
                w.lit("1");
            }
            Ok(())
        })
    }

    fn init_var_attributes(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context) -> Result<()> {
        let sc = self.sc;
        let mut pre = W::buffer();
        let mut decls = W::buffer();
        let mut vars = W::buffer();
        match eq {
            SimEqSystem::SES_NONLINEAR { nlSystem: nls, .. } => {
                let mut elems = W::buffer();
                if !has_array_vars(&nls.crefs)? {
                    elems.try_iter(nls.crefs.iter().enumerate(), "\n", |w, (k, cr)| {
                        let init =
                            self.var_attributes(&*U::cref2simvar(cr.clone(), sc)?, cr, &mut pre, &mut decls, ctx)?;
                        wr!(w; "_vars[", k, "] = ", init, ";");
                        Ok(())
                    })?;
                    vars.lit("_vars.resize(_dimAEq);\n");
                    vars.put(&elems);
                } else {
                    let mut decls_cref = W::buffer();
                    elems.try_iter(nls.crefs.iter(), "\n", |w, cr| {
                        if !U::isWholeArrayCref(cr)? {
                            let init =
                                self.var_attributes(&*U::cref2simvar(cr.clone(), sc)?, cr, &mut pre, &mut decls, ctx)?;
                            wr!(w; "_vars[_off++] = ", init, ";");
                        } else {
                            let mut pre_elem = W::buffer();
                            let name = self.lhs_cref(cr, ctx, &mut pre_elem, &mut decls_cref)?;
                            let init =
                                self.var_attributes_elem(&*U::cref2simvar(cr.clone(), sc)?, &mut pre, &mut decls, ctx)?;
                            wr!(w; "for (size_t _i = 0; _i < ", name, ".getNumElems(); _i++)\n");
                            w.indent(2, |w| wr!(w; "_vars[_off++] = ", init, ";"));
                        }
                        Ok(())
                    })?;
                    vars.lit("_vars.resize(_dimAEq);\n{\n  size_t _off = 0;\n");
                    vars.indent(2, |w| {
                        w.put(&elems);
                        w.soft_nl();
                    });
                    vars.lit("}");
                }
            }
            SimEqSystem::SES_LINEAR { lSystem: ls, .. } => {
                vars.try_iter(ls.vars.iter().enumerate(), "\n", |w, (k, v)| {
                    let init = self.var_attributes(v, &v.name, &mut pre, &mut decls, ctx)?;
                    wr!(w; "_vars[", k, "] = ", init, ";");
                    Ok(())
                })?;
            }
            _ => {}
        }
        w.put(&decls);
        w.soft_nl();
        w.put(&pre);
        w.soft_nl();
        w.put(&vars);
        Ok(())
    }

    fn var_attributes(
        &mut self,
        v: &SimVar,
        elem: &Ref<Cr>,
        pre: &mut W,
        decls: &mut W,
        ctx: &Context,
    ) -> Result<String> {
        let mut name = String::new();
        push_cref_for_write_output(&mut name, &v.name);
        let state_der = matches!(v.varKind, BackendDAE::VarKind::STATE_DER);
        let nominal = if let Some(e) = &v.nominalValue {
            let p = self.exp(e, ctx, pre, decls)?;
            self.attr_elem(p, e, elem, ctx, pre, decls)?
        } else if let (true, Cr::CREF_QUAL { componentRef, .. }) = (state_der, &*v.name) {
            match &U::cref2simvar(componentRef.clone(), self.sc)?.nominalValue {
                Some(e) => self.exp(e, ctx, pre, decls)?,
                None => "1.0".into(),
            }
        } else {
            "1.0".into()
        };
        let min = match &v.minValue {
            Some(e) if !state_der => {
                let p = self.exp(e, ctx, pre, decls)?;
                self.attr_elem(p, e, elem, ctx, pre, decls)?
            }
            _ => "-HUGE_VAL".into(),
        };
        let max = match &v.maxValue {
            Some(e) if !state_der => {
                let p = self.exp(e, ctx, pre, decls)?;
                self.attr_elem(p, e, elem, ctx, pre, decls)?
            }
            _ => "HUGE_VAL".into(),
        };
        Ok(format!("AlgloopVarAttributes(\"{name}\", {nominal}, {min}, {max})"))
    }

    fn var_attributes_elem(&mut self, v: &SimVar, pre: &mut W, decls: &mut W, ctx: &Context) -> Result<String> {
        let mut name = String::new();
        push_cref_for_write_output(&mut name, &v.name);
        let state_der = matches!(v.varKind, BackendDAE::VarKind::STATE_DER);
        let attr = |g: &mut Self, e: &Ref<DAE::Exp>, pre: &mut W, decls: &mut W| -> Result<String> {
            let p = g.exp(e, ctx, pre, decls)?;
            Ok(if Expression::isArrayType(&Expression::r#typeof(e.clone())?) {
                format!("({p}).getData()[_i]")
            } else {
                p
            })
        };
        let nominal = match &v.nominalValue {
            Some(e) => attr(self, e, pre, decls)?,
            None => "1.0".into(),
        };
        let min = match &v.minValue {
            Some(e) if !state_der => attr(self, e, pre, decls)?,
            _ => "-HUGE_VAL".into(),
        };
        let max = match &v.maxValue {
            Some(e) if !state_der => attr(self, e, pre, decls)?,
            _ => "HUGE_VAL".into(),
        };
        Ok(format!("AlgloopVarAttributes(\"{name}\", {nominal}, {min}, {max})"))
    }

    fn attr_elem(
        &mut self,
        p: String,
        e: &Ref<DAE::Exp>,
        elem: &Ref<Cr>,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        let is_array = Expression::isArrayType(&Expression::r#typeof(e.clone())?);
        let subs = CRB::crefSubs(elem)?;
        let full = subs.len() == CRB::crefDims(elem)?.len();
        let scalar = F::crefSubIsScalar(elem)?;
        if !(is_array && full && scalar) {
            return Ok(p);
        }
        let mut s = W::buffer();
        s.try_iter(subs.iter(), ",", |w, sub| {
            if let DAE::Subscript::INDEX { exp } = &**sub {
                let x = self.exp(exp, ctx, pre, decls)?;
                w.s(&x);
            }
            Ok(())
        })?;
        Ok(format!("{p}({})", s.into_string()))
    }

    fn rhs_code(&self, w: &mut W, eq: &SimEqSystem) {
        let m = self.class_name();
        match eq {
            SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
                w.indent(1, |w| {
                    wr!(w; "void ", m, "Algloop", nlSystem.index,
                        "::getRHS(double* residuals) const\n{\n     NonLinearAlgLoopDefaultImplementation::getRHS(residuals);\n}\n\n");
                });
            }
            SimEqSystem::SES_LINEAR { lSystem: ls, .. } => {
                if ls.jacobianMatrix.is_some() {
                    wr!(w; "void ", m, "Algloop", ls.index,
                        "::getb(double* residuals) const\n{\n   LinearAlgLoopDefaultImplementation::getb(residuals);\n}\n\n");
                } else {
                    wr!(w; "void ", m, "Algloop", ls.index,
                        "::getb(double* residuals) const\n{\n  memcpy(residuals,__b.getData(),sizeof(double)* _dimAEq);\n}");
                }
            }
            _ => {}
        }
    }

    fn residuals_code(&self, w: &mut W, eq: &SimEqSystem) {
        let m = self.class_name();
        match eq {
            SimEqSystem::SES_LINEAR { lSystem, .. } => {
                w.indent(1, |w| {
                    wr!(w; "void ", m, "Algloop", lSystem.index,
                        "::getb(double* vars) const\n{\n  LinearAlgLoopDefaultImplementation::getb(vars);\n}");
                });
            }
            SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
                wr!(w; "\nvoid ", m, "Algloop", nlSystem.index,
                    "::getRHS(double* vars) const\n{\n  NonLinearAlgLoopDefaultImplementation::getRHS(vars);\n}");
            }
            SimEqSystem::SES_MIXED { cont, .. } => self.residuals_code(w, cont),
            _ => {}
        }
    }

    fn init_algloop(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context, clock: i32) -> Result<()> {
        let m = self.class_name().to_string();
        let clock_index = |w: &mut W| {
            if clock > 0 {
                wr!(w; "const int clockIndex = ", clock, ";");
            }
            w.soft_nl();
        };
        match eq {
            SimEqSystem::SES_NONLINEAR { nlSystem: nls, .. } => {
                wr!(w; "void ", m, "Algloop", nls.index, "::initialize()\n{\n");
                w.indent(2, |w| -> Result<()> {
                    clock_index(w);
                    if has_array_vars(&nls.crefs)? {
                        w.lit("// iteration variables that are whole arrays: their sizes and attributes depend on parameters\nint dim = ");
                        self.array_size(w, &nls.crefs, ctx)?;
                        w.lit(";\nif (dim != _dimAEq || _firstcall)\n{\n  _dimAEq = dim;\n  NonLinearAlgLoopDefaultImplementation::initialize();\n  _firstcall = true;\n}\n");
                        self.init_var_attributes(w, eq, ctx)?;
                    }
                    w.soft_nl();
                    w.nl();
                    Ok(())
                })?;
                w.lit(" if(_firstcall)\n {\n    getReal(_x0);\n   _firstcall=false;\n  }\n\n}");
            }
            SimEqSystem::SES_LINEAR { lSystem: ls, .. } => {
                if ls.jacobianMatrix.is_none() {
                    w.nl();
                }
                wr!(w; "void ", m, "Algloop", ls.index, "::initialize()\n{\n");
                w.indent(2, |w| {
                    clock_index(w);
                    w.nl();
                });
                w.lit("}");
            }
            _ => {}
        }
        Ok(())
    }

    fn query_density(&self, w: &mut W, eq: &SimEqSystem) {
        let m = self.class_name();
        match eq {
            SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
                wr!(w; "float ", m, "Algloop", nlSystem.index, "::queryDensity()\n{\n  return -1.;\n}");
            }
            SimEqSystem::SES_LINEAR { lSystem: ls, .. } => {
                if ls.jacobianMatrix.is_some() {
                    wr!(w; "float ", m, "Algloop", ls.index, "::queryDensity()\n{\n  return -1.;\n}");
                } else {
                    wr!(w; "float ", m, "Algloop", ls.index, "::queryDensity()\n{\n");
                    w.indent(2, |w| wr!(w; "return 100.*", ls.simJac.len(), "./_dimAEq/_dimAEq;\n"));
                    w.lit("}");
                }
            }
            _ => {}
        }
    }

    fn residuals_prebody(&mut self, w: &mut W, eq: &SimEqSystem, decls: &mut W, ctx: &Context) -> Result<()> {
        match eq {
            SimEqSystem::SES_RESIDUAL { .. } | SimEqSystem::SES_FOR_RESIDUAL { .. } => Ok(()),
            _ => self.equation(w, eq, ctx, decls),
        }
    }

    fn update_linear(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context, clock: i32) -> Result<()> {
        let SimEqSystem::SES_LINEAR { lSystem: ls, .. } = eq else {
            return Ok(());
        };
        let m = self.class_name().to_string();
        let format = matrix_format()?;
        let mut decls = W::buffer();
        if ls.jacobianMatrix.is_some() {
            let mut prebody = W::buffer();
            prebody.try_iter(ls.residual.iter(), "\n", |w, eq2| {
                self.residuals_prebody(w, eq2, &mut decls, ctx)
            })?;
            let mut body = W::buffer();
            let residuals = ls.residual.iter().filter_map(|eq2| match &**eq2 {
                SimEqSystem::SES_RESIDUAL { exp, .. } => Some(exp),
                _ => None,
            });
            body.try_iter(residuals.enumerate(), "\n", |w, (k, exp)| {
                let mut pre = W::buffer();
                let e = self.exp(exp, ctx, &mut pre, &mut decls)?;
                w.put(&pre);
                wr!(w; "_b[", k, "] = ", e, ";");
                Ok(())
            })?;
            wr!(w; "\nvoid ", m, "Algloop", ls.index, "::evaluate()\n{\n");
            w.indent(2, |w| {
                if clock > 0 {
                    wr!(w; "const int clockIndex = ", clock, ";");
                }
                w.soft_nl();
                w.put(&decls);
                w.soft_nl();
                w.lit("//prebody\n");
                w.put(&prebody);
                w.soft_nl();
                w.lit("//body\n");
                w.put(&body);
                w.soft_nl();
            });
            w.lit("}");
            return Ok(());
        }
        System::tmpTick();
        let sparse = format == "sparse";
        let mut a = W::buffer();
        let entries = ls.simJac.iter().filter_map(|(row, col, eq)| match &**eq {
            SimEqSystem::SES_RESIDUAL { exp, .. } => Some((*row, *col, exp)),
            _ => None,
        });
        a.try_iter(entries.enumerate(), "\n", |w, (k, (row, col, exp))| {
            let mut pre = W::buffer();
            let e = self.exp(exp, ctx, &mut pre, &mut decls)?;
            if matches!(&**exp, DAE::Exp::RCONST { .. }) {
                if sparse {
                    w.lit("//");
                    w.put(&pre);
                    wr!(w; "__A.value_data()[", k, "] = ", e, ";");
                } else {
                    w.put(&pre);
                    wr!(w; "__A(", row, ",", col, ")=", e, ";");
                }
            } else {
                w.put(&pre);
                w.soft_nl();
                if sparse {
                    wr!(w; "__A.value_data()[", k, "] = ", e, ";");
                } else {
                    wr!(w; "__A(", row, ",", col, ")=", e, ";");
                }
            }
            Ok(())
        })?;
        let mut b = W::buffer();
        b.try_iter(ls.beqs.iter().enumerate(), "\n", |w, (k, exp)| {
            let mut pre = W::buffer();
            let e = self.exp(exp, ctx, &mut pre, &mut decls)?;
            w.put(&pre);
            wr!(w; "__b(", k + 1, ") = ", e, ";");
            Ok(())
        })?;
        wr!(w; "void ", m, "Algloop", ls.index, "::evaluate()\n{\n");
        w.indent(2, |w| {
            w.put(&decls);
            w.soft_nl();
            w.put(&a);
            w.soft_nl();
            w.put(&b);
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }

    fn update_nonlinear(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context, clock: i32) -> Result<()> {
        let SimEqSystem::SES_NONLINEAR { nlSystem: nls, .. } = eq else {
            return Ok(());
        };
        let mut decls = W::buffer();
        let mut prebody = W::buffer();
        prebody.try_iter(nls.eqs.iter(), "\n", |w, eq2| {
            self.residuals_prebody(w, eq2, &mut decls, ctx)
        })?;
        let resizable = has_array_vars(&nls.crefs)?;
        let mut body = W::buffer();
        let mut k = 0;
        body.try_iter(nls.eqs.iter(), "\n", |w, eq2| {
            match &**eq2 {
                SimEqSystem::SES_RESIDUAL { exp, res_index, .. } => {
                    let mut pre = W::buffer();
                    let e = self.exp(exp, ctx, &mut pre, &mut decls)?;
                    let off = self.residual_offset(resizable, *res_index, &nls.eqs, k, ctx, &mut pre, &mut decls)?;
                    w.put(&pre);
                    wr!(w; "_res[", off, "] = ", e, ";");
                    k += 1;
                }
                SimEqSystem::SES_FOR_RESIDUAL {
                    exp,
                    iterators,
                    res_index,
                    ..
                } => {
                    let mut pre = W::buffer();
                    let e = self.exp(exp, ctx, &mut pre, &mut decls)?;
                    let mut for_part = W::buffer();
                    for_part.try_iter(iterators.iter(), "\n", |w, it| {
                        self.for_iterator(w, it, ctx, &mut pre, &mut decls)
                    })?;
                    let mut end = W::buffer();
                    end.iter(iterators.iter(), "\n", |w, _| w.lit("}"));
                    let mut shift = W::buffer();
                    shift.try_iter(iterators.iter(), "", |w, it| {
                        self.for_iterator_body(w, it, ctx, &mut pre, &mut decls)
                    })?;
                    shift.lit("0");
                    shift.iter(iterators.iter(), "", |w, _| w.lit(")"));
                    if Expression::isArrayType(&Expression::r#typeof(exp.clone())?) {
                        return unsupported("an array-valued SES_FOR_RESIDUAL in the C++ target".to_string());
                    }
                    let off = self.residual_offset(resizable, *res_index, &nls.eqs, k, ctx, &mut pre, &mut decls)?;
                    let mut assign = W::buffer();
                    assign.put(&pre);
                    wr!(&mut assign; "_res[", off, "+(");
                    assign.put(&shift);
                    wr!(&mut assign; ")] = ", e, ";");
                    w.put(&for_part);
                    w.soft_nl();
                    w.put(&assign);
                    w.soft_nl();
                    w.put(&end);
                    k += 1;
                }
                _ => {}
            }
            Ok(())
        })?;
        wr!(w; "void ", self.class_name(), "Algloop", nls.index, "::evaluate()");
        w.soft_nl();
        w.lit("{\n");
        w.indent(2, |w| {
            if clock > 0 {
                wr!(w; "const int clockIndex = ", clock, ";");
            }
            w.soft_nl();
            w.put(&decls);
            w.soft_nl();
            w.lit("//prebody\n");
            w.put(&prebody);
            w.soft_nl();
            w.lit("//body\n");
            w.put(&body);
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn residual_offset(
        &mut self,
        resizable: bool,
        res_index: i32,
        eqs: &List<Ref<SimEqSystem>>,
        k: i32,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<String> {
        if !resizable {
            return Ok(istr(res_index));
        }
        let e = self.exp(&U::residualOffsetExp(eqs, k)?, ctx, pre, decls)?;
        Ok(format!("({e})"))
    }

    fn for_iterator_body(
        &mut self,
        w: &mut W,
        it: &BackendDAE::SimIterator,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<()> {
        match it {
            BackendDAE::SimIterator::SIM_ITERATOR_RANGE {
                name,
                start,
                step,
                size,
                ..
            } => {
                let iter = self.context_cref(name, ctx)?;
                let start = self.exp(start, ctx, pre, decls)?;
                let step = self.exp(step, ctx, pre, decls)?;
                let size = self.exp(size, ctx, pre, decls)?;
                wr!(w; "(", iter, "-", start, ")/", step, "+", size, "*(");
            }
            BackendDAE::SimIterator::SIM_ITERATOR_LIST { name, size, .. } => {
                let iter = self.context_cref(name, ctx)?;
                wr!(w; iter, "_+", *size, "*(");
            }
        }
        Ok(())
    }

    fn sparsity_pattern(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context) -> Result<()> {
        let SimEqSystem::SES_NONLINEAR { nlSystem: nls, .. } = eq else {
            return Ok(());
        };
        let m = self.class_name().to_string();
        let jac = nls
            .jacobianMatrix
            .as_ref()
            .and_then(|jm| match (&jm.sparsityMatrix, &jm.crefsHT) {
                (Sparsity::SPARSITY { rows, .. }, Some(ht)) => Some((rows, ht)),
                _ => None,
            });
        let Some((rows, ht)) = jac else {
            no_sparsity(w, &m, nls.index);
            return Ok(());
        };
        if !has_array_vars(&nls.crefs)? {
            no_sparsity(w, &m, nls.index);
            return Ok(());
        }
        let mut decls = W::buffer();
        let seed = self.offset_decl(&U::jacobianOffsetVars(ht, &literal!("seed"))?, "seed", ctx, &mut decls)?;
        let res = self.offset_decl(&U::jacobianOffsetVars(ht, &literal!("res"))?, "res", ctx, &mut decls)?;
        let tmp = self.offset_decl(&U::jacobianOffsetVars(ht, &literal!("tmp"))?, "tmp", ctx, &mut decls)?;
        let mut rows_code = W::buffer();
        rows_code.try_iter(rows.iter(), "\n", |w, row| {
            self.sparsity_row(w, row, ht, ctx, &mut decls)
        })?;
        wr!(w; "bool ", m, "Algloop", nls.index, "::getSparsityPattern(std::vector<std::pair<int, int> >& entries)\n{\n  const int nCols = _dimAEq;\n");
        w.indent(2, |w| {
            w.put(&decls);
            w.soft_nl();
            w.put(&seed);
            w.soft_nl();
            w.put(&res);
            w.soft_nl();
            w.put(&tmp);
            w.soft_nl();
            w.lit("entries.clear();\n");
            w.put(&rows_code);
            w.soft_nl();
            w.lit("return true;\n");
        });
        w.lit("}");
        Ok(())
    }

    fn offset_decl(&mut self, vars: &List<Ref<SimVar>>, kind: &str, ctx: &Context, decls: &mut W) -> Result<W> {
        let mut out = W::buffer();
        if vars.is_empty() {
            return Ok(out);
        }
        let mut pre = W::buffer();
        let mut assigns = W::buffer();
        assigns.try_iter(vars.iter(), "\n", |w, v| {
            let size = self.exp(&U::simVarSizeExp(v)?, ctx, &mut pre, decls)?;
            wr!(w; "_jac_off_", kind, "[", v.index, "] = _jac_acc; _jac_acc += ", size, ";");
            Ok(())
        })?;
        wr!(&mut out; "std::vector<int> _jac_off_", kind, "(", U::jacobianOffsetSize(vars), ");\n{\n  int _jac_acc = 0;\n");
        out.indent(2, |w| {
            w.put(&pre);
            w.soft_nl();
            w.put(&assigns);
            w.soft_nl();
        });
        out.lit("}");
        Ok(out)
    }

    fn jac_var_offset(&mut self, v: &Ref<SimVar>, ht: &HashTable, ctx: &Context, decls: &mut W) -> Result<String> {
        let index = U::jacobianIndexExp(v, ht.clone())?;
        if let DAE::Exp::ICONST { integer } = &*index {
            return Ok(istr(*integer));
        }
        Ok(match v.varKind {
            BackendDAE::VarKind::SEED_VAR => format!("_jac_off_seed[{}]", v.index),
            BackendDAE::VarKind::JAC_VAR => format!("_jac_off_res[{}]", v.index),
            BackendDAE::VarKind::JAC_TMP_VAR => format!("_jac_off_tmp[{}]", v.index),
            _ => {
                let mut pre = W::buffer();
                let e = self.exp(&U::jacobianIndexExp(v, ht.clone())?, ctx, &mut pre, decls)?;
                format!("({e})")
            }
        })
    }

    fn sparsity_row(
        &mut self,
        w: &mut W,
        row: &SparsityRow,
        ht: &HashTable,
        ctx: &Context,
        decls: &mut W,
    ) -> Result<()> {
        let iters = &row.equation_iterators;
        let mut pre = W::buffer();
        let mut for_iter = W::buffer();
        for_iter.try_iter(iters.iter(), "\n", |w, it| {
            self.for_iterator(w, it, ctx, &mut pre, decls)
        })?;
        let mut for_tail = W::buffer();
        for_tail.iter(iters.iter(), "\n", |w, _| w.lit("}"));
        let mut flat = W::buffer();
        flat.try_iter(iters.iter(), "", |w, it| {
            self.for_iterator_body(w, it, ctx, &mut pre, decls)
        })?;
        flat.lit("0");
        flat.iter(iters.iter(), "", |w, _| w.lit(")"));
        let mut body = W::buffer();
        body.try_iter(row.solved_crefs.iter(), "\n", |w, sc| {
            self.sparsity_solved_cref(w, sc, &row.dependencies, iters.is_empty(), &flat, ht, ctx, decls)
        })?;
        let name = no_underscore(&row.equation_name)?.replace("/*", "").replace("*/", "");
        wr!(w; "/* ", name, " */\n");
        w.put(&pre);
        w.soft_nl();
        w.put(&for_iter);
        w.soft_nl();
        w.indent(2, |w| {
            w.put(&body);
            w.soft_nl();
        });
        w.put(&for_tail);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn sparsity_solved_cref(
        &mut self,
        w: &mut W,
        sc: &Ref<Cr>,
        deps: &List<(Ref<Cr>, Dependency, bool)>,
        no_iters: bool,
        flat: &W,
        ht: &HashTable,
        ctx: &Context,
        decls: &mut W,
    ) -> Result<()> {
        let v = U::simVarFromHT(ComponentReference::crefStripSubs(sc)?, ht)?;
        let off = self.jac_var_offset(&v, ht, ctx, decls)?;
        let subs = CRB::crefSubs(sc)?;
        let follows = !no_iters && subs.iter().last().is_some_and(|s| is_wholedim(s));
        let whole = subs.iter().filter(|s| is_wholedim(s)).count();
        let regular = if follows {
            !(subs.len() == 2 && whole == 2)
        } else {
            subs.len() == 1 && whole == 1
        };
        let mut cols = W::buffer();
        cols.try_iter(deps.iter(), "\n", |w, (seed, dep, rep)| {
            self.sparsity_column(w, seed, dep, *rep, regular, ht, ctx, decls)
        })?;
        if follows {
            w.lit("{\n");
            w.indent(2, |w| {
                w.lit("const int _wr = ");
                w.put(flat);
                wr!(w; ";\nconst int _row = ", off, " + _wr;\n");
                w.put(&cols);
                w.soft_nl();
            });
            w.lit("}");
            return Ok(());
        }
        let mut loops = W::buffer();
        let mut tails = W::buffer();
        let mut pre = W::buffer();
        let pos = self.cref_elements(sc, false, &mut loops, &mut tails, &mut pre, ctx, decls)?;
        if pos.is_empty() {
            wr!(w; "return false; /* unsupported subscripts of ", no_underscore(sc)?, " */");
            return Ok(());
        }
        w.lit("{\n");
        w.indent(2, |w| {
            w.put(&pre);
            w.soft_nl();
            w.put(&loops);
            w.soft_nl();
            wr!(w; "const int _wr = ", pos, ";\nconst int _row = ", off, " + _wr;\n");
            w.put(&cols);
            w.soft_nl();
            w.put(&tails);
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn sparsity_column(
        &mut self,
        w: &mut W,
        seed: &Ref<Cr>,
        dep: &Dependency,
        rep: bool,
        regular: bool,
        ht: &HashTable,
        ctx: &Context,
        decls: &mut W,
    ) -> Result<()> {
        let is_regular = regular && !rep && regular_dependency(seed, dep)?;
        let v = U::simVarFromHT(ComponentReference::crefStripSubs(seed)?, ht)?;
        let off = self.jac_var_offset(&v, ht, ctx, decls)?;
        if is_regular {
            entry(w, &format!("{off} + _wr"));
        } else if CRB::crefSubs(seed)?.is_empty() {
            self.column_elements(w, seed, &off, ctx, decls)?;
        } else {
            match U::simVarExactFromHT(seed.clone(), ht)? {
                Some(ev) => {
                    let col = self.jac_var_offset(&ev, ht, ctx, decls)?;
                    entry(w, &col);
                }
                None => self.column_elements(w, seed, &off, ctx, decls)?,
            }
        }
        Ok(())
    }

    fn column_elements(&mut self, w: &mut W, seed: &Ref<Cr>, off: &str, ctx: &Context, decls: &mut W) -> Result<()> {
        let mut loops = W::buffer();
        let mut tails = W::buffer();
        let mut pre = W::buffer();
        let pos = self.cref_elements(seed, true, &mut loops, &mut tails, &mut pre, ctx, decls)?;
        if pos.is_empty() {
            wr!(w; "return false; /* unsupported subscripts of ", no_underscore(seed)?, " */");
            return Ok(());
        }
        w.lit("{\n");
        w.indent(2, |w| {
            w.put(&pre);
            w.soft_nl();
            w.put(&loops);
            w.soft_nl();
            entry(w, &format!("{off} + {pos}"));
            w.soft_nl();
            w.put(&tails);
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn cref_elements(
        &mut self,
        cr: &Ref<Cr>,
        col_major: bool,
        loops: &mut W,
        tails: &mut W,
        pre: &mut W,
        ctx: &Context,
        decls: &mut W,
    ) -> Result<String> {
        let dims = CRB::crefDims(cr)?;
        if dims.is_empty() {
            return Ok("0".into());
        }
        let subs = CRB::crefSubs(cr)?;
        if subs.is_empty() || dims.len() == subs.len() {
            return self.cref_elements_subs(&dims, &subs, subs.is_empty(), col_major, loops, tails, pre, ctx, decls);
        }
        Ok(String::new())
    }

    #[allow(clippy::too_many_arguments)]
    fn cref_elements_subs(
        &mut self,
        dims: &List<Ref<DAE::Dimension>>,
        subs: &List<Ref<DAE::Subscript>>,
        all_whole: bool,
        col_major: bool,
        loops: &mut W,
        tails: &mut W,
        pre: &mut W,
        ctx: &Context,
        decls: &mut W,
    ) -> Result<String> {
        let id = System::tmpTick();
        let mut unsupported = false;
        let mut terms = String::new();
        for (k, dim) in dims.iter().enumerate() {
            let size = self.exp(&Expression::dimensionSizeExpHandleUnkown(dim)?, ctx, pre, decls)?;
            let sub = if all_whole { None } else { subs.iter().nth(k) };
            let idx = match sub.map(|s| &**s) {
                None | Some(DAE::Subscript::WHOLEDIM) => element_loop(format!("_e{id}_{k}"), &size, loops, tails),
                Some(DAE::Subscript::INDEX { exp }) => format!("({}) - 1", self.exp(exp, ctx, pre, decls)?),
                Some(_) => {
                    unsupported = true;
                    String::new()
                }
            };
            if col_major {
                terms.push_str(&format!("({idx})+({size})*("));
            } else {
                terms.push_str(&format!(")*({size})+({idx})"));
            }
        }
        if unsupported {
            return Ok(String::new());
        }
        let n = dims.len() as usize;
        Ok(if col_major {
            format!("{terms}0{}", ")".repeat(n))
        } else {
            format!("{}0{terms}", "(".repeat(n))
        })
    }

    fn default_implementation(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context) -> Result<()> {
        let (i, base) = match eq {
            SimEqSystem::SES_LINEAR { lSystem, .. } => (lSystem.index, "LinearAlgLoopDefaultImplementation"),
            SimEqSystem::SES_NONLINEAR { nlSystem, .. } => (nlSystem.index, "NonLinearAlgLoopDefaultImplementation"),
            _ => return Ok(()),
        };
        let p = format!("{}Algloop{i}", self.class_name());
        wr!(w; "/// Provide index of equation\nint ", p, "::getEquationIndex() const\n{\n");
        w.indent(2, |w| wr!(w; "return ", i, ";\n"));
        wr!(w; "}\n\n/// Provide number (dimension) of variables according to data type\nint ", p, "::getDimReal() const\n{\n  return ", base,
            "::getDimReal();\n}\n\nbool ", p, "::isConsistent()\n{\n  return _system->isConsistent();\n}\n\n/// Provide names of alg loop variables\nvoid ", p,
            "::getNamesReal(const char** names) const\n{\n  for (int i = 0; i < _dimAEq; i++)\n    names[i] = _vars[i].name;\n}\n\n/// Provide nominal values for alg loop variables\nvoid ", p,
            "::getNominalReal(double* nominals) const\n{\n  for (int i = 0; i < _dimAEq; i++)\n    nominals[i] = _vars[i].nominal;\n}\n\n/// Provide min values for alg loop variables\nvoid ", p,
            "::getMinReal(double* mins) const\n{\n  for (int i = 0; i < _dimAEq; i++)\n    mins[i] = _vars[i].minValue;\n}\n\n/// Provide max values for alg loop variables\nvoid ", p,
            "::getMaxReal(double* maxs) const\n{\n  for (int i = 0; i < _dimAEq; i++)\n    maxs[i] = _vars[i].maxValue;\n}\n\n/// Return simulation time\ndouble ", p,
            "::getSimTime() const\n{\n  return _system->_simTime;\n}\n\n/// Provide variables with given index to the system\nvoid ", p,
            "::getReal(double* vars) const\n{\n");
        w.indent(2, |w| -> Result<()> {
            self.get_vars(w, eq, ctx)?;
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n\n/// Set variables with given index to the system\nvoid ", p, "::setReal(const double* vars)\n{\n");
        w.indent(2, |w| -> Result<()> {
            self.set_vars(w, eq, ctx)?;
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n /// Set start values\nvoid ", p, "::setRealStartValues()\n{\n   getReal(_x0);\n}\n");
        if let SimEqSystem::SES_LINEAR { .. } = eq {
            wr!(w; "void ", p, "::getRealStartValues(double* vars) const\n{\n   LinearAlgLoopDefaultImplementation::getRealStartValues(vars);\n}");
        } else {
            w.indent(1, |w| wr!(w; "void ", p, "::getRealStartValues(double* vars) const\n"));
            w.lit("{\n    NonLinearAlgLoopDefaultImplementation::getRealStartValues(vars);\n}");
        }
        Ok(())
    }

    fn get_vars(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context) -> Result<()> {
        let mut decls = W::buffer();
        match eq {
            SimEqSystem::SES_NONLINEAR { nlSystem: nls, .. } => {
                if !has_array_vars(&nls.crefs)? {
                    w.nl();
                    w.indent(1, |w| {
                        w.try_iter(nls.crefs.iter().enumerate(), "\n", |w, (k, cr)| {
                            let mut pre = W::buffer();
                            let name = self.lhs_cref(cr, ctx, &mut pre, &mut decls)?;
                            wr!(w; "vars[", k, "] = ", name, ";");
                            Ok(())
                        })
                    })?;
                } else {
                    w.lit("size_t _off = 0;\n");
                    w.try_iter(nls.crefs.iter(), "\n", |w, cr| {
                        let mut pre = W::buffer();
                        let name = self.lhs_cref(cr, ctx, &mut pre, &mut decls)?;
                        if U::isWholeArrayCref(cr)? {
                            wr!(w; "{ const BaseArray<double>& _a = ", name,
                                "; std::copy(_a.getData(), _a.getData() + _a.getNumElems(), vars + _off); _off += _a.getNumElems(); }");
                        } else {
                            wr!(w; "vars[_off++] = ", name, ";");
                        }
                        Ok(())
                    })?;
                }
            }
            SimEqSystem::SES_LINEAR { lSystem: ls, .. } => {
                w.try_iter(ls.vars.iter().enumerate(), "\n", |w, (k, v)| {
                    let mut c = String::new();
                    self.push_cref1(&mut c, &v.name, ctx)?;
                    wr!(w; "vars[", k, "] = ", c, ";");
                    Ok(())
                })?;
            }
            _ => {}
        }
        Ok(())
    }

    fn set_vars(&mut self, w: &mut W, eq: &SimEqSystem, ctx: &Context) -> Result<()> {
        let mut decls = W::buffer();
        match eq {
            SimEqSystem::SES_NONLINEAR { nlSystem: nls, .. } => {
                if !has_array_vars(&nls.crefs)? {
                    w.nl();
                    w.indent(1, |w| {
                        w.try_iter(nls.crefs.iter().enumerate(), "\n", |w, (k, cr)| {
                            let mut pre = W::buffer();
                            let name = self.lhs_cref(cr, ctx, &mut pre, &mut decls)?;
                            match self.pre_var(cr) {
                                Some(v) => wr!(w; v, " = vars[", k, "];\n_discrete_events->save(", v, ",", v, ");"),
                                None => wr!(w; name, " = vars[", k, "];"),
                            }
                            Ok(())
                        })
                    })?;
                } else {
                    w.lit("size_t _off = 0;\n");
                    w.try_iter(nls.crefs.iter(), "\n", |w, cr| {
                        let mut pre = W::buffer();
                        let name = self.lhs_cref(cr, ctx, &mut pre, &mut decls)?;
                        if U::isWholeArrayCref(cr)? {
                            wr!(w; "{ BaseArray<double>& _a = ", name,
                                "; std::copy(vars + _off, vars + _off + _a.getNumElems(), _a.getData()); _off += _a.getNumElems(); }");
                        } else {
                            match self.pre_var(cr) {
                                Some(v) => wr!(w; v, " = vars[_off++];\n_discrete_events->save(", v, ",", v, ");"),
                                None => wr!(w; name, " = vars[_off++];"),
                            }
                        }
                        Ok(())
                    })?;
                }
            }
            SimEqSystem::SES_LINEAR { lSystem: ls, .. } => {
                w.try_iter(ls.vars.iter().enumerate(), "\n", |w, (k, v)| {
                    let mut c = String::new();
                    self.push_cref1(&mut c, &v.name, ctx)?;
                    wr!(w; c, " = vars[", k, "];");
                    Ok(())
                })?;
            }
            _ => {}
        }
        Ok(())
    }

    fn pre_var(&self, cr: &Cr) -> Option<String> {
        match cr {
            Cr::CREF_QUAL {
                ident, componentRef, ..
            } if ident == "$PRE" => Some(format!("_system->{}", self.cref(componentRef))),
            _ => None,
        }
    }

    fn a_matrix_code(&self, w: &mut W, eq: &SimEqSystem) -> Result<()> {
        let m = self.class_name();
        match eq {
            SimEqSystem::SES_NONLINEAR { nlSystem: nls, .. } => {
                let p = format!("{m}Algloop{}", nls.index);
                match &nls.jacobianMatrix {
                    Some(jm) if !jm.columns.is_empty() => {
                        wr!(w; "\nconst matrix_t& ", p, "::getSystemMatrix()\n{\n");
                        w.indent(2, |w| wr!(w; "return static_cast<", m, "Mixed*>(_system)->getJacobian(", jm.jacobianIndex, ");\n"));
                        wr!(w; "}\n\nsparsematrix_t& ", p, "::getSystemSparseMatrix()\n{\n  throw ModelicaSimulationError(MATH_FUNCTION, \"Sparse symbolic Jacobian is not suported yet\");\n}");
                    }
                    _ => {
                        wr!(w; "\nconst matrix_t& ", p,
                            "::getSystemMatrix()\n{\n  // return empty matrix to indicate that no symbolic Jacobian is available\n  static matrix_t empty(0, 0);\n  return empty;\n}\n\nsparsematrix_t& ", p,
                            "::getSystemSparseMatrix()\n{\n  throw ModelicaSimulationError(MATH_FUNCTION, \"Sparse symbolic Jacobian is not suported yet\");\n}");
                    }
                }
            }
            SimEqSystem::SES_LINEAR { lSystem: ls, .. } => {
                let p = format!("{m}Algloop{}", ls.index);
                let format = matrix_format()?;
                let (dense, sparse, space) = match &ls.jacobianMatrix {
                    Some(jm) => (
                        format!(
                            "return static_cast<{m}Mixed*>(_system)->getJacobian({});",
                            jm.jacobianIndex
                        ),
                        format!(
                            "return static_cast<{m}Mixed*>(_system)->getSparseJacobian({});",
                            jm.jacobianIndex
                        ),
                        " ",
                    ),
                    None => ("return __A;".to_string(), "return __A;".to_string(), ""),
                };
                let (get_dense, get_sparse) = match &*format {
                    "dense" => (
                        dense.as_str(),
                        "throw ModelicaSimulationError(MATH_FUNCTION, \"Sparse matrix is not activated\");",
                    ),
                    "sparse" => (
                        "throw ModelicaSimulationError(MATH_FUNCTION, \"Dense matrix is not activated\");",
                        sparse.as_str(),
                    ),
                    _ => (NOT_SUPPORTED, NOT_SUPPORTED),
                };
                wr!(w; "\nconst matrix_t& ", p, "::getAMatrix()\n{\n");
                w.indent(2, |w| {
                    w.s(get_dense);
                    w.soft_nl();
                });
                wr!(w; "}\n\nsparsematrix_t& ", p, "::getSparseAMatrix(", space, ")\n{\n");
                w.indent(2, |w| {
                    w.s(get_sparse);
                    w.soft_nl();
                });
                w.lit("}");
            }
            _ => {}
        }
        Ok(())
    }

    fn linear_tearing_code(&self, w: &mut W, eq: &SimEqSystem) {
        let (i, tearing) = match eq {
            SimEqSystem::SES_NONLINEAR { nlSystem, .. } => (nlSystem.index, false),
            SimEqSystem::SES_LINEAR { lSystem, .. } => (lSystem.index, lSystem.jacobianMatrix.is_some()),
            _ => return,
        };
        wr!(w; "\nbool ", self.class_name(), "Algloop", i, "::isLinearTearing()\n{\n  return ", if tearing { "true" } else { "false" }, ";\n}");
    }
}

//! OMCpp<prefix>Jacobian.cpp and OMCpp<prefix>StateSelection.cpp.

use super::common::*;
use super::initcpp::{algloop_includes, algloop_systems};
use metamodelica::{List, Ref, Result};
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_simcode_types::SimCode::{JacobianColumn, JacobianMatrix, SimEqSystem};
use openmodelica_simcode_types::SimCodeFunction::{self, Context};
use openmodelica_text_writer::{TextWriter, wr};
use openmodelica_util::Flags;

type W = TextWriter;

fn matrix_format() -> Result<arcstr::ArcStr> {
    Flags::getConfigString(Flags::MATRIX_FORMAT.clone())
}

fn column_rows(cols: &List<Ref<JacobianColumn>>) -> String {
    let mut s = String::new();
    for (k, c) in cols.iter().enumerate() {
        if k > 0 {
            s.push('\n');
        }
        push_i(&mut s, c.numberOfResultVars);
    }
    s
}

fn initial_analytic_jacobian(w: &mut W, m: &JacobianMatrix) -> Result<()> {
    if m.seedVars.is_empty() || m.coloredCols.is_empty() {
        return Ok(());
    }
    let sp_size: i32 = m.sparsity.iter().map(|(_, l)| l.len()).sum();
    let rows = column_rows(&m.columns);
    let mut tmp = String::new();
    for (k, c) in m.columns.iter().enumerate() {
        if k > 0 {
            tmp.push('\n');
        }
        push_i(&mut tmp, i64::from(U::numScalarElems(&c.columnVars)?));
    }
    let n = m.seedVars.len();
    let name = &m.matrixName;
    wr!(w; ", _", name, "jacobian(");
    match matrix_format()?.as_str() {
        "dense" => wr!(w; "ublas::zero_matrix<double>(", rows, ",", n, ")"),
        "sparse" => wr!(w; rows, ",", n, ",", sp_size),
        _ => w.lit("A matrix type is not supported"),
    }
    wr!(w; ")\n, _", name, "jac_y(ublas::zero_vector<double>(", rows, "))\n, _", name, "jac_tmp(ublas::zero_vector<double>(", tmp,
        "))\n, _", name, "jac_x(ublas::zero_vector<double>(", n, "))");
    Ok(())
}

fn initial_analytic_jacobian2(w: &mut W, m: &JacobianMatrix) {
    if m.seedVars.is_empty() || m.matrixName != "A" {
        return;
    }
    let name = &m.matrixName;
    w.lit("  if(_AColorOfColumn)\n    delete [] _AColorOfColumn;\n");
    w.indent(2, |w| {
        wr!(w; "_AColorOfColumn = new int[", m.seedVars.len(), "];\n_AMaxColors = ", m.maxColorCols,
            ";\nif(_AColumnsOfColor)\n  delete [] _AColumnsOfColor;\n_AColumnsOfColor = new std::vector<int>[", m.coloredCols.len(),
            "];\nif(_ADependenciesOfColumn)\n  delete [] _ADependenciesOfColumn;\n_ADependenciesOfColumn = new std::vector<int>[",
            m.seedVars.len(), "];\n\n/* write color array (deprecated) */\n");
        let colors = m.coloredCols.iter().filter(|l| !l.is_empty());
        w.iter(colors.enumerate(), "\n", |w, (k, cols)| {
            w.iter(cols.iter(), "\n", |w, i| wr!(w; "_", name, "ColorOfColumn[", *i, "] = ", k + 1, ";"));
        });
        w.soft_nl();
        w.lit("\n/* write color to columns mapping */\n");
        w.iter(m.coloredCols.iter().enumerate(), "\n", |w, (k, cols)| {
            wr!(w; "_AColumnsOfColor[", k, "] = {");
            w.iter(cols.iter(), ", ", |w, i| w.int(*i));
            w.lit("};");
        });
        w.soft_nl();
        w.lit("\n/* write dependencies */\n");
        w.iter(m.sparsity.iter(), "\n", |w, (i, deps)| {
            wr!(w; "_ADependenciesOfColumn[", *i, "] = {");
            w.iter(deps.iter(), ", ", |w, d| w.int(*d));
            w.lit("};");
        });
    });
}

impl Gen<'_> {
    pub(crate) fn jacobian_cpp_file(&mut self) -> Result<String> {
        let sc = self.sc;
        let name = self.class_name().to_string();
        let mut init_mats = W::buffer();
        init_mats.try_iter_empty(sc.jacobianMatrices.iter(), "\n", |w, m| initial_analytic_jacobian(w, m))?;
        let mut out = W::with_capacity(1 << 14);
        let w = &mut out;
        w.nl();
        w.iter(sc.jacobianMatrices.iter(), "", |w, m| {
            w.iter(m.columns.iter(), "", |w, c| {
                let eqs: Vec<_> = c.columnEqns.iter().cloned().collect();
                algloop_includes(w, &sc.fileNamePrefix, &eqs);
            });
        });
        w.soft_nl();
        let members = concat!(
            "\n",
            ", _AColorOfColumn(NULL)\n",
            ", _AMaxColors(0)\n",
            ", _AColumnsOfColor(NULL)\n",
            ", _ADependenciesOfColumn(NULL)\n"
        );
        wr!(w; name, "Jacobian::", name, "Jacobian(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects)\n");
        w.indent(4, |w| {
            wr!(w; ": ", name, "(globalSettings,simObjects)");
            w.lit(members);
            w.put(&init_mats);
            w.soft_nl();
            w.soft_nl();
        });
        w.lit("{\n}\n\n");
        wr!(w; name, "Jacobian::", name, "Jacobian(", name, "Jacobian& instance)\n");
        w.indent(4, |w| {
            wr!(w; ": ", name, "(instance)");
            w.lit(members);
            w.put(&init_mats);
            w.soft_nl();
            w.soft_nl();
        });
        w.lit("{\n}\n\n");
        wr!(w; name, "Jacobian::~", name, concat!(
            "Jacobian()\n",
            "{\n",
            "  if (_AColorOfColumn)\n",
            "    delete [] _AColorOfColumn;\n",
            "  if (_AColumnsOfColor)\n",
            "    delete [] _AColumnsOfColor;\n",
            "  if (_ADependenciesOfColumn)\n",
            "    delete [] _ADependenciesOfColumn;\n",
            "}\n",
            "\n"
        ));
        self.analytic_jacobians(w, &name)?;
        w.soft_nl();
        wr!(w; "\n//testmaessig aus der cruntime\n/* Jacobians */\n\n\nvoid ", name, "Jacobian::initializeColoredJacobianA()\n{\n");
        w.iter(sc.jacobianMatrices.iter(), "\n", |w, m| {
            initial_analytic_jacobian2(w, m)
        });
        w.soft_nl();
        w.lit("}\n");
        w.nl();
        Ok(out.into_string())
    }

    fn analytic_jacobians(&mut self, w: &mut W, name: &str) -> Result<()> {
        let sc = self.sc;
        w.nl();
        w.try_iter_empty(sc.jacobianMatrices.iter(), "\n\n", |w, m| {
            self.jacobian_matrix(w, m, name)
        })?;
        w.soft_nl();
        wr!(w; "\nvoid ", name, "Jacobian::initialize()\n{\n  //create Algloopsolver for analytical Jacobians\n");
        w.indent(2, |w| -> Result<()> {
            w.iter(sc.jacobianMatrices.iter(), "", |w, m| {
                w.iter(m.columns.iter(), "", |w, c| {
                    let eqs: Vec<_> = c.columnEqns.iter().cloned().collect();
                    algloop_systems(w, name, &eqs);
                });
            });
            w.soft_nl();
            w.try_iter(sc.jacobianMatrices.iter(), "", |w, m| {
                w.try_iter(m.columns.iter(), "", |w, c| {
                    let eqs: Vec<_> = c.columnEqns.iter().cloned().collect();
                    self.algloop_solvers(w, &eqs)
                })
            })?;
            w.soft_nl();
            Ok(())
        })?;
        w.lit("}");
        Ok(())
    }

    fn jacobian_matrix(&mut self, w: &mut W, m: &JacobianMatrix, name: &str) -> Result<()> {
        let mname = &m.matrixName;
        let ret = match matrix_format()?.as_str() {
            "dense" => "matrix_t",
            "sparse" => "sparsematrix_t",
            _ => "A matrix type is not supported",
        };
        if m.columns.is_empty() || m.coloredCols.is_empty() {
            wr!(w; "void ", name, "Jacobian::calc", mname, "JacobianColumn()\n{\n  throw ModelicaSimulationError(MATH_FUNCTION, \"Symbolic jacobians not is activated\");\n");
            if m.columns.is_empty() {
                w.lit("\n");
            }
            wr!(w; "}\n\n", ret, "&  ", name, "Jacobian::get", mname,
                "Jacobian()\n{\n  throw ModelicaSimulationError(MATH_FUNCTION, \"Symbolic jacobians not is activated\");\n}");
            return Ok(());
        }
        let rows = column_rows(&m.columns);
        let no_eqs = m.columns.len() == 1 && m.columns.iter().next().unwrap().columnEqns.is_empty();
        w.try_iter(m.columns.iter(), "\n", |w, c| {
            self.function_jac(w, &c.columnEqns, mname, m.partitionIndex, name)
        })?;
        w.soft_nl();
        w.nl();
        wr!(w; ret, "&  ", name, "Jacobian::get", mname, "Jacobian()\n{\n");
        w.indent(2, |w| {
            wr!(w; "/*Index ", m.jacobianIndex, "*/\n");
            if !no_eqs {
                w.iter(m.sparsity.iter().enumerate(), "\n", |w, (k, (index, indexes))| {
                    if k == 1 {
                        w.lit("SystemLockFreeVariables slfv(this);");
                    }
                    w.soft_nl();
                    wr!(w; "_", mname, "jac_x(", k, ") = 1;\ncalc", mname, "JacobianColumn();\n_", mname, "jac_x.clear();\n");
                    w.iter(indexes.iter(), "\n", |w, i| {
                        if rows == "1" {
                            wr!(w; "_", mname, "jacobian(0,", *index, ") = _", mname, "jac_y(0);");
                        } else {
                            wr!(w; "_", mname, "jacobian(", *i, ",", *index, ") = _", mname, "jac_y(", *i, ");");
                        }
                    });
                });
            }
            w.soft_nl();
            wr!(w; "return _", mname, "jacobian;\n");
        });
        w.lit("}");
        Ok(())
    }

    fn function_jac(
        &mut self,
        w: &mut W,
        eqs: &List<Ref<SimEqSystem>>,
        mname: &str,
        part: i32,
        name: &str,
    ) -> Result<()> {
        let ctx = SimCodeFunction::contextJacobian();
        let mut decls = W::buffer();
        let mut body = W::buffer();
        body.try_iter(eqs.iter(), "\n", |w, eq| self.equation(w, eq, &ctx, &mut decls))?;
        wr!(w; "void ", name, "Jacobian::calc", mname, "JacobianColumn()\n{\n");
        w.indent(2, |w| {
            if part > 0 {
                wr!(w; "const int clockIndex = ", part, ";");
            }
            w.soft_nl();
            w.put(&decls);
            w.soft_nl();
            w.put(&body);
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }

    pub(crate) fn state_selection_cpp_file(&self) -> Result<String> {
        let name = self.class_name().to_string();
        let mut out = W::with_capacity(1 << 12);
        let w = &mut out;
        w.nl();
        wr!(w; name, "StateSelection::", name, "StateSelection(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects)\n");
        w.indent(4, |w| wr!(w; ": ", name, "Mixed(globalSettings, simObjects)\n"));
        wr!(w; "{\n}\n\n", name, "StateSelection::~", name, "StateSelection()\n{\n}\n\n");
        self.dim_state_sets(w, &name);
        w.soft_nl();
        self.state_sets(w, &name)?;
        Ok(out.into_string())
    }

    fn dim_state_sets(&self, w: &mut W, name: &str) {
        let sets = &self.sc.stateSets;
        if sets.is_empty() {
            for (f, sep) in [
                ("getDimStateSets() const", "\n\nint "),
                ("getDimStates(unsigned int index) const", "\n\nint "),
                ("getDimCanditates(unsigned int index) const", "\n\nint "),
                ("getDimDummyStates(unsigned int index) const", ""),
            ] {
                if f.starts_with("getDimStateSets") {
                    w.lit("int ");
                }
                wr!(w; name, "StateSelection::", f, "\n{\n  return 0;\n}");
                w.lit(sep);
            }
            return;
        }
        wr!(w; "int ", name, "StateSelection::getDimStateSets() const\n{\n");
        w.indent(2, |w| wr!(w; "return ", sets.len(), ";\n"));
        wr!(w; "}\n\nint ", name, "StateSelection::getDimStates(unsigned int index) const\n{\n   switch (index)\n   {\n");
        w.indent(5, |w| {
            w.iter(
                sets.iter().map(|s| (s.nStates, s.nCandidates)).enumerate(),
                "\n",
                |w, (i, (n, _))| {
                    w.indent(1, |w| {
                        wr!(w; "case ", i, ":\n");
                        w.indent(3, |w| wr!(w; "return ", n, ";\n\n"));
                    });
                },
            );
            w.soft_nl();
        });
        wr!(w; "   default:\n   throw ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n  }\n\n}\n\nint ", name,
            "StateSelection::getDimCanditates(unsigned int index) const\n{\n   switch (index)\n   {\n");
        w.indent(5, |w| {
            w.iter(
                sets.iter().map(|s| (s.nStates, s.nCandidates)).enumerate(),
                "\n",
                |w, (i, (_, c))| {
                    w.indent(1, |w| {
                        wr!(w; "case ", i, ":\n");
                        w.indent(3, |w| wr!(w; "return  ", c, ";"));
                    });
                },
            );
            w.soft_nl();
        });
        wr!(w; "   default:\n  throw ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n  }\n\n}\n\nint ", name,
            "StateSelection::getDimDummyStates(unsigned int index) const\n{\n  switch (index)\n  {\n");
        w.indent(4, |w| {
            w.iter(
                sets.iter().map(|s| (s.nStates, s.nCandidates)).enumerate(),
                "\n",
                |w, (i, (n, c))| {
                    w.indent(2, |w| {
                        wr!(w; "case ", i, ":\n");
                        w.indent(2, |w| wr!(w; "return ", c, "-", n, ";\n\n"));
                    });
                },
            );
            w.soft_nl();
        });
        w.lit("  default:\n  throw ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n  }\n\n}");
    }

    fn assign_array(
        &self,
        w: &mut W,
        cr: &Ref<openmodelica_frontend_types::DAE::ComponentRef>,
        source: &str,
        target: &str,
    ) -> Result<()> {
        U::cref2simvar(cr.clone(), self.sc)?;
        wr!(w; target, ".assign(", source, ");");
        Ok(())
    }

    /// The cases of getAMatrix (`get`) or setAMatrix for the state sets
    /// with one state (`one`) or more.
    fn a_matrix_cases(&self, get: bool, one: bool) -> Result<W> {
        let mut w = W::buffer();
        let mut i = 0;
        w.try_iter(self.sc.stateSets.iter(), "\n", |w, s| {
            let crA = &s.crA;
            if (s.nStates == 1) != one {
                return Ok(());
            }
            let k = i;
            i += 1;
            let array = self.arraycref(crA);
            wr!(w; "case ", k, ":\n");
            w.indent(15, |w| -> Result<()> {
                if get {
                    self.assign_array(w, crA, &array, "A")?;
                    w.soft_nl();
                    w.lit("return true;\n");
                } else {
                    self.assign_array(w, crA, "A", &array)?;
                    w.soft_nl();
                    w.lit("break;\n");
                }
                Ok(())
            })?;
            w.lit("            ");
            Ok(())
        })?;
        Ok(w)
    }

    fn state_sets(&self, w: &mut W, name: &str) -> Result<()> {
        let sets = &self.sc.stateSets;
        let get1 = self.a_matrix_cases(true, true)?;
        let get2 = self.a_matrix_cases(true, false)?;
        let set1 = self.a_matrix_cases(false, true)?;
        let set2 = self.a_matrix_cases(false, false)?;
        if sets.is_empty() {
            wr!(w; "void ", name, "StateSelection::getStates(unsigned int index, double* z)\n{\n}\n\nvoid ", name,
                "StateSelection::setStates(unsigned int index, const double* z)\n{\n}\n\nvoid ", name,
                "StateSelection::getStateCanditates(unsigned int index, double* z)\n{\n\n}\n\nbool ", name,
                "StateSelection::getAMatrix(unsigned int index, DynArrayDim2<int> & A)\n{\n  return false;\n}\n\nbool ", name,
                "StateSelection::getAMatrix(unsigned int index, DynArrayDim1<int> & A)\n{\n  return false;\n}\n\nvoid ", name,
                "StateSelection::setAMatrix(unsigned int index, DynArrayDim2<int>& A)\n{\n}\n\nvoid ", name,
                "StateSelection::setAMatrix(unsigned int index, DynArrayDim1<int>& A)\n{\n}\n\nvoid ", name,
                "StateSelection::initialize()\n{\n}");
            return Ok(());
        }
        let ctx = Context::OTHER_CONTEXT;
        let crefs =
            |w: &mut W, crs: &List<Ref<openmodelica_frontend_types::DAE::ComponentRef>>, get: bool| -> Result<()> {
                w.try_iter(crs.iter().enumerate(), "\n", |w, (k, cr)| {
                    let mut c = String::new();
                    self.push_cref1(&mut c, cr, &ctx)?;
                    if get {
                        wr!(w; "z[", k, "]=", c, ";");
                    } else {
                        wr!(w; c, " = z[", k, "];");
                    }
                    Ok(())
                })
            };
        wr!(w; "void ", name, "StateSelection::getStates(unsigned int index,double* z)\n{\n  switch (index)\n  {\n");
        w.indent(4, |w| -> Result<()> {
            w.try_iter(
                sets.iter().map(|s| (&s.states, &s.statescandidates)).enumerate(),
                "\n",
                |w, (i, (st, _))| {
                    w.indent(2, |w| -> Result<()> {
                        wr!(w; "case ", i, ":\n");
                        w.indent(2, |w| -> Result<()> {
                            crefs(w, st, true)?;
                            w.soft_nl();
                            w.lit("break;");
                            Ok(())
                        })
                    })
                },
            )?;
            w.soft_nl();
            w.lit(" default:\n throw ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n");
            Ok(())
        })?;
        wr!(w; "  }\n}\n\nvoid ", name, "StateSelection::setStates(unsigned int index,const double* z)\n{\n  switch (index)\n  {\n");
        w.indent(4, |w| -> Result<()> {
            w.try_iter(
                sets.iter().map(|s| (&s.states, &s.statescandidates)).enumerate(),
                "\n",
                |w, (i, (st, _))| {
                    w.indent(2, |w| -> Result<()> {
                        wr!(w; "case ", i, ":\n");
                        w.indent(2, |w| -> Result<()> {
                            crefs(w, st, false)?;
                            w.soft_nl();
                            w.lit("break;");
                            Ok(())
                        })
                    })
                },
            )?;
            w.soft_nl();
            w.lit("default:\nthrow ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n}\n\n");
            Ok(())
        })?;
        w.lit("   }\n");
        w.indent(3, |w| -> Result<()> {
            wr!(w; "void  ", name, "StateSelection::getStateCanditates(unsigned int index,double* z)\n{\n\n switch (index)\n {\n");
            w.indent(3, |w| -> Result<()> {
                w.try_iter(sets.iter().map(|s| (&s.states, &s.statescandidates)).enumerate(), "\n", |w, (i, (_, cands))| {
                    w.indent(2, |w| -> Result<()> {
                        wr!(w; "case ", i, ":\n");
                        w.indent(1, |w| -> Result<()> {
                            crefs(w, cands, true)?;
                            w.soft_nl();
                            w.lit("break;");
                            Ok(())
                        })
                    })
                })?;
                w.soft_nl();
                Ok(())
            })?;
            wr!(w; " default:\n throw ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n }\n\n}\n\n\nbool  ", name,
                "StateSelection::getAMatrix(unsigned int index,DynArrayDim2<int> & A)\n {\n");
            w.indent(1, |w| {
                w.soft_nl();
                if get2.is_empty() {
                    w.lit("return false;");
                } else {
                    w.lit(" switch (index)\n  {\n");
                    w.indent(4, |w| {
                        w.put(&get2);
                        w.soft_nl();
                    });
                    w.lit("   default:\n  throw ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n  }");
                }
                w.soft_nl();
            });
            wr!(w; "}\nbool  ", name, "StateSelection::getAMatrix(unsigned int index,DynArrayDim1<int> & A)\n {\n");
            w.indent(1, |w| w.soft_nl());
            if get1.is_empty() {
                w.lit("return false;");
            } else {
                w.lit("switch (index)\n{\n");
                w.indent(3, |w| {
                    w.put(&get1);
                    w.soft_nl();
                    w.lit(" default:\n");
                });
                w.lit("  throw ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n  }");
            }
            w.soft_nl();
            wr!(w; "}\n\nvoid  ", name, "StateSelection::setAMatrix(unsigned int index,DynArrayDim2<int> & A)\n {\n");
            w.indent(1, |w| {
                w.soft_nl();
                if !set2.is_empty() {
                    w.lit(" switch (index)\n  {\n");
                    w.indent(4, |w| {
                        w.put(&set2);
                        w.soft_nl();
                    });
                    w.lit("   default:\n  throw ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n}");
                }
                w.soft_nl();
            });
            wr!(w; "}\nvoid  ", name, "StateSelection::setAMatrix(unsigned int index,DynArrayDim1<int> & A)\n {\n");
            w.indent(1, |w| w.soft_nl());
            if !set1.is_empty() {
                w.lit("switch (index)\n{\n");
                w.indent(2, |w| {
                    w.put(&set1);
                    w.soft_nl();
                    w.lit("default:\nthrow ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n");
                });
                w.lit("}");
            }
            w.soft_nl();
            Ok(())
        })?;
        w.lit("}");
        Ok(())
    }
}

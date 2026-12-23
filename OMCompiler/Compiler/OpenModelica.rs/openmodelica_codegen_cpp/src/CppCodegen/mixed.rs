//! OMCpp<prefix>Mixed.{cpp,h} and the DAE-mode residuals.

use super::common::*;
use super::files::{measure_time_end, measure_time_start};
use metamodelica::{List, Ref, Result};
use openmodelica_simcode_types::SimCode::{JacobianMatrix, SimEqSystem};
use openmodelica_simcode_types::SimCodeFunction::Context;
use openmodelica_text_writer::{TextWriter, wr};
use openmodelica_util::Flags;

type W = TextWriter;

const NOT_SUPPORTED: &str = "A matrix type is not supported";

impl Gen<'_> {
    pub(crate) fn update_residuals(&mut self) -> Result<W> {
        let measure = Flags::getConfigString(Flags::PROFILING_LEVEL.clone())? != "none";
        let mut w = W::buffer();
        self.dae_methods(&mut w, measure)?;
        w.soft_nl();
        w.nl();
        w.put(&self.funcs);
        Ok(w)
    }

    fn dae_methods(&mut self, w: &mut W, measure: bool) -> Result<()> {
        let sc = self.sc;
        let name = self.class_name().to_string();
        let Some(dae) = &sc.daeModeData else {
            wr!(w; "/* DAE residuals is empty */\nvoid ", name, "Mixed::getResidual(double* f)\n{\n}\nvoid ", name,
                "Mixed::setAlgebraicDAEVars(const double* y)\n{\n}\n/* get algebraic variables */\nvoid ", name,
                "Mixed::getAlgebraicDAEVars( double* y)\n{\n}\nvoid ", name, "Mixed::evaluateDAE(const UPDATETYPE command )\n{\n}");
            return Ok(());
        };
        let ctx = Context::OTHER_CONTEXT;
        wr!(w; "\n\nvoid ", name, "Mixed::setAlgebraicDAEVars(const double* y)\n{\n\n");
        w.indent(2, |w| {
            w.iter(
                dae.algebraicVars.iter().enumerate(),
                "\n",
                |w, (i, v)| wr!(w; self.cref(&v.name), " = y[", i, "];"),
            );
            w.soft_nl();
            w.nl();
        });
        wr!(w; "}\n/* get algebraic variables */\nvoid ", name, "Mixed::getAlgebraicDAEVars( double* y)\n{\n\n");
        w.indent(2, |w| {
            w.iter(
                dae.algebraicVars.iter().enumerate(),
                "\n",
                |w, (i, v)| wr!(w; "y[", i, "] = ", self.cref(&v.name), ";"),
            );
            w.soft_nl();
            w.nl();
        });
        w.lit("}");
        w.soft_nl();
        let class = format!("{name}Mixed");
        let eqs: Vec<Ref<SimEqSystem>> = dae.daeEquations.iter().flat_map(|l| l.iter().cloned()).collect();
        let mut calls = W::buffer();
        calls.iter(eqs.chunks(100).enumerate(), "\n", |w, (i, part)| {
            let mut c = W::buffer();
            c.iter(part.iter(), "\n", |w, eq| {
                if let Ok(idx) = equation_index(eq) {
                    wr!(w; "evaluateDAE_", idx, "();");
                }
            });
            self.funcs.nl();
            wr!(&mut self.funcs; "void ", class, "::evaluateDAE_", i, "(const UPDATETYPE command)\n{\n");
            self.funcs.indent(2, |f| {
                f.put(&c);
                f.soft_nl();
            });
            self.funcs.lit("}");
            wr!(&mut self.decl; "void evaluateDAE_", i, "(const UPDATETYPE command);");
            self.decl.nl();
            wr!(w; "evaluateDAE_", i, "(command);");
        });
        wr!(w; "void ", class, "::evaluateDAE(const UPDATETYPE command )\n{\n");
        w.indent(2, |w| -> Result<()> {
            if measure {
                measure_time_start(
                    w,
                    "measuredFunctionStartValues",
                    "evaluateDAE",
                    "MEASURETIME_MODELFUNCTIONS",
                )?;
            }
            w.soft_nl();
            w.soft_nl();
            w.lit("// Evaluate Equations\n");
            w.put(&calls);
            w.soft_nl();
            if measure {
                measure_time_end(
                    w,
                    "measuredFunctionStartValues",
                    "measuredFunctionEndValues",
                    "(*measureTimeFunctionsArray)[0]",
                    "evaluateDAE",
                    "MEASURETIME_MODELFUNCTIONS",
                )?;
            }
            w.soft_nl();
            Ok(())
        })?;
        w.lit("}");
        w.soft_nl();
        for group in dae.daeEquations.iter() {
            w.try_iter(group.iter(), "\n", |w, eq| {
                self.equation_function(w, eq, &ctx, "evaluateDAE", "Mixed", measure, false, false, "")
            })?;
        }
        w.soft_nl();
        wr!(w; "void ", name, "Mixed::getResidual(double* f)\n{\n   SystemDefaultImplementation::getResidual(f);\n}");
        Ok(())
    }

    pub(crate) fn mixed_cpp_file(&self, residuals: &W) -> Result<String> {
        let sc = self.sc;
        let name = self.class_name();
        let format = Flags::getConfigString(Flags::MATRIX_FORMAT.clone())?;
        let dense = format == "dense";
        let sparse = format == "sparse";
        let mut methods = W::buffer();
        methods.try_iter_empty(sc.jacobianMatrices.iter(), "\n\n", |w, m| {
            jacobian_for_index(w, m);
            Ok(())
        })?;
        let switch = |w: &mut W| {
            w.lit("switch (index)\n{\n");
            w.indent(4, |w| {
                w.put(&methods);
                w.soft_nl();
                w.lit(
                    "default:\nthrow ModelicaSimulationError(MATH_FUNCTION,\"Not supported jacobian matrix index\");\n",
                );
            });
            w.lit("}");
        };
        let state_set_jac = |w: &mut W, want_dense: bool| {
            w.iter(sc.stateSets.iter().enumerate(), "\n", |w, (i, s)| {
                let n = &s.jacobianMatrix.matrixName;
                if !dense && !sparse {
                    w.lit(NOT_SUPPORTED);
                } else if dense == want_dense {
                    wr!(w; "case ", i, ":\n");
                    w.indent(2, |w| wr!(w; "return get", n, "Jacobian();\nbreak;"));
                } else if want_dense {
                    wr!(w; "case ", i, ":\n  throw ModelicaSimulationError(MATH_FUNCTION, \"Dense matrix is not activated\");'\n  break;");
                } else {
                    wr!(w; "case ", i, ":\n  throw ModelicaSimulationError(MATH_FUNCTION, \"Sparse matrix is not activated\");\n  break;");
                }
            });
        };
        let mut out = W::with_capacity(1 << 13);
        let w = &mut out;
        wr!(w; name, "Mixed::", name, "Mixed(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects)\n");
        w.indent(4, |w| wr!(w; ": ", name, "Jacobian(globalSettings, simObjects)\n"));
        wr!(w; "{\n}\n\n", name, "Mixed::", name, "Mixed(", name, "Mixed& instance)\n: ", name, "Jacobian(instance)\n{\n}\n\n", name,
            "Mixed::~", name, "Mixed()\n{\n}\n\nbool ", name, "Mixed::isJacobianSparse(){\n");
        w.indent(1, |w| {
            w.lit(if dense {
                "return false;"
            } else if sparse {
                "return true;"
            } else {
                NOT_SUPPORTED
            });
            w.soft_nl();
        });
        wr!(w; "}\n\nbool ", name, "Mixed::isAnalyticJacobianGenerated(){\n");
        let symbolic = Flags::getConfigString(Flags::GENERATE_DYNAMIC_JACOBIAN.clone())? == "symbolic";
        w.indent(2, |w| {
            w.lit(if symbolic { "return true;" } else { "return false;" });
            w.soft_nl();
        });
        wr!(w; "}\n\nconst matrix_t& ", name, "Mixed::getJacobian( )\n{\n");
        w.indent(2, |w| {
            w.lit(if dense {
                "    return getAJacobian();"
            } else if sparse {
                "throw ModelicaSimulationError(MATH_FUNCTION,\"Dense matrix is not activated\");"
            } else {
                NOT_SUPPORTED
            });
            w.soft_nl();
        });
        wr!(w; "}\n\nconst matrix_t& ", name, "Mixed::getJacobian(unsigned int index)\n{\n");
        w.indent(2, |w| {
            if dense {
                switch(w);
            } else if sparse {
                w.lit("throw ModelicaSimulationError(MATH_FUNCTION,\"Dense matrix is not activated\");");
            } else {
                w.lit(NOT_SUPPORTED);
            }
            w.soft_nl();
        });
        wr!(w; "}\nsparsematrix_t& ", name, "Mixed::getSparseJacobian( )\n{\n");
        w.indent(2, |w| {
            w.lit(if dense {
                "throw ModelicaSimulationError(MATH_FUNCTION,\"Sparse matrix is not activated\");"
            } else if sparse {
                "    return getAJacobian();"
            } else {
                NOT_SUPPORTED
            });
            w.soft_nl();
        });
        wr!(w; "}\n\nsparsematrix_t& ", name, "Mixed::getSparseJacobian(unsigned int index)\n{\n");
        w.indent(2, |w| {
            if dense {
                w.lit("throw ModelicaSimulationError(MATH_FUNCTION,\"Sparse matrix is not activated\");");
            } else if sparse {
                switch(w);
            } else {
                w.lit(NOT_SUPPORTED);
            }
            w.soft_nl();
        });
        wr!(w; "}\n\nconst matrix_t& ", name, "Mixed::getStateSetJacobian(unsigned int index)\n{\n  switch (index)\n  {\n");
        w.indent(4, |w| {
            state_set_jac(w, true);
            w.soft_nl();
            w.lit("default:\n   throw ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n");
        });
        wr!(w; "  }\n}\nsparsematrix_t& ", name, "Mixed::getStateSetSparseJacobian(unsigned int index)\n{\n  switch (index)\n  {\n");
        w.indent(4, |w| {
            state_set_jac(w, false);
            w.soft_nl();
            w.lit("default:\n   throw ModelicaSimulationError(MATH_FUNCTION,\"Not supported statset index\");\n");
        });
        w.lit("  }\n}\n");
        wr!(w; "bool ", name, concat!(
            "Mixed::handleSystemEvents(bool* events)\n",
            "{\n",
            "  _callType = IContinuous::DISCRETE;\n",
            "\n",
            "  bool restart = true;\n",
            "  bool state_vars_reinitialized = false;\n",
            "  bool clock_event_detected = false;\n",
            "\n",
            "  int iter = 0;\n",
            "  while(restart && !(iter++ > 100))\n",
            "  {\n",
            "      bool st_vars_reinit = false;\n",
            "      //iterate and handle all events inside the eventqueue\n",
            "      restart = _event_handling->startEventIteration(st_vars_reinit);\n",
            "      state_vars_reinitialized = state_vars_reinitialized || st_vars_reinit;\n",
            "\n",
            "      saveAll();\n",
            "  }\n",
            "\n",
            "  if (iter > 100 && restart) {\n",
            "    string error = string(\"Number of event iteration steps exceeded at time: \") + to_string(_simTime);\n",
            "    throw ModelicaSimulationError(EVENT_HANDLING, error);\n",
            "  }\n",
            "  _callType = IContinuous::CONTINUOUS;\n",
            "\n",
            "  return state_vars_reinitialized;\n",
            "}"
        ));
        w.soft_nl();
        wr!(w; "\nvoid ", name, "Mixed::saveAll()\n{\n");
        w.indent(2, |w| wr!(w; "return ", name, "::saveAll();\n"));
        wr!(w; "}\n\n/*needed for colored jacobians*/\n\nvoid ", name, concat!(
            "Mixed::getAColorOfColumn(int* aSparsePatternColorCols, int size)\n",
            "{\n",
            "  memcpy(aSparsePatternColorCols, _AColorOfColumn, size * sizeof(int));\n",
            "}\n",
            "\n",
            "int "
        ), name, "Mixed::getAMaxColors()\n{\n  return _AMaxColors;\n}\n\nconst std::vector<int>& ", name,
            "Mixed::getAColumnsOfColor(int color)\n{\n  return _AColumnsOfColor[color - 1];\n}\n\nconst std::vector<int>& ", name,
            "Mixed::getADependenciesOfColumn(int idx)\n{\n  return _ADependenciesOfColumn[idx];\n}\n\nstring ", name, "Mixed::getModelName()\n{\n");
        w.indent(2, |w| wr!(w; "return \"", sc.fileNamePrefix, "\";\n"));
        w.lit("}\n\n");
        w.put(residuals);
        Ok(out.into_string())
    }

    pub(crate) fn mixed_header_file(&self) -> Result<String> {
        let name = self.class_name();
        let mut out = W::with_capacity(1 << 12);
        let w = &mut out;
        wr!(w; concat!(
            "#pragma once\n",
            "/*****************************************************************************\n",
            "*\n",
            "* Simulation code\n",
            "*\n",
            "*****************************************************************************/\n",
            "class "
        ), name, "Mixed:  public IMixedSystem, public ", name, "Jacobian\n{\npublic:\n");
        w.indent(3, |w| {
            wr!(w; name, "Mixed(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects);\n", name, "Mixed(", name,
                "Mixed &instance);\n");
        });
        w.indent(2, |w| {
            wr!(w; "virtual ~ ", name, concat!(
                "Mixed();\n",
                "\n",
                "/// Provide Jacobian\n",
                "virtual const matrix_t& getJacobian() ;\n",
                "virtual const matrix_t& getJacobian(unsigned int index) ;\n",
                "virtual sparsematrix_t& getSparseJacobian();\n",
                "virtual sparsematrix_t& getSparseJacobian(unsigned int index);\n",
                "\n",
                "virtual  const matrix_t& getStateSetJacobian(unsigned int index);\n",
                "virtual  sparsematrix_t& getStateSetSparseJacobian(unsigned int index);\n",
                "/// Called to handle all events occured at same time\n",
                "virtual bool handleSystemEvents(bool* events);\n",
                "//Saves all variables before an event is handled, is needed for the pre, edge and change operator\n",
                "virtual void saveAll();\n",
                "virtual void getAlgebraicDAEVars(double* y);\n",
                "virtual void setAlgebraicDAEVars(const double* y);\n",
                "virtual void getResidual(double* f);\n",
                "virtual void evaluateDAE(const UPDATETYPE command = UNDEF_UPDATE);\n",
                "\n",
                "/// Colored Jacobian\n",
                "/*deprecated*/ virtual void getAColorOfColumn(int* aSparsePatternColorCols, int size);\n",
                "virtual int  getAMaxColors();\n",
                "virtual const vector<int>& getAColumnsOfColor(int color);\n",
                "virtual const vector<int>& getADependenciesOfColumn(int idx);\n",
                "\n",
                "virtual string getModelName();\n",
                "virtual bool isJacobianSparse();//true if getSparseJacobian is implemented and getJacobian is not, false if getJacobian is implemented and getSparseJacobian is not.\n",
                "virtual bool isAnalyticJacobianGenerated();//true if the flag --generateDynamicJacobian=symbolic, false if not.\n"
            ));
        });
        w.lit(" private:\n  // update residual methods\n");
        w.indent(2, |w| -> Result<()> {
            w.put(&self.decl);
            w.soft_nl();
            if let Some(dae) = &self.sc.daeModeData {
                dae_member_func_decls(w, &dae.daeEquations)?;
            }
            w.soft_nl();
            Ok(())
        })?;
        w.lit("};");
        Ok(out.into_string())
    }
}

fn dae_member_func_decls(w: &mut W, eqs: &List<List<Ref<SimEqSystem>>>) -> Result<()> {
    for group in eqs.iter() {
        w.try_iter(group.iter(), "\n", |w, eq| {
            Gen::equation_member_func_decl(w, eq, "evaluateDAE")
        })?;
    }
    Ok(())
}

fn jacobian_for_index(w: &mut W, m: &JacobianMatrix) {
    if m.columns.is_empty() || m.coloredCols.is_empty() {
        return;
    }
    w.indent(2, |w| {
        wr!(w; "case ", m.jacobianIndex, ":\n{\n");
        w.indent(4, |w| wr!(w; "return get", m.matrixName, "Jacobian();\n"));
        w.lit("}");
    });
}

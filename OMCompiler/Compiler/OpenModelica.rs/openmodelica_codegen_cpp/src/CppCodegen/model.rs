//! The files of the model class hierarchy: `<Model>`, `Jacobian`, `Mixed`,
//! `StateSelection`, `WriteOutput` and `Initialize`.

use super::common::*;
use super::files::{measure_time_end, measure_time_start};
use metamodelica::{List, Ref, Result};
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_simcode_types::SimCode::SimEqSystem;
use openmodelica_simcode_types::SimCodeFunction::Context;
use openmodelica_simcode_types::SimCodeVar::SimVar;
use openmodelica_text_writer::{TextWriter, wr};
use openmodelica_util::Flags;

type W = TextWriter;

pub(crate) fn flag(f: &Flags::DebugFlag) -> Result<bool> {
    Flags::isSet(f.clone())
}

/// The number of parts of `List.partition(l, 100)`.
pub(crate) fn parts_of_100(n: usize) -> usize {
    n.div_ceil(100)
}

impl Gen<'_> {
    pub(crate) fn class_name(&self) -> &str {
        last_ident(&self.sc.modelInfo.name)
    }

    pub(crate) fn equation_member_func_decls(w: &mut W, eqs: &List<Ref<SimEqSystem>>, method: &str) -> Result<()> {
        w.try_iter(eqs.iter(), "\n", |w, eq| Self::equation_member_func_decl(w, eq, method))
    }

    pub(crate) fn equation_member_func_decl(w: &mut W, eq: &SimEqSystem, method: &str) -> Result<()> {
        if let SimEqSystem::SES_MIXED { cont, .. } = eq {
            wr!(w; "void ", method, "_", equation_index(cont)?, "();\nvoid ", method, "_", equation_index(eq)?, "();");
        } else {
            wr!(w; "FORCE_INLINE void ", method, "_", equation_index(eq)?, "();");
        }
        Ok(())
    }

    pub(crate) fn init_header_file(&self, x: &Gen) -> Result<String> {
        let sc = &**self.sc;
        let v = &sc.modelInfo.vars;
        let name = self.class_name();
        let hardcoded = flag(&Flags::HARDCODED_START_VALUES)?;
        let debug = flag(&Flags::GEN_DEBUG_SYMBOLS)?;
        let prefix = if hardcoded { "initialize" } else { "check" };
        let mut initeqs = W::buffer();
        Self::equation_member_func_decls(&mut initeqs, &sc.initialEquations, "initEquation")?;
        let mut initparameqs = W::buffer();
        Self::equation_member_func_decls(&mut initparameqs, &sc.parameterEquations, "initParameterEquation")?;
        let mut w = W::with_capacity(4096);
        let w = &mut w;
        wr!(w; concat!(
            "#pragma once\n",
            "\n",
            "/*****************************************************************************\n",
            "*\n",
            "* Simulation code to initialize the Modelica system\n",
            "*\n",
            "*****************************************************************************/\n",
            "\n",
            "class "
        ), name, "Initialize : public ISystemInitialization, public ", name, "WriteOutput\n{\n public:\n");
        w.indent(2, |w| -> Result<()> {
            wr!(w; name, "Initialize(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects);\n",
                name, "Initialize(", name, "Initialize& instance);\nvirtual ~", name,
                "Initialize();\nvirtual bool initial();\nvirtual void setInitial(bool);\nvirtual void initialize();\n");
            if U::hasResizableVars(&sc.modelInfo) {
                w.lit("void initializeLayout();");
            }
            w.soft_nl();
            w.lit(concat!(
                "virtual void initializeMemory();\n",
                "virtual void initializeFreeVariables();\n",
                "virtual void initializeBoundVariables();\n",
                "virtual void initParameterEquations();\n",
                "virtual void initEquations();\n",
                "virtual IMixedSystem* clone();\n"
            ));
            if !hardcoded && debug {
                w.lit("virtual void checkVariables();\nvirtual void checkParameters();");
            }
            w.soft_nl();
            Ok(())
        })?;
        w.lit("private:\n");
        w.indent(2, |w| {
            w.put(&initeqs);
            w.soft_nl();
            w.put(&initparameqs);
            w.soft_nl();
            w.lit("\nvoid destructExternalObjects();\nbool _constructedExternalObjects;");
            w.soft_nl();
            w.put(&x.decl);
            w.soft_nl();
            w.lit("\nvoid InitializeDummyTypeElems();\n\n");
            if hardcoded || debug {
                let decls = |w: &mut W, l: &List<Ref<SimVar>>, what: &str| {
                    w.iter(0..parts_of_100(l.len() as usize), "\n", |w, i| {
                        wr!(w; "void ", prefix, what, "_", i, "();");
                    });
                    w.soft_nl();
                };
                let fns = |w: &mut W, whats: &[&str]| {
                    for what in whats {
                        wr!(w; "void ", prefix, *what, "();\n");
                    }
                };
                decls(w, &v.algVars, "AlgVars");
                w.lit("\n");
                fns(w, &["AlgVars", "DiscreteAlgVars"]);
                w.lit("\n");
                decls(w, &v.intAlgVars, "IntAlgVars");
                w.lit("\n");
                fns(w, &["IntAlgVars", "BoolAlgVars"]);
                w.lit("\n");
                decls(w, &v.stringAlgVars, "StringAlgVars");
                w.lit("\n");
                fns(w, &["StringAlgVars"]);
                w.lit("\n");
                decls(w, &v.aliasVars, "AliasVars");
                decls(w, &v.stringAliasVars, "StringAliasVars");
                fns(w, &["StringAliasVars", "AliasVars", "IntAliasVars", "BoolAliasVars"]);
                w.lit("\n");
                decls(w, &v.paramVars, "ParameterVars");
                decls(w, &v.intParamVars, "IntParameterVars");
                decls(w, &v.boolParamVars, "BoolParameterVars");
                decls(w, &v.stringParamVars, "StringParameterVars");
                fns(
                    w,
                    &[
                        "ParameterVars",
                        "IntParameterVars",
                        "BoolParameterVars",
                        "StringParameterVars",
                        "StateVars",
                    ],
                );
                wr!(w; "void ", prefix, "DerVars();");
            }
            w.soft_nl();
        });
        w.lit("};");
        Ok(std::mem::take(&mut w.out))
    }

    pub(crate) fn state_selection_header_file(&self) -> String {
        let name = self.class_name();
        let mut w = W::with_capacity(2048);
        wr!(&mut w; concat!(
            "#pragma once\n",
            "\n",
            "/*****************************************************************************\n",
            "*\n",
            "* Simulation code to initialize the Modelica system\n",
            "*\n",
            "*****************************************************************************/\n",
            "class "
        ), name, "StateSelection: public IStateSelection, public ", name, "Mixed\n{\npublic:\n");
        w.indent(2, |w| {
            wr!(w; name, "StateSelection(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects);\nvirtual ~",
                name, concat!(
                    "StateSelection();\n",
                    "int getDimStateSets() const;\n",
                    "int getDimStates(unsigned int index) const;\n",
                    "int getDimCanditates(unsigned int index) const;\n",
                    "int getDimDummyStates(unsigned int index) const;\n",
                    "void getStates(unsigned int index,double* z);\n",
                    "void setStates(unsigned int index,const double* z);\n",
                    "void getStateCanditates(unsigned int index,double* z);\n",
                    "bool getAMatrix(unsigned int index, DynArrayDim2<int>& A);\n",
                    "void setAMatrix(unsigned int index, DynArrayDim2<int>& A);\n",
                    "bool getAMatrix(unsigned int index, DynArrayDim1<int>& A);\n",
                    "void setAMatrix(unsigned int index, DynArrayDim1<int>& A);\n",
                    "\n"
                ));
        });
        w.lit("protected:\n  void initialize();\n};");
        w.out
    }

    pub(crate) fn write_output_header_file(&self) -> String {
        if self.sc.simulationSettingsOpt.is_none() {
            return String::new();
        }
        let name = self.class_name();
        let mut w = W::with_capacity(2048);
        wr!(&mut w; concat!(
            "#pragma once\n",
            "\n",
            "\n",
            "/*****************************************************************************\n",
            "*\n",
            "* Simulation code to write simulation file\n",
            "*\n",
            "*****************************************************************************/\n",
            "\n",
            "class "
        ), name, "WriteOutput : public IWriteOutput,public ", name, "StateSelection\n{\npublic:\n");
        w.indent(2, |w| {
            wr!(w; name, "WriteOutput(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects);\n",
            name, "WriteOutput(", name, "WriteOutput& instance);\nvirtual ~", name, concat!(
                "WriteOutput();\n",
                "\n",
                "\n",
                "/// Output routine (to be called by the solver after every successful integration step)\n",
                "virtual void writeOutput(const IWriteOutput::OUTPUT command = IWriteOutput::UNDEF_OUTPUT);\n",
                "virtual IHistory* getHistory();\n",
                "\n"
            ));
        });
        w.lit("protected:\n  void initialize();\n private:\n  shared_ptr<IHistory> _writeOutput;\n};");
        w.out
    }

    pub(crate) fn factory_file(&self) -> String {
        let name = self.class_name();
        let mut w = W::with_capacity(4096);
        wr!(&mut w; concat!(
            "#if defined(__TRICORE__)\n",
            "#include <Core/System/FactoryExport.h>\n",
            "#include <Core/DataExchange/SimData.h>\n",
            "#include <Core/System/SimVars.h>\n",
            "extern \"C\" IMixedSystem* createModelicaSystem(IGlobalSettings* globalSettings,shared_ptr<ISimObjects> simObjects)\n",
            "{\n",
            "    return new "
        ), name, concat!(
            "Initialize(globalSettings, simObjects);\n",
            "}\n",
            "\n",
            "extern \"C\" ISimVars* createSimVars(size_t dim_real, size_t dim_int, size_t dim_bool, size_t dim_string, size_t dim_pre_vars, size_t dim_z, size_t z_i)\n",
            "{\n",
            "    return new SimVars(dim_real, dim_int, dim_bool, dim_string, dim_pre_vars, dim_z, z_i);\n",
            "}\n",
            "\n",
            "extern \"C\" ISimData* createSimData()\n",
            "{\n",
            "    return new SimData();\n",
            "}\n",
            "\n",
            "shared_ptr<ISimData> createSimDataFunction()\n",
            "{\n",
            "  shared_ptr<ISimData> data( new SimData() );\n",
            "  return data;\n",
            "}\n",
            "\n",
            "shared_ptr<ISimVars> createSimVarsFunction(size_t dim_real, size_t dim_int, size_t dim_bool, size_t dim_string, size_t dim_pre_vars, size_t dim_z, size_t z_i)\n",
            "{\n",
            "  shared_ptr<ISimVars> var( new SimVars(dim_real, dim_int, dim_bool, dim_string, dim_pre_vars, dim_z, z_i) );\n",
            "  return var;\n",
            "}\n",
            "\n",
            "#elif defined (RUNTIME_STATIC_LINKING)\n",
            "#include <Core/System/FactoryExport.h>\n",
            "#include <Core/DataExchange/SimData.h>\n",
            "#include <Core/System/SimVars.h>\n",
            "  shared_ptr<ISimData> createSimDataFunction()\n",
            "  {\n",
            "      shared_ptr<ISimData> data( new SimData() );\n",
            "      return data;\n",
            "  }\n",
            "\n",
            "  shared_ptr<ISimVars> createSimVarsFunction(size_t dim_real, size_t dim_int, size_t dim_bool, size_t dim_string, size_t dim_pre_vars, size_t dim_z, size_t z_i)\n",
            "  {\n",
            "      shared_ptr<ISimVars> var( new SimVars(dim_real, dim_int, dim_bool, dim_string, dim_pre_vars, dim_z, z_i) );\n",
            "      return var;\n",
            "  }\n",
            "\n",
            "  shared_ptr<IMixedSystem> createSystemFunction(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects)\n",
            "  {\n"
        ));
        w.indent(6, |w| {
            wr!(w; "shared_ptr<IMixedSystem> system( new ", name, "Initialize(globalSettings, simObjects) );\nreturn system;\n");
        });
        wr!(&mut w; concat!(
            "  }\n",
            "\n",
            "#else\n",
            "\n",
            "BOOST_EXTENSION_TYPE_MAP_FUNCTION\n",
            "{\n",
            "  typedef boost::extensions::factory<IMixedSystem,IGlobalSettings*, shared_ptr<ISimObjects> > system_factory;\n",
            "  types.get<std::map<std::string, system_factory> >()[\""
        ), name, "\"]\n");
        w.indent(4, |w| {
            wr!(w; ".system_factory::set<", name, "Initialize>();\n");
        });
        w.lit("}\n#endif");
        w.out
    }

    pub(crate) fn jacobian_header_file(&self) -> Result<String> {
        let sc = &**self.sc;
        let name = self.class_name();
        let return_type = match Flags::getConfigString(Flags::MATRIX_FORMAT.clone())?.as_str() {
            "dense" => "matrix_t",
            "sparse" => "sparsematrix_t",
            _ => "A matrix type is not supported",
        };
        let mut w = W::with_capacity(4096);
        let w = &mut w;
        wr!(w; concat!(
            "#pragma once\n",
            "\n",
            "/*****************************************************************************\n",
            "*\n",
            "* Simulation code to initialize the Modelica system\n",
            "*\n",
            "*****************************************************************************/\n",
            "\n",
            "class "
        ), name, "Jacobian : public ", name, "\n{\n");
        w.try_iter(sc.jacobianMatrices.iter(), "", |w, m| {
            w.try_iter(m.columns.iter(), "\n", |w, c| {
                self.friend_algloops(w, c.columnEqns.iter())
            })
        })?;
        w.soft_nl();
        w.lit("public:\n");
        w.indent(2, |w| {
            wr!(w; name, "Jacobian(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects);\n",
                name, "Jacobian(", name, "Jacobian& instance);\nvirtual ~", name, "Jacobian();\n\n");
        });
        w.lit("protected:\n");
        w.indent(2, |w| {
            w.lit("void initialize();\n");
            w.iter(sc.jacobianMatrices.iter(), "\n", |w, m| {
                wr!(w; "\nvoid calc", m.matrixName, "JacobianColumn();\n", return_type, "& get", m.matrixName, "Jacobian();");
            });
            w.soft_nl();
            w.iter(sc.jacobianMatrices.iter(), "\n", |w, m| {
                let n = &m.matrixName;
                w.nl();
                wr!(w; return_type, " _", n, "jacobian;\nublas::vector<double> _", n, "jac_y;\nublas::vector<double> _",
                    n, "jac_tmp;\nublas::vector<double> _", n, "jac_x;\n");
                if n == "A" {
                    wr!(w; "int* _", n, "ColorOfColumn;\nint  _", n, "MaxColors;\nstd::vector<int>* _", n,
                        "ColumnsOfColor;\nstd::vector<int>* _", n, "DependenciesOfColumn;");
                }
            });
            w.soft_nl();
            w.nl();
            w.soft_nl();
            w.lit("\n/*testmaessig aus der Cruntime*/\nvoid initializeColoredJacobianA();\n\n");
        });
        w.lit("};");
        Ok(std::mem::take(&mut w.out))
    }

    pub(crate) fn friend_algloops<'a>(&self, w: &mut W, eqs: impl Iterator<Item = &'a Ref<SimEqSystem>>) -> Result<()> {
        w.try_iter(eqs, "\n", |w, eq| {
            self.friend_algloop(w, eq);
            Ok(())
        })
    }

    fn friend_algloop(&self, w: &mut W, eq: &SimEqSystem) {
        match eq {
            SimEqSystem::SES_LINEAR { lSystem, .. } => {
                wr!(w; "friend class ", self.class_name(), "Algloop", lSystem.index, ";");
            }
            SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
                wr!(w; "friend class ", self.class_name(), "Algloop", nlSystem.index, ";");
            }
            SimEqSystem::SES_MIXED { cont, .. } => self.friend_algloop(w, cont),
            _ => {}
        }
    }
}

pub(crate) fn write_output_algloop(w: &mut W, eq: &SimEqSystem) {
    match eq {
        SimEqSystem::SES_LINEAR { lSystem, .. } => {
            let n = lSystem.index;
            w.indent(
                1,
                |w| wr!(w; "double* doubleResiduals", n, " = new double[_algLoop", n, "->getDimReal()];\n"),
            );
            wr!(w; "_algLoop", n, "->getb(doubleResiduals", n, ");");
        }
        SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
            let n = nlSystem.index;
            wr!(w; "double* doubleResiduals", n, " = new double[_algLoop", n, "->getDimReal()];\n_algLoop", n, "->getRHS(doubleResiduals", n,
                ");");
        }
        SimEqSystem::SES_MIXED { index, .. } => {
            let n = *index;
            wr!(w; "double* doubleResiduals", n, " = new double[_algLoop", n, "->getDimReal()];\n_algLoop", n, "->getb(doubleResiduals", n,
                ");\n\n");
        }
        _ => w.lit(" "),
    }
}

impl Gen<'_> {
    pub(crate) fn write_output_residual(&self, w: &mut W, eq: &SimEqSystem) -> Result<()> {
        let residuals = |w: &mut W, index: i32, n: i32| -> Result<()> {
            w.try_iter_empty(0..n, ",", |w, i| {
                wr!(w; "*(doubleResiduals", index, "+", i, ")");
                Ok(())
            })
        };
        match eq {
            SimEqSystem::SES_SIMPLE_ASSIGN { cref, .. } => {
                let mut s = String::new();
                self.push_cref1(&mut s, cref, &Context::OTHER_CONTEXT)?;
                w.s(&s);
            }
            SimEqSystem::SES_LINEAR { lSystem, .. } => residuals(w, lSystem.index, lSystem.vars.len())?,
            SimEqSystem::SES_NONLINEAR { nlSystem, .. } => residuals(w, nlSystem.index, nlSystem.eqs.len())?,
            SimEqSystem::SES_MIXED { cont, .. } => self.write_output_residual(w, cont)?,
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn write_output_cpp_file(&self) -> Result<String> {
        let sc = &**self.sc;
        let name = self.class_name();
        let vi = &sc.modelInfo.varInfo;
        let mut out = W::with_capacity(1 << 13);
        let w = &mut out;
        wr!(w; "\n\n", name, "WriteOutput::", name, "WriteOutput(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects)\n");
        w.indent(
            4,
            |w| wr!(w; ": ", name, "StateSelection(globalSettings, simObjects)\n"),
        );
        wr!(w; "{\n\n\n\n}\n\n", name, "WriteOutput::", name, "WriteOutput(", name, "WriteOutput& instance)\n");
        w.indent(
            4,
            |w| wr!(w; ": ", name, "StateSelection(instance.getGlobalSettings(), instance.getSimObjects())\n"),
        );
        wr!(w; "{\n\n}\n\n", name, "WriteOutput::~", name, "WriteOutput()\n{\n\n}\n\nIHistory* ", name,
            "WriteOutput::getHistory()\n{\n  return _writeOutput.get();\n}\n\nvoid ", name,
            "WriteOutput::initialize()\n{\n   if(getGlobalSettings()->getOutputPointType()!= OPT_NONE)\n   {\n");
        w.indent(5, |w| {
            wr!(w; "_writeOutput = getSimObjects()->LoadWriter(", vi.numAlgVars, "+", vi.numDiscreteReal, "+", vi.numIntAlgVars, "+",
                vi.numBoolAlgVars, " + ", vi.numAlgAliasVars, "+", vi.numIntAliasVars, "+", vi.numBoolAliasVars, " + 2*", vi.numStateVars,
                ").lock();\n_writeOutput->init();\n_writeOutput->clear();\n");
        });
        w.lit("   }\n}\n\n\n");
        let Some(settings) = &sc.simulationSettingsOpt else {
            return Ok(out.into_string());
        };
        let mat = settings.outputFormat == "mat";
        let to_buffer = flag(&Flags::WRITE_TO_BUFFER)?;
        w.nl();
        w.indent(1, |w| -> Result<()> {
            wr!(w; "void ", name, concat!(
                "WriteOutput::writeOutput(const IWriteOutput::OUTPUT command)\n",
                "{\n",
                "\n",
                "  const output_int_vars_t& outputIntVars = _reader->getIntOutVars();\n",
                "  const output_real_vars_t& outputRealVars = _reader->getRealOutVars();\n",
                "  const output_bool_vars_t& outputBoolVars = _reader->getBoolOutVars();\n",
                "  const output_der_vars_t& outputDerVars = _reader->getDerOutVars();\n",
                "  const output_res_vars_t& outputResVars = _reader->getResOutVars();\n",
                "\n",
                " //Write head line\n",
                " if (command & IWriteOutput::HEAD_LINE)\n",
                " {\n",
                "   const all_names_t outputVarNames = make_tuple(outputRealVars.outputVarNames,outputIntVars.outputVarNames,outputBoolVars.outputVarNames,outputDerVars.outputVarNames,outputResVars.outputVarNames);\n",
                "   const all_description_t outputVarDescription = make_tuple(outputRealVars.outputVarDescription,outputIntVars.outputVarDescription,outputBoolVars.outputVarDescription,outputDerVars.outputVarDescription,outputResVars.outputVarDescription);\n"
            ));
            w.indent(3, |w| {
                if mat {
                    w.lit(concat!(
                        " const all_names_t parameterVarNames =  make_tuple(outputRealVars.parameterNames,outputIntVars.parameterNames,outputBoolVars.parameterNames,outputDerVars.outputVarNames,outputResVars.outputVarNames);\n",
                        " const all_description_t parameterVarDescription =  make_tuple(outputRealVars.parameterDescription,outputIntVars.parameterDescription,outputBoolVars.parameterDescription,outputDerVars.outputVarDescription,outputResVars.outputVarDescription);"
                    ));
                } else {
                    w.lit("const all_names_t parameterVarNames;\nconst all_description_t parameterVarDescription;");
                }
                w.soft_nl();
                w.lit("_writeOutput->write(outputVarNames,outputVarDescription,parameterVarNames,parameterVarDescription);\n");
                if mat {
                    w.lit("const all_vars_t params = make_tuple(outputRealVars.outputParams,outputIntVars.outputParams,outputBoolVars.outputParams,outputDerVars.outputParams,outputResVars.outputParams);");
                } else {
                    w.lit("const all_vars_t params;");
                }
                w.soft_nl();
                w.lit("_writeOutput->write(params,_global_settings->getStartTime(),_global_settings->getEndTime());\n");
            });
            w.lit(" }\n //Write the current values\n  else\n {\n");
            let end = |w: &mut W| {
                measure_time_end(
                    w,
                    "measuredFunctionStartValues",
                    "measuredFunctionEndValues",
                    "(*measureTimeFunctionsArray)[2]",
                    "writeOutput",
                    "MEASURETIME_MODELFUNCTIONS",
                )
            };
            w.indent(3, |w| -> Result<()> {
                measure_time_start(w, "measuredFunctionStartValues", "writeOutput", "MEASURETIME_MODELFUNCTIONS")?;
                w.soft_nl();
                if !to_buffer {
                    w.indent(1, |w| -> Result<()> {
                        end(w)?;
                        w.soft_nl();
                        w.lit(concat!(
                            " write_data_t& container = _writeOutput->getFreeContainer();\n",
                            " all_vars_time_t all_vars = make_tuple(outputRealVars.outputVars,outputIntVars.outputVars,outputBoolVars.outputVars,_simTime,outputDerVars.outputVars,outputResVars.outputVars);\n",
                            " neg_all_vars_t neg_all_vars =      make_tuple(outputRealVars.negateOutputVars,outputIntVars.negateOutputVars,outputBoolVars.negateOutputVars,outputDerVars.negateOutputVars,outputResVars.negateOutputVars);\n",
                            "_writeOutput->addContainerToWriteQueue(make_tuple(all_vars,neg_all_vars));"
                        ));
                        Ok(())
                    })?;
                } else {
                    w.nl();
                    w.iter(sc.allEquations.iter(), "\n", |w, eq| write_output_algloop(w, eq));
                    w.soft_nl();
                    w.lit("double residues [] = {");
                    w.try_iter(sc.allEquations.iter(), ",", |w, eq| self.write_output_residual(w, eq))?;
                    wr!(w; "};\noutput_res_vars_t _resVars;\nfor(int i=0;i<", U::getNumContinuousEquations(&sc.allEquations, vi.numStateVars),
                        ";i++)\n{\n  double* realVarPtr = &residues[i];\n  string str;\n _resVars.addOutputVar(str, str,realVarPtr, false);\n\n}\n\n");
                    end(w)?;
                    w.soft_nl();
                    w.lit(concat!(
                        "write_data_t& container = _writeOutput->getFreeContainer();\n",
                        "  all_vars_time_t all_vars = make_tuple(outputRealVars.outputVars,outputIntVars.outputVars,outputBoolVars.outputVars,_simTime,outputDerVars.outputVars,_resVars.outputVars);\n",
                        "  neg_all_vars_t neg_all_vars =      make_tuple(outputRealVars.negateOutputVars,outputIntVars.negateOutputVars,outputBoolVars.negateOutputVars,outputDerVars.negateOutputVars,_resVars.negateOutputVars);\n",
                        " _writeOutput->addContainerToWriteQueue(make_tuple(all_vars,neg_all_vars));\n",
                        "\n"
                    ));
                }
                w.soft_nl();
                Ok(())
            })?;
            w.lit(" }\n}");
            Ok(())
        })?;
        Ok(out.into_string())
    }
}

//! OMCpp<prefix>Initialize.cpp, InitializeParameter.cpp and
//! InitializeAlgVars.cpp.

use super::common::*;
use super::eq::DISCRETE;
use super::model::flag;
use metamodelica::{Array, Ref, Result};
use openmodelica_backend_types::BackendDAE;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_frontend_base::Expression;
use openmodelica_frontend_types::DAE;
use openmodelica_simcode_types::SimCode::SimEqSystem;
use openmodelica_simcode_types::SimCodeFunction::Context;
use openmodelica_simcode_types::SimCodeVar::SimVar;
use openmodelica_text_writer::{TextWriter, wr};
use openmodelica_util::Flags;

type W = TextWriter;

const OTHER: Context = Context::OTHER_CONTEXT;
const NON_DISCRETE: Context = Context::SIMULATION_CONTEXT {
    genDiscrete: false,
    whenBody: false,
};

fn start_value(ty: &DAE::Type) -> &'static str {
    use DAE::Type as T;
    match ty {
        T::T_INTEGER { .. } | T::T_ENUMERATION { .. } => "0",
        T::T_REAL { .. } => "0.0",
        T::T_BOOL { .. } => "false",
        T::T_STRING { .. } => "\"empty\"",
        T::T_ARRAY { ty, .. } => start_value(ty),
        _ => "",
    }
}

fn hardcoded() -> Result<bool> {
    flag(&Flags::HARDCODED_START_VALUES)
}

fn debug_symbols() -> Result<bool> {
    flag(&Flags::GEN_DEBUG_SYMBOLS)
}

fn function_prefix() -> Result<&'static str> {
    Ok(if hardcoded()? { "initialize" } else { "check" })
}

fn algloop_include(w: &mut W, prefix: &str, eq: &SimEqSystem) {
    match eq {
        SimEqSystem::SES_LINEAR { lSystem, .. } => {
            wr!(w; "#include \"OMCpp", prefix, "Algloop", lSystem.index, ".h\"");
            w.nl();
        }
        SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
            wr!(w; "#include \"OMCpp", prefix, "Algloop", nlSystem.index, ".h\"");
            w.nl();
        }
        SimEqSystem::SES_MIXED { cont, .. } => algloop_include(w, prefix, cont),
        _ => {}
    }
}

fn algloop_system(w: &mut W, name: &str, eq: &SimEqSystem) {
    match eq {
        SimEqSystem::SES_LINEAR { lSystem, .. } => {
            let n = lSystem.index;
            wr!(w; "_algLoop", n, " =  shared_ptr<ILinearAlgLoop>(new ", name, "Algloop", n,
                "(this,__z,__zDot,_conditions,_discrete_events));");
        }
        SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
            let n = nlSystem.index;
            wr!(w; "_algLoop", n, " =  shared_ptr<INonLinearAlgLoop>(new ", name, "Algloop", n,
                "(this,__z,__zDot,_conditions,_discrete_events));");
        }
        SimEqSystem::SES_MIXED { cont, .. } => algloop_system(w, name, cont),
        _ => {}
    }
}

fn algloop_solver(w: &mut W, eq: &SimEqSystem) {
    match eq {
        SimEqSystem::SES_LINEAR { lSystem, .. } => {
            let n = lSystem.index;
            w.indent(4, |w| {
                wr!(w; "_algLoopLinearSolver", n,
                    "= shared_ptr<ILinearAlgLoopSolver>(_algLoopSolverFactory->createLinearAlgLoopSolver( _algLoop", n, "));");
            });
        }
        SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
            let n = nlSystem.index;
            w.indent(4, |w| {
                wr!(w; "_algLoopNonLinearSolver", n,
                    "= shared_ptr<INonLinearAlgLoopSolver>(_algLoopSolverFactory->createNonLinearAlgLoopSolver( _algLoop", n, "));\n\n");
            });
        }
        _ => {}
    }
}

pub(crate) fn algloop_includes(w: &mut W, prefix: &str, eqs: &[Ref<SimEqSystem>]) {
    w.iter(eqs.iter(), "\n", |w, eq| algloop_include(w, prefix, eq));
}

pub(crate) fn algloop_systems(w: &mut W, name: &str, eqs: &[Ref<SimEqSystem>]) {
    w.iter(eqs.iter(), "\n", |w, eq| algloop_system(w, name, eq));
}

impl Gen<'_> {
    pub(crate) fn algloop_solvers(&self, w: &mut W, eqs: &[Ref<SimEqSystem>]) -> Result<()> {
        if Flags::getConfigBool(Flags::SINGLE_INSTANCE_AGLSOLVER.clone())? {
            let mi = &self.sc.modelInfo;
            w.indent(2, |w| {
                if !mi.linearSystems.is_empty() {
                    w.lit("_algLoopLinearSolver= shared_ptr<ILinearAlgLoopSolver>(_algLoopSolverFactory->createLinearAlgLoopSolver());");
                }
                w.soft_nl();
                if !mi.nonLinearSystems.is_empty() {
                    w.lit("_algLoopNonLinearSolver= shared_ptr<INonLinearAlgLoopSolver>(_algLoopSolverFactory->createNonLinearAlgLoopSolver());");
                }
            });
        } else {
            w.nl();
            w.indent(2, |w| w.iter(eqs.iter(), "\n", |w, eq| algloop_solver(w, eq)));
        }
        Ok(())
    }

    fn eqs_with_clocked(&self) -> Result<Vec<Ref<SimEqSystem>>> {
        let sc = self.sc;
        let clocked = U::getClockedEquations(&U::getSubPartitions(sc.clockedPartitions.clone())?);
        Ok(sc
            .allEquations
            .iter()
            .chain(sc.initialEquations.iter())
            .chain(clocked.iter())
            .cloned()
            .collect())
    }

    pub(crate) fn init_parameter_file(&mut self) -> Result<String> {
        let sc = self.sc;
        let v = &sc.modelInfo.vars;
        let p = format!("{}Initialize::{}", self.class_name(), function_prefix()?);
        let mut w = W::with_capacity(1 << 12);
        self.init_valst_with_split(&mut w, "Real", &format!("{p}ParameterVars"), v.paramVars.iter())?;
        w.soft_nl();
        self.init_valst_with_split(&mut w, "Int", &format!("{p}IntParameterVars"), v.intParamVars.iter())?;
        w.soft_nl();
        self.init_valst_with_split(&mut w, "Bool", &format!("{p}BoolParameterVars"), v.boolParamVars.iter())?;
        w.soft_nl();
        self.init_valst_with_split(
            &mut w,
            "String",
            &format!("{p}StringParameterVars"),
            v.stringParamVars.iter(),
        )?;
        Ok(w.into_string())
    }

    pub(crate) fn init_alg_vars_file(&mut self) -> Result<String> {
        let sc = self.sc;
        let v = &sc.modelInfo.vars;
        let name = self.class_name().to_string();
        let prefix = function_prefix()?;
        let p = format!("{name}Initialize::{prefix}");
        let mut out = W::with_capacity(1 << 12);
        let w = &mut out;
        w.nl();
        self.init_valst_with_split(w, "Real", &format!("{p}AlgVars"), v.algVars.iter())?;
        let mut decls4 = W::buffer();
        let mut init4 = W::buffer();
        self.init_valst(&mut init4, &mut decls4, "Real", v.discreteAlgVars.iter())?;
        w.soft_nl();
        wr!(w; "\nvoid ", name, "Initialize::", prefix, "DiscreteAlgVars()\n{\n");
        w.indent(3, |w| {
            w.put(&decls4);
            w.soft_nl();
            w.put(&init4);
            w.soft_nl();
        });
        w.lit("}\n\n");
        self.init_valst_with_split(w, "Int", &format!("{p}IntAlgVars"), v.intAlgVars.iter())?;
        let mut decls6 = W::buffer();
        let mut init6 = W::buffer();
        self.init_valst(&mut init6, &mut decls6, "Bool", v.boolAlgVars.iter())?;
        w.soft_nl();
        wr!(w; "\nvoid ", name, "Initialize::", prefix, "BoolAlgVars()\n{\n");
        w.indent(4, |w| {
            w.put(&decls6);
            w.soft_nl();
            w.put(&init6);
            w.soft_nl();
        });
        w.lit("}\n\n");
        self.init_valst_with_split(w, "String", &format!("{p}StringAlgVars"), v.stringAlgVars.iter())?;
        Ok(out.into_string())
    }

    fn init_valst_with_split<'v>(
        &mut self,
        w: &mut W,
        kind: &str,
        prefix: &str,
        vars: impl Iterator<Item = &'v Ref<SimVar>>,
    ) -> Result<()> {
        let vars: Vec<&Ref<SimVar>> = vars.collect();
        let mut calls = W::buffer();
        w.try_iter(vars.chunks(100).enumerate(), "\n", |w, (i, part)| {
            let mut decls = W::buffer();
            wr!(&mut calls; prefix, "_", i, "();");
            let mut init = W::buffer();
            self.init_valst(&mut init, &mut decls, kind, part.iter().copied())?;
            wr!(w; "void ", prefix, "_", i, "()\n{\n");
            w.indent(3, |w| {
                w.put(&decls);
                w.soft_nl();
                w.put(&init);
                w.soft_nl();
            });
            w.lit("}");
            Ok(())
        })?;
        w.soft_nl();
        wr!(w; "\nvoid ", prefix, "()\n{\n");
        w.indent(2, |w| {
            w.put(&calls);
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }

    fn init_valst<'v>(
        &mut self,
        w: &mut W,
        decls: &mut W,
        kind: &str,
        vars: impl Iterator<Item = &'v Ref<SimVar>>,
    ) -> Result<()> {
        let hardcoded = hardcoded()?;
        w.try_iter(vars, "\n", |w, sv| {
            let mut pre = W::buffer();
            let mut cref = String::new();
            self.push_cref1(&mut cref, &sv.name, &OTHER)?;
            if hardcoded {
                let value = match &sv.initialValue {
                    Some(v) => self.exp(v, &OTHER, &mut pre, decls)?,
                    None => start_value(&sv.type_).to_string(),
                };
                w.put(&pre);
                w.soft_nl();
                wr!(w; "SystemDefaultImplementation::set", kind, "StartValue(", cref, ", ", value, ");");
            } else if let Some(v) = &sv.initialValue {
                let start = self.exp(v, &OTHER, &mut pre, decls)?;
                w.put(&pre);
                w.soft_nl();
                w.indent(8, |w| {
                    wr!(w; "if(!IsEqual(SystemDefaultImplementation::get", kind, "StartValue(", cref, "), ", start, "))\n");
                    w.indent(2, |w| {
                        wr!(w; "std::cerr << \"Wrong start value for variable ", cref, " detected. Got \" << SystemDefaultImplementation::get",
                            kind, "StartValue(", cref, ") << \" Expected: \" << ", start, " << std::endl;");
                    });
                });
            }
            Ok(())
        })
    }

    /// `complex_start` holds the start values that `<prefix>_init.xml`
    /// cannot hold.
    pub(crate) fn init_cpp_file(&mut self, complex_start: &W) -> Result<String> {
        let sc = self.sc;
        let name = self.class_name().to_string();
        let eqs = self.eqs_with_clocked()?;
        let mut out = W::with_capacity(1 << 16);
        let w = &mut out;
        algloop_includes(w, &sc.fileNamePrefix, &eqs);
        w.soft_nl();
        w.nl();
        wr!(w; name, "Initialize::", name, "Initialize(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects)\n: ",
            name, "WriteOutput(globalSettings, simObjects)\n, _constructedExternalObjects(false)\n{\n  InitializeDummyTypeElems();\n}\n\n",
            name, "Initialize::", name, "Initialize(", name, "Initialize& instance)\n: ", name,
            "WriteOutput(instance)\n{\n  InitializeDummyTypeElems();\n}\n\n", name, "Initialize::~", name, concat!(
                "Initialize()\n",
                "{\n",
                "  if (_constructedExternalObjects)\n",
                "    destructExternalObjects();\n",
                "}\n",
                "\n",
                "void "
            ), name, concat!(
                "Initialize::InitializeDummyTypeElems()\n",
                "{\n",
                "  //This is necessary to prevent linker errors that occur with GCC 4.4 if a complex type is not used in the code and contains arrays\n",
                "}\n",
                "\n",
                "IMixedSystem* "
            ), name, "Initialize::clone()\n{\n");
        w.indent(2, |w| wr!(w; "return new ", name, "Initialize(*this);\n"));
        w.lit("}\n\n");
        wr!(w; "bool ", name, "Initialize::initial()\n{\n  return _initial;\n}");
        w.soft_nl();
        w.nl();
        wr!(w; "void ", name, concat!(
            "Initialize::setInitial(bool status)\n",
            "{\n",
            "  _initial = status;\n",
            "  if(_initial)\n",
            "    _callType = IContinuous::DISCRETE;\n",
            "  else\n",
            "    _callType = IContinuous::CONTINUOUS;\n",
            "}"
        ));
        w.soft_nl();
        w.nl();
        self.init(w, &name, &eqs, complex_start)?;
        w.soft_nl();
        w.nl();
        self.destruct_ext_objs(w, &name);
        w.soft_nl();
        w.nl();
        w.put(&self.funcs);
        Ok(out.into_string())
    }

    fn init(&mut self, w: &mut W, name: &str, eqs: &[Ref<SimEqSystem>], complex_start: &W) -> Result<()> {
        let sc = self.sc;
        let hardcoded = hardcoded()?;
        let check = !hardcoded && debug_symbols()?;
        let mut decls = W::buffer();
        let mut init_functions = W::buffer();
        init_functions.try_iter(sc.startValueEquations.iter(), "\n", |w, eq| {
            if let SimEqSystem::SES_SIMPLE_ASSIGN { .. } = &**eq {
                self.equation_string(w, eq, &DISCRETE, &mut decls, true, true)?;
            }
            Ok(())
        })?;
        let mut event_handling = W::buffer();
        let nz = sc.modelInfo.varInfo.numZeroCrossings;
        if nz != 0 {
            wr!(&mut event_handling; "bool events[", nz, "];\nmemset(events,true,", nz, ");\nfor(int i=0;i<=", nz,
                ";++i) { handleEvent(events); }");
        }
        let mut clocks = W::buffer();
        self.clock_intervals_init(&mut clocks, &mut decls)?;
        let resizable = U::hasResizableVars(&sc.modelInfo);
        wr!(w; "// convenience function for full initialization\nvoid ", name, "Initialize::initialize()\n{\n");
        w.indent(3, |w| {
            if resizable {
                w.lit("initializeLayout();");
            }
            w.soft_nl();
            w.lit("initializeMemory();\ninitializeFreeVariables();\ninitializeBoundVariables();\nsaveAll();\n");
        });
        w.lit("}\n\n");
        if resizable {
            wr!(w; "void ", name, concat!(
                "Initialize::initializeLayout()\n",
                "{\n",
                "   // the sizes of the resizable arrays are known when the parameters are read\n",
                "   #if !defined(FMU_BUILD)\n"
            ));
            w.indent(5, |w| {
                wr!(w; "XmlPropertyReader reader(_global_settings, \"", sc.fileNamePrefix,
                    "_init.xml\");\nreader.readInitialValues(*this, getSimVars());\n");
            });
            w.lit("   #endif\n   resizeVariables();\n}");
        }
        w.soft_nl();
        wr!(w; "\nvoid ", name, concat!(
            "Initialize::initializeMemory()\n",
            "{\n",
            "   _discrete_events = _event_handling->initialize(this,getSimVars());\n",
            "\n",
            "   //create and initialize Algloopsolvers\n"
        ));
        w.indent(3, |w| -> Result<()> {
            algloop_systems(w, name, eqs);
            w.soft_nl();
            self.algloop_solvers(w, eqs)?;
            w.soft_nl();
            w.nl();
            wr!(w; name, "WriteOutput::initialize();\n", name, "Jacobian::initialize();\n", name, "Jacobian::initializeColoredJacobianA();\n");
            Ok(())
        })?;
        w.lit("}\n\n");
        if check {
            wr!(w; "void ", name, concat!(
                "Initialize::checkParameters()\n",
                "{\n",
                "   checkParameterVars();\n",
                "   checkIntParameterVars();\n",
                "   checkBoolParameterVars();\n",
                "   checkStringParameterVars();\n",
                "}\n",
                "\n",
                "void "
            ), name, concat!(
                "Initialize::checkVariables()\n",
                "{\n",
                "   /*check functions are only available if genDebugSymbols was selected*/\n",
                "   checkAlgVars();\n",
                "   checkDiscreteAlgVars();\n",
                "   checkIntAlgVars();\n",
                "   checkBoolAlgVars();\n",
                "   checkStringAlgVars();\n",
                "   //checkStateVars();\n",
                "   //checkDerVars();\n",
                "}"
            ));
        }
        w.soft_nl();
        wr!(w; "\nvoid ", name, "Initialize::initializeFreeVariables()\n{\n   #if !defined(FMU_BUILD)\n");
        w.indent(5, |w| {
            wr!(w; "_reader  = shared_ptr<IPropertyReader>(new XmlPropertyReader(_global_settings, \"", sc.fileNamePrefix,
                "_init.xml\"));\n_reader->readInitialValues(*this, getSimVars());\n");
        });
        w.lit("   #endif\n\n   _simTime = 0.0;\n   _state_var_reinitialized = false;\n\n");
        w.indent(3, |w| {
            if hardcoded {
                w.lit(concat!(
                    "/*initialize parameter*/\n",
                    "initializeParameterVars();\n",
                    "initializeIntParameterVars();\n",
                    "initializeBoolParameterVars();\n",
                    "initializeStringParameterVars();\n",
                    "initializeAlgVars();\n",
                    "initializeDiscreteAlgVars();\n",
                    "initializeIntAlgVars();\n",
                    "initializeBoolAlgVars();\n",
                    "initializeStateVars();\n",
                    "initializeDerVars();"
                ));
            }
            w.soft_nl();
            w.nl();
        });
        w.lit("#if defined(__TRICORE__)\n   //init inputs\n   stepStarted(0.0);\n#endif\n\n   /* Start complex expressions */\n");
        w.indent(3, |w| {
            w.put(complex_start);
            w.soft_nl();
            w.lit("/* End complex expression */\n");
            w.lit(if check {
                "checkParameters();"
            } else {
                "//checkParameters();"
            });
            w.soft_nl();
            w.lit("//delete reader;\n");
        });
        wr!(w; "}\n\nvoid ", name, "Initialize::initializeBoundVariables()\n{\n   //variable decls\n");
        w.indent(3, |w| -> Result<()> {
            w.put(&decls);
            w.soft_nl();
            w.lit(concat!(
                "\n",
                "//destruct external objects if already constructed in a previous call\n",
                "if (_constructedExternalObjects)\n",
                "  destructExternalObjects();\n",
                "\n",
                "initParameterEquations();\n",
                "\n",
                "//mark external objects constructed during initParameterEquations\n",
                "_constructedExternalObjects = true;\n",
                "\n",
                "//bound start values\n"
            ));
            w.put(&init_functions);
            w.soft_nl();
            w.lit("\n//init event handling\n");
            w.put(&event_handling);
            w.soft_nl();
            w.put(&clocks);
            w.soft_nl();
            w.lit(concat!(
                "\n",
                "//init equations\n",
                "initEquations();\n",
                "\n",
                "for(int i = 0; i < _dimZeroFunc; i++)\n",
                "{\n",
                "   getCondition(i);\n",
                "}\n",
                "\n",
                "//initialAnalyticJacobian();\n",
                "\n"
            ));
            self.init_delay(w)?;
            w.soft_nl();
            w.nl();
            w.lit(if check {
                "checkVariables();"
            } else {
                "//checkVariables();"
            });
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n\nvoid ", name, "Initialize::initEquations()\n{\n");
        let initial: Vec<_> = sc.initialEquations.iter().cloned().collect();
        self.init_with_split(w, &initial, "initEquations", "initEquation")?;
        w.lit("}\n");
        self.initial_equations(w, &initial, "initEquation", false)?;
        w.soft_nl();
        wr!(w; "void ", name, "Initialize::initParameterEquations()\n{\n");
        let param: Vec<_> = sc.parameterEquations.iter().cloned().collect();
        self.init_with_split(w, &param, "initParameterEquations", "initParameterEquation")?;
        w.lit("}\n");
        self.initial_equations(w, &param, "initParameterEquation", true)?;
        w.soft_nl();
        self.init2(w, name)
    }

    fn init_with_split(&mut self, w: &mut W, eqs: &[Ref<SimEqSystem>], fname: &str, call: &str) -> Result<()> {
        w.indent(3, |w| -> Result<()> {
            w.try_iter(eqs.chunks(100).enumerate(), "\n", |w, (i, part)| {
                let mut calls = W::buffer();
                calls.try_iter(part.iter(), "\n", |w, eq| {
                    wr!(w; call, "_", equation_index(eq)?, "();");
                    Ok(())
                })?;
                self.funcs.nl();
                wr!(&mut self.funcs; "void ", self.ns, "::", fname, "_", i, "()\n{\n");
                self.funcs.indent(2, |f| {
                    f.put(&calls);
                    f.soft_nl();
                });
                self.funcs.lit("}");
                wr!(&mut self.decl; "void ", fname, "_", i, "();");
                self.decl.nl();
                wr!(w; fname, "_", i, "();");
                Ok(())
            })?;
            w.soft_nl();
            Ok(())
        })
    }

    fn initial_equations(&mut self, w: &mut W, eqs: &[Ref<SimEqSystem>], method: &str, overwrite: bool) -> Result<()> {
        w.try_iter(eqs.iter(), "\n", |w, eq| {
            self.equation_function(w, eq, &OTHER, method, "Initialize", false, true, overwrite, "")
        })
    }

    fn init2(&mut self, w: &mut W, name: &str) -> Result<()> {
        let sc = self.sc;
        let v = &sc.modelInfo.vars;
        let prefix = function_prefix()?;
        let mut decls1 = W::buffer();
        let mut init1 = W::buffer();
        self.init_valst(&mut init1, &mut decls1, "Real", v.stateVars.iter())?;
        let mut decls2 = W::buffer();
        let mut init2 = W::buffer();
        self.init_valst(&mut init2, &mut decls2, "Real", v.derivativeVars.iter())?;
        if hardcoded()? || debug_symbols()? {
            wr!(w; "void ", name, "Initialize::", prefix, "StateVars()\n{\n");
            w.indent(4, |w| {
                w.put(&decls1);
                w.soft_nl();
                w.put(&init1);
                w.soft_nl();
            });
            wr!(w; "}\nvoid ", name, "Initialize::", prefix, "DerVars()\n{\n");
            w.indent(4, |w| {
                w.put(&decls2);
                w.soft_nl();
                w.put(&init2);
                w.soft_nl();
            });
            w.lit("}");
        }
        Ok(())
    }

    fn clock_intervals_init(&mut self, w: &mut W, decls: &mut W) -> Result<()> {
        use DAE::ClockKind as K;
        let sc = self.sc;
        let i = temp_decl("int", decls);
        wr!(w; i, " = 0;\n");
        w.try_iter(sc.clockedPartitions.iter(), "\n", |w, p| {
            let mut pre = W::buffer();
            let spec = self.exp(&Expression::getClockInterval(&p.baseClock), &OTHER, &mut pre, decls)?;
            let known = sc.modelStructure.is_some()
                || matches!(&*p.baseClock, K::REAL_CLOCK { .. } | K::RATIONAL_CLOCK { .. } | K::EVENT_CLOCK { .. });
            let intvl = if known { spec.as_str() } else { "unspecified" };
            let unspecified = intvl == "unspecified";
            let interval = if unspecified { "1.0" } else { intvl };
            let event = matches!(&*p.baseClock, K::EVENT_CLOCK { .. });
            w.iter(p.subPartitions.iter(), "\n", |w, s| {
                let BackendDAE::SubClock::SUBCLOCK { factor, shift, .. } = &s.subClock else {
                    return;
                };
                w.put(&pre);
                w.soft_nl();
                if event {
                    wr!(w; "_clockInterval[", i, "] = DBL_MAX; // determined at runtime\n_clockShift[", i, "] = ", shift.nom, ".0 / ",
                        shift.denom, ".0;\n_clockTime[", i, "] = -DBL_MAX; // determined at runtime\n_clockEventBased[", i, "] = true;");
                } else {
                    wr!(w; "_clockInterval[", i, "] = ", interval, " * ", factor.nom, ".0 / ", factor.denom, ".0;\n_clockShift[", i, "] = ",
                        shift.nom, ".0 / ", shift.denom, ".0 * ", factor.denom, ".0 / ", factor.nom, ".0;\n_clockTime[", i,
                        "] = _simTime + _clockShift[", i, "] * _clockInterval[", i,
                        "];");
                }
                w.soft_nl();
                wr!(w; "_clockStart[", i, "] = true;\n_clockSubactive[", i, "] = false;\n", i, " ++;");
            });
            w.soft_nl();
            if unspecified {
                w.lit("LOGGER_WRITE(\"Using default Clock(1.0)!\", LC_MODEL, LL_WARNING);");
            }
            Ok(())
        })
    }

    fn init_delay(&mut self, w: &mut W) -> Result<()> {
        let sc = self.sc;
        let d = &sc.delayedExps;
        let mut decls = W::buffer();
        let mut pre = W::buffer();
        let mut ids = W::buffer();
        ids.iter(d.delayedExps.iter(), " LIST_SEP ", |w, (id, _)| w.int(*id));
        let mut max = W::buffer();
        max.try_iter(d.delayedExps.iter(), " LIST_SEP ", |w, (_, (_, _, m))| {
            let s = self.exp(m, &NON_DISCRETE, &mut pre, &mut decls)?;
            w.s(&s);
            Ok(())
        })?;
        let mut loops = W::buffer();
        loops.try_iter(d.delayedLoops.iter(), "\n", |w, (idx, (_, _, m), iters)| {
            let mut iter_exp = W::buffer();
            let mut loop_pre = W::buffer();
            let mut head = W::buffer();
            head.try_iter(iters.iter(), "\n", |w, it| {
                self.for_iterator(w, it, &NON_DISCRETE, &mut iter_exp, &mut decls)
            })?;
            let id = self.exp(idx, &NON_DISCRETE, &mut loop_pre, &mut decls)?;
            let dmax = self.exp(m, &NON_DISCRETE, &mut loop_pre, &mut decls)?;
            w.put(&iter_exp);
            w.soft_nl();
            w.put(&head);
            w.soft_nl();
            w.put(&loop_pre);
            w.soft_nl();
            wr!(w; "delay_ids.push_back(", id, ");\ndelay_max.push_back(", dmax, ");\n");
            w.iter(iters.iter(), "\n", |w, _| w.lit("}"));
            Ok(())
        })?;
        if ids.is_empty() && loops.is_empty() {
            w.lit(" ");
            return Ok(());
        }
        w.lit("//init delay expressions\n");
        w.put(&decls);
        w.soft_nl();
        w.put(&pre);
        w.soft_nl();
        w.lit("vector<double> delay_max = LIST_OF ");
        w.put(&max);
        w.lit(" LIST_END;\nvector<unsigned int> delay_ids = LIST_OF ");
        w.put(&ids);
        w.lit(" LIST_END;\n");
        w.put(&loops);
        w.soft_nl();
        w.lit("intDelay(delay_ids, delay_max);");
        Ok(())
    }

    pub(crate) fn for_iterator(
        &mut self,
        w: &mut W,
        it: &BackendDAE::SimIterator,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<()> {
        use BackendDAE::SimIterator as I;
        match it {
            I::SIM_ITERATOR_RANGE {
                name,
                start,
                step,
                stop,
                sub_iter,
                ..
            } => {
                let iter = self.context_cref(name, ctx)?;
                let start = self.exp(start, ctx, pre, decls)?;
                let step = self.exp(step, ctx, pre, decls)?;
                let stop = self.exp(stop, ctx, pre, decls)?;
                let mut subs = W::buffer();
                subs.try_iter(sub_iter.iter(), "\n", |w, (n, range)| {
                    self.sub_iterator(w, n, range, &iter, ctx, pre, decls)
                })?;
                wr!(w; "for(int ", iter, "=", start, "; (", step, ") > 0 ? ", iter, " <= (", stop, ") : ", iter, " >= (", stop, "); ",
                    iter, "+=", step, "){\n");
                w.put(&subs);
            }
            I::SIM_ITERATOR_LIST {
                name,
                lst,
                sub_iter,
                size,
            } => {
                let iter = self.context_cref(name, ctx)?;
                let parent = format!("{iter}_+1");
                let mut subs = W::buffer();
                subs.try_iter(sub_iter.iter(), "\n", |w, (n, range)| {
                    self.sub_iterator(w, n, range, &parent, ctx, pre, decls)
                })?;
                wr!(w; "static const int ", iter, "_lst[", *size, "] = {");
                w.iter(lst.iter(), ", ", |w, e| w.int(*e));
                wr!(w; "};\nfor(int ", iter, "_=0; ", iter, "_<", *size, "; ", iter, "_++){\n");
                w.indent(2, |w| wr!(w; "int ", iter, " = ", iter, "_lst[", iter, "_];\n"));
                w.put(&subs);
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn sub_iterator(
        &mut self,
        w: &mut W,
        name: &Ref<DAE::ComponentRef>,
        range: &Array<Ref<DAE::Exp>>,
        parent: &str,
        ctx: &Context,
        pre: &mut W,
        decls: &mut W,
    ) -> Result<()> {
        let n = self.context_cref(name, ctx)?;
        let range = range.borrow();
        let mut r = W::buffer();
        r.try_iter(range.iter(), ", ", |w, e| {
            let s = self.exp(e, ctx, pre, decls)?;
            w.s(&s);
            Ok(())
        })?;
        wr!(w; "static const int ", n, "_arr[", range.len(), "] = {");
        w.put(&r);
        wr!(w; "};\nint ", n, " = ", n, "_arr[", parent, "-1];");
        Ok(())
    }

    fn destruct_ext_objs(&self, w: &mut W, name: &str) {
        let mut calls = W::buffer();
        calls.iter(self.sc.extObjInfo.vars.iter(), "\n", |w, v| {
            if let (BackendDAE::VarKind::EXTOBJ { fullClassName }, Some(_)) = (&v.varKind, &v.initialValue) {
                wr!(w; "_functions->", underscore_path(fullClassName), "_destructor(", self.cref(&v.name), ");");
            }
        });
        wr!(w; "void ", name, "Initialize::destructExternalObjects()\n{\n");
        w.indent(2, |w| {
            w.put(&calls);
            w.soft_nl();
        });
        w.lit("}");
    }
}

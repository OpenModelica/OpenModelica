//! The main model files OMCpp<prefix>.cpp and OMCpp<prefix>.h.

use super::common::*;
use super::eq::DISCRETE;
use super::files::{measure_time_end, measure_time_start};
use super::model::flag;
use metamodelica::{List, Ref, Result};
use openmodelica_backend_types::BackendDAE;
use openmodelica_codegen_util::SimCodeCodegenUtil as U;
use openmodelica_frontend_base::Expression;
use openmodelica_frontend_types::DAE;
use openmodelica_simcode_types::SimCode::{ClockedPartition, SimEqSystem};
use openmodelica_simcode_types::SimCodeFunction::Context;
use openmodelica_simcode_types::SimCodeVar::{AliasVariable, SimVar};
use openmodelica_text_writer::{TextWriter, wr};
use openmodelica_util::Flags;

type W = TextWriter;

const NON_DISCRETE: Context = Context::SIMULATION_CONTEXT {
    genDiscrete: false,
    whenBody: false,
};
const OTHER: Context = Context::OTHER_CONTEXT;

fn measure() -> Result<bool> {
    Ok(Flags::getConfigString(Flags::PROFILING_LEVEL.clone())? != "none")
}

fn time_condition_treatments(w: &mut W, n: i32, parts: &List<ClockedPartition>) -> Result<()> {
    let mut sub = W::buffer();
    sub.try_iter(parts.iter().enumerate(), "\n", |w, (k, p)| {
        let abs = U::absoluteClockIdxForBaseClock(k as i32 + 1, parts)?;
        if let DAE::ClockKind::EVENT_CLOCK { .. } = &*p.baseClock {
            let mut clocks = W::buffer();
            clocks.iter(p.subPartitions.iter().enumerate(), "\n", |w, (k, _)| {
                sub_clock_activation(w, abs, k as i32, n)
            });
            wr!(w; "//the subclocks ", abs);
            w.soft_nl();
            w.put(&clocks);
        } else {
            wr!(w; "//no subclock ", abs);
        }
        Ok(())
    })?;
    wr!(w; "// treatment of clocks in model as time events\nfor (int i = ", n, "; i < _dimTimeEvent; i++) {\n  if (_time_conditions[i]) {\n");
    w.indent(4, |w| {
        wr!(w; "evaluateClocked(i - ", n, " + 1);\n");
        w.put(&sub);
        w.soft_nl();
        wr!(w; "_time_conditions[i] = false; // reset clock after one evaluation\n_clockSubactive[i - ", n, "] = false;\n");
    });
    w.lit("  }\n}");
    Ok(())
}

fn sub_clock_activation(w: &mut W, abs: i32, k: i32, n: i32) {
    if k == 0 {
        w.nl();
        return;
    }
    let s = abs + k;
    wr!(w; "// activate boolean triggered subclock ", s, " if its base clock ", abs, " is triggered\nif (_time_conditions[", abs, " -1+", n,
        "]) {\n");
    w.indent(2, |w| {
        wr!(w; "if (_clockTime[", s, " -1] == -DBL_MAX)\n");
        w.indent(2, |w| wr!(w; "_clockTime[", s, " -1] = _clockTime[", abs, " -1];\n"));
        wr!(w; "if (!_clockStart[", s, " -1] || _simTime >= _clockTime[", s, " -1] + _clockShift[", s, " -1] * _clockInterval[", abs, " -1])\n");
        w.indent(2, |w| {
            wr!(w; "_time_conditions[", s, " -1+", n, "] = (_simTime >= _clockShift[", s, " -1]*_clockInterval[", abs, " -1]);\n");
        });
    });
    w.lit("}");
}

fn zero_crossing_op(op: &DAE::Operator) -> &'static str {
    use DAE::Operator as O;
    match op {
        O::LESS { .. } => "<",
        O::GREATER { .. } => ">",
        O::LESSEQ { .. } => "<=",
        O::GREATEREQ { .. } => ">=",
        O::EQUAL { .. } => "==",
        O::NEQUAL { .. } => "!=",
        _ => "",
    }
}

fn step_completed3(w: &mut W, eq: &SimEqSystem) {
    match eq {
        SimEqSystem::SES_LINEAR { lSystem, .. } => {
            w.indent(1, |w| wr!(w; "_algLoop", lSystem.index, "->setRealStartValues();"))
        }
        SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
            w.indent(2, |w| wr!(w; "_algLoop", nlSystem.index, "->setRealStartValues();"))
        }
        SimEqSystem::SES_MIXED { cont, .. } => step_completed3(w, cont),
        _ => {}
    }
}

impl Gen<'_> {
    pub(crate) fn evaluate_with_split(
        &mut self,
        w: &mut W,
        k: usize,
        eqs: &[Ref<SimEqSystem>],
        name: &str,
        call: &str,
        class: &str,
    ) -> Result<()> {
        let mut calls = W::buffer();
        calls.try_iter(eqs.iter(), "\n", |w, eq| {
            wr!(w; call, "_", equation_index(eq)?, "();");
            Ok(())
        })?;
        self.funcs.nl();
        wr!(&mut self.funcs; "void ", class, "::", name, "_", k, "(const UPDATETYPE command)\n{\n");
        self.funcs.indent(2, |f| {
            f.put(&calls);
            f.soft_nl();
        });
        self.funcs.lit("}");
        wr!(&mut self.decl; "void ", name, "_", k, "(const UPDATETYPE command);");
        self.decl.nl();
        wr!(w; name, "_", k, "(command);");
        Ok(())
    }

    pub(crate) fn evaluate_split_calls(
        &mut self,
        eqs: &[Ref<SimEqSystem>],
        name: &str,
        call: &str,
        class: &str,
    ) -> Result<W> {
        let mut calls = W::buffer();
        calls.try_iter(eqs.chunks(100).enumerate(), "\n", |w, (k, part)| {
            self.evaluate_with_split(w, k, part, name, call, class)
        })?;
        Ok(calls)
    }

    pub(crate) fn update(&mut self) -> Result<W> {
        let sc = self.sc;
        let measure = measure()?;
        let class = self.class_name().to_string();
        let mut out = W::buffer();
        let w = &mut out;
        let mut funcs = W::buffer();
        funcs.try_iter(sc.allEquations.iter(), "\n", |w, eq| {
            self.equation_function(w, eq, &DISCRETE, "evaluate", "", measure, false, false, "")
        })?;
        w.put(&funcs);
        w.soft_nl();
        w.nl();
        self.clocked_functions(w, &class, measure)?;
        w.soft_nl();
        w.nl();
        let all: Vec<_> = sc.allEquations.iter().cloned().collect();
        let calls = self.evaluate_split_calls(&all, "evaluateAll", "evaluate", &class)?;
        wr!(w; "bool ", class, "::evaluateAll(const UPDATETYPE command)\n{\n");
        w.indent(2, |w| -> Result<()> {
            if measure {
                measure_time_start(
                    w,
                    "measuredFunctionStartValues",
                    "evaluateAll",
                    "MEASURETIME_MODELFUNCTIONS",
                )?;
            }
            w.soft_nl();
            time_condition_treatments(w, time_event_length(sc), &sc.clockedPartitions)?;
            w.soft_nl();
            w.lit("\n// Evaluate Equations\nif (_dimAE > 0)\n  evaluateDAE(command);\n");
            w.put(&calls);
            w.soft_nl();
            w.nl();
            if measure {
                measure_time_end(
                    w,
                    "measuredFunctionStartValues",
                    "measuredFunctionEndValues",
                    "(*measureTimeFunctionsArray)[1]",
                    "evaluateAll",
                    "MEASURETIME_MODELFUNCTIONS",
                )?;
            }
            w.soft_nl();
            w.lit("\nreturn _state_var_reinitialized;\n");
            Ok(())
        })?;
        w.lit("}");
        w.soft_nl();
        w.nl();
        let ode: Vec<_> = sc.odeEquations.iter().flat_map(|l| l.iter().cloned()).collect();
        let calls = self.evaluate_split_calls(&ode, "evaluateODE", "evaluate", &class)?;
        wr!(w; "void ", class, "::evaluateODE(const UPDATETYPE command)\n{\n");
        w.indent(2, |w| -> Result<()> {
            if measure {
                measure_time_start(
                    w,
                    "measuredFunctionStartValues",
                    "evaluateODE",
                    "MEASURETIME_MODELFUNCTIONS",
                )?;
            }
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
                    "evaluateODE",
                    "MEASURETIME_MODELFUNCTIONS",
                )?;
            }
            w.soft_nl();
            Ok(())
        })?;
        w.lit("}");
        w.soft_nl();
        w.nl();
        let zc: Vec<_> = sc.equationsForZeroCrossings.iter().cloned().collect();
        let calls = self.evaluate_split_calls(&zc, "evaluateZeroFuncs", "evaluate", &class)?;
        wr!(w; "void ", class, "::evaluateZeroFuncs(const UPDATETYPE command)\n{\n");
        w.indent(2, |w| {
            w.lit("// Evaluate Equations\n");
            w.put(&calls);
            w.soft_nl();
        });
        w.lit("}");
        w.soft_nl();
        w.nl();
        for eq in sc.allEquations.iter() {
            equation_index(eq)?;
        }
        wr!(w; "bool ", class, "::evaluateConditions(const UPDATETYPE command)\n{\n  return evaluateAll(command);\n}");
        Ok(out)
    }

    fn clocked_functions(&mut self, w: &mut W, class: &str, measure: bool) -> Result<()> {
        let parts = U::getSubPartitions(self.sc.clockedPartitions.clone())?;
        let mut funcs = W::buffer();
        funcs.try_iter(parts.iter().enumerate(), "\n", |w, (k, part)| {
            let eqs: Vec<_> = part
                .equations
                .iter()
                .chain(part.removedEquations.iter())
                .cloned()
                .collect();
            self.clocked_part_functions(w, k as i32 + 1, &eqs, class, measure)
        })?;
        let mut cases = W::buffer();
        cases.iter(1..=parts.len(), "\n", |w, i| {
            wr!(w; "case ", i, ":\n");
            w.indent(
                2,
                |w| wr!(w; "evaluateClocked", i, "(IContinuous::UNDEF_UPDATE);\nbreak;"),
            );
        });
        w.nl();
        w.put(&funcs);
        w.soft_nl();
        wr!(w; "\n/* Clocked synchronous equations */\nvoid ", class, "::evaluateClocked(int index)\n{\n  switch (index) {\n");
        w.indent(4, |w| {
            w.put(&cases);
            w.soft_nl();
            w.lit("default:\n  throw ModelicaSimulationError(MODEL_EQ_SYSTEM, \"Unknown partition\");\n  break;\n");
        });
        w.lit("  }\n}");
        Ok(())
    }

    fn clocked_part_functions(
        &mut self,
        w: &mut W,
        i: i32,
        eqs: &[Ref<SimEqSystem>],
        class: &str,
        measure: bool,
    ) -> Result<()> {
        let init = format!("const int clockIndex = {i};\n");
        let mut funcs = W::buffer();
        funcs.try_iter(eqs.iter(), "\n", |w, eq| {
            self.equation_function(w, eq, &DISCRETE, "evaluate", "", measure, false, false, &init)
        })?;
        let name = format!("evaluateClocked{i}");
        let calls = self.evaluate_split_calls(eqs, &name, "evaluate", class)?;
        let idx = i - 1;
        w.put(&funcs);
        w.soft_nl();
        wr!(w; "\nvoid ", class, "::", name, "(const UPDATETYPE command)\n{\n");
        w.indent(2, |w| {
            wr!(w; "if (_clockTime[", idx, "] == -DBL_MAX) {\n");
            w.indent(2, |w| wr!(w; "_clockTime[", idx, "] = _simTime;\n"));
            wr!(w; "}\nif (_simTime > _clockTime[", idx, "]) {\n");
            w.indent(2, |w| {
                wr!(w; "_clockStart[", idx, "] = false;\n_clockInterval[", idx, "] = _simTime - _clockTime[", idx, "];\n_clockTime[", idx,
                    "] = _simTime;\n");
            });
            w.lit("}\n");
            w.put(&calls);
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }

    pub(crate) fn simulation_cpp_file(&mut self, update: &W) -> Result<String> {
        let sc = self.sc;
        let class = self.class_name().to_string();
        let mut ctor = W::buffer();
        let member_init = self.member_variable_initialize(&mut ctor)?;
        let const_init = self.simulation_init_file()?;
        let mut out = W::with_capacity(1 << 16);
        let w = &mut out;
        wr!(w; "#if defined(__TRICORE__)\n  #include <Core/DataExchange/SimDouble.h>\n#endif\n\n/* Constructor */\n", class, "::", class,
            "(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects)\n");
        w.indent(4, |w| {
            wr!(w; ": SystemDefaultImplementation(globalSettings, simObjects, \"", class, concat!(
                "\")\n",
                ", _algLoopSolverFactory(simObjects->getAlgLoopSolverFactory())\n",
                ", _pointerToRealVars(getSimVars()->getRealVarsVector())\n",
                ", _pointerToIntVars(getSimVars()->getIntVarsVector())\n",
                ", _pointerToBoolVars(getSimVars()->getBoolVarsVector())\n",
                ", _pointerToStringVars(getSimVars()->getStringVarsVector())\n"
            ));
            w.begin();
            w.put(&ctor);
            w.soft_nl();
        });
        w.lit("{\n");
        w.indent(4, |w| -> Result<()> {
            self.constructor_content(w)?;
            w.soft_nl();
            w.begin();
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n\n", class, "::", class, "(", class, concat!(
            " &instance) : SystemDefaultImplementation(instance)\n",
            "    , _algLoopSolverFactory(instance.getAlgLoopSolverFactory())\n",
            "    , _pointerToRealVars(getSimVars()->getRealVarsVector())\n",
            "    , _pointerToIntVars(getSimVars()->getIntVarsVector())\n",
            "    , _pointerToBoolVars(getSimVars()->getBoolVarsVector())\n",
            "    , _pointerToStringVars(getSimVars()->getStringVarsVector())\n"
        ));
        w.indent(4, |w| {
            w.begin();
            w.put(&ctor);
            w.soft_nl();
        });
        w.lit("{\n");
        w.indent(4, |w| -> Result<()> {
            self.constructor_content(w)?;
            w.soft_nl();
            w.begin();
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n\n/* Destructor */\n", class, "::~", class, "()\n{\n  deleteObjects();\n");
        w.indent(2, |w| -> Result<()> {
            if measure()? {
                U::getMaxSimEqSystemIndex(sc)?;
                w.lit(concat!(
                    "#ifdef MEASURETIME_PROFILEBLOCKS\n",
                    "delete measuredProfileBlockStartValues;\n",
                    "delete measuredProfileBlockEndValues;\n",
                    "#endif //MEASURETIME_PROFILEBLOCKS\n",
                    "\n",
                    "#ifdef MEASURETIME_MODELFUNCTIONS\n",
                    "delete measuredFunctionStartValues;\n",
                    "delete measuredFunctionEndValues;\n",
                    "#endif //MEASURETIME_MODELFUNCTIONS"
                ));
            }
            w.soft_nl();
            w.begin();
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n\nvoid ", class, "::deleteObjects()\n{\n\n  if(_functions != NULL)\n    delete _functions;\n\n\n}\n\nshared_ptr<IAlgLoopSolverFactory> ", class,
            "::getAlgLoopSolverFactory()\n{\n    return _algLoopSolverFactory;\n}\n\n");
        w.put(update);
        w.soft_nl();
        w.nl();
        self.default_implementation_code(w)?;
        w.soft_nl();
        w.nl();
        self.check_for_discrete_events(w);
        w.soft_nl();
        self.zero_func(w)?;
        w.soft_nl();
        w.nl();
        wr!(w; "void ", class, "::setConditions(bool* c)\n{\n  SystemDefaultImplementation::setConditions(c);\n}");
        w.soft_nl();
        wr!(w; "void ", class, "::getConditions(bool* c)\n{\n    SystemDefaultImplementation::getConditions(c);\n}\nvoid ", class,
            "::getClockConditions(bool* c)\n{\n    SystemDefaultImplementation::getClockConditions(c);\n}");
        w.soft_nl();
        wr!(w; "bool ", class, "::isConsistent()\n{\n  return SystemDefaultImplementation::isConsistent();\n}");
        w.soft_nl();
        w.nl();
        self.step_completed(w)?;
        w.soft_nl();
        self.step_started(w);
        w.soft_nl();
        w.nl();
        wr!(w; "void ", class, "::restoreOldValues()\n{\n\n}");
        w.soft_nl();
        wr!(w; "void ", class, "::restoreNewValues()\n{\n\n}");
        w.soft_nl();
        w.nl();
        wr!(w; "int ", class, "::getDimTimeEvent() const\n{\n  return _dimTimeEvent;\n}");
        w.soft_nl();
        wr!(w; "std::pair<double,double>* ", class, "::getTimeEventData() const\n{\n  return _timeEventData;\n}");
        w.soft_nl();
        self.time_event(w)?;
        w.soft_nl();
        w.nl();
        wr!(w; "bool ", class, "::isODE()\n{\n");
        w.indent(2, |w| wr!(w; "return ", sc.modelInfo.varInfo.numStateVars, ">0 ;\n"));
        w.lit("}");
        w.soft_nl();
        wr!(w; "int ", class, "::getDimZeroFunc()\n{\n  return _dimZeroFunc;\n}\nint ", class, "::getDimClock()\n{\n  return _dimClock;\n}");
        w.soft_nl();
        w.nl();
        self.get_condition(w)?;
        w.soft_nl();
        w.nl();
        wr!(w; "void ", class, "::saveAll()\n{\n     getSimVars()->savePreVariables();\n}");
        w.soft_nl();
        w.nl();
        self.labeled_dae(w)?;
        w.soft_nl();
        self.give_variables(w)?;
        w.soft_nl();
        w.nl();
        w.put(&member_init);
        w.soft_nl();
        w.put(&const_init);
        w.soft_nl();
        w.put(&self.funcs);
        Ok(out.into_string())
    }

    fn constructor_content(&self, w: &mut W) -> Result<()> {
        let sc = self.sc;
        let vi = &sc.modelInfo.varInfo;
        let [real, int, boolean, string, _] = self.var_counts();
        w.lit(concat!(
            "initConstVals();\n",
            "initStateVars();\n",
            "initDerivativeVars();\n",
            "initAlgVars();\n",
            "initDiscreteAlgVars();\n",
            "initIntAlgVars();\n",
            "initBoolAlgVars();\n",
            "initStringAlgVars();\n",
            "initParameterRealVars();\n",
            "initParameterIntVars();\n",
            "initParameterBoolVars();\n",
            "initParameterStringVars();\n",
            "initAliasRealVars();\n",
            "initAliasIntVars();\n",
            "initAliasBoolVars();\n",
            "initAliasStringVars();\n",
            "\n",
            "//Number of equations\n"
        ));
        match &sc.daeModeData {
            Some(dae) => {
                let n = dae.algebraicVars.len();
                wr!(w; "_dimContinuousStates = ", vi.numStateVars, ";\n_dimAE = ", n, ";\n_dimRHS =  ", vi.numStateVars + n);
            }
            None => wr!(w; "_dimContinuousStates = ", vi.numStateVars, ";\n_dimRHS =  ", vi.numStateVars),
        }
        wr!(w; ";\n_dimBoolean = ", boolean, ";\n_dimInteger = ", int, ";\n_dimString = ", string, ";\n_dimReal = ", real, ";");
        w.soft_nl();
        let clocks = U::getSubPartitions(sc.clockedPartitions.clone())?.len();
        wr!(w; "_dimZeroFunc = ", zero_cross_length(sc), ";\n_dimClock = ", clocks,
        ";\n// simplified treatment of clocks in model as time events\n_dimTimeEvent = ", time_event_length(sc), concat!(
            "  + _dimClock;\n",
            "_timeEventData = (std::pair<double,double>*)calloc(_dimTimeEvent, sizeof(std::pair<double,double>));\n",
            "_currTimeEvents = (double*)malloc(_dimTimeEvent*sizeof(double));\n",
            "\n",
            "//Number of residues\n",
            " _event_handling= shared_ptr<EventHandling>(new EventHandling());\n"
        ));
        if measure()? {
            let n = U::getMaxSimEqSystemIndex(sc)?;
            let path = dot_path(&sc.modelInfo.name);
            wr!(w; "#ifdef MEASURETIME_PROFILEBLOCKS\nmeasureTimeProfileBlocksArray = new std::vector<MeasureTimeData*>(size_t(", n,
            "), NULL);\nfor(int i = 0; i < ", n, concat!(
                "; i++)\n",
                "{\n",
                "    ostringstream ss;\n",
                "    ss << (i+1);\n",
                "    (*measureTimeProfileBlocksArray)[i] = new MeasureTimeData(ss.str());\n",
                "}\n",
                "\n",
                "MeasureTime::addResultContentBlock(\""
            ), path, concat!(
                "\",\"profileBlocks\",measureTimeProfileBlocksArray);\n",
                "measuredProfileBlockStartValues = MeasureTime::getZeroValues();\n",
                "measuredProfileBlockEndValues = MeasureTime::getZeroValues();\n",
                "#endif //MEASURETIME_PROFILEBLOCKS\n",
                "\n",
                "#ifdef MEASURETIME_MODELFUNCTIONS\n",
                "measureTimeFunctionsArray = new std::vector<MeasureTimeData*>(size_t(5), NULL); //1 evaluateODE ; 2 evaluateAll; 3 writeOutput; 4 handleTimeEvents; 5 evaluateZeroFuncs\n",
                "MeasureTime::addResultContentBlock(\""
            ), path, concat!(
                "\",\"functions\",measureTimeFunctionsArray);\n",
                "(*measureTimeFunctionsArray)[0] = new MeasureTimeData(\"evaluateODE\");\n",
                "(*measureTimeFunctionsArray)[1] = new MeasureTimeData(\"evaluateAll\");\n",
                "(*measureTimeFunctionsArray)[2] = new MeasureTimeData(\"writeOutput\");\n",
                "(*measureTimeFunctionsArray)[3] = new MeasureTimeData(\"handleTimeEvents\");\n",
                "(*measureTimeFunctionsArray)[4] = new MeasureTimeData(\"evaluateZeroFuncs\");\n",
                "\n",
                "measuredFunctionStartValues = MeasureTime::getZeroValues();\n",
                "measuredFunctionEndValues = MeasureTime::getZeroValues();\n",
                "#endif //MEASURETIME_MODELFUNCTIONS"
            ));
        }
        w.soft_nl();
        w.lit("\n  //Initialize the state vector\n  SystemDefaultImplementation::initialize();\n  //Instantiate auxiliary object for event handling functionality\n");
        w.indent(2, |w| {
            wr!(w; "//_event_handling.getCondition =  boost::bind(&", self.class_name(), concat!(
                "::getCondition, this, _1);\n",
                "\n",
                "//Todo: reindex all arrays removed  // arrayReindex(modelInfo,useFlatArrayNotation)\n",
                "\n",
                "_functions = new Functions(_simTime, _initial, _terminate);"
            ));
        });
        Ok(())
    }

    fn simulation_init_file(&mut self) -> Result<W> {
        let sc = self.sc;
        let class = self.class_name().to_string();
        let vars = &sc.modelInfo.vars.stringParamVars;
        let mut calls = W::buffer();
        let mut decl = std::mem::replace(&mut self.decl, W::buffer());
        decl.lit("void initConstVals();");
        let mut w = W::buffer();
        wr!(&mut w; "\n//String parameter ", vars.len());
        w.soft_nl();
        let parts: Vec<Ref<SimVar>> = vars.iter().cloned().collect();
        w.try_iter(parts.chunks(100).enumerate(), "\n", |w, (i, part)| {
            calls.indent(2, |c| {
                wr!(c; "initConstVals_", i, "();");
                c.nl();
            });
            wr!(&mut decl; "void initConstVals_", i, "();");
            decl.nl();
            wr!(w; "void ", class, "::initConstVals_", i, "()\n{\n");
            w.indent(2, |w| -> Result<()> {
                let mut tmp = self.with_buffers("");
                w.try_iter(part.iter(), "\n", |w, v| tmp.init_const_value(w, v))?;
                w.soft_nl();
                Ok(())
            })?;
            w.lit("}");
            Ok(())
        })?;
        self.decl = decl;
        w.soft_nl();
        wr!(&mut w; "\nvoid ", class, "::initConstVals()\n{\n");
        w.indent(2, |w| {
            w.put(&calls);
            w.soft_nl();
        });
        w.lit("}");
        Ok(w)
    }

    fn init_const_value(&mut self, w: &mut W, v: &SimVar) -> Result<()> {
        if !v.numArrayElement.is_empty() {
            return Ok(());
        }
        match &v.initialValue {
            Some(e) => {
                let mut pre = W::buffer();
                let mut decls = W::buffer();
                let value = self.exp(e, &OTHER, &mut pre, &mut decls)?;
                w.put(&decls);
                w.soft_nl();
                w.put(&pre);
                w.soft_nl();
                wr!(w; self.cref(&v.name), " = ", value, ";");
            }
            None => {
                let value = if let DAE::Type::T_STRING { .. } = &*v.type_ {
                    " = \"\";"
                } else {
                    " = 0;"
                };
                wr!(w; self.cref(&v.name), value);
            }
        }
        Ok(())
    }

    fn default_implementation_code(&mut self, w: &mut W) -> Result<()> {
        let sc = self.sc;
        let class = self.class_name().to_string();
        let residues = U::getNumContinuousEquations(&sc.allEquations, sc.modelInfo.varInfo.numStateVars);
        wr!(w; "// Release instance\nvoid ", class, concat!(
            "::destroy()\n",
            "{\n",
            "  delete this;\n",
            "}\n",
            "\n",
            "// Computes the conditions of time event samplers for the current time\n",
            "double "
        ), class, concat!(
            "::computeNextTimeEvents(double currTime)\n",
            "{\n",
            "  return SystemDefaultImplementation::computeNextTimeEvents(currTime, getTimeEventData());\n",
            "}\n",
            "\n",
            "// Provide number (dimension) of right hand sides (equations and/or residuals) according to the index\n",
            "int "
        ), class, "::getDimRHS() const\n{\n if(_callType & IContinuous::RANKING)\n  {\n");
        w.indent(
            2,
            |w| wr!(w; "return ", residues, ";\n}\nelse\nreturn(SystemDefaultImplementation::getDimRHS());\n"),
        );
        wr!(w; "}\n\nvoid ", class, "::getNominalStates(double* z)\n{\n");
        w.indent(2, |w| -> Result<()> {
            self.nominal_state_values(w)?;
            w.soft_nl();
            Ok(())
        })?;
        w.lit("}\n\n");
        if U::hasResizableVars(&sc.modelInfo) {
            self.resize_variables_function(w)?;
        }
        w.soft_nl();
        w.lit("\n// Set variables with given index to the system\n");
        w.indent(1, |w| {
            wr!(w; "void ", class, "::setRealStartValue(double& var,double val)\n{\n  SystemDefaultImplementation::setRealStartValue(var, val);\n}\n\nvoid ",
                class, "::setBoolStartValue(bool& var,bool val)\n{\n  SystemDefaultImplementation::setBoolStartValue(var, val);\n}\n\nvoid ", class,
                "::setIntStartValue(int& var,int val)\n{\n  SystemDefaultImplementation::setIntStartValue(var, val);\n}\n\nvoid ", class,
                "::setStringStartValue(string& var,string val)\n{\n  SystemDefaultImplementation::setStringStartValue(var, val);\n}\n\n");
        });
        wr!(w; "// Provide the right hand side\nvoid ", class, "::getRHS(double* f)\n{\n");
        w.indent(2, |w| -> Result<()> {
            if flag(&Flags::WRITE_TO_BUFFER)? {
                w.lit("if(_callType & IContinuous::RANKING)\n{\n\n");
                w.indent(2, |w| -> Result<()> {
                    w.iter(sc.allEquations.iter(), "\n", |w, eq| {
                        super::model::write_output_algloop(w, eq)
                    });
                    w.soft_nl();
                    w.lit("double residues [] = {");
                    w.try_iter(sc.allEquations.iter(), ",", |w, eq| self.write_output_residual(w, eq))?;
                    wr!(w; "};\nfor(int i=0;i<", residues, ";i++) *(f+i) = residues[i];\n");
                    Ok(())
                })?;
                w.lit("}\nelse SystemDefaultImplementation::getRHS(f);");
            } else {
                w.lit("  SystemDefaultImplementation::getRHS(f);");
            }
            w.soft_nl();
            Ok(())
        })?;
        wr!(w; "}\n\nbool ", class, "::isStepEvent()\n{\n throw ModelicaSimulationError(MODEL_EQ_SYSTEM,\"isStepEvent is not yet implemented\");\n}\nvoid ", class,
            "::setTerminal(bool terminal)\n{\n  _terminal=terminal;\n}\nbool ", class, "::terminal()\n{\n  return _terminal;\n}\nbool ", class,
            "::isAlgebraic()\n{\n  return false; // Indexreduction is enabled\n}\nbool ", class,
            "::provideSymbolicJacobian()\n{\n  throw ModelicaSimulationError(MODEL_EQ_SYSTEM,\"provideSymbolicJacobian is not yet implemented\");\n}\nvoid ",
            class, "::handleEvent(const bool* events)\n{\n");
        w.lit("}");
        Ok(())
    }

    fn nominal_state_values(&mut self, w: &mut W) -> Result<()> {
        let sc = self.sc;
        let mut vars = W::buffer();
        vars.try_iter(sc.modelInfo.vars.stateVars.iter(), "\n", |w, sv| {
            let mut pre = W::buffer();
            let mut decls = W::buffer();
            if let DAE::Type::T_ARRAY { .. } = &*sv.type_ {
                let (name, _) = self.arraycref2(&sv.name);
                let value = match &sv.nominalValue {
                    Some(val) => {
                        let v = self.exp(val, &OTHER, &mut pre, &mut decls)?;
                        if Expression::isArrayType(&Expression::r#typeof(val.clone())?) {
                            format!("({v}).getData()[_i]")
                        } else {
                            v
                        }
                    }
                    None => "1.0".into(),
                };
                w.lit("{\n");
                w.indent(2, |w| {
                    w.put(&decls);
                    w.soft_nl();
                    w.put(&pre);
                    w.soft_nl();
                    wr!(w; "double* zv = z + (", name, ".getData() - __z);\nfor (size_t _i = 0; _i < ", name, ".getNumElems(); _i++)\n");
                    w.indent(2, |w| wr!(w; "zv[_i] = ", value, ";\n"));
                });
                w.lit("}");
            } else if let Some(val) = &sv.nominalValue {
                let value = self.exp(val, &OTHER, &mut pre, &mut decls)?;
                w.put(&decls);
                w.soft_nl();
                w.put(&pre);
                w.soft_nl();
                wr!(w; "z[", sv.index, "] = ", value, ";");
            } else {
                wr!(w; "z[", sv.index, "] = 1.0;");
            }
            Ok(())
        })?;
        w.put(&vars);
        Ok(())
    }

    fn check_for_discrete_events(&self, w: &mut W) {
        let mut vars = W::buffer();
        vars.iter(self.sc.discreteModelVars.iter(), "\n", |w, cr| {
            if let DAE::ComponentRef::CREF_QUAL { .. } | DAE::ComponentRef::CREF_IDENT { .. } = &**cr {
                wr!(w; "if (_discrete_events->changeDiscreteVar(", self.cref(cr), ")) {  return true; }");
            }
        });
        wr!(w; "bool ", self.class_name(), "::checkForDiscreteEvents()\n{\n");
        w.indent(2, |w| {
            w.put(&vars);
            w.soft_nl();
            w.lit("return false;\n");
        });
        w.lit("}");
    }

    fn zero_func(&mut self, w: &mut W) -> Result<()> {
        let sc = self.sc;
        let mut decls = W::buffer();
        let mut pre = W::buffer();
        let mut code = W::buffer();
        code.try_iter_empty(sc.zeroCrossings.iter().enumerate(), "\n", |w, (i, zc)| {
            self.zero_func3(w, i, &zc.relation_, &mut decls, &mut pre)
        })?;
        wr!(w; "void ", self.class_name(), "::getZeroFunc(double* f)\n{\n");
        w.indent(2, |w| {
            w.put(&decls);
            w.soft_nl();
            w.put(&pre);
            w.soft_nl();
            w.put(&code);
            w.soft_nl();
            w.lit("\n\n");
        });
        w.lit("}");
        Ok(())
    }

    fn zero_func3(&mut self, w: &mut W, i: usize, relation: &Ref<DAE::Exp>, decls: &mut W, pre: &mut W) -> Result<()> {
        use DAE::Exp as E;
        use DAE::Operator as O;
        match &**relation {
            E::RELATION {
                exp1,
                operator,
                exp2,
                index,
                ..
            } => {
                let e1 = self.exp(exp1, &OTHER, pre, decls)?;
                let e2 = self.exp(exp2, &OTHER, pre, decls)?;
                let sp = match operator {
                    O::LESS { .. } => Some(("=(", true)),
                    O::LESSEQ { .. } => Some((" = (", true)),
                    O::GREATER { .. } | O::GREATEREQ { .. } => Some((" = (", false)),
                    _ => None,
                };
                if let Some((assign, less)) = sp {
                    let lower = format!("{e1} - _zeroTol - {e2});");
                    let upper = format!("{e2} - {e1} - _zeroTol);");
                    let (a, b) = if less { (lower, upper) } else { (upper, lower) };
                    wr!(w; "if(_conditions[", *index, "])\n");
                    w.indent(4, |w| wr!(w; "f[", i, "]", assign, a, "\n"));
                    w.lit("else\n");
                    w.indent(4, |w| wr!(w; "f[", i, "]", assign, b));
                    return Ok(());
                }
                match operator {
                    O::EQUAL { ty } if matches!(&**ty, DAE::Type::T_INTEGER { .. }) => {
                        wr!(w; "f[", i, "] = std::abs(", e2, " - ", e1, ");");
                    }
                    O::EQUAL { ty } if matches!(&**ty, DAE::Type::T_REAL { .. }) => {
                        wr!(w; "f[", i, "] = std::abs(", e2, " - _zeroTol - ", e1, ");");
                    }
                    _ => return unsupported(format!("the zero crossing relation {} at {i}", exp_str(relation)?)),
                }
            }
            E::CALL { path, expLst, .. }
                if matches!(&**path, openmodelica_ast::Absyn::Path::IDENT { name } if name == "sample")
                    && expLst.len() == 3 =>
            {
                wr!(w; "//sample for ", i);
            }
            _ => return unsupported(format!("the zero crossing {} at {i}", exp_str(relation)?)),
        }
        Ok(())
    }

    fn step_completed(&mut self, w: &mut W) -> Result<()> {
        let sc = self.sc;
        let mut save = W::buffer();
        save.iter(
            sc.allEquations.iter().chain(sc.initialEquations.iter()),
            "\n",
            |w, eq| step_completed3(w, eq),
        );
        let store = self.store_delay()?;
        let mut names = W::buffer();
        names.iter(sc.modelInfo.vars.outputVars.iter(), "\n", |w, v| {
            let c = self.cref(&v.name);
            wr!(w; "dynamic_cast<SimDouble*>( _simObjects->getSimData(_modelName)->Get(\"", c, "\"))->getValue() = ", c, ";");
        });
        let mut bounds = W::buffer();
        bounds.lit("#if defined(__TRICORE__)\n");
        bounds.indent(4, |w| {
            w.put(&names);
            w.soft_nl();
        });
        bounds.lit("#endif");
        wr!(w; "bool ", self.class_name(), "::stepCompleted(double time)\n{\n\n");
        w.put(&store);
        w.soft_nl();
        let mut s2 = W::buffer();
        s2.put(&save);
        w.put(&s2);
        w.soft_nl();
        w.put(&bounds);
        w.soft_nl();
        w.lit("\nsaveAll();\nreturn _terminate;\n}");
        Ok(())
    }

    fn store_delay(&mut self) -> Result<W> {
        let delayed = &self.sc.delayedExps;
        let mut decls = W::buffer();
        let mut parts = W::buffer();
        for (id, (e, _, _)) in delayed.delayedExps.iter() {
            let mut pre = W::buffer();
            let e = self.exp(e, &NON_DISCRETE, &mut pre, &mut decls)?;
            parts.nl();
            parts.indent(1, |w| {
                w.put(&pre);
                w.soft_nl();
                w.indent(1, |w| {
                    wr!(w; "storeDelay(", *id, ", ", e, ",time);");
                    w.nl();
                });
            });
        }
        let mut loops = W::buffer();
        loops.try_iter(delayed.delayedLoops.iter(), "\n", |w, (idx, (e, _, _), iters)| {
            let mut iter_exp = W::buffer();
            let mut pre = W::buffer();
            let mut head = W::buffer();
            head.try_iter(iters.iter(), "\n", |w, it| {
                self.for_iterator(w, it, &NON_DISCRETE, &mut iter_exp, &mut decls)
            })?;
            let id = self.exp(idx, &NON_DISCRETE, &mut pre, &mut decls)?;
            let e = self.exp(e, &NON_DISCRETE, &mut pre, &mut decls)?;
            w.put(&iter_exp);
            w.soft_nl();
            w.put(&head);
            w.soft_nl();
            w.put(&pre);
            w.soft_nl();
            wr!(w; "storeDelay(", id, ", ", e, ", time);\n");
            w.iter(iters.iter(), "\n", |w, _| w.lit("}"));
            Ok(())
        })?;
        let mut out = W::buffer();
        out.nl();
        out.indent(2, |w| {
            w.put(&decls);
            w.soft_nl();
            w.lit("storeTime(time);\n");
            w.put(&parts);
            w.soft_nl();
            w.put(&loops);
        });
        Ok(out)
    }

    fn step_started(&self, w: &mut W) {
        let mut names = W::buffer();
        names.iter(self.sc.modelInfo.vars.inputVars.iter(), "\n", |w, v| {
            let c = self.cref(&v.name);
            wr!(w; c, " = dynamic_cast<SimDouble*>(_simObjects->getSimData(_modelName)->Get(\"", c, "\"))->getValue();");
        });
        let mut bounds = W::buffer();
        bounds.lit("#if defined(__TRICORE__)\n");
        bounds.indent(4, |w| {
            w.put(&names);
            w.soft_nl();
        });
        bounds.lit("#endif");
        wr!(w; "bool ", self.class_name(), "::stepStarted(double time)\n{\n");
        w.put(&bounds);
        w.soft_nl();
        w.lit("\nreturn true;\n}");
    }

    fn time_event(&mut self, w: &mut W) -> Result<()> {
        let sc = self.sc;
        let mut decls = W::buffer();
        wr!(w; "void ", self.class_name(), "::initTimeEventData()\n{\n");
        w.indent(2, |w| -> Result<()> {
            let mut k = 0;
            w.try_iter(sc.timeEvents.iter(), "\n\n", |w, te| {
                if let BackendDAE::TimeEvent::SAMPLE_TIME_EVENT {
                    startExp, intervalExp, ..
                } = te
                {
                    let mut pre = W::buffer();
                    let e1 = self.exp(startExp, &OTHER, &mut pre, &mut decls)?;
                    let e2 = self.exp(intervalExp, &OTHER, &mut pre, &mut decls)?;
                    w.put(&pre);
                    w.soft_nl();
                    wr!(w; "_timeEventData[", k, "] = std::make_pair(", e1, ", ", e2, ");");
                    k += 1;
                }
                Ok(())
            })?;
            w.soft_nl();
            w.lit(concat!(
                " // simplified treatment of clocks in model as time events\n",
                "for (int i = 0; i < _dimClock; i++)\n",
                "{\n",
                "  _timeEventData[_dimTimeEvent-_dimClock+i] = std::make_pair(_clockShift[i] * _clockInterval[i], _clockInterval[i]);\n",
                "}\n"
            ));
            Ok(())
        })?;
        w.lit("}");
        Ok(())
    }

    fn get_condition(&mut self, w: &mut W) -> Result<()> {
        let sc = self.sc;
        let mut decls = W::buffer();
        let mut code = W::buffer();
        code.try_iter_empty(sc.zeroCrossings.iter(), "\n", |w, zc| {
            let DAE::Exp::RELATION {
                exp1,
                operator,
                exp2,
                index,
                ..
            } = &*zc.relation_
            else {
                return Ok(());
            };
            let mut pre = W::buffer();
            let e1 = self.exp(exp1, &OTHER, &mut pre, &mut decls)?;
            let op = zero_crossing_op(operator);
            let e2 = self.exp(exp2, &OTHER, &mut pre, &mut decls)?;
            let res = temp_decl("bool", &mut decls);
            wr!(w; "case ", *index, ":\n{\n   if(_callType & IContinuous::DISCRETE)\n   {\n");
            w.indent(7, |w| {
                w.put(&pre);
                w.soft_nl();
                wr!(w; res, "=(", e1, op, e2, ");\n_conditions[", *index, "]=", res, ";\nreturn ", res, ";\n");
            });
            w.lit("   }\n   else\n");
            w.indent(7, |w| wr!(w; "return _conditions[", *index, "];\n"));
            w.lit("}");
            Ok(())
        })?;
        wr!(w; "bool ", self.class_name(), "::getCondition(unsigned int index)\n{\n");
        if sc.zeroCrossings.is_empty() {
            w.lit("  return false;\n}");
            return Ok(());
        }
        w.indent(2, |w| {
            w.put(&decls);
            w.soft_nl();
            w.lit("switch(index)\n{\n");
            w.indent(2, |w| {
                w.put(&code);
                w.soft_nl();
                w.lit("default:\n{\n  string error = string(\"Wrong condition index \") + to_string(index);\n  throw ModelicaSimulationError(EVENT_HANDLING, error);\n}\n");
            });
            w.lit("};\n");
        });
        w.lit("}");
        Ok(())
    }

    fn labeled_dae(&self, w: &mut W) -> Result<()> {
        if !flag(&Flags::WRITE_TO_BUFFER)? {
            return Ok(());
        }
        let mi = &self.sc.modelInfo;
        let class = self.class_name();
        w.lit("\n\n");
        if mi.labels.is_empty() {
            wr!(w; "label_list_type ", class, "::getLabels()\n{\n   return label_list_type();\n}");
        } else {
            wr!(w; "label_list_type ", class, "::getLabels()\n{\n   label_list_type labels = TUPLE_LIST_OF\n");
            w.indent(3, |w| {
                w.iter(mi.labels.iter().enumerate(), " TUPLE_LIST_SEP ", |w, (k, label)| {
                    wr!(w; k, ",&_", label, "_1_,&_", label, "_2_");
                });
                w.lit(" TUPLE_LIST_END;\nreturn labels;\n");
            });
            w.lit("}");
        }
        w.soft_nl();
        wr!(w; "\nvoid ", class, "::setVariables(const ublas::vector<double>& variables,const ublas::vector<double>& variables2)\n{\n");
        w.indent(3, |w| {
            self.set_variables(w);
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }

    fn set_variables(&self, w: &mut W) {
        let vars = &self.sc.modelInfo.vars;
        let n = self.sc.modelInfo.varInfo.numStateVars;
        let mut states = W::buffer();
        states.iter(
            vars.stateVars.iter().enumerate(),
            "\n",
            |w, (k, v)| wr!(w; "__z[", v.index, "]=variables(", k, ");"),
        );
        let mut algs = W::buffer();
        let mut k = 0;
        algs.iter(vars.algVars.iter(), "\n", |w, v| {
            let mut s = String::new();
            self.push_cref_for_set_variables(&mut s, &v.name);
            if !s.is_empty() {
                wr!(w; s, "=variables(", n, "+", k, "); ");
                k += 1;
            }
        });
        let mut ders = W::buffer();
        ders.iter(
            vars.derivativeVars.iter().enumerate(),
            "\n",
            |w, (k, v)| wr!(w; "__zDot[", v.index, "]=variables2(", k, ");"),
        );
        w.indent(1, |w| w.iter([&states, &algs, &ders], "\n", |w, t| w.put(t)));
    }

    fn give_variables(&self, w: &mut W) -> Result<()> {
        let vars = &self.sc.modelInfo.vars;
        let class = self.class_name();
        let mut set = W::buffer();
        let all = vars
            .stringAlgVars
            .iter()
            .chain(vars.stringParamVars.iter())
            .chain(vars.stringAliasVars.iter());
        set.try_iter(all.enumerate(), "\n", |w, (k, v)| self.set_variables_default(w, v, k))?;
        wr!(w; "\nvoid ", class, concat!(
            "::getReal(double* z)\n",
            "{\n",
            "  const double* real_vars = getSimVars()->getRealVarsVector();\n",
            "  memcpy(z,real_vars,getSimVars()->getDimReal()*sizeof(double));\n",
            "}\n",
            "\n",
            "void "
        ), class, "::setReal(const double* z)\n{\n  getSimVars()->setRealVarsVector(z);\n}\n\nvoid ", class, concat!(
            "::getInteger(int* z)\n",
            "{\n",
            "  const int* int_vars = getSimVars()->getIntVarsVector();\n",
            "  memcpy(z,int_vars,getSimVars()->getDimInt()*sizeof(int));\n",
            "}\n",
            "\n",
            "void "
        ), class, concat!(
            "::getBoolean(bool* z)\n",
            "{\n",
            "  const bool* bool_vars = getSimVars()->getBoolVarsVector();\n",
            "  memcpy(z,bool_vars,getSimVars()->getDimBool()*sizeof(bool));\n",
            "}\n",
            "\n",
            "void "
        ), class, "::getString(string* z)\n{\n}\n\nvoid ", class, "::setInteger(const int* z)\n{\n   getSimVars()->setIntVarsVector(z);\n}\n\nvoid ",
            class, "::setBoolean(const bool* z)\n{\n  getSimVars()->setBoolVarsVector(z);\n}\n\nvoid ", class, "::setString(const string* z)\n{\n");
        w.indent(2, |w| {
            w.put(&set);
            w.soft_nl();
        });
        w.lit("}");
        Ok(())
    }

    fn set_variables_default(&self, w: &mut W, v: &SimVar, k: usize) -> Result<()> {
        let mut description = String::new();
        if !v.comment.is_empty() {
            description = format!("/* \"{}\" */", v.comment);
        }
        let mut name = String::new();
        self.push_cref1(&mut name, &v.name, &OTHER)?;
        match &v.aliasvar {
            AliasVariable::ALIAS { varName } | AliasVariable::NEGATEDALIAS { varName } => {
                let mut alias = String::new();
                self.push_cref1(&mut alias, varName, &OTHER)?;
                let sign = match (&v.aliasvar, &*v.type_) {
                    (AliasVariable::NEGATEDALIAS { .. }, DAE::Type::T_BOOL { .. }) => "!",
                    (AliasVariable::NEGATEDALIAS { .. }, _) => "-",
                    _ => "",
                };
                wr!(w; alias, " = ", sign, "z[", k, "]; ", description);
            }
            AliasVariable::NOALIAS => wr!(w; name, " = z[", k, "]; ", description),
        }
        Ok(())
    }
}

fn forward_declaration(w: &mut W, class: &str, eq: &SimEqSystem) {
    match eq {
        SimEqSystem::SES_LINEAR { lSystem, .. } => wr!(w; "class ", class, "Algloop", lSystem.index, ";"),
        SimEqSystem::SES_NONLINEAR { nlSystem, .. } => wr!(w; "class ", class, "Algloop", nlSystem.index, ";"),
        SimEqSystem::SES_MIXED { cont, .. } => forward_declaration(w, class, cont),
        _ => {}
    }
}

fn solver_variable(w: &mut W, eq: &SimEqSystem) {
    match eq {
        SimEqSystem::SES_LINEAR { lSystem, .. } => {
            w.lit("  shared_ptr<ILinearAlgLoopSolver>\n");
            w.indent(
                5,
                |w| wr!(w; "_algLoopLinearSolver", lSystem.index, ";        ///< Solver for algebraic loop */\n\n"),
            );
        }
        SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
            w.lit(" shared_ptr<INonLinearAlgLoopSolver>\n");
            w.indent(
                5,
                |w| wr!(w; "_algLoopNonLinearSolver", nlSystem.index, ";        ///< Solver for algebraic loop */"),
            );
        }
        _ => {}
    }
}

fn system_variable(w: &mut W, eq: &SimEqSystem) {
    match eq {
        SimEqSystem::SES_LINEAR { lSystem, .. } => {
            w.lit("shared_ptr<ILinearAlgLoop>  //Algloop  which holds equation system\n");
            w.indent(5, |w| wr!(w; "_algLoop", lSystem.index, ";\n\n"));
        }
        SimEqSystem::SES_NONLINEAR { nlSystem, .. } => {
            w.lit("shared_ptr<INonLinearAlgLoop>  //Algloop  which holds equation system\n");
            w.indent(5, |w| wr!(w; "_algLoop", nlSystem.index, ";\n\n\n"));
        }
        SimEqSystem::SES_MIXED { cont, .. } => system_variable(w, cont),
        _ => {}
    }
}

fn system_variables<'a>(w: &mut W, eqs: impl Iterator<Item = &'a Ref<SimEqSystem>>) {
    let mut systems = W::buffer();
    systems.iter(eqs, "\n", |w, eq| system_variable(w, eq));
    w.put(&systems);
    w.soft_nl();
    w.nl();
}

impl Gen<'_> {
    pub(crate) fn simulation_header_file(&self, member_defs: &str) -> Result<String> {
        let sc = self.sc;
        let class = self.class_name();
        let profiling = Flags::getConfigString(Flags::PROFILING_LEVEL.clone())?;
        let parts = U::getSubPartitions(sc.clockedPartitions.clone())?;
        let clocked = U::getClockedEquations(&parts);
        let eqs = || {
            sc.allEquations
                .iter()
                .chain(sc.initialEquations.iter())
                .chain(clocked.iter())
        };
        let mut out = W::with_capacity(1 << 14);
        let w = &mut out;
        w.lit("#pragma once\n#if defined(__TRICORE__)\n  #define BOOST_EXTENSION_SYSTEM_DECL\n  #define BOOST_EXTENSION_EVENTHANDLING_DECL\n#endif\n\n");
        let timer = match profiling.as_str() {
            "none" => "",
            "all_perf" => "papi",
            "all_stat" => "statistic",
            _ => "rdtsc",
        };
        if !timer.is_empty() {
            wr!(w; "#ifdef USE_SCOREP\n  #include <Core/Utils/extension/measure_time_scorep.hpp>\n#else\n  #include <Core/Utils/extension/measure_time_", timer, ".hpp>\n#endif");
        }
        w.soft_nl();
        w.lit("\n#include <Core/System/SystemDefaultImplementation.h>\n\n//Forward declaration to speed-up the compilation process\nclass EventHandling;\nclass DiscreteEvents;\n");
        w.iter(eqs(), "\n", |w, eq| forward_declaration(w, class, eq));
        w.soft_nl();
        wr!(w; "\n/*****************************************************************************\n*\n* Simulation code for ", class,
            " generated by the OpenModelica Compiler.\n* System class ", class,
            " implements the Interface IMixedSystem\n*\n*****************************************************************************/");
        w.soft_nl();

        let mut friends = W::buffer();
        self.friend_algloops(&mut friends, eqs())?;
        let mut solvers = W::buffer();
        if !Flags::getConfigBool(Flags::SINGLE_INSTANCE_AGLSOLVER.clone())? {
            let mut loops = W::buffer();
            loops.nl();
            loops.indent(2, |w| {
                let mut s = W::buffer();
                s.iter(eqs(), "\n", |w, eq| solver_variable(w, eq));
                w.put(&s);
            });
            let mut jac = W::buffer();
            jac.iter(sc.jacobianMatrices.iter(), "", |w, m| {
                w.iter(m.columns.iter(), "\n", |w, c| {
                    w.nl();
                    w.indent(2, |w| {
                        let mut s = W::buffer();
                        s.iter(c.columnEqns.iter(), "\n", |w, eq| solver_variable(w, eq));
                        w.put(&s);
                    });
                });
            });
            solvers.nl();
            solvers.indent(2, |w| {
                w.put(&loops);
                w.soft_nl();
                w.put(&jac);
                w.soft_nl();
                w.lit("\n\n");
            });
        } else {
            solvers.indent(1, |w| {
                if !sc.modelInfo.linearSystems.is_empty() {
                    w.lit("shared_ptr<ILinearAlgLoopSolver>   _algLoopLinearSolver;        ///< Solver for linear algebraic loop */");
                }
                w.soft_nl();
                if !sc.modelInfo.nonLinearSystems.is_empty() {
                    w.lit("shared_ptr<INonLinearAlgLoopSolver>   _algLoopNonLinearSolver;        ///< Solver for nonlinear algebraic loop */");
                }
            });
        }
        let mut systems = W::buffer();
        system_variables(&mut systems, eqs());
        let mut jac_systems = W::buffer();
        jac_systems.iter(sc.jacobianMatrices.iter(), "", |w, m| {
            w.iter(m.columns.iter(), "\n", |w, c| system_variables(w, c.columnEqns.iter()))
        });
        let mut member_funcs = W::buffer();
        Self::equation_member_func_decls(&mut member_funcs, &sc.allEquations, "evaluate")?;
        let mut clocked_funcs = W::buffer();
        clocked_funcs.try_iter(parts.iter().enumerate(), "\n", |w, (i, p)| {
            let i = i + 1;
            wr!(w; "/// Clocked partition ", i);
            w.soft_nl();
            wr!(w; "void evaluateClocked", i, "(const UPDATETYPE command);\n\n\n");
            let mut decls = W::buffer();
            decls.try_iter(p.equations.iter().chain(p.removedEquations.iter()), "\n", |w, eq| {
                Self::equation_member_func_decl(w, eq, "evaluate")
            })?;
            w.put(&decls);
            Ok(())
        })?;
        let vars = &sc.modelInfo.vars;
        let strings = vars.stringAlgVars.len() + vars.stringParamVars.len() + vars.stringAliasVars.len();
        let mut get_strings = W::buffer();
        get_strings.iter(
            0..(strings as usize).div_ceil(100),
            "\n",
            |w, i| wr!(w; "void getString_", i, "(string* z);"),
        );
        let mut aux = W::buffer();
        if let Some(dae) = &sc.daeModeData {
            aux.try_iter(dae.auxiliaryVars.iter(), "\n", |w, v| {
                wr!(w; exp_type_short(&v.type_)?, " ", self.cref(&v.name), ";");
                Ok(())
            })?;
        }

        if profiling != "none" {
            w.lit("#define MEASURETIME_MODELFUNCTIONS");
        }
        w.soft_nl();
        wr!(w; "\nclass ", class, ": public SystemDefaultImplementation\n{\n");
        w.put(&friends);
        w.soft_nl();
        w.lit("public:\n");
        w.indent(4, |w| -> Result<()> {
            w.nl();
            wr!(w; class, "(IGlobalSettings* globalSettings, shared_ptr<ISimObjects> simObjects );\n", class, "(", class, " &instance);\n\nvirtual ~", class,
                "();\n\n");
            w.lit(METHOD_DECLS);
            if flag(&Flags::WRITE_TO_BUFFER)? {
                w.lit(LABEL_DECLS);
            }
            w.soft_nl();
            w.lit(GETTER_DECLS);
            w.soft_nl();
            w.lit("virtual bool getCondition(unsigned int index);\n\nshared_ptr<IAlgLoopSolverFactory> getAlgLoopSolverFactory();\n\n");
            Ok(())
        })?;
        w.lit("protected:\n    //Methods:\n");
        w.indent(4, |w| {
            w.put(&get_strings);
            w.soft_nl();
            w.lit(PROTECTED_DECLS);
            if U::hasResizableVars(&sc.modelInfo) {
                w.lit(concat!(
                    "// resizable arrays: shift of the derivatives with fixed sizes when the number of states changes\n",
                    "int _derShift = 0;\n",
                    "void resizeVariables();\n",
                    "virtual bool getVariableLayout(char type, int ref, int& pos, std::vector<int>& dims) const;"
                ));
            }
            w.soft_nl();
            w.nl();
            w.s(member_defs);
            w.soft_nl();
            w.lit("/*auxiliary DAE variables*/\n");
            w.put(&aux);
            w.soft_nl();
            w.lit("Functions* _functions;\n\nshared_ptr<IPropertyReader> _reader;\nshared_ptr<IAlgLoopSolverFactory> _algLoopSolverFactory;    ///< Factory that provides an appropriate solver\n");
            w.put(&solvers);
            w.soft_nl();
            w.put(&systems);
            w.soft_nl();
            w.put(&jac_systems);
            w.soft_nl();
            if profiling != "none" {
                w.lit(concat!(
                    "#ifdef MEASURETIME_PROFILEBLOCKS\n",
                    "std::vector<MeasureTimeData*> *measureTimeProfileBlocksArray;\n",
                    "MeasureTimeValues *measuredProfileBlockStartValues, *measuredProfileBlockEndValues;\n",
                    "#endif //MEASURETIME_PROFILEBLOCKS\n",
                    "#ifdef MEASURETIME_MODELFUNCTIONS\n",
                    "std::vector<MeasureTimeData*> *measureTimeFunctionsArray;\n",
                    "MeasureTimeValues *measuredFunctionStartValues, *measuredFunctionEndValues;\n",
                    "#endif //MEASURETIME_MODELFUNCTIONS"
                ));
            }
            w.soft_nl();
            w.lit("/// Equations\n");
            w.put(&member_funcs);
            w.soft_nl();
            w.lit("/// Clocked synchronous equations\nvoid evaluateClocked(int index);\n");
            w.put(&clocked_funcs);
            w.soft_nl();
            w.lit("/*Additional member functions*/\n");
            w.put(&self.decl);
            w.soft_nl();
        });
        w.lit("};");
        Ok(out.into_string())
    }
}

const METHOD_DECLS: &str = "/// Releases the Modelica System\nvirtual void destroy();\n/// Provide number (dimension) of variables according to the index\n// Provide number (dimension) of right hand sides (equations and/or residuals)\nvirtual int getDimRHS()const;\n\nvirtual void setRealStartValue(double& var,double val);\nvirtual void setBoolStartValue(bool& var,bool val);\nvirtual void setIntStartValue(int& var,int val);\nvirtual void setStringStartValue(string& var,string val);\n\n//Resets all time events\n\n// Provide variables with given index to the system\nvirtual void getNominalStates(double* z);\n\n// Update transfer behavior of the system of equations according to command given by solver\nvirtual bool evaluateAll(const UPDATETYPE command = IContinuous::UNDEF_UPDATE);\nvirtual void evaluateODE(const UPDATETYPE command = IContinuous::UNDEF_UPDATE);\nvirtual void evaluateZeroFuncs(const UPDATETYPE command = IContinuous::UNDEF_UPDATE);\nvirtual bool evaluateConditions(const UPDATETYPE command);\n\n// Provide the right hand side (according to the index)\nvirtual void getRHS(double* f);\n\n//Provide number (dimension) of zero functions\nvirtual int getDimZeroFunc();\n//Provide number (dimension) of zero functions\nvirtual int getDimClock();\n//Provides current values of root/zero functions\nvirtual void getZeroFunc(double* f);\nvirtual void setConditions(bool* c);\nvirtual void getConditions(bool* c);\nvirtual void getClockConditions(bool* c);\n\n//Called to handle an event\nvirtual void handleEvent(const bool* events);\n//Checks if a discrete variable has changed and triggers an event\nvirtual bool checkForDiscreteEvents();\nvirtual bool isStepEvent();\n//sets the terminal status\nvirtual void setTerminal(bool);\n//returns the terminal status\nvirtual bool terminal();\n\n\n\n// M is regular\nvirtual bool isODE();\n// M is singular\nvirtual bool isAlgebraic();\n\nvirtual int getDimTimeEvent() const;\nvirtual std::pair<double,double>* getTimeEventData() const;\nvirtual double computeNextTimeEvents(double currTime);\n//initializes the definition of time event samplers (i.e. starttime and frequency)\nvirtual void initTimeEventData();\n\n// System is able to provide the Jacobian symbolically\nvirtual bool provideSymbolicJacobian();\n\nvirtual void restoreOldValues();\nvirtual void restoreNewValues();\nvirtual bool stepCompleted(double time);\nvirtual bool stepStarted(double time);\n\n";
const LABEL_DECLS: &str = "// Returns labels for a labeled DAE\nvirtual label_list_type getLabels();\n// Sets all algebraic and state varibales for current time\nvirtual void setVariables(const ublas::vector<double>& variables, const ublas::vector<double>& variables2);";
const GETTER_DECLS: &str = "\n/// Provide boolean variables\nvirtual void getBoolean(bool* z);\n/// Provide integer variables\nvirtual void getInteger(int* z);\n/// Provide real variables\nvirtual void getReal(double* z);\n/// Provide real variables\nvirtual void getString(std::string* z);\n/// Provide boolean variables\nvirtual void setBoolean(const bool* z);\n/// Provide integer variables\nvirtual void setInteger(const int* z);\n/// Provide real variables\nvirtual void setReal(const double* z);\n/// Provide real variables\nvirtual void setString(const std::string* z);";
const PROTECTED_DECLS: &str = "bool isConsistent();\n\n//Saves all variables before an event is handled, is needed for the pre, edge and change operator\nvoid saveAll();\n\nvoid initStateVars();\nvoid initDerivativeVars();\nvoid initAlgVars();\nvoid initDiscreteAlgVars();\nvoid initIntAlgVars();\nvoid initBoolAlgVars();\nvoid initStringAlgVars();\nvoid initParameterRealVars();\nvoid initParameterIntVars();\nvoid initParameterBoolVars();\nvoid initParameterStringVars();\nvoid initAliasRealVars();\nvoid initAliasIntVars();\nvoid initAliasBoolVars();\nvoid initAliasStringVars();\n\nvoid deleteObjects();\n\n//Variables:\nshared_ptr<EventHandling> _event_handling;\nshared_ptr<DiscreteEvents> _discrete_events;\nbool _state_var_reinitialized;\n\n//pointer to simVars-array to speedup simulation and compile time\ndouble* _pointerToRealVars;\nint* _pointerToIntVars;\nbool* _pointerToBoolVars;\nstring* _pointerToStringVars;\n";

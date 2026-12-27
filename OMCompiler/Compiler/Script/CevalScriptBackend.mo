/*
 * This file is part of OpenModelica.
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC),
 * c/o Linköpings universitet, Department of Computer and Information Science,
 * SE-58183 Linköping, Sweden.
 *
 * All rights reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF AGPL VERSION 3 LICENSE OR
 * THIS OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8.
 * ANY USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES
 * RECIPIENT'S ACCEPTANCE OF THE OSMC PUBLIC LICENSE OR THE GNU AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium)
 * Public License (OSMC-PL) are obtained from OSMC, either from the above
 * address, from the URLs:
 * http://www.openmodelica.org or
 * https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica,
 * and in the OpenModelica distribution.
 *
 * GNU AGPL version 3 is obtained from:
 * https://www.gnu.org/licenses/licenses.html#GPL
 *
 * This program is distributed WITHOUT ANY WARRANTY; without
 * even the implied warranty of MERCHANTABILITY or FITNESS
 * FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY SET FORTH
 * IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF OSMC-PL.
 *
 * See the full OSMC Public License conditions for more details.
 *
 */

encapsulated package CevalScriptBackend
"
  This module handles constant propagation of expressions for scripting
  functions. This module contains the parts not needed for the
  bootstrapping.
"

// public imports
import Absyn;
import ProgramUtil;
import AbsynUtil;
import AbsynJLDumpTpl;
import BackendDAE;
import Ceval;
import DAE;
import FCore;
import Interactive;
import InteractiveTypes;
import Interactive.Access;
import InteractiveUtil;
import Values;
import SimCode;

// protected imports
protected
import AbsynToSCode;
import Autoconf;
import BackendDAECreate;
import BackendDAEOptimize;
import BackendDAEUtil;
import Binding;
import BlockCallRewrite;
import CevalScript;
import CodegenWasmJit;
import CodegenWasmJitFunctions;
import CheckModel;
import ClassInf;
import ClockIndexes;
import CodegenFMU;
import Config;
import Conversion;
import DAEDump;
import DAEUtil;
import Debug;
import ContainerImage;
import Dump;
import Error;
import ErrorExt;
import ExecStat;
import Expression;
import ExpressionBasics;
import FBuiltin;
import FGraph;
import Figaro;
import FindZeroCrossings;
import FInst;
import Flags;
import FlagsUtil;
import FlatModel = NFFlatModel;
import FMI;
import FMIExt;
import FunctionTree = NFFlatten.FunctionTree;
import GCExt;
import GlobalScript;
import Graph;
import InnerOuter;
import Inst;
import List;
import Lookup;
import ModelicaDiff;
import NFApi;
import NFCheckModel;
import NFClassDiagram;
import NFConvertDAE;
import NFDefUseChains;
import NFFlatModel;
import NFFlatten;
import NFInst;
import NFRestriction;
import NFScriptVariables;
import NFSCodeEnv;
import NFSCodeFlatten;
import NFSCodeLookup;
import NFUsedElements;
import Obfuscate;
import OMGraphics;
import PackageManagement;
import Parser;
import Print;
import ProbeTree;
import Refactor;
import ReverseLookup;
import RewriteRules;
import SCode;
import SCodeDump;
import SCodeUtil;
import SemanticVersion;
import Settings;
import SimCodeMain;
import SimCodeFunction;
import SimCodeFunctionUtil;
import SimCodeUtil;
import StateMachineFlatten;
import SimulationResults;
import StringUtil;
import SymbolTable;
import System;
import TaskGraphResults;
import TotalModelDebug;
import Tpl;
import Types;
import Uncertainties;
import UnitConversion;
import UnitParserExt;
import UnorderedSet;
import Unzip;
import Util;
import ValuesDump;
import ValuesMake;
import ValuesUtil;
import XMLDump;

protected constant DAE.Type simulationResultType_rtest = DAE.T_COMPLEX(ClassInf.RECORD(Absyn.IDENT("SimulationResult")),{
  DAE.TYPES_VAR("resultFile",DAE.dummyAttrVar,DAE.T_STRING_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("simulationOptions",DAE.dummyAttrVar,DAE.T_STRING_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("messages",DAE.dummyAttrVar,DAE.T_STRING_DEFAULT,DAE.UNBOUND(),false,NONE())
  },NONE());

protected constant DAE.Type simulationResultType_full = DAE.T_COMPLEX(ClassInf.RECORD(Absyn.IDENT("SimulationResult")),{
  DAE.TYPES_VAR("resultFile",DAE.dummyAttrVar,DAE.T_STRING_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("simulationOptions",DAE.dummyAttrVar,DAE.T_STRING_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("messages",DAE.dummyAttrVar,DAE.T_STRING_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("timeFrontend",DAE.dummyAttrVar,DAE.T_REAL_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("timeBackend",DAE.dummyAttrVar,DAE.T_REAL_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("timeSimCode",DAE.dummyAttrVar,DAE.T_REAL_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("timeTemplates",DAE.dummyAttrVar,DAE.T_REAL_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("timeCompile",DAE.dummyAttrVar,DAE.T_REAL_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("timeSimulation",DAE.dummyAttrVar,DAE.T_REAL_DEFAULT,DAE.UNBOUND(),false,NONE()),
  DAE.TYPES_VAR("timeTotal",DAE.dummyAttrVar,DAE.T_REAL_DEFAULT,DAE.UNBOUND(),false,NONE())
  },NONE());

//these are in reversed order than above
protected constant list<tuple<String,Values.Value>> zeroAdditionalSimulationResultValues =
  { ("timeTotal",      Values.REAL(0.0)),
    ("timeSimulation", Values.REAL(0.0)),
    ("timeCompile",    Values.REAL(0.0)),
    ("timeTemplates",  Values.REAL(0.0)),
    ("timeSimCode",    Values.REAL(0.0)),
    ("timeBackend",    Values.REAL(0.0)),
    ("timeFrontend",   Values.REAL(0.0))
  };

// The build-phase times only (reversed order), for paths that skip translate/
// build (resimulateExecutable) but still run the model: createSimulationResult-
// FromcallModelExecutable adds the real timeTotal/timeSimulation, and these keep
// the result a complete SimulationResult record (0.0 for the phases not run)
// instead of a truncated one missing fields.
protected constant list<tuple<String,Values.Value>> zeroBuildPhaseResultValues =
  { ("timeCompile",    Values.REAL(0.0)),
    ("timeTemplates",  Values.REAL(0.0)),
    ("timeSimCode",    Values.REAL(0.0)),
    ("timeBackend",    Values.REAL(0.0)),
    ("timeFrontend",   Values.REAL(0.0))
  };

protected
constant DAE.Exp defaultStartTime         = DAE.RCONST(0.0)      "default startTime";
constant DAE.Exp defaultStopTime          = DAE.RCONST(1.0)       "default stopTime";
constant DAE.Exp defaultNumberOfIntervals = DAE.ICONST(500)       "default numberOfIntervals";
constant DAE.Exp defaultStepSize          = DAE.RCONST(0.002)       "default stepSize";
constant DAE.Exp defaultTolerance         = DAE.RCONST(1e-6)       "default tolerance";
constant DAE.Exp defaultMethod            = DAE.SCONST("auto")           "default method";
constant DAE.Exp defaultFileNamePrefix    = DAE.SCONST("") "default fileNamePrefix";
constant DAE.Exp defaultOptions           = DAE.SCONST("")         "default options";
constant DAE.Exp defaultOutputFormat      = DAE.SCONST("mat")   "default outputFormat";
constant DAE.Exp defaultVariableFilter    = DAE.SCONST(".*") "default variableFilter; does whole string matching, i.e. it becomes ^.*$ in the runtime";
constant DAE.Exp defaultCflags            = DAE.SCONST("")         "default compiler flags";
constant DAE.Exp defaultSimflags          = DAE.SCONST("")       "default simulation flags";

constant InteractiveTypes.SimulationOptions defaultSimulationOptions =
  InteractiveTypes.SIMULATION_OPTIONS(
    defaultStartTime,
    defaultStopTime,
    defaultNumberOfIntervals,
    defaultStepSize,
    defaultTolerance,
    defaultMethod,
    defaultFileNamePrefix,
    defaultOptions,
    defaultOutputFormat,
    defaultVariableFilter,
    defaultCflags,
    defaultSimflags
    ) "default simulation options";

constant list<String> simulationOptionsNames =
  {
    "startTime",
    "stopTime",
    "numberOfIntervals",
    "tolerance",
    "method",
    "fileNamePrefix",
    "options",
    "outputFormat",
    "variableFilter",
    "cflags",
    "simflags"
  } "names of simulation options";

public function getSimulationResultType
  output DAE.Type t;
algorithm
  t := if Testsuite.isRunning() then simulationResultType_rtest else simulationResultType_full;
end getSimulationResultType;

public function createSimulationResult
  input String resultFile;
  input String options;
  input String message;
  input list<tuple<String,Values.Value>> inAddResultValues "additional values in reversed order; expected values see in CevalScript.simulationResultType_full";
  output Values.Value res;
protected
  list<tuple<String,Values.Value>> resultValues;
  list<Values.Value> vals;
  list<String> fields;
  Boolean notest;
algorithm
  resultValues := listReverse(inAddResultValues);
  //TODO: maybe we should test if the fields are the ones in simulationResultType_full
  notest := not Testsuite.isRunning();
  fields := if notest then List.map(resultValues, Util.tuple21) else {};
  vals := if notest then List.map(resultValues, Util.tuple22) else {};
  res := Values.RECORD(Absyn.IDENT("SimulationResult"),
    Values.STRING(resultFile)::Values.STRING(options)::Values.STRING(message)::vals,
    "resultFile"::"simulationOptions"::"messages"::fields,-1);
end createSimulationResult;

public function createSimulationResultFailure
  input String message;
  input String options;
  output Values.Value res;
protected
algorithm
  res := createSimulationResult("", options, message, zeroAdditionalSimulationResultValues);
end createSimulationResultFailure;

protected function currentSimulationResult
  "Returns fileName, or the script variable currentSimulationResult for \"<default>\"."
  input String fileName;
  output String outFileName = fileName;
algorithm
  if fileName == "<default>" then
    try
      Values.STRING(outFileName) := NFScriptVariables.toValue(NFScriptVariables.get("currentSimulationResult"));
    else
      InteractiveTypes.IVAR(value = Values.STRING(outFileName)) :=
        List.getMemberOnTrue("currentSimulationResult", SymbolTable.getVars(), isVariableNamed);
    end try;
  end if;
end currentSimulationResult;

protected function isVariableNamed
  input String name;
  input InteractiveTypes.Variable var;
  output Boolean b = name == var.varIdent;
end isVariableNamed;

public function convertSimulationOptionsToSimCode "converts SimulationOptions to SimCode.SimulationSettings"
  input InteractiveTypes.SimulationOptions opts;
  output SimCode.SimulationSettings settings;
algorithm
  settings := match opts
  local
    Real startTime,stopTime,stepSize,tolerance;
    Integer nIntervals;
    String method,format,varFilter,cflags,options,simflags;

    case InteractiveTypes.SIMULATION_OPTIONS(
      DAE.RCONST(startTime),
      DAE.RCONST(stopTime),
      DAE.ICONST(nIntervals),
      DAE.RCONST(stepSize),
      DAE.RCONST(tolerance),
      DAE.SCONST(method),
      _, /* fileNamePrefix*/
      _, /* options */
      DAE.SCONST(format),
      DAE.SCONST(varFilter),
      DAE.SCONST(cflags),
      DAE.SCONST(simflags)) algorithm
        options := "";

    then SimCode.SIMULATION_SETTINGS(startTime,stopTime,nIntervals,stepSize,tolerance,method,options,format,varFilter,cflags,simflags);
  end match;
end convertSimulationOptionsToSimCode;

public function buildSimulationOptions
"@author: adrpo
  builds a SimulationOptions record from the given input"
  input DAE.Exp startTime "start time, default 0.0";
  input DAE.Exp stopTime "stop time, default 1.0";
  input DAE.Exp numberOfIntervals "number of intervals, default 500";
  input DAE.Exp stepSize "stepSize, default (stopTime-startTime)/numberOfIntervals";
  input DAE.Exp tolerance "tolerance, default 1e-6";
  input DAE.Exp method "method, default 'auto'";
  input DAE.Exp fileNamePrefix "file name prefix, default ''";
  input DAE.Exp options "options, default ''";
  input DAE.Exp outputFormat "output format, default 'plt'";
  input DAE.Exp variableFilter;
  input DAE.Exp cflags;
  input DAE.Exp simflags;
  output InteractiveTypes.SimulationOptions outSimulationOptions;
algorithm
  outSimulationOptions :=
    InteractiveTypes.SIMULATION_OPTIONS(
    startTime,
    stopTime,
    numberOfIntervals,
    stepSize,
    tolerance,
    method,
    fileNamePrefix,
    options,
    outputFormat,
    variableFilter,
    cflags,
    simflags
  );
end buildSimulationOptions;

public function getSimulationOption
"@author: adrpo
  get the value from simulation option"
  input InteractiveTypes.SimulationOptions inSimOpt;
  input String optionName;
  output DAE.Exp outOptionValue;
algorithm
  outOptionValue := match(inSimOpt, optionName)
    local
      DAE.Exp e;
      String name, msg;

    case (InteractiveTypes.SIMULATION_OPTIONS(startTime = e),         "startTime")         then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(stopTime = e),          "stopTime")          then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(numberOfIntervals = e), "numberOfIntervals") then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(stepSize = e),          "stepSize")          then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(tolerance = e),         "tolerance")         then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(method = e),            "method")            then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(fileNamePrefix = e),    "fileNamePrefix")    then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(options = e),           "options")           then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(outputFormat = e),      "outputFormat")      then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(variableFilter = e),    "variableFilter")    then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(cflags = e),            "cflags")            then e;
    case (InteractiveTypes.SIMULATION_OPTIONS(simflags = e),          "simflags")          then e;
    case (_,                                         name)
      algorithm
        msg := "Unknown simulation option: " + name;
        Error.addCompilerWarning(msg);
      then
        fail();
  end match;
end getSimulationOption;

public function buildSimulationOptionsFromModelExperimentAnnotation
"@author: adrpo
  retrieve annotation(experiment(....)) values and build a SimulationOptions object to return"
  input Absyn.Path inModelPath;
  input String inFileNamePrefix;
  input Option<InteractiveTypes.SimulationOptions> defaultOption;
  input Boolean optimization = false "true for optimize(), which defaults to the optimization method";
  output InteractiveTypes.SimulationOptions outSimOpt;
algorithm
  outSimOpt := matchcontinue defaultOption
    local
      InteractiveTypes.SimulationOptions defaults, simOpt;
      String experimentAnnotationStr;
      list<Absyn.NamedArg> named;
      Option<Absyn.Modification> experiment_ann;

    // search inside annotation(experiment(...))
    case _
      algorithm
        loadProgram(inModelPath);
        defaults := Util.getOptionOrDefault(defaultOption, setFileNamePrefixInSimulationOptions(defaultSimulationOptions, inFileNamePrefix, optimization));

        experiment_ann := InteractiveUtil.getInheritedAnnotation(inModelPath, "experiment", SymbolTable.getAbsyn());

        // TODO: Get the values from the modifier directly instead of this mess.
        experimentAnnotationStr := Interactive.getExperimentAnnotationString(experiment_ann);

        // parse the string we get back, either {} or {StopTime=5, Tolerance = 0.10};
        // jump to next case if the annotation is empty
        false := stringEq(experimentAnnotationStr, "{}");

        // get rid of '{' and '}'
        experimentAnnotationStr := System.stringReplace(experimentAnnotationStr, "{", "");
        experimentAnnotationStr := System.stringReplace(experimentAnnotationStr, "}", "");

        GlobalScript.ISTMTS({GlobalScript.IEXP(exp = Absyn.CALL(functionArgs = Absyn.FUNCTIONARGS(_, named)))}, _)
        := Parser.parsestringexp("experiment(" + experimentAnnotationStr + ");\n", "<experiment>");

        simOpt := populateSimulationOptions(defaults, named);
      then
        simOpt;

    // if we fail, just use the defaults
    else
      algorithm
        defaults := setFileNamePrefixInSimulationOptions(defaultSimulationOptions, inFileNamePrefix, optimization);
      then defaults;
  end matchcontinue;
end buildSimulationOptionsFromModelExperimentAnnotation;

public function experimentOptions
  "The experiment of a simulation call or an FMU export: the arguments that are
   given, else the experiment annotation, else the defaults. A given stepSize
   greater than zero sets numberOfIntervals to (stopTime - startTime) / stepSize,
   rounded down. Without it, a given startTime, stopTime or numberOfIntervals
   sets stepSize to (stopTime - startTime) / numberOfIntervals."
  input Absyn.Path className;
  input list<tuple<String, Values.Value>> namedArgs "The given arguments";
  input String fileNamePrefix;
  input Option<InteractiveTypes.SimulationOptions> defaultOptions;
  input Boolean optimization = false;
  output InteractiveTypes.SimulationOptions opts;
protected
  Real step = 0.0;
  Boolean span_given = false;
  Real span;
algorithm
  opts := buildSimulationOptionsFromModelExperimentAnnotation(className, fileNamePrefix, defaultOptions, optimization);

  for arg in namedArgs loop
    () := match arg
      local
        Values.Value v;
      case ("startTime", v)
        algorithm
          opts.startTime := DAE.RCONST(ValuesUtil.valueReal(v));
          span_given := true;
        then ();
      case ("stopTime", v)
        algorithm
          opts.stopTime := DAE.RCONST(ValuesUtil.valueReal(v));
          span_given := true;
        then ();
      case ("numberOfIntervals", v)
        algorithm
          opts.numberOfIntervals := DAE.ICONST(ValuesUtil.valueInteger(v));
          span_given := true;
        then ();
      case ("stepSize", v)
        algorithm
          step := ValuesUtil.valueReal(v);
        then ();
      case ("tolerance", v)
        algorithm
          opts.tolerance := DAE.RCONST(ValuesUtil.valueReal(v));
        then ();
      else ();
    end match;
  end for;

  span := Expression.toReal(opts.stopTime) - Expression.toReal(opts.startTime);
  if step > 0.0 then
    opts.stepSize := DAE.RCONST(step);
    opts.numberOfIntervals := DAE.ICONST(realInt(span / step));
  elseif span_given then
    opts.stepSize := DAE.RCONST(span / max(Expression.toReal(opts.numberOfIntervals), 1.0));
  end if;
end experimentOptions;

public function simulationArguments
  "Returns the arguments of simulate, buildModel and the other simulation calls
   in the order they are declared. Arguments that are not given are taken from
   the experiment annotation, see experimentOptions."
  input Absyn.Path className;
  input list<tuple<String, Values.Value>> namedArgs;
  input String callName;
  input Option<InteractiveTypes.SimulationOptions> defaultOptions = NONE();
  output list<Values.Value> args;
protected
  InteractiveTypes.SimulationOptions opts;
algorithm
  opts := experimentOptions(className, namedArgs,
    AbsynUtil.pathString(AbsynUtil.unqotePathIdents(className)), defaultOptions,
    optimization = callName == "optimize");

  args := ValuesMake.makeCodeTypeName(className) :: listAppend(
    list(ValuesUtil.expValue(getSimulationOption(opts, name)) for name in
      {"startTime", "stopTime", "numberOfIntervals", "tolerance"}),
    list(simulationArgument(name, namedArgs, opts) for name in
      {"method", "fileNamePrefix", "options", "outputFormat", "variableFilter", "cflags", "simflags"}));

  if callName == "simulate" then
    args := List.appendElt(simulationArgumentOrDefault("resimulateExecutable", namedArgs, Values.STRING("")), args);
  end if;
end simulationArguments;

public function declaredSimulationArguments
  "Returns the arguments of simulate and the other simulation calls in the
   order they are declared, with a sentinel for each argument not given."
  input Absyn.Path className;
  input list<tuple<String, Values.Value>> namedArgs;
  input String callName;
  output list<Values.Value> args;
algorithm
  args := ValuesMake.makeCodeTypeName(className) ::
    list(simulationArgumentOrDefault(name, namedArgs, unsetSimulationArgument(name))
         for name in simulationArgumentNames(callName));
end declaredSimulationArguments;

protected function simulationCallArguments
  "Converts the declared arguments of a simulation call to the arguments it is
   evaluated with. Other calls, and argument lists that do not match the
   declaration, are returned unchanged."
  input String callName;
  input list<Values.Value> inArgs;
  output list<Values.Value> args = inArgs;
protected
  Absyn.Path className;
  list<Values.Value> rest;
  list<String> names;
algorithm
  if not listMember(callName, {"simulate", "translateModel", "buildModel", "linearize", "optimize", "moo",
                               "translateAcausalDAE", "buildAcausalDAE", "simulateAcausalDAE"}) then
    return;
  end if;

  names := simulationArgumentNames(callName);
  args := match inArgs
    case Values.CODE(Absyn.C_TYPENAME(className)) :: rest guard listLength(rest) == listLength(names)
      then simulationArguments(className, givenArguments(names, rest), callName);
    else inArgs;
  end match;
end simulationCallArguments;

protected function givenArguments
  "The arguments of a call that are not a sentinel, by name."
  input list<String> names;
  input list<Values.Value> values;
  output list<tuple<String, Values.Value>> given = {};
algorithm
  for arg in List.zip(names, values) loop
    if not isUnsetSimulationArgument(Util.tuple22(arg)) then
      given := arg :: given;
    end if;
  end for;
  given := listReverse(given);
end givenArguments;

protected constant list<String> experimentArgumentNames = {"startTime", "stopTime", "numberOfIntervals", "stepSize", "tolerance"};

protected function simulationArgumentNames
  input String callName;
  output list<String> names = listAppend(experimentArgumentNames,
    {"method", "fileNamePrefix", "options", "outputFormat", "variableFilter", "cflags", "simflags"});
algorithm
  if callName == "simulate" then
    names := List.appendElt("resimulateExecutable", names);
  end if;
end simulationArgumentNames;

protected function unsetSimulationArgument
  input String name;
  output Values.Value value;
algorithm
  value := match name
    case "numberOfIntervals" then Values.INTEGER(-1);
    case "resimulateExecutable" then Values.STRING("");
    case "startTime" then Values.REAL(System.realNaN());
    case "stopTime" then Values.REAL(System.realNaN());
    case "stepSize" then Values.REAL(System.realNaN());
    case "tolerance" then Values.REAL(System.realNaN());
    else Values.STRING("<default>");
  end match;
end unsetSimulationArgument;

protected function isUnsetSimulationArgument
  input Values.Value value;
  output Boolean unset;
algorithm
  unset := match value
    case Values.REAL() then System.realIsNaN(value.real);
    case Values.INTEGER() then value.integer < 0;
    case Values.STRING() then value.string == "<default>";
    else false;
  end match;
end isUnsetSimulationArgument;

protected function simulationArgument
  input String name;
  input list<tuple<String, Values.Value>> namedArgs;
  input InteractiveTypes.SimulationOptions opts;
  output Values.Value value;
algorithm
  value := simulationArgumentOrDefault(name, namedArgs, ValuesUtil.expValue(getSimulationOption(opts, name)));
end simulationArgument;

protected function simulationArgumentOrDefault
  input String name;
  input list<tuple<String, Values.Value>> namedArgs;
  input Values.Value defaultValue;
  output Values.Value value = defaultValue;
algorithm
  for arg in namedArgs loop
    if Util.tuple21(arg) == name then
      value := Util.tuple22(arg);
      return;
    end if;
  end for;
end simulationArgumentOrDefault;

protected function setOptimizationFlags
  "Sets the flags needed to build a dynamic optimization problem (optimize, moo)
   and returns their previous values, to be given to restoreOptimizationFlags."
  output Boolean symbolicLinearization = Flags.getConfigBool(Flags.GENERATE_SYMBOLIC_LINEARIZATION);
  output Integer grammar = Flags.getConfigEnum(Flags.GRAMMAR);
  output Boolean dynOptimization = Flags.getConfigBool(Flags.GENERATE_DYN_OPTIMIZATION_PROBLEM);
algorithm
  FlagsUtil.setConfigBool(Flags.GENERATE_SYMBOLIC_LINEARIZATION, true);
  FlagsUtil.setConfigEnum(Flags.GRAMMAR, Flags.OPTIMICA);
  FlagsUtil.setConfigBool(Flags.GENERATE_DYN_OPTIMIZATION_PROBLEM, true);
end setOptimizationFlags;

protected function restoreOptimizationFlags
  input Boolean symbolicLinearization;
  input Integer grammar;
  input Boolean dynOptimization;
algorithm
  FlagsUtil.setConfigBool(Flags.GENERATE_SYMBOLIC_LINEARIZATION, symbolicLinearization);
  FlagsUtil.setConfigEnum(Flags.GRAMMAR, grammar);
  FlagsUtil.setConfigBool(Flags.GENERATE_DYN_OPTIMIZATION_PROBLEM, dynOptimization);
end restoreOptimizationFlags;

protected function setFileNamePrefixInSimulationOptions
  input  InteractiveTypes.SimulationOptions inSimOpt;
  input  String inFileNamePrefix;
  input  Boolean optimization = false;
  output InteractiveTypes.SimulationOptions outSimOpt;
protected
  DAE.Exp startTime, stopTime, numberOfIntervals, stepSize, tolerance, method, options, outputFormat, variableFilter, cflags, simflags;
  Boolean UseOtimica;
algorithm
  UseOtimica := optimization or Config.acceptOptimicaGrammar() or Flags.getConfigBool(Flags.GENERATE_DYN_OPTIMIZATION_PROBLEM);
  InteractiveTypes.SIMULATION_OPTIONS(startTime, stopTime, numberOfIntervals, stepSize, tolerance, method, _, options, outputFormat, variableFilter, cflags, simflags) := inSimOpt;
  if UseOtimica then
    method := DAE.SCONST("optimization");
  elseif Flags.getConfigBool(Flags.DAE_MODE) and ExpressionBasics.expEqual(method, defaultMethod) then
    method := DAE.SCONST("ida");
  end if;
  numberOfIntervals := if UseOtimica then DAE.ICONST(50) else numberOfIntervals;
  outSimOpt := InteractiveTypes.SIMULATION_OPTIONS(startTime, stopTime, numberOfIntervals, stepSize, tolerance, method, DAE.SCONST(inFileNamePrefix), options, outputFormat, variableFilter, cflags, simflags);
end setFileNamePrefixInSimulationOptions;

protected function getConst
"@author: adrpo
  Tranform a literal Absyn.Exp to DAE.Exp with the given DAE.Type"
  input  Absyn.Exp inAbsynExp;
  input DAE.Type inExpType;
  output DAE.Exp outExp;
algorithm
  outExp := matchcontinue(inAbsynExp, inExpType)
    local
      Integer i;
      Real r;
      Absyn.Exp exp;
      String str;

    case (Absyn.UNARY(Absyn.UMINUS(),exp), _)
      algorithm
        DAE.ICONST(i) := getConst(exp, inExpType);
        i := intNeg(i);
      then
        DAE.ICONST(i);

    case (Absyn.UNARY(Absyn.UMINUS(),exp), _)
      algorithm
        DAE.RCONST(r) := getConst(exp, inExpType);
        r := realNeg(r);
      then
        DAE.RCONST(r);

    case (Absyn.INTEGER(i), DAE.T_INTEGER())  then DAE.ICONST(i);
    case (Absyn.REAL(str),    DAE.T_REAL()) algorithm r := stringReal(str); then DAE.RCONST(r);
    case (Absyn.INTEGER(i), DAE.T_REAL()) algorithm r := intReal(i); then DAE.RCONST(r);

    else
      algorithm
        str := "CevalScript.getConst: experiment annotation contains unsupported expression: " + Dump.printExpStr(inAbsynExp) + " of type " + TypesDump.unparseType(inExpType) + "\n";
        Error.addCompilerError(str);
      then
        fail();
  end matchcontinue;
end getConst;

protected function populateSimulationOptions
  input output InteractiveTypes.SimulationOptions options;
  input list<Absyn.NamedArg> args;
protected
  String name;
  Absyn.Exp value;
  Real interval = 0.0;
algorithm
  for arg in args loop
    Absyn.NAMEDARG(argName = name, argValue = value) := arg;

    () := match name
      case "Tolerance"         algorithm options.tolerance := getConst(value, DAE.T_REAL_DEFAULT);            then ();
      case "StartTime"         algorithm options.startTime := getConst(value, DAE.T_REAL_DEFAULT);            then ();
      case "StopTime"          algorithm options.stopTime := getConst(value, DAE.T_REAL_DEFAULT);             then ();
      case "NumberOfIntervals" algorithm options.numberOfIntervals := getConst(value, DAE.T_INTEGER_DEFAULT); then ();
      case "Interval"          algorithm interval := Expression.toReal(getConst(value, DAE.T_REAL_DEFAULT)); then ();
      else
        algorithm
          if not StringUtil.startsWith(name, "__") then
            Error.addCompilerWarning("Ignoring unknown experiment annotation option: " +
              name + " = " + Dump.printExpStr(value));
          end if;
        then
          ();
    end match;
  end for;

  // Interval needs to be handled last since it depends on the start and stop time.
  if interval > 0.0 then
    options := setSimulationOptionsInterval(options, interval);
  else
    options.stepSize := DAE.RCONST((Expression.toReal(options.stopTime) - Expression.toReal(options.startTime)) /
      intReal(max(Expression.expInt(options.numberOfIntervals), 1)));
  end if;
end populateSimulationOptions;

function setSimulationOptionsInterval
  input output InteractiveTypes.SimulationOptions options;
  input Real interval;
protected
  Real start_time, stop_time;
algorithm
  start_time := Expression.toReal(options.startTime);
  stop_time := Expression.toReal(options.stopTime);
  options.stepSize := DAE.RCONST(interval);
  // Round to nearest integer
  options.numberOfIntervals := DAE.ICONST(realInt((stop_time - start_time) / interval + 0.5));
end setSimulationOptionsInterval;

protected function simOptionsAsString
"@author: adrpo
  Gets the simulation options as string"
  input list<Values.Value> vals;
  output String str;
algorithm
  str := matchcontinue vals
    local
      list<String> simOptsValues;
      list<Values.Value> lst;

    case _::lst
      algorithm
        // build a list with the values
        simOptsValues := List.map(lst, ValuesDump.valString);
        // trim " from strings!
        simOptsValues := List.map2(simOptsValues, System.stringReplace, "\"", "\'");

        str := Util.buildMapStr(simulationOptionsNames, simOptsValues, " = ", ", ");
      then
        str;

    // on failure
    case _::lst
      algorithm
        // build a list with the values
        simOptsValues := List.map(lst, ValuesDump.valString);
        // trim " from strings!
        simOptsValues := List.map2(simOptsValues, System.stringReplace, "\"", "\'");

        str := stringDelimitList(simOptsValues, ", ");
      then
        str;
  end matchcontinue;
end simOptionsAsString;

public function cevalInteractiveFunctions3
"defined in the interactive environment."
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input String inFunctionName;
  input list<Values.Value> inVals;
  input Absyn.Msg msg;
  output FCore.Cache outCache = inCache;
  output Values.Value outValue;
protected
  list<Values.Value> args = simulationCallArguments(inFunctionName, inVals);
algorithm
  outValue := matchcontinue (inFunctionName,args)
    local
      String simflags,s1,s2,s3,s4,s5,str,str1,str2,str3,str4,executable,
             outputFormat_str,initfilename,pd,executableSuffixedExe,sim_call,result_file,filename_1,filename,
             name,errMsg, res,workdir,filenameprefix,compileDir,exeDir, logFile, outputFile,
             strlinearizeTime, modeldescriptionfilename, tmpDir, bom, resimulateExecutable;
      list<Values.Value> vals;
      Absyn.Path path,classpath,className;
      SCode.Program sp;
      Absyn.Program p,pnew;
      Absyn.Class absynClass;
      Absyn.Element elem;
      Absyn.Exp aexp;
      Values.Value ret_val,simValue,v,v1,v2;
      SimCode.SimulationSettings simSettings;
      Integer i,i1,resI;
      Option<Integer> fmiContext, fmiInstance, fmiModelVariablesInstance; /* void* implementation: DO NOT UNBOX THE POINTER AS THAT MIGHT CHANGE IT. Just treat this as an opaque type. */
      Integer fmiLogLevel, direction;
      list<Integer> is;
      list<FMI.TypeDefinitions> fmiTypeDefinitionsList;
      list<FMI.ModelVariables> fmiModelVariablesList;
      FMI.ExperimentAnnotation fmiExperimentAnnotation;
      FMI.Info fmiInfo;
      list<String> strs,strs1,strs2;
      Real timeTotal,timeSimulation,linearizeTime,offset,scaleFactor;
      Boolean bval, b, b1, b2, b3, b4, b5, showProtected, inputConnectors, outputConnectors, sanityCheckFailed, lineEndingIsCRLF;
      Boolean symLinFlag, dynOptFlag;
      Integer grammarFlag;
      list<tuple<String,Values.Value>> resultValues;
      list<Values.Value> cvars;
      list<Absyn.Path> paths;
      list<Absyn.Class> classes;
      list<Absyn.ElementArg> eltargs;
      Absyn.Within within_;
      Boolean dumpExtractionSteps;
      list<Boolean> blst;
      SymbolTable forkedSymbolTable;
      Option<UnorderedMap<String, NFScriptVariables.ScriptValue>> forked_vars;
      SimCode.SimulationSettings simSettings;

    case ("runScriptParallel",{Values.ARRAY(valueLst=vals),Values.INTEGER(i),Values.BOOL(true)})
      algorithm
        strs := List.map(vals,ValuesUtil.extractValueString);
        /* One of the few times we can allow to directly manipulate the symbol table
         * Each thread will get a copy of the symbol table and the results will not
         * be stored in the parent.
         */
        forkedSymbolTable := SymbolTable.get();
        forked_vars := NFScriptVariables.save();
        blst := System.launchParallelTasks(i, List.map1(strs, Util.makeTuple, forkedSymbolTable), Interactive.evaluateFork);
        v := ValuesMake.makeArray(List.map(blst, ValuesMake.makeBoolean));
        SymbolTable.update(forkedSymbolTable);
        NFScriptVariables.restore(forked_vars);
      then
        v;

    case ("runScriptParallel",{Values.ARRAY(valueLst=vals),Values.INTEGER(i),Values.BOOL(false)})
      algorithm
        strs := List.map(vals,ValuesUtil.extractValueString);
        strs := List.map1r(strs, stringAppend, stringAppend(Settings.getInstallationDirectoryPath(),"/bin/omc "));
        is := System.systemCallParallel(strs,i);
      then
        ValuesMake.makeArray(List.map(List.map1(is,intEq,0), ValuesMake.makeBoolean));

    case ("runScriptParallel",{Values.ARRAY(valueLst=vals),_,_})
      then ValuesMake.makeArray(List.fill(Values.BOOL(false), listLength(vals)));

    case ("setClassComment",{Values.CODE(Absyn.C_TYPENAME(path)),Values.STRING(str)})
      algorithm
        (p,b) := Interactive.setClassComment(path, str, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("isShortDefinition", {Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        b := isShortDefinition(path, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("getUsedClassNames",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        (sp, _) := getTotalProgramNF(path);
        paths := Interactive.getSCodeClassNamesRecursive(sp);
      then
        ValuesMake.makeCodeTypeNameArray(paths);

    case ("getUsedClassNames",_)
      then ValuesMake.makeArray({});

    case ("getClassComment",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        elem := InteractiveUtil.getPathedElementInProgram(path, SymbolTable.getAbsyn());
        str := System.unescapedString(getClassElementComment(elem));
      then
        Values.STRING(str);

    case ("getClassComment",{Values.CODE(Absyn.C_TYPENAME(_))})
      then
        Values.STRING("");

    case ("getPackages",{Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT("AllLoadedClasses")))})
      algorithm
        paths := Interactive.getTopPackages(SymbolTable.getAbsyn());
      then
        ValuesMake.makeCodeTypeNameArray(paths);

    case ("getPackages",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        paths := Interactive.getPackagesInPath(path, SymbolTable.getAbsyn());
      then
        ValuesMake.makeCodeTypeNameArray(paths);

    case ("convertUnits",{Values.STRING(str1),Values.STRING(str2)})
      algorithm
        Error.clearMessages() "Clear messages";
        UnitParserExt.initSIUnits();
        (b,scaleFactor,offset) := UnitConversion.convertUnits(str1,str2);
      then
        Values.TUPLE({Values.BOOL(b),Values.REAL(scaleFactor),Values.REAL(offset)});

    case ("convertUnits",{Values.STRING(_),Values.STRING(_)})
      then Values.TUPLE({Values.BOOL(false),Values.REAL(1.0),Values.REAL(0.0)});

    case ("getDerivedUnits",{Values.STRING(str1)})
      algorithm
        Error.clearMessages() "Clear messages";
        UnitParserExt.initSIUnits();
        strs := UnitConversion.derivedUnits(str1);
      then
        ValuesMake.makeArray(List.map(strs, ValuesMake.makeString));

    case ("getDerivedUnits",{Values.STRING(_)})
      then ValuesMake.makeArray({});

    case ("getClassInformation",{Values.CODE(Absyn.C_TYPENAME(className))})
      then getClassInformation(className, SymbolTable.getAbsyn());

    case ("getClassInformation",_)
      then Values.TUPLE({Values.STRING(""),Values.STRING(""),Values.BOOL(false),Values.BOOL(false),Values.BOOL(false),Values.STRING(""),
                                Values.BOOL(false),Values.INTEGER(0),Values.INTEGER(0),Values.INTEGER(0),Values.INTEGER(0),Values.ARRAY({},{0}),
                                Values.BOOL(false),Values.BOOL(false),Values.STRING(""),Values.STRING(""),Values.BOOL(false),Values.STRING("")});

    case ("getTransitions",{Values.CODE(Absyn.C_TYPENAME(className))})
      algorithm
        false := Interactive.existClass(className, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(className);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then ValuesMake.makeArray({});

    case ("getTransitions",{Values.CODE(Absyn.C_TYPENAME(className))})
      then getTransitions(className, SymbolTable.getAbsyn());

    case ("getTransitions",_)
      then ValuesMake.makeArray({});

    case ("addTransition",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(_), Values.STRING(_), Values.STRING(_),
                           Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.INTEGER(_), Values.CODE(Absyn.C_EXPRESSION(_))})
      algorithm
        false := Interactive.existClass(classpath, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        Values.BOOL(false);

    case ("addTransition",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(_), Values.STRING(_), Values.STRING(_),
                           Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.INTEGER(_),
                           Values.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(eqMod=Absyn.NOMOD())))})
      algorithm
        false := Interactive.existClass(classpath, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        Values.BOOL(false);

    case ("addTransition",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str1), Values.STRING(str2), Values.STRING(str3),
                           Values.BOOL(b), Values.BOOL(b1), Values.BOOL(b2), Values.INTEGER(i), Values.CODE(Absyn.C_EXPRESSION(aexp))})
      algorithm
        (bval, p) := Interactive.addTransition(AbsynUtil.pathToCref(classpath), str1, str2, str3, b, b1, b2, i, Absyn.NAMEDARG("annotate",aexp)::{}, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(bval);

    case ("addTransition",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str1), Values.STRING(str2), Values.STRING(str3),
                           Values.BOOL(b), Values.BOOL(b1), Values.BOOL(b2), Values.INTEGER(i),
                           Values.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(elementArgLst=eltargs,eqMod=Absyn.NOMOD())))})
      algorithm
        (bval, p) := Interactive.addTransitionWithAnnotation(AbsynUtil.pathToCref(classpath), str1, str2, str3, b, b1, b2, i, Absyn.ANNOTATION(eltargs), SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(bval);

    case ("addTransition",{_,_,_,_,_,_,_,_,_})
      then Values.BOOL(false);

    case ("deleteTransition",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(_), Values.STRING(_), Values.STRING(_),
                              Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.INTEGER(_)})
      algorithm
        false := Interactive.existClass(classpath, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        Values.BOOL(false);

    case ("deleteTransition",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str1), Values.STRING(str2), Values.STRING(str3),
                              Values.BOOL(b), Values.BOOL(b1), Values.BOOL(b2), Values.INTEGER(i)})
      algorithm
        (bval, p) := Interactive.deleteTransition(AbsynUtil.pathToCref(classpath), str1, str2, str3, b, b1, b2, i, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(bval);

    case ("deleteTransition",{_,_,_,_,_,_,_,_})
      then
        Values.BOOL(false);

    case ("updateTransition",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(_), Values.STRING(_), Values.STRING(_),
                              Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.INTEGER(_), Values.STRING(_),
                              Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.INTEGER(_), Values.CODE(Absyn.C_EXPRESSION(_))})
      algorithm
        false := Interactive.existClass(classpath, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        Values.BOOL(false);

    case ("updateTransition",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(_), Values.STRING(_), Values.STRING(_),
                              Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.INTEGER(_), Values.STRING(_),
                              Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.INTEGER(_),
                              Values.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(eqMod=Absyn.NOMOD())))})
      algorithm
        false := Interactive.existClass(classpath, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        Values.BOOL(false);

    case ("updateTransition",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str1), Values.STRING(str2), Values.STRING(str3),
                              Values.BOOL(b), Values.BOOL(b1), Values.BOOL(b2), Values.INTEGER(i), Values.STRING(str4),
                              Values.BOOL(b3), Values.BOOL(b4), Values.BOOL(b5), Values.INTEGER(i1), Values.CODE(Absyn.C_EXPRESSION(aexp))})
      algorithm
        (bval, p) := Interactive.deleteTransition(AbsynUtil.pathToCref(classpath), str1, str2, str3, b, b1, b2, i, SymbolTable.getAbsyn());
        (bval, p) := Interactive.addTransition(AbsynUtil.pathToCref(classpath), str1, str2, str4, b3, b4, b5, i1, Absyn.NAMEDARG("annotate",aexp)::{}, p);
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(bval);

    case ("updateTransition",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str1), Values.STRING(str2), Values.STRING(str3),
                              Values.BOOL(b), Values.BOOL(b1), Values.BOOL(b2), Values.INTEGER(i), Values.STRING(str4),
                              Values.BOOL(b3), Values.BOOL(b4), Values.BOOL(b5), Values.INTEGER(i1),
                              Values.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(elementArgLst=eltargs,eqMod=Absyn.NOMOD())))})
      algorithm
        (bval, p) := Interactive.deleteTransition(AbsynUtil.pathToCref(classpath), str1, str2, str3, b, b1, b2, i, SymbolTable.getAbsyn());
        (bval, p) := Interactive.addTransitionWithAnnotation(AbsynUtil.pathToCref(classpath), str1, str2, str4, b3, b4, b5, i1, Absyn.ANNOTATION(eltargs), p);
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(bval);

    case ("updateTransition",_)
      then
        Values.BOOL(false);

    case ("getInitialStates",{Values.CODE(Absyn.C_TYPENAME(className))})
      algorithm
        false := Interactive.existClass(className, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(className);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        ValuesMake.makeArray({});

    case ("getInitialStates",{Values.CODE(Absyn.C_TYPENAME(className))})
      then getInitialStates(className, SymbolTable.getAbsyn());

    case ("getInitialStates",_)
      then ValuesMake.makeArray({});

    case ("addInitialState",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(_), Values.CODE(Absyn.C_EXPRESSION(_))})
      algorithm
        false := Interactive.existClass(classpath, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        Values.BOOL(false);

    case ("addInitialState",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(_),
                             Values.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(eqMod=Absyn.NOMOD())))})
      algorithm
        false := Interactive.existClass(classpath, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        Values.BOOL(false);

    case ("addInitialState",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str1), Values.CODE(Absyn.C_EXPRESSION(aexp))})
      algorithm
        (bval, p) := addInitialState(classpath, str1, Absyn.NAMEDARG("annotate",aexp)::{}, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(bval);

    case ("addInitialState",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str1),
                             Values.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(elementArgLst=eltargs,eqMod=Absyn.NOMOD())))})
      algorithm
        (bval, p) := addInitialStateWithAnnotation(classpath, str1, Absyn.ANNOTATION(eltargs), SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(bval);

    case ("deleteInitialState",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(_)})
      algorithm
        false := Interactive.existClass(classpath, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        Values.BOOL(false);

    case ("deleteInitialState",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str1)})
      algorithm
        (bval, p) := deleteInitialState(classpath, str1, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(bval);

    case ("deleteInitialState",_)
      then
        Values.BOOL(false);

    case ("updateInitialState",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(_), Values.CODE(Absyn.C_EXPRESSION(_))})
      algorithm
        false := Interactive.existClass(classpath, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        Values.BOOL(false);

    case ("updateInitialState",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(_),
                                Values.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(eqMod=Absyn.NOMOD())))})
      algorithm
        false := Interactive.existClass(classpath, SymbolTable.getAbsyn());
        str := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {str,"<TOP>"});
      then
        Values.BOOL(false);

    case ("updateInitialState",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str1), Values.CODE(Absyn.C_EXPRESSION(aexp))})
      algorithm
        (bval, p) := deleteInitialState(classpath, str1, SymbolTable.getAbsyn());
        (bval, p) := addInitialState(classpath, str1, Absyn.NAMEDARG("annotate",aexp)::{}, p);
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(bval);

    case ("updateInitialState",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str1),
                                Values.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(elementArgLst=eltargs,eqMod=Absyn.NOMOD())))})
      algorithm
        (bval, p) := deleteInitialState(classpath, str1, SymbolTable.getAbsyn());
        (bval, p) := addInitialStateWithAnnotation(classpath, str1, Absyn.ANNOTATION(eltargs), p);
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(bval);

    case ("updateInitialState",_)
      then Values.BOOL(false);

    case ("diffModelicaFileListings",{Values.STRING(s1),Values.STRING(s2),Values.ENUM_LITERAL(name=path),Values.BOOL(b)})
      algorithm
        ExecStat.execStatReset();
        (s1, bom) := StringUtil.stripBOM(s1);
        // Work internally with LF line endings only, so that lines coming from
        // the original file (s1) and lines produced by the listing (s2, always LF)
        // compare and merge uniformly. Remember the original (s1) convention and
        // restore it on output, so we do not rewrite every line ending of a file
        // that uses CRLF (e.g. on Windows checkouts). See #13447.
        lineEndingIsCRLF := s1 <> System.stringReplace(s1, "\r\n", "\n"); // removing CRLF changed s1 => it originally contained CRLF
        s1 := System.stringReplace(s1, "\r\n", "\n");
        s1 := System.stringReplace(s1, "\r", "\n"); // also fold any remaining lone CR (old Mac) to LF
        (s2, _) := StringUtil.stripBOM(s2);
        s2 := System.stringReplace(s2, "\r\n", "\n");
        s2 := System.stringReplace(s2, "\r", "\n");

        // The listing of s1 has the tokens of s1 and the layout of s2, so the
        // merge sees what the API changed and not what the printer changed.
        s3 := s1;
        if s1 <> s2 then
          ErrorExt.setCheckpoint(getInstanceName());
          try
            s3 := Dump.unparseStr(Parser.parsestring(s1));
            ErrorExt.delCheckpoint(getInstanceName());
          else
            ErrorExt.rollBack(getInstanceName());
          end try;
        end if;
        ExecStat.execStat("diffModelicaFileListings listing of before");
        s5 := ModelicaDiff.merge(s1, s3, s2);
        ExecStat.execStat("diffModelicaFileListings merge");

        // Sanity check: the merged text must have the code of s2. The listings
        // are compared only if the texts differ, since the printer may change
        // tokens, e.g. 'abs' to abs.
        sanityCheckFailed := false;
        if s5 <> s2 and not ModelicaDiff.codeEqual(s5, s2) then
          s4 := Dump.unparseStr(Parser.parsestring(s2));
          try
            str := Dump.unparseStr(Parser.parsestring(s5));
          else
            System.writeFile("SanityCheckFail.mo", s5);
            Error.addInternalError("Failed to parse merged string (see generated file SanityCheckFail.mo)\n", sourceInfo());
            fail();
          end try;
          sanityCheckFailed := not ModelicaDiff.codeEqual(s4, str);
          if sanityCheckFailed then
            System.writeFile("SanityCheckFailBefore.mo", s4);
            System.writeFile("SanityCheckFailAfter.mo", str);
            if b then
              Error.addInternalError("After merging the strings, the semantics changed for some reason (see generated files SanityCheckFailBefore.mo SanityCheckFailAfter.mo). Will return the empty string:\ns1:\n"+s1+"\ns2:\n"+s2+"\nmerged:\n"+s5, sourceInfo());
              fail();
            else
              Error.addInternalError("After merging the strings, the semantics changed for some reason (see generated files SanityCheckFailBefore.mo SanityCheckFailAfter.mo). Will return s2:\ns1:\n"+s1+"\ns2:\n"+s2+"\nmerged:\n"+s5, sourceInfo());
            end if;
          end if;
        end if;
        ExecStat.execStat("diffModelicaFileListings sanity check");

        if sanityCheckFailed then
          str := s2;
        else
          str := match AbsynUtil.pathLastIdent(path)
            case "plain" then s5;
            case "color" then ModelicaDiff.render(s1, s5, ModelicaDiff.Format.Color);
            case "xml" then ModelicaDiff.render(s1, s5, ModelicaDiff.Format.Xml);
          end match;
        end if;
        // Restore the original file's line-ending convention (we processed as LF above).
        str := if lineEndingIsCRLF then System.stringReplace(str, "\n", "\r\n") else str;
      then
        Values.STRING(bom + str);

    case ("diffModelicaFileListings",_) then Values.STRING("");

    // exportToFigaro cases added by Alexander Carlqvist
    case ("exportToFigaro", {Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(s1), Values.STRING(str), Values.STRING(str1), Values.STRING(str2), Values.STRING(str3)})
      algorithm
        sp := SymbolTable.getSCode();
        /* The following line of code should be commented out when building from trunk.
        Uncomment when bootstrapping. */
        Figaro.run(sp, path, s1, str, str1, str2, str3);
      then
        Values.BOOL(true);

    case ("exportToFigaro", _) then Values.BOOL(false);

    case ("inferBindings", {Values.CODE(Absyn.C_TYPENAME(classpath))})
       algorithm
        pnew := Binding.inferBindings(classpath, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(pnew);
      then
         Values.BOOL(true);

    case ("inferBindings", _)
      algorithm
        print("failed inferBindings\n");
      then
        Values.BOOL(false);

     case ("generateVerificationScenarios", {Values.CODE(Absyn.C_TYPENAME(classpath))})
       algorithm
        pnew := Binding.generateVerificationScenarios(classpath, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(pnew);
      then
        Values.BOOL(true);

    case ("generateVerificationScenarios", _)
      algorithm
        print("failed to generateVerificationScenarios\n");
      then
        Values.BOOL(false);

    case ("rewriteBlockCall",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        p := SymbolTable.getAbsyn();
        absynClass := ProgramUtil.getPathedClassInProgram(path, p);
        classes := {absynClass};
        absynClass := ProgramUtil.getPathedClassInProgram(classpath, p);
        within_ := ProgramUtil.buildWithin(classpath);
        pnew := BlockCallRewrite.rewriteBlockCall(Absyn.PROGRAM({absynClass}, within_), Absyn.PROGRAM(classes, within_));
        pnew := ProgramUtil.updateProgram(pnew, p);
        SymbolTable.setAbsyn(pnew);
        outCache := FCore.emptyCache();
      then
        Values.BOOL(true);

    case ("rewriteBlockCall", _)
      then Values.BOOL(false);

    case ("translateModel",vals as {Values.CODE(Absyn.C_TYPENAME(className)),_,_,_,_,_,Values.STRING(filenameprefix),_,_,_,_,_})
      algorithm
        (outCache,simSettings) := calculateSimulationSettings(outCache, vals);
        (b,outCache) := translateModel(outCache, inEnv, className, filenameprefix, true, true, SOME(simSettings));
      then
        Values.BOOL(b);

    case ("translateModel",_)
      then Values.BOOL(false);

    case ("modelEquationsUC",{Values.CODE(Absyn.C_TYPENAME(className)),Values.STRING(outputFile),Values.BOOL(dumpExtractionSteps)})
      algorithm
        (outCache, ret_val) := Uncertainties.modelEquationsUC(outCache, inEnv, className, outputFile,dumpExtractionSteps);
      then
        ret_val;

    case ("modelEquationsUC",_)
      then Values.STRING("There were errors during extraction of uncertainty equations. Use getErrorString() to see them.");

    case ("translateModelFMU", Values.CODE(Absyn.C_TYPENAME(className))::Values.STRING(str1)::Values.STRING(str2)::Values.STRING(filenameprefix)::Values.ARRAY(valueLst=cvars)::Values.BOOL(_)::Values.STRING(str3)::vals)
      algorithm
        simSettings := fmuSimulationSettings(className, filenameprefix, str3, givenArguments(experimentArgumentNames, vals));
        (b, outCache,_) := translateModelFMU(outCache, inEnv, className, str1, str2, filenameprefix, true, list(ValuesUtil.extractValueString(vv) for vv in cvars), SOME(simSettings), str3);
      then
        Values.BOOL(b);

    case ("translateModelFMU", _)
      then Values.STRING("");

    case ("buildModelFMU", Values.CODE(Absyn.C_TYPENAME(className))::Values.STRING(str1)::Values.STRING(str2)::Values.STRING(filenameprefix)::Values.ARRAY(valueLst=cvars)::Values.BOOL(_)::Values.STRING(str3)::vals)
      algorithm
        simSettings := fmuSimulationSettings(className, filenameprefix, str3, givenArguments(experimentArgumentNames, vals));
        (outCache, ret_val) := buildModelFMU(outCache, inEnv, className, str1, str2, filenameprefix, true, list(ValuesUtil.extractValueString(vv) for vv in cvars), SOME(simSettings), str3);
      then
        ret_val;

    case ("buildModelFMU", _)
      then Values.STRING("");

    case ("buildEncryptedPackage", {Values.CODE(Absyn.C_TYPENAME(className)),Values.BOOL(b)})
      algorithm
        p := SymbolTable.getAbsyn();
        b1 := buildEncryptedPackage(className, b, p);
      then
        Values.BOOL(b1);

    case ("buildEncryptedPackage",_)
      then Values.BOOL(false);

    case ("translateModelXML",{Values.CODE(Absyn.C_TYPENAME(className)),Values.STRING(filenameprefix)})
      algorithm
        filenameprefix := Util.stringReplaceChar(if filenameprefix == "<default>" then AbsynUtil.pathString(className) else filenameprefix, ".", "_");
        (outCache, ret_val) := translateModelXML(outCache, inEnv, className, filenameprefix, true, NONE());
      then
        ret_val;

    case ("checkModel",{Values.CODE(Absyn.C_TYPENAME(className))})
      algorithm
        (outCache, ret_val) := checkModel(outCache, inEnv, className);
      then
        ret_val;

    case ("checkAllModelsRecursive",{Values.CODE(Absyn.C_TYPENAME(className)),Values.BOOL(showProtected),Values.BOOL(b)})
      algorithm
        (outCache, ret_val) := checkAllModelsRecursive(outCache, inEnv, className, showProtected, b);
      then
        ret_val;

    case ("translateGraphics",{Values.CODE(Absyn.C_TYPENAME(className))})
      then translateGraphics(className, msg);

    case ("getLoadedLibraries",{})
      algorithm
        p := SymbolTable.getAbsyn();
      then
        ValuesMake.makeArray(List.fold(p.classes,makeLoadLibrariesEntryAbsyn,{}));

    case ("OpenModelica_uriToFilename",{Values.STRING(s1)})
      algorithm
        res := OpenModelica.Scripting.uriToFilename(s1);
        if Flags.getConfigBool(Flags.BUILDING_FMU) then
          print("The following path is a loaded resource... "+res+"\n");
          fail();
        end if;
      then
        Values.STRING(res);

     /* Note: Only evaluate uriToFilename during scripting. We need simulations to be able to report URI not found */
    case ("OpenModelica_uriToFilename",_)
      guard not Flags.getConfigBool(Flags.BUILDING_MODEL)
      then Values.STRING("");

    case ("getAnnotationVersion",{})
      algorithm
        res := Config.getAnnotationVersion();
      then
        Values.STRING(res);

    case ("getNoSimplify",{})
      algorithm
        b := Config.getNoSimplify();
      then
        Values.BOOL(b);

    case ("setNoSimplify",{Values.BOOL(b)})
      algorithm
        Config.setNoSimplify(b);
      then
        Values.BOOL(true);

    case ("getShowAnnotations",{})
      algorithm
        b := Config.showAnnotations();
      then
        Values.BOOL(b);

    case ("setShowAnnotations",{Values.BOOL(b)})
      algorithm
        Config.setShowAnnotations(b);
      then
        Values.BOOL(true);

    case ("getVectorizationLimit",{})
      algorithm
        i := Config.vectorizationLimit();
      then
        Values.INTEGER(i);

    case ("getOrderConnections",{})
      algorithm
        b := Config.orderConnections();
      then
        Values.BOOL(b);

    case ("buildModel", vals as Values.CODE(Absyn.C_TYPENAME(className))::_)
      algorithm
        List.map_0(ClockIndexes.buildModelClocks,System.realtimeClear);
        System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);
        (b,outCache,compileDir,executable,_,_,initfilename,_,_,vals,_) := buildModel(outCache, inEnv, vals, msg);
        executable := if not Testsuite.isRunning() then compileDir + executable else executable;
      then
        ValuesMake.makeArray(if b then {Values.STRING(executable),Values.STRING(initfilename)} else {Values.STRING(""),Values.STRING("")});

    case ("buildModel",_) /* failing build_model */
      then ValuesMake.makeArray({Values.STRING(""),Values.STRING("")});

    case ("buildLabel",vals)
      algorithm
        FlagsUtil.setConfigBool(Flags.GENERATE_LABELED_SIMCODE, true);
        //FlagsUtil.set(Flags.WRITE_TO_BUFFER,true);
        List.map_0(ClockIndexes.buildModelClocks,System.realtimeClear);
        System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);
        (b,outCache,_,executable,_,_,initfilename,_,_,vals,_) := buildModel(outCache,inEnv, vals, msg);
      then
        ValuesMake.makeArray(if b then {Values.STRING(executable),Values.STRING(initfilename)} else {Values.STRING(""),Values.STRING("")});

     case ("reduceTerms",vals)
      algorithm
        FlagsUtil.setConfigBool(Flags.REDUCE_TERMS, true);
        // FlagsUtil.setConfigBool(Flags.DISABLE_EXTRA_LABELING, true);
        FlagsUtil.setConfigBool(Flags.GENERATE_LABELED_SIMCODE, false);
        FlagsUtil.disableDebug(Flags.WRITE_TO_BUFFER);
        List.map_0(ClockIndexes.buildModelClocks,System.realtimeClear);
        System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);

        if listLength(vals)<>13 then
          Error.addInternalError("reduceTerms expected 13 arguments", sourceInfo());
        end if;
        listGet(vals,13);
        vals:=listDelete(vals,13);
        /* labelstoCancel; doesn't do anything */

        (b,outCache,_,executable,_,_,initfilename,_,_,_) := buildModel(outCache,inEnv, vals, msg);
      then
        ValuesMake.makeArray(if b then {Values.STRING(executable),Values.STRING(initfilename)} else {Values.STRING(""),Values.STRING("")});

    case ("translateAcausalDAE", vals as Values.CODE(Absyn.C_TYPENAME(className))::_)
      algorithm
        (outCache, simValue) := runAcausalDAE(outCache, inEnv, vals, msg, 0);
      then simValue;

    case ("buildAcausalDAE", vals as Values.CODE(Absyn.C_TYPENAME(className))::_)
      algorithm
        (outCache, simValue) := runAcausalDAE(outCache, inEnv, vals, msg, 1);
      then simValue;

    case ("simulateAcausalDAE", vals as Values.CODE(Absyn.C_TYPENAME(className))::_)
      algorithm
        (outCache, simValue) := runAcausalDAE(outCache, inEnv, vals, msg, 2);
      then simValue;

    case ("simulate", vals)
      algorithm
        (outCache, outValue) := simulate(vals, inCache, inEnv, msg);
      then
        outValue;

    case ("moveClass", {Values.CODE(Absyn.C_TYPENAME(className)),
                        Values.INTEGER(direction)})
      algorithm
        (p, b) := moveClass(className, direction, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("moveClass", _) then Values.BOOL(false);

    case ("moveClassToTop", {Values.CODE(Absyn.C_TYPENAME(className))})
      algorithm
        (p, b) := moveClassToTop(className, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("moveClassToTop", _) then Values.BOOL(false);

    case ("moveClassToBottom", {Values.CODE(Absyn.C_TYPENAME(className))})
      algorithm
        (p, b) := moveClassToBottom(className, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("moveClassToBottom", _) then Values.BOOL(false);

    case ("copyClass",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(name), Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        p := SymbolTable.getAbsyn();
        absynClass := ProgramUtil.getPathedClassInProgram(classpath, p);
        within_ := InteractiveUtil.parseWithinPath(path);
        p := copyClass(absynClass, name, within_, classpath, p);
        absynClass := ProgramUtil.getPathedClassInProgram(
          match within_ case Absyn.WITHIN() then ProgramUtil.joinPaths(name, within_.path); else Absyn.IDENT(name); end match, p);
        SymbolTable.setAbsynLoaded(p, Absyn.PROGRAM({absynClass}, within_));
      then
        Values.BOOL(true);

    case ("copyClass", _) then Values.BOOL(false);

    // see if the model exists before linearization!
    case ("linearize",vals as Values.CODE(Absyn.C_TYPENAME(className))::_)
      algorithm
        false := Interactive.existClass(className, SymbolTable.getAbsyn());
        errMsg := "Linearization Failed. Model: " + AbsynUtil.pathString(className) + " does not exist! Please load it first before linearization.";
      then
        createSimulationResultFailure(errMsg, simOptionsAsString(vals));

    case ("linearize",(vals as Values.CODE(Absyn.C_TYPENAME(className))::_))
      algorithm
        System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);
        // Ensure that the linearization dump language is set to modelica if it is none
        str := Flags.getConfigString(Flags.LINEARIZATION_DUMP_LANGUAGE);
        if (stringEq(str,"none")) then
          FlagsUtil.setConfigString(Flags.LINEARIZATION_DUMP_LANGUAGE, "modelica");
        end if;

        (b,outCache,compileDir,executable,_,outputFormat_str,_,simflags,resultValues,vals,_) := buildModel(outCache,inEnv,vals,msg);
        if b then
          Values.REAL(linearizeTime) := getListNthShowError(vals,"try to get stop time",0,2);
          executableSuffixedExe := stringAppend(executable, getSimulationExtension(Config.simCodeTarget(),Autoconf.platform));
          logFile := simulationLogFile(executable, simflags);
          if System.regularFileExists(logFile) then
            0 := System.removeFile(logFile);
          end if;
          strlinearizeTime := realString(linearizeTime);
          if not List.any(System.strtok(simflags, " "), isLinearizeTimeFlag) then
            simflags := "-l=" + strlinearizeTime + " " + simflags;
          end if;
          sim_call := stringAppendList({"\"",compileDir,executableSuffixedExe,"\""," ",simflags});
          System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_SIMULATION);
          SimulationResults.close() "Windows cannot handle reading and writing to the same file from different processes like any real OS :(";

          // The wasm-jit target runs the JIT-compiled model in-process, as `simulate` does.
          if Config.simCodeTarget() == "wasm-jit" then
            result_file := stringAppendList(List.consOnTrue(not Testsuite.isRunning(),compileDir,{executable,"_res.",outputFormat_str}));
            resI := CodegenWasmJit.runSimulation(executable, result_file, simflags, logFile);
          else
            resI := System.systemCallRestrictedEnv(sim_call, logFile);
          end if;
          if 0 == resI then
            result_file := stringAppendList(List.consOnTrue(not Testsuite.isRunning(),compileDir,{executable,"_res.",outputFormat_str}));
            timeSimulation := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMULATE_SIMULATION);
            timeTotal := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);
            simValue := createSimulationResult(
               result_file,
               simOptionsAsString(vals),
               System.readFile(logFile),
               ("timeTotal", Values.REAL(timeTotal)) ::
               ("timeSimulation", Values.REAL(timeSimulation)) ::
              resultValues);
            NFScriptVariables.set("currentSimulationResult",
              NFScriptVariables.fromValue(Values.STRING(result_file), DAE.T_STRING_DEFAULT));
          else
            res := "Succeeding building the linearized executable, but failed to run the linearize command: " + sim_call + "\n" + System.readFile(logFile);
            simValue := createSimulationResultFailure(res, simOptionsAsString(vals));
          end if;
        else
          timeSimulation := 0.0;
          timeTotal := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);
          simValue := createSimulationResult(
               "",
               simOptionsAsString(vals),
               "Failed to run the linearize command: " + AbsynUtil.pathString(className),
               ("timeTotal", Values.REAL(timeTotal)) ::
               ("timeSimulation", Values.REAL(timeSimulation)) ::
              resultValues);
        end if;
      then
        simValue;

    case ("linearize",vals as Values.CODE(Absyn.C_TYPENAME(className))::_)
      algorithm
        str := AbsynUtil.pathString(className);
        res := "Failed to run the linearize command: " + str;
      then
        createSimulationResultFailure(res, simOptionsAsString(vals));

    case ("optimize",(vals as Values.CODE(Absyn.C_TYPENAME(className))::_))
      algorithm
        System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);

        // the optimization flags are only needed to build the model, restore them so that
        // they do not leak into later simulate() calls
        (symLinFlag, grammarFlag, dynOptFlag) := setOptimizationFlags();
        try
          (b,outCache,compileDir,executable,_,outputFormat_str,_,simflags,resultValues,vals,_) := buildModel(outCache,inEnv,vals,msg);
        else
          restoreOptimizationFlags(symLinFlag, grammarFlag, dynOptFlag);
          fail();
        end try;
        restoreOptimizationFlags(symLinFlag, grammarFlag, dynOptFlag);
        if b then
          exeDir:=compileDir;
          (outCache,simSettings) := calculateSimulationSettings(outCache, vals);
          SimCode.SIMULATION_SETTINGS(outputFormat = outputFormat_str) := simSettings;
          result_file := stringAppendList(List.consOnTrue(not Testsuite.isRunning(),compileDir,{executable,"_res.",outputFormat_str}));
          executableSuffixedExe := stringAppend(executable, getSimulationExtension(Config.simCodeTarget(),Autoconf.platform));
          logFile := simulationLogFile(executable, simflags);
          // adrpo: log file is deleted by buildModel! do NOT DELTE IT AGAIN!
          // we should really have different log files for simulation/compilation!
          // as the buildModel log file will be deleted here and that gives less information to the user!
          if System.regularFileExists(logFile) then
            0 := System.removeFile(logFile);
          end if;
          sim_call := stringAppendList({"\"",exeDir,executableSuffixedExe,"\""," ",simflags});
          System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_SIMULATION);
          SimulationResults.close() "Windows cannot handle reading and writing to the same file from different processes like any real OS :(";
          // As in the simulate() case: the wasm-jit target runs the JIT-compiled
          // model in-process instead of spawning an executable.
          if Config.simCodeTarget() == "wasm-jit" then
            resI := CodegenWasmJit.runSimulation(executable, result_file, simflags, logFile);
          elseif Config.simCodeTarget() == "wasm" then
            resI := CodegenWasmJit.runSimulationWasmtime(executable, result_file, simflags);
          else
            resI := System.systemCallRestrictedEnv(sim_call, logFile);
          end if;
          timeSimulation := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMULATE_SIMULATION);
        else
          result_file := "";
          timeSimulation := 0.0;
          resI := 1;
          logFile := "";
        end if;
        timeTotal := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);
        (outCache,simValue) := createSimulationResultFromcallModelExecutable(b,resI,timeTotal,timeSimulation,resultValues,outCache,className,vals,result_file,logFile);
      then
        simValue;

    case ("optimize",vals as Values.CODE(Absyn.C_TYPENAME(className))::_)
      algorithm
        str := AbsynUtil.pathString(className);
        res := "Failed to run the optimize command: " + str;
      then
        createSimulationResultFailure(res, simOptionsAsString(vals));

    case ("instantiateModel", {Values.CODE(Absyn.C_TYPENAME(className))})
      algorithm
        (outCache, ret_val) := instantiateModel(outCache, inEnv, className);
      then
        ret_val;

    case ("moo",(vals as Values.CODE(Absyn.C_TYPENAME(className))::_))
      algorithm
        System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);

        // the optimization flags are only needed to build the model, restore them so that
        // they do not leak into later simulate() calls
        (symLinFlag, grammarFlag, dynOptFlag) := setOptimizationFlags();
        try
          (b,outCache,compileDir,executable,_,outputFormat_str,_,simflags,resultValues,vals,_) := buildModel(outCache,inEnv,vals,msg);
        else
          restoreOptimizationFlags(symLinFlag, grammarFlag, dynOptFlag);
          fail();
        end try;
        restoreOptimizationFlags(symLinFlag, grammarFlag, dynOptFlag);
        simflags := stringAppend(simflags, " -moo");
        if b then
          exeDir:=compileDir;
          (outCache,simSettings) := calculateSimulationSettings(outCache, vals);
          SimCode.SIMULATION_SETTINGS(outputFormat = outputFormat_str) := simSettings;
          result_file := stringAppendList(List.consOnTrue(not Testsuite.isRunning(),compileDir,{executable,"_res.",outputFormat_str}));
          executableSuffixedExe := stringAppend(executable, getSimulationExtension(Config.simCodeTarget(),Autoconf.platform));
          logFile := stringAppend(executable,".log");
          // adrpo: log file is deleted by buildModel! do NOT DELTE IT AGAIN!
          // we should really have different log files for simulation/compilation!
          // as the buildModel log file will be deleted here and that gives less information to the user!
          if System.regularFileExists(logFile) then
            0 := System.removeFile(logFile);
          end if;
          sim_call := stringAppendList({"\"",exeDir,executableSuffixedExe,"\""," ",simflags});
          System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_SIMULATION);
          SimulationResults.close() "Windows cannot handle reading and writing to the same file from different processes like any real OS :(";
          resI := System.systemCallRestrictedEnv(sim_call, logFile);
          timeSimulation := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMULATE_SIMULATION);
        else
          result_file := "";
          timeSimulation := 0.0;
          resI := 1;
          logFile := "";
        end if;
        timeTotal := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);
        (outCache,simValue) := createSimulationResultFromcallModelExecutable(b,resI,timeTotal,timeSimulation,resultValues,outCache,className,vals,result_file,logFile);
      then
        simValue;

    case ("moo",vals as Values.CODE(Absyn.C_TYPENAME(className))::_)
      algorithm
        str := AbsynUtil.pathString(className);
        res := "Failed to run the moo command: " + str;
      then
        createSimulationResultFailure(res, simOptionsAsString(vals));

    case ("importFMU",{Values.STRING(filename),Values.STRING(workdir),Values.INTEGER(fmiLogLevel),Values.BOOL(b1), Values.BOOL(b2), Values.BOOL(inputConnectors), Values.BOOL(outputConnectors), Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        Error.clearMessages() "Clear messages";
        true := System.regularFileExists(filename);
        workdir := if System.directoryExists(workdir) then workdir else System.pwd();
        /* Initialize FMI objects */
        (b, fmiContext, fmiInstance, fmiInfo, fmiTypeDefinitionsList, fmiExperimentAnnotation, fmiModelVariablesInstance, fmiModelVariablesList) := FMIExt.initializeFMIImport(filename, workdir, fmiLogLevel, inputConnectors, outputConnectors);
        true := b; /* if something goes wrong while initializing */
        if FMI.isFMIVersion10(FMI.getFMIVersion(fmiInfo)) then
          Error.addMessage(Error.FMU_IMPORT_FMI1_DEPRECATED, {});
        end if;
        fmiTypeDefinitionsList := listReverse(quoteFMIEnumerationItems(td) for td in fmiTypeDefinitionsList);
        fmiModelVariablesList := listReverse(fmiModelVariablesList);
        s1 := System.tolower(Autoconf.platform);
        name := AbsynUtil.pathString(classpath);
        name := if stringEq(name, "Default") or stringEq(name, "default") then "" else name;
        str := Tpl.tplString2(CodegenFMU.importFMUModelica, FMI.FMIIMPORT(s1, filename, workdir, fmiLogLevel, b2, fmiContext, fmiInstance, fmiInfo, fmiTypeDefinitionsList, fmiExperimentAnnotation, fmiModelVariablesInstance, fmiModelVariablesList, inputConnectors, outputConnectors), name);
        pd := Autoconf.pathDelimiter;
        str1 := FMI.getFMIModelIdentifier(fmiInfo);
        str2 := FMI.getFMIType(fmiInfo);
        str3 := FMI.getFMIVersion(fmiInfo);
        outputFile := if stringEmpty(name) then stringAppendList({str1,"_",str2,"_FMU.mo"}) else stringAppendList({name,".mo"});
        filename_1 := if b1 then stringAppendList({workdir,pd,outputFile}) else outputFile;
        System.writeFile(stringAppendList({workdir,pd,outputFile}), str);
        /* Release FMI objects */
        FMIExt.releaseFMIImport(fmiModelVariablesInstance, fmiInstance, fmiContext, str3);
      then
        Values.STRING(filename_1);

    case ("importFMU",{Values.STRING(filename),Values.STRING(_),Values.INTEGER(_),Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.CODE(_)})
      algorithm
        false := System.regularFileExists(filename);
        Error.clearMessages() "Clear messages";
        Error.addMessage(Error.FILE_NOT_FOUND_ERROR, {filename});
      then
        Values.STRING("");

    case ("importFMU",{Values.STRING(_),Values.STRING(_),Values.INTEGER(_),Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.CODE(_)})
      then
        Values.STRING("");

    case ("importFMUModelDescription",{Values.STRING(filename), Values.STRING(workdir),Values.INTEGER(fmiLogLevel),Values.BOOL(b1), Values.BOOL(b2), Values.BOOL(inputConnectors), Values.BOOL(outputConnectors)})
      algorithm
        Error.clearMessages() "Clear messages";
        true := System.regularFileExists(filename);
        workdir := if System.directoryExists(workdir) then workdir else System.pwd();
        // create a temporary directory
        tmpDir := System.createTemporaryDirectory(Settings.getTempDirectoryPath() + "/" + "fmuTmp" + intString(System.intRand(1000)));
        modeldescriptionfilename := tmpDir + "/modelDescription.fmu";
        true := Unzip.zipPath(modeldescriptionfilename, filename, "modelDescription.xml");
        /* Initialize FMI objects */
        (b, fmiContext, fmiInstance, fmiInfo, fmiTypeDefinitionsList, fmiExperimentAnnotation, fmiModelVariablesInstance, fmiModelVariablesList) :=
          FMIExt.initializeFMIImport(modeldescriptionfilename, tmpDir, fmiLogLevel, inputConnectors, outputConnectors, true);
        true := b; /* if something goes wrong while initializing */
        if FMI.isFMIVersion10(FMI.getFMIVersion(fmiInfo)) then
          Error.addMessage(Error.FMU_IMPORT_FMI1_DEPRECATED, {});
        end if;
        fmiTypeDefinitionsList := listReverse(quoteFMIEnumerationItems(td) for td in fmiTypeDefinitionsList);
        fmiModelVariablesList := listReverse(fmiModelVariablesList);
        s1 := System.tolower(Autoconf.platform);
        str := Tpl.tplString(CodegenFMU.importFMUModelDescription, FMI.FMIIMPORT(s1, modeldescriptionfilename, workdir, fmiLogLevel, b2, fmiContext, fmiInstance, fmiInfo, fmiTypeDefinitionsList, fmiExperimentAnnotation, fmiModelVariablesInstance, fmiModelVariablesList, inputConnectors, outputConnectors));
        pd := Autoconf.pathDelimiter;
        str1 := FMI.getFMIModelIdentifier(fmiInfo);
        str3 := FMI.getFMIVersion(fmiInfo);
        outputFile := stringAppendList({workdir,pd,str1,"_Input_Output_FMU.mo"});
        filename_1 := if b1 then stringAppendList({workdir,pd,str1,"_Input_Output_FMU.mo"}) else stringAppendList({str1,"_Input_Output_FMU.mo"});
        System.writeFile(outputFile, str);
        /* Release FMI objects */
        FMIExt.releaseFMIImport(fmiModelVariablesInstance, fmiInstance, fmiContext, str3);
        System.removeDirectory(tmpDir);
      then
        Values.STRING(filename_1);

    case ("importFMUModelDescription",{Values.STRING(filename),Values.STRING(_),Values.INTEGER(_),Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.BOOL(_)})
      algorithm
        if not System.regularFileExists(filename) then
          Error.addMessage(Error.FILE_NOT_FOUND_ERROR, {filename});
        end if;
      then
        Values.STRING("");

    case ("importFMUModelDescription",{Values.STRING(_),Values.STRING(_),Values.INTEGER(_),Values.BOOL(_), Values.BOOL(_), Values.BOOL(_), Values.BOOL(_)})
      then
        Values.STRING("");

    case ("getIndexReductionMethod",_)
      algorithm
        str := Config.getIndexReductionMethod();
      then
        Values.STRING(str);

    case ("getAvailableIndexReductionMethods",_)
      algorithm
        (strs1,strs2) := FlagsUtil.getConfigOptionsStringList(Flags.INDEX_REDUCTION_METHOD);
        v1 := ValuesMake.makeArray(List.map(strs1, ValuesMake.makeString));
        v2 := ValuesMake.makeArray(List.map(strs2, ValuesMake.makeString));
      then
        Values.TUPLE({v1,v2});

    else
      algorithm
        (outCache, ret_val) := cevalInteractiveFunctions4(inCache,inEnv,inFunctionName,inVals,msg);
      then
        ret_val;

  end matchcontinue;
end cevalInteractiveFunctions3;

protected function quoteFMIEnumerationItems
  "Makes each item name of an FMI enumeration type a Modelica identifier
   for importFMU. See fmiEnumerationItemIdent."
  input output FMI.TypeDefinitions typeDefinition;
algorithm
  () := match typeDefinition
    case FMI.ENUMERATIONTYPE()
      algorithm
        typeDefinition.items := list(FMI.ENUMERATIONITEM(fmiEnumerationItemIdent(item.name), item.description)
          for item in typeDefinition.items);
      then
        ();
  end match;
end quoteFMIEnumerationItems;

protected function fmiEnumerationItemIdent
  "Returns the name of an FMI enumeration item as a Modelica identifier.
   FMI allows any string as the name, for example \"Option 1\". A name that
   is not a Modelica identifier becomes a quoted identifier, for example
   'Option 1'. A name that is an identifier stays unchanged."
  input String name;
  output String ident;
protected
  String id;
algorithm
  // Use the Modelica parser: it knows the identifier rules and the keywords.
  ErrorExt.setCheckpoint(getInstanceName());
  try
    Absyn.IDENT(name = id) := Parser.stringPath(name);
    // The parser ignores white space and comments around the identifier.
    true := id == name;
    ident := name;
  else
    ident := Util.makeQuotedIdentifier(name);
  end try;
  ErrorExt.rollBack(getInstanceName());
end fmiEnumerationItemIdent;

public function cevalInteractiveFunctions4
"defined in the interactive environment."
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input String inFunctionName;
  input list<Values.Value> inVals;
  input Absyn.Msg msg;
  output FCore.Cache outCache = inCache;
  output Values.Value outValue;
algorithm
  outValue := matchcontinue (inFunctionName, inVals)
    local
      String s1,s2,str,str1,str2,str3,str4,method_str, pd,filename_1,filename,
             call,name, title,xLabel,yLabel,yLabelRight,filename2,varNameStr,xml_filename,pwd,omhome,os,
             gridStr, yAxis, legendPosition, footer,
             cname, annStr, annotationname, modifiername;
      list<Values.Value> vals,cvars;
      Absyn.Path path,classpath,baseClassPath;
      Interactive.GraphicEnvCache genv;
      Absyn.Program p,newp;
      InteractiveTypes.SimulationOptions simOpt;
      Real startTime,stopTime,tolerance,reltol,reltolDiffMinMax,rangeDelta;
      Absyn.Class absynClass;
      Absyn.Exp aexp, aexp2, aexp3;
      Option<DAE.DAElist> odae;
      Values.Value v,cvar,cvar2,v1,v2;
      Absyn.ComponentRef cr, cr2;
      Integer size,i,n,curveStyle,numberOfIntervals,x,y;
      Access access;
      list<String> vars_1,args,strings,strs1,strs2,files;
      Real timeStamp,val,x1,x2,y1,y2,y1R,y2R,r1,r2,curveWidth, interval;
      GlobalScript.Statements istmts;
      Boolean b, b1, b2, b3, externalWindow, logX, logY, autoScale, forceOMPlot, stackCurves, keepRedeclares, hintReadAllVars;
      list<Real> realVals;
      list<Absyn.Path> paths;
      list<Absyn.NamedArg> nargs;
      list<Absyn.ElementArg> annlst;
      list<tuple<Absyn.Path,String,list<String>,Boolean>> uses;
      list<String> withoutConversion, withConversion;
      list<tuple<String,String>> relocatableFunctionsTuple;
      list<list<Values.Value>> valsLst;
      System.StatFileType statFileType;
      Absyn.Modification mod;

    case ("getAvailableIndexReductionMethods",_)
      algorithm
        (strs1,strs2) := FlagsUtil.getConfigOptionsStringList(Flags.INDEX_REDUCTION_METHOD);
        v1 := ValuesMake.makeArray(List.map(strs1, ValuesMake.makeString));
        v2 := ValuesMake.makeArray(List.map(strs2, ValuesMake.makeString));
      then
        Values.TUPLE({v1,v2});

    case ("getMatchingAlgorithm",_)
      then Values.STRING(Config.getMatchingAlgorithm());

    case ("getAvailableMatchingAlgorithms",_)
      algorithm
        (strs1,strs2) := FlagsUtil.getConfigOptionsStringList(Flags.MATCHING_ALGORITHM);
        v1 := ValuesMake.makeArray(List.map(strs1, ValuesMake.makeString));
        v2 := ValuesMake.makeArray(List.map(strs2, ValuesMake.makeString));
      then
        Values.TUPLE({v1,v2});

    case ("getTearingMethod",_)
      then Values.STRING(Config.getTearingMethod());

    case ("getAvailableTearingMethods",_)
      algorithm
        (strs1,strs2) := FlagsUtil.getConfigOptionsStringList(Flags.TEARING_METHOD);
        v1 := ValuesMake.makeArray(List.map(strs1, ValuesMake.makeString));
        v2 := ValuesMake.makeArray(List.map(strs2, ValuesMake.makeString));
      then
        Values.TUPLE({v1,v2});

    case ("saveModel",{Values.STRING(filename),Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := false;
        access := Interactive.checkAccessAnnotationAndEncryption(classpath, SymbolTable.getAbsyn());
        if access >= Access.all then // i.e., The class is not encrypted.
          absynClass := ProgramUtil.getPathedClassInProgram(classpath, SymbolTable.getAbsyn());
          str := Dump.unparseStr(Absyn.PROGRAM({absynClass},Absyn.TOP()),true);
          try
            System.writeFile(filename, str);
            b := true;
          else
            Error.addMessage(Error.WRITING_FILE_ERROR, {filename});
          end try;
        else
          Error.addMessage(Error.SAVE_ENCRYPTED_CLASS_ERROR, {});
          b := false;
        end if;
      then
        Values.BOOL(b);

    case ("save",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        access := Interactive.checkAccessAnnotationAndEncryption(classpath, SymbolTable.getAbsyn());
        if access >= Access.all then // i.e., The class is not encrypted.
          (newp,filename) := Interactive.getContainedClassAndFile(classpath, SymbolTable.getAbsyn());
          str := Dump.unparseStr(newp);
          System.writeFile(filename, str);
          b := true;
        else
          Error.addMessage(Error.SAVE_ENCRYPTED_CLASS_ERROR, {});
          b := false;
        end if;
      then
        Values.BOOL(b);

    case ("save",{Values.CODE(Absyn.C_TYPENAME(_))})
      then Values.BOOL(false);

    case ("saveAll",{Values.STRING(filename)})
      algorithm
        str := Dump.unparseStr(SymbolTable.getAbsyn(),true);
        System.writeFile(filename, str);
      then
        Values.BOOL(true);

    case ("saveModel",{Values.STRING(_),Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        cname := AbsynUtil.pathString(classpath);
        Error.addMessage(Error.LOOKUP_ERROR, {cname,"global"});
      then
        Values.BOOL(false);

    case ("getTotalModel",{Values.CODE(Absyn.C_TYPENAME(classpath)),
                           Values.ENUM_LITERAL(index = i), Values.BOOL(b2), Values.BOOL(b3)})
      algorithm
        access := Interactive.checkAccessAnnotationAndEncryption(classpath, SymbolTable.getAbsyn());
        if access >= Access.all then
          s1 := getTotalModel(classpath, annotationFilter(i), b2, b3);
        else
          Error.addMessage(Error.SAVE_ENCRYPTED_CLASS_ERROR, {});
          s1 := "";
        end if;
      then
        Values.STRING(s1);

    case ("getTotalModel",{Values.CODE(Absyn.C_TYPENAME(_)),
                           Values.ENUM_LITERAL(), Values.BOOL(_), Values.BOOL(_)})
      then Values.STRING("");

    case ("saveTotalModel",{Values.STRING(filename),Values.CODE(Absyn.C_TYPENAME(classpath)),
                                    Values.ENUM_LITERAL(index = i), Values.BOOL(b2), Values.BOOL(b3)})
      algorithm
        access := Interactive.checkAccessAnnotationAndEncryption(classpath, SymbolTable.getAbsyn());
        if access >= Access.all then
          saveTotalModel(filename, classpath, annotationFilter(i), b2, b3);
          b := true;
        else
          Error.addMessage(Error.SAVE_ENCRYPTED_CLASS_ERROR, {});
          b := false;
        end if;
      then
        Values.BOOL(b);

    case ("saveTotalModel",{Values.STRING(_),Values.CODE(Absyn.C_TYPENAME(_)),
                            Values.ENUM_LITERAL(), Values.BOOL(_), Values.BOOL(_)})
      then Values.BOOL(false);

    case ("previous_saveTotalModel",{Values.STRING(filename),Values.CODE(Absyn.C_TYPENAME(classpath)),
                                     Values.BOOL(b1), Values.BOOL(b2), Values.BOOL(b3)})
      algorithm
        access := Interactive.checkAccessAnnotationAndEncryption(classpath, SymbolTable.getAbsyn());
        if access >= Access.all then
          saveTotalModel(filename, classpath,
            if b1 then SCodeUtil.AnnotationFilter.NONE else SCodeUtil.AnnotationFilter.ALL,
            b2, b3, previous = true);
          b := true;
        else
          Error.addMessage(Error.SAVE_ENCRYPTED_CLASS_ERROR, {});
          b := false;
        end if;
      then
        Values.BOOL(b);

    case ("previous_saveTotalModel",{Values.STRING(_),Values.CODE(Absyn.C_TYPENAME(_)),
                                     Values.BOOL(_), Values.BOOL(_), Values.BOOL(_)})
      then Values.BOOL(false);

    case ("saveTotalModelDebug",{Values.STRING(filename),Values.CODE(Absyn.C_TYPENAME(classpath)),
                                 Values.ENUM_LITERAL(index = i), Values.BOOL(b2), Values.BOOL(b3)})
      algorithm
        access := Interactive.checkAccessAnnotationAndEncryption(classpath, SymbolTable.getAbsyn());
        if access >= Access.all then // i.e., Access.documentation
          saveTotalModelDebug(filename, classpath, annotationFilter(i), b2, b3);
          b := true;
        else
          Error.addMessage(Error.SAVE_ENCRYPTED_CLASS_ERROR, {});
          b := false;
        end if;
      then
        Values.BOOL(b);

    case ("saveTotalModelDebug",{Values.STRING(_),Values.CODE(Absyn.C_TYPENAME(_))})
      then Values.BOOL(false);

    case ("getDocumentationAnnotation",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        access := Interactive.checkAccessAnnotationAndEncryption(classpath, SymbolTable.getAbsyn());
        if access >= Access.documentation then
          (str1,str2,str3) := ProgramUtil.getNamedAnnotationExp(classpath, SymbolTable.getAbsyn(), Absyn.IDENT("Documentation"), SOME(("","","")),Interactive.getDocumentationAnnotationString);
        else
          Error.addMessage(Error.ACCESS_ENCRYPTED_PROTECTED_CONTENTS, {});
          (str1,str2,str3) := ("", "", "");
        end if;
      then
        ValuesMake.makeArray({Values.STRING(str1),Values.STRING(str2),Values.STRING(str3)});

    case ("addClassAnnotation",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.CODE(Absyn.C_EXPRESSION(aexp))})
      algorithm
        p := Interactive.addClassAnnotation(AbsynUtil.pathToCref(classpath), Absyn.NAMEDARG("annotate",aexp)::{}, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(true);

    case ("addClassAnnotation",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(elementArgLst=annlst,eqMod=Absyn.NOMOD())))})
      algorithm
        p := SymbolTable.getAbsyn();
        absynClass := ProgramUtil.getPathedClassInProgram(classpath, p);
        absynClass := Interactive.addClassAnnotationToClass(absynClass, Absyn.ANNOTATION(annlst));
        p := ProgramUtil.updateProgram(Absyn.PROGRAM({absynClass}, if AbsynUtil.pathIsIdent(classpath) then Absyn.TOP() else Absyn.WITHIN(AbsynUtil.stripLast(classpath))), p);
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(true);

    case ("addClassAnnotation",_)
      then Values.BOOL(false);

    case ("setDocumentationAnnotation",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.STRING(str1),Values.STRING(str2)})
      algorithm
        p := SymbolTable.getAbsyn();
        nargs := List.consOnTrue(not stringEq(str1,""), Absyn.NAMEDARG("info",Absyn.STRING(System.escapedString(str1,false))), {});
        nargs := List.consOnTrue(not stringEq(str2,""), Absyn.NAMEDARG("revisions",Absyn.STRING(System.escapedString(str2,false))), nargs);
        aexp := Absyn.CALL(Absyn.CREF_IDENT("Documentation",{}),Absyn.FUNCTIONARGS({},nargs),{});
        p := Interactive.addClassAnnotation(AbsynUtil.pathToCref(classpath), Absyn.NAMEDARG("annotate",aexp)::{}, p);
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(true);

    case ("setDocumentationAnnotation",_)
      then Values.BOOL(false);

    case ("stat",{Values.STRING(str)})
      algorithm
        (b,r1,r2) := System.stat(str);
      then Values.TUPLE({Values.BOOL(b),Values.REAL(r1),Values.REAL(r2)});

    case ("regularFileExists",{Values.STRING(str)})
      algorithm
        (_,_,_,statFileType) := System.stat(str);
      then Values.BOOL(statFileType==System.StatFileType.RegularFile);

    case ("directoryExists",{Values.STRING(str)})
      algorithm
        (_,_,_,statFileType) := System.stat(str);
      then Values.BOOL(statFileType==System.StatFileType.Directory);

    case ("OpenModelicaInternal_fullPathName",{Values.STRING(str)})
      then Values.STRING(System.realpath(str));

    case ("isType",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isType(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isPackage",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isPackage(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isClass",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isClass(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isRecord",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isRecord(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isBlock",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isBlock(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isFunction",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isFunction(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isPartial",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isPartial(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isReplaceable",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        b := Interactive.isReplaceable(path, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isRedeclare",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        b := Interactive.isRedeclare(path, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isModel",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isModel(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isConnector",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isConnector(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isOptimization",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isOptimization(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isEnumeration",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isEnumeration(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isOperator",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isOperator(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isOperatorRecord",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isOperatorRecord(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isOperatorFunction",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        b := Interactive.isOperatorFunction(classpath, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("isProtectedClass",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(name)})
      algorithm
        b := Interactive.isProtectedClass(classpath, name, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("getBuiltinType",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Values.STRING(NFApi.getBuiltinType(classpath, SymbolTable.getAbsyn()));

    // if the lookup fails
    case ("getBuiltinType",{Values.CODE(Absyn.C_TYPENAME(_))})
      then Values.STRING("");

    case ("extendsFrom",
          {Values.CODE(Absyn.C_TYPENAME(classpath)),
           Values.CODE(Absyn.C_TYPENAME(baseClassPath))})
      algorithm
        paths := Interactive.getAllInheritedClasses(classpath, SymbolTable.getAbsyn());
        b := List.applyAndFold1(paths, boolOr, AbsynUtil.pathSuffixOfr, baseClassPath, false);
      then
        Values.BOOL(b);

    case ("extendsFrom",_)
      then Values.BOOL(false);

    case ("isExperiment",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Values.BOOL(isExperiment(classpath, SymbolTable.getAbsyn()));

    case ("getInheritedClasses",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        paths := Interactive.getInheritedClasses(classpath);
      then
        ValuesMake.makeCodeTypeNameArray(paths);

    case ("getInheritedClasses",_)
      then ValuesMake.makeArray({});

    case ("getComponentsTest",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(classpath, SymbolTable.getAbsyn());
        genv := Interactive.getClassEnv(SymbolTable.getAbsyn(), classpath);
        valsLst := list(getComponentInfo(c, genv, isProtected=false) for c in InteractiveUtil.getPublicComponentsInClass(absynClass));
        valsLst := listAppend(list(getComponentInfo(c, genv, isProtected=true) for c in InteractiveUtil.getProtectedComponentsInClass(absynClass)), valsLst);
      then ValuesMake.makeArray(List.flatten(valsLst));

    case ("getComponentsTest",{Values.CODE(Absyn.C_TYPENAME(_))})
      then ValuesMake.makeArray({});

    case ("getSimulationOptions",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.REAL(startTime),Values.REAL(stopTime),Values.REAL(tolerance),Values.INTEGER(numberOfIntervals),Values.REAL(interval)})
      algorithm
        if numberOfIntervals == 0 and interval > 0.0 then
          numberOfIntervals := integer(ceil((stopTime - startTime)/interval));
        else
          interval := (stopTime - startTime) / max(numberOfIntervals, 1);
        end if;
        simOpt := InteractiveTypes.SIMULATION_OPTIONS(DAE.RCONST(startTime),DAE.RCONST(stopTime),DAE.ICONST(numberOfIntervals),DAE.RCONST(interval),DAE.RCONST(tolerance),DAE.SCONST(""),DAE.SCONST(""),DAE.SCONST(""),DAE.SCONST(""),DAE.SCONST(""),DAE.SCONST(""),DAE.SCONST(""));
        simOpt := buildSimulationOptionsFromModelExperimentAnnotation(classpath, "", SOME(simOpt));
        startTime := Expression.toReal(simOpt.startTime);
        stopTime := Expression.toReal(simOpt.stopTime);
        tolerance := Expression.toReal(simOpt.tolerance);
        // An Interval longer than the experiment is kept; simulate() then runs one step to stopTime.
        numberOfIntervals := max(Expression.expInt(simOpt.numberOfIntervals), 1);
        interval := Expression.toReal(simOpt.stepSize);
      then
        Values.TUPLE({Values.REAL(startTime), Values.REAL(stopTime), Values.REAL(tolerance), Values.INTEGER(numberOfIntervals), Values.REAL(interval)});

    case ("getModelFigures",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      then getModelFigures(classpath, SymbolTable.getAbsyn());

    case ("getAnnotationNamedModifiers",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.STRING(annotationname)})
      then getAnnotationNamedModifiers(classpath, annotationname, SymbolTable.getAbsyn());

     case ("getAnnotationModifierValue",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.STRING(annotationname),Values.STRING(modifiername)})
       then getAnnotationModifierValue(classpath, annotationname, modifiername, SymbolTable.getAbsyn());

    case ("searchClassNames",{Values.STRING(str), Values.BOOL(b)})
      algorithm
        (_,paths) := ProgramUtil.getClassNamesRecursive(NONE(),SymbolTable.getAbsyn(),false,false,{});
        paths := listReverse(paths);
        vals := List.map(paths,ValuesMake.makeCodeTypeName);
        vals := searchClassNames(vals, str, b, SymbolTable.getAbsyn());
      then
        ValuesMake.makeArray(vals);

    case ("getAvailableLibraries",{})
      algorithm
        PackageManagement.installCachedPackages();
        files := PackageManagement.getInstalledLibraries();
      then
        ValuesMake.makeArray(List.map(files, ValuesMake.makeString));

    case ("getAvailableLibraryVersions",{Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT(str1)))})
      algorithm
        PackageManagement.installCachedPackages();
        files := PackageManagement.getInstalledLibraryVersions(str1);
      then
        ValuesMake.makeArray(List.map(files, ValuesMake.makeString));

    case ("installPackage",{Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT(str1))), Values.STRING(str2), Values.BOOL(b)})
      algorithm
        (b, files) := PackageManagement.installPackage(str1, str2, b, wasmABI=CodegenWasmJitFunctions.prebuiltExternalsABI());
        CodegenWasmJitFunctions.precompilePrebuiltModules(files);
      then Values.BOOL(b);

    case ("installPackage",{Values.CODE(Absyn.C_TYPENAME(path as Absyn.QUALIFIED())), _, _})
      algorithm
        Error.addMessage(Error.ERROR_PKG_NOT_IDENT, {AbsynUtil.pathString(path)});
      then
        Values.BOOL(false);

    case ("installPackage",_)
      then Values.BOOL(false);

    case ("updatePackageIndex",{})
      then Values.BOOL(PackageManagement.updateIndex());

    case ("installWasmToolchain",{Values.BOOL(b)})
      then Values.STRING(PackageManagement.installWasmToolchain(b));

    case ("upgradeInstalledPackages",{Values.BOOL(b)})
      then Values.BOOL(PackageManagement.upgradeInstalledPackages(b, wasmABI=CodegenWasmJitFunctions.prebuiltExternalsABI()));

    case ("getAvailablePackageVersions",{Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT(str1))), Values.STRING(str2)})
      then ValuesMake.makeArray(list(ValuesMake.makeString(s) for s in PackageManagement.versionsThatProvideTheWanted(str1, str2, true)));

    case ("getAvailablePackageVersions",_)
      then ValuesMake.makeArray({});

    case ("getAvailablePackageConversionsFrom",{Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT(str1))), Values.STRING(str2)})
      then ValuesMake.makeStringArray(PackageManagement.versionsThatConvertFromTheWanted(str1, str2, false, Interactive.libraryMetadata));

    case ("getAvailablePackageConversionsFrom",_)
      then ValuesMake.makeArray({});

    case ("getAvailablePackageConversionsTo",{Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT(str1))), Values.STRING(str2)})
      then ValuesMake.makeStringArray(PackageManagement.versionsThatConvertToTheWanted(str1, str2, false, Interactive.libraryMetadata));

    case ("getAvailablePackageConversionsTo",_)
      then ValuesMake.makeArray({});

    case ("getUses",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        absynClass as Absyn.CLASS() := ProgramUtil.getPathedClassInProgram(classpath, SymbolTable.getAbsyn());
        uses := Interactive.getUsesAnnotation(Absyn.PROGRAM({absynClass},Absyn.TOP()));
      then
        ValuesMake.makeArray(List.map(uses,makeUsesArray));

    case ("getConversionsFromVersions",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        absynClass as Absyn.CLASS() := ProgramUtil.getPathedClassInProgram(classpath, SymbolTable.getAbsyn());
        (withoutConversion,withConversion) := Interactive.getConversionAnnotation(absynClass);
      then
        Values.TUPLE({ValuesMake.makeArray(List.map(withoutConversion,ValuesMake.makeString)), ValuesMake.makeArray(List.map(withConversion,ValuesMake.makeString))});

    case ("getDerivedClassModifierNames",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(classpath, SymbolTable.getAbsyn());
        args := Interactive.getDerivedClassModifierNames(absynClass);
        vals := List.map(args, ValuesMake.makeString);
      then
        ValuesMake.makeArray(vals);

    case ("getDerivedClassModifierValue",{Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(classpath, SymbolTable.getAbsyn());
        str := Interactive.getDerivedClassModifierValue(absynClass, path);
      then
        Values.STRING(str);

    case ("readSimulationResult",{Values.STRING(filename),Values.ARRAY(valueLst=cvars),Values.INTEGER(size)})
      algorithm
        vars_1 := List.map(cvars, ValuesUtil.printCodeVariableName);
        filename := Util.absoluteOrRelative(filename);
      then
        SimulationResults.readDataset(filename, vars_1, size);

    case ("readSimulationResult",_)
      algorithm
        Error.addMessage(Error.SCRIPT_READ_SIM_RES_ERROR, {});
      then
        Values.META_FAIL();

    case ("readSimulationResultSize",{Values.STRING(filename)})
      algorithm
        filename := Util.absoluteOrRelative(filename);
        i := SimulationResults.readSimulationResultSize(filename);
      then
        Values.INTEGER(i);

    case ("readSimulationResultVars",{Values.STRING(filename),Values.BOOL(b1),Values.BOOL(b2),Values.BOOL(b3)})
      algorithm
        filename := Util.absoluteOrRelative(filename);
        args := SimulationResults.readVariables(filename, b1, b2, b3);
        vals := List.map(args, ValuesMake.makeString);
      then
        ValuesMake.makeArray(vals);

    case ("compareSimulationResults",{Values.STRING(filename),Values.STRING(filename_1),Values.STRING(filename2),Values.REAL(x1),Values.REAL(x2),Values.ARRAY(valueLst=cvars)})
      algorithm
        Error.addMessage(Error.DEPRECATED_API_CALL, {"compareSimulationResults", "diffSimulationResults"});
        filename := Util.absoluteOrRelative(filename);
        filename_1 := Testsuite.friendlyPath(filename_1);
        filename_1 := Util.absoluteOrRelative(filename_1);
        filename2 := Util.absoluteOrRelative(filename2);
        vars_1 := List.map(cvars, ValuesUtil.extractValueString);
        strings := SimulationResults.cmpSimulationResults(Testsuite.isRunning(),filename,filename_1,filename2,x1,x2,vars_1);
        cvars := List.map(strings,ValuesMake.makeString);
      then
        ValuesMake.makeArray(cvars);

    case ("compareSimulationResults",_)
      then Values.STRING("Error in compareSimulationResults");

    case ("deltaSimulationResults",{Values.STRING(filename),Values.STRING(filename_1),Values.STRING(method_str),Values.ARRAY(valueLst=cvars)})
      algorithm
        filename := Util.absoluteOrRelative(filename);
        filename_1 := Testsuite.friendlyPath(filename_1);
        filename_1 := Util.absoluteOrRelative(filename_1);
        vars_1 := List.map(cvars, ValuesUtil.extractValueString);
        val := SimulationResults.deltaSimulationResults(filename,filename_1,method_str,vars_1);
      then
        Values.REAL(val);

    case ("deltaSimulationResults",_)
      then Values.STRING("Error in deltaSimulationResults");

    case ("filterSimulationResults",{Values.STRING(filename),Values.STRING(filename_1),Values.ARRAY(valueLst=cvars),Values.INTEGER(numberOfIntervals),Values.BOOL(b),Values.BOOL(hintReadAllVars)})
      algorithm
        vars_1 := List.map(cvars, ValuesUtil.extractValueString);
        b := SimulationResults.filterSimulationResults(filename,filename_1,vars_1,numberOfIntervals,b,hintReadAllVars=hintReadAllVars);
      then
        Values.BOOL(b);

    case ("filterSimulationResults",_)
      then Values.BOOL(false);

    case ("diffSimulationResults",{Values.STRING(filename),Values.STRING(filename_1),Values.STRING(filename2),Values.REAL(reltol),Values.REAL(reltolDiffMinMax),Values.REAL(rangeDelta),Values.ARRAY(valueLst=cvars),Values.BOOL(b),Values.ENUM_LITERAL(index=i)})
      algorithm
        filename := Util.absoluteOrRelative(filename);
        filename_1 := Testsuite.friendlyPath(filename_1);
        filename_1 := Util.absoluteOrRelative(filename_1);
        filename2 := Util.absoluteOrRelative(filename2);
        vars_1 := List.map(cvars, ValuesUtil.extractValueString);
        (b,strings) := SimulationResults.diffSimulationResults(Testsuite.isRunning(),filename,filename_1,filename2,reltol,reltolDiffMinMax,rangeDelta,i-1,vars_1,b);
        cvars := List.map(strings,ValuesMake.makeString);
        v1 := ValuesMake.makeArray(cvars);
      then
        Values.TUPLE({Values.BOOL(b),v1});

    case ("diffSimulationResults",_)
      algorithm
        v := ValuesMake.makeArray({});
      then
        Values.TUPLE({Values.BOOL(false),v});

    case ("diffSimulationResultsHtml",{Values.STRING(str),Values.STRING(filename),Values.STRING(filename_1),Values.REAL(reltol),Values.REAL(reltolDiffMinMax),Values.REAL(rangeDelta)})
      algorithm
        filename := Util.absoluteOrRelative(filename);
        filename_1 := Testsuite.friendlyPath(filename_1);
        filename_1 := Util.absoluteOrRelative(filename_1);
        str := SimulationResults.diffSimulationResultsHtml(Testsuite.isRunning(),filename,filename_1,reltol,reltolDiffMinMax,rangeDelta,str);
      then
        Values.STRING(str);

    case ("diffSimulationResultsHtml",_)
      then Values.STRING("");

    case ("checkTaskGraph",{Values.STRING(filename),Values.STRING(filename_1)})
      algorithm
        pwd := System.pwd();
        pd := Autoconf.pathDelimiter;
        filename := if StringUtil.startsWith(filename, "/") then filename else stringAppendList({pwd,pd,filename});
        filename_1 := if StringUtil.startsWith(filename_1, "/") then filename_1 else stringAppendList({pwd,pd,filename_1});
        strings := TaskGraphResults.checkTaskGraph(filename, filename_1);
        cvars := List.map(strings,ValuesMake.makeString);
      then
        ValuesMake.makeArray(cvars);

    case ("checkTaskGraph",_)
      then Values.STRING("Error in checkTaskGraph");

    case ("checkCodeGraph",{Values.STRING(filename),Values.STRING(filename_1)})
      algorithm
        pwd := System.pwd();
        pd := Autoconf.pathDelimiter;
        filename := if StringUtil.startsWith(filename, "/") then filename else stringAppendList({pwd,pd,filename});
        filename_1 := if StringUtil.startsWith(filename_1, "/") then filename_1 else stringAppendList({pwd,pd,filename_1});
        strings := TaskGraphResults.checkCodeGraph(filename, filename_1);
        cvars := List.map(strings,ValuesMake.makeString);
      then
        ValuesMake.makeArray(cvars);

    case ("checkCodeGraph",_)
      then Values.STRING("Error in checkCodeGraph");

    //plotAll(model)
    case ("plotAll",
        {
          Values.BOOL(externalWindow),
          Values.STRING(filename),
          Values.STRING(title),
          Values.STRING(gridStr),
          Values.BOOL(logX),
          Values.BOOL(logY),
          Values.STRING(xLabel),
          Values.STRING(yLabel),
          Values.ARRAY(valueLst={Values.REAL(x1),Values.REAL(x2)}),
          Values.ARRAY(valueLst={Values.REAL(y1),Values.REAL(y2)}),
          Values.REAL(curveWidth),
          Values.INTEGER(curveStyle),
          Values.STRING(legendPosition),
          Values.STRING(footer),
          Values.BOOL(autoScale),
          Values.BOOL(forceOMPlot),
          Values.STRING(yAxis),
          Values.STRING(yLabelRight),
          Values.ARRAY(valueLst={Values.REAL(y1R),Values.REAL(y2R)}),
          Values.BOOL(stackCurves),
          Values.STRING(str)
        })
      algorithm
        filename := currentSimulationResult(filename);
        if stringEmpty(str) then
          showPlot("plotAll", {}, externalWindow, filename, title, gridStr, logX, logY, xLabel, yLabel, x1, x2, y1, y2,
            curveWidth, curveStyle, legendPosition, footer, autoScale, forceOMPlot, yAxis, yLabelRight, y1R, y2R, stackCurves);
          b := true;
        else
          vars_1 := list(s for s guard not (stringEq(s, "time") or StringUtil.startsWith(s, "$")) in SimulationResults.readVariables(filename, false, false));
          b := SimulationResults.plotFigure(plotFigureJSON(list(("time", s) for s in vars_1), stackCurves, title, logX, logY, xLabel, yLabel,
            x1, x2, y1, y2, curveWidth, curveStyle), filename, str, 800, 450, legendPosition);
        end if;
      then
        Values.BOOL(b);

    case ("plotAll",_)
      then Values.BOOL(false);

    // plot(x, model)
    case ("plot",
        {
          Values.ARRAY(valueLst = cvars),
          Values.BOOL(externalWindow),
          Values.STRING(filename),
          Values.STRING(title),
          Values.STRING(gridStr),
          Values.BOOL(logX),
          Values.BOOL(logY),
          Values.STRING(xLabel),
          Values.STRING(yLabel),
          Values.ARRAY(valueLst={Values.REAL(x1),Values.REAL(x2)}),
          Values.ARRAY(valueLst={Values.REAL(y1),Values.REAL(y2)}),
          Values.REAL(curveWidth),
          Values.INTEGER(curveStyle),
          Values.STRING(legendPosition),
          Values.STRING(footer),
          Values.BOOL(autoScale),
          Values.BOOL(forceOMPlot),
          Values.STRING(yAxis),
          Values.STRING(yLabelRight),
          Values.ARRAY(valueLst={Values.REAL(y1R),Values.REAL(y2R)}),
          Values.BOOL(stackCurves),
          Values.STRING(str)
        })
      algorithm
        vars_1 := List.map(cvars, ValuesUtil.printCodeVariableName);
        filename := currentSimulationResult(filename);
        if stringEmpty(str) then
          showPlot("plot", vars_1, externalWindow, filename, title, gridStr, logX, logY, xLabel, yLabel, x1, x2, y1, y2,
            curveWidth, curveStyle, legendPosition, footer, autoScale, forceOMPlot, yAxis, yLabelRight, y1R, y2R, stackCurves);
          b := true;
        else
          b := SimulationResults.plotFigure(plotFigureJSON(list(("time", s) for s in vars_1), stackCurves, title, logX, logY, xLabel, yLabel,
            x1, x2, y1, y2, curveWidth, curveStyle), filename, str, 800, 450, legendPosition);
        end if;
      then
        Values.BOOL(b);

    case ("plot",_)
      then Values.BOOL(false);

    case ("val",{cvar,Values.REAL(timeStamp),Values.STRING(filename)})
      algorithm
        filename := currentSimulationResult(filename);
        varNameStr := ValuesUtil.printCodeVariableName(cvar);
        val := SimulationResults.val(filename,varNameStr,timeStamp);
      then
        Values.REAL(val);

    case ("closeSimulationResultFile",_)
      algorithm
        SimulationResults.close();
      then
        Values.BOOL(true);

    case ("getParameterNames",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        strings := Interactive.getParameterNames(path, SymbolTable.getAbsyn());
        vals := List.map(strings, ValuesMake.makeString);
      then
        ValuesMake.makeArray(vals);

    case ("getParameterValue",{Values.CODE(Absyn.C_TYPENAME(path)),Values.STRING(str1)})
      algorithm
        str2 := Interactive.getComponentBinding(path, str1, SymbolTable.getAbsyn());
      then
        Values.STRING(str2);

    case ("setParameterValue", {Values.CODE(Absyn.C_TYPENAME(classpath)),
        Values.CODE(Absyn.C_TYPENAME(path)), Values.CODE(Absyn.C_EXPRESSION(aexp))})
      algorithm
        (p, b) := InteractiveUtil.setElementModifier(classpath, path,
          Absyn.Modification.CLASSMOD({}, Absyn.EqMod.EQMOD(aexp, Absyn.dummyInfo)), SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(b);

    case ("getComponentModifierNames",{Values.CODE(Absyn.C_TYPENAME(path)),Values.STRING(str1)})
      algorithm
        strings := Interactive.getComponentModifierNames(path, str1, SymbolTable.getAbsyn());
        vals := List.map(strings, ValuesMake.makeString);
      then
        ValuesMake.makeArray(vals);

    case ("getComponentModifierValue",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        cr := AbsynUtil.pathToCref(path);
        if AbsynUtil.crefIsIdent(cr) then
          Absyn.CREF_IDENT(name = s1) := cr;
          str := Interactive.getComponentBinding(classpath, s1, SymbolTable.getAbsyn());
        else
          s1 := AbsynUtil.crefFirstIdent(cr);
          cr := AbsynUtil.crefStripFirst(cr);
          str := Interactive.getComponentModifierValue(AbsynUtil.pathToCref(classpath), Absyn.CREF_IDENT(s1, {}), cr, SymbolTable.getAbsyn());
        end if;
      then
        Values.STRING(str);

    case ("getComponentModifierValues",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        cr := AbsynUtil.pathToCref(path);
        if AbsynUtil.crefIsIdent(cr) then
          Absyn.CREF_IDENT(name = s1) := cr;
          str := Interactive.getComponentBinding(classpath, s1, SymbolTable.getAbsyn());
        else
          s1 := AbsynUtil.crefFirstIdent(cr);
          cr := AbsynUtil.crefStripFirst(cr);
          str := Interactive.getComponentModifierValues(AbsynUtil.pathToCref(classpath), Absyn.CREF_IDENT(s1, {}), cr, SymbolTable.getAbsyn());
        end if;
      then
        Values.STRING(str);

    case ("setElementModifierValue",
          {Values.CODE(Absyn.C_TYPENAME(classpath)),
           Values.CODE(Absyn.C_TYPENAME(path)),
           Values.CODE(Absyn.C_MODIFICATION(modification = mod))})
      algorithm
        (p, b) := InteractiveUtil.setElementModifier(classpath, path, mod, SymbolTable.getAbsyn());
        if b then
          SymbolTable.setAbsynClass(p, ProgramUtil.getPathedClassInProgram(classpath, p), classpath);
        else
          SymbolTable.setAbsyn(p);
        end if;
      then
        Values.BOOL(b);

    case ("getExtendsModifierValue",
          {Values.CODE(Absyn.C_TYPENAME(classpath)),
           Values.CODE(Absyn.C_TYPENAME(baseClassPath)),
           Values.CODE(Absyn.C_TYPENAME(path))})
      then Interactive.getExtendsModifierValue(classpath, baseClassPath, path, SymbolTable.getAbsyn());

    case ("setExtendsModifierValue",
          {Values.CODE(Absyn.C_TYPENAME(classpath)),
           Values.CODE(Absyn.C_TYPENAME(baseClassPath)),
           Values.CODE(Absyn.C_TYPENAME(path)),
           Values.CODE(Absyn.C_MODIFICATION(modification = mod))})
      algorithm
        (p, b) := InteractiveUtil.setExtendsModifier(classpath, baseClassPath, path, mod, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("setExtendsModifier",
          {Values.CODE(Absyn.C_TYPENAME(classpath)),
           Values.CODE(Absyn.C_TYPENAME(baseClassPath)),
           Values.CODE(Absyn.C_MODIFICATION(modification = mod))})
      algorithm
        (p, b) := InteractiveUtil.setExtendsModifier(classpath, baseClassPath, Absyn.Path.IDENT("_"), mod, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("isExtendsModifierFinal",
          {Values.CODE(Absyn.C_TYPENAME(classpath)),
           Values.CODE(Absyn.C_TYPENAME(baseClassPath)),
           Values.CODE(Absyn.C_TYPENAME(path))})
      then Interactive.isExtendsModifierFinal(classpath, baseClassPath, path, SymbolTable.getAbsyn());

    case ("removeComponentModifiers",
        Values.CODE(Absyn.C_TYPENAME(path))::
      Values.STRING(str1)::
      Values.BOOL(keepRedeclares)::_)
      algorithm
        (p,b) := Interactive.removeComponentModifiers(path, str1, SymbolTable.getAbsyn(), keepRedeclares);
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("getElementModifierNames",{Values.CODE(Absyn.C_TYPENAME(path)),Values.STRING(str1)})
      algorithm
        strings := InteractiveUtil.getElementModifierNames(path, str1, SymbolTable.getAbsyn());
        vals := List.map(strings, ValuesMake.makeString);
      then
        ValuesMake.makeArray(vals);

    case ("getElementModifierValue",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        cr := AbsynUtil.pathToCref(path);
        if AbsynUtil.crefIsIdent(cr) then
          Absyn.CREF_IDENT(name = s1) := cr;
          str := InteractiveUtil.getElementBinding(classpath, s1, SymbolTable.getAbsyn());
        else
          s1 := AbsynUtil.crefFirstIdent(cr);
          cr := AbsynUtil.crefStripFirst(cr);
          str := InteractiveUtil.getElementModifierValue(AbsynUtil.pathToCref(classpath), Absyn.CREF_IDENT(s1, {}), cr, SymbolTable.getAbsyn());
        end if;
      then
        Values.STRING(str);

    case ("getElementModifierValues",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        cr := AbsynUtil.pathToCref(path);
        if AbsynUtil.crefIsIdent(cr) then
          Absyn.CREF_IDENT(name = s1) := cr;
          str := InteractiveUtil.getElementBinding(classpath, s1, SymbolTable.getAbsyn());
        else
          s1 := AbsynUtil.crefFirstIdent(cr);
          cr := AbsynUtil.crefStripFirst(cr);
          str := InteractiveUtil.getElementModifierValues(AbsynUtil.pathToCref(classpath), Absyn.CREF_IDENT(s1, {}), cr, SymbolTable.getAbsyn());
        end if;
      then
        Values.STRING(str);

    case ("removeElementModifiers",
        Values.CODE(Absyn.C_TYPENAME(path))::
      Values.STRING(str1)::
      Values.BOOL(keepRedeclares)::_)
      algorithm
        (p,b) := InteractiveUtil.removeElementModifiers(path, str1, SymbolTable.getAbsyn(), keepRedeclares);
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("removeExtendsModifiers",
          Values.CODE(Absyn.C_TYPENAME(classpath))::
          Values.CODE(Absyn.C_TYPENAME(baseClassPath))::
          Values.BOOL(keepRedeclares)::_)
      algorithm
        (p,b) := Interactive.removeExtendsModifiers(classpath, baseClassPath, SymbolTable.getAbsyn(), keepRedeclares);
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("getInstantiatedParametersAndValues",{Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        (outCache,_,odae) := runFrontEnd(outCache,inEnv,classpath,true);
        strings := Interactive.getInstantiatedParametersAndValues(odae);
        vals := List.map(strings, ValuesMake.makeString);
      then
        ValuesMake.makeArray(vals);

    case ("getInstantiatedParametersAndValues",_)
      algorithm
        Error.addCompilerWarning("getInstantiatedParametersAndValues failed to instantiate the model.");
      then
        ValuesMake.makeArray({});

    case ("updateConnection",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.STRING(str1), Values.STRING(str2),Values.CODE(Absyn.C_EXPRESSION(aexp))})
      algorithm
        p := InteractiveUtil.updateConnectionAnnotation(AbsynUtil.pathToCref(classpath), str1, str2, Absyn.NAMEDARG("annotate",aexp)::{}, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(true);

    case ("updateConnection",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.STRING(str1), Values.STRING(str2),
                              Values.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(elementArgLst=annlst,eqMod=Absyn.NOMOD())))})
      algorithm
        p := SymbolTable.getAbsyn();
        absynClass := ProgramUtil.getPathedClassInProgram(classpath, p);
        absynClass := InteractiveUtil.updateConnectionAnnotationInClass(absynClass, str1, str2, Absyn.ANNOTATION(annlst));
        p := ProgramUtil.updateProgram(Absyn.PROGRAM({absynClass}, if AbsynUtil.pathIsIdent(classpath) then Absyn.TOP() else Absyn.WITHIN(AbsynUtil.stripLast(classpath))), p);
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(true);

    case ("updateConnection",_) then Values.BOOL(false);

    case ("updateConnectionAnnotation",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.STRING(str1), Values.STRING(str2),Values.STRING(annStr)})
      algorithm
        istmts := Parser.parsestringexp("__dummy(" + annStr + ");");
        GlobalScript.ISTMTS(interactiveStmtLst = {GlobalScript.IEXP(exp = aexp)}) := istmts;
        Absyn.CALL(functionArgs = Absyn.FUNCTIONARGS(argNames = nargs)) := aexp;
        Absyn.NAMEDARG(argValue = Absyn.CODE(Absyn.C_MODIFICATION(Absyn.CLASSMOD(elementArgLst=annlst,eqMod=Absyn.NOMOD())))) := listHead(nargs);
        p := SymbolTable.getAbsyn();
        absynClass := ProgramUtil.getPathedClassInProgram(classpath, p);
        absynClass := InteractiveUtil.updateConnectionAnnotationInClass(absynClass, str1, str2, Absyn.ANNOTATION(annlst));
        p := ProgramUtil.updateProgram(Absyn.PROGRAM({absynClass}, if AbsynUtil.pathIsIdent(classpath) then Absyn.TOP() else Absyn.WITHIN(AbsynUtil.stripLast(classpath))), p);
        SymbolTable.setAbsynClass(p, absynClass, classpath);
      then
        Values.BOOL(true);

    case ("updateConnectionAnnotation",_) then Values.BOOL(false);

    case ("updateConnectionNames",{Values.CODE(Absyn.C_TYPENAME(classpath)),Values.STRING(str1), Values.STRING(str2),
                                           Values.STRING(str3), Values.STRING(str4)})
      algorithm
        (b, p) := InteractiveUtil.updateConnectionNames(classpath, str1, str2, str3, str4, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("updateConnectionNames",_) then Values.BOOL(false);

    case ("getConnectionCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        access := Interactive.checkAccessAnnotationAndEncryption(path, SymbolTable.getAbsyn());
        if access >= Access.diagram then
          n := listLength(Interactive.getConnections(absynClass));
        else
          Error.addMessage(Error.ACCESS_ENCRYPTED_PROTECTED_CONTENTS, {});
          n := 0;
        end if;
      then
        Values.INTEGER(n);

    case ("getConnectionCount",_) then Values.INTEGER(0);

    case ("getNthConnection",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        access := Interactive.checkAccessAnnotationAndEncryption(path, SymbolTable.getAbsyn());
        if access >= Access.diagram then
          vals := Interactive.getNthConnection(AbsynUtil.pathToCref(path), SymbolTable.getAbsyn(), n);
        else
          Error.addMessage(Error.ACCESS_ENCRYPTED_PROTECTED_CONTENTS, {});
          vals := {};
        end if;
      then
        ValuesMake.makeArray(vals);

    case ("getNthConnection",_) then ValuesMake.makeArray({});

    case ("getConnectionList", {Values.CODE(Absyn.C_TYPENAME(path))})
      then getConnectionList(path);

    case ("getAlgorithmCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        n := listLength(getAlgorithms(absynClass));
      then
        Values.INTEGER(n);

    case ("getAlgorithmCount",_) then Values.INTEGER(0);

    case ("getNthAlgorithm",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        str := getNthAlgorithm(absynClass, n);
      then
        Values.STRING(str);

    case ("getNthAlgorithm",_) then Values.STRING("");

    case ("getInitialAlgorithmCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        n := listLength(getInitialAlgorithms(absynClass));
      then
        Values.INTEGER(n);

    case ("getInitialAlgorithmCount",_) then Values.INTEGER(0);

    case ("getNthInitialAlgorithm",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        str := getNthInitialAlgorithm(absynClass, n);
      then
        Values.STRING(str);

    case ("getNthInitialAlgorithm",_) then Values.STRING("");

    case ("getAlgorithmItemsCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        n := getAlgorithmItemsCount(absynClass);
      then
        Values.INTEGER(n);

    case ("getAlgorithmItemsCount",_) then Values.INTEGER(0);

    case ("getNthAlgorithmItem",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        str := getNthAlgorithmItem(absynClass, n);
      then
        Values.STRING(str);

    case ("getNthAlgorithmItem",_) then Values.STRING("");

    case ("getInitialAlgorithmItemsCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        n := getInitialAlgorithmItemsCount(absynClass);
      then
        Values.INTEGER(n);

    case ("getInitialAlgorithmItemsCount",_) then Values.INTEGER(0);

    case ("getNthInitialAlgorithmItem",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        str := getNthInitialAlgorithmItem(absynClass, n);
      then
        Values.STRING(str);

    case ("getNthInitialAlgorithmItem",_) then Values.STRING("");

    case ("getEquationCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        n := listLength(getEquations(absynClass));
      then
        Values.INTEGER(n);

    case ("getEquationCount",_) then Values.INTEGER(0);

    case ("getNthEquation",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        str := getNthEquation(absynClass, n);
      then
        Values.STRING(str);

    case ("getNthEquation",_) then Values.STRING("");

    case ("getInitialEquationCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        n := listLength(getInitialEquations(absynClass));
      then
        Values.INTEGER(n);

    case ("getInitialEquationCount",_) then Values.INTEGER(0);

    case ("getNthInitialEquation",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        str := getNthInitialEquation(absynClass, n);
      then
        Values.STRING(str);

    case ("getNthInitialEquation",_) then Values.STRING("");

    case ("getEquationItemsCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        n := getEquationItemsCount(absynClass);
      then
        Values.INTEGER(n);

    case ("getEquationItemsCount",_) then Values.INTEGER(0);

    case ("getNthEquationItem",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        str := getNthEquationItem(absynClass, n);
      then
        Values.STRING(str);

    case ("getNthEquationItem",_) then Values.STRING("");

    case ("getInitialEquationItemsCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        n := getInitialEquationItemsCount(absynClass);
      then
        Values.INTEGER(n);

    case ("getInitialEquationItemsCount",_) then Values.INTEGER(0);

    case ("getNthInitialEquationItem",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        str := getNthInitialEquationItem(absynClass, n);
      then
        Values.STRING(str);

    case ("getNthInitialEquationItem",_) then Values.STRING("");

    case ("getAnnotationCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        n := getAnnotationCount(absynClass);
      then
        Values.INTEGER(n);

    case ("getAnnotationCount",_) then Values.INTEGER(0);

    case ("getNthAnnotationString",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        str := getNthAnnotationString(absynClass, n);
      then
        Values.STRING(str);

    case ("getNthAnnotationString",_) then Values.STRING("");

    case ("getImportCount",{Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        n := getImportCount(absynClass);
      then
        Values.INTEGER(n);

    case ("getImportCount",_) then Values.INTEGER(0);

    case ("getNthImport",{Values.CODE(Absyn.C_TYPENAME(path)),Values.INTEGER(n)})
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(path, SymbolTable.getAbsyn());
        vals := getNthImport(absynClass, n);
      then
        ValuesMake.makeArray(vals);

    case ("getNthImport",_) then ValuesMake.makeArray({});

    // plotParametric
    case ("plotParametric",
        {
          cvar,
          cvar2,
          Values.BOOL(externalWindow),
          Values.STRING(filename),
          Values.STRING(title),
          Values.STRING(gridStr),
          Values.BOOL(logX),
          Values.BOOL(logY),
          Values.STRING(xLabel),
          Values.STRING(yLabel),
          Values.ARRAY(valueLst={Values.REAL(x1),Values.REAL(x2)}),
          Values.ARRAY(valueLst={Values.REAL(y1),Values.REAL(y2)}),
          Values.REAL(curveWidth),
          Values.INTEGER(curveStyle),
          Values.STRING(legendPosition),
          Values.STRING(footer),
          Values.BOOL(autoScale),
          Values.BOOL(forceOMPlot),
          Values.STRING(yAxis),
          Values.STRING(yLabelRight),
          Values.ARRAY(valueLst={Values.REAL(y1R),Values.REAL(y2R)}),
          Values.STRING(str)
        })
      algorithm
        str1 := ValuesUtil.printCodeVariableName(cvar);
        str2 := ValuesUtil.printCodeVariableName(cvar2);
        filename := currentSimulationResult(filename);
        if stringEmpty(str) then
          showPlot("plotParametric", {str1, str2}, externalWindow, filename, title, gridStr, logX, logY, xLabel, yLabel, x1, x2, y1, y2,
            curveWidth, curveStyle, legendPosition, footer, autoScale, forceOMPlot, yAxis, yLabelRight, y1R, y2R, false);
          b := true;
        else
          b := SimulationResults.plotFigure(plotFigureJSON({(str1, str2)}, false, title, logX, logY, xLabel, yLabel,
            x1, x2, y1, y2, curveWidth, curveStyle), filename, str, 800, 450, legendPosition);
        end if;
      then
        Values.BOOL(b);

    case ("plotFigure",
        {
          v as Values.RECORD(),
          Values.STRING(str),
          Values.STRING(filename),
          Values.INTEGER(x),
          Values.INTEGER(y),
          Values.ENUM_LITERAL(name = path)
        })
      algorithm
        legendPosition := AbsynUtil.pathLastIdent(path);
        filename := currentSimulationResult(filename);
        if stringEmpty(str) then
          showFigure(v, filename, legendPosition);
          b := true;
        else
          b := SimulationResults.plotFigure(ValuesDump.valStringJSON(v), filename, str, x, y, legendPosition);
        end if;
      then
        Values.BOOL(b);

    case ("plotFigure",_)
      then Values.BOOL(false);

    case ("plotParametric",_)
      then Values.BOOL(false);

    case ("dumpXMLDAE",vals)
      algorithm
        (outCache,xml_filename) := dumpXMLDAE(outCache,inEnv,vals, msg);
      then
        ValuesMake.makeTuple({Values.BOOL(true),Values.STRING(xml_filename)});

    case ("dumpXMLDAE",_)
      then
        ValuesMake.makeTuple({Values.BOOL(false),Values.STRING("")});

    case ("solveLinearSystem",{Values.ARRAY(valueLst=vals),v})
      algorithm
        (realVals,i) := System.dgesv(List.map(vals,ValuesUtil.arrayValueReals),ValuesUtil.arrayValueReals(v));
        v := ValuesMake.makeArray(List.map(realVals,ValuesMake.makeReal));
      then
        Values.TUPLE({v,Values.INTEGER(i)});

    case ("solveLinearSystem",{_,v,_,_})
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{"Unknown input to solveLinearSystem scripting function"});
      then
        Values.TUPLE({v,Values.INTEGER(-1)});

    case ("relocateFunctions",{Values.STRING(str), v as Values.ARRAY()})
      algorithm
        relocatableFunctionsTuple := {};
        for varr in v.valueLst loop
          Values.ARRAY(valueLst={Values.STRING(s1),Values.STRING(s2)}) := varr;
          relocatableFunctionsTuple := (s1,s2)::relocatableFunctionsTuple;
        end for;
        b := System.relocateFunctions(str, relocatableFunctionsTuple);
      then
        Values.BOOL(b);

    case ("interactiveDumpAbsynToJL",{})
      algorithm
        str := Tpl.tplString(AbsynJLDumpTpl.dump, SymbolTable.getAbsyn());
      then
        Values.STRING(str);

    case ("relocateFunctions",_) then Values.BOOL(false);

    case ("runConversionScript", {Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(str)})
      then runConversionScript(path, str);

    case ("convertPackageToLibrary", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(str)})
      then convertPackageToLibrary(classpath, path, str);

    case ("getModelInstance", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(str), Values.BOOL(b)})
      then NFApi.getModelInstance(classpath, path, str, b);

    case ("getModelInstanceAnnotation", {Values.CODE(Absyn.C_TYPENAME(classpath)), v as Values.ARRAY(), Values.BOOL(b)})
      then NFApi.getModelInstanceAnnotation(classpath, ValuesUtil.arrayValueStrings(v), b);

    case ("getModelInstanceReference", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(str)})
      then NFApi.getModelInstanceReference(classpath, path, str);

    case ("getModelInstanceAnnotationReference", {Values.CODE(Absyn.C_TYPENAME(classpath)), v as Values.ARRAY()})
      then NFApi.getModelInstanceAnnotationReference(classpath, ValuesUtil.arrayValueStrings(v));

    case ("releaseModelInstanceReference", {Values.INTEGER(i)})
      then NFApi.releaseModelInstanceReference(i);

    case ("modifierToJSON", {Values.STRING(str), Values.BOOL(b)})
      then NFApi.modifierToJSON(str, b);

    case ("storeAST", {})
      then Values.INTEGER(SymbolTable.storeAST());

    case ("restoreAST", {Values.INTEGER(integer = n)})
      then Values.BOOL(SymbolTable.restoreAST(n));

    case ("qualifyPath", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path))})
      then ValuesMake.makeCodeTypeName(NFApi.mkFullyQual(SymbolTable.getAbsyn(), classpath, path));

    case ("getElementAnnotation", {Values.CODE(Absyn.C_TYPENAME(path))})
      then Values.STRING(InteractiveUtil.getElementAnnotation(path, SymbolTable.getAbsyn()));

    case ("setElementAnnotation",
          {Values.CODE(Absyn.C_TYPENAME(path)),
           Values.CODE(Absyn.C_MODIFICATION(modification = mod))})
      algorithm
        (_, b) := InteractiveUtil.setElementAnnotation(path, mod, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("loadClassContentString",
          {Values.STRING(str), Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(x), Values.INTEGER(y)})
      algorithm
        (p, b) := InteractiveUtil.loadClassContentString(str, classpath, x, y, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        Values.BOOL(b);

    case ("setElementType",
          {Values.CODE(Absyn.C_TYPENAME(path)),
           Values.CODE(Absyn.C_VARIABLENAME(cr))})
      algorithm
        (_, b) := InteractiveUtil.setElementType(path, cr, SymbolTable.getAbsyn());
      then
        Values.BOOL(b);

    case ("getExtendsModifierNames",
          {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path)), Values.BOOL(b)})
      then InteractiveUtil.getExtendsModifierNames(classpath, path, b, SymbolTable.getAbsyn());

    case ("isPrimitive", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then ValuesMake.makeBoolean(Interactive.isPrimitive(classpath, SymbolTable.getAbsyn()));

    case ("isParameter", {Values.CODE(Absyn.C_TYPENAME(path)), Values.CODE(Absyn.C_TYPENAME(classpath))})
      then ValuesMake.makeBoolean(Interactive.isParameter(path, classpath, SymbolTable.getAbsyn()));

    case ("isConstant", {Values.CODE(Absyn.C_TYPENAME(path)), Values.CODE(Absyn.C_TYPENAME(classpath))})
      then ValuesMake.makeBoolean(Interactive.isConstant(path, classpath, SymbolTable.getAbsyn()));

    case ("isProtected", {Values.CODE(Absyn.C_TYPENAME(path)), Values.CODE(Absyn.C_TYPENAME(classpath))})
      then ValuesMake.makeBoolean(Interactive.isProtected(path, classpath, SymbolTable.getAbsyn()));

    case ("setComponentDimensions", {Values.CODE(Absyn.C_TYPENAME(classpath)),
        Values.CODE(Absyn.C_TYPENAME(path)), Values.CODE(Absyn.C_EXPRESSION(aexp as Absyn.Exp.ARRAY()))})
      algorithm
        (p, b) := Interactive.setComponentDimensions(classpath, path, aexp.arrayExp, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(b);

    case ("setComponentProperties", {Values.CODE(Absyn.C_TYPENAME(classpath)),
        Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT(name))),
        Values.ARRAY(valueLst = vals),
        Values.ARRAY(valueLst = {Values.STRING(s1)}),
        Values.ARRAY(valueLst = {Values.BOOL(b1), Values.BOOL(b2)}),
        Values.ARRAY(valueLst = {Values.STRING(s2)})})
      algorithm
        (p, v) := Interactive.setComponentProperties(classpath, name,
          list(ValuesUtil.valueBool(va) for va in vals), s1, b1, b2, s2, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        v;

    case ("createModel", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        p := Interactive.createModel(classpath, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(true);

    case ("newModel", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        p := Interactive.newModel(classpath, path, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(true);

    case ("deleteClass", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        (b, p) := Interactive.deleteClass(classpath, SymbolTable.getAbsyn());
        SymbolTable.setAbsynDeleted(p, classpath);
      then
        ValuesMake.makeBoolean(b);

    case ("addComponent", {Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT(name))),
        Values.CODE(Absyn.C_TYPENAME(path)), Values.CODE(Absyn.C_TYPENAME(classpath)),
        Values.CODE(Absyn.C_EXPRESSION(aexp)), Values.CODE(Absyn.C_MODIFICATION(modification = mod)),
        Values.CODE(Absyn.C_EXPRESSION(aexp2)), Values.CODE(Absyn.C_EXPRESSION(aexp3))})
      algorithm
        (p, b) := Interactive.addComponent(name, path, classpath, aexp, mod, aexp2, aexp3, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(b);

    case ("updateComponent", {Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT(name))),
        Values.CODE(Absyn.C_TYPENAME(path)), Values.CODE(Absyn.C_TYPENAME(classpath)),
        Values.CODE(Absyn.C_EXPRESSION(aexp)), Values.CODE(Absyn.C_MODIFICATION(modification = mod)),
        Values.CODE(Absyn.C_EXPRESSION(aexp2)), Values.CODE(Absyn.C_EXPRESSION(aexp3))})
      algorithm
        (p, b) := Interactive.updateComponent(name, path, classpath, aexp, mod, aexp2, aexp3, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(b);

    case ("deleteComponent", {Values.CODE(Absyn.C_TYPENAME(Absyn.IDENT(name))), Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        (p, b) := Interactive.deleteComponent(name, classpath, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(b);

    case ("getComponentCount", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then ValuesMake.makeInteger(Interactive.getComponentCount(classpath, SymbolTable.getAbsyn()));

    case ("getNthComponent", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(n)})
      then Interactive.getNthComponent(classpath, SymbolTable.getAbsyn(), n);

    case ("getComponents", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.BOOL(b)})
      then Interactive.getComponents(classpath, b, SymbolTable.getAbsyn());

    case ("getElements", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.BOOL(b)})
      then Interactive.getElements(classpath, b, SymbolTable.getAbsyn());

    case ("getElementsInfo", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getElementsInfo(classpath, SymbolTable.getAbsyn());

    case ("getComponentAnnotations", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getComponentAnnotations(classpath, SymbolTable.getAbsyn());

    case ("getElementAnnotations", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getElementAnnotations(classpath, SymbolTable.getAbsyn());

    case ("getNthComponentAnnotation", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(n)})
      then Interactive.getNthComponentAnnotation(classpath, n, SymbolTable.getAbsyn());

    case ("getNthComponentModification", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(n)})
      then Interactive.getNthComponentModification(classpath, n, SymbolTable.getAbsyn());

    case ("getNthComponentCondition", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(n)})
      then Interactive.getNthComponentCondition(classpath, n, SymbolTable.getAbsyn());

    case ("getComponentCondition", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path))})
      then Interactive.getComponentCondition(classpath, path, SymbolTable.getAbsyn());

    case ("getInheritanceCount", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getInheritanceCount(classpath, SymbolTable.getAbsyn());

    case ("getNthInheritedClass", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(n)})
      then NFApi.getNthInheritedClass(classpath, n, SymbolTable.getAbsyn());

    case ("setConnectionComment", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_VARIABLENAME(cr)),
                                   Values.CODE(Absyn.C_VARIABLENAME(cr2)), Values.STRING(str)})
      algorithm
        (p, b) := Interactive.setConnectionComment(classpath, cr, cr2, str, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(b);

    case ("addConnection", {Values.CODE(Absyn.C_VARIABLENAME(cr)), Values.CODE(Absyn.C_VARIABLENAME(cr2)),
                            Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_EXPRESSION(aexp)),
                            Values.CODE(Absyn.C_EXPRESSION(aexp2))})
      algorithm
        (p, b) := Interactive.addConnection(classpath, cr, cr2, aexp, aexp2, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(b);

    case ("deleteConnection", {Values.CODE(Absyn.C_VARIABLENAME(cr)), Values.CODE(Absyn.C_VARIABLENAME(cr2)),
                               Values.CODE(Absyn.C_TYPENAME(classpath))})
      algorithm
        (p, b) := Interactive.deleteConnection(classpath, cr, cr2, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(b);

    case ("getNthConnectionAnnotation", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(n)})
      then Interactive.getNthConnectionAnnotation(classpath, n, SymbolTable.getAbsyn());

    case ("getConnectorCount", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getConnectorCount(classpath, SymbolTable.getAbsyn());

    case ("getNthConnector", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(n)})
      then Interactive.getNthConnector(classpath, n, SymbolTable.getAbsyn());

    case ("getNthConnectorIconAnnotation", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(n)})
      then Interactive.getNthConnectorIconAnnotation(classpath, n, SymbolTable.getAbsyn());

    case ("getIconAnnotation", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getIconAnnotation(classpath, SymbolTable.getAbsyn());

    case ("getDiagramAnnotation", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getDiagramAnnotation(classpath, SymbolTable.getAbsyn());

    case ("refactorIconAnnotation", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.refactorIconAnnotation(classpath, SymbolTable.getAbsyn());

    case ("refactorDiagramAnnotation", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.refactorDiagramAnnotation(classpath, SymbolTable.getAbsyn());

    case ("refactorClass", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.refactorClass(classpath, SymbolTable.getAbsyn());

    case ("getNthInheritedClassIconMapAnnotation", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(n)})
      then Interactive.getNthInheritedClassIconMapAnnotation(classpath, n, SymbolTable.getAbsyn());

    case ("getNthInheritedClassDiagramMapAnnotation", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.INTEGER(n)})
      then Interactive.getNthInheritedClassDiagramMapAnnotation(classpath, n, SymbolTable.getAbsyn());

    case ("getNamedAnnotation",
        {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path))})
      then Interactive.getNamedAnnotation(classpath, path, SymbolTable.getAbsyn());

    case ("getShortDefinitionBaseClassInformation", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getShortDefinitionBaseClassInformation(classpath, SymbolTable.getAbsyn());

    case ("getExternalFunctionSpecification", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getExternalFunctionSpecification(classpath, SymbolTable.getAbsyn());

    case ("getEnumerationLiterals", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getEnumerationLiterals(classpath, SymbolTable.getAbsyn());

    case ("existClass", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then ValuesMake.makeBoolean(Interactive.existClass(classpath, SymbolTable.getAbsyn()));

    case ("getComponentComment", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path))})
      then Interactive.getComponentComment(classpath, path, SymbolTable.getAbsyn());

    case ("setComponentComment", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(str)})
      algorithm
        (p, b) := Interactive.setComponentComment(classpath, path, str, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(b);

    case ("setComponentCondition", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(str)})
      algorithm
        (p, b) := Interactive.setComponentCondition(classpath, path, str, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeBoolean(b);

    case ("renameClass", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_TYPENAME(path))})
      algorithm
        (p, paths) := NFApi.renameClass(classpath, path, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        ValuesMake.makeCodeTypeNameArray(paths);

    case ("renameComponent", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_VARIABLENAME(cr)),
                              Values.CODE(Absyn.C_VARIABLENAME(cr2))})
      algorithm
        (p, v) := Interactive.renameComponent(classpath, cr, cr2, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        v;

    case ("renameComponentInClass", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.CODE(Absyn.C_VARIABLENAME(cr)),
                              Values.CODE(Absyn.C_VARIABLENAME(cr2))})
      algorithm
        (p, v) := Interactive.renameComponentOnlyInClass(classpath, cr, cr2, SymbolTable.getAbsyn());
        SymbolTable.setAbsyn(p);
      then
        v;

    case ("getCrefInfo", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getCrefInfo(classpath, SymbolTable.getAbsyn());

    case ("getDefaultComponentName", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getDefaultComponentName(classpath, SymbolTable.getAbsyn());

    case ("getDefaultComponentPrefixes", {Values.CODE(Absyn.C_TYPENAME(classpath))})
      then Interactive.getDefaultComponentPrefixes(classpath, SymbolTable.getAbsyn());

    case ("getDefaultOpenCLDevice", {})
      then ValuesMake.makeInteger(Config.getDefaultOpenCLDevice());

    case ("getDefUseChains", {Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(str), Values.CODE(Absyn.C_TYPENAME(classpath)), Values.BOOL(b)})
      then ValuesMake.makeString(getDefUseChains(path, str, classpath, b));

    case ("getDependencyGraph", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str), Values.BOOL(b)})
      then ValuesMake.makeString(getDependencyGraph(classpath, str, b));

    case ("getDefinitionAt", {Values.STRING(str), Values.INTEGER(x), Values.INTEGER(y), Values.BOOL(b)})
      then ValuesMake.makeString(getDefinitionAt(str, x, y, b));

    case ("getProbeTree", {Values.STRING(str), Values.BOOL(b)})
      then ValuesMake.makeString(ProbeTree.probeTreeJSON(str, b));

    case ("evaluateProbe", {Values.STRING(str), Values.STRING(str1), Values.STRING(str2), Values.STRING(str3), Values.BOOL(b)})
      then ValuesMake.makeString(ProbeTree.evaluateProbeJSON(str, str1, str2, str3, b));

    case ("getClassDiagram", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str), Values.STRING(str1),
                              Values.INTEGER(i), v as Values.ARRAY(), Values.BOOL(b)})
      then ValuesMake.makeString(getClassDiagram(classpath, str, str1, i, ValuesUtil.arrayValueStrings(v), b));

    case ("getInstanceDiagram", {Values.CODE(Absyn.C_TYPENAME(classpath)), Values.STRING(str), Values.STRING(str1),
                                 Values.INTEGER(i), v as Values.ARRAY(), Values.BOOL(b1), Values.BOOL(b2), Values.BOOL(b3)})
      then NFApi.getInstanceDiagram(classpath, str, str1, i, ValuesUtil.arrayValueStrings(v), b1, b2, b3);

    case ("reverseLookup", {Values.CODE(Absyn.C_TYPENAME(path)), Values.CODE(Absyn.C_TYPENAME(classpath)), Values.BOOL(b1), Values.BOOL(b2)})
      then ValuesMake.makeString(ReverseLookup.lookup(path, classpath, SymbolTable.getAbsyn(), b1, b2));

    case ("translateResidualsDAE", {Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(s1)})
      then ValuesMake.makeBoolean(NFApi.translateResidualsDAE(path, s1));

    case ("addEquation", {Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(s1), Values.BOOL(b1)})
      then ValuesMake.makeBoolean(Interactive.addEquation(path, s1, b1));

    case ("updateEquation", {Values.CODE(Absyn.C_TYPENAME(path)), Values.STRING(s1), Values.STRING(s2), Values.BOOL(b), Values.BOOL(b1), Values.BOOL(b2), Values.BOOL(b3)})
      then ValuesMake.makeBoolean(Interactive.updateEquation(path, s1, s2, b, b1, b2, b3));

 end matchcontinue;
end cevalInteractiveFunctions4;

protected function getSimulationExtension
  input String inString;
  input String inString2;
  output String outString;
algorithm
  outString:=match(inString,inString2)
  local
    // We now use a bat script, even for the C runtime, on Windows.
    case ("C","WIN64")
     then ".bat";
    case ("C","WIN32")
      then ".bat";
    case ("Cpp","WIN32")
      then ".bat";
    case ("Cpp","WIN64")
      then ".bat";
    case ("Cpp","Unix")
      then ".sh";
    else Autoconf.exeExt;
  end match;
end getSimulationExtension;

/* -------------------------------------------------------------------
                         RUN FRONTEND
   ------------------------------------------------------------------- */
public function runFrontEnd
  input output FCore.Cache cache;
  input output FCore.Graph env;
  input Absyn.Path className;
  input Boolean relaxedFrontEnd "Do not check for illegal simulation models, so we allow instantation of packages, etc";
  input Boolean dumpFlat = false;
  input Boolean transform = false;
  output Option<DAE.DAElist> odae = NONE();
  output String flatString = "";
protected
  DAE.DAElist dae;
  Boolean b;
algorithm
  // add program to the cache so it can be used to lookup modelica://
  // URIs in external functions IncludeDirectory/LibraryDirectory
  FlagsUtil.setConfigBool(Flags.BUILDING_MODEL, true);
  try
    b := loadProgram(className);
    true := b;
    if Flags.isSet(Flags.GC_PROF) then
      print(GCExt.profStatsStr(GCExt.getProfStats(), head="GC stats before front-end:") + "\n");
    end if;
    ExecStat.execStat("FrontEnd - loaded program");
    (cache,env,dae,flatString) := runFrontEndWork(cache,env,className,relaxedFrontEnd,dumpFlat);
    if Flags.isSet(Flags.GC_PROF) then
      print(GCExt.profStatsStr(GCExt.getProfStats(), head="GC stats after front-end:") + "\n");
    end if;
    ExecStat.execStat("FrontEnd - DAE generated");

    if transform then
      dae := DAEUtil.transformationsBeforeBackend(cache, env, dae, StateMachineFlatten.stateMachineToDataFlow);
    end if;

    odae := SOME(dae);
  else
    // Return odae=NONE(); needed to update cache and symbol table if we fail
  end try;
  FlagsUtil.setConfigBool(Flags.BUILDING_MODEL, false);
end runFrontEnd;

public function runFrontEndNF
  input Absyn.Path className;
  input Boolean relaxedFrontEnd = false;
  input Boolean dumpFlat = false;
  output NFFlatModel flatModel;
  output NFFlatten.FunctionTree functions;
  output String flatString;
algorithm
  true := loadProgram(className);
  (flatModel, functions, flatString) := runFrontEndWorkNF(className, relaxedFrontEnd, dumpFlat);
end runFrontEndNF;

protected function loadProgram
  input Absyn.Path className;
  output Boolean success;
protected
  String lib_name;
  Absyn.Program p;
  Boolean b;
algorithm
  p := SymbolTable.getAbsyn();
  lib_name := AbsynUtil.pathFirstIdent(className);

  try
    ProgramUtil.getClassInProgram(lib_name, p);
    success := true;
  else
    (p,b) := CevalScript.loadModel({(Absyn.IDENT(lib_name),"the given model name to instantiate",{"default"},false)},Settings.getModelicaPath(Testsuite.isRunning()),p,true,true,true,false);
    Error.assertionOrAddSourceMessage(not b,Error.NOTIFY_IMPLICIT_LOAD,{lib_name,"default"},Absyn.dummyInfo);
    System.loadModelCallBack(lib_name);
    SymbolTable.setAbsyn(p);
    // Always update the SCode structure; otherwise the cache plays tricks on us
    SymbolTable.clearSCode();
    success := true;
  end try;
end loadProgram;

protected function runFrontEndWork
  input output FCore.Cache cache;
  input output FCore.Graph env;
  input Absyn.Path className;
  input Boolean relaxedFrontEnd "Do not check for illegal simulation models, so we allow instantation of packages, etc";
  input Boolean dumpFlat;
        output DAE.DAElist dae;
        output String flatString = "";
protected
  Integer numError = Error.getNumErrorMessages();
  Boolean graph_inst, nf_inst, nf_inst_actual;
  SCode.Program scodeP;
  AvlTreePathFunction.Tree funcs;
  NFFlatModel flat_model;
  NFFlatten.FunctionTree nf_funcs;
algorithm
  graph_inst := Flags.isSet(Flags.GRAPH_INST);
  nf_inst := Flags.isSet(Flags.SCODE_INST);
  nf_inst_actual := nf_inst;

  (cache,env,dae) := matchcontinue (graph_inst, nf_inst)
    case (false, true)
      algorithm
        (flat_model, nf_funcs, flatString) := runFrontEndWorkNF(className, relaxedFrontEnd, dumpFlat);
        (dae, funcs) := NFConvertDAE.convert(flat_model, nf_funcs);

        cache := FCore.emptyCache();
        FCore.setCachedFunctionTree(cache, funcs);
        env := FGraph.new("graph", FCore.dummyTopModel);
      then
        (cache, env, dae);

   case (true, false)
      algorithm
        System.realtimeTick(ClockIndexes.RT_CLOCK_FINST);
        dae := FInst.instPath(className, SymbolTable.getSCode());
      then
        (cache,env,dae);

    case (false, false)
      algorithm
        // MetaModelica is only supported by the old frontend.
        if not (nf_inst_actual or Config.acceptMetaModelicaGrammar()) then
          Error.addMessage(Error.OLD_FRONTEND_DEPRECATED, {});
        end if;
        scodeP := SymbolTable.getSCode();
        ExecStat.execStat("FrontEnd - Absyn->SCode");

        (cache,env,_,dae) := Inst.instantiateClass(cache,InnerOuter.emptyInstHierarchy,scodeP,className,true,relaxedFrontEnd);
        dae := DAEUtil.mergeAlgorithmSections(dae);

        // adrpo: do not add it to the instantiated classes, it just consumes memory for nothing.
        DAEUtil.getFunctionList(FCore.getFunctionTree(cache),failOnError=true); // Make sure that the functions are valid before returning success
      then (cache,env,dae);

    case (_, _)
      guard Error.getNumErrorMessages() == numError
      algorithm
        // A user cancel unwinds with its message rolled back by the failed
        // speculation above; re-emit it here (the accepted branch) so it is not
        // masked by the generic "no error message" below.
        Error.checkCancel();
        Error.addMessage(Error.INTERNAL_ERROR,
          {"Instantiation of " + AbsynUtil.pathString(className) + " failed with no error message."});
        FlagsUtil.set(Flags.SCODE_INST, nf_inst_actual);
      then
        fail();
  end matchcontinue;

  // Switch back to the new frontend in case we changed it at the beginning of the function.
  FlagsUtil.set(Flags.SCODE_INST, nf_inst_actual);
end runFrontEndWork;

public function runFrontEndWorkNF
  input Absyn.Path className;
  input Boolean relaxedFrontend = false;
  input Boolean dumpFlat = false;
  output NFFlatModel flatModel;
  output NFFlatten.FunctionTree functions;
  output String flatString;
protected
  SCode.Program builtin_p, scode_p, annotation_p;
  Boolean nf_api;
  Absyn.Path cls_name = className;
  Obfuscate.Mapping obfuscate_map;
  String obfuscate_mode;
algorithm
  (_, builtin_p) := FBuiltin.getInitialFunctions();
  scode_p := SymbolTable.getSCode();

  obfuscate_mode := Flags.getConfigString(Flags.OBFUSCATE);

  // Enable obfuscation of encrypted variables if a higher obfuscation hasn't
  // been chosen and the AST contains encrypted classes.
  if obfuscate_mode == "none" and Interactive.astContainsEncryptedClass(SymbolTable.getAbsyn()) then
    FlagsUtil.setConfigString(Flags.OBFUSCATE, "encrypted");
  end if;

  if obfuscate_mode == "full" then
    (scode_p, cls_name, _, _, obfuscate_map) := Obfuscate.obfuscateProgram(scode_p, cls_name);
  end if;

  scode_p := listAppend(builtin_p, scode_p);
  ExecStat.execStat("FrontEnd - Absyn->SCode");

  annotation_p := AbsynToSCode.translateAbsyn2SCode(
    InteractiveUtil.modelicaAnnotationProgram(Config.getAnnotationVersion()));

  // make sure we don't run the default instantiateModel using -d=nfAPI
  // only the stuff going via NFApi.mo should have this flag activated
  nf_api := FlagsUtil.set(Flags.NF_API, false);

  try
    (flatModel, functions, flatString) :=
      NFInst.instClassInProgram(cls_name, scode_p, annotation_p, relaxedFrontend, dumpFlat);
  else
    NFInst.clearCaches();
    FlagsUtil.set(Flags.NF_API, nf_api);
    fail();
  end try;

  FlagsUtil.set(Flags.NF_API, nf_api);
end runFrontEndWorkNF;

public function translateModel
  input FCore.Cache cache;
  input FCore.Graph env;
  input Absyn.Path className "path for the model";
  input String fileNamePrefix;
  input Boolean runBackend "if true, run the backend as well. This will run SimCode and Codegen as well.";
  input Boolean runSilent "if true, flat modelica code will not be dumped to out stream";
  input Option<SimCode.SimulationSettings> simSettingsOpt;
  output Boolean success;
  output FCore.Cache outCache;
  output list<String> outLibs;
  output String outFileDir;
  output list<tuple<String,Values.Value>> resultValues;
protected
  Flags.Flag flags;
  InteractiveTypes.SimulationOptions defaultSimOpt;
  Option<SimCode.SimulationSettings> simSettings;
algorithm
  if isSome(simSettingsOpt)  then
    simSettings := simSettingsOpt;
  else
    defaultSimOpt := buildSimulationOptionsFromModelExperimentAnnotation(className, fileNamePrefix, SOME(defaultSimulationOptions));
    simSettings := SOME(convertSimulationOptionsToSimCode(defaultSimOpt));
  end if;

  flags := loadCommandLineOptionsFromModel(className);
  CodegenWasmJitFunctions.precompilePrebuiltModules(PackageManagement.installMissingWasmOfLoaded(loadedClassFiles(), CodegenWasmJitFunctions.prebuiltExternalsABI()));

  try
    (success, outCache, outLibs, outFileDir, resultValues) :=
      SimCodeMain.translateModel(SimCodeMain.TranslateModelKind.NORMAL(), cache, env, className, fileNamePrefix,
        runBackend, Flags.getConfigBool(Flags.DAE_MODE), runSilent, simSettings, Absyn.FUNCTIONARGS({},{}));
    // reset to the original flags
    FlagsUtil.saveFlags(flags);
  else
    FlagsUtil.saveFlags(flags);
    fail();
  end try;
end translateModel;

protected function loadedClassFiles
  output list<String> files;
protected
  Absyn.Program p = SymbolTable.getAbsyn();
algorithm
  files := list(AbsynUtil.classFilename(c) for c in p.classes);
end loadedClassFiles;

protected function getProcsStr
  input Boolean isMake = false;
  output String s;
protected
  Integer n;
  String sn;
algorithm
  n := Flags.getConfigInt(Flags.NUM_PROC);
  sn := intString(n);
  s := if (n == 0)
       then ""
       else (if isMake
             then sn
             else stringAppend("-j", sn));
end getProcsStr;

protected function configureFMU_cmake
"Configure and build binaries with CMake for target platform"
  input String platform;
  input String fmutmp;
  input String fmuTargetName;
  input String logfile;
  input list<String> externalLibLocations;
  input Boolean isWindows;
protected
  String fmuSourceDir;
  String CMAKE_GENERATOR = "", CMAKE_BUILD_TYPE;
  String quote, dquote, defaultFmiIncludeDirectoy;
  String CC;
  SimCodeFunction.MakefileParams makefileParams;
  String msvcEnv, rmrf, simrtLib, cflags;
algorithm
  makefileParams := SimCodeFunctionUtil.createMakefileParams({}, {}, {}, false, true);
  fmuSourceDir := fmutmp+"/sources/";
  quote := "'";
  dquote := if isWindows then "\"" else "'";
  msvcEnv := SimCodeUtil.msvcEnvironment();
  if msvcEnv <> "" then
    // cmake picks cl from the Visual Studio environment.
    CC := "";
    CMAKE_GENERATOR := "-G \"NMake Makefiles\" ";
    rmrf := "rmdir /S /Q ";
  else
    CC := "-DCMAKE_C_COMPILER=" + dquote + System.basename(makefileParams.ccompiler) + dquote;
    if isWindows then
      CMAKE_GENERATOR := "-G " + dquote + "MSYS Makefiles" + dquote + " ";
    end if;
    rmrf := "rm -rf ";
  end if;
  defaultFmiIncludeDirectoy := dquote + Settings.getInstallationDirectoryPath() + "/include/omc/c/fmi" + dquote;
  // Only this omc, building the FMU it just generated, knows that its archives
  // fit the sources. A docker build or a later rebuild compiles them instead.
  simrtLib := "-DSIMULATION_RUNTIME_FMI_LIBRARY=" + dquote + Settings.getInstallationDirectoryPath() + "/lib/" + Autoconf.triple + "/omc/libSimulationRuntimeFMI.a" + dquote
            + " -DSOLVER_LIBRARY_DIRECTORY=" + dquote + Settings.getInstallationDirectoryPath() + "/lib/" + Autoconf.triple + "/omc" + dquote;
  // As in a simulation executable; its Makefile expands MODELICAUSERCFLAGS itself.
  // The FMU's CMakeLists.txt defines OM_HAVE_PTHREADS if it finds pthreads.
  cflags := System.stringReplace(System.getCFlags(), "${MODELICAUSERCFLAGS}",
                                 Util.makeValueOrDefault(System.readEnv, "MODELICAUSERCFLAGS", ""));
  cflags := System.stringReplace(cflags, "-DOM_HAVE_PTHREADS", "");
  cflags := if isWindows then System.stringReplace(cflags, "\"", "\\\"") else System.stringReplace(cflags, "'", "'\\''");
  cflags := "-DCMAKE_C_FLAGS=" + dquote + cflags + dquote;

  // Set build type
  if Flags.getConfigEnum(Flags.FMI_FILTER) == Flags.FMI_BLACKBOX or Flags.getConfigEnum(Flags.FMI_FILTER) == Flags.FMI_PROTECTED then
    CMAKE_BUILD_TYPE := "-DCMAKE_BUILD_TYPE=Release";
  elseif Flags.isSet(Flags.GEN_DEBUG_SYMBOLS) then
    CMAKE_BUILD_TYPE := "-DCMAKE_BUILD_TYPE=Debug";
  else
    CMAKE_BUILD_TYPE := "-DCMAKE_BUILD_TYPE=RelWithDebInfo";
  end if;

  // Remove old log file
  if System.regularFileExists(logfile) then
    System.removeFile(logfile);
  end if;

  () := match Util.stringSplitAtChar(platform, " ")
    local
      String cmd;
      String cmakeCall;
      String crossTriple, buildDir, fmiTarget;
      String externalIncludeDirsFile;
      list<String> dockerImgArgs;
      ContainerImage.ContainerImage dockerImage;
      list<String> dockerArguments;
      String dockerRunArgs;
      Boolean isTrustedImage;
      Integer uid;
      String cidFile, volumeID, containerID, userID;
      String dockerLogFile, fmuTarFile;
      String cmake_toolchain;
      list<String> locations;
    case {"dynamic"}
      algorithm
        buildDir := "build_cmake_dynamic";
        cmakeCall := Autoconf.cmake + " " + CMAKE_GENERATOR +
                     CMAKE_BUILD_TYPE + " " + CC + " " + simrtLib + " " + cflags +
                     " ..";
        cmd := msvcEnv + "cd " + dquote + fmuSourceDir + dquote + " && " +
               "mkdir " + buildDir + " && cd " + buildDir + " && " +
               cmakeCall + " && " +
               Autoconf.cmake + " --build . --parallel " + getProcsStr() + " --target install && " +
               "cd .. && " + rmrf + buildDir;
        if 0 <> System.systemCallRestrictedEnv(cmd, outFile=logfile) then
          Error.addMessage(Error.SIMULATOR_BUILD_ERROR, {"cmd: " + cmd + "\n" + System.readFile(logfile)});
          fail();
        end if;
        then();
    case {"static"}
      algorithm
        buildDir := "build_cmake_static";
        cmakeCall := Autoconf.cmake + " " + CMAKE_GENERATOR +
                     CMAKE_BUILD_TYPE + " " + CC + " " + simrtLib + " " + cflags +
                     " ..";
        cmd := msvcEnv + "cd " + dquote + fmuSourceDir + dquote + " && " +
               "mkdir " + buildDir + " && cd " + buildDir + " && " +
               cmakeCall + " && " +
               Autoconf.cmake + " --build . --parallel " + getProcsStr() + " --target install && " +
               "cd .. && " + rmrf + buildDir;
        if 0 <> System.systemCallRestrictedEnv(cmd, outFile=logfile) then
          Error.addMessage(Error.SIMULATOR_BUILD_ERROR, {"cmd: " + cmd + "\n" + System.readFile(logfile)});
          fail();
        end if;
        then();
    case crossTriple::"docker"::"run"::dockerImgArgs
      algorithm
        (dockerImage, dockerArguments) := ContainerImage.parseWithArgs(dockerImgArgs);
        dockerImage := ContainerImage.getDigestSha(dockerImage);
        Error.addCompilerNotification("Using docker image '" + ContainerImage.toString(dockerImage) + "' for cross compilation.");
        (_, isTrustedImage) := ContainerImage.isTrustedOpenModelicaImage(dockerImage);
        dockerRunArgs := stringDelimitList(dockerArguments, " ") + " " + ContainerImage.toString(dockerImage, useDigest = isTrustedImage);

        uid := System.getuid();
        cidFile := fmutmp+".cidfile";

        // Temp log file outside of Docker volume
        dockerLogFile := fmutmp + "." + crossTriple + ".tmp.log";
        // Remove old log file
        if System.regularFileExists(dockerLogFile) then
          System.removeFile(dockerLogFile);
        end if;

        // Only download trusted images automatically. They are pulled and run
        // by their known digest, so a changed tag in the registry has no effect.
        if isTrustedImage and not ContainerImage.isAvailableLocally(dockerImage, fmutmp) then
          ContainerImage.pull(dockerImage, fmutmp);
        end if;

        // Create a docker volume for the FMU since we can't forward volumes
        // to the docker run command depending on where the FMU was generated (inside another volume)
        cmd := "docker volume create";
        runDockerCmd(cmd, dockerLogFile);
        volumeID := List.last(System.strtok(System.readFile(dockerLogFile), "\n"));

        if System.regularFileExists(cidFile) then
          System.removeFile(cidFile);
        end if;
        cmd := "docker run --cidfile " + cidFile + " -v " + volumeID + ":/data busybox true";
        runDockerCmd(cmd, dockerLogFile, true, volumeID, "");

        containerID := System.trim(System.readFile(cidFile));
        System.removeFile(cidFile);

        // Copy the FMU contents to the container
        cmd := "docker cp " + fmutmp + " " + containerID + ":/data";
        runDockerCmd(cmd, dockerLogFile, cleanup=true, volumeID=volumeID, containerID=containerID);

        // Copy the FMI headers to the container
        cmd := "docker cp " + defaultFmiIncludeDirectoy + " " + containerID + ":/data/fmiInclude";
        runDockerCmd(cmd, dockerLogFile, cleanup=true, volumeID=volumeID, containerID=containerID);

        // Copy the external library and include files to the container
        (locations,_) := SimCodeUtil.getDirectoriesForDLLsFromLinkLibs(externalLibLocations);
        // SimCodeMain noted the external include directories of the model next to the
        // generated sources. Without them the cross compiler can't find the headers of
        // external libraries. See https://github.com/OpenModelica/OpenModelica/issues/9509
        externalIncludeDirsFile := fmutmp + "/.external_include_dirs";
        if System.regularFileExists(externalIncludeDirsFile) then
          locations := listAppend(System.strtok(System.readFile(externalIncludeDirsFile), "\n"), locations);
        end if;
        for loc in locations loop
          if System.directoryExists(loc) then
            // Create path
            cmd := "docker run --rm --hostname=" + containerID + " --volume=" + volumeID + ":/data busybox mkdir -p " + dquote + "/data" + loc + dquote;
            runDockerCmd(cmd, dockerLogFile, cleanup=true, volumeID=volumeID, containerID=containerID);
            // Copy files
            cmd := "docker cp -a -L " + dquote + loc + dquote + " " + containerID + dquote + ":/data" + System.dirname(loc)  + dquote;
            runDockerCmd(cmd, dockerLogFile, cleanup=true, volumeID=volumeID, containerID=containerID);
          end if;
        end for;

        // Build for target host
        userID := (if uid<>0 then "--user " + String(uid) else "");
        buildDir := "build_cmake_" + crossTriple;
        if 0 <> System.regex(crossTriple, "mingw", 1) then
          fmiTarget := " -DCMAKE_SYSTEM_NAME=Windows ";
        elseif 0 <> System.regex(crossTriple, "apple", 1) then
          fmiTarget := " -DCMAKE_SYSTEM_NAME=Darwin ";
        else
          fmiTarget := "";
        end if;

        if isTrustedImage then
          cmake_toolchain := "-DCMAKE_TOOLCHAIN_FILE=/opt/cmake/toolchain/" + crossTriple + ".cmake ";
        else
          cmake_toolchain := "";
        end if;

        cmakeCall := "cmake " + cmake_toolchain +
                            "-DFMI_INTERFACE_HEADER_FILES_DIRECTORY=/fmu/fmiInclude " +
                            "-DDOCKER_VOL_DIR=/fmu " +
                            fmiTarget +
                            CMAKE_BUILD_TYPE +
                            " ..";
        cmd := "docker run " + userID + " --rm -w /fmu -v " + volumeID + ":/fmu " + dockerRunArgs +
               " sh -c " + dquote +
                  "cd " + dquote + "/fmu/" + fmuSourceDir + dquote + " && " +
                  "mkdir " + buildDir + " && cd " + buildDir + " && " +
                  cmakeCall + " && " +
                  "cmake --build . --parallel " + getProcsStr() + " --target install && " +
                  "cd .. && rm -rf " + buildDir +
                dquote;
        runDockerCmd(cmd, dockerLogFile, cleanup=true, volumeID=volumeID, containerID=containerID);

        // Copy the files back from the volume (via the container) to the filesystem.
        // Docker cp can't handle too long names on Windows.
        // Workaround: Zip it in the container, copy it to host, unzip it
        if isWindows then
          fmuTarFile := fmutmp + ".tar.gz";
          cmd := "docker run " + userID + " --rm -w /fmu -v " + volumeID + ":/fmu " + dockerRunArgs +
                 " tar -zcf " + fmuTarFile + " " + fmutmp;
          runDockerCmd(cmd, dockerLogFile, cleanup=true, volumeID=volumeID, containerID=containerID);

          cmd := "docker cp " + containerID + ":/data/" + fmuTarFile + " .";
          runDockerCmd(cmd, dockerLogFile, cleanup=true, volumeID=volumeID, containerID=containerID);
          if 0 <> System.systemCall("tar zxf " + fmuTarFile + " && rm " + fmuTarFile, outFile=dockerLogFile) then
            // Otherwise the failure only surfaces later as "Build commands returned
            // success, but <name>.fmu does not exist".
            Error.addMessage(Error.SIMULATOR_BUILD_ERROR, {"Failed to unpack " + fmuTarFile + ":\n" + System.readFile(dockerLogFile)});
            fail();
          end if;
        else
          cmd := "docker cp " + containerID + ":/data/" + fmutmp + "/ .";
          runDockerCmd(cmd, dockerLogFile, cleanup=false, volumeID=volumeID, containerID=containerID);
        end if;

        // Cleanup
        System.systemCall("docker rm " + containerID, outFile=dockerLogFile);
        System.systemCall("docker volume rm " + volumeID, outFile=dockerLogFile);

        // Copy log file into resources directory
        System.copyFile(dockerLogFile, logfile);
        System.removeFile(dockerLogFile);
        then();
    else
      algorithm
        Error.addMessage(Error.SIMULATOR_BUILD_ERROR,
                         {"Unknown/unsupported platform \"" + platform + " \" for CMake FMU build. " +
                          "Use platforms={\"dynamic\"} for the default case."});
      then fail();
  end match;
end configureFMU_cmake;

protected function runDockerCmd
  "Run a docker command. Can clean up volumen and container on failure."
  input String cmd;
  input String logfile;
  input Boolean cleanup = false;
  input String volumeID = "";
  input String containerID = "";
protected
  Boolean verbose = false;
algorithm
  System.appendFile(logfile, cmd + "\n");
  if 0 <> System.systemCall(cmd, outFile=logfile) then
    Error.addMessage(Error.SIMULATOR_BUILD_ERROR, {cmd + " failed:\n" + System.readFile(logfile)});

    if cleanup then
      if not stringEqual(containerID, "") then
        System.systemCall("docker rm " + containerID, outFile=logfile);
      end if;
      if not stringEqual(volumeID, "") then
        System.systemCall("docker volume rm " + volumeID, outFile=logfile);
      end if;
    end if;

    fail();
  elseif verbose then
      print(System.readFile(logfile) +"\n");
  end if;
end runDockerCmd;

protected function isLinearizeTimeFlag
  input String flag;
  output Boolean isLinearizeTime = flag == "-l" or StringUtil.startsWith(flag, "-l=");
end isLinearizeTimeFlag;

protected function isDockerPlatform
  input String platform;
  output Boolean isDocker;
algorithm
  isDocker := match Util.stringSplitAtChar(platform, " ")
    case _::"docker"::"run"::_ then true;
    else false;
  end match;
end isDockerPlatform;

protected function translateModelFMU
  "translates modelica model as FMU, generates only c code and does not build"
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input Absyn.Path className "path for the model";
  input String FMUVersion;
  input String inFMUType;
  input String inFileNamePrefix;
  input Boolean addDummy "if true, add a dummy state";
  input list<String> platforms = {"static"};
  input Option<SimCode.SimulationSettings> inSimSettings = NONE();
  input String method = "<default>" "`translateModelFMU(method=)`, folded into --fmiFlags where the FMU accepts it";
  output Boolean success = false;
  output FCore.Cache cache;
  output Values.Value outValue;
protected
  Flags.Flag flags;
algorithm
  flags := loadCommandLineOptionsFromModel(className);
  fmuMethodToSimulationFlag(method, isWasmFMUExport(FMUVersion, platforms));

  try
    (success, cache, outValue) := callTranslateModelFMU(inCache,inEnv,className,FMUVersion,inFMUType,inFileNamePrefix,addDummy,platforms,inSimSettings);
    // reset to the original flags
    FlagsUtil.saveFlags(flags);
  else
    FlagsUtil.saveFlags(flags);
    fail();
  end try;
end translateModelFMU;

protected function canExportDaeModeFMU
  "Which FMUs of a --daeMode model can be exported. The wasm runtime serves the
   residual form for both FMU kinds. Natively, an FMI 3.0 Model Exchange FMU
   serves it as fmi-ls-dae, where the importer owns the DAE residuals and the
   algebraic variables, and a Co-Simulation FMU of FMI 2.0 or 3.0 integrates it
   with IDA. A wasm simCodeTarget gets the C export for a native FMU."
  input String FMUType;
  input String FMUVersion;
  input Boolean isWasmFMU;
  output Boolean canExport;
protected
  String target = Config.simCodeTarget();
algorithm
  canExport := isWasmFMU or
               (target == "C" or target == "wasm-jit" or target == "wasm") and
               ((FMI.isFMIVersion30(FMUVersion) and FMI.isFMIMEType(FMUType)) or
                (not FMI.isFMIVersion10(FMUVersion) and not FMI.isFMIMEType(FMUType)));
end canExportDaeModeFMU;

protected function daeModeFMUType
  "An me_cs export of a --daeMode model whose Model Exchange part the target
   cannot serve exports Co-Simulation only, with a warning."
  input String FMUType;
  input String FMUVersion;
  input Boolean isWasmFMU;
  output String outFMUType = FMUType;
algorithm
  if FMUType == "me_cs" and not canExportDaeModeFMU(FMUType, FMUVersion, isWasmFMU) and
     canExportDaeModeFMU("cs", FMUVersion, isWasmFMU) then
    Error.addMessage(Error.FMU_EXPORT_DAE_MODE_ME_DROPPED, {});
    outFMUType := "cs";
  end if;
end daeModeFMUType;

protected function callTranslateModelFMU
 "Translates a model into target code and writes CMakeLists.txt"
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input Absyn.Path className "path for the model";
  input String FMUVersion;
  input String inFMUType;
  input String inFileNamePrefix;
  input Boolean addDummy "if true, add a dummy state";
  input list<String> platforms = {"static"};
  input Option<SimCode.SimulationSettings> inSimSettings = NONE();
  output Boolean success;
  output FCore.Cache cache;
  output Values.Value outValue;
protected
  String filenameprefix, fmuTargetName;
  InteractiveTypes.SimulationOptions defaultSimOpt;
  SimCode.SimulationSettings simSettings;
  list<String> libs;
  String FMUType = inFMUType;
  Boolean isWasmFMU = isWasmFMUExport(FMUVersion, platforms);
algorithm
  cache := inCache;
  if not FMI.checkFMIVersion(FMUVersion) then
    success :=false;
    outValue := Values.STRING("");
    Error.addMessage(Error.UNKNOWN_FMU_VERSION, {FMUVersion});
    return;
  elseif not FMI.checkFMIType(FMUType) then
    success :=false;
    outValue := Values.STRING("");
    Error.addMessage(Error.UNKNOWN_FMU_TYPE, {FMUType});
    return;
  end if;
  if not FMI.canExportFMU(FMUVersion, FMUType) then
    success :=false;
    outValue := Values.STRING("");
    Error.addMessage(Error.FMU_EXPORT_NOT_SUPPORTED, {FMUType, FMUVersion});
    return;
  end if;
  if FMI.isFMIVersion10(FMUVersion) then
    Error.addMessage(Error.FMU_EXPORT_FMI1_DEPRECATED, {});
  end if;
  if Config.simCodeTarget() == "Cpp" and FMI.isFMICSType(FMUType) then
    Error.addMessage(Error.FMU_EXPORT_NOT_SUPPORTED_CPP, {FMUType});
    FMUType := "me";
  end if;
  if Flags.getConfigBool(Flags.DAE_MODE) then
    FMUType := daeModeFMUType(FMUType, FMUVersion, isWasmFMU);
  end if;
  if Flags.getConfigBool(Flags.DAE_MODE) and not canExportDaeModeFMU(FMUType, FMUVersion, isWasmFMU) then
    success := false;
    outValue := Values.STRING("");
    Error.addMessage(Error.FMU_EXPORT_DAE_MODE_ME, {FMUType});
    return;
  end if;

  // NOTE: The FMUs use fileNamePrefix for the internal name when it would be expected to be fileNamePrefix that decides the .fmu filename
  //       The scripting environment from a user's perspective is like that. fmuTargetName is the name of the .fmu in the templates, etc.
  filenameprefix := Util.stringReplaceChar(if inFileNamePrefix == "<default>" then AbsynUtil.pathLastIdent(className) else inFileNamePrefix, ".", "_");
  fmuTargetName := if FMUVersion == "1.0" then filenameprefix else (if inFileNamePrefix == "<default>" then AbsynUtil.pathLastIdent(className) else inFileNamePrefix);
  if isSome(inSimSettings)  then
    SOME(simSettings) := inSimSettings;
  else
    defaultSimOpt := buildSimulationOptionsFromModelExperimentAnnotation(className, filenameprefix, SOME(defaultSimulationOptions));
    simSettings := convertSimulationOptionsToSimCode(defaultSimOpt);
  end if;
  // The wasm FMU export uses the wasm-jit code generator, as buildModelFMU does;
  // the flag change is reverted by translateModelFMU's saveFlags wrapper.
  if isWasmFMU then
    FlagsUtil.setConfigString(Flags.SIMCODE_TARGET, "wasm-jit");
    FlagsUtil.setConfigString(Flags.FMU_NATIVE_PLATFORMS, stringDelimitList(List.select(platforms, isNotWasmPlatform), ","));
  end if;
  FlagsUtil.setConfigBool(Flags.BUILDING_FMU, true);
  FlagsUtil.setConfigString(Flags.FMI_VERSION, FMUVersion);

  try
    (success, cache, libs, _, _) := SimCodeMain.translateModel(SimCodeMain.TranslateModelKind.FMU(FMUType, fmuTargetName, isWasmFMU),
                                            cache, inEnv, className, filenameprefix, true, Flags.getConfigBool(Flags.DAE_MODE), true, SOME(simSettings));
    // A wasm translation wrote no FMU: it lowered the model kernel and kept it,
    // so force its JIT compile (and resolve its external "C") here, as
    // buildModel's compile phase does. The model is then ready to simulate and
    // the buildModelFMU that follows only links and renders.
    if success and isWasmFMU then
      CodegenWasmJit.finishCompile(filenameprefix);
    end if;
    outValue := Values.STRING((if not Testsuite.isRunning() then System.pwd() + Autoconf.pathDelimiter else "") + fmuTargetName + ".fmu");
  else
    success :=false;
    outValue := Values.STRING("");
  end try;
  FlagsUtil.setConfigBool(Flags.BUILDING_FMU, false);
  FlagsUtil.setConfigString(Flags.FMI_VERSION, "");
end callTranslateModelFMU;

public function generateFMI3GraphicalRepresentation
  "FMI 3.0 graphical user annotations (issue #15686 task 9). From an in-memory
   structure holding the model's graphics alone (issue #15219), this renders the
   model Icon to terminalsAndIcons/icon.png (+ icon.svg), adds an FMI 3.0
   <GraphicalRepresentation> to terminalsAndIcons.xml, and for every placed
   connector component renders its port icon to terminalsAndIcons/<iconBaseName>.png
   (+ .svg) and adds a <TerminalGraphicalRepresentation> (placement box +
   iconBaseName). All icon files live in terminalsAndIcons/ because FMI 3.0
   resolves iconBaseName relative to terminalsAndIcons/terminalsAndIcons.xml and
   requires a PNG (the SVG is an optional companion). The set of
   ports and their input/output direction are NOT taken from the model instance:
   structured connectors already have a <Terminal> from SimCode (we only add the
   graphics), and a simple signal port gets a terminal whose variableKind is the
   flat-model causality read from modelDescription.xml. Best-effort: any failure
   (e.g. a model without an icon) is silently ignored so it never blocks the build."
  input Absyn.Path className;
  input String fmutmp;
  input String modelIdentifier;
  input Boolean modelPng = false "also write icon.png as model.png, the FMI 2.0 icon";
protected
  Integer handle, nConn, i;
  String svg, grepr, modelName, taiDir, taiFile, content;
  String info, cname, ibase, sx1, sy1, sx2, sy2, csvg, tgr;
  list<String> parts;
algorithm
  try
    Values.INTEGER(handle) := NFApi.getModelInstanceIconReference(className);
    if handle > 0 then
      // Inner try so the model-instance handle is released on EVERY exit path
      // (a failure in the graphics work below must not leak the reference).
      try
      modelName := AbsynUtil.pathLastIdent(className);
      // FMI 3.0 (section "Distribution of FMUs"): icon image files referenced
      // from terminalsAndIcons.xml live in the terminalsAndIcons/ directory, and
      // iconBaseName is resolved relative to terminalsAndIcons/terminalsAndIcons.xml.
      taiDir := fmutmp + "/terminalsAndIcons/";
      taiFile := taiDir + "terminalsAndIcons.xml";

      svg := OMGraphics.iconSVGFromHandle(handle, modelName);
      grepr := OMGraphics.graphicalRepresentationXMLFromHandle(handle, 0.5);
      nConn := OMGraphics.placedConnectorCount(handle);

      // model icon -> terminalsAndIcons/icon.png (mandatory) + icon.svg (optional
      // companion). The fixed name "icon" is the FMI 3.0 convention for the FMU
      // icon "without terminals".
      if svg <> "" then
        Util.createDirectoryTree(taiDir);
        if OMGraphics.writeIconPNGFromHandle(handle, modelName, taiDir + "icon.png") then
          System.writeFile(taiDir + "icon.svg", svg);
          if modelPng then
            System.copyFile(taiDir + "icon.png", fmutmp + "/model.png");
          end if;
        else
          // icon.png is mandatory for the <Icon> in <GraphicalRepresentation>;
          // drop the block rather than reference a file we failed to write.
          grepr := "";
        end if;
      else
        grepr := "";
      end if;

      if grepr <> "" or nConn > 0 then
        // start from the SimCode-written terminals file, or a fresh skeleton
        if System.regularFileExists(taiFile) then
          content := System.readFile(taiFile);
        else
          Util.createDirectoryTree(taiDir);
          content := "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<fmiTerminalsAndIcons fmiVersion=\"3.0\">\n</fmiTerminalsAndIcons>\n";
        end if;

        // For each placed connector add its TerminalGraphicalRepresentation and
        // render its port icon. The terminal itself (name + member + input/output
        // direction) is produced by SimCode from the flat model; here we only add
        // the graphics, matched to the existing <Terminal> by the connector name.
        for i in 0:nConn-1 loop
          info := OMGraphics.placedConnectorInfo(handle, i);
          parts := System.strtok(info, "\t"); // name, iconBaseName, x1, y1, x2, y2
          if listLength(parts) == 6 then
            cname := listGet(parts, 1);
            ibase := listGet(parts, 2);
            sx1 := listGet(parts, 3);
            sy1 := listGet(parts, 4);
            sx2 := listGet(parts, 5);
            sy2 := listGet(parts, 6);

            if System.stringFind(content, "<Terminal name=\"" + cname + "\"") >= 0 then
              // the connector's own port icon -> terminalsAndIcons/<ibase>.png
              // (mandatory) + <ibase>.svg (optional). iconBaseName is mandatory on
              // TerminalGraphicalRepresentation, so only emit the element when the
              // PNG was actually written (a dangling iconBaseName is invalid).
              if OMGraphics.writePlacedConnectorIconPNG(handle, i, taiDir + ibase + ".png") then
                csvg := OMGraphics.placedConnectorIconSVG(handle, i);
                if csvg <> "" then
                  System.writeFile(taiDir + ibase + ".svg", csvg);
                end if;
                tgr := "      <TerminalGraphicalRepresentation x1=\"" + sx1 + "\" y1=\"" + sy1 +
                       "\" x2=\"" + sx2 + "\" y2=\"" + sy2 + "\" iconBaseName=\"" + ibase + ".png\"/>\n";
                content := insertBeforeTerminalClose(content, cname, tgr);
              end if;
            end if;
          end if;
        end for;

        // GraphicalRepresentation first (FMI 3.0 schema order: before Terminals)
        if grepr <> "" then
          content := spliceGraphicalRepresentation(content, grepr);
        end if;

        System.writeFile(taiFile, content);
      end if;
      else
        // release the handle on the failure path, then re-raise so the outer
        // try treats it as "no graphics" (best-effort)
        Values.BOOL(_) := NFApi.releaseModelInstanceReference(handle);
        fail();
      end try;

      Values.BOOL(_) := NFApi.releaseModelInstanceReference(handle);
    end if;
  else
    // no model instance / no graphics: skip graphical representation
  end try;
end generateFMI3GraphicalRepresentation;

public function generateFMI1ModelIcon
  "Writes model.png, the FMI 1.0 icon of the FMU. As the FMI 3.0 icon.png, it
   has no connectors: the importer draws them. No file if the model has no icon."
  input Absyn.Path className;
  input String fmutmp;
protected
  Integer handle;
algorithm
  try
    Values.INTEGER(handle) := NFApi.getModelInstanceIconReference(className);
    if handle > 0 then
      OMGraphics.writeIconPNGFromHandle(handle, AbsynUtil.pathLastIdent(className), fmutmp + "/model.png");
      Values.BOOL(_) := NFApi.releaseModelInstanceReference(handle);
    end if;
  else
  end try;
end generateFMI1ModelIcon;

protected function spliceGraphicalRepresentation
  "Insert a <GraphicalRepresentation> block in FMI 3.0 schema order: right before
   the <Terminals> open tag when present, otherwise before the closing root tag."
  input String content;
  input String graphicalRepresentation;
  output String result;
algorithm
  // FMI 3.0 schema requires GraphicalRepresentation before Terminals. Insert it
  // before the <Terminals> open tag, tolerating any indentation (don't depend on
  // a two-space prefix); fall back to before the closing root tag when there is
  // no Terminals element.
  if System.stringFind(content, "  <Terminals>") >= 0 then
    result := System.stringReplace(content, "  <Terminals>", graphicalRepresentation + "  <Terminals>");
  elseif System.stringFind(content, "<Terminals>") >= 0 then
    result := System.stringReplace(content, "<Terminals>", graphicalRepresentation + "<Terminals>");
  else
    result := System.stringReplace(content, "</fmiTerminalsAndIcons>", graphicalRepresentation + "</fmiTerminalsAndIcons>");
  end if;
end spliceGraphicalRepresentation;

protected function insertBeforeTerminalClose
  "Insert `insertion` (a TerminalGraphicalRepresentation line) on its own line just
   before the </Terminal> that closes the <Terminal name=\"name\" ...> element
   emitted by SimCode. The closing tag's own indentation is preserved by inserting
   after the newline that precedes it."
  input String content;
  input String name;
  input String insertion;
  output String result;
protected
  String marker, tail;
  Integer p, r, k, len;
algorithm
  marker := "<Terminal name=\"" + name + "\"";
  p := System.stringFind(content, marker);
  len := stringLength(content);
  if p < 0 then
    result := content;
  else
    tail := substring(content, p + 1, len);   // from the opening tag onward
    r := System.stringFind(tail, "</Terminal>");
    if r < 0 then
      result := content;
    else
      // p + r is the 0-based index of '<' of </Terminal>; back up over the close
      // tag's leading spaces so the insertion lands after the preceding newline
      k := p + r;                              // 1-based position of the char before '<'
      while k >= 1 and stringEq(substring(content, k, k), " ") loop
        k := k - 1;
      end while;
      result := substring(content, 1, k) + insertion + substring(content, k + 1, len);
    end if;
  end if;
end insertBeforeTerminalClose;

protected function fmuMethodToSimulationFlag
  "`buildModelFMU(method=...)` and `translateModelFMU(method=...)` name the
   integrator a Co-Simulation FMU embeds, but an FMU reads its solver from
   `resources/<prefix>_flags.json`, which only `--fmiFlags` writes. So fold an
   explicit method in there, unless the caller already said `s:`.

   Only a method the FMU can integrate with: C's `FMI2CS_initializeSolverData`
   takes `euler`/`cvode` and rejects the rest at instantiation (so a model's own
   `dassl` default must not become `s:dassl`); a wasm FMU serves the whole
   wasm-jit driver set. An unaccepted method is left out, and the FMU falls back
   to what it defaults to without one: CVODE for C, the model's own method (else
   DASKR) for wasm."
  input String method;
  input Boolean isWasmFMU;
protected
  list<String> fmiFlags;
  list<String> accepted = if isWasmFMU then CodegenWasmJit.fmuCsSolvers() else {"euler", "cvode"};
algorithm
  if method == "<default>" or not listMember(method, accepted) then
    return;
  end if;
  fmiFlags := Flags.getConfigStringList(Flags.FMI_FLAGS);
  for f in fmiFlags loop
    if StringUtil.startsWith(f, "s:") then
      return;
    end if;
  end for;
  // `none` and a `*.json` path are whole-value settings, not a list to extend.
  if not listEmpty(fmiFlags) and not stringEq(listHead(fmiFlags), "default") then
    return;
  end if;
  FlagsUtil.setConfigStringList(Flags.FMI_FLAGS, {"s:" + method});
end fmuMethodToSimulationFlag;

protected function fmuAnnotationSimulationFlags
  "A wasm FMU runs the model with the flags simulate() would: the class's
   __OpenModelica_simulationFlags go into --fmiFlags, whose `_flags.json` the FMU
   applies when it instantiates. A flag already named wins, and one the FMU cannot
   honour is left out rather than baked in to fail at the importer's first
   instantiate. A C FMU reads only a few flags and warns about the rest, so it
   keeps to what --fmiFlags said."
  input Absyn.Path className;
  input Boolean isWasmFMU;
protected
  list<String> fmiFlags, names = {}, folded = {};
  list<Absyn.ElementArg> args;
  Option<Absyn.Modification> mod;
  String name, value;
algorithm
  if not isWasmFMU or Flags.getConfigBool(Flags.IGNORE_SIMULATION_FLAGS_ANNOTATION) then
    return;
  end if;
  fmiFlags := Flags.getConfigStringList(Flags.FMI_FLAGS);
  if listLength(fmiFlags) == 1 and stringEq(listHead(fmiFlags), "default") then
    fmiFlags := {};
  end if;
  // `none` and a `*.json` path are whole-value settings, not a list to extend.
  for f in fmiFlags loop
    if not stringEq(f, "default") and not (listLength(Util.stringSplitAtChar(f, ":")) == 2) then
      return;
    end if;
    names := listHead(Util.stringSplitAtChar(f, ":")) :: names;
  end for;
  loadProgram(className);
  mod := ProgramUtil.getNamedAnnotationExp(className, SymbolTable.getAbsyn(),
    Absyn.IDENT("__OpenModelica_simulationFlags"), SOME(NONE()), Util.id);
  args := match mod
    case SOME(Absyn.CLASSMOD(elementArgLst = args)) then args;
    else {};
  end match;
  for arg in args loop
    name := AbsynUtil.pathString(AbsynUtil.elementArgName(arg));
    value := fmuSimulationFlagValue(arg);
    if not listMember(name, names) then
      if CodegenWasmJit.fmuAcceptsFlag(name, value) then
        folded := (name + ":" + value) :: folded;
      else
        Error.addCompilerNotification("Leaving the __OpenModelica_simulationFlags entry " + name
          + "=\"" + value + "\" out of the FMU: it cannot honour it.");
      end if;
    end if;
  end for;
  if not listEmpty(folded) then
    FlagsUtil.setConfigStringList(Flags.FMI_FLAGS, listAppend(fmiFlags, listReverse(folded)));
  end if;
end fmuAnnotationSimulationFlags;

protected function fmuSimulationFlagValue
  "One __OpenModelica_simulationFlags entry as a `_flags.json` value; empty for a
   flag that takes none."
  input Absyn.ElementArg arg;
  output String value;
algorithm
  value := match arg
    local
      Absyn.Exp exp;
    case Absyn.ElementArg.MODIFICATION(modification =
        SOME(Absyn.Modification.CLASSMOD(eqMod = Absyn.EqMod.EQMOD(exp = exp))))
      then
        match exp
          case Absyn.STRING("()") then "";
          case Absyn.STRING() then exp.value;
          else Dump.printExpStr(exp);
        end match;
    else "";
  end match;
end fmuSimulationFlagValue;

protected function reportFMUPlatformsBuilt
  "The platform progress the C export reports around each platform's compile.
   A wasm FMU is already linked by the time `translateModel` returns, so the pair
   is reported once the .fmu is there — which is where the C export's own
   messages land relative to the translation's, so the log reads the same either
   way."
  input list<String> platforms;
protected
  Integer platformIndex = 0, platformCount = listLength(platforms);
  String platformName;
algorithm
  for platform in platforms loop
    platformIndex := platformIndex + 1;
    platformName := listGet(Util.stringSplitAtChar(platform, " "), 1);
    System.reportProgress(intDiv((platformIndex - 1) * 1000, platformCount), 4 /* PHASE_BACKEND */);
    System.reportProgressMessage("Building FMU for " + platformName + " (" + String(platformIndex) + "/" + String(platformCount) + ")");
    Error.addCompilerNotification("Building FMU for platform '" + platformName + "' (" + String(platformIndex) + "/" + String(platformCount) + ").");
    Error.addCompilerNotification("Finished FMU for platform '" + platformName + "' (" + String(platformIndex) + "/" + String(platformCount) + ").");
  end for;
  System.reportProgress(1000, 4 /* PHASE_BACKEND */);
end reportFMUPlatformsBuilt;

protected function fmuSimulationSettings
  "The SimulationSettings an FMU export runs with: the experiment (experimentOptions),
   with `method` folded in when it is not \"<default>\" (a Co-Simulation FMU embeds
   its integrator, so the solver is chosen at export time)."
  input Absyn.Path className;
  input String inFileNamePrefix;
  input String method = "<default>";
  input list<tuple<String, Values.Value>> experimentArgs = {} "The given experiment arguments";
  output SimCode.SimulationSettings simSettings;
protected
  String filenameprefix;
algorithm
  filenameprefix := Util.stringReplaceChar(if inFileNamePrefix == "<default>" then AbsynUtil.pathLastIdent(className) else inFileNamePrefix, ".", "_");
  simSettings := convertSimulationOptionsToSimCode(
    experimentOptions(className, experimentArgs, filenameprefix, SOME(defaultSimulationOptions)));
  if method <> "<default>" then
    simSettings.method := method;
  end if;
end fmuSimulationSettings;

protected function buildModelFMU
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input Absyn.Path className "path for the model";
  input String FMUVersion;
  input String inFMUType;
  input String inFileNamePrefix;
  input Boolean addDummy "if true, add a dummy state";
  input list<String> platforms = {"static"};
  input Option<SimCode.SimulationSettings> inSimSettings = NONE();
  input String method = "<default>" "`buildModelFMU(method=)`, folded into --fmiFlags where the FMU accepts it";
  output FCore.Cache cache;
  output Values.Value outValue;
protected
  Flags.Flag flags;
algorithm
  if isProtectedContentAccess(className) then
    // if AST contains encrypted class show nothing
    cache := inCache;
    outValue := Values.STRING("");
  else
    flags := loadCommandLineOptionsFromModel(className);
    fmuMethodToSimulationFlag(method, isWasmFMUExport(FMUVersion, platforms));
    fmuAnnotationSimulationFlags(className, isWasmFMUExport(FMUVersion, platforms));

    try
      (cache, outValue) := callBuildModelFMU(inCache,inEnv,className,FMUVersion,inFMUType,inFileNamePrefix,addDummy,platforms,inSimSettings);
      // reset to the original flags
      FlagsUtil.saveFlags(flags);
    else
      FlagsUtil.saveFlags(flags);
      fail();
    end try;
  end if;
end buildModelFMU;

public function callBuildModelFMU
 " Author: Frenkel TUD
   Translates a model into target code and writes also a makefile."
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input Absyn.Path className "path for the model";
  input String inFMUVersion;
  input String inFMUType;
  input String inFileNamePrefix;
  input Boolean addDummy "if true, add a dummy state";
  input list<String> platforms = {"static"};
  input Option<SimCode.SimulationSettings> inSimSettings = NONE();
  output FCore.Cache cache;
  output Values.Value outValue;
protected
  Boolean success;
  String filenameprefix, fmutmp, logfile, configureLogFile, dir;
  String fmuTargetName;
  SimCode.SimulationSettings simSettings;
  list<String> libs = {} "the reuse path translates nothing, so nothing reports libraries";
  Boolean isWindows;
  Integer platformIndex, platformCount;
  String platformName;
  String FMUVersion = inFMUVersion;
  String FMUType = inFMUType;
  // FMI 1.0 is deprecated and the wasm export does not serve it; such a request
  // is the C export's business even under the wasm simCodeTarget.
  Boolean wasmRequested = listMember("wasm", platforms);
  Boolean wasmTarget = Config.simCodeTarget() == "wasm-jit" or Config.simCodeTarget() == "wasm";
  Boolean isWasmFMU = isWasmFMUExport(FMUVersion, platforms);
  Option<SimCode.SimCode> keptSimCode;
  SimCode.SimCode keptTranslation;
  // Reached through the target, the caller still wants an FMU the ordinary
  // tooling can load, so it gets this machine's platform too.
  list<String> nativePlatforms = if wasmRequested then List.select(platforms, isNotWasmPlatform) else {"native"};
  Boolean withFMI2 = false;
algorithm
  cache := inCache;
  // Internal, for OpenModelicaLibraryTesting only: an FMI 3.0 binary that also
  // serves FMI 2.0, in an FMU laid out for FMI 2.0. modelDescription.fmi3.xml is
  // the FMI 3.0 description. A wasm simCodeTarget gets the C export, as FMI 1.0 does.
  if FMUVersion == "2.0+3.0" then
    if wasmRequested or not (Config.simCodeTarget() == "C" or wasmTarget) then
      outValue := Values.STRING("");
      Error.addCompilerError("FMI version 2.0+3.0 needs the C export and native platforms.");
      return;
    end if;
    FMUVersion := "3.0";
    withFMI2 := true;
    isWasmFMU := false;
  end if;
  if not FMI.checkFMIVersion(FMUVersion) then
    outValue := Values.STRING("");
    Error.addMessage(Error.UNKNOWN_FMU_VERSION, {FMUVersion});
    return;
  elseif not FMI.checkFMIType(FMUType) then
    outValue := Values.STRING("");
    Error.addMessage(Error.UNKNOWN_FMU_TYPE, {FMUType});
    return;
  end if;
  if not FMI.canExportFMU(FMUVersion, FMUType) then
    outValue := Values.STRING("");
    Error.addMessage(Error.FMU_EXPORT_NOT_SUPPORTED, {FMUType, FMUVersion});
    return;
  end if;
  if wasmRequested and FMUVersion == "1.0" then
    outValue := Values.STRING("");
    Error.addMessage(Error.FMU_EXPORT_WASM_FMI1, {});
    return;
  end if;
  if FMI.isFMIVersion10(FMUVersion) then
    Error.addMessage(Error.FMU_EXPORT_FMI1_DEPRECATED, {});
  end if;
  // without a native binary to load it, the wasm model is only reachable as fmi-ls-wasm,
  // which is layered on FMI 3.0
  if wasmRequested and FMUVersion == "2.0" and listEmpty(nativePlatforms) then
    Error.addMessage(Error.FMU_EXPORT_WASM_FMI2_AS_FMI3, {});
    FMUVersion := "3.0";
  end if;
  if Config.simCodeTarget() == "Cpp" and FMI.isFMICSType(FMUType) then
    Error.addMessage(Error.FMU_EXPORT_NOT_SUPPORTED_CPP, {FMUType});
    FMUType := "me";
  end if;
  // The FMI 2.0 side of a 2.0+3.0 FMU has no fmi-ls-dae.
  if Flags.getConfigBool(Flags.DAE_MODE) then
    FMUType := daeModeFMUType(FMUType, if withFMI2 then "2.0" else FMUVersion, isWasmFMU);
  end if;
  if Flags.getConfigBool(Flags.DAE_MODE) and not canExportDaeModeFMU(FMUType, if withFMI2 then "2.0" else FMUVersion, isWasmFMU) then
    outValue := Values.STRING("");
    Error.addMessage(Error.FMU_EXPORT_DAE_MODE_ME, {FMUType});
    return;
  end if;

  // NOTE: The FMUs use fileNamePrefix for the internal name when it would be expected to be fileNamePrefix that decides the .fmu filename
  //       The scripting environment from a user's perspective is like that. fmuTargetName is the name of the .fmu in the templates, etc.
  filenameprefix := Util.stringReplaceChar(if inFileNamePrefix == "<default>" then AbsynUtil.pathLastIdent(className) else inFileNamePrefix, ".", "_");
  fmuTargetName := if FMUVersion == "1.0" then filenameprefix else (if inFileNamePrefix == "<default>" then AbsynUtil.pathLastIdent(className) else inFileNamePrefix);
  if isSome(inSimSettings)  then
    SOME(simSettings) := inSimSettings;
  else
    simSettings := fmuSimulationSettings(className, inFileNamePrefix);
  end if;
  // The wasm FMU export uses the wasm-jit code generator; the flag change is
  // reverted by buildModelFMU's saveFlags wrapper.
  if isWasmFMU then
    FlagsUtil.setConfigString(Flags.SIMCODE_TARGET, "wasm-jit");
    // Every other entry names a native platform the FMU should also serve.
    FlagsUtil.setConfigString(Flags.FMU_NATIVE_PLATFORMS, stringDelimitList(nativePlatforms, ","));
  elseif wasmTarget then
    // A browser omc has no C code generator and says so from there.
    FlagsUtil.setConfigString(Flags.SIMCODE_TARGET, "C");
  end if;
  FlagsUtil.setConfigBool(Flags.BUILDING_FMU, true);
  FlagsUtil.setConfigString(Flags.FMI_VERSION, FMUVersion);
  FlagsUtil.setConfigBool(Flags.FMU_WITH_FMI2, withFMI2);
  // A translateModelFMU of this model, this FMI version and this kind of
  // interface, off the program still loaded and under the flags still set, has
  // already done the translation: render the metadata and link the adapter onto
  // the kernel it left rather than translating again. The flags are read after
  // the munging above so both phases fingerprint the same state.
  keptSimCode := if isWasmFMU then SimCodeMain.fmuTranslationFor(FMUVersion, FMUType, className, SOME(simSettings)) else NONE();
  try
    if isSome(keptSimCode) then
      SOME(keptTranslation) := keptSimCode;
      Error.addCompilerNotification("Exporting the translation translateModelFMU already made; the model is not translated again.");
      SimCodeMain.emitWasmFMU(keptTranslation, FMUVersion, FMUType, SymbolTable.getAbsyn());
      success := true;
    else
      (success, cache, libs, _, _) := SimCodeMain.translateModel(SimCodeMain.TranslateModelKind.FMU(FMUType, fmuTargetName, false),
                                              cache, inEnv, className, filenameprefix, true, Flags.getConfigBool(Flags.DAE_MODE), true, SOME(simSettings));
    end if;
    true := success;
    outValue := Values.STRING((if not Testsuite.isRunning() then System.pwd() + Autoconf.pathDelimiter else "") + fmuTargetName + ".fmu");
  else
    outValue := Values.STRING("");
    FlagsUtil.setConfigBool(Flags.BUILDING_FMU, false);
    FlagsUtil.setConfigString(Flags.FMI_VERSION, "");
    FlagsUtil.setConfigBool(Flags.FMU_WITH_FMI2, false);
    return;
  end try;
  FlagsUtil.setConfigBool(Flags.BUILDING_FMU, false);
  FlagsUtil.setConfigString(Flags.FMI_VERSION, "");
  FlagsUtil.setConfigBool(Flags.FMU_WITH_FMI2, false);

  System.realtimeTick(ClockIndexes.RT_CLOCK_BUILD_MODEL);

  isWindows := Autoconf.os == "Windows_NT";

  fmutmp := Util.hashFileNamePrefix(filenameprefix) + ".fmutmp";
  logfile := filenameprefix + ".log";
  dir := fmutmp+"/sources/";

  // wasm FMU: CodegenWasmJit.emitMeFmu already wrote the self-contained
  // <name>.fmu (component linked in Rust, ZIP assembled in Rust) — nothing to
  // build or zip. Just confirm it exists. With --fmuDirectory it is an unzipped
  // directory of that name instead.
  if isWasmFMU then
    if not (System.regularFileExists(fmuTargetName + ".fmu")
            or (Flags.getConfigBool(Flags.FMU_DIRECTORY) and System.directoryExists(fmuTargetName + ".fmu"))) then
      Error.addMessage(Error.SIMULATOR_BUILD_ERROR, {"wasm FMU export produced no " + fmuTargetName + ".fmu"});
      outValue := Values.STRING("");
      return;
    end if;
    reportFMUPlatformsBuilt(platforms);
    return;
  end if;

  if Config.simCodeTarget() == "Cpp" then
    System.removeDirectory("binaries");
    for platform in platforms loop
      if platform == "dynamic" or platform == "static" then
        CevalScript.compileModel(filenameprefix + "_FMU", libs, makeVars={"ZIP_FMU=NO"});
      else
        CevalScript.compileModel(filenameprefix + "_FMU", libs,
                                 makeVars={"TARGET_TRIPLET=" + platform, "ZIP_FMU=NO"});
      end if;
      ExecStat.execStat("buildModelFMU: Generate C++ for platform " + platform);
    end for;
    System.removeFile(fmuTargetName + ".fmu");
    if not Unzip.zipPaths(fmuTargetName + ".fmu", System.pwd(),
        list(f for f guard System.regularFileExists(f) or System.directoryExists(f)
               in {"modelDescription.xml", "binaries", "sources", "documentation", "extra"})) then
      ExecStat.execStat("buildModelFMU failed");
      fail();
    end if;
    System.removeDirectory("documentation");
    if 0 <> System.systemCallRestrictedEnv(Autoconf.make + " -f " + filenameprefix + "_FMU.makefile clean", outFile=logfile) then
      // do nothing
    end if;
    return;
  end if;
  CevalScript.compileModel(filenameprefix+"_FMU" , libs);
  ExecStat.execStat("buildModelFMU: Generate the FMI files");

  // A docker build compiles the FMU from sources/, which --fmiSources=false only
  // strips when packing, so the Rust half has to be there too.
  if Config.simCodeRustRuntime() and not System.directoryExists(fmutmp + "/sources/rust")
     and List.any(platforms, isDockerPlatform) then
    SimCodeMain.copyFmuRustSources(fmutmp);
  end if;

  // Configure and build the FMU with CMake
  // Compiling for several platforms takes minutes per platform, so report which one is
  // being built. Error.checkCancel() hands the thread to the host UI between platforms,
  // which is what keeps OMEdit responsive and lets Cancel through.
  platformCount := listLength(platforms);
  platformIndex := 0;
  for platform in platforms loop
    platformIndex := platformIndex + 1;
    platformName := listGet(Util.stringSplitAtChar(platform, " "), 1);
    Error.checkCancel();
    System.reportProgress(intDiv((platformIndex - 1) * 1000, platformCount), 4 /* PHASE_BACKEND */);
    System.reportProgressMessage("Building FMU for " + platformName + " (" + String(platformIndex) + "/" + String(platformCount) + ")");
    Error.addCompilerNotification("Building FMU for platform '" + platformName + "' (" + String(platformIndex) + "/" + String(platformCount) + ").");

    configureLogFile := System.realpath(fmutmp)+"/resources/"+System.stringReplace(platformName,"/","-")+".log";
    configureFMU_cmake(platform, fmutmp, filenameprefix, configureLogFile, libs, isWindows);
    if Flags.getConfigEnum(Flags.FMI_FILTER) == Flags.FMI_BLACKBOX or Flags.getConfigEnum(Flags.FMI_FILTER) == Flags.FMI_PROTECTED then
      System.removeFile(configureLogFile);
    end if;
    Error.addCompilerNotification("Finished FMU for platform '" + platformName + "' (" + String(platformIndex) + "/" + String(platformCount) + ").");
    ExecStat.execStat("buildModelFMU: Generate platform " + platform);
  end for;
  System.reportProgress(1000, 4 /* PHASE_BACKEND */);
  System.reportProgressMessage("Packing FMU");
  Error.checkCancel();

  // check for '--fmiSources=false' or '--fmiFilter=blackBox' and remove the sources directory before packing the fmu
  if Flags.getConfigEnum(Flags.FMI_SOURCES) == Flags.FMI_SOURCES_NONE or Flags.getConfigEnum(Flags.FMI_FILTER) == Flags.FMI_BLACKBOX then
    if not System.removeDirectory(fmutmp + "/sources/") then
      Error.addInternalError("Failed to remove directory: " + fmutmp, sourceInfo());
    end if;
  end if;

  System.removeFile(fmutmp + "/.external_include_dirs");
  System.removeFile(fmuTargetName + ".fmu");
  if not Unzip.zipPath(fmuTargetName + ".fmu", fmutmp, "") then
    ExecStat.execStat("buildModelFMU failed");
    fail();
  end if;

  if not Flags.isSet(Flags.GEN_DEBUG_SYMBOLS) then
    if not System.removeDirectory(fmutmp) then
      Error.addInternalError("Failed to remove directory: " + fmutmp, sourceInfo());
    end if;
  end if;
end callBuildModelFMU;

protected function isWasmFMUExport
  "Whether `buildModelFMU` takes the wasm (fmi-ls-wasm) route: the `wasm` platform
   was asked for, or the simCodeTarget is already a wasm one. FMI 1.0 never does."
  input String FMUVersion;
  input list<String> platforms;
  output Boolean isWasm;
algorithm
  isWasm := (listMember("wasm", platforms) or Config.simCodeTarget() == "wasm-jit"
             or Config.simCodeTarget() == "wasm") and FMUVersion <> "1.0";
end isWasmFMUExport;

protected function isNotWasmPlatform
  "\"static\"/\"dynamic\" are the C target's own platform names, meaningless once
   the export is a wasm one; every other entry names a native platform."
  input String platform;
  output Boolean keep = not (platform == "wasm" or platform == "static" or platform == "dynamic");
end isNotWasmPlatform;

protected function buildEncryptedPackage
  input Absyn.Path className "path for the model";
  input Boolean encrypt;
  input Absyn.Program inProgram;
  output Boolean success = false;
protected
  Absyn.Class cls;
  String fileName, logFile, omhome, pd, ext, packageTool, packageToolArgs, command;
  Boolean runCommand;
  String molName, dirPath;
algorithm
  cls := ProgramUtil.getPathedClassInProgram(className, inProgram);
  fileName := AbsynUtil.classFilename(cls);
  logFile := "buildEncryptedPackage.log";
  runCommand := true;
  if (System.regularFileExists(fileName)) then
    // get OPENMODELICAHOME
    omhome := Settings.getInstallationDirectoryPath();
    pd := Autoconf.pathDelimiter;
    ext := if Autoconf.os == "Windows_NT" then ".exe" else "";
    if encrypt then
      // create the path till packagetool
      packageTool := stringAppendList({omhome,pd,"bin",pd,"omc-semla",pd,"packagetool",ext});
      if System.regularFileExists(packageTool) then
        // create the list of arguments for packagetool
        packageToolArgs := "-librarypath \"" + System.dirname(fileName) + "\" -version \"1.0\" -language \"3.2\" -encrypt \"" + boolString(encrypt) + "\"";
        command := stringAppendList({"\"",packageTool,"\""," ",packageToolArgs});
      else
        Error.addMessage(Error.ENCRYPTION_NOT_SUPPORTED, {packageTool});
        runCommand := false;
        command := "";
      end if;
    else
      molName := System.pwd() + pd + AbsynUtil.pathString(className) + ".mol";
      System.removeFile(molName);
      if StringUtil.endsWith(fileName, "package.mo") then
        dirPath := System.dirname(fileName);
        success := Unzip.zipPath(molName, dirPath, System.basename(dirPath));
      else
        success := Unzip.zipPath(molName, fileName, System.basename(fileName));
      end if;
      runCommand := false;
      command := "";
    end if;

    if runCommand then
      // remove the logFile if it already exists.
      if System.regularFileExists(logFile) then
        System.removeFile(logFile);
      end if;
      // run the command
      success := 0 == System.systemCall(command, logFile);
      if not(success) then
        Error.addCompilerError("Command failed: " + command);
      end if;
    end if;
  else
    Error.addMessage(Error.FILE_NOT_FOUND_ERROR, {fileName});
  end if;
end buildEncryptedPackage;

protected function translateModelXML " author: Alachew
 translates a model into XML code "
  input output FCore.Cache cache;
  input FCore.Graph env;
  input Absyn.Path className "path for the model";
  output Values.Value outValue;
  input String fileNamePrefix;
  input Boolean addDummy "if true, add a dummy state";
  input Option<SimCode.SimulationSettings> inSimSettingsOpt;
protected
  Boolean success;
algorithm
  if isProtectedContentAccess(className) then
    // if AST contains encrypted class show nothing
    outValue := Values.STRING("");
  else
    (success,cache) := SimCodeMain.translateModel(SimCodeMain.TranslateModelKind.XML(), cache, env, className, fileNamePrefix, true, false, true, inSimSettingsOpt);
    outValue := Values.STRING(if success then ((if not Testsuite.isRunning() then System.pwd() + Autoconf.pathDelimiter else "") + fileNamePrefix+".xml") else "");
  end if;
end translateModelXML;

public function translateGraphics "function: translates the graphical annotations from old to new version"
  input Absyn.Path className;
  input Absyn.Msg inMsg;
  output Values.Value outValue;
algorithm
  outValue := matchcontinue inMsg
    local
      Absyn.Program p;
      String errorMsg,retStr,s1;
      Absyn.Class cls, refactoredClass;
      Absyn.Within within_;
      Boolean strEmpty;

    case _
      algorithm
        p := SymbolTable.getAbsyn();
        cls := ProgramUtil.getPathedClassInProgram(className, p);
        refactoredClass := Refactor.refactorGraphicalAnnotation(p, cls);
        within_ := ProgramUtil.buildWithin(className);
        SymbolTable.setAbsyn(ProgramUtil.updateProgram(Absyn.PROGRAM({refactoredClass}, within_), p));
        s1 := AbsynUtil.pathString(className);
        retStr:=stringAppendList({"Translation of ",s1," successful.\n"});
      then Values.STRING(retStr);

    else
      algorithm
        errorMsg := Error.printMessagesStr(false);
        strEmpty := (stringCompare("",errorMsg)==0);
        errorMsg := if strEmpty then "Internal error, translating graphics to new version" else errorMsg;
      then Values.STRING(errorMsg);
  end matchcontinue;
end translateGraphics;


protected function calculateSimulationSettings " author: x02lucpo
 calculates the start,end,interval,stepsize, method and initFileName"
  input FCore.Cache inCache;
  input list<Values.Value> vals;
  output FCore.Cache outCache;
  output SimCode.SimulationSettings outSimSettings;
algorithm
  (outCache,outSimSettings) := match (inCache,vals)
    local
      String method_str,options_str,outputFormat_str,variableFilter_str;
      Values.Value starttime_v,stoptime_v,tolerance_v;
      Integer interval_i;
      Real starttime_r,stoptime_r,tolerance_r;
      FCore.Cache cache;
      String cflags, simflags;
    case (cache, {Values.CODE(Absyn.C_TYPENAME(_)),starttime_v,stoptime_v,Values.INTEGER(interval_i),tolerance_v,Values.STRING(method_str),_,Values.STRING(options_str),Values.STRING(outputFormat_str),Values.STRING(variableFilter_str),Values.STRING(cflags),Values.STRING(simflags)})
      algorithm
        starttime_r := ValuesUtil.valueReal(starttime_v);
        stoptime_r := ValuesUtil.valueReal(stoptime_v);
        tolerance_r := ValuesUtil.valueReal(tolerance_v);
        outSimSettings := SimCodeMain.createSimulationSettings(starttime_r,stoptime_r,interval_i,tolerance_r,method_str,options_str,outputFormat_str,variableFilter_str,cflags,simflags);
      then
        (cache, outSimSettings);
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {"CevalScriptBackend.calculateSimulationSettings failed: " + ValuesDump.valString(Values.TUPLE(vals))});
      then
        fail();
  end match;
end calculateSimulationSettings;

protected function getListFirstShowError
"@author: adrpo
 return the first element in the list and the rest of values.
 if the list is empty display the errorMessage!"
  input list<Values.Value> inValues;
  input String errorMessage;
  output Values.Value outValue;
  output list<Values.Value> restValues;
algorithm
  (outValue, restValues) := match inValues
    local
      Values.Value v;
      list<Values.Value> rest;

    // everything is fine and dandy
    case v::rest then (v, rest);

    // ups, we're missing an argument
    case {}
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {errorMessage});
      then
        fail();
  end match;
end getListFirstShowError;

protected function getListNthShowError
"@author: adrpo
 return the N-th element in the list and the rest of values.
 if the list is empty display the errorMessage!"
  input list<Values.Value> inValues;
  input String errorMessage;
  input Integer currentElement;
  input Integer nthElement;
  output Values.Value outValue;
algorithm
  outValue := matchcontinue(inValues, currentElement, nthElement)
    local
      Values.Value v;
      list<Values.Value> lst,rest;
      Integer i,n;

    // everything is fine and dandy
    case (lst, i, n)
      algorithm
        true := i < n;
        (_,rest) := getListFirstShowError(lst,errorMessage);
        v := getListNthShowError(rest,errorMessage, i+1, n);
      then v;

    // everything is fine and dandy
    case (lst, _, _)
      algorithm
      (v, _) := getListFirstShowError(lst,errorMessage);
    then v;

  end matchcontinue;
end getListNthShowError;

protected function moveClass
  "Moves the referenced class by a certain offset in the given program, relative
   to other classes."
  input Absyn.Path inClassName;
  input Integer inOffset;
  input Absyn.Program inProgram;
  output Absyn.Program outProgram;
  output Boolean outSuccess;
protected
  Absyn.Path parent_cls;
  String cls_name;
algorithm
  // No offset, nothing to do.
  if inOffset == 0 then
    outProgram := inProgram;
    outSuccess := true;
    return;
  end if;

  try
    if AbsynUtil.pathIsIdent(inClassName) then
      // Simple identifier, move a top-level class in the program.
      outProgram := moveClassInProgram(AbsynUtil.pathFirstIdent(inClassName), inOffset, inProgram);
    else
      // Qualified identifier, move the class inside its parent.
      (parent_cls, Absyn.IDENT(cls_name)) := AbsynUtil.splitQualAndIdentPath(inClassName);
      outProgram := Interactive.transformPathedClassInProgram(parent_cls, inProgram,
         function moveClassInClass(inName = cls_name, inOffset = inOffset));
    end if;

    outSuccess := true;
  else
    outProgram := inProgram;
    outSuccess := false;
  end try;
end moveClass;

protected function moveClassToTop
  "Moves a named class to the top of its enclosing class."
  input Absyn.Path inClassName;
  input Absyn.Program inProgram;
  output Absyn.Program outProgram = inProgram;
  output Boolean outSuccess;
protected
  Absyn.Path parent_cls;
  String cls_name;
algorithm
  try
    if AbsynUtil.pathIsIdent(inClassName) then
      outProgram := match outProgram
        local
          list<Absyn.Class> classes;
          Absyn.Class cls;

        case Absyn.PROGRAM()
          algorithm
            (classes, SOME(cls)) :=
              List.deleteMemberOnTrue(AbsynUtil.pathFirstIdent(inClassName),
                outProgram.classes, AbsynUtil.isClassNamed);
            outProgram.classes := cls :: classes;
          then
            outProgram;
      end match;
    else
      (parent_cls, Absyn.IDENT(cls_name)) := AbsynUtil.splitQualAndIdentPath(inClassName);
      outProgram := Interactive.transformPathedClassInProgram(parent_cls, inProgram,
        function moveClassToTopInClass(inName = cls_name));
    end if;

    outSuccess := true;
  else
    outSuccess := false;
  end try;
end moveClassToTop;

protected function moveClassToBottom
  "Moves a named class to the bottom of its enclosing class."
  input Absyn.Path inClassName;
  input Absyn.Program inProgram;
  output Absyn.Program outProgram = inProgram;
  output Boolean outSuccess;
protected
  Absyn.Path parent_cls;
  String cls_name;
algorithm
  try
    if AbsynUtil.pathIsIdent(inClassName) then
      outProgram := match outProgram
        local
          list<Absyn.Class> classes;
          Absyn.Class cls;

        case Absyn.PROGRAM()
          algorithm
            (classes, SOME(cls)) :=
              List.deleteMemberOnTrue(AbsynUtil.pathFirstIdent(inClassName),
                outProgram.classes, AbsynUtil.isClassNamed);
            outProgram.classes := listAppend(classes, {cls});
          then
            outProgram;
      end match;
    else
      (parent_cls, Absyn.IDENT(cls_name)) := AbsynUtil.splitQualAndIdentPath(inClassName);
      outProgram := Interactive.transformPathedClassInProgram(parent_cls, inProgram,
        function moveClassToBottomInClass(inName = cls_name));
    end if;

    outSuccess := true;
  else
    outSuccess := false;
  end try;
end moveClassToBottom;

protected function moveClassInProgram
  "Moves a named class a certain offset within a program."
  input String inName;
  input Integer inOffset;
  input Absyn.Program inProgram;
  output Absyn.Program outProgram = inProgram;
algorithm
  outProgram := match outProgram
    case Absyn.PROGRAM()
      algorithm
        outProgram.classes := moveClassInClassList(inName, inOffset, outProgram.classes);
      then
        outProgram;
  end match;
end moveClassInProgram;

protected function moveClassInClassList
  "Moves a named class a certain offset within a list of classes. Fails if no
   class with the given name could be found."
  input String inName;
  input Integer inOffset;
  input list<Absyn.Class> inClasses;
  output list<Absyn.Class> outClasses;
protected
  Absyn.Class cls;
  list<Absyn.Class> acc = {}, rest = inClasses;
  String name;
  Integer offset;
algorithm
  // Move classes from rest to acc until we find the class.
  // This will intentionally fail if the class isn't found.
  while true loop
    (cls as Absyn.CLASS(name = name)) :: rest := rest;

    if name == inName then
      break;
    else
      acc := cls :: acc;
    end if;
  end while;

  if inOffset > 0 then
    // Clamp offset so we don't move outside the list.
    offset := min(inOffset, listLength(rest));

    // Move 'offset' number of classes from rest to acc.
    for i in 1:offset loop
      acc := listHead(rest) :: acc;
      rest := listRest(rest);
    end for;
  else
    // Clamp offset so we don't move outside the list.
    offset := max(inOffset, -listLength(acc));

    // Move 'offset' number of classes from acc to rest.
    for i in offset:-1 loop
      rest := listHead(acc) :: rest;
      acc := listRest(acc);
    end for;
  end if;

  // Assemble the class list again with the class in the correct position.
  outClasses := List.append_reverse(acc, cls :: rest);
end moveClassInClassList;

protected function moveClassInClass
  "Moves a named class a certain offset within another class. Only handles long
  class and class extends definitions, since there's no meaningful way of moving
  a class inside e.g. a short class definition. Fails if the class can't be
  found. An out of bounds offset is clamped."
  input String inName;
  input Integer inOffset;
  input Absyn.Class inClass;
  output Absyn.Class outClass;
protected
  Absyn.ClassDef body;
algorithm
  Absyn.CLASS(body = body) := inClass;

  body := match body
    case Absyn.PARTS()
      algorithm
        body.classParts := moveClassInClassParts(inName, inOffset, body.classParts);
      then
        body;

    case Absyn.CLASS_EXTENDS()
      algorithm
        body.parts := moveClassInClassParts(inName, inOffset, body.parts);
      then
        body;

  end match;

  outClass := AbsynUtil.setClassBody(inClass, body);
end moveClassInClass;

protected function moveClassInClassParts
  input String inName;
  input Integer inOffset;
  input list<Absyn.ClassPart> inClassParts;
  output list<Absyn.ClassPart> outClassParts = inClassParts;
protected
  Absyn.ClassPart part;
  list<Absyn.ClassPart> acc = {}, rest = inClassParts, parts;
  Option<Absyn.ElementItem> cls = NONE();
  Integer offset;
  Boolean is_public, is_empty;
algorithm
  // Go through the parts until we find the one containing the named class.
  while true loop
    part :: rest := rest;
    (part, cls, offset, is_public) := moveClassInClassPart(inName, inOffset, part);

    if isSome(cls) then
      break;
    else
      acc := part :: acc;
    end if;
  end while;

  is_empty := AbsynUtil.isEmptyClassPart(part);
  // Operate on either rest or acc depending on offset direction.
  parts := if offset > 0 then rest else acc;

  if listEmpty(parts) and offset <> 0 then
    // No parts left but offset isn't 0, insert the class at the end.
    parts := moveClassInClassParts3(Util.getOption(cls), offset < 0, is_public, part, parts);
  else
    // Otherwise, keeps moving the class until it's in the correct part.
    parts := moveClassInClassParts2(Util.getOption(cls), offset, is_public, parts);

    if not is_empty then
      // Only add the part we moved the class from if it contains something.
      parts := part :: parts;
    end if;
  end if;

  if offset > 0 then
    rest := parts;
  else
    acc := parts;
  end if;

  // If the part we moved the class from is empty, try to merge the surrounding
  // parts so that repeated moving don't fragment the class.
  if is_empty and not listEmpty(rest) then
    part :: rest := rest;
    acc := mergeClassPartWithList(part, acc);
  end if;

  outClassParts := List.append_reverse(acc, rest);
end moveClassInClassParts;

protected function mergeClassPartWithList
  "Tries to merge the given class part with the first part in the list. If they
   are not the same type it just adds the part to the head of the list instead."
  input Absyn.ClassPart inClassPart;
  input list<Absyn.ClassPart> inClassParts;
  output list<Absyn.ClassPart> outClassParts;
protected
  Absyn.ClassPart part;
  list<Absyn.ClassPart> rest;
algorithm
  outClassParts := match (inClassPart, inClassParts)
    case (Absyn.PUBLIC(), (part as Absyn.PUBLIC()) :: rest)
      then Absyn.PUBLIC(listAppend(part.contents, inClassPart.contents)) :: rest;
    case (Absyn.PROTECTED(), (part as Absyn.PROTECTED()) :: rest)
      then Absyn.PROTECTED(listAppend(part.contents, inClassPart.contents)) :: rest;
    else inClassPart :: inClassParts;
  end match;
end mergeClassPartWithList;

protected function moveClassInClassParts2
  "Helper function to moveClassInClassParts. Inserts the class into the correct
   class part."
  input Absyn.ElementItem inClass;
  input Integer inOffset;
  input Boolean inIsPublic;
  input list<Absyn.ClassPart> inClassParts;
  output list<Absyn.ClassPart> outClassParts;
protected
  Absyn.ClassPart part;
  list<Absyn.ClassPart> rest = inClassParts, parts, acc = {};
  Integer offset = inOffset;
  Boolean moved;
algorithm
  // Loop while we still have some offset to move the class.
  while offset <> 0 loop
    part :: rest := rest;
    // Move the class through the next part.
    (parts, offset, moved) := moveClassInClassPart3(inClass, offset, inIsPublic, part);

    if listEmpty(rest) and not moved then
      // We ran out of class parts, add the class at the end.
      acc := moveClassInClassParts3(inClass, inOffset > 0, inIsPublic, part, acc);
      break;
    elseif offset == 0 and not moved then
      // The offset is zero, but the class still hasn't been inserted anywhere.
      // This happens when the class was just moved outside the current part,
      // and should be inserted into the next one.
      // Add the parts we've just processed.
      acc := listAppend(parts, acc);
      // Add the class to the next part if it has the same protection, otherwise
      // create a new part for it.
      part :: rest := rest;
      acc := moveClassInClassParts3(inClass, inOffset > 0, inIsPublic, part, acc);
      break;
    end if;

    acc := listAppend(if inOffset > 0 then parts else listReverse(parts), acc);
  end while;

  outClassParts := List.append_reverse(acc, rest);
end moveClassInClassParts2;

protected function moveClassInClassParts3
  "Helper function to moveClassInClassParts2. Inserts a class into a given class
   part if they have the same protection, or create a new part for the class
   otherwise. Then the part(s) are added to the given list of parts."
  input Absyn.ElementItem inClass;
  input Boolean inPositiveOffset;
  input Boolean inIsPublic;
  input Absyn.ClassPart inClassPart;
  input list<Absyn.ClassPart> inClassParts;
  output list<Absyn.ClassPart> outClassParts;
algorithm
  outClassParts := match (inPositiveOffset, inIsPublic, inClassPart)
    case (true,  true,  Absyn.PUBLIC())
      then Absyn.PUBLIC(inClass :: inClassPart.contents) :: inClassParts;
    case (true,  false, Absyn.PROTECTED())
      then Absyn.PROTECTED(inClass :: inClassPart.contents) :: inClassParts;
    case (false, true,  Absyn.PUBLIC())
      then Absyn.PUBLIC(listAppend(inClassPart.contents, {inClass})) :: inClassParts;
    case (false, false, Absyn.PROTECTED())
      then Absyn.PROTECTED(listAppend(inClassPart.contents, {inClass})) :: inClassParts;
    case (_,  true,  _)
      then Absyn.PUBLIC({inClass}) :: inClassPart :: inClassParts;
    case (_,  false, _)
      then Absyn.PROTECTED({inClass}) :: inClassPart :: inClassParts;
  end match;
end moveClassInClassParts3;

protected function moveClassInClassPart
  "Moves a named class a certain offset within a single class part."
  input String inName;
  input Integer inOffset;
  input Absyn.ClassPart inClassPart;
  output Absyn.ClassPart outClassPart = inClassPart;
  output Option<Absyn.ElementItem> outClass;
  output Integer outRemainingOffset;
  output Boolean outIsPublic;
protected
  list<Absyn.ElementItem> elements;
algorithm
  (outClassPart, outClass, outRemainingOffset, outIsPublic) := match outClassPart
    case Absyn.PUBLIC()
      algorithm
        (elements, outClass, outRemainingOffset) :=
          moveClassInClassPart2(inName, inOffset, outClassPart.contents);
        outClassPart.contents := elements;
      then
        (outClassPart, outClass, outRemainingOffset, true);

    case Absyn.PROTECTED()
      algorithm
        (elements, outClass, outRemainingOffset) :=
          moveClassInClassPart2(inName, inOffset, outClassPart.contents);
        outClassPart.contents := elements;
      then
        (outClassPart, outClass, outRemainingOffset, false);

    else (outClassPart, NONE(), inOffset, false);
  end match;
end moveClassInClassPart;

protected function moveClassInClassPart2
  "Helper function to moveClassInClassPart. Moves a named class a certain offset
   within a list of element items."
  input String inName;
  input Integer inOffset;
  input list<Absyn.ElementItem> inElements;
  output list<Absyn.ElementItem> outElements;
  output Option<Absyn.ElementItem> outClass = NONE();
  output Integer outRemainingOffset;
protected
  Absyn.ElementItem e;
  list<Absyn.ElementItem> elements = inElements, acc = {};
algorithm
  // Try to find an element item containing the class we're looking for.
  while not listEmpty(elements) loop
    e :: elements := elements;

    if AbsynUtil.isElementItemClassNamed(inName, e) then
      // Found the class, exit the loop.
      outClass := SOME(e);
      break;
    else
      acc := e :: acc;
    end if;
  end while;

  // No class found.
  if isNone(outClass) then
    outElements := inElements;
    outRemainingOffset := inOffset;
    return;
  end if;

  // Try to move the class within the elements we have.
  (acc, elements, outRemainingOffset) :=
    moveClassInSplitClassPart(inOffset, acc, elements);

  // Insert the class again if it was moved within this class part. Otherwise it needs
  // to be moved into another class part, which is handled by moveClassInClassParts.
  if outRemainingOffset == 0 then
    elements := Util.getOption(outClass) :: elements;
  end if;

  outElements := List.append_reverse(acc, elements);
end moveClassInClassPart2;

protected function makeClassPart
  input list<Absyn.ElementItem> inElements;
  input Boolean inPublic;
  output Absyn.ClassPart outPart =
    if inPublic then Absyn.PUBLIC(inElements) else Absyn.PROTECTED(inElements);
end makeClassPart;

protected function moveClassInClassPart3
  "Helper function to moveClassInClassParts2. Moves a class a certain offset in
   a given class part."
  input Absyn.ElementItem inClass;
  input Integer inOffset;
  input Boolean inIsPublic;
  input Absyn.ClassPart inClassPart;
  output list<Absyn.ClassPart> outClassParts;
  output Integer outRemainingOffset;
  output Boolean outMoved = false;
protected
  Boolean same_part_type, reached_end;
  list<Absyn.ElementItem> elems_before, elems_after, elems;
algorithm
  // Fetch the elements of the part, and remember if it has the same protection
  // as the class to be moved.
  (elems, same_part_type) := match inClassPart
    case Absyn.PUBLIC() then (inClassPart.contents, inIsPublic);
    case Absyn.PROTECTED() then (inClassPart.contents, not inIsPublic);
  end match;

  // Use moveClassInSplitClassPart to shuffle elements.
  if inOffset > 0 then
    elems_before := {};
    elems_after := elems;
  else
    elems_before := elems;
    elems_after := {};
  end if;

  (elems_before, elems_after, outRemainingOffset, reached_end) :=
    moveClassInSplitClassPart(inOffset, listReverse(elems_before), elems_after);

  // No remaining offset, the class has been moved to where it should be.
  if outRemainingOffset == 0 then
    if same_part_type then
      // The class and the class part has the same protection, insert the class
      // into the part.
      elems := List.append_reverse(elems_before, inClass :: elems_after);
      outClassParts := {makeClassPart(elems, inIsPublic)};
      outMoved := true;
    elseif not reached_end then
      // If we did not reach the end, and the protection isn't the same, split
      // the class part into three potential parts, with the class in its own
      // part in the middle.
      outClassParts := if listEmpty(elems_before) then {} else
        {makeClassPart(listReverse(elems_before), not inIsPublic)};
      outClassParts := makeClassPart({inClass}, inIsPublic) :: outClassParts;
      if not listEmpty(elems_after) then
        outClassParts := makeClassPart(elems_after, not inIsPublic) :: outClassParts;
      end if;
      outMoved := true;
    else
      // Different protection, and we did reach the end. In that case the class
      // should be moved into the next part, if that part has the same
      // protection. We don't know that here, so we return the class part as it
      // is and let moveClassInClassParts2 sort it out.
      outClassParts := {inClassPart};
    end if;
  else
    outClassParts := {inClassPart};
  end if;
end moveClassInClassPart3;

protected function moveClassInSplitClassPart
  "Takes two lists of element items and an offset. Moves elements from one list
   to the other until offset number of classes has been moved or the end in
   either direction has been reached."
  input Integer inOffset;
  input list<Absyn.ElementItem> inElementsBefore;
  input list<Absyn.ElementItem> inElementsAfter;
  output list<Absyn.ElementItem> outElementsBefore = inElementsBefore;
  output list<Absyn.ElementItem> outElementsAfter = inElementsAfter;
  output Integer outRemainingOffset = inOffset;
  output Boolean outReachedEnd;
protected
  Absyn.ElementItem e;
algorithm
  if inOffset > 0 then
    // Positive offset, move elements from after to before.
    while outRemainingOffset > 0 loop
      if listEmpty(outElementsAfter) then // No more elements, we're done.
        break;
      else
        e :: outElementsAfter := outElementsAfter;
        outElementsBefore := e :: outElementsBefore;

        // Decrease the offset for each class we move.
        if AbsynUtil.isElementItemClass(e) then
          outRemainingOffset := outRemainingOffset - 1;
        end if;
      end if;
    end while;
    outReachedEnd := listEmpty(outElementsAfter);
  else
    // Negative offset, move elements from before to after.
    while outRemainingOffset < 0 loop
      if listEmpty(outElementsBefore) then // No more elements, we're done.
        break;
      else
        e :: outElementsBefore := outElementsBefore;
        outElementsAfter := e :: outElementsAfter;

        // Increase the offset for each class we move.
        if AbsynUtil.isElementItemClass(e) then
          outRemainingOffset := outRemainingOffset + 1;
        end if;
      end if;
    end while;
    outReachedEnd := listEmpty(outElementsBefore);
  end if;
end moveClassInSplitClassPart;

protected function deleteClassInClassPart
  input String inName;
  input Absyn.ClassPart inClassPart;
  output Absyn.ClassPart outClassPart = inClassPart;
  output Option<Absyn.ElementItem> outClass;
protected
  list<Absyn.ElementItem> elements;
algorithm
  (outClassPart, outClass) := match outClassPart
    case Absyn.PUBLIC()
      algorithm
        (elements, outClass) := List.deleteMemberOnTrue(inName,
          outClassPart.contents, AbsynUtil.isElementItemClassNamed);
        outClassPart.contents := elements;
      then
        (outClassPart, outClass);

    case Absyn.PROTECTED()
      algorithm
        (elements, outClass) := List.deleteMemberOnTrue(inName,
          outClassPart.contents, AbsynUtil.isElementItemClassNamed);
        outClassPart.contents := elements;
      then
        (outClassPart, outClass);

    else (outClassPart, NONE());
  end match;
end deleteClassInClassPart;

protected function moveClassToTopInClass
  input String inName;
  input Absyn.Class inClass;
  output Absyn.Class outClass;
protected
  Absyn.ClassDef body;
algorithm
  Absyn.CLASS(body = body) := inClass;

  body := match body
    case Absyn.PARTS()
      algorithm
        body.classParts := moveClassToTopInClassParts(inName, body.classParts);
      then
        body;

    case Absyn.CLASS_EXTENDS()
      algorithm
        body.parts := moveClassToTopInClassParts(inName, body.parts);
      then
        body;

  end match;

  outClass := AbsynUtil.setClassBody(inClass, body);
end moveClassToTopInClass;

protected function moveClassToTopInClassParts
  input String inName;
  input list<Absyn.ClassPart> inClassParts;
  output list<Absyn.ClassPart> outClassParts;
protected
  Absyn.ClassPart part, first;
  list<Absyn.ClassPart> acc = {}, rest = inClassParts;
  Option<Absyn.ElementItem> ocls;
  Absyn.ElementItem cls;
algorithm
  while true loop
    part :: rest := rest;
    (part, ocls) := deleteClassInClassPart(inName, part);

    if isSome(ocls) then
      // Remove the part if it's now empty and not the only part.
      if not AbsynUtil.isEmptyClassPart(part) or listEmpty(acc) or listEmpty(rest) then
        rest := part :: rest;
      end if;
      outClassParts := List.append_reverse(acc, rest);
      break;
    else
      acc := part :: acc;
    end if;
  end while;

  SOME(cls) := ocls;
  first :: rest := outClassParts;

  outClassParts := match (first, part)
    case (Absyn.PUBLIC(), Absyn.PUBLIC())
      algorithm
        first.contents := cls :: first.contents;
      then
        first :: rest;
    case (Absyn.PROTECTED(), Absyn.PROTECTED())
      algorithm
        first.contents := cls :: first.contents;
      then
        first :: rest;
    case (_, Absyn.PUBLIC()) then Absyn.PUBLIC({cls}) :: first :: rest;
    case (_, Absyn.PROTECTED()) then Absyn.PROTECTED({cls}) :: first :: rest;
  end match;
end moveClassToTopInClassParts;

protected function moveClassToBottomInClass
  input String inName;
  input Absyn.Class inClass;
  output Absyn.Class outClass;
protected
  Absyn.ClassDef body;
algorithm
  Absyn.CLASS(body = body) := inClass;

  body := match body
    case Absyn.PARTS()
      algorithm
        body.classParts := moveClassToBottomInClassParts(inName, body.classParts);
      then
        body;

    case Absyn.CLASS_EXTENDS()
      algorithm
        body.parts := moveClassToBottomInClassParts(inName, body.parts);
      then
        body;

  end match;

  outClass := AbsynUtil.setClassBody(inClass, body);
end moveClassToBottomInClass;

protected function moveClassToBottomInClassParts
  input String inName;
  input list<Absyn.ClassPart> inClassParts;
  output list<Absyn.ClassPart> outClassParts;
protected
  Absyn.ClassPart part, last;
  list<Absyn.ClassPart> acc = {}, rest = inClassParts;
  Option<Absyn.ElementItem> ocls;
  Absyn.ElementItem cls;
algorithm
  while true loop
    part :: rest := rest;
    (part, ocls) := deleteClassInClassPart(inName, part);

    if isSome(ocls) then
      break;
    else
      acc := part :: acc;
    end if;
  end while;

  SOME(cls) := ocls;

  // Remove the part if it's empty and not the only remaining part.
  if not AbsynUtil.isEmptyClassPart(part) or listEmpty(rest) then
    rest := part :: rest;
  end if;

  last :: rest := listReverse(rest);

  rest := match (last, part)
    case (Absyn.PUBLIC(), Absyn.PUBLIC())
      algorithm
        last.contents := listAppend(last.contents, {cls});
      then
        last :: rest;
    case (Absyn.PROTECTED(), Absyn.PROTECTED())
      algorithm
        last.contents := listAppend(last.contents, {cls});
      then
        last :: rest;
    case (_, Absyn.PUBLIC()) then Absyn.PUBLIC({cls}) :: last :: rest;
    case (_, Absyn.PROTECTED()) then Absyn.PROTECTED({cls}) :: last :: rest;
  end match;

  outClassParts := List.append_reverse(acc, listReverse(rest));
end moveClassToBottomInClassParts;

protected function copyClass
  input Absyn.Class inClass;
  input String inName;
  input Absyn.Within inWithin;
  input Absyn.Path inClassPath;
  input Absyn.Program inProg;
  output Absyn.Program outProg;
protected
  Absyn.Class cls;
  String orig_file, dst_path;
algorithm
  Absyn.CLASS(info = SOURCEINFO(fileName = orig_file)) := inClass;

  dst_path := match inWithin
    // Destination is top scope, put the copy in a new file.
    case Absyn.TOP() then "<interactive>";

    // Destination is within another class, put the copy in the same file as the
    // destination class.
    case Absyn.WITHIN()
      algorithm
        Absyn.CLASS(info = SOURCEINFO(fileName = dst_path)) :=
          ProgramUtil.getPathedClassInProgram(inWithin.path, inProg);
      then
        dst_path;

  end match;

  // Update the paths in the class to reflect the new location.
  cls := NFApi.updateMovedClassPaths(inClass, inClassPath, inWithin);

  // Replace the filename of each element with the new path.
  cls := moveClassInfo(cls, dst_path);

  // Change the name of the class and put it in as a copy in the program.
  cls := AbsynUtil.setClassName(cls, inName);
  outProg := ProgramUtil.updateProgram(Absyn.PROGRAM({cls}, inWithin), inProg);
end copyClass;

protected function moveSourceInfo
  input SourceInfo inInfo;
  input String dstPath;
  output SourceInfo outInfo = inInfo;
algorithm
  () := match outInfo

    case SOURCEINFO()
      algorithm
        outInfo.fileName := dstPath;
        outInfo.isReadOnly := false;
      then
        ();

  end match;
end moveSourceInfo;

protected function moveClassInfo
  input Absyn.Class inClass;
  input String dstPath;
  output Absyn.Class outClass = inClass;
protected
  SourceInfo info;
algorithm
  () := match outClass
    case Absyn.CLASS(info = info as SOURCEINFO())
      algorithm
        outClass.body := moveClassDefInfo(outClass.body, dstPath);
        outClass.info := moveSourceInfo(info, dstPath);
      then
        ();
  end match;
end moveClassInfo;

protected function moveClassDefInfo
  input Absyn.ClassDef inClassDef;
  input String dstPath;
  output Absyn.ClassDef outClassDef = inClassDef;
algorithm
  () := match outClassDef
    case Absyn.PARTS()
      algorithm
        outClassDef.classParts := list(moveClassPartInfo(cp, dstPath)
          for cp in outClassDef.classParts);
        outClassDef.ann := list(moveAnnotationInfo(a, dstPath)
          for a in outClassDef.ann);
      then
        ();

    case Absyn.DERIVED()
      algorithm
        outClassDef.arguments := list(moveElementArgInfo(e, dstPath)
          for e in outClassDef.arguments);
          outClassDef.comment := moveCommentInfo(outClassDef.comment, dstPath);
      then
        ();

    case Absyn.ENUMERATION()
      algorithm
        outClassDef.comment := moveCommentInfo(outClassDef.comment, dstPath);
      then
        ();

    case Absyn.OVERLOAD()
      algorithm
        outClassDef.comment := moveCommentInfo(outClassDef.comment, dstPath);
      then
        ();

    case Absyn.CLASS_EXTENDS()
      algorithm
        outClassDef.modifications := list(moveElementArgInfo(e, dstPath)
          for e in outClassDef.modifications);
        outClassDef.parts := list(moveClassPartInfo(cp, dstPath)
          for cp in outClassDef.parts);
        outClassDef.ann := list(moveAnnotationInfo(a, dstPath)
           for a in outClassDef.ann);
      then
        ();

    case Absyn.PDER()
      algorithm
        outClassDef.comment := moveCommentInfo(outClassDef.comment, dstPath);
      then
        ();

    else ();
  end match;
end moveClassDefInfo;

protected function moveClassPartInfo
  input Absyn.ClassPart inPart;
  input String dstPath;
  output Absyn.ClassPart outPart;
algorithm
  outPart := match inPart
    local
      list<Absyn.ElementItem> el;
      list<Absyn.EquationItem> eq;
      list<Absyn.AlgorithmItem> alg;
      Absyn.ExternalDecl ext;
      Option<Absyn.Annotation> ann;

    case Absyn.PUBLIC(el)
      then Absyn.PUBLIC(list(moveElementItemInfo(e, dstPath) for e in el));

    case Absyn.PROTECTED(el)
      then Absyn.PROTECTED(list(moveElementItemInfo(e, dstPath) for e in el));

    case Absyn.EQUATIONS(eq)
      then Absyn.EQUATIONS(list(moveEquationItemInfo(e, dstPath) for e in eq));

    case Absyn.INITIALEQUATIONS(eq)
      then Absyn.INITIALEQUATIONS(list(moveEquationItemInfo(e, dstPath) for e in eq));

    case Absyn.ALGORITHMS(alg)
      then Absyn.ALGORITHMS(list(moveAlgorithmItemInfo(e, dstPath) for e in alg));

    case Absyn.INITIALALGORITHMS(alg)
      then Absyn.INITIALALGORITHMS(list(moveAlgorithmItemInfo(e, dstPath) for e in alg));

    case Absyn.EXTERNAL(ext, ann)
      algorithm
        ext := moveExternalDeclInfo(ext, dstPath);
        ann := moveAnnotationOptInfo(ann, dstPath);
      then
        Absyn.EXTERNAL(ext, ann);

    else inPart;
  end match;
end moveClassPartInfo;

protected function moveAnnotationOptInfo
  input Option<Absyn.Annotation> inAnnotation;
  input String dstPath;
  output Option<Absyn.Annotation> outAnnotation;
algorithm
  outAnnotation := match inAnnotation
    local
      Absyn.Annotation a;

    case SOME(a) then SOME(moveAnnotationInfo(a, dstPath));
    else inAnnotation;
  end match;
end moveAnnotationOptInfo;

protected function moveAnnotationInfo
  input Absyn.Annotation inAnnotation;
  input String dstPath;
  output Absyn.Annotation outAnnotation = inAnnotation;
algorithm
  outAnnotation.elementArgs := list(moveElementArgInfo(e, dstPath) for e in outAnnotation.elementArgs);
end moveAnnotationInfo;

protected function moveElementItemInfo
  input Absyn.ElementItem inElement;
  input String dstPath;
  output Absyn.ElementItem outElement;
algorithm
  outElement := match inElement
    case Absyn.ELEMENTITEM()
      then Absyn.ELEMENTITEM(moveElementInfo(inElement.element, dstPath));
    else inElement;
  end match;
end moveElementItemInfo;

protected function moveElementInfo
  input Absyn.Element inElement;
  input String dstPath;
  output Absyn.Element outElement = inElement;
algorithm
  () := match outElement
    case Absyn.ELEMENT()
      algorithm
        outElement.specification := moveElementSpecInfo(outElement.specification, dstPath);
        outElement.constrainClass := moveConstrainClassInfo(outElement.constrainClass, dstPath);
        outElement.info := moveSourceInfo(outElement.info, dstPath);
      then
        ();

    case Absyn.TEXT()
      algorithm
        outElement.info := moveSourceInfo(outElement.info, dstPath);
      then
        ();

    else ();
  end match;
end moveElementInfo;

protected function moveElementArgInfo
  input Absyn.ElementArg inArg;
  input String dstPath;
  output Absyn.ElementArg outArg = inArg;
algorithm
  () := match outArg
    case Absyn.MODIFICATION()
      algorithm
        outArg.modification := moveModificationInfo(outArg.modification, dstPath);
        outArg.info := moveSourceInfo(outArg.info, dstPath);
      then
        ();

    case Absyn.REDECLARATION()
      algorithm
        outArg.elementSpec := moveElementSpecInfo(outArg.elementSpec, dstPath);
        outArg.constrainClass := moveConstrainClassInfo(outArg.constrainClass, dstPath);
        outArg.info := moveSourceInfo(outArg.info, dstPath);
      then
        ();

    else ();
  end match;
end moveElementArgInfo;

protected function moveModificationInfo
  input Option<Absyn.Modification> inMod;
  input String dstPath;
  output Option<Absyn.Modification> outMod;
algorithm
  outMod := match inMod
    local
      list<Absyn.ElementArg> el;
      Absyn.EqMod eq;

    case SOME(Absyn.CLASSMOD(el, eq))
      algorithm
        el := list(moveElementArgInfo(e, dstPath) for e in el);
        eq := moveEqModInfo(eq, dstPath);
      then
        SOME(Absyn.CLASSMOD(el, eq));

    else inMod;
  end match;
end moveModificationInfo;

protected function moveEqModInfo
  input Absyn.EqMod inEqMod;
  input String dstPath;
  output Absyn.EqMod outEqMod;
algorithm
  outEqMod := match inEqMod
    case Absyn.EQMOD()
      then Absyn.EQMOD(inEqMod.exp, moveSourceInfo(inEqMod.info, dstPath));
    else inEqMod;
  end match;
end moveEqModInfo;

protected function moveConstrainClassInfo
  input Option<Absyn.ConstrainClass> inCC;
  input String dstPath;
  output Option<Absyn.ConstrainClass> outCC;
algorithm
  outCC := match inCC
    local
      Absyn.ElementSpec spec;
      Option<Absyn.Comment> cmt;

    case SOME(Absyn.CONSTRAINCLASS(spec, cmt))
      algorithm
        spec := moveElementSpecInfo(spec, dstPath);
        cmt := moveCommentInfo(cmt, dstPath);
      then
        SOME(Absyn.CONSTRAINCLASS(spec, cmt));

    else inCC;
  end match;
end moveConstrainClassInfo;

protected function moveCommentInfo
  input Option<Absyn.Comment> inComment;
  input String dstPath;
  output Option<Absyn.Comment> outComment;
algorithm
  outComment := match inComment
    local
      Absyn.Annotation a;
      Option<String> c;

    case SOME(Absyn.COMMENT(SOME(a), c))
      algorithm
        a := moveAnnotationInfo(a, dstPath);
      then
        SOME(Absyn.COMMENT(SOME(a), c));

    else inComment;
  end match;
end moveCommentInfo;

protected function moveEquationItemInfo
  input Absyn.EquationItem inEquation;
  input String dstPath;
  output Absyn.EquationItem outEquation;
algorithm
  outEquation := match inEquation
    local
      Absyn.Equation eq;
      Option<Absyn.Comment> cmt;
      SourceInfo info;

    case Absyn.EQUATIONITEM(eq, cmt, info)
      algorithm
        cmt := moveCommentInfo(cmt, dstPath);
        info := moveSourceInfo(info, dstPath);
      then
        Absyn.EQUATIONITEM(eq, cmt, info);

    else inEquation;
  end match;
end moveEquationItemInfo;

protected function moveAlgorithmItemInfo
  input Absyn.AlgorithmItem inAlgorithm;
  input String dstPath;
  output Absyn.AlgorithmItem outAlgorithm;
algorithm
  outAlgorithm := match inAlgorithm
    local
      Absyn.Algorithm alg;
      Option<Absyn.Comment> cmt;
      SourceInfo info;

    case Absyn.ALGORITHMITEM(alg, cmt, info)
      algorithm
        cmt := moveCommentInfo(cmt, dstPath);
        info := moveSourceInfo(info, dstPath);
      then
        Absyn.ALGORITHMITEM(alg, cmt, info);

    else inAlgorithm;
  end match;
end moveAlgorithmItemInfo;

protected function moveElementSpecInfo
  input Absyn.ElementSpec inSpec;
  input String dstPath;
  output Absyn.ElementSpec outSpec = inSpec;
algorithm
  () := match outSpec
    case Absyn.CLASSDEF()
      algorithm
        outSpec.class_ := moveClassInfo(outSpec.class_, dstPath);
      then
        ();

    case Absyn.EXTENDS()
      algorithm
        outSpec.elementArg := list(moveElementArgInfo(e, dstPath)
          for e in outSpec.elementArg);
        outSpec.annotationOpt := moveAnnotationOptInfo(outSpec.annotationOpt, dstPath);
      then
        ();

    case Absyn.IMPORT()
      algorithm
        outSpec.comment := moveCommentInfo(outSpec.comment, dstPath);
        outSpec.info := moveSourceInfo(outSpec.info, dstPath);
      then
        ();

    case Absyn.COMPONENTS()
      algorithm
        outSpec.components := list(moveComponentItemInfo(c, dstPath)
          for c in outSpec.components);
      then
        ();

    else ();
  end match;
end moveElementSpecInfo;

protected function moveComponentItemInfo
  input Absyn.ComponentItem inComponent;
  input String dstPath;
  output Absyn.ComponentItem outComponent;
protected
  Absyn.Component comp;
  Option<Absyn.ComponentCondition> cond;
  Option<Absyn.Comment> cmt;
algorithm
  Absyn.COMPONENTITEM(comp, cond, cmt) := inComponent;
  comp := moveComponentInfo(comp, dstPath);
  cmt := moveCommentInfo(cmt, dstPath);
  outComponent := Absyn.COMPONENTITEM(comp, cond, cmt);
end moveComponentItemInfo;

protected function moveComponentInfo
  input Absyn.Component inComponent;
  input String dstPath;
  output Absyn.Component outComponent = inComponent;
algorithm
  outComponent.modification := moveModificationInfo(outComponent.modification, dstPath);
end moveComponentInfo;

protected function moveExternalDeclInfo
  input Absyn.ExternalDecl inExtDecl;
  input String dstPath;
  output Absyn.ExternalDecl outExtDecl = inExtDecl;
algorithm
  outExtDecl.annotation_ := moveAnnotationOptInfo(outExtDecl.annotation_, dstPath);
end moveExternalDeclInfo;

protected function buildModel "translates and builds the model by running compiler script on the generated makefile"
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input list<Values.Value> inValues;
  input Absyn.Msg inMsg;
  output Boolean success=false;
  output FCore.Cache outCache;
  output String compileDir;
  output String outString1 "className";
  output String outString2 "method";
  output String outputFormat_str;
  output String outInitFileName "initFileName";
  output String outSimFlags;
  output list<tuple<String,Values.Value>> resultValues;
  output list<Values.Value> outArgs;
  output list<String> outLibsAndLibDirs;
algorithm
  (outCache,compileDir,outString1,outString2,outputFormat_str,outInitFileName,outSimFlags,resultValues,outArgs,outLibsAndLibDirs):=
  matchcontinue (inCache, inEnv, inValues)
    local
      list<String> libsAndLibDirs;
      String file_dir,init_filename,method_str,filenameprefix,simflags;
      Absyn.Path classname;
      Real timeCompile;
      FCore.Graph env;
      SimCode.SimulationSettings simSettings;
      Values.Value method,outputFormat;
      list<Values.Value> vals, values;
      FCore.Cache cache;
      Option<Absyn.Modification> simflags_mod;

    // compile the model
    case (cache, env, vals)
      algorithm
        // buildModel expects these arguments:
        // className, startTime, stopTime, numberOfIntervals, tolerance, method, fileNamePrefix,
        // options, outputFormat, variableFilter, cflags, simflags
        values := vals;
        (Values.CODE(Absyn.C_TYPENAME(classname)),vals) := getListFirstShowError(vals, "while retrieving the className (1 arg) from the buildModel arguments");
        (_,vals) := getListFirstShowError(vals, "while retrieving the startTime (2 arg) from the buildModel arguments");
        (_,vals) := getListFirstShowError(vals, "while retrieving the stopTime (3 arg) from the buildModel arguments");
        (_,vals) := getListFirstShowError(vals, "while retrieving the numberOfIntervals (4 arg) from the buildModel arguments");
        (_,vals) := getListFirstShowError(vals, "while retrieving the tolerance (5 arg) from the buildModel arguments");
        (_,vals) := getListFirstShowError(vals, "while retrieving the method (6 arg) from the buildModel arguments");
        (Values.STRING(filenameprefix),vals) := getListFirstShowError(vals, "while retreaving the fileNamePrefix (7 arg) from the buildModel arguments");


        (_,vals) := getListFirstShowError(vals, "while retrieving the options (8 arg) from the buildModel arguments");
        (_,vals) := getListFirstShowError(vals, "while retrieving the outputFormat (9 arg) from the buildModel arguments");
        (_,vals) := getListFirstShowError(vals, "while retrieving the variableFilter (10 arg) from the buildModel arguments");
        (_,vals) := getListFirstShowError(vals, "while retrieving the cflags (11 arg) from the buildModel arguments");
        (Values.STRING(simflags),vals) := getListFirstShowError(vals, "while retrieving the simflags (12 arg) from the buildModel arguments");

        Error.clearMessages() "Clear messages";

        // If simflags is empty and --ignoreSimulationFlagsAnnotation isn't used,
        // use the __OpenModelica_simulationFlags annotation in the class to be simulated.
        if stringEmpty(simflags) and not Flags.getConfigBool(Flags.IGNORE_SIMULATION_FLAGS_ANNOTATION) then
          loadProgram(classname);
          simflags_mod := ProgramUtil.getNamedAnnotationExp(classname, SymbolTable.getAbsyn(),
            Absyn.IDENT("__OpenModelica_simulationFlags"), SOME(NONE()), Util.id);
          simflags := formatSimulationFlagsString(simflags_mod);

          if not stringEmpty(simflags) then
            values := List.replaceAt(Values.STRING(simflags), 12, values);
          end if;
        end if;

        compileDir := System.pwd() + Autoconf.pathDelimiter;
        (cache,simSettings) := calculateSimulationSettings(cache, values);
        SimCode.SIMULATION_SETTINGS(method = method_str, outputFormat = outputFormat_str) := simSettings;

        (success,cache,libsAndLibDirs,file_dir,resultValues) := translateModel(cache,env, classname, filenameprefix, true, true, SOME(simSettings));
        //cname_str = AbsynUtil.pathString(classname);
        //SimCodeUtil.generateInitData(indexed_dlow_1, classname, filenameprefix, init_filename,
        //  starttime_r, stoptime_r, interval_r, tolerance_r, method_str,options_str,outputFormat_str);

        System.realtimeTick(ClockIndexes.RT_CLOCK_BUILD_MODEL);
        init_filename := filenameprefix + "_init.xml"; //a hack ? should be at one place somewhere
        //win1 = getWithinStatement(classname);

        if Flags.isSet(Flags.DYN_LOAD) then
          Debug.traceln("buildModel: about to compile model " + filenameprefix + ", " + file_dir);
        end if;
        if success then
          try
            // The wasm-jit target produced the model WebAssembly module during
            // translateModel and runs it in-process at simulate time, so there
            // is no C executable to compile/link here. Instead, force the JIT
            // compile of the model's wasm modules now so its cost is attributed
            // to timeCompile (this clock) rather than leaking into
            // timeSimulation at runSimulation.
            if Config.simCodeTarget() == "wasm-jit" then
              CodegenWasmJit.finishCompile(filenameprefix);
            elseif Config.simCodeTarget() == "wasm" then
              // The standalone module was already produced in emitStandalone;
              // there is nothing to compile/link here.
            else
              CevalScript.compileModel(filenameprefix, libsAndLibDirs);
            end if;
          else
            success := false;
          end try;
          timeCompile := System.realtimeTock(ClockIndexes.RT_CLOCK_BUILD_MODEL);
        else
          timeCompile := 0.0;
        end if;
        if Flags.isSet(Flags.DYN_LOAD) then
          Debug.trace("buildModel: Compiling done.\n");
        end if;
        resultValues := ("timeCompile",Values.REAL(timeCompile)) :: resultValues;
      then
        (cache,compileDir,filenameprefix,method_str,outputFormat_str,init_filename,simflags,resultValues,values,libsAndLibDirs);

    // failure
    else
      algorithm
        Error.assertion(listLength(inValues) == 12, "buildModel failure, length = " + intString(listLength(inValues)), Absyn.dummyInfo);
      then fail();
  end matchcontinue;
end buildModel;

function formatSimulationFlagsString
  "Formats a modification in the format expected by the simflags argument to buildModel."
  input Option<Absyn.Modification> mod;
  output String str;
algorithm
  str := match mod
    local
      list<Absyn.ElementArg> args;

    case SOME(Absyn.CLASSMOD(elementArgLst = args))
      then List.toStringCustom(args, formatSimulationFlagString, "", "-", " -", "", false);

    else "";
  end match;
end formatSimulationFlagsString;

function formatSimulationFlagString
  input Absyn.ElementArg arg;
  output String str;
algorithm
  str := match arg
    local
      Absyn.Exp exp;

    case Absyn.ElementArg.MODIFICATION(modification =
        SOME(Absyn.Modification.CLASSMOD(eqMod = Absyn.EqMod.EQMOD(exp = exp))))
      then
        match exp
          case Absyn.STRING("()") then AbsynUtil.pathString(arg.path);
          else AbsynUtil.pathString(arg.path) + "=" + Dump.printExpStr(exp);
        end match;

    case Absyn.ElementArg.MODIFICATION()
      then AbsynUtil.pathString(arg.path);

  end match;
end formatSimulationFlagString;

protected function runAcausalDAE
  "Orchestrates the acausal-DAE flow for a flowsheet whose top-level components
   are acausal DAE blocks:
     1. getModelInstance(flowsheet)                     -> instance JSON
     2. combine_components.py prepare                   -> Top_<c> wrappers,
                                                           _connect_<model>.txt,
                                                           component manifest
     3. translateResidualsDAE(Top_<c>) per component    -> per-component DAE C
     4. combine_components.py combine                   -> combined C + makefile
     5. (mode>=1) make                                  -> simulation executable
     6. (mode==2) run executable + collect SimulationResult
   mode: 0 = translate only, 1 = build (no run), 2 = simulate (build + run).
   Returns Boolean (mode 0), String[2] {exe,init} (mode 1) or a SimulationResult
   record (mode 2)."
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input list<Values.Value> vals;
  input Absyn.Msg msg;
  input Integer mode;
  output FCore.Cache outCache = inCache;
  output Values.Value outValue;
protected
  Absyn.Path className;
  String cname, prefix, workdir, scriptPath, instFile, outPrefix, cmd, names,
         exe, logFile, resultFile, instJson, omhome, wrappersFile, prepLog, combLog, outFmt,
         flatFile, flatStr;
  list<String> prefixes;
  Integer rc;
  Boolean ok, buildOk;
  Real timeTotal, timeSim = 0.0;
algorithm
  System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);
  Values.CODE(Absyn.C_TYPENAME(className)) := listHead(vals);
  cname := AbsynUtil.pathString(className);
  omhome := System.stringReplace(Settings.getInstallationDirectoryPath(), "\"", "");
  scriptPath := omhome + "/share/omc/scripts/combine_components.py";

  // working directory: cwd if writable, otherwise a temp directory (issue: the
  // directory where omc was started may be read-only).
  workdir := acausalWorkingDir(cname);

  // 1. dump the model instance (resolves through extends, gives components,
  //    modifiers incl. redeclares, and the top-level connections).
  Values.STRING(instJson) := NFApi.getModelInstance(className, Absyn.IDENT("__NoContext"), "", false);
  instFile := workdir + "/" + cname + "_instance.json";
  System.writeFile(instFile, instJson);

  // 1b. dump the RESOLVED flat model of the original top-level model. The new
  //     frontend has already run resolveConnections, so this flat model carries
  //     OMC's authoritative connection resolution: potential equalities, flow/KCL
  //     sums with the correct inside/outside signs, stream equations, and broken
  //     overconstrained loops. The combine reads connect() semantics from here
  //     rather than reconstructing them from the raw edges. This flattening is
  //     for metadata only -- the components are still compiled separately.
  //     getModelInstance (step 1) populates NFInst's global mutable caches and
  //     leaves them in an instance-API state; a subsequent full instantiation
  //     fails unless we wipe them first (runFrontEndWorkNF only clears on its own
  //     failure). So clear the NF caches, then flatten with dumpFlat=true to get
  //     the flat-Modelica string directly.
  flatFile := workdir + "/" + cname + "_flat.mo";
  try
    NFInst.clearCaches();
    (outCache, _, _, flatStr) := runFrontEnd(outCache, inEnv, className, false, true);
    if not stringEmpty(flatStr) then
      System.writeFile(flatFile, flatStr);
    end if;
  else
    // Non-fatal: the resolved flat model is auxiliary connection metadata; the
    // combine falls back to the instance-JSON connections if it is absent.
    flatStr := "";
  end try;

  // 2. prepare: synthesize per-component wrapper models + connection list.
  prepLog := workdir + "/_acausal_prepare.log";
  cmd := "python3 \"" + scriptPath + "\" prepare --instance \"" + instFile +
         "\" --dir \"" + workdir + "\" --model " + cname;
  rc := System.systemCall(cmd, prepLog);
  if rc <> 0 then
    outValue := acausalFail(mode, "simulateAcausalDAE: prepare step failed:\n" + System.readFile(prepLog));
    return;
  end if;

  // 3. load wrappers and generate per-component DAE residual code, reusing
  //    already-generated code for components whose wrapper signature (type +
  //    modifications + copied decls) and omc version are unchanged (point 6).
  wrappersFile := workdir + "/_acausal_wrappers.mo";
  SymbolTable.setAbsyn(CevalScript.loadFile(wrappersFile, "UTF-8", SymbolTable.getAbsyn(), true, false, false, true));
  prefixes := {};
  rc := System.cd(workdir);
  for entry in acausalReadManifest(workdir + "/_acausal_components.txt") loop
    (prefix, ok) := acausalGenComponent(entry);
    if not ok then
      outValue := acausalFail(mode, "simulateAcausalDAE: translateResidualsDAE failed for component " + prefix);
      return;
    end if;
    prefixes := prefix :: prefixes;
  end for;
  prefixes := listReverse(prefixes);

  // 4. stitch the components together with the connection equations.
  names := stringDelimitList(prefixes, ",");
  outPrefix := "combined";
  combLog := workdir + "/_acausal_combine.log";
  cmd := "python3 \"" + scriptPath + "\" combine --dir \"" + workdir + "\" --comps " +
         names + " --conn _connect_" + cname + ".txt --out " + outPrefix;
  rc := System.systemCall(cmd, combLog);
  if rc <> 0 then
    outValue := acausalFail(mode, "simulateAcausalDAE: combine step failed:\n" + System.readFile(combLog));
    return;
  end if;

  if mode == 0 then
    outValue := ValuesMake.makeBoolean(true);
    return;
  end if;

  // 5. build the combined model.
  logFile := workdir + "/" + outPrefix + ".log";
  cmd := Autoconf.make + " -f " + outPrefix + ".makefile OPENMODELICAHOME=\"" + omhome + "\"";
  buildOk := System.systemCall(cmd, logFile) == 0;
  exe := workdir + "/" + outPrefix;

  if mode == 1 then
    outValue := ValuesMake.makeArray({ValuesMake.makeString(if buildOk then exe else ""), ValuesMake.makeString("")});
    return;
  end if;

  // 6. run the combined executable and return a SimulationResult like simulate().
  //    The driver writes both combined_res.mat and combined_res.csv; point the
  //    result at the one matching outputFormat (vals[9]), defaulting to mat.
  outFmt := match listGet(vals, 9) case Values.STRING("csv") then "csv"; else "mat"; end match;
  resultFile := workdir + "/" + outPrefix + "_res." + outFmt;
  if buildOk then
    rc := System.systemCallRestrictedEnv("\"" + exe + "\"", logFile);
  else
    rc := 1;
  end if;
  timeTotal := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);
  (outCache, outValue) := createSimulationResultFromcallModelExecutable(
    buildOk, rc, timeTotal, timeSim, {}, inCache, className, vals, resultFile, logFile);
end runAcausalDAE;

protected function acausalFail
  "Builds the mode-appropriate failure value for runAcausalDAE and records the
   message so it shows up in getErrorString()."
  input Integer mode;
  input String message;
  output Values.Value v;
algorithm
  Error.addInternalError(message, sourceInfo());
  v := match mode
    case 0 then ValuesMake.makeBoolean(false);
    case 1 then ValuesMake.makeArray({ValuesMake.makeString(""), ValuesMake.makeString("")});
    else createSimulationResultFailure(message, "");
  end match;
end acausalFail;

protected function acausalWorkingDir
  "Returns the current directory if it is writable, otherwise a temp directory."
  input String cname;
  output String dir;
protected
  String cwd, probe, tmp;
algorithm
  cwd := System.pwd();
  probe := cwd + "/." + cname + "_acausal_probe";
  try
    System.writeFile(probe, "");
    true := System.regularFileExists(probe);
    System.removeFile(probe);
    dir := cwd;
  else
    tmp := Settings.getTempDirectoryPath() + "/acausalDAE_" + cname;
    if not System.directoryExists(tmp) then
      System.createDirectory(tmp);
    end if;
    dir := tmp;
  end try;
end acausalWorkingDir;

protected function acausalReadManifest
  "Reads the component manifest ('<name>\\t<signature>' per line) into a list of
   (name, signature) tuples."
  input String file;
  output list<tuple<String, String>> comps = {};
protected
  list<String> toks;
algorithm
  for line in System.strtok(System.readFile(file), "\n") loop
    toks := System.strtok(System.trimWhitespace(line), "\t");
    comps := match toks
      case {} then comps;
      case {_} then (listGet(toks, 1), "") :: comps;
      else (listGet(toks, 1), listGet(toks, 2)) :: comps;
    end match;
  end for;
  comps := listReverse(comps);
end acausalReadManifest;

protected function acausalGenComponent
  "Generates the DAE residual code for one component, reusing the previously
   generated code if a cache sidecar with a matching signature + omc version
   exists (point 6: avoid re-running translateResidualsDAE for unchanged
   components). Returns (componentName, success)."
  input tuple<String, String> entry;
  output String prefix;
  output Boolean success;
protected
  String sig, cacheFile, daeFile, cacheContent;
  Boolean ok;
algorithm
  (prefix, sig) := entry;
  cacheFile := prefix + "_acausal_cache.json";
  daeFile := prefix + "_16dae.c";
  cacheContent := "{\"component\": \"" + prefix + "\", \"signature\": \"" + sig +
                  "\", \"omcVersion\": \"" + Settings.getVersionNr() + "\"}";

  // reuse if the per-component code and a matching cache sidecar are present
  if sig <> "" and System.regularFileExists(cacheFile) and System.regularFileExists(daeFile)
     and System.trimWhitespace(System.readFile(cacheFile)) == cacheContent then
    success := true;
    return;
  end if;

  // translateResidualsDAE swallows backend errors and returns true regardless,
  // so verify it actually produced the DAE residual file before trusting it.
  ok := NFApi.translateResidualsDAE(Absyn.IDENT("Top_" + prefix), prefix);
  success := ok and System.regularFileExists(daeFile);
  if success and sig <> "" then
    System.writeFile(cacheFile, cacheContent);
  end if;
end acausalGenComponent;

protected function createSimulationResultFromcallModelExecutable
"This function calls the compiled simulation executable."
  input Boolean buildSuccess;
  input Integer callRet;
  input Real timeTotal;
  input Real timeSimulation;
  input list<tuple<String,Values.Value>> resultValues;
  input FCore.Cache inCache;
  input Absyn.Path className;
  input list<Values.Value> inVals;
  input String result_file;
  input String logFile;
  output FCore.Cache outCache;
  output Values.Value outValue;
algorithm
  (outCache,outValue) := matchcontinue (buildSuccess,callRet)
    local
      String res,str;
      Values.Value simValue;

    case (false,_)
      algorithm
        simValue := createSimulationResult(
           result_file,
           simOptionsAsString(inVals),
           "Failed to build model: " + AbsynUtil.pathString(className),
           ("timeTotal", Values.REAL(timeTotal)) ::
           ("timeSimulation", Values.REAL(timeSimulation)) ::
          resultValues);
      then (inCache,simValue);

    case (_,0)
      algorithm
        simValue := createSimulationResult(
           result_file,
           simOptionsAsString(inVals),
           System.readFile(logFile),
           ("timeTotal", Values.REAL(timeTotal)) ::
           ("timeSimulation", Values.REAL(timeSimulation)) ::
          resultValues);
        NFScriptVariables.set("currentSimulationResult",
          NFScriptVariables.fromValue(Values.STRING(result_file), DAE.T_STRING_DEFAULT));
      then
        (inCache,simValue);
    else
      algorithm
        res := if System.regularFileExists(logFile) then System.readFile(logFile) else (logFile + " does not exist");
        str := AbsynUtil.pathString(className);
        res := stringAppendList({"Simulation execution failed for model: ", str, "\n", res});
        simValue := createSimulationResult("", simOptionsAsString(inVals), res,
          ("timeTotal", Values.REAL(timeTotal)) ::
          ("timeSimulation", Values.REAL(timeSimulation)) ::
          resultValues);
      then
        (inCache,simValue);
  end matchcontinue;
end createSimulationResultFromcallModelExecutable;

public function checkModel
  "Checks a model and returns the number of variables and equations."
  input output FCore.Cache cache;
  input FCore.Graph env;
  input Absyn.Path className;
        output Values.Value outValue;
algorithm
  FlagsUtil.setConfigBool(Flags.CHECK_MODEL, true);

  if Flags.isSet(Flags.SCODE_INST) then
    outValue := checkModelNF(className);
  else
    (cache, outValue) := checkModelOF(cache, env, className);
  end if;

  FlagsUtil.setConfigBool(Flags.CHECK_MODEL, false);
end checkModel;

public function checkModelNF " checks a model and returns number of variables and equations"
  input Absyn.Path className;
  output Values.Value outValue;
protected
  DAE.DAElist dae;
  Integer eqnSize, varSize, simpleEqnSize, warnings, errors;
  String retStr, classNameStr, eqnsStr, simpleEqnsStr, varsStr, errStr, resStr;
  Flags.Flag flags;
  NFFlatModel flatModel;
  NFExpression eqnSizeExp, varSizeExp, simpleEqnsExp;
  list<String> msg_lines = {};
  Boolean isIntegerSize, isPartial;

  function format_errors
    input Integer warnings;
    input Integer errors;
    output String str;
  algorithm
    if warnings == 0 and errors == 0 then
      str := "";
    else
      str := " with ";
      if warnings > 0 then
        str := str + String(warnings) + " warning(s)";
      end if;

      if errors > 0 then
        if warnings > 0 then
          str := str + " and ";
        end if;

        str := str + String(errors) + " error(s)";
      end if;
    end if;
  end format_errors;
algorithm
  warnings := ErrorExt.getNumWarningMessages();
  errors := ErrorExt.getNumErrorMessages();
  classNameStr := AbsynUtil.pathString(className);
  ExecStat.execStatReset();
  flags := loadCommandLineOptionsFromModel(className);

  try
    flatModel := runFrontEndNF(className);
    (varSizeExp, eqnSizeExp, simpleEqnsExp) := NFCheckModel.checkModel(flatModel);
    varsStr := NFExpression.toString(varSizeExp);
    eqnsStr := NFExpression.toString(eqnSizeExp);
    simpleEqnsStr := NFExpression.toString(simpleEqnsExp);

    warnings := ErrorExt.getNumWarningMessages() - warnings;
    errors := ErrorExt.getNumErrorMessages() - errors;

    msg_lines := {stringAppendList({"Check of ", classNameStr, " completed successfully",
                                    format_errors(warnings, errors), "."})};

    // Report if the class is globally balanced or not, for classes that can be.
    if not (NFRestriction.isFunction(flatModel.restriction) or
            NFRestriction.isConnector(flatModel.restriction) or
            NFRestriction.isRecord(flatModel.restriction)) then
      resStr := NFRestriction.toString(flatModel.restriction);
      simpleEqnsStr := stringAppendList({simpleEqnsStr, " of these are trivial equation(s)."});

      if varsStr == eqnsStr and not System.getHasPartialInstances() then
        msg_lines := stringAppendList({"The ", resStr, " is globally balanced with ", varsStr,
                                        " equation(s) and variable(s)."}) :: msg_lines;
        msg_lines := simpleEqnsStr :: msg_lines;
      else
        msg_lines := stringAppendList({"The ", resStr, " has ", eqnsStr, " equation(s) and ", varsStr, " variables(s)."}) :: msg_lines;
        msg_lines := simpleEqnsStr :: msg_lines;

        if not flatModel.isPartial then
          if System.getHasPartialInstances() then
            msg_lines := stringAppendList({"The ", resStr, " contains replaceable partial components that must be redeclared to determine global balancedness."}) :: msg_lines;
          elseif not (NFExpression.isInteger(varSizeExp) and NFExpression.isInteger(eqnSizeExp)) then
            msg_lines := stringAppendList({"The global balance of the ", resStr, " depends on parameters with no default values."}) :: msg_lines;
          else
            varSize := stringInt(varsStr);
            eqnSize := stringInt(eqnsStr);
            msg_lines := stringAppendList({"Error: The ", resStr, " has ", String(abs(eqnSize - varSize)),
                                           " equation(s) too ", if eqnSize > varSize then "many." else "few."}) :: msg_lines;
          end if;
        end if;
      end if;
    end if;

    retStr := stringDelimitList(MetaModelica.Dangerous.listReverseInPlace(msg_lines), "\n");
  else
    if Interactive.existClass(className, SymbolTable.getAbsyn()) then
      warnings := ErrorExt.getNumWarningMessages() - warnings;
      errors := ErrorExt.getNumErrorMessages() - errors;

      retStr := stringAppendList({
        "Check of ", classNameStr, " failed", format_errors(warnings, errors), "."});
    else
      // Return nothing if the class doesn't exist, the frontend will emit an error in that case.
      retStr := "";
    end if;
  end try;

  FlagsUtil.saveFlags(flags);
  outValue := Values.STRING(retStr);
end checkModelNF;

public function checkModelOF
  input output FCore.Cache cache;
  input FCore.Graph env;
  input Absyn.Path className;
        output Values.Value outValue;
protected
  DAE.DAElist dae;
  Integer eqnSize, varSize, simpleEqnSize;
  String retStr, classNameStr;
  Flags.Flag flags;
algorithm
  classNameStr := AbsynUtil.pathString(className);
  ExecStat.execStatReset();
  flags := loadCommandLineOptionsFromModel(className);

  try
    (cache, _, SOME(dae), _) := runFrontEnd(cache, env, className, false);
    (varSize, eqnSize, simpleEqnSize) := CheckModel.checkModel(dae);

    retStr := stringAppendList({
      "Check of ", classNameStr, " completed successfully.\n",
      "Class ", classNameStr, " has ", String(eqnSize), " equation(s) and ", String(varSize), " variable(s).\n",
      String(simpleEqnSize), " of these are trivial equation(s)."
    });
  else
    if Interactive.existClass(className, SymbolTable.getAbsyn()) then
      retStr := stringAppendList({"Check of ", classNameStr, " failed."});
    else
      // Return nothing if the class doesn't exist, the frontend will emit an error in that case.
      retStr := "";
    end if;
  end try;

  FlagsUtil.saveFlags(flags);
  outValue := Values.STRING(retStr);
end checkModelOF;

protected function getWithinStatement "To get a correct Within-path with unknown input-path."
  input Absyn.Path ip;
  output Absyn.Within op;
algorithm op :=  matchcontinue ip
  local Absyn.Path path;
    case path algorithm path := AbsynUtil.stripLast(path); then Absyn.WITHIN(path);
    else Absyn.TOP();
  end matchcontinue;
end getWithinStatement;

protected function dumpXMLDAE " author: fildo
 This function outputs the DAE system corresponding to a specific model."
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input list<Values.Value> vals;
  input Absyn.Msg inMsg;
  output FCore.Cache outCache;
  output String xml_filename;
algorithm
  (outCache,xml_filename) :=
  matchcontinue (inCache, inEnv, vals)
    local
      String cname_str,filenameprefix,compileDir,rewriteRulesFile,description;
      FCore.Graph env;
      Absyn.Path classname;
      BackendDAE.BackendDAE dlow,dlow_1,indexed_dlow;
      FCore.Cache cache;
      Boolean addOriginalAdjacencyMatrix,addSolvingInfo,addMathMLCode,dumpResiduals;
      DAE.DAElist dae;

    case (cache, env, {Values.CODE(Absyn.C_TYPENAME(classname)),Values.STRING(string="flat"),
                     Values.BOOL(addOriginalAdjacencyMatrix),Values.BOOL(addSolvingInfo),
                     Values.BOOL(addMathMLCode),Values.BOOL(dumpResiduals),
                     Values.STRING(filenameprefix),Values.STRING(rewriteRulesFile)})
      algorithm
        Error.clearMessages() "Clear messages";

        // set the rewrite rules flag
        FlagsUtil.setConfigString(Flags.REWRITE_RULES_FILE, rewriteRulesFile);
        // load the rewrite rules
        RewriteRules.loadRules();

        (cache, env, SOME(dae), _) := runFrontEnd(cache, env, classname, true, transform = true);
        description := DAEUtil.daeDescription(dae);

        compileDir := System.pwd() + Autoconf.pathDelimiter;
        cname_str := AbsynUtil.pathString(classname);
        filenameprefix := if filenameprefix == "<default>" then cname_str else filenameprefix;

        dlow := BackendDAECreate.lower(dae,cache,env,BackendDAE.EXTRA_INFO(description,filenameprefix,NONE())); //Verificare cosa fa
        dlow_1 := BackendDAEUtil.preOptimizeBackendDAE(dlow,NONE());
        dlow_1 := FindZeroCrossings.findZeroCrossings(dlow_1);
        xml_filename := stringAppendList({filenameprefix,".xml"});

        // apply rewrite rules to the back-end
        dlow_1 := applyRewriteRulesOnBackend(dlow_1);

        Print.clearBuf();
        XMLDump.dumpBackendDAE(dlow_1,addOriginalAdjacencyMatrix,addSolvingInfo,addMathMLCode,dumpResiduals,false);
        Print.writeBuf(xml_filename);
        Print.clearBuf();
        compileDir := if Testsuite.isRunning() then "" else compileDir;

        // clear the rewrite rules!
        FlagsUtil.setConfigString(Flags.REWRITE_RULES_FILE, "");
        RewriteRules.clearRules();
      then
        (cache,stringAppendList({compileDir,xml_filename}));

    case (cache, env, {Values.CODE(Absyn.C_TYPENAME(classname)),Values.STRING(string="optimiser"),
                     Values.BOOL(addOriginalAdjacencyMatrix),Values.BOOL(addSolvingInfo),
                     Values.BOOL(addMathMLCode),Values.BOOL(dumpResiduals),
                     Values.STRING(filenameprefix),Values.STRING(rewriteRulesFile)})
      algorithm
        //asInSimulationCode==false => it's NOT necessary to do all the translation's steps before dumping with xml
        Error.clearMessages() "Clear messages";

        // set the rewrite rules flag
        FlagsUtil.setConfigString(Flags.REWRITE_RULES_FILE, rewriteRulesFile);
        // load the rewrite rules
        RewriteRules.loadRules();

        (cache, env, SOME(dae), _) := runFrontEnd(cache, env, classname, true, transform = true);
        description := DAEUtil.daeDescription(dae);

        compileDir := System.pwd() + Autoconf.pathDelimiter;
        cname_str := AbsynUtil.pathString(classname);
        filenameprefix := if filenameprefix == "<default>" then cname_str else filenameprefix;

        dlow := BackendDAECreate.lower(dae,cache,env,BackendDAE.EXTRA_INFO(description,filenameprefix,NONE())); //Verificare cosa fa
        dlow_1 := BackendDAEUtil.preOptimizeBackendDAE(dlow,NONE());
        dlow_1 := BackendDAEUtil.transformBackendDAE(dlow_1,NONE(),NONE(),NONE());
        dlow_1 := FindZeroCrossings.findZeroCrossings(dlow_1);
        xml_filename := stringAppendList({filenameprefix,".xml"});

        // apply rewrite rules to the back-end
        dlow_1 := applyRewriteRulesOnBackend(dlow_1);

        Print.clearBuf();
        XMLDump.dumpBackendDAE(dlow_1,addOriginalAdjacencyMatrix,addSolvingInfo,addMathMLCode,dumpResiduals,false);
        Print.writeBuf(xml_filename);
        Print.clearBuf();
        compileDir := if Testsuite.isRunning() then "" else compileDir;

        // clear the rewrite rules!
        FlagsUtil.setConfigString(Flags.REWRITE_RULES_FILE, "");
        RewriteRules.clearRules();
      then
        (cache,stringAppendList({compileDir,xml_filename}));

    case (cache, env, {Values.CODE(Absyn.C_TYPENAME(classname)),Values.STRING(string="backEnd"),
                     Values.BOOL(addOriginalAdjacencyMatrix),Values.BOOL(addSolvingInfo),
                     Values.BOOL(addMathMLCode),Values.BOOL(dumpResiduals),
                     Values.STRING(filenameprefix),Values.STRING(rewriteRulesFile)})
      algorithm
        //asInSimulationCode==true => it's necessary to do all the translation's steps before dumping with xml
        Error.clearMessages() "Clear messages";

        // set the rewrite rules flag
        FlagsUtil.setConfigString(Flags.REWRITE_RULES_FILE, rewriteRulesFile);
        // load the rewrite rules
        RewriteRules.loadRules();

        (cache, env, SOME(dae), _) := runFrontEnd(cache, env, classname, true, transform = true);
        description := DAEUtil.daeDescription(dae);

        compileDir := System.pwd() + Autoconf.pathDelimiter;
        cname_str := AbsynUtil.pathString(classname);
        filenameprefix := if filenameprefix == "<default>" then cname_str else filenameprefix;

        dlow := BackendDAECreate.lower(dae,cache,env,BackendDAE.EXTRA_INFO(description,filenameprefix, NONE()));
        indexed_dlow := BackendDAEUtil.getSolvedSystem(dlow,"");
        xml_filename := stringAppendList({filenameprefix,".xml"});

        // apply rewrite rules to the back-end
        indexed_dlow := applyRewriteRulesOnBackend(indexed_dlow);

        Print.clearBuf();
        XMLDump.dumpBackendDAE(indexed_dlow,addOriginalAdjacencyMatrix,addSolvingInfo,addMathMLCode,dumpResiduals,false);
        Print.writeBuf(xml_filename);
        Print.clearBuf();
        compileDir := if Testsuite.isRunning() then "" else compileDir;

        // clear the rewrite rules!
        FlagsUtil.setConfigString(Flags.REWRITE_RULES_FILE, "");
        RewriteRules.clearRules();
      then
        (cache,stringAppendList({compileDir,xml_filename}));

    case (cache, env, {Values.CODE(Absyn.C_TYPENAME(classname)),Values.STRING(string="stateSpace"),
                     Values.BOOL(addOriginalAdjacencyMatrix),Values.BOOL(addSolvingInfo),
                     Values.BOOL(addMathMLCode),Values.BOOL(dumpResiduals),
                     Values.STRING(filenameprefix),Values.STRING(rewriteRulesFile)})
      algorithm
        //asInSimulationCode==true => it's necessary to do all the translation's steps before dumping with xml
        Error.clearMessages() "Clear messages";

        // set the rewrite rules flag
        FlagsUtil.setConfigString(Flags.REWRITE_RULES_FILE, rewriteRulesFile);
        // load the rewrite rules
        RewriteRules.loadRules();

        (cache, env, SOME(dae), _) := runFrontEnd(cache, env, classname, true, transform = true);
        description := DAEUtil.daeDescription(dae);

        compileDir := System.pwd() + Autoconf.pathDelimiter;
        cname_str := AbsynUtil.pathString(classname);
        filenameprefix := if filenameprefix == "<default>" then cname_str else filenameprefix;

        dlow := BackendDAECreate.lower(dae,cache,env,BackendDAE.EXTRA_INFO(description,filenameprefix,NONE()));
        indexed_dlow := BackendDAEUtil.getSolvedSystem(dlow,"");
        xml_filename := stringAppendList({filenameprefix,".xml"});

        // apply rewrite rules to the back-end
        indexed_dlow := applyRewriteRulesOnBackend(indexed_dlow);

        Print.clearBuf();
        XMLDump.dumpBackendDAE(indexed_dlow,addOriginalAdjacencyMatrix,addSolvingInfo,addMathMLCode,dumpResiduals,true);
        Print.writeBuf(xml_filename);
        Print.clearBuf();
        compileDir := if Testsuite.isRunning() then "" else compileDir;

        // clear the rewrite rules!
        FlagsUtil.setConfigString(Flags.REWRITE_RULES_FILE, "");
        RewriteRules.clearRules();
      then
        (cache,stringAppendList({compileDir,xml_filename}));

    else
    algorithm
        // clear the rewrite rules if we fail!
        FlagsUtil.setConfigString(Flags.REWRITE_RULES_FILE, "");
        RewriteRules.clearRules();
    then fail();

  end matchcontinue;
end dumpXMLDAE;

protected function applyRewriteRulesOnBackend
  input BackendDAE.BackendDAE inBackendDAE;
  output BackendDAE.BackendDAE outBackendDAE;
algorithm
  outBackendDAE := if RewriteRules.noRewriteRulesBackEnd() then inBackendDAE
                   else BackendDAEOptimize.applyRewriteRulesBackend(inBackendDAE);
end applyRewriteRulesOnBackend;

protected function getClassnamesInClassList
  input Absyn.Path inPath;
  input Absyn.Program inProgram;
  input Absyn.Class inClass;
  input Boolean inShowProtected;
  output list<String> outStrings;
algorithm
  outStrings :=
  match (inClass, inShowProtected)
    local
      list<String> strlist;
      list<Absyn.ClassPart> parts;
      Boolean b;
    case (Absyn.CLASS(body = Absyn.PARTS(classParts = parts)), b)
      algorithm
        strlist := ProgramUtil.getClassnamesInParts(parts,b,false);
      then
        strlist;

    case (Absyn.CLASS(body = Absyn.DERIVED(typeSpec=Absyn.TPATH())), _)
      algorithm
      then
        {};

    case (Absyn.CLASS(body = Absyn.OVERLOAD(_, _)), _)
      algorithm
      then {};

    case (Absyn.CLASS(body = Absyn.ENUMERATION(_, _)), _)
      algorithm
      then {};

    case (Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts=parts)), b)
      algorithm
        strlist := ProgramUtil.getClassnamesInParts(parts,b,false);
      then strlist;

    case (Absyn.CLASS(body = Absyn.PDER(_,_,_)), _)
      algorithm
      then {};

  end match;
end getClassnamesInClassList;

protected function joinPaths
  input String child;
  input Absyn.Path parent;
  output Absyn.Path outPath;
algorithm
  outPath := match (child, parent)
    local
      Absyn.Path r, res;
      String c;
    case (c, r)
      algorithm
        res := AbsynUtil.joinPaths(r, Absyn.IDENT(c));
      then res;
  end match;
end joinPaths;

protected function getAllClassPathsRecursive
"@author adrpo
 Returns all paths of the classes recursively defined in a given class with the specified path."
  input Absyn.Path inPath "the given class path";
  input Boolean inCheckProtected;
  input Absyn.Program inProgram "the program";
  output list<Absyn.Path> outPaths;
algorithm
  outPaths :=
  matchcontinue (inCheckProtected, inProgram)
    local
      Absyn.Class cdef;
      String parent_string, s;
      list<String> strlst;
      Absyn.Program p;
      list<Absyn.Path> result_path_lst, result;
      Boolean b;
    case (b, p)
      algorithm
        cdef := ProgramUtil.getPathedClassInProgram(inPath, p);
        strlst := getClassnamesInClassList(inPath, p, cdef, b);
        result_path_lst := List.map1(strlst, joinPaths, inPath);
        result := List.flatten(List.map2(result_path_lst, getAllClassPathsRecursive, b, p));
      then
        inPath::result;
    else
      algorithm
        parent_string := AbsynUtil.pathString(inPath);
        s := Error.printMessagesStr(false);
        s := stringAppendList({parent_string,"->","PROBLEM GETTING CLASS PATHS: ", s, "\n"});
        print(s);
      then {};
  end matchcontinue;
end getAllClassPathsRecursive;

public function checkAllModelsRecursive
"@author adrpo
 checks all models and returns number of variables and equations"
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input Absyn.Path className;
  input Boolean inCheckProtected;
  input Boolean reportTimes;
  output FCore.Cache outCache;
  output Values.Value outValue;
algorithm
  (outCache,outValue):=
  matchcontinue (inCache, inEnv, inCheckProtected)
    local
      list<Absyn.Path> allClassPaths;
      Absyn.Msg msg;
      FCore.Cache cache;
      String ret;
      FCore.Graph env;
      Boolean b;
      Integer failed;

    case (cache, env, b)
      algorithm
        allClassPaths := getAllClassPathsRecursive(className, b, SymbolTable.getAbsyn());
        print("Number of classes to check: " + intString(listLength(allClassPaths)) + "\n");
        // print ("All paths:\n" + stringDelimitList(List.map(allClassPaths, AbsynUtil.pathString), "\n") + "\n");
        failed := checkAll(cache, env, allClassPaths, reportTimes and not Testsuite.isRunning(), 0);
        ret := "Number of classes checked / failed: " + intString(listLength(allClassPaths)) + "/" + intString(failed);
      then
        (cache,Values.STRING(ret));

    else
      algorithm
        ret := stringAppend("Error checking: ", AbsynUtil.pathString(className));
      then
        (inCache,Values.STRING(ret));
  end matchcontinue;
end checkAllModelsRecursive;

function failOrSuccess
"@author adrpo"
  input String inStr;
  output String outStr;
  output Boolean failed = false;
algorithm
  outStr := matchcontinue inStr
    local Integer res;
    case _
      algorithm
        res := System.stringFind(inStr, "successfully");
        true := (res >= 0);
        failed := false;
      then
        "OK";
    else
      algorithm
        failed := true;
      then
        "FAILED!";
  end matchcontinue;
end failOrSuccess;

function checkAll
"@author adrpo
 checks all models and returns number of variables and equations"
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input list<Absyn.Path> allClasses;
  input Boolean reportTimes;
  input output Integer failed;
protected
  Absyn.Program p;
  list<Absyn.Path> rest;
  Absyn.Path className;
  String str, s, smsg;
  Real t1, t2, elapsedTime;
  Absyn.Class c;
  Boolean f = false;
algorithm
  p := SymbolTable.getAbsyn();
  () := matchcontinue allClasses
    case {} then ();

    case className::rest
      algorithm
        c := ProgramUtil.getPathedClassInProgram(className, p);
        // filter out partial classes
        // Absyn.CLASS(partialPrefix = false) = c; // do not filter partial classes
        // filter out packages
        false := Interactive.isPackage(className, p);
        // filter out functions
        // false = Interactive.isFunction(cr, p);
        // filter out types
        false := Interactive.isType(className, p);
        print("Checking: " + Dump.unparseClassAttributesStr(c) + " " + AbsynUtil.pathString(className) + "... ");
        t1 := clock();
        (_,Values.STRING(str)) := checkModel(FCore.emptyCache(), inEnv, className);
        t2 := clock();
        elapsedTime := t2 - t1;
        s := realString(elapsedTime);
        (smsg, f) := failOrSuccess(str);
        failed := if f then failed + 1 else failed;

        if reportTimes then
          print (s + " seconds -> " + smsg + "\n");
        else
          print(smsg + "\n");
        end if;

        if not stringEmpty(str) then
          print("\t");
        end if;

        print (System.stringReplace(str, "\n", "\n\t"));
        print ("\n");
        print ("Error String:\n" + Print.getErrorString() + "\n");
        print ("Error Buffer:\n" + ErrorExt.printMessagesStr(false) + "\n");
        print ("#" + (if f then "[-]" else "[+]") + ", " +
          (if reportTimes then realString(elapsedTime) + ", " else "") +
          AbsynUtil.pathString(className) + "\n");
        print ("-------------------------------------------------------------------------\n");
        failed := checkAll(inCache, inEnv, rest, reportTimes, failed);
      then ();

    case className::rest
      algorithm
        c := ProgramUtil.getPathedClassInProgram(className, p);
        print("Checking skipped: " + Dump.unparseClassAttributesStr(c) + " " + AbsynUtil.pathString(className) + "...\n");
        failed := checkAll(inCache, inEnv, rest, reportTimes, failed);
      then
        ();
  end matchcontinue;
end checkAll;

protected function getAlgorithms
"Counts the number of Algorithm sections in a class."
  input Absyn.Class inClass;
  output list<Absyn.ClassPart> outList;
algorithm
  outList := match inClass
    local
      list<Absyn.ClassPart> algsList;
      list<Absyn.ClassPart> parts;
    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      algorithm
        algsList := getAlgorithmsInClassParts(parts);
      then
        algsList;
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      algorithm
        algsList := getAlgorithmsInClassParts(parts);
      then
        algsList;
    case Absyn.CLASS(body = Absyn.DERIVED()) then {};
  end match;
end getAlgorithms;

protected function getAlgorithmsInClassParts
"Helper function to getAlgorithms"
  input list<Absyn.ClassPart> inAbsynClassPartLst;
  output list<Absyn.ClassPart> outList;
algorithm
  outList := match inAbsynClassPartLst
    local
      list<Absyn.ClassPart> algsList;
      list<Absyn.ClassPart> xs;
      Absyn.ClassPart cp;
    case (cp as Absyn.ALGORITHMS()) :: xs
      algorithm
        algsList := getAlgorithmsInClassParts(xs);
      then
        cp::algsList;
    case _ :: xs
      algorithm
        algsList := getAlgorithmsInClassParts(xs);
      then
        algsList;
    case {} then {};
  end match;
end getAlgorithmsInClassParts;

protected function getNthAlgorithm
"Returns the Nth Algorithm section from a class."
  input Absyn.Class inClass;
  input Integer inInteger;
  output String outString;
  protected list<Absyn.ClassPart> algsList;
algorithm
  algsList := getAlgorithms(inClass);
  outString := getNthAlgorithmInClass(listGet(algsList, inInteger));
end getNthAlgorithm;

protected function getNthAlgorithmInClass
"Helper function to getNthAlgorithm."
  input Absyn.ClassPart inClassPart;
  output String outString;
algorithm
  outString := match inClassPart
    local
      String str;
      list<Absyn.AlgorithmItem> algs;
  case Absyn.ALGORITHMS(contents = algs)
      algorithm
        str := Dump.unparseAlgorithmStrLst(algs, "\n");
      then
        str;
  end match;
end getNthAlgorithmInClass;

protected function getInitialAlgorithms
"Counts the number of Initial Algorithm sections in a class."
  input Absyn.Class inClass;
  output list<Absyn.ClassPart> outList;
algorithm
  outList := match inClass
    local
      list<Absyn.ClassPart> algsList;
      list<Absyn.ClassPart> parts;
    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      algorithm
        algsList := getInitialAlgorithmsInClassParts(parts);
      then
        algsList;
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      algorithm
        algsList := getInitialAlgorithmsInClassParts(parts);
      then
        algsList;
    case Absyn.CLASS(body = Absyn.DERIVED()) then {};
  end match;
end getInitialAlgorithms;

protected function getInitialAlgorithmsInClassParts
"Helper function to getInitialAlgorithms"
  input list<Absyn.ClassPart> inAbsynClassPartLst;
  output list<Absyn.ClassPart> outList;
algorithm
  outList := match inAbsynClassPartLst
    local
      list<Absyn.ClassPart> algsList;
      list<Absyn.ClassPart> xs;
      Absyn.ClassPart cp;
    case (cp as Absyn.INITIALALGORITHMS()) :: xs
      algorithm
        algsList := getInitialAlgorithmsInClassParts(xs);
      then
        cp::algsList;
    case _ :: xs
      algorithm
        algsList := getInitialAlgorithmsInClassParts(xs);
      then
        algsList;
    case {} then {};
  end match;
end getInitialAlgorithmsInClassParts;

protected function getNthInitialAlgorithm
"Returns the Nth Initial Algorithm section from a class."
  input Absyn.Class inClass;
  input Integer inInteger;
  output String outString;
  protected list<Absyn.ClassPart> algsList;
algorithm
  algsList := getInitialAlgorithms(inClass);
  outString := getNthInitialAlgorithmInClass(listGet(algsList, inInteger));
end getNthInitialAlgorithm;

protected function getNthInitialAlgorithmInClass
"Helper function to getNthInitialAlgorithm."
  input Absyn.ClassPart inClassPart;
  output String outString;
algorithm
  outString := match inClassPart
    local
      String str;
      list<Absyn.AlgorithmItem> algs;
  case Absyn.INITIALALGORITHMS(contents = algs)
      algorithm
        str := Dump.unparseAlgorithmStrLst(algs, "\n");
      then
        str;
  end match;
end getNthInitialAlgorithmInClass;

protected function getAlgorithmItemsCount
"Counts the number of Algorithm items in a class."
  input Absyn.Class inClass;
  output Integer outInteger;
algorithm
  outInteger := match inClass
    local
      list<Absyn.ClassPart> parts;
      Integer count;
    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      algorithm
        count := getAlgorithmItemsCountInClassParts(parts);
      then
        count;
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      algorithm
        count := getAlgorithmItemsCountInClassParts(parts);
      then
        count;
    case Absyn.CLASS(body = Absyn.DERIVED()) then 0;
  end match;
end getAlgorithmItemsCount;

protected function getAlgorithmItemsCountInClassParts
"Helper function to getAlgorithmItemsCount"
 input list<Absyn.ClassPart> inAbsynClassPartLst;
  output Integer outInteger;
algorithm
  outInteger := match inAbsynClassPartLst
    local
      list<Absyn.AlgorithmItem> algs;
      list<Absyn.ClassPart> xs;
      Integer c1, c2, res;
    case Absyn.ALGORITHMS(contents = algs) :: xs
      algorithm
        c1 := getAlgorithmItemsCountInAlgorithmItems(algs);
        c2 := getAlgorithmItemsCountInClassParts(xs);
      then
        c1 + c2;
    case _ :: xs
      algorithm
        res := getAlgorithmItemsCountInClassParts(xs);
      then
        res;
    case {} then 0;
  end match;
end getAlgorithmItemsCountInClassParts;

protected function getAlgorithmItemsCountInAlgorithmItems
"Helper function to getAlgorithmItemsCountInClassParts"
  input list<Absyn.AlgorithmItem> inAbsynAlgorithmItemLst;
  output Integer outInteger;
algorithm
  outInteger := match inAbsynAlgorithmItemLst
    local
      list<Absyn.AlgorithmItem> xs;
      Integer c1, res;
    case Absyn.ALGORITHMITEM() :: xs
      algorithm
        c1 := getAlgorithmItemsCountInAlgorithmItems(xs);
      then
        c1 + 1;
    case _ :: xs
      algorithm
        res := getAlgorithmItemsCountInAlgorithmItems(xs);
      then
        res;
    case {} then 0;
  end match;
end getAlgorithmItemsCountInAlgorithmItems;

protected function getNthAlgorithmItem
"Returns the Nth Algorithm Item from a class."
  input Absyn.Class inClass;
  input Integer inInteger;
  output String outString;
protected
  list<Absyn.ClassPart> parts;
algorithm
  outString := match inClass
    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      then getNthAlgorithmItemInClassParts(parts,inInteger);
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      then getNthAlgorithmItemInClassParts(parts,inInteger);
  end match;
end getNthAlgorithmItem;

protected function getNthAlgorithmItemInClassParts
"Helper function to getNthAlgorithmItem"
  input list<Absyn.ClassPart> inAbsynClassPartLst;
  input Integer inInteger;
  output String outString;
algorithm
  outString := matchcontinue (inAbsynClassPartLst,inInteger)
    local
      String str;
      list<Absyn.AlgorithmItem> algs;
      list<Absyn.ClassPart> xs;
      Integer n,c1,newn;
    case ((Absyn.ALGORITHMS(contents = algs) :: _),n)
      algorithm
        str := getNthAlgorithmItemInAlgorithms(algs, n);
      then
        str;
    case ((Absyn.ALGORITHMS(contents = algs) :: xs),n) /* The rule above failed, subtract the number of algorithms in the first section and try with the rest of the classparts */
      algorithm
        c1 := getAlgorithmItemsCountInAlgorithmItems(algs);
        newn := n - c1;
        str := getNthAlgorithmItemInClassParts(xs, newn);
      then
        str;
    case ((_ :: xs),n)
      algorithm
        str := getNthAlgorithmItemInClassParts(xs, n);
      then
        str;
  end matchcontinue;
end getNthAlgorithmItemInClassParts;

protected function getNthAlgorithmItemInAlgorithms
" This function takes an Algorithm list and an int
   and returns the nth algorithm item as String.
   If the number is larger than the number of algorithms
   in the list, the function fails. Helper function to getNthAlgorithmItemInClassParts."
  input list<Absyn.AlgorithmItem> inAbsynAlgorithmItemLst;
  input Integer inInteger;
  output String outString;
algorithm
  outString := matchcontinue (inAbsynAlgorithmItemLst,inInteger)
    local
      String str;
      Absyn.Algorithm alg;
      Option<Absyn.Comment> cmt;
      SourceInfo inf;
      list<Absyn.AlgorithmItem> xs;
      Integer newn,n;
    case ((Absyn.ALGORITHMITEM(algorithm_ = alg, comment = cmt, info = inf) :: _), 1)
      algorithm
        str := Dump.unparseAlgorithmStr(Absyn.ALGORITHMITEM(alg, cmt, inf));
      then
        str;
    case ((_ :: xs),n)
      algorithm
        newn := n - 1;
        str := getNthAlgorithmItemInAlgorithms(xs, newn);
      then
        str;
    case ({},_) then fail();
  end matchcontinue;
end getNthAlgorithmItemInAlgorithms;

protected function getInitialAlgorithmItemsCount
"Counts the number of Initial Algorithm items in a class."
  input Absyn.Class inClass;
  output Integer outInteger;
algorithm
  outInteger := match inClass
    local
      list<Absyn.ClassPart> parts;
      Integer count;
    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      algorithm
        count := getInitialAlgorithmItemsCountInClassParts(parts);
      then
        count;
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      algorithm
        count := getInitialAlgorithmItemsCountInClassParts(parts);
      then
        count;
    case Absyn.CLASS(body = Absyn.DERIVED()) then 0;
  end match;
end getInitialAlgorithmItemsCount;

protected function getInitialAlgorithmItemsCountInClassParts
"Helper function to getInitialAlgorithmItemsCount"
 input list<Absyn.ClassPart> inAbsynClassPartLst;
  output Integer outInteger;
algorithm
  outInteger := match inAbsynClassPartLst
    local
      list<Absyn.AlgorithmItem> algs;
      list<Absyn.ClassPart> xs;
      Integer c1, c2, res;
    case Absyn.INITIALALGORITHMS(contents = algs) :: xs
      algorithm
        c1 := getAlgorithmItemsCountInAlgorithmItems(algs);
        c2 := getInitialAlgorithmItemsCountInClassParts(xs);
      then
        c1 + c2;
    case _ :: xs
      algorithm
        res := getInitialAlgorithmItemsCountInClassParts(xs);
      then
        res;
    case {} then 0;
  end match;
end getInitialAlgorithmItemsCountInClassParts;

protected function getNthInitialAlgorithmItem
"Returns the Nth Initial Algorithm Item from a class."
  input Absyn.Class inClass;
  input Integer inInteger;
  output String outString;
algorithm
  outString := match (inClass,inInteger)
    local
      list<Absyn.ClassPart> parts;
      String str;
      Integer n;
    case (Absyn.CLASS(body = Absyn.PARTS(classParts = parts)),n)
      algorithm
        str := getNthInitialAlgorithmItemInClassParts(parts,n);
      then
        str;
    // check also the case model extends X end X;
    case (Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts)),n)
      algorithm
        str := getNthInitialAlgorithmItemInClassParts(parts,n);
      then
        str;
  end match;
end getNthInitialAlgorithmItem;

protected function getNthInitialAlgorithmItemInClassParts
"Helper function to getNthInitialAlgorithmItem"
  input list<Absyn.ClassPart> inAbsynClassPartLst;
  input Integer inInteger;
  output String outString;
algorithm
  outString := matchcontinue (inAbsynClassPartLst,inInteger)
    local
      String str;
      list<Absyn.AlgorithmItem> algs;
      list<Absyn.ClassPart> xs;
      Integer n,c1,newn;
    case ((Absyn.INITIALALGORITHMS(contents = algs) :: _),n)
      algorithm
        str := getNthAlgorithmItemInAlgorithms(algs, n);
      then
        str;
    case ((Absyn.INITIALALGORITHMS(contents = algs) :: xs),n) /* The rule above failed, subtract the number of algorithms in the first section and try with the rest of the classparts */
      algorithm
        c1 := getAlgorithmItemsCountInAlgorithmItems(algs);
        newn := n - c1;
        str := getNthInitialAlgorithmItemInClassParts(xs, newn);
      then
        str;
    case ((_ :: xs),n)
      algorithm
        str := getNthInitialAlgorithmItemInClassParts(xs, n);
      then
        str;
  end matchcontinue;
end getNthInitialAlgorithmItemInClassParts;

protected function getEquations
"Counts the number of Equation sections in a class."
  input Absyn.Class inClass;
  output list<Absyn.ClassPart> outList;
algorithm
  outList := match inClass
    local
      list<Absyn.ClassPart> eqsList;
      list<Absyn.ClassPart> parts;
    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      algorithm
        eqsList := getEquationsInClassParts(parts);
      then
        eqsList;
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      algorithm
        eqsList := getEquationsInClassParts(parts);
      then
        eqsList;
    case Absyn.CLASS(body = Absyn.DERIVED()) then {};
  end match;
end getEquations;

protected function getEquationsInClassParts
"Helper function to getEquations"
  input list<Absyn.ClassPart> inAbsynClassPartLst;
  output list<Absyn.ClassPart> outList;
algorithm
  outList := match inAbsynClassPartLst
    local
      list<Absyn.ClassPart> eqsList;
      list<Absyn.ClassPart> xs;
      Absyn.ClassPart cp;
    case (cp as Absyn.EQUATIONS()) :: xs
      algorithm
        eqsList := getEquationsInClassParts(xs);
      then
        cp::eqsList;
    case _ :: xs
      algorithm
        eqsList := getEquationsInClassParts(xs);
      then
        eqsList;
    case {} then {};
  end match;
end getEquationsInClassParts;

protected function getNthEquation
"Returns the Nth Equation section from a class."
  input Absyn.Class inClass;
  input Integer inInteger;
  output String outString;
  protected list<Absyn.ClassPart> eqsList;
algorithm
  eqsList := getEquations(inClass);
  outString := getNthEquationInClass(listGet(eqsList, inInteger));
end getNthEquation;

protected function getNthEquationInClass
"Helper function to getNthEquation"
  input Absyn.ClassPart inClassPart;
  output String outString;
algorithm
  outString := match inClassPart
    local
      String str;
      list<Absyn.EquationItem> eqs;
  case Absyn.EQUATIONS(contents = eqs)
      algorithm
        str := Dump.unparseEquationItemStrLst(eqs, "\n");
      then
        str;
  end match;
end getNthEquationInClass;

protected function getInitialEquations
"Counts the number of Initial Equation sections in a class."
  input Absyn.Class inClass;
  output list<Absyn.ClassPart> outList;
algorithm
  outList := match inClass
    local
      list<Absyn.ClassPart> eqsList;
      list<Absyn.ClassPart> parts;
    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      algorithm
        eqsList := getInitialEquationsInClassParts(parts);
      then
        eqsList;
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      algorithm
        eqsList := getInitialEquationsInClassParts(parts);
      then
        eqsList;
    case Absyn.CLASS(body = Absyn.DERIVED()) then {};
  end match;
end getInitialEquations;

protected function getInitialEquationsInClassParts
"Helper function to getInitialEquations"
  input list<Absyn.ClassPart> inAbsynClassPartLst;
  output list<Absyn.ClassPart> outList;
algorithm
  outList := match inAbsynClassPartLst
    local
      list<Absyn.ClassPart> eqsList;
      list<Absyn.ClassPart> xs;
      Absyn.ClassPart cp;
    case (cp as Absyn.INITIALEQUATIONS()) :: xs
      algorithm
        eqsList := getInitialEquationsInClassParts(xs);
      then
        cp::eqsList;
    case _ :: xs
      algorithm
        eqsList := getInitialEquationsInClassParts(xs);
      then
        eqsList;
    case {} then {};
  end match;
end getInitialEquationsInClassParts;

protected function getNthInitialEquation
"Returns the Nth Initial Equation section from a class."
  input Absyn.Class inClass;
  input Integer inInteger;
  output String outString;
  protected list<Absyn.ClassPart> eqsList;
algorithm
  eqsList := getInitialEquations(inClass);
  outString := getNthInitialEquationInClass(listGet(eqsList, inInteger));
end getNthInitialEquation;

protected function getNthInitialEquationInClass
"Helper function to getNthInitialEquation."
  input Absyn.ClassPart inClassPart;
  output String outString;
algorithm
  outString := match inClassPart
    local
      String str;
      list<Absyn.EquationItem> eqs;
  case Absyn.INITIALEQUATIONS(contents = eqs)
      algorithm
        str := Dump.unparseEquationItemStrLst(eqs, "\n");
      then
        str;
  end match;
end getNthInitialEquationInClass;

protected function getEquationItemsCount
"Counts the number of Equation items in a class."
  input Absyn.Class inClass;
  output Integer outInteger;
algorithm
  outInteger := match inClass
    local
      list<Absyn.ClassPart> parts;
      Integer count;
    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      algorithm
        count := getEquationItemsCountInClassParts(parts);
      then
        count;
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      algorithm
        count := getEquationItemsCountInClassParts(parts);
      then
        count;
    case Absyn.CLASS(body = Absyn.DERIVED()) then 0;
  end match;
end getEquationItemsCount;

protected function getEquationItemsCountInClassParts
"Helper function to getEquationItemsCount"
 input list<Absyn.ClassPart> inAbsynClassPartLst;
  output Integer outInteger;
algorithm
  outInteger := match inAbsynClassPartLst
    local
      list<Absyn.EquationItem> eqs;
      list<Absyn.ClassPart> xs;
      Integer c1, c2, res;
    case Absyn.EQUATIONS(contents = eqs) :: xs
      algorithm
        c1 := getEquationItemsCountInEquationItems(eqs);
        c2 := getEquationItemsCountInClassParts(xs);
      then
        c1 + c2;
    case _ :: xs
      algorithm
        res := getEquationItemsCountInClassParts(xs);
      then
        res;
    case {} then 0;
  end match;
end getEquationItemsCountInClassParts;

protected function getEquationItemsCountInEquationItems
"Helper function to getEquationItemsCountInClassParts"
  input list<Absyn.EquationItem> inAbsynEquationItemLst;
  output Integer outInteger;
algorithm
  outInteger := match inAbsynEquationItemLst
    local
      list<Absyn.EquationItem> xs;
      Integer c1, res;
    case Absyn.EQUATIONITEM() :: xs
      algorithm
        c1 := getEquationItemsCountInEquationItems(xs);
      then
        c1 + 1;
    case _ :: xs
      algorithm
        res := getEquationItemsCountInEquationItems(xs);
      then
        res;
    case {} then 0;
  end match;
end getEquationItemsCountInEquationItems;

protected function getNthEquationItem
"Returns the Nth Equation Item from a class."
  input Absyn.Class inClass;
  input Integer inInteger;
  output String outString;
algorithm
  outString := match (inClass,inInteger)
    local
      list<Absyn.ClassPart> parts;
      String str;
      Integer n;
    case (Absyn.CLASS(body = Absyn.PARTS(classParts = parts)),n)
      algorithm
        str := getNthEquationItemInClassParts(parts,n);
      then
        str;
    // check also the case model extends X end X;
    case (Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts)),n)
      algorithm
        str := getNthEquationItemInClassParts(parts,n);
      then
        str;
  end match;
end getNthEquationItem;

protected function getNthEquationItemInClassParts
"Helper function to getNthEquationItem"
  input list<Absyn.ClassPart> inAbsynClassPartLst;
  input Integer inInteger;
  output String outString;
algorithm
  outString := matchcontinue (inAbsynClassPartLst,inInteger)
    local
      String str;
      list<Absyn.EquationItem> eqs;
      list<Absyn.ClassPart> xs;
      Integer n,c1,newn;
    case ((Absyn.EQUATIONS(contents = eqs) :: _),n)
      algorithm
        str := getNthEquationItemInEquations(eqs, n);
      then
        str;
    case ((Absyn.EQUATIONS(contents = eqs) :: xs),n) /* The rule above failed, subtract the number of equations in the first section and try with the rest of the classparts */
      algorithm
        c1 := getEquationItemsCountInEquationItems(eqs);
        newn := n - c1;
        str := getNthEquationItemInClassParts(xs, newn);
      then
        str;
    case ((_ :: xs),n)
      algorithm
        str := getNthEquationItemInClassParts(xs, n);
      then
        str;
  end matchcontinue;
end getNthEquationItemInClassParts;

protected function getNthEquationItemInEquations
" This function takes an Equation list and an int
   and returns the nth Equation item as String.
   If the number is larger than the number of algorithms
   in the list, the function fails. Helper function to getNthEquationItemInClassParts."
  input list<Absyn.EquationItem> inAbsynEquationItemLst;
  input Integer inInteger;
  output String outString;
algorithm
  outString := matchcontinue (inAbsynEquationItemLst,inInteger)
    local
      String str;
      Absyn.Equation eq;
      list<Absyn.EquationItem> xs;
      Integer newn,n;
    case ((Absyn.EQUATIONITEM(equation_ = eq) :: _), 1)
      algorithm
        str := Dump.unparseEquationStr(eq);
        str := stringAppend(str, ";");
        str := System.trim(str, " ");
      then
        str;
    case ((_ :: xs),n)
      algorithm
        newn := n - 1;
        str := getNthEquationItemInEquations(xs, newn);
      then
        str;
    case ({},_) then fail();
  end matchcontinue;
end getNthEquationItemInEquations;

protected function getInitialEquationItemsCount
"Counts the number of Initial Equation items in a class."
  input Absyn.Class inClass;
  output Integer outInteger;
algorithm
  outInteger := match inClass
    local
      list<Absyn.ClassPart> parts;
      Integer count;
    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      algorithm
        count := getInitialEquationItemsCountInClassParts(parts);
      then
        count;
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      algorithm
        count := getInitialEquationItemsCountInClassParts(parts);
      then
        count;
    case Absyn.CLASS(body = Absyn.DERIVED()) then 0;
  end match;
end getInitialEquationItemsCount;

protected function getInitialEquationItemsCountInClassParts
"Helper function to getInitialEquationItemsCount"
 input list<Absyn.ClassPart> inAbsynClassPartLst;
  output Integer outInteger;
algorithm
  outInteger := match inAbsynClassPartLst
    local
      list<Absyn.EquationItem> eqs;
      list<Absyn.ClassPart> xs;
      Integer c1, c2, res;
    case Absyn.INITIALEQUATIONS(contents = eqs) :: xs
      algorithm
        c1 := getEquationItemsCountInEquationItems(eqs);
        c2 := getInitialEquationItemsCountInClassParts(xs);
      then
        c1 + c2;
    case _ :: xs
      algorithm
        res := getInitialEquationItemsCountInClassParts(xs);
      then
        res;
    case {} then 0;
  end match;
end getInitialEquationItemsCountInClassParts;

protected function getNthInitialEquationItem
"Returns the Nth Initial Equation Item from a class."
  input Absyn.Class inClass;
  input Integer inInteger;
  output String outString;
protected
  list<Absyn.ClassPart> parts;
algorithm
  outString := match inClass
    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      then getNthInitialEquationItemInClassParts(parts,inInteger);
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      then getNthInitialEquationItemInClassParts(parts,inInteger);
  end match;
end getNthInitialEquationItem;

protected function getNthInitialEquationItemInClassParts
"Helper function to getNthInitialEquationItem"
  input list<Absyn.ClassPart> inAbsynClassPartLst;
  input Integer inInteger;
  output String outString;
algorithm
  outString := matchcontinue inAbsynClassPartLst
    local
      list<Absyn.EquationItem> eqs;
      list<Absyn.ClassPart> xs;
      Integer c1,newn;
    case Absyn.INITIALEQUATIONS(contents = eqs) :: _
      then getNthEquationItemInEquations(eqs, inInteger);
    case Absyn.INITIALEQUATIONS(contents = eqs) :: xs /* The rule above failed, subtract the number of equations in the first section and try with the rest of the classparts */
      algorithm
        c1 := getEquationItemsCountInEquationItems(eqs);
        newn := inInteger - c1;
      then
        getNthInitialEquationItemInClassParts(xs, newn);
    case _ :: xs
      then getNthInitialEquationItemInClassParts(xs, inInteger);
  end matchcontinue;
end getNthInitialEquationItemInClassParts;

protected function getAnnotationCount
"Counts the number of Annotation sections in a class."
  input Absyn.Class inClass;
  output Integer outInteger;
algorithm
  outInteger := match inClass
    local
      list<Absyn.Annotation> ann;
    case Absyn.CLASS(body = Absyn.PARTS(ann = ann))
      then listLength(ann);
    // check also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(ann = ann))
      then listLength(ann);
    case Absyn.CLASS(body = Absyn.DERIVED()) then 0;
  end match;
end getAnnotationCount;

protected function getNthAnnotationString
"Returns the Nth Annotation String from a class."
  input Absyn.Class inClass;
  input Integer inInteger;
  output String outString;
algorithm
  outString := match (inClass,inInteger)
    local
      list<Absyn.Annotation> anns;
      Absyn.Annotation ann;
      String str;
      Integer n;
    case (Absyn.CLASS(body = Absyn.PARTS(ann = anns)),n)
      algorithm
        ann := listGet(anns,n);
        str := Dump.unparseAnnotation(ann);
        str := stringAppend(str, ";");
        str := System.trim(str, " ");
      then
        str;
    // check also the case model extends X end X;
    case (Absyn.CLASS(body = Absyn.CLASS_EXTENDS(ann = anns)),n)
      algorithm
        ann := listGet(anns,n);
        str := Dump.unparseAnnotation(ann);
        str := stringAppend(str, ";");
        str := System.trim(str, " ");
      then
        str;
  end match;
end getNthAnnotationString;

protected function getImportCount
"Counts the number of Import sections in a class."
  input Absyn.Class inClass;
  output Integer outInteger;
protected
  list<Absyn.Import> pub_imports_list , pro_imports_list;
algorithm
  (pub_imports_list , pro_imports_list) := CevalScript.getImportList(inClass);
  outInteger := listLength(pub_imports_list) + listLength(pro_imports_list);
end getImportCount;


protected function getNthImport
"Returns the Nth Import String from a class."
  input Absyn.Class inClass;
  input Integer inInteger;
  output list<Values.Value> outValue;
protected
  list<Absyn.Import> pub_imports_list , pro_imports_list;
algorithm
  (pub_imports_list, pro_imports_list) := CevalScript.getImportList(inClass);
  outValue := unparseNthImport(listGet(pub_imports_list,inInteger));
end getNthImport;

protected function unparseNthImport
" helperfunction to getNthImport."
  input Absyn.Import inImport;
  output list<Values.Value> outValue;
algorithm
  outValue := match inImport
    local
      list<Values.Value> vals;
      list<Absyn.GroupImport> gi;
      String path_str,id;
      Absyn.Path path;
    case Absyn.NAMED_IMPORT(name = id,path = path)
      algorithm
        path_str := AbsynUtil.pathString(path);
        vals := {Values.STRING(path_str),Values.STRING(id),Values.STRING("named")};
      then
        vals;
    case Absyn.QUAL_IMPORT(path = path)
      algorithm
        path_str := AbsynUtil.pathString(path);
        vals := {Values.STRING(path_str),Values.STRING(""),Values.STRING("qualified")};
      then
        vals;
    case Absyn.UNQUAL_IMPORT(path = path)
      algorithm
        path_str := AbsynUtil.pathString(path);
        path_str := stringAppendList({path_str, ".*"});
        vals := {Values.STRING(path_str),Values.STRING(""),Values.STRING("unqualified")};
      then
        vals;
    case Absyn.GROUP_IMPORT(prefix = path, groups = gi)
      algorithm
        path_str := AbsynUtil.pathString(path);
        id := stringDelimitList(unparseGroupImport(gi),",");
        path_str := stringAppendList({path_str,".{",id,"}"});
        vals := {Values.STRING(path_str),Values.STRING(""),Values.STRING("multiple")};
      then
        vals;
  end match;
end unparseNthImport;

protected function unparseGroupImport
  input list<Absyn.GroupImport> inAbsynGroupImportLst;
  output list<String> outList;
algorithm
  outList := match inAbsynGroupImportLst
  local
    list<Absyn.GroupImport> rest;
    list<String> lst;
    String str;
    case {} then {};
    case Absyn.GROUP_IMPORT_NAME(name = str) :: rest
      algorithm
        lst := unparseGroupImport(rest);
      then
        (str::lst);
    case _ :: rest
      algorithm
        lst := unparseGroupImport(rest);
      then
        lst;
  end match;
end unparseGroupImport;

public function isShortDefinition
"@auhtor:adrpo
  returns true if the class is derived or false otherwise"
  input Absyn.Path inPath;
  input Absyn.Program inProgram;
  output Boolean outBoolean;
algorithm
  try
    Absyn.CLASS(body = Absyn.DERIVED()) := ProgramUtil.getPathedClassInProgram(inPath, inProgram);
    outBoolean := true;
  else
    outBoolean := false;
  end try;
end isShortDefinition;

protected function isExperiment
  input Absyn.Path path;
  input Absyn.Program program;
  output Boolean res;
protected
  Absyn.Class cdef;
algorithm
  try
    cdef := ProgramUtil.getPathedClassInProgram(path, program);
    false := AbsynUtil.isPartial(cdef);
    true := AbsynUtil.isModel(cdef) or AbsynUtil.isBlock(cdef);
    SOME(res) := AbsynUtil.getNamedAnnotationInClass(cdef, Absyn.Path.IDENT("experiment"), hasStopTime);
  else
    res := false;
  end try;
end isExperiment;

protected function hasStopTime "For use with getNamedAnnotationExp"
  input Option<Absyn.Modification> mod;
  output Boolean b;
algorithm
  b := match mod
    local
      list<Absyn.ElementArg> arglst;
    case SOME(Absyn.CLASSMOD(elementArgLst = arglst))
      then List.any(arglst,hasStopTime2);

  end match;
end hasStopTime;

protected function hasStopTime2 "For use with getNamedAnnotationExp"
  input Absyn.ElementArg arg;
  output Boolean b;
algorithm
  b := match arg
    local

    case Absyn.MODIFICATION(path=Absyn.IDENT(name="StopTime")) then true;
    else false;

  end match;
end hasStopTime2;

protected function searchClassNames
  input list<Values.Value> inVals;
  input String inSearchText;
  input Boolean inFindInText;
  input Absyn.Program inProgram;
  output list<Values.Value> outVals;
algorithm
  outVals := matchcontinue (inVals, inSearchText, inFindInText, inProgram)
    local
      list<Values.Value> valsList;
      String str, str1;
      Boolean b;
      Absyn.Program p, p1;
      Absyn.Class absynClass;
      Integer position;
      list<Values.Value> xs;
      Values.Value val;
    case ((val as Values.CODE(_)) :: xs, str1, true, p)
      algorithm
        absynClass := ProgramUtil.getPathedClassInProgram(ValuesUtil.getPath(val), p);
        p1 := Absyn.PROGRAM({absynClass},Absyn.TOP());
        /* Don't consider packages for FindInText search */
        false := Interactive.isPackage(ValuesUtil.getPath(val), inProgram);
        str := Dump.unparseStr(p1, false);
        position := System.stringFind(System.tolower(str), System.tolower(str1));
        true := (position > -1);
        valsList := searchClassNames(xs, str1, true, p);
      then
        val::valsList;
    case ((val as Values.CODE(_)) :: xs, str1, b, p)
      algorithm
        str := ValuesDump.valString(val);
        position := System.stringFind(System.tolower(str), System.tolower(str1));
        true := (position > -1);
        valsList := searchClassNames(xs, str1, b, p);
      then
        val::valsList;
    case ((_ :: xs), str1, b, p)
      algorithm
        valsList := searchClassNames(xs, str1, b, p);
      then
        valsList;
    case ({}, _, _, _) then {};
  end matchcontinue;
end searchClassNames;

protected function makeUsesArray
  input tuple<Absyn.Path,String,list<String>,Boolean> inTpl;
  output Values.Value v;
algorithm
  v := match inTpl
    local
      Absyn.Path p;
      String pstr,ver;
    case (p,_,{ver},_)
      algorithm
        pstr := AbsynUtil.pathString(p);
      then ValuesMake.makeArray({Values.STRING(pstr),Values.STRING(ver)});
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{"makeUsesArray failed"});
      then fail();
  end match;
end makeUsesArray;

protected function saveTotalModel
  input String filename;
  input Absyn.Path classpath;
  input SCodeUtil.AnnotationFilter keepAnnotations;
  input Boolean stripComments;
  input Boolean obfuscate;
  input Boolean previous = false "Use previousGetTotalModel.";
protected
  String result, obfuscate_map;
algorithm
  if previous then
    (result, obfuscate_map) := previousGetTotalModel(classpath, keepAnnotations, stripComments, obfuscate);
  else
    (result, obfuscate_map) := getTotalModel(classpath, keepAnnotations, stripComments, obfuscate);
  end if;
  if obfuscate then
    System.writeFile(StringUtil.stripFileExtension(filename) + "_mapping.json", obfuscate_map);
  end if;
  System.writeFile(filename, result);
end saveTotalModel;

protected function getTotalModel
  input Absyn.Path classpath;
  input SCodeUtil.AnnotationFilter keepAnnotations;
  input Boolean stripComments;
  input Boolean obfuscate;
  output String result;
  output String obfuscate_map;
protected
  SCode.Program scodeP;
  SCode.Element cls;
  SCode.Comment cmt;
  Boolean extendable;
algorithm
  loadProgram(classpath);
  (scodeP, cls) := getTotalProgramNF(classpath);
  SCode.CLASS(cmt = cmt) := cls;
  // A model can't extend a package or a function, those get no _total model.
  extendable := not (SCodeUtil.isPackage(cls) or SCodeUtil.isFunction(cls));
  scodeP := SCodeUtil.removeBuiltinsFromTopScope(scodeP);
  (result, obfuscate_map) := totalModelString(scodeP, classpath, cmt, extendable,
    keepAnnotations, stripComments, obfuscate);
end getTotalModel;

protected function totalModelString
  "Prints a total program, followed by a className_total model that extends
   the class if extendable is true."
  input SCode.Program program;
  input Absyn.Path classPath;
  input SCode.Comment comment;
  input Boolean extendable;
  input SCodeUtil.AnnotationFilter keepAnnotations;
  input Boolean stripComments;
  input Boolean obfuscate;
  output String result;
  output String obfuscateMap = "";
protected
  SCode.Program prog = program;
  SCode.Comment cmt = comment;
  Absyn.Path cls_path = classPath;
  String name, cmt_str, ann_str;
  SourceInfo info;
algorithm
  if keepAnnotations == SCodeUtil.AnnotationFilter.NONE then
    (name, info) := firstExternalAnnotation(prog);
    if not stringEmpty(name) then
      Error.addSourceMessage(Error.TOTAL_MODEL_EXTERNAL_ANNOTATIONS_REMOVED, {name}, info);
    end if;
  end if;

  if keepAnnotations <> SCodeUtil.AnnotationFilter.ALL or stripComments then
    prog := SCodeUtil.stripCommentsFromProgram(prog, keepAnnotations, stripComments);
    cmt := SCodeUtil.stripCommentsFromComment(cmt, keepAnnotations, stripComments);
  end if;

  if obfuscate then
    (prog, cls_path, cmt, obfuscateMap) := Obfuscate.obfuscateProgram(prog, cls_path, cmt);
  end if;

  result := SCodeDump.programStr(prog, SCodeDump.defaultOptions);

  if extendable then
    name := AbsynUtil.pathLastIdent(cls_path) + "_total";
    cmt_str := SCodeDump.printCommentStr(cmt);
    cmt_str := if stringEmpty(cmt_str) then "" else " " + cmt_str;
    ann_str := SCodeDump.printAnnotationStr(cmt, SCodeDump.defaultOptions);
    ann_str := if stringEmpty(ann_str) then "" else ann_str + ";\n";
    result := result + "\nmodel " + name + cmt_str + "\n  extends " + AbsynUtil.pathString(cls_path) + ";\n" + ann_str + "end " + name + ";\n";
  end if;
end totalModelString;

protected function firstExternalAnnotation
  "Returns the name and location of the first external function with an
   annotation. The name is empty if there is none."
  input list<SCode.Element> elements;
  input String scope = "";
  output String name = "";
  output SourceInfo info = Absyn.dummyInfo;
protected
  String cls_name;
  SourceInfo cls_info;
  list<SCode.Element> el;
algorithm
  for e in elements loop
    (name, info) := match e
      case SCode.CLASS(name = cls_name, info = cls_info, classDef = SCode.PARTS(externalDecl = SOME(SCode.EXTERNALDECL(annotation_ = SOME(_)))))
        then (scope + cls_name, cls_info);
      case SCode.CLASS(name = cls_name, classDef = SCode.PARTS(elementLst = el))
        then firstExternalAnnotation(el, scope + cls_name + ".");
      case SCode.CLASS(name = cls_name, classDef = SCode.CLASS_EXTENDS(composition = SCode.PARTS(elementLst = el)))
        then firstExternalAnnotation(el, scope + cls_name + ".");
      else ("", info);
    end match;

    if not stringEmpty(name) then
      return;
    end if;
  end for;
end firstExternalAnnotation;

protected function annotationFilter
  "Converts an OpenModelica.Scripting.AnnotationFilter literal, given by its index."
  input Integer index;
  output SCodeUtil.AnnotationFilter filter;
algorithm
  filter := match index
    case 1 then SCodeUtil.AnnotationFilter.ALL;
    case 2 then SCodeUtil.AnnotationFilter.SIMULATION;
    else SCodeUtil.AnnotationFilter.NONE;
  end match;
end annotationFilter;

protected function previousGetTotalModel
  "The previous implementation of getTotalModel, which finds the used classes
   with NFSCodeFlatten. Kept for comparison by previous_saveTotalModel."
  input Absyn.Path classpath;
  input SCodeUtil.AnnotationFilter keepAnnotations;
  input Boolean stripComments;
  input Boolean obfuscate;
  output String result;
  output String obfuscate_map;
protected
  SCode.Program scodeP;
  NFSCodeEnv.Env env;
  SCode.Comment cmt;
algorithm
  loadProgram(classpath);
  scodeP := SymbolTable.getSCode();
  (scodeP, env) := NFSCodeFlatten.flattenClassInProgram(classpath, scodeP);
  (NFSCodeEnv.CLASS(cls=SCode.CLASS(cmt=cmt)),_,_) := NFSCodeLookup.lookupClassName(classpath, env, Absyn.dummyInfo);
  scodeP := SCodeUtil.removeBuiltinsFromTopScope(scodeP);
  (result, obfuscate_map) := totalModelString(scodeP, classpath, cmt, true,
    keepAnnotations, stripComments, obfuscate);
end previousGetTotalModel;

protected function getTotalProgramNF
  "Returns the loaded program reduced to the given class and what it uses. The
   class is kept whole, and the names in it, in every class declared in it and
   in everything they use are looked up with the new frontend to find what they
   use, without instantiating them. That also works for packages and for
   classes that can't be instantiated."
  input Absyn.Path classPath;
  output SCode.Program program;
  output SCode.Element cls "The class as saved.";
protected
  UnorderedSet<String> used;
  Boolean nf_inst;
  SCode.Program builtin_p, annotation_p;
algorithm
  cls := InteractiveUtil.getPathedSCodeElementInProgram(classPath, SymbolTable.getSCode());

  // Only the used elements are wanted from the lookups, not their messages.
  ErrorExt.setCheckpoint(getInstanceName());
  // The new frontend needs its own builtin classes, also with -d=nonewInst.
  nf_inst := FlagsUtil.set(Flags.SCODE_INST, true);

  try
    (_, builtin_p) := FBuiltin.getInitialFunctions();
    annotation_p := AbsynToSCode.translateAbsyn2SCode(
      InteractiveUtil.modelicaAnnotationProgram(Config.getAnnotationVersion()));
    used := NFUsedElements.collect(classPath :: getNestedClassPaths(cls, classPath),
      listAppend(builtin_p, SymbolTable.getSCode()), annotation_p);
  else
    used := UnorderedSet.new<String>(stringHashDjb2, stringEq);
  end try;

  FlagsUtil.set(Flags.SCODE_INST, nf_inst);
  ErrorExt.rollBack(getInstanceName());
  markElementUsed(cls, used);

  // Lookups may have loaded libraries, so fetch the program afterwards.
  program := SymbolTable.getSCode();
  program := filterUsedClasses(program, used, program);
  cls := InteractiveUtil.getPathedSCodeElementInProgram(classPath, program);
end getTotalProgramNF;

protected function getDefUseChains
  "Returns the def-use chains of the names in a class as JSON, or writes them
   to a file and returns its name."
  input Absyn.Path className "A class, or a component declared in a class.";
  input String fileName;
  input Absyn.Path scope "The class to look for the uses in, or AllLoadedClasses.";
  input Boolean prettyPrint;
  output String result;
protected
  Absyn.Path cls_path = className;
  list<Absyn.Path> paths = {};
  SCode.Program program;
  SCode.Element cls;
  list<NFUsedElements.Definition> defs;
  list<NFUsedElements.Use> uses, unresolved;
algorithm
  program := SymbolTable.getSCode();

  // A component gives the chain of the component, the class it's declared in is walked.
  try
    cls := InteractiveUtil.getPathedSCodeElementInProgram(className, program);
    if not SCodeUtil.elementIsClass(cls) then
      cls_path := AbsynUtil.stripLast(className);
    end if;
  else
    cls_path := AbsynUtil.stripLast(className);
  end try;

  paths := scopeClassPaths(scope, program);

  if not isAllLoadedClasses(scope) and not AbsynUtil.pathPrefixOf(scope, cls_path) then
    try
      cls := InteractiveUtil.getPathedSCodeElementInProgram(cls_path, program);
      paths := getNestedClassPaths(cls, cls_path, cls_path :: paths);
    else
    end try;
  end if;

  (defs, uses, unresolved) := collectDefUse(paths, program);
  result := NFDefUseChains.toJSON(AbsynUtil.pathString(className), defs, uses, unresolved,
    if isAllLoadedClasses(scope) then "" else AbsynUtil.pathString(scope), prettyPrint);

  if not stringEmpty(fileName) then
    System.writeFile(fileName, result);
    result := fileName;
  end if;
end getDefUseChains;

protected function getClassDiagram
  "Returns a UML class diagram of a class, see NFClassDiagram, or writes it to a
   file and returns its name."
  input Absyn.Path className;
  input String fileName;
  input String format;
  input Integer depth;
  input list<String> exclude;
  input Boolean showModifiers;
  output String result = "";
protected
  SCode.Program program, builtin_p, annotation_p;
  Boolean nf_inst;
algorithm
  if format <> "plantuml" and format <> "mermaid" and format <> "drawio" then
    Error.addCompilerError("getClassDiagram: unknown format " + format + ", expected plantuml, mermaid or drawio.");
    return;
  end if;

  program := SymbolTable.getSCode();

  try
    _ := InteractiveUtil.getPathedSCodeElementInProgram(className, program);
  else
    Error.addMessage(Error.LOOKUP_ERROR, {AbsynUtil.pathString(className), "<TOP>"});
    return;
  end try;

  // Only the uses are wanted from the lookups, not their messages, see collectDefUse.
  ErrorExt.setCheckpoint(getInstanceName());
  nf_inst := FlagsUtil.set(Flags.SCODE_INST, true);

  try
    (_, builtin_p) := FBuiltin.getInitialFunctions();
    annotation_p := AbsynToSCode.translateAbsyn2SCode(
      InteractiveUtil.modelicaAnnotationProgram(Config.getAnnotationVersion()));
    result := NFClassDiagram.generate(className, listAppend(builtin_p, program), annotation_p,
      format, depth, exclude, showModifiers);
  else
  end try;

  FlagsUtil.set(Flags.SCODE_INST, nf_inst);
  ErrorExt.rollBack(getInstanceName());

  if not stringEmpty(fileName) and not stringEmpty(result) then
    System.writeFile(fileName, result);
    result := fileName;
  end if;
end getClassDiagram;

protected function getDependencyGraph
  "Returns the classes in a scope, the hashes of their source and the classes
   they use as JSON, or writes it to a file and returns its name."
  input Absyn.Path scope "A class, or AllLoadedClasses.";
  input String fileName;
  input Boolean prettyPrint;
  output String result;
protected
  SCode.Program program;
  list<NFUsedElements.Definition> defs;
  list<NFUsedElements.Use> uses;
algorithm
  program := SymbolTable.getSCode();
  (defs, uses, _) := collectDefUse(scopeClassPaths(scope, program), program);
  result := NFDefUseChains.dependencyGraphJSON(AbsynUtil.pathString(scope), defs, uses, prettyPrint);

  if not stringEmpty(fileName) then
    System.writeFile(fileName, result);
    result := fileName;
  end if;
end getDependencyGraph;

protected function getDefinitionAt
  "Returns the definition of the name at a position in a file as JSON."
  input String fileName;
  input Integer line;
  input Integer column;
  input Boolean prettyPrint;
  output String result;
protected
  SCode.Program program;
  Option<tuple<Absyn.Path, String>> found = NONE();
  Absyn.Path path;
  String file = fileName, real_path;
  list<NFUsedElements.Definition> defs = {};
  list<NFUsedElements.Use> uses = {};
algorithm
  program := SymbolTable.getSCode();
  real_path := System.realpath(fileName);

  for c in program loop
    found := findClassAt(c, Absyn.IDENT(SCodeUtil.elementName(c)), fileName, real_path, line, column, found);
  end for;

  // The names in the innermost class the position is in are looked up. The
  // classes it's in and their class extends and redeclared classes are also
  // walked, since those replace what the names are looked up through.
  if isSome(found) then
    SOME((path, file)) := found;
    (defs, uses, _) := collectDefUse(path :: enclosingReplacingClasses(path, program), program);
  end if;

  result := NFDefUseChains.definitionAtJSON(file, line, column, defs, uses, prettyPrint);
end getDefinitionAt;

protected function enclosingReplacingClasses
  "Returns the classes a class is in and the class extends and redeclared
   classes declared in them, outermost first."
  input Absyn.Path path;
  input SCode.Program program;
  output list<Absyn.Path> paths = {};
protected
  Absyn.Path p = path;
  SCode.Element cls;
algorithm
  while AbsynUtil.pathIsQual(p) loop
    p := AbsynUtil.stripLast(p);

    try
      cls := InteractiveUtil.getPathedSCodeElementInProgram(p, program);

      for e in SCodeUtil.getClassElements(cls) loop
        if SCodeUtil.elementIsClass(e) and (SCodeUtil.isClassExtends(e) or SCodeUtil.isElementRedeclare(e)) then
          paths := AbsynUtil.suffixPath(p, SCodeUtil.elementName(e)) :: paths;
        end if;
      end for;

      paths := p :: paths;
    else
    end try;
  end while;
end enclosingReplacingClasses;

protected function findClassAt
  "Finds the innermost class declared in a file that a position is in, and the
   name of the file as the class has it."
  input SCode.Element element;
  input Absyn.Path path;
  input String fileName;
  input String realPath "fileName with a full path.";
  input Integer line;
  input Integer column;
  input output Option<tuple<Absyn.Path, String>> found;
protected
  SourceInfo info;
algorithm
  if not SCodeUtil.elementIsClass(element) then
    return;
  end if;

  info := SCodeUtil.elementInfo(element);

  if (info.fileName == fileName or info.fileName == realPath) and
     (line > info.lineNumberStart or (line == info.lineNumberStart and column >= info.columnNumberStart)) and
     (line < info.lineNumberEnd or (line == info.lineNumberEnd and column <= info.columnNumberEnd)) then
    found := SOME((path, info.fileName));
  end if;

  // A class in a file of its own is declared in a class in another file.
  for e in SCodeUtil.getClassElements(element) loop
    if SCodeUtil.elementIsClass(e) then
      found := findClassAt(e, AbsynUtil.suffixPath(path, SCodeUtil.elementName(e)),
        fileName, realPath, line, column, found);
    end if;
  end for;
end findClassAt;

protected function isAllLoadedClasses
  input Absyn.Path path;
  output Boolean res = AbsynUtil.pathEqual(path, Absyn.Path.IDENT("AllLoadedClasses"));
end isAllLoadedClasses;

protected function scopeClassPaths
  "Returns the paths of a class and all classes declared in it, or of all
   loaded classes."
  input Absyn.Path scope;
  input SCode.Program program;
  output list<Absyn.Path> paths = {};
protected
  SCode.Element cls;
algorithm
  if isAllLoadedClasses(scope) then
    for c in program loop
      if SCodeUtil.elementIsClass(c) and SCodeUtil.elementName(c) <> "OpenModelica" then
        paths := getNestedClassPaths(c, Absyn.IDENT(SCodeUtil.elementName(c)),
          Absyn.IDENT(SCodeUtil.elementName(c)) :: paths);
      end if;
    end for;
  else
    try
      cls := InteractiveUtil.getPathedSCodeElementInProgram(scope, program);
      paths := getNestedClassPaths(cls, scope, {scope});
    else
    end try;
  end if;
end scopeClassPaths;

public function collectDefUse
  "Walks the given classes and returns the definitions and uses of the names in
   them, see NFUsedElements.collectUses."
  input list<Absyn.Path> paths "In reverse order.";
  input SCode.Program program;
  output list<NFUsedElements.Definition> defs = {};
  output list<NFUsedElements.Use> uses = {};
  output list<NFUsedElements.Use> unresolved = {};
protected
  SCode.Program builtin_p, annotation_p;
  Boolean nf_inst;
  list<String> lookup_differences = {};
algorithm
  // Only the uses are wanted from the lookups, not their messages.
  ErrorExt.setCheckpoint(getInstanceName());
  // The new frontend needs its own builtin classes, also with -d=nonewInst.
  nf_inst := FlagsUtil.set(Flags.SCODE_INST, true);

  try
    (_, builtin_p) := FBuiltin.getInitialFunctions();
    annotation_p := AbsynToSCode.translateAbsyn2SCode(
      InteractiveUtil.modelicaAnnotationProgram(Config.getAnnotationVersion()));
    (defs, uses, unresolved, lookup_differences) := NFUsedElements.collectUses(listReverse(paths),
      listAppend(builtin_p, program), annotation_p);
  else
  end try;

  FlagsUtil.set(Flags.SCODE_INST, nf_inst);
  ErrorExt.rollBack(getInstanceName());

  // -d=checkUsedElementsLookup, after the rollback so that they're kept.
  for d in lookup_differences loop
    Error.addCompilerWarning("checkUsedElementsLookup: " + d);
  end for;
end collectDefUse;

protected function getNestedClassPaths
  "Returns the paths of all classes declared in a class, at any depth."
  input SCode.Element cls;
  input Absyn.Path clsPath;
  input output list<Absyn.Path> paths = {};
protected
  Absyn.Path path;
algorithm
  for e in SCodeUtil.getClassElements(cls) loop
    if SCodeUtil.elementIsClass(e) then
      path := AbsynUtil.suffixPath(clsPath, SCodeUtil.elementName(e));
      paths := getNestedClassPaths(e, path, path :: paths);
    end if;
  end for;
end getNestedClassPaths;

protected function markElementUsed
  "Adds an element and everything declared in it to the used set."
  input SCode.Element element;
  input UnorderedSet<String> used;
algorithm
  UnorderedSet.add(NFUsedElements.elementKey(element), used);

  if SCodeUtil.elementIsClass(element) then
    for e in SCodeUtil.getClassElements(element) loop
      if SCodeUtil.elementIsClass(e) or SCodeUtil.isComponent(e) then
        markElementUsed(e, used);
      end if;
    end for;
  end if;
end markElementUsed;

protected function filterUsedClasses
  "Removes the classes that aren't in the used set from a list of elements,
   also from the classes that are kept. Components are only removed from
   packages, where they are constants that may or may not be used."
  input list<SCode.Element> elements;
  input UnorderedSet<String> used;
  input SCode.Program program "The whole program, to resolve imports in.";
  input Boolean inPackage = false;
  output list<SCode.Element> outElements = {};
algorithm
  for e in elements loop
    if SCodeUtil.elementIsClass(e) then
      if UnorderedSet.contains(NFUsedElements.elementKey(e), used) then
        outElements := filterUsedNestedClasses(e, used, program) :: outElements;
      end if;
    elseif inPackage and SCodeUtil.isComponent(e) then
      if UnorderedSet.contains(NFUsedElements.elementKey(e), used) then
        outElements := e :: outElements;
      end if;
    elseif not isUnusedImport(e, used, program) then
      outElements := e :: outElements;
    end if;
  end for;

  outElements := listReverse(outElements);
end filterUsedClasses;

protected function filterUsedNestedClasses
  input output SCode.Element cls;
  input UnorderedSet<String> used;
  input SCode.Program program;
algorithm
  () := match cls
    case SCode.CLASS()
      algorithm
        cls.classDef := filterUsedClassDef(cls.classDef, used, program, SCodeUtil.isPackage(cls));
      then
        ();

    else ();
  end match;
end filterUsedNestedClasses;

protected function filterUsedClassDef
  input output SCode.ClassDef classDef;
  input UnorderedSet<String> used;
  input SCode.Program program;
  input Boolean inPackage;
algorithm
  () := match classDef
    case SCode.PARTS()
      algorithm
        classDef.elementLst := filterUsedClasses(classDef.elementLst, used, program, inPackage);
      then
        ();

    case SCode.CLASS_EXTENDS()
      algorithm
        classDef.composition := filterUsedClassDef(classDef.composition, used, program, inPackage);
      then
        ();

    else ();
  end match;
end filterUsedClassDef;

protected function isUnusedImport
  "Returns true for an import of a single element that is declared in the
   program but wasn't used. Imports are only resolved when a name is looked up
   through them, so the import of a used element has recorded it."
  input SCode.Element element;
  input UnorderedSet<String> used;
  input SCode.Program program;
  output Boolean unused;
protected
  Absyn.Path path;
algorithm
  unused := match element
    case SCode.IMPORT(imp = Absyn.Import.NAMED_IMPORT(path = path))
      then isUnusedElementPath(path, used, program);
    case SCode.IMPORT(imp = Absyn.Import.QUAL_IMPORT(path = path))
      then isUnusedElementPath(path, used, program);
    else false;
  end match;
end isUnusedImport;

protected function isUnusedElementPath
  input Absyn.Path path;
  input UnorderedSet<String> used;
  input SCode.Program program;
  output Boolean unused;
algorithm
  try
    unused := not UnorderedSet.contains(NFUsedElements.elementKey(
      InteractiveUtil.getPathedSCodeElementInProgram(path, program)), used);
  else
    // Not declared where the path points, e.g. inherited. Keep the import.
    unused := false;
  end try;
end isUnusedElementPath;

protected function saveTotalModelDebug
  input String filename;
  input Absyn.Path classPath;
  input SCodeUtil.AnnotationFilter keepAnnotations;
  input Boolean stripComments;
  input Boolean obfuscate;
protected
  SCode.Program prog;
  String str;
  Option<SCode.Comment> ocmt;
  SCode.Comment cmt;
algorithm
  loadProgram(classPath);
  prog := SymbolTable.getSCode();
  prog := TotalModelDebug.getTotalModel(prog, classPath);
  prog := SCodeUtil.removeBuiltinsFromTopScope(prog);
  ocmt := SCodeUtil.getElementComment(InteractiveUtil.getPathedSCodeElementInProgram(classPath, prog));
  cmt := if isSome(ocmt) then Util.getOption(ocmt) else SCode.noComment;
  str := totalModelString(prog, classPath, cmt, true, keepAnnotations, stripComments, obfuscate);
  System.writeFile(filename, str);
end saveTotalModelDebug;

protected function getDymolaStateAnnotation
  "Returns the __Dymola_state annotation of a class.
  This is annotated with the annotation:
  annotation (__Dymola_state=true); in the class definition"
  input Absyn.Path className;
  input Absyn.Program p;
  output Boolean isState;
algorithm
  isState := match p
    local
      String stateStr;
    case _
      algorithm
        stateStr := ProgramUtil.getNamedAnnotationExp(className, p, Absyn.IDENT("__Dymola_state"), SOME("false"), getDymolaStateAnnotationModStr);
      then
        stringEq(stateStr, "true");
  end match;
end getDymolaStateAnnotation;

protected function getDymolaStateAnnotationModStr
  "Extractor function for getDymolaStateAnnotation"
  input Option<Absyn.Modification> mod;
  output String stateStr;
algorithm
  stateStr := matchcontinue mod
    local Absyn.Exp e;

    case SOME(Absyn.CLASSMOD(eqMod = Absyn.EQMOD(exp=e)))
      algorithm
        stateStr := Dump.printExpStr(e);
      then
        stateStr;

    else "false";

  end matchcontinue;
end getDymolaStateAnnotationModStr;

protected function getClassInformation
"author: PA
  Returns all the possible class information.
  changed by adrpo 2006-02-24 (latest 2006-03-14) to return more info and in a different format:
  {\"restriction\",\"comment\",\"filename.mo\",{bool,bool,bool},{\"readonly|writable\",int,int,int,int}}
  if you like more named attributes, use getClassAttributes API which uses get_class_attributes function
  change by sjoelund.se 2014-11-14 to actually be sane. Using the typed API.
  "
  input Absyn.Path path;
  input Absyn.Program p;
  output Values.Value res_1;
protected
  String name,file,res,cmt,version,preferredView,access,versionDate,versionBuild,dateModified,revisionId;
  String lastIdent;
  Boolean partialPrefix,finalPrefix,encapsulatedPrefix,isReadOnly,isProtectedClass,isDocClass,isState;
  Absyn.Restriction restr;
  Absyn.ClassDef cdef;
  Integer sl,sc,el,ec;
  Absyn.Path classPath;
algorithm
  Absyn.CLASS(name,partialPrefix,finalPrefix,encapsulatedPrefix,restr,cdef,_,_,_,SOURCEINFO(file,isReadOnly,sl,sc,el,ec,_)) := ProgramUtil.getPathedClassInProgram(path, p);
  res := Dump.unparseRestrictionStr(restr);
  cmt := getClassDefComment(cdef);
  file := Testsuite.friendly(file);
  if AbsynUtil.pathIsIdent(AbsynUtil.makeNotFullyQualified(path)) then
    isProtectedClass := false;
  else
    lastIdent := AbsynUtil.pathLastIdent(AbsynUtil.makeNotFullyQualified(path));
    classPath := AbsynUtil.stripLast(path);
    isProtectedClass := Interactive.isProtectedClass(classPath, lastIdent, p);
  end if;
  isDocClass := Interactive.getDocumentationClassAnnotation(path, p);
  version := CevalScript.getPackageVersion(path, p);
  preferredView := Interactive.getStringNamedAnnotation(path, p, Absyn.IDENT("preferredView"));
  isState := getDymolaStateAnnotation(path, p);
  access := Interactive.getAccessAnnotation(path, p);
  versionDate := Interactive.getStringNamedAnnotation(path, p, Absyn.IDENT("versionDate"));
  versionBuild := Interactive.getIntegerNamedAnnotation(path, p, Absyn.IDENT("versionBuild"));
  dateModified := Interactive.getStringNamedAnnotation(path, p, Absyn.IDENT("dateModified"));
  revisionId := Interactive.getStringNamedAnnotation(path, p, Absyn.IDENT("revisionId"));
  res_1 := Values.TUPLE({
    Values.STRING(res),
    Values.STRING(cmt),
    Values.BOOL(partialPrefix),
    Values.BOOL(finalPrefix),
    Values.BOOL(encapsulatedPrefix),
    Values.STRING(file),
    Values.BOOL(isReadOnly),
    Values.INTEGER(sl),
    Values.INTEGER(sc),
    Values.INTEGER(el),
    Values.INTEGER(ec),
    getClassDimensions(cdef),
    Values.BOOL(isProtectedClass),
    Values.BOOL(isDocClass),
    Values.STRING(version),
    Values.STRING(preferredView),
    Values.BOOL(isState),
    Values.STRING(access),
    Values.STRING(versionDate),
    Values.STRING(versionBuild),
    Values.STRING(dateModified),
    Values.STRING(revisionId)
  });
end getClassInformation;

function getClassDimensions
"return the dimensions of a class
 as vector of dimension sizes in a string.
 Note: A class can only have dimensions if it is a short class definition."
  input Absyn.ClassDef cdef;
  output Values.Value v;
algorithm
  v := match cdef
    local
      Absyn.ArrayDim ad;
    case Absyn.DERIVED(typeSpec=Absyn.TPATH(arrayDim=SOME(ad)))
      then ValuesMake.makeArray(list(Values.STRING(Dump.printSubscriptStr(d)) for d in ad));
    else ValuesMake.makeArray({});
  end match;
end getClassDimensions;

function getClassElementComment
  "Returns the comment on a class element."
  input Absyn.Element element;
  output String commentStr;
protected
  Absyn.Class cls;
algorithm
  commentStr := match element
    case Absyn.Element.ELEMENT(specification = Absyn.ElementSpec.CLASSDEF(class_ = cls))
      algorithm
        // The comment can go either before and/or after the constrainedby clause,
        // the one after has higher priority.
        commentStr := InteractiveUtil.getConstrainingClassComment(element.constrainClass);

        if stringEmpty(commentStr) then
          commentStr := getClassDefComment(cls.body);
        end if;
      then
        commentStr;

    else "";
  end match;
end getClassElementComment;

function getClassDefComment "Returns the class comment of a Absyn.ClassDef"
  input Absyn.ClassDef inClassDef;
  output String outString;
algorithm
  outString:=
  match inClassDef
    local
      String str;
      Option<Absyn.Comment> cmt;
    case Absyn.PARTS(comment = SOME(str)) then str;
    case Absyn.DERIVED(comment = cmt)
      then Interactive.getStringComment(cmt);
    case Absyn.ENUMERATION(comment = cmt)
      then Interactive.getStringComment(cmt);
    case Absyn.ENUMERATION(comment = cmt)
      then Interactive.getStringComment(cmt);
    case Absyn.OVERLOAD(comment = cmt)
      then Interactive.getStringComment(cmt);
    case Absyn.CLASS_EXTENDS(comment = SOME(str)) then str;
    else "";
  end match;
end getClassDefComment;

protected function getAnnotationInEquation
  "This function takes an `EquationItem\' and returns a comma separated
  string of values  from the flat record of an equation annotation that
  is found in the `EquationItem\'."
  input Absyn.EquationItem inEquationItem;
  input Absyn.Program program;
  input Absyn.Path classPath;
  output String outString;
algorithm
  outString := match inEquationItem
    local
      String annotationStr;
      list<String> annotationList;
      list<Absyn.ElementArg> annotations;

    case Absyn.EQUATIONITEM(comment = SOME(Absyn.COMMENT(SOME(Absyn.ANNOTATION(annotations)),_)))
      algorithm
        annotationList := NFApi.evaluateAnnotationRecords(program, classPath, annotations);
        annotationStr := stringDelimitList(annotationList, ", ");
      then
        annotationStr;
    case Absyn.EQUATIONITEM(comment = NONE())
      then
        "";
  end match;
end getAnnotationInEquation;

protected function getTransitions
  input Absyn.Path path;
  input Absyn.Program p;
  output Values.Value res;
protected
  list<list<String>> transitions;
  Absyn.Class cdef;
algorithm
  cdef := ProgramUtil.getPathedClassInProgram(path, p);
  transitions := listReverse(getTransitionsInClass(cdef, p, path));
  res := ValuesMake.makeArray(List.map(transitions, ValuesMake.makeStringArray));
end getTransitions;

protected function getTransitionsInClass
  "Gets the list of transitions in a class."
  input Absyn.Class inClass;
  input Absyn.Program program;
  input Absyn.Path classPath;
  output list<list<String>> outTransitions;
algorithm
  outTransitions := match inClass
    local
      list<list<String>> transitions;
      list<Absyn.ClassPart> parts;

    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      algorithm
        transitions := getTransitionsInClassParts(parts, program, classPath);
      then
        transitions;

    // handle also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      algorithm
        transitions := getTransitionsInClassParts(parts, program, classPath);
      then
        transitions;

    case Absyn.CLASS(body = Absyn.DERIVED()) then {};

  end match;
end getTransitionsInClass;

protected function getTransitionsInClassParts
  "Helper function for getTransitionsInClass."
  input list<Absyn.ClassPart> inAbsynClassPartLst;
  input Absyn.Program program;
  input Absyn.Path classPath;
  output list<list<String>> outTransitions;
algorithm
  outTransitions := matchcontinue inAbsynClassPartLst
    local
      list<list<String>> transitions1, transitions2;
      list<Absyn.EquationItem> eqlist;
      list<Absyn.ClassPart> xs;

    case Absyn.EQUATIONS(contents = eqlist) :: xs
      algorithm
        transitions1 := getTransitionsInEquations(eqlist, {}, program, classPath);
        transitions2 := getTransitionsInClassParts(xs, program, classPath);
      then
        listAppend(transitions1, transitions2);

    case _ :: xs
      algorithm
        transitions1 := getTransitionsInClassParts(xs, program, classPath);
      then
        transitions1;

    case {}
      then {};

  end matchcontinue;
end getTransitionsInClassParts;

protected function getTransitionsInEquations
  "Helper function for getTransitionsInClass."
  input list<Absyn.EquationItem> inAbsynEquationItemLst;
  input list<list<String>> inTransitions;
  input Absyn.Program program;
  input Absyn.Path classPath;
  output list<list<String>> outTransitions;
algorithm
  outTransitions := match (inAbsynEquationItemLst, inTransitions)
    local
      list<list<String>> transitions;
      list<String> transition;
      Absyn.EquationItem eqItem;
      Absyn.Equation eq;
      list<Absyn.EquationItem> xs;

    case (((eqItem as Absyn.EQUATIONITEM(equation_ = eq as Absyn.EQ_NORETCALL(functionName = Absyn.CREF_IDENT(name = "transition")))) :: xs),transitions)
      algorithm
        transition := getTransitionInEquation(eq);
        transition := List.insert(transition, listLength(transition) + 1, getAnnotationInEquation(eqItem, program, classPath));
        transitions := listAppend({transition}, transitions);
      then
        getTransitionsInEquations(xs, transitions, program, classPath);

    case ((_ :: xs), _)
      then
        getTransitionsInEquations(xs, inTransitions, program, classPath);

    case ({}, _)
      then
        inTransitions;

  end match;
end getTransitionsInEquations;

protected function getTransitionInEquation
  "Transition is a Absyn.EQ_NORETCALL.
  So we read the function arguments and named arguments.
  This function should always return a list with 7 values."
  input Absyn.Equation inEquation;
  output list<String> outTransition;
algorithm
  outTransition := match inEquation
    local
      list<Absyn.Exp> expArgs;
      list<Absyn.NamedArg> namedArgs;
      list<String> transition;

    case Absyn.EQ_NORETCALL(functionArgs = Absyn.FUNCTIONARGS(args = expArgs, argNames = namedArgs))
      algorithm
        transition := List.map(expArgs, Dump.printExpStr);
        // if we have named args then give them preference
        transition := Interactive.addOrUpdateNamedArg(namedArgs, "immediate", "true", transition, 4);
        transition := Interactive.addOrUpdateNamedArg(namedArgs, "reset", "true", transition, 5);
        transition := Interactive.addOrUpdateNamedArg(namedArgs, "synchronize", "false", transition, 6);
        transition := Interactive.addOrUpdateNamedArg(namedArgs, "priority", "1", transition, 7);
      then
        transition;

    else {"", "", "", "true", "true", "false", "1"};

  end match;
end getTransitionInEquation;

protected function getInitialStates
  input Absyn.Path path;
  input Absyn.Program p;
  output Values.Value res;
protected
  list<list<String>> initialStates;
  Absyn.Class cdef;
algorithm
  cdef := ProgramUtil.getPathedClassInProgram(path, p);
  initialStates := listReverse(getInitialStatesInClass(cdef, p, path));
  res := ValuesMake.makeArray(List.map(initialStates, ValuesMake.makeStringArray));
end getInitialStates;

protected function getInitialStatesInClass
  "Gets the list of initial states in a class."
  input Absyn.Class inClass;
  input Absyn.Program program;
  input Absyn.Path classPath;
  output list<list<String>> outInitialStates;
algorithm
  outInitialStates := match inClass
    local
      list<list<String>> initialStates;
      list<Absyn.ClassPart> parts;

    case Absyn.CLASS(body = Absyn.PARTS(classParts = parts))
      algorithm
        initialStates := getInitialStatesInClassParts(parts, program, classPath);
      then
        initialStates;

    // handle also the case model extends X end X;
    case Absyn.CLASS(body = Absyn.CLASS_EXTENDS(parts = parts))
      algorithm
        initialStates := getInitialStatesInClassParts(parts, program, classPath);
      then
        initialStates;

    case Absyn.CLASS(body = Absyn.DERIVED()) then {};

  end match;
end getInitialStatesInClass;

protected function getInitialStatesInClassParts
  "Helper function for getInitialStatesInClass."
  input list<Absyn.ClassPart> inAbsynClassPartLst;
  input Absyn.Program program;
  input Absyn.Path classPath;
  output list<list<String>> outInitialStates;
algorithm
  outInitialStates := matchcontinue inAbsynClassPartLst
    local
      list<list<String>> initialStates1, initialStates2;
      list<Absyn.EquationItem> eqlist;
      list<Absyn.ClassPart> xs;

    case Absyn.EQUATIONS(contents = eqlist) :: xs
      algorithm
        initialStates1 := getInitialStatesInEquations(eqlist, {}, program, classPath);
        initialStates2 := getInitialStatesInClassParts(xs, program, classPath);
      then
        listAppend(initialStates1, initialStates2);

    case _ :: xs
      algorithm
        initialStates1 := getInitialStatesInClassParts(xs, program, classPath);
      then
        initialStates1;

    case {}
      then {};

  end matchcontinue;
end getInitialStatesInClassParts;

protected function getInitialStatesInEquations
  "Helper function for getInitialStatesInClass."
  input list<Absyn.EquationItem> inAbsynEquationItemLst;
  input list<list<String>> inInitialStates;
  input Absyn.Program program;
  input Absyn.Path classPath;
  output list<list<String>> outInitialStates;
algorithm
  outInitialStates := match (inAbsynEquationItemLst, inInitialStates)
    local
      list<list<String>> initialStates;
      list<String> initialState;
      Absyn.EquationItem eqItem;
      Absyn.Equation eq;
      list<Absyn.EquationItem> xs;

    case (((eqItem as Absyn.EQUATIONITEM(equation_ = eq as Absyn.EQ_NORETCALL(functionName = Absyn.CREF_IDENT(name = "initialState")))) :: xs),initialStates)
      algorithm
        initialState := getInitialStateInEquation(eq);
        initialState := List.insert(initialState, listLength(initialState) + 1, getAnnotationInEquation(eqItem, program, classPath));
        initialStates := listAppend({initialState}, initialStates);
      then
        getInitialStatesInEquations(xs, initialStates, program, classPath);

    case ((_ :: xs), _)
      then
        getInitialStatesInEquations(xs, inInitialStates, program, classPath);

    case ({}, _)
      then
        inInitialStates;

  end match;
end getInitialStatesInEquations;

protected function getInitialStateInEquation
  "Initial state is a Absyn.EQ_NORETCALL.
  So we read the function arguments and named arguments.
  This function should always return a list with 1 value."
  input Absyn.Equation inEquation;
  output list<String> outInitialState;
algorithm
  outInitialState := match inEquation
    local
      list<Absyn.Exp> expArgs;
      list<String> initialState;

    case Absyn.EQ_NORETCALL(functionArgs = Absyn.FUNCTIONARGS(args = expArgs))
      algorithm
        initialState := List.map(expArgs, Dump.printExpStr);
      then
        initialState;

    else {""};

  end match;
end getInitialStateInEquation;

protected function addInitialState
"Adds an initial state to the model, i.e., initialState(state1)"
  input Absyn.Path inPath;
  input String state;
  input list<Absyn.NamedArg> inAbsynNamedArgLst;
  input Absyn.Program inProgram;
  output Boolean b;
  output Absyn.Program outProgram;
algorithm
  (b, outProgram) := addInitialStateWithAnnotation(inPath, state, InteractiveUtil.annotationListToAbsyn(inAbsynNamedArgLst), inProgram);
end addInitialState;

protected function addInitialStateWithAnnotation
"Adds an initial state to the model, i.e., initialState(state1)"
  input Absyn.Path inPath;
  input String state;
  input Absyn.Annotation inAnnotation;
  input Absyn.Program inProgram;
  output Boolean b;
  output Absyn.Program outProgram = inProgram;
protected
  Absyn.Path package_;
  Absyn.Class cdef, newcdef;
  Option<Absyn.Comment> cmt;
algorithm
  try
    cdef := ProgramUtil.getPathedClassInProgram(inPath, inProgram);
    cmt := SOME(Absyn.COMMENT(SOME(inAnnotation), NONE()));
    newcdef := InteractiveUtil.addToEquation(cdef, Absyn.EQUATIONITEM(Absyn.EQ_NORETCALL(Absyn.CREF_IDENT("initialState", {}),
                            Absyn.FUNCTIONARGS({Absyn.CREF(Absyn.CREF_IDENT(state, {}))}, {})), cmt, Absyn.dummyInfo));
    if AbsynUtil.pathIsIdent(AbsynUtil.makeNotFullyQualified(inPath)) then
      outProgram := ProgramUtil.updateProgram(Absyn.PROGRAM({newcdef},inProgram.within_), inProgram);
    else
      package_ := AbsynUtil.stripLast(inPath);
      outProgram := ProgramUtil.updateProgram(Absyn.PROGRAM({newcdef},Absyn.WITHIN(package_)), inProgram);
    end if;
    b := true;
  else
    b := false;
  end try;
end addInitialStateWithAnnotation;

protected function deleteInitialState
"Delete the initial state initialState(c1) from a model."
  input Absyn.Path inPath;
  input String state;
  input Absyn.Program inProgram;
  output Boolean b;
  output Absyn.Program outProgram;
algorithm
  (b,outProgram) := matchcontinue (inPath, state, inProgram)
    local
      Absyn.Path modelpath, modelwithin;
      Absyn.Class cdef, newcdef;
      Absyn.Program newp, p;
      String state_;

    case (modelpath, state_, (p as Absyn.PROGRAM()))
      algorithm
        cdef := ProgramUtil.getPathedClassInProgram(modelpath, p);
        newcdef := deleteInitialStateInClass(cdef, state_);
        if AbsynUtil.pathIsIdent(AbsynUtil.makeNotFullyQualified(modelpath)) then
          newp := ProgramUtil.updateProgram(Absyn.PROGRAM({newcdef}, Absyn.TOP()), p);
        else
          modelwithin := AbsynUtil.stripLast(modelpath);
          newp := ProgramUtil.updateProgram(Absyn.PROGRAM({newcdef}, Absyn.WITHIN(modelwithin)), p);
        end if;
      then
        (true, newp);
    case (_,_,(p as Absyn.PROGRAM())) then (false, p);
  end matchcontinue;
end deleteInitialState;

protected function deleteInitialStateInClass
"Helper function to deleteInitialState."
  input Absyn.Class inClass;
  input String state;
  output Absyn.Class outClass;
algorithm
  outClass := match inClass
    local
      list<Absyn.EquationItem> eqlst,eqlst_1;
      list<Absyn.ClassPart> parts2,parts;
      String bcname;
      Option<String> cmt;
      list<Absyn.ElementArg> modif;
      list<String> typeVars;
      list<Absyn.NamedArg> classAttrs;
      list<Absyn.Annotation> ann;
    /* a class with parts */
    case outClass as Absyn.CLASS(
                      body = Absyn.PARTS(typeVars = typeVars,classAttrs = classAttrs,classParts = parts,ann=ann,comment = cmt))
      algorithm
        eqlst := InteractiveUtil.getEquationList(parts);
        eqlst_1 := deleteInitialStateInEqlist(eqlst, state);
        parts2 := InteractiveUtil.replaceEquationList(parts, eqlst_1);
        outClass.body := Absyn.PARTS(typeVars,classAttrs,parts2,ann,cmt);
      then outClass;
    /* an extended class with parts: model extends M end M;  */
    case outClass as Absyn.CLASS(
                      body = Absyn.CLASS_EXTENDS(baseClassName = bcname,modifications=modif,parts = parts,ann = ann,comment = cmt))
      algorithm
        eqlst := InteractiveUtil.getEquationList(parts);
        eqlst_1 := deleteInitialStateInEqlist(eqlst, state);
        parts2 := InteractiveUtil.replaceEquationList(parts, eqlst_1);
        outClass.body := Absyn.CLASS_EXTENDS(bcname,modif,cmt,parts2,ann);
      then outClass;
  end match;
end deleteInitialStateInClass;

protected function deleteInitialStateInEqlist
"Helper function to deleteInitialState."
  input list<Absyn.EquationItem> inEqs;
  input String state;
  output list<Absyn.EquationItem> outEqs;
protected
  function is_matching_initial_state
    input Absyn.EquationItem item;
    input String state;
    output Boolean isMatch;
  protected
    Absyn.ComponentRef name;
    list<Absyn.Exp> args;
  algorithm
    isMatch := match item
      case Absyn.EQUATIONITEM(equation_ = Absyn.EQ_NORETCALL(functionName = name, functionArgs = Absyn.FUNCTIONARGS(args = args)))
        guard AbsynUtil.crefEqual(name, Absyn.CREF_IDENT("initialState", {}))
        then not listEmpty(args) and state == Dump.printExpStr(listHead(args));
      else false;
    end match;
  end is_matching_initial_state;
algorithm
  outEqs := list(e for e guard not is_matching_initial_state(e, state) in inEqs);
end deleteInitialStateInEqlist;

function getComponentInfo
  input Absyn.Element comp;
  input Interactive.GraphicEnvCache inEnv;
  input Boolean isProtected;
  output list<Values.Value> vs;
algorithm
  vs := match comp
    local
      Absyn.Path p_1, p;
      String typename, inout_str, variability_str, dir_str, name, comment;
      Boolean r_1;
      Absyn.ElementAttributes attr;
      list<String> dims, dims1;
      Absyn.ArrayDim subs;
      Absyn.ElementSpec spec;

    case Absyn.ELEMENT(specification = spec as Absyn.COMPONENTS(attributes = attr,typeSpec = Absyn.TPATH(p, _)))
      algorithm
        typename := matchcontinue ()
          case ()
            algorithm
              (_, p_1) := Interactive.mkFullyQual(inEnv, p);
            then AbsynUtil.pathString(p_1);
          else AbsynUtil.pathString(p);
        end matchcontinue;
        vs := {};

        dims1 := list(Dump.printSubscriptStr(sub) for sub in attr.arrayDim);
        r_1 := Interactive.keywordReplaceable(comp.redeclareKeywords);
        inout_str := AbsynUtil.innerOuterStr(comp.innerOuter);
        variability_str := attrVariabilityStr(attr);
        dir_str := attrDirectionStr(attr);

        for ci in spec.components loop
          (name, comment) := getComponentitemsName(ci);

          Absyn.COMPONENTITEM(component=Absyn.COMPONENT(arrayDim=subs)) := ci;
          dims := listAppend(list(Dump.printSubscriptStr(sub) for sub in subs), dims1);

          vs := makeGetComponentsRecord(
            className = typename, name = name, comment = comment,
            isProtected=isProtected, isReplaceable=r_1, isFinal=comp.finalPrefix, innerOuter=inout_str, isFlow=attr.flowPrefix,
            isStream=attr.streamPrefix, variability=variability_str, inputOutput=dir_str, dimensions=dims) :: vs;
        end for;
      then vs;
  end match;
end getComponentInfo;

function makeGetComponentsRecord
  input String className;
  input String name;
  input String comment;
  input Boolean isProtected;
  input Boolean isFinal;
  input Boolean isFlow;
  input Boolean isStream;
  input Boolean isReplaceable;
  input String variability;
  input String innerOuter;
  input String inputOutput;
  input list<String> dimensions;
  output Values.Value v;
algorithm
  v := Values.RECORD(
    Absyn.QUALIFIED("OpenModelica", Absyn.QUALIFIED("Scripting", Absyn.QUALIFIED("getComponentsTest", Absyn.IDENT("Component")))),
    {
      Values.STRING(className),
      Values.STRING(name),
      Values.STRING(comment),
      Values.BOOL(isProtected),
      Values.BOOL(isFinal),
      Values.BOOL(isFlow),
      Values.BOOL(isStream),
      Values.BOOL(isReplaceable),
      Values.STRING(variability),
      Values.STRING(innerOuter),
      Values.STRING(inputOutput),
      ValuesMake.makeArray(list(Values.STRING(s) for s in dimensions))
    },
    {"className","name","comment","isProtected","isFinal","isFlow","isStream","isReplaceable","variability","innerOuter","inputOutput","dimensions"},
    -1
  );
end makeGetComponentsRecord;

function attrVariabilityStr
"Helper function to get_component_info,
  retrieve variability as a string."
  input Absyn.ElementAttributes inElementAttributes;
  output String outString;
algorithm
  outString:=
  match inElementAttributes
    case Absyn.ATTR(variability = Absyn.VAR()) then "";
    case Absyn.ATTR(variability = Absyn.DISCRETE()) then "discrete";
    case Absyn.ATTR(variability = Absyn.PARAM()) then "parameter";
    case Absyn.ATTR(variability = Absyn.CONST()) then "constant";
  end match;
end attrVariabilityStr;

function attrDirectionStr
"Helper function to get_component_info,
  retrieve direction as a string."
  input Absyn.ElementAttributes inElementAttributes;
  output String outString;
algorithm
  outString:=
  match inElementAttributes
    case Absyn.ATTR(direction = Absyn.INPUT()) then "input";
    case Absyn.ATTR(direction = Absyn.OUTPUT()) then "output";
    case Absyn.ATTR(direction = Absyn.BIDIR()) then "";
  end match;
end attrDirectionStr;

function getComponentitemsName
  " separated list of all component names and comments (if any)."
  input Absyn.ComponentItem ci;
  output String name;
  output String comment;
algorithm
  (name, comment) := match ci
    local
      String c1,s2;
    case Absyn.COMPONENTITEM(component = Absyn.COMPONENT(name = c1),comment = SOME(Absyn.COMMENT(_,SOME(s2))))
      then (c1, s2);
    case Absyn.COMPONENTITEM(component = Absyn.COMPONENT(name = c1),comment = SOME(Absyn.COMMENT(_,_)))
      then (c1, "");
    case Absyn.COMPONENTITEM(component = Absyn.COMPONENT(name = c1),comment = NONE())
      then (c1, "");
  end match;
end getComponentitemsName;

constant Absyn.Path figurePath = Absyn.QUALIFIED("OpenModelica", Absyn.QUALIFIED("Scripting", Absyn.IDENT("Figure")));
constant Absyn.Path plotPath = Absyn.QUALIFIED("OpenModelica", Absyn.QUALIFIED("Scripting", Absyn.IDENT("Plot")));
constant Absyn.Path curvePath = Absyn.QUALIFIED("OpenModelica", Absyn.QUALIFIED("Scripting", Absyn.IDENT("Curve")));
constant Absyn.Path axisPath = Absyn.QUALIFIED("OpenModelica", Absyn.QUALIFIED("Scripting", Absyn.IDENT("Axis")));
constant Absyn.Path axisScalePath = Absyn.QUALIFIED("OpenModelica", Absyn.QUALIFIED("Scripting", Absyn.IDENT("AxisScale")));
constant Absyn.Path linePatternSolidPath =
  Absyn.QUALIFIED("OpenModelica", Absyn.QUALIFIED("Scripting", Absyn.QUALIFIED("LinePattern", Absyn.IDENT("Solid"))));

function getModelFigures
  "The figures sub-annotation of Documentation, as Scripting.Figure records."
  input Absyn.Path classPath;
  input Absyn.Program program;
  output Values.Value result;
protected
  Absyn.Class cls;
  Option<list<Values.Value>> ofigs;
  list<Values.Value> figs;
algorithm
  cls := ProgramUtil.getPathedClassInProgram(classPath, program);
  ofigs := AbsynUtil.getNamedAnnotationInClass(cls,
    Absyn.QUALIFIED("Documentation", Absyn.IDENT("figures")), figuresFromMod);
  figs := match ofigs case SOME(figs) then figs; else {}; end match;
  result := ValuesMake.makeArray(figs);
end getModelFigures;

function figuresFromMod
  input Option<Absyn.Modification> mod;
  output list<Values.Value> figures;
algorithm
  figures := match mod
    local
      Absyn.Exp exp;
    case SOME(Absyn.CLASSMOD(eqMod = Absyn.EQMOD(exp = exp)))
      then list(figureValue(e) for e in figureExpElements(exp));
    else {};
  end match;
end figuresFromMod;

function figureExpElements
  "Array elements of a figures/plots/curves value, or the value itself if scalar."
  input Absyn.Exp exp;
  output list<Absyn.Exp> exps;
algorithm
  exps := match exp
    case Absyn.ARRAY() then exp.arrayExp;
    else {exp};
  end match;
end figureExpElements;

function figureValue
  input Absyn.Exp exp;
  output Values.Value value;
protected
  list<tuple<String, Absyn.Exp>> args;
  list<Values.Value> plots;
algorithm
  args := figureArgs(exp, {"title", "identifier", "group", "preferred", "plots", "caption"});
  plots := match figureArgExp(args, "plots")
    local Absyn.Exp e;
    case SOME(e) then list(plotValue(p) for p in figureExpElements(e));
    else {};
  end match;
  value := Values.RECORD(figurePath,
    {figureStringArg(args, "title", ""),
     figureStringArg(args, "identifier", ""),
     figureStringArg(args, "group", ""),
     figureBoolArg(args, "preferred", false),
     ValuesMake.makeArray(plots),
     figureStringArg(args, "caption", "")},
    {"title", "identifier", "group", "preferred", "plots", "caption"}, -1);
end figureValue;

function plotValue
  input Absyn.Exp exp;
  output Values.Value value;
protected
  list<tuple<String, Absyn.Exp>> args;
  list<Values.Value> curves;
algorithm
  args := figureArgs(exp, {"title", "identifier", "curves", "x", "y"});
  curves := match figureArgExp(args, "curves")
    local Absyn.Exp e;
    case SOME(e) then list(curveValue(c) for c in figureExpElements(e));
    else {};
  end match;
  value := Values.RECORD(plotPath,
    {figureStringArg(args, "title", ""),
     figureStringArg(args, "identifier", ""),
     ValuesMake.makeArray(curves),
     axisValue(figureArgExp(args, "x")),
     axisValue(figureArgExp(args, "y"))},
    {"title", "identifier", "curves", "x", "y"}, -1);
end plotValue;

function curveValue
  input Absyn.Exp exp;
  output Values.Value value;
protected
  list<tuple<String, Absyn.Exp>> args;
algorithm
  args := figureArgs(exp, {"x", "y", "legend", "zOrder"});
  value := Values.RECORD(curvePath,
    {figureRefArg(args, "x", "time"),
     figureRefArg(args, "y", ""),
     figureStringArg(args, "legend", ""),
     figureIntArg2(args, "zOrder", 0),
     Values.STRING(""),
     Values.ENUM_LITERAL(linePatternSolidPath, 2),
     Values.REAL(0.25),
     Values.STRING("")},
    {"x", "y", "legend", "zOrder", "color", "pattern", "thickness", "fileName"}, -1);
end curveValue;

function axisValue
  input Option<Absyn.Exp> oexp;
  output Values.Value value;
protected
  list<tuple<String, Absyn.Exp>> args;
algorithm
  args := match oexp case SOME(_) then figureArgs(Util.getOption(oexp), {"min", "max", "unit", "label", "scale"}); else {}; end match;
  value := Values.RECORD(axisPath,
    {figureRealBoundArg(args, "min"),
     figureRealBoundArg(args, "max"),
     figureStringArg(args, "unit", ""),
     figureStringArg(args, "label", ""),
     axisScaleValue(figureArgExp(args, "scale"))},
    {"min", "max", "unit", "label", "scale"}, -1);
end axisValue;

function axisScaleValue
  input Option<Absyn.Exp> oexp;
  output Values.Value value;
protected
  String scaleType = "Linear";
  Integer base = 10;
algorithm
  _ := match oexp
    local
      Absyn.ComponentRef cr;
      Absyn.FunctionArgs fargs;
    case SOME(Absyn.CALL(function_ = cr, functionArgs = fargs))
      algorithm
        scaleType := AbsynUtil.crefIdent(cr);
        base := figureIntArg(figureArgs(Absyn.CALL(cr, fargs, {}), {"base"}), "base", 10);
      then ();
    else ();
  end match;
  value := Values.RECORD(axisScalePath,
    {Values.STRING(scaleType), Values.INTEGER(base)},
    {"scaleType", "base"}, -1);
end axisScaleValue;

function figureArgs
  "Maps a record-constructor call's arguments to (fieldName, exp) pairs;
   positional args by declared field order, named args by name."
  input Absyn.Exp exp;
  input list<String> fieldNames;
  output list<tuple<String, Absyn.Exp>> args = {};
protected
  list<Absyn.Exp> pos;
  list<Absyn.NamedArg> named;
  list<String> names = fieldNames;
  String name;
algorithm
  () := match exp
    case Absyn.CALL(functionArgs = Absyn.FUNCTIONARGS(args = pos, argNames = named))
      algorithm
        for e in pos loop
          name :: names := names;
          args := (name, e) :: args;
        end for;
        for na in named loop
          args := (na.argName, na.argValue) :: args;
        end for;
      then ();
    else ();
  end match;
end figureArgs;

function figureArgExp
  input list<tuple<String, Absyn.Exp>> args;
  input String name;
  output Option<Absyn.Exp> oexp = NONE();
protected
  String n;
  Absyn.Exp e;
algorithm
  for a in args loop
    (n, e) := a;
    if n == name then
      oexp := SOME(e);
      return;
    end if;
  end for;
end figureArgExp;

function figureStringArg
  input list<tuple<String, Absyn.Exp>> args;
  input String name;
  input String default;
  output Values.Value value;
algorithm
  value := match figureArgExp(args, name)
    case SOME(Absyn.STRING()) then Values.STRING(figureArgString(args, name, default));
    else Values.STRING(default);
  end match;
end figureStringArg;

function figureArgString
  input list<tuple<String, Absyn.Exp>> args;
  input String name;
  input String default;
  output String value;
algorithm
  value := match figureArgExp(args, name)
    local String s;
    case SOME(Absyn.STRING(value = s)) then s;
    else default;
  end match;
end figureArgString;

function figureRefArg
  "A Curve x/y result reference, serialized as its Modelica source text."
  input list<tuple<String, Absyn.Exp>> args;
  input String name;
  input String default;
  output Values.Value value;
algorithm
  value := match figureArgExp(args, name)
    local Absyn.Exp e;
    case SOME(e) then Values.STRING(Dump.printExpStr(e));
    else Values.STRING(default);
  end match;
end figureRefArg;

function figureBoolArg
  input list<tuple<String, Absyn.Exp>> args;
  input String name;
  input Boolean default;
  output Values.Value value;
algorithm
  value := match figureArgExp(args, name)
    local Boolean b;
    case SOME(Absyn.BOOL(value = b)) then Values.BOOL(b);
    else Values.BOOL(default);
  end match;
end figureBoolArg;

function figureIntArg
  input list<tuple<String, Absyn.Exp>> args;
  input String name;
  input Integer default;
  output Integer value;
algorithm
  value := match figureArgExp(args, name)
    local Integer i;
    case SOME(Absyn.INTEGER(value = i)) then i;
    else default;
  end match;
end figureIntArg;

function figureRealBoundArg
  "An axis bound: empty Real[:] when absent (auto), length 1 when given."
  input list<tuple<String, Absyn.Exp>> args;
  input String name;
  output Values.Value value;
algorithm
  value := match figureArgExp(args, name)
    local Absyn.Exp e;
    case SOME(e) then ValuesMake.makeArray({Values.REAL(figureExpReal(e))});
    else ValuesMake.makeArray({});
  end match;
end figureRealBoundArg;

function figureExpReal
  input Absyn.Exp exp;
  output Real value;
algorithm
  value := match exp
    local Integer i; String s;
    case Absyn.INTEGER(value = i) then intReal(i);
    case Absyn.REAL(value = s) then stringReal(s);
    case Absyn.UNARY(op = Absyn.UMINUS()) then -figureExpReal(exp.exp);
    else 0.0;
  end match;
end figureExpReal;

function figureIntArg2
  input list<tuple<String, Absyn.Exp>> args;
  input String name;
  input Integer default;
  output Values.Value value;
algorithm
  value := Values.INTEGER(figureIntArg(args, name, default));
end figureIntArg2;

function getAnnotationNamedModifiers
  input Absyn.Path classPath;
  input String annotationName;
  input Absyn.Program program;
  output Values.Value result;
protected
  Absyn.Class cls;
  list<String> names;

  function get_names
    input Option<Absyn.Modification> mod;
    output list<String> names;
  protected
    Absyn.Modification m;
    list<Absyn.Path> paths;
  algorithm
    names := match mod
      case SOME(m)
        algorithm
          paths := list(AbsynUtil.elementArgName(a) for a in m.elementArgLst);
        then
          list(AbsynUtil.pathString(p) for p guard AbsynUtil.pathIsIdent(p) in paths);
      else {};
    end match;
  end get_names;
algorithm
  cls := ProgramUtil.getPathedClassInProgram(classPath, program);
  SOME(names) := AbsynUtil.getNamedAnnotationInClass(cls, Absyn.Path.IDENT(annotationName), get_names);
  result := ValuesMake.makeStringArray(names);
end getAnnotationNamedModifiers;

function getOptModifierValue
  input Option<Absyn.Modification> modifier;
  output Values.Value value;
protected
  Absyn.Modification mod;
  Absyn.Exp exp;
algorithm
  SOME(mod) := modifier;
  Absyn.EqMod.EQMOD(exp = exp) := mod.eqMod;
  value := ValuesUtil.absynExpValue(exp);
end getOptModifierValue;

function getAnnotationModifierValue
  input Absyn.Path classPath;
  input String annotationName;
  input String modifierName;
  input Absyn.Program program;
  output Values.Value result;
protected
  Absyn.Class cls;
algorithm
  cls := ProgramUtil.getPathedClassInProgram(classPath, program);
  SOME(result) := AbsynUtil.getNamedAnnotationInClass(cls,
    Absyn.Path.QUALIFIED(annotationName, Absyn.Path.IDENT(modifierName)), getOptModifierValue);
end getAnnotationModifierValue;

function makeLoadLibrariesEntryAbsyn "Needed to be able to resolve modelica:// during runtime, etc.
Should not be part of CevalScript since ModelicaServices needs this feature and the frontend needs to take care of it."
  input Absyn.Class cl;
  input list<Values.Value> acc;
  output list<Values.Value> out;
algorithm
  out := match cl
    local
      String name,fileName,dir;
      Values.Value v;
      Boolean b;
    case Absyn.CLASS(info=SOURCEINFO(fileName="<interactive>")) then acc;
    case Absyn.CLASS(name=name,info=SOURCEINFO(fileName=fileName))
      algorithm
        dir := System.dirname(fileName);
        fileName := System.basename(fileName);
        v := ValuesMake.makeArray({Values.STRING(name),Values.STRING(dir)});
        b := stringEq(fileName,"ModelicaBuiltin.mo") or stringEq(fileName,"MetaModelicaBuiltin.mo") or stringEq(dir,".");
      then List.consOnTrue(not b,v,acc);
  end match;
end makeLoadLibrariesEntryAbsyn;

function selectResultFile
  input output String resultFile;
  input String simflags;
protected
  Integer nm;
  String f = "";
algorithm
  // if there is no -r in the simflags, return
  if  System.stringFind(simflags, "-r") < 0 then
    return;
  end if;
  // -r must be a flag of its own, not the start of another one such as -rt
  // or -reconcile.
  try
   for re in {"(^|[[:space:]])-r(=|[[:space:]]+)\"([^\"]*)\"",
              "(^|[[:space:]])-r(=|[[:space:]]+)'([^']*)'",
              "(^|[[:space:]])-r(=|[[:space:]]+)([^[:space:]]+)"} loop
     (nm, {_, _, _, f}) := System.regex(simflags, re, 4, true);
     if nm == 4 then
       resultFile := f; return;
     end if;
   end for;
  else
    // do nothing
  end try;
end selectResultFile;

function simulationLogFile
  "A wasm-jit run has omc's cwd, which OMEdit keeps in the user's working
   directory as for an executable, so its log follows -outputPath."
  input String executable;
  input String simflags;
  output String logFile = executable + ".log";
protected
  Integer nm;
  String dir = "";
algorithm
  if Config.simCodeTarget() <> "wasm-jit" then
    return;
  end if;
  try
    (nm, {_, dir}) := System.regex(simflags, "-outputPath[= ]+(\"[^\"]*\"|'[^']*'|[^ ]*)", 2, true);
  else
    nm := 0;
  end try;
  dir := System.trim(dir, "\"'");
  if nm == 2 and dir <> "" then
    logFile := dir + "/" + logFile;
  end if;
end simulationLogFile;

public function instantiateModel
  input output FCore.Cache cache;
  input FCore.Graph env;
  input Absyn.Path path;
        output Values.Value result;
protected
  String str;
  Option<DAE.DAElist> odae;
  Flags.Flag flags;
algorithm
  if isProtectedContentAccess(path) then
    // if AST contains encrypted class show nothing
    result := Values.STRING("");
    return;
  end if;

  str := matchcontinue ()
    case ()
      algorithm
        ExecStat.execStatReset();
        flags := loadCommandLineOptionsFromModel(path);

        try
          (cache, _, odae, str) := runFrontEnd(cache, env, path, relaxedFrontEnd = false,
            dumpFlat = Config.flatModelica() and not Config.silent());
          ExecStat.execStat("runFrontEnd");

          if not stringEmpty(str) then
            // str already contains flat model.
          elseif isNone(odae) then
            str := "";
          elseif Config.silent() then
            str := "model " + AbsynUtil.pathString(path) + "\n  /* Silent mode */\nend" +
              AbsynUtil.pathString(path) + ";\n"; // Not the empty string, so we can
          else
            str := DAEDump.dumpStr(Util.getOption(odae), FCore.getFunctionTree(cache));
            ExecStat.execStat("DAEDump.dumpStr");
          end if;

          FlagsUtil.saveFlags(flags);
        else
          FlagsUtil.saveFlags(flags);
          fail();
        end try;
      then
        str;

    case ()
      algorithm
        false := Interactive.existClass(path, SymbolTable.getAbsyn());
        Error.addMessage(Error.LOOKUP_ERROR, {AbsynUtil.pathString(path), "<TOP>"});
      then
        "";

    else
      algorithm
        if Error.getNumMessages() == 0 then
          str := "Instantiation of " + AbsynUtil.pathString(path) +
                 " failed with no error message";
          Error.addMessage(Error.INTERNAL_ERROR, {str, "<TOP>"});
        end if;
      then
        "";
  end matchcontinue;

  result := Values.STRING(str);
end instantiateModel;

protected function getConnectionList
"@author: rahulp
  Returns a list of all connect equations including those in loops"
  input Absyn.Path className;
  output Values.Value valList;
  protected
    SCode.Program sp, annotation_sp;
    list<list<String>> connList;
  algorithm
    annotation_sp := AbsynToSCode.translateAbsyn2SCode(InteractiveUtil.modelicaAnnotationProgram(Config.getAnnotationVersion()));
    (_, sp) := FBuiltin.getInitialFunctions();
    sp := listAppend(SymbolTable.getSCode(), sp);
    connList := NFInst.instClassForConnection(className, sp, annotation_sp);
    valList := ValuesMake.makeArray(list(ValuesMake.makeArray(List.map(conn, ValuesMake.makeString)) for conn in connList));
end getConnectionList;

protected function runConversionScript
  input Absyn.Path clsPath;
  input String scriptFile;
  output Values.Value res;
protected
  Absyn.Program p;
  Absyn.Class cls;
  Absyn.Within wi;
algorithm
  try
    p := SymbolTable.getAbsyn();
    cls := ProgramUtil.getPathedClassInProgram(clsPath, p, showError = true);
    //System.startTimer();
    cls := Conversion.convertPackage(cls, scriptFile);
    //System.stopTimer();
    //print("Conversion took " + String(System.getTimerIntervalTime()) + " seconds.\n");
    wi := ProgramUtil.buildWithin(clsPath);
    p := ProgramUtil.updateProgram(Absyn.PROGRAM({cls}, wi), p);
    SymbolTable.setAbsyn(p);
    res := Values.BOOL(true);
  else
    res := Values.BOOL(false);
  end try;
end runConversionScript;

protected function convertPackageToLibrary
  input Absyn.Path clsPath;
  input Absyn.Path libPath;
  input String libVersion;
  output Values.Value res;
protected
  Absyn.Program p, lib_program;
  Absyn.Class cls, lib_cls;
  Absyn.Within wi;
  Option<String> uses_version;
  String lib_version, lib_version_used;
  list<tuple<String, Option<String>, Option<String>>> conversions;
  list<String> none_from;
  Option<list<String>> scripts;
  String lib_name;
algorithm
  try
    // Get the Absyn for the class and check which version of the library it's using.
    p := SymbolTable.getAbsyn();
    cls := ProgramUtil.getPathedClassInProgram(clsPath, p, showError = true);
    uses_version := Interactive.getUsedVersion(cls, libPath);

    if isSome(uses_version) then
      lib_version_used := Util.getOption(uses_version);
    else
      Error.addMessage(Error.CONVERSION_MISSING_USES,
        {AbsynUtil.pathString(clsPath), AbsynUtil.pathString(libPath)});
      fail();
    end if;

    lib_name := AbsynUtil.pathFirstIdent(libPath);
    lib_version := CevalScript.getPackageVersion(libPath, p);

    // Check if the wanted version of the library is already loaded, otherwise
    // we need to load it.
    if SemanticVersion.compare(lib_version, libVersion) <> 0 then
      // Try to set the language standard to the version needed to load the wanted library.
      if lib_name == "Modelica" then
        Config.setLanguageStandardFromMSL("Modelica " + libVersion, force = true);
      end if;

      // Load the library that we want to convert the class to.
      (lib_program, true) := CevalScript.loadModel({(libPath, lib_name, {libVersion}, false)},
        Settings.getModelicaPath(Testsuite.isRunning()), p, true, true, false, true);
      SymbolTable.setAbsyn(lib_program);
    else
      lib_program := p;
    end if;

    // Get the version of the library.
    lib_version := CevalScript.getPackageVersion(libPath, lib_program);

    // Try to find a sequence of conversion scripts that can be used to convert
    // the class to the desired library version.
    lib_cls := ProgramUtil.getPathedClassInProgram(libPath, lib_program, showError = true);
    conversions := Interactive.getConversionsInClass(lib_cls);
    (none_from, _) := Interactive.getConversionAnnotation(lib_cls);
    scripts := findConversionPaths(conversions, none_from, lib_version, lib_version_used);

    if isNone(scripts) then
      Error.addMessage(Error.CONVERSION_NO_COMPATIBLE_SCRIPT_FOUND,
        {AbsynUtil.pathString(libPath),
         SemanticVersion.normalize(lib_version_used),
         SemanticVersion.normalize(lib_version)});
      fail();
    end if;

    // Apply the conversion scripts.
    for script in Util.getOption(scripts) loop
      script := uriToFilename(script);
      cls := Conversion.convertPackage(cls, script);
    end for;

    // Update the uses-annotation in the class to refer to the new version of the library.
    cls := Interactive.updateUsedVersion(cls, libPath, SemanticVersion.normalize(lib_version));

    // Finally update the class in the global Absyn.
    wi := ProgramUtil.buildWithin(clsPath);
    lib_program := ProgramUtil.updateProgram(Absyn.PROGRAM({cls}, wi), lib_program);
    SymbolTable.setAbsyn(lib_program);
    res := Values.BOOL(true);
  else
    res := Values.BOOL(false);
  end try;
end convertPackageToLibrary;

function findConversionPaths
  "The conversion scripts of the shortest way to convert from one version to
   another, usually one, but sometimes in several steps (e.g. 2.0.0 => 2.3.5
   => 2.4.0). A noneFromVersion step needs no script. NONE() if there is no
   way."
  input list<tuple<String, Option<String>, Option<String>>> conversions;
  input list<String> noneFromVersions;
  input String libVersion;
  input String libVersionUsed;
  input Integer depth = 0;
  output Option<list<String>> scripts = NONE();
protected
  Option<list<String>> path;
algorithm
  // Abort if we go too deep to avoid crashing on malicious conversion annotations.
  if depth > 100 then
    return;
  end if;

  for c in conversions loop
    path := findConversionPath(c, noneFromVersions, libVersion, libVersionUsed, conversions, depth);
    scripts := match (path, scripts)
      case (SOME(_), NONE()) then path;
      case (SOME(_), SOME(_)) guard listLength(Util.getOption(path)) < listLength(Util.getOption(scripts)) then path;
      else scripts;
    end match;
  end for;
end findConversionPaths;

function findConversionPath
  input tuple<String, Option<String>, Option<String>> conversion;
  input list<String> noneFromVersions;
  input String libVersion;
  input String libVersionUsed;
  input list<tuple<String, Option<String>, Option<String>>> conversions;
  input Integer depth;
  output Option<list<String>> scripts = NONE();
protected
  String from;
  Option<String> to;
  Option<String> script;
algorithm
  (from, to, script) := conversion;

  if SemanticVersion.compare(libVersionUsed, from) <> 0 then
    return;
  end if;

  // Without a script only noneFromVersion is a step; inline conversion rules
  // (change) are not supported.
  if isNone(script) and not listMember(from, noneFromVersions) then
    return;
  end if;

  scripts := SOME({});
  if isSome(to) and SemanticVersion.compare(libVersion, Util.getOption(to)) <> 0 then
    scripts := findConversionPaths(conversions, noneFromVersions, libVersion, Util.getOption(to), depth + 1);
  end if;

  if isSome(script) and isSome(scripts) then
    scripts := SOME(Util.getOption(script) :: Util.getOption(scripts));
  end if;
end findConversionPath;

public function loadCommandLineOptionsFromModel
  "Applies flags from the __OpenModelica_commandLineOptions annotation of a given class and returns the old flags."
  input Absyn.Path className;
  output Flags.Flag oldFlags;
protected
  String opts;
  list<String> args;
algorithm
  // a copy, not the flags in use: the callers change flags while translating
  // and restore oldFlags afterwards
  oldFlags := FlagsUtil.backupFlags();
  if Config.ignoreCommandLineOptionsAnnotation() then
    return;
  end if;

  loadProgram(className);

  // read the __OpenModelica_commandLineOptions
  Absyn.STRING(opts) := ProgramUtil.getNamedAnnotationExp(className, SymbolTable.getAbsyn(),
    Absyn.IDENT("__OpenModelica_commandLineOptions"), SOME(Absyn.STRING("")), Interactive.getAnnotationExp);

  if not stringEmpty(opts) then
    args := System.strtok(opts, " ");
    FlagsUtil.readArgs(args);
  end if;
end loadCommandLineOptionsFromModel;

public function isProtectedContentAccess
  "Loads the given class, then checks if any encrypted classes are present.
   Note that this checks for encrypted classes everywhere, not just in the
   given class. The reason the class is loaded first is to make sure it's
   included in the check, otherwise it might be automatically loaded later and
   bypass the check."
  input Absyn.Path className;
  output Boolean restricted;
algorithm
  loadProgram(className);
  restricted := Interactive.astContainsEncryptedClass(SymbolTable.getAbsyn());

  if restricted then
    Error.addMessage(Error.ACCESS_ENCRYPTED_PROTECTED_CONTENTS, {});
  end if;
end isProtectedContentAccess;

function simulateModel
  input Absyn.Path path;
  output String result;
protected
  list<Values.Value> vals;
  Values.Value res;
algorithm
  vals := simulationArguments(path, {}, "simulate");
  (_, res) := simulate(vals, FCore.emptyCache(), FGraph.empty(), Absyn.NO_MSG());
  result := ValuesDump.printValStr(res) + "\n";
end simulateModel;

function simulate
  input list<Values.Value> values;
  input output FCore.Cache cache;
  input FCore.Graph env;
  input Absyn.Msg msg;
        output Values.Value outValue;
protected
  Absyn.Path className;
  list<Values.Value> vals = values;
  String str, executable, compileDir, simflags, outputFormat_str, exeDir;
  String resimulateExecutable, result_file, executableSuffixedExe, logFile, sim_call;
  list<tuple<String,Values.Value>> resultValues;
  Boolean b;
  SimCode.SimulationSettings simSettings;
  Integer resI;
  Real timeSimulation, timeTotal;
algorithm
  Values.CODE(Absyn.C_TYPENAME(className)) :: _ := vals;

  try
    System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);

    // resimulateExecutable is the last (new) argument; pull it off so the rest
    // of the pipeline sees the original simulate() argument list.
    resimulateExecutable := match List.last(vals) case Values.STRING(str) then str; else ""; end match;
    vals := List.stripLast(vals);

    if resimulateExecutable <> "" then
      // Skip translation and build; simulate the already-built model directly.
      b := true;
      executable := resimulateExecutable;
      compileDir := System.pwd() + Autoconf.pathDelimiter;
      simflags := match List.last(vals) case Values.STRING(str) then str; else ""; end match;
      resultValues := zeroBuildPhaseResultValues;
    else
      (b,cache,compileDir,executable,_,outputFormat_str,_,simflags,resultValues,vals,_) := buildModel(cache,env,vals,msg);
    end if;

    if b then
       exeDir := compileDir;
       (cache,simSettings) := calculateSimulationSettings(cache, vals);
       SimCode.SIMULATION_SETTINGS(outputFormat = outputFormat_str) := simSettings;
       result_file := stringAppendList(List.consOnTrue(not Testsuite.isRunning(),compileDir,{executable,"_res.",outputFormat_str}));
        // result file might have been set by simflags (-r ...)

       result_file := selectResultFile(result_file, simflags);

       executableSuffixedExe := stringAppend(executable, getSimulationExtension(Config.simCodeTarget(),Autoconf.platform));
       logFile := simulationLogFile(executable, simflags);
       // adrpo: log file is deleted by buildModel! do NOT DELETE IT AGAIN!
       // we should really have different log files for simulation/compilation!
       // as the buildModel log file will be deleted here and that gives less information to the user!
       if System.regularFileExists(logFile) then
         0 := System.removeFile(logFile);
       end if;
       sim_call := stringAppendList({"\"",exeDir,executableSuffixedExe,"\""," ",simflags});
       System.realtimeTick(ClockIndexes.RT_CLOCK_SIMULATE_SIMULATION);
       SimulationResults.close() "Windows cannot handle reading and writing to the same file from different processes like any real OS :(";

       // The wasm-jit target runs the JIT-compiled model in-process and
       // writes the result file directly, instead of spawning an executable;
       // the wasm target runs the standalone module in a wasmtime subprocess.
       if Config.simCodeTarget() == "wasm-jit" then
         resI := CodegenWasmJit.runSimulation(executable, result_file, simflags, logFile);
       elseif Config.simCodeTarget() == "wasm" then
         resI := CodegenWasmJit.runSimulationWasmtime(executable, result_file, simflags);
       else
         resI := System.systemCallRestrictedEnv(sim_call, logFile);
       end if;

       timeSimulation := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMULATE_SIMULATION);

     else
       result_file := "";
       resI := 1;
       timeSimulation := 0.0;
       logFile := "";
     end if;

    timeTotal := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMULATE_TOTAL);

    (cache,outValue) := createSimulationResultFromcallModelExecutable(b,resI,timeTotal,timeSimulation,resultValues,cache,className,vals,result_file,logFile);
  else
    str := AbsynUtil.pathString(className);

    try
      // Simulation failed for some other reason than OPENMODELICAHOME not being set.
      Settings.getInstallationDirectoryPath();
      str := "Failed to build model: " + str;
      outValue := createSimulationResultFailure(str, simOptionsAsString(List.stripLast(values)));
    else
      outValue := createSimulationResultFailure(
          "Simulation failed for model: " + str +
          "\nEnvironment variable OPENMODELICAHOME not set.",
          simOptionsAsString(List.stripLast(values))
        );
    end try;
  end try;
end simulate;

protected function showPlot
  "Shows a plot through the plot callback, or in OMPlot."
  input String plotType "plot, plotAll or plotParametric";
  input list<String> vars;
  input Boolean externalWindow;
  input String filename;
  input String title;
  input String grid;
  input Boolean logX;
  input Boolean logY;
  input String xLabel;
  input String yLabel;
  input Real x1;
  input Real x2;
  input Real y1;
  input Real y2;
  input Real curveWidth;
  input Integer curveStyle;
  input String legendPosition;
  input String footer;
  input Boolean autoScale;
  input Boolean forceOMPlot;
  input String yAxis;
  input String yLabelRight;
  input Real y1R;
  input Real y2R;
  input Boolean stack;
protected
  String pd = Autoconf.pathDelimiter, file, omplot;
  list<String> args;
algorithm
  file := System.pwd() + pd + filename;
  file := if System.regularFileExists(file) then file else filename;
  if forceOMPlot or not System.plotCallBackDefined() then
    omplot := stringAppendList({Settings.getInstallationDirectoryPath(), pd, "bin", pd, "OMPlot",
      if Autoconf.os == "Windows_NT" then ".exe" else ""});
    args := {"--filename=" + file, "--title=" + title, "--grid=" + grid, "--" + plotType, "--logx=" + boolString(logX),
      "--logy=" + boolString(logY), "--yaxis=" + yAxis, "--xlabel=" + xLabel, "--ylabel=" + yLabel, "--ylabel-right=" + yLabelRight,
      "--xrange=" + realString(x1) + ":" + realString(x2), "--yrange=" + realString(y1) + ":" + realString(y2),
      "--yrange-right=" + realString(y1R) + ":" + realString(y2R), "--new-window=" + boolString(externalWindow),
      "--curve-width=" + realString(curveWidth), "--curve-style=" + intString(curveStyle), "--legend-position=" + legendPosition,
      "--footer=" + footer, "--auto-scale=" + boolString(autoScale)};
    if plotType <> "plotParametric" then
      args := "--stack=" + boolString(stack) :: args;
    end if;
    0 := System.spawnCall(omplot, stringDelimitList(list(quoteArgument(arg) for arg in omplot :: listAppend(args, vars)), " "));
  else
    System.plotCallBack(externalWindow, file, title, grid, System.tolower(plotType), boolString(logX), boolString(logY),
      xLabel, yLabel, realString(x1), realString(x2), realString(y1), realString(y2), realString(curveWidth),
      intString(curveStyle), legendPosition, footer, boolString(autoScale), stringDelimitList(vars, " "));
  end if;
end showPlot;

protected function quoteArgument
  "Quotes an argument for the shell, or for the command line on Windows."
  input String arg;
  output String quoted;
algorithm
  quoted := if Autoconf.os == "Windows_NT" then "\"" + System.stringReplace(arg, "\"", "\\\"") + "\""
    else "'" + System.stringReplace(arg, "'", "'\\''") + "'";
end quoteArgument;

protected function plotFigureJSON
  "The arguments of plot, plotAll and plotParametric as a Figure in JSON, for SimulationResults.plotFigure."
  input list<tuple<String, String>> curves "x and y of each curve";
  input Boolean stack;
  input String title;
  input Boolean logX;
  input Boolean logY;
  input String xLabel;
  input String yLabel;
  input Real x1;
  input Real x2;
  input Real y1;
  input Real y2;
  input Real curveWidth;
  input Integer curveStyle;
  output String json;
protected
  String pattern;
  list<JSON> jcurves, plots;
  JSON xAxis, yAxis;
algorithm
  pattern := match curveStyle
    case 2 then "Dash";
    case 3 then "Dot";
    case 4 then "DashDot";
    case 5 then "DashDotDot";
    else "Solid";
  end match;
  jcurves := list(JSON.LIST_OBJECT({
      ("x", JSON.makeString(Util.tuple21(c))),
      ("y", JSON.makeString(Util.tuple22(c))),
      ("pattern", JSON.makeString(pattern)),
      ("thickness", JSON.makeNumber(curveWidth * 25.4 / 96.0))}) for c in curves);
  xAxis := plotAxisJSON(x1, x2, xLabel, logX);
  yAxis := plotAxisJSON(y1, y2, yLabel, logY);
  plots := if stack then list(plotJSON({c}, xAxis, yAxis) for c in jcurves) else {plotJSON(jcurves, xAxis, yAxis)};
  json := JSON.toString(JSON.LIST_OBJECT({("title", JSON.makeString(title)), ("plots", JSON.makeList(plots))}));
end plotFigureJSON;

protected function plotJSON
  input list<JSON> curves;
  input JSON xAxis;
  input JSON yAxis;
  output JSON plot = JSON.LIST_OBJECT({("curves", JSON.makeList(curves)), ("x", xAxis), ("y", yAxis)});
end plotJSON;

protected function plotAxisJSON
  "An axis; the range x1 = x2 of plot is automatic."
  input Real lo;
  input Real hi;
  input String label;
  input Boolean logScale;
  output JSON axis;
protected
  Boolean auto = realEq(lo, hi);
algorithm
  axis := JSON.LIST_OBJECT({
    ("min", JSON.makeList(if auto then {} else {JSON.makeNumber(lo)})),
    ("max", JSON.makeList(if auto then {} else {JSON.makeNumber(hi)})),
    ("label", JSON.makeString(label)),
    ("scale", JSON.listObjectFromPair("scaleType", JSON.makeString(if logScale then "Log" else "Linear")))});
end plotAxisJSON;

protected function showFigure
  "Shows each plot of a Figure with plot or plotParametric: one window per plot and result file, in the style of the first curve."
  input Values.Value figure;
  input String filename;
  input String legendPosition;
protected
  list<Values.Value> plots, curves, rest;
  String title, plotTitle, file, xLabel, yLabel;
  list<String> xs, ys, vars;
  Boolean parametric, logX, logY, externalWindow = false;
  Real x1, x2, y1, y2, thickness;
  Integer pattern;
algorithm
  Values.STRING(title) := figureField(figure, "title");
  Values.ARRAY(valueLst = plots) := figureField(figure, "plots");
  for p in plots loop
    Values.ARRAY(valueLst = curves) := figureField(p, "curves");
    rest := list(c for c guard figureCurvePattern(c) <> 1 in curves);
    Values.STRING(plotTitle) := figureField(p, "title");
    if stringEmpty(plotTitle) and listLength(plots) == 1 then
      plotTitle := title;
    end if;
    (logX, x1, x2, xLabel) := figureAxis(figureField(p, "x"));
    (logY, y1, y2, yLabel) := figureAxis(figureField(p, "y"));
    while not listEmpty(rest) loop
      file := figureCurveFile(listHead(rest), filename);
      curves := list(c for c guard figureCurveFile(c, filename) == file in rest);
      rest := list(c for c guard figureCurveFile(c, filename) <> file in rest);
      xs := list(figureString(c, "x") for c in curves);
      ys := list(figureString(c, "y") for c in curves);
      parametric := false;
      for x in xs loop
        parametric := parametric or x <> "time";
      end for;
      vars := if parametric then List.flatten(list({x, y} threaded for x in xs, y in ys)) else ys;
      Values.REAL(thickness) := figureField(listHead(curves), "thickness");
      pattern := figureCurvePattern(listHead(curves));
      showPlot(if parametric then "plotParametric" else "plot", vars, externalWindow, file, plotTitle, "simple",
        logX, logY, if stringEmpty(xLabel) and not parametric then "time" else xLabel, yLabel, x1, x2, y1, y2,
        thickness * 96.0 / 25.4, max(pattern - 1, 1), legendPosition, "", true, false, "L", "", 0.0, 0.0, false);
      externalWindow := true;
    end while;
  end for;
end showFigure;

protected function figureField
  "A field of a Figure, Plot, Curve or Axis record value."
  input Values.Value rec;
  input String name;
  output Values.Value value;
protected
  list<Values.Value> values;
  list<String> names;
algorithm
  Values.RECORD(orderd = values, comp = names) := rec;
  value := listGet(values, List.position(name, names));
end figureField;

protected function figureString
  input Values.Value rec;
  input String name;
  output String str;
algorithm
  Values.STRING(str) := figureField(rec, name);
end figureString;

protected function figureCurveFile
  input Values.Value curve;
  input String filename;
  output String file = figureString(curve, "fileName");
algorithm
  if stringEmpty(file) then
    file := filename;
  end if;
end figureCurveFile;

protected function figureCurvePattern
  input Values.Value curve;
  output Integer pattern;
algorithm
  Values.ENUM_LITERAL(index = pattern) := figureField(curve, "pattern");
end figureCurvePattern;

protected function figureAxis
  "An Axis value as the scale, range and label of plot; {0, 0} is an automatic range."
  input Values.Value axis;
  output Boolean logScale;
  output Real lo = 0.0;
  output Real hi = 0.0;
  output String label;
protected
  list<Values.Value> mins, maxs;
algorithm
  Values.ARRAY(valueLst = mins) := figureField(axis, "min");
  Values.ARRAY(valueLst = maxs) := figureField(axis, "max");
  if not listEmpty(mins) and not listEmpty(maxs) then
    lo := ValuesUtil.valueReal(listHead(mins));
    hi := ValuesUtil.valueReal(listHead(maxs));
  end if;
  label := figureString(axis, "label");
  logScale := figureString(figureField(axis, "scale"), "scaleType") == "Log";
end figureAxis;

annotation(__OpenModelica_Interface="backend_main");

end CevalScriptBackend;

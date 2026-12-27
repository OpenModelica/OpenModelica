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

encapsulated package SimCodeMain
" file:        SimCodeMain.mo
  package:     SimCodeMain
  description: Code generation using Susan templates

  The entry points to this module are the translateModel function and the
  translateFunctions function."

public
import Absyn;
import ProgramUtil;
import BackendDAE;
import BackendDAEUtil;
import Ceval;
import DAE;
import FCore;
import UnorderedMap;
import Tpl;
import Values;
import SimCode;
import SimCodeFunction;
import NSimCode; /* used for new backend */

protected
import AbsynUtil;
import Array;
import Autoconf;
import AvlSetString;
import BackendDAECreate;
import BackendDump;
import NBackendDAE;
import BackendVariable;
import Builtin;
import ClockIndexes;
import CevalScriptBackend;
import CodegenC;
import CodegenEmbeddedC;
import CodegenESP32;
import CodegenFMU;
import CodegenFMU2;
import CodegenFMU3;
import CodegenFMUCommon;
import CodegenFMUCpp;
import CodegenFMUCppHpcom;
import CodegenCpp;
import CodegenCppHpcom;
import CodegenXML;
import CodegenWasmJit;
import Config;
import DAEMode;
import DAEUtil;
import Debug;
import Error;
import ErrorExt;
import ExecStat;
import FGraph;
import Flags;
import FlagsUtil;
import FlatModel = NFFlatModel;
import FindZeroCrossings;
import NFFunction;
import NFFlatten.{FunctionTree, FunctionTreeImpl};
import NFApi;
import FMI;
import GCExt;
import HashTable;
import HashTableCrefSimVar;
import HashTableCrIListArray;
import HashTableCrILst;
import HpcOmSimCodeMain;
import HpcOmTaskGraph;
import NFConvertDAE;
import RuntimeSources;
import SemanticVersion;
import ParamDeps;
import SerializeFmuInit;
import SerializeInitXML;
import SerializeModelInfo;
import SerializeSparsityPattern;
import SimCodeUtil;
import SimCodeFunctionUtil;
import StateMachineFlatten;
import SimCodeUtilShared;
import SimCodeVar;
import StackOverflow;
import StringUtil;
import SymbolicJacobian;
import SymbolTable;
import System;
import Testsuite;
import Util;
import SerializeTaskSystemInfo;
import File;
import SimCodeCodegenUtil;

public
uniontype FmuTranslation
  "The FMU-grade translation translateModelFMU left behind, which the
   buildModelFMU that follows exports instead of translating the model again."
  record FMU_TRANSLATION
    SimCode.SimCode simCode;
    String FMUVersion;
    String kind "cs, or other: the preOptModules differ only for a pure Co-Simulation export";
    Absyn.Path className;
    Absyn.Program ast "what it was translated from, by reference: any edit replaces the record";
    array<Boolean> debugFlags;
    array<Flags.FlagData> configFlags;
  end FMU_TRANSLATION;
end FmuTranslation;

public
uniontype TranslateModelKind
  record NORMAL
  end NORMAL;
  record XML
  end XML;
  record FMU
    String kind;
    String targetName;
    Boolean translateOnly "keep the translation in memory instead of writing the FMU (translateModelFMU)";
  end FMU;
end TranslateModelKind;

public function createSimulationSettings
  input Real startTime;
  input Real stopTime;
  input Integer inumberOfIntervals;
  input Real tolerance;
  input String method;
  input String options;
  input String outputFormat;
  input String variableFilter;
  input String cflags;
  input String simflags;
  output SimCode.SimulationSettings simSettings;
protected
  Real stepSize;
  Integer numberOfIntervals;
algorithm
  numberOfIntervals := if inumberOfIntervals <= 0 then 1 else inumberOfIntervals;
  stepSize := (stopTime - startTime) / intReal(numberOfIntervals);
  simSettings := SimCode.SIMULATION_SETTINGS(
    startTime, stopTime, numberOfIntervals, stepSize, tolerance,
    method, options, outputFormat, variableFilter, cflags, simflags);
end createSimulationSettings;


protected function generateModelCodeFMU "
  Generates code for a model by creating a SimCode structure and calling the
  template-based code generator on it."
  input BackendDAE.BackendDAE inBackendDAE;
  input BackendDAE.BackendDAE inInitDAE;
  input Option<BackendDAE.BackendDAE> inInitDAE_lambda0;
  input BackendDAE.SymbolicJacobians inFMIDer;
  input list<BackendDAE.Equation> inRemovedInitialEquationLst;
  input Absyn.Program p;
  input Absyn.Path className;
  input String FMUVersion;
  input String FMUType;
  input String filenamePrefix;
  input String fmuTargetName;
  input Option<SimCode.SimulationSettings> simSettings;
  input Boolean translateOnly = false;
  output list<String> libs;
  output String fileDir;
  output Real timeSimCode;
  output Real timeTemplates;
protected
  list<String> includes,includeDirs;
  list<SimCodeFunction.Function> functions;
  SimCode.SimCode simCode;
  list<SimCodeFunction.RecordDeclaration> recordDecls;
  Absyn.ComponentRef a_cref;
  list<String> libPaths;
  tuple<Integer,UnorderedMap<DAE.Exp, Integer>,list<DAE.Exp>> literals;
algorithm
  System.realtimeTick(ClockIndexes.RT_CLOCK_SIMCODE);
  a_cref := AbsynUtil.pathToCref(className);
  fileDir := ProgramUtil.getFileDir(a_cref, p);
  (libs,libPaths,includes, includeDirs, recordDecls, functions, literals) :=
    SimCodeUtilShared.createFunctions(p, inBackendDAE.shared.functionTree);
  simCode := createSimCode(inBackendDAE, inInitDAE, inInitDAE_lambda0,
    inRemovedInitialEquationLst, className, filenamePrefix, fileDir, functions,
    includes, includeDirs, libs, libPaths, p, simSettings, recordDecls,
    literals, Absyn.FUNCTIONARGS({},{}), isFMU=true, FMUVersion=FMUVersion,
    fmuTargetName=fmuTargetName, inFMIDer=inFMIDer);
  timeSimCode := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMCODE);
  ExecStat.execStat("SimCode");

  System.realtimeTick(ClockIndexes.RT_CLOCK_TEMPLATES);
  callTargetTemplatesFMU(simCode, Config.simCodeTarget(), FMUVersion, FMUType, p, translateOnly);
  timeTemplates := System.realtimeTock(ClockIndexes.RT_CLOCK_TEMPLATES);
end generateModelCodeFMU;


protected function generateModelCodeXML "
  Generates code for a model by creating a SimCode structure and calling the
  template-based code generator on it."
  input BackendDAE.BackendDAE inBackendDAE;
  input BackendDAE.BackendDAE inInitDAE;
  input Option<BackendDAE.BackendDAE> inInitDAE_lambda0;
  input list<BackendDAE.Equation> inRemovedInitialEquationLst;
  input Absyn.Program p;
  input Absyn.Path className;
  input String filenamePrefix;
  input Option<SimCode.SimulationSettings> simSettingsOpt;
  output list<String> libs;
  output String fileDir;
  output Real timeSimCode;
  output Real timeTemplates;
protected
  list<String> includes,includeDirs;
  list<SimCodeFunction.Function> functions;
  SimCode.SimCode simCode;
  list<SimCodeFunction.RecordDeclaration> recordDecls;
  list<String> libPaths;
  Absyn.ComponentRef a_cref;
  tuple<Integer,UnorderedMap<DAE.Exp, Integer>,list<DAE.Exp>> literals;
algorithm
  System.realtimeTick(ClockIndexes.RT_CLOCK_SIMCODE);
  a_cref := AbsynUtil.pathToCref(className);
  fileDir := ProgramUtil.getFileDir(a_cref, p);
  (libs, libPaths, includes, includeDirs, recordDecls, functions, literals) :=
    SimCodeUtilShared.createFunctions(p, inBackendDAE.shared.functionTree);
  (simCode,_) := SimCodeUtil.createSimCode(inBackendDAE, inInitDAE, inInitDAE_lambda0, inRemovedInitialEquationLst,
    className, filenamePrefix, fileDir, functions, includes, includeDirs, libs,libPaths, p, simSettingsOpt, recordDecls, literals,Absyn.FUNCTIONARGS({},{}),
    aliasEquations = false);
  timeSimCode := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMCODE);
  ExecStat.execStat("SimCode");

  System.realtimeTick(ClockIndexes.RT_CLOCK_TEMPLATES);
  callTargetTemplatesXML(simCode, Config.simCodeTarget());
  timeTemplates := System.realtimeTock(ClockIndexes.RT_CLOCK_TEMPLATES);
end generateModelCodeXML;

public function generateModelCode "
  Generates code for a model by creating a SimCode structure and calling the
  template-based code generator on it."
  input BackendDAE.BackendDAE inBackendDAE;
  input BackendDAE.BackendDAE inInitDAE;
  input Option<BackendDAE.BackendDAE> inInitDAE_lambda0;
  input list<BackendDAE.Equation> inRemovedInitialEquationLst;
  input Absyn.Program p;
  input Absyn.Path className;
  input String filenamePrefix;
  input Option<SimCode.SimulationSettings> simSettingsOpt;
  input Absyn.FunctionArgs args;
  input BackendDAE.SymbolicJacobians inFMIDer = {};
  output list<String> libs;
  output String fileDir;
  output Real timeSimCode;
  output Real timeTemplates;
protected
  list<String> includes, includeDirs,libPaths;
  list<SimCodeFunction.Function> functions;
  SimCode.SimCode simCode;
  list<SimCodeFunction.RecordDeclaration> recordDecls;
  Absyn.ComponentRef a_cref;
  tuple<Integer, UnorderedMap<DAE.Exp, Integer>, list<DAE.Exp>> literals;
  Integer numCheckpoints;

algorithm
  numCheckpoints:=ErrorExt.getNumCheckpoints();
  try
  StackOverflow.clearStacktraceMessages();
  if Flags.isSet(Flags.GRAPHML) then
    HpcOmTaskGraph.dumpTaskGraph(inBackendDAE, filenamePrefix);
    BackendDump.dumpBackendDAEBipartiteGraph(inBackendDAE, "BipartiteGraph_CompleteDAE_"+filenamePrefix);
  end if;
  System.realtimeTick(ClockIndexes.RT_CLOCK_SIMCODE);
  a_cref := AbsynUtil.pathToCref(className);
  fileDir := ProgramUtil.getFileDir(a_cref, p);

  (libs, libPaths, includes, includeDirs, recordDecls, functions, literals) := SimCodeUtilShared.createFunctions(p, inBackendDAE.shared.functionTree);
  simCode := createSimCode(inBackendDAE, inInitDAE, inInitDAE_lambda0, inRemovedInitialEquationLst, className, filenamePrefix, fileDir, functions, includes, includeDirs, libs,libPaths, p, simSettingsOpt, recordDecls, literals, args,inFMIDer=inFMIDer);
  timeSimCode := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMCODE);
  ExecStat.execStat("SimCode");

  if Flags.isSet(Flags.SERIALIZED_SIZE) then
    serializeNotify(simCode, "SimCode");
    ExecStat.execStat("Serialize simCode");
  end if;

  System.realtimeTick(ClockIndexes.RT_CLOCK_TEMPLATES);
  callTargetTemplates(simCode, Config.simCodeTarget());
  timeTemplates := System.realtimeTock(ClockIndexes.RT_CLOCK_TEMPLATES);
  ExecStat.execStat("Templates");
  return;
  else
  setGlobalRoot(Global.stackoverFlowIndex, NONE());
  ErrorExt.rollbackNumCheckpoints(ErrorExt.getNumCheckpoints()-numCheckpoints);
  Error.addInternalError(StackOverflow.errorPrefix() + " in " + getInstanceName() + "...\n" + stringDelimitList(StackOverflow.readableStacktraceMessages(), "\n"), sourceInfo());
  /* Do not fail or we can loop too much */
  StackOverflow.clearStacktraceMessages();
  end try annotation(__OpenModelica_stackOverflowCheckpoint=true);
  fail();
end generateModelCode;

protected function createSimCode "
  SimCode generator switch - if the NUMPROC-Flag is set, the simcode will be extended with parallel informations."
  input BackendDAE.BackendDAE inBackendDAE;
  input BackendDAE.BackendDAE inInitDAE;
  input Option<BackendDAE.BackendDAE> inInitDAE_lambda0;
  input list<BackendDAE.Equation> inRemovedInitialEquationLst;
  input Absyn.Path inClassName;
  input String filenamePrefix;
  input String inString11;
  input list<SimCodeFunction.Function> functions;
  input list<String> externalFunctionIncludes;
  input list<String> includeDirs;
  input list<String> libs;
  input list<String> libPaths;
  input Absyn.Program program;
  input Option<SimCode.SimulationSettings> simSettingsOpt;
  input list<SimCodeFunction.RecordDeclaration> recordDecls;
  input tuple<Integer, UnorderedMap<DAE.Exp, Integer>, list<DAE.Exp>> literals;
  input Absyn.FunctionArgs args;
  input Boolean isFMU=false;
  input String FMUVersion="";
  input String fmuTargetName="";
  input BackendDAE.SymbolicJacobians inFMIDer = {};
  output SimCode.SimCode simCode;
algorithm
  // FIXME This matchcontinue is extremely horrible! Please remove it
  simCode := matchcontinue args
    local
      Integer numProc;
      SimCode.SimCode tmpSimCode;

    case _ algorithm
      // MULTI_RATE PARTITIONINIG
      true := Flags.isSet(Flags.MULTIRATE_PARTITION);
    then HpcOmSimCodeMain.createSimCode(inBackendDAE, inInitDAE, inInitDAE_lambda0, inRemovedInitialEquationLst, inClassName, filenamePrefix, inString11, functions, externalFunctionIncludes, includeDirs, libs,libPaths, program, simSettingsOpt, recordDecls, literals, args);

    case _ algorithm
      true := Flags.isSet(Flags.HPCOM);

      // either generate code for profiling or for parallel simulation
      //bcall(not stringEq("none",Flags.getConfigString(Flags.PROFILING_LEVEL)),print,"Deactivate profiling if you want to simulate in parallel.\n");
      //_ = bcallret2((not stringEq("none",Flags.getConfigString(Flags.PROFILING_LEVEL))) and (not stringEq("all_perf",Flags.getConfigString(Flags.PROFILING_LEVEL))),FlagsUtil.set,Flags.HPCOM,false,true);
      //true = stringEq("none",Flags.getConfigString(Flags.PROFILING_LEVEL)) or stringEq("all_perf",Flags.getConfigString(Flags.PROFILING_LEVEL));

      numProc := Flags.getConfigInt(Flags.NUM_PROC);
      true := numProc == 0;
      print("hpcom computes the ideal number of processors. If you want to set the number manually, use the flag +n=_\n");
    then HpcOmSimCodeMain.createSimCode(inBackendDAE, inInitDAE, inInitDAE_lambda0, inRemovedInitialEquationLst, inClassName, filenamePrefix, inString11, functions, externalFunctionIncludes, includeDirs, libs,libPaths,program, simSettingsOpt, recordDecls, literals, args);

    case _ algorithm
      true := Flags.isSet(Flags.HPCOM);

      // either generate code for profiling or for parallel simulation
      //bcall((not stringEq("none",Flags.getConfigString(Flags.PROFILING_LEVEL))) and (not stringEq("all_perf",Flags.getConfigString(Flags.PROFILING_LEVEL))),print,"Deactivate profiling if you want to simulate in parallel.\n");
      //_ = bcallret2(not stringEq("none",Flags.getConfigString(Flags.PROFILING_LEVEL)),FlagsUtil.set,Flags.HPCOM,false,true);
      //true = stringEq("none",Flags.getConfigString(Flags.PROFILING_LEVEL)) or stringEq("all_perf",Flags.getConfigString(Flags.PROFILING_LEVEL));

      numProc := Flags.getConfigInt(Flags.NUM_PROC);
      true := (numProc > 0);
    then HpcOmSimCodeMain.createSimCode(inBackendDAE, inInitDAE, inInitDAE_lambda0, inRemovedInitialEquationLst, inClassName, filenamePrefix, inString11, functions, externalFunctionIncludes, includeDirs, libs, libPaths,program,simSettingsOpt, recordDecls, literals, args);

    else algorithm
      (tmpSimCode, _) := SimCodeUtil.createSimCode(inBackendDAE, inInitDAE, inInitDAE_lambda0, inRemovedInitialEquationLst, inClassName, filenamePrefix, inString11, functions, externalFunctionIncludes, includeDirs, libs,libPaths,program, simSettingsOpt, recordDecls, literals, args, isFMU=isFMU, FMUVersion=FMUVersion, fmuTargetName=fmuTargetName, inFMIDer=inFMIDer);
    then tmpSimCode;
  end matchcontinue;
end createSimCode;

function generateModelCodeNewBackend
  input NBackendDAE.BackendDAE bdae;
  input Absyn.Path className;
  input String fileNamePrefix;
  input Option<SimCode.SimulationSettings> simSettingsOpt;
  input TranslateModelKind kind = TranslateModelKind.NORMAL() "FMU() to generate an FMU instead of a simulation";
  output list<String> libs;
  output String fileDir;
  output Real timeSimCode = 0.0;
  output Real timeTemplates = 0.0;
  output AvlTreePathFunction.Tree oldFunctionTree;
protected
  Integer numCheckpoints;
  NSimCode.SimCode simCode;
  SimCode.SimCode oldSimCode;
algorithm
  numCheckpoints := ErrorExt.getNumCheckpoints();
  StackOverflow.clearStacktraceMessages();
  try
    System.realtimeTick(ClockIndexes.RT_CLOCK_SIMCODE);
    (simCode, oldFunctionTree) := NSimCode.SimCode.create(bdae, className, fileNamePrefix, simSettingsOpt, SymbolTable.getAbsyn());
    if Flags.isSet(Flags.DUMP_SIMCODE) then
      print(NSimCode.SimCode.toString(simCode));
    end if;
    (fileDir, libs) := NSimCode.SimCode.getDirectoryAndLibs(simCode);
    setGlobalRoot(Global.timeIndependentVars, NONE());
    setGlobalRoot(Global.timeAliasVars, NONE());
    setGlobalRoot(Global.jacobianOffsets, {});
    oldSimCode := NSimCode.SimCode.convert(simCode);
    if Flags.isSet(Flags.DUMP_SIMCODE) then
      SimCodeUtil.dumpSimCodeDebug(oldSimCode);
    end if;
    timeSimCode := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMCODE);

    ExecStat.execStat("SimCode");

    if Flags.isSet(Flags.SERIALIZED_SIZE) then
      serializeNotify(oldSimCode, "SimCode");
      ExecStat.execStat("Serialize simCode");
    end if;

    System.realtimeTick(ClockIndexes.RT_CLOCK_TEMPLATES);
    () := match kind
      local String fmuType, fmuTarget;
      case TranslateModelKind.FMU(kind = fmuType, targetName = fmuTarget) algorithm
        // The FMU model interface source files are written into the FMU's tmp
        // sources directory; mirror the old backend (see createSimCode).
        oldSimCode.fmuTargetName := fmuTarget;
        oldSimCode.fullPathPrefix := Util.hashFileNamePrefix(fileNamePrefix) + ".fmutmp/sources/";
        // cref -> value reference map used by the FMU model interface templates (lookupVR).
        oldSimCode.valueReferences := SimCodeUtil.getValueReferenceMapping(oldSimCode.modelInfo);
        // Minimal ModelStructure (state derivatives + outputs) so an FMI master
        // can drive Model Exchange integration. TODO: add dependencies.
        oldSimCode.modelStructure := SimCodeUtil.createMinimalFMIModelStructure(oldSimCode.modelInfo);
        callTargetTemplatesFMU(oldSimCode, Config.simCodeTarget(), FMI.getFMIVersionString(), fmuType, SymbolTable.getAbsyn(), kind.translateOnly);
      then ();
      else algorithm
        callTargetTemplates(oldSimCode, Config.simCodeTarget());
      then ();
    end match;
    timeTemplates := System.realtimeTock(ClockIndexes.RT_CLOCK_TEMPLATES);
    ExecStat.execStat("Templates");
  else
    setGlobalRoot(Global.stackoverFlowIndex, NONE());
    ErrorExt.rollbackNumCheckpoints(ErrorExt.getNumCheckpoints()-numCheckpoints);
    Error.addInternalError(StackOverflow.errorPrefix() + " in " + getInstanceName() + "...\n" + stringDelimitList(StackOverflow.readableStacktraceMessages(), "\n"), sourceInfo());
    /* Do not fail or we can loop too much */
    StackOverflow.clearStacktraceMessages();
    fail();
  end try annotation(__OpenModelica_stackOverflowCheckpoint=true);
end generateModelCodeNewBackend;

protected
partial function PartialRunTpl
  output tuple<Boolean,list<String>> res;
end PartialRunTpl;

partial function FuncText
  input Tpl.Text txt;
  output Tpl.Text out_txt;
end FuncText;

function runTplWriteFile
  extends PartialRunTpl;
  input FuncText func;
  input String file;
protected
  Integer nErr;
algorithm
  res := (false,{});
  try
    SimCodeCodegenUtil.resetFunctionIndex();
    SimCodeFunctionUtil.codegenResetTryThrowIndex();
    if /*Config.acceptMetaModelicaGrammar() or*/ Flags.isSet(Flags.GEN_DEBUG_SYMBOLS) then
      Tpl.textFileConvertLines(Tpl.tplCallWithFailErrorNoArg(func), file);
    else
      nErr := Error.getNumErrorMessages();
      Tpl.closeFile(Tpl.tplCallWithFailErrorNoArg(func,Tpl.redirectToFile(Tpl.emptyTxt, file)));
      Tpl.failIfTrue(Error.getNumErrorMessages() > nErr);
    end if;
    res := (true,SimCodeUtil.getFunctionIndex());
  else
  end try;
end runTplWriteFile;

function runTpl
  extends PartialRunTpl;
  input FuncText func;
algorithm
  res := (false,{});
  try
    SimCodeCodegenUtil.resetFunctionIndex();
    SimCodeFunctionUtil.codegenResetTryThrowIndex();
    Tpl.tplCallWithFailErrorNoArg(func);
    res := (true,SimCodeUtil.getFunctionIndex());
  else
  end try;
end runTpl;

// TODO: use another switch ... later make it first class option like -target or so
protected function callTargetTemplates "
  Generate target code by passing the SimCode data structure to templates."
  input SimCode.SimCode inSimCode;
  input String target;
protected
  SimCode.SimCode simCode = if target == "C" or target == "wasm-jit" or target == "wasm" then SimCodeUtil.startValuesFromInitialEquations(inSimCode, fmu=false) else inSimCode;
  SimCode.SimCode infoSimCode "also has the initial equations that start values replace";
  partial function Func
    input Tpl.Text txt;
    input SimCode.SimCode a_simCode;
    output Tpl.Text out_txt;
  end Func;
  partial function FuncText
    input Tpl.Text txt;
    output Tpl.Text out_txt;
  end FuncText;
  partial function BoolFunc
    input Tpl.Text txt;
    input SimCode.SimCode a_simCode;
    output Tpl.Text out_txt;
  end BoolFunc;
  Func func;
  Tpl.Text txt;

  function runToStr
    extends PartialRunTpl;
    input Func func;
    partial function Func
      output String str;
    end Func;
  algorithm
    res := (false,{});
    try
      SimCodeCodegenUtil.resetFunctionIndex();
      SimCodeFunctionUtil.codegenResetTryThrowIndex();
      func();
      res := (true,SimCodeUtil.getFunctionIndex());
    else
    end try;
  end runToStr;

  function runCodegenFunc
    input PartialRunTpl func;
    output tuple<Boolean,list<String>> res;
  protected
    Boolean b;
  algorithm
    res as (b,_) := func();
    if not b then
      Error.addInternalError(System.dladdr(func) + " failed\n", sourceInfo());
    end if;
    if ErrorExt.getNumMessages() > 0 then
      ErrorExt.moveMessagesToParentThread();
    end if;
  end runCodegenFunc;

  function runToBoolean
    input Func func;
    output tuple<Boolean,list<String>> res;
  protected
    partial function Func
      output Boolean b;
    end Func;
  algorithm
    res := (func(),{});
  end runToBoolean;


  AvlSetString.Tree generatedObjects=AvlSetString.EMPTY();
algorithm
  if target == "C" and Flags.getConfigBool(Flags.TUNABLE_PARAMETERS) then
    simCode := ParamDeps.add(simCode);
  end if;
  infoSimCode := simCode;
  infoSimCode.initialEquations := inSimCode.initialEquations;
  infoSimCode.initialEquations_lambda0 := inSimCode.initialEquations_lambda0;
  setGlobalRoot(Global.optionSimCode, SOME(simCode));
  SimCodeFunctionUtil.setTrivialRecords(simCode.recordDecls);
  () := match target
    local
      String str, guid;
      list<PartialRunTpl> codegenFuncs;
      Integer numThreads, n;
      list<tuple<Boolean,list<String>>> res = {};
      list<String> strs, tmp, matches;
      String esp32Dir;

    case "Cpp"
      algorithm
        callTargetTemplatesCPP(simCode);
        for str in {"CalcHelperMain.o\n",".so\n"} loop
          generatedObjects := AvlSetString.add(generatedObjects, "OMCpp" + simCode.fileNamePrefix + str);
        end for;
      then ();

    case "C"
      algorithm
        guid := System.getUUIDStr();

        System.realtimeTick(ClockIndexes.RT_PROFILER0);
        codegenFuncs := {};
        codegenFuncs := (function runToBoolean(func=function SerializeInitXML.simulationInitFileReturnBool(simCode=simCode, guid=guid))) :: codegenFuncs;
        if Flags.getConfigBool(Flags.TUNABLE_PARAMETERS) then
          SerializeFmuInit.writeParamDeps(simCode.paramDeps, simCode.fileNamePrefix + "_paramdeps.bin");
        elseif System.regularFileExists(simCode.fileNamePrefix + "_paramdeps.bin") then
          System.removeFile(simCode.fileNamePrefix + "_paramdeps.bin");
        end if;
        codegenFuncs := (function runTpl(func=function CodegenC.translateModel(in_a_simCode=simCode))) :: codegenFuncs;
        for f in {
          // external objects
          (CodegenC.simulationFile_exo, "_01exo.c"),
          // non-linear systems
          (CodegenC.simulationFile_nls, "_02nls.c"),
          (CodegenC.simulationFile_lsy, "_03lsy.c"),
          (CodegenC.simulationFile_set, "_04set.c"),
          (CodegenC.simulationFile_evt, "_05evt.c"),
          (CodegenC.simulationFile_inz, "_06inz.c"),
          (CodegenC.simulationFile_dly, "_07dly.c"),
          (CodegenC.simulationFile_bnd, "_08bnd.c"),
          (CodegenC.simulationFile_alg, "_09alg.c"),
          (CodegenC.simulationFile_asr, "_10asr.c"),
          (CodegenC.simulationFile_jac, "_12jac.c"),
          (CodegenC.simulationFile_jac_header, "_12jac.h"),
          (CodegenC.simulationFile_opt, "_13opt.c"),
          (CodegenC.simulationFile_opt_header, "_13opt.h"),
          (CodegenC.simulationFile_lnz, "_14lnz.c"),
          (CodegenC.simulationFile_syn, "_15syn.c"),
          (CodegenC.simulationFile_dae, "_16dae.c"),
          (CodegenC.simulationFile_dae_header, "_16dae.h"),
          (CodegenC.simulationFile_spd, "_18spd.c"),
          (CodegenC.simulationHeaderFile, "_model.h")
        } loop
          (func,str) := f;
          codegenFuncs := (function runTplWriteFile(func=function func(a_simCode=simCode), file=simCode.fileNamePrefix + str)) :: codegenFuncs;
          (n,matches) := System.regex(str, "\\(.*\\)[.]c$", 2, false, false);
          if n==2 then
            _::str::_ := matches;
            generatedObjects := AvlSetString.add(generatedObjects, simCode.fileNamePrefix + str + ".o\n");
          end if;
        end for;
        for str in {"_11mix.o\n","_functions.o\n","_info.json\n","_init.xml\n"} loop
          generatedObjects := AvlSetString.add(generatedObjects, simCode.fileNamePrefix + str);
        end for;
        codegenFuncs := (function runTpl(func=function CodegenC.simulationFile_mixAndHeader(a_simCode=simCode, a_modelNamePrefix=simCode.fileNamePrefix))) :: codegenFuncs;
        codegenFuncs := (function runTplWriteFile(func=function CodegenC.simulationFile(in_a_simCode=simCode, in_a_guid=guid, in_a_isModelExchangeFMU=""), file=simCode.fileNamePrefix + ".c")) :: codegenFuncs;
        codegenFuncs := (function runTplWriteFile(func=function CodegenC.simulationFunctionsFile(a_filePrefix=simCode.fileNamePrefix, a_functions=simCode.modelInfo.functions, a_genericCalls=simCode.generic_loop_calls), file=simCode.fileNamePrefix + "_functions.c")) :: codegenFuncs;

        codegenFuncs := (function runToStr(func=function SerializeSparsityPattern.serialize(code=simCode))) :: codegenFuncs;
        codegenFuncs := (function runToStr(func=function SerializeModelInfo.serialize(code=infoSimCode, withOperations=Flags.isSet(Flags.INFO_XML_OPERATIONS)))) :: codegenFuncs;

        if Flags.getConfigBool(Flags.PARMODAUTO) then
          codegenFuncs := (function runToStr(func=function SerializeTaskSystemInfo.serializeParMod(code=simCode, withOperations=Flags.isSet(Flags.INFO_XML_OPERATIONS)))) :: codegenFuncs;
          generatedObjects := AvlSetString.add(generatedObjects, simCode.fileNamePrefix + "_ode.json\n");
        end if;

        if Autoconf.os == "Windows_NT" then
          codegenFuncs := (function runToStr(func=function SimCodeUtil.generateRunnerBatScript(code=simCode))) :: codegenFuncs;
        end if;

        // Test the parallel code generator in the test suite. Should give decent results given that the task is disk-intensive.
        numThreads := max(1, if Testsuite.isRunning() then min(2, System.numProcessors()) else Config.noProc());
        if (not Flags.isSet(Flags.PARALLEL_CODEGEN)) or numThreads==1 then
          res := list(codegen_func() for codegen_func in codegenFuncs);
        else
          res := System.launchParallelTasks(numThreads, codegenFuncs, runCodegenFunc);
        end if;
        strs := {};
        for tpl in res loop
          (true,tmp) := tpl;
          strs := List.append_reverse(tmp, strs);
        end for;
        strs := listReverse(strs);
        // Some files are only sometimes generated, like initialization when it has >2000 equations
        for str in strs loop
          (n,matches) := System.regex(str, "\\(.*\\)[.]c$", 2, false, false);
          if n==2 then
            _::str::_ := matches;
            generatedObjects := AvlSetString.add(generatedObjects, simCode.fileNamePrefix + str + ".o\n");
          end if;
        end for;
        // write the makefile last!
        Tpl.closeFile(Tpl.tplCallWithFailError3(CodegenC.simulationMakefile,Config.simulationCodeTarget(),simCode,strs,txt=Tpl.redirectToFile(Tpl.emptyTxt, simCode.fileNamePrefix+".makefile")));
      then ();

    case "ExperimentalEmbeddedC"
      algorithm
        System.realtimeTick(ClockIndexes.RT_PROFILER0);
        codegenFuncs := {};
        for f in {
          (CodegenEmbeddedC.mainFile, "_main.c")
        } loop
          (func,str) := f;
          codegenFuncs := (function runTplWriteFile(func=function func(a_simCode=simCode), file=simCode.fileNamePrefix + str)) :: codegenFuncs;
        end for;

        // Test the parallel code generator in the test suite. Should give decent results given that the task is disk-intensive.
        numThreads := max(1, if Testsuite.isRunning() then min(2, System.numProcessors()) else Config.noProc());
        if (not Flags.isSet(Flags.PARALLEL_CODEGEN)) or numThreads==1 then
          res := list(func() for func in codegenFuncs);
        else
          res := System.launchParallelTasks(numThreads, codegenFuncs, runCodegenFunc);
        end if;
        strs := {};
        for tpl in res loop
          (true,tmp) := tpl;
          strs := List.append_reverse(tmp, strs);
        end for;
        strs := listReverse(strs);
        // write the makefile last!
      then ();

    case "ESP32"
      algorithm
        System.realtimeTick(ClockIndexes.RT_PROFILER0);
        // The generated project is an ESP-IDF one, which has to be laid out as
        // a project directory holding a main component.
        esp32Dir := simCode.fileNamePrefix + "_esp32";
        if not Util.createDirectoryTree(esp32Dir + "/main") then
          Error.addInternalError("Failed to create directory " + esp32Dir + "/main", sourceInfo());
          fail();
        end if;
        runTplWriteFile(func = function CodegenESP32.projectCMakeFile(a_simCode=simCode),
                        file = esp32Dir + "/CMakeLists.txt");
        runTplWriteFile(func = function CodegenESP32.componentCMakeFile(a_simCode=simCode),
                        file = esp32Dir + "/main/CMakeLists.txt");
        runTplWriteFile(func = function CodegenESP32.sdkconfigFile(a_simCode=simCode),
                        file = esp32Dir + "/sdkconfig.defaults");
        runTplWriteFile(func = function CodegenESP32.modelHeaderFile(a_simCode=simCode),
                        file = esp32Dir + "/main/" + simCode.fileNamePrefix + "_model.h");
        runTplWriteFile(func = function CodegenESP32.modelSourceFile(a_simCode=simCode),
                        file = esp32Dir + "/main/" + simCode.fileNamePrefix + "_model.c");
        runTplWriteFile(func = function CodegenESP32.appMainFile(a_simCode=simCode),
                        file = esp32Dir + "/main/main.c");
        runTplWriteFile(func = function CodegenESP32.readmeFile(a_simCode=simCode),
                        file = esp32Dir + "/README.md");
      then ();

    case "XML" algorithm
      Tpl.tplNoret(CodegenXML.translateModel, simCode);
    then ();

    case "wasm-jit" algorithm
      // translateModel records the lowering error and fails, so the message
      // surfaces (getErrorString / OMEdit) instead of a later "no prepared model".
      CodegenWasmJit.translateModel(simCode);
      writeExternalFunctionsFile(simCode);
      // The wasm module carries its own metadata; *_init.xml is only read by
      // OMEdit's variable browser and *_info.json only by its transformational
      // debugger, so the latter is written only when debugging is asked for
      // (OMEdit passes -d=infoXmlOperations when Generate Operations is on).
      if Flags.isSet(Flags.OMEDIT) then
        guid := System.getUUIDStr();
        SerializeInitXML.simulationInitFile(simCode, guid);
      end if;
      if Flags.isSet(Flags.INFO_XML_OPERATIONS) then
        SerializeModelInfo.serialize(infoSimCode, true);
      elseif System.regularFileExists(simCode.fileNamePrefix + "_info.json") then
        // a previous run's, which would describe another translation
        System.removeFile(simCode.fileNamePrefix + "_info.json");
      end if;
    then ();

    case "wasm" algorithm
      // Standalone WASI command module (merged model + runtime); run on the
      // desktop with wasmtime. The module carries its own metadata, so no
      // _init.xml is needed for a CLI simulate. emitStandalone records the error
      // and fails if lowering fails, instead of emitting a silent empty module.
      CodegenWasmJit.emitStandalone(simCode);
    then ();

    case "None"
    then ();

    else algorithm
      str := "Unknown template target: " + target;
      Error.addMessage(Error.INTERNAL_ERROR, {str});
    then fail();
  end match;
  if Testsuite.isRunning() then
    System.appendFile(Testsuite.getTempFilesFile(), stringAppendList(AvlSetString.listKeys(generatedObjects)));
  end if;
  setGlobalRoot(Global.optionSimCode, NONE());
end callTargetTemplates;

protected function writeExternalFunctionsFile
  "Writes <prefix>_external_functions.json, the names of the external functions
   the model calls, as the C target does. OMEdit checks it before a run."
  input SimCode.SimCode simCode;
protected
  list<String> names = {};
algorithm
  for fn in simCode.modelInfo.functions loop
    names := match fn
      case SimCodeFunction.EXTERNAL_FUNCTION() then ("\"" + fn.extName + "\"") :: names;
      else names;
    end match;
  end for;
  System.writeFile(simCode.fileNamePrefix + "_external_functions.json",
                   "[\n" + stringDelimitList(listReverse(names), ",\n") + "\n]");
end writeExternalFunctionsFile;

protected function callTargetTemplatesCPP
  input SimCode.SimCode iSimCode;
algorithm
  if(Flags.isSet(Flags.HPCOM)) then
    Tpl.tplNoret(CodegenCppHpcom.translateModel, iSimCode);
  else
    Tpl.tplNoret(CodegenCpp.translateModel, iSimCode);
  end if;
end callTargetTemplatesCPP;

protected function visualizationCadFiles
  "Absolute paths of the CAD files referenced as shape types in the visxml, so the
   exported FMU can embed them (a portable FMU cannot resolve the modelica:// URIs
   on another machine)."
  input String visualXmlFile;
  output list<String> paths = {};
protected
  Absyn.Program program;
  Boolean prevType = false;
  String low, path;
algorithm
  if not System.regularFileExists(visualXmlFile) then
    return;
  end if;
  program := SymbolTable.getAbsyn();
  // strtok on "<>" yields the type text as the token right after each "type".
  for tok in System.strtok(System.readFile(visualXmlFile), "<>") loop
    if prevType then
      low := System.tolower(tok);
      if StringUtil.endsWith(low, ".dxf") or StringUtil.endsWith(low, ".stl") or
         StringUtil.endsWith(low, ".obj") or StringUtil.endsWith(low, ".3ds") then
        if StringUtil.startsWith(low, "modelica:/") then
          path := ProgramUtil.getFullPathFromUri(program, tok, true);
        elseif System.stringFind(tok, "file://") == 0 then
          path := substring(tok, 8, stringLength(tok));
        else
          path := tok;
        end if;
        if not listMember(path, paths) then
          paths := path :: paths;
        end if;
      end if;
    end if;
    prevType := stringEqual(tok, "type");
  end for;
  paths := listReverse(paths);
end visualizationCadFiles;

protected function fmuTranslationKind
  "What of `fmuType` a translation depends on. `introduceOutputRealDerivatives` is
   added for a pure Co-Simulation export and nothing else, so me and me_cs share
   one translation."
  input String FMUType;
  output String kind = if FMI.isFMICSType(FMUType) and not FMI.isFMIMEType(FMUType) then "cs" else "other";
end fmuTranslationKind;

protected function fmuTranslationFlags
  "The flag state a translation depends on, copied because Flags hands out the
   live arrays.

   BUILDING_MODEL is normalised out: `translateModelCallBackendOB` sets it on
   itself and the scripting wrapper's `saveFlags` clears it again, so a snapshot
   taken during a translation never matches one taken before the next. Another
   flag a translation sets on itself would only make the export miss, which is
   the safe direction."
  output array<Boolean> debugFlags;
  output array<Flags.FlagData> configFlags;
protected
  Integer buildingModel;
algorithm
  Flags.FLAGS(debugFlags = debugFlags, configFlags = configFlags) := Flags.getFlags();
  debugFlags := arrayCopy(debugFlags);
  configFlags := arrayCopy(configFlags);
  Flags.CONFIG_FLAG(index = buildingModel) := Flags.BUILDING_MODEL;
  arrayUpdate(configFlags, buildingModel, Flags.BOOL_FLAG(false));
end fmuTranslationFlags;

public function keepFmuTranslation
  "Remember this translation for the buildModelFMU that follows. The Absyn program
   is kept by reference, since its identity is exactly the staleness test."
  input SimCode.SimCode simCode;
  input String FMUVersion;
  input String FMUType;
  input Absyn.Path className;
protected
  array<Boolean> debugFlags;
  array<Flags.FlagData> configFlags;
algorithm
  (debugFlags, configFlags) := fmuTranslationFlags();
  setGlobalRoot(Global.fmuTranslation, SOME(FMU_TRANSLATION(simCode, FMUVersion, fmuTranslationKind(FMUType),
    className, SymbolTable.getAbsyn(), debugFlags, configFlags)));
end keepFmuTranslation;

protected function sameFmuSettings
  "Whether two SimulationSettings describe the same translation. `method` is left
   out: it reaches the model kernel and not modelDescription.xml, and the emitter
   re-lowers the kernel for a method the kept one was not built with — so choosing
   a Co-Simulation solver at export costs a lowering rather than a translation."
  input Option<SimCode.SimulationSettings> a;
  input Option<SimCode.SimulationSettings> b;
  output Boolean same;
protected
  SimCode.SimulationSettings x, y;
algorithm
  same := match (a, b)
    case (SOME(x), SOME(y))
      algorithm
        x.method := "";
        y.method := "";
      then valueEq(x, y);
    case (NONE(), NONE()) then true;
    else false;
  end match;
end sameFmuSettings;

public function fmuTranslationFor
  "The kept translation when it is the one this export needs: same class, same FMI
   version, same kind of interface and the same experiment, translated from the
   program still loaded and under the flags still set. NONE() otherwise, and then
   the caller translates."
  input String FMUVersion;
  input String FMUType;
  input Absyn.Path className;
  input Option<SimCode.SimulationSettings> settings;
  output Option<SimCode.SimCode> simCode = NONE();
protected
  array<Boolean> debugFlags;
  array<Flags.FlagData> configFlags;
  Option<FmuTranslation> kept = getGlobalRoot(Global.fmuTranslation) "getGlobalRoot is untyped: the match subject needs a declared type";
algorithm
  () := match kept
    local
      FmuTranslation t;
    case SOME(t as FMU_TRANSLATION())
      guard AbsynUtil.pathEqual(t.className, className)
            and t.FMUVersion == FMUVersion
            and t.kind == fmuTranslationKind(FMUType)
            and referenceEq(t.ast, SymbolTable.getAbsyn())
            and sameFmuSettings(t.simCode.simulationSettingsOpt, settings)
      algorithm
        (debugFlags, configFlags) := fmuTranslationFlags();
        if Array.isEqual(t.debugFlags, debugFlags) and Array.isEqual(t.configFlags, configFlags) then
          simCode := SOME(t.simCode);
        end if;
      then ();
    else ();
  end match;
end fmuTranslationFor;

public function wasmFMUSimulationFlagsJson
  "The resources/<prefix>_flags.json a wasm FMU ships, the same one the C export
   does. The emitter applies its `s` flag at export, since the component is linked
   against one solver and cannot pick another at run time."
  input SimCode.SimCode simCode;
  output String json;
algorithm
  json := match simCode.fmiSimulationFlags
    local
      SimCode.FmiSimulationFlags flags;
      String path;
    case SOME(SimCode.FMI_SIMULATION_FLAGS_FILE(path=path)) then System.readFile(path);
    case SOME(flags as SimCode.FMI_SIMULATION_FLAGS()) then
      Tpl.textString(CodegenFMUCommon.fmuSimulationFlagsFile(Tpl.emptyTxt, flags));
    else "";
  end match;
end wasmFMUSimulationFlagsJson;

public function emitWasmFMU
  "Render the FMI metadata and write the self-contained <name>.fmu: link the model
   kernel with the adapter into an fmi-ls-wasm component (host-free, all in Rust —
   no external wasm-merge/zip). Called either straight after the translation or,
   when translateModelFMU already did that translation, against the SimCode it
   kept — so the export is a link and an XML render rather than a second
   translation."
  input SimCode.SimCode simCode;
  input String FMUVersion;
  input String FMUType;
  input Absyn.Program program;
protected
  String guid, modelDescriptionStr, simulationFlagsJson;
  String lsDaeManifestStr = "";
  String fmutmp = "", terminalsDir = "", documentationDir = "", modelIcon = "";
  list<SimCode.FmiTerminal> terminals;
  // `--fmuDirectory`: an export for an OpenModelica importer, which reads the
  // model description and the artifact and nothing else.
  Boolean bareExport = Flags.getConfigBool(Flags.FMU_DIRECTORY);
algorithm
  // The templates look the SimCode up through getSimCode(); an export off a kept
  // translation has no callTargetTemplatesFMU around it to have set it.
  setGlobalRoot(Global.optionSimCode, SOME(simCode));
  SimCodeFunctionUtil.setTrivialRecords(simCode.recordDecls);
  guid := System.getUUIDStr();
  if not bareExport then
    // The C export's scratch directory, which terminalsAndIcons/ and documentation/
    // are staged in; old contents would be shipped verbatim.
    fmutmp := Util.hashFileNamePrefix(simCode.fileNamePrefix) + ".fmutmp";
    if System.directoryExists(fmutmp) and not System.removeDirectory(fmutmp) then
      Error.addInternalError("Failed to remove directory: " + fmutmp, sourceInfo());
      fail();
    end if;
  end if;
  // The same templates the C target uses, so the XML is byte-identical to it. No
  // sourceFiles: a wasm FMU carries no C. The XML declaration comes from
  // fmuModelDescriptionFile, which the C target reaches these through.
  System.realtimeTick(ClockIndexes.RT_CLOCK_FMU_TEMPLATES);
  if FMI.isFMIVersion20(FMUVersion) then
    modelDescriptionStr := "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n" + Tpl.textString(
      CodegenFMU2.fmiModelDescription(Tpl.emptyTxt, simCode, guid, FMUType, {}));
  else
    modelDescriptionStr := "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n" + Tpl.textString(
      CodegenFMU3.fmiModelDescription(Tpl.emptyTxt, simCode, guid, FMUType, {}));
    ExecStat.execStat("FMU modelDescription.xml");
    if isSome(simCode.daeModeData) and FMI.isFMIMEType(FMUType) then
      lsDaeManifestStr := "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n" + Tpl.textString(
        CodegenFMU3.fmiLsDaeManifest(Tpl.emptyTxt, simCode));
      Error.addMessage(Error.FMU_EXPORT_FMI_LS_DAE_DRAFT,
        {SimCodeCodegenUtil.FMI_LS_DAE_VERSION, SimCodeUtil.FMI_LS_DAE_DRAFT_DATE, SimCodeUtil.FMI_LS_DAE_DRAFT_COMMIT});
      ExecStat.execStat("FMU fmi-ls-manifest.xml");
    end if;
  end if;
  // terminalsAndIcons/ by the C target's route: SimCode writes the XML, then the
  // OMGraphics renderer adds the <GraphicalRepresentation> and the icons beside it.
  if not bareExport then
    terminalsDir := fmutmp + "/terminalsAndIcons/";
    terminals := SimCodeCodegenUtil.getFMI3Terminals(simCode, FMI.isFMIVersion20(FMUVersion));
    if not listEmpty(terminals) then
      Util.createDirectoryTree(terminalsDir);
      System.writeFile(terminalsDir + "terminalsAndIcons.xml",
                       Tpl.textString(CodegenFMU3.fmiTerminalsAndIcons(Tpl.emptyTxt, terminals)));
    end if;
    CevalScriptBackend.generateFMI3GraphicalRepresentation(simCode.modelInfo.name, fmutmp, simCode.fileNamePrefix, modelPng = FMI.isFMIVersion20(FMUVersion));
    if not System.directoryExists(terminalsDir) then
      terminalsDir := "";
    end if;
    if System.regularFileExists(fmutmp + "/model.png") then
      modelIcon := fmutmp + "/model.png";
    end if;
    ExecStat.execStat("FMU terminalsAndIcons.xml");
  end if;
  // After the icons, so the page references the one terminalsAndIcons/ holds.
  if not bareExport and writeFMUDocumentation(program, simCode, FMUVersion, fmutmp) then
    documentationDir := fmutmp + "/documentation/";
    ExecStat.execStat("FMU documentation");
  end if;
  System.realtimeAccumulate(ClockIndexes.RT_CLOCK_FMU_TEMPLATES);
  simulationFlagsJson := wasmFMUSimulationFlagsJson(simCode);
  if FMI.isFMIMEType(FMUType) and FMI.isFMICSType(FMUType) then
    CodegenWasmJit.emitMeCsFmu(simCode, simCode.fmuTargetName + ".fmu", guid, modelDescriptionStr, lsDaeManifestStr, documentationDir, terminalsDir, modelIcon, simulationFlagsJson);
  elseif FMI.isFMICSType(FMUType) then
    CodegenWasmJit.emitCsFmu(simCode, simCode.fmuTargetName + ".fmu", guid, modelDescriptionStr, lsDaeManifestStr, documentationDir, terminalsDir, modelIcon, simulationFlagsJson);
  else
    CodegenWasmJit.emitMeFmu(simCode, simCode.fmuTargetName + ".fmu", guid, modelDescriptionStr, lsDaeManifestStr, documentationDir, terminalsDir, modelIcon, simulationFlagsJson);
  end if;
  setGlobalRoot(Global.optionSimCode, NONE());
end emitWasmFMU;

protected function callTargetTemplatesFMU
"Generate target code by passing the SimCode data structure to templates."
  input SimCode.SimCode inSimCode;
  input String target;
  input String FMUVersion;
  input String FMUType;
  input Absyn.Program program;
  input Boolean translateOnly = false "keep the translation in memory instead of writing the FMU";
protected
  SimCode.SimCode simCode = SimCodeUtil.addFMI3Figures(inSimCode, FMUVersion);
  SimCode.SimCode infoSimCode "also has the initial equations that start values replace";
  // "wasm" is the standalone simulation target and has no FMU export of its own;
  // an FMU built under it is the same fmi-ls-wasm component "wasm-jit" emits.
  String fmuTarget = if target == "wasm" then "wasm-jit" else target;
algorithm
  if (fmuTarget == "C" or fmuTarget == "wasm-jit") and (FMI.isFMIVersion20(FMUVersion) or FMI.isFMIVersion30(FMUVersion)) then
    simCode := SimCodeUtil.startValuesFromInitialEquations(simCode, fmu=true);
    simCode := ParamDeps.add(simCode);
  end if;
  infoSimCode := simCode;
  infoSimCode.initialEquations := inSimCode.initialEquations;
  infoSimCode.initialEquations_lambda0 := inSimCode.initialEquations_lambda0;

  setGlobalRoot(Global.optionSimCode, SOME(simCode));
  SimCodeFunctionUtil.setTrivialRecords(simCode.recordDecls);
  () := match (simCode,fmuTarget)
    local
      String str, newdir, newpath, resourcesDir, dirname, fileName;
      String fmutmp;
      String guid;
      list<SimCode.FmiTerminal> terminals;
      Boolean b;
      Boolean needSundials = false;
      String fileprefix, fileNamePrefixHash;
      String install_include_omc_dir, install_include_omc_c_dir, install_share_buildproject_dir, install_fmu_sources_dir, fmu_tmp_sources_dir;
      String cmakelistsStr;
      Boolean daeModeFmu, needIda;
      String modelDefinesHeaderStr;
      String fmu_dummy_include_defines;
      String needModelicaExternalC, cmakeCode;
      String fmu_solver_defines = "";
      list<String> model_desc_src_files, fmi2HeaderFiles, modelica_standard_table_sources, zlib_sources;
      list<String> dgesv_sources, cminpack_sources, simrt_c_sundials_sources, simrt_linear_solver_sources, simrt_non_linear_solver_sources, solver_library_sources;
      list<String> simrt_mixed_solver_sources, fmi_export_files, model_gen_files, model_all_gen_files, shared_source_files;
      list<String> rust_crate_roots;
      list<String> simrt_c_sources;
      Boolean rustRuntime, rustFmi, coSimulation;
      Boolean withFMI2 = Flags.getConfigBool(Flags.FMU_WITH_FMI2);
      SimCode.VarInfo varInfo;
    case (SimCode.SIMCODE(),"wasm-jit")
      algorithm
        // Keep the translation either way: the export that follows — a second one
        // of this model, or the first after a translateModelFMU — then links an
        // adapter onto this kernel instead of translating again.
        if translateOnly then
          CodegenWasmJit.translateFmu(simCode, FMUType, wasmFMUSimulationFlagsJson(simCode));
        else
          emitWasmFMU(simCode, FMUVersion, FMUType, program);
        end if;
        keepFmuTranslation(simCode, FMUVersion, FMUType, simCode.modelInfo.name);
      then ();

    case (SimCode.SIMCODE(),"C")
      algorithm
        fileNamePrefixHash := Util.hashFileNamePrefix(simCode.fileNamePrefix);
        fmutmp := fileNamePrefixHash + ".fmutmp";
        if System.directoryExists(fmutmp) then
          if not System.removeDirectory(fmutmp) then
            Error.addInternalError("Failed to remove directory: " + fmutmp, sourceInfo());
            fail();
          end if;
        end if;
        Util.createDirectoryTree(fmutmp + "/sources/include/");
        resourcesDir := fmutmp + "/resources/";
        Util.createDirectoryTree(resourcesDir);
        for path in simCode.modelInfo.resourcePaths loop
          dirname := System.dirname(path);
          newpath := path;
          // on windows, remove ":" from the path!
          if Autoconf.os == "Windows_NT" then
            dirname := System.stringReplace(dirname, ":", "");
            newpath := System.stringReplace(newpath, ":", "");
          end if;
          newdir := resourcesDir + dirname;
          newpath := resourcesDir + newpath;
          if System.regularFileExists(newpath) or System.directoryExists(newpath) then
            /* Already copied. Maybe one resource loaded a library and this one only a file in the directory */
            continue;
          end if;
          Util.createDirectoryTree(newdir);
          // copy the file or directory
          if not System.copyPath(path, newpath) then
            Error.addInternalError("Failed to copy path " + path + " to " + resourcesDir + dirname, sourceInfo());
          end if;
        end for;

        // Add optional _flags.json to resources
        () := match simCode.fmiSimulationFlags
          local
            String pathToFlagsJson;
          case SOME(SimCode.FMI_SIMULATION_FLAGS_FILE(path=pathToFlagsJson))
            algorithm
            needSundials := true;
            if not System.copyFile(pathToFlagsJson, resourcesDir + simCode.fileNamePrefix + "_flags.json") then
              Error.addInternalError("Failed to copy " + pathToFlagsJson + " to " + resourcesDir + simCode.fileNamePrefix + "_flags.json", sourceInfo());
            end if;
            then();
          else
            then();
          end match;

        // -d=visxml scene as a resource, referenced by the <Visualization>
        // annotation, plus the CAD files it references (a portable FMU cannot rely
        // on the importer having the libraries the modelica:// URIs point at).
        if Flags.isSet(Flags.VISUAL_XML) and System.regularFileExists(simCode.fileNamePrefix + "_visual.xml") then
          if not System.copyFile(simCode.fileNamePrefix + "_visual.xml", resourcesDir + simCode.fileNamePrefix + "_visual.xml") then
            Error.addInternalError("Failed to copy " + simCode.fileNamePrefix + "_visual.xml to " + resourcesDir, sourceInfo());
          end if;
          for cad in visualizationCadFiles(simCode.fileNamePrefix + "_visual.xml") loop
            if System.regularFileExists(cad) and
               not System.copyFile(cad, resourcesDir + System.basename(cad)) then
              Error.addInternalError("Failed to copy CAD file " + cad + " to " + resourcesDir, sourceInfo());
            end if;
          end for;
        end if;

        // FMI 1.0 has no resources; it compiles the generated _init_fmu.c instead.
        if FMUVersion <> "1.0" then
          SerializeFmuInit.write(simCode, resourcesDir + simCode.fileNamePrefix + "_init.bin");
          SerializeFmuInit.writeParamDeps(simCode.paramDeps, resourcesDir + simCode.fileNamePrefix + "_paramdeps.bin");
        end if;

        SerializeSparsityPattern.serialize(simCode);
        for jac in simCode.jacobianMatrices loop
          if not listEmpty(jac.sparsity) then
            fileName := simCode.fileNamePrefix + "_Jac" + jac.matrixName + ".bin";
            if not System.rename(fileName, resourcesDir + fileName) then
              Error.addInternalError("Failed to move " + simCode.fileNamePrefix + "_Jac" + jac.matrixName + ".bin file", sourceInfo());
            end if;
          end if;
        end for;

        SerializeModelInfo.serialize(infoSimCode, Flags.isSet(Flags.INFO_XML_OPERATIONS));
        str := fmutmp + "/sources/" + simCode.fileNamePrefix;
        if FMUVersion == "1.0" then
          b := System.covertTextFileToCLiteral(simCode.fileNamePrefix + "_info.json", str + "_info.c", Flags.getConfigString(Flags.TARGET));
          if not b then
            Error.addMessage(Error.INTERNAL_ERROR, {"System.covertTextFileToCLiteral failed. Could not write " + str + "_info.c\n"});
            fail();
          end if;
        else
          // Add _info.json file to resources/ directory if neither --fmiFilter=blackBox nor --fmiFilter=protected are used
          if Flags.getConfigEnum(Flags.FMI_FILTER) <> Flags.FMI_BLACKBOX and Flags.getConfigEnum(Flags.FMI_FILTER) <> Flags.FMI_PROTECTED then
            fileName := simCode.fileNamePrefix + "_info.json";
            if not System.rename(fileName, resourcesDir + fileName) then
              Error.addInternalError("Failed to move " + simCode.fileNamePrefix + "_info.json file", sourceInfo());
            end if;
          end if;
        end if;

        SimCodeCodegenUtil.resetFunctionIndex();
        varInfo := simCode.modelInfo.varInfo;


        install_include_omc_dir := Settings.getInstallationDirectoryPath() + "/include/omc/";
        install_include_omc_c_dir := install_include_omc_dir + "c/";
        install_share_buildproject_dir :=  Settings.getInstallationDirectoryPath() + "/share/omc/runtime/c/fmi/buildproject/";
        install_fmu_sources_dir := Settings.getInstallationDirectoryPath() + RuntimeSources.fmu_sources_dir;
        fmu_tmp_sources_dir := fmutmp + "/sources/";

        // --simCodeTarget=C+Rust: libSimulationRuntimeRust replaces everything
        // libSimulationRuntimeC provided, the solvers included, so the FMU only
        // compiles the libOpenModelicaRuntimeC half from C. The headers are the
        // same either way -- the generated code and the FMI interface include
        // them whichever runtime is behind them.
        rustRuntime := Config.simCodeRustRuntime();
        // libSimulationRuntimeRust also serves the FMI 2.0 and 3.0 C API, with its
        // own Co-Simulation solvers, in place of fmi-export/*.c and cvode_solver.c.
        rustFmi := rustRuntime;
        simrt_c_sources := if rustRuntime then RuntimeSources.simrt_c_runtime_sources else RuntimeSources.simrt_c_sources;
        // Only worth carrying if the sources survive into the archive; this build
        // links the installed archive either way.
        if rustRuntime and Flags.getConfigEnum(Flags.FMI_SOURCES) <> Flags.FMI_SOURCES_NONE
           and Flags.getConfigEnum(Flags.FMI_FILTER) <> Flags.FMI_BLACKBOX then
          copyFmuRustSources(fmutmp);
          rust_crate_roots := fmuRustCrateRoots(fmutmp + "/sources/", "rust");
        else
          rust_crate_roots := {};
        end if;

        // The simrt c headers are in the include/omc/c directory.
        copyFiles(RuntimeSources.simrt_c_headers, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
        // The simrt C source files are installed to the folder specified by RuntimeSources.fmu_sources_dir. Copy them from there.
        copyFiles(simrt_c_sources, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);

        /*
        * fix issue https://github.com/OpenModelica/OpenModelica/issues/13719
        * copy the fmu runtime external solver sources to support source code cross compilation
        */
        if rustRuntime then
          // dgesv and CMinpack are the Rust runtime's own openmodelica_lapack and
          // minpack crates there.
          dgesv_sources := {};
          cminpack_sources := {};
        else
          // The dgesv headers are in the RuntimeSources.fmu_sources_dir for now since they are not properly installed in the include folder
          copyFiles(RuntimeSources.dgesv_headers, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);
          copyFiles(RuntimeSources.dgesv_sources, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);
          dgesv_sources := RuntimeSources.dgesv_sources;

          // Add CMinpack sources to FMU
          copyFiles(RuntimeSources.cminpack_headers, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);
          copyFiles(RuntimeSources.cminpack_sources, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);
          cminpack_sources := RuntimeSources.cminpack_sources;
        end if;

        // An FMU of a --daeMode model evaluates the residual form with dae_mode.c, which in
        // fmi-ls-dae's ODE mode hands it to the nonlinear solvers (initDAEModeExplicitNLS).
        // Only its Co-Simulation part integrates the residual form, with IDA.
        daeModeFmu := isSome(simCode.daeModeData) and not rustRuntime;
        needIda := daeModeFmu and FMI.isFMICSType(FMUType);
        // The C Co-Simulation interface; it has CVODE also with s:euler, so that
        // _flags.json can select CVODE without a rebuild.
        coSimulation := FMUVersion <> "1.0" and not rustFmi and FMI.isFMICSType(FMUType);

        // The linear and non-linear solvers of the C runtime use SuiteSparse, SUNDIALS
        // and Lis, as in a simulation.
        if rustRuntime then
          simrt_c_sundials_sources := {};
          solver_library_sources := {};
          // A rebuild of the runtime with cargo builds SUNDIALS and KLU from these.
          if not listEmpty(rust_crate_roots) then
            copyFiles(RuntimeSources.solver_library_files, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);
            copyFiles(RuntimeSources.solver_library_ida_files, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);
          end if;
        else
          simrt_c_sundials_sources := List.flatten({RuntimeSources.simrt_c_sundials_sources,
            if coSimulation then RuntimeSources.simrt_c_cvode_sources else {},
            if daeModeFmu then RuntimeSources.simrt_c_dae_mode_sources else {},
            if needIda then RuntimeSources.simrt_c_ida_sources else {}});
          copyFiles(simrt_c_sundials_sources, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);
          copyFiles(RuntimeSources.solver_library_files, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);
          if needIda then
            copyFiles(RuntimeSources.solver_library_ida_files, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);
            solver_library_sources := listAppend(RuntimeSources.solver_library_sources, RuntimeSources.solver_library_ida_sources);
          else
            solver_library_sources := RuntimeSources.solver_library_sources;
          end if;
          // <SourceFiles> are compiled without definitions: omc_simulation_settings.h
          // carries them, and omc_config.h for a runtime source that includes it first.
          fmu_solver_defines := "#define WITH_SUITESPARSE 1" +
            (if coSimulation then "\n#define OMC_FMI_CO_SIMULATION 1" else "") +
            (if daeModeFmu then "\n#define OMC_FMI_DAE_MODE 1" else "") +
            (if needIda then "\n#define OMC_FMI_HAVE_IDA 1" else "");
          System.writeFile(fmu_tmp_sources_dir + "omc_config.h", "#include \"omc_simulation_settings.h\"\n");
        end if;


        simrt_linear_solver_sources := if varInfo.numLinearSystems > 0 and not rustRuntime then RuntimeSources.simrt_linear_solver_sources else {};
        copyFiles(simrt_linear_solver_sources, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);

        simrt_non_linear_solver_sources := if (varInfo.numNonLinearSystems > 0 or daeModeFmu) and not rustRuntime then RuntimeSources.simrt_non_linear_solver_sources else {};
        copyFiles(simrt_non_linear_solver_sources, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);

        simrt_mixed_solver_sources := if varInfo.numMixedSystems > 0 and not rustRuntime then RuntimeSources.simrt_mixed_solver_sources else {};
        copyFiles(simrt_mixed_solver_sources, source=install_fmu_sources_dir, destination=fmu_tmp_sources_dir);

        // This fmu export files of OMC are located in a very unexpected place. Right now they are in SimulationRuntime/fmi/export/openmodelica
        // and then then they are installed to include/omc/c/fmi-export for some reason. The source, install, and source fmu location
        // for these files should be made consistent. For now to avoid modifing things a lot they are left as they are and copied here.
        if FMUVersion == "1.0" and rustFmi then
          copyFiles(RuntimeSources.fmi1_rust_headers, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
          fmi_export_files := {};
        elseif FMUVersion == "1.0" then
          copyFiles(RuntimeSources.fmi1Files, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
          fmi_export_files := RuntimeSources.fmi1Files;
        elseif FMUVersion == "3.0" then
          // FMI 3.0 export. fmu3_model_interface.c is built on top of the FMI 2.0
          // ModelInstance and the generated per-base-type get/set helpers, so the
          // FMI 2.0 header (but not the FMI 2.0 interface .c) is required as well.
          if not rustFmi then
            copyFiles(RuntimeSources.fmi3_sources, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
          end if;
          copyFiles(RuntimeSources.fmi3_headers, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
          fmi_export_files := if rustFmi then {} else RuntimeSources.fmi3_sources;
          if withFMI2 then
            if not rustFmi then
              copyFiles(RuntimeSources.fmi2_sources, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
            end if;
            copyFiles(RuntimeSources.fmi2_headers, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
          end if;
        elseif rustFmi then
          copyFiles(RuntimeSources.fmi2_headers, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
          fmi_export_files := {};
        else
          copyFiles(RuntimeSources.fmi2_sources, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
          copyFiles(RuntimeSources.fmi2_headers, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
          fmi_export_files := RuntimeSources.fmi2_sources;
        end if;

        /*
         * fix issue https://github.com/OpenModelica/OpenModelica/issues/13213
         * copy fmu reference headers directly to FMU sources, to support source code compilation
        */
        fmi2HeaderFiles := {"fmi/fmi2Functions.h","fmi/fmi2FunctionTypes.h", "fmi/fmi2TypesPlatform.h", "fmi/fmiModelFunctions.h", "fmi/fmiModelTypes.h"};
        copyFiles(fmi2HeaderFiles, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);

        // FMI 3.0 Terminals, also in FMI 2.0.4: create the terminalsAndIcons/
        // directory (the CodegenFMU3 template writes terminalsAndIcons.xml into it)
        // when the model has connector-derived terminals.
        if FMUVersion <> "1.0" and not listEmpty(SimCodeCodegenUtil.getFMI3Terminals(simCode, FMUVersion == "2.0")) then
          Util.createDirectoryTree(fmutmp + "/terminalsAndIcons/");
        end if;

        // For FMI 3.0 also copy the FMI 3.0 reference headers into the FMU sources.
        if FMUVersion == "3.0" then
          copyFiles({"fmi/fmi3Functions.h","fmi/fmi3FunctionTypes.h","fmi/fmi3PlatformTypes.h"}, source=install_include_omc_c_dir, destination=fmu_tmp_sources_dir);
          // fmi-ls-dae: create extra/org.fmi-standard.fmi-ls-dae/ for a --daeMode
          // Model Exchange model; the CodegenFMU3 template writes the manifest into it.
          if isSome(simCode.daeModeData) and FMI.isFMIMEType(FMUType) then
            Util.createDirectoryTree(fmutmp + "/extra/org.fmi-standard.fmi-ls-dae/");
            Error.addMessage(Error.FMU_EXPORT_FMI_LS_DAE_DRAFT,
              {SimCodeCodegenUtil.FMI_LS_DAE_VERSION, SimCodeUtil.FMI_LS_DAE_DRAFT_DATE, SimCodeUtil.FMI_LS_DAE_DRAFT_COMMIT});
          end if;
        end if;

        /*
        * fix issue fhttps://github.com/OpenModelica/OpenModelica/issues/13260
        * Check if modelicaStandardTables source files are needed
        * this is not clear as of now, may be we should copy all the external C sources by default
        */
        copyFiles(RuntimeSources.modelica_external_c_sources, source=install_include_omc_dir, destination=fmu_tmp_sources_dir);
        copyFiles(RuntimeSources.modelica_external_c_headers, source=install_include_omc_dir, destination=fmu_tmp_sources_dir);
        copyFiles(RuntimeSources.modelica_external_c_api_headers, source=install_include_omc_dir + "/ModelicaExternalC", destination=fmu_tmp_sources_dir);
        copyFiles(RuntimeSources.modelica_external_c_zlib_files, source=install_include_omc_dir, destination=fmu_tmp_sources_dir);
        modelica_standard_table_sources := RuntimeSources.modelica_external_c_sources;
        zlib_sources := list(f for f guard StringUtil.endsWith(f, ".c") in RuntimeSources.modelica_external_c_zlib_files);

        System.writeFile(fmutmp+"/sources/isfmi" + (if FMUVersion=="1.0" then "1" elseif FMUVersion=="3.0" then "3" else "2"), "");
        if withFMI2 then
          System.writeFile(fmutmp+"/sources/isfmi2", "");
        end if;

        model_gen_files := list(simCode.fileNamePrefix + f for f guard FMUVersion == "1.0" or f <> "_init_fmu.c" in RuntimeSources.defaultFileSuffixes);

        // I need to see some tests failing or something not working to make sense of what to add here
        shared_source_files := List.flatten({fmi_export_files,
                                             simrt_c_sources,
                                             simrt_linear_solver_sources,
                                             simrt_non_linear_solver_sources,
                                             simrt_mixed_solver_sources
                                            });

        // check for fmiSources=false or --fmiFilter=blackBox
        if Flags.getConfigEnum(Flags.FMI_SOURCES) == Flags.FMI_SOURCES_NONE or Flags.getConfigEnum(Flags.FMI_FILTER) == Flags.FMI_BLACKBOX then
          model_desc_src_files := {}; // set the sourceFiles to empty, to remove the sources in modeldescription.xml
        else
          model_desc_src_files := List.flatten({List.sort(model_gen_files, Util.strcmpNoCaseBool),      //  order matters
                                                List.sort(shared_source_files, Util.strcmpNoCaseBool),
                                                List.sort(dgesv_sources, Util.strcmpNoCaseBool),
                                                List.sort(cminpack_sources, Util.strcmpNoCaseBool),
                                                List.sort(simrt_c_sundials_sources, Util.strcmpNoCaseBool),
                                                solver_library_sources,
                                                List.sort(modelica_standard_table_sources, Util.strcmpNoCaseBool),
                                                zlib_sources,
                                                rust_crate_roots
                                    });
        end if;

        Tpl.tplNoret(function CodegenFMU.translateModel(in_a_FMUVersion=FMUVersion, in_a_FMUType=FMUType, in_a_sourceFiles=model_desc_src_files), simCode);

        // FMI 3.0 graphical user annotations (issue #15686 task 9), also in FMI
        // 2.0.4: the template above wrote terminalsAndIcons.xml, this adds the
        // icons beside it. Before the documentation, which shows the icon it produced.
        if FMUVersion == "1.0" then
          CevalScriptBackend.generateFMI1ModelIcon(simCode.modelInfo.name, fmutmp);
        else
          CevalScriptBackend.generateFMI3GraphicalRepresentation(simCode.modelInfo.name, fmutmp, simCode.fileNamePrefix, modelPng = FMUVersion == "2.0");
        end if;
        if writeFMUDocumentation(program, simCode, FMUVersion, fmutmp) then
          ExecStat.execStat("FMU documentation");
        end if;
        if withFMI2 and not (System.rename(fmutmp + "/modelDescription.xml", fmutmp + "/modelDescription.fmi3.xml")
                             and System.rename(fmutmp + "/modelDescription.fmi2.xml", fmutmp + "/modelDescription.xml")) then
          Error.addInternalError("Failed to put the FMI 2.0 modelDescription.xml in place", sourceInfo());
          fail();
        end if;

        // Add the _part*.c files to the list of source files. We do not know how many of them there are until
        // we have called CodegenFMU.translateModel. Which means the list of source files passed to
        // CodegenFMU.translateModel above does not include them. Which means they are not listed in the
        // modelDescription.xml file. The way to fix that is to separate the generation of modelDescrition.xml
        // from CodegenFMU.translateModel. However, modelDescrition.xml wants to use the same GUID as the model code.
        // Which means the transateModel call should make its created GUID available outside of it. We can not simply
        // return the GUID from it (?) so there needs to be some more restructure needed. However, modelDescrition.xml
        // at the moment does does not list all the extra files anyway. So for now we leave it like this and make sure
        // the makefile gets them properly at least.
        model_all_gen_files := listAppend(model_gen_files, SimCodeUtil.getFunctionIndex());

        // Copy CMakeLists.txt.in and replace @FMU_NAME_IN@ with fmu name
        System.copyFile(source = install_share_buildproject_dir + "CMakeLists.txt.in",
                        destination = fmu_tmp_sources_dir + "CMakeLists.txt");
        cmakelistsStr := System.readFile(fmu_tmp_sources_dir + "CMakeLists.txt");
        /*
        https://github.com/OpenModelica/OpenModelica/issues/12916
        use hashed fmu Strings for project Name in cmake to avoid long path issues
        */
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@FMU_NAME_HASH_IN@", fileNamePrefixHash);

        cmakelistsStr := System.stringReplace(cmakelistsStr, "@FMU_NAME_IN@", System.makeC89Identifier(simCode.fileNamePrefix)); // the modelIdentifier
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@FMU_FILE_PREFIX_IN@", simCode.fileNamePrefix);
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@FMU_TARGET_NAME@", simCode.fmuTargetName);  // Name with dots

        // Include debugging symbols?
        if Flags.isSet(Flags.GEN_DEBUG_SYMBOLS) then
          cmakelistsStr := System.stringReplace(cmakelistsStr, "@CMAKE_BUILD_TYPE@", "Debug");
        else
          cmakelistsStr := System.stringReplace(cmakelistsStr, "@CMAKE_BUILD_TYPE@", "Release");
        end if;
        // Set CMake runtime dependencies level
        () := match Flags.getConfigString(Flags.FMU_RUNTIME_DEPENDS)
          local
            String cmakeVersion;
          case "default" algorithm
            cmakeVersion := SimCodeUtil.getCMakeVersion(logDirectory=fmu_tmp_sources_dir);
            if SemanticVersion.compare("3.21.0", cmakeVersion) <= 0 then
              cmakelistsStr := System.stringReplace(cmakelistsStr, "@RUNTIME_DEPENDENCIES_LEVEL@", "\"modelica\"");
            else
              cmakelistsStr := System.stringReplace(cmakelistsStr, "@RUNTIME_DEPENDENCIES_LEVEL@", "\"none\"");
            end if;
            then();
          case "none" algorithm
            cmakelistsStr := System.stringReplace(cmakelistsStr, "@RUNTIME_DEPENDENCIES_LEVEL@", "\"none\"");
            then();
          case "modelica" algorithm
            cmakelistsStr := System.stringReplace(cmakelistsStr, "@RUNTIME_DEPENDENCIES_LEVEL@", "\"modelica\"");
            then();
          case "all" algorithm
            cmakelistsStr := System.stringReplace(cmakelistsStr, "@RUNTIME_DEPENDENCIES_LEVEL@", "\"all\"");
            then();
          else algorithm
            Error.addCompilerError("Unsupported value " + Flags.getConfigString(Flags.FMU_RUNTIME_DEPENDS) + "for compiler flag 'fmuRuntimeDepends'.");
            then();
        end match;

        // Add external libraries and includes
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@FMI_INTERFACE_HEADER_FILES_DIRECTORY@", "\"" + Settings.getInstallationDirectoryPath() + "/include/omc/c/fmi" + "\"");
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@NEED_DAE_MODE@", if daeModeFmu then "ON" else "OFF");
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@NEED_IDA@", if needIda then "ON" else "OFF");
        // --simCodeTarget=C+Rust: name the installed archive, which is what this
        // installation builds the FMU against. Rebuilding the FMU elsewhere finds
        // no such file and falls back to the crates under sources/rust.
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@OMC_RUST_SIMULATION_RUNTIME@", if rustRuntime then "ON" else "OFF");
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@RUST_SIM_RUNTIME_LIBRARY@",
          if rustRuntime
          then "\"${DOCKER_VOL_DIR}" + Settings.getInstallationDirectoryPath() + "/lib/${OM_LIBRARY_ARCH}/omc/libSimulationRuntimeRust.a\""
          else "\"\"");
        (needModelicaExternalC, cmakeCode) := SimCodeUtil.getCmakeLinkLibrariesCode(simCode.makefileParams.libs);
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@COMPILE_MODELICA_EXTERNAL_C@", needModelicaExternalC);
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@FMU_ADDITIONAL_LIBS@", cmakeCode);
        cmakelistsStr := System.stringReplace(cmakelistsStr, "@FMU_ADDITIONAL_INCLUDES@", SimCodeUtil.make2CMakeInclude(simCode.makefileParams.includes));

        System.writeFile(fmu_tmp_sources_dir + "CMakeLists.txt", cmakelistsStr);

        // Note the external include directories of the model. Cross compiling in a
        // container needs them next to the external libraries inside the container.
        // buildModelFMU removes it before packing the FMU.
        // See https://github.com/OpenModelica/OpenModelica/issues/9509
        System.writeFile(fmutmp + "/.external_include_dirs",
                         stringDelimitList(list(SimCodeUtil.stripIncludeFlag(i) for i in simCode.makefileParams.includes), "\n"));

        // Set model define include in the FMI model interface source. The
        // interface source includes a version-specific placeholder header
        // ("fmu2_dummy_model_defines.h" / "fmu3_dummy_model_defines.h") that is
        // replaced here with the generated model-specific "<model>_FMU.h".
        // Only for FMI 2.0+. FMI 1.0 includes fmu1_model_interface.c.inc directly into
        // the generated <model>_FMU.c (which already has the model defines), so there is
        // no standalone fmu2_model_interface.c to patch. See issue #15838.
        if FMUVersion <> "1.0" and not rustFmi then
          fmu_dummy_include_defines := (if FMUVersion == "2.0" then "fmu2" else "fmu3") + "_dummy_model_defines.h";
          for fmuModelInterfaceFile in (
              if FMUVersion == "3.0"
              then {"fmi-export/fmu3_model_interface.c"}
              else {"fmi-export/fmu2_model_interface.c"}) loop
            // readFile keeps CRLF but writeFile translates \n to \r\n on Windows,
            // giving \r\r\n, which breaks backslash line continuations in macros.
            modelDefinesHeaderStr := System.stringReplace(System.readFile(fmu_tmp_sources_dir + fmuModelInterfaceFile), "\r\n", "\n");
            modelDefinesHeaderStr := System.stringReplace(modelDefinesHeaderStr, fmu_dummy_include_defines, "../" + simCode.fileNamePrefix + "_FMU.h");
            System.writeFile(fmu_tmp_sources_dir + fmuModelInterfaceFile, modelDefinesHeaderStr);
          end for;
          if withFMI2 then
            modelDefinesHeaderStr := System.stringReplace(System.readFile(fmu_tmp_sources_dir + "fmi-export/fmu2_model_interface.c"), "\r\n", "\n");
            modelDefinesHeaderStr := System.stringReplace(modelDefinesHeaderStr, "fmu2_dummy_model_defines.h", "../" + simCode.fileNamePrefix + "_FMU2.h");
            System.writeFile(fmu_tmp_sources_dir + "fmi-export/fmu2_model_interface.c", modelDefinesHeaderStr);
          end if;
        end if;

        Tpl.closeFile(Tpl.tplCallWithFailError(
          function CodegenFMU.settingsfile(in_a_solverDefines=fmu_solver_defines),
          simCode,
          txt=Tpl.redirectToFile(Tpl.emptyTxt, fmutmp+"/sources/omc_simulation_settings.h")));
      then ();
    case (_,"Cpp")
      algorithm
        if(Flags.isSet(Flags.HPCOM)) then
          Tpl.tplNoret3(CodegenFMUCppHpcom.translateModel, simCode, FMUVersion, FMUType);
        else
          Tpl.tplNoret(function CodegenFMUCpp.translateModel(in_a_FMUVersion=FMUVersion, in_a_FMUType=FMUType, in_a_sourceFiles={}), simCode);
          // dump modelInstance.json so the FMU makefile can filter out the
          // requested extra annotations (see flag --fmiExtraAnnotations)
          if Flags.getConfigString(Flags.FMI_EXTRA_ANNOTATIONS) <> "" then
            System.writeFile(simCode.fileNamePrefix + "_modelInstance.json", ValuesUtil.extractValueString(NFApi.getModelInstance(simCode.modelInfo.name, simCode.modelInfo.name, "", true)));
          end if;
        end if;
      then ();
    else
      algorithm
        str := "Unknown FMU template target: " + target;
        Error.addMessage(Error.INTERNAL_ERROR, {str});
      then fail();
  end match;
  setGlobalRoot(Global.optionSimCode, NONE());
end callTargetTemplatesFMU;

// `svgiconhead` is sized as the generated library documentation sizes it: a
// little larger than the class name it sits beside, not a banner.
protected constant String FMU_DOCUMENTATION_CSS = "
  :root { color-scheme: light dark; }
  body { margin: 0 auto; padding: 1.5rem; max-width: 50rem; line-height: 1.5;
         font-family: system-ui, -apple-system, Segoe UI, Roboto, sans-serif; }
  h1 { font-size: 1.5rem; margin: 0 0 .2rem; }
  .svgiconhead { height: 32px; width: 32px; object-fit: contain; vertical-align: middle; }
  .fmu-desc { margin: 0 0 1.5rem; font-style: italic; opacity: .8; }
  img { max-width: 100%; height: auto; }
  table { border-collapse: collapse; }
  td, th { border: 1px solid; border-color: color-mix(in srgb, currentColor 30%, transparent);
           padding: .2rem .5rem; }
  pre, code { font-family: ui-monospace, Menlo, Consolas, monospace; }
";

protected function writeFMUDocumentation
  "Write the FMU's documentation/ directory under `fmutmp`: a standalone HTML page
  built from the model's Documentation annotation
  (e.g) annotation(Documentation(info=\"<html> </html>\",
                                 revisions=\"<html> </html>\",
                                 __OpenModelica_infoHeader = \"<html> </html>\"))
  plus the modelica:// images it references, so the page needs nothing outside the
  FMU. FMI 2.0 and 3.0 pages also show the icon rendered to terminalsAndIcons/.
  False when the model carries no such annotation and nothing was written."
  input Absyn.Program program;
  input SimCode.SimCode simCode;
  input String FMUVersion;
  input String fmutmp;
  output Boolean written = false;
protected
  String info, revisions, infoHeader, docDir, name, page, icon;
algorithm
  (info, revisions, infoHeader) := ProgramUtil.getNamedAnnotationExp(simCode.modelInfo.name, program, Absyn.IDENT("Documentation"), SOME(("","","")),Interactive.getDocumentationAnnotationString);

  if (stringEmpty(info) and stringEmpty(revisions) and stringEmpty(infoHeader)) then
    return;
  end if;

  name := Util.escapeModelicaStringToXmlString(AbsynUtil.pathString(simCode.modelInfo.name));
  // terminalsAndIcons/ holds an icon only for a model whose icon layer had
  // something to draw.
  icon := if System.regularFileExists(fmutmp + "/terminalsAndIcons/icon.svg")
          then "<img class=\"svgiconhead\" src=\"../terminalsAndIcons/icon.svg\" alt=\"\"> " else "";

  page := "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n"
          + "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n"
          + "<title>" + name + "</title>\n"
          + "<style>" + FMU_DOCUMENTATION_CSS + "</style>\n"
          + "</head>\n<body>\n"
          + "<h1>" + icon + name + "</h1>\n"
          + (if stringEmpty(simCode.modelInfo.description) then ""
             else "<p class=\"fmu-desc\">" + Util.escapeModelicaStringToXmlString(simCode.modelInfo.description) + "</p>\n")
          + fmuDocumentationSection("", infoHeader)
          + fmuDocumentationSection("Information", info)
          + fmuDocumentationSection("Revisions", revisions)
          + "</body>\n</html>\n";

  docDir := fmutmp + "/documentation/";
  Util.createDirectoryTree(docDir);
  page := copyFMUDocumentationResources(program, page, docDir);
  System.writeFile(docDir + (if FMUVersion == "1.0" then "_main.html" else "index.html"), page);
  written := true;
end writeFMUDocumentation;

protected function fmuDocumentationSection
  "One section of the documentation page: nothing at all when the annotation
  string is empty, so a model documenting only `info` gets no dangling Revisions
  heading. The strings are whole HTML documents in Modelica; the page they go
  into already has its own <html>, so the wrapper is dropped rather than nested."
  input String heading "empty for an unheaded section";
  input String html;
  output String section = "";
protected
  String body;
  Integer len;
algorithm
  body := System.trim(html);
  // Modelica writes these as \"<html> ... </html>\"; some models leave the tags off,
  // and \"<html></html>\" documents nothing at all.
  if StringUtil.startsWith(System.tolower(body), "<html>") then
    len := stringLength(body);
    body := if len > 6 then substring(body, 7, len) else "";
    len := stringLength(body);
    if StringUtil.endsWith(System.tolower(body), "</html>") then
      body := if len > 7 then substring(body, 1, len - 7) else "";
    end if;
    body := System.trim(body);
  end if;
  if stringEmpty(body) then
    return;
  end if;
  section := (if stringEmpty(heading) then "" else "<h2>" + heading + "</h2>\n") + body + "\n";
end fmuDocumentationSection;

protected function copyFMUDocumentationResources
  "Copy every modelica:// resource the documentation references into `docDir` and
  point the page at the copy, so it displays without the library it came from. The
  URI keeps its own path (modelica://Modelica/Resources/Images/x.png becomes
  documentation/Modelica/Resources/Images/x.png), which keeps two same-named images
  in different libraries apart. Only URIs naming a file are touched, so a
  modelica://Some.Class link is left alone."
  input Absyn.Program program;
  input output String page;
  input String docDir;
protected
  list<String> uris;
  String source, classname, relative, target;
algorithm
  // A URI cannot contain any of these unencoded, so tokenizing on them lifts the
  // URIs out of the markup without needing to parse it.
  uris := List.uniqueOnTrue(list(u for u guard StringUtil.startsWith(System.tolower(u), "modelica:/")
                                 in System.strtok(page, "\"'<> \t\n\r")), stringEq);
  for uri in uris loop
    try
      (_, classname, relative) := System.uriToClassAndPath(uri);
      source := ProgramUtil.getFullPathFromUri(program, uri, false);
      if System.regularFileExists(source) then
        target := classname + relative;
        Util.createDirectoryTree(docDir + System.dirname(target));
        if System.copyFile(source, docDir + target) then
          page := System.stringReplace(page, uri, target);
        end if;
      end if;
    else
      // A broken documentation link is not worth failing the export over.
    end try;
  end for;
end copyFMUDocumentationResources;

protected function callTargetTemplatesXML
"Generate target code by passing the SimCode data structure to templates."
  input SimCode.SimCode simCode;
  input String target;
algorithm
  Tpl.tplNoret(CodegenXML.translateModel, simCode);
end callTargetTemplatesXML;

public function translateModel "
  Entry point to translate a Modelica model for simulation / FMU / XML.
  Called from other places in the compiler."
  output Boolean success;
  input TranslateModelKind kind;
  input output FCore.Cache cache;
  input FCore.Graph inEnv;
  input Absyn.Path className "path for the model";
  input String inFileNamePrefix;
  input Boolean runBackend "if true, run the backend as well. This will run SimCode and Codegen as well.";
  input Boolean useDAEMode "if true, run the backend in DAEMode.";
  input Boolean runSilent "if true, flat modelica code will not be dumped to out stream";
  input Option<SimCode.SimulationSettings> inSimSettingsOpt;
  input Absyn.FunctionArgs args=Absyn.emptyFunctionArgs "labels for remove terms";
  output list<String> outLibs;
  output String outFileDir;
  output list<tuple<String, Values.Value>> resultValues;
protected
  FCore.Cache inCache = cache;
  Real timeFrontend=0.0;
  DAE.DAElist dae;
  FCore.Graph env;
  Option<DAE.DAElist> odae;
  AvlTreePathFunction.Tree funcs;
  list<Option<Integer>> allRoots;
  FlatModel flatModel;
  FunctionTree funcTree;
  UnorderedMap<Absyn.Path, NFFunction.Function> funcMap;
  Boolean dumpValidFlatModelicaNF;
  String flatString = "", NFFlatString = "";
  Boolean restart, evaluateZero;
  list<String> evaluated;
  list<ErrorTypes.TotalMessage> messages;

algorithm
  // BUILD_MODEL starts only once the translation is through, so clear it too:
  // a failing translation would otherwise read an earlier command's tick.
  List.map_0({ClockIndexes.RT_CLOCK_FRONTEND,ClockIndexes.RT_CLOCK_BACKEND,
              ClockIndexes.RT_CLOCK_SIMCODE,ClockIndexes.RT_CLOCK_TEMPLATES,
              ClockIndexes.RT_CLOCK_BUILD_MODEL,ClockIndexes.RT_CLOCK_FMU_BACKEND,
              ClockIndexes.RT_CLOCK_FMU_SIMCODE,ClockIndexes.RT_CLOCK_FMU_TEMPLATES},System.realtimeClear);
  FlagsUtil.setConfigBool(Flags.BUILDING_MODEL, true);

  outLibs := {};
  outFileDir := "";
  resultValues := {};

  dumpValidFlatModelicaNF := not runSilent and Config.flatModelica();

  // new backend - also activates new frontend by default
  if Flags.getConfigBool(Flags.NEW_BACKEND) then
    // The C++ runtime keeps arrays un-expanded (StatArrayDim members) and cannot
    // use the scalarized var layout; the C runtime does not yet support
    // non-scalarized arrays. Force simCodeScalarize=false for the C++ target only,
    // leaving the default (true) for the C target (issue #15496). Must happen
    // before any scalarize-dependent decision in the pipeline.
    // Scalarized sim code has one slot per element and cannot grow, so resizable
    // arrays are never scalarized.
    if stringEqual(Config.simCodeTarget(), "Cpp") or Flags.getConfigBool(Flags.RESIZABLE_ARRAYS) then
      FlagsUtil.setConfigBool(Flags.SIM_CODE_SCALARIZE, false);
    end if;
    // ToDo: set permanently matching -> SBGraphs
    System.realtimeTick(ClockIndexes.RT_CLOCK_FRONTEND);
    ExecStat.execStatReset();

    (flatModel, funcTree, NFFlatString) := CevalScriptBackend.runFrontEndWorkNF(className, false, dumpValidFlatModelicaNF);
    timeFrontend := System.realtimeTock(ClockIndexes.RT_CLOCK_FRONTEND);
    ExecStat.execStat("FrontEnd");

    if runBackend then
      funcMap := UnorderedMap.fromLists(FunctionTreeImpl.listKeys(funcTree), FunctionTreeImpl.listValues(funcTree), AbsynUtil.pathHash, AbsynUtil.pathEqual);
      (outLibs, outFileDir, resultValues, funcs) := translateModelCallBackendNB(flatModel, funcMap, className, inFileNamePrefix, inSimSettingsOpt, kind);
    else
      funcs := NFConvertDAE.convertFunctionTree(funcTree);
    end if;

    // This must be done after calling the backend since it uses the FlatModel,
    // and converting it to DAE is destructive.
    if dumpValidFlatModelicaNF then
      flatString := NFFlatString;
    elseif not runSilent then
      dae := NFConvertDAE.convertModel(flatModel);
      flatString := DAEDump.dumpStr(dae, funcs);
    end if;

  // old backend
  else
    // The frontend runs again if the backend asks to evaluate parameters that
    // make a coefficient it solved an equation with zero. If the model has no
    // solution then, it runs a last time without the evaluation.
    setGlobalRoot(Global.structuralParameters, {});
    ErrorExt.setCheckpoint(getInstanceName());
    try
      restart := true;
      evaluateZero := true;
      while restart loop
        try
          // calculate stuff that we need to create SimCode data structure
          System.realtimeTick(ClockIndexes.RT_CLOCK_FRONTEND);
          ExecStat.execStatReset();
          (cache, env, odae, NFFlatString) := CevalScriptBackend.runFrontEnd(inCache, inEnv, className, false, dumpValidFlatModelicaNF);
          ExecStat.execStat("FrontEnd");
          SOME(dae) := odae;

          if dumpValidFlatModelicaNF then
            flatString := NFFlatString;
          elseif not runSilent then
            funcs := FCore.getFunctionTree(cache);
            flatString := DAEDump.dumpStr(dae, funcs);
          end if;


          if Flags.isSet(Flags.SERIALIZED_SIZE) then
            allRoots := {};
            for i in 1:300 loop
              try
                allRoots := getGlobalRoot(i)::allRoots;
              else
              end try;
            end for;
            serializeNotify(allRoots, "All local+global roots (1:300)");
            serializeNotify(dae, "FrontEnd DAE");
            serializeNotify((env,inEnv,cache,inCache), "FCore.Graph + Cache + Old graph + Old cache");
            serializeNotify((SymbolTable.get(),dae,env,inEnv,cache,inCache), "Symbol Table, DAE, Graph, OldGraph, Cache, OldCache");
            ExecStat.execStat("Serialize FrontEnd");
          end if;

          timeFrontend := System.realtimeTock(ClockIndexes.RT_CLOCK_FRONTEND);
          if runBackend then
            if useDAEMode then
              (cache, outLibs, outFileDir, resultValues) := translateModelCallBackendOBDAEMode(cache, env, dae, className, inFileNamePrefix, inSimSettingsOpt, args, kind);
              restart := false;
            else
              (cache, outLibs, outFileDir, resultValues, restart) := translateModelCallBackendOB(kind, cache, env, dae, className, inFileNamePrefix, inSimSettingsOpt, args, evaluateZero);
            end if;
          else
            restart := false;
          end if;
          if restart then
            ErrorExt.rollBack(getInstanceName());
            ErrorExt.setCheckpoint(getInstanceName());
          end if;
        else
          evaluated := getGlobalRoot(Global.structuralParameters);
          messages := ErrorExt.getCheckpointMessages();
          if listEmpty(evaluated) or not evaluateZero or List.any(messages, isAssertionMessage) then
            Error.addTotalMessages(messages);
            fail();
          end if;
          evaluateZero := false;
          setGlobalRoot(Global.structuralParameters, {});
          ErrorExt.rollBack(getInstanceName());
          ErrorExt.setCheckpoint(getInstanceName());
          Error.addCompilerWarning("The equations have no solution if the parameters " + stringDelimitList(listReverse(evaluated), ", ")
            + " are evaluated, although an equation is solved by dividing by zero otherwise. Thus the parameters are not evaluated.");
        end try;
      end while;
    else
      ErrorExt.delCheckpoint(getInstanceName());
      setGlobalRoot(Global.structuralParameters, {});
      fail();
    end try;
    ErrorExt.delCheckpoint(getInstanceName());
    setGlobalRoot(Global.structuralParameters, {});
  end if;

  resultValues := List.appendElt(("timeFrontend", Values.REAL(timeFrontend)), resultValues);
  FlagsUtil.setConfigBool(Flags.BUILDING_MODEL, false);

  if not stringEmpty(flatString) and runSilent then
    Error.addInternalError("Flat model string generated but is not being dumped. Please make sure it is not generated if it is not shown."
            , sourceInfo());
  elseif stringEmpty(flatString) and not runSilent then
    Error.addInternalError("Flat model string generated but is empty.", sourceInfo());
  else
    print(flatString);
  end if;

  // The simCode clock ticks on every FMU export and on nothing else.
  if Flags.isSet(Flags.EXEC_STAT) and System.realtimeNtick(ClockIndexes.RT_CLOCK_FMU_SIMCODE) > 0 then
    Error.addCompilerNotification("FMU-only work: backend " + fmuOverheadTime(ClockIndexes.RT_CLOCK_FMU_BACKEND)
      + ", simCode " + fmuOverheadTime(ClockIndexes.RT_CLOCK_FMU_SIMCODE)
      + ", templates " + fmuOverheadTime(ClockIndexes.RT_CLOCK_FMU_TEMPLATES));
  end if;

  success := true;
end translateModel;

protected function fmuOverheadTime
  "Seconds accumulated on one of the RT_CLOCK_FMU_* clocks, 0 if it never ran."
  input Integer clockIndex;
  output String str;
algorithm
  str := System.snprintff("%.4g", 20, if System.realtimeNtick(clockIndex) > 0 then System.realtimeAccumulated(clockIndex) else 0.0);
end fmuOverheadTime;

public function translateModelCallBackend
  input FlatModel flatModel;
  input FunctionTree functions;
  input Absyn.Path className;
  input String fileNamePrefix;
  input Boolean useDAEMode;
  input Option<SimCode.SimulationSettings> simSettings;
  output list<String> outLibs;
  output String outFileDir;
  output list<tuple<String, Values.Value>> resultValues;
protected
  UnorderedMap<Absyn.Path, NFFunction.Function> func_map;
  DAE.DAElist dae;
  AvlTreePathFunction.Tree dae_funcs;
  FCore.Graph env;
  FCore.Cache cache;
  String file_name_prefix;
algorithm
  file_name_prefix := if fileNamePrefix == "<default>" then AbsynUtil.pathString(className) else fileNamePrefix;

  if Flags.getConfigBool(Flags.NEW_BACKEND) then
    // The C++ runtime keeps arrays un-expanded (StatArrayDim members) and cannot
    // use the scalarized var layout; the C runtime, on the other hand, does not
    // yet support non-scalarized arrays. So force simCodeScalarize=false for the
    // C++ target only, leaving the default (true) for the C target (issue #15496).
    // Scalarized sim code has one slot per element and cannot grow, so resizable
    // arrays are never scalarized.
    if stringEqual(Config.simCodeTarget(), "Cpp") or Flags.getConfigBool(Flags.RESIZABLE_ARRAYS) then
      FlagsUtil.setConfigBool(Flags.SIM_CODE_SCALARIZE, false);
    end if;
    func_map := UnorderedMap.fromLists(FunctionTree.listKeys(functions), FunctionTree.listValues(functions), AbsynUtil.pathHash, AbsynUtil.pathEqual);
    (outLibs, outFileDir, resultValues, _) := translateModelCallBackendNB(flatModel, func_map, className, file_name_prefix, simSettings);
  else
    dae := NFConvertDAE.convertModel(flatModel);
    dae_funcs := NFConvertDAE.convertFunctionTree(functions);
    env := FGraph.new("graph", FCore.dummyTopModel);
    cache := FCore.emptyCache();
    FCore.setCachedFunctionTree(cache, dae_funcs);

    if useDAEMode then
      (cache, outLibs, outFileDir, resultValues) := translateModelCallBackendOBDAEMode(cache, env, dae, className, file_name_prefix, simSettings, Absyn.emptyFunctionArgs);
    else
      (cache, outLibs, outFileDir, resultValues) := translateModelCallBackendOB(TranslateModelKind.NORMAL(), cache, env, dae, className, file_name_prefix, simSettings, Absyn.emptyFunctionArgs);
    end if;
  end if;
end translateModelCallBackend;

protected function simSettingsSimflags
  "Extracts the simulation flag string from the simulation settings, if present.
   BackendDAE.ExtraInfo stores only this String (not the SimCode.SimulationSettings
   record) so the backend datatype package does not depend on SimCode."
  input Option<SimCode.SimulationSettings> inSimSettingsOpt;
  output Option<String> simflags;
algorithm
  simflags := match inSimSettingsOpt
    local String s;
    case SOME(SimCode.SIMULATION_SETTINGS(simflags = s)) then SOME(s);
    else NONE();
  end match;
end simSettingsSimflags;

protected function translateModelCallBackendOB
  input TranslateModelKind kind;
  input output FCore.Cache cache;
  input FCore.Graph inEnv;
  input DAE.DAElist inDae;
  input Absyn.Path className "path for the model";
  input String inFileNamePrefix;
  input Option<SimCode.SimulationSettings> inSimSettingsOpt;
  input Absyn.FunctionArgs args = Absyn.emptyFunctionArgs "labels for remove terms";
  input Boolean evaluateZero = true "false if the model has no solution with the parameters evaluated";
  output list<String> outLibs;
  output String outFileDir;
  output list<tuple<String, Values.Value>> resultValues;
  output Boolean restart = false "the backend added parameters that the frontend must evaluate";
protected
  Boolean generateFunctions = false;
  Real timeSimCode=0.0, timeTemplates=0.0, timeBackend=0.0;
  Integer numStructuralParameters = listLength(getGlobalRoot(Global.structuralParameters));
algorithm
  FlagsUtil.setConfigBool(Flags.BUILDING_MODEL, true);
  (outLibs, outFileDir) := match inEnv
    local
      String file_dir, description, fmuType;
      list<String> libs;
      DAE.DAElist dae;
      FCore.Graph graph;
      BackendDAE.BackendDAE dlow, initDAE;
      Option<BackendDAE.BackendDAE> initDAE_lambda0;
      list<BackendDAE.Equation> removedInitialEquationLst;
      Option<list<String>> strPreOptModules;
      Boolean isFMI2;
      BackendDAE.SymbolicJacobians fmiDer;
      AvlTreePathFunction.Tree funcs, allFuncs;

    // old backend
    case graph algorithm
      System.realtimeTick(ClockIndexes.RT_CLOCK_BACKEND);
      dae := DAEUtil.transformationsBeforeBackend(cache, graph, inDae, StateMachineFlatten.stateMachineToDataFlow);
      ExecStat.execStat("Transformations before backend");

      if Flags.isSet(Flags.SERIALIZED_SIZE) then
        serializeNotify(dae, "FrontEnd DAE after transformations");
        serializeNotify((dae,inDae), "FrontEnd DAE before+after transformations");
        ExecStat.execStat("Serialize DAE (2)");
      end if;
      GCExt.free(inDae);
      // inDae := DAE.emptyDae;

      generateFunctions := FlagsUtil.set(Flags.GEN, false);
      // We should not need to lookup constants and classes in the backend,
      // so let's free up the old graph and just make it the initial environment.
      if not Flags.isSet(Flags.BACKEND_KEEP_ENV_GRAPH) then
        (cache,graph) := Builtin.initialGraph(cache);
      end if;

      description := DAEUtil.daeDescription(dae);
      dlow := BackendDAECreate.lower(dae, cache, graph, BackendDAE.EXTRA_INFO(description, inFileNamePrefix, simSettingsSimflags(inSimSettingsOpt)));

      GCExt.free(dae);

      if Flags.isSet(Flags.SERIALIZED_SIZE) then
        serializeNotify(dlow, "BackendDAECreate.lower");
        ExecStat.execStat("Serialize dlow");
      end if;

      // FMI 2.0 and 3.0 both provide a ModelStructure with dependencies and
      // partial derivatives, so they share the same backend preparation.
      (isFMI2,fmuType) := match kind
        case TranslateModelKind.FMU(fmuType) then (FMI.isFMIVersion20() or FMI.isFMIVersion30(),fmuType);
        else (false,"");
      end match;
      // FMI 2.0/3.0: enable postOptModule to create alias variables for output states
      strPreOptModules := if (isFMI2) then SOME("introduceOutputAliases"::BackendDAEUtil.getPreOptModulesString()) else NONE();
      // getSolvedSystem removes the functions that no equation calls
      allFuncs := BackendDAEUtil.getFunctions(dlow.shared);

      //BackendDump.printBackendDAE(dlow);
      // FMI 2.0/3.0 Co-Simulation: "introduceOutputRealDerivatives" gives
      // maxOutputDerivativeOrder = 1. Without it if an output has no derivative.
      if isFMI2 and fmuType == "cs" then
        ErrorExt.setCheckpoint(getInstanceName());
        try
          (dlow, initDAE, initDAE_lambda0, removedInitialEquationLst) := BackendDAEUtil.getSolvedSystem(BackendDAEUtil.copyBackendDAE(dlow), inFileNamePrefix,
            strPreOptModules = SOME("introduceOutputRealDerivatives" :: Util.getOption(strPreOptModules)));
          ErrorExt.delCheckpoint(getInstanceName());
        else
          ErrorExt.rollBack(getInstanceName());
          (dlow, initDAE, initDAE_lambda0, removedInitialEquationLst) := BackendDAEUtil.getSolvedSystem(dlow,inFileNamePrefix,strPreOptModules=strPreOptModules);
        end try;
      else
        (dlow, initDAE, initDAE_lambda0, removedInitialEquationLst) := BackendDAEUtil.getSolvedSystem(dlow,inFileNamePrefix,strPreOptModules=strPreOptModules);
      end if;
      if evaluateZero then
        restart := listLength(getGlobalRoot(Global.structuralParameters)) > numStructuralParameters;
      else
        dlow := removeParameterAsserts(dlow);
        initDAE := removeParameterAsserts(initDAE);
      end if;

      // generate derivatives
      if (isFMI2) and not restart and not Flags.isSet(Flags.FMI20_DEPENDENCIES) then
        // activate symolic jacobains for fmi 2.0
        // to provide dependence information and partial derivatives
        System.realtimeTick(ClockIndexes.RT_CLOCK_FMU_BACKEND);
        (fmiDer, funcs) := SymbolicJacobian.createFMIModelDerivatives(dlow, allFuncs);
        dlow := BackendDAEUtil.setFunctionTree(dlow, funcs);
        System.realtimeAccumulate(ClockIndexes.RT_CLOCK_FMU_BACKEND);
      else
        fmiDer := {};
      end if;
      timeBackend := System.realtimeTock(ClockIndexes.RT_CLOCK_BACKEND);

      if Flags.isSet(Flags.SERIALIZED_SIZE) then
        serializeNotify(dlow, "BackendDAE (simulation)");
        serializeNotify(initDAE, "BackendDAE (initialization)");
        serializeNotify(initDAE_lambda0, "BackendDAE (lambda0)");
        serializeNotify((dlow,initDAE,initDAE_lambda0,removedInitialEquationLst), "BackendDAE (simulation+initialization+lambda0+removedInitialEquationLst)");
        ExecStat.execStat("Serialize solved system");
      end if;

      (libs, file_dir, timeSimCode, timeTemplates) := match kind
        case _ guard restart then ({}, "", 0.0, 0.0);
        case TranslateModelKind.NORMAL()
          algorithm
            (libs, file_dir, timeSimCode, timeTemplates) := generateModelCode(dlow, initDAE, initDAE_lambda0, removedInitialEquationLst, SymbolTable.getAbsyn(), className, inFileNamePrefix, inSimSettingsOpt, args,fmiDer);
          then (libs, file_dir, timeSimCode, timeTemplates);
        case TranslateModelKind.FMU()
          algorithm

            (libs,file_dir,timeSimCode,timeTemplates) := generateModelCodeFMU(dlow, initDAE, initDAE_lambda0, fmiDer, removedInitialEquationLst, SymbolTable.getAbsyn(), className, FMI.getFMIVersionString(), kind.kind, inFileNamePrefix, kind.targetName, inSimSettingsOpt, kind.translateOnly);
          then (libs, file_dir, timeSimCode, timeTemplates);
        case TranslateModelKind.XML()
          algorithm
            (libs, file_dir, timeSimCode, timeTemplates) := generateModelCodeXML(dlow, initDAE, initDAE_lambda0, removedInitialEquationLst, SymbolTable.getAbsyn(), className, inFileNamePrefix, inSimSettingsOpt);
          then (libs, file_dir, timeSimCode, timeTemplates);
        else
          algorithm
            Error.addInternalError("Unknown translateModel kind: " + anyString(kind), sourceInfo());
          then fail();
      end match;
    then (libs, file_dir);

  end match;

  if generateFunctions then
    FlagsUtil.set(Flags.GEN, true);
  end if;

  resultValues := {("timeTemplates", Values.REAL(timeTemplates)),
                  ("timeSimCode", Values.REAL(timeSimCode)),
                  ("timeBackend", Values.REAL(timeBackend))};
end translateModelCallBackendOB;

protected function isAssertionMessage
  input ErrorTypes.TotalMessage message;
  output Boolean b;
protected
  Integer id, assertionId;
algorithm
  ErrorTypes.TOTALMESSAGE(msg = ErrorTypes.MESSAGE(id = id)) := message;
  ErrorTypes.MESSAGE(id = assertionId) := Error.ASSERT_CONSTANT_FALSE_ERROR;
  b := id == assertionId;
end isAssertionMessage;

protected function removeParameterAsserts
  input output BackendDAE.BackendDAE dae;
protected
  BackendDAE.Shared shared = dae.shared;
algorithm
  shared.parameterAsserts := {};
  dae := BackendDAE.DAE(dae.eqs, shared);
end removeParameterAsserts;

public function translateModelCallBackendOBDAEMode
" Entry point to translate a Modelica model for simulation in DAE mode
  Called from CevalScriptBackend"
  input output FCore.Cache cache;
  input FCore.Graph inEnv;
  input DAE.DAElist inDae;
  input Absyn.Path className "path for the model";
  input String inFileNamePrefix;
  input Option<SimCode.SimulationSettings> inSimSettingsOpt;
  input Absyn.FunctionArgs args "labels for remove terms";
  input TranslateModelKind kind = TranslateModelKind.NORMAL() "FMU() to generate an FMU instead of a simulation";
  output list<String> outLibs;
  output String outFileDir;
  output list<tuple<String, Values.Value>> resultValues;
protected
  Boolean generateFunctions = false;
  Real timeSimCode=0.0, timeTemplates=0.0, timeBackend=0.0;
algorithm
  (outLibs, outFileDir) :=
  matchcontinue inEnv
    local
      String file_dir, resstr, description;
      list<String> libs;
      DAE.DAElist dae;
      FCore.Graph graph;
      BackendDAE.BackendDAE dlow, initDAE;
      Option<BackendDAE.BackendDAE> initDAE_lambda0_option;
      list<BackendDAE.Equation> removedInitialEquationLst;
      Option<list<String>> strPreOptModules;
      Boolean isFMI;

    case graph algorithm
      System.realtimeTick(ClockIndexes.RT_CLOCK_BACKEND);
      dae := DAEUtil.transformationsBeforeBackend(cache, graph, inDae, StateMachineFlatten.stateMachineToDataFlow);
      ExecStat.execStat("Transformations before backend");

      if Flags.isSet(Flags.SERIALIZED_SIZE) then
        serializeNotify(dae, "dae2");
        ExecStat.execStat("Serialize DAE (2)");
      end if;
      GCExt.free(inDae);

      generateFunctions := FlagsUtil.set(Flags.GEN, false);
      // We should not need to lookup constants and classes in the backend,
      // so let's free up the old graph and just make it the initial environment.
      if not Flags.isSet(Flags.BACKEND_KEEP_ENV_GRAPH) then
        (cache,graph) := Builtin.initialGraph(cache);
      end if;

      description := DAEUtil.daeDescription(dae);
      dlow := BackendDAECreate.lower(dae, cache, graph, BackendDAE.EXTRA_INFO(description,inFileNamePrefix,simSettingsSimflags(inSimSettingsOpt)));

      GCExt.free(dae);

      if Flags.isSet(Flags.SERIALIZED_SIZE) then
        serializeNotify(dlow, "dlow");
        ExecStat.execStat("Serialize dlow");
      end if;

      // The alias variables FMI 2.0/3.0 report top-level outputs off. Not its
      // counterpart introduceOutputRealDerivatives: that makes every Real output a
      // state, which in DAE mode changes the residual system.
      isFMI := match kind
        case TranslateModelKind.FMU() then FMI.isFMIVersion20() or FMI.isFMIVersion30();
        else false;
      end match;
      strPreOptModules := if isFMI then SOME("introduceOutputAliases"::BackendDAEUtil.getPreOptModulesString()) else NONE();

      //BackendDump.printBackendDAE(dlow);
      (dlow, initDAE, initDAE_lambda0_option, removedInitialEquationLst) := DAEMode.getEqSystemDAEmode(dlow, inFileNamePrefix, strPreOptModules=strPreOptModules);
      ExecStat.execStat("Backend");

      timeBackend := System.realtimeTock(ClockIndexes.RT_CLOCK_BACKEND);

      if Flags.isSet(Flags.SERIALIZED_SIZE) then
        serializeNotify(dlow, "simDAE");
        serializeNotify(initDAE, "initDAE");
        serializeNotify(removedInitialEquationLst, "removedInitialEquationLst");
        ExecStat.execStat("Serialize solved system");
      end if;

      (libs, file_dir, timeSimCode, timeTemplates) := generateModelCodeDAE(dlow, initDAE, initDAE_lambda0_option, removedInitialEquationLst, SymbolTable.getAbsyn(), className, inFileNamePrefix, inSimSettingsOpt, args, kind);
      timeSimCode := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMCODE);
      timeTemplates := System.realtimeTock(ClockIndexes.RT_CLOCK_TEMPLATES);

    then (libs, file_dir);

    else algorithm
      resstr := AbsynUtil.pathStringNoQual(className);
      resstr := stringAppendList({"SimCode DAEmode: The model ", resstr, " could not be translated"});
      Error.addMessage(Error.INTERNAL_ERROR, {resstr});
    then fail();

  end matchcontinue;

  if generateFunctions then
    FlagsUtil.set(Flags.GEN, true);
  end if;

  resultValues := {("timeTemplates", Values.REAL(timeTemplates)),
                  ("timeSimCode", Values.REAL(timeSimCode)),
                  ("timeBackend", Values.REAL(timeBackend))};

end translateModelCallBackendOBDAEMode;

protected function translateModelCallBackendNB
  input FlatModel inFlatModel;
  input UnorderedMap<Absyn.Path, NFFunction.Function> funcMap;
  input Absyn.Path inClassName "path for the model";
  input String inFileNamePrefix;
  input Option<SimCode.SimulationSettings> inSimSettingsOpt;
  input TranslateModelKind kind = TranslateModelKind.NORMAL() "FMU() to generate an FMU instead of a simulation";
  output list<String> outLibs;
  output String outFileDir;
  output list<tuple<String, Values.Value>> resultValues;
  output AvlTreePathFunction.Tree oldFunctionTree;
protected
  Real timeSimCode=0.0, timeTemplates=0.0, timeBackend=0.0;
  NBackendDAE bdae;
  Boolean nf_api;
algorithm
  FlagsUtil.setConfigBool(Flags.BUILDING_MODEL, true);
  nf_api := FlagsUtil.set(Flags.NF_API, false);

  System.realtimeTick(ClockIndexes.RT_CLOCK_BACKEND);
  bdae := NBackendDAE.lower(inFlatModel, funcMap, inFileNamePrefix, simSettingsSimflags(inSimSettingsOpt), SymbolTable.getAbsyn());
  if Flags.isSet(Flags.OPT_DAE_DUMP) then
    print(NBackendDAE.toString(bdae, "(After Lowering)"));
  end if;
  bdae := NBackendDAE.main(bdae);
  timeBackend := System.realtimeTock(ClockIndexes.RT_CLOCK_BACKEND);
  ExecStat.execStat("backend");
  FlagsUtil.set(Flags.NF_API, nf_api);

  (outLibs, outFileDir, timeSimCode, timeTemplates, oldFunctionTree) := generateModelCodeNewBackend(bdae, inClassName, inFileNamePrefix, inSimSettingsOpt, kind);

  resultValues := {("timeTemplates", Values.REAL(timeTemplates)),
                  ("timeSimCode", Values.REAL(timeSimCode)),
                  ("timeBackend", Values.REAL(timeBackend))};

end translateModelCallBackendNB;

protected function generateModelCodeDAE
" Generates code for a model by creating a SimCode structure for the DAEmode
  and call the template target generator. "
  input BackendDAE.BackendDAE inBackendDAE;
  input BackendDAE.BackendDAE inInitDAE;
  input Option<BackendDAE.BackendDAE> initDAE_lambda0_option;
  input list<BackendDAE.Equation> inRemovedInitialEquationLst;
  input Absyn.Program p;
  input Absyn.Path className;
  input String filenamePrefix;
  input Option<SimCode.SimulationSettings> simSettingsOpt;
  input Absyn.FunctionArgs args;
  input TranslateModelKind kind = TranslateModelKind.NORMAL() "FMU() to generate an FMU instead of a simulation";
  output list<String> libs;
  output String fileDir;
  output Real timeSimCode;
  output Real timeTemplates;
protected
  constant Boolean debug = false;
  list<String> includes, includeDirs,libPaths;
  list<SimCodeFunction.Function> functions;
  SimCode.SimCode simCode;
  list<SimCodeFunction.RecordDeclaration> recordDecls;
  Absyn.ComponentRef a_cref;
  tuple<Integer, UnorderedMap<DAE.Exp, Integer>, list<DAE.Exp>> literals;
  list<DAE.Exp> lits;
  Integer numCheckpoints;
  list<SimCodeVar.SimVar> tempVars = {};
  BackendDAE.BackendDAE emptyBDAE;
  BackendDAE.BackendDAE initDAE_lambda0;

  SimCode.ModelInfo modelInfo;
  SimCode.ExtObjInfo extObjInfo;
  SimCode.HashTableCrefToSimVar crefToSimVarHT;
  SimCodeFunction.MakefileParams makefileParams;
  SimCode.SpatialDistributionInfo spatialInfo;
  list<tuple<Integer, tuple<DAE.Exp, DAE.Exp, DAE.Exp>>> delayedExps;
  list<tuple<DAE.Exp, tuple<DAE.Exp, DAE.Exp, DAE.Exp>, list<BackendDAE.SimIterator>>> delayedLoops;
  Integer maxDelayedExpIndex;
  Integer uniqueEqIndex = 1;
  Boolean tmpB;

  HashTableCrIListArray.HashTable varToArrayIndexMapping "maps each array-variable to a array of positions";
  HashTableCrILst.HashTable varToIndexMapping "maps each variable to an array position";
  HashTable.HashTable crefToClockIndexHT;

  list<DAE.ComponentRef> discreteModelVars;
  list<BackendDAE.TimeEvent> timeEvents;
  BackendDAE.ZeroCrossingSet zeroCrossingsSet, sampleZCSet;
  BackendDAE.ZeroCrossingSet de_relations;
  list<BackendDAE.ZeroCrossing> zeroCrossings, sampleZC, relations;

  BackendDAE.Variables daeVars, resVars, algStateVars, auxVars;
  list<BackendDAE.Var> varsLst;
  Option<SimCode.JacobianMatrix> daeModeSP;
  Option<SimCode.DaeModeData> daeModeData;
  SimCode.DaeModeConfig daeModeConf;
  list<String> matrixnames;
  list<list<SimCode.SimEqSystem>> daeEquations;
  list<SimCodeVar.SimVar> residualVars, algebraicStateVars, auxiliaryVars;

  tuple<Option<BackendDAE.SymbolicJacobian>, BackendDAE.SparsePattern, BackendDAE.SparseColoring, BackendDAE.NonlinearPattern> daeModeJacobian;
  Option<BackendDAE.SymbolicJacobian> daeModeJac;
  Option<BackendDAE.Jacobian> jacH;
  BackendDAE.SparsePattern daeModeSparsity;
  BackendDAE.SparseColoring daeModeColoring;
  BackendDAE.NonlinearPattern nonlinearPattern;

  SimCode.JacobianMatrix symDAESparsPattern;
  list<SimCode.JacobianMatrix> symJacs, SymbolicJacs, SymbolicJacsNLS, SymbolicJacsTemp;
  list<SimCode.SimEqSystem> initialEquations;
  list<SimCode.SimEqSystem> initialEquations_lambda0;
  list<SimCode.SimEqSystem> removedInitialEquations;
  list<SimCodeVar.SimVar> jacobianSimvars, seedVars;
  list<SimCode.SimEqSystem> startValueEquations = {};        // --> updateBoundStartValues
  list<SimCode.SimEqSystem> maxValueEquations = {};          // --> updateBoundMaxValues
  list<SimCode.SimEqSystem> minValueEquations = {};          // --> updateBoundMinValues
  list<SimCode.SimEqSystem> nominalValueEquations = {};      // --> updateBoundNominalValues
  list<SimCode.SimEqSystem> parameterEquations = {};         // --> updateBoundParameters
  list<SimCode.SimEqSystem> jacobianEquations = {};

  Boolean isFMU = false, translateOnly = false;
  String FMUVersion = "", FMUType = "", fmuTargetName = "", fullPathPrefix = "";
  Option<SimCode.FmiModelStructure> modelStructure = NONE();
  Option<SimCode.FmiSimulationFlags> fmiSimulationFlags = NONE();
algorithm
  () := match kind
    case TranslateModelKind.FMU()
      algorithm
        isFMU := true;
        FMUVersion := FMI.getFMIVersionString();
        FMUType := kind.kind;
        fmuTargetName := kind.targetName;
        translateOnly := kind.translateOnly;
        // Where the C target writes the generated sources.
        fullPathPrefix := Util.hashFileNamePrefix(filenamePrefix) + ".fmutmp/sources/";
      then ();
    else ();
  end match;

  numCheckpoints:=ErrorExt.getNumCheckpoints();
  try
    StackOverflow.clearStacktraceMessages();
    System.realtimeTick(ClockIndexes.RT_CLOCK_SIMCODE);

    // +++ create SimCode stuff +++
    // create SimCode functions
    a_cref := AbsynUtil.pathToCref(className);
    fileDir := ProgramUtil.getFileDir(a_cref, p);
    (libs, libPaths, includes, includeDirs, recordDecls, functions, literals) := SimCodeUtilShared.createFunctions(p, inBackendDAE.shared.functionTree);

    // create external objects
    extObjInfo := SimCodeUtil.createExtObjInfo(inBackendDAE.shared);
    // create make file params
    makefileParams := SimCodeFunctionUtil.createMakefileParams(includeDirs, libs, libPaths, false, false);
    //create delay exps
    (delayedExps, maxDelayedExpIndex, delayedLoops) := SimCodeUtil.extractDelayedExpressions(inBackendDAE);
    spatialInfo := SimCodeUtil.extractSpatialDistributionInfo(inBackendDAE);

    // created event suff e.g. zeroCrossings, samples, ...
    timeEvents := inBackendDAE.shared.eventInfo.timeEvents;
    (zeroCrossings,relations,sampleZC) := match inBackendDAE.shared.eventInfo
      case BackendDAE.EVENT_INFO(zeroCrossings=zeroCrossingsSet, relations=de_relations, samples=sampleZCSet)
      then (ZeroCrossings.toList(zeroCrossingsSet), ZeroCrossings.toList(de_relations), ZeroCrossings.toList(sampleZCSet));
    end match;

    // initialization stuff
    // ********************

    // generate equations for initDAE
    (initialEquations, uniqueEqIndex, tempVars) := SimCodeUtil.createInitialEquations(inInitDAE, uniqueEqIndex, tempVars);

    // generate equations for initDAE_lambda0
    if isSome(initDAE_lambda0_option) then
      SOME(initDAE_lambda0) := initDAE_lambda0_option;
      (initialEquations_lambda0, uniqueEqIndex, tempVars) := SimCodeUtil.createInitialEquations_lambda0(initDAE_lambda0, uniqueEqIndex, tempVars);
    else
      initialEquations_lambda0 := {};
    end if;

    // generate equations for removed initial equations
    (removedInitialEquations, (uniqueEqIndex, _), tempVars) := SimCodeUtil.createNonlinearResidualEquations(inRemovedInitialEquationLst, (uniqueEqIndex, 0), tempVars, inBackendDAE.shared.functionTree);
    //removedInitialEquations := listReverse(removedInitialEquations);

    ExecStat.execStat("simCode: created initialization part");

    // create parameter equations
    (uniqueEqIndex, startValueEquations, _) := BackendDAEUtil.foldEqSystem(inInitDAE, SimCodeUtil.createStartValueEquations, (uniqueEqIndex, {}, inBackendDAE.shared.globalKnownVars));
    if debug then ExecStat.execStat("simCode: createStartValueEquations"); end if;

    // create dummy system where all original variables are created
    emptyBDAE := BackendDAE.DAE(BackendDAEUtil.createEqSystem(
                                  Util.getOption(inBackendDAE.shared.daeModeData.modelVars))::{},
                                inBackendDAE.shared);

    (uniqueEqIndex, nominalValueEquations) := SimCodeUtil.createValueEquationsShared(inBackendDAE.shared, SimCodeUtil.createInitialAssignmentsFromNominal, (uniqueEqIndex, nominalValueEquations));
    if debug then ExecStat.execStat("simCode: createNominalValueEquationsShared"); end if;
    (uniqueEqIndex, nominalValueEquations) := BackendDAEUtil.foldEqSystem(emptyBDAE, SimCodeUtil.createNominalValueEquations, (uniqueEqIndex, nominalValueEquations));
    if debug then ExecStat.execStat("simCode: createNominalValueEquations"); end if;

    (uniqueEqIndex, minValueEquations) := SimCodeUtil.createValueEquationsShared(inBackendDAE.shared, SimCodeUtil.createInitialAssignmentsFromMin, (uniqueEqIndex, minValueEquations));
    if debug then ExecStat.execStat("simCode: createMinValueEquationsShared"); end if;
    (uniqueEqIndex, minValueEquations) := BackendDAEUtil.foldEqSystem(emptyBDAE, SimCodeUtil.createMinValueEquations, (uniqueEqIndex, minValueEquations));
    if debug then ExecStat.execStat("simCode: createMinValueEquations"); end if;

    (uniqueEqIndex, maxValueEquations) := SimCodeUtil.createValueEquationsShared(inBackendDAE.shared, SimCodeUtil.createInitialAssignmentsFromMax, (uniqueEqIndex, maxValueEquations));
    if debug then ExecStat.execStat("simCode: createMaxValueEquationsShared"); end if;
    (uniqueEqIndex, maxValueEquations) := BackendDAEUtil.foldEqSystem(emptyBDAE, SimCodeUtil.createMaxValueEquations, (uniqueEqIndex, maxValueEquations));
    if debug then ExecStat.execStat("simCode: createMaxValueEquations"); end if;

    (uniqueEqIndex, parameterEquations, _) := SimCodeUtil.createParameterEquations(uniqueEqIndex, parameterEquations, inBackendDAE.shared.globalKnownVars);
    if debug then ExecStat.execStat("simCode: createParameterEquations"); end if;

    discreteModelVars := BackendDAEUtil.foldEqSystem(inBackendDAE, SimCodeUtil.extractDiscreteModelVars, {});

    // create DAEmode equations
    (daeEquations, uniqueEqIndex, tempVars) := SimCodeUtil.createEquationsfromBackendDAE(inBackendDAE, uniqueEqIndex, tempVars, true, true);

    // create model info
    // disable start value calculation, it's only helpful in case of algebraic loops
    // and they are not present in DAEmode

    // create DAE mode Sparse pattern and TODO: Jacobians
    // sparsity pattern generation
    if Flags.getConfigString(Flags.GENERATE_DYNAMIC_JACOBIAN) == "symbolic" then
      // create symbolic jacobian (like nls systems!)
      (daeModeJac, daeModeSparsity, daeModeColoring, nonlinearPattern) := listGet(inBackendDAE.shared.symjacs, BackendDAE.SymbolicJacobianAIndex);
      if isSome(inBackendDAE.shared.dataReconciliationData) then
        BackendDAE.DATA_RECON(_, _, _, _, jacH) := Util.getOption(inBackendDAE.shared.dataReconciliationData);
        if isSome(jacH) then
          matrixnames := {"B", "C", "D", "ADJ"};
        else
          matrixnames := {"B", "C", "D", "H", "ADJ"};
        end if;
      else
        matrixnames := {"B", "C", "D", "F", "H", "ADJ"};
      end if;
      (daeModeSP, uniqueEqIndex, tempVars) := SimCodeUtil.createSymbolicSimulationJacobian(
        inJacobian      = BackendDAE.GENERIC_JACOBIAN(daeModeJac, daeModeSparsity, daeModeColoring, nonlinearPattern),
        iuniqueEqIndex  = uniqueEqIndex,
        itempvars       = tempVars);
      tmpB := FlagsUtil.set(Flags.NO_START_CALC, true);
      modelInfo := SimCodeUtil.createModelInfo(className, p, emptyBDAE, inInitDAE, functions, {}, 0, spatialInfo.maxIndex, fileDir, 0, tempVars);
      FlagsUtil.set(Flags.NO_START_CALC, tmpB);
      //create hash table
      crefToSimVarHT := SimCodeCodegenUtil.createCrefToSimVarHT(modelInfo);
      (symJacs, uniqueEqIndex) := SimCodeUtil.createSymbolicJacobianssSimCode({}, crefToSimVarHT, uniqueEqIndex, matrixnames, {});
      symJacs := listReverse(Util.getOption(daeModeSP) :: symJacs);
    else
      tmpB := FlagsUtil.set(Flags.NO_START_CALC, true);
      modelInfo := SimCodeUtil.createModelInfo(className, p, emptyBDAE, inInitDAE, functions, {}, 0, spatialInfo.maxIndex, fileDir, 0, tempVars);
      FlagsUtil.set(Flags.NO_START_CALC, tmpB);
      crefToSimVarHT := SimCodeCodegenUtil.createCrefToSimVarHT(modelInfo);

      if isSome(inBackendDAE.shared.dataReconciliationData) then
        BackendDAE.DATA_RECON(_, _, _, _, jacH) := Util.getOption(inBackendDAE.shared.dataReconciliationData);
        if isSome(jacH) then
          matrixnames := {"A", "B", "C", "D", "ADJ"};
        else
          matrixnames := {"A", "B", "C", "D", "H", "ADJ"};
        end if;
      else
        matrixnames := {"A", "B", "C", "D", "F", "H", "ADJ"};
      end if;
      (symJacs, uniqueEqIndex) := SimCodeUtil.createSymbolicJacobianssSimCode({}, crefToSimVarHT, uniqueEqIndex, matrixnames, {});
    end if;

    // collect symbolic jacobians in initialization loops of the overall jacobians
    SymbolicJacsNLS := {};
    (initialEquations, modelInfo, SymbolicJacsTemp) := SimCodeUtil.addAlgebraicLoopsModelInfo(initialEquations, modelInfo);
    SymbolicJacsNLS := listAppend(SymbolicJacsTemp, SymbolicJacsNLS);
    (initialEquations_lambda0, modelInfo, SymbolicJacsTemp) := SimCodeUtil.addAlgebraicLoopsModelInfo(initialEquations_lambda0, modelInfo);
    SymbolicJacsNLS := listAppend(SymbolicJacsTemp, SymbolicJacsNLS);
    (parameterEquations, modelInfo, SymbolicJacsTemp) := SimCodeUtil.addAlgebraicLoopsModelInfo(parameterEquations, modelInfo);
    SymbolicJacsNLS := listAppend(SymbolicJacsTemp, SymbolicJacsNLS);
    // check for datareconciliation is present and pass the matrixnames

    //(_, modelInfo, symJacs) := SimCodeUtil.addAlgebraicLoopsModelInfoSymJacs(inBackendDAE.shared.symjacs, modelInfo);
    (SymbolicJacs, modelInfo, SymbolicJacsTemp) := SimCodeUtil.addAlgebraicLoopsModelInfoSymJacs(symJacs, modelInfo);

    // collect jacobian equation only for equantion info file
    jacobianEquations := SimCodeUtil.collectAllJacobianEquations(SymbolicJacs);
    if debug then ExecStat.execStat("simCode: create Jacobian linear code"); end if;

    SymbolicJacs := listAppend(listReverse(SymbolicJacsNLS), listAppend(SymbolicJacs, SymbolicJacsTemp));
    jacobianSimvars := SimCodeUtil.collectAllJacobianVars(SymbolicJacs);
    modelInfo := SimCodeUtil.setJacobianVars(jacobianSimvars, modelInfo);
    crefToSimVarHT:= List.fold(jacobianSimvars, HashTableCrefSimVar.addSimVarToHashTable, crefToSimVarHT);
    seedVars := SimCodeUtil.collectAllSeedVars(SymbolicJacs);
    modelInfo := SimCodeUtil.setSeedVars(seedVars, modelInfo);
    crefToSimVarHT := List.fold(seedVars, HashTableCrefSimVar.addSimVarToHashTable, crefToSimVarHT);

    // create dae SimVars: residual and algebraic
    varsLst := BackendVariable.equationSystemsVarsLst(inBackendDAE.eqs);
    daeVars := BackendVariable.listVar(varsLst);

    // create residual variables, set index and push them SimCode HashTable
    (_, resVars) := BackendVariable.traverseBackendDAEVars(daeVars, BackendVariable.collectVarKindVarinVariables, (BackendVariable.isDAEmodeResVar, BackendVariable.emptyVars()));
    (residualVars, _) :=  BackendVariable.traverseBackendDAEVars(resVars, SimCodeUtil.traversingdlowvarToSimvar, ({}, BackendVariable.emptyVars()));
    residualVars := SimCodeUtil.rewriteIndex(residualVars, 0);
    (residualVars, _) := SimCodeCodegenUtil.setVariableIndexHelper(residualVars, 0, 0);
    crefToSimVarHT:= List.fold(residualVars,HashTableCrefSimVar.addSimVarToHashTable,crefToSimVarHT);

    // create auxiliary variables, set index and push them SimCode Hash Table
    (_, auxVars) := BackendVariable.traverseBackendDAEVars(daeVars, BackendVariable.collectVarKindVarinVariables, (BackendVariable.isDAEmodeAuxVar, BackendVariable.emptyVars()));
    (auxiliaryVars, _) :=  BackendVariable.traverseBackendDAEVars(auxVars, SimCodeUtil.traversingdlowvarToSimvar, ({}, BackendVariable.emptyVars()));
    auxiliaryVars := List.sort(auxiliaryVars, SimCodeUtil.simVarCompareByCrefSubsAtEndlLexical);
    auxiliaryVars := SimCodeUtil.rewriteIndex(auxiliaryVars, 0);
    (auxiliaryVars, _) := SimCodeCodegenUtil.setVariableIndexHelper(auxiliaryVars, 0, 0);
    crefToSimVarHT:= List.fold(auxiliaryVars,HashTableCrefSimVar.addSimVarToHashTable,crefToSimVarHT);

    // create SimCodeVars for algebraic states
    algStateVars := BackendVariable.listVar(inBackendDAE.shared.daeModeData.algStateVars);
    (algebraicStateVars, _) :=  BackendVariable.traverseBackendDAEVars(algStateVars, SimCodeUtil.traversingdlowvarToSimvar, ({}, BackendVariable.emptyVars()));

    algebraicStateVars := SimCodeUtil.sortSimVarsAndWriteIndex(algebraicStateVars, crefToSimVarHT);
    if isFMU then
      modelInfo := SimCodeUtil.exportDaeAlgebraicStates(modelInfo, algebraicStateVars);
    end if;

    // only create sparsity pattern for dae mode data even if it is created with --generateDynamicJacobian=symbolic
    // the A matrix will be used symbolically
    // (also the A matrix sparsity pattern seems to be faulty so we use this one instead)
    daeModeJacobian := listGet(inBackendDAE.shared.symjacs, BackendDAE.SymbolicJacobianAIndex);
    ({symDAESparsPattern}, uniqueEqIndex) := SimCodeUtil.createSymbolicJacobianssSimCode({daeModeJacobian}, crefToSimVarHT, uniqueEqIndex, {"daeMode"}, {});
    daeModeSP := SOME(symDAESparsPattern);

    // copy the sparsity pattern to the A jacobian
    if Flags.getConfigString(Flags.GENERATE_DYNAMIC_JACOBIAN) == "symbolic" then
     SymbolicJacs := list(SimCodeUtil.syncDAEandSimJac(symjac, symDAESparsPattern) for symjac in SymbolicJacs);
    end if;

    daeModeConf := SimCode.ALL_EQUATIONS();
    daeModeData := SOME(SimCode.DAEMODEDATA(daeEquations, daeModeSP, residualVars, algebraicStateVars, auxiliaryVars, daeModeConf));

    /* This is a *much* better estimate than the guessed number of equations */
    modelInfo := SimCodeUtil.addNumEqns(modelInfo, uniqueEqIndex - listLength(jacobianEquations));

    // No FMIDER jacobian: it is an ODE right-hand-side derivative, which a
    // DAE-mode model has none of. The specification lets an importer assume a
    // dependency on every known instead.
    if isFMU then
      System.realtimeTick(ClockIndexes.RT_CLOCK_FMU_SIMCODE);
      if FMI.isFMIVersion20(FMUVersion) or FMI.isFMIVersion30(FMUVersion) then
        (_, modelStructure, modelInfo, _, uniqueEqIndex, _) :=
          SimCodeUtil.createFMIModelStructure({}, modelInfo, uniqueEqIndex, inInitDAE, inBackendDAE);
      end if;
      fmiSimulationFlags := SimCodeUtil.createFMISimulationFlags();
      System.realtimeAccumulate(ClockIndexes.RT_CLOCK_FMU_SIMCODE);
    end if;

    // update hash table
    // mahge: This creates a new crefToSimVarHT discarding everything added upto here
    // The updated variable 'numEquations' (by SimCodeUtil.addNumEqns) is not even used in createCrefToSimVarHT :/
    // crefToSimVarHT := SimCodeUtil.createCrefToSimVarHT(modelInfo);

    if stringEqual(Config.simCodeTarget(), "Cpp") then
      (varToArrayIndexMapping, varToIndexMapping) := SimCodeUtilShared.createVarToArrayIndexMapping(modelInfo);
      (crefToClockIndexHT, _) := List.fold(listReverse(inBackendDAE.eqs), SimCodeUtil.collectClockedVars, (HashTable.emptyHashTable(), 1));
    else
      varToArrayIndexMapping := HashTableCrIListArray.emptyHashTable();
      varToIndexMapping := HashTableCrILst.emptyHashTable();
      crefToClockIndexHT := HashTable.emptyHashTable();
    end if;

    setGlobalRoot(Global.timeIndependentVars, NONE());
    setGlobalRoot(Global.timeAliasVars, NONE());
    setGlobalRoot(Global.jacobianOffsets, {});
    simCode := SimCode.SIMCODE(
      modelInfo                   = modelInfo,
      literals                    = {},               // Set by the traversal below...
      recordDecls                 = recordDecls,
      externalFunctionIncludes    = includes,
      generic_loop_calls          = {}, // only used in new backend
      localKnownVars              = {},
      allEquations                = {},
      odeEquations                = {},
      algebraicEquations          = {},
      clockedPartitions           = {},
      initialEquations            = initialEquations,
      initialEquations_lambda0    = initialEquations_lambda0,
      removedInitialEquations     = removedInitialEquations,
      startValueEquations         = startValueEquations,
      nominalValueEquations       = nominalValueEquations,
      minValueEquations           = minValueEquations,
      maxValueEquations           = maxValueEquations,
      parameterEquations          = parameterEquations,
      removedEquations            = {},
      algorithmAndEquationAsserts = {},
      equationsForZeroCrossings   = {},
      jacobianEquations           = jacobianEquations,
      stateSets                   = {},
      constraints                 = {},
      classAttributes             = {},
      zeroCrossings               = FindZeroCrossings.setOperatorZeroCrossingIndices(ZeroCrossings.updateIndices(zeroCrossings)),
      relations                   = ZeroCrossings.updateIndices(relations),
      timeEvents                  = timeEvents,
      discreteModelVars           = discreteModelVars,
      extObjInfo                  = extObjInfo,
      makefileParams              = makefileParams,
      delayedExps                 = SimCode.DELAYED_EXPRESSIONS(delayedExps, maxDelayedExpIndex, delayedLoops),
      spatialInfo                 = spatialInfo,
      jacobianMatrices            = SymbolicJacs,
      simulationSettingsOpt       = simSettingsOpt,
      fileNamePrefix              = filenamePrefix,
      fullPathPrefix              = fullPathPrefix,
      fmuTargetName               = fmuTargetName,
      hpcomData                   = HpcOmSimCode.emptyHpcomData,
      valueReferences             = if isFMU then SimCodeUtil.getValueReferenceMapping(modelInfo) else AvlTreeCRToInt.EMPTY(),
      varToArrayIndexMapping      = varToArrayIndexMapping,
      varToIndexMapping           = varToIndexMapping,
      crefToSimVarHT              = crefToSimVarHT,
      crefToClockIndexHT          = crefToClockIndexHT,
      backendMapping              = NONE(),
      modelStructure              = modelStructure,
      fmiSimulationFlags          = fmiSimulationFlags,
      partitionData               = SimCode.emptyPartitionData,
      daeModeData                 = daeModeData,
      scalarized                  = true,
      fmiFigures                  = {},
      paramDeps                   = SimCode.emptyParamDeps,
      timeInvariantEquations      = {},
      checkedDivisors             = NONE()
    );

    (simCode, lits) := SimCodeUtil.findSimCodeLiterals(simCode, literals);
    simCode.literals := lits;

    timeSimCode := System.realtimeTock(ClockIndexes.RT_CLOCK_SIMCODE);
    ExecStat.execStat("SimCode");

    if Flags.isSet(Flags.SERIALIZED_SIZE) then
      serializeNotify(simCode, "SimCode");
      ExecStat.execStat("Serialize simCode");
    end if;

    if Flags.isSet(Flags.DUMP_SIMCODE) then
      SimCodeUtil.dumpSimCodeDebug(simCode);
    end if;

    System.realtimeTick(ClockIndexes.RT_CLOCK_TEMPLATES);
    if isFMU then
      callTargetTemplatesFMU(simCode, Config.simCodeTarget(), FMUVersion, FMUType, p, translateOnly);
    else
      callTargetTemplates(simCode, Config.simCodeTarget());
    end if;
    timeTemplates := System.realtimeTock(ClockIndexes.RT_CLOCK_TEMPLATES);
    ExecStat.execStat("Templates");
    return;
  else
    setGlobalRoot(Global.stackoverFlowIndex, NONE());
    ErrorExt.rollbackNumCheckpoints(ErrorExt.getNumCheckpoints()-numCheckpoints);
    Error.addInternalError("Stack overflow in "+getInstanceName()+"...\n"+stringDelimitList(StackOverflow.readableStacktraceMessages(), "\n"), sourceInfo());
    /* Do not fail or we can loop too much */
    StackOverflow.clearStacktraceMessages();
  end try annotation(__OpenModelica_stackOverflowCheckpoint=true);
  fail();
end generateModelCodeDAE;

protected function serializeNotify<T>
  input T data;
  input String name;
protected
  Real sz,raw_sz,nonSharedStringSize;
algorithm
  (sz,raw_sz,nonSharedStringSize) := System.getSizeOfData(data);
  Error.addMessage(Error.SERIALIZED_SIZE, {name, StringUtil.bytesToReadableUnit(sz), StringUtil.bytesToReadableUnit(raw_sz), StringUtil.bytesToReadableUnit(nonSharedStringSize)});
end serializeNotify;

protected function copyFiles
  input list<String> files;
  input String source, destination;
protected
  String f2, d2;
algorithm
  for f in files loop
    f2 := destination+"/"+f;
    d2 := System.dirname(f2);
    if not System.directoryExists(d2) then
      Error.assertion(Util.createDirectoryTree(d2), "Failed to create directory " + d2, sourceInfo());
    end if;
    Error.assertion(System.copyFile(source + "/" + f, f2), "Failed to copy file " + f + " from " + source + " to " + destination, sourceInfo());
  end for;
end copyFiles;

public function copyFmuRustSources
  "The Rust half of a `--simCodeTarget=C+Rust` source FMU: the crates
   libSimulationRuntimeRust is built from, so the FMU rebuilds where OpenModelica
   is not installed.

   `--fmiSources=full` additionally vendors the crates.io dependencies beside them,
   which makes the rebuild work without network access. The vendored tree is ~90 MB
   and the same for every FMU, so it is built once into the user's cache and copied
   from there. It is deliberately not part of the OpenModelica installation."
  input String fmutmp;
protected
  String rust_sources_dir, dest, manifest, vendor, cache, lock;
algorithm
  rust_sources_dir := Settings.getInstallationDirectoryPath() + RuntimeSources.fmu_rust_sources_dir;
  if not System.directoryExists(rust_sources_dir) then
    Error.addCompilerWarning("--fmiSources asked for the sources of a --simCodeTarget=C+Rust FMU, but "
      + rust_sources_dir + " does not exist. The FMU carries its C sources only and cannot be rebuilt.");
    return;
  end if;
  dest := fmutmp + "/sources/rust";
  Error.assertion(Util.createDirectoryTree(dest), "Failed to create directory " + dest, sourceInfo());
  if not System.copyPath(rust_sources_dir, dest) then
    Error.addInternalError("Failed to copy the Rust runtime sources into " + dest, sourceInfo());
    return;
  end if;

  manifest := dest + "/" + RuntimeSources.fmu_rust_manifest;
  writeFmuRustWorkspace(manifest);

  if Flags.getConfigEnum(Flags.FMI_SOURCES) <> Flags.FMI_SOURCES_FULL then
    return;
  end if;

  lock := System.dirname(manifest) + "/Cargo.lock";
  // Keyed by the lock file: a different dependency set is a different vendor tree.
  cache := Settings.getHomeDir(runningTestsuite=Testsuite.isRunning()) + "/.openmodelica/fmu-rust-vendor/"
           + intString(stringHashDjb2(if System.regularFileExists(lock) then System.readFile(lock) else ""));
  if not System.directoryExists(cache) then
    Error.assertion(Util.createDirectoryTree(cache), "Failed to create directory " + cache, sourceInfo());
    if 0 <> System.systemCall("cargo vendor --versioned-dirs --manifest-path \"" + manifest + "\" \"" + cache + "\"",
                              outFile=fmutmp + "/resources/cargo-vendor.log") then
      System.removeDirectory(cache);
      Error.addCompilerError("--fmiSources=full needs `cargo vendor` to collect the Rust dependencies, and it failed. "
        + "See " + fmutmp + "/resources/cargo-vendor.log. Use --fmiSources=slim for an FMU whose rebuild fetches them instead.");
      return;
    end if;
  end if;

  vendor := dest + "/vendor";
  if not System.copyPath(cache, vendor) then
    Error.addInternalError("Failed to copy the vendored Rust dependencies into " + vendor, sourceInfo());
    return;
  end if;
  // Cargo finds this by walking up from its working directory, which the FMU's
  // CMakeLists sets to `sources/rust`; the path in it is relative to that same
  // directory, so the FMU stays movable.
  Error.assertion(Util.createDirectoryTree(dest + "/.cargo"), "Failed to create directory " + dest + "/.cargo", sourceInfo());
  System.writeFile(dest + "/.cargo/config.toml",
    "[source.crates-io]\nreplace-with = \"vendored-sources\"\n\n[source.vendored-sources]\ndirectory = \"vendor\"\n");
end copyFmuRustSources;

protected function fmuRustCrateRoots
  "The Rust half of a source FMU's <SourceFiles>: the root of every crate under
   `dir` (relative to `sources`), the unit rustc compiles, as a .c file is for C.
   The vendored dependencies are left out, as a library a C FMU links would be."
  input String sources;
  input String dir;
  output list<String> roots = {};
algorithm
  for d in listReverse(List.sort(System.subDirectories(sources + dir), Util.strcmpBool)) loop
    if not listMember(d, {"vendor", "target", "src", ".cargo"}) then
      roots := listAppend(fmuRustCrateRoots(sources, dir + "/" + d), roots);
    end if;
  end for;
  if System.regularFileExists(sources + dir + "/Cargo.toml") and System.regularFileExists(sources + dir + "/src/lib.rs") then
    roots := (dir + "/src/lib.rs") :: roots;
  end if;
end fmuRustCrateRoots;

protected function writeFmuRustWorkspace
  "The FMU's own cargo workspace root, in place of the one the checkout uses.

   That one reaches the result-file library and the browser module too, and those
   pull in crates an FMU has no use for and does not carry -- `cargo vendor` stops
   at the first one it cannot find. This root names `openmodelica_simulation_runtime`
   and nothing else, and excludes every crate beside it so cargo does not claim
   them as members of it."
  input String manifest;
protected
  String dir, excludes;
  list<String> subdirs;
algorithm
  dir := System.dirname(manifest);
  subdirs := List.sort(list(d for d guard System.regularFileExists(dir + "/" + d + "/Cargo.toml")
                            in System.subDirectories(dir)), Util.strcmpBool);
  excludes := stringDelimitList(list("  \"" + d + "\"," for d in subdirs), "\n");
  System.writeFile(manifest,
    "# Generated by OpenModelica: the workspace a source-code FMU builds its Rust\n"
    + "# simulation runtime from.\n"
    + "[package]\n"
    + "name = \"openmodelica_fmu_runtime\"\n"
    + "version = \"0.1.0\"\n"
    + "edition = \"2024\"\n"
    + "\n"
    + "[dependencies]\n"
    + "# default-features = false drops `standalone`, which an FMU has no use for:\n"
    + "# the executable entry points, the result file, --variableFilter and -iif.\n"
    + "openmodelica_simulation_runtime = { path = \"openmodelica_simulation_runtime\", default-features = false, features = [\"fmu-lapack\", \"fmu-runtime\"] }\n"
    + "\n"
    + "# Reached as plain path dependencies; a member would have to belong to this\n"
    + "# workspace, and each of them names another root.\n"
    + "[workspace]\n"
    + "exclude = [\n" + excludes + "\n]\n");
end writeFmuRustWorkspace;

protected function objectFilesOf
  "The object files a list of runtime sources compiles to, for the makefile of a
   source FMU.

   Only .c becomes an object, that being what the generated makefile has a rule for.
   The lists also carry files that are shipped but never compiled - headers and the
   .inc the FMI 1.0 and 2.0 interfaces include - and those are simply left out.

   A C++ source is left out too, but reported, because it is one that would have to
   be built and cannot be: the makefile has no rule for it, and the .c to .o
   replacement this used to do turned jacobian_colpack.cpp into
   jacobian_colpack.opp, an object nothing can build. That went unnoticed because it
   only breaks when somebody builds the FMU from its sources with the makefile."
  input list<String> sourceFiles;
  output list<String> objectFiles = {};
protected
  String ext;
algorithm
  for f in sourceFiles loop
    ext := "";
    for part in System.strtok(f, ".") loop
      ext := part; // the last one is the extension
    end for;

    if ext == "c" then
      // drop the extension character and put the object one in its place
      objectFiles := substring(f, 1, stringLength(f) - 1) + "o" :: objectFiles;
    elseif ext == "cpp" or ext == "cc" or ext == "cxx" or ext == "c++" then
      Error.addCompilerWarning("Leaving " + f + " out of the object files of the FMU makefile: "
        + "the makefile has no rule for '." + ext + "'.");
    end if;
  end for;
  objectFiles := listReverse(objectFiles);
end objectFilesOf;

annotation(__OpenModelica_Interface="backend_main");
end SimCodeMain;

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

encapsulated package OMSimulatorExt
" file:         OMSimulatorExt.mo
  package:     OMSimulatorExt
  description: This file contains OMSimulatorExt wrapper functions which are implemented in  C and Linked through DLL.
  "
public function statusToString
  input Integer status;
  output String outstring;
algorithm
  if(status==0) then
    outstring:="ok";
  elseif(status==1) then
    outstring:="warning";
  elseif(status==2) then
    outstring:="discard";
  elseif(status==3) then
    outstring:="error";
  elseif(status==4) then
    outstring:="fatal";
  elseif(status==5) then
    outstring:="pending";
  else
    outstring:="unknown_status";
  end if;
end statusToString;

public function loadOMSimulator
  output Integer status;
  external "C" status = OMSimulator_loadDLL();
end loadOMSimulator;

public function unloadOMSimulator
  output Integer status;
  external "C" status = OMSimulator_unloadDLL();
end unloadOMSimulator;

public function oms_getVersion "Returns the version number of this release"
  output String outString;
  external "C" outString = OMSimulator_oms_getVersion();
end oms_getVersion;

function oms_addBus
  input String cref;
  output Integer status;
  external "C" status = OMSimulator_oms_addBus(cref);
end oms_addBus;

function oms_addConnection
  input String crefA;
  input String crefB;
  output Integer status;
  external "C" status = OMSimulator_oms_addConnection(crefA,crefB);
end oms_addConnection;

function oms_addConnector
  input String cref;
  input Integer causality;
  input Integer type_;
  output Integer status;
  external "C" status = OMSimulator_oms_addConnector(cref,causality,type_);
end oms_addConnector;

function oms_addConnectorToBus
  input String busCref;
  input String connectorCref;
  output Integer status;
  external "C" status = OMSimulator_oms_addConnectorToBus(busCref,connectorCref);
end oms_addConnectorToBus;

function oms_addConnectorToTLMBus
  input String busCref;
  input String connectorCref;
  input String type_;
  output Integer status;
  external "C" status = OMSimulator_oms_addConnectorToTLMBus(busCref,connectorCref,type_);
end oms_addConnectorToTLMBus;

function oms_addDynamicValueIndicator
  input String signal;
  input String lower;
  input String upper;
  input Real stepSize;
  output Integer status;
  external "C" status = OMSimulator_oms_addDynamicValueIndicator(signal,lower,upper,stepSize);
end oms_addDynamicValueIndicator;

function oms_addEventIndicator
  input String signal;
  output Integer status;
  external "C" status = OMSimulator_oms_addEventIndicator(signal);
end oms_addEventIndicator;

function oms_addExternalModel
  input String cref;
  input String path;
  input String startscript;
  output Integer status;
  external "C" status = OMSimulator_oms_addExternalModel(cref,path,startscript);
end oms_addExternalModel;

function oms_addSignalsToResults
  input String cref;
  input String regex;
  output Integer status;
  external "C" status = OMSimulator_oms_addSignalsToResults(cref,regex);
end oms_addSignalsToResults;

function oms_addStaticValueIndicator
  input String signal;
  input Real lower;
  input Real upper;
  input Real stepSize;
  output Integer status;
  external "C" status = OMSimulator_oms_addStaticValueIndicator(signal,lower,upper,stepSize);
end oms_addStaticValueIndicator;

function oms_addSubModel
  input String cref;
  input String fmuPath;
  output Integer status;
  external "C" status = OMSimulator_oms_addSubModel(cref,fmuPath);
end oms_addSubModel;

function oms_addSystem
  input String cref;
  input Integer type_;
  output Integer status;
  external "C" status = OMSimulator_oms_addSystem(cref,type_);
end oms_addSystem;

function oms_addTimeIndicator
  input String signal;
  output Integer status;
  external "C" status = OMSimulator_oms_addTimeIndicator(signal);
end oms_addTimeIndicator;

function oms_addTLMBus
  input String cref;
  input Integer domain;
  input Integer dimensions;
  input Integer interpolation;
  output Integer status;
  external "C" status = OMSimulator_oms_addTLMBus(cref,domain,dimensions,interpolation);
end oms_addTLMBus;

function oms_addTLMConnection
  input String crefA;
  input String crefB;
  input Real delay;
  input Real alpha;
  input Real linearimpedance;
  input Real angularimpedance;
  output Integer status;
  external "C" status = OMSimulator_oms_addTLMConnection(crefA,crefB,delay,alpha,linearimpedance,angularimpedance);
end oms_addTLMConnection;

function oms_compareSimulationResults
  input String filenameA;
  input String filenameB;
  input String var;
  input Real relTol;
  input Real absTol;
  output Integer status;
  external "C" status = OMSimulator_oms_compareSimulationResults(filenameA,filenameB,var,relTol,absTol);
end oms_compareSimulationResults;

function oms_copySystem
  input String source;
  input String target;
  output Integer status;
  external "C" status = OMSimulator_oms_copySystem(source,target);
end oms_copySystem;

function oms_delete
  input String cref;
  output Integer status;
  external "C" status = OMSimulator_oms_delete(cref);
end oms_delete;

function oms_deleteConnection
  input String crefA;
  input String crefB;
  output Integer status;
  external "C" status = OMSimulator_oms_deleteConnection(crefA,crefB);
end oms_deleteConnection;

function oms_deleteConnectorFromBus
  input String busCref;
  input String connectorCref;
  output Integer status;
  external "C" status = OMSimulator_oms_deleteConnectorFromBus(busCref,connectorCref);
end oms_deleteConnectorFromBus;

function oms_deleteConnectorFromTLMBus
  input String busCref;
  input String connectorCref;
  output Integer status;
  external "C" status = OMSimulator_oms_deleteConnectorFromTLMBus(busCref,connectorCref);
end oms_deleteConnectorFromTLMBus;

function oms_export
  input String cref;
  input String filename;
  output Integer status;
  external "C" status = OMSimulator_oms_export(cref,filename);
end oms_export;

function oms_exportDependencyGraphs
  input String cref;
  input String initialization;
  input String event;
  input String simulation;
  output Integer status;
  external "C" status = OMSimulator_oms_exportDependencyGraphs(cref,initialization,event,simulation);
end oms_exportDependencyGraphs;

function oms_exportSnapshot
  input String cref;
  output String contents;
  output Integer status;
  external "C" status = OMSimulator_oms_exportSnapshot(cref,contents);
end oms_exportSnapshot;

function oms_extractFMIKind
  input String filename;
  output Integer kind;
  output Integer status;
  external "C" status = OMSimulator_oms_extractFMIKind(filename,kind);
end oms_extractFMIKind;

function oms_getBoolean
  input String cref;
  output Boolean value;
  output Integer status;
  external "C" status = OMSimulator_oms_getBoolean(cref,value);
end oms_getBoolean;

function oms_getFixedStepSize
  input String cref;
  output Real stepSize;
  output Integer status;
  external "C" status = OMSimulator_oms_getFixedStepSize(cref,stepSize);
end oms_getFixedStepSize;

function oms_getInteger
  input String cref;
  output Integer value;
  output Integer status;
  external "C" status = OMSimulator_oms_getInteger(cref,value);
end oms_getInteger;

function oms_getModelState
  input String cref;
  output Integer modelState;
  output Integer status;
  external "C" status = OMSimulator_oms_getModelState(cref,modelState);
end oms_getModelState;

function oms_getReal
  input String cref;
  output Real value;
  output Integer status;
  external "C" status = OMSimulator_oms_getReal(cref,value);
end oms_getReal;

function oms_getSolver
  input String cref;
  output Integer solver;
  output Integer status;
  external "C" status = OMSimulator_oms_getSolver(cref,solver);
end oms_getSolver;

function oms_getStartTime
  input String cref;
  output Real startTime;
  output Integer status;
  external "C" status = OMSimulator_oms_getStartTime(cref,startTime);
end oms_getStartTime;

function oms_getStopTime
  input String cref;
  output Real stopTime;
  output Integer status;
  external "C" status = OMSimulator_oms_getStopTime(cref,stopTime);
end oms_getStopTime;

function oms_getSubModelPath
  input String cref;
  output String path;
  output Integer status;
  external "C" status = OMSimulator_oms_getSubModelPath(cref,path);
end oms_getSubModelPath;

function oms_getSystemType
  input String cref;
  output Integer type_;
  output Integer status;
  external "C" status = OMSimulator_oms_getSystemType(cref,type_);
end oms_getSystemType;

function oms_getTolerance
  input String cref;
  output Real absoluteTolerance;
  output Real relativeTolerance;
  output Integer status;
  external "C" status = OMSimulator_oms_getTolerance(cref,absoluteTolerance,relativeTolerance);
end oms_getTolerance;

function oms_getVariableStepSize
  input String cref;
  output Real initialStepSize;
  output Real minimumStepSize;
  output Real maximumStepSize;
  output Integer status;
  external "C" status = OMSimulator_oms_getVariableStepSize(cref,initialStepSize,minimumStepSize,maximumStepSize);
end oms_getVariableStepSize;

function oms_faultInjection
  input String signal;
  input Integer faultType;
  input Real faultValue;
  output Integer status;
  external "C" status = OMSimulator_oms_faultInjection(signal,faultType,faultValue);
end oms_faultInjection;

function oms_importFile
  input String filename;
  output String cref;
  output Integer status;
  external "C" status = OMSimulator_oms_importFile(filename,cref);
end oms_importFile;

function oms_importSnapshot
  input String cref;
  input String snapshot;
  output Integer status;
  external "C" status = OMSimulator_oms_importSnapshot(cref,snapshot);
end oms_importSnapshot;

function oms_initialize
  input String cref;
  output Integer status;
  external "C" status = OMSimulator_oms_initialize(cref);
end oms_initialize;

function oms_instantiate
  input String cref;
  output Integer status;
  external "C" status = OMSimulator_oms_instantiate(cref);
end oms_instantiate;

function oms_list
  input String cref;
  output String contents;
  output Integer status;
  external "C" status = OMSimulator_oms_list(cref,contents);
end oms_list;

function oms_listUnconnectedConnectors
  input String cref;
  output String contents;
  output Integer status;
  external "C" status = OMSimulator_oms_listUnconnectedConnectors(cref,contents);
end oms_listUnconnectedConnectors;

function oms_loadSnapshot
  input String cref;
  input String snapshot;
  output String newCref;
  output Integer status;
  external "C" status = OMSimulator_oms_loadSnapshot(cref,snapshot,newCref);
end oms_loadSnapshot;

function oms_newModel
  input String cref;
  output Integer status;
  external "C" status = OMSimulator_oms_newModel(cref);
end oms_newModel;

function oms_removeSignalsFromResults
  input String cref;
  input String regex;
  output Integer status;
  external "C" status = OMSimulator_oms_removeSignalsFromResults(cref,regex);
end oms_removeSignalsFromResults;

function oms_rename
  input String cref;
  input String newCref;
  output Integer status;
  external "C" status = OMSimulator_oms_rename(cref,newCref);
end oms_rename;

function oms_reset
  input String cref;
  output Integer status;
  external "C" status = OMSimulator_oms_reset(cref);
end oms_reset;

function oms_RunFile
  input String filename;
  output Integer status;
  external "C" status = OMSimulator_oms_RunFile(filename);
end oms_RunFile;

function oms_setBoolean
  input String cref;
  input Boolean value;
  output Integer status;
  external "C" status = OMSimulator_oms_setBoolean(cref,value);
end oms_setBoolean;

function oms_setCommandLineOption
  input String cmd;
  output Integer status;
  external "C" status = OMSimulator_oms_setCommandLineOption(cmd);
end oms_setCommandLineOption;

function oms_setFixedStepSize
  input String cref;
  input Real stepSize;
  output Integer status;
  external "C" status = OMSimulator_oms_setFixedStepSize(cref,stepSize);
end oms_setFixedStepSize;

function oms_setInteger
  input String cref;
  input Integer value;
  output Integer status;
  external "C" status = OMSimulator_oms_setInteger(cref,value);
end oms_setInteger;

function oms_setLogFile
  input String filename;
  output Integer status;
  external "C" status = OMSimulator_oms_setLogFile(filename);
end oms_setLogFile;

function oms_setLoggingInterval
  input String cref;
  input Real loggingInterval;
  output Integer status;
  external "C" status = OMSimulator_oms_setLoggingInterval(cref,loggingInterval);
end oms_setLoggingInterval;

function oms_setLoggingLevel
  input Integer logLevel;
  output Integer status;
  external "C" status = OMSimulator_oms_setLoggingLevel(logLevel);
end oms_setLoggingLevel;

function oms_setReal
  input String cref;
  input Real value;
  output Integer status;
  external "C" status = OMSimulator_oms_setReal(cref,value);
end oms_setReal;

function oms_setRealInputDerivative
  input String cref;
  input Real value;
  output Integer status;
  external "C" status = OMSimulator_oms_setRealInputDerivative(cref,value);
end oms_setRealInputDerivative;

function oms_setResultFile
  input String cref;
  input String filename;
  input Integer bufferSize;
  output Integer status;
  external "C" status = OMSimulator_oms_setResultFile(cref,filename,bufferSize);
end oms_setResultFile;

function oms_setSignalFilter
  input String cref;
  input String regex;
  output Integer status;
  external "C" status = OMSimulator_oms_setSignalFilter(cref,regex);
end oms_setSignalFilter;

function oms_setSolver
  input String cref;
  input Integer solver;
  output Integer status;
  external "C" status = OMSimulator_oms_setSolver(cref,solver);
end oms_setSolver;

function oms_setStartTime
  input String cref;
  input Real startTime;
  output Integer status;
  external "C" status = OMSimulator_oms_setStartTime(cref,startTime);
end oms_setStartTime;

function oms_setStopTime
  input String cref;
  input Real stopTime;
  output Integer status;
  external "C" status = OMSimulator_oms_setStopTime(cref,stopTime);
end oms_setStopTime;

function oms_setTempDirectory
  input String newTempDir;
  output Integer status;
  external "C" status = OMSimulator_oms_setTempDirectory(newTempDir);
end oms_setTempDirectory;

function oms_setTLMPositionAndOrientation
  input String cref;
  input Real x1;
  input Real x2;
  input Real x3;
  input Real A11;
  input Real A12;
  input Real A13;
  input Real A21;
  input Real A22;
  input Real A23;
  input Real A31;
  input Real A32;
  input Real A33;
  output Integer status;
  external "C" status = OMSimulator_oms_setTLMPositionAndOrientation(cref,x1,x2,x3,A11,A12,A13,A21,A22,A23,A31,A32,A33);
end oms_setTLMPositionAndOrientation;

function oms_setTLMSocketData
  input String cref;
  input String address;
  input Integer managerPort;
  input Integer monitorPort;
  output Integer status;
  external "C" status = OMSimulator_oms_setTLMSocketData(cref,address,managerPort,monitorPort);
end oms_setTLMSocketData;

function oms_setTolerance
  input String cref;
  input Real absoluteTolerance;
  input Real relativeTolerance;
  output Integer status;
  external "C" status = OMSimulator_oms_setTolerance(cref,absoluteTolerance,relativeTolerance);
end oms_setTolerance;

function oms_setVariableStepSize
  input String cref;
  input Real initialStepSize;
  input Real minimumStepSize;
  input Real maximumStepSize;
  output Integer status;
  external "C" status = OMSimulator_oms_setVariableStepSize(cref,initialStepSize,minimumStepSize,maximumStepSize);
end oms_setVariableStepSize;

function oms_setWorkingDirectory
  input String newWorkingDir;
  output Integer status;
  external "C" status = OMSimulator_oms_setWorkingDirectory(newWorkingDir);
end oms_setWorkingDirectory;

function oms_simulate
  input String cref;
  output Integer status;
  external "C" status = OMSimulator_oms_simulate(cref);
end oms_simulate;

function oms_stepUntil
  input String cref;
  input Real stopTime;
  output Integer status;
  external "C" status = OMSimulator_oms_stepUntil(cref,stopTime);
end oms_stepUntil;

function oms_terminate
  input String cref;
  output Integer status;
  external "C" status = OMSimulator_oms_terminate(cref);
end oms_terminate;

annotation(__OpenModelica_Interface="util");
end OMSimulatorExt;

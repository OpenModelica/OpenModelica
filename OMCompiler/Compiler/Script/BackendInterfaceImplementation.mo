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

encapsulated package BackendInterfaceImplementation
" file:        BackendInterfaceImplementation.mo
  package:     BackendInterfaceImplementation
  description: Interface functions used to separate frontend and backend."

public import Absyn;
public import DAE;
public import FCore;
public import Values;

protected
import BackendInterface;
import BackendCevalInterface;
import CevalScript;
import FGraph;
import NFApi;
import NFInteractive;
import NFScriptVariables;
import RewriteRules;
import StaticScript;
import SymbolTable;
import InstHashTable;

public function initializeBackendInterface
algorithm
  BackendInterface.initializeBackendInterface(BackendInterface.BACKEND_INTERFACE_FUNCTIONS(
    noRewriteRulesFrontEnd,
    rewriteFrontEnd,
    appendLibrary,
    InstHashTable.init,
    evalScriptingFunction,
    NFInteractive.valueExp));
  BackendCevalInterface.initializeBackendInterface(BackendCevalInterface.BACKEND_INTERFACE_FUNCTIONS(
    cevalInteractiveFunctions,
    cevalCallFunction,
    elabCallInteractive));
end initializeBackendInterface;

protected

function cevalInteractiveFunctions
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input DAE.Exp inExp;
  input Absyn.Msg inMsg;
  input Integer inNumIter;
  output FCore.Cache outCache;
  output Values.Value outValue;
algorithm
  (outCache, outValue) := CevalScript.cevalInteractiveFunctions( inCache, inEnv, inExp, inMsg, inNumIter);
end cevalInteractiveFunctions;

function cevalCallFunction
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input DAE.Exp inExp;
  input list<Values.Value> inValues;
  input Boolean inImplInst;
  input Absyn.Msg inMsg;
  input Integer inNumIter = 1;
  output FCore.Cache outCache;
  output Values.Value outValue;
algorithm
  (outCache, outValue) := CevalScript.cevalCallFunction(inCache, inEnv, inExp, inValues, inImplInst, inMsg, inNumIter);
end cevalCallFunction;

function elabCallInteractive "Note: elabCall_InteractiveFunction is set in the error buffer; the called function should pop it"
  input FCore.Cache inCache;
  input FCore.Graph inEnv;
  input Absyn.ComponentRef inCref;
  input list<Absyn.Exp> inExps;
  input list<Absyn.NamedArg> inNamedArgs;
  input Boolean inImplInst;
  input DAE.Prefix inPrefix;
  input SourceInfo inInfo;
  output FCore.Cache outCache;
  output DAE.Exp outExp;
  output DAE.Properties outProperties;
algorithm
  (outCache, outExp, outProperties) :=
    StaticScript.elabCallInteractive(inCache, inEnv, inCref, inExps, inNamedArgs, inImplInst, inPrefix, inInfo);
end elabCallInteractive;

function evalScriptingFunction
  input String name;
  input list<Values.Value> args;
  input SourceInfo info;
  output Values.Value result;
protected
  FCore.Graph env;
algorithm
  // The script loop releases the nodes of the scope it evaluates in once the
  // statement is done, see NFInteractive.evaluate.
  if name == "clear" then
    SymbolTable.reset();
    NFScriptVariables.clear();
    NFApi.clearCache(releaseNodes = false);
    result := Values.BOOL(true);
    return;
  elseif name == "clearProgram" then
    SymbolTable.clearProgram();
    NFApi.clearCache(releaseNodes = false);
    result := Values.BOOL(true);
    return;
  end if;

  // Only these look classes up in the old frontend's environment.
  env := if listMember(name, {"getExternalFunctions", "generateCode", "generateHeader",
                              "generateSeparateCode", "generateSeparateCodeDependencies"})
    then SymbolTable.buildEnv() else FGraph.empty();
  (_, result) := CevalScript.cevalInteractiveFunctions2(FCore.emptyCache(), env,
    name, args, Absyn.MSG(info));
end evalScriptingFunction;

function noRewriteRulesFrontEnd
  output Boolean noRules;
algorithm
  noRules := RewriteRules.noRewriteRulesFrontEnd();
end noRewriteRulesFrontEnd;

function rewriteFrontEnd
  input Absyn.Exp inExp;
  output Absyn.Exp outExp;
  output Boolean isChanged;
algorithm
  (outExp,isChanged) := RewriteRules.rewriteFrontEnd(inExp);
end rewriteFrontEnd;

function appendLibrary
  input Absyn.Path modelName;
  input String modelicaPath;
  output Absyn.Program program;
  output Boolean success;
algorithm
  program := SymbolTable.getAbsyn();
  (program, success) := CevalScript.loadModel({(modelName, "", {"default"}, false)},
    modelicaPath, program, true, true, true, false);
  SymbolTable.setAbsyn(program);
end appendLibrary;

annotation(__OpenModelica_Interface="backend_main");
end BackendInterfaceImplementation;

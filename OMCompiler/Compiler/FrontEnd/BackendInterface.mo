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

encapsulated package BackendInterface
" file:        BackendInterface.mo
  package:     BackendInterface
  description: Interface functions used to separate frontend and backend."

public import Absyn;
public import DAE;
public import Values;

protected
import Error;
import Global;

public

uniontype BackendInterfaceFunctions
  record BACKEND_INTERFACE_FUNCTIONS
    partialNoRewriteRulesFrontEnd noRewriteRulesFrontEnd;
    partialRewriteFrontEnd rewriteFrontEnd;
    partialAppendLibrary appendLibrary;
    partialInitInstHashTable initInstHashTable;
    partialEvalScriptingFunction evalScriptingFunction;
    partialScriptValueExp scriptValueExp;
  end BACKEND_INTERFACE_FUNCTIONS;
end BackendInterfaceFunctions;

public function initializeBackendInterface
  input BackendInterfaceFunctions inFunctions;
algorithm
  setGlobalRoot(Global.backendInterface, inFunctions);
end initializeBackendInterface;

public function initializeWithoutBackend
  "A table for a host that has no backend: no rewrite rules, no library
   loading, and nothing to prepare for the old instantiation, which such a host
   never runs. AbsynToSCode.translateAbsyn2SCode reaches initInstHashTable
   through this table, so anything that translates a program at all has to
   install one; the compiler does it from BackendInterfaceImplementation and a
   frontend-only tool -- the documentation generator -- from here, which is why
   this lives beside the table rather than in the frontend."
algorithm
  initializeBackendInterface(BACKEND_INTERFACE_FUNCTIONS(
    noBackendRewriteRules, keepExpression, noBackendLibrary, doNothing, noScriptingFunctions,
    noScriptValueExp));
end initializeWithoutBackend;

protected function noBackendRewriteRules
  output Boolean noRules = true;
end noBackendRewriteRules;

protected function keepExpression
  input Absyn.Exp inExp;
  output Absyn.Exp outExp = inExp;
  output Boolean isChanged = false;
end keepExpression;

protected function noBackendLibrary
  input Absyn.Path modelName;
  input String modelicaPath;
  output Absyn.Program program = Absyn.Program.PROGRAM({}, Absyn.Within.TOP());
  output Boolean success = false;
end noBackendLibrary;

protected function doNothing
end doNothing;

protected function noScriptingFunctions
  input String name;
  input list<Values.Value> args;
  input SourceInfo info;
  output Values.Value result;
algorithm
  Error.addInternalError(getInstanceName() + ": no scripting API to evaluate " + name, info);
  fail();
end noScriptingFunctions;

protected function noScriptValueExp
  input Values.Value value;
  input DAE.Type ty;
  output Absyn.Exp exp;
algorithm
  fail();
end noScriptValueExp;

public

function noRewriteRulesFrontEnd
  output Boolean noRules;
protected
  BackendInterfaceFunctions functions;
  partialNoRewriteRulesFrontEnd func;
algorithm
  functions := getGlobalRoot(Global.backendInterface);
  func := functions.noRewriteRulesFrontEnd;
  noRules := func();
end noRewriteRulesFrontEnd;

function rewriteFrontEnd
  input Absyn.Exp inExp;
  output Absyn.Exp outExp;
  output Boolean isChanged;
protected
  BackendInterfaceFunctions functions;
  partialRewriteFrontEnd func;
algorithm
  functions := getGlobalRoot(Global.backendInterface);
  func := functions.rewriteFrontEnd;
  (outExp,isChanged) := func(inExp);
end rewriteFrontEnd;

function appendLibrary
  input Absyn.Path modelName;
  input String modelicaPath;
  output Absyn.Program program;
  output Boolean success;
protected
  BackendInterfaceFunctions functions;
  partialAppendLibrary func;
algorithm
  functions := getGlobalRoot(Global.backendInterface);
  func := functions.appendLibrary;
  (program, success) := func(modelName, modelicaPath);
end appendLibrary;

function initInstHashTable
protected
  BackendInterfaceFunctions functions;
  partialInitInstHashTable func;
algorithm
  functions := getGlobalRoot(Global.backendInterface);
  func := functions.initInstHashTable;
  func();
end initInstHashTable;

function evalScriptingFunction
  "Evaluates a call to an OpenModelica.Scripting function, named as the old
   frontend names it (the external name of the builtin, if it has one)."
  input String name;
  input list<Values.Value> args;
  input SourceInfo info;
  output Values.Value result;
protected
  BackendInterfaceFunctions functions;
  partialEvalScriptingFunction func;
algorithm
  functions := getGlobalRoot(Global.backendInterface);
  func := functions.evalScriptingFunction;
  result := func(name, args, info);
end evalScriptingFunction;

function scriptValueExp
  "A value of a script variable as an expression, for a value that
   NFScriptVariables does not keep as a literal. The type is that of the
   variable, which gives the element type of an empty array."
  input Values.Value value;
  input DAE.Type ty;
  output Absyn.Exp exp;
protected
  BackendInterfaceFunctions functions;
  partialScriptValueExp func;
algorithm
  functions := getGlobalRoot(Global.backendInterface);
  func := functions.scriptValueExp;
  exp := func(value, ty);
end scriptValueExp;

partial function partialNoRewriteRulesFrontEnd
  output Boolean noRules;
end partialNoRewriteRulesFrontEnd;

partial function partialRewriteFrontEnd
  input Absyn.Exp inExp;
  output Absyn.Exp outExp;
  output Boolean isChanged;
end partialRewriteFrontEnd;

partial function partialAppendLibrary
  input Absyn.Path modelName;
  input String modelicaPath;
  output Absyn.Program program;
  output Boolean success;
end partialAppendLibrary;

partial function partialInitInstHashTable
end partialInitInstHashTable;

partial function partialScriptValueExp
  input Values.Value value;
  input DAE.Type ty;
  output Absyn.Exp exp;
end partialScriptValueExp;

partial function partialEvalScriptingFunction
  input String name;
  input list<Values.Value> args;
  input SourceInfo info;
  output Values.Value result;
end partialEvalScriptingFunction;

annotation(__OpenModelica_Interface="frontend_dump");
end BackendInterface;

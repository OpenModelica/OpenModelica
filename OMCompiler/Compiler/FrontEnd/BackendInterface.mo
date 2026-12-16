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
    partialAppendLibrary appendLibrary;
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
  "A table for a host that has no backend: no library loading, no scripting
   functions and no script variables. The new frontend reaches the table, e.g.
   to load a library that it does not find, so a host that instantiates
   without the compiler -- the documentation generator -- installs this one;
   the compiler installs its own from BackendInterfaceImplementation."
algorithm
  initializeBackendInterface(BACKEND_INTERFACE_FUNCTIONS(
    noBackendLibrary, noScriptingFunctions, noScriptValueExp));
end initializeWithoutBackend;

protected function noBackendLibrary
  input Absyn.Path modelName;
  input String modelicaPath;
  output Absyn.Program program = Absyn.Program.PROGRAM({}, Absyn.Within.TOP());
  output Boolean success = false;
end noBackendLibrary;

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

partial function partialAppendLibrary
  input Absyn.Path modelName;
  input String modelicaPath;
  output Absyn.Program program;
  output Boolean success;
end partialAppendLibrary;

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

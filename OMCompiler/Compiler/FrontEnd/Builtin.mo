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

encapsulated package Builtin
" file:        Builtin.mo
  package:     Builtin
  description: Builting tyepes and variables


  This module defines the builtin types, variables and functions in Modelica.

  There are several builtin attributes defined in the builtin types, such as unit, start, etc."

import Absyn;
import DAE;

protected

import Config;

public function variableIsBuiltin
 "Returns true if cref is a builtin variable.
  Currently only 'time' is a builtin variable."
  input DAE.ComponentRef cref;
  output Boolean b;
algorithm
  b := match cref
    local
      String id;
    case DAE.CREF_IDENT(ident=id) then variableNameIsBuiltin(id);
    else false;
  end match;
end variableIsBuiltin;

public function variableNameIsBuiltin
 "Returns true if cref is a builtin variable.
  Currently only 'time' is a builtin variable."
  input String name;
  output Boolean b;
algorithm
  b := match name
    case "time" then true;
    //If accepting Optimica then these variabels are also builtin
    case "startTime" then Config.acceptOptimicaGrammar();
    case "finalTime" then Config.acceptOptimicaGrammar();
    case "objective" then Config.acceptOptimicaGrammar();
    case "objectiveIntegrand" then Config.acceptOptimicaGrammar();
    else false;
  end match;
end variableNameIsBuiltin;

public function isDer
  input Absyn.Path inPath;
algorithm
  ():=
  match inPath
    local Absyn.Path path;
    case Absyn.IDENT(name = "der") then ();
    case Absyn.FULLYQUALIFIED(path) algorithm isDer(path); then ();
  end match;
end isDer;

annotation(__OpenModelica_Interface="frontend");
end Builtin;

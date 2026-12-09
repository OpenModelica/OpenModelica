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

encapsulated package PrefixUtil
" file:         PrefixUtil.mo
  package:     PrefixUtil
  description: PrefixUtil management


  When instantiating an expression, there is a prefix that
  has to be added to each variable name to be able to use it in the
  flattened equation set.

  A prefix for a variable x could be for example a.b.c so that the
  fully qualified name is a.b.c.x."


public import DAE;
public import File;

protected

import ComponentReference;
//import Util;
import MetaModelica.Dangerous;

public function writeComponentPrefix
  input File.File file;
  input DAE.ComponentPrefix pre;
  input File.Escape escape=File.Escape.None;
algorithm
  () := match pre
    case DAE.PRE(next=DAE.NOCOMPPRE())
    algorithm
      File.writeEscape(file, pre.prefix, escape);
      ComponentReference.writeSubscripts(file, pre.subscripts, escape);
    then ();
    case DAE.PRE()
    algorithm
      writeComponentPrefix(file, pre.next); // Stored in reverse order...
      File.writeEscape(file, pre.prefix, escape);
      ComponentReference.writeSubscripts(file, pre.subscripts, escape);
    then ();
    else ();
  end match;
end writeComponentPrefix;

public function hasSubs "Function: crefHaveSubs
  Checks whether Prefix has any subscripts, recursive "
  input DAE.ComponentPrefix pre;
  output Boolean ob;
algorithm
  ob := match pre
    case DAE.PRE(subscripts = {}) then hasSubs(pre.next);
    case DAE.PRE() then true;
    else false;
  end match;
end hasSubs;

annotation(__OpenModelica_Interface="frontend");
end PrefixUtil;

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

encapsulated package InstStateMachineUtil
" file:        InstStateMachineUtil.mo
  package:     InstStateMachineUtil
  description: Model instantiation

  This module contains utility functions for the instantiation of Modelica state machines."

public import DAE;

protected import HashTable;
protected import HashTableSM1;
protected import HashTableCG;
protected import HashSet;
protected import Util;

public uniontype SMNode
  record SMNODE "Collecting information about a state/mode"
    //DAE.Ident ident;
    DAE.ComponentRef componentRef;
    Boolean isInitial;
    HashSet.HashSet edges "relations to other modes due to in- and out-going transitions";
  end SMNODE;
end SMNode;

public uniontype FlatSMGroup
  record FLAT_SM_GROUP "Collecting information about a group of state components forming a flat state machine"
    DAE.ComponentRef initState;
    array<DAE.ComponentRef> states;
  end FLAT_SM_GROUP;
end FlatSMGroup;

public uniontype AdjacencyTable
  record ADJACENCY_TABLE
    HashTable.HashTable cref2index "Map cref to corresponding index in adjacency matrix";
    array<array<Boolean>> adjacency "Adjacency matrix showing which modes are connected by transitions";
  end ADJACENCY_TABLE;
end AdjacencyTable;

// Table having crefs as keys and corresponding SMNODE as value
type SMNodeTable = HashTableSM1.HashTable;

// Table mapping crefs of SMNodes to corresponding crefs of FlatSMGroup
type SMNodeToFlatSMGroupTable = HashTableCG.HashTable;

constant String SMS_PRE = "smOf" "prefix for flat State Machine names";

protected
constant Boolean DEBUG_SMDUMP = false "enable verbose stdout debug information during elaboration";









annotation(__OpenModelica_Interface="frontend");
end InstStateMachineUtil;

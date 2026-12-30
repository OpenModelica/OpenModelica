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

encapsulated package SimCodeCodegenUtil
"SimCode queries the code generators need: the variable, value-reference and
  equation lookups they call while emitting code."

import Absyn;
import BackendDAE;
import DAE;
import DoubleEnded;
import ExpressionBasics;
import HashTable;
import HashTableCrIListArray;
import HashTableCrILst;
import SimCode;
import SimCodeFunction;
import SimCodeVar;
import Types;
import UnorderedSet;
import Util;

protected
import AbsynUtil;
import Array;
import Autoconf;
import AvlTreeCRToInt;
import BaseHashTable;
import ClassInf;
import ComponentReference;
import ComponentReferenceBasics;
import Config;
import DAEDump;
import MetaModelica.Dangerous;
import Error;
import ErrorExt;
import Expression;
import ExpressionDump;
import Flags;
import Global;
import HashTableCrefSimVar;
import List;
import SimCodeFunctionUtil;
import SimCodeUtilShared;
import StringUtil;
import System;
import UnitConversion;
import UnitParserExt;
import UnorderedMap;

public

protected function compareEqSystems
  input SimCode.SimEqSystem eq1;
  input SimCode.SimEqSystem eq2;
  output Boolean b;
algorithm
  b := simEqSystemIndex(eq1) > simEqSystemIndex(eq2);
end compareEqSystems;

public function sortEqSystems
  input list<SimCode.SimEqSystem> eqs;
  output list<SimCode.SimEqSystem> outEqs;
algorithm
  outEqs := List.flatten(list(expandEntwined(eq) for eq in eqs));
  outEqs := List.sort(outEqs, compareEqSystems);
  // the new backend also lists the single calls of entwined equations on their own
  outEqs := List.sortedUnique(outEqs, equalEqSystemIndex);
end sortEqSystems;

protected function equalEqSystemIndex
  input SimCode.SimEqSystem eq1;
  input SimCode.SimEqSystem eq2;
  output Boolean b = simEqSystemIndex(eq1) == simEqSystemIndex(eq2);
end equalEqSystemIndex;

protected function expandEntwined
  "expands entwined equations to their body equation systems
  used for serializing"
  input SimCode.SimEqSystem eq;
  output list<SimCode.SimEqSystem> eqs;
algorithm
  eqs := match eq
    case SimCode.SES_ENTWINED_ASSIGN() then eq :: eq.single_calls;
    else {eq};
  end match;
end expandEntwined;

public function getClockIndex "author: rfranke
  Returns the index of the clock of a variable or zero non-clocked variables"
  input SimCodeVar.SimVar simVar;
  input SimCode.SimCode simCode;
  output Option<Integer> clockIndex;
protected
  DAE.ComponentRef cref;
  HashTable.HashTable clkHT;
algorithm
  cref := getSimVarCompRef(simVar);
  clockIndex := match simCode
    case SimCode.SIMCODE(crefToClockIndexHT=clkHT) then
      if BaseHashTable.hasKey(cref, clkHT)
      then SOME(BaseHashTable.get(cref, clkHT))
      else NONE();
  end match;
end getClockIndex;

public function getSimVarCompRef
  input SimCodeVar.SimVar inVar;
  output DAE.ComponentRef outComp;
algorithm
  outComp := inVar.name;
end getSimVarCompRef;

public function getSubPartitions
  input list<SimCode.ClockedPartition> inPartitions;
  output list<SimCode.SubPartition> outSubPartitions;
algorithm
  outSubPartitions := List.flatten(List.map(inPartitions, getSubPartition));
end getSubPartitions;

public function getSubPartition
  input SimCode.ClockedPartition inPartition;
  output list<SimCode.SubPartition> outSubPartitions;
algorithm
  outSubPartitions := inPartition.subPartitions;
end getSubPartition;

public function getClockedEquations
  input list<SimCode.SubPartition> inSubPartitions;
  output list<SimCode.SimEqSystem> outEqs = {};
algorithm
  for part in inSubPartitions loop
    outEqs := listAppend(part.equations, outEqs);
    outEqs := listAppend(part.removedEquations, outEqs);
  end for;
end getClockedEquations;

public function jacobianColumnsAreEmpty
  input list<SimCode.JacobianColumn> columns;
  output Boolean b = true;
algorithm
  for col in columns loop
    if not (listEmpty(col.columnEqns) and listEmpty(col.constantEqns)) then
      b := false;
      return;
    end if;
  end for;
end jacobianColumnsAreEmpty;

public function stripAsubIfNoIter
  "Strips a RELATION's optionExpisASUB (see the comment on DAE.RELATION, and
  NBEvents.mo's asubTuple) whenever the caller has no regenerated for-loop of its
  own around this expression (hasIter = false). optionExpisASUB names the iterator
  cref a state-event condition was originally wrapped in, so the C code of a
  zero crossing can offset storedRelations[] per iteration -- but that only
  compiles when the SAME for-loop is regenerated at the call site, giving the
  iterator an actual in-scope C variable. When the caller has already fully unrolled
  this expression into an independent scalar occurrence (hasIter = false), the
  RELATION's own index is already correct standalone, and the stored iterator cref
  has no corresponding loop variable to reference: codegen falls back to emitting
  its bare (often source-level, e.g. \"i\") name, which doesn't compile (see
  PNlib.Test2.mos)."
  input DAE.Exp exp;
  input Boolean hasIter;
  output DAE.Exp outExp;
algorithm
  outExp := if hasIter then exp else match exp
    case DAE.RELATION(optionExpisASUB = SOME(_))
      then DAE.RELATION(exp.exp1, exp.operator, exp.exp2, exp.index, NONE());
    case DAE.LBINARY()
      then DAE.LBINARY(stripAsubIfNoIter(exp.exp1, hasIter), exp.operator, stripAsubIfNoIter(exp.exp2, hasIter));
    case DAE.LUNARY()
      then DAE.LUNARY(exp.operator, stripAsubIfNoIter(exp.exp, hasIter));
    else exp;
  end match;
end stripAsubIfNoIter;

public function dimsToAllIndexes
  input DAE.Dimensions inDims;
  output list<list<Integer>> outIndexes;
protected
  list<Integer> ilst;
  list<list<Integer>> lstlst;
algorithm
  ilst := Expression.dimensionsSizes(inDims);
  lstlst := List.map(ilst, List.intRange);
  outIndexes := dimsToAllIndexes1(lstlst);
end dimsToAllIndexes;

protected function dimsToAllIndexes1
  input list<list<Integer>> inDims;
  output list<list<Integer>> oAllIndex;
algorithm
  oAllIndex := match inDims
    local
      list<Integer> dims;
      list<list<Integer>> rest, indxes;
    case dims::{}
      algorithm
        indxes := List.map(dims, List.create);
      then
        indxes;
    case dims::rest
      algorithm
        indxes := dimsToAllIndexes1(rest);
        // cons for each element in dims
        indxes := List.fold1(dims, dimsToAllIndexes2, indxes, {});
      then
        indxes;
  end match;
end dimsToAllIndexes1;

protected function dimsToAllIndexes2
  input Integer i;
  input list<list<Integer>> iIndex;
  input list<list<Integer>> iAllIndex;
  output list<list<Integer>> oAllIndex;
algorithm
  oAllIndex := List.map1(iIndex, List.consr, i);
  oAllIndex := listAppend(iAllIndex, oAllIndex);
end dimsToAllIndexes2;

public function getDefaultFmiInitialAttribute
 "Get the defualt fmi 2.0 initial attribute."
  input SimCodeVar.Variability variability;
  input SimCodeVar.Causality causality;
  output SimCodeVar.Initial initial_;
algorithm
  initial_ := match(variability, causality)
    // CONSTANT
    case (SimCodeVar.CONSTANT(), SimCodeVar.OUTPUT()) then SimCodeVar.EXACT();
    case (SimCodeVar.CONSTANT(), SimCodeVar.LOCAL()) then SimCodeVar.EXACT();

    // FIXED
    case (SimCodeVar.FIXED(), SimCodeVar.PARAMETER()) then SimCodeVar.EXACT();
    case (SimCodeVar.FIXED(), SimCodeVar.CALCULATED_PARAMETER()) then SimCodeVar.CALCULATED();
    case (SimCodeVar.FIXED(), SimCodeVar.LOCAL()) then SimCodeVar.CALCULATED();

    // TUNABLE
    case (SimCodeVar.TUNABLE(), SimCodeVar.PARAMETER()) then SimCodeVar.EXACT();
    case (SimCodeVar.TUNABLE(), SimCodeVar.CALCULATED_PARAMETER()) then SimCodeVar.CALCULATED();
    case (SimCodeVar.TUNABLE(), SimCodeVar.LOCAL()) then SimCodeVar.CALCULATED();

    // DISCRETE
    case (SimCodeVar.DISCRETE(), SimCodeVar.OUTPUT()) then SimCodeVar.CALCULATED();
    case (SimCodeVar.DISCRETE(), SimCodeVar.LOCAL()) then SimCodeVar.CALCULATED();

    // CONTINUOUS
    case (SimCodeVar.CONTINUOUS(), SimCodeVar.OUTPUT()) then SimCodeVar.CALCULATED();
    case (SimCodeVar.CONTINUOUS(), SimCodeVar.LOCAL()) then SimCodeVar.CALCULATED();

    else SimCodeVar.NONE_INITIAL();
  end match;
end getDefaultFmiInitialAttribute;

public function getFmiInitialAttributeStr
  "This function is called from FMUExport. It compares a variable's initial_ fmi attriute
  with the default expected (based on teh variability and causality of the variable). If it turns out
  to be the same as the default then it will return an empty string so that the value is not
  printed to the modelDescription.xml file. However, if the flag DUMP_FORCE_FMI_ATTRIBUTES is set,
  it will always print the attrbute whether it is equal to the defaul or not."
  input SimCodeVar.SimVar simVar;
  output String out_string = "";
protected
  SimCodeVar.Initial var_initial, default_initial;
algorithm
  if isNone(simVar.initial_) then
    return;
  end if;

  SOME(var_initial) := simVar.initial_;
  default_initial := getDefaultFmiInitialAttribute(Util.getOptionOrDefault(simVar.variability, SimCodeVar.CONTINUOUS())
                                                  , Util.getOptionOrDefault(simVar.causality, SimCodeVar.LOCAL()));

  if valueEq(var_initial, default_initial) and not Flags.isSet(Flags.DUMP_FORCE_FMI_ATTRIBUTES) then
    var_initial := SimCodeVar.NONE_INITIAL(); // Set it to NONE_INITIAL here so the case below turns it to ""
  end if;

  out_string := match var_initial
    case SimCodeVar.EXACT(__) then "exact";
    case SimCodeVar.APPROX(__) then "approx";
    case SimCodeVar.CALCULATED(__) then "calculated";
    case SimCodeVar.NONE_INITIAL(__) then "";
  end match;
end getFmiInitialAttributeStr;

public function simGenericCallString
  input SimCode.SimGenericCall call;
  output String str;
algorithm
  str := match call
    case SimCode.SINGLE_GENERIC_CALL() algorithm
      str := "single generic call " + intString(call.index) + " " + List.toString(call.iters, simIteratorString);
      str := str + "\n  " + ExpressionBasics.printExpStr(call.lhs) + " = " + ExpressionBasics.printExpStr(call.rhs) + ";";
    then str;

    case SimCode.IF_GENERIC_CALL() algorithm
      str := "if generic call " + intString(call.index) + " " + List.toString(call.iters, simIteratorString);
      str := str + List.toString(call.branches, simBranchString, List.Style.NEWLINE);
    then str;

    case SimCode.WHEN_GENERIC_CALL() algorithm
      str := "when generic call " + intString(call.index) + " " + List.toString(call.iters, simIteratorString);
      str := str + List.toString(call.branches, simBranchString, List.Style.NEWLINE);
    then str;

    else "";
  end match;
end simGenericCallString;

public function simBranchString
  input SimCode.SimBranch branch;
  output String str;
protected
  function simBranchBodyString
    input tuple<DAE.Exp, DAE.Exp> tpl;
    output String str = ExpressionBasics.printExpStr(Util.tuple21(tpl)) + " = " + ExpressionBasics.printExpStr(Util.tuple22(tpl)) + ";";
  end simBranchBodyString;
algorithm
  str := match branch
    local
      Boolean b;

    case SimCode.SIM_BRANCH() algorithm
      b := isSome(branch.condition);
      str := if b then "if " + ExpressionBasics.printExpStr(Util.getOption(branch.condition)) + " then\n" else "else\n";
      str := str + List.toString(branch.body, simBranchBodyString, List.Style.NEWLINE_INDENT);
      str := if b then str + "end if;" else str;
    then str;

    case SimCode.SIM_BRANCH_STMT() algorithm
      b := isSome(branch.condition);
      str := if b then "if " + ExpressionBasics.printExpStr(Util.getOption(branch.condition)) + " then\n" else "else\n";
      str := str + List.toString(branch.body, DAEDump.ppStatementStr, List.Style.NEWLINE_INDENT);
      str := if b then str + "\nend if;" else str;
    then str;

    else "";
  end match;
end simBranchString;

public function simVarString
  "returns the string representation of a SimVar in the following form
  index: <index>: <name> (alias <aliasvar>) [ protected ][ hideResult ] initial: <initialValue>\tarrCref:<arrayCref> index:(<variable_index>) [<numArrayElement>]"
  input SimCodeVar.SimVar inVar;
  output String s;
algorithm
  s := "index:" + intString(inVar.index) + ": " + ComponentReferenceBasics.printComponentRefStr(inVar.name);
  s := s + (match inVar.aliasvar
    local DAE.ComponentRef cr;
    case SimCodeVar.NOALIAS() then " (no alias) ";
    case SimCodeVar.ALIAS(varName = cr) then " (alias: " + ComponentReferenceBasics.printComponentRefStr(cr) + ") ";
    case SimCodeVar.NEGATEDALIAS(varName = cr) then " (negated alias: " + ComponentReferenceBasics.printComponentRefStr(cr) + ") ";
  end match);
  s := s + (if inVar.isProtected then " protected " else "");
  s := s + (if Util.getOptionOrDefault(inVar.hideResult, false) then " hideResult " else "");
  s := s + " initial: " + (if isSome(inVar.initialValue) then ExpressionDump.printOptExpStr(inVar.initialValue) else "");
  s := s + (if isSome(inVar.arrayCref) then "\tarrCref:" + ComponentReferenceBasics.printComponentRefStr(Util.getOption(inVar.arrayCref)) else "\tno arrCref");
  s := s + " index:(" + (if isSome(inVar.variable_index) then intString(Util.getOption(inVar.variable_index)) else "") + ")";
  s := s + " [" + stringDelimitList(inVar.numArrayElement, ",") + "]";
end simVarString;

public function setVariableIndexHelper
  input list<SimCodeVar.SimVar> inVars;
  input Integer inIndex;
  input Integer inFMIIndex;
  output list<SimCodeVar.SimVar> outVars;
  output Integer outIndex;
  output Integer outFMIIndex;
algorithm
  (outVars, (outIndex, outFMIIndex)) := List.mapFold(inVars, setVariableIndexHelper2, (inIndex, inFMIIndex));
end setVariableIndexHelper;

protected function setVariableIndexHelper2
  input output SimCodeVar.SimVar var;
  input output tuple<Integer, Integer> tpl;
protected
  Integer index, fmi_index;
algorithm
  (index, fmi_index) := tpl;

  var.variable_index := SOME(index);
  index := index + SimCodeUtilShared.getNumElems(var);

  if isSome(var.exportVar) then
    var.fmi_index := SOME(fmi_index);
    fmi_index := fmi_index + SimCodeUtilShared.getNumElems(var);
  else
    var.fmi_index := NONE();
  end if;

  tpl := (index, fmi_index);
end setVariableIndexHelper2;

public function unitConversion
  "CevalScriptBackend's convertUnits: value_to = factor*value_from + offset, and
   false where the two are of different dimensions."
  input String to;
  input String from;
  output Boolean converts = false;
  output Real factor = 1.0;
  output Real offset = 0.0;
algorithm
  ErrorExt.setCheckpoint(getInstanceName());
  try
    UnitParserExt.initSIUnits();
    (converts, factor, offset) := UnitConversion.convertUnits(to, from);
  else
  end try;
  ErrorExt.rollBack(getInstanceName());
  if not converts then
    factor := 1.0;
    offset := 0.0;
  end if;
end unitConversion;

public function radExponent
  "The exponent of rad in a unit, or 0 where it cannot be parsed."
  input String unit;
  output Integer rad = 0;
algorithm
  ErrorExt.setCheckpoint(getInstanceName());
  try
    UnitParserExt.initSIUnits();
    (rad, _) := UnitParserExt.angleExponents(unit);
  else
  end try;
  ErrorExt.rollBack(getInstanceName());
end radExponent;

public function createCrefToSimVarHT "author: unknown and marcusw
 Create a hash table that maps all variable names (crefs) to the simVar objects."
  input SimCode.ModelInfo modelInfo;
  output SimCode.HashTableCrefToSimVar outHT;
protected
  Integer size;
  SimCode.VarInfo varInfo;
  HashTableCrILst.HashTable arraySimVars;
  SimCodeVar.SimVars vars;
algorithm
  try
    varInfo := modelInfo.varInfo;
    vars := modelInfo.vars;
    size := varInfo.numStateVars + varInfo.numAlgVars + varInfo.numIntAlgVars + varInfo.numBoolAlgVars + varInfo.numAlgAliasVars +
            varInfo.numIntAliasVars + varInfo.numBoolAliasVars + varInfo.numParams + varInfo.numIntParams + varInfo.numBoolParams +
            varInfo.numOutVars + varInfo.numInVars + varInfo.numOptimizeConstraints + varInfo.numOptimizeFinalConstraints;
    size := intMax(size, 1023);
    outHT := HashTableCrefSimVar.emptyHashTableSized(size);
    arraySimVars := HashTableCrILst.emptyHashTableSized(size);

    outHT := List.fold(vars.stateVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    //true := intLt(size, -1);
    outHT := List.fold(vars.derivativeVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.algVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    arraySimVars := List.fold(vars.algVars, getArraySimVars, arraySimVars);
    outHT := List.fold(vars.discreteAlgVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.intAlgVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.boolAlgVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.paramVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    arraySimVars := List.fold(vars.paramVars, getArraySimVars, arraySimVars);
    outHT := List.fold(vars.intParamVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.boolParamVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.aliasVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    arraySimVars := List.fold(vars.aliasVars, getArraySimVars, arraySimVars);
    outHT := List.fold(vars.intAliasVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.boolAliasVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.stringAlgVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.stringParamVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.stringAliasVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.extObjVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.constVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.intConstVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.boolConstVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.stringConstVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.sensitivityVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.jacobianVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.seedVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.realOptimizeConstraintsVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
    outHT := List.fold(vars.realOptimizeFinalConstraintsVars, HashTableCrefSimVar.addSimVarToHashTable, outHT);
  else
    Error.addInternalError("function createCrefToSimVarHT failed", sourceInfo());
    fail();
  end try;
end createCrefToSimVarHT;

protected function getArraySimVars "author: marcusw
  store the array-cref of the variable in the hash table and add the variable-index as value. The variable is handled as array-variable,
  if it has more than one element as numArrayElement."
  input SimCodeVar.SimVar iSimVar;
  input HashTableCrILst.HashTable iArrayMapping;
  output HashTableCrILst.HashTable oArrayMapping;
protected
  DAE.ComponentRef name;
  DAE.ComponentRef arrayCref;
  HashTableCrILst.HashTable tmpArrayMapping = iArrayMapping;
  list<Integer> arrayVars;
  Integer index;
algorithm
  oArrayMapping := match iSimVar
    case SimCodeVar.SIMVAR(name=name, index=index, numArrayElement=_::_)
      algorithm
        arrayCref := ComponentReferenceBasics.crefStripLastSubs(name);
        if(BaseHashTable.hasKey(arrayCref, iArrayMapping)) then
          arrayVars := BaseHashTable.get(arrayCref, iArrayMapping);
          tmpArrayMapping := BaseHashTable.add((arrayCref, index::arrayVars), tmpArrayMapping);
        else
          tmpArrayMapping := BaseHashTable.add((arrayCref, {index}), tmpArrayMapping);
        end if;
        //print("markSimVarArrays: " + ComponentReferenceBasics.printComponentRefStr(name) + " for " + ComponentReferenceBasics.printComponentRefStr(ComponentReferenceBasics.crefStripLastSubs(name)) + "\n");
      then tmpArrayMapping;
    else
      then iArrayMapping;
  end match;
end getArraySimVars;

public function eqInfo
  input SimCode.SimEqSystem eq;
  output SourceInfo info;
algorithm
  info := match eq
    case SimCode.SES_RESIDUAL(source=DAE.SOURCE(info=info)) then info;
    case SimCode.SES_FOR_RESIDUAL(source=DAE.SOURCE(info=info)) then info;
    case SimCode.SES_GENERIC_RESIDUAL(source=DAE.SOURCE(info=info)) then info;
    case SimCode.SES_SIMPLE_ASSIGN(source=DAE.SOURCE(info=info)) then info;
    case SimCode.SES_SIMPLE_ASSIGN_CONSTRAINTS(source=DAE.SOURCE(info=info)) then info;
    case SimCode.SES_ARRAY_CALL_ASSIGN(source=DAE.SOURCE(info=info)) then info;
    case SimCode.SES_RESIZABLE_ASSIGN(source=DAE.SOURCE(info=info)) then info;
    case SimCode.SES_GENERIC_ASSIGN(source=DAE.SOURCE(info=info)) then info;
    case SimCode.SES_ENTWINED_ASSIGN(source=DAE.SOURCE(info=info)) then info;
    case SimCode.SES_WHEN(source=DAE.SOURCE(info=info)) then info;
    case SimCode.SES_FOR_LOOP(source=DAE.SOURCE(info=info)) then info;
  end match;
end eqInfo;

public function simEqSystemIndex
  input SimCode.SimEqSystem eq;
  output Integer index;
algorithm
  index := match eq
    case SimCode.SES_RESIDUAL(index=index) then index;
    case SimCode.SES_FOR_RESIDUAL(index=index) then index;
    case SimCode.SES_GENERIC_RESIDUAL(index=index) then index;
    case SimCode.SES_SIMPLE_ASSIGN(index=index) then index;
    case SimCode.SES_SIMPLE_ASSIGN_CONSTRAINTS(index=index) then index;
    case SimCode.SES_ARRAY_CALL_ASSIGN(index=index) then index;
    case SimCode.SES_RESIZABLE_ASSIGN(index=index) then index;
    case SimCode.SES_GENERIC_ASSIGN(index=index) then index;
    case SimCode.SES_ENTWINED_ASSIGN(index=index) then index;
    case SimCode.SES_IFEQUATION(index=index) then index;
    case SimCode.SES_ALGORITHM(index=index) then index;
    case SimCode.SES_INVERSE_ALGORITHM(index=index) then index;
    case SimCode.SES_LINEAR(SimCode.LINEARSYSTEM(index=index)) then index;
    case SimCode.SES_NONLINEAR(SimCode.NONLINEARSYSTEM(index=index)) then index;
    case SimCode.SES_MIXED(index=index) then index;
    case SimCode.SES_WHEN(index=index) then index;
    case SimCode.SES_FOR_LOOP(index=index) then index;
    case SimCode.SES_FOR_EQUATION(index=index) then index;
    case SimCode.SES_ALIAS(index=index) then index;
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{"SimCodeUtil.simEqSystemIndex failed"});
      then fail();
  end match;
end simEqSystemIndex;

public function countDynamicExternalFunctions
  input list<SimCodeFunction.Function> inFncLst;
  output Integer outDynLoadFuncs;
algorithm
  outDynLoadFuncs:= match inFncLst
  local
     list<SimCodeFunction.Function> rest;
     Integer i;
  case {}
     then
       0;
  case SimCodeFunction.EXTERNAL_FUNCTION(dynamicLoad=true)::rest
     algorithm
      i := countDynamicExternalFunctions(rest);
    then
      intAdd(i, 1);
  case _::rest
    algorithm
      i := countDynamicExternalFunctions(rest);
    then
      i;
end match;
end countDynamicExternalFunctions;

public function getVarIndexListByMapping "author: marcusw
  Return the variable indices stored for the given variable in the mapping-table. If the variable is part of an array, all array indices are returned."
  input HashTableCrIListArray.HashTable iVarToArrayIndexMapping;
  input DAE.ComponentRef iVarName;
  input Boolean iColumnMajor;
  input String iIndexForUndefinedReferences;
  output list<String> oVarIndexList; //if the variable is part of an array, all array indices are returned in this list (the list contains one element if the variable is a scalar)
algorithm
  (oVarIndexList,_) := getVarIndexInfosByMapping(iVarToArrayIndexMapping, iVarName, iColumnMajor, iIndexForUndefinedReferences);
end getVarIndexListByMapping;

public function getVarIndexHeadByMapping "author: phannebohm
  Return the head of variable indices stored for the given variable in the mapping-table, similar to getVarIndexListByMapping."
  input HashTableCrIListArray.HashTable iVarToArrayIndexMapping;
  input DAE.ComponentRef iVarName;
  input Boolean iColumnMajor;
  input String iIndexForUndefinedReferences;
  output String oVarIndex;
algorithm
  oVarIndex := getVarIndexAtByMapping(iVarToArrayIndexMapping, iVarName, iColumnMajor, iIndexForUndefinedReferences, false);
end getVarIndexHeadByMapping;

public function getVarIndexByMapping "author: marcusw
  Return the variable index stored for the given variable in the mapping-table."
  input HashTableCrIListArray.HashTable iVarToArrayIndexMapping;
  input DAE.ComponentRef iVarName;
  input Boolean iColumnMajor;
  input String iIndexForUndefinedReferences;
  output String oConcreteVarIndex; //the scalar index of the variable (this value is always part of oVarIndexList)
algorithm
  oConcreteVarIndex := getVarIndexAtByMapping(iVarToArrayIndexMapping, iVarName, iColumnMajor, iIndexForUndefinedReferences, true);
end getVarIndexByMapping;

protected function getVarIndexAtByMapping
  "The concrete index or the first index of getVarIndexInfosByMapping,
   without the indices of the whole array."
  input HashTableCrIListArray.HashTable iVarToArrayIndexMapping;
  input DAE.ComponentRef iVarName;
  input Boolean iColumnMajor;
  input String iIndexForUndefinedReferences;
  input Boolean iConcrete;
  output String oVarIndex = iIndexForUndefinedReferences;
protected
  DAE.ComponentRef varName;
  list<DAE.Subscript> arraySubscripts;
  list<Integer> arrayDimensions;
  array<Integer> varIndices;
  Integer arraySize, pos, idx;
  Boolean isContiguous, toColumnMajor;
algorithm
  arraySubscripts := ComponentReference.crefLastSubs(iVarName);
  varName := ComponentReferenceBasics.crefStripLastSubs(iVarName);
  if BaseHashTable.hasKey(varName, iVarToArrayIndexMapping) then
    (arrayDimensions, varIndices) := BaseHashTable.get(varName, iVarToArrayIndexMapping);
    isContiguous := arrayLength(varIndices) == 1;
    arraySize := if isContiguous then List.fold(arrayDimensions, intMul, 1) else arrayLength(varIndices);
    pos := SimCodeUtilShared.getScalarElementIndex(arraySubscripts, arrayDimensions);
    toColumnMajor := iColumnMajor and listLength(arrayDimensions) > 1;
    if toColumnMajor then
      pos := convertIndexToColumnMajor(pos, arrayDimensions);
      if isVarIndexListConsecutive(iVarToArrayIndexMapping, iVarName) then
        pos := convertIndexToColumnMajor(pos, arrayDimensions);
      end if;
    end if;
    true := pos >= 1 and pos <= arraySize;
    if not iConcrete then
      pos := 1;
    end if;
    idx := if toColumnMajor then convertIndexToColumnMajor(pos, listReverse(arrayDimensions)) else pos;
    if isContiguous then
      idx := arrayGet(varIndices, 1) + idx - 1;
    else
      idx := arrayGet(varIndices, idx);
    end if;
    if idx < 0 then
      oVarIndex := intString(-idx - 1);
    elseif idx > 0 then
      oVarIndex := intString(idx - 1);
    end if;
  else
    Error.addMessage(Error.INTERNAL_ERROR, {"GetVarIndexListByMapping: No Element for " + ComponentReferenceBasics.printComponentRefStr(varName) + " found!"});
  end if;
end getVarIndexAtByMapping;

public function providesDirectionalDerivative
  input SimCode.SimCode inSimCode;
  output Boolean b;
algorithm
  b := match inSimCode
    case SimCode.SIMCODE(modelStructure=SOME(SimCode.FMIMODELSTRUCTURE(continuousPartialDerivatives=SOME(_))))
    then true;
    else false;
  end match;
end providesDirectionalDerivative;

protected function getVarIndexInfosByMapping "author: marcusw
  Return the variable indices stored for the given variable in the mapping-table."
  input HashTableCrIListArray.HashTable iVarToArrayIndexMapping;
  input DAE.ComponentRef iVarName;
  input Boolean iColumnMajor; //true if the subscripts should be evaluated in column major
  input String iIndexForUndefinedReferences;
  output list<String> oVarIndexList; //if the variable is part of an array, all array indices are returned in this list (the list contains one element if the variable is a scalar)
  output String oConcreteVarIndex = ""; //the scalar index of the variable (this value is always part of oVarIndexList)
protected
  DAE.ComponentRef varName = iVarName;
  Integer arrayIdx, idx, arraySize, concreteVarIndex;
  array<Integer> varIndices;
  list<String> tmpVarIndexListNew = {};
  list<DAE.Subscript> arraySubscripts;
  list<Integer> arrayDimensions, arrayDimensionsReverse = {};
  Boolean toColumnMajor;
  Boolean isContiguous;
algorithm
  arraySubscripts := ComponentReference.crefLastSubs(varName);
  varName := ComponentReferenceBasics.crefStripLastSubs(varName);//removeSubscripts(varName);
  if(BaseHashTable.hasKey(varName, iVarToArrayIndexMapping)) then
    (arrayDimensions,varIndices) := BaseHashTable.get(varName, iVarToArrayIndexMapping); //varIndices are rowMajorOrder!
    isContiguous := arrayLength(varIndices) == 1;
    if isContiguous then
      arraySize := List.fold(arrayDimensions, intMul, 1);
    else
      arraySize := arrayLength(varIndices);
    end if;
    concreteVarIndex := SimCodeUtilShared.getScalarElementIndex(arraySubscripts, arrayDimensions);
    toColumnMajor := iColumnMajor and listLength(arrayDimensions) > 1;
    if toColumnMajor then
      concreteVarIndex := convertIndexToColumnMajor(concreteVarIndex, arrayDimensions);
      arrayDimensionsReverse := listReverse(arrayDimensions);
    end if;
    //print("SimCodeUtil.getVarIndexInfosByMapping: Found variable index for '" + ComponentReferenceBasics.printComponentRefStr(iVarName) + "'. The value is " + intString(concreteVarIndex) + "\n");
    for arrayIdx in 0:(arraySize-1) loop
      idx := arraySize-arrayIdx;
      if toColumnMajor then
        // convert to row major so that column major access will give this idx
        idx := convertIndexToColumnMajor(idx, arrayDimensionsReverse);
      end if;
      if isContiguous then
        idx := arrayGet(varIndices, 1) + idx - 1;
      else
        idx := arrayGet(varIndices, idx);
      end if;
      if(intLt(idx, 0)) then
        tmpVarIndexListNew := intString((intMul(idx, -1) - 1))::tmpVarIndexListNew;
        //print("SimCodeUtil.tmpVarIndexListNew: Warning, negativ aliases (" + ComponentReferenceBasics.printComponentRefStr(iVarName) + ") are not supported at the moment!\n");
      else
        if(intEq(idx, 0)) then
          tmpVarIndexListNew := iIndexForUndefinedReferences::tmpVarIndexListNew;
        else
          tmpVarIndexListNew := intString(idx - 1)::tmpVarIndexListNew;
        end if;
      end if;
    end for;
    if isVarIndexListConsecutive(iVarToArrayIndexMapping,iVarName) and toColumnMajor then
      //if the array is not completely stuffed (e.g. some array variables have been derived and became dummy-derivatives), the array will not be initialized as a consecutive array, therefore we cannot take the colMajor-indexes
      // otherwise convert to column major for consecutive array
      concreteVarIndex := convertIndexToColumnMajor(concreteVarIndex, arrayDimensions);
    end if;
    oConcreteVarIndex := listGet(tmpVarIndexListNew, concreteVarIndex);
  end if;
  if(listEmpty(tmpVarIndexListNew)) then
    Error.addMessage(Error.INTERNAL_ERROR, {"GetVarIndexListByMapping: No Element for " + ComponentReferenceBasics.printComponentRefStr(varName) + " found!"});
    tmpVarIndexListNew := {iIndexForUndefinedReferences};
    oConcreteVarIndex := iIndexForUndefinedReferences;
  end if;
  //print("SimCodeUtil.getVarIndexInfosByMapping: Variable " + ComponentReferenceBasics.printComponentRefStr(iVarName) + " has variable indices {" + stringDelimitList(tmpVarIndexListNew, ",") + "} and concrete index " + oConcreteVarIndex + "\n");
  oVarIndexList := tmpVarIndexListNew;
end getVarIndexInfosByMapping;

public function convertIndexToColumnMajor
 "Converts row-major unrolled idx to column-major, author: rfranke"
  input Integer idx; // one based, row-major ordered
  input list<Integer> arrayDimensions;
  output Integer idxOut; // one based, column-major ordered
protected
  Integer idx0, ndim, length, idxi, fac;
algorithm
  ndim := listLength(arrayDimensions);
  length := List.fold(arrayDimensions, intMul, 1);
  idx0 := idx - 1; // zero based
  idxOut := 1; // one based
  fac := 1;
  for dimi in arrayDimensions loop
    length := intDiv(length, dimi);
    idxi := intDiv(idx0, length);
    idx0 := idx0 - idxi*length;
    idxOut := idxOut + idxi*fac;
    fac := fac * dimi;
  end for;
end convertIndexToColumnMajor;

public function isVarIndexListConsecutive "author: marcusw
  Check if all variable indices of the given variables, stored in the hash table, are consecutive."
  input HashTableCrIListArray.HashTable iVarToArrayIndexMapping;
  input DAE.ComponentRef iVarName;
  output Boolean oIsConsecutive;
protected
  DAE.ComponentRef varName = iVarName;
  Integer arrayIdx, idx, arraySize;
  Integer currentIndex = -1;
  array<Integer> varIndices;
  Boolean consecutive = true;
algorithm
  varName := ComponentReferenceBasics.crefStripLastSubs(varName);//removeSubscripts(varName);
  if(BaseHashTable.hasKey(varName, iVarToArrayIndexMapping)) then
    (_,varIndices) := BaseHashTable.get(varName, iVarToArrayIndexMapping);
    arraySize := arrayLength(varIndices);
    for arrayIdx in 0:(arraySize-1) loop
      idx := arrayGet(varIndices, arraySize-arrayIdx);
      if(intLt(idx, 0)) then
        if(intEq(currentIndex, -1)) then
          currentIndex := intMul(idx, -1) - 1;
        else
          consecutive := boolAnd(consecutive, intEq(currentIndex, intMul(idx, -1)));
          currentIndex := intMul(idx, -1) - 1;
        end if;
        //print("SimCodeUtil.isVarIndexListConsecutive: Warning, negativ aliases (" + ComponentReferenceBasics.printComponentRefStr(iVarName) + ") are not supported at the moment!\n");
      else
        if(intEq(idx, 0)) then
          currentIndex := -2;
          consecutive := false;
        else
          if(intEq(currentIndex, -1)) then
            currentIndex := idx - 1;
          else
            //print("SimCodeUtil.isVarIndexListConsecutive: Checking if " + intString(currentIndex) + " is consecutive with " + intString(idx) + "\n");
            consecutive := boolAnd(consecutive, intEq(currentIndex, idx));
            //print("SimCodeUtil.isVarIndexListConsecutive: " + boolString(consecutive) + "\n");
            currentIndex := idx - 1;
          end if;
        end if;
      end if;
    end for;
  end if;
  oIsConsecutive := consecutive;
end isVarIndexListConsecutive;

public function getEnumerationTypes
  input SimCodeVar.SimVars inVars;
  output list<SimCodeVar.SimVar> outVars;
algorithm
  outVars := match inVars
    case SimCodeVar.SIMVARS()
      algorithm
        outVars := getEnumerationTypesHelper(inVars.stateVars, {});
        outVars := getEnumerationTypesHelper(inVars.derivativeVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.algVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.discreteAlgVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.intAlgVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.boolAlgVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.inputVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.outputVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.aliasVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.intAliasVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.boolAliasVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.paramVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.intParamVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.boolParamVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.stringAlgVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.stringParamVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.stringAliasVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.extObjVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.constVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.intConstVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.boolConstVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.stringConstVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.sensitivityVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.jacobianVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.seedVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.realOptimizeConstraintsVars, outVars);
        outVars := getEnumerationTypesHelper(inVars.realOptimizeFinalConstraintsVars, outVars);
      then
        listReverse(outVars); // TODO: Is the order actually important?

    else {};
  end match;
end getEnumerationTypes;

protected function getEnumerationTypesHelper
  input list<SimCodeVar.SimVar> inVars;
  input list<SimCodeVar.SimVar> inAccumVars;
  output list<SimCodeVar.SimVar> outVars = inAccumVars;
protected
  SimCodeVar.SimVar v;
algorithm
  for var in inVars loop
    () := match var
      case SimCodeVar.SIMVAR()
        algorithm
          // Add the variable to the list if it's an enumeration variable which
          // doesn't already exist in the list. An array variable stands for its
          // element type.
          if Types.isEnumeration(var.type_) and not
             List.exist1(outVars, enumerationTypeExists, var.type_) then
            v := var;
            v.type_ := Types.arrayElementType(var.type_);
            outVars := v :: outVars;
          end if;
        then
          ();

      else ();
    end match;
  end for;
end getEnumerationTypesHelper;

protected function enumerationTypeExists
  input SimCodeVar.SimVar var;
  input DAE.Type inType;
  output Boolean b;
algorithm
  b := match (var, Types.arrayElementType(inType))
    local
      DAE.Type ty, ety;

    case (SimCodeVar.SIMVAR(type_ = ty as DAE.T_ENUMERATION()), ety as DAE.T_ENUMERATION())
      then AbsynUtil.pathEqual(ty.path, ety.path);
    else false;
  end match;
end enumerationTypeExists;

public function getSimEqSysForIndex
  input Integer idx;
  input list<SimCode.SimEqSystem> allSimEqs;
  output SimCode.SimEqSystem outSimEq;
algorithm
  try
    outSimEq := List.getMemberOnTrue(idx,allSimEqs,indexIsEqual);
  else
    print("getSimEqSysForIndex failed!\n");
    fail();
  end try;
end getSimEqSysForIndex;

public function indexIsEqual
  input Integer idx;
  input SimCode.SimEqSystem ses;
  output Boolean b;
protected
  Integer idx2;
algorithm
  idx2 := simEqSystemIndex(ses);
  b := intEq(idx,idx2);
end indexIsEqual;

public function getSimEqSystemCrefsLHS "gets the crefs of the vars that are assigned (the lhs) for a simEqSystem
author:Waurich TUD 2014-05"
  input SimCode.SimEqSystem simEqSys;
  output list<DAE.ComponentRef> crefsOut;
algorithm
  crefsOut := match simEqSys
    local
      DAE.Exp lhs;
      DAE.ComponentRef cref;
      list<DAE.ComponentRef> crefs, crefs2;
      list<SimCodeVar.SimVar> simVars;
      list<SimCode.SimEqSystem> residual;
    case SimCode.SES_RESIDUAL()
      algorithm
        print("implement SES_RESIDUAL in SimCodeUtil.getSimEqSystemCrefsLHS!\n");
      then {};
    case SimCode.SES_SIMPLE_ASSIGN(cref=cref)
      then {cref};
    case SimCode.SES_SIMPLE_ASSIGN_CONSTRAINTS(cref=cref)
      then {cref};
    case SimCode.SES_ARRAY_CALL_ASSIGN(lhs=lhs)
      then {Expression.expCref(lhs)};
    case SimCode.SES_IFEQUATION()
      algorithm
        print("implement SES_IFEQUATION in SimCodeUtil.getSimEqSystemCrefsLHS!\n");
      then {};
    case SimCode.SES_ALGORITHM() algorithm
      print("implement SES_ALGORITHM in SimCodeUtil.getSimEqSystemCrefsLHS!\n");
    then {};
    case SimCode.SES_INVERSE_ALGORITHM() algorithm
      print("implement SES_INVERSE_ALGORITHM in SimCodeUtil.getSimEqSystemCrefsLHS!\n");
    then {};
    case SimCode.SES_LINEAR(SimCode.LINEARSYSTEM(vars=simVars,residual=residual))
      algorithm
        crefs2 := list(v.name for v in simVars);
      then listAppend(crefs2,crefs2);
    case SimCode.SES_NONLINEAR(SimCode.NONLINEARSYSTEM(crefs=crefs))
      then crefs;
    case SimCode.SES_MIXED(discVars=simVars)
      then list(v.name for v in simVars);
    case SimCode.SES_WHEN(whenStmtLst={BackendDAE.ASSIGN(left=lhs)})
      algorithm
        crefs := Expression.getAllCrefs(lhs);
      then crefs;
  end match;
end getSimEqSystemCrefsLHS;

public function getMaxSimEqSystemIndex"gets the maximal index of all simEqSystems in the SimCode.
author:Waurich TUD 2014-06"
  input SimCode.SimCode simCode;
  output Integer idxOut = 0;
protected
  list<SimCode.SimEqSystem> allEquations,jacobianEquations,equationsForZeroCrossings,algorithmAndEquationAsserts,removedEquations,parameterEquations,maxValueEquations,minValueEquations,nominalValueEquations,startValueEquations,initialEquations;
  list<list<SimCode.SimEqSystem>> odeEquations, algebraicEquations;
algorithm
  SimCode.SIMCODE(allEquations = allEquations, odeEquations=odeEquations, algebraicEquations=algebraicEquations, initialEquations=initialEquations,
                  startValueEquations=startValueEquations, nominalValueEquations=nominalValueEquations, minValueEquations=minValueEquations, maxValueEquations=maxValueEquations,
                    parameterEquations=parameterEquations, removedEquations=removedEquations, algorithmAndEquationAsserts=algorithmAndEquationAsserts,
                   equationsForZeroCrossings=equationsForZeroCrossings, jacobianEquations=jacobianEquations) := simCode;
  for eq in jacobianEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in equationsForZeroCrossings loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in algorithmAndEquationAsserts loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in removedEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in parameterEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in maxValueEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in minValueEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in nominalValueEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in nominalValueEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in startValueEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in initialEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in allEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in jacobianEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in jacobianEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
  for eq in jacobianEquations loop idxOut := intMax(idxOut, simEqSystemIndex(eq)); end for;
end getMaxSimEqSystemIndex;

public function getNumScalars
  "Get number of elements when rolling out all arrays of a variable list.
   author: rfranke"
  input list<SimCodeVar.SimVar> vars;
  output Integer numScalars;
algorithm
  numScalars := List.applyAndFold(vars, intAdd, SimCodeUtilShared.getNumElems, 0);
end getNumScalars;

public function numericInputVars
  "The inputs that simulationInfo->inputVars holds: all but the String inputs."
  input list<SimCodeVar.SimVar> inputVars;
  output list<SimCodeVar.SimVar> vars = list(v for v guard not Types.isString(Types.arrayElementType(v.type_)) in inputVars);
end numericInputVars;

public function numScalarElems
  "Total number of scalar elements over a list of SimVars (rolling out arrays).
   Equals listLength for scalarized variables. Public wrapper around getNumScalars
   used by the FMU export to compute per-scalar NUMBER_OF_* sizes for
   non-scalarized arrays."
  input list<SimCodeVar.SimVar> vars;
  output Integer n;
algorithm
  n := getNumScalars(vars);
end numScalarElems;

public function jacobianIndexExp
  "The position of a variable of a Jacobian in its seed, tmp or result array:
   its index, unless a variable before it in the same array has a size that is
   only known at runtime (resizable arrays). Then it is the sum of the sizes of
   these variables, an expression of the structural parameters."
  input SimCodeVar.SimVar var;
  input HashTableCrefSimVar.HashTable ht;
  output DAE.Exp exp = DAE.ICONST(var.index);
algorithm
  // only non-scalarized arrays can have a size that is known at runtime
  if var.index <= 0 or Flags.getConfigBool(Flags.SIM_CODE_SCALARIZE) then
    return;
  end if;
  for kindOffsets in jacobianOffsets(ht) loop
    if valueEq(Util.tuple21(kindOffsets), var.varKind) then
      exp := UnorderedMap.getOrDefault(var.index, Util.tuple22(kindOffsets), exp);
      return;
    end if;
  end for;
end jacobianIndexExp;

public function scalarSparsityRow
  "The rows and columns of a sparsity row that consists of scalars at constant
   positions only (no iterators, no subscripts), so the templates can write the
   pattern as tables instead of one statement per entry. Dependencies without a
   seed variable or with a negative index are left out, as in the general code.
   NONE() for any other row."
  input SimCode.SparsityRow row;
  input HashTableCrefSimVar.HashTable ht;
  output Option<tuple<list<Integer>, list<Integer>>> result = NONE();
protected
  list<Integer> rows = {}, cols = {};
  SimCodeVar.SimVar var;
  DAE.ComponentRef cref;
  Option<Integer> pos;
algorithm
  if not listEmpty(row.equation_iterators) then
    return;
  end if;
  for sc in row.solved_crefs loop
    if not listEmpty(ComponentReferenceBasics.crefSubs(sc)) or not BaseHashTable.hasKey(sc, ht) then
      return;
    end if;
    var := BaseHashTable.get(sc, ht);
    pos := constantJacobianIndex(var, ht);
    if isNone(pos) or isJacobianTmpVar(var) then
      return;
    end if;
    rows := Util.getOption(pos) :: rows;
  end for;
  for dep in row.dependencies loop
    (cref, _, _) := dep;
    if not listEmpty(ComponentReferenceBasics.crefSubs(cref)) then
      return;
    end if;
    if BaseHashTable.hasKey(cref, ht) then
      var := BaseHashTable.get(cref, ht);
      if var.index >= 0 then
        pos := constantJacobianIndex(var, ht);
        if isNone(pos) or isJacobianTmpVar(var) then
          return;
        end if;
        cols := Util.getOption(pos) :: cols;
      end if;
    end if;
  end for;
  result := SOME((listReverse(rows), listReverse(cols)));
end scalarSparsityRow;

protected function constantJacobianIndex
  input SimCodeVar.SimVar var;
  input HashTableCrefSimVar.HashTable ht;
  output Option<Integer> index;
algorithm
  index := match jacobianIndexExp(var, ht)
    local
      Integer i;
    case DAE.ICONST(integer = i) then SOME(i);
    else NONE();
  end match;
end constantJacobianIndex;

protected function jacobianOffsets
  "The positions of all variables of a Jacobian per kind, cached for the last
   few hash tables since the templates ask for every variable reference. Cache
   entries are complete when published, so parallel template threads at most
   compute one twice."
  input HashTableCrefSimVar.HashTable ht;
  output list<tuple<BackendDAE.VarKind, UnorderedMap<Integer, DAE.Exp>>> offsets;
protected
  list<tuple<HashTableCrefSimVar.HashTable, list<tuple<BackendDAE.VarKind, UnorderedMap<Integer, DAE.Exp>>>>> cache;
algorithm
  cache := getGlobalRoot(Global.jacobianOffsets);
  for entry in cache loop
    if referenceEq(Util.tuple21(entry), ht) then
      offsets := Util.tuple22(entry);
      return;
    end if;
  end for;
  offsets := computeJacobianOffsets(ht);
  cache := (ht, offsets) :: cache;
  if listLength(cache) > 8 then
    cache := List.firstN(cache, 8);
  end if;
  setGlobalRoot(Global.jacobianOffsets, cache);
end jacobianOffsets;

protected function computeJacobianOffsets
  "Per kind, the position of each variable index that differs from the index:
   the sum of the sizes of the variables before it, if one of them is symbolic."
  input HashTableCrefSimVar.HashTable ht;
  output list<tuple<BackendDAE.VarKind, UnorderedMap<Integer, DAE.Exp>>> offsets = {};
protected
  list<SimCodeVar.SimVar> vars, kindVars;
  list<BackendDAE.VarKind> kinds = {};
  UnorderedSet<Integer> seen;
  UnorderedMap<Integer, DAE.Exp> map;
  Integer offset;
  list<tuple<DAE.Exp, Integer>> terms;
  Boolean symbolic;
algorithm
  vars := BaseHashTable.hashTableValueList(ht);
  if not List.any(vars, hasRuntimeSize) then
    return;
  end if;
  for v in vars loop
    if not listMember(v.varKind, kinds) then
      kinds := v.varKind :: kinds;
    end if;
  end for;
  for kind in kinds loop
    seen := UnorderedSet.new(Util.id, intEq);
    kindVars := {};
    for v in vars loop
      if v.index >= 0 and valueEq(v.varKind, kind) and not UnorderedSet.contains(v.index, seen) then
        UnorderedSet.add(v.index, seen);
        kindVars := v :: kindVars;
      end if;
    end for;
    map := UnorderedMap.new<DAE.Exp>(Util.id, intEq);
    offset := 0;
    terms := {};
    symbolic := false;
    for v in List.sort(kindVars, simVarIndexGt) loop
      if symbolic then
        UnorderedMap.add(v.index, linearSumExp(offset, terms), map);
      end if;
      (offset, terms) := addSizeTerm(v, offset, terms);
      symbolic := symbolic or hasRuntimeSize(v);
    end for;
    offsets := (kind, map) :: offsets;
  end for;
end computeJacobianOffsets;

protected function addSizeTerm
  "Adds the size of a SimVar to offset + sum(coefficient * product), merging
   equal products of symbolic dimensions."
  input SimCodeVar.SimVar var;
  input output Integer offset;
  input output list<tuple<DAE.Exp, Integer>> terms;
protected
  Integer coeff = 1;
  Option<DAE.Exp> product = NONE();
  DAE.Exp e;
algorithm
  for d in Expression.arrayDimension(var.type_) loop
    () := match d
      local
        Integer i;
      case DAE.DIM_EXP(exp = DAE.ICONST(i)) algorithm
        coeff := coeff * i;
      then ();
      case DAE.DIM_EXP() algorithm
        product := SOME(match product
          case SOME(e) then DAE.BINARY(e, DAE.MUL(DAE.T_INTEGER_DEFAULT), d.exp);
          else d.exp;
        end match);
      then ();
      else algorithm
        coeff := coeff * Expression.dimensionSize(d);
      then ();
    end match;
  end for;
  if isNone(product) then
    offset := offset + coeff;
    return;
  end if;
  e := Util.getOption(product);
  if List.any(terms, function isTermOf(e = e)) then
    terms := list(if isTermOf(t, e) then (Util.tuple21(t), Util.tuple22(t) + coeff) else t for t in terms);
  else
    terms := (e, coeff) :: terms;
  end if;
end addSizeTerm;

protected function isTermOf
  input tuple<DAE.Exp, Integer> term;
  input DAE.Exp e;
  output Boolean b = ExpressionBasics.expEqual(Util.tuple21(term), e);
end isTermOf;

protected function linearSumExp
  input Integer offset;
  input list<tuple<DAE.Exp, Integer>> terms;
  output DAE.Exp exp = DAE.ICONST(offset);
protected
  DAE.Exp term;
algorithm
  for t in terms loop
    term := if Util.tuple22(t) == 1 then Util.tuple21(t)
      else DAE.BINARY(DAE.ICONST(Util.tuple22(t)), DAE.MUL(DAE.T_INTEGER_DEFAULT), Util.tuple21(t));
    exp := DAE.BINARY(exp, DAE.ADD(DAE.T_INTEGER_DEFAULT), term);
  end for;
end linearSumExp;

public function jacobianOffsetVars
  "The variables of one kind of a Jacobian (\"seed\", \"res\" or \"tmp\"), sorted by
   index, if one of them has a runtime size; their positions are then sums of the
   sizes of the variables before them, see jacobianIndexExp. Empty otherwise."
  input HashTableCrefSimVar.HashTable ht;
  input String kind;
  output list<SimCodeVar.SimVar> vars = {};
protected
  BackendDAE.VarKind varKind;
  UnorderedSet<Integer> seen;
algorithm
  if Flags.getConfigBool(Flags.SIM_CODE_SCALARIZE) then
    return;
  end if;
  varKind := match kind
    case "seed" then BackendDAE.SEED_VAR();
    case "res" then BackendDAE.JAC_VAR();
    case "tmp" then BackendDAE.JAC_TMP_VAR();
    else fail();
  end match;
  seen := UnorderedSet.new(Util.id, intEq);
  for v in BaseHashTable.hashTableValueList(ht) loop
    if v.index >= 0 and valueEq(v.varKind, varKind) and not UnorderedSet.contains(v.index, seen) then
      UnorderedSet.add(v.index, seen);
      vars := v :: vars;
    end if;
  end for;
  if List.any(vars, hasRuntimeSize) then
    vars := List.sort(vars, simVarIndexGt);
  else
    vars := {};
  end if;
end jacobianOffsetVars;

protected function simVarIndexGt
  input SimCodeVar.SimVar v1;
  input SimCodeVar.SimVar v2;
  output Boolean b = v1.index > v2.index;
end simVarIndexGt;

public function jacobianOffsetSize
  "The length of an offset array for the variables of jacobianOffsetVars."
  input list<SimCodeVar.SimVar> vars;
  output Integer n = 0;
algorithm
  for v in vars loop
    n := max(n, v.index + 1);
  end for;
end jacobianOffsetSize;

public function simVarSizeExp
  "The number of scalar elements of a SimVar as an expression."
  input SimCodeVar.SimVar var;
  output DAE.Exp exp = DAE.ICONST(1);
algorithm
  for d in Expression.arrayDimension(var.type_) loop
    exp := DAE.BINARY(exp, DAE.MUL(DAE.T_INTEGER_DEFAULT), match d
      case DAE.DIM_EXP() then d.exp;
      else DAE.ICONST(Expression.dimensionSize(d));
    end match);
  end for;
end simVarSizeExp;

public function simVarDimExps
  "The dimensions of a SimVar as expressions, outermost first."
  input SimCodeVar.SimVar var;
  output list<DAE.Exp> exps;
algorithm
  exps := list(match d
      case DAE.DIM_EXP() then d.exp;
      else DAE.ICONST(Expression.dimensionSize(d));
    end match for d in Expression.arrayDimension(var.type_));
end simVarDimExps;

public function isWholeResizableArray
  "true if an iteration variable of an algebraic loop is a whole array whose
   size is only known at runtime (resizable arrays): the loop has to be sized at
   runtime then."
  input DAE.ComponentRef cr;
  input SimCodeVar.SimVar var;
  output Boolean b = not ComponentReference.crefHaveSubs(cr) and isSymbolicArrayVar(var);
end isWholeResizableArray;

public function simVarNames
  input list<SimCodeVar.SimVar> vars;
  output list<DAE.ComponentRef> crefs = list(v.name for v in vars);
end simVarNames;

public function nlsStaticVariables
  "The iteration variables of a nonlinear system as the runtime finds their
   nominal, min and max: a kind, the index of the array variable and the
   position of the element in it. The kind is 0 for the defaults, 1 and 2 for
   a Real variable and parameter, 3 and 4 for an Integer variable and
   parameter. NONE() if generated code must find them: for a whole resizable
   array or an element whose position is not constant."
  input list<DAE.ComponentRef> crefs;
  input SimCode.SimCode simCode;
  output Option<list<Integer>> values;
protected
  list<Integer> out = {};
  Integer kind, index, element;
algorithm
  for cr in crefs loop
    if isWholeResizableArray(cr, cref2simvar(cr, simCode)) then
      values := NONE();
      return;
    end if;
    (kind, index, element) := iterationVariable(ComponentReference.crefRemovePrePrefix(cr), simCode);
    if kind < 0 then
      values := NONE();
      return;
    end if;
    out := element :: index :: kind :: out;
  end for;
  values := SOME(listReverse(out));
end nlsStaticVariables;

protected function iterationVariable
  "See nlsStaticVariables; the kind -1 if generated code must find it."
  input DAE.ComponentRef cr;
  input SimCode.SimCode simCode;
  output Integer kind = 0;
  output Integer index = 0;
  output Integer element = 0;
protected
  SimCodeVar.SimVar var;
algorithm
  if not simCode.scalarized and not listEmpty(ComponentReferenceBasics.crefSubs(cr)) then
    (kind, index, element) := arrayElement(cr, simCode);
    return;
  end if;
  var := cref2simvar(cr, simCode);
  (kind, index) := match var
    case SimCodeVar.SIMVAR(type_ = DAE.T_REAL())
      then if var.index < 0 then (0, 0) else (if isParamVarKind(var.varKind) then 2 else 1, var.index);
    case SimCodeVar.SIMVAR(type_ = DAE.T_INTEGER())
      then if var.index < 0 then (-1, 0) else (if isParamVarKind(var.varKind) then 4 else 3, var.index);
    else (0, 0);
  end match;
end iterationVariable;

protected function arrayElement
  "An element of an array of non-scalarized code as staticArrayElementData
   finds it: the array variable and the row-major position of the element. The
   defaults for other crefs, the kind -1 if a dimension is not constant."
  input DAE.ComponentRef cr;
  input SimCode.SimCode simCode;
  output Integer kind = 0;
  output Integer index = 0;
  output Integer element = 0;
protected
  list<DAE.Subscript> subs;
  list<DAE.Dimension> dims;
  SimCodeVar.SimVar var;
  DAE.Dimension dim;
algorithm
  subs := ComponentReferenceBasics.crefSubs(ComponentReference.crefArrayGetFirstCref(cr));
  dims := ComponentReferenceBasics.crefDims(cr);
  if listEmpty(subs) or listLength(dims) <> listLength(subs) or not ComponentReference.crefIsScalarWithAllConstSubs(cr) then
    return;
  end if;
  var := cref2simvar(ComponentReference.crefStripSubs(cr), simCode);
  if var.index < 0 or not Types.isReal(var.type_) then
    return;
  end if;
  for sub in subs loop
    dim :: dims := dims;
    if element > 0 and not Expression.dimensionKnown(dim) then
      kind := -1;
      return;
    end if;
    element := (if element > 0 then element * Expression.dimensionSize(dim) else 0) + ExpressionBasics.subscriptInt(sub) - 1;
  end for;
  kind := if isParamVarKind(var.varKind) then 2 else 1;
  index := var.index;
end arrayElement;

protected function isParamVarKind
  input BackendDAE.VarKind kind;
  output Boolean b;
algorithm
  b := match kind
    case BackendDAE.PARAM() then true;
    else false;
  end match;
end isParamVarKind;

public function nlsStaticDataInInitFile
  "Whether the runtime takes the nominal, min and max of the iteration
   variables of the nonlinear system from the init file, see
   nlsStaticVariables."
  input list<DAE.ComponentRef> crefs;
  input SimCode.SimCode simCode;
  output Boolean b = isSome(nlsStaticVariables(crefs, simCode));
end nlsStaticDataInInitFile;

public function residualOffsetExp
  "The position of the n-th residual (zero-based, counting only the residual
   equations, like the index of the residual template) of an algebraic loop in
   its residual vector: the sum of the sizes of the residuals before it, an
   expression of the size parameters for resizable arrays."
  input list<SimCode.SimEqSystem> eqs;
  input Integer n;
  output DAE.Exp exp = DAE.ICONST(0);
protected
  Integer count = 0;
  Option<DAE.Exp> osz;
  DAE.Exp sz;
algorithm
  for eq in eqs loop
    if count >= n then
      break;
    end if;
    osz := match eq
      case SimCode.SES_RESIDUAL() then SOME(typeSizeExp(Expression.typeof(eq.exp)));
      case SimCode.SES_FOR_RESIDUAL() algorithm
        sz := typeSizeExp(Expression.typeof(eq.exp));
        for it in eq.iterators loop
          sz := DAE.BINARY(sz, DAE.MUL(DAE.T_INTEGER_DEFAULT), simIteratorSizeExp(it));
        end for;
      then SOME(sz);
      case SimCode.SES_GENERIC_RESIDUAL() then SOME(DAE.ICONST(listLength(eq.scal_indices)));
      else NONE();
    end match;
    if isSome(osz) then
      SOME(sz) := osz;
      exp := DAE.BINARY(exp, DAE.ADD(DAE.T_INTEGER_DEFAULT), sz);
      count := count + 1;
    end if;
  end for;
end residualOffsetExp;

protected function simIteratorSizeExp
  input BackendDAE.SimIterator it;
  output DAE.Exp exp;
algorithm
  exp := match it
    case BackendDAE.SIM_ITERATOR_RANGE() then it.size;
    case BackendDAE.SIM_ITERATOR_LIST() then DAE.ICONST(it.size);
  end match;
end simIteratorSizeExp;

public function typeSizeExp
  "the number of scalar elements of a type as an expression"
  input DAE.Type ty;
  output DAE.Exp exp = DAE.ICONST(1);
algorithm
  for d in Expression.arrayDimension(ty) loop
    exp := DAE.BINARY(exp, DAE.MUL(DAE.T_INTEGER_DEFAULT), match d
      case DAE.DIM_EXP() then d.exp;
      else DAE.ICONST(Expression.dimensionSize(d));
    end match);
  end for;
end typeSizeExp;

public function numScalarElemsBeforeExp
  "Like numScalarElemsBefore as an expression: the scalar offset of the n-th
   variable (zero-based), with the sizes of resizable arrays as expressions of
   their size parameters."
  input list<SimCodeVar.SimVar> vars;
  input Integer n;
  output DAE.Exp exp = DAE.ICONST(0);
algorithm
  for v in List.firstN(vars, n) loop
    exp := DAE.BINARY(exp, DAE.ADD(DAE.T_INTEGER_DEFAULT), simVarSizeExp(v));
  end for;
end numScalarElemsBeforeExp;

public function isResizableSimVar
  "true for an array variable with a size that depends on parameters (--resizableArrays)."
  input SimCodeVar.SimVar var;
  output Boolean b = SimCodeUtilShared.isResizableSimVar(var);
end isResizableSimVar;

public function hasResizableVars
  input SimCode.ModelInfo modelInfo;
  output Boolean b = modelInfo.resizable;
end hasResizableVars;

public function resizableFixedSize
  input SimCode.ModelInfo modelInfo;
  input Integer varType "1 = real, 2 = int, 3 = bool, 4 = string";
  output Integer n = SimCodeUtilShared.resizableFixedSize(modelInfo, varType);
end resizableFixedSize;

public function resizableFixedStates
  input SimCode.ModelInfo modelInfo;
  output Integer n = SimCodeUtilShared.resizableFixedStates(modelInfo);
end resizableFixedStates;

public function simVarDims
  "The dimensions of the type of a variable, symbolic ones of resizable arrays included."
  input SimCodeVar.SimVar var;
  output list<DAE.Dimension> dims = Expression.arrayDimension(var.type_);
end simVarDims;

public function isWholeArrayCref
  "true for a cref of an array variable without any subscripts, e.g. an
   iteration variable of a resizable algebraic loop of the new backend, which
   is solved for as a whole."
  input DAE.ComponentRef cref;
  output Boolean b;
algorithm
  b := not ComponentReference.crefHaveSubs(cref) and Types.isArray(ComponentReference.crefTypeFull(cref));
end isWholeArrayCref;

public function isDimensionParameter
  "true for a size parameter $DIM_k of a derived dimension of a resizable array,
   see NBResizable.addDimensionParameters. Its start value is the expression of
   the dimension."
  input SimCodeVar.SimVar var;
  output Boolean b;
algorithm
  b := match var
    case SimCodeVar.SIMVAR(varKind = BackendDAE.PARAM(), initialValue = SOME(_))
      then StringUtil.startsWith(ComponentReferenceBasics.printComponentRefStr(var.name), "$DIM_");
    else false;
  end match;
end isDimensionParameter;

public function isStructuralParameter
  "true for a $DIM_k and for a calculated Integer size parameter (s.n = N)
   whose start value is its resolved binding, see NBResizable.resolveSizeParameter.
   updateStructuralParameters computes both from the start values."
  input SimCodeVar.SimVar var;
  output Boolean b;
algorithm
  b := match var
    local
      DAE.Exp e;
    case SimCodeVar.SIMVAR(varKind = BackendDAE.PARAM(), type_ = DAE.T_INTEGER(),
        causality = SOME(SimCodeVar.CALCULATED_PARAMETER()), initialValue = SOME(e))
      then isDimensionParameter(var) or (Flags.getConfigBool(Flags.RESIZABLE_ARRAYS)
        and not Expression.isConst(e) and isStructuralExp(e));
    else isDimensionParameter(var);
  end match;
end isStructuralParameter;

protected function isStructuralExp
  "true for the expressions the C code of a structural parameter supports"
  input DAE.Exp exp;
  output Boolean b;
algorithm
  b := match exp
    case DAE.ICONST() then true;
    case DAE.CREF(ty = DAE.T_INTEGER()) then true;
    case DAE.BINARY(operator = DAE.ADD()) then isStructuralExp(exp.exp1) and isStructuralExp(exp.exp2);
    case DAE.BINARY(operator = DAE.SUB()) then isStructuralExp(exp.exp1) and isStructuralExp(exp.exp2);
    case DAE.BINARY(operator = DAE.MUL()) then isStructuralExp(exp.exp1) and isStructuralExp(exp.exp2);
    case DAE.UNARY(operator = DAE.UMINUS()) then isStructuralExp(exp.exp);
    case DAE.CALL(path = Absyn.IDENT(name = "max"), expLst = {_, _}) then List.all(exp.expLst, isStructuralExp);
    case DAE.CALL(path = Absyn.IDENT(name = "min"), expLst = {_, _}) then List.all(exp.expLst, isStructuralExp);
    case DAE.CALL(path = Absyn.IDENT(name = "div"), expLst = {_, _}) then List.all(exp.expLst, isStructuralExp);
    else false;
  end match;
end isStructuralExp;

public function jacobianResultVars
  "The result variables of a Jacobian with the resizable sparsity pattern of the
   new backend: the variables its rows are solved for, each once. Empty if one of
   them is not in the Jacobian's variables."
  input SimCode.Sparsity sparsity;
  input Option<HashTableCrefSimVar.HashTable> crefsHT;
  output list<SimCodeVar.SimVar> vars = {};
protected
  HashTableCrefSimVar.HashTable ht;
  list<SimCode.SparsityRow> rows;
  UnorderedSet<DAE.ComponentRef> crefs = UnorderedSet.new(ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual);
algorithm
  try
    SOME(ht) := crefsHT;
    SimCode.SPARSITY(rows = rows) := sparsity;
    for row in rows loop
      for cr in row.solved_crefs loop
        UnorderedSet.add(ComponentReference.crefStripSubs(cr), crefs);
      end for;
    end for;
    // the rows of the equations of algebraic loops are virtual, see resolveLoopPairs
    vars := list(v for v guard not isJacobianTmpVar(v) in list(BaseHashTable.get(cr, ht) for cr in UnorderedSet.toList(crefs)));
  else
    vars := {};
  end try;
end jacobianResultVars;

protected function isJacobianTmpVar
  input SimCodeVar.SimVar var;
  output Boolean b;
algorithm
  b := match var.varKind
    case BackendDAE.JAC_TMP_VAR() then true;
    else false;
  end match;
end isJacobianTmpVar;

public function hasSymbolicDims
  "true if an array SimVar has a dimension that is no integer literal, e.g. the
   parameter N of a resizable array (--resizableArrays). Its number of elements is
   only known at runtime."
  input list<SimCodeVar.SimVar> vars;
  output Boolean b = List.any(vars, isSymbolicArrayVar);
end hasSymbolicDims;

public function isSymbolicArrayVar
  "true if an array SimVar has a dimension that is no integer literal"
  input SimCodeVar.SimVar var;
  output Boolean b;
algorithm
  b := match var
    case SimCodeVar.SIMVAR(type_ = DAE.T_ARRAY()) then not List.all(var.numArrayElement, isIntegerString);
    else false;
  end match;
end isSymbolicArrayVar;

public function hasRuntimeSize
  "true if an array SimVar has a size that is only known at runtime. Unlike
   isSymbolicArrayVar this also holds for the C++ target, whose numArrayElement
   are the sizes the model is built with (see NSimVar.layoutSizeExp); the
   symbolic size stays in the type."
  input SimCodeVar.SimVar var;
  output Boolean b = isSymbolicArrayVar(var) or List.any(Expression.arrayDimension(var.type_), isRuntimeDimension);
end hasRuntimeSize;

protected function isRuntimeDimension
  input DAE.Dimension dim;
  output Boolean b;
algorithm
  b := match dim
    case DAE.DIM_EXP(exp = DAE.ICONST()) then false;
    case DAE.DIM_EXP() then true;
    else false;
  end match;
end isRuntimeDimension;

protected function isIntegerString
  input String s;
  output Boolean b;
algorithm
  try
    _ := stringInt(s);
    b := true;
  else
    b := false;
  end try;
end isIntegerString;

public function numScalarElemsBefore
  "Total number of scalar elements of the first n SimVars of a list. The
   scalar offset of the n-th variable (zero-based) when rolling out arrays."
  input list<SimCodeVar.SimVar> vars;
  input Integer n;
  output Integer numScalars = 0;
algorithm
  for v in List.firstN(vars, n) loop
    numScalars := numScalars + SimCodeUtilShared.getNumElems(v);
  end for;
end numScalarElemsBefore;

public function numScalarElemsVar
  "Number of scalar elements of a SimVar, rolling out arrays."
  input SimCodeVar.SimVar var;
  output Integer n = SimCodeUtilShared.getNumElems(var);
end numScalarElemsVar;

public function arrayElementSubscripts
  "Subscripts of all elements of an array SimVar in row-major order, e.g.
   {\"1,1\", \"1,2\", \"2,1\", \"2,2\"} for a 2x2 matrix. Empty for scalars."
  input SimCodeVar.SimVar var;
  output list<String> subscripts = {};
protected
  list<Integer> dims;
  list<list<String>> acc = {{}};
algorithm
  subscripts := match var
    case SimCodeVar.SIMVAR(type_ = DAE.T_ARRAY()) algorithm
      dims := list(stringInt(d) for d in var.numArrayElement);
      for d in listReverse(dims) loop
        acc := List.flatten(list(list(intString(i) :: rest for rest in acc) for i in 1:d));
      end for;
    then list(stringDelimitList(sub, ",") for sub in acc);
    else {};
  end match;
end arrayElementSubscripts;

public function getFMI3ArrayStart
  "Space separated list of scalar start values for an FMI 3.0 array variable
   (length = number of scalar elements). Element-wise start values (e.g.
   start = {1,2,3}) are listed per element; a single (broadcast) value, as
   produced by 'each start = ...', is repeated for every element. Returns the
   empty string when there is no start value."
  input SimCodeVar.SimVar var;
  output String out = "";
protected
  list<String> svals;
  Integer n;
algorithm
  out := match var.initialValue
    local DAE.Exp e;
    case SOME(e) algorithm
        svals := getFMIArrayStartValues(e);
        n := SimCodeUtilShared.getNumElems(var);
      then
        if listEmpty(svals) then ""
        // a single (broadcast) start value is repeated for all elements
        else if intEq(listLength(svals), 1) then stringDelimitList(List.fill(listHead(svals), n), " ")
        else stringDelimitList(svals, " ");
    else "";
  end match;
end getFMI3ArrayStart;

public function getFMIArrayStartValues
  "Flattened list of the scalar start values of a (possibly array) start
   expression, in row major order. A scalar start expression yields a single
   value (broadcast by the caller)."
  input DAE.Exp e;
  output list<String> vals;
algorithm
  vals := match e
    local DAE.Exp first; list<DAE.Exp> arr; Real r; Integer i; Boolean b; String s;
    case DAE.RCONST(r) then {realString(r)};
    case DAE.ICONST(i) then {intString(i)};
    case DAE.BCONST(b) then {if b then "true" else "false"};
    case DAE.SCONST(s) then {s};
    case DAE.ARRAY(array = arr) then List.flatten(list(getFMIArrayStartValues(el) for el in arr));
    case DAE.REDUCTION(expr = first) then getFMIArrayStartValues(first);
    else {};
  end match;
end getFMIArrayStartValues;

public function fmi3StateInitial
  "The FMI 3.0 initial attribute of a continuous-time state. Without one from
   SimCode (non-scalarized backend): calculated for a start expression, else
   exact for a fixed and approx for an unfixed start."
  input SimCodeVar.SimVar var;
  output SimCodeVar.Initial initial_;
algorithm
  initial_ := match var
    case SimCodeVar.SIMVAR(initial_ = SOME(initial_)) then initial_;
    case SimCodeVar.SIMVAR(varKind = BackendDAE.STATE())
      then if not hasFMIStartLiteral(var) then SimCodeVar.CALCULATED()
           elseif var.isFixed then SimCodeVar.EXACT()
           else SimCodeVar.APPROX();
    else SimCodeVar.NONE_INITIAL();
  end match;
end fmi3StateInitial;

protected function hasFMIStartLiteral
  "Whether the start is a literal, or missing so that the default applies."
  input SimCodeVar.SimVar var;
  output Boolean b;
algorithm
  b := match var.initialValue
    local DAE.Exp e;
    case SOME(e) then isFMIStartLiteral(e);
    else true;
  end match;
end hasFMIStartLiteral;

protected function isFMIStartLiteral
  "Whether getFMIArrayStartValues gives a value for each element of the start."
  input DAE.Exp e;
  output Boolean b;
algorithm
  b := match e
    case DAE.RCONST() then true;
    case DAE.ICONST() then true;
    case DAE.BCONST() then true;
    case DAE.SCONST() then true;
    case DAE.ARRAY() then List.all(e.array, isFMIStartLiteral);
    case DAE.REDUCTION() then isFMIStartLiteral(e.expr);
    else false;
  end match;
end isFMIStartLiteral;

public function getFMI3StateInitialStr
  "The FMI 3.0 initial attribute of a state, empty for the default calculated."
  input SimCodeVar.SimVar var;
  output String str;
algorithm
  str := match fmi3StateInitial(var)
    case SimCodeVar.EXACT() then "exact";
    case SimCodeVar.APPROX() then "approx";
    else "";
  end match;
end getFMI3StateInitialStr;

public function getFMI3StateStart
  "The FMI 3.0 start attribute of a state: the literal or the default for
   initial=exact and approx, empty for calculated."
  input SimCodeVar.SimVar var;
  output String out;
algorithm
  out := match fmi3StateInitial(var)
    case SimCodeVar.EXACT() then fmi3StartOrDefault(var);
    case SimCodeVar.APPROX() then fmi3StartOrDefault(var);
    else "";
  end match;
end getFMI3StateStart;

protected function fmi3StartOrDefault
  input SimCodeVar.SimVar var;
  output String out = getFMI3ArrayStart(var);
algorithm
  if stringEmpty(out) then
    out := stringDelimitList(List.fill("0.0", SimCodeUtilShared.getNumElems(var)), " ");
  end if;
end fmi3StartOrDefault;

public function fmuStateValueReferences
  "The scalar value references of the states, or of their derivatives, without
   the dummy state. An array variable has one per element."
  input SimCode.SimCode simCode;
  input Boolean derivatives;
  output list<Integer> vrs = {};
protected
  Integer base;
  list<SimCodeVar.SimVar> vars;
algorithm
  vars := if derivatives then simCode.modelInfo.vars.derivativeVars else simCode.modelInfo.vars.stateVars;
  for v in vars loop
    if ComponentReferenceBasics.crefLastIdent(v.name) <> "$dummy" then
      base := lookupVR(v.name, simCode);
      for i in 0:SimCodeUtilShared.getNumElems(v) - 1 loop
        vrs := base + i :: vrs;
      end for;
    end if;
  end for;
  vrs := listReverse(vrs);
end fmuStateValueReferences;

public function fmuRealVariableNumbers
  "The (value reference, position in vars) pairs of the Real variables of vars,
   sorted by value reference."
  input list<SimCodeVar.SimVar> vars;
  input SimCode.SimCode simCode;
  output list<tuple<Integer, Integer>> vrIndexes = {};
protected
  Integer index = 0;
algorithm
  for v in vars loop
    if Types.isScalarReal(v.type_) then
      vrIndexes := (lookupVR(v.name, simCode), index) :: vrIndexes;
    end if;
    index := index + 1;
  end for;
  vrIndexes := List.sort(vrIndexes, valueReferenceGreater);
end fmuRealVariableNumbers;

public function fmuOutputDerivatives
  "The (value reference, value reference of the derivative) pairs of the Real
   outputs that have a derivative, sorted by value reference."
  input SimCode.SimCode simCode;
  input String fmuType;
  output list<tuple<Integer, Integer>> vrs = {};
protected
  Integer derVr;
algorithm
  for v in simCode.modelInfo.vars.outputVars loop
    if Types.isScalarReal(v.type_) then
      derVr := lookupVRForRealOutputDerivative(v.name, simCode, fmuType);
      if derVr >= 0 then
        vrs := (lookupVR(v.name, simCode), derVr) :: vrs;
      end if;
    end if;
  end for;
  vrs := List.sort(vrs, valueReferenceGreater);
end fmuOutputDerivatives;

public function fmuInitialUnknowns
  "sortedValueReferences of the unknowns, or of the knowns, of the initial
   unknowns of the model structure."
  input SimCode.SimCode simCode;
  input Boolean knowns;
  output list<tuple<Integer, Integer>> vrIndexes;
algorithm
  vrIndexes := match simCode.modelStructure
    local SimCode.FmiInitialUnknowns iu;
    case SOME(SimCode.FMIMODELSTRUCTURE(fmiInitialUnknowns = iu as SimCode.FMIINITIALUNKNOWNS()))
      then sortedValueReferences(if knowns then iu.sortedknownCrefs else iu.sortedUnknownCrefs, simCode);
    else {};
  end match;
end fmuInitialUnknowns;

public function getScalarElements
  "Get scalar elements of an array in row major order. This is
   needed by templates for XML files that only support scalar variables.
   author: rfranke"
  input SimCodeVar.SimVar var;
  output list<SimCodeVar.SimVar> elts;
protected
  list<Integer> dims;
  SimCodeVar.SimVar elt;
  Integer index;
  Integer fmi_index, n;
algorithm
  // create list of elements
  elts := match var
  // check for exportVar = NONE() in type_ = T_ARRAY() which is filtered by default and should not be exported to modeldescription.xml in fmus
  case SimCodeVar.SIMVAR(type_=DAE.T_ARRAY(), exportVar = NONE()) then {};

  case SimCodeVar.SIMVAR(type_=DAE.T_ARRAY(), variable_index=SOME(index), fmi_index=SOME(fmi_index)) algorithm
    dims := List.map(List.lastN(var.numArrayElement, listLength(var.numArrayElement)), stringInt);
    elt := var;
    elt.type_ := Types.arrayElementType(var.type_);
    elts := fillScalarElements(elt, dims, 1, {}, {});
    elts := setVariableIndexHelper(elts, index, fmi_index);
    n := listLength(elts);
    elts := list(setElementValues(e, i, m, x, k) threaded for
      e in elts, i in elementValues(var.initialValue, n), m in elementValues(var.minValue, n),
      x in elementValues(var.maxValue, n), k in elementValues(var.nominalValue, n));
  then elts;
  else {var};
  end match;
end getScalarElements;

protected function setElementValues
  input output SimCodeVar.SimVar var;
  input Option<DAE.Exp> initialValue;
  input Option<DAE.Exp> minValue;
  input Option<DAE.Exp> maxValue;
  input Option<DAE.Exp> nominalValue;
algorithm
  var.initialValue := initialValue;
  var.minValue := minValue;
  var.maxValue := maxValue;
  var.nominalValue := nominalValue;
end setElementValues;

protected function elementValues
  "The values of the n elements of an array variable, in row-major order. A
   value that is not an array of n elements is used for all elements."
  input Option<DAE.Exp> value;
  input Integer n;
  output list<Option<DAE.Exp>> values;
algorithm
  values := match value
    local
      DAE.Exp exp;
    case SOME(exp) then list(SOME(e) for e in Expression.flattenArrayExpToList(exp));
    else {};
  end match;
  if listLength(values) <> n then
    values := List.fill(value, n);
  end if;
end elementValues;

protected function fillScalarElements
  "Helper for getScalarElements, called recursively for each dimension.
   author: rfranke"
  input SimCodeVar.SimVar eltIn;
  input list<Integer> dims;
  input Integer dimIdx;
  input list<DAE.Subscript> subsIn;
  input output list<SimCodeVar.SimVar> elts;
protected
  SimCodeVar.SimVar elt = eltIn;
  list<DAE.Subscript> subs;
algorithm
  for i in listGet(dims, dimIdx):-1:1 loop
    subs := DAE.INDEX(DAE.ICONST(i)) :: subsIn;
    if dimIdx < listLength(dims) then
      elts := fillScalarElements(eltIn, dims, dimIdx + 1, subs, elts);
    else
      // add subscripts to array element
      subs := listReverse(subs);
      elt.name := ComponentReference.crefSetLastSubs(elt.name, subs);
      // copy the array subscripts to exportVar as it is used export vars in modeldescription.xml in FMUExport
      elt.exportVar := SOME(ComponentReference.crefSetLastSubs(Util.getOption(elt.exportVar), subs));
      // add subscripts to previousName
      () := match elt
        local
          DAE.ComponentRef cref;
          Boolean fixed;
        case SimCodeVar.SIMVAR(varKind = BackendDAE.CLOCKED_STATE(previousName = cref, isStartFixed = fixed))
        algorithm
          elt.varKind := BackendDAE.CLOCKED_STATE(ComponentReference.crefSetLastSubs(cref, subs), fixed);
        then ();
        else ();
      end match;
      elt.aliasvar := match elt.aliasvar
        local
          DAE.ComponentRef cref;
        case SimCodeVar.ALIAS(varName = cref) guard listEmpty(ComponentReference.crefLastSubs(cref))
          then SimCodeVar.ALIAS(ComponentReference.crefSetLastSubs(cref, subs));
        case SimCodeVar.NEGATEDALIAS(varName = cref) guard listEmpty(ComponentReference.crefLastSubs(cref))
          then SimCodeVar.NEGATEDALIAS(ComponentReference.crefSetLastSubs(cref, subs));
        else elt.aliasvar;
      end match;
      elts := elt :: elts;
    end if;
  end for;
end fillScalarElements;

public function getVariableIndex
  input SimCodeVar.SimVar inVar;
  output Integer outVariableIndex;
algorithm
  outVariableIndex := match inVar
    local
      Integer variableIndex;
    case SimCodeVar.SIMVAR(variable_index = SOME(variableIndex))
    then variableIndex;
    else 0;
  end match;
end getVariableIndex;

public function getVariableFMIIndex
  input SimCodeVar.SimVar inVar;
  output Integer outVariableIndex;
algorithm
  outVariableIndex := match inVar
    local
      Integer variableIndex;
    case SimCodeVar.SIMVAR(fmi_index = SOME(variableIndex))
    then variableIndex;
    else 0;
  end match;
end getVariableFMIIndex;

public function getValueReference
  "returns the value reference of a variable for direct memory access
   considering aliases and array storage order
   author: rfranke and mwalther and vwaurich and sjoelund"
  input SimCodeVar.SimVar inSimVar;
  input SimCode.SimCode inSimCode;
  input Boolean inElimNegAliases "=false to keep negative alias references";
  output String outValueReference;
algorithm
  outValueReference := match (inSimVar, inElimNegAliases, Config.simCodeTarget())
    local
      SimCodeVar.SimVar simVar;
      DAE.ComponentRef cref;
      String valueReference;
    case (SimCodeVar.SIMVAR(aliasvar = SimCodeVar.NEGATEDALIAS(_)), false, _) then
      getDefaultValueReference(inSimVar, inSimCode.modelInfo.varInfo);
    case (_, _, _) guard stringEqual(Config.simCodeTarget(), "Cpp")
    algorithm
      // resolve aliases to get multi-dimensional arrays right
      // (this should possibly be done in getVarIndexByMapping?)
      simVar := match inSimVar
        local
          DAE.ComponentRef componentRef;
        case SimCodeVar.SIMVAR(aliasvar = SimCodeVar.ALIAS(varName = cref))
          then cref2simvar(cref, inSimCode);
        case SimCodeVar.SIMVAR(aliasvar = SimCodeVar.NEGATEDALIAS(varName = cref))
          then cref2simvar(cref, inSimCode);
        // resolve pre vars
        case SimCodeVar.SIMVAR(name = DAE.CREF_QUAL(ident=DAE.preNamePrefix, componentRef=componentRef))
          then cref2simvar(componentRef, inSimCode);
        else inSimVar;
      end match;

      valueReference := getVarIndexByMapping(inSimCode.varToArrayIndexMapping, simVar.name, true, "-1");
      if stringEqual(valueReference, "-1") then
        Error.addInternalError("invalid return value from getVarIndexByMapping for " + simVarString(simVar), sourceInfo());
      end if;
      then valueReference;
    case (SimCodeVar.SIMVAR(aliasvar = SimCodeVar.ALIAS(varName = cref)), _, _) then
      getDefaultValueReference(cref2simvar(cref, inSimCode), inSimCode.modelInfo.varInfo);
    else
      getDefaultValueReference(inSimVar, inSimCode.modelInfo.varInfo);
  end match;
end getValueReference;

protected function getDefaultValueReference
  "returns the value reference without consideration of aliases,
   starting from zero for each base type
   author: rfranke"
  input SimCodeVar.SimVar inSimVar;
  input SimCode.VarInfo inVarInfo;
  output String outDefaultValueReference;
protected
  Integer reference;
  Integer numReal = 2*inVarInfo.numStateVars + inVarInfo.numAlgVars + inVarInfo.numDiscreteReal + inVarInfo.numParams + inVarInfo.numAlgAliasVars;
  Integer numInteger = inVarInfo.numIntAlgVars + inVarInfo.numIntParams + inVarInfo.numIntAliasVars;
  Integer numBoolean = inVarInfo.numBoolAlgVars + inVarInfo.numBoolParams + inVarInfo.numBoolAliasVars;
algorithm
  reference := getVariableIndex(inSimVar);
  if reference > numReal + numInteger + numBoolean then
    // String variable
    reference := reference - numReal - numInteger - numBoolean;
  elseif reference > numReal + numInteger then
    // Boolean variable
    reference := reference - numReal - numInteger;
  elseif reference > numReal then
    // Integer variable
    reference := reference - numReal;
  elseif reference < 0 then
    Error.addInternalError("invalid return value from getVariableIndex", sourceInfo());
  end if;
  outDefaultValueReference := String(reference - 1);
end getDefaultValueReference;

public function getFMI3TypeOffset
  "Returns the offset that is added to the per-base-type value reference to make
   it globally unique, as required by the FMI 3.0 standard (in FMI 2.0 value
   references only need to be unique per base type). The offsets are chosen so
   that they match the per-base-type array layout used by getDefaultValueReference
   and the C runtime (fmu3_model_interface.c): reals first, then integers, then
   booleans, then strings. The very same offsets are emitted as #defines into the
   generated FMI 3.0 model code so the runtime can recover the per-type index by
   subtracting the offset.
   author: adrpo"
  input DAE.Type inType;
  input SimCode.ModelInfo inModelInfo;
  output Integer outOffset;
protected
  // Per-scalar counts from varInfo (O(1)). Re-counting the variable lists here on
  // every call is O(n) and this runs once per variable, i.e. O(n^2) overall.
  SimCode.VarInfo vi = inModelInfo.varInfo;
  Integer numReal = 2*vi.numStateVars + vi.numAlgVars + vi.numDiscreteReal + vi.numParams + vi.numAlgAliasVars;
  Integer numInteger = vi.numIntAlgVars + vi.numIntParams + vi.numIntAliasVars;
  Integer numBoolean = vi.numBoolAlgVars + vi.numBoolParams + vi.numBoolAliasVars;
  Integer numString = vi.numStringAlgVars + vi.numStringParamVars + vi.numStringAliasVars;
algorithm
  outOffset := match inType
    local DAE.Type aty;
    case DAE.T_REAL() then 0;
    // enumerations are stored in the integer arrays of the OM runtime
    case DAE.T_INTEGER() then numReal;
    case DAE.T_ENUMERATION() then numReal;
    case DAE.T_BOOL() then numReal + numInteger;
    case DAE.T_STRING() then numReal + numInteger + numBoolean;
    // external objects are exported as FMI 3.0 Binary, after the string block
    case DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ()) then numReal + numInteger + numBoolean + numString;
    // non-scalarized array variable: the offset is determined by the element type
    case DAE.T_ARRAY(ty = aty) then getFMI3TypeOffset(aty, inModelInfo);
    else 0;
  end match;
end getFMI3TypeOffset;

public function getFMI2ValueReferenceOffsets
  "The offsets that turn an FMI 2.0 value reference, which is unique only per base
   type, into the globally unique FMI 3.0 one, in the order Real, Integer, Boolean,
   String. The wasm FMU export ships them with the FMU so its loader can serve the
   FMI 2.0 API from a component that speaks FMI 3.0."
  input SimCode.ModelInfo modelInfo;
  output list<Integer> offsets;
algorithm
  offsets := {getFMI3TypeOffset(DAE.T_REAL_DEFAULT, modelInfo),
              getFMI3TypeOffset(DAE.T_INTEGER_DEFAULT, modelInfo),
              getFMI3TypeOffset(DAE.T_BOOL_DEFAULT, modelInfo),
              getFMI3TypeOffset(DAE.T_STRING_DEFAULT, modelInfo)};
end getFMI2ValueReferenceOffsets;

public function getFMI3ValueReference
  "Returns the globally unique value reference of a variable for the FMI 3.0
   export. It is the per-base-type value reference (see getValueReference) shifted
   by the per-base-type offset (see getFMI3TypeOffset).
   author: adrpo"
  input SimCodeVar.SimVar inSimVar;
  input SimCode.SimCode inSimCode;
  output String outValueReference;
protected
  Integer offset, localRef;
algorithm
  offset := getFMI3TypeOffset(inSimVar.type_, inSimCode.modelInfo);
  // Use the element-cumulative per-base-type value-reference map (same one the
  // C runtime macros use via lookupVR) so that array variables get the value
  // reference of their first scalar element and occupy a contiguous block.
  // For scalars this equals the former getValueReference result.
  localRef := lookupVR(inSimVar.name, inSimCode);
  outValueReference := String(offset + localRef);
end getFMI3ValueReference;

protected function fmi3ModelVariableLists
  "The variable lists in the order the FMI indices were handed out."
  input SimCodeVar.SimVars vars;
  output list<list<SimCodeVar.SimVar>> allLists;
algorithm
  allLists := {vars.stateVars, vars.derivativeVars, vars.algVars, vars.discreteAlgVars,
               vars.intAlgVars, vars.boolAlgVars, vars.stringAlgVars,
               vars.inputVars, vars.outputVars,
               vars.paramVars, vars.intParamVars, vars.boolParamVars, vars.stringParamVars,
               vars.aliasVars, vars.intAliasVars, vars.boolAliasVars, vars.stringAliasVars};
end fmi3ModelVariableLists;

public function cacheFMI3ValueReferences
  "Build the FMI index -> value reference table the <ModelStructure> emitter reads,
   and keep it for as long as one is being written (see clearFMI3ValueReferences).

   Without it every unknown and every one of its dependencies searches all
   seventeen variable lists for its index, which on a model with thousands of
   variables is most of what exporting an FMI 3.0 FMU costs: FullRobot spent 15 of
   its 33 export seconds in that search."
  input SimCode.SimCode simCode;
protected
  list<list<SimCodeVar.SimVar>> allLists = fmi3ModelVariableLists(simCode.modelInfo.vars);
  array<String> table;
  Integer n = 0, i;
algorithm
  for lst in allLists loop
    for v in lst loop
      n := intMax(n, getVariableFMIIndex(v));
    end for;
  end for;
  // Index 0 is no variable's, so an unmapped entry keeps its own number as the
  // uncached lookup did.
  table := arrayCreate(n, "");
  for lst in allLists loop
    for v in lst loop
      i := getVariableFMIIndex(v);
      if i > 0 and i <= n and stringEmpty(arrayGet(table, i)) then
        arrayUpdate(table, i, getFMI3ValueReference(v, simCode));
      end if;
    end for;
  end for;
  setGlobalRoot(Global.fmi3ValueReferenceCache, SOME(table));
end cacheFMI3ValueReferences;

public function clearFMI3ValueReferences
  "Drop what cacheFMI3ValueReferences built, so the next model builds its own."
algorithm
  setGlobalRoot(Global.fmi3ValueReferenceCache, NONE());
end clearFMI3ValueReferences;

public function fmi3UnknownDependencyAttributes
  "The dependencies and dependenciesKind attributes of a <ModelStructure> entry,
   the dependencies mapped from FMI indices to value references."
  input SimCode.SimCode simCode;
  input SimCode.FmiUnknown unknown;
  output String attributes = "";
protected
  Option<array<String>> cache = getGlobalRoot(Global.fmi3ValueReferenceCache);
  list<String> vrs = {};
algorithm
  if not listEmpty(unknown.dependencies) then
    for d in unknown.dependencies loop
      vrs := match cache
        local array<String> table;
        case SOME(table) guard d > 0 and d <= arrayLength(table) and not stringEmpty(arrayGet(table, d))
          then arrayGet(table, d) :: vrs;
        else getFMI3ValueReferenceFromFMIIndex(simCode, d) :: vrs;
      end match;
    end for;
    attributes := " dependencies=\"" + stringDelimitList(listReverse(vrs), " ") + "\"";
  end if;
  if not listEmpty(unknown.dependenciesKind) then
    attributes := attributes + " dependenciesKind=\"" + stringDelimitList(unknown.dependenciesKind, " ") + "\"";
  end if;
end fmi3UnknownDependencyAttributes;

public function fmiDependenciesString
  "Space separated, as the FMI 2.0 ModelStructure dependencies attribute."
  input list<Integer> dependencies;
  output String str;
algorithm
  str := stringDelimitList(list(intString(d) for d in dependencies), " ");
end fmiDependenciesString;

public function fmiDependenciesKindString
  input list<String> kinds;
  output String str;
algorithm
  str := stringDelimitList(kinds, " ");
end fmiDependenciesKindString;

public function getFMI3ValueReferenceFromFMIIndex
  "Maps an FMI variable index (the 1-based position in the ModelVariables list as
   stored in the FmiModelStructure unknowns/dependencies) to the globally unique
   FMI 3.0 value reference of the corresponding variable. Used to emit the
   ModelStructure (Output/ContinuousStateDerivative/InitialUnknown) which, unlike
   FMI 2.0, references variables by valueReference instead of by index.
   Returns the input index as a string if no matching variable is found, so the
   generated XML is still well-formed.
   author: adrpo"
  input SimCode.SimCode inSimCode;
  input Integer inFMIIndex;
  output String outValueReference;
protected
  SimCodeVar.SimVars vars = inSimCode.modelInfo.vars;
  Option<array<String>> cache;
  array<String> table;
  Option<SimCodeVar.SimVar> found = NONE();
algorithm
  cache := getGlobalRoot(Global.fmi3ValueReferenceCache);
  if isSome(cache) then
    SOME(table) := cache;
    if inFMIIndex > 0 and inFMIIndex <= arrayLength(table) and not stringEmpty(arrayGet(table, inFMIIndex)) then
      outValueReference := arrayGet(table, inFMIIndex);
      return;
    end if;
  end if;
  for lst in fmi3ModelVariableLists(vars) loop
    for v in lst loop
      if intEq(getVariableFMIIndex(v), inFMIIndex) then
        found := SOME(v);
        break;
      end if;
    end for;
    if isSome(found) then
      break;
    end if;
  end for;
  outValueReference := match found
    case SOME(_) then getFMI3ValueReference(Util.getOption(found), inSimCode);
    else String(inFMIIndex);
  end match;
end getFMI3ValueReferenceFromFMIIndex;

public function getFMI3TimeValueReference
  "Returns a value reference for the independent variable (time) that does not
   collide with any model variable. It is the first free value reference past the
   real/integer/boolean/string/binary/clock blocks. The same value is emitted as a
   #define (FMI3_TIME_VR) into the generated FMI 3.0 model code.
   author: adrpo"
  input SimCode.SimCode inSimCode;
  output String outValueReference;
algorithm
  outValueReference := String(getFMI3ClockVROffset(inSimCode.modelInfo) + listLength(inSimCode.clockedPartitions));
end getFMI3TimeValueReference;

public constant String FMI_LS_DAE_VERSION = "1.0.0-alpha.1";

public function fmiLsDaeVersion
  "The version of fmi-ls-dae the manifest declares. FMI_LS_DAE_DRAFT_DATE and
   FMI_LS_DAE_DRAFT_COMMIT name the revision of github.com/modelica/fmi-ls-dae
   the export was written against, which the export reports since the layered
   standard is still a draft."
  output String version = FMI_LS_DAE_VERSION;
end fmiLsDaeVersion;

public constant String FMI_LS_DAE_ACAUSAL_NAME = "org.openmodelica.fmi-ls-dae-acausal";
public constant String FMI_LS_DAE_ACAUSAL_VERSION = "0.1.0";

public function fmiLsDaeAcausalName
  "The name of OpenModelica's extension of fmi-ls-dae for --fmuAcausalComponent,
   which is also the directory under extra/ its manifest is written to."
  output String name = FMI_LS_DAE_ACAUSAL_NAME;
end fmiLsDaeAcausalName;

public function fmiLsDaeAcausalVersion
  output String version = FMI_LS_DAE_ACAUSAL_VERSION;
end fmiLsDaeAcausalVersion;

public function getFMI3DaeModeValueReference
  "fmi-ls-dae: the value reference of the structural parameter that switches a
   --daeMode FMU into DAE mode, the first one past the event indicators. The
   residuals follow it (fmi3DaeResiduals); the Rust runtime's fmi_vrs.rs
   assigns the same numbers."
  input SimCode.SimCode simCode;
  output String vr;
algorithm
  vr := String(stringInt(getFMI3TimeValueReference(simCode)) + simCode.modelInfo.varInfo.numZeroCrossings + 1);
end getFMI3DaeModeValueReference;

public function fmi3DaeResiduals
  "fmi-ls-dae: the residuals of a --daeMode model as (valueReference, dependency
   attributes): the value references follow the DAE-mode switch's, and the
   dependencies and dependenciesKind attributes of each <Residual> are read
   off the rows of the DAE-mode Jacobian's transposed sparsity. A state column
   stands for the state and its derivative both, since DAE-mode differentiation
   folds der(x) into x ($cj * x.Seed); the other columns are the algebraic
   variables. No attributes without a pattern, which the standard reads as a
   dependency on every known."
  input SimCode.SimCode simCode;
  output list<tuple<String, String>> residuals = {};
protected
  SimCode.DaeModeData dmd;
  Option<list<list<Integer>>> rows;
  list<list<Integer>> rest;
  list<Integer> cols;
  array<String> stateVRs, algebraicVRs;
  Integer numStates, daeModeVR;
  String vr, attributes;
  list<String> acc;
algorithm
  SOME(dmd) := simCode.daeModeData;
  daeModeVR := stringInt(getFMI3DaeModeValueReference(simCode));
  rows := match dmd.sparsityPattern
    local SimCode.JacobianMatrix jm;
    case SOME(jm) then SOME(list(Util.tuple22(e) for e in jm.sparsityT));
    else NONE();
  end match;
  numStates := numScalarElems(simCode.modelInfo.vars.stateVars);
  stateVRs := listArray(list(getFMI3ValueReference(v, simCode) for v in simCode.modelInfo.vars.stateVars));
  algebraicVRs := listArray(list(getFMI3ValueReference(v, simCode) for v in dmd.algebraicVars));
  for var in dmd.residualVars loop
    attributes := "";
    if isSome(rows) then
      SOME(rest) := rows;
      if listEmpty(rest) then
        cols := {};
      else
        cols := listHead(rest);
        rows := SOME(listRest(rest));
      end if;
      acc := {};
      for c in cols loop
        if c < numStates then
          vr := arrayGet(stateVRs, c + 1);
          acc := String(stringInt(vr) + numStates) :: vr :: acc;
        else
          acc := arrayGet(algebraicVRs, c - numStates + 1) :: acc;
        end if;
      end for;
      acc := listReverse(acc);
      attributes := " dependencies=\"" + stringDelimitList(acc, " ") + "\" dependenciesKind=\""
        + stringDelimitList(list("dependent" for s in acc), " ") + "\"";
    end if;
    residuals := (String(daeModeVR + 1 + var.index), attributes) :: residuals;
  end for;
  residuals := listReverse(residuals);
end fmi3DaeResiduals;

public function fmi3ConnectorResiduals
  "--fmuAcausalComponent: the placeholder residuals the frontend generated for the
   flow variables of the top-level connectors (OpenModelica.Internal.connectorResidual),
   as (value reference of the residual, name of the flow variable it stands for).
   The name comes from the call's last argument, which alias elimination leaves
   alone while it may rewrite the flow and potential arguments."
  input SimCode.SimCode simCode;
  output list<tuple<String, String>> residuals;
algorithm
  residuals := fmi3PlaceholderResiduals(simCode, "OpenModelica.Internal.connectorResidual");
end fmi3ConnectorResiduals;

public function fmi3StreamResiduals
  "--fmuAcausalComponent: the placeholder residuals the frontend generated for the
   stream variables of the top-level connectors (OpenModelica.Internal.inStreamResidual),
   as (value reference of the residual, name of the stream variable it stands for)."
  input SimCode.SimCode simCode;
  output list<tuple<String, String>> residuals;
algorithm
  residuals := fmi3PlaceholderResiduals(simCode, "OpenModelica.Internal.inStreamResidual");
end fmi3StreamResiduals;

protected function fmi3PlaceholderResiduals
  "The residuals of the DAE-mode system that are calls of the placeholder function
   fnName, as (value reference, the call's String argument)."
  input SimCode.SimCode simCode;
  input String fnName;
  output list<tuple<String, String>> residuals = {};
protected
  SimCode.DaeModeData dmd;
  Integer daeModeVR;
  String name;
algorithm
  if not isSome(simCode.daeModeData) then
    return;
  end if;
  SOME(dmd) := simCode.daeModeData;
  daeModeVR := stringInt(getFMI3DaeModeValueReference(simCode));
  for eq in List.flatten(dmd.daeEquations) loop
    _ := match eq
      case SimCode.SES_SIMPLE_ASSIGN()
        algorithm
          (_, (_, name)) := Expression.traverseExpTopDown(eq.exp, findPlaceholderResidualName, (fnName, ""));
          if not stringEmpty(name) then
            for var in dmd.residualVars loop
              if ComponentReferenceBasics.crefEqual(var.name, eq.cref) then
                residuals := (String(daeModeVR + 1 + var.index), name) :: residuals;
                break;
              end if;
            end for;
          end if;
        then ();
      else ();
    end match;
  end for;
  residuals := listReverse(residuals);
end fmi3PlaceholderResiduals;

public function connectorResidualTerminal
  "The terminal a placeholder residual belongs to: the name of its flow variable
   without the last component, e.g. p for p.i."
  input String flowName;
  output String terminal;
protected
  list<String> parts = Util.stringSplitAtChar(flowName, ".");
algorithm
  terminal := stringDelimitList(List.firstN(parts, listLength(parts) - 1), ".");
end connectorResidualTerminal;

protected function findPlaceholderResidualName
  input DAE.Exp inExp;
  input tuple<String, String> inNames "(placeholder function name, String argument found)";
  output DAE.Exp outExp = inExp;
  output Boolean cont;
  output tuple<String, String> names;
protected
  String fn_name, name;
algorithm
  (fn_name, name) := inNames;
  (cont, names) := match inExp
    local
      Absyn.Path path;
      String str;
    case DAE.CALL(path = path, expLst = {_, _, DAE.SCONST(str)})
      guard AbsynUtil.pathString(AbsynUtil.makeNotFullyQualified(path)) == fn_name
      then (false, (fn_name, str));
    else (stringEmpty(name), inNames);
  end match;
end findPlaceholderResidualName;

public function getInputIndex
  input SimCodeVar.SimVar var;
  output Integer inputIndex;
protected
  array<Integer> v;
algorithm
  inputIndex := match var
    case SimCodeVar.SIMVAR(inputIndex=SOME(v)) guard arrayLength(v)==1 then arrayGet(v, 1);
    case SimCodeVar.SIMVAR(inputIndex=SOME(_))
      algorithm
        Error.addInternalError("Failed to SimCodeUtil.getInputIndex of variable", sourceInfo());
      then fail();
    else -1;
  end match;
end getInputIndex;

public function resetFunctionIndex
algorithm
  setGlobalRoot(Global.codegenFunctionList, DoubleEnded.fromList({}));
end resetFunctionIndex;

public function addFunctionIndex
  input String prefix, suffix;
  output String newName;
protected
  DoubleEnded.MutableList<String> delst;
algorithm
  delst := getGlobalRoot(Global.codegenFunctionList);
  newName := prefix + String(DoubleEnded.length(delst)) + suffix;
  DoubleEnded.push_back(delst, newName);
end addFunctionIndex;

public function nVariablesReal
  input SimCode.VarInfo varInfo;
  output Integer n;
algorithm
  n := 2*varInfo.numStateVars+varInfo.numAlgVars+varInfo.numDiscreteReal+varInfo.numOptimizeConstraints+varInfo.numOptimizeFinalConstraints;
end nVariablesReal;

public function simVarIndexRuns
  "The variables as runs (position in the list, first index, length, kind, first
   variable): kind 1 for real variables with consecutive indices in realVars, else a
   run of one variable with kind 0 for variables without index, 2 for parameters and
   3 for any other."
  input list<SimCodeVar.SimVar> vars;
  output list<tuple<Integer, Integer, Integer, Integer, SimCodeVar.SimVar>> runs = {};
protected
  Integer pos = 0, start = -1, len = 0, kind, index;
  Option<SimCodeVar.SimVar> first = NONE();
algorithm
  for var in vars loop
    kind := match var.varKind
      case BackendDAE.JAC_VAR() then 0;
      case BackendDAE.JAC_TMP_VAR() then 0;
      case BackendDAE.PARAM() then 2;
      case BackendDAE.VARIABLE() then if Types.isReal(var.type_) then 1 else 3;
      case BackendDAE.STATE() then 1;
      case BackendDAE.STATE_DER() then 1;
      case BackendDAE.DUMMY_DER() then if Types.isReal(var.type_) then 1 else 3;
      case BackendDAE.DUMMY_STATE() then if Types.isReal(var.type_) then 1 else 3;
      else 3;
    end match;
    index := var.index;
    if index < 0 then
      kind := 0;
    end if;
    if kind == 1 and len > 0 and index == start + len then
      len := len + 1;
    else
      if len > 0 then
        runs := (pos - len, start, len, 1, Util.getOption(first)) :: runs;
        len := 0;
      end if;
      if kind == 1 then
        start := index;
        len := 1;
        first := SOME(var);
      else
        runs := (pos, index, 1, kind, var) :: runs;
      end if;
    end if;
    pos := pos + 1;
  end for;
  if len > 0 then
    runs := (pos - len, start, len, 1, Util.getOption(first)) :: runs;
  end if;
  runs := listReverse(runs);
end simVarIndexRuns;

public function linearSystemRuns
  "The iteration variables of a linear system as runs (position in the list,
   array index, element, length, kind), see simVarIndexRuns. In code that is
   not scalarized each variable is a run of its own, the defaults for one
   whose position is not constant. A whole resizable array has the length -1:
   all its elements at runtime."
  input list<SimCodeVar.SimVar> vars;
  input SimCode.SimCode simCode;
  output list<tuple<Integer, Integer, Integer, Integer, Integer>> runs = {};
protected
  Integer pos = 0, kind, index, element, n;
algorithm
  if simCode.scalarized then
    for run in simVarIndexRuns(vars) loop
      (pos, index, n, kind, _) := run;
      runs := (pos, index, 0, n, kind) :: runs;
    end for;
    runs := listReverse(runs);
    return;
  end if;
  for var in vars loop
    if isWholeResizableArray(var.name, var) then
      runs := (pos, var.index, 0, -1, if isParamVarKind(var.varKind) then 2 else 1) :: runs;
    else
      (kind, index, element) := iterationVariable(var.name, simCode);
      runs := (if kind == 1 or kind == 2 then (pos, index, element, 1, kind) else (pos, 0, 0, 1, 0)) :: runs;
    end if;
    pos := pos + 1;
  end for;
  runs := listReverse(runs);
end linearSystemRuns;

public function isCheckedDivisor
  "Whether the generated equations can divide by exp without a check: a Real
   division by a literal that is not zero, or by a divisor of
   SimCode.checkedDivisors."
  input DAE.Type ty "of the division";
  input DAE.Exp exp;
  output Boolean checked;
protected
  Option<SimCode.SimCode> code;
  UnorderedSet<DAE.Exp> divisors;
algorithm
  checked := match (ty, exp)
    case (DAE.T_REAL(), DAE.RCONST()) then exp.real <> 0.0;
    case (DAE.T_REAL(), DAE.ICONST()) then exp.integer <> 0;
    case (DAE.T_REAL(), _)
      algorithm
        code := getGlobalRoot(Global.optionSimCode);
      then match code
        case SOME(SimCode.SIMCODE(checkedDivisors = SOME(divisors))) then UnorderedSet.contains(exp, divisors);
        else false;
      end match;
    else false;
  end match;
end isCheckedDivisor;

public function getSimCode
  output SimCode.SimCode code;
protected
  Option<SimCode.SimCode> ocode;
algorithm
  ocode := getGlobalRoot(Global.optionSimCode);
  code := match ocode
    local SimCode.SimCode c;
    case SOME(c) then c;
    else algorithm Error.addInternalError("Tried to generate code that requires the SimCode structure, but this is not set (function context?)", sourceInfo()); then fail();
  end match;
end getSimCode;

public function timeEventTrigger
  "The time at which a relation timeEventForm recognizes switches: e for
   `time >= e` and `time < e`, the next number after e (true) for `time > e`
   and `time <= e`, which still have their old value at time = e. The runtime
   schedules the switch as a time event."
  input DAE.Exp rel;
  output Option<tuple<DAE.Exp, Boolean>> trigger;
algorithm
  trigger := match timeEventForm(rel)
    local
      DAE.Exp e;
    case SOME((DAE.GREATEREQ(), e)) then SOME((e, false));
    case SOME((DAE.LESS(), e)) then SOME((e, false));
    case SOME((DAE.GREATER(), e)) then SOME((e, true));
    case SOME((DAE.LESSEQ(), e)) then SOME((e, true));
    else NONE();
  end match;
end timeEventTrigger;

public function isInPlaceArrayOp
  "Whether exp is an element-wise operation on Real arrays that the C runtime
   can write into a given array, also into one of its operands. The element
   type is the one daeExpBinary and daeExpUnary use."
  input DAE.Exp exp;
  output Boolean b;
algorithm
  b := match exp
    case DAE.BINARY() then isInPlaceArrayOperator(exp.operator)
      and not isIntegerArrayType(Expression.typeofOp(exp.operator));
    case DAE.UNARY(operator = DAE.UMINUS_ARR(ty = DAE.T_ARRAY(ty = DAE.T_REAL()))) then true;
    else false;
  end match;
end isInPlaceArrayOp;

protected function isInPlaceArrayOperator
  input DAE.Operator op;
  output Boolean b;
algorithm
  b := match op
    case DAE.ADD_ARR() then true;
    case DAE.SUB_ARR() then true;
    case DAE.MUL_ARR() then true;
    case DAE.DIV_ARR() then true;
    case DAE.MUL_ARRAY_SCALAR() then true;
    case DAE.ADD_ARRAY_SCALAR() then true;
    case DAE.SUB_SCALAR_ARRAY() then true;
    case DAE.DIV_ARRAY_SCALAR() then true;
    case DAE.DIV_SCALAR_ARRAY() then true;
    else false;
  end match;
end isInPlaceArrayOperator;

protected function isIntegerArrayType
  input DAE.Type ty;
  output Boolean b;
algorithm
  b := match ty
    case DAE.T_ARRAY(ty = DAE.T_INTEGER()) then true;
    case DAE.T_ARRAY(ty = DAE.T_ENUMERATION()) then true;
    else false;
  end match;
end isIntegerArrayType;

public function isTimeEventRelation
  input DAE.Exp rel;
  output Boolean b = isSome(timeEventForm(rel));
end isTimeEventRelation;

public function timeEventRelation
  "A relation timeEventForm recognizes as `time op e`, the form its exact
   comparison takes so that it switches at its time event; else rel."
  input DAE.Exp rel;
  output DAE.Exp outRel;
algorithm
  outRel := match (rel, timeEventForm(rel))
    local
      DAE.Operator op;
      DAE.Exp e;
    case (DAE.RELATION(), SOME((op, e)))
      then DAE.RELATION(DAE.CREF(DAE.crefTime, DAE.T_REAL_DEFAULT), op, e, rel.index, rel.optionExpisASUB);
    else rel;
  end match;
end timeEventRelation;

protected function timeEventForm
  "An indexed relation between `time + c` and e, where c and e change only at
   events, as `time op e - c`: `time + 1800 > pre(t)` is `time > pre(t) - 1800`
   and `e < time` is `time > e`. A variable an equation `v = time + c` defines
   counts as `time + c`."
  input DAE.Exp rel;
  output Option<tuple<DAE.Operator, DAE.Exp>> form = NONE();
algorithm
  if not isSimulationCodegen() then
    return;
  end if;
  form := match rel
    case DAE.RELATION(optionExpisASUB = NONE())
      guard rel.index >= 0 and isOrderingOperator(rel.operator)
      algorithm
        form := timeSideForm(rel.operator, rel.exp1, rel.exp2);
        if isNone(form) then
          form := timeSideForm(mirrorOperator(rel.operator), rel.exp2, rel.exp1);
        end if;
      then form;
    else NONE();
  end match;
end timeEventForm;

protected function timeSideForm
  "`t op e` as `time op e - c` when t is `time + c` and e changes only at events."
  input DAE.Operator op;
  input DAE.Exp t;
  input DAE.Exp e;
  output Option<tuple<DAE.Operator, DAE.Exp>> form = NONE();
protected
  SimCode.SimCode simCode = getSimCode();
  Option<DAE.Exp> offset = timeOffset(t, simCode);
  DAE.Exp c;
algorithm
  if isSome(offset) and isEventConstantExp(e, simCode) then
    SOME(c) := offset;
    form := SOME((op, if Expression.isZero(c) then e else
      Expression.expSub(if Types.isRealOrSubTypeReal(Expression.typeof(e)) then e else DAE.CAST(DAE.T_REAL_DEFAULT, e), c)));
  end if;
end timeSideForm;

protected function timeOffset
  "SOME(c) if exp is `time + c` with c changing only at events."
  input DAE.Exp exp;
  input SimCode.SimCode simCode;
  input Integer depth = 0;
  output Option<DAE.Exp> offset;
protected
  Option<UnorderedMap<DAE.ComponentRef, DAE.Exp>> defs;
algorithm
  offset := match exp
    case DAE.CREF(componentRef = DAE.CREF_IDENT(ident = "time")) then SOME(DAE.RCONST(0.0));
    case DAE.CREF() guard depth < 10
      algorithm
        defs := getGlobalRoot(Global.timeAliasVars);
      then match defs
        local
          UnorderedMap<DAE.ComponentRef, DAE.Exp> m;
          DAE.Exp rhs;
        case SOME(m)
          then match UnorderedMap.get(exp.componentRef, m)
            case SOME(rhs) then timeOffset(rhs, simCode, depth + 1);
            else NONE();
          end match;
        else NONE();
      end match;
    case DAE.BINARY(operator = DAE.ADD())
      then if isEventConstantExp(exp.exp2, simCode) then
             addOffset(timeOffset(exp.exp1, simCode, depth), exp.exp2, false)
           elseif isEventConstantExp(exp.exp1, simCode) then
             addOffset(timeOffset(exp.exp2, simCode, depth), exp.exp1, false)
           else NONE();
    case DAE.BINARY(operator = DAE.SUB()) guard isEventConstantExp(exp.exp2, simCode)
      then addOffset(timeOffset(exp.exp1, simCode, depth), exp.exp2, true);
    else NONE();
  end match;
end timeOffset;

protected function addOffset
  input Option<DAE.Exp> offset;
  input DAE.Exp c;
  input Boolean subtract;
  output Option<DAE.Exp> outOffset;
algorithm
  outOffset := match offset
    local
      DAE.Exp o;
    case SOME(o) then SOME(if subtract then Expression.expSub(o, c) else Expression.expAdd(o, c));
    else NONE();
  end match;
end addOffset;

protected function isOrderingOperator
  input DAE.Operator op;
  output Boolean b;
algorithm
  b := match op
    case DAE.LESS() then true;
    case DAE.LESSEQ() then true;
    case DAE.GREATER() then true;
    case DAE.GREATEREQ() then true;
    else false;
  end match;
end isOrderingOperator;

protected function mirrorOperator
  "The operator of `b op' a` for `a op b`."
  input DAE.Operator op;
  output DAE.Operator outOp;
algorithm
  outOp := match op
    case DAE.LESS() then DAE.GREATER(op.ty);
    case DAE.LESSEQ() then DAE.GREATEREQ(op.ty);
    case DAE.GREATER() then DAE.LESS(op.ty);
    case DAE.GREATEREQ() then DAE.LESSEQ(op.ty);
    else op;
  end match;
end mirrorOperator;

protected function isTimeIndependentVar
  input DAE.ComponentRef cref;
  output Boolean b;
protected
  Option<UnorderedSet<DAE.ComponentRef>> vars = getGlobalRoot(Global.timeIndependentVars);
algorithm
  b := match vars
    local
      UnorderedSet<DAE.ComponentRef> s;
    case SOME(s) then UnorderedSet.contains(cref, s);
    else false;
  end match;
end isTimeIndependentVar;

protected function isEventConstantExp
  "Whether exp can only change at events."
  input DAE.Exp exp;
  input SimCode.SimCode simCode;
  output Boolean b;
protected
  SimCodeVar.SimVar v;
algorithm
  b := match exp
    case DAE.ICONST() then true;
    case DAE.RCONST() then true;
    case DAE.BCONST() then true;
    case DAE.ENUM_LITERAL() then true;
    case DAE.CREF()
      guard not ComponentReference.isTime(exp.componentRef)
      algorithm
        v := cref2simvar(exp.componentRef, simCode);
      then v.index <> -2 and (not Types.isRealOrSubTypeReal(exp.ty) or
        (match v.varKind
          case BackendDAE.DISCRETE() then true;
          case BackendDAE.PARAM() then true;
          case BackendDAE.CONST() then true;
          else isTimeIndependentVar(exp.componentRef);
        end match));
    case DAE.CALL(path = Absyn.IDENT("pre"), expLst = {DAE.CREF()}) then true;
    case DAE.BINARY() then isEventConstantExp(exp.exp1, simCode) and isEventConstantExp(exp.exp2, simCode);
    case DAE.UNARY() then isEventConstantExp(exp.exp, simCode);
    case DAE.CAST() then isEventConstantExp(exp.exp, simCode);
    else false;
  end match;
end isEventConstantExp;

public function isSimulationCodegen
  "Whether the templates are running for a simulation or an FMU rather than for
   functions on their own. Only those set the SimCode structure, and only those
   compile against the counted runtime, so it also answers which of the two
   vocabularies the generated C is written in."
  output Boolean simulation;
protected
  Option<SimCode.SimCode> ocode;
algorithm
  ocode := getGlobalRoot(Global.optionSimCode);
  simulation := match ocode case SOME(_) then true; else false; end match;
end isSimulationCodegen;

public function isContiguousArrayCref
  "Whether the scalarized elements of an array cref occupy consecutive slots of
   one variable array, so the C target may address them through the first one.
   A Jacobian's own variables only if its table has the array itself, as the
   new backend's does."
  input DAE.ComponentRef inCref;
  input SimCodeFunction.Context context;
  output Boolean outContiguous = true;
protected
  SimCode.SimCode simCode = getSimCode();
  SimCodeVar.SimVar v;
  Integer next = -1;
  Boolean param, firstParam = false, jacVar;
  list<DAE.ComponentRef> crefs;
algorithm
  if not simCode.scalarized or isJacobianArrayVar(inCref, context) then
    return;
  end if;
  crefs := ComponentReference.expandCref(inCref, true);
  (jacVar, outContiguous) := match (context, crefs)
    local
      HashTableCrefSimVar.HashTable jacHT;
      DAE.ComponentRef cr;
    case (SimCodeFunction.JACOBIAN_CONTEXT(jacHT = SOME(jacHT)), cr :: _)
      guard isJacobianColumnCref(cr) or List.any(crefs, function BaseHashTable.hasKey(hashTable = jacHT))
      then (true, BaseHashTable.hasKey(ComponentReference.crefStripSubs(inCref), jacHT));
    else (false, true);
  end match;
  if jacVar then
    return;
  end if;
  for cr in crefs loop
    v := cref2simvar(cr, simCode);
    // A constant has no storage.
    outContiguous := match v.varKind case BackendDAE.CONST() then false; else true; end match;
    if not outContiguous then
      return;
    end if;
    // A cref the SimCode does not know is a whole-array Jacobian seed,
    // addressed through the seed's own value array.
    if v.index < 0 then
      return;
    end if;
    // Parameters live in their own value array (`varArrayName`).
    param := match v.varKind case BackendDAE.PARAM() then true; else false; end match;
    if next == -1 then
      firstParam := param;
    end if;
    outContiguous := match v.aliasvar
      case SimCodeVar.NOALIAS() then param == firstParam and (next == -1 or v.index == next);
      else false;
    end match;
    if not outContiguous then
      return;
    end if;
    next := v.index + 1;
  end for;
end isContiguousArrayCref;

protected function isJacobianArrayVar
  "Whether the table of the Jacobian has the array of the cref as one variable."
  input DAE.ComponentRef inCref;
  input SimCodeFunction.Context context;
  output Boolean b;
algorithm
  b := match context
    local
      HashTableCrefSimVar.HashTable jacHT;
    case SimCodeFunction.JACOBIAN_CONTEXT(jacHT = SOME(jacHT))
      then match simVarExactFromHT(ComponentReference.crefStripSubs(inCref), jacHT)
        case SOME(SimCodeVar.SIMVAR(type_ = DAE.T_ARRAY())) then true;
        else false;
      end match;
    else false;
  end match;
end isJacobianArrayVar;

public function contiguousSliceStart
  "The subscripts of the first element of a slice that is one block of its
   variable's storage, {} for any other slice. Such a slice has scalar
   subscripts, then optionally one range with step 1, then whole dimensions.
   The range starts at a literal and ends at a literal or at an expression
   that is at most the size of its dimension."
  input list<DAE.Subscript> subs;
  input list<DAE.Dimension> dims;
  output list<DAE.Subscript> start;
algorithm
  (start, _) := contiguousSlice(subs, dims);
end contiguousSliceStart;

public function contiguousSliceDims
  "The dimensions of a slice accepted by contiguousSliceStart, an ICONST if
   the size is constant."
  input list<DAE.Subscript> subs;
  input list<DAE.Dimension> dims;
  output list<DAE.Exp> sliceDims;
algorithm
  (_, sliceDims) := contiguousSlice(subs, dims);
end contiguousSliceDims;

protected function contiguousSlice
  input list<DAE.Subscript> subs;
  input list<DAE.Dimension> dims;
  output list<DAE.Subscript> start = {};
  output list<DAE.Exp> sliceDims = {};
protected
  Integer i, j, d;
  Option<DAE.Exp> step, dim_exp;
  DAE.Exp e, stop;
  DAE.Subscript sub;
  list<DAE.Subscript> rest = subs;
  Boolean inBlock = false, sliced = false, ok;
algorithm
  for dim in dims loop
    d := match dim case DAE.DIM_INTEGER() then dim.integer; case DAE.DIM_UNKNOWN() then 0; else -1; end match;
    dim_exp := match dim case DAE.DIM_EXP() then SOME(dim.exp); else NONE(); end match;
    if listEmpty(rest) then
      sub := DAE.WHOLEDIM();
    else
      sub :: rest := rest;
    end if;
    ok := match sub
      case DAE.INDEX(exp = DAE.ICONST(integer = i)) guard not inBlock and i >= 1 and (d < 0 or i <= d)
        algorithm
          start := sub :: start;
        then true;
      case DAE.INDEX(exp = e) guard not inBlock and d <> 0 and not Expression.isConst(e) and Types.isInteger(Expression.typeof(e))
        algorithm
          start := sub :: start;
        then true;
      case DAE.SLICE(exp = DAE.RANGE(start = DAE.ICONST(integer = i), step = step, stop = DAE.ICONST(integer = j)))
        guard not inBlock and i >= 1 and j >= i and j <= d and Util.applyOptionOrDefault(step, Expression.isConstOne, true)
        algorithm
          inBlock := true;
          sliced := true;
          start := DAE.INDEX(DAE.ICONST(i)) :: start;
          sliceDims := DAE.ICONST(j - i + 1) :: sliceDims;
        then true;
      case DAE.SLICE(exp = DAE.RANGE(start = e as DAE.ICONST(integer = i), step = step, stop = stop))
        guard not inBlock and i >= 1 and not Expression.isConst(stop) and Util.applyOptionOrDefault(step, Expression.isConstOne, true)
              and atMostDimSize(stop, dim)
        algorithm
          inBlock := true;
          sliced := true;
          start := DAE.INDEX(e) :: start;
          sliceDims := Expression.makePureBuiltinCall("max", {if i == 1 then stop else Expression.expSub(stop, DAE.ICONST(i - 1)), DAE.ICONST(0)}, DAE.T_INTEGER_DEFAULT) :: sliceDims;
        then true;
      case DAE.WHOLEDIM() guard d >= 1
        algorithm
          inBlock := true;
          start := DAE.INDEX(DAE.ICONST(1)) :: start;
          sliceDims := DAE.ICONST(d) :: sliceDims;
        then true;
      case DAE.WHOLEDIM() guard isSome(dim_exp)
        algorithm
          inBlock := true;
          start := DAE.INDEX(DAE.ICONST(1)) :: start;
          sliceDims := Util.getOption(dim_exp) :: sliceDims;
        then true;
      else false;
    end match;
    if not ok then
      start := {};
      sliceDims := {};
      return;
    end if;
    sliced := sliced or not inBlock;
  end for;
  if not listEmpty(rest) or not sliced or listEmpty(sliceDims) then
    start := {};
    sliceDims := {};
  else
    start := listReverse(start);
    sliceDims := listReverse(sliceDims);
  end if;
end contiguousSlice;

protected function atMostDimSize
  "Whether the integer expression e is at most the size of dim: the terms of
   the size cancel the other terms of e and the constants left sum to at most 0."
  input DAE.Exp e;
  input DAE.Dimension dim;
  output Boolean b = false;
protected
  list<DAE.Exp> rest = Expression.terms(e), size_terms;
  Option<DAE.Exp> found;
  Integer c = 0;
  Boolean isInt;
algorithm
  size_terms := match dim
    case DAE.DIM_INTEGER() then {DAE.ICONST(dim.integer)};
    case DAE.DIM_EXP() then Expression.terms(dim.exp);
    else {};
  end match;
  if listEmpty(size_terms) then
    return;
  end if;
  for t in size_terms loop
    (rest, found) := List.deleteMemberOnTrue(t, rest, ExpressionBasics.expEqual);
    if isNone(found) then
      rest := Expression.negate(t) :: rest;
    end if;
  end for;
  for t in rest loop
    isInt := match t case DAE.ICONST() then true; else false; end match;
    if not isInt then
      return;
    end if;
    c := c + Expression.expInt(t);
  end for;
  b := c <= 0;
end atMostDimSize;

public function stackArrayLength
  "The number of elements of a function's array variable that can be stored on
   the stack: not an output, not bound from outside or to a shared literal,
   Real, Integer or Boolean elements, constant dimensions and at most 256
   elements. 0 for any other variable."
  input SimCodeFunction.Variable var;
  input SimCodeFunction.Function fn;
  output Integer n = 0;
protected
  list<SimCodeFunction.Variable> outVars = match fn case SimCodeFunction.FUNCTION() then fn.outVars; else {}; end match;
algorithm
  _ := match var
    case SimCodeFunction.VARIABLE(parallelism = DAE.NON_PARALLEL(), bind_from_outside = false)
      algorithm
        if listEmpty(var.instDims) then
          return;
        end if;
        _ := match var.value
          case SOME(DAE.SHARED_LITERAL()) algorithm return; then ();
          else ();
        end match;
        _ := match Types.arrayElementType(var.ty)
          case DAE.T_REAL() then ();
          case DAE.T_INTEGER() then ();
          case DAE.T_BOOL() then ();
          else algorithm return; then ();
        end match;
        for v in outVars loop
          _ := match v
            case SimCodeFunction.VARIABLE() guard ComponentReferenceBasics.crefEqual(v.name, var.name)
              algorithm return; then ();
            else ();
          end match;
        end for;
        n := 1;
        for d in var.instDims loop
          n := match d
            case DAE.DIM_INTEGER() guard d.integer > 0 then n * d.integer;
            else 0;
          end match;
        end for;
        if n > 256 then
          n := 0;
        end if;
      then ();
    else ();
  end match;
end stackArrayLength;

public function isJacobianColumnCref
  "Whether cr is x.$pDER<M>.dummyVar<M>, an element of a Jacobian column. The
   Jacobian only has the elements that depend on the seeds; the others are zero."
  input DAE.ComponentRef cr;
  output Boolean b;
algorithm
  b := match cr
    local
      String id, last;
    case DAE.CREF_QUAL(ident = id, componentRef = DAE.CREF_IDENT(ident = last))
      then StringUtil.startsWith(id, DAE.partialDerivativeNamePrefix) and StringUtil.startsWith(last, "dummyVar");
    case DAE.CREF_QUAL() then isJacobianColumnCref(cr.componentRef);
    else false;
  end match;
end isJacobianColumnCref;

public function cref2simvar
"Used by templates to find SIMVAR for given cref (to gain representaion index info mainly)."
  input DAE.ComponentRef inCref;
  input SimCode.SimCode simCode;
  output SimCodeVar.SimVar outSimVar;
protected
  HashTableCrefSimVar.HashTable crefToSimVarHT;
  DAE.ComponentRef cref, badcref;
algorithm
  try
    SimCode.SIMCODE(crefToSimVarHT = crefToSimVarHT) := simCode;
    cref := if simCode.scalarized then inCref else ComponentReference.crefStripSubs(inCref);
    outSimVar := simVarFromHT(cref, crefToSimVarHT);
    // print("cref2simvar found via HT for cref: " + ComponentReferenceBasics.printComponentRefStr(outSimVar.name) + "\n");
  else
    // print("cref2simvar: " + ComponentReferenceBasics.printComponentRefStr(inCref) + " not found!\n");
    badcref := ComponentReferenceBasics.makeCrefIdent("ERROR_cref2simvar_failed " + ComponentReferenceBasics.printComponentRefStr(inCref), DAE.T_REAL_DEFAULT, {});
    outSimVar := SimCodeVar.SIMVAR(badcref, BackendDAE.VARIABLE(), "", "", "", -2, NONE(), NONE(), NONE(), NONE(), false, DAE.T_REAL_DEFAULT, false, NONE(), SimCodeVar.NOALIAS(), DAE.emptyElementSource, SOME(SimCodeVar.LOCAL()), NONE(), NONE(), {}, false, true, NONE(), false, NONE(), false, NONE(), NONE(), NONE(), SOME(badcref), false, false, false);
  end try;
end cref2simvar;

public function simVarExactFromHT
"Used by templates to find the SIMVAR that is stored for exactly this cref (no array offset lookup)."
  input DAE.ComponentRef inCref;
  input HashTableCrefSimVar.HashTable crefToSimVarHT;
  output Option<SimCodeVar.SimVar> outSimVar;
algorithm
  outSimVar := if BaseHashTable.hasKey(inCref, crefToSimVarHT) then SOME(BaseHashTable.get(inCref, crefToSimVarHT)) else NONE();
end simVarExactFromHT;

public function simVarFromHT
"Used by templates to find SIMVAR for given cref (to gain representaion index info mainly)."
  input DAE.ComponentRef inCref;
  input HashTableCrefSimVar.HashTable crefToSimVarHT;
  output SimCodeVar.SimVar outSimVar;
protected
  DAE.ComponentRef cref, badcref;
  SimCodeVar.SimVar sv;
  list<DAE.Subscript> subs;
algorithm
  try
    if BaseHashTable.hasKey(inCref, crefToSimVarHT) then
      sv := BaseHashTable.get(inCref, crefToSimVarHT);
    else
      // lookup array variable and add offset for array element
      if Flags.isSet(Flags.NF_SCALARIZE) then
        sv := BaseHashTable.get(ComponentReferenceBasics.crefStripLastSubs(inCref), crefToSimVarHT);
        subs := ComponentReference.crefLastSubs(inCref);
        sv.name := ComponentReference.crefSetLastSubs(sv.name, subs);
      else
        sv := BaseHashTable.get(ComponentReference.crefStripSubs(inCref), crefToSimVarHT);
        subs := ComponentReferenceBasics.crefSubs(inCref);
        sv.name := ComponentReference.crefApplySubs(ComponentReference.crefStripSubs(sv.name), subs);
      end if;

      sv.variable_index := match sv.variable_index
        local Integer index;
        case SOME(index)
        then SOME(index + SimCodeUtilShared.getScalarElementIndex(subs, List.map(sv.numArrayElement, stringInt)) - 1);
        else sv.variable_index;
      end match;
      // fix fmi_index when using nfScalarize
      sv.fmi_index := match sv.fmi_index
        local Integer fmiIndex;
        case SOME(fmiIndex)
        then SOME(fmiIndex + SimCodeUtilShared.getScalarElementIndex(subs, List.map(sv.numArrayElement, stringInt)) - 1);
        else sv.fmi_index;
      end match;
      // the new backend keeps the arrays of these variables also in scalarized code
      if valueEq(sv.varKind, BackendDAE.JAC_TMP_VAR()) and Flags.getConfigBool(Flags.SIM_CODE_SCALARIZE)
        and listLength(subs) == listLength(sv.numArrayElement) and ComponentReference.crefIsScalarWithAllConstSubs(inCref) then
        sv.index := sv.index + SimCodeUtilShared.getScalarElementIndex(subs, List.map(sv.numArrayElement, stringInt)) - 1;
        sv.type_ := Types.arrayElementType(sv.type_);
        sv.numArrayElement := {};
      end if;
    end if;
    sv := match sv.aliasvar
      case SimCodeVar.NOALIAS() then sv;
      case SimCodeVar.ALIAS(varName=cref) then simVarFromHT(cref, crefToSimVarHT); /* Possibly not needed; can't really hurt that much though */
      case SimCodeVar.NEGATEDALIAS() then sv;
    end match;
  else
    //print("cref2simvar: " + ComponentReferenceBasics.printComponentRefStr(inCref) + " not found!\n");
    badcref := ComponentReferenceBasics.makeCrefIdent("ERROR_simVarFromHT_failed " + ComponentReferenceBasics.printComponentRefStr(inCref), DAE.T_REAL_DEFAULT, {});
    sv := SimCodeVar.SIMVAR(badcref, BackendDAE.VARIABLE(), "", "", "", -2, NONE(), NONE(), NONE(), NONE(), false, DAE.T_REAL_DEFAULT, false, NONE(), SimCodeVar.NOALIAS(), DAE.emptyElementSource, SOME(SimCodeVar.LOCAL()), NONE(), NONE(), {}, false, true, NONE(), false, NONE(), false, NONE(), NONE(), NONE(), SOME(badcref), false, false, false);
  end try;
  outSimVar := sv;
end simVarFromHT;

public function createJacContext
  input String name;
  input Option<HashTableCrefSimVar.HashTable> jacHT;
  output SimCodeFunction.Context outContext;
algorithm
  outContext := SimCodeFunction.JACOBIAN_CONTEXT(name, jacHT);
end createJacContext;

public function codegenExpSanityCheck "Handle some things that the code generators cannot handle:
* Expand simulation context arrays that contain variables stored in different locations...
* We could move collapsing arrays here since it should be safer to do so when we can lookup which index a variable corresponds to...
* Drop the boxing around calls through a function value (unboxFunctionReferenceCall).
"
  input output DAE.Exp e;
  input SimCodeFunction.Context context;
algorithm
  e := unboxFunctionReferenceCall(e);
  if SimCodeFunctionUtil.inFunctionContext(context) then
    return;
  end if;

  e := match e
    local
      list<SimCodeVar.SimVar> vars;
      SimCode.SimCode simCode;
      SimCodeVar.SimVar prev;
      list<DAE.ComponentRef> crf_lst;
    // The start attributes of a whole array are never contiguous, but
    // daeExpCrefRhsSimContext gathers them with a loop. Expanding them here
    // instead generates one term per element, which C compilers choke on for
    // large arrays and which cannot follow a resized array (issue #16373).
    case DAE.CREF(ty=DAE.T_ARRAY())
      guard ComponentReference.isStartCref(e.componentRef) and not ComponentReference.crefHaveSubs(e.componentRef)
      then e;
    case DAE.CREF(ty=DAE.T_ARRAY())
      algorithm
        simCode := getSimCode();
        // In scalarized code an element with an iterator subscript, a[i].b[1],
        // is no SimVar: expand the array even if it has one element.
        if simCode.scalarized and hasIteratorIndex(e.componentRef) then
          e := Expression.expandCrefs(e, false /*do not expand records*/);
          vars := {};
        else
          crf_lst := ComponentReference.expandCref(e.componentRef, true);
          vars := list(cref2simvar(cr, simCode) for cr in crf_lst);
        end if;
        if not listEmpty(vars) then
          prev::vars := vars;
          for v in vars loop
            // The array needs to be expanded because it's not stored in contiguous memory.
            // Without scalarization the elements of an array variable are one SimVar.
            if not (v.index == prev.index + 1 or (not simCode.scalarized and isSameArrayVar(v, prev))) then
              e := Expression.expandCrefs(e, false /*do not expand records*/);
              break;
            end if;
            prev := v;
          end for;
        end if;
      then e;
    else e;
  end match;
end codegenExpSanityCheck;

protected function hasIteratorIndex
  "Whether a cref has an index subscript that is not constant."
  input DAE.ComponentRef cref;
  output Boolean b = false;
algorithm
  for sub in ComponentReferenceBasics.crefSubs(cref) loop
    b := match sub
      case DAE.INDEX() then not Expression.isConst(sub.exp);
      else false;
    end match;
    if b then
      return;
    end if;
  end for;
end hasIteratorIndex;

protected function isSameArrayVar
  "Whether two elements of a non-scalarized array belong to the same SimVar.
   The index alone is not enough, it is only unique within a kind of variable."
  input SimCodeVar.SimVar v1;
  input SimCodeVar.SimVar v2;
  output Boolean b = v1.index == v2.index and valueEq(v1.varKind, v2.varKind)
    and ComponentReferenceBasics.crefEqualNoStringCompare(ComponentReference.crefStripSubs(v1.name), ComponentReference.crefStripSubs(v2.name));
end isSameArrayVar;

public function unboxFunctionReferenceCall
  "Drops the boxing around a call through a function value: C calls it with the
   unboxed signature of the function it refers to."
  input output DAE.Exp exp;
protected
  DAE.Exp e;
  DAE.CallAttributes attr;
algorithm
  exp := match exp
    case DAE.UNBOX(exp = e as DAE.CALL(attr = DAE.CALL_ATTR(isFunctionPointerCall = true)))
      then unboxFunctionReferenceCall(e);
    case DAE.UNBOX(exp = e as DAE.TSUB(exp = DAE.CALL(attr = DAE.CALL_ATTR(isFunctionPointerCall = true))))
      then unboxFunctionReferenceCall(e);
    case DAE.TSUB(exp = e as DAE.CALL(attr = DAE.CALL_ATTR(isFunctionPointerCall = true)))
      algorithm
        exp.exp := unboxFunctionReferenceCall(e);
        exp.ty := Types.unboxedType(exp.ty);
      then exp;
    case DAE.CALL(attr = attr as DAE.CALL_ATTR(isFunctionPointerCall = true))
      algorithm
        exp.expLst := list(unboxArgument(a) for a in exp.expLst);
        attr.ty := unboxResultType(attr.ty);
        exp.attr := attr;
      then exp;
    case DAE.LET(binding = e as DAE.CALL(attr = DAE.CALL_ATTR(ty = DAE.T_TUPLE(), isFunctionPointerCall = true)))
      algorithm
        exp.binding := unboxFunctionReferenceCall(e);
        exp.body := Expression.traverseExpBottomUp(exp.body, unboxLetOutput, exp.name);
      then exp;
    case DAE.PARTEVALFUNCTION()
      algorithm
        exp.expList := list(unboxArgument(a) for a in exp.expList);
        exp.ty := unboxFunctionReferenceType(exp.ty);
        exp.origType := unboxFunctionReferenceType(exp.origType);
      then exp;
    else exp;
  end match;
end unboxFunctionReferenceCall;

protected function unboxLetOutput
  "Drops the unboxing of an output of the call that the let binds to name."
  input output DAE.Exp exp;
  input output String name;
algorithm
  exp := match exp
    local
      DAE.Exp e;
      String ident;
    case DAE.UNBOX(exp = e as DAE.TSUB(exp = DAE.CREF(componentRef = DAE.CREF_IDENT(ident = ident))))
      guard ident == name
      algorithm
        e.ty := Types.unboxedType(e.ty);
      then e;
    else exp;
  end match;
end unboxLetOutput;

protected function unboxArgument
  "A boxed record literal is a METARECORDCALL with boxed fields."
  input output DAE.Exp exp;
protected
  DAE.Exp e;
  list<DAE.Exp> args;
algorithm
  exp := match exp
    case DAE.BOX() then unboxFunctionReferenceCall(exp.exp);
    case DAE.METARECORDCALL(index = -1)
      algorithm
        args := list(unboxArgument(a) for a in exp.args);
      then
        DAE.RECORD(exp.path, args, exp.fieldNames,
          DAE.T_COMPLEX(ClassInf.RECORD(exp.path),
            list(DAE.TYPES_VAR(n, DAE.dummyAttrVar, Expression.typeof(a), DAE.UNBOUND(), false)
              threaded for a in args, n in exp.fieldNames),
            NONE()));
    case DAE.SHARED_LITERAL(exp = e as DAE.BOX()) then unboxArgument(e);
    case DAE.SHARED_LITERAL(exp = e as DAE.METARECORDCALL(index = -1)) then unboxArgument(e);
    else unboxFunctionReferenceCall(exp);
  end match;
end unboxArgument;

protected function unboxResultType
  input output DAE.Type ty;
algorithm
  ty := match ty
    case DAE.T_TUPLE()
      algorithm
        ty.types := list(Types.unboxedType(t) for t in ty.types);
      then ty;
    else Types.unboxedType(ty);
  end match;
end unboxResultType;

protected function unboxFunctionReferenceType
  input output DAE.Type ty;
protected
  DAE.Type fty;
algorithm
  ty := match ty
    case DAE.T_FUNCTION_REFERENCE_VAR(functionType = fty as DAE.T_FUNCTION())
      algorithm
        fty.funcArg := list(unboxFuncArg(a) for a in fty.funcArg);
        fty.funcResultType := unboxResultType(fty.funcResultType);
        ty.functionType := fty;
      then ty;
    else ty;
  end match;
end unboxFunctionReferenceType;

protected function unboxFuncArg
  input output DAE.FuncArg arg;
algorithm
  arg := match arg
    case DAE.FUNCARG()
      algorithm
        arg.ty := Types.unboxedType(arg.ty);
      then arg;
  end match;
end unboxFuncArg;

public function absoluteClockIdxForBaseClock
  input Integer baseClockIdx; // one-based
  input list<SimCode.ClockedPartition> allBaseClockPartitions;
  output Integer absBaseClockIdx;
protected
  Integer i = 1;
algorithm
  absBaseClockIdx := 1;
  while i < baseClockIdx loop
    absBaseClockIdx := absBaseClockIdx + listLength(getSubPartition(listGet(allBaseClockPartitions,i)));
    i := i+1;
  end while;
end absoluteClockIdxForBaseClock;

public function getClockedPartitions
  input SimCode.SimCode simcode;
  output list<SimCode.ClockedPartition> clockedPartitions;
algorithm
   clockedPartitions := simcode.clockedPartitions;
end getClockedPartitions;

public function isScalarLiteralAssignment
  input SimCode.SimEqSystem eq;
  output Boolean b;
algorithm
  b := match eq
    case SimCode.SES_SIMPLE_ASSIGN() then Expression.isSimpleLiteralValue(eq.exp);
    else false;
  end match;
end isScalarLiteralAssignment;

public function selectScalarLiteralAssignments
  input output list<SimCode.SimEqSystem> eqs;
algorithm
  eqs := list(e for e guard isScalarLiteralAssignment(e) in eqs);
end selectScalarLiteralAssignments;

public function runnableParamDepEqs
  "The equations updateTunableParameters evaluates, with their mask index."
  input SimCode.ParamDeps deps;
  output list<tuple<Integer, SimCode.SimEqSystem>> eqs = {};
protected
  Integer k = 0;
algorithm
  for e in deps.eqs loop
    if isSome(e.eq) then
      eqs := (k, Util.getOption(e.eq)) :: eqs;
    end if;
    k := k + 1;
  end for;
  eqs := listReverse(eqs);
end runnableParamDepEqs;

public function filterScalarLiteralAssignments
  input output list<SimCode.SimEqSystem> eqs;
algorithm
  eqs := list(e for e guard not isScalarLiteralAssignment(e) in eqs);
end filterScalarLiteralAssignments;

public function sortSimpleAssignmentBasedOnLhs
  input output list<SimCode.SimEqSystem> eqs;
protected
  SimCode.SimCode simCode = getSimCode();
algorithm
  eqs := list(Util.tuple21(e) for e in List.sort(list((eq, lhsSortKey(eq, simCode)) for eq in eqs), keyedLhsGreaterThan));
end sortSimpleAssignmentBasedOnLhs;

protected function lhsSortKey
  "Type, kind and index of a simple assignment's variable; none for other equations."
  input SimCode.SimEqSystem eq;
  input SimCode.SimCode simCode;
  output Option<tuple<Integer, Integer, Integer>> key;
algorithm
  key := match eq
    local
      SimCodeVar.SimVar v;
    case SimCode.SES_SIMPLE_ASSIGN()
      algorithm
        v := cref2simvar(eq.cref, simCode);
      then SOME((valueConstructor(v.type_), valueConstructor(v.varKind), v.index));
    else NONE();
  end match;
end lhsSortKey;

protected function keyedLhsGreaterThan
  input tuple<SimCode.SimEqSystem, Option<tuple<Integer, Integer, Integer>>> e1, e2;
  output Boolean b;
algorithm
  b := match (e1, e2)
    local
      Integer t1, k1, i1, t2, k2, i2;
    case ((_, SOME((t1, k1, i1))), (_, SOME((t2, k2, i2))))
      then if t1 == t2 then (if k1 == k2 then i1 > i2 else k1 > k2) else t1 > t2;
    else false;
  end match;
end keyedLhsGreaterThan;

public function getNumContinuousEquations
  input list<SimCode.SimEqSystem> eqns;
  input Integer numStates;
  output Integer n;
protected
  Integer numEqns =0;
algorithm
  for eqn in eqns loop
    numEqns := numEqns + getNumContinuousEquationsSingleEq(eqn);
  end for;
  n := numEqns+numStates;
end getNumContinuousEquations;

protected function getNumContinuousEquationsSingleEq
  input SimCode.SimEqSystem eqn;
  output Integer n;
algorithm
  n := match eqn
    local
      SimCode.LinearSystem ls;
      SimCode.NonlinearSystem nls;
    case SimCode.SES_MIXED() then getNumContinuousEquationsSingleEq(eqn.cont);
    case SimCode.SES_LINEAR(lSystem = ls as SimCode.LINEARSYSTEM(__)) then listLength(ls.vars);
    case SimCode.SES_NONLINEAR(nlSystem = nls as SimCode.NONLINEARSYSTEM(__)) then listLength(nls.crefs);
    else 1;
  end match;
end getNumContinuousEquationsSingleEq;

public function lookupVR
  input DAE.ComponentRef cr;
  input SimCode.SimCode simCode;
  output Integer vr;
algorithm
  vr := AvlTreeCRToInt.get(simCode.valueReferences, cr);
end lookupVR;

public function sortedValueReferences
  "The (value reference, index) pairs of the crefs, sorted by value reference."
  input list<tuple<Integer, DAE.ComponentRef>> crefs;
  input SimCode.SimCode simCode;
  output list<tuple<Integer, Integer>> vrIndexes = {};
protected
  Integer index;
  DAE.ComponentRef cr;
algorithm
  for t in crefs loop
    (index, cr) := t;
    vrIndexes := (lookupVR(cr, simCode), index) :: vrIndexes;
  end for;
  vrIndexes := List.sort(vrIndexes, valueReferenceGreater);
end sortedValueReferences;

protected function valueReferenceGreater
  input tuple<Integer, Integer> a;
  input tuple<Integer, Integer> b;
  output Boolean greater = Util.tuple21(a) > Util.tuple21(b);
end valueReferenceGreater;

public function isFMUSimCode
  "True when this SimCode was built for an FMU export, so `valueReferences` --
   what lookupVR and the FMI alias tables index -- is filled. It is empty for a
   model without variables."
  input SimCode.SimCode simCode;
  output Boolean isFMU = not stringEmpty(simCode.fmuTargetName);
end isFMUSimCode;

public function lookupVRForRealOutputDerivative
  "function which maps output Real var ValueReference to an internal real variable ValueReference of
  pattern $X_der where x = varname, this function will be used by fmi2GetRealOutputDerivatives.
  -1 if there is no such variable, as in DAE mode."
  input DAE.ComponentRef cr;
  input SimCode.SimCode simCode;
  input String fmuType;
  output Integer vr;
protected
  DAE.ComponentRef outputRealDerivativeCref;
algorithm
  if (fmuType == "cs") then
    // map the cref to the internal real var (e.g) output Real y => $y_der
    outputRealDerivativeCref := ComponentReference.appendStringLastIdent("_der", cr); // append _der
    outputRealDerivativeCref := ComponentReference.prependStringCref("$", outputRealDerivativeCref); // prepend $
    vr := Util.getOptionOrDefault(AvlTreeCRToInt.getOpt(simCode.valueReferences, outputRealDerivativeCref), -1);
  else
    vr := -1;
  end if;
end lookupVRForRealOutputDerivative;

public function maxOutputDerivativeOrder
  "1 if lookupVRForRealOutputDerivative finds a derivative for each Real output, else 0."
  input SimCode.SimCode simCode;
  input String fmuType;
  output Integer order = 1;
algorithm
  for v in simCode.modelInfo.vars.outputVars loop
    order := match v
      case SimCodeVar.SIMVAR(type_ = DAE.T_REAL())
        guard lookupVRForRealOutputDerivative(v.name, simCode, fmuType) == -1 then 0;
      else order;
    end match;
  end for;
end maxOutputDerivativeOrder;

public function fmi3ArrayView
  "The SimCode the FMI 3.0 modelDescription.xml is rendered from: one SimVar
   and one ModelStructure entry per array of modelStructure.fmiArrays."
  input SimCode.SimCode simCode;
  output SimCode.SimCode view = simCode;
protected
  SimCode.FmiModelStructure ms;
  SimCode.ModelInfo mi;
  SimCodeVar.SimVars vars;
  SimCode.FmiInitialUnknowns iu;
  UnorderedMap<DAE.ComponentRef, Integer> firsts;
  UnorderedMap<Integer, Integer> rep;
algorithm
  if isNone(simCode.modelStructure) then
    return;
  end if;
  SOME(ms) := simCode.modelStructure;
  if listEmpty(ms.fmiArrays) then
    return;
  end if;
  firsts := UnorderedMap.new<Integer>(ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual);
  rep := UnorderedMap.new<Integer>(Util.id, intEq);
  for a in ms.fmiArrays loop
    UnorderedMap.add(a.first, a.numElements, firsts);
    for k in 1:a.numElements - 1 loop
      UnorderedMap.add(a.fmiIndex + k, a.fmiIndex, rep);
    end for;
  end for;
  mi := simCode.modelInfo;
  vars := mi.vars;
  vars.stateVars := fmi3CollapseArrays(vars.stateVars, firsts);
  vars.derivativeVars := fmi3CollapseArrays(vars.derivativeVars, firsts);
  vars.algVars := fmi3CollapseArrays(vars.algVars, firsts);
  vars.discreteAlgVars := fmi3CollapseArrays(vars.discreteAlgVars, firsts);
  vars.paramVars := fmi3CollapseArrays(vars.paramVars, firsts);
  vars.intAlgVars := fmi3CollapseArrays(vars.intAlgVars, firsts);
  vars.intParamVars := fmi3CollapseArrays(vars.intParamVars, firsts);
  vars.boolAlgVars := fmi3CollapseArrays(vars.boolAlgVars, firsts);
  vars.boolParamVars := fmi3CollapseArrays(vars.boolParamVars, firsts);
  vars.stringAlgVars := fmi3CollapseArrays(vars.stringAlgVars, firsts);
  vars.stringParamVars := fmi3CollapseArrays(vars.stringParamVars, firsts);
  mi.vars := vars;
  view.modelInfo := mi;
  ms.fmiOutputs := SimCode.FMIOUTPUTS(fmi3CollapseUnknowns(ms.fmiOutputs.fmiUnknownsList, rep));
  ms.fmiDerivatives := SimCode.FMIDERIVATIVES(fmi3CollapseUnknowns(ms.fmiDerivatives.fmiUnknownsList, rep));
  ms.fmiDiscreteStates := SimCode.FMIDISCRETESTATES(fmi3CollapseUnknowns(ms.fmiDiscreteStates.fmiUnknownsList, rep));
  iu := ms.fmiInitialUnknowns;
  iu.fmiUnknownsList := fmi3CollapseUnknowns(iu.fmiUnknownsList, rep);
  ms.fmiInitialUnknowns := iu;
  view.modelStructure := SOME(ms);
end fmi3ArrayView;

protected function fmi3CollapseArrays
  input list<SimCodeVar.SimVar> vars;
  input UnorderedMap<DAE.ComponentRef, Integer> firsts "first element -> number of elements";
  output list<SimCodeVar.SimVar> outVars = {};
protected
  list<SimCodeVar.SimVar> rest = vars, elements;
  SimCodeVar.SimVar v;
  Integer n;
algorithm
  while not listEmpty(rest) loop
    v :: rest := rest;
    n := UnorderedMap.getOrDefault(v.name, firsts, 0);
    if n > 1 then
      (elements, rest) := List.split(rest, n - 1);
      v := fmi3ArrayVar(v, elements);
    end if;
    outVars := v :: outVars;
  end while;
  outVars := listReverse(outVars);
end fmi3CollapseArrays;

protected function fmi3ArrayVar
  "The array variable of first and the elements after it."
  input SimCodeVar.SimVar first;
  input list<SimCodeVar.SimVar> others;
  output SimCodeVar.SimVar var = first;
algorithm
  var.type_ := DAE.T_ARRAY(first.type_, list(DAE.DIM_INTEGER(stringInt(d)) for d in first.numArrayElement));
  var.exportVar := SOME(ComponentReferenceBasics.crefStripLastSubs(Util.getOption(first.exportVar)));
  var.initialValue := match first.initialValue
    case SOME(_) then SOME(DAE.ARRAY(var.type_, true, list(Util.getOption(v.initialValue) for v in first :: others)));
    else NONE();
  end match;
end fmi3ArrayVar;

protected function fmi3CollapseUnknowns
  input list<SimCode.FmiUnknown> unknowns;
  input UnorderedMap<Integer, Integer> rep "element FMI index -> the array's";
  output list<SimCode.FmiUnknown> outUnknowns = {};
protected
  UnorderedMap<Integer, Integer> slot = UnorderedMap.new<Integer>(Util.id, intEq) "representative -> position in deps";
  array<list<Integer>> deps = arrayCreate(listLength(unknowns), {});
  list<Integer> order = {}, ds;
  Integer r, i, n = 0;
algorithm
  for u in unknowns loop
    r := UnorderedMap.getOrDefault(u.index, rep, u.index);
    ds := list(UnorderedMap.getOrDefault(d, rep, d) for d in u.dependencies);
    i := UnorderedMap.getOrDefault(r, slot, 0);
    if i == 0 then
      n := n + 1;
      i := n;
      UnorderedMap.add(r, i, slot);
      order := r :: order;
    end if;
    arrayUpdate(deps, i, listAppend(ds, arrayGet(deps, i)));
  end for;
  for r in order loop
    ds := List.sortedUnique(List.sort(arrayGet(deps, UnorderedMap.getOrFail(r, slot)), intGt), intEq);
    outUnknowns := SimCode.FMIUNKNOWN(r, ds, List.fill("dependent", listLength(ds))) :: outUnknowns;
  end for;
end fmi3CollapseUnknowns;

public function fmi3Arrays
  "The (value reference, number of elements) pairs of the FMI 3.0 array
   variables, sorted by value reference."
  input SimCode.SimCode simCode;
  output list<tuple<Integer, Integer>> arrays = {};
protected
  SimCode.HashTableCrefToSimVar ht;
  SimCodeVar.SimVar v;
  UnorderedMap<Integer, Integer> sizes = UnorderedMap.new<Integer>(Util.id, intEq);
algorithm
  // a simulation has no value references
  if isNone(simCode.modelStructure) then
    return;
  end if;

  for lst in fmi3ModelVariableLists(simCode.modelInfo.vars) loop
    for var in lst loop
      if Types.isArray(var.type_) and isSome(var.exportVar) and not isSymbolicArrayVar(var) then
        UnorderedMap.add(stringInt(getFMI3ValueReference(var, simCode)), SimCodeUtilShared.getNumElems(var), sizes);
      end if;
    end for;
  end for;
  _ := match simCode.modelStructure
    local SimCode.FmiModelStructure ms;
    case SOME(ms) guard not listEmpty(ms.fmiArrays)
      algorithm
        ht := createCrefToSimVarHT(simCode.modelInfo);
        for a in ms.fmiArrays loop
          v := BaseHashTable.get(a.first, ht);
          UnorderedMap.add(stringInt(getFMI3ValueReference(v, simCode)), a.numElements, sizes);
        end for;
      then ();
    else ();
  end match;
  arrays := List.sort(UnorderedMap.toList(sizes), Util.compareTupleIntGt);
end fmi3Arrays;

public function isFMI3NestableAlias
  "True if a SimVar can be represented as an FMI 3.0 <Alias> child element of its
   canonical variable (sharing the canonical valueReference) instead of a separate
   ModelVariables entry. Only positive (non-negated) scalar aliases with no
   causality of their own (local) qualify: an <Alias> element carries no factor and
   no causality, so negated aliases and input/output/parameter aliases must stay
   as full variables."
  input SimCodeVar.SimVar simVar;
  output Boolean nestable;
algorithm
  nestable := match simVar
    case SimCodeVar.SIMVAR(aliasvar = SimCodeVar.ALIAS())
      guard isSome(simVar.exportVar)
            and not Types.isArray(simVar.type_)
            and (match simVar.causality
                   case NONE() then true;
                   case SOME(SimCodeVar.LOCAL()) then true;
                   case SOME(SimCodeVar.NONECAUS()) then true;
                   else false;
                 end match)
      then true;
    else false;
  end match;
end isFMI3NestableAlias;

public function isFMI3AliasOfHiddenVariable
  "True for the first nestable alias of a variable that is not exported (e.g. a
   public connector variable that is an alias of a protected one). There is no
   variable to nest it in, so it is written as a variable itself, with the value
   reference of its target and the other aliases of that target nested in it."
  input SimCodeVar.SimVar simVar;
  input SimCode.SimCode simCode;
  output Boolean b = false;
protected
  SimCodeVar.SimVar target, first;
algorithm
  if not isFMI3NestableAlias(simVar) then
    return;
  end if;
  b := matchcontinue simVar.aliasvar
    local DAE.ComponentRef cr;
    case SimCodeVar.ALIAS(varName = cr)
      algorithm
        target := cref2simvar(cr, simCode);
        true := isNone(target.exportVar);
        first :: _ := getFMI3VariableAliases(simCode, target);
      then ComponentReferenceBasics.crefEqualNoStringCompare(first.name, simVar.name);
    else false;
  end matchcontinue;
end isFMI3AliasOfHiddenVariable;

protected function fmi3AliasTargetValueReference
  "The value reference the nestable alias `v` shares with its target, i.e. the
   value reference of the canonical variable it is an <Alias> of. `None` when the
   target is not a variable this FMU exports."
  input SimCodeVar.SimVar v;
  input SimCode.SimCode simCode;
  output Option<Integer> vr;
algorithm
  vr := match v.aliasvar
    local
      DAE.ComponentRef cr;
      Integer local_;
    case SimCodeVar.ALIAS(varName = cr)
      then match AvlTreeCRToInt.getOpt(simCode.valueReferences, cr)
        case SOME(local_) then SOME(getFMI3TypeOffset(v.type_, simCode.modelInfo) + local_);
        else NONE();
      end match;
    else NONE();
  end match;
end fmi3AliasTargetValueReference;

public function cacheFMI3VariableAliases
  "Build the value reference -> <Alias> members table getFMI3VariableAliases reads,
   and keep it for as long as one modelDescription.xml is being written (see
   clearFMI3VariableAliases).

   Without it every variable emitted searches every alias the model has for the
   ones nested under it, which is quadratic and is what rendering an FMI 3.0
   modelDescription.xml costs: 14 of FullRobot's 24 export seconds."
  input SimCode.SimCode simCode;
protected
  SimCodeVar.SimVars vars = simCode.modelInfo.vars;
  list<list<SimCodeVar.SimVar>> aliasLists =
    {vars.aliasVars, vars.intAliasVars, vars.boolAliasVars, vars.stringAliasVars};
  array<list<SimCodeVar.SimVar>> table;
  Integer n = 0, vr;
algorithm
  // Two passes: the table is indexed by value reference, whose range is only
  // known once every alias has been resolved.
  for lst in aliasLists loop
    for v in lst loop
      if isFMI3NestableAlias(v) then
        n := match fmi3AliasTargetValueReference(v, simCode) case SOME(vr) then intMax(n, vr + 1); else n; end match;
      end if;
    end for;
  end for;
  table := arrayCreate(n, {});
  for lst in aliasLists loop
    for v in lst loop
      if isFMI3NestableAlias(v) then
        _ := match fmi3AliasTargetValueReference(v, simCode)
          case SOME(vr)
            algorithm arrayUpdate(table, vr + 1, v :: arrayGet(table, vr + 1)); then ();
          else ();
        end match;
      end if;
    end for;
  end for;
  for i in 1:n loop
    arrayUpdate(table, i, listReverse(arrayGet(table, i)));
  end for;
  setGlobalRoot(Global.fmi3VariableAliasCache, SOME(table));
end cacheFMI3VariableAliases;

public function clearFMI3VariableAliases
  "Drop what cacheFMI3VariableAliases built, so the next model builds its own."
algorithm
  setGlobalRoot(Global.fmi3VariableAliasCache, NONE());
end clearFMI3VariableAliases;

public function getFMI3VariableAliases
  "Return the SimVars that are FMI 3.0 <Alias> members of `canonical`: the nestable
   (see isFMI3NestableAlias) positive aliases whose alias target is `canonical`.
   FMI 3.0 represents these as <Alias> child elements sharing the canonical
   variable's valueReference, rather than as separate variables."
  input SimCode.SimCode simCode;
  input SimCodeVar.SimVar canonical;
  output list<SimCodeVar.SimVar> aliases = {};
protected
  SimCodeVar.SimVars vars = simCode.modelInfo.vars;
  Option<array<list<SimCodeVar.SimVar>>> cached;
  array<list<SimCodeVar.SimVar>> table;
  Integer vr;
algorithm
  // The first alias of a variable that is not exported stands in for it.
  if isFMI3AliasOfHiddenVariable(canonical, simCode) then
    aliases := match canonical.aliasvar
      local DAE.ComponentRef cr;
      case SimCodeVar.ALIAS(varName = cr) then listRest(getFMI3VariableAliases(simCode, cref2simvar(cr, simCode)));
    end match;
    return;
  end if;
  cached := getGlobalRoot(Global.fmi3VariableAliasCache);
  if isSome(cached) then
    SOME(table) := cached;
    vr := getFMI3TypeOffset(canonical.type_, simCode.modelInfo)
          + (match AvlTreeCRToInt.getOpt(simCode.valueReferences, canonical.name)
             local Integer local_;
             case SOME(local_) then local_;
             else -1;
             end match);
    if vr >= 0 and vr < arrayLength(table) then
      aliases := arrayGet(table, vr + 1);
    end if;
    return;
  end if;
  for lst in {vars.aliasVars, vars.intAliasVars, vars.boolAliasVars, vars.stringAliasVars} loop
    for v in lst loop
      if isFMI3NestableAlias(v) then
        _ := match v.aliasvar
          local DAE.ComponentRef cr;
          case SimCodeVar.ALIAS(varName = cr)
            guard ComponentReferenceBasics.crefEqualNoStringCompare(cr, canonical.name)
            algorithm aliases := v :: aliases; then ();
          else ();
        end match;
      end if;
    end for;
  end for;
  aliases := listReverse(aliases);
end getFMI3VariableAliases;

public constant list<String> fmuSourceLibraries = {"ModelicaExternalC", "ModelicaStandardTables", "ModelicaIO", "ModelicaMatIO"}
  "The libraries of Library annotations that an FMU compiles from its sources.";

public function fmuExternalLibraries
  "The libraries of Library annotations that an FMU does not carry as sources,
   by name. zlib and HDF5 are only there for ModelicaMatIO, which the FMU
   compiles with its own zlib and without HDF5."
  input list<String> libs;
  output list<String> names = {};
protected
  String name;
algorithm
  for lib in libs loop
    if StringUtil.startsWith(lib, "-l") and not stringEqual(lib, Autoconf.hdf5Libs) then
      name := substring(lib, 3, stringLength(lib));
      if not (name == "zlib" or List.contains(fmuSourceLibraries, name, stringEqual) or List.contains(names, name, stringEqual)) then
        names := name :: names;
      end if;
    end if;
  end for;
  names := listReverse(names);
end fmuExternalLibraries;

public function getFMI3Terminals
  "Collect the FMI 3.0 terminals from the exported SimVars. The flat-model type of
   each variable tells us whether it stems from a connector: a variable whose cref
   has a connector-typed qualifier (identType = T_COMPLEX / T_SUBTYPE_BASIC with
   ClassInf.CONNECTOR) is a member of that connector instance. Members are grouped
   by their connector instance (the terminal), preserving the variable order. Used
   by FMUExport to emit terminalsAndIcons.xml."
  input SimCode.SimCode simCode;
  input Boolean scalarize "a member per array element, as in FMI 2.0 ModelVariables";
  output list<SimCode.FmiTerminal> terminals = {};
protected
  SimCodeVar.SimVars vars;
  list<SimCodeVar.SimVar> allVars;
  list<tuple<String, String, Boolean, SimCode.FmiTerminalMember>> flat = {};
  list<String> names = {};
  list<String> memberNames;
  Option<tuple<String, String, Boolean, SimCode.FmiTerminalMember>> om;
  String tname, tname2, tkind, tkind2;
  Boolean texp, texp2;
  SimCode.FmiTerminalMember mem;
  list<SimCode.FmiTerminalMember> mems;
  list<SimCode.FmiTerminalStreamMember> streamMems;
  list<String> streams;
algorithm
  vars := simCode.modelInfo.vars;
  // Gather the variables that also end up in modelDescription.xml. The alias var
  // lists are included on purpose: a connector member can itself be an alias
  // (e.g. flange_a.phi == flange_b.phi == the state phi). Such a member is a real
  // <Terminal> member and is emitted in modelDescription.xml (FMUExport writes
  // the alias var lists into ModelVariables), so its canonical variable (`phi`) is
  // NOT the connector member and dropping the alias would lose the member entirely.
  // connectorMemberOf filters to connector members, so non-connector aliases are
  // ignored. Real vars come first so the canonical member ordering is preserved.
  allVars := List.flatten({vars.stateVars, vars.derivativeVars, vars.algVars,
    vars.discreteAlgVars, vars.paramVars, vars.intAlgVars, vars.intParamVars,
    vars.boolAlgVars, vars.boolParamVars, vars.stringAlgVars, vars.stringParamVars,
    vars.aliasVars, vars.intAliasVars, vars.boolAliasVars, vars.stringAliasVars});
  for v in scalarElements(allVars, scalarize) loop
    om := match v.name
      case DAE.CREF_QUAL(ident = DAE.derivativeNamePrefix) then NONE();
      else connectorMemberOf(v);
    end match;
    if isSome(om) then
      flat := Util.getOption(om) :: flat;
    end if;
  end for;
  flat := listReverse(flat);
  // distinct terminal names in first-seen order
  for t in flat loop
    (tname, _, _, _) := t;
    if not listMember(tname, names) then
      names := tname :: names;
    end if;
  end for;
  names := listReverse(names);
  // one terminal per connector instance, members in first-seen order. memberName
  // must be unique per terminal (FMI 3.0), so skip a member whose name was already
  // added (e.g. a real var and an alias mapping to the same connector member).
  // --fmuAcausalComponent: a stream variable with a placeholder residual is a
  // stream member, paired with the variable the frontend generated for its inStream.
  streams := list(Util.tuple22(r) for r in fmi3StreamResiduals(simCode));
  for nm in names loop
    mems := {};
    streamMems := {};
    memberNames := {};
    texp := false;
    tkind := "";
    for t in flat loop
      (tname2, tkind2, texp2, mem) := t;
      if stringEq(tname2, nm) and not listMember(mem.memberName, memberNames) then
        if listMember(ComponentReferenceBasics.printComponentRefStr(mem.variable), streams) then
          streamMems := SimCode.FMI_TERMINAL_STREAM_MEMBER("inStream(" + mem.memberName + ")", mem.memberName,
            DAE.CREF_IDENT(inStreamVariableName(ComponentReferenceBasics.printComponentRefStr(mem.variable)), DAE.T_REAL_DEFAULT, {}),
            mem.variable) :: streamMems;
        else
          mems := mem :: mems;
        end if;
        memberNames := mem.memberName :: memberNames;
        texp := texp2;
        tkind := tkind2;
      end if;
    end for;
    terminals := SimCode.FMI_TERMINAL(nm, tkind, texp, listReverse(mems), listReverse(streamMems)) :: terminals;
  end for;
  // Append the simple signal ports: top-level scalar input/output variables. A
  // signal connector (e.g. Modelica.Blocks.Interfaces.RealInput/RealOutput, the
  // short class `connector RealInput = input Real`) collapses to a plain
  // input/output Real in the flat model, so it cannot be told apart from a
  // structured connector member by the cref type. Instead we take the model's
  // input/output interface variables (already partitioned by causality in the
  // flat model, no annotation/JSON needed) and make each top-level scalar its own
  // single-member terminal; structured connector members are qualified crefs and
  // are already grouped above, so they are skipped here.
  terminals := listAppend(listReverse(terminals), simplePortTerminals(vars, names, scalarize));
end getFMI3Terminals;

protected function scalarElements
  input list<SimCodeVar.SimVar> vars;
  input Boolean scalarize;
  output list<SimCodeVar.SimVar> elements;
algorithm
  elements := if scalarize then List.flatten(list(getScalarElements(v) for v in vars)) else vars;
end scalarElements;

protected function inStreamVariableName
  "The name of the variable --fmuAcausalComponent generates for inStream of a
   stream variable (NFConnectEquations.inStreamVariableCref)."
  input String streamName;
  output String name = "'inStream(" + streamName + ")'";
end inStreamVariableName;

protected function simplePortTerminals
  "One single-member terminal per top-level scalar input/output variable (the FMU
   signal ports). These come from a signal connector (e.g. RealInput/RealOutput)
   that collapsed to a plain input/output Real, so the member is a `signal`
   variableKind (a non-flow value intended to be equal across a connection); the
   connector type was lost in the flat model, so terminalKind is left empty. Skips
   variables already part of a structured connector terminal (`taken`)."
  input SimCodeVar.SimVars vars;
  input list<String> taken;
  input Boolean scalarize;
  output list<SimCode.FmiTerminal> terminals = {};
protected
  list<String> seen = taken;
algorithm
  for v in scalarElements(listAppend(vars.inputVars, vars.outputVars), scalarize) loop
    terminals := matchcontinue v
      local
        DAE.ComponentRef cr;
        String nm;
      // a top-level scalar interface variable: cref is a bare identifier
      case _ guard isSome(v.exportVar)
        algorithm
          cr := Util.getOption(v.exportVar);
          DAE.CREF_IDENT(ident = nm, subscriptLst = {}) := cr;
          if listMember(nm, seen) then
            fail();
          end if;
          seen := nm :: seen;
        then SimCode.FMI_TERMINAL(nm, "", false, {SimCode.FMI_TERMINAL_MEMBER(cr, nm, "signal")}, {}) :: terminals;
      else terminals;
    end matchcontinue;
  end for;
  terminals := listReverse(terminals);
end simplePortTerminals;

protected function connectorMemberOf
  "If the variable stems from a connector, return its terminal (connector instance)
   name, the connector type path (terminalKind), the isExpandable flag and the
   terminal member descriptor. variableKind is the FMI 3.0 connection-semantics
   kind: `inflow` for a flow member (Kirchhoff's law), `signal` otherwise (values
   intended to be equal across a connection) - NOT the variable causality, which
   is already in modelDescription.xml."
  input SimCodeVar.SimVar var;
  output Option<tuple<String, String, Boolean, SimCode.FmiTerminalMember>> result;
algorithm
  result := matchcontinue var
    local
      DAE.ComponentRef cref;
      String tname, member, tkind, kind;
      Boolean isExp;
    case _ guard isSome(var.exportVar) and (isTerminalMemberCausality(var.causality) or isAcausalTerminalMember(Util.getOption(var.exportVar)))
      algorithm
        cref := Util.getOption(var.exportVar);
        (tname, member, isExp, tkind) := crefConnectorSplit(cref);
        // flow connector member -> Kirchhoff (inflow); otherwise a `signal` whose
        // values are intended to be equal across a connection. The flow flag comes
        // from the BackendDAE connectorType captured in the SimVar (the connector
        // type stored in the cref keeps only the type path, not member attributes).
        kind := if var.isConnectorFlow then "inflow" else "signal";
      then SOME((tname, tkind, isExp, SimCode.FMI_TERMINAL_MEMBER(cref, member, kind)));
    else NONE();
  end matchcontinue;
end connectorMemberOf;

protected function isAcausalTerminalMember
  "--fmuAcausalComponent: the variables of a top-level connector are the members
   of its terminal, whatever their causality."
  input DAE.ComponentRef cref;
  output Boolean b;
algorithm
  b := match cref
    case DAE.CREF_QUAL() then Flags.getConfigBool(Flags.FMU_ACAUSAL_COMPONENT)
      and Types.isConnector(Types.arrayElementType(cref.identType));
    else false;
  end match;
end isAcausalTerminalMember;

protected function isTerminalMemberCausality
  "FMI 3.0, 2.4.9: a terminal member variable is an input, output, parameter or
   calculated parameter, so connectors of sub-components and, in FMI 2.0, acausal
   connectors have no terminal."
  input Option<SimCodeVar.Causality> causality;
  output Boolean b;
algorithm
  b := match causality
    case SOME(SimCodeVar.INPUT()) then true;
    case SOME(SimCodeVar.OUTPUT()) then true;
    case SOME(SimCodeVar.PARAMETER()) then true;
    case SOME(SimCodeVar.CALCULATED_PARAMETER()) then true;
    else false;
  end match;
end isTerminalMemberCausality;

public function getFMI3VisualizationResource
  "The <name>_visual.xml resource -d=visxml exported, or \"\" if none. FMUExport
   emits it as the OpenModelica <Visualization> vendor annotation."
  input SimCode.SimCode simCode;
  output String resource = "";
protected
  String path;
algorithm
  if Flags.isSet(Flags.VISUAL_XML) then
    path := simCode.fileNamePrefix + "_visual.xml";
    if System.regularFileExists(path) then
      resource := simCode.fileNamePrefix + "_visual.xml";
    end if;
  end if;
end getFMI3VisualizationResource;

protected function crefConnectorSplit
  "Split a cref at its outermost connector-typed qualifier: returns the connector
   instance name (terminal), the remaining member path, the connector's
   isExpandable flag and the connector type path (for terminalKind). Fails if no
   qualifier has a connector type."
  input DAE.ComponentRef cref;
  output String terminalName;
  output String memberName;
  output Boolean isExpandable;
  output String terminalKind;
algorithm
  (terminalName, memberName, isExpandable, terminalKind) := match cref
    local
      DAE.ComponentRef rest;
      DAE.Type ity;
      String id, innerT, innerM, innerK;
      list<DAE.Subscript> subs;
      Boolean isExp;
    // the outermost qualifier is itself a connector: bus.a[1] -> terminal bus, member a[1];
    // an element of a connector array is a terminal of its own: ports[1].p
    case DAE.CREF_QUAL(ident = id, identType = ity, subscriptLst = subs, componentRef = rest)
      guard Types.isConnector(Types.arrayElementType(ity))
      algorithm
        ity := Types.arrayElementType(ity);
      then (ComponentReferenceBasics.printComponentRef2Str(id, subs), ComponentReferenceBasics.printComponentRefStr(rest),
            connectorIsExpandable(ity), connectorTypePath(ity));
    // a non-connector qualifier wrapping a connector deeper in: comp.bus.a
    case DAE.CREF_QUAL(ident = id, subscriptLst = subs, componentRef = rest)
      algorithm
        (innerT, innerM, isExp, innerK) := crefConnectorSplit(rest);
      then (ComponentReferenceBasics.printComponentRef2Str(id, subs) + "." + innerT, innerM, isExp, innerK);
  end match;
end crefConnectorSplit;

protected function connectorIsExpandable
  input DAE.Type ty;
  output Boolean isExpandable;
algorithm
  isExpandable := match ty
    local Boolean b;
    case DAE.T_COMPLEX(complexClassType = ClassInf.CONNECTOR(isExpandable = b)) then b;
    case DAE.T_SUBTYPE_BASIC(complexClassType = ClassInf.CONNECTOR(isExpandable = b)) then b;
    else false;
  end match;
end connectorIsExpandable;

protected function connectorTypePath
  "The connector type path (e.g. Modelica....Flange_a) used as the FMI 3.0
   terminalKind. Empty string if the path is not available."
  input DAE.Type ty;
  output String path;
algorithm
  path := match ty
    local Absyn.Path p;
    case DAE.T_COMPLEX(complexClassType = ClassInf.CONNECTOR(path = p)) then AbsynUtil.pathString(p);
    case DAE.T_SUBTYPE_BASIC(complexClassType = ClassInf.CONNECTOR(path = p)) then AbsynUtil.pathString(p);
    else "";
  end match;
end connectorTypePath;

public function getFMI3Clocks
  "Collect the FMI 3.0 output clocks from the model's clocked partitions: each
   base clock becomes one <Clock> variable (causality output). The value
   reference lies in the clock base-type block, after reals/integers/booleans/
   strings/binaries, matching FMI3_CLOCK_VR_OFFSET in the generated code."
  input SimCode.SimCode simCode;
  output list<SimCode.FmiClock> clocks = {};
protected
  Integer offset, i = 0;
algorithm
  offset := getFMI3ClockVROffset(simCode.modelInfo);
  for p in simCode.clockedPartitions loop
    clocks := makeFmiClock(p.baseClock, offset + i, i) :: clocks;
    i := i + 1;
  end for;
  clocks := listReverse(clocks);
end getFMI3Clocks;

protected function getFMI3ClockVROffset
  "First value reference of the clock base-type block (after the real, integer,
   boolean, string and binary/external-object blocks)."
  input SimCode.ModelInfo modelInfo;
  output Integer offset;
protected
  SimCodeVar.SimVars vars = modelInfo.vars;
algorithm
  offset := 2*numScalarElems(vars.stateVars) + numScalarElems(vars.algVars) + numScalarElems(vars.discreteAlgVars) + numScalarElems(vars.paramVars) + numScalarElems(vars.aliasVars)
          + numScalarElems(vars.intAlgVars) + numScalarElems(vars.intParamVars) + numScalarElems(vars.intAliasVars)
          + numScalarElems(vars.boolAlgVars) + numScalarElems(vars.boolParamVars) + numScalarElems(vars.boolAliasVars)
          + numScalarElems(vars.stringAlgVars) + numScalarElems(vars.stringParamVars) + numScalarElems(vars.stringAliasVars)
          + numScalarElems(vars.extObjVars);
end getFMI3ClockVROffset;

protected function makeFmiClock
  "Map an OpenModelica clock kind to an FMI 3.0 <Clock> descriptor."
  input DAE.ClockKind kind;
  input Integer vr;
  input Integer idx;
  output SimCode.FmiClock clk;
protected
  String nm = "$clock" + intString(idx + 1);
algorithm
  clk := match kind
    local DAE.Exp e, ic, res; String iv;
    // periodic real clock: constant interval if the period is a literal
    case DAE.REAL_CLOCK(interval = e)
      then SimCode.FMI_CLOCK(vr, nm, (if stringEq(clockConstString(e), "") then "fixed" else "constant"), false, clockConstString(e), "", "");
    // rational clock: counter/resolution fraction
    case DAE.RATIONAL_CLOCK(intervalCounter = ic, resolution = res)
      then SimCode.FMI_CLOCK(vr, nm, "constant", true, "", clockConstString(ic), clockConstString(res));
    // event clock: ticks when a condition becomes true
    case DAE.EVENT_CLOCK()
      then SimCode.FMI_CLOCK(vr, nm, "triggered", false, "", "", "");
    else SimCode.FMI_CLOCK(vr, nm, "fixed", false, "", "", "");
  end match;
end makeFmiClock;

protected function clockConstString
  "The numeric value of a clock interval/counter expression as a string, or \"\"
   when it is not a literal constant."
  input DAE.Exp e;
  output String s;
algorithm
  s := match e
    local Real r; Integer i;
    case DAE.RCONST(r) then realString(r);
    case DAE.ICONST(i) then intString(i);
    else "";
  end match;
end clockConstString;

public function unbalancedEqSystemPartition
  input list<SimCode.SimEqSystem> inList;
  input Integer maxLength;
  output list<list<SimCode.SimEqSystem>> partitions;
protected
  Integer length, eqLength;
  list<SimCode.SimEqSystem> lst, cur;
  SimCode.SimEqSystem first;
algorithm
  lst := inList;
  cur := {};
  partitions := {};
  length := 0;
  while not listEmpty(lst) loop
    first::lst := lst;
    eqLength := getNumContinuousEquationsSingleEq(first);
    if length > 0 and length + eqLength > maxLength then
      partitions := cur :: partitions;
      length := 0;
      cur := {};
    end if;
    length := eqLength + length;
    cur := first :: cur;
  end while;
  if not listEmpty(cur) then
    partitions := cur :: partitions;
  end if;
end unbalancedEqSystemPartition;

public function selectNLEqSys
  input list<SimCode.SimEqSystem> simEqSysIn;
  output list<SimCode.SimEqSystem> eqs;
protected
  SimCode.SimEqSystem e;
algorithm
  eqs := list(match eq case SimCode.SES_NONLINEAR() then eq; case SimCode.SES_MIXED(cont=e as SimCode.SES_NONLINEAR()) then e; end match for eq guard match eq case SimCode.SES_NONLINEAR() then true; case SimCode.SES_MIXED(cont=SimCode.SES_NONLINEAR()) then true; else false; end match in simEqSysIn);
end selectNLEqSys;

protected function matrixFormatC
  "The SOLVER_MATRIX_FORMAT for a system of this shape. An unknown count, which is
   any pattern only built at runtime, counts as dense."
  input Integer size;
  input Option<Integer> nnz;
  input Boolean isLinear;
  output String format;
protected
  Integer entries = Util.getOptionOrDefault(nnz, size * size);
algorithm
  format := if useSparseSolver(size, entries, isLinear) then "OMC_MATRIX_SPARSE" else "OMC_MATRIX_DENSE";
end matrixFormatC;

public function linearSystemMatrixFormat
  "Format for this linear system, counting nonzeros off the Jacobian's sparsity
   where there is one, which is what the runtime used to measure itself."
  input SimCode.LinearSystem ls;
  output String format;
protected
  Option<Integer> nnz;
algorithm
  nnz := sparsityNonzeros(ls.jacobianMatrix);
  if isNone(nnz) then
    // No sparsity info at all -- fall back to the simJac entry count.
    nnz := simJacNonzeros(ls.simJac);
  end if;
  format := matrixFormatC(listLength(ls.vars), nnz, true);
end linearSystemMatrixFormat;

public function nonlinearSystemMatrixFormat
  "Format for this nonlinear system."
  input SimCode.NonlinearSystem nls;
  output String format;
algorithm
  format := match nls
    case SimCode.NONLINEARSYSTEM()
      then matrixFormatC(listLength(nls.crefs), sparsityNonzeros(nls.jacobianMatrix), false);
  end match;
end nonlinearSystemMatrixFormat;

protected function simJacNonzeros
  "Entries of A, which a torn system does not give elementwise."
  input list<tuple<Integer, Integer, SimCode.SimEqSystem>> simJac;
  output Option<Integer> nnz = if listEmpty(simJac) then NONE() else SOME(listLength(simJac));
end simJacNonzeros;

protected function sparsityNonzeros
  "Entries of a Jacobian's sparsity pattern, unknown without one."
  input Option<SimCode.JacobianMatrix> ojac;
  output Option<Integer> nnz;
protected
  Integer entries = 0;
algorithm
  nnz := match ojac
    local
      SimCode.SparsityPattern sparsity;
      list<SimCode.SparsityRow> rows;
    case SOME(SimCode.JAC_MATRIX(sparsity = sparsity)) guard not listEmpty(sparsity) algorithm
      for col in sparsity loop
        entries := entries + listLength(Util.tuple22(col));
      end for;
    then SOME(entries);
    case SOME(SimCode.JAC_MATRIX(sparsityMatrix = SimCode.Sparsity.SPARSITY(rows = rows))) algorithm
      for row in rows loop
        entries := entries + listLength(row.dependencies);
      end for;
    then SOME(entries);
    else NONE();
  end match;
end sparsityNonzeros;

public function getExpNominal
  "Returns the nominal value of an expression.
  Used to scale zero-crossings like `a > b`."
  input DAE.Exp expr;
  output DAE.Exp nominal;
algorithm
  nominal := match expr
    local
      DAE.ComponentRef cr;
      SimCodeVar.SimVar v;
      Real r1, r2;
      DAE.Exp e1, e2;
      DAE.Type t;

    // for const 0 use zero nominal to not saturate the rest of the expression
    case DAE.ICONST() then DAE.RCONST(abs(intReal(expr.integer)));
    case DAE.RCONST() then DAE.RCONST(abs(expr.real));

    // time is monotonic, a relation on it cannot chatter
    case DAE.CREF(componentRef = DAE.CREF_IDENT(ident = "time")) then DAE.RCONST(0.0);

    case DAE.CREF(componentRef = cr, ty = t) algorithm
      v := cref2simvar(cr, getSimCode());
    then match v.nominalValue
      case SOME(DAE.RCONST(r1)) then DAE.RCONST(abs(r1));
      case SOME(e1) then Expression.makePureBuiltinCall("abs", {e1}, t);
      case NONE() then match v.varKind
        // for parameters and discrete variables use their actual value
        case BackendDAE.PARAM() then Expression.makePureBuiltinCall("abs", {expr}, t);
        case BackendDAE.DISCRETE() then Expression.makePureBuiltinCall("abs", {expr}, t);
        else DAE.RCONST(1.0);
        // TODO use min/max to deduce better nominal value than 1.
      end match;
    end match;

    // a + b = (A*as) + (B*bs) = (A+B)*(A/(A+B)*as + B/(A+B)*bs)
    // FIXME if A = B and a and b have opposite signs then the nominal value of
    //   a+b may be arbitrarily small, but it's definitely smaller than A+B
    case DAE.BINARY(operator = DAE.ADD())
    then match (getExpNominal(expr.exp1), getExpNominal(expr.exp2))
      case (DAE.RCONST(r1), DAE.RCONST(r2)) then DAE.RCONST(r1 + r2);
      case (e1, e2) then DAE.BINARY(e1, expr.operator, e2);
    end match;

    // similar to DAE.ADD
    case DAE.BINARY(operator = DAE.SUB(ty = t))
    then match (getExpNominal(expr.exp1), getExpNominal(expr.exp2))
      case (DAE.RCONST(r1), DAE.RCONST(r2)) then DAE.RCONST(r1 + r2);
      case (e1, e2) then DAE.BINARY(e1, DAE.ADD(t), e2);
    end match;

    // a*b = (A*as)*(B*bs) = (A*B)*(as*bs)
    case DAE.BINARY(operator = DAE.MUL())
    then match (getExpNominal(expr.exp1), getExpNominal(expr.exp2))
      case (DAE.RCONST(r1), DAE.RCONST(r2)) then DAE.RCONST(r1*r2);
      case (e1, e2) then DAE.BINARY(e1, expr.operator, e2);
    end match;

    // a/b = (A*as)/(B*bs) = (A/B)*(as/bs)
    case DAE.BINARY(operator = DAE.DIV())
    then match (getExpNominal(expr.exp1), getExpNominal(expr.exp2))
      case (DAE.RCONST(r1), DAE.RCONST(r2)) then DAE.RCONST(r1/r2);
      case (e1, e2) then DAE.BINARY(e1, expr.operator, e2);
    end match;

    // a^b = (A*as)^(B*bs) = (A^B)^bs * (as)^(B*bs)
    case DAE.BINARY(operator = DAE.POW())
    then match (getExpNominal(expr.exp1), getExpNominal(expr.exp2))
      case (DAE.RCONST(r1), DAE.RCONST(r2)) then DAE.RCONST(r1^r2);
      case (e1, e2) then DAE.BINARY(e1, expr.operator, e2);
    end match;

    // -a = -(A*as) = A*(-as)
    case DAE.UNARY(operator = DAE.UMINUS())
    then getExpNominal(expr.exp);

    // if cond then a else b = if cond then A*as else B*bs
    case DAE.IFEXP()
    then DAE.IFEXP(expr.expCond, getExpNominal(expr.expThen), getExpNominal(expr.expElse));

    // |a| = |A*as| = A*|as|
    case DAE.CALL(path = Absyn.IDENT(name = "abs"), expLst = {e1})
    then getExpNominal(e1);

    // sign has values {-1,0,1}
    case DAE.CALL(path = Absyn.IDENT(name = "sign"))
    then DAE.RCONST(1.0);

    // sqrt(a) = sqrt(A*as) = sqrt(A)*sqrt(as)
    case DAE.CALL(path = Absyn.IDENT(name = "sqrt"), expLst = {e1}, attr = DAE.CALL_ATTR(ty = t))
    then match getExpNominal(e1)
      case DAE.RCONST(r1) then DAE.RCONST(sqrt(r1));
      case e2 then Expression.makePureBuiltinCall("sqrt", {e2}, t);
    end match;

    // div(a, b) is approximately a/b as long as a >> b
    case DAE.CALL(path = Absyn.IDENT(name = "div"), expLst = {e1, e2})
    then match (getExpNominal(e1), getExpNominal(e2))
      case (DAE.RCONST(r1), DAE.RCONST(r2)) then DAE.RCONST(max(1.0, abs(r1 / r2)));
      else DAE.RCONST(1.0);
    end match;

    // mod(a, b) has values in [0, b]
    case DAE.CALL(path = Absyn.IDENT(name = "mod"), expLst = {_, e2})
    then match getExpNominal(e2)
      case DAE.RCONST(r2) then DAE.RCONST(r2);
      else DAE.RCONST(1.0);
    end match;

    // rem(a, b) has values in [-b, b]
    case DAE.CALL(path = Absyn.IDENT(name = "rem"), expLst = {_, e2})
    then match getExpNominal(e2)
      case DAE.RCONST(r2) then DAE.RCONST(r2);
      else DAE.RCONST(1.0);
    end match;

    // ceil(a) is approximately a as long as a >> 0
    case DAE.CALL(path = Absyn.IDENT(name = "ceil"), expLst = {e1})
    then getExpNominal(e1);

    // floor(a) is approximately a as long as a >> 0
    case DAE.CALL(path = Absyn.IDENT(name = "floor"), expLst = {e1})
    then getExpNominal(e1);

    // sin(a) has values in [-1, 1]
    // TODO for a << 1, sin(a) is approximately a
    case DAE.CALL(path = Absyn.IDENT(name = "sin"))
    then DAE.RCONST(1.0);

    // cos(a) has values in [-1, 1]
    case DAE.CALL(path = Absyn.IDENT(name = "cos"))
    then DAE.RCONST(1.0);

    // NOTE: tan(a) is all over the place and proper scaling can be very hard
    // for a << 1, tan(a) is approximately a
    case DAE.CALL(path = Absyn.IDENT(name = "tan"), expLst = {e1})
    then getExpNominal(e1);

    // for a << 1, asin(a) is approximately a
    case DAE.CALL(path = Absyn.IDENT(name = "asin"), expLst = {e1})
    then getExpNominal(e1);

    // acos(a) has values in [0, pi]
    case DAE.CALL(path = Absyn.IDENT(name = "acos"))
    then DAE.RCONST(1.0);

    // atan(a) has values in [-pi/2, pi/2]
    // TODO for a << 1, atan(a) is approximately a
    case DAE.CALL(path = Absyn.IDENT(name = "atan"))
    then DAE.RCONST(1.0);

    // atan2(a,b) has values in [-pi, pi]
    case DAE.CALL(path = Absyn.IDENT(name = "atan"))
    then DAE.RCONST(1.0);

    // for these just calculate the value
    // f(a) = f(A*as) = f(A + A*(as-1)) = f(A) + o(A*(as-1))
    case DAE.CALL(path = Absyn.IDENT(name = "sinh"), expLst = {e1}, attr = DAE.CALL_ATTR(ty = t))
    then match getExpNominal(e1)
      case DAE.RCONST(r1) then DAE.RCONST(sinh(r1));
      case e2 then Expression.makePureBuiltinCall("sinh", {e2}, t);
    end match;

    case DAE.CALL(path = Absyn.IDENT(name = "cosh"), expLst = {e1}, attr = DAE.CALL_ATTR(ty = t))
    then match getExpNominal(e1)
      case DAE.RCONST(r1) then DAE.RCONST(cosh(r1));
      case e2 then Expression.makePureBuiltinCall("cosh", {e2}, t);
    end match;

    case DAE.CALL(path = Absyn.IDENT(name = "tanh"), expLst = {e1}, attr = DAE.CALL_ATTR(ty = t))
    then match getExpNominal(e1)
      case DAE.RCONST(r1) then DAE.RCONST(tanh(r1));
      case e2 then Expression.makePureBuiltinCall("tanh", {e2}, t);
    end match;

    // exp(a) = exp(A*as) = exp(A)^as
    case DAE.CALL(path = Absyn.IDENT(name = "exp"), expLst = {e1}, attr = DAE.CALL_ATTR(ty = t))
    then match getExpNominal(e1)
      case DAE.RCONST(r1) then DAE.RCONST(exp(r1));
      case e2 then Expression.makePureBuiltinCall("exp", {e2}, t);
    end match;

    // log(a) = log(A*as) = log(A) + log(as)
    case DAE.CALL(path = Absyn.IDENT(name = "log"), expLst = {e1}, attr = DAE.CALL_ATTR(ty = t))
    then match getExpNominal(e1)
      case DAE.RCONST(r1) then DAE.RCONST(log(r1));
      case e2 then Expression.makePureBuiltinCall("log", {e2}, t);
    end match;

    // log10(a) = log10(A*as) = log10(A) + log10(as)
    case DAE.CALL(path = Absyn.IDENT(name = "log10"), expLst = {e1}, attr = DAE.CALL_ATTR(ty = t))
    then match getExpNominal(e1)
      case DAE.RCONST(r1) then DAE.RCONST(log10(r1));
      case e2 then Expression.makePureBuiltinCall("log10", {e2}, t);
    end match;

    else DAE.RCONST(1.0);
  end match;
end getExpNominal;

public function simIteratorString
  input BackendDAE.SimIterator iter;
  output String str;
algorithm
  str := match iter
    case BackendDAE.SIM_ITERATOR_RANGE()  then ComponentReferenceBasics.printComponentRefStr(iter.name) + " in " + ExpressionBasics.printExpStr(iter.start) + ":" + ExpressionBasics.printExpStr(iter.step) + ":" + ExpressionBasics.printExpStr(iter.stop);
    case BackendDAE.SIM_ITERATOR_LIST()   then ComponentReferenceBasics.printComponentRefStr(iter.name) + " in " + List.toString(iter.lst, intString, List.Style.FLAT_CURLY_SHORT);
  end match;
end simIteratorString;

public function useSparseSolver
"Whether a system of this size and sparsity is factorized sparse or dense. The
 runtime used to decide this itself, which left the backend guessing."
  input Integer size;
  input Integer nnz;
  input Boolean isLinear;
  output Boolean sparse;
protected
  constant Real maxDensityLinear = 0.2, maxDensityNonlinear = 0.1;
  constant Integer minSize = 1000;
algorithm
  sparse := if size <= 0 then false
            else intReal(nnz) / intReal(size * size) < (if isLinear then maxDensityLinear else maxDensityNonlinear)
                 or size > minSize;
end useSparseSolver;

public function isCommonSubexpression
  "A common subexpression temporary ($cse) holds a function call result. It is
   no Modelica variable and does not count in pre(v) == v at the end of an event
   iteration (#9598)."
  input SimCodeVar.SimVar var;
  output Boolean b = StringUtil.startsWith(ComponentReferenceBasics.crefFirstIdent(var.name), "$cse");
end isCommonSubexpression;

public function discreteChangeRanges
  "The variables that checkForDiscreteChanges compares, as index ranges into
   the modelData variable arrays: for the discrete Real, the Integer, the Boolean
   and the String variables in turn the number of ranges, then each range as its
   start and its end (exclusive)."
  input SimCodeVar.SimVars vars;
  output list<Integer> ranges;
algorithm
  ranges := List.flatten({
    comparedRanges(vars.discreteAlgVars, listLength(vars.stateVars) + listLength(vars.derivativeVars) + listLength(vars.algVars)),
    comparedRanges(vars.intAlgVars, 0),
    comparedRanges(vars.boolAlgVars, 0),
    comparedRanges(vars.stringAlgVars, 0)});
end discreteChangeRanges;

protected function comparedRanges
  input list<SimCodeVar.SimVar> vars;
  input Integer first "the index of the first of vars";
  output list<Integer> ranges = {};
protected
  Integer i = first, n = 0, start = -1;
algorithm
  for var in vars loop
    if isCommonSubexpression(var) then
      if start >= 0 then
        ranges := i :: start :: ranges;
        n := n + 1;
        start := -1;
      end if;
    elseif start < 0 then
      start := i;
    end if;
    i := i + 1;
  end for;
  if start >= 0 then
    ranges := i :: start :: ranges;
    n := n + 1;
  end if;
  ranges := n :: listReverse(ranges);
end comparedRanges;

public function crefStrNoUnderscore
  "The name of a variable in the generated code and files: a.b[1], der(a.b).
   Implemented in
   OpenModelica.rs/openmodelica_codegen_util/src/SimCodeCodegenUtil.handwritten.rs."
  input DAE.ComponentRef cr;
  output String str;
  external "C" str = SimCodeCodegenUtil_crefStrNoUnderscore(cr);
end crefStrNoUnderscore;

public function crefStrMatlabSafe
  "The name of a variable in the Matlab, Julia and Python linear models:
   a_b(1), der_a_b. Implemented in
   OpenModelica.rs/openmodelica_codegen_util/src/SimCodeCodegenUtil.handwritten.rs."
  input DAE.ComponentRef cr;
  output String str;
  external "C" str = SimCodeCodegenUtil_crefStrMatlabSafe(cr);
end crefStrMatlabSafe;

public function dumpVarsShort
  "Lists the variables as index: name, with crefStrNoUnderscore names.
   Implemented in
   OpenModelica.rs/openmodelica_codegen_util/src/SimCodeCodegenUtil.handwritten.rs."
  input list<SimCodeVar.SimVar> vars;
  output String str;
  external "C" str = SimCodeCodegenUtil_dumpVarsShort(vars);
end dumpVarsShort;

annotation(__OpenModelica_Interface="codegen_util");
end SimCodeCodegenUtil;

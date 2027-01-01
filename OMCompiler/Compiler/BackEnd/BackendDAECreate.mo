/*
 * This file is part of OpenModelica.
 *
 * Copyright (c) 1998-2027, Open Source Modelica Consortium (OSMC),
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

encapsulated package BackendDAECreate
" file:        BackendDAECreate.mo
  package:     BackendDAECreate
  description: This file contains all functions for transforming the DAE structure to the BackendDAE.


"

public import Absyn;
public import BackendDAE;
public import DAE;
public import AvlTreePathFunction;

protected

import AbsynUtil;
import BackendDAEUtil;
import BackendDump;
import BackendEquation;
import BackendVariable;
import BackendVarTransform;
import BaseHashTable;
import CheckModel;
import ComponentReference;
import ComponentReferenceBasics;
import Config;
import ClassInf;
import DAEDump;
import DAEUtil;
import Debug;
import ElementSource;
import Error;
import ErrorExt;
import Expression;
protected import ExpressionBasics;
import ExpressionDump;
import ExpressionSimplify;
import ExpressionSolve;
import Flags;
import Global;
import HashTableExpToExp;
import HashTable;
import HashTableCrToExpSourceTpl;
import Inline;
import InlineArrayEquations;
import List;
import ExecStat.execStat;
import SCode;
import StackOverflow;
import System;
import Types;
import UnorderedMap;
import UnorderedSet;
import Util;
import VarTransform;
import Vectorization;
import ZeroCrossings;

public function lower "This function translates a DAE, which is the result from instantiating a
  class, into a more precise form, called BackendDAE.BackendDAE defined in this module.
  The BackendDAE.BackendDAE representation splits the DAE into equations and variables
  and further divides variables into known and unknown variables and the
  equations into simple and nonsimple equations.
  The variables are inserted into a hash table. This gives a lookup cost of
  O(1) for finding a variable. The equations are put in an expandable
  array. Where adding a new equation can be done in O(1) time if space
  is available.
  inputs:  lst: DAE.DAElist, inFunctions: AvlTreePathFunction.Tree
  outputs: BackendDAE.BackendDAE"
  input DAE.DAElist lst;
  input AvlTreePathFunction.Tree inFunctions;
  input BackendDAE.ExtraInfo inExtraInfo;
  output BackendDAE.BackendDAE outBackendDAE;
protected
  list<BackendDAE.Var> varlst, globalKnownVarLst, extvarlst;
  BackendDAE.Variables vars, globalKnownVars, localKnownVars, vars_1, extVars, aliasVars, extAliasVars;
  list<BackendDAE.Equation> eqns, reqns, ieqns;
  list<DAE.Constraint> constrs;
  list<DAE.ClassAttributes> clsAttrs;
  BackendDAE.EquationArray eqnarr, reqnarr, ieqnarr;
  BackendDAE.SymbolicJacobians symjacs;
  BackendDAE.EventInfo einfo;
  list<DAE.Element> elems, aliaseqns;
  AvlTreePathFunction.Tree functionTree;
  list<BackendDAE.TimeEvent> timeEvents;
  Integer numCheckpoints;
  BackendDAE.EqSystem syst;
algorithm
  numCheckpoints:=ErrorExt.getNumCheckpoints();
  try
    StackOverflow.clearStacktraceMessages();
    // reset dumped file sequence number
    System.tmpTickResetIndex(0, Global.backendDAE_fileSequence);
    System.tmpTickResetIndex(1, Global.backendDAE_cseIndex);
    System.tmpTickResetIndex(0, Global.strongComponent_index);
    System.tmpTickResetIndex(0, Global.backendDAE_letIndex);
    //deactivated because of some codegen errors: functionTree := renameFunctionParameter(functionTree);
    functionTree := lowerFunctions(inFunctions);
    (DAE.DAE(elems), functionTree, timeEvents) := processBuiltinExpressions(lst, functionTree);
    (varlst, globalKnownVarLst, extvarlst, eqns, reqns, ieqns, constrs, clsAttrs, aliaseqns, _) :=
      lower2(listReverse(elems), functionTree, HashTableExpToExp.emptyHashTable());

    globalKnownVars := BackendVariable.listVar(globalKnownVarLst);
    localKnownVars := BackendVariable.emptyVars();
    extVars := BackendVariable.listVar(extvarlst);
    aliasVars := BackendVariable.emptyVars();
    if Flags.isSet(Flags.VECTORIZE) then
      (varlst,eqns) := Vectorization.collectForLoops(varlst,eqns);
    end if;
    vars := BackendVariable.listVar(varlst);
    vars := setReinitStateSelect(reqns, vars);

    // handle alias equations
    (vars, globalKnownVars, extVars, aliasVars, eqns, reqns, ieqns) := handleAliasEquations(aliaseqns, vars, globalKnownVars, extVars, aliasVars, eqns, reqns, ieqns);
    (ieqns, eqns, reqns, extAliasVars, globalKnownVars, extVars) := getExternalObjectAlias(ieqns, eqns, reqns, globalKnownVars, extVars);
    aliasVars := BackendVariable.addVariables(extAliasVars,aliasVars);

    (globalKnownVarLst, eqns, reqns, ieqns) := patchRecordBindings(varlst, extvarlst, globalKnownVarLst, eqns, reqns, ieqns);

    vars_1 := detectImplicitDiscrete(vars, globalKnownVars, eqns); // ieqns don't need to be searched because they can't contain when equations
    eqnarr := BackendEquation.listEquation(eqns);
    reqnarr := BackendEquation.listEquation(reqns);
    ieqnarr := BackendEquation.listEquation(ieqns);
    einfo := BackendDAE.EVENT_INFO(timeEvents, ZeroCrossings.new(), ZeroCrossings.new(), ZeroCrossings.new(), 0);
    symjacs := {(NONE(), ({}, {}, ({}, {}), -1), {}, ({}, {}, ({}, {}), -1)),
                (NONE(), ({}, {}, ({}, {}), -1), {}, ({}, {}, ({}, {}), -1)),
                (NONE(), ({}, {}, ({}, {}), -1), {}, ({}, {}, ({}, {}), -1)),
                (NONE(), ({}, {}, ({}, {}), -1), {}, ({}, {}, ({}, {}), -1))};
    syst := BackendDAEUtil.createEqSystem(vars_1, eqnarr, {}, BackendDAE.UNKNOWN_PARTITION(), reqnarr);
    outBackendDAE := BackendDAE.DAE(syst::{},
                                    BackendDAE.SHARED(globalKnownVars,
                                                      localKnownVars,
                                                      extVars,
                                                      aliasVars,
                                                      ieqnarr,
                                                      BackendEquation.emptyEqns(),
                                                      constrs,
                                                      clsAttrs,
                                                      functionTree,
                                                      einfo,
                                                      BackendDAE.SIMULATION(),
                                                      symjacs,inExtraInfo,
                                                      BackendDAEUtil.emptyPartitionsInfo(),
                                                      BackendDAE.emptyDAEModeData,
                                                      NONE(),
                                                      NONE(),
                                                      {}
                                                      ));
    BackendDAEUtil.checkBackendDAEWithErrorMsg(outBackendDAE);
    BackendDAEUtil.checkAdjacencyMatrixSolvability(syst, functionTree,BackendDAEUtil.isInitializationDAE(outBackendDAE.shared));
    if Flags.isSet(Flags.DUMP_BACKENDDAE_INFO) then
      Error.addSourceMessage(Error.BACKENDDAEINFO_LOWER,{
      String(BackendEquation.equationArraySize(syst.orderedEqs)),
      String(BackendVariable.varsSize(syst.orderedVars))},
      Absyn.dummyInfo);
    end if;
    execStat("Generate backend data structure");
    return;
  else
    setGlobalRoot(Global.stackoverFlowIndex, NONE());
    ErrorExt.rollbackNumCheckpoints(ErrorExt.getNumCheckpoints()-numCheckpoints);
    Error.addInternalError(StackOverflow.errorPrefix() + " in "+getInstanceName()+"...\n"+stringDelimitList(StackOverflow.readableStacktraceMessages(), "\n"), sourceInfo());
    /* Do not fail or we can loop too much */
    StackOverflow.clearStacktraceMessages();
  end try annotation(__OpenModelica_stackOverflowCheckpoint=true);
  fail();
end lower;

protected type Functiontuple = tuple<Option<AvlTreePathFunction.Tree>,list<DAE.InlineType>>;

protected type ArrayBindingList = list<tuple<list<Integer>,DAE.Exp>>;

function printArrayBindingList
  input ArrayBindingList arrayBindingList;
  output String str = "";
protected
  list<Integer> subscriptLst;
  DAE.Exp bindingExp;
algorithm
  for tpl in arrayBindingList loop
    (subscriptLst, bindingExp) := tpl;
    str := str + "[";
    for subscript in subscriptLst loop
      str := str + intString(subscript) + " ";
    end for;
    str := str + "]";
    str := str + " : " + ExpressionDump.dumpExpStr(bindingExp, 0);
  end for;
end printArrayBindingList;

public function patchRecordBindings
  "Propagate record bindings from attributes to their parent record types in all crefs of all equations O(n) (?)
  For ticket #9036."
  input list<BackendDAE.Var> varlst;
  input list<BackendDAE.Var> extvarlst;
  input output list<BackendDAE.Var> globalKnownVarLst;
  input output list<BackendDAE.Equation> eqns;
  input output list<BackendDAE.Equation> reqns;
  input output list<BackendDAE.Equation> ieqns;
protected
  UnorderedMap<DAE.ComponentRef, DAE.Type> map;
  UnorderedMap<DAE.ComponentRef, ArrayBindingList> arrayMap;
  Boolean debug = false;
algorithm
  // 1. Collect all possible record types from equations and globalKnownVars
  // (the frontend does not keep correct types at the variables so they have to be grabbed from eqns beforehand
  // I don't like it but thats how it is).
  map := UnorderedMap.new<DAE.Type>(ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual);
  collectRecordTypesVarLst(map, globalKnownVarLst);
  eqns  := List.map(eqns, function collectRecordTypesEqn(map = map));
  reqns := List.map(reqns, function collectRecordTypesEqn(map = map));
  ieqns := List.map(ieqns, function collectRecordTypesEqn(map = map));

  // 2. Collect bindings from variables and update in types
  arrayMap := UnorderedMap.new<ArrayBindingList>(ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual);

  List.apply(varlst, function collectRecordElementBindings(map = map, arrayMap = arrayMap));
  List.apply(globalKnownVarLst, function collectRecordElementBindings(map = map, arrayMap = arrayMap));
  List.apply(extvarlst, function collectRecordElementBindings(map = map, arrayMap = arrayMap));

  map := collapseArrayBindings(arrayMap, map);

  if (debug) then
    print("patchRecordBindings arrayMap:\n");
    print(UnorderedMap.toString(arrayMap, ComponentReferenceBasics.printComponentRefStr, printArrayBindingList) + "\n");
    print("\npatchRecordBindings map\n");
    print(UnorderedMap.toString(map, ComponentReferenceBasics.printComponentRefStr, TypesDump.printTypeStr) + "\n\n");
  end if;

  // 3. Replace the types in equations and globalKnownVars
  globalKnownVarLst := updateRecordTypesVarLst(map, globalKnownVarLst);
  eqns  := List.map(eqns, function updateRecordTypesEqn(map = map));
  reqns := List.map(reqns, function updateRecordTypesEqn(map = map));
  ieqns := List.map(ieqns, function updateRecordTypesEqn(map = map));
end patchRecordBindings;

protected function collectRecordElementBindings
  input BackendDAE.Var var;
  input UnorderedMap<DAE.ComponentRef, DAE.Type> map;
  input UnorderedMap<DAE.ComponentRef, ArrayBindingList> arrayMap;
protected
  DAE.ComponentRef rec_cref;
  Boolean is_rec;
algorithm
  (rec_cref, is_rec) := ComponentReference.crefGetFirstRec(var.varName);
  () := match var.bindExp
    local
      DAE.Exp binding;
      DAE.Type ty;

      DAE.ComponentRef arrayCref;
      ArrayBindingList arrayBindingExpList;
      list<DAE.Subscript> subscriptLst;
      list<Integer> intSubLst;

    case SOME(binding) guard(is_rec and UnorderedMap.contains(rec_cref, map) and Expression.isConst(binding)) algorithm

      // model subscripts do not make an array binding, e.g. cell[1].r.n
      arrayCref := ComponentReference.crefStripSubsExceptModelSubs(var.varName);
      if not ComponentReferenceBasics.crefEqual(arrayCref, var.varName) then
        arrayBindingExpList := UnorderedMap.getOrDefault(arrayCref, arrayMap, {});

        subscriptLst := List.stripN(ComponentReferenceBasics.crefSubs(var.varName),
          listLength(ComponentReferenceBasics.crefSubs(arrayCref)));
        intSubLst := list(match subscript
          local
            Integer i;
          case DAE.INDEX(DAE.ICONST(i)) then i;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because index not integer."});
          then fail();
          end match for subscript in subscriptLst);
        UnorderedMap.add(arrayCref, (intSubLst, binding)::arrayBindingExpList, arrayMap);
      else

        ty := match UnorderedMap.getSafe(rec_cref, map, sourceInfo())
          case ty as DAE.T_COMPLEX() algorithm
            ty.varLst := list(updateConstantRecordElementBinding(v, binding, ComponentReferenceBasics.crefLastIdent(var.varName)) for v in ty.varLst);
          then ty;
          else algorithm
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the type is not T_COMPLEX."});
          then fail();
        end match;
        UnorderedMap.add(rec_cref, ty, map);
      end if;
    then ();
    else ();
  end match;
end collectRecordElementBindings;

function updateConstantRecordElementBinding
  input output DAE.Var var;
  input DAE.Exp binding;
  input String name;
protected
  DAE.Const const;
algorithm
  if DAEUtil.isConstVar(var) and var.name == name then
    const := if Expression.isConst(binding) then DAE.C_CONST() else DAE.C_VAR();
    var.binding := DAE.EQBOUND(binding, const, DAE.BINDING_FROM_DEFAULT_VALUE());
  end if;
end updateConstantRecordElementBinding;

protected function collectRecordTypesVarLst
  input UnorderedMap<DAE.ComponentRef, DAE.Type> map;
  input list<BackendDAE.Var> varLst;
algorithm
  for var in varLst loop
    collectRecordTypesVar(map, var);
  end for;
end collectRecordTypesVarLst;

protected function collectRecordTypesVar
  "Collect record types from variable binding.
   Add record tpye to map."
  input UnorderedMap<DAE.ComponentRef, DAE.Type> map;
  input BackendDAE.Var var;
algorithm
  () := match var.bindExp
    local
      DAE.Exp exp;
    case SOME(exp) algorithm
      Expression.traverseExpTopDown(exp, collectRecordTypesExp, map);
      then();
    else();
  end match;
end collectRecordTypesVar;

protected function collectRecordTypesEqn
  input output BackendDAE.Equation eqn;
  input UnorderedMap<DAE.ComponentRef, DAE.Type> map;
algorithm
  (eqn, _) := BackendEquation.traverseExpsOfEquation(eqn, function Expression.traverseExpTopDown(func=collectRecordTypesExp), map);
end collectRecordTypesEqn;

protected function collectRecordTypesExp
  "Collect all crefs with record type and at least one constant record component.
   Add them to map."
  input output DAE.Exp exp;
  output Boolean cont;
  input output UnorderedMap<DAE.ComponentRef, DAE.Type> map;
algorithm
  cont := match exp
    local
      DAE.ComponentRef cref;
    case DAE.CREF(componentRef = cref) guard(Types.isRecord(exp.ty) and Types.recordHasConstVar(exp.ty)) algorithm
      UnorderedMap.add(cref, exp.ty, map);
    then false;
    else true;
  end match;
end collectRecordTypesExp;

protected function updateRecordTypesEqn
  input output BackendDAE.Equation eqn;
  input UnorderedMap<DAE.ComponentRef, DAE.Type> map;
algorithm
  (eqn, _) := BackendEquation.traverseExpsOfEquation(eqn, function Expression.traverseExpTopDown(func=updateRecordTypesExp), map);
end updateRecordTypesEqn;

protected function updateRecordTypesExp
  input output DAE.Exp exp;
  output Boolean cont;
  input output UnorderedMap<DAE.ComponentRef, DAE.Type> map;
algorithm
  (exp, cont) := match exp
    local
      DAE.ComponentRef cref;
    case DAE.CREF(componentRef = cref) guard(UnorderedMap.contains(cref, map)) algorithm
      exp.ty := UnorderedMap.getSafe(cref, map, sourceInfo());
    then (exp, false);
    else (exp, true);
  end match;
end updateRecordTypesExp;

protected function compareArrayBindingExp
  input tuple<list<Integer>,DAE.Exp> inElement1;
  input tuple<list<Integer>,DAE.Exp> inElement2;
  output Boolean inRes=false "True if left element is smaller or equal";
protected
  list<Integer> indiceLstElem1, indiceLstElem2;
  list<Integer> rest_e2;
  Integer e2;
algorithm
  (indiceLstElem1, _) := inElement1;
  (indiceLstElem2, _) := inElement2;

  if listLength(indiceLstElem1) <> listLength(indiceLstElem2) then
    Error.addInternalError(getInstanceName() + " failed because lists have different lengths.", sourceInfo());
    fail();
  end if;

  rest_e2 := indiceLstElem2;
  for e1 in indiceLstElem1 loop
    e2 :: rest_e2 := rest_e2;
    if e1 < e2 then
      inRes := true;
      return;
    elseif e1 > e2 then
      inRes := false;
      return;
    end if;
  end for;

  // Lists are equal
  inRes := true;
  return;
end compareArrayBindingExp;

protected function collapseArrayBindings
  input UnorderedMap<DAE.ComponentRef, ArrayBindingList> arrayMap;
  input output UnorderedMap<DAE.ComponentRef, DAE.Type> map;
protected
  DAE.ComponentRef cref;
  DAE.ComponentRef rec_cref;
  ArrayBindingList arrayBindingExpList;
  list<Integer> subscriptLst = {};
  DAE.Exp binding;
  DAE.Exp scalarBinding;
  list<DAE.Exp> expLst;
  DAE.Type ty;
  list<DAE.Dimension> dims;
  Integer firstDim;
algorithm
  for pair in UnorderedMap.toList(arrayMap) loop
    (cref, arrayBindingExpList) := pair;
    arrayBindingExpList := List.sort(arrayBindingExpList, compareArrayBindingExp);

    expLst := {};
    for scalBind in arrayBindingExpList loop
      (subscriptLst, scalarBinding) := scalBind;
      expLst := scalarBinding :: expLst;
    end for;

    binding := match listLength(subscriptLst)
      local
        list<list<DAE.Exp>> matLst;
      case 1 then DAE.ARRAY(ComponentReference.crefTypeFull(cref), true, expLst);
      case 2 algorithm
        dims := TypesDump.getDimensions(ComponentReference.crefLastType(cref));
        firstDim := match listHead(dims)
          case DAE.DIM_INTEGER(firstDim) then firstDim;
        end match;
        try
          matLst := List.splitEqualParts(expLst, firstDim);
        else
          Error.addInternalError(getInstanceName() + " failed to reshape matrix.", sourceInfo());
          fail();
        end try;
      then DAE.MATRIX(ComponentReference.crefTypeFull(cref), firstDim, matLst);
      else algorithm
        Error.addInternalError(getInstanceName() + "failed. Array of dimension greater 2 not yet supported. Open a ticket about it.", sourceInfo());
        then fail();
    end match;

    // Update binding in map
    (rec_cref, true) := ComponentReference.crefGetFirstRec(cref);
    ty := match UnorderedMap.getSafe(rec_cref, map, sourceInfo())
      case ty as DAE.T_COMPLEX() algorithm
        ty.varLst := list(updateConstantRecordElementBinding(v, binding, ComponentReferenceBasics.crefLastIdent(cref)) for v in ty.varLst);
      then ty;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the type is not T_COMPLEX."});
      then fail();
    end match;
    UnorderedMap.add(rec_cref, ty, map);
  end for;
end collapseArrayBindings;

protected function updateRecordTypesVarLst
  input UnorderedMap<DAE.ComponentRef, DAE.Type> map;
  input output list<BackendDAE.Var> varLst;
algorithm
  varLst := list(match var.bindExp
      local
        DAE.Exp exp;
      case SOME(exp) algorithm
        (exp, _) := Expression.traverseExpTopDown(exp, updateRecordTypesExp, map);
        var.bindExp := SOME(exp);
        then(var);
      else(var);
    end match
  for var in varLst);
end updateRecordTypesVarLst;

protected function getExternalObjectAlias "Checks equations if there is an alias equation for external objects.
If yes, assign alias var, replace equations, remove alias equation.
author: waurich TUD 2016-10"
  input list<BackendDAE.Equation> inInitEqs;
  input list<BackendDAE.Equation> inEqs;
  input list<BackendDAE.Equation> inRemEqs;
  input BackendDAE.Variables globalVarsIn;
  input BackendDAE.Variables extVars;
  output list<BackendDAE.Equation> oInitEqs;
  output list<BackendDAE.Equation> oEqs;
  output list<BackendDAE.Equation> oRemEqs;
  output BackendDAE.Variables extAliasVars;
  output BackendDAE.Variables globalVarsOut;
  output BackendDAE.Variables extVarsOut;
protected
  list<DAE.ComponentRef> extCrefs;
  list<BackendDAE.Equation> aliasEqs;
  list<BackendDAE.Var> aliasVarLst;
  BackendVarTransform.VariableReplacements repl;
algorithm
  //get the crefs of the external vars
  extCrefs := BackendVariable.getAllCrefFromVariables(extVars);

  // get alias equations for external objects
  (oEqs,aliasEqs) := List.fold1(inEqs,getExternalObjectAlias2,extCrefs,({},{}));
  (oInitEqs,aliasEqs) := List.fold1(inInitEqs,getExternalObjectAlias2,extCrefs,({},aliasEqs));
  (oRemEqs,aliasEqs) := List.fold1(inRemEqs,getExternalObjectAlias2,extCrefs,({},aliasEqs));

  if (not listEmpty(aliasEqs)) then
    Error.addCompilerWarning("Alias equations of external objects are not Modelica compliant as in:\n    "+stringDelimitList(List.map(aliasEqs,BackendDump.equationString),"\n    ")+"\n");
  end if;

  //assign aliasVariables and set new binding
  repl := BackendVarTransform.emptyReplacements();
  (aliasVarLst,repl) := List.fold1(aliasEqs,getExternalObjectAlias3,extVars,({},repl));
  extAliasVars := BackendVariable.listVar1(aliasVarLst);

  //remove alias from extVarArray
  extVarsOut := BackendVariable.deleteVars(extAliasVars,extVars);
  extVarsOut := removeExtAliasBinding(extVarsOut,repl);

  //replace in equations
  (oEqs,_) := BackendVarTransform.replaceEquations(oEqs,repl,NONE());
  (oInitEqs,_) := BackendVarTransform.replaceEquations(oInitEqs,repl,NONE());
  (oRemEqs,_) := BackendVarTransform.replaceEquations(oRemEqs,repl,NONE());
  (globalVarsOut, _) := BackendVariable.traverseBackendDAEVarsWithUpdate(globalVarsIn, BackendVarTransform.replaceVarTraverser, repl);

  oEqs := listReverse(oEqs);
  oInitEqs := listReverse(oInitEqs);
  oRemEqs := listReverse(oRemEqs);
end getExternalObjectAlias;


protected function removeExtAliasBinding "Removes the binding of an external variable if the binding cref ist already detected as an alias variable.
author: Waurich TUD 2020-05"
  input BackendDAE.Variables extVarsIn;
  input BackendVarTransform.VariableReplacements repl;
  output BackendDAE.Variables extVarsOut;
protected
  list<BackendDAE.Var> varLst,extVarLst;
  DAE.ComponentRef cref;
algorithm
  varLst := BackendVariable.varList(extVarsIn);
  extVarLst := {};
  for var in varLst loop
    var := match var
      case BackendDAE.VAR(bindExp = SOME(DAE.CREF(componentRef=cref)))
      algorithm
        if BackendVarTransform.hasReplacement(repl,cref) then
    var.bindExp := NONE();
  end if;
        then var;
      else var;
    end match;
    extVarLst := var::extVarLst;
  end for;
  extVarsOut := BackendVariable.listVar(extVarLst);
end removeExtAliasBinding;

protected function getExternalObjectAlias3 "Gets the alias var and sim var for the given alias equation and adds a replacement rule"
  input BackendDAE.Equation eqIn;
  input BackendDAE.Variables extVars;
  input tuple<list<BackendDAE.Var>,BackendVarTransform.VariableReplacements> tplIn;
  output tuple<list<BackendDAE.Var>,BackendVarTransform.VariableReplacements> tplOut;
protected
  BackendDAE.Equation eq;
  list<DAE.ComponentRef> crefs_lhs, crefs_rhs;
  list<BackendDAE.Var> extAliasVars;
  BackendVarTransform.VariableReplacements repl;
algorithm
  (extAliasVars,repl) := tplIn;
  ({eq},_) := BackendVarTransform.replaceEquations({eqIn},repl,NONE());
  try
    //get alias and sim var
    (crefs_lhs, crefs_rhs) := BackendEquation.equationCrefsSolved(eq);
    // check if there are arrays involved and expand them if needed
    (extAliasVars,repl) := match (crefs_lhs, crefs_rhs)
      local
        DAE.ComponentRef lhs, rhs;
      case ({lhs}, {rhs}) algorithm
        // no arrays, but crefs might be arrays to expand
        crefs_lhs := ComponentReference.expandCref(lhs, true);
        crefs_rhs := ComponentReference.expandCref(rhs, true);
        (extAliasVars, repl) := addExternalObjectReplacementRules(crefs_lhs, crefs_rhs, extVars, extAliasVars, repl);
      then (extAliasVars,repl);
      case ({lhs}, _) algorithm
        // only expand lhs
        crefs_lhs := ComponentReference.expandCref(lhs, true);
        (extAliasVars, repl) := addExternalObjectReplacementRules(crefs_lhs, crefs_rhs, extVars, extAliasVars, repl);
      then (extAliasVars,repl);
      case (_, {rhs}) algorithm
        // only expand rhs
        crefs_rhs := ComponentReference.expandCref(rhs, true);
        (extAliasVars, repl) := addExternalObjectReplacementRules(crefs_lhs, crefs_rhs, extVars, extAliasVars, repl);
      then (extAliasVars,repl);
      else algorithm
        // expand nothing
        (extAliasVars, repl) := addExternalObjectReplacementRules(crefs_lhs, crefs_rhs, extVars, extAliasVars, repl);
      then (extAliasVars,repl);
    end match;
    tplOut := (extAliasVars,repl);
  else
    Error.addInternalError(getInstanceName() + " failed for " + BackendDump.equationString(eqIn), sourceInfo());
    tplOut := tplIn;
  end try;
end getExternalObjectAlias3;

function addExternalObjectReplacementRules
  "add multiple external object replacement rules"
  input list<DAE.ComponentRef> crefs_lhs;
  input list<DAE.ComponentRef> crefs_rhs;
  input BackendDAE.Variables extVars;
  input output list<BackendDAE.Var> extAliasVars;
  input output BackendVarTransform.VariableReplacements repl;
protected
  DAE.ComponentRef lhs, rhs;
  BackendDAE.Var v1, v2, simVar, aliasVar;
algorithm
  if listLength(crefs_lhs) == listLength(crefs_rhs) then
    for tpl in List.zip(crefs_lhs, crefs_rhs) loop
      (lhs, rhs) := tpl;
      ({v1}, _) := BackendVariable.getVar(lhs, extVars);
      ({v2}, _) := BackendVariable.getVar(rhs, extVars);
      (simVar,aliasVar) := chooseExternalAlias(v1,v2);
      extAliasVars := aliasVar::extAliasVars;
      repl := BackendVarTransform.addReplacement(repl, BackendVariable.varCref(aliasVar), Expression.crefExp(BackendVariable.varCref(simVar)), NONE());
    end for;
  else
    fail();
  end if;
end addExternalObjectReplacementRules;

protected function chooseExternalAlias "Chooses a alias variable depending on which variable has a binding
author: waurich TUD 2016-10"
  input BackendDAE.Var var1;
  input BackendDAE.Var var2;
  output BackendDAE.Var simVar;
  output BackendDAE.Var aliasVar;
algorithm
  if BackendVariable.varHasBindExp(var1) and not BackendVariable.varHasBindExp(var2)then
    simVar := var1;
    aliasVar := BackendVariable.setBindExp(var2, SOME(Expression.crefExp(BackendVariable.varCref(simVar))));
  elseif BackendVariable.varHasBindExp(var2) and not BackendVariable.varHasBindExp(var1)then
    simVar := var2;
    aliasVar := BackendVariable.setBindExp(var1, SOME(Expression.crefExp(BackendVariable.varCref(simVar))));
  elseif BackendVariable.varHasBindExp(var2) and BackendVariable.varHasBindExp(var1) then
    if Expression.isCall(BackendVariable.varBindExp(var1)) then
      simVar := var1;
      aliasVar := BackendVariable.setBindExp(var2, SOME(Expression.crefExp(BackendVariable.varCref(simVar))));
    else
      simVar := var2;
      aliasVar := BackendVariable.setBindExp(var1, SOME(Expression.crefExp(BackendVariable.varCref(simVar))));
    end if;
  else
    simVar := var1;
    aliasVar := BackendVariable.setBindExp(var2, SOME(Expression.crefExp(BackendVariable.varCref(simVar))));
  end if;
end chooseExternalAlias;

protected function getExternalObjectAlias2 "Traverser for equations to check if an external alias assignment can be made
author: waurich TUD 2016-10"
  input BackendDAE.Equation eqIn;
  input list<DAE.ComponentRef> extCrefs;
  input tuple<list<BackendDAE.Equation>, list<BackendDAE.Equation>> eqTplIn; //nonAlias and aliasEqs
  output tuple<list<BackendDAE.Equation>, list<BackendDAE.Equation>> eqTplOut;
algorithm
  eqTplOut := matchcontinue(eqIn, eqTplIn)
    local
      list<BackendDAE.Equation> noAliasEqs, aliasEqs;
      DAE.ComponentRef cr1,cr2;
      DAE.Exp left, right;
  case(BackendDAE.COMPLEX_EQUATION(left = DAE.CREF(componentRef=cr1), right = DAE.CREF(componentRef=cr2)), (noAliasEqs,aliasEqs))
    algorithm
      true := List.exist1(extCrefs,ComponentReferenceBasics.crefEqual,cr1) and List.exist1(extCrefs,ComponentReferenceBasics.crefEqual,cr2);
     then (noAliasEqs,eqIn::aliasEqs);

  case(BackendDAE.EQUATION(exp = DAE.CREF(componentRef = cr1, ty = DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ())),
                           scalar = DAE.CREF(componentRef = cr2, ty = DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ()))), (noAliasEqs,aliasEqs))
    algorithm
      true := List.exist1(extCrefs,ComponentReferenceBasics.crefEqual,cr1) and List.exist1(extCrefs,ComponentReferenceBasics.crefEqual,cr2);
     then (noAliasEqs,eqIn::aliasEqs);

  // Cases for array equations (cref = arr), (cref = cref), (arr = cref)
  case(BackendDAE.ARRAY_EQUATION(_,
                                 DAE.CREF(ty = DAE.T_ARRAY(ty = DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ()) )),
                                 DAE.ARRAY()), (noAliasEqs,aliasEqs))
    then (noAliasEqs,eqIn::aliasEqs);

  case(BackendDAE.ARRAY_EQUATION(_,
                                 DAE.CREF(ty = DAE.T_ARRAY(ty = DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ()) )),
                                 DAE.CREF(ty = DAE.T_ARRAY(ty = DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ()) ))), _)
    then fail();

  case(BackendDAE.ARRAY_EQUATION(_,
                                 DAE.ARRAY(),
                                 DAE.CREF(ty = DAE.T_ARRAY(ty = DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ()) ))), _)
    then fail();

  // Case (arr = arr) ?

  else
    algorithm
      (noAliasEqs,aliasEqs) := eqTplIn;
    then (eqIn::noAliasEqs,aliasEqs);
  end matchcontinue;
end getExternalObjectAlias2;

protected function lower2
  input list<DAE.Element> inElements;
  input AvlTreePathFunction.Tree inFunctions;
  input HashTableExpToExp.HashTable inInlineHT "Workaround to speed up inlining of array parameters.";
  input list<BackendDAE.Var> inVars = {};
  input list<BackendDAE.Var> inGlobalKnownVars = {};
  input list<BackendDAE.Var> inExVars = {};
  input list<BackendDAE.Equation> inEqns = {};
  input list<BackendDAE.Equation> inREqns = {};
  input list<BackendDAE.Equation> inIEqns = {};
  input list<DAE.Constraint> inConstraints = {};
  input list<DAE.ClassAttributes> inClassAttributes = {};
  input list<DAE.Element> inAliasEqns = {};
  output list<BackendDAE.Var> outVars = inVars "Time dependent variables.";
  output list<BackendDAE.Var> outGlobalKnownVars = inGlobalKnownVars "Time independent variables.";
  output list<BackendDAE.Var> outExVars = inExVars "External variables.";
  output list<BackendDAE.Equation> outEqns  = inEqns "Dynamic equations/algorithms.";
  output list<BackendDAE.Equation> outREqns = inREqns "Algebraic equations.";
  output list<BackendDAE.Equation> outIEqns = inIEqns "Initial equations.";
  output list<DAE.Constraint> outConstraints = inConstraints;
  output list<DAE.ClassAttributes> outClassAttributes = inClassAttributes;
  output list<DAE.Element> outAliasEqns = inAliasEqns "List with all EqualityEquations.";
  output HashTableExpToExp.HashTable outInlineHT = inInlineHT;
protected
  Absyn.Path path;
  DAE.ElementSource src;
  list<DAE.Element> dae_elts;
  DAE.ClassAttributes class_attrs;
  DAE.Constraint constraints;
  DAE.Element el;
  BackendDAE.EquationAttributes eq_attrs;
  Integer whenClkCnt = 1;
  DAE.Exp e;
  list<BackendDAE.Equation> eqns, reqns;
algorithm
  for el in inElements loop
    () := match el
      // variables
      case DAE.VAR()
        algorithm
          (outVars, outGlobalKnownVars, outExVars, outEqns, outREqns, outInlineHT) :=
            lowerVar(el, inFunctions, outVars, outGlobalKnownVars, outExVars, outEqns, outREqns, outInlineHT);
        then
          ();

      // scalar equations
      case DAE.EQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, false);
        then
          ();

      // initial equations
      case DAE.INITIALEQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, true);
        then
          ();

      // effort variable equality equations, separated to generate alias // variables
      case DAE.EQUEQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, false);
        then
          ();

      // a solved equation
      case DAE.DEFINE()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, false);
        then
          ();

      // a initial solved equation
      case DAE.INITIALDEFINE()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, true);
        then
          ();

      // complex equations
      case DAE.COMPLEX_EQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, false);
        then
          ();

      // complex initial equations
      case DAE.INITIAL_COMPLEX_EQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, true);
        then
          ();

      // array equations
      case DAE.ARRAY_EQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, false);
        then
          ();

      // for equation
      case DAE.FOR_EQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, false);
        then
          ();

      // for equation
      case DAE.INITIAL_FOR_EQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, true);
        then
          ();

      // initial array equations
      case DAE.INITIAL_ARRAY_EQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, true);
        then
          ();

      // when equations
      case DAE.WHEN_EQUATION(condition = e, equations = dae_elts)
        algorithm
          if Config.synchronousFeaturesAllowed() and Types.isClockOrSubTypeClock(Expression.typeof(e)) then

            (outEqns, outVars, eq_attrs) := createWhenClock(whenClkCnt, e, outEqns, outVars);
            whenClkCnt := whenClkCnt + 1;

            ( outVars, outGlobalKnownVars, outExVars, eqns, reqns, outIEqns, outConstraints, outClassAttributes,
              outAliasEqns, outInlineHT ) :=
                  lower2( dae_elts, inFunctions, outInlineHT, outVars, outGlobalKnownVars, outExVars, {}, {}, outIEqns,
                          outConstraints, outClassAttributes, outAliasEqns );

            outEqns := listAppend(List.map1(eqns, BackendEquation.setEquationAttributes, eq_attrs), outEqns);
            outREqns := listAppend(List.map1(reqns, BackendEquation.setEquationAttributes, eq_attrs), outREqns);
          else
            (eqns, reqns, outVars) := lowerWhenEqn(el, inFunctions, {}, {}, outVars);
            reqns := listAppend(lowerWhenEqnStmts(el), List.filterOnTrue(reqns, hasWhenOperators));
            outEqns := listAppend(outEqns, eqns) annotation(__OpenModelica_DisableListAppendWarning=true);
            outREqns := listAppend(outREqns, reqns) annotation(__OpenModelica_DisableListAppendWarning=true);
          end if;
        then
          ();

      // if equation
      case DAE.IF_EQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, false);
        then
          ();

      // initial if equation
      case DAE.INITIAL_IF_EQUATION()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerEqn(el, inFunctions, outEqns, outREqns, outIEqns, true);
        then
          ();

      // algorithm
      case DAE.ALGORITHM()
        algorithm
          (outEqns, outREqns, outIEqns) :=
            lowerAlgorithm(el, inFunctions, outEqns, outREqns, outIEqns, DAE.EXPAND(), false);
        then
          ();

      // initial algorithm
      case DAE.INITIALALGORITHM()
        algorithm
          (outEqns, outREqns, outIEqns) :=
            lowerAlgorithm(el, inFunctions, outEqns, outREqns, outIEqns, DAE.EXPAND(), true);
        then
          ();

      // flat class / COMP
      case DAE.COMP(dAElist = dae_elts)
        algorithm
          (outVars, outGlobalKnownVars, outExVars, outEqns, outREqns, outIEqns, outConstraints,
           outClassAttributes, outAliasEqns, outInlineHT)
          := lower2(listReverse(dae_elts), inFunctions, outInlineHT, outVars,
            outGlobalKnownVars, outExVars, outEqns, outREqns, outIEqns, outConstraints,
            outClassAttributes, outAliasEqns);
        then
          ();

      // assert in equation section is converted to ALGORITHM
      case DAE.ASSERT()
        algorithm
          (outEqns, outREqns, outIEqns) :=
           lowerAlgorithm(el, inFunctions, outEqns, outREqns, outIEqns, DAE.NOT_EXPAND(), false);
        then
          ();

      case DAE.INITIAL_ASSERT()
        algorithm
          (outEqns, outREqns, outIEqns) :=
           lowerAlgorithm(el, inFunctions, outEqns, outREqns, outIEqns, DAE.NOT_EXPAND(), true);
        then
          ();

      // terminate in equation section is converted to ALGORITHM
      case DAE.TERMINATE()
        algorithm
          (outEqns, outREqns, outIEqns) :=
           lowerAlgorithm(el, inFunctions, outEqns, outREqns, outIEqns, DAE.NOT_EXPAND(), false);
        then
          ();

      case DAE.INITIAL_TERMINATE()
        algorithm
          (outEqns, outREqns, outIEqns) := lowerAlgorithm(el, inFunctions, outEqns, outREqns, outIEqns, DAE.NOT_EXPAND(), true);
        then
          ();

      case DAE.NORETCALL()
        algorithm
          (outEqns, outREqns, outIEqns) :=
           lowerAlgorithm(el, inFunctions, outEqns, outREqns, outIEqns, DAE.NOT_EXPAND(), false);
        then
          ();

      // assert in equation section is converted to ALGORITHM
      case DAE.INITIAL_NORETCALL()
        algorithm
          (outEqns, outREqns, outIEqns) :=
           lowerAlgorithm(el, inFunctions, outEqns, outREqns, outIEqns, DAE.NOT_EXPAND(), true);
        then
          ();

      // constraint (Optimica). Just pass the constraints for now. Should
      // anything more be done here?
      case DAE.CONSTRAINT(constraints = constraints)
        algorithm
          outConstraints := constraints :: outConstraints;
        then
          ();

      case DAE.CLASS_ATTRIBUTES(classAttrs = class_attrs)
        algorithm
          outClassAttributes := class_attrs :: outClassAttributes;
        then
          ();

      else
        algorithm
          true := Flags.isSet(Flags.FAILTRACE);
          Debug.traceln(getInstanceName() + " failed on: " + DAEDump.dumpElementsStr({el}));
        then
          fail();
    end match;
  end for;
end lower2;

// =============================================================================
// section for processing builtin expressions
//
// Insert a unique index (starting with 1) before the first arguments of some
// builtin calls. Equal calls will get the same index.
//   - delay(expr, delayTime, delayMax)
//       => delay(index, expr, delayTime, delayMax)
//   - sample(start, interval)
//       => sample(index, start, interval)
// =============================================================================

protected function processBuiltinExpressions "author: lochel
  Assign some builtin calls with a unique id argument."
  input DAE.DAElist inDAE;
  input AvlTreePathFunction.Tree functionTree;
  output DAE.DAElist outDAE;
  output AvlTreePathFunction.Tree outTree;
  output list<BackendDAE.TimeEvent> outTimeEvents;
protected
  UnorderedMap<DAE.Exp, Integer> ht;
  list<DAE.Element> elements;
  BuiltinArg arg;
algorithm
  ht := UnorderedMap.new<Integer>(ExpressionBasics.hashExp, ExpressionBasics.expEqual);
  (elements, arg) := List.mapFold(inDAE.elementLst, processBuiltinElement, (ht, 0, 0, 0, {}));
  outDAE := DAE.DAE(elements);
  (_, outTree, (_, _, _, _, outTimeEvents)) := DAEUtil.traverseDAE(DAE.emptyDae, functionTree,
    function BackendDAEUtil.traverseExpWithIterators(iters = {}, func = transformBuiltinExpression), arg);
end processBuiltinExpressions;

protected type BuiltinArg = tuple<UnorderedMap<DAE.Exp, Integer>, Integer /*iDelay*/, Integer /*iSample*/, Integer /*iSpatial*/, list<BackendDAE.TimeEvent>>;

protected function processBuiltinElement
  input output DAE.Element element;
  input output BuiltinArg arg;
protected
  list<DAE.Element> elements;
  list<DAE.Statement> stmts;
algorithm
  element := match element
    case DAE.COMP()
      algorithm
        (elements, arg) := List.mapFold(element.dAElist, processBuiltinElement, arg);
        element.dAElist := elements;
      then element;

    case DAE.ALGORITHM(algorithm_ = DAE.ALGORITHM_STMTS(stmts))
      algorithm
        (stmts, arg) := BackendDAEUtil.traverseStmtsWithIterators(stmts, {}, transformBuiltinExpression, arg);
        element.algorithm_ := DAE.ALGORITHM_STMTS(stmts);
      then element;

    case DAE.INITIALALGORITHM(algorithm_ = DAE.ALGORITHM_STMTS(stmts))
      algorithm
        (stmts, arg) := BackendDAEUtil.traverseStmtsWithIterators(stmts, {}, transformBuiltinExpression, arg);
        element.algorithm_ := DAE.ALGORITHM_STMTS(stmts);
      then element;

    else
      algorithm
        ({element}, arg) := DAEUtil.traverseDAEElementList({element},
          function BackendDAEUtil.traverseExpWithIterators(iters = {}, func = transformBuiltinExpression), arg);
      then element;
  end match;
end processBuiltinElement;

protected function transformBuiltinExpression "author: lochel
  Helper for processBuiltinExpressions. A delay call that depends on the
  iterators of enclosing reductions or for-loops gets one buffer per iteration."
  input output DAE.Exp exp;
  input list<DAE.ReductionIterator> iters;
  output Boolean cont = false;
  input output BuiltinArg arg;
protected
  Absyn.Path path;
  list<DAE.Exp> es;
  DAE.CallAttributes attr;
  UnorderedMap<DAE.Exp, Integer> ht;
  Integer iDelay, iSample, iSpatial, index, n;
  list<BackendDAE.TimeEvent> timeEvents;
  DAE.Exp start, interval, index_exp;
algorithm
  (exp, cont, arg) := match exp
    case DAE.CALL(path = path as Absyn.IDENT("delay"), expLst = es, attr = attr)
      algorithm
        (es, arg) := List.mapFold(es, function BackendDAEUtil.traverseExpWithIterators(iters = iters, func = transformBuiltinExpression), arg);
        exp := DAE.CALL(path, es, attr);
        (ht, iDelay, iSample, iSpatial, timeEvents) := arg;
        (index_exp, n) := delayIndex(exp, iters, iDelay);
        if n == 1 and Expression.isConst(index_exp) then
          if UnorderedMap.contains(exp, ht) then
            index_exp := DAE.ICONST(UnorderedMap.getOrFail(exp, ht));
            n := 0;
          else
            UnorderedMap.add(exp, iDelay, ht);
          end if;
        end if;
      then
        (DAE.CALL(path, index_exp :: es, attr), false, (ht, iDelay + n, iSample, iSpatial, timeEvents));

    case DAE.CALL(path = path as Absyn.IDENT("spatialDistribution"), expLst = es, attr = attr)
      algorithm
        (es, arg) := List.mapFold(es, function BackendDAEUtil.traverseExpWithIterators(iters = iters, func = transformBuiltinExpression), arg);
        exp := DAE.CALL(path, es, attr);
        (ht, iDelay, iSample, iSpatial, timeEvents) := arg;
      then
        (DAE.CALL(path, DAE.ICONST(iSpatial) :: es, attr), false, (ht, iDelay, iSample, iSpatial + 1, timeEvents));

    case DAE.CALL(path = path as Absyn.IDENT("sample"), expLst = es as {_, interval}, attr = attr)
      guard not Types.isClockOrSubTypeClock(Expression.typeof(interval))
      algorithm
        (es, arg) := List.mapFold(es, function BackendDAEUtil.traverseExpWithIterators(iters = iters, func = transformBuiltinExpression), arg);
        exp := DAE.CALL(path, es, attr);
        (ht, iDelay, iSample, iSpatial, timeEvents) := arg;
        if UnorderedMap.contains(exp, ht) then
          index := UnorderedMap.getOrFail(exp, ht);
        else
          iSample := iSample + 1;
          index := iSample;
          {start, interval} := es;
          timeEvents := List.appendElt(BackendDAE.SAMPLE_TIME_EVENT(iSample, start, interval, NONE()), timeEvents);
          UnorderedMap.add(exp, iSample, ht);
        end if;
      then
        (DAE.CALL(path, DAE.ICONST(index) :: es, attr), false, (ht, iDelay, iSample, iSpatial, timeEvents));

    else (exp, true, arg);
  end match;
end transformBuiltinExpression;

protected function delayIndex
  "Returns first + the zero based flat index of the iterators the delay call
   depends on, and the number of buffers it needs."
  input DAE.Exp call;
  input list<DAE.ReductionIterator> iters;
  input Integer first;
  output DAE.Exp index = DAE.ICONST(first);
  output Integer size = 1;
protected
  list<String> names = {};
  Integer start, stop;
algorithm
  for it in iters loop
    if not listMember(it.id, names) and Expression.expHasCrefName(call, it.id) then
      names := it.id :: names;
      (start, stop) := match it.exp
        case DAE.RANGE(start = DAE.ICONST(start), step = NONE(), stop = DAE.ICONST(stop)) then (start, stop);
        case DAE.RANGE(start = DAE.ICONST(start), step = SOME(DAE.ICONST(1)), stop = DAE.ICONST(stop)) then (start, stop);
        else algorithm
          Error.addInternalError(getInstanceName() + " failed because delay() is not supported in this for-loop: " +
            ExpressionBasics.printExpStr(call), sourceInfo());
        then fail();
      end match;
      index := DAE.BINARY(index, DAE.ADD(DAE.T_INTEGER_DEFAULT), DAE.BINARY(DAE.ICONST(size), DAE.MUL(DAE.T_INTEGER_DEFAULT),
        DAE.BINARY(Expression.crefExp(ComponentReferenceBasics.makeCrefIdent(it.id, DAE.T_INTEGER_DEFAULT, {})), DAE.SUB(DAE.T_INTEGER_DEFAULT), DAE.ICONST(start))));
      size := size * max(stop - start + 1, 0);
    end if;
  end for;
  index := ExpressionSimplify.simplify(index);
end delayIndex;

/*
 *  lower all variables
 */

public function lowerVars
  input list<DAE.Element> inElements;
  input AvlTreePathFunction.Tree functionTree;
  input list<BackendDAE.Var> inVars = {} "The time depend Variables";
  input list<BackendDAE.Var> inGlobalKnownVars = {} "The time independend Variables";
  input list<BackendDAE.Var> inExVars = {} "The external Variables";
  input list<BackendDAE.Equation> inEqns = {} "The dynamic Equations/Algoritms";
  input list<BackendDAE.Equation> inREqns = {};
  output list<BackendDAE.Var> outVars = inVars;
  output list<BackendDAE.Var> outGlobalKnownVars = inGlobalKnownVars;
  output list<BackendDAE.Var> outExVars = inExVars;
  output list<BackendDAE.Equation> outEqns = inEqns;
  output list<BackendDAE.Equation> outREqns = inREqns;
protected
  DAE.ComponentRef cr;
  DAE.Type arr_ty;
  list<DAE.ComponentRef> crefs;
  list<DAE.Element> new_vars;
  HashTableExpToExp.HashTable inline_ht = HashTableExpToExp.emptyHashTable();
algorithm
  for el in inElements loop
    try
      DAE.VAR(componentRef = cr, ty = DAE.T_ARRAY(ty = arr_ty)) := el;
      crefs := ComponentReference.expandCref(cr, false);
      el := DAEUtil.replaceTypeInVar(arr_ty, el);
      new_vars := list(DAEUtil.replaceCrefInVar(c, el) for c in crefs);
      (outVars, outGlobalKnownVars, outExVars, outEqns, outREqns) :=
        lowerVars(new_vars, functionTree, outVars, outGlobalKnownVars, outExVars, outEqns, outREqns);
    else
      (outVars, outGlobalKnownVars, outExVars, outEqns, outREqns) := lowerVar(el, functionTree,
        outVars, outGlobalKnownVars, outExVars, outEqns, outREqns, inline_ht);
    end try;
  end for;
end lowerVars;

protected function lowerVar
  input DAE.Element inElement;
  input AvlTreePathFunction.Tree inFunctions;
  input list<BackendDAE.Var> inVars;
  input list<BackendDAE.Var> inGlobalKnownVars;
  input list<BackendDAE.Var> inExVars;
  input list<BackendDAE.Equation> inEqns;
  input list<BackendDAE.Equation> inREqns;
  input HashTableExpToExp.HashTable inInlineHT;
  output list<BackendDAE.Var> outVars = inVars;
  output list<BackendDAE.Var> outGlobalKnownVars = inGlobalKnownVars;
  output list<BackendDAE.Var> outExVars = inExVars;
  output list<BackendDAE.Equation> outEqns = inEqns;
  output list<BackendDAE.Equation> outREqns = inREqns;
  output HashTableExpToExp.HashTable outInlineHT = inInlineHT;
algorithm
  () := matchcontinue inElement
    local
      DAE.ComponentRef cr;
      DAE.ElementSource src;
      DAE.Exp e1, e2;
      DAE.Dimensions dims;
      DAE.Type tp;
      BackendDAE.EquationAttributes attr;
      BackendDAE.Var var;
      Option<Integer> recordSize;

    // external object variables
    case DAE.VAR(ty = DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ()))
      algorithm
        outExVars := lowerExtObjVar(inElement, inFunctions) :: outExVars;
      then
        ();

    // variables: states and algebraic variables with binding equation
    case DAE.VAR(componentRef = cr, binding = SOME(e2), source = src) guard(isStateOrAlgvar(inElement))
      algorithm
        // Add the binding as an equation and remove the binding from the variable.
        outVars := lowerDynamicVar(inElement, inFunctions) :: outVars;
        attr := BackendDAE.EQ_ATTR_DEFAULT_BINDING;
        (tp, dims) := ComponentReference.crefTypeFull2(cr);
        tp := DAEUtil.expTypeElementType(tp);
        if DAEUtil.expTypeComplex(tp) then
          recordSize := SOME(Expression.sizeOf(tp));
        else
          recordSize := NONE();
        end if;
        // remove fill from binding exp to avoid expansion if not scalarizing, treating like each
        e2 := match(Flags.isSet(Flags.NF_SCALARIZE), listEmpty(dims), e2)
          case (false, false, DAE.CALL(path = Absyn.IDENT("fill"), expLst = {e1, _})) then
            e1;
          else
            e2;
        end match;
        e1 := Expression.crefExp(cr);
        if listEmpty(dims) then
          outEqns := BackendDAE.EQUATION(e1, e2, src, attr) :: outEqns;
        else
          outEqns := BackendDAE.ARRAY_EQUATION(Expression.dimensionsSizes(dims), e1, e2, src, attr, recordSize) :: outEqns;
        end if;
      then
        ();

    // variables: states and algebraic variables without binding equation
    case DAE.VAR(binding = NONE()) guard(isStateOrAlgvar(inElement))
      algorithm
        outVars := lowerDynamicVar(inElement, inFunctions) :: outVars;
      then
        ();

    // known variables: parameters and constants
    case DAE.VAR()
      algorithm
        (var, outInlineHT, outREqns) :=
          lowerKnownVar(inElement, inFunctions, outInlineHT, outREqns);
        outGlobalKnownVars := var :: outGlobalKnownVars;
      then
        ();

    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR,
          {"BackendDAECreate.lowerVar failed for " + DAEDump.dumpElementsStr({inElement})});
      then
        fail();

  end matchcontinue;
end lowerVar;

protected function isStateOrAlgvar
  "@author adrpo
   check if this variable is a state or algebraic"
  input DAE.Element e;
  output Boolean out;
algorithm
  out := match e
    case DAE.VAR(kind = DAE.VARIABLE()) then true;
    case DAE.VAR(kind = DAE.DISCRETE()) then true;
    else false;
  end match;
end isStateOrAlgvar;

protected function lowerDynamicVar
"Transforms a DAE variable to DAE variable.
  Includes changing the ComponentRef name to a simpler form
  \'a\'.\'b\'{2}\'c\'{5} becomes
  \'a.b{2}.c\' (as CREF_IDENT(\"a.b.c\", {2}) )
  inputs: DAE.Element
  outputs: Var"
  input DAE.Element inElement;
  input AvlTreePathFunction.Tree functionTree;
  output BackendDAE.Var outVar;
algorithm
  outVar := match inElement
    local
      list<DAE.Dimension> dims;
      DAE.ComponentRef name;
      BackendDAE.VarKind kind_1;
      DAE.VarKind kind;
      DAE.VarDirection dir;
      DAE.VarParallelism prl;
      BackendDAE.Type tp;
      DAE.ConnectorType ct;
      DAE.ElementSource source;
      Option<DAE.VariableAttributes> dae_var_attr;
      Option<BackendDAE.TearingSelect> ts;
      Option<DAE.Exp> hideResult;
      Option<SCode.Comment> comment;
      DAE.Type t;
      DAE.VarVisibility protection;
      Boolean b;
      Boolean encrypted;

    case DAE.VAR(componentRef = name,
                  kind = kind,
                  direction = dir,
                  parallelism = prl,
                  protection = protection,
                  ty = t,
                  dims = dims,
                  connectorType = ct,
                  source = source,
                  variableAttributesOption = dae_var_attr,
                  comment = comment,
                  encrypted = encrypted)
      algorithm
        kind_1 := lowerVarkind(kind, t, name, dir, ct, dae_var_attr, protection);
        tp := lowerType(t);
        b := DAEUtil.boolVarVisibility(protection);
        dae_var_attr := DAEUtil.setProtectedAttr(dae_var_attr, b);
        dae_var_attr := setMinMaxFromEnumeration(t, dae_var_attr);
        // remove fill from binding exp to avoid expansion if not scalarizing, treating like each
        if not Flags.isSet(Flags.NF_SCALARIZE) and not listEmpty(dims) then
          dae_var_attr := replaceFillWithExpInAttributes(dae_var_attr);
        end if;
        ts := BackendDAEUtil.setTearingSelectAttribute(comment);
        hideResult := BackendDAEUtil.setHideResultAttribute(comment, name);
      then
        (BackendDAE.VAR(name, kind_1, dir, prl, tp, NONE(), NONE(), dims, source, dae_var_attr, ts, hideResult, comment, ct, false, false, encrypted));
  end match;
end lowerDynamicVar;

protected function lowerKnownVar
"Helper function to lower2"
  input DAE.Element inElement;
  input AvlTreePathFunction.Tree functionTree;
  input HashTableExpToExp.HashTable iInlineHT "workaround to speed up inlining of array parameters";
  input list<BackendDAE.Equation> assrtEqIn;
  output BackendDAE.Var outVar;
  output HashTableExpToExp.HashTable oInlineHT "workaround to speed up inlining of array parameters";
  output list<BackendDAE.Equation> assrtEqOut;
algorithm
  (outVar,oInlineHT,assrtEqOut) := matchcontinue inElement
    local
      list<DAE.Dimension> dims;
      DAE.ComponentRef name;
      BackendDAE.VarKind kind_1;
      Option<DAE.Exp> bind;
      DAE.VarKind kind;
      DAE.VarDirection dir;
      DAE.VarParallelism prl;
      BackendDAE.Type tp;
      DAE.ConnectorType ct;
      DAE.ElementSource source;
      Option<DAE.VariableAttributes> dae_var_attr;
      Option<BackendDAE.TearingSelect> ts;
      Option<DAE.Exp> hideResult;
      Option<SCode.Comment> comment;
      DAE.Type t;
      DAE.VarVisibility protection;
      Boolean b;
      String str;
      list<BackendDAE.Equation> eqLst;
      Boolean encrypted;
     case DAE.VAR(componentRef = name,
                  kind = kind,
                  direction = dir,
                  parallelism = prl,
                  protection = protection,
                  ty = t,
                  binding = bind,
                  dims = dims,
                  connectorType = ct,
                  source = source,
                  variableAttributesOption = dae_var_attr,
                  comment = comment,
                  encrypted = encrypted)
      algorithm
        kind_1 := lowerKnownVarkind(kind, name, dir, ct, protection);
        // bind = fixParameterStartBinding(bind, t, dae_var_attr, kind_1);
        // remove fill from binding exp to avoid expansion if not scalarizing, treating like each
        if not Flags.isSet(Flags.NF_SCALARIZE) and not listEmpty(dims) then
          bind := replaceFillWithExp(bind);
          dae_var_attr := replaceFillWithExpInAttributes(dae_var_attr);
        end if;
        tp := lowerType(t);
        b := DAEUtil.boolVarVisibility(protection);
        dae_var_attr := DAEUtil.setProtectedAttr(dae_var_attr, b);
        dae_var_attr := setMinMaxFromEnumeration(t, dae_var_attr);
        // build algorithms for the inlined asserts
        eqLst := buildAssertAlgorithms({},source,assrtEqIn);
        // building an algorithm of the assert
        ts := NONE();
        hideResult := BackendDAEUtil.setHideResultAttribute(comment, name);
      then
        (BackendDAE.VAR(name, kind_1, dir, prl, tp, bind, NONE(), dims, source, dae_var_attr, ts, hideResult, comment, ct, false, false, encrypted), iInlineHT, eqLst);

    else
      algorithm
        str := "BackendDAECreate.lowerKnownVar failed for " + DAEDump.dumpElementsStr({inElement});
        Error.addMessage(Error.INTERNAL_ERROR, {str});
      then fail();
  end matchcontinue;
end lowerKnownVar;

public function lowerKnownVarSingle
  "author: kabdelhak
  lowers a single known variable (used for function bodies)"
  input DAE.Element element;
  output Option<BackendDAE.Var> var_opt;
algorithm
  var_opt := match element
    local
      DAE.Element elem;
      Boolean visibility;
      BackendDAE.Var var;
    case elem as DAE.VAR() guard(DAEUtil.isParamOrConstVarKind(elem.kind))
      algorithm
        visibility := DAEUtil.boolVarVisibility(elem.protection);
        var := BackendDAE.VAR(
          varName               = elem.componentRef,
          varKind               = lowerKnownVarkind(elem.kind, elem.componentRef, elem.direction, elem.connectorType, elem.protection),
          varDirection          = elem.direction,
          varParallelism        = elem.parallelism,
          varType               = lowerType(elem.ty),
          bindExp               = elem.binding,
          tplExp                = NONE(),
          arryDim               = element.dims,
          source                = element.source,
          values                = setMinMaxFromEnumeration(elem.ty, DAEUtil.setProtectedAttr(elem.variableAttributesOption, visibility)),
          tearingSelectOption   = NONE(),
          hideResult            = BackendDAEUtil.setHideResultAttribute(element.comment, elem.componentRef),
          comment               = element.comment,
          connectorType         = element.connectorType,
          unreplaceable         = false,
          initNonlinear         = false,
          encrypted             = elem.encrypted
        );
    then SOME(var);
    else NONE();
  end match;
end lowerKnownVarSingle;

protected function replaceFillWithExpInAttributes "
  replaces fill(exp, dims) with exp in variable attributes assuming each qualifier"
  input output Option<DAE.VariableAttributes> attr;
algorithm
  attr :=
  match attr
    local
      Option<DAE.Exp> q,u,du,i,f,n,min,max;
      Option<DAE.StartOrigin> so, nominalOrigin;
      Option<DAE.StateSelect> ss;
      Option<DAE.Uncertainty> unc;
      Option<DAE.Distribution> distOpt;
      Option<DAE.Exp> eb;
      Option<Boolean> ip,fn;

    case SOME(DAE.VAR_ATTR_REAL(q,u,du,min,max,i,f,n,ss,unc,distOpt,eb,ip,fn,so,nominalOrigin))
      algorithm
        q := replaceFillWithExp(q);
        u := replaceFillWithExp(u);
        du := replaceFillWithExp(du);
        min := replaceFillWithExp(min);
        max := replaceFillWithExp(max);
        i := replaceFillWithExp(i);
        f := replaceFillWithExp(f);
        n := replaceFillWithExp(n);
      then SOME(DAE.VAR_ATTR_REAL(q,u,du,min,max,i,f,n,ss,unc,distOpt,eb,ip,fn,so,nominalOrigin));
    case SOME(DAE.VAR_ATTR_INT(q,min,max,i,f,unc,distOpt,eb,ip,fn,so))
      algorithm
        q := replaceFillWithExp(q);
        min := replaceFillWithExp(min);
        max := replaceFillWithExp(max);
        i := replaceFillWithExp(i);
        f := replaceFillWithExp(f);
      then SOME(DAE.VAR_ATTR_INT(q,min,max,i,f,unc,distOpt,eb,ip,fn,so));
    case SOME(DAE.VAR_ATTR_BOOL(q,i,f,eb,ip,fn,so))
      algorithm
        q := replaceFillWithExp(q);
        i := replaceFillWithExp(i);
        f := replaceFillWithExp(f);
      then SOME(DAE.VAR_ATTR_BOOL(q,i,f,eb,ip,fn,so));
    case SOME(DAE.VAR_ATTR_STRING(q,i,f,eb,ip,fn,so))
      algorithm
        q := replaceFillWithExp(q);
        i := replaceFillWithExp(i);
        f := replaceFillWithExp(f);
      then SOME(DAE.VAR_ATTR_STRING(q,i,f,eb,ip,fn,so));
    case SOME(DAE.VAR_ATTR_ENUMERATION(q,min,max,u,du,eb,ip,fn,so))
      algorithm
        q := replaceFillWithExp(q);
        min := replaceFillWithExp(min);
        max := replaceFillWithExp(max);
        u := replaceFillWithExp(u);
        du := replaceFillWithExp(du);
      then SOME(DAE.VAR_ATTR_ENUMERATION(q,min,max,u,du,eb,ip,fn,so));
    else
      attr;
  end match;
end replaceFillWithExpInAttributes;

protected function replaceFillWithExp "
  replaces fill(exp, dims) with exp in binding expression assuming each qualifier"
  input output Option<DAE.Exp> bind;
protected
  DAE.Exp e1;
algorithm
  bind := match bind
    case SOME(DAE.CALL(path = Absyn.IDENT("fill"), expLst = {e1, _})) then
      SOME(e1);
    else
      bind;
  end match;
end replaceFillWithExp;

protected function buildAssertAlgorithms "builds BackendDAE.ALGORITHM out of the given assert statements
author:Waurich TUD 2013-10"
  input list<DAE.Statement> assrtIn;
  input DAE.ElementSource source;
  input list<BackendDAE.Equation> eqIn;
  output list<BackendDAE.Equation> eqOut = eqIn;
algorithm
  for assrt in assrtIn loop
    eqOut := BackendDAE.ALGORITHM(0, DAE.ALGORITHM_STMTS({assrt}), source,
        DAE.EXPAND(), BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC) :: eqOut;
  end for;
end buildAssertAlgorithms;


protected function setMinMaxFromEnumeration
  input DAE.Type inType;
  input Option<DAE.VariableAttributes> inVarAttr;
  output Option<DAE.VariableAttributes> outVarAttr;
algorithm
  outVarAttr := match inType
    local
      Option<DAE.Exp> min, max;
      list<String> names;
      Absyn.Path path;
    case DAE.T_ENUMERATION(path=path, names = names)
      algorithm
        (min, max) := DAEUtil.getMinMaxValues(inVarAttr);
      then
        setMinMaxFromEnumeration1(min, max, inVarAttr, path, names);
    else inVarAttr;
  end match;
end setMinMaxFromEnumeration;

protected function setMinMaxFromEnumeration1
  input Option<DAE.Exp> inMin;
  input Option<DAE.Exp> inMax;
  input Option<DAE.VariableAttributes> inVarAttr;
  input Absyn.Path inPath;
  input list<String> inNames;
  output Option<DAE.VariableAttributes> outVarAttr;
algorithm
  outVarAttr := matchcontinue (inMin, inMax)
    local
      Integer i;
      Absyn.Path namee1, nameen;
      String s1, sn;
    case (NONE(), NONE())
      algorithm
        i := listLength(inNames);
        s1 := listHead(inNames);
        namee1 := AbsynUtil.joinPaths(inPath, Absyn.IDENT(s1));
        sn := listGet(inNames, i);
        nameen := AbsynUtil.joinPaths(inPath, Absyn.IDENT(sn));
      then
        DAEUtil.setMinMax(inVarAttr, SOME(DAE.ENUM_LITERAL(namee1, 1)), SOME(DAE.ENUM_LITERAL(nameen, i)));
    case (NONE(), SOME(_))
      algorithm
        s1 := listHead(inNames);
        namee1 := AbsynUtil.joinPaths(inPath, Absyn.IDENT(s1));
      then
        DAEUtil.setMinMax(inVarAttr, SOME(DAE.ENUM_LITERAL(namee1, 1)), inMax);
    case (SOME(_), NONE())
      algorithm
        i := listLength(inNames);
        sn := listGet(inNames, i);
        nameen := AbsynUtil.joinPaths(inPath, Absyn.IDENT(sn));
      then
        DAEUtil.setMinMax(inVarAttr, inMin, SOME(DAE.ENUM_LITERAL(nameen, i)));
    else inVarAttr;
  end matchcontinue;
end setMinMaxFromEnumeration1;

// protected function fixParameterStartBinding
//   input Option<DAE.Exp> bind;
//   input DAE.Type ty;
//   input Option<DAE.VariableAttributes> attr;
//   input BackendDAE.VarKind kind;
//   output Option<DAE.Exp> outBind;
// algorithm
//   outBind := matchcontinue (bind, ty, attr, kind)
//     local
//       DAE.Exp exp;
//     case (NONE(), DAE.T_REAL(source=_), _, BackendDAE.PARAM())
//       equation
//         exp = DAEUtil.getStartAttr(attr);
//       then SOME(exp);
//     else bind;
//   end matchcontinue;
// end fixParameterStartBinding;

protected function lowerVarkind
"Helper function to lowerVar.
  inputs: (DAE.VarKind,
           Type,
           DAE.ComponentRef,
           DAE.VarDirection, /* input/output/bidir */
           DAE.ConnectorType)
  outputs  VarKind
  NOTE: Fails for not states that are not algebraic
        variables, e.g. parameters and constants"
  input DAE.VarKind inVarKind;
  input DAE.Type inType;
  input DAE.ComponentRef inComponentRef;
  input DAE.VarDirection inVarDirection;
  input DAE.ConnectorType inConnectorType;
  input Option<DAE.VariableAttributes> daeAttr;
  input DAE.VarVisibility protection;
  output BackendDAE.VarKind outVarKind;
algorithm
  outVarKind := match(inVarKind, daeAttr)
    // variable -> artificial state if have stateSelect = StateSelect.always
    case (DAE.VARIABLE(), SOME(DAE.VAR_ATTR_REAL(stateSelectOption = SOME(DAE.ALWAYS()))))
      guard(not Types.isDiscreteType(inType))
      then BackendDAE.STATE(1, NONE(), false);

    // variable -> artificial state if have stateSelect = StateSelect.prefer
    case (DAE.VARIABLE(), SOME(DAE.VAR_ATTR_REAL(stateSelectOption = SOME(DAE.PREFER()))))
      guard(not Types.isDiscreteType(inType))
      then BackendDAE.STATE(1, NONE(), false);

    else
      algorithm
        /* Consider toplevel inputs as known unless they are protected. Ticket #5591 */
        false := topLevelInput(inComponentRef, inVarDirection, inConnectorType, protection);
      then
        match (inVarKind, inType)
          case (DAE.VARIABLE(), DAE.T_BOOL()) then BackendDAE.DISCRETE();
          case (DAE.VARIABLE(), DAE.T_INTEGER()) then BackendDAE.DISCRETE();
          case (DAE.VARIABLE(), DAE.T_ENUMERATION()) then BackendDAE.DISCRETE();
          case (DAE.VARIABLE(), _) then BackendDAE.VARIABLE();
          case (DAE.DISCRETE(), _) then BackendDAE.DISCRETE();
      end match;
  end match;
end lowerVarkind;

protected function lowerKnownVarkind
"Helper function to lowerKnownVar.
  NOTE: Fails for everything but parameters and constants and top level inputs"
  input DAE.VarKind varKind;
  input DAE.ComponentRef componentRef;
  input DAE.VarDirection varDirection;
  input DAE.ConnectorType connectorType;
  input DAE.VarVisibility visibility;
  output BackendDAE.VarKind outVarKind;
algorithm
  outVarKind := match varKind

    case DAE.PARAM() then BackendDAE.PARAM();
    case DAE.CONST() then BackendDAE.CONST();
    case DAE.VARIABLE()
      guard topLevelInput(componentRef, varDirection, connectorType, visibility)
      then
        BackendDAE.VARIABLE();
    // discrete input Integer is the same as input Integer
    case DAE.DISCRETE()
      guard topLevelInput(componentRef, varDirection, connectorType, visibility)
      then
        BackendDAE.VARIABLE();
    // adrpo: topLevelInput might fail!
    // case (DAE.VARIABLE(), cr, dir, flowPrefix)
    //  then
    //    BackendDAE.VARIABLE();
    else
      algorithm
        Error.addInternalError("function lowerKnownVarkind failed", sourceInfo());
      then
        fail();
  end match;
end lowerKnownVarkind;

protected function topLevelInput "author: PA
  if variable is input declared at the top level of the model,
  or if it is an input in a connector instance at top level return true."
  input DAE.ComponentRef componentRef;
  input DAE.VarDirection varDirection;
  input DAE.ConnectorType connectorType;
  input DAE.VarVisibility visibility = DAE.PUBLIC();
  output Boolean isTopLevel;
algorithm
  isTopLevel := match (varDirection, visibility)
    case (_, DAE.PROTECTED()) then false;
    case (DAE.INPUT(), _) then true;
    else false;
  end match;
end topLevelInput;

protected function lowerType
"Transforms a DAE.Type to Type"
  input  DAE.Type inType;
  output BackendDAE.Type outType;
algorithm
  outType := match inType
    local
    case DAE.T_REAL() then DAE.T_REAL_DEFAULT;
    case DAE.T_INTEGER() then DAE.T_INTEGER_DEFAULT;
    case DAE.T_BOOL() then DAE.T_BOOL_DEFAULT;
    case DAE.T_STRING() then DAE.T_STRING_DEFAULT;
    case DAE.T_CLOCK() then DAE.T_CLOCK_DEFAULT;
    case DAE.T_ENUMERATION() then inType;
    case DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ()) then inType;
    case DAE.T_COMPLEX(complexClassType = ClassInf.RECORD()) then inType;
    case DAE.T_ARRAY() then inType;
    case DAE.T_FUNCTION() then inType;
    else algorithm print("lowerType: " + TypesDump.printTypeStr(inType) + " failed\n"); then fail();
  end match;
end lowerType;

protected function lowerExtObjVar
" Helper function to lower2
  Fails for all variables except external object instances."
  input DAE.Element inElement;
  input AvlTreePathFunction.Tree functionTree;
  output BackendDAE.Var outVar;
algorithm
  outVar:=
  match inElement
    local
      list<DAE.Dimension> dims;
      DAE.ComponentRef name;
      BackendDAE.VarKind kind_1;
      Option<DAE.Exp> bind;
      DAE.VarDirection dir;
      DAE.VarParallelism prl;
      BackendDAE.Type tp;
      DAE.ConnectorType ct;
      DAE.ElementSource source;
      Option<DAE.VariableAttributes> dae_var_attr;
      Option<BackendDAE.TearingSelect> ts;
      Option<DAE.Exp> hideResult;
      Option<SCode.Comment> comment;
      DAE.Type t;
      Boolean encrypted;

    case DAE.VAR(componentRef = name,
                  direction = dir,
                  parallelism = prl,
                  ty = t,
                  binding = bind,
                  dims = dims,
                  connectorType = ct,
                  source = source,
                  variableAttributesOption = dae_var_attr,
                  comment = comment,
                  encrypted=encrypted)
      algorithm
        kind_1 := lowerExtObjVarkind(t);
        tp := lowerType(t);
        ts := NONE();
        hideResult := NONE();
      then
        BackendDAE.VAR(name, kind_1, dir, prl, tp, bind, NONE(), dims, source, dae_var_attr, ts, hideResult, comment, ct, false, false, encrypted);
  end match;
end lowerExtObjVar;

protected function lowerExtObjVarkind
" Helper function to lowerExtObjVar.
  NOTE: Fails for everything but External objects"
  input DAE.Type inType;
  output BackendDAE.VarKind outVarKind;
protected
  Absyn.Path path;
algorithm
  DAE.T_COMPLEX(complexClassType = ClassInf.EXTERNAL_OBJ(path = path)) := inType;
  outVarKind := BackendDAE.EXTOBJ(path);
end lowerExtObjVarkind;

/*
 *  lower all equation types
 */

protected function lowerEqn
"Helper function to lower2.
  Transforms a DAE.Element to Equation."
  input DAE.Element inElement;
  input AvlTreePathFunction.Tree functionTree;
  input list<BackendDAE.Equation> inEquations;
  input list<BackendDAE.Equation> inREquations;
  input list<BackendDAE.Equation> inIEquations;
  input Boolean inInitialization;
  output list<BackendDAE.Equation> outEquations;
  output list<BackendDAE.Equation> outREquations;
  output list<BackendDAE.Equation> outIEquations;
algorithm
  (outEquations,outREquations,outIEquations) :=  match inElement
    local
      DAE.Exp e1, e1_1, e2, e2_1, msg;
      DAE.ComponentRef cr1, cr2;
      DAE.ElementSource source;
      DAE.EquationOrigin origin;
      Boolean b1;
      DAE.Dimensions dims;
      list<DAE.Exp> explst, explst1;
      list<list<DAE.Element>> eqnslstlst;
      list<DAE.Element> eqnslst,daeElts;
      String s;
      list<BackendDAE.Equation> eqns,reqns,ieqns;
      Absyn.Path path;

    // tuple-tuple assignments are split into one equation for each tuple
    // element, i.e. (i1, i2) = (4, 6) => i1 = 4; i2 = 6;
    case DAE.EQUATION(DAE.TUPLE(explst), DAE.TUPLE(explst1), source)
      algorithm
        eqns := lowerTupleAssignment(explst,explst1,source,functionTree,inEquations);
      then
        (eqns,inREquations,inIEquations);
    case DAE.INITIALEQUATION(DAE.TUPLE(explst), DAE.TUPLE(explst1), source)
      algorithm
        eqns := lowerTupleAssignment(explst,explst1,source,functionTree,inIEquations);
      then
        (inEquations,inREquations,eqns);

    // A tuple let converts outputs of the call. The CSE would share the call
    // without the let, so the equation is lowered as an assignment.
    case DAE.EQUATION(e1 as DAE.TUPLE(explst),e2 as DAE.LET(),source) guard Expression.isTupleCall(e2)
      then lowerAlgorithm(DAE.ALGORITHM(DAE.ALGORITHM_STMTS({DAE.STMT_TUPLE_ASSIGN(Expression.typeof(e1), explst, e2, source)}), source),
        functionTree, inEquations, inREquations, inIEquations, DAE.EXPAND(), false);

    case DAE.INITIALEQUATION(e1 as DAE.TUPLE(explst),e2 as DAE.LET(),source) guard Expression.isTupleCall(e2)
      then lowerAlgorithm(DAE.INITIALALGORITHM(DAE.ALGORITHM_STMTS({DAE.STMT_TUPLE_ASSIGN(Expression.typeof(e1), explst, e2, source)}), source),
        functionTree, inEquations, inREquations, inIEquations, DAE.EXPAND(), true);

    // Only succeds for tuple equations, i.e. (a,b,c) = foo(x,y,z) or foo(x,y,z) = (a,b,c)

    case DAE.EQUATION(e1 as DAE.TUPLE(_),e2 as DAE.CALL(),source)
      algorithm
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
        eqns := lowerExtendedRecordEqn(e1_1,e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC,functionTree,inEquations);
      then
        (eqns,inREquations,inIEquations);

    case DAE.EQUATION(e2 as DAE.CALL(),e1 as DAE.TUPLE(_),source)
      algorithm
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
        eqns := lowerExtendedRecordEqn(e1_1,e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC,functionTree,inEquations);
      then
        (eqns,inREquations,inIEquations);

    // Only succeds for initial tuple equations, i.e. (a,b,c) = foo(x,y,z) or foo(x,y,z) = (a,b,c)
    case DAE.INITIALEQUATION(e1 as DAE.TUPLE(_),e2 as DAE.CALL(),source)
      algorithm
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
        eqns := lowerExtendedRecordEqn(e1_1,e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_INITIAL,functionTree,inIEquations);
      then
        (inEquations,inREquations,eqns);

    case DAE.INITIALEQUATION(e2 as DAE.CALL(), e1 as DAE.TUPLE(_),source)
      algorithm
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
        eqns := lowerExtendedRecordEqn(e1_1,e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_INITIAL,functionTree,inIEquations);
      then
        (inEquations,inREquations,eqns);

    case DAE.EQUATION(exp = e1,scalar = e2,source = source)
      algorithm
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
      then
        (BackendDAE.EQUATION(e1_1,e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC)::inEquations,inREquations,inIEquations);

    case DAE.INITIALEQUATION(exp1 = e1,exp2 = e2,source = source)
      algorithm
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
      then
        (inEquations,inREquations,BackendDAE.EQUATION(e1_1,e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_INITIAL)::inIEquations);

    case DAE.EQUEQUATION(cr1 = cr1, cr2 = cr2,source = source)
      algorithm
        if Flags.isSet(Flags.NF_SCALARIZE) then
          e1 := Expression.crefExp(cr1);
          e2 := Expression.crefExp(cr2);
        else
          // consider array dimensions
          e1 := Expression.crefToExp(cr1);
          e2 := Expression.crefToExp(cr2);
        end if;
        eqns := lowerExtendedRecordEqn(e1,e2,source,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC,functionTree,inEquations);
      then
       (eqns,inREquations,inIEquations);

    case DAE.DEFINE(componentRef = cr1, exp = e2, source = source)
      algorithm
        e1 := Expression.crefExp(cr1);
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
      then
        (BackendDAE.EQUATION(e1_1,e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC)::inEquations,inREquations,inIEquations);

    case DAE.INITIALDEFINE(componentRef = cr1, exp = e2, source = source)
      algorithm
        e1 := Expression.crefExp(cr1);
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
      then
        (inEquations,inREquations,BackendDAE.EQUATION(e1_1,e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_INITIAL)::inIEquations);

    case DAE.COMPLEX_EQUATION(lhs = e1,rhs = e2,source = source)
      algorithm
         //TODO: remove inline
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := Inline.simplifyAndForceInlineEquationExp(DAE.EQUALITY_EXPS(e1,e2), (SOME(functionTree), {DAE.NORM_INLINE(), DAE.DEFAULT_INLINE()}), source);
        eqns := lowerExtendedRecordEqn(e1_1,e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC,functionTree,inEquations);
      then
        (eqns,inREquations,inIEquations);

    case DAE.INITIAL_COMPLEX_EQUATION(lhs = e1,rhs = e2,source = source,origin = origin)
      algorithm
         //TODO: remove inline
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := Inline.simplifyAndForceInlineEquationExp(DAE.EQUALITY_EXPS(e1,e2), (SOME(functionTree), {DAE.NORM_INLINE(), DAE.DEFAULT_INLINE()}), source);
        eqns := lowerExtendedRecordEqn(e1_1,e2_1,source,initialEquationAttributes(origin),functionTree,inIEquations);
      then
        (inEquations,inREquations,eqns);

    // equalityConstraint equations, moved to removed equations
    case DAE.ARRAY_EQUATION(dimension=dims, exp = e1 as DAE.ARRAY(array={}),array = e2 as DAE.CALL(path=path),source = source)
      algorithm
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
        b1 := stringEq(AbsynUtil.pathLastIdent(path),"equalityConstraint");
        eqns := if b1 then inREquations else inEquations;
        eqns := lowerArrayEqn(dims,e1_1, e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC,eqns);
        (eqns,_) := if b1 then (inEquations,eqns) else (eqns,inREquations);
      then
        (eqns,inREquations,inIEquations);

    case DAE.ARRAY_EQUATION(dimension=dims,exp = e1,array = e2,source = source)
      algorithm
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
        eqns := lowerArrayEqn(dims,e1_1,e2_1,source,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC,inEquations);
      then
        (eqns,inREquations,inIEquations);

    case DAE.INITIAL_ARRAY_EQUATION(dimension=dims,exp = e1,array = e2,source = source,origin = origin)
      algorithm
        (DAE.EQUALITY_EXPS(e1_1,e2_1), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(e1,e2),source);
        eqns := lowerArrayEqn(dims,e1_1,e2_1,source,initialEquationAttributes(origin),inIEquations);
      then
        (inEquations,inREquations,eqns);

    case DAE.FOR_EQUATION(iter = s, range = e1, equations = eqnslst)
      algorithm
        // create one backend for-equation for each equation element in the loop
        (eqns, reqns, ieqns) := lowerEqns(eqnslst, functionTree, {}, {}, {}, inInitialization);
        eqns := listAppend(List.map2(eqns, lowerForEquation, s, e1), inEquations);
        reqns := listAppend(List.map2(reqns, lowerForEquation, s, e1), inREquations);
        ieqns := listAppend(List.map2(ieqns, lowerForEquation, s, e1), inIEquations);
      then
        (eqns, reqns, ieqns);

    case DAE.INITIAL_FOR_EQUATION(iter = s, range = e1, equations = eqnslst)
      algorithm
        // create one backend for-equation for each equation element in the loop
        (eqns, reqns, ieqns) := lowerEqns(eqnslst, functionTree, {}, {}, {}, inInitialization);
        eqns := listAppend(List.map2(eqns, lowerForEquation, s, e1), inEquations);
        reqns := listAppend(List.map2(reqns, lowerForEquation, s, e1), inREquations);
        ieqns := listAppend(List.map2(ieqns, lowerForEquation, s, e1), inIEquations);
      then
        (eqns, reqns, ieqns);

   // if equation that cannot be translated to if expression but have initial() as condition
    case DAE.IF_EQUATION(condition1 = {DAE.CALL(path=Absyn.IDENT("initial"))},equations2={eqnslst},equations3={})
      algorithm
        (eqns,reqns,ieqns) := lowerEqns(eqnslst,functionTree,{},{},{},inInitialization);
        ieqns := List.flatten({eqns,reqns,ieqns,inIEquations});
      then
        (inEquations,inREquations,ieqns);

    case DAE.IF_EQUATION(condition1=explst,equations2=eqnslstlst,equations3=eqnslst,source=source)
      algorithm
        // move out assert, terminate, message stuff from if equation
        (eqnslstlst,eqnslst,daeElts) := lowerIfEquationAsserts(explst,eqnslstlst,eqnslst,{},{},{});
        (eqns,reqns,ieqns) := lowerEqns(daeElts,functionTree,inEquations,inREquations,inIEquations,inInitialization);
        eqns := lowerIfEquation(explst,eqnslstlst,eqnslst,{},{},source,functionTree,eqns);
      then
        (eqns,reqns,ieqns);

    case DAE.INITIAL_IF_EQUATION(condition1=explst,equations2=eqnslstlst,equations3=eqnslst,source = source)
      algorithm
        (eqnslstlst,eqnslst,daeElts) := lowerIfEquationAsserts(explst,eqnslstlst,eqnslst,{},{},{});
        (eqns,reqns,ieqns) := lowerEqns(daeElts,functionTree,inEquations,inREquations,inIEquations,true);
        ieqns := lowerIfEquation(explst,eqnslstlst,eqnslst,{},{},source,functionTree,ieqns);
      then
       (eqns,reqns,ieqns);

    // algorithm
    case DAE.ALGORITHM()
      algorithm
        (eqns,reqns,ieqns) := lowerAlgorithm(inElement,functionTree,inEquations,inREquations,inIEquations, DAE.EXPAND(), false);
      then
        (eqns,reqns,ieqns);

    // initial algorithm
    case DAE.INITIALALGORITHM()
      algorithm
        (eqns,reqns,ieqns) := lowerAlgorithm(inElement,functionTree,inEquations,inREquations,inIEquations, DAE.EXPAND(), true);
      then
        (eqns,reqns,ieqns);


    case DAE.ASSERT()
      algorithm
        (eqns,reqns,ieqns) := lowerAlgorithm(inElement,functionTree,inEquations,inREquations,inIEquations, DAE.NOT_EXPAND(), inInitialization);
      then
        (eqns,reqns,ieqns);

    case DAE.INITIAL_ASSERT()
      algorithm
        (eqns,reqns,ieqns) := lowerAlgorithm(inElement,functionTree,inEquations,inREquations,inIEquations, DAE.NOT_EXPAND(), inInitialization);
      then
        (eqns,reqns,ieqns);

    case DAE.TERMINATE(message=msg,source=source)
      then
        (inEquations, BackendDAE.ALGORITHM(0, DAE.ALGORITHM_STMTS({DAE.STMT_TERMINATE(msg,source)}), source, DAE.NOT_EXPAND(), BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC)::inREquations, inIEquations);

    case DAE.INITIAL_TERMINATE(message=msg, source=source)
      then
        (inEquations, inREquations, BackendDAE.ALGORITHM(0, DAE.ALGORITHM_STMTS({DAE.STMT_TERMINATE(msg,source)}), source, DAE.NOT_EXPAND(), BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC)::inIEquations);

    case DAE.NORETCALL()
      algorithm
        (eqns,reqns,ieqns) := lowerAlgorithm(inElement,functionTree,inEquations,inREquations,inIEquations, DAE.NOT_EXPAND(), false);
      then
        (eqns,reqns,ieqns);

    case DAE.INITIAL_NORETCALL()
      algorithm
        (eqns,reqns,ieqns) := lowerAlgorithm(inElement,functionTree,inEquations,inREquations,inIEquations, DAE.NOT_EXPAND(), true);
      then
        (eqns,reqns,ieqns);

    else
      algorithm
        s := "BackendDAECreate.lowerEqn failed for " + DAEDump.dumpElementsStr({inElement});
        Error.addSourceMessage(Error.INTERNAL_ERROR, {s}, ElementSource.getElementSourceFileInfo(ElementSource.getElementSource(inElement)));
      then fail();

  end match;
end lowerEqn;

protected function initialEquationAttributes
  "A binding that the frontend moved to the initial equations keeps the
   binding kind, so that balancing removes initial equations instead."
  input DAE.EquationOrigin origin;
  output BackendDAE.EquationAttributes attr;
algorithm
  attr := if origin == DAE.EquationOrigin.BINDING then BackendDAE.EQ_ATTR_DEFAULT_BINDING else BackendDAE.EQ_ATTR_DEFAULT_INITIAL;
end initialEquationAttributes;

protected
function lowerForEquation
"Wrap one equation into a for-equation.
 author: rfranke"
  input BackendDAE.Equation eq;
  input DAE.Ident iter;
  input DAE.Exp range;
  output BackendDAE.Equation forEq;
protected
  DAE.Exp iterExp, start, stop;
  DAE.Type ty;
algorithm
  DAE.RANGE(ty=ty, start=start, stop=stop) := range;
  ty := Types.unliftArray(ty);
  iterExp := DAE.CREF(DAE.CREF_IDENT(iter, ty, {}), ty);
  forEq := BackendDAE.FOR_EQUATION(iterExp, start, stop, eq,
                                   BackendEquation.equationSource(eq),
                                   BackendEquation.getEquationAttributes(eq));
end lowerForEquation;

protected function lowerIfEquation
  input list<DAE.Exp> conditions;
  input list<list<DAE.Element>> theneqns;
  input list<DAE.Element> elseenqs;
  input list<DAE.Exp> conditions1;
  input list<list<DAE.Element>> theneqns1;
  input DAE.ElementSource inSource;
  input AvlTreePathFunction.Tree functionTree;
  input list<BackendDAE.Equation> inEquations;
  output list<BackendDAE.Equation> outEquations;
algorithm
  outEquations := matchcontinue(conditions, theneqns, conditions1, theneqns1)
    local
      DAE.Exp e;
      list<DAE.Exp> explst;
      list<list<DAE.Element>> eqnslst;
      list<DAE.Element> eqns;
      DAE.ElementSource source;
      list<list<BackendDAE.Equation>> beqnslst;
      list<BackendDAE.Equation> beqns,breqns,bieqns;

    // no true case left with condition<>false
    case ({}, {}, {}, {})
      algorithm
        (beqns,breqns,bieqns) := lowerEqns(elseenqs,functionTree,{},{},{},false);
        beqns := List.flatten({beqns,breqns,bieqns,inEquations});
      then
        beqns;

    // true case left with condition<>false
    case ({}, {}, _, _)
      algorithm
        explst := listReverse(conditions1);
        beqnslst := lowerEqnsLst(theneqns1,functionTree,{},false);
        (beqns,breqns,bieqns) := lowerEqns(elseenqs,functionTree,{},{},{},false);
        beqns := List.flatten({beqns,breqns,bieqns});
      then
        BackendDAE.IF_EQUATION(explst, beqnslst, beqns, inSource, BackendDAE.EQ_ATTR_DEFAULT_UNKNOWN)::inEquations;

    // all other cases
    case(e::explst, eqns::eqnslst, _, _)
      algorithm
        (DAE.PARTIAL_EQUATION(e), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.PARTIAL_EQUATION(e),inSource);
      then
        lowerIfEquation1(e,explst,eqns,eqnslst,elseenqs,conditions1,theneqns1,source,functionTree,inEquations);
  end matchcontinue;
end lowerIfEquation;

protected function lowerIfEquation1
  input DAE.Exp cond;
  input list<DAE.Exp> conditions;
  input list<DAE.Element> theneqn;
  input list<list<DAE.Element>> theneqns;
  input list<DAE.Element> elseenqs;
  input list<DAE.Exp> conditions1;
  input list<list<DAE.Element>> theneqns1;
  input DAE.ElementSource source;
  input AvlTreePathFunction.Tree functionTree;
  input list<BackendDAE.Equation> inEqns;
  output list<BackendDAE.Equation> outEqns;
algorithm
  outEqns := matchcontinue(cond, conditions1, theneqns1)
    local
      list<DAE.Exp> explst;
      list<list<BackendDAE.Equation>> beqnslst;
      list<BackendDAE.Equation> beqns,breqns,bieqns;

    // if true use it if it is the first one
    case(DAE.BCONST(true), {}, {})
      algorithm
        (beqns,breqns,bieqns) := lowerEqns(theneqn,functionTree,{},{},{},false);
        beqns := List.flatten({beqns,breqns,bieqns,inEqns});
      then
        beqns;

    // if true use it as new else if it is not the first one
    case(DAE.BCONST(true), {}, {})
      algorithm
        explst := listReverse(conditions1);
        beqnslst := lowerEqnsLst(theneqns1,functionTree,{},false);
        (beqns,breqns,bieqns) := lowerEqns(theneqn,functionTree,{},{},{},false);
        beqns := List.flatten({beqns,breqns,bieqns});
      then
        BackendDAE.IF_EQUATION(explst, beqnslst, beqns, source, BackendDAE.EQ_ATTR_DEFAULT_UNKNOWN)::inEqns;

    // if false skip it
    case(DAE.BCONST(false), _, _)
      then
        lowerIfEquation(conditions, theneqns, elseenqs, conditions1, theneqns1, source, functionTree, inEqns);
    // all other cases
    case(_, _, _)
      then
        lowerIfEquation(conditions, theneqns, elseenqs, cond::conditions1, theneqn::theneqns1, source, functionTree, inEqns);
  end matchcontinue;
end lowerIfEquation1;

protected function lowerEqns "author: Frenkel TUD 2012-06"
  input list<DAE.Element> inElements;
  input AvlTreePathFunction.Tree functionTree;
  input list<BackendDAE.Equation> inEquations;
  input list<BackendDAE.Equation> inREquations;
  input list<BackendDAE.Equation> inIEquations;
  input Boolean inInitialization;
  output list<BackendDAE.Equation> outEquations;
  output list<BackendDAE.Equation> outREquations;
  output list<BackendDAE.Equation> outIEquations;
algorithm
  (outEquations,outREquations,outIEquations) := match inElements
    local
      DAE.Element element;
      list<DAE.Element> elements;
      list<BackendDAE.Equation> eqns,reqns,ieqns;
  case {} then (inEquations,inREquations,inIEquations);
  case element::elements
    algorithm
      (eqns,reqns,ieqns) := lowerEqn(element,functionTree,inEquations,inREquations,inIEquations, inInitialization);
      (eqns,reqns,ieqns) := lowerEqns(elements,functionTree,eqns,reqns,ieqns, inInitialization);
    then
      (eqns,reqns,ieqns);
  end match;
end lowerEqns;

protected function lowerEqnsLst "author: Frenkel TUD 2012-06"
  input list<list<DAE.Element>> inElements;
  input AvlTreePathFunction.Tree functionTree;
  input list<list<BackendDAE.Equation>> inEquations;
  input Boolean inInitialization;
  output list<list<BackendDAE.Equation>> outEquations;
algorithm
  outEquations := match inElements
    local
      list<DAE.Element> element;
      list<list<DAE.Element>> elements;
      list<BackendDAE.Equation> eqns,reqns,ieqns;
  case {} then inEquations;
  case element::elements
    algorithm
      (eqns,reqns,ieqns) := lowerEqns(element,functionTree,{},{},{},inInitialization);
      eqns := List.flatten({eqns,reqns,ieqns});
    then
      lowerEqnsLst(elements,functionTree,eqns::inEquations,inInitialization);
  end match;
end lowerEqnsLst;

protected function lowerIfEquationAsserts "author: Frenkel TUD 2012-10
  lowar all asserts in if equations"
  input list<DAE.Exp> conditions;
  input list<list<DAE.Element>> theneqns;
  input list<DAE.Element> elseenqs;
  input list<DAE.Exp> conditions1;
  input list<list<DAE.Element>> theneqns1;
  input list<DAE.Element> inEqns;
  output list<list<DAE.Element>> otheneqns;
  output list<DAE.Element> oelseenqs;
  output list<DAE.Element> outEqns;
algorithm
  (otheneqns, oelseenqs, outEqns) := match(conditions, theneqns)
    local
      DAE.Exp e;
      list<DAE.Exp> explst;
      list<DAE.Element> eqns, eqns1, beqns;
      list<list<DAE.Element>> eqnslst, eqnslst1;

    case (_, {})
      algorithm
        (beqns, eqns) := lowerIfEquationAsserts1(elseenqs, NONE(), conditions1, {}, inEqns);
      then
        (listReverse(theneqns1), beqns, eqns);
    case (e::explst, eqns::eqnslst)
      algorithm
        (beqns, eqns) := lowerIfEquationAsserts1(eqns, SOME(e), conditions1, {}, inEqns);
        (eqnslst1, eqns1, eqns) := lowerIfEquationAsserts(explst, eqnslst, elseenqs, e::conditions1, beqns::theneqns1, eqns);
      then
        (eqnslst1, eqns1, eqns);
  end match;
end lowerIfEquationAsserts;

protected function lowerIfEquationAsserts1 "author: Frenkel TUD 2012-10
  helper for lowerIfEquationAsserts"
  input list<DAE.Element> brancheqns;
  input Option<DAE.Exp> condition;
  input list<DAE.Exp> conditions "reversed";
  input list<DAE.Element> brancheqns1;
  input list<DAE.Element> inEqns;
  output list<DAE.Element> obrancheqns;
  output list<DAE.Element> outEqns;
algorithm
  (obrancheqns, outEqns) := match(brancheqns, condition)
    local
      DAE.Exp e, exp, cond, msg, level;
      DAE.Element eqn;
      list<DAE.Element> eqns, beqns;
      DAE.ElementSource source;
    case ({}, _)
      then
        (listReverse(brancheqns1), inEqns);
    case (DAE.ASSERT(condition=cond, message=msg, level=level, source=source)::eqns, NONE())
      algorithm
        e := List.fold(conditions, makeIfExp, cond);
        (beqns, eqns) :=  lowerIfEquationAsserts1(eqns, condition, conditions, brancheqns1, DAE.ASSERT(e, msg, level, source)::inEqns);
      then
        (beqns, eqns);
    case (DAE.ASSERT(condition=cond, message=msg, level=level, source=source)::eqns, SOME(e))
      algorithm
        e := DAE.IFEXP(e, cond, DAE.BCONST(true));
        e := List.fold(conditions, makeIfExp, e);
        (beqns, eqns) := lowerIfEquationAsserts1(eqns, condition, conditions, brancheqns1, DAE.ASSERT(e, msg, level, source)::inEqns);
      then
        (beqns, eqns);
    case (DAE.INITIAL_ASSERT(condition=cond, message=msg, level=level, source=source)::eqns, NONE())
      algorithm
        e := List.fold(conditions, makeIfExp, cond);
        (beqns, eqns) := lowerIfEquationAsserts1(eqns, condition, conditions, brancheqns1, DAE.INITIAL_ASSERT(e, msg, level, source)::inEqns);
      then
        (beqns, eqns);
    case (DAE.INITIAL_ASSERT(condition=cond, message=msg, level=level, source=source)::eqns, SOME(e))
      algorithm
        e := DAE.IFEXP(e, cond, DAE.BCONST(true));
        e := List.fold(conditions, makeIfExp, e);
        (beqns, eqns) := lowerIfEquationAsserts1(eqns, condition, conditions, brancheqns1, DAE.INITIAL_ASSERT(e, msg, level, source)::inEqns);
      then
        (beqns, eqns);
    case (DAE.TERMINATE(message=msg, source=source)::eqns, NONE())
      algorithm
        e := List.fold(conditions, makeIfExp, DAE.BCONST(true));
        (beqns, eqns) :=  lowerIfEquationAsserts1(eqns, condition, conditions, brancheqns1, DAE.ALGORITHM(DAE.ALGORITHM_STMTS({DAE.STMT_IF(e, {DAE.STMT_TERMINATE(msg, source)}, DAE.NOELSE(), source)}), source)::inEqns);
      then
        (beqns, eqns);
    case (DAE.TERMINATE(message=msg, source=source)::eqns, SOME(e))
      algorithm
        e := List.fold(conditions, makeIfExp, e);
        (beqns, eqns) := lowerIfEquationAsserts1(eqns, condition, conditions, brancheqns1, DAE.ALGORITHM(DAE.ALGORITHM_STMTS({DAE.STMT_IF(e, {DAE.STMT_TERMINATE(msg, source)}, DAE.NOELSE(), source)}), source)::inEqns);
      then
        (beqns, eqns);
    case (DAE.NORETCALL(exp=exp, source=source)::eqns, NONE())
      algorithm
        // _ = List.fold(conditions, makeIfExp, DAE.BCONST(true)); // TODO: Does this do anything?
        (beqns, eqns) := lowerIfEquationAsserts1(eqns, condition, conditions, brancheqns1, DAE.ALGORITHM(DAE.ALGORITHM_STMTS({DAE.STMT_IF(exp, {DAE.STMT_NORETCALL(exp, source)}, DAE.NOELSE(), source)}), source)::inEqns);
      then
        (beqns, eqns);
    case (DAE.NORETCALL(exp=exp, source=source)::eqns, SOME(e))
      algorithm
        e := List.fold(conditions, makeIfExp, e);
        (beqns, eqns) := lowerIfEquationAsserts1(eqns, condition, conditions, brancheqns1, DAE.ALGORITHM(DAE.ALGORITHM_STMTS({DAE.STMT_IF(e, {DAE.STMT_NORETCALL(exp, source)}, DAE.NOELSE(), source)}), source)::inEqns);
      then
        (beqns, eqns);
    case (eqn::eqns, _)
      algorithm
        (beqns, eqns) := lowerIfEquationAsserts1(eqns, condition, conditions, eqn::brancheqns1, inEqns);
      then
        (beqns, eqns);
  end match;
end lowerIfEquationAsserts1;

protected function makeIfExp
  input DAE.Exp cond;
  input DAE.Exp else_;
  output DAE.Exp oExp;
algorithm
  oExp := DAE.IFEXP(cond, DAE.BCONST(true), else_);
end makeIfExp;

protected function lowerExtendedRecordEqns "author: Frenkel TUD 2012-06"
  input list<DAE.Exp> explst1;
  input list<DAE.Exp> explst2;
  input DAE.ElementSource source;
  input BackendDAE.EquationAttributes inEqAttributes;
  input AvlTreePathFunction.Tree functionTree;
  input list<BackendDAE.Equation> inEqns;
  output list<BackendDAE.Equation> outEqns;
algorithm
  outEqns := match(explst1, explst2)
    local
      DAE.Exp e1, e2;
      list<DAE.Exp> elst1, elst2;
      list<BackendDAE.Equation> eqns;
    case({}, {}) then inEqns;
    case(e1::elst1, e2::elst2)
      algorithm
        eqns := lowerExtendedRecordEqn(e1, e2, source, inEqAttributes, functionTree, inEqns);
      then
        lowerExtendedRecordEqns(elst1, elst2, source, inEqAttributes, functionTree, eqns);
  end match;
end lowerExtendedRecordEqns;

protected function lowerExtendedRecordEqn "author: Frenkel TUD 2012-06"
  input DAE.Exp inExp1;
  input DAE.Exp inExp2;
  input DAE.ElementSource source;
  input BackendDAE.EquationAttributes inEqAttributes;
  input AvlTreePathFunction.Tree functionTree;
  input list<BackendDAE.Equation> inEqns;
  output list<BackendDAE.Equation> outEqns;
algorithm
  outEqns := matchcontinue inEqns
    local
      DAE.Type tp;
      Integer size;
      DAE.Dimensions dims;
      list<DAE.Exp> explst1, explst2;
      Boolean b1, b2, b3;

    // a, Record(), CAST(Record())
    case _
      algorithm
        explst1 := Expression.splitRecord(inExp1, Expression.typeof(inExp1));
        explst2 := Expression.splitRecord(inExp2, Expression.typeof(inExp2));
      then
        lowerExtendedRecordEqns(explst1, explst2, source, inEqAttributes, functionTree, inEqns);

    // complex types to complex equations
    case _
      algorithm
        tp := Expression.typeof(inExp1);
        true := DAEUtil.expTypeComplex(tp);
        size := Expression.sizeOf(tp);
      then
        BackendDAE.COMPLEX_EQUATION(size, inExp1, inExp2, source, inEqAttributes)::inEqns;

    // array types to array equations
    case _
      algorithm
        tp := Expression.typeof(inExp1);
        true := DAEUtil.expTypeArray(tp);
        dims := Expression.arrayDimension(tp);
      then
        lowerArrayEqn(dims, inExp1, inExp2, source, inEqAttributes, inEqns);

    // tuple types to complex equations
    case _
      algorithm
        tp := Expression.typeof(inExp1);
        true := Types.isTuple(tp);
        size := Expression.sizeOf(tp);
      then
        BackendDAE.COMPLEX_EQUATION(size, inExp1, inExp2, source, inEqAttributes)::inEqns;

    // other types
    case _
      algorithm
        tp := Expression.typeof(inExp1);
        b1 := DAEUtil.expTypeComplex(tp);
        b2 := DAEUtil.expTypeArray(tp);
        b3 := Types.isTuple(tp);
        false := b1 or b2 or b3;
        //Error.assertionOrAddSourceMessage(not b1, Error.INTERNAL_ERROR, {str}, Absyn.dummyInfo);
      then
        BackendDAE.EQUATION(inExp1, inExp2, source, inEqAttributes)::inEqns;
    else
      algorithm
        // show only on failtrace!
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.traceln("- BackendDAECreate.lowerExtendedRecordEqn failed on: " + ExpressionBasics.printExpStr(inExp1) + " = " + ExpressionBasics.printExpStr(inExp2) + "\n");
      then
        fail();
  end matchcontinue;
end lowerExtendedRecordEqn;

protected function lowerArrayEqn "author: Frenkel TUD 2012-06"
  input DAE.Dimensions dims;
  input DAE.Exp e1;
  input DAE.Exp e2;
  input DAE.ElementSource source;
  input BackendDAE.EquationAttributes inEqAttributes;
  input list<BackendDAE.Equation> iAcc;
  output list<BackendDAE.Equation> outEqsLst;
protected
  list<Integer> dimensions;
  DAE.Type tp;
  Integer recordSize;
algorithm
  tp := Expression.typeof(e1);
  tp := DAEUtil.expTypeElementType(tp);
  if DAEUtil.expTypeComplex(tp) then
    recordSize := Expression.sizeOf(tp);
    dimensions := Expression.dimensionsSizes(dims);
    outEqsLst := BackendDAE.ARRAY_EQUATION(dimensions, e1, e2, source, inEqAttributes,SOME(recordSize))::iAcc;
  elseif (Expression.isArray(e1) or Expression.isMatrix(e1)) and (Expression.isArray(e2) or Expression.isMatrix(e2)) then
    try
      outEqsLst := InlineArrayEquations.scalarArrayEqns(e1, e2, source, inEqAttributes, iAcc);
    else
      outEqsLst := BackendDAE.ARRAY_EQUATION(Expression.dimensionsSizes(dims), e1, e2, source, inEqAttributes, NONE())::iAcc;
    end try;
  else
    dimensions := Expression.dimensionsSizes(dims);
    outEqsLst := BackendDAE.ARRAY_EQUATION(dimensions, e1, e2, source, inEqAttributes, NONE())::iAcc;
  end if;
end lowerArrayEqn;

protected function createWhenClock
  input Integer whenClkCnt;
  input DAE.Exp e;
  input list<BackendDAE.Equation> inEqs;
  input list<BackendDAE.Var> inVars;
  output list<BackendDAE.Equation> outEqs;
  output list<BackendDAE.Var> outVars;
  output BackendDAE.EquationAttributes outEqAttrs;
protected
  DAE.ComponentRef cr;
algorithm
  cr := DAE.CREF_IDENT(BackendDAE.WHENCLK_PRREFIX + intString(whenClkCnt), DAE.T_CLOCK_DEFAULT, {});
  outVars := BackendDAE.VAR (
                  varName = cr, varKind = BackendDAE.VARIABLE(),
                  varDirection = DAE.BIDIR(), varParallelism = DAE.NON_PARALLEL(),
                  varType = DAE.T_CLOCK_DEFAULT, bindExp = NONE(), tplExp = NONE(),
                  arryDim = {}, source = DAE.emptyElementSource,
                  values = NONE(), tearingSelectOption = SOME(BackendDAE.DEFAULT()), hideResult = NONE(),
                  comment = NONE(), connectorType = DAE.NON_CONNECTOR(), unreplaceable = true, initNonlinear = false, encrypted = false) :: inVars;
  outEqs := BackendDAE.EQUATION( exp = DAE.CREF(componentRef = cr, ty = DAE.T_CLOCK_DEFAULT),
                                scalar = e,  source = DAE.emptyElementSource,
                                attr = BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC ) :: inEqs;
  outEqAttrs := BackendEquation.defaultClockedEqAttr(whenClkCnt);
end createWhenClock;


protected function lowerWhenEqn
"This function lowers a when eqn."
  input DAE.Element inElement;
  input AvlTreePathFunction.Tree functionTree;
  input list<BackendDAE.Equation> inEquationLst;
  input list<BackendDAE.Equation> inREquationLst;
  input list<BackendDAE.Var> inVars;
  output list<BackendDAE.Equation> outEquationLst;
  output list<BackendDAE.Equation> outREquationLst;
  output list<BackendDAE.Var> outVars = inVars;
protected
  //Inline.Functiontuple fns = (SOME(functionTree), {DAE.NORM_INLINE()});
  Integer numErrors = Error.getNumErrorMessages();
algorithm
  (outEquationLst, outREquationLst):= matchcontinue inElement
    local
      list<BackendDAE.Equation> res, rEqns;
      list<BackendDAE.Equation> trueEqnLst;
      list<BackendDAE.Equation> trueREqns;
      DAE.Exp cond;
      list<DAE.Element> eqnl;
      DAE.Element elsePart;
      String  str;
      DAE.ElementSource source;

    case DAE.WHEN_EQUATION(condition = cond, equations = eqnl, elsewhen_ = NONE(), source = source)
      algorithm
        (DAE.PARTIAL_EQUATION(cond), _) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.PARTIAL_EQUATION(cond),source);
        (res, rEqns, outVars) := lowerWhenEqn2(listReverse(eqnl), cond, functionTree, {}, {}, outVars);
        res := mergeWhenBranches(inEquationLst, res);
        rEqns := mergeWhenCalls(inREquationLst, rEqns, cond, source);
      then
        (res, rEqns);


    case DAE.WHEN_EQUATION(condition = cond, equations = eqnl, elsewhen_ = SOME(elsePart), source = source)
      algorithm
        (DAE.PARTIAL_EQUATION(cond), _) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.PARTIAL_EQUATION(cond),source);
        (trueEqnLst, trueREqns, outVars) := lowerWhenEqn2(listReverse(eqnl), cond, functionTree, {}, {}, outVars);
        res := mergeWhenBranches(inEquationLst, trueEqnLst);
        rEqns := mergeWhenCalls(inREquationLst, trueREqns, cond, source);
        (res, rEqns, outVars) := lowerWhenEqn(elsePart, functionTree, res, rEqns, outVars);
      then
        (res, rEqns);

    else
      algorithm
        // only report an internal error if nothing more specific was reported
        if Error.getNumErrorMessages() == numErrors then
          source := ElementSource.getElementSource(inElement);
          str := "BackendDAECreate.lowerWhenEqn: equation not handled:\n" +
                DAEDump.dumpElementsStr({inElement});
          Error.addSourceMessage(Error.INTERNAL_ERROR, {str}, ElementSource.getElementSourceFileInfo(source));
        end if;
      then
        fail();
  end matchcontinue;
end lowerWhenEqn;

protected function lowerWhenEqnStmts
  "Function calls, asserts, terminate and reinit inside if-equations of a when
   equation cannot be expressed as when-assignments like the assignments in the
   same branches (lowerWhenIfEqns), so they are collected into a when-algorithm
   with the same conditions and elsewhen chain instead."
  input DAE.Element whenEqn;
  output list<BackendDAE.Equation> algs = {};
protected
  Option<DAE.Statement> stmt;
  DAE.ElementSource source;
algorithm
  stmt := lowerWhenEqnStmts2(whenEqn);
  if isSome(stmt) then
    source := ElementSource.getElementSource(whenEqn);
    algs := {BackendDAE.ALGORITHM(0, DAE.ALGORITHM_STMTS({Util.getOption(stmt)}),
      source, DAE.NOT_EXPAND(), BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC)};
  end if;
end lowerWhenEqnStmts;

protected function lowerWhenEqnStmts2
  input DAE.Element whenEqn;
  output Option<DAE.Statement> stmt;
protected
  list<DAE.Statement> stmts;
  Option<DAE.Statement> elseWhen;
algorithm
  stmt := match whenEqn
    case DAE.WHEN_EQUATION()
      algorithm
        stmts := listReverse(List.fold(whenEqn.equations, lowerWhenIfEqnStmt, {}));
        elseWhen := if isSome(whenEqn.elsewhen_)
          then lowerWhenEqnStmts2(Util.getOption(whenEqn.elsewhen_)) else NONE();
      then
        if listEmpty(stmts) and isNone(elseWhen) then NONE()
        else SOME(DAE.STMT_WHEN(whenEqn.condition, {}, false, stmts, elseWhen, whenEqn.source));
    else NONE();
  end match;
end lowerWhenEqnStmts2;

protected function lowerWhenIfEqnStmt
  "Prepends the statement part of an if-equation inside a when equation, if any.
   Other elements are handled by lowerWhenEqn2."
  input DAE.Element el;
  input output list<DAE.Statement> stmts;
protected
  Option<DAE.Statement> stmt;
algorithm
  stmts := match el
    case DAE.IF_EQUATION()
      algorithm
        stmt := lowerIfEqnStmts(el.condition1, el.equations2, el.equations3, el.source);
      then
        if isSome(stmt) then Util.getOption(stmt) :: stmts else stmts;
    else stmts;
  end match;
end lowerWhenIfEqnStmt;

protected function lowerIfEqnStmts
  "The if-statement with the function calls, asserts, terminate and reinit of
   the branches of an if-equation, NONE() if there are none. Empty branches are
   kept so the else branches stay exclusive."
  input list<DAE.Exp> conditions;
  input list<list<DAE.Element>> branches;
  input list<DAE.Element> elseBranch;
  input DAE.ElementSource source;
  output Option<DAE.Statement> stmt = NONE();
protected
  list<list<DAE.Statement>> stmtsl;
  list<DAE.Statement> stmts;
  list<DAE.Exp> conds;
  DAE.Exp cond;
  DAE.Else else_;
algorithm
  stmtsl := list(lowerEqnsToStmts(b) for b in branches);
  stmts := lowerEqnsToStmts(elseBranch);
  if List.all(stmtsl, listEmpty) and listEmpty(stmts) then
    return;
  end if;
  else_ := if listEmpty(stmts) then DAE.NOELSE() else DAE.ELSE(stmts);
  cond :: conds := listReverse(conditions);
  stmts :: stmtsl := listReverse(stmtsl);
  for c in conds loop
    else_ := DAE.ELSEIF(cond, stmts, else_);
    cond := c;
    stmts :: stmtsl := stmtsl;
  end for;
  stmt := SOME(DAE.STMT_IF(cond, stmts, else_, source));
end lowerIfEqnStmts;

protected function lowerEqnsToStmts
  "The function calls, asserts, terminate and reinit among the given equations
   (recursively for if-equations) as statements, in order."
  input list<DAE.Element> elements;
  output list<DAE.Statement> stmts = {};
protected
  Option<DAE.Statement> stmt;
algorithm
  for el in elements loop
    stmts := match el
      case DAE.NORETCALL() then DAE.STMT_NORETCALL(el.exp, el.source) :: stmts;
      case DAE.ASSERT() then DAE.STMT_ASSERT(el.condition, el.message, el.level, el.source) :: stmts;
      case DAE.TERMINATE() then DAE.STMT_TERMINATE(el.message, el.source) :: stmts;
      case DAE.REINIT() then DAE.STMT_REINIT(Expression.crefExp(el.componentRef), el.exp, el.source) :: stmts;
      case DAE.IF_EQUATION() then lowerWhenIfEqnStmt(el, stmts);
      else stmts;
    end match;
  end for;
  stmts := listReverse(stmts);
end lowerEqnsToStmts;

protected function setReinitStateSelect
  "MLS (version 3.6) section 3.7.5: [The first argument of `reinit`] is
   implicitly defined to have `StateSelect.always`.
   https://github.com/OpenModelica/OpenModelica/issues/13247"
  input list<BackendDAE.Equation> eqns;
  input output BackendDAE.Variables vars;
protected
  Option<BackendDAE.WhenEquation> when_eq;
  list<BackendDAE.WhenOperator> ops;
  Option<list<BackendDAE.Var>> var_opt;
algorithm
  for eq in eqns loop
    when_eq := match eq
      case BackendDAE.WHEN_EQUATION() then SOME(eq.whenEquation);
      else NONE();
    end match;
    while isSome(when_eq) loop
      SOME(BackendDAE.WHEN_STMTS(whenStmtLst = ops, elsewhenPart = when_eq)) := when_eq;
      for op in ops loop
        () := match op
          case BackendDAE.REINIT()
            algorithm
              var_opt := BackendVariable.getVarTryHard(op.stateVar, vars);
              if isSome(var_opt) then
                for var in Util.getOption(var_opt) loop
                  vars := BackendVariable.addVar(BackendVariable.setVarStateSelect(var, DAE.StateSelect.ALWAYS()), vars);
                end for;
              end if;
            then ();
          else ();
        end match;
      end for;
    end while;
  end for;
end setReinitStateSelect;

protected function lowerWhenEqn2
"Helper function to lowerWhenEqn. Lowers the equations inside a when clause"
  input list<DAE.Element> inDAEElementLst "The List of equations inside a when clause";
  input DAE.Exp inCond;
  input AvlTreePathFunction.Tree functionTree;
  input list<BackendDAE.Equation> iEquationLst;
  input list<BackendDAE.Equation> iREquationLst;
  input list<BackendDAE.Var> inVar_lst;
  output list<BackendDAE.Equation> outEquationLst;
  output list<BackendDAE.Equation> outREquationLst;
  output list<BackendDAE.Var> outVar_lst = inVar_lst;
protected
  //Inline.Functiontuple fns = (SOME(functionTree), {DAE.NORM_INLINE()});
algorithm
  (outEquationLst, outREquationLst) := matchcontinue inDAEElementLst
    local
      Integer size;
      list<BackendDAE.Equation> eqnl;
      list<BackendDAE.Equation> reqnl;
      DAE.Exp cre, e, lhs, cond, level;
      DAE.ComponentRef cr, cr2;
      list<DAE.Element> xs, eqns;
      DAE.Element el;
      DAE.ElementSource source;
      DAE.Dimensions ds;
      DAE.Type ty;
      list<DAE.Exp> expl;
      list<list<DAE.Element>> eqnslst;
      HashTableCrToExpSourceTpl.HashTable ht;
      list<tuple<DAE.ComponentRef, tuple<DAE.Exp, DAE.ElementSource>>> crexplst;
      BackendDAE.Equation eq;
      BackendDAE.WhenEquation whenEq;
      BackendDAE.WhenOperator whenOp;

    case {} then (iEquationLst, iREquationLst);
    case DAE.EQUEQUATION(cr1 = cr, cr2 = cr2, source = source)::xs
      algorithm
        e := Expression.crefExp(cr2);
        whenOp := BackendDAE.ASSIGN(Expression.crefExp(cr), e, source);
        whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
        eq := BackendDAE.WHEN_EQUATION(1, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, eq::iEquationLst, iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case DAE.DEFINE(componentRef = cr, exp = e, source = source)::xs
      algorithm
        (e, _) := ExpressionSolve.solve(Expression.crefExp(cr), e, Expression.crefExp(cr), NONE());
        (DAE.PARTIAL_EQUATION(e), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.PARTIAL_EQUATION(e),source);
        whenOp := BackendDAE.ASSIGN(Expression.crefExp(cr), e, source);
        whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
        eq := BackendDAE.WHEN_EQUATION(1, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, eq::iEquationLst, iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    // if a function call includes external functions, it is not allowed to expand the left hand side since the call will be evaluated multiple times. That's an unintended behaviour.
    case DAE.EQUATION(exp = lhs as DAE.TUPLE(), scalar = e, source = source)::xs guard Expression.isTupleCall(e)
      algorithm
        //print("Do not lower equations with function calls that solve tuples "+DAEDump.dumpEquationStr(listHead(inDAEElementLst))+"\n");
        ty := Expression.typeof(lhs);
        size := Expression.sizeOf(ty);
        eq := BackendDAE.WHEN_EQUATION(size, BackendDAE.WHEN_STMTS(inCond, {BackendDAE.ASSIGN(lhs, e, source)},NONE()), source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
        eqnl := eq::iEquationLst;
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, eqnl, iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case DAE.EQUATION(exp = DAE.TUPLE(PR=expl), scalar = e, source = source)::xs
      algorithm
        eqnl := lowerWhenTupleEqn(expl, inCond, e, source, 1, iEquationLst);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, eqnl, iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case (el as DAE.EQUATION(exp = (cre as DAE.CREF()), scalar = e, source = source))::xs algorithm
      try
        e := ExpressionSolve.solve(cre, e, cre, NONE());
      else
        Error.addCompilerError("Failed to solve " + DAEDump.dumpElementsStr({el}));
        fail();
      end try;
      (DAE.PARTIAL_EQUATION(e), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.PARTIAL_EQUATION(e),source);
      whenOp := BackendDAE.ASSIGN(cre, e, source);
      whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
      eq := BackendDAE.WHEN_EQUATION(1, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
      (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, eq::iEquationLst, iREquationLst, outVar_lst);
    then (eqnl, reqnl);

    case DAE.COMPLEX_EQUATION(lhs = (cre as DAE.CREF()), rhs = e, source = source)::xs
      algorithm
        (DAE.EQUALITY_EXPS(_,e), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(cre,e),source);
        size := Expression.sizeOf(Expression.typeof(cre));
        whenOp := BackendDAE.ASSIGN(cre, e, source);
        whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
        eq := BackendDAE.WHEN_EQUATION(size, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, eq::iEquationLst, iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case DAE.COMPLEX_EQUATION(lhs = cre as DAE.TUPLE(PR=expl), rhs = e, source = source)::xs
      algorithm
        (DAE.EQUALITY_EXPS(_,e), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(cre,e),source);
        eqnl := lowerWhenTupleEqn(expl, inCond, e, source, 1, iEquationLst);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, eqnl, iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case DAE.IF_EQUATION(condition1=expl, equations2=eqnslst, equations3=eqns, source = source)::xs
      algorithm
        //(expl, source, _) = Inline.inlineExps(expl, fns, source);
        // transform if eqution
        // if .. then a=.. elseif .. then a=... else a=.. end if;
        // to
        // a=if .. then .. else if .. then else ..;
        ht := HashTableCrToExpSourceTpl.emptyHashTable();
        try
          ht := lowerWhenIfEqnsElse(eqns, functionTree, ht);
          ht := lowerWhenIfEqns(listReverse(expl), listReverse(eqnslst), functionTree, ht);
        else
          // a variable assigned in one branch but not in the others (or no else branch)
          Error.addSourceMessage(Error.WHEN_IF_VARIABLE_MISMATCH, {}, ElementSource.getElementSourceFileInfo(source));
          fail();
        end try;
        crexplst := BaseHashTable.hashTableList(ht);
        eqnl := lowerWhenIfEqns2(crexplst, inCond, source, iEquationLst);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, eqnl, iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case DAE.ARRAY_EQUATION(dimension=ds, exp = (cre as DAE.CREF()), array = e, source = source)::xs
      algorithm
        (DAE.EQUALITY_EXPS(_,e), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(cre,e),source);
        size := List.fold(Expression.dimensionsSizes(ds), intMul, 1);
        whenOp := BackendDAE.ASSIGN(cre, e, source);
        whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
        eq := BackendDAE.WHEN_EQUATION(size, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, eq::iEquationLst, iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case DAE.ARRAY_EQUATION(exp = cre as DAE.TUPLE(PR=expl), array = e, source = source)::xs
      algorithm
        (DAE.EQUALITY_EXPS(_,e), source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(cre,e),source);
        eqnl := lowerWhenTupleEqn(expl, inCond, e, source, 1, iEquationLst);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, eqnl, iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case DAE.ASSERT(condition=cond, message = e, level = level, source = source)::xs
      algorithm
        whenOp := BackendDAE.ASSERT(cond, e, level, source);
        whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
        eq := BackendDAE.WHEN_EQUATION(0, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, iEquationLst, eq::iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case DAE.REINIT(componentRef = cr, exp = e, source = source)::xs
      algorithm
        whenOp := BackendDAE.REINIT(cr, e, source);
        whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
        eq := BackendDAE.WHEN_EQUATION(0, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, iEquationLst, eq::iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case DAE.TERMINATE(message = e, source = source)::xs
      algorithm
        whenOp := BackendDAE.TERMINATE(e, source);
        whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
        eq := BackendDAE.WHEN_EQUATION(0, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, iEquationLst, eq::iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    case DAE.NORETCALL(exp=e, source=source)::xs
      algorithm
        whenOp := BackendDAE.NORETCALL(e, source);
        whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
        eq := BackendDAE.WHEN_EQUATION(0, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, iEquationLst, eq::iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);

    // failure
    case el::_
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.traceln("- BackendDAECreate.lowerWhenEqn2 failed on:" + DAEDump.dumpElementsStr({el}));
      then
        fail();

    // adrpo: 2010-09-26
    // allow to continue when checking the model
    // just ignore this equation.
    case _::xs
      algorithm
        true := Flags.getConfigBool(Flags.CHECK_MODEL);
        (eqnl, reqnl, outVar_lst) := lowerWhenEqn2(xs, inCond, functionTree, iEquationLst, iREquationLst, outVar_lst);
      then
        (eqnl, reqnl);
  end matchcontinue;
end lowerWhenEqn2;

protected function lowerWhenTupleEqn
  input list<DAE.Exp> explst;
  input DAE.Exp inCond;
  input DAE.Exp e;
  input DAE.ElementSource source;
  input Integer i;
  input list<BackendDAE.Equation> iEquationLst;
  output list<BackendDAE.Equation> outEquationLst;
algorithm
  outEquationLst := match explst
    local
      DAE.ComponentRef cr;
      list<DAE.Exp> rest;
      Integer size;
      DAE.Type ty;
      BackendDAE.WhenEquation whenEq;
      BackendDAE.WhenOperator whenOp;

    case {} then iEquationLst;
    case DAE.CREF(componentRef = cr, ty=ty)::rest
      algorithm
        size := Expression.sizeOf(ty);
        whenOp := BackendDAE.ASSIGN(Expression.crefExp(cr), DAE.TSUB(e, i, ty), source);
        whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
      then
        lowerWhenTupleEqn(rest, inCond, e, source, i+1, BackendDAE.WHEN_EQUATION(size, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC) ::iEquationLst);
  end match;
end lowerWhenTupleEqn;

protected function lowerWhenIfEqns2
"author: Frenkel TUD 2012-11
  helper for lowerWhen"
  input list<tuple<DAE.ComponentRef, tuple<DAE.Exp, DAE.ElementSource>>> crexplst;
  input DAE.Exp inCond;
  input DAE.ElementSource iSource;
  input list<BackendDAE.Equation> inEqns;
  output list<BackendDAE.Equation> outEqns;
algorithm
  outEqns := match crexplst
    local
      DAE.ComponentRef cr;
      DAE.Exp e;
      DAE.ElementSource source;
      list<tuple<DAE.ComponentRef, tuple<DAE.Exp, DAE.ElementSource>>> rest;
      Integer size;
      BackendDAE.WhenEquation whenEq;
      BackendDAE.WhenOperator whenOp;

    case {}
      then
        inEqns;
    case (cr, (e, source))::rest
      algorithm
        source := ElementSource.mergeSources(iSource, source);
        size := Expression.sizeOf(Expression.typeof(e));
        whenOp := BackendDAE.ASSIGN(Expression.crefExp(cr), e, source);
        whenEq := BackendDAE.WHEN_STMTS(inCond, {whenOp}, NONE());
      then
       lowerWhenIfEqns2(rest, inCond, iSource, BackendDAE.WHEN_EQUATION(size, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC)::inEqns);
  end match;
end lowerWhenIfEqns2;

protected function lowerWhenIfEqns
"author: Frenkel TUD 2012-11
  helper for lowerWhen"
  input list<DAE.Exp> conditions;
  input list<list<DAE.Element>> theneqns;
  input AvlTreePathFunction.Tree functionTree;
  input HashTableCrToExpSourceTpl.HashTable iHt;
  output HashTableCrToExpSourceTpl.HashTable oHt;
algorithm
  oHt := match(conditions, theneqns)
    local
      HashTableCrToExpSourceTpl.HashTable ht;
      DAE.Exp c;
      list<DAE.Exp> explst;
      list<DAE.Element> eqns;
      list<list<DAE.Element>> rest;
    case ({}, {})
      then
        iHt;
    case (c::explst, eqns::rest)
      algorithm
        ht := lowerWhenIfEqns1(c, eqns, functionTree, iHt);
      then
        lowerWhenIfEqns(explst, rest, functionTree, ht);
  end match;
end lowerWhenIfEqns;

protected function lowerWhenIfEqns1
"author: Frenkel TUD 2012-11
  helper for lowerWhenIfEqns"
  input DAE.Exp condition;
  input list<DAE.Element> brancheqns;
  input AvlTreePathFunction.Tree functionTree;
  input HashTableCrToExpSourceTpl.HashTable iHt;
  output HashTableCrToExpSourceTpl.HashTable oHt;
algorithm
  oHt := match brancheqns
    local
      DAE.ComponentRef cr, cr2;
      DAE.Exp e, exp;
      DAE.ElementSource source, source1;
      HashTableCrToExpSourceTpl.HashTable ht;
      list<DAE.Element> rest, eqns;
      list<list<DAE.Element>> eqnslst;
      list<DAE.Exp> expl;
      list<tuple<DAE.ComponentRef, tuple<DAE.Exp, DAE.ElementSource>>> crexplst;
    case {}
      then
        iHt;
    case DAE.EQUEQUATION(cr1=cr, cr2=cr2, source=source)::rest
      algorithm
        e := Expression.crefExp(cr2);
        false := Expression.expHasCrefNoPreorDer(e, cr);
        (exp, source1) := BaseHashTable.get(cr, iHt);
        exp := DAE.IFEXP(condition, e, exp);
        source := ElementSource.mergeSources(source, source1);
        ht := BaseHashTable.add((cr, (exp, source)), iHt);
      then
        lowerWhenIfEqns1(condition, rest, functionTree, ht);
    case DAE.DEFINE(componentRef=cr, exp=e, source=source)::rest
      algorithm
        false := Expression.expHasCrefNoPreorDer(e, cr);
        (exp, source1) := BaseHashTable.get(cr, iHt);
        exp := DAE.IFEXP(condition, e, exp);
        source := ElementSource.mergeSources(source, source1);
        ht := BaseHashTable.add((cr, (exp, source)), iHt);
      then
        lowerWhenIfEqns1(condition, rest, functionTree, ht);
    case DAE.EQUATION(exp=DAE.CREF(componentRef=cr), scalar=e, source=source)::rest
      algorithm
        false := Expression.expHasCrefNoPreorDer(e, cr);
        (exp, source1) := BaseHashTable.get(cr, iHt);
        exp := DAE.IFEXP(condition, e, exp);
        source := ElementSource.mergeSources(source, source1);
        ht := BaseHashTable.add((cr, (exp, source)), iHt);
      then
        lowerWhenIfEqns1(condition, rest, functionTree, ht);
    case DAE.COMPLEX_EQUATION(lhs=DAE.CREF(componentRef=cr), rhs=e, source=source)::rest
      algorithm
        false := Expression.expHasCrefNoPreorDer(e, cr);
        (exp, source1) := BaseHashTable.get(cr, iHt);
        exp := DAE.IFEXP(condition, e, exp);
        source := ElementSource.mergeSources(source, source1);
        ht := BaseHashTable.add((cr, (exp, source)), iHt);
      then
        lowerWhenIfEqns1(condition, rest, functionTree, ht);
    case DAE.ARRAY_EQUATION(exp=DAE.CREF(componentRef=cr), array=e, source=source)::rest
      algorithm
        false := Expression.expHasCrefNoPreorDer(e, cr);
        (exp, source1) := BaseHashTable.get(cr, iHt);
        exp := DAE.IFEXP(condition, e, exp);
        source := ElementSource.mergeSources(source, source1);
        ht := BaseHashTable.add((cr, (exp, source)), iHt);
      then
        lowerWhenIfEqns1(condition, rest, functionTree, ht);
    case DAE.IF_EQUATION(condition1=expl, equations2=eqnslst, equations3=eqns, source = source)::rest
      algorithm
        ht := HashTableCrToExpSourceTpl.emptyHashTable();
        ht := lowerWhenIfEqnsElse(eqns, functionTree, ht);
        ht := lowerWhenIfEqns(listReverse(expl), listReverse(eqnslst), functionTree, ht);
        crexplst := BaseHashTable.hashTableList(ht);
        ht := lowerWhenIfEqnsMergeNestedIf(crexplst, condition, source, iHt);
      then
        lowerWhenIfEqns1(condition, rest, functionTree, ht);
    // collected into a when-algorithm by lowerWhenEqnStmts
    case DAE.NORETCALL()::rest then lowerWhenIfEqns1(condition, rest, functionTree, iHt);
    case DAE.ASSERT()::rest then lowerWhenIfEqns1(condition, rest, functionTree, iHt);
    case DAE.TERMINATE()::rest then lowerWhenIfEqns1(condition, rest, functionTree, iHt);
    case DAE.REINIT()::rest then lowerWhenIfEqns1(condition, rest, functionTree, iHt);
  end match;
end lowerWhenIfEqns1;

protected function lowerWhenIfEqnsMergeNestedIf
"author: Frenkel TUD 2012-11
  helper for lowerWhenIfEqns"
  input list<tuple<DAE.ComponentRef, tuple<DAE.Exp, DAE.ElementSource>>> crexplst;
  input DAE.Exp inCond;
  input DAE.ElementSource iSource;
  input HashTableCrToExpSourceTpl.HashTable iHt;
  output HashTableCrToExpSourceTpl.HashTable oHt;
algorithm
  oHt := match crexplst
    local
      DAE.ComponentRef cr;
      DAE.Exp e, exp;
      DAE.ElementSource source;
      list<tuple<DAE.ComponentRef, tuple<DAE.Exp, DAE.ElementSource>>> rest;
      HashTableCrToExpSourceTpl.HashTable ht;
    case {}
      then
        iHt;
    case (cr, (e, source))::rest
      algorithm
        (exp, _) := BaseHashTable.get(cr, iHt);
        exp := DAE.IFEXP(inCond, e, exp);
        source := ElementSource.mergeSources(iSource, source);
        ht := BaseHashTable.add((cr, (exp, source)), iHt);
      then
       lowerWhenIfEqnsMergeNestedIf(rest, inCond, iSource, ht);
  end match;
end lowerWhenIfEqnsMergeNestedIf;

protected function lowerWhenIfEqnsElse
"author: Frenkel TUD 2012-11
  helper for lowerWhenIfEqns"
  input list<DAE.Element> elseenqs;
  input AvlTreePathFunction.Tree functionTree;
  input HashTableCrToExpSourceTpl.HashTable iHt;
  output HashTableCrToExpSourceTpl.HashTable oHt;
algorithm
  oHt := match elseenqs
    local
      DAE.ComponentRef cr, cr2;
      DAE.Exp e;
      DAE.ElementSource source;
      HashTableCrToExpSourceTpl.HashTable ht;
      list<DAE.Element> rest, eqns;
      list<list<DAE.Element>> eqnslst;
      list<DAE.Exp> expl;
    case {}
      then
        iHt;
    case DAE.EQUEQUATION(cr1=cr, cr2=cr2, source=source)::rest guard not BaseHashTable.hasKey(cr, iHt)
      algorithm
        e := Expression.crefExp(cr2);
        false := Expression.expHasCrefNoPreorDer(e, cr);
        ht := BaseHashTable.add((cr, (e, source)), iHt);
      then
        lowerWhenIfEqnsElse(rest, functionTree, ht);
    case DAE.DEFINE(componentRef=cr, exp=e, source=source)::rest guard not BaseHashTable.hasKey(cr, iHt)
      algorithm
        false := Expression.expHasCrefNoPreorDer(e, cr);
        ht := BaseHashTable.add((cr, (e, source)), iHt);
      then
        lowerWhenIfEqnsElse(rest, functionTree, ht);
    case DAE.EQUATION(exp=DAE.CREF(componentRef=cr), scalar=e, source=source)::rest guard not BaseHashTable.hasKey(cr, iHt)
      algorithm
        false := Expression.expHasCrefNoPreorDer(e, cr);
        ht := BaseHashTable.add((cr, (e, source)), iHt);
      then
        lowerWhenIfEqnsElse(rest, functionTree, ht);
    case DAE.COMPLEX_EQUATION(lhs=DAE.CREF(componentRef=cr), rhs=e, source=source)::rest guard not BaseHashTable.hasKey(cr, iHt)
      algorithm
        false := Expression.expHasCrefNoPreorDer(e, cr);
        ht := BaseHashTable.add((cr, (e, source)), iHt);
      then
        lowerWhenIfEqnsElse(rest, functionTree, ht);
    case DAE.ARRAY_EQUATION(exp=DAE.CREF(componentRef=cr), array=e, source=source)::rest guard not BaseHashTable.hasKey(cr, iHt)
      algorithm
        false := Expression.expHasCrefNoPreorDer(e, cr);
        ht := BaseHashTable.add((cr, (e, source)), iHt);
      then
        lowerWhenIfEqnsElse(rest, functionTree, ht);
    case DAE.IF_EQUATION(condition1=expl, equations2=eqnslst, equations3=eqns)::rest
      algorithm
        ht := lowerWhenIfEqnsElse(eqns, functionTree, iHt);
        ht := lowerWhenIfEqns(listReverse(expl), listReverse(eqnslst), functionTree, ht);
      then
        lowerWhenIfEqnsElse(rest, functionTree, ht);
    // collected into a when-algorithm by lowerWhenEqnStmts
    case DAE.NORETCALL()::rest then lowerWhenIfEqnsElse(rest, functionTree, iHt);
    case DAE.ASSERT()::rest then lowerWhenIfEqnsElse(rest, functionTree, iHt);
    case DAE.TERMINATE()::rest then lowerWhenIfEqnsElse(rest, functionTree, iHt);
    case DAE.REINIT()::rest then lowerWhenIfEqnsElse(rest, functionTree, iHt);
  end match;
end lowerWhenIfEqnsElse;

protected function mergeWhenBranches
  "Merges the assignments of a branch of a when-equation and the ones of the
   next branch. If the branches do not assign the variables in the same groups,
   e.g. (a, b) = f(x) and a = 1; b = 2, then all assignments of such a group
   are put into one equation."
  input list<BackendDAE.Equation> trueEqns;
  input list<BackendDAE.Equation> elseEqns;
  output list<BackendDAE.Equation> eqns = {};
protected
  UnorderedMap<DAE.ComponentRef, DAE.Exp> assigned;
  UnorderedSet<DAE.ComponentRef> crefs;
  list<BackendDAE.Equation> todo = {}, trueRest = {}, elseRest = elseEqns, group, elseGroup, found, elseFound;
  BackendDAE.Equation eqn;
  BackendDAE.WhenEquation elsePart;
algorithm
  if listEmpty(trueEqns) or listEmpty(elseEqns) then
    eqns := listAppend(trueEqns, elseEqns);
    return;
  end if;

  assigned := UnorderedMap.new<DAE.Exp>(ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqualNoStringCompare);
  for eq in elseEqns loop
    for op in whenEqnOperators(eq) loop
      for cr in whenOperatorCrefs(op) loop
        UnorderedMap.add(cr, whenOperatorLhs(op), assigned);
      end for;
    end for;
  end for;

  for eq in trueEqns loop
    if List.any(whenEqnOperators(eq), function isAssignedInOtherGroup(assigned = assigned)) then
      todo := eq :: todo;
    else
      trueRest := eq :: trueRest;
    end if;
  end for;

  while not listEmpty(todo) loop
    eqn :: todo := todo;
    crefs := UnorderedSet.new(ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqualNoStringCompare);
    found := {eqn};
    elseFound := {};
    group := {};
    elseGroup := {};
    while not (listEmpty(found) and listEmpty(elseFound)) loop
      group := listAppend(found, group);
      elseGroup := listAppend(elseFound, elseGroup);
      for eq in listAppend(found, elseFound) loop
        for cr in whenEqnCrefs(eq) loop
          UnorderedSet.add(cr, crefs);
        end for;
      end for;
      (found, todo) := List.splitOnTrue(todo, function whenEqnAssignsAny(crefs = crefs));
      (elseFound, elseRest) := List.splitOnTrue(elseRest, function whenEqnAssignsAny(crefs = crefs));
    end while;
    BackendDAE.WHEN_EQUATION(whenEquation = elsePart) := groupWhenEqns(elseGroup);
    eqn := groupWhenEqns(group);
    eqns := match eqn
      case BackendDAE.WHEN_EQUATION()
        algorithm
          eqn.whenEquation := BackendEquation.setWhenElsePart(eqn.whenEquation, elsePart);
        then eqn :: eqns;
    end match;
  end while;

  eqns := listAppend(eqns, mergeWhenEqns(listReverse(trueRest), elseRest, {}));
end mergeWhenBranches;

protected function mergeWhenCalls
  "Adds the reinit, assert, terminate and calls of a branch of a when-equation
   to the equation of the branches before it. A branch without them is kept,
   because its condition has priority."
  input list<BackendDAE.Equation> previous "one equation, or none for the first branch";
  input list<BackendDAE.Equation> calls;
  input DAE.Exp condition;
  input DAE.ElementSource source;
  output list<BackendDAE.Equation> merged;
protected
  BackendDAE.WhenEquation whenEq;
algorithm
  whenEq := BackendDAE.WHEN_STMTS(condition, List.flatten(list(whenEqnOperators(eq) for eq in calls)), NONE());
  merged := match previous
    local
      BackendDAE.Equation eqn;
    case {eqn as BackendDAE.WHEN_EQUATION()} algorithm
      eqn.whenEquation := BackendEquation.setWhenElsePart(eqn.whenEquation, whenEq);
    then {eqn};
    else {BackendDAE.WHEN_EQUATION(0, whenEq, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC)};
  end match;
end mergeWhenCalls;

protected function hasWhenOperators
  input BackendDAE.Equation eqn;
  output Boolean b;
protected
  BackendDAE.WhenEquation whenEq;
algorithm
  b := match eqn
    case BackendDAE.WHEN_EQUATION(whenEquation = whenEq) then hasWhenOperators2(whenEq);
    else true;
  end match;
end hasWhenOperators;

protected function hasWhenOperators2
  input BackendDAE.WhenEquation whenEq;
  output Boolean b;
algorithm
  b := match whenEq
    case BackendDAE.WHEN_STMTS()
      then not listEmpty(whenEq.whenStmtLst) or Util.applyOptionOrDefault(whenEq.elsewhenPart, hasWhenOperators2, false);
  end match;
end hasWhenOperators2;

protected function whenEqnOperators
  input BackendDAE.Equation eqn;
  output list<BackendDAE.WhenOperator> ops;
algorithm
  ops := match eqn
    case BackendDAE.WHEN_EQUATION(whenEquation = BackendDAE.WHEN_STMTS(whenStmtLst = ops)) then ops;
    else {};
  end match;
end whenEqnOperators;

protected function whenOperatorLhs
  input BackendDAE.WhenOperator op;
  output DAE.Exp lhs;
algorithm
  BackendDAE.ASSIGN(left = lhs) := op;
end whenOperatorLhs;

protected function whenOperatorCrefs
  "The scalar variables that the operator assigns."
  input BackendDAE.WhenOperator op;
  output list<DAE.ComponentRef> crefs;
protected
  function lhsCrefs
    input DAE.Exp lhs;
    input output list<DAE.ComponentRef> crefs;
  algorithm
    crefs := match lhs
      case DAE.CREF()
        then if ComponentReference.isWild(lhs.componentRef) then crefs
             else listAppend(ComponentReference.expandCref(lhs.componentRef, true), crefs);
      case DAE.TUPLE() then List.fold(lhs.PR, lhsCrefs, crefs);
      else listAppend(List.flatten(list(ComponentReference.expandCref(cr, true) for cr in Expression.extractCrefsFromExp(lhs))), crefs);
    end match;
  end lhsCrefs;
algorithm
  crefs := match op
    case BackendDAE.ASSIGN() then lhsCrefs(op.left, {});
    else {};
  end match;
end whenOperatorCrefs;

protected function whenEqnCrefs
  input BackendDAE.Equation eqn;
  output list<DAE.ComponentRef> crefs = List.flatten(list(whenOperatorCrefs(op) for op in whenEqnOperators(eqn)));
end whenEqnCrefs;

protected function whenEqnAssignsAny
  input BackendDAE.Equation eqn;
  input UnorderedSet<DAE.ComponentRef> crefs;
  output Boolean b = List.any(whenEqnCrefs(eqn), function UnorderedSet.contains(set = crefs));
end whenEqnAssignsAny;

protected function isAssignedInOtherGroup
  input BackendDAE.WhenOperator op;
  input UnorderedMap<DAE.ComponentRef, DAE.Exp> assigned;
  output Boolean b = false;
protected
  Option<DAE.Exp> lhs;
algorithm
  for cr in whenOperatorCrefs(op) loop
    lhs := UnorderedMap.get(cr, assigned);
    if isSome(lhs) and not ExpressionBasics.expEqual(whenOperatorLhs(op), Util.getOption(lhs)) then
      b := true;
      return;
    end if;
  end for;
end isAssignedInOtherGroup;

protected function groupWhenEqns
  "Puts the assignments of several when-equations with the same conditions into one equation."
  input list<BackendDAE.Equation> eqns;
  output BackendDAE.Equation eqn;
protected
  list<BackendDAE.WhenEquation> parts = {};
  Integer size = 0;
algorithm
  for eq in eqns loop
    () := match eq
      case BackendDAE.WHEN_EQUATION()
        algorithm
          size := size + eq.size;
          parts := eq.whenEquation :: parts;
        then ();
    end match;
  end for;
  eqn := match listHead(eqns)
    case eqn as BackendDAE.WHEN_EQUATION()
      algorithm
        eqn.size := size;
        eqn.whenEquation := groupWhenParts(listReverse(parts));
      then eqn;
  end match;
end groupWhenEqns;

protected function groupWhenParts
  input list<BackendDAE.WhenEquation> parts;
  output BackendDAE.WhenEquation part;
protected
  DAE.Exp cond;
  list<BackendDAE.WhenOperator> ops;
  list<list<BackendDAE.WhenOperator>> opsl = {};
  Option<BackendDAE.WhenEquation> elsePart;
  list<BackendDAE.WhenEquation> elseParts = {};
algorithm
  BackendDAE.WHEN_STMTS(condition = cond) := listHead(parts);
  for p in parts loop
    BackendDAE.WHEN_STMTS(whenStmtLst = ops, elsewhenPart = elsePart) := p;
    opsl := ops :: opsl;
    if isSome(elsePart) then
      elseParts := Util.getOption(elsePart) :: elseParts;
    end if;
  end for;
  elsePart := if listEmpty(elseParts) then NONE() else SOME(groupWhenParts(listReverse(elseParts)));
  part := BackendDAE.WHEN_STMTS(cond, sortWhenOperators(List.flatten(listReverse(opsl))), elsePart);
end groupWhenParts;

protected function sortWhenOperators
  "Sorts the assignments of a branch, so that a variable is assigned before it is used."
  input list<BackendDAE.WhenOperator> ops;
  output list<BackendDAE.WhenOperator> sorted = {};
protected
  list<BackendDAE.WhenOperator> ready, rest = ops;
  UnorderedSet<DAE.ComponentRef> unassigned;
algorithm
  while not listEmpty(rest) loop
    unassigned := UnorderedSet.fromList(List.flatten(list(whenOperatorCrefs(op) for op in rest)),
      ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqualNoStringCompare);
    (ready, rest) := List.splitOnTrue(rest, function isWhenOperatorReady(unassigned = unassigned));
    if listEmpty(ready) then
      Error.addInternalError("The equations of a branch of a when-equation depend on each other:\n"
        + stringDelimitList(list("  " + BackendDump.dumpWhenOperatorStr(op) for op in rest), "\n"), sourceInfo());
      fail();
    end if;
    sorted := listAppend(sorted, ready);
  end while;
end sortWhenOperators;

protected function isWhenOperatorReady
  input BackendDAE.WhenOperator op;
  input UnorderedSet<DAE.ComponentRef> unassigned;
  output Boolean ready;
protected
  DAE.Exp e;
algorithm
  BackendDAE.ASSIGN(right = e) := op;
  (_, ready) := Expression.traverseExpTopDown(e, function usesNoCrefOf(crefs = unassigned), true);
end isWhenOperatorReady;

protected function usesNoCrefOf
  input output DAE.Exp exp;
  input UnorderedSet<DAE.ComponentRef> crefs;
  output Boolean cont;
  input output Boolean ready;
algorithm
  (cont, ready) := match exp
    case _ guard not ready then (false, ready);
    case DAE.CALL(path = Absyn.IDENT("pre")) then (false, ready);
    case DAE.CREF()
      then (true, not List.any(ComponentReference.expandCref(
        if Expression.subscriptConstants(ComponentReferenceBasics.crefSubs(exp.componentRef)) then exp.componentRef else ComponentReference.crefStripSubs(exp.componentRef), true),
        function UnorderedSet.contains(set = crefs)));
    else (true, ready);
  end match;
end usesNoCrefOf;

protected function mergeWhenEqns
" merges the true part end the elsewhen part of a set of when equations.
   For each equation in trueEqnList, find an equation in elseEqnList solving
   the same variable and put it in the else elseWhenPart of the first equation."
  input list<BackendDAE.Equation> trueEqnList "List of equations in the true part of the when clause.";
  input list<BackendDAE.Equation> elseEqnList "List of equations in the elsewhen part of the when clause.";
  input list<BackendDAE.Equation> inEquationLst;
  output list<BackendDAE.Equation> outEquationLst;
algorithm
  outEquationLst := matchcontinue (trueEqnList, elseEqnList, inEquationLst)
    local
      DAE.Exp cond;
      BackendDAE.Equation res, inEqn;
      list<BackendDAE.Equation> trueEqns, elseEqnsRest, result;
      DAE.ElementSource source;
      Integer size;
      BackendDAE.EquationAttributes attr;
      list<BackendDAE.WhenOperator> whenStmtLst;
      BackendDAE.WhenEquation whenEq, whenEqRes;
      Option<BackendDAE.WhenEquation> whenElsePart;
      Boolean added;

    case ({}, {}, _)
    then inEquationLst;

    case (_, {}, {})
    then trueEqnList;

    case ({}, _, {})
    then elseEqnList;

    case ({}, _, _)
    then listAppend(inEquationLst, elseEqnList);

    case (_, {}, _)
    then listAppend(inEquationLst, trueEqnList);

    case ((inEqn as BackendDAE.WHEN_EQUATION(size=size, whenEquation=(whenEq as BackendDAE.WHEN_STMTS(condition=cond, whenStmtLst = whenStmtLst, elsewhenPart=whenElsePart)), source=source, attr=attr))::trueEqns, _, _)
      algorithm
        //print(" Start mergeWhen: \n" + BackendDump.equationString(inEqn) + "\n");
        result := inEquationLst;
        elseEqnsRest := {};
        added := false;
        for eqn in elseEqnList loop
          //print(" check when equation: \n" + BackendDump.equationString(eqn) + "\n");
          () := match eqn
            local
              BackendDAE.WhenEquation eq;
              list<BackendDAE.WhenOperator> whenStmtLst2;
            case BackendDAE.WHEN_EQUATION(whenEquation=eq as BackendDAE.WHEN_STMTS(whenStmtLst=whenStmtLst2) ) algorithm
              for elem in whenStmtLst loop
                () := match elem
                  local
                    DAE.Exp eleft;
                  case BackendDAE.ASSIGN(left=eleft) algorithm
                    for stmt in whenStmtLst2 loop
                      () := matchcontinue stmt
                        local
                          DAE.Exp eleft2;
                        case BackendDAE.ASSIGN(left=eleft2) algorithm
                          true := ExpressionBasics.expEqual(eleft, eleft2);
                          //print(" added when else case: \n" + BackendDump.whenEquationString(eq, true) + "\n");
                          whenEqRes := BackendEquation.setWhenElsePart(whenEq, eq);
                          res := BackendDAE.WHEN_EQUATION(size, whenEqRes, source, attr);
                          result := res::result;
                          added := true;
                        then ();
                        else algorithm
                          elseEqnsRest := eqn::elseEqnsRest;
                        then ();
                      end matchcontinue;
                    end for;
                  then ();
                  else ();
                end match;
              end for;
            then ();
            else algorithm
              res := BackendDAE.WHEN_EQUATION(size, BackendDAE.WHEN_STMTS(cond, whenStmtLst, whenElsePart), source, attr);
              result := res::result;
            then ();
          end match;
        end for;
        if not added then
          result := inEqn::result;
        end if;
        //print("Result: :\n");
        //BackendDump.printEquationList(result);
        result := mergeWhenEqns(trueEqns, elseEqnsRest, result);
      then result;

    else algorithm
      Error.addMessage(Error.INTERNAL_ERROR, {"BackendDAECreate.mergeWhenEqns: Error in mergeWhenEqns."});
    then fail();
  end matchcontinue;
end mergeWhenEqns;

protected function lowerTupleAssignment
  "Used by lower2 to split a tuple-tuple assignment into one equation for each
  tuple-element"
  input list<DAE.Exp> target_expl;
  input list<DAE.Exp> source_expl;
  input DAE.ElementSource inEq_source;
  input AvlTreePathFunction.Tree funcs;
  input list<BackendDAE.Equation> iEqns;
  output list<BackendDAE.Equation> oEqns;
algorithm
  oEqns := match(target_expl, source_expl)
    local
      DAE.Exp target, source;
      list<DAE.Exp> rest_targets, rest_sources;
      list<BackendDAE.Equation> eqns;
      DAE.ElementSource eq_source;

    case ({}, {}) then iEqns;
    // skip CREF(WILD())
    case (DAE.CREF(componentRef = DAE.WILD())::rest_targets, _::rest_sources)
      then
        lowerTupleAssignment(rest_targets, rest_sources, inEq_source, funcs, iEqns);
    // case for complex equations, array equations and equations
    case (target::rest_targets, source::rest_sources)
      algorithm
        (DAE.EQUALITY_EXPS(target,source), eq_source) := ExpressionSimplify.simplifyAddSymbolicOperation(DAE.EQUALITY_EXPS(target,source),inEq_source);
        eqns := lowerExtendedRecordEqn(target, source, inEq_source, BackendDAE.EQ_ATTR_DEFAULT_UNKNOWN, funcs, iEqns);
      then
        lowerTupleAssignment(rest_targets, rest_sources, eq_source, funcs, eqns);
  end match;
end lowerTupleAssignment;

/*
 *   lower algorithms
 */

protected function lowerAlgorithm
"Helper function to lower2.
  Transforms a DAE.Element to BackEnd.ALGORITHM.
NOTE: inCrefExpansionStrategy is needed if we translate equations to algorithms as
      we should not expand array crefs to full dimensions in that case because that
      is wrong. Expansion of array crefs to full dimensions SHOULD HAPPEN ONLY IN REAL FULL ALGORITHMS!"
  input DAE.Element inElement;
  input AvlTreePathFunction.Tree functionTree;
  input list<BackendDAE.Equation> inEquations;
  input list<BackendDAE.Equation> inREquations;
  input list<BackendDAE.Equation> inIEquations;
  input DAE.Expand inCrefExpansion "this is needed if we translate equations to algorithms as we should not expand array crefs to full dimensions in that case";
  input Boolean inInitialization;
  output list<BackendDAE.Equation> outEquations;
  output list<BackendDAE.Equation> outREquations;
  output list<BackendDAE.Equation> outIEquations;
algorithm
  (outEquations, outREquations, outIEquations) :=  matchcontinue inElement
    local
      DAE.Exp cond, msg, level,e;
      DAE.Algorithm alg;
      DAE.ElementSource source;
      Integer size;
      list<DAE.ComponentRef> crefLst;
      String str;
      list<BackendDAE.Equation> eqns, reqns, ieqns;
      BackendDAE.EquationAttributes eqAttributes = if inInitialization then BackendDAE.EQ_ATTR_DEFAULT_INITIAL else BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC;

    // skip empty algorithms
    case DAE.ALGORITHM(algorithm_=DAE.ALGORITHM_STMTS(statementLst={}))
    then (inEquations, inREquations, inIEquations);

    // skip empty initial algorithms
    case DAE.INITIALALGORITHM(algorithm_=DAE.ALGORITHM_STMTS(statementLst={}))
    then (inEquations, inREquations, inIEquations);

    case DAE.ALGORITHM(algorithm_=alg, source=source) algorithm
      // calculate the size of the algorithm by collecting the left hand sites of the statemens
      crefLst := CheckModel.algorithmOutputs(alg, inCrefExpansion);
      size := listLength(crefLst);
      if inInitialization then
        ieqns := BackendDAE.ALGORITHM(size, alg, source, inCrefExpansion, eqAttributes) :: inIEquations;
        eqns := inEquations;
        reqns := inREquations;
      else
        if size > 0 then
          eqns := BackendDAE.ALGORITHM(size, alg, source, inCrefExpansion, eqAttributes) :: inEquations;
          reqns := inREquations;
        else
          eqns := inEquations;
          reqns := BackendDAE.ALGORITHM(size, alg, source, inCrefExpansion, eqAttributes) :: inREquations;
        end if;
        ieqns := inIEquations;
      end if;
    then (eqns, reqns, ieqns);

    case DAE.INITIALALGORITHM(algorithm_=alg, source=source) algorithm
      // calculate the size of the algorithm by collecting the left hand sites of the statemens
      crefLst := CheckModel.algorithmOutputs(alg, inCrefExpansion);
      size := listLength(crefLst);
    then (inEquations, inREquations, BackendDAE.ALGORITHM(size, alg, source, inCrefExpansion, eqAttributes)::inIEquations);

    // skip asserts with condition=true
    case DAE.ASSERT(condition=DAE.BCONST(true))
    then (inEquations, inREquations, inIEquations);

    case DAE.INITIAL_ASSERT(condition=DAE.BCONST(true))
    then (inEquations, inREquations, inIEquations);

    case DAE.ASSERT(condition=cond, message=msg, level=level, source=source) algorithm
      BackendDAEUtil.checkAssertCondition(cond, msg, level, ElementSource.getElementSourceFileInfo(source));
      alg := DAE.ALGORITHM_STMTS({DAE.STMT_ASSERT(cond, msg, level, source)});
      if inInitialization then
        reqns := inREquations;
        ieqns := BackendDAE.ALGORITHM(0, alg, source, inCrefExpansion, eqAttributes)::inIEquations;
      else
        reqns := BackendDAE.ALGORITHM(0, alg, source, inCrefExpansion, eqAttributes)::inREquations;
        ieqns := inIEquations;
      end if;
    then (inEquations, reqns, ieqns);

    case DAE.INITIAL_ASSERT(condition=cond, message=msg, level=level, source=source) algorithm
      BackendDAEUtil.checkAssertCondition(cond, msg, level, ElementSource.getElementSourceFileInfo(source));
      alg := DAE.ALGORITHM_STMTS({DAE.STMT_ASSERT(cond, msg, level, source)});
    then (inEquations, inREquations, BackendDAE.ALGORITHM(0, alg, source, inCrefExpansion, BackendDAE.EQ_ATTR_DEFAULT_INITIAL)::inIEquations);

    case DAE.TERMINATE(message=msg, source=source)
    then (inEquations, BackendDAE.ALGORITHM(0, DAE.ALGORITHM_STMTS({DAE.STMT_TERMINATE(msg, source)}), source, inCrefExpansion, eqAttributes)::inREquations, inIEquations);

    case DAE.INITIAL_TERMINATE(message=msg, source=source)
    then (inEquations, inREquations, BackendDAE.ALGORITHM(0, DAE.ALGORITHM_STMTS({DAE.STMT_TERMINATE(msg, source)}), source, inCrefExpansion, eqAttributes)::inIEquations);

    case DAE.NORETCALL(exp=e, source=source) algorithm
      alg := DAE.ALGORITHM_STMTS({DAE.STMT_NORETCALL(e, source)});
    then (inEquations, BackendDAE.ALGORITHM(0, alg, source, inCrefExpansion, eqAttributes)::inREquations, inIEquations);

    case DAE.INITIAL_NORETCALL(exp=e, source=source) algorithm
      alg := DAE.ALGORITHM_STMTS({DAE.STMT_NORETCALL(e, source)});
    then (inEquations, inREquations, BackendDAE.ALGORITHM(0, alg, source, inCrefExpansion, eqAttributes)::inIEquations);

    else algorithm
      // only report error if no other error is in the queue!
      0 := Error.getNumErrorMessages();
      str := "BackendDAECreate.lowerAlgorithm failed for:\n" + DAEDump.dumpElementsStr({inElement});
      Error.addSourceMessage(Error.INTERNAL_ERROR, {str}, ElementSource.getElementSourceFileInfo(ElementSource.getElementSource(inElement)));
    then fail();
  end matchcontinue;
end lowerAlgorithm;

/*
 *  alias Equations
 */

protected function handleAliasEquations
"author Frenkel TUD 2012-09"
  input list<DAE.Element> iAliasEqns;
  input BackendDAE.Variables iVars;
  input BackendDAE.Variables inGlobalKnownVars;
  input BackendDAE.Variables iExtVars;
  input BackendDAE.Variables iAVars;
  input list<BackendDAE.Equation> iEqns;
  input list<BackendDAE.Equation> iREqns;
  input list<BackendDAE.Equation> iIEqns;
  output BackendDAE.Variables oVars;
  output BackendDAE.Variables outGlobalKnownVars;
  output BackendDAE.Variables oExtVars;
  output BackendDAE.Variables oAVars;
  output list<BackendDAE.Equation> oEqns;
  output list<BackendDAE.Equation> oREqns;
  output list<BackendDAE.Equation> oIEqns;
algorithm
  (oVars, outGlobalKnownVars, oExtVars, oAVars, oEqns, oREqns, oIEqns) :=
  match iAliasEqns
    local
      BackendDAE.Variables vars, globalKnownVars, extvars, avars;
      list<BackendDAE.Equation> eqns, reqns, ieqns;
    case {} then (iVars, inGlobalKnownVars, iExtVars, iAVars, iEqns, iREqns, iIEqns);
    case _
      algorithm
        (vars, globalKnownVars, extvars, avars, eqns, reqns, ieqns) := handleAliasEquations1(iAliasEqns, iVars, inGlobalKnownVars, iExtVars, iAVars, iEqns, iREqns, iIEqns);
      then
        (vars, globalKnownVars, extvars, avars, eqns, reqns, ieqns);
  end match;
end handleAliasEquations;

protected function handleAliasEquations1
"author Frenkel TUD 2012-09"
  input list<DAE.Element> iAliasEqns;
  input BackendDAE.Variables iVars;
  input BackendDAE.Variables inGlobalKnownVars;
  input BackendDAE.Variables iExtVars;
  input BackendDAE.Variables iAVars;
  input list<BackendDAE.Equation> iEqns;
  input list<BackendDAE.Equation> iREqns;
  input list<BackendDAE.Equation> iIEqns;
  output BackendDAE.Variables oVars;
  output BackendDAE.Variables outGlobalKnownVars;
  output BackendDAE.Variables oExtVars;
  output BackendDAE.Variables oAVars;
  output list<BackendDAE.Equation> oEqns;
  output list<BackendDAE.Equation> oREqns;
  output list<BackendDAE.Equation> oIEqns;
protected
  BackendVarTransform.VariableReplacements repl;
algorithm
  repl := BackendVarTransform.emptyReplacements();
  // get alias vars and replacements
  (oVars, outGlobalKnownVars, oExtVars, oAVars, repl, oEqns) := handleAliasEquations2(iAliasEqns, iVars, inGlobalKnownVars, iExtVars, iAVars, repl, iEqns);
  // replace alias bindings
  (oAVars, _) := BackendVariable.traverseBackendDAEVarsWithUpdate(oAVars, replaceAliasVarTraverser, repl);
  // compress vars array
  oVars := BackendVariable.rehashVariables(oVars);
  // perform replacements
  (oEqns, _) := BackendVarTransform.replaceEquations(oEqns, repl, NONE());
  (oREqns, _) := BackendVarTransform.replaceEquations(iREqns, repl, NONE());
  (oIEqns, _) := BackendVarTransform.replaceEquations(iIEqns, repl, NONE());
end handleAliasEquations1;

protected function replaceAliasVarTraverser
  input BackendDAE.Var inVar;
  input BackendVarTransform.VariableReplacements inRepl;
  output BackendDAE.Var outVar;
  output BackendVarTransform.VariableReplacements repl;
algorithm
  (outVar,repl) := matchcontinue (inVar,inRepl)
    local
      BackendDAE.Var v, v1;
      DAE.Exp e, e1;
      Boolean b;
    case (v as BackendDAE.VAR(bindExp=SOME(e)), repl)
      algorithm
        (e1, true) := BackendVarTransform.replaceExp(e, repl, NONE());
        b := Expression.isConst(e1);
        v1 := if not b then BackendVariable.setBindExp(v, SOME(e1)) else v;
      then (v1, repl);
    else (inVar,inRepl);
  end matchcontinue;
end replaceAliasVarTraverser;

protected function handleAliasEquations2
"author Frenkel TUD 2012-09"
  input list<DAE.Element> iAliasEqns;
  input BackendDAE.Variables iVars;
  input BackendDAE.Variables inGlobalKnownVars;
  input BackendDAE.Variables iExtVars;
  input BackendDAE.Variables iAVars;
  input BackendVarTransform.VariableReplacements iRepl;
  input list<BackendDAE.Equation> iEqns;
  output BackendDAE.Variables oVars;
  output BackendDAE.Variables outGlobalKnownVars;
  output BackendDAE.Variables oExtVars;
  output BackendDAE.Variables oAVars;
  output BackendVarTransform.VariableReplacements oRepl;
  output list<BackendDAE.Equation> oEqns;
algorithm
  (oVars, outGlobalKnownVars, oExtVars, oAVars, oRepl, oEqns) := match iAliasEqns
    local
      BackendDAE.Variables vars, globalKnownVars, extvars, avars;
      list<DAE.Element> aliaseqns;
      BackendVarTransform.VariableReplacements repl;
      DAE.ComponentRef cr1, cr2;
      DAE.ElementSource source;
      list<BackendDAE.Equation> eqns;
      DAE.Exp ecr1, ecr2;
    case {} then (iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, iEqns);
    case DAE.EQUEQUATION(cr1=cr1, cr2=cr2, source=source)::aliaseqns
      algorithm
        // perform replacements
        ecr1 := Expression.crefExp(cr1);
        (ecr1, _) := BackendVarTransform.replaceExp(ecr1, iRepl, NONE());
        ecr2 := Expression.crefExp(cr2);
        (ecr2, _) := BackendVarTransform.replaceExp(ecr2, iRepl, NONE());
        // select alias
        (vars, globalKnownVars, extvars, avars, repl, eqns) := selectAlias(ecr1, ecr2, source, iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, iEqns);
        // next
        (vars, globalKnownVars, extvars, avars, repl, eqns) := handleAliasEquations2(aliaseqns, vars, globalKnownVars, extvars, avars, repl, eqns);
      then
        (vars, globalKnownVars, extvars, avars, repl, eqns);
  end match;
end handleAliasEquations2;

protected function selectAlias
  input DAE.Exp exp1;
  input DAE.Exp exp2;
  input DAE.ElementSource source;
  input BackendDAE.Variables iVars;
  input BackendDAE.Variables inGlobalKnownVars;
  input BackendDAE.Variables iExtVars;
  input BackendDAE.Variables iAVars;
  input BackendVarTransform.VariableReplacements iRepl;
  input list<BackendDAE.Equation> iEqns;
  output BackendDAE.Variables oVars;
  output BackendDAE.Variables outGlobalKnownVars;
  output BackendDAE.Variables oExtVars;
  output BackendDAE.Variables oAVars;
  output BackendVarTransform.VariableReplacements oRepl;
  output list<BackendDAE.Equation> oEqns;
algorithm
  (oVars, outGlobalKnownVars, oExtVars, oAVars, oRepl, oEqns) := matchcontinue (exp1, exp2)
    local
      BackendDAE.Variables vars, globalKnownVars, extvars, avars;
      BackendVarTransform.VariableReplacements repl;
      list<BackendDAE.Equation> eqns;
      DAE.ComponentRef cr1, cr2;
      list<DAE.Exp> explst1, explst2;
      list<list<DAE.Exp>> explstlst1, explstlst2;
      list<DAE.ComponentRef> crefs1, crefs2;
      DAE.Dimensions dims1, dims2;
      Integer arrayTyp1, arrayTyp2, i1, i2;
      BackendDAE.Var v1, v2;
    // array array case
    case (DAE.ARRAY(array=explst1), DAE.ARRAY(array=explst2))
      algorithm
        (vars, globalKnownVars, extvars, avars, repl, eqns) := selectAliasLst(explst1, explst2, source, iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, iEqns);
      then
        (vars, globalKnownVars, extvars, avars, repl, eqns);
    // cref-array array case
    case (DAE.CREF(componentRef=cr1, ty=DAE.T_ARRAY(dims = dims1)), DAE.ARRAY(array=explst2))
      algorithm
        crefs1 := ComponentReference.expandArrayCref(cr1, dims1);
        explst1 := List.map(crefs1, Expression.crefExp);
        (vars, globalKnownVars, extvars, avars, repl, eqns) := selectAliasLst(explst1, explst2, source, iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, iEqns);
      then
        (vars, globalKnownVars, extvars, avars, repl, eqns);
    // array cref-array case
    case (DAE.ARRAY(array=explst1), DAE.CREF(componentRef=cr2, ty=DAE.T_ARRAY(dims = dims2)))
      algorithm
        crefs2 := ComponentReference.expandArrayCref(cr2, dims2);
        explst2 := List.map(crefs2, Expression.crefExp);
        (vars, globalKnownVars, extvars, avars, repl, eqns) := selectAliasLst(explst1, explst2, source, iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, iEqns);
      then
        (vars, globalKnownVars, extvars, avars, repl, eqns);
    // cref-array cref-array case
    case (DAE.CREF(componentRef=cr1, ty=DAE.T_ARRAY(dims = dims1)), DAE.CREF(componentRef=cr2, ty=DAE.T_ARRAY(dims = dims2)))
      algorithm
        crefs1 := ComponentReference.expandArrayCref(cr1, dims1);
        explst1 := List.map(crefs1, Expression.crefExp);
        crefs2 := ComponentReference.expandArrayCref(cr2, dims2);
        explst2 := List.map(crefs2, Expression.crefExp);
        (vars, globalKnownVars, extvars, avars, repl, eqns) := selectAliasLst(explst1, explst2, source, iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, iEqns);
      then
        (vars, globalKnownVars, extvars, avars, repl, eqns);

    // matrix matrix case
    case (DAE.MATRIX(matrix=explstlst1), DAE.MATRIX(matrix=explstlst2))
      algorithm
        (vars, globalKnownVars, extvars, avars, repl, eqns) := selectAliasLst(List.flatten(explstlst1), List.flatten(explstlst2), source, iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, iEqns);
      then
        (vars, globalKnownVars, extvars, avars, repl, eqns);
    // scalar case
    case (DAE.CREF(componentRef=cr1), DAE.CREF(componentRef=cr2))
      algorithm
        (v1, i1, arrayTyp1) := getVar(cr1, iVars, inGlobalKnownVars, iExtVars);
        (v2, i2, arrayTyp2) := getVar(cr2, iVars, inGlobalKnownVars, iExtVars);
        (vars, globalKnownVars, extvars, avars, repl) := selectAliasVar(v1, i1, arrayTyp1, exp1, v2, i2, arrayTyp2, exp2, source, iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl);
      then
        (vars, globalKnownVars, extvars, avars, repl, iEqns);
    // complex
    case (_, _)
      algorithm
        // Create a list of crefs from names
        explst1 := Expression.splitRecord(exp1, Expression.typeof(exp1));
        explst2 := Expression.splitRecord(exp2, Expression.typeof(exp2));
        (vars, globalKnownVars, extvars, avars, repl, eqns) := selectAliasLst(explst1, explst2, source, iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, iEqns);
      then
        (vars, globalKnownVars, extvars, avars, repl, eqns);
    // if no alias selectable add as equation
    case (_, _)
      then (iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, BackendDAE.EQUATION(exp1, exp2, source, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC)::iEqns);
  end matchcontinue;
end selectAlias;

protected function getVar
  input DAE.ComponentRef cr;
  input BackendDAE.Variables iVars;
  input BackendDAE.Variables inGlobalKnownVars;
  input BackendDAE.Variables iExtVars;
  output BackendDAE.Var oVar;
  output Integer index;
  output Integer varrArray;
algorithm
  (oVar, index, varrArray) := matchcontinue iExtVars
    local
      BackendDAE.Var v;
      Integer i;
    case _
      algorithm
        (v, i) := BackendVariable.getVarSingle(cr, iVars);
      then
        (v, i, 1);
    case _
      algorithm
        (v, i) := BackendVariable.getVarSingle(cr, inGlobalKnownVars);
      then
        (v, i, 2);
    case _
      algorithm
        (v, i) := BackendVariable.getVarSingle(cr, iExtVars);
      then
        (v, i, 3);
  end matchcontinue;
end getVar;

protected function selectAliasLst
  input list<DAE.Exp> iexplst1;
  input list<DAE.Exp> iexplst2;
  input DAE.ElementSource source;
  input BackendDAE.Variables iVars;
  input BackendDAE.Variables inGlobalKnownVars;
  input BackendDAE.Variables iExtVars;
  input BackendDAE.Variables iAVars;
  input BackendVarTransform.VariableReplacements iRepl;
  input list<BackendDAE.Equation> iEqns;
  output BackendDAE.Variables oVars;
  output BackendDAE.Variables outGlobalKnownVars;
  output BackendDAE.Variables oExtVars;
  output BackendDAE.Variables oAVars;
  output BackendVarTransform.VariableReplacements oRepl;
  output list<BackendDAE.Equation> oEqns;
algorithm
  (oVars, outGlobalKnownVars, oExtVars, oAVars, oRepl, oEqns) := match (iexplst1, iexplst2)
    local
      BackendDAE.Variables vars, globalKnownVars, extvars, avars;
      BackendVarTransform.VariableReplacements repl;
      list<BackendDAE.Equation> eqns;
      DAE.Exp e1, e2;
      list<DAE.Exp> explst1, explst2;
    case ({}, {})
      then
        (iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, iEqns);
    case (e1::explst1, e2::explst2)
      algorithm
        // perform replacements
        (e1, _) := BackendVarTransform.replaceExp(e1, iRepl, NONE());
        (e2, _) := BackendVarTransform.replaceExp(e2, iRepl, NONE());
        // select alias
        (vars, globalKnownVars, extvars, avars, repl, eqns) := selectAlias(e1, e2, source, iVars, inGlobalKnownVars, iExtVars, iAVars, iRepl, iEqns);
        // next
        (vars, globalKnownVars, extvars, avars, repl, eqns) := selectAliasLst(explst1, explst2, source, vars, globalKnownVars, extvars, avars, repl, eqns);
      then
        (vars, globalKnownVars, extvars, avars, repl, eqns);
  end match;
end selectAliasLst;

protected function selectAliasVar
  input BackendDAE.Var v1;
  input Integer index1;
  input Integer arrayIndx1;
  input DAE.Exp e1;
  input BackendDAE.Var v2;
  input Integer index2;
  input Integer arrayIndx2;
  input DAE.Exp e2;
  input DAE.ElementSource source;
  input BackendDAE.Variables iVars;
  input BackendDAE.Variables inGlobalKnownVars;
  input BackendDAE.Variables iExtVars;
  input BackendDAE.Variables iAVars;
  input BackendVarTransform.VariableReplacements iRepl;
  output BackendDAE.Variables oVars;
  output BackendDAE.Variables outGlobalKnownVars;
  output BackendDAE.Variables oExtVars;
  output BackendDAE.Variables oAVars;
  output BackendVarTransform.VariableReplacements oRepl;
algorithm
  (oVars, outGlobalKnownVars, oExtVars, oAVars, oRepl) :=
   match (v1, arrayIndx1, v2, arrayIndx2)
    local
      BackendDAE.Variables vars, globalKnownVars, extvars, avars;
      BackendVarTransform.VariableReplacements repl;
      list<DAE.SymbolicOperation> ops;
      BackendDAE.Var var, avar;
      DAE.ComponentRef cr1, cr2, acr;
      Integer w1, w2, aindx;
      Boolean b, b1, b2;
      DAE.Exp e;
    // state variable
    case (BackendDAE.VAR(varKind=BackendDAE.STATE()), 1, BackendDAE.VAR(varName=cr2), 1)
      algorithm
        // check if replacable
        false := BackendVariable.isStateVar(v2);
        replaceableAlias(v2);
        // merge fixed, start, nominal
        var := BackendVariable.mergeAliasVars(v1, v2, false, inGlobalKnownVars);
        // setAliasType
        ops := ElementSource.getSymbolicTransformations(source);
        avar := BackendVariable.mergeVariableOperations(v2, DAE.SOLVED(cr2, e1)::ops);
        avar := BackendVariable.setBindExp(avar, SOME(e1));
        // remove from vars
        (vars, _) := BackendVariable.removeVar(index2, iVars);
        // add to alias
        avars := BackendVariable.addVar(avar, iAVars);
        // add to vars
        vars := BackendVariable.addVar(var, vars);
        // add replacement
        repl := BackendVarTransform.addReplacement(iRepl, cr2, e1, NONE());
        if Flags.isSet(Flags.DEBUG_ALIAS) then
          BackendDump.debugStrCrefStrExpStr("Alias Equation ", cr2, " = ", e1, " found (4).\n");
        end if;
      then
        (vars, inGlobalKnownVars, iExtVars, avars, repl);
    // state variable
    case (BackendDAE.VAR(varName=cr1), 1, BackendDAE.VAR(varKind=BackendDAE.STATE()), 1)
      algorithm
        // check if replacable
        false := BackendVariable.isStateVar(v1);
        replaceableAlias(v1);
        // merge fixed, start, nominal
        var := BackendVariable.mergeAliasVars(v2, v1, false, inGlobalKnownVars);
        // setAliasType
        ops := ElementSource.getSymbolicTransformations(source);
        avar := BackendVariable.mergeVariableOperations(v1, DAE.SOLVED(cr1, e2)::ops);
        avar := BackendVariable.setBindExp(avar, SOME(e2));
        // remove from vars
        (vars, _) := BackendVariable.removeVar(index1, iVars);
        // add to alias
        avars := BackendVariable.addVar(avar, iAVars);
        // add to vars
        vars := BackendVariable.addVar(var, vars);
        // add replacement
        repl := BackendVarTransform.addReplacement(iRepl, cr1, e2, NONE());
        if Flags.isSet(Flags.DEBUG_ALIAS) then
          BackendDump.debugStrCrefStrExpStr("Alias Equation ", cr1, " = ", e2, " found (4).\n");
        end if;
      then
        (vars, inGlobalKnownVars, iExtVars, avars, repl);
    // var var / state state
    case (BackendDAE.VAR(varName=cr1), 1, BackendDAE.VAR(varName=cr2), 1)
      algorithm
        // check if replacable
        b1 := BackendVariable.isStateVar(v1);
        b2 := BackendVariable.isStateVar(v2);
        true := boolEq(b1, b2);
        replaceableAlias(v1);
        replaceableAlias(v2);
        // calc wights
        w1 := BackendVariable.calcAliasKey(v1);
        w2 := BackendVariable.calcAliasKey(v2);
        b := intGt(w2, w1);
        // select alias
        (acr, avar, aindx, _, _, var, e) := if b then (cr2, v2, index2, e2, cr1, v1, e1) else (cr1, v1, index1, e1, cr2, v2, e2);
        // merge fixed, start, nominal
        var := BackendVariable.mergeAliasVars(var, avar, false, inGlobalKnownVars);
        // setAliasType
        ops := ElementSource.getSymbolicTransformations(source);
        avar := BackendVariable.mergeVariableOperations(avar, DAE.SOLVED(acr, e)::ops);
        avar := BackendVariable.setBindExp(avar, SOME(e));
        avar := if b1 then BackendVariable.setVarKind(avar, BackendDAE.DUMMY_STATE()) else avar;
        // remove from vars
        (vars, _) := BackendVariable.removeVar(aindx, iVars);
        // add to alias
        avars := BackendVariable.addVar(avar, iAVars);
        // add to vars
        vars := BackendVariable.addVar(var, vars);
        // add replacement
        repl := BackendVarTransform.addReplacement(iRepl, acr, e, NONE());
        if Flags.isSet(Flags.DEBUG_ALIAS) then
          BackendDump.debugStrCrefStrExpStr("Alias Equation ", acr, " = ", e, " found (4).\n");
        end if;
      then
        (vars, inGlobalKnownVars, iExtVars, avars, repl);
    // var/state parameter
    case (BackendDAE.VAR(varName=cr1), 1, BackendDAE.VAR(), 2)
      algorithm
        // check if replacable
        replaceableAlias(v1);
        // merge fixed, start, nominal
        var := BackendVariable.mergeAliasVars(v2, v1, false, inGlobalKnownVars);
        // setAliasType
        ops := ElementSource.getSymbolicTransformations(source);
        avar := BackendVariable.mergeVariableOperations(v1, DAE.SOLVED(cr1, e2)::ops);
        avar := BackendVariable.setBindExp(avar, SOME(e2));
        avar := if BackendVariable.isStateVar(v1) then BackendVariable.setVarKind(avar, BackendDAE.DUMMY_STATE()) else avar;
        // remove from vars
        (vars, _) := BackendVariable.removeVar(index1, iVars);
        // add to alias
        avars := BackendVariable.addVar(avar, iAVars);
        // add to globalKnownVars
        globalKnownVars := BackendVariable.addVar(var, inGlobalKnownVars);
        // add replacement
        repl := BackendVarTransform.addReplacement(iRepl, cr1, e2, NONE());
        if Flags.isSet(Flags.DEBUG_ALIAS) then
          BackendDump.debugStrCrefStrExpStr("Alias Equation ", cr1, " = ", e2, " found (4).\n");
        end if;
      then
        (vars, globalKnownVars, iExtVars, avars, repl);
    // parameter var/state
    case (BackendDAE.VAR(), 2, BackendDAE.VAR(varName=cr2), 1)
      algorithm
        // check if replacable
        replaceableAlias(v2);
        // merge fixed, start, nominal
        var := BackendVariable.mergeAliasVars(v1, v2, false, inGlobalKnownVars);
        // setAliasType
        ops := ElementSource.getSymbolicTransformations(source);
        avar := BackendVariable.mergeVariableOperations(v2, DAE.SOLVED(cr2, e1)::ops);
        avar := BackendVariable.setBindExp(avar, SOME(e1));
        avar := if BackendVariable.isStateVar(v2) then BackendVariable.setVarKind(avar, BackendDAE.DUMMY_STATE()) else avar;
        // remove from vars
        (vars, _) := BackendVariable.removeVar(index2, iVars);
        // add to alias
        avars := BackendVariable.addVar(avar, iAVars);
        // add to globalKnownVars
        globalKnownVars := BackendVariable.addVar(var, inGlobalKnownVars);
        // add replacement
        repl := BackendVarTransform.addReplacement(iRepl, cr2, e1, NONE());
        if Flags.isSet(Flags.DEBUG_ALIAS) then
          BackendDump.debugStrCrefStrExpStr("Alias Equation ", cr2, " = ", e1, " found (4).\n");
        end if;
      then
        (vars, globalKnownVars, iExtVars, avars, repl);
    // var/state extvar
    case (BackendDAE.VAR(varName=cr1), 1, BackendDAE.VAR(), 3)
      algorithm
        // check if replacable
        replaceableAlias(v1);
        // merge fixed, start, nominal
        var := BackendVariable.mergeAliasVars(v2, v1, false, inGlobalKnownVars);
        // setAliasType
        ops := ElementSource.getSymbolicTransformations(source);
        avar := BackendVariable.mergeVariableOperations(v1, DAE.SOLVED(cr1, e2)::ops);
        avar := BackendVariable.setBindExp(avar, SOME(e2));
        avar := if BackendVariable.isStateVar(v1) then BackendVariable.setVarKind(avar, BackendDAE.DUMMY_STATE()) else avar;
        // remove from vars
        (vars, _) := BackendVariable.removeVar(index1, iVars);
        // add to alias
        avars := BackendVariable.addVar(avar, iAVars);
        // add to extvars
        extvars := BackendVariable.addVar(var, iExtVars);
        // add replacement
        repl := BackendVarTransform.addReplacement(iRepl, cr1, e2, NONE());
        if Flags.isSet(Flags.DEBUG_ALIAS) then
          BackendDump.debugStrCrefStrExpStr("Alias Equation ", cr1, " = ", e2, " found (4).\n");
        end if;
      then
        (vars, inGlobalKnownVars, extvars, avars, repl);
    // extvar var/state
    case (BackendDAE.VAR(), 3, BackendDAE.VAR(varName=cr2), 1)
      algorithm
        // check if replacable
        replaceableAlias(v2);
        // merge fixed, start, nominal
        var := BackendVariable.mergeAliasVars(v1, v2, false, inGlobalKnownVars);
        // setAliasType
        ops := ElementSource.getSymbolicTransformations(source);
        avar := BackendVariable.mergeVariableOperations(v2, DAE.SOLVED(cr2, e1)::ops);
        avar := BackendVariable.setBindExp(avar, SOME(e1));
        avar := if BackendVariable.isStateVar(v2) then BackendVariable.setVarKind(avar, BackendDAE.DUMMY_STATE()) else avar;
        // remove from vars
        (vars, _) := BackendVariable.removeVar(index2, iVars);
        // add to alias
        avars := BackendVariable.addVar(avar, iAVars);
        // add to globalKnownVars
        extvars := BackendVariable.addVar(var, iExtVars);
        // add replacement
        repl := BackendVarTransform.addReplacement(iRepl, cr2, e1, NONE());
        if Flags.isSet(Flags.DEBUG_ALIAS) then
          BackendDump.debugStrCrefStrExpStr("Alias Equation ", cr2, " = ", e1, " found (4).\n");
        end if;
      then
        (vars, inGlobalKnownVars, extvars, avars, repl);
  end match;
end selectAliasVar;

protected function replaceableAlias
"author Frenkel TUD 2011-08
  check if the variable is a replaceable alias."
  input BackendDAE.Var var;
algorithm
  () := match var
    case _
      algorithm
        false := BackendVariable.isVarOnTopLevelAndOutput(var);
        false := BackendVariable.isVarOnTopLevelAndInput(var);
        false := BackendVariable.varHasUncertainValueRefine(var) and BackendDAEUtil.isDataReconciliationEnabled();
      then
        ();
  end match;
end replaceableAlias;

/*
 *     other helping functions
 */

protected function detectImplicitDiscrete
"This function updates the variable kind to discrete
  for variables set in when equations."
  input BackendDAE.Variables inVariables;
  input BackendDAE.Variables inGlobalKnownVars;
  input list<BackendDAE.Equation> inEquationLst;
  output BackendDAE.Variables outVariables;
algorithm
  outVariables := List.fold1(inEquationLst, detectImplicitDiscreteFold, inGlobalKnownVars, inVariables);
end detectImplicitDiscrete;

protected function detectImplicitDiscreteFold
"This function updates the variable kind to discrete
  for variables set in when equations."
  input BackendDAE.Equation inEquation;
  input BackendDAE.Variables inGlobalKnownVars;
  input BackendDAE.Variables inVariables;
  output BackendDAE.Variables outVariables;
algorithm
  outVariables := matchcontinue inEquation
    local
      DAE.ComponentRef cr;
      list<DAE.ComponentRef> crefs;
      DAE.Exp e;
      list<BackendDAE.Var> vars;
      list<DAE.Statement> statementLst;
    case BackendDAE.WHEN_EQUATION(whenEquation = BackendDAE.WHEN_STMTS(whenStmtLst = {BackendDAE.ASSIGN(left=DAE.CREF(componentRef=cr))}))
      algorithm
        (vars, _) := BackendVariable.getVar(cr, inVariables);
        vars := List.map1(vars, BackendVariable.setVarKind, BackendDAE.DISCRETE());
      then BackendVariable.addVars(vars, inVariables);
    case BackendDAE.WHEN_EQUATION()
      algorithm
        (vars, _) := BackendVariable.getVarLst(whenEqnCrefs(inEquation), inVariables);
        vars := List.map1(vars, BackendVariable.setVarKind, BackendDAE.DISCRETE());
      then BackendVariable.addVars(vars, inVariables);
    case BackendDAE.ALGORITHM(alg=DAE.ALGORITHM_STMTS(statementLst = statementLst))
      then detectImplicitDiscreteAlgsStatemens(inVariables, inGlobalKnownVars, statementLst, false);
    else inVariables;
  end matchcontinue;
end detectImplicitDiscreteFold;

protected function getVarsFromExp
"This function collects all variables from an expression-list."
  input list<DAE.Exp> inExpLst;
  input BackendDAE.Variables inVariables;
  output list<BackendDAE.Var> outVarLst;
algorithm
  outVarLst := matchcontinue(inExpLst, inVariables)
    local
      DAE.ComponentRef cref;
      list<DAE.Exp> expLst;
      BackendDAE.Variables variables;
      list<BackendDAE.Var> vars, varLst;
    case({}, _) then {};
    case(DAE.CREF(componentRef=cref)::expLst, variables) algorithm
      (vars, _) := BackendVariable.getVar(cref, variables);
      varLst := getVarsFromExp(expLst, variables);
    then listAppend(vars,varLst);
    case(_::expLst, variables) algorithm
      varLst := getVarsFromExp(expLst, variables);
    then varLst;
  end matchcontinue;
end getVarsFromExp;

protected function detectImplicitDiscreteAlgsStatemens
"This function updates the variable kind to discrete
  for variables set in when equations."
  input BackendDAE.Variables inVariables;
  input BackendDAE.Variables inGlobalKnownVars;
  input list<DAE.Statement> inStatementLst;
  input Boolean insideWhen "true if its called from a when statement";
  output BackendDAE.Variables outVariables;
algorithm
  outVariables := matchcontinue (inVariables, inGlobalKnownVars, inStatementLst, insideWhen)
    local
      BackendDAE.Variables v, v_1, v_2, v_3, globalKnownVars;
      DAE.ComponentRef cr;
      list<DAE.Statement> xs, statementLst;
      list<BackendDAE.Var> vars;
      DAE.Statement statement;
      Boolean b;
      DAE.Type tp;
      DAE.Ident iteratorName;
      DAE.Exp e, iteratorExp;
      list<DAE.Exp> iteratorexps, expExpLst;
      list<DAE.Subscript> subs;

    case (v, _, {}, _) then v;
    case (v, globalKnownVars, ((DAE.STMT_ASSIGN(exp1 = DAE.CREF(componentRef = cr)))::xs), true)
      algorithm
        (vars, _) := BackendVariable.getVar(cr, v);
        vars := List.map(vars, function BackendVariable.setVarKind(inVarKind=BackendDAE.DISCRETE()));
        v_1 := BackendVariable.addVars(vars, v);
        v_2 := detectImplicitDiscreteAlgsStatemens(v_1, globalKnownVars, xs, true);
      then
        v_2;

    case (v, globalKnownVars, ((DAE.STMT_ASSIGN(exp1 = DAE.ASUB(exp = DAE.CREF(componentRef = cr), sub=subs)))::xs), true)
      algorithm
        cr := ComponentReference.subscriptCref(cr, subs);
        (vars, _) := BackendVariable.getVar(cr, v);
        vars := List.map1(vars, BackendVariable.setVarKind, BackendDAE.DISCRETE());
        v_1 := BackendVariable.addVars(vars, v);
        v_2 := detectImplicitDiscreteAlgsStatemens(v_1, globalKnownVars, xs, true);
      then
        v_2;

      case(v, globalKnownVars, (DAE.STMT_TUPLE_ASSIGN(expExpLst=expExpLst)::xs), true) algorithm
        vars := getVarsFromExp(expExpLst, v);
        vars := List.map1(vars, BackendVariable.setVarKind, BackendDAE.DISCRETE());
        v_1 := BackendVariable.addVars(vars, v);
        v_2 := detectImplicitDiscreteAlgsStatemens(v_1, globalKnownVars, xs, true);
      then v_2;

    case (v, globalKnownVars, (DAE.STMT_ASSIGN_ARR(lhs = DAE.CREF(componentRef=cr))::xs), true)
      algorithm
        (vars, _) := BackendVariable.getVar(cr, v);
        vars := List.map1(vars, BackendVariable.setVarKind, BackendDAE.DISCRETE());
        v_1 := BackendVariable.addVars(vars, v);
        v_2 := detectImplicitDiscreteAlgsStatemens(v_1, globalKnownVars, xs, true);
      then
        v_2;
    case (v, globalKnownVars, ((statement as DAE.STMT_IF())::xs), true)
      algorithm
        v_1 := detectImplicitDiscreteAlgsStatemens(v, globalKnownVars, statement.statementLst, true);
        v_1 := detectImplicitDiscreteAlgsElse(v_1, globalKnownVars, statement.else_);
        v_2 := detectImplicitDiscreteAlgsStatemens(v_1, globalKnownVars, xs, true);
      then
        v_2;
    case (v, globalKnownVars, (DAE.STMT_WHILE(statementLst = statementLst)::xs), true)
      algorithm
        v_1 := detectImplicitDiscreteAlgsStatemens(v, globalKnownVars, statementLst, true);
        v_2 := detectImplicitDiscreteAlgsStatemens(v_1, globalKnownVars, xs, true);
      then
        v_2;
    case (v, globalKnownVars, (DAE.STMT_FOR(type_= tp, iter = iteratorName, range = e, statementLst = statementLst)::xs), true)
      algorithm
        /* use the range for the componentreferences */
        cr := ComponentReferenceBasics.makeCrefIdent(iteratorName, tp, {});
        iteratorExp := Expression.crefExp(cr);
        iteratorexps := BackendDAEUtil.extendRange(e, globalKnownVars);
        v_1 := detectImplicitDiscreteAlgsStatemensFor(iteratorExp, iteratorexps, v, globalKnownVars, statementLst, true);
        v_2 := detectImplicitDiscreteAlgsStatemens(v_1, globalKnownVars, xs, true);
      then
        v_2;

/*
    case (v, globalKnownVars, (DAE.STMT_PARFOR(type_= tp, iter = iteratorName, range = e, statementLst = statementLst, loopPrlVars=loopPrlVars)::xs), true)
      algorithm
        cr = ComponentReferenceBasics.makeCrefIdent(iteratorName, tp, {});
        iteratorExp = Expression.crefExp(cr);
        iteratorexps = BackendDAEUtil.extendRange(e, globalKnownVars);
        v_1 = detectImplicitDiscreteAlgsStatemensFor(iteratorExp, iteratorexps, v, globalKnownVars, statementLst, true);
        v_2 = detectImplicitDiscreteAlgsStatemens(v_1, globalKnownVars, xs, true);
      then
        v_2;
*/

    case (v, globalKnownVars, (DAE.STMT_WHEN(statementLst=statementLst, elseWhen=NONE())::xs), _)
      algorithm
        v_1 := detectImplicitDiscreteAlgsStatemens(v, globalKnownVars, statementLst, true);
        v_2 := detectImplicitDiscreteAlgsStatemens(v_1, globalKnownVars, xs, false);
      then
        v_2;
    case (v, globalKnownVars, (DAE.STMT_WHEN(statementLst=statementLst, elseWhen=SOME(statement))::xs), _)
      algorithm
        v_1 := detectImplicitDiscreteAlgsStatemens(v, globalKnownVars, statementLst, true);
        v_2 := detectImplicitDiscreteAlgsStatemens(v_1, globalKnownVars, {statement}, true);
        v_3 := detectImplicitDiscreteAlgsStatemens(v_2, globalKnownVars, xs, false);
      then
        v_3;
    case (v, globalKnownVars, (_::xs), b)
      algorithm
        v_1 := detectImplicitDiscreteAlgsStatemens(v, globalKnownVars, xs, b);
      then
        v_1;
  end matchcontinue;
end detectImplicitDiscreteAlgsStatemens;

protected function detectImplicitDiscreteAlgsElse
  "The branches of an if-statement inside of a when-statement."
  input output BackendDAE.Variables vars;
  input BackendDAE.Variables globalKnownVars;
  input DAE.Else els;
algorithm
  vars := match els
    case DAE.ELSEIF()
      then detectImplicitDiscreteAlgsElse(detectImplicitDiscreteAlgsStatemens(vars, globalKnownVars, els.statementLst, true), globalKnownVars, els.else_);
    case DAE.ELSE()
      then detectImplicitDiscreteAlgsStatemens(vars, globalKnownVars, els.statementLst, true);
    else vars;
  end match;
end detectImplicitDiscreteAlgsElse;

protected function detectImplicitDiscreteAlgsStatemensFor
  input DAE.Exp inIteratorExp;
  input list<DAE.Exp> inExplst;
  input BackendDAE.Variables inVariables;
  input BackendDAE.Variables inGlobalKnownVars;
  input list<DAE.Statement> inStatementLst;
  input Boolean insideWhen "true if its called from a when statement";
  output BackendDAE.Variables outVariables;
algorithm
  outVariables := matchcontinue (inIteratorExp, inExplst, inVariables, inGlobalKnownVars, inStatementLst, insideWhen)
    local
      BackendDAE.Variables v, v_1, v_2, globalKnownVars;
      list<DAE.Statement> statementLst, statementLst1;
      Boolean b;
      DAE.Exp e, ie;
      list<DAE.Exp> rest;

    // case if the loop range can't extend, some vaiables
    case (_, {}, v, globalKnownVars, _, _)
      algorithm
        v_1 := detectImplicitDiscreteAlgsStatemens(v, globalKnownVars, inStatementLst, true);
      then v_1;
    case (ie, e::{}, v, globalKnownVars, statementLst, _)
      algorithm
        (statementLst1, _) := DAEUtil.traverseDAEEquationsStmts(statementLst, Expression.replaceExpTpl, ((ie, e)));
        v_1 := detectImplicitDiscreteAlgsStatemens(v, globalKnownVars, statementLst1, true);
      then
        v_1;
    case (ie, e::rest, v, globalKnownVars, statementLst, b)
      algorithm
        (statementLst1, _) := DAEUtil.traverseDAEEquationsStmts(statementLst, Expression.replaceExpTpl, ((ie, e)));
        v_1 := detectImplicitDiscreteAlgsStatemens(v, globalKnownVars, statementLst1, true);
        v_2 := detectImplicitDiscreteAlgsStatemensFor(ie, rest, v_1, globalKnownVars, statementLst, b);
      then
        v_2;
    case (ie, e::rest, v, globalKnownVars, statementLst, b)
      algorithm
        (statementLst1, _) := DAEUtil.traverseDAEEquationsStmts(statementLst, Expression.replaceExpTpl, ((ie, e)));
        v_1 := detectImplicitDiscreteAlgsStatemens(v, globalKnownVars, statementLst1, true);
        v_2 := detectImplicitDiscreteAlgsStatemensFor(ie, rest, v_1, globalKnownVars, statementLst, b);
      then
        v_2;
    case (_, _, _, _, _, _)
      algorithm
        print("BackendDAECreate.detectImplicitDiscreteAlgsStatemensFor failed \n");
      then
        fail();
  end matchcontinue;
end detectImplicitDiscreteAlgsStatemensFor;

function lowerFunctions
  input output AvlTreePathFunction.Tree funcTree;
algorithm
  funcTree := AvlTreePathFunction.map(funcTree, deriveFunction);
end lowerFunctions;

function deriveFunction
  input AvlTreePathFunction.Key key;
  input output AvlTreePathFunction.Value value;
algorithm
  value := match value
    local
      DAE.Function fn;
    case SOME(fn as DAE.FUNCTION(functions = (DAE.FUNCTION_PARTIAL_DERIVATIVE()) :: _)) algorithm
      // TODO derive function-partial-derivatives
      Error.addSourceMessage(Error.UNSUPPORTED_LANGUAGE_FEATURE,
          {"partial derivative of function", "use --newBackend flag."}, fn.source.info);
    then fail();
    else value;
  end match;
end deriveFunction;

annotation(__OpenModelica_Interface="backend");
end BackendDAECreate;

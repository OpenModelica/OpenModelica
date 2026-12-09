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

encapsulated package BackendDAEOptimize
" file:        BackendDAEOptimize.mo
  package:     BackendDAEOptimize
  description: BackendDAEOptimize contains functions that do some kind of
               optimization on the BackendDAE datatype:
               - removing simpleEquations
               - Tearing/Relaxation
               - Linearization
               - Inline Integration
               - and so on ..."

public import Absyn;
public import AbsynUtil;
public import BackendDAE;
public import DAE;
public import HashTable2;
public import AvlTreePathFunction;

protected
import Array;
import BackendDAETransform;
import BackendDAEUtil;
import BackendDump;
import BackendEquation;
import BackendInline;
import BackendVarTransform;
import BackendVariable;
import BaseHashTable;
import CheckModel;
import ClassInf;
import ComponentReference;
import ComponentReferenceBasics;
import DAEUtil;
import Debug;
import DoubleEnded;
import Differentiate;
import ElementSource;
import ExpandableArray;
import Expression;
protected import ExpressionBasics;
import ExpressionDump;
import ExpressionSolve;
import ExpressionSimplify;
import Error;
import EvaluateFunctions;
import Flags;
import HashSet;
import HashTableExpToIndex;
import Inline;
import InlineArrayEquations;
import List;
import MetaModelica.Dangerous;
import Mutable;
import RemoveSimpleEquations;
import RewriteRules;
import SynchronousFeatures;
import Tearing;
import Types;
import UnorderedMap;
import Util;

public function simplifyAllExpressions "author: lochel"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE = inDAE;
protected
  list<BackendDAE.Equation> removedEqsList = {};
  BackendDAE.Shared shared;
algorithm
  BackendDAEUtil.traverseBackendDAEExpsNoCopyWithUpdate(outDAE, ExpressionSimplify.simplify1TraverseHelper, 0);

  // filter empty algorithms
  shared := outDAE.shared;
  for eq in BackendEquation.equationList(shared.removedEqs) loop
    removedEqsList := match eq
      case BackendDAE.ALGORITHM(alg=DAE.ALGORITHM_STMTS(statementLst={}))  then removedEqsList;
      else eq::removedEqsList;
    end match;
  end for;
  shared.removedEqs := BackendEquation.listEquation(MetaModelica.Dangerous.listReverseInPlace(removedEqsList));
  outDAE.shared := shared;
end simplifyAllExpressions;

// =============================================================================
// simplifyInStream
//
// OM introduces $OMC$PositiveMax which can simplified using min or max attribute
// see Modelica spec for inStream
// author: Vitalij Ruge
// see. #3885, 4441, 5104
// =============================================================================

public function simplifyInStream
  input output BackendDAE.BackendDAE dae;
protected
  BackendDAE.Shared shared = dae.shared;
  BackendDAE.EqSystems eqs = dae.eqs;
  list<BackendDAE.Variables> vars = list(eq.orderedVars for eq in eqs);
algorithm
  // from the description inputs are part of globalKnownVars and localKnownVars :(
  vars := shared.globalKnownVars :: vars; // need inputs with min = 0 or max = 0
  vars := shared.localKnownVars :: vars;
  BackendDAEUtil.traverseBackendDAEExpsNoCopyWithUpdate(dae, simplifyInStreamWork, vars);
end simplifyInStream;

protected function simplifyInStreamWork
  input DAE.Exp inExp;
  input list<BackendDAE.Variables> inVars;
  output DAE.Exp outExp;
  output list<BackendDAE.Variables> outVars = inVars;
algorithm
  outExp := Expression.traverseExpBottomUp(inExp, simplifyInStreamWork2, outVars);

  // with #5104 we remove max(x, eps)
  // so in case max(x,eps)*y/max(x,eps) => x*y/x
  // now x can be equal 0, so we need simplify x*y/x = y
  // it's seem no other models silplyfied it
  if not ExpressionBasics.expEqual(outExp, inExp) then
    outExp := ExpressionSimplify.simplify(outExp);
  end if;
end simplifyInStreamWork;

protected function simplifyInStreamWork2
  input DAE.Exp inExp;
  input list<BackendDAE.Variables> inVars;
  output DAE.Exp outExp;
  output list<BackendDAE.Variables> outVars = inVars;
algorithm
  outExp := match inExp
    local
      DAE.Type tp;
      DAE.ComponentRef cr;
      DAE.Exp e, expr, ret;
      Option<DAE.Exp> eMin, eMax;

    // positiveMax(cref, eps) = 0 if variable(cref).max <= 0
    // positiveMax(cref, eps) = cref if variable(cref).min >= eps
    case DAE.CALL(path = Absyn.IDENT("$OMC$PositiveMax"), expLst = {e as DAE.CREF(componentRef = cr), expr}) algorithm
      (eMin, eMax) := simplifyInStreamGetMinMaxAttributes(cr, outVars);
      tp := ComponentReference.crefTypeFull(cr);
      ret := if Util.applyOptionOrDefault(eMax, Expression.isNegativeOrZero, false) then Expression.createZeroExpression(tp)
        elseif Util.applyOptionOrDefault(eMin, function Expression.isGreaterOrEqual(exp2 = expr), false) then e
        else Expression.makePureBuiltinCall("max", {e, expr}, tp);
    then ret;

    // positiveMax(-cref, eps) = 0 if variable(cref).min >= 0
    // positiveMax(-cref, eps) = -cref if variable(cref).max <= -eps
    case DAE.CALL(path = Absyn.IDENT("$OMC$PositiveMax"), expLst = {e as DAE.UNARY(DAE.UMINUS(tp), DAE.CREF(componentRef = cr)), expr}) algorithm
      (eMin, eMax) := simplifyInStreamGetMinMaxAttributes(cr, outVars);
      ret := if Util.applyOptionOrDefault(eMin, Expression.isPositiveOrZero, false) then Expression.createZeroExpression(tp)
        elseif Util.applyOptionOrDefault(eMax, function Expression.isGreaterOrEqual(exp1 = Expression.negate(expr)), false) then e
        else Expression.makePureBuiltinCall("max", {e, expr}, tp);
    then ret;

    // positiveMax(cref, eps) = max(cref,eps) in the general case
    case DAE.CALL(path = Absyn.IDENT("$OMC$PositiveMax"), expLst = {e, expr})
    then Expression.makePureBuiltinCall("max", {e, expr}, Expression.typeof(e));

    case DAE.CALL(path = Absyn.IDENT("$OMC$inStreamDiv"), expLst = {e, expr}) algorithm
      e := ExpressionSimplify.simplify(e);
      ret := match e
        local
          DAE.Exp a,b;
        case DAE.BINARY(a, DAE.DIV(), b) guard Expression.isZero(a) and Expression.isZero(b)
        then expr;
        else e;
      end match;
    then ret;

    else inExp;
  end match;
end simplifyInStreamWork2;

protected function simplifyInStreamGetMinMaxAttributes
  input DAE.ComponentRef cr;
  input list<BackendDAE.Variables> inVars;
  output Option<DAE.Exp> outMin = NONE();
  output Option<DAE.Exp> outMax = NONE();
protected
  BackendDAE.Var v;
algorithm
  for vars in inVars loop
    try
      (v, _) := BackendVariable.getVarSingle(cr, vars);
      (outMin, outMax) := BackendVariable.getMinMaxAttribute(v);
      break;
    else
      // search
    end try;
  end for;
end simplifyInStreamGetMinMaxAttributes;

// =============================================================================
// simplify time independent function calls
//
// public functions:
//   - simplifyTimeIndepFuncCalls
// =============================================================================

public function simplifyTimeIndepFuncCalls "author: Frenkel TUD 2012-06
  pre(param) -> param
  der(param) -> 0.0
  change(param) -> false
  edge(param) -> false"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  (outDAE, _) := BackendDAEUtil.mapEqSystemAndFold(inDAE, simplifyTimeIndepFuncCalls0, false);
  outDAE := simplifyTimeIndepFuncCallsShared(outDAE);
end simplifyTimeIndepFuncCalls;

protected function simplifyTimeIndepFuncCalls0 "author: Frenkel TUD 2012-06"
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared inShared;
  input Boolean inChanged;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared outShared;
  output Boolean outChanged;
algorithm
  (osyst, outShared, outChanged) := matchcontinue (isyst, inShared)
    local
      BackendDAE.Shared shared;
      BackendDAE.EqSystem syst;

    case (syst, shared)
      algorithm
        (_, (_, _, true)) := BackendDAEUtil.traverseBackendDAEExpsEqns (
            syst.orderedEqs, Expression.traverseSubexpressionsHelper, (traverserExpsimplifyTimeIndepFuncCalls,
            (shared.globalKnownVars, shared.aliasVars, false))
        );
        (_, (_, _, true)) := BackendDAEUtil.traverseBackendDAEExpsEqns (
            syst.removedEqs, Expression.traverseSubexpressionsHelper, (traverserExpsimplifyTimeIndepFuncCalls,
            (shared.globalKnownVars, shared.aliasVars, false))
        );
    then (isyst, inShared, true);

    else (isyst, inShared, inChanged);
  end matchcontinue;
end simplifyTimeIndepFuncCalls0;

protected function traverserExpsimplifyTimeIndepFuncCalls
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables, BackendDAE.Variables, Boolean> inTpl;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables, BackendDAE.Variables, Boolean> outTpl;
algorithm
  (outExp, outTpl) := matchcontinue (inExp, inTpl)
    local
      BackendDAE.Variables globalKnownVars, aliasvars;
      DAE.Type tp;
      DAE.Exp e, zero;
      DAE.ComponentRef cr;
      BackendDAE.Var var;
      DAE.CallAttributes attr;
      Boolean negate;
      String idn;

    case (DAE.CALL(path=Absyn.IDENT(name="der"), expLst={DAE.CREF(componentRef=cr, ty=tp)}), (globalKnownVars, aliasvars, _)) algorithm
      (var, _) := BackendVariable.getVarSingle(cr, globalKnownVars);
      false := BackendVariable.isVarOnTopLevelAndInput(var);
      (zero, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
    then (zero, (globalKnownVars, aliasvars, true));

    case (DAE.CALL(path=Absyn.IDENT(name=idn), expLst={e as DAE.CREF(componentRef=cr)}), (globalKnownVars, aliasvars, _)) guard idn=="pre" or idn=="previous"
      algorithm
        (var, _) := BackendVariable.getVarSingle(cr, globalKnownVars);
        /* https://github.com/OpenModelica/OpenModelica/issues/13811
        * check if var is a top level input and keep the expression as it pre(param) = pre(param)
        * for parameter and constat apply pre(param) = param
        */
        false := BackendVariable.isInput(var);
    then(e, (globalKnownVars, aliasvars, true));

    case (DAE.CALL(path=Absyn.IDENT(name=idn), expLst={e as DAE.CREF(componentRef=DAE.CREF_IDENT(ident="time"))}), (globalKnownVars, aliasvars, _)) guard idn=="pre" or idn=="previous"
    then (e, (globalKnownVars, aliasvars, true));

    case (DAE.CALL(path=Absyn.IDENT(name=idn), expLst={e as DAE.UNARY(DAE.UMINUS(_), DAE.CREF(componentRef=DAE.CREF_IDENT(ident="time")))}), (globalKnownVars, aliasvars, _)) guard idn=="pre" or idn=="previous"
    then (e, (globalKnownVars, aliasvars, true));

    case (DAE.CALL(path=Absyn.IDENT(name=idn), expLst={DAE.CREF(componentRef=cr, ty=tp)}, attr=attr), (globalKnownVars, aliasvars, _)) guard idn=="pre" or idn=="previous" algorithm
      (var, _) := BackendVariable.getVarSingle(cr, aliasvars);
      (cr, negate) := BackendVariable.getAlias(var);
      e := DAE.CREF(cr, tp);
      e := if negate then Expression.negate(e) else e;
      (e, _) := ExpressionSimplify.simplify(DAE.CALL(Absyn.IDENT(idn), {e}, attr));
      (e, _) := Expression.traverseExpBottomUp(e, traverserExpsimplifyTimeIndepFuncCalls, (globalKnownVars, aliasvars, false));
    then (e, (globalKnownVars, aliasvars, true));

    case (DAE.CALL(path=Absyn.IDENT(name=idn), expLst={DAE.CREF(componentRef=cr, ty=tp)}), (globalKnownVars, aliasvars, _)) guard idn=="change" or idn=="edge" algorithm
      (_::_, _) := BackendVariable.getVar(cr, globalKnownVars);
      zero := Expression.arrayFill(Expression.arrayDimension(tp), DAE.BCONST(false));
    then (zero, (globalKnownVars, aliasvars, true));

    case (DAE.CALL(path=Absyn.IDENT(name=idn), expLst={DAE.CREF(componentRef=cr, ty=tp)}), (globalKnownVars, aliasvars, _)) guard idn=="change" or idn=="edge" algorithm
      (_::_, _) := BackendVariable.getVar(cr, aliasvars);
      zero := Expression.arrayFill(Expression.arrayDimension(tp), DAE.BCONST(false));
    then (zero, (globalKnownVars, aliasvars, true));

    case (DAE.CALL(path=Absyn.IDENT(name=idn), expLst={DAE.CREF(componentRef=DAE.CREF_IDENT(ident="time"))}), (globalKnownVars, aliasvars, _)) guard idn=="change" or idn=="edge"
    then (DAE.BCONST(false), (globalKnownVars, aliasvars, true));

    case (DAE.CALL(path=Absyn.IDENT(name=idn), expLst={DAE.CREF(componentRef=cr, ty=tp)}, attr=attr), (globalKnownVars, aliasvars, _)) guard idn=="change" or idn=="edge" algorithm
      (var, _) := BackendVariable.getVarSingle(cr, aliasvars);
      (cr, negate) := BackendVariable.getAlias(var);
      e := DAE.CREF(cr, tp);
      e := if negate then Expression.negate(e) else e;
      (e, _) := ExpressionSimplify.simplify(DAE.CALL(Absyn.IDENT(idn), {e}, attr));
      (e, _) := Expression.traverseExpBottomUp(e, traverserExpsimplifyTimeIndepFuncCalls, (globalKnownVars, aliasvars, false));
    then (e, (globalKnownVars, aliasvars, true));

    else (inExp, inTpl);
  end matchcontinue;
end traverserExpsimplifyTimeIndepFuncCalls;

protected function simplifyTimeIndepFuncCallsShared "pre(param) -> param
  der(param) -> 0.0
  change(param) -> false
  edge(param) -> false
  author: Frenkel TUD 2012-06"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  BackendDAE.Shared shared;
algorithm
  shared := inDAE.shared;
  BackendDAEUtil.traverseBackendDAEExpsVarsWithUpdate(shared.globalKnownVars, Expression.traverseSubexpressionsHelper, (traverserExpsimplifyTimeIndepFuncCalls, (shared.globalKnownVars, shared.aliasVars, false)));
  BackendDAEUtil.traverseBackendDAEExpsEqns(shared.initialEqs, Expression.traverseSubexpressionsHelper, (traverserExpsimplifyTimeIndepFuncCalls, (shared.globalKnownVars, shared.aliasVars, false)));
  BackendDAEUtil.traverseBackendDAEExpsEqns(shared.removedEqs, Expression.traverseSubexpressionsHelper, (traverserExpsimplifyTimeIndepFuncCalls, (shared.globalKnownVars, shared.aliasVars, false)));
  (shared.eventInfo, _) := traverseEventInfoExps(shared.eventInfo, Expression.traverseSubexpressionsHelper, (traverserExpsimplifyTimeIndepFuncCalls, (shared.globalKnownVars, shared.aliasVars, false)));
  outDAE := BackendDAE.DAE(inDAE.eqs, shared);
end simplifyTimeIndepFuncCallsShared;

protected function traverseEventInfoExps<T>
  input output BackendDAE.EventInfo eventInfo;
  input FuncExpType func;
  input output T arg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input T inTypeA;
    output DAE.Exp outExp;
    output T outA;
  end FuncExpType;
algorithm
  arg := DoubleEnded.mapFoldNoCopy(eventInfo.zeroCrossings.zc, function traverseZeroCrossingExps(func=func), arg);
  arg := DoubleEnded.mapFoldNoCopy(eventInfo.samples.zc, function traverseZeroCrossingExps(func=func), arg);
  arg := DoubleEnded.mapFoldNoCopy(eventInfo.relations.zc, function traverseZeroCrossingExps(func=func), arg);
end traverseEventInfoExps;

protected function traverseZeroCrossingExps<T>
  input output BackendDAE.ZeroCrossing zc;
  input FuncExpType func;
  input output T arg;
  partial function FuncExpType
    input DAE.Exp inExp;
    input T inTypeA;
    output DAE.Exp outExp;
    output T outA;
  end FuncExpType;
protected
  DAE.Exp relation;
algorithm
  (relation, arg) := Expression.traverseExpBottomUp(zc.relation_, func, arg);
  if not referenceEq(relation, zc.relation_) then
    zc.relation_ := relation;
  end if;
end traverseZeroCrossingExps;

protected function replaceFinalVarTraverser
  input BackendDAE.Var inVar;
  input tuple<BackendVarTransform.VariableReplacements,Integer> inTpl;
  output BackendDAE.Var outVar;
  output tuple<BackendVarTransform.VariableReplacements,Integer> outTpl;
algorithm
  (outVar,outTpl) := matchcontinue (inVar,inTpl)
    local
      BackendDAE.Var v,v1;
      BackendVarTransform.VariableReplacements repl,repl_1;
      Integer numrepl;
      DAE.Exp e,e1;
      DAE.ComponentRef cr;
      Option<DAE.VariableAttributes> attr,new_attr;

    // Don't replace with function calls
    case (BackendDAE.VAR(bindExp=SOME(DAE.CALL())),_)
      then(inVar,inTpl);

    case (v as BackendDAE.VAR(varName=cr,bindExp=SOME(e),values=attr),(repl,numrepl))
      algorithm
        (e1,true) := BackendVarTransform.replaceExp(e, repl, NONE());
        (e1,_) := ExpressionSimplify.simplify(e1);
        v1 := BackendVariable.setBindExp(v, SOME(e1));
        repl_1 := addConstExpReplacement(e1,cr,repl);
        (attr,repl_1) := BackendDAEUtil.traverseBackendDAEVarAttr(attr,traverseExpVisitorWrapper,repl_1);
        v1 := BackendVariable.setVarAttributes(v1,attr);
      then (v1,(repl_1,numrepl+1));

    case (v as BackendDAE.VAR(values=attr),(repl,numrepl))
      algorithm
        (new_attr,repl) := BackendDAEUtil.traverseBackendDAEVarAttr(attr,traverseExpVisitorWrapper,repl);
        v1 := BackendVariable.setVarAttributes(v,new_attr);
      then (v1,(repl,numrepl));
  end matchcontinue;
end replaceFinalVarTraverser;

protected function addConstExpReplacement
  input DAE.Exp inExp;
  input DAE.ComponentRef cr;
  input BackendVarTransform.VariableReplacements inRepl;
  output BackendVarTransform.VariableReplacements outRepl;
algorithm
  outRepl := matchcontinue inRepl
    case _
      algorithm
        true := Expression.isConst(inExp);
      then
        BackendVarTransform.addReplacement(inRepl, cr, inExp,NONE());
    else
      inRepl;
  end matchcontinue;
end addConstExpReplacement;

protected function traverseExpVisitorWrapper "help function to replaceFinalVarTraverser"
  input DAE.Exp inExp;
  input BackendVarTransform.VariableReplacements inRepl;
  output DAE.Exp exp;
  output BackendVarTransform.VariableReplacements repl;
algorithm
  (exp,repl) := match(inExp,inRepl)
    local

    case (exp as DAE.CREF(_,_),repl) algorithm
      (exp,_) := BackendVarTransform.replaceExp(exp,repl,NONE());
    then (exp,repl);

    else (inExp,inRepl);
  end match;
end traverseExpVisitorWrapper;


// =============================================================================
// remove protected parameters stuff
//
// =============================================================================
public function removeProtectedParameters
"author Frenkel TUD"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := match inDAE
    local
      BackendDAE.Variables globalKnownVars;
      BackendVarTransform.VariableReplacements repl;
      BackendDAE.EqSystems systs;
      BackendDAE.Shared shared;
    case BackendDAE.DAE(systs, shared as BackendDAE.SHARED(globalKnownVars=globalKnownVars))
      algorithm
        repl := BackendVarTransform.emptyReplacements();
        repl := BackendVariable.traverseBackendDAEVars(globalKnownVars, protectedParametersFinder, repl);
        if Flags.isSet(Flags.DUMP_PP_REPL) then
          BackendVarTransform.dumpReplacements(repl);
        end if;
        systs := List.map1(systs, removeProtectedParameterswork, repl);
        shared.globalKnownVars := globalKnownVars;
      then
        (BackendDAE.DAE(systs, shared));
  end match;
end removeProtectedParameters;

protected function removeProtectedParameterswork
"author Frenkel TUD"
  input BackendDAE.EqSystem isyst;
  input BackendVarTransform.VariableReplacements repl;
  output BackendDAE.EqSystem osyst;
algorithm
  osyst := match isyst
    local
      BackendDAE.EqSystem syst;
      BackendDAE.EquationArray eqns;
      list<BackendDAE.Equation> lsteqns;
      Boolean b;

    case syst as BackendDAE.EQSYSTEM(orderedEqs=eqns)
      algorithm
        lsteqns := BackendEquation.equationList(eqns);
        (lsteqns, b) := BackendVarTransform.replaceEquations(lsteqns, repl, NONE());
        if b then
          syst.orderedEqs := BackendEquation.listEquation(lsteqns);
          syst := BackendDAEUtil.clearEqSyst(syst);
        end if;
      then
        syst;
  end match;
end removeProtectedParameterswork;

protected function protectedParametersFinder
  input BackendDAE.Var inVar;
  input BackendVarTransform.VariableReplacements inRepl;
  output BackendDAE.Var outVar;
  output BackendVarTransform.VariableReplacements outRepl;
algorithm
  (outVar,outRepl) := matchcontinue (inVar,inRepl)
    local
      BackendDAE.Var v;
      BackendVarTransform.VariableReplacements repl,repl_1;
      DAE.ComponentRef varName;
      Option< .DAE.VariableAttributes> values;
      DAE.Exp exp;
    case (v as BackendDAE.VAR(varName=varName,varKind=BackendDAE.PARAM(),bindExp=SOME(exp),values=values),repl)
      algorithm
        true := DAEUtil.getProtectedAttr(values);
        repl_1 := BackendVarTransform.addReplacement(repl, varName, exp,NONE());
      then (v,repl_1);

    else (inVar,inRepl);
  end matchcontinue;
end protectedParametersFinder;


// =============================================================================
// remove equal function calls equations stuff
//
// =============================================================================
protected type IntArray = array<Integer>;

public function removeEqualRHS "author: Frenkel TUD 2011-04
  Detects equal expressions of the form a=<exp> and b=<exp> and substitutes
  them to get speed up."
  input BackendDAE.BackendDAE dae;
  output BackendDAE.BackendDAE odae;
algorithm
  odae := BackendDAEUtil.mapEqSystem(dae,removeEqualFunctionCallsWork);
end removeEqualRHS;

protected function removeEqualFunctionCallsWork "author: Frenkel TUD 2011-04
  This function detects equal function calls of the form a=f(b) and c=f(b) in
  BackendDAE.BackendDAE to get speed up."
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared ishared;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
algorithm
  (osyst,oshared) := match isyst
    local
      BackendDAE.AdjacencyMatrix m;
      BackendDAE.AdjacencyMatrixT mT;
      BackendDAE.Variables vars;
      BackendDAE.EquationArray eqns;
      list<Integer> changed;
      array<Boolean> isChanged;
      array<Integer> degree, varMark;
      UnorderedMap<Integer, IntArray> ranks;
      Boolean isInitial;
      BackendDAE.EqSystem syst;
      AvlTreePathFunction.Tree funcs;

    case syst as BackendDAE.EQSYSTEM(orderedVars=vars,orderedEqs=eqns)
      algorithm
        isInitial := BackendDAEUtil.isInitializationDAE(ishared);
        funcs := BackendDAEUtil.getFunctions(ishared);
        (syst, m, mT) := BackendDAEUtil.getAdjacencyMatrixfromOption(syst, BackendDAE.NORMAL(), SOME(funcs), isInitial);
        degree := arrayCreate(arrayLength(mT), 0);
        for v in 1:arrayLength(mT) loop
          arrayUpdate(degree, v, listLength(mT[v]));
        end for;
        ranks := UnorderedMap.new<IntArray>(Util.id, intEq);
        varMark := arrayCreate(arrayLength(mT), 0);
        isChanged := arrayCreate(arrayLength(m), false);
        changed := {};
        for pos in 1:arrayLength(m) loop
          (eqns, changed) := removeEqualFunctionCallFinder(pos, m, mT, degree, ranks, varMark, vars, eqns, changed, isChanged, isInitial);
        end for;
        // update arrayeqns and algorithms, collect info for wrappers
        syst.m := SOME(m); syst.mT := SOME(mT); syst.matching := BackendDAE.NO_MATCHING();
        syst := BackendDAEUtil.updateAdjacencyMatrix(syst, BackendDAE.NORMAL(), NONE(), changed, isInitial);
      then (syst, ishared);
  end match;
end removeEqualFunctionCallsWork;

protected function removeEqualFunctionCallFinder "author: Frenkel TUD 2010-12"
  input Integer pos;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrixT mT;
  input array<Integer> degree "of the variables";
  input UnorderedMap<Integer, IntArray> ranks;
  input array<Integer> varMark;
  input BackendDAE.Variables vars;
  input output BackendDAE.EquationArray eqns;
  input output list<Integer> changed;
  input array<Boolean> isChanged;
  input Boolean isInitial;
protected
  DAE.Exp exp,e1,e2,ecr;
  list<Integer> expvars, controleqns;
algorithm
  try
    _::_ := m[pos];
    BackendDAE.EQUATION(exp=e1,scalar=e2) := BackendEquation.get(eqns,pos);
    (ecr,exp) := functionCallEqn(e1,e2,vars);
    // TODO: Handle this with alias-equations instead?; at least they don't replace back to the original expression...
    expvars := BackendDAEUtil.uniqueRow(BackendDAEUtil.adjacencyRowExp(exp,vars,{},NONE(),BackendDAE.NORMAL(),isInitial));
    _::_ := expvars;
    controleqns := controlEqns(expvars, pos, m, mT, degree, ranks, varMark);
    (eqns,changed) := removeEqualFunctionCall(controleqns,ecr,exp,eqns,changed,isChanged);
  else
  end try;
end removeEqualFunctionCallFinder;

protected function controlEqns
  "The other equations containing every variable of the expression, in the
   order of the first variable's row, collected from the least used one's row."
  input list<Integer> expvars;
  input Integer pos;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrixT mT;
  input array<Integer> degree;
  input UnorderedMap<Integer, IntArray> ranks;
  input array<Integer> varMark "pos for the variables of the expression";
  output list<Integer> eqns = {};
protected
  Integer first, least, eq, nvars = 0;
  array<Integer> rank;
algorithm
  first := intAbs(listHead(expvars));
  least := first;
  for v in expvars loop
    if degree[intAbs(v)] < degree[least] then
      least := intAbs(v);
    end if;
    if varMark[intAbs(v)] <> pos then
      arrayUpdate(varMark, intAbs(v), pos);
      nvars := nvars + 1;
    end if;
  end for;
  for i in mT[least] loop
    eq := intAbs(i);
    if eq <> pos and rowContainsAll(m[eq], nvars, pos, varMark) then
      eqns := eq :: eqns;
    end if;
  end for;
  eqns := listReverse(eqns);
  if least <> first and not listEmpty(eqns) then
    if degree[first] <= 64 then
      eqns := list(intAbs(i) for i guard List.isMemberOnTrue(intAbs(i), eqns, intEq) in mT[first]);
    else
      rank := rowRanks(first, mT, arrayLength(m), ranks);
      eqns := List.sort(eqns, function rankGt(rank = rank));
    end if;
  end if;
end controlEqns;

protected function rowContainsAll
  "Whether row holds all nvars variables marked pos; a hit is marked -pos until
   the row has been counted, so a variable in it twice counts once."
  input list<Integer> row;
  input Integer nvars;
  input Integer pos;
  input array<Integer> varMark;
  output Boolean all;
protected
  Integer hits = 0;
algorithm
  for v in row loop
    if varMark[intAbs(v)] == pos then
      arrayUpdate(varMark, intAbs(v), -pos);
      hits := hits + 1;
    end if;
  end for;
  for v in row loop
    if varMark[intAbs(v)] == -pos then
      arrayUpdate(varMark, intAbs(v), pos);
    end if;
  end for;
  all := hits == nvars;
end rowContainsAll;

protected function rowRanks "the position of each equation in the row of var, built once per variable"
  input Integer var;
  input BackendDAE.AdjacencyMatrixT mT;
  input Integer numEqns;
  input UnorderedMap<Integer, IntArray> ranks;
  output array<Integer> rank;
protected
  Integer i = 1;
algorithm
  rank := match UnorderedMap.get(var, ranks)
    case SOME(rank) then rank;
    else
      algorithm
        rank := arrayCreate(numEqns, 0);
        for eq in mT[var] loop
          arrayUpdate(rank, intAbs(eq), i);
          i := i + 1;
        end for;
        UnorderedMap.add(var, rank, ranks);
      then rank;
  end match;
end rowRanks;

protected function rankGt
  input Integer a, b;
  input array<Integer> rank;
  output Boolean gt = rank[a] > rank[b];
end rankGt;

protected function functionCallEqn
"author Frenkel TUD 2011-04"
  input DAE.Exp ie1;
  input DAE.Exp ie2;
  input BackendDAE.Variables inVars;
  output DAE.Exp outECr;
  output DAE.Exp outExp;
algorithm
  (outECr,outExp) := match (ie1, ie2)
      local
        DAE.ComponentRef cr;
        DAE.Exp e1,e2;
        DAE.Operator op;

      case (DAE.CREF(), DAE.UNARY(operator=DAE.UMINUS(),exp=DAE.CREF()))
        then fail();
      case (DAE.CREF(), DAE.CREF())
        then fail();
      case (DAE.UNARY(operator=DAE.UMINUS(),exp=DAE.CREF()), DAE.CREF())
        then fail();
      // a = -<exp>
      case (e1 as DAE.CREF(componentRef = cr), DAE.UNARY(operator=op as DAE.UMINUS(),exp=e2))
        algorithm
          ((_::_),(_::_)) := BackendVariable.getVar(cr,inVars);
        then (DAE.UNARY(op,e1),e2);
      // a = <exp>;
      case (e1 as DAE.CREF(componentRef = cr), e2)
        algorithm
          ((_::_),(_::_)) := BackendVariable.getVar(cr,inVars);
        then (e1,e2);
      // -<exp> = a
      case (DAE.UNARY(operator=op as DAE.UMINUS(),exp=e1), e2 as DAE.CREF(componentRef = cr))
        algorithm
          ((_::_),(_::_)) := BackendVariable.getVar(cr,inVars);
        then (DAE.UNARY(op,e2),e1);
      // <exp> = a
      case (e1, e2 as DAE.CREF(componentRef = cr))
        algorithm
          ((_::_),(_::_)) := BackendVariable.getVar(cr,inVars);
        then (e2,e1);
  end match;
end functionCallEqn;

protected function removeEqualFunctionCall
"author: Frenkel TUD 2011-04"
  input list<Integer> inEqsLst;
  input DAE.Exp inExp;
  input DAE.Exp inECr;
  input output BackendDAE.EquationArray eqns;
  input output list<Integer> changed;
  input array<Boolean> isChanged;
protected
  BackendDAE.Equation eqn;
  Integer i;
algorithm
  for pos in inEqsLst loop
    try
      eqn := BackendEquation.get(eqns,pos);
      (eqn,(_,_,i)) := BackendDAETransform.traverseBackendDAEExpsEqnWithSymbolicOperation(eqn, replaceExp, (inECr,inExp,0));
      if i > 0 then
        eqns := BackendEquation.setAtIndex(eqns,pos,eqn);
        if not isChanged[pos] then
          arrayUpdate(isChanged, pos, true);
          changed := pos::changed;
        end if;
      end if;
    else
    end try;
  end for;
end removeEqualFunctionCall;

protected function replaceExp
  input DAE.Exp inExp;
  input tuple<list<DAE.SymbolicOperation>, tuple<DAE.Exp, DAE.Exp, Integer>> inTpl;
  output DAE.Exp e1;
  output tuple<list<DAE.SymbolicOperation>, tuple<DAE.Exp, DAE.Exp, Integer>> outTpl;
protected
  DAE.Exp e, se, te;
  Integer i, j;
  list<DAE.SymbolicOperation> ops;
algorithm
  e := inExp;
  (ops, (se, te, i)) := inTpl;
  // BackendDump.debugStrExpStrExpStr(("Repalce ", se, " with ", te, "\n"));
  // use the noEvent-aware variant: a relation inside noEvent()/smooth() is
  // continuous and must not be substituted by an event-based variable
  (e1, j) := Expression.replaceExpNoEvent(e, se, te);
  ops := if j>0 then DAE.SUBSTITUTION({e1}, e)::ops else ops;
  // BackendDump.debugStrExpStrExpStr(("Old ", e, " new ", e1, "\n"));
  outTpl := (ops, (se, te, i+j));
end replaceExp;

// =============================================================================
// remove unused parameter
//
// =============================================================================
public function removeUnusedParameter
"author: Frenkel TUD 2011-04
  This function remove unused parameters
  in BackendDAE.BackendDAE to get speed up for compilation of
  target code"
  input BackendDAE.BackendDAE inDlow;
  output BackendDAE.BackendDAE outDlow;
algorithm
  outDlow := match inDlow
    local
      BackendDAE.Variables globalKnownVars, globalKnownVars1;
      BackendDAE.EqSystems eqs;
      BackendDAE.Shared shared;

    case BackendDAE.DAE(eqs, shared)
      algorithm
        globalKnownVars1 := BackendVariable.emptyVars();
        globalKnownVars := shared.globalKnownVars;
        globalKnownVars1 := BackendVariable.traverseBackendDAEVars(globalKnownVars, copyNonParamVariables, globalKnownVars1);
        (_, globalKnownVars1) := List.fold1(eqs,BackendDAEUtil.traverseBackendDAEExpsEqSystem, checkUnusedVariables, (globalKnownVars,globalKnownVars1));
        (_, globalKnownVars1) := BackendDAEUtil.traverseBackendDAEExpsVars(globalKnownVars, checkUnusedParameter, (globalKnownVars,globalKnownVars1));
        (_, globalKnownVars1) := BackendDAEUtil.traverseBackendDAEExpsVars(shared.aliasVars, checkUnusedParameter, (globalKnownVars,globalKnownVars1));
        (_, globalKnownVars1) := BackendDAEUtil.traverseBackendDAEExpsEqns(shared.removedEqs, checkUnusedParameter, (globalKnownVars,globalKnownVars1));
        (_, globalKnownVars1) := BackendDAEUtil.traverseBackendDAEExpsEqns(shared.initialEqs, checkUnusedParameter, (globalKnownVars,globalKnownVars1));
        shared.globalKnownVars := globalKnownVars1;
      then
        BackendDAE.DAE(eqs, shared);
  end match;
end removeUnusedParameter;

protected function copyNonParamVariables
  input BackendDAE.Var inVar;
  input BackendDAE.Variables inVars;
  output BackendDAE.Var outVar;
  output BackendDAE.Variables outVars;
algorithm
  (outVar,outVars) := match inVar
    local
      BackendDAE.Var v;
      BackendDAE.Variables vars1;
    case v as BackendDAE.VAR(varKind = BackendDAE.PARAM())
      then (v,inVars);
    else
      algorithm
        vars1 := BackendVariable.addVar(inVar,inVars);
      then (inVar,vars1);
  end match;
end copyNonParamVariables;

protected function checkUnusedParameter
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables,BackendDAE.Variables> inTpl;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables,BackendDAE.Variables> outTpl;
algorithm
  (outExp,outTpl) := matchcontinue (inExp,inTpl)
    local
      DAE.Exp exp;
      BackendDAE.Variables vars,vars1;
    case (exp,(vars,_))
      algorithm
         (_,(_,vars1)) := Expression.traverseExpBottomUp(exp,checkUnusedParameterExp,inTpl);
       then (exp,(vars,vars1));
    else (inExp,inTpl);
  end matchcontinue;
end checkUnusedParameter;

protected function checkUnusedParameterExp
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables,BackendDAE.Variables> inTuple;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables,BackendDAE.Variables> outTuple;
algorithm
  (outExp,outTuple) := matchcontinue (inExp,inTuple)
    local
      DAE.Exp e,e1;
      BackendDAE.Variables vars,vars1;
      DAE.ComponentRef cr;
      list<DAE.Exp> expl;
      list<DAE.Var> varLst;
      BackendDAE.Var var;
      tuple<BackendDAE.Variables,BackendDAE.Variables> tp;

    // special case for time, it is never part of the equation system
    case (e as DAE.CREF(componentRef = DAE.CREF_IDENT(ident="time")),_)
      then (e, inTuple);

    // Special Case for Records
    case (e as DAE.CREF(componentRef = cr,ty= DAE.T_COMPLEX(varLst=varLst,complexClassType=ClassInf.RECORD(_))),tp)
      algorithm
        expl := List.map1(varLst,Expression.generateCrefsExpFromExpVar,cr);
        (_,tp) := Expression.traverseExpList(expl,checkUnusedParameterExp,tp);
      then (e, tp);

    // Special Case for Arrays
    case (e as DAE.CREF(ty = DAE.T_ARRAY()),tp)
      algorithm
        (e1,true) := Expression.extendArrExp(e,false);
        (_,tp) := Expression.traverseExpBottomUp(e1,checkUnusedParameterExp,tp);
      then (e, tp);

    // case for functionpointers
    case (e as DAE.CREF(ty=DAE.T_FUNCTION_REFERENCE_FUNC()),_)
      then (e, inTuple);

    // already there
    case (e as DAE.CREF(componentRef = cr),(_,vars1))
      algorithm
        BackendVariable.getVar(cr, vars1);
      then (e, inTuple);

    // add it
    case (e as DAE.CREF(componentRef = cr),(vars,vars1))
      algorithm
         (var::_,_) := BackendVariable.getVar(cr, vars);
         vars1 := BackendVariable.addVar(var,vars1);
      then (e, (vars,vars1));

    else (inExp,inTuple);
  end matchcontinue;
end checkUnusedParameterExp;

// =============================================================================
// remove unused variables
//
// =============================================================================
public function removeUnusedVariables
"author: Frenkel TUD 2011-04
  This function removes unused variables
  from BackendDAE.BackendDAE to get speed up for compilation of
  target code"
  input BackendDAE.BackendDAE inDlow;
  output BackendDAE.BackendDAE outDlow;
algorithm
  outDlow := match inDlow
    local
      BackendDAE.Variables globalKnownVars, globalKnownVars1;
      BackendDAE.EqSystems eqs;
      BackendDAE.Shared shared;
      tuple<BackendDAE.Variables,BackendDAE.Variables> tpl;

    case BackendDAE.DAE(eqs, shared)
      algorithm
        globalKnownVars1 := BackendVariable.emptyVars();
        globalKnownVars := shared.globalKnownVars;
        tpl := List.fold1(eqs,BackendDAEUtil.traverseBackendDAEExpsEqSystem, checkUnusedVariables, (globalKnownVars, globalKnownVars1));
        tpl := BackendDAEUtil.traverseBackendDAEExpsVars(globalKnownVars, checkUnusedVariables, tpl);
        tpl := BackendDAEUtil.traverseBackendDAEExpsVars(shared.aliasVars, checkUnusedVariables, tpl);
        tpl := BackendDAEUtil.traverseBackendDAEExpsEqns(shared.removedEqs, checkUnusedVariables, tpl);
        (_, globalKnownVars1) := BackendDAEUtil.traverseBackendDAEExpsEqns(shared.initialEqs, checkUnusedVariables, tpl);
        shared.globalKnownVars := globalKnownVars1;
      then
        BackendDAE.DAE(eqs, shared);
  end match;
end removeUnusedVariables;

protected function checkUnusedVariables
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables,BackendDAE.Variables> inTpl;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables,BackendDAE.Variables> outTpl;
algorithm
  (outExp,outTpl) := matchcontinue inExp
    local
      DAE.Exp exp;
      tuple<BackendDAE.Variables,BackendDAE.Variables> tpl;
    case exp
      algorithm
         (_,tpl) := Expression.traverseExpBottomUp(exp,checkUnusedVariablesExp,inTpl);
       then (exp,tpl);
    else (inExp,inTpl);
  end matchcontinue;
end checkUnusedVariables;

protected function checkUnusedVariablesExp
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables,BackendDAE.Variables> inTuple;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables,BackendDAE.Variables> outTuple;
algorithm
  (outExp,outTuple) := matchcontinue (inExp,inTuple)
    local
      DAE.Exp e,e1;
      BackendDAE.Variables vars,vars1;
      DAE.ComponentRef cr;
      list<DAE.Exp> expl;
      list<DAE.Var> varLst;
      BackendDAE.Var var;
      tuple<BackendDAE.Variables,BackendDAE.Variables> tp;

    // special case for time, it is never part of the equation system
    case (e as DAE.CREF(componentRef = DAE.CREF_IDENT(ident="time")),tp)
      then (e, tp);

    // Special Case for Records
    case (e as DAE.CREF(componentRef = cr,ty= DAE.T_COMPLEX(varLst=varLst,complexClassType=ClassInf.RECORD(_))),tp)
      algorithm
        expl := List.map1(varLst,Expression.generateCrefsExpFromExpVar,cr);
        (_,tp) := Expression.traverseExpList(expl,checkUnusedVariablesExp,tp);
      then (e, tp);

    // Special Case for Arrays
    case (e as DAE.CREF(ty = DAE.T_ARRAY()),tp)
      algorithm
        (e1,true) := Expression.extendArrExp(e,false);
        (_,tp) := Expression.traverseExpBottomUp(e1,checkUnusedVariablesExp,tp);
      then (e, tp);

    // case for functionpointers
    case (DAE.CREF(ty=DAE.T_FUNCTION_REFERENCE_FUNC()),_)
      then (inExp, inTuple);

    // already there
    case (DAE.CREF(componentRef = cr),(_,vars1))
      algorithm
         BackendVariable.getVar(cr, vars1);
      then (inExp, inTuple);

    // add it
    case (DAE.CREF(componentRef = cr),(vars,vars1))
      algorithm
         (var::_,_) := BackendVariable.getVar(cr, vars);
         vars1 := BackendVariable.addVar(var,vars1);
      then (inExp, (vars,vars1));

    else (inExp,inTuple);
  end matchcontinue;
end checkUnusedVariablesExp;

public function copyRecordConstructorAndExternalObjConstructorDestructor
  input AvlTreePathFunction.Tree inAllFunctionTree;
  output AvlTreePathFunction.Tree outUsedFunctionTree;
protected
  list<DAE.Function> allfuncs_list;
algorithm
  outUsedFunctionTree := AvlTreePathFunction.Tree.EMPTY();
  allfuncs_list := DAEUtil.getFunctionList(inAllFunctionTree);

  for func in allfuncs_list loop
    () := match func
      local
        Absyn.Path path;
        list<DAE.Var> var_list;
        Option<DAE.Exp> obind;
        DAE.Exp bind_exp;

      case DAE.RECORD_CONSTRUCTOR(path=path) algorithm
        // Add the constructor function.
        outUsedFunctionTree := AvlTreePathFunction.add(outUsedFunctionTree, path, SOME(func));

        // Now we traverse the bindings of the record members and look for function calls.
        try
          DAE.T_FUNCTION(funcResultType = DAE.T_COMPLEX(varLst=var_list)) := func.type_;
        else
          Error.addSourceMessage(Error.INTERNAL_ERROR,
              {getInstanceName() + " got unxpected record constructor structure for  " + AbsynUtil.pathString(path)},
              sourceInfo());
          fail();
        end try;

        for var in var_list loop
          obind := Types.getBindingExpOptional(var);
          if isSome(obind) then
            SOME(bind_exp) := obind;
            (_, outUsedFunctionTree) := BackendDAEUtil.checkUnusedFunctions(bind_exp,inAllFunctionTree,outUsedFunctionTree);
          end if;
        end for;

      then
        ();

      // copy external objects constructors/destructors
      case DAE.FUNCTION(path = path) algorithm
        if stringEq(AbsynUtil.pathLastIdent(path), "constructor") or
           stringEq(AbsynUtil.pathLastIdent(path), "destructor") then
          outUsedFunctionTree := AvlTreePathFunction.add(outUsedFunctionTree, path, SOME(func));
        end if;
      then
        ();

    end match;

  end for;

end copyRecordConstructorAndExternalObjConstructorDestructor;


// =============================================================================
// parallel back end stuff (TLM)
//
// =============================================================================

public function partitionIndependentBlocksHelper
  "Finds independent partitions of the equation system by "
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared ishared;
  input Integer numErrorMessages;
  input Boolean throwNoError;
  output list<BackendDAE.EqSystem> systs;
  output BackendDAE.Shared oshared;
algorithm
  (systs,oshared) := matchcontinue (isyst, ishared)
    local
      BackendDAE.AdjacencyMatrix m, mT, rm, rmT;
      array<Integer> eqPartMap, varPartMap, rixs;
      array<Boolean> vars, rvars;
      Boolean b, isInitial;
      Integer i;
      BackendDAE.Shared shared;
      BackendDAE.EqSystem syst;
      AvlTreePathFunction.Tree funcs;
    case (syst, shared)
      algorithm
        isInitial := BackendDAEUtil.isInitializationDAE(ishared);
        funcs := BackendDAEUtil.getFunctions(ishared);
        (syst, m, mT) := BackendDAEUtil.getAdjacencyMatrixfromOption(syst, BackendDAE.NORMAL(), SOME(funcs), isInitial);
        (rm, rmT) := BackendDAEUtil.removedAdjacencyMatrix(syst, BackendDAE.NORMAL(), SOME(funcs), isInitial);
        eqPartMap := arrayCreate(arrayLength(m), 0);
        varPartMap := arrayCreate(arrayLength(mT), 0);
        rixs := arrayCreate(arrayLength(rm), 0);
        vars := arrayCreate(arrayLength(mT), false);
        rvars := arrayCreate(arrayLength(rmT), false);
        // ixsT = arrayCreate(arrayLength(mT),0);
        i := SynchronousFeatures.partitionIndependentBlocks0(m, mT, rm, rmT, eqPartMap, varPartMap, rixs, vars, rvars);
        // i2 = SynchronousFeatures.partitionIndependentBlocks0(mT,m,ixsT);
        b := i > 1;
        // bcall2(b,BackendDump.dumpBackendDAE,BackendDAE.DAE({syst},shared), "partitionIndependentBlocksHelper");
        // printPartition(b,ixs);
        systs := if b then SynchronousFeatures.partitionIndependentBlocksSplitBlocks(i, syst, eqPartMap, rixs, mT, rmT, throwNoError, funcs, isInitial) else {syst};
        // print("Number of partitioned systems: " + intString(listLength(systs)) + "\n");
        // List.map1_0(systs, BackendDump.dumpEqSystem, "System");
      then (systs,shared);
    else
      algorithm
        Error.assertion(not (numErrorMessages==Error.getNumErrorMessages()),"BackendDAEOptimize.partitionIndependentBlocks failed without good error message",Absyn.dummyInfo);
      then fail();
  end matchcontinue;
end partitionIndependentBlocksHelper;


// =============================================================================
// residual stuff ... for whatever reason
//
// =============================================================================

public function residualForm
  "Puts equations like x=y in the form of 0=x-y"
  input BackendDAE.BackendDAE dlow;
  output BackendDAE.BackendDAE odlow;
algorithm
  odlow := BackendDAEUtil.mapEqSystem1(dlow,residualForm1,1);
end residualForm;

protected function residualForm1
  "Puts equations like x=y in the form of 0=x-y"
  input BackendDAE.EqSystem syst;
  input Integer i;
  input BackendDAE.Shared shared;
  output BackendDAE.EqSystem osyst = syst;
  output BackendDAE.Shared oshared = shared;
protected
  BackendDAE.EquationArray eqs;
algorithm
  BackendDAE.EQSYSTEM(orderedEqs=eqs) := syst;
  BackendEquation.traverseEquationArray_WithUpdate(eqs, residualForm2, 1);
end residualForm1;

protected function residualForm2
  input BackendDAE.Equation inEq;
  input Integer ii;
  output BackendDAE.Equation outEq;
  output Integer oi;
algorithm
  (outEq,oi) := matchcontinue (inEq,ii)
    local
      DAE.Exp e1,e2,e;
      DAE.ElementSource source;
      Integer i;
      BackendDAE.EquationAttributes eqAttr;

    case (BackendDAE.EQUATION(e1,e2,source,eqAttr),i)
      algorithm
        // This is ok, because EQUATION is not an array equation :D
        DAE.T_REAL() := Expression.typeof(e1);
        false := Expression.isZero(e1) or Expression.isZero(e2);
        e := DAE.BINARY(e1,DAE.SUB(DAE.T_REAL_DEFAULT),e2);
        (e,_) := ExpressionSimplify.simplify(e);
        source := ElementSource.addSymbolicTransformation(source, DAE.OP_RESIDUAL(e1,e2,e));
      then (BackendDAE.EQUATION(DAE.RCONST(0.0),e,source,eqAttr),i);
    else (inEq,ii);
  end matchcontinue;
end residualForm2;

// =============================================================================
// countOperations
//
// =============================================================================

public function countOperations "author: Frenkel TUD 2011-05"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  if Flags.isSet(Flags.COUNT_OPERATIONS) then
    (outDAE, _) := BackendDAEUtil.mapEqSystemAndFold(inDAE, countOperations0, false);
  else
    outDAE := inDAE;
  end if;
end countOperations;

protected function countOperations0 "author: Frenkel TUD 2011-05"
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared inShared;
  input Boolean inChanged;
  output BackendDAE.EqSystem osyst = isyst;
  output BackendDAE.Shared outShared = inShared;
  output Boolean outChanged = inChanged;
protected
  list<BackendDAE.CompInfo> compInfos;
  BackendDAE.StrongComponents comps;
algorithm
  BackendDAE.EQSYSTEM(matching=BackendDAE.MATCHING(comps=comps)) := isyst;
  compInfos := BackendDAEUtil.countOperationstraverseComps(comps, isyst, inShared,{});
end countOperations0;



// =============================================================================
// simplify if equations
//
// =============================================================================

public function simplifyIfEquations "author: Frenkel TUD 2012-07
  This function traveres all if equations and if expressions and tries to
  simplify it by using the information from evaluated parameters."
  input BackendDAE.BackendDAE dae;
  output BackendDAE.BackendDAE odae;
algorithm
  odae := BackendDAEUtil.mapEqSystem(dae, simplifyIfEquationsWork);
end simplifyIfEquations;

protected function simplifyIfEquationsWork "author: Frenkel TUD 2012-07
  This function traveres all if equations and if expressions and tries to
  simplify it by using the information from evaluated parameters."
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared ishared;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
algorithm
  (osyst,oshared) := matchcontinue (isyst, ishared)
    local
      BackendDAE.Variables globalKnownVars;
      BackendDAE.EquationArray eqns, initialEqs;
      list<BackendDAE.Equation> eqnslst, asserts, initial_asserts;
      BackendDAE.EqSystem syst;
      BackendDAE.Shared shared;
      Boolean systChanged;

    case ( syst as BackendDAE.EQSYSTEM(orderedEqs=eqns),
           shared as BackendDAE.SHARED(globalKnownVars=globalKnownVars, initialEqs=initialEqs) )
      algorithm
        // traverse the equations
        eqnslst := BackendEquation.equationList(eqns);
        // traverse equations in reverse order, than branch equations of if equaitions need no reverse
        (eqnslst,asserts,systChanged) := List.fold31(listReverse(eqnslst), simplifyIfEquationsFinder, globalKnownVars, {},{},false);
        syst.orderedEqs := BackendEquation.listEquation(eqnslst);

        // traverse the initial equations
        eqnslst := BackendEquation.equationList(initialEqs);
        // traverse equations in reverse order, than branch equations of if equaitions need no reverse
        (eqnslst,initial_asserts,true) := List.fold31(listReverse(eqnslst), simplifyIfEquationsFinder, globalKnownVars, {},{},systChanged);

        // ticket #5599
        // leave initial asserts in the initial equation block
        // this just removes the surrounding unnecessary if condition
        shared.initialEqs := BackendEquation.listEquation(listAppend(initial_asserts, eqnslst));

        syst := BackendDAEUtil.clearEqSyst(syst);
        syst := BackendEquation.requationsAddDAE(asserts, syst);
      then (syst, shared);

    else
      then (isyst, ishared);
  end matchcontinue;
end simplifyIfEquationsWork;

protected function simplifyIfEquationsFinder
"author: Frenkel TUD 2012-07
  helper for simplifyIfEquations"
  input BackendDAE.Equation inElem;
  input BackendDAE.Variables inConstArg;
  input output list<BackendDAE.Equation> acc;
  input output list<BackendDAE.Equation> asserts;
  input output Boolean b;
algorithm
  (acc, asserts, b) := matchcontinue(inElem,inConstArg)
    local
      list<DAE.Exp> explst;
      list<BackendDAE.Equation> eqnslst,asserts1;
      list<list<BackendDAE.Equation>> eqnslstlst;
      DAE.ElementSource source;
      BackendDAE.Variables globalKnownVars;
      BackendDAE.Equation eqn;
      BackendDAE.EquationAttributes attr;

    case (BackendDAE.IF_EQUATION(conditions=explst, eqnstrue=eqnslstlst, eqnsfalse=eqnslst, source=source, attr=attr), globalKnownVars)
      algorithm
        // check conditions
        (explst,_) := Expression.traverseExpList(explst, simplifyEvaluatedParamter, (globalKnownVars,false));
        explst := ExpressionSimplify.simplifyList(explst);
        // simplify if equation
        (acc,asserts1) := simplifyIfEquation(explst,eqnslstlst,eqnslst,{},{},source,globalKnownVars,acc,attr);
        asserts1 := listAppend(asserts,asserts1);
      then
        (acc, asserts1, true);

    case (eqn,globalKnownVars)
      algorithm
        (eqn,(_,b)) := BackendEquation.traverseExpsOfEquation(eqn, simplifyIfExpevaluatedParamter, (globalKnownVars,b));
      then
        (eqn::acc,asserts,b);
  end matchcontinue;
end simplifyIfEquationsFinder;

protected function simplifyIfExpevaluatedParamter
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables,Boolean> tpl1;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables,Boolean> tpl2;
algorithm
  (outExp,tpl2) := matchcontinue (inExp,tpl1)
    local
      BackendDAE.Variables globalKnownVars;
      DAE.Exp e1,e2,cond,expThen,expElse;
      Boolean b,b1;
    case (e1 as DAE.IFEXP(expCond=cond, expThen=expThen, expElse=expElse),(globalKnownVars,b))
      algorithm
        (cond,(_,b1)) := Expression.traverseExpBottomUp(cond, simplifyEvaluatedParamter, (globalKnownVars,false));
        e2 := if b1 then DAE.IFEXP(cond,expThen,expElse) else e1;
        (e2,_) := ExpressionSimplify.condsimplify(b1,e2);
      then (e2,(globalKnownVars,b or b1));
    else (inExp,tpl1);
  end matchcontinue;
end simplifyIfExpevaluatedParamter;

protected function simplifyEvaluatedParamter
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables,Boolean> tpl1;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables,Boolean> tpl2;
algorithm
  (outExp,tpl2) := matchcontinue (inExp,tpl1)
    local
      BackendDAE.Variables globalKnownVars;
      DAE.ComponentRef cr;
      BackendDAE.Var v;
      DAE.Exp e;
    case (DAE.CREF(componentRef = cr),(globalKnownVars,_))
      algorithm
        (v,_) := BackendVariable.getVarSingle(cr,globalKnownVars);
        true := BackendVariable.hasVarEvaluateAnnotationTrue(v)
          or (Flags.getConfigBool(Flags.EVALUATE_FINAL_PARAMS) and BackendVariable.isFinalVar(v))
          or (Flags.getConfigBool(Flags.EVALUATE_PROTECTED_PARAMS) and BackendVariable.isProtectedVar(v));
        e := BackendVariable.varBindExpStartValue(v);
      then (e,(globalKnownVars,true));
    else (inExp,tpl1);
  end matchcontinue;
end simplifyEvaluatedParamter;

protected function simplifyIfEquation
"author: Frenkel TUD 2012-07
  helper for simplifyIfEquations"
  input list<DAE.Exp> conditions;
  input list<list<BackendDAE.Equation>> theneqns;
  input list<BackendDAE.Equation> elseenqs;
  input list<DAE.Exp> conditions1;
  input list<list<BackendDAE.Equation>> theneqns1;
  input DAE.ElementSource source;
  input BackendDAE.Variables globalKnownVars;
  input list<BackendDAE.Equation> inEqns;
  input BackendDAE.EquationAttributes inEqAttr;
  output list<BackendDAE.Equation> outEqns;
  output list<BackendDAE.Equation> outAsserts;
algorithm
  (outEqns,outAsserts) := match(conditions, theneqns, conditions1, theneqns1)
    local
      DAE.Exp e;
      list<DAE.Exp> explst;
      list<list<BackendDAE.Equation>> eqnslst;
      list<BackendDAE.Equation> eqns,elseenqs1,asserts;

    // no true case left with condition<>false
    case ({}, {}, {}, {})
      algorithm
        // simplify nested if equations
        (eqns,asserts,_) := List.fold31(listReverse(elseenqs), simplifyIfEquationsFinder, globalKnownVars, {},{},false);
      then
        (listAppend(eqns,inEqns),asserts);
    // true case left with condition<>false
    case ({}, {}, _, _)
      algorithm
        explst := listReverse(conditions1);
        eqnslst := listReverse(theneqns1);
        // simplify nested if equations
        (elseenqs1,asserts,_) := List.fold31(listReverse(elseenqs), simplifyIfEquationsFinder, globalKnownVars, {},{},false);
        elseenqs1 := listAppend(elseenqs1,asserts) annotation(__OpenModelica_DisableListAppendWarning=true);
        (eqnslst,elseenqs1,asserts) := simplifyIfEquationAsserts(explst,eqnslst,elseenqs1,{},{},{});
        eqns := simplifyIfEquation1(explst,eqnslst,elseenqs1,source,globalKnownVars,inEqns,inEqAttr);
      then
        (eqns,asserts);
    // if true and first use it
    case(DAE.BCONST(true)::_, eqns::_, {}, _)
      algorithm
        // simplify nested if equations
        (eqns,asserts,_) := List.fold31(listReverse(eqns), simplifyIfEquationsFinder, globalKnownVars, {},{},false);
      then
        (listAppend(eqns,inEqns),asserts);
    // if true and not first use it as new else
    case(DAE.BCONST(true)::_, eqns::_, _, _)
      algorithm
        explst := listReverse(conditions1);
        eqnslst := listReverse(theneqns1);
        // simplify nested if equations
        (elseenqs1,asserts,_) := List.fold31(listReverse(eqns), simplifyIfEquationsFinder, globalKnownVars, {},{},false);
        elseenqs1 := listAppend(elseenqs1,asserts) annotation(__OpenModelica_DisableListAppendWarning=true);
        (eqnslst,elseenqs1,asserts) := simplifyIfEquationAsserts(explst,eqnslst,elseenqs1,{},{},{});
        eqns := simplifyIfEquation1(explst,eqnslst,elseenqs1,source,globalKnownVars,inEqns,inEqAttr);
      then
        (eqns,asserts);
    // if false skip it
    case(DAE.BCONST(false)::explst, _::eqnslst, _, _)
      algorithm
        (eqns,asserts) := simplifyIfEquation(explst,eqnslst,elseenqs,conditions1,theneqns1,source,globalKnownVars,inEqns,inEqAttr);
      then
        (eqns,asserts);
    // all other cases
    case(e::explst, eqns::eqnslst, _, _)
      algorithm
        // simplify nested if equations
        (eqns,asserts,_) := List.fold31(listReverse(eqns), simplifyIfEquationsFinder, globalKnownVars, {},{},false);
        eqns := listAppend(eqns,asserts) annotation(__OpenModelica_DisableListAppendWarning=true);
        (eqns,asserts) := simplifyIfEquation(explst,eqnslst,elseenqs,e::conditions1,eqns::theneqns1,source,globalKnownVars,inEqns,inEqAttr);
      then
        (eqns,asserts);
  end match;
end simplifyIfEquation;

protected function simplifyIfEquation1
"author: Frenkel TUD 2012-07
  helper for simplifyIfEquations"
  input list<DAE.Exp> conditions;
  input list<list<BackendDAE.Equation>> theneqns;
  input list<BackendDAE.Equation> elseenqs;
  input DAE.ElementSource source;
  input BackendDAE.Variables globalKnownVars;
  input list<BackendDAE.Equation> inEqns;
  input BackendDAE.EquationAttributes inEqAttr;
  output list<BackendDAE.Equation> outEqns;
algorithm
  outEqns := matchcontinue inEqAttr
    local
      list<DAE.Exp> fbsExp;
      list<list<DAE.Exp>> tbsExp;
      list<BackendDAE.Equation> eqns;
      HashTable2.HashTable ht;
      list<tuple<DAE.ComponentRef,DAE.Exp>> crexplst;

    // true case left with condition<>false
    case _
      algorithm
        countEquationsInBranches(theneqns,elseenqs,source);
        // simplify if eqution
        // if .. then a=.. elseif .. then a=... else a=.. end if;
        // to
        // a=if .. then .. else if .. then else ..;
        ht := HashTable2.emptyHashTable();
        ht := simplifySolvedIfEqnsElse(elseenqs,ht);
        ht := simplifySolvedIfEqns(listReverse(conditions),listReverse(theneqns),ht);
        crexplst := BaseHashTable.hashTableList(ht);
        eqns := simplifySolvedIfEqns2(crexplst, inEqns, inEqAttr);
        // ToDo: check if the same cref is not used more than once on the lhs, merge sources
      then
        eqns;
    case _
      algorithm
        countEquationsInBranches(theneqns,elseenqs,source);
        fbsExp := makeEquationLstToResidualExpLst(elseenqs);
        tbsExp := List.map(theneqns, makeEquationLstToResidualExpLst);
        eqns := makeEquationsFromResiduals(conditions, tbsExp, fbsExp, source, inEqAttr);
      then
        listAppend(eqns,inEqns);

    else BackendDAE.IF_EQUATION(conditions,theneqns,elseenqs,source,inEqAttr)::inEqns;
  end matchcontinue;
end simplifyIfEquation1;

protected function simplifySolvedIfEqns2
  input list<tuple<DAE.ComponentRef,DAE.Exp>> crexplst;
  input list<BackendDAE.Equation> inEqns;
  input BackendDAE.EquationAttributes inEqAttr;
  output list<BackendDAE.Equation> outEqns;
algorithm
  outEqns := match crexplst
    local
      DAE.ComponentRef cr;
      DAE.Exp e,crexp;
      list<tuple<DAE.ComponentRef,DAE.Exp>> rest;

    case {}
    then inEqns;

    case (cr,e)::rest
      algorithm
        crexp := Expression.crefExp(cr);
      then
       simplifySolvedIfEqns2(rest, BackendDAE.EQUATION(crexp, e, DAE.emptyElementSource, inEqAttr)::inEqns, inEqAttr);
  end match;
end simplifySolvedIfEqns2;

protected function simplifySolvedIfEqns
"author: Frenkel TUD 2012-10
  helper for simplifyIfEquations"
  input list<DAE.Exp> conditions;
  input list<list<BackendDAE.Equation>> theneqns;
  input HashTable2.HashTable iHt;
  output HashTable2.HashTable oHt;
algorithm
  oHt := match(conditions, theneqns)
    local
      HashTable2.HashTable ht;
      DAE.Exp c;
      list<DAE.Exp> explst;
      list<BackendDAE.Equation> eqns;
      list<list<BackendDAE.Equation>> rest;
    case ({}, {})
      then
        iHt;
    case (c::explst, eqns::rest)
      algorithm
        ht := simplifySolvedIfEqns1(c,eqns,iHt, HashSet.emptyHashSet());
      then
        simplifySolvedIfEqns(explst,rest,ht);
  end match;
end simplifySolvedIfEqns;

protected function simplifySolvedIfEqns1
"author: Frenkel TUD 2012-10
  helper for simplifyIfEquations"
  input DAE.Exp condition;
  input list<BackendDAE.Equation> brancheqns;
  input HashTable2.HashTable iHt;
  input HashSet.HashSet iHs;
  output HashTable2.HashTable oHt;
algorithm
  // ticket #13927
  // Only proceed if `cr` was not already assigned within current branch.
  // This is checked by collecting all `cr` in `hs`.
  // Prevents errors like:
  // if b then a = r1; a = r2; else a = r3; c = r4; end if;
  // to
  // a = if b then r2 else if b then r1 else r3; c = r4;

  oHt := match brancheqns
    local
      DAE.ComponentRef cr;
      DAE.Exp e,exp;
      HashTable2.HashTable ht;
      HashSet.HashSet hs;
      list<BackendDAE.Equation> rest;
    case {}
      then
        iHt;
    case BackendDAE.EQUATION(exp=DAE.CREF(componentRef=cr), scalar=e)::rest
      algorithm
        false := Expression.expHasCref(e, cr);
        hs := BaseHashSet.addUnique(cr, iHs);
        exp := BaseHashTable.get(cr, iHt);
        exp := DAE.IFEXP(condition, e, exp);
        ht := BaseHashTable.add((cr,exp), iHt);
      then
        simplifySolvedIfEqns1(condition,rest,ht, hs);
    case BackendDAE.EQUATION(exp=DAE.UNARY(operator=DAE.UMINUS(), exp=DAE.CREF(componentRef=cr)), scalar=e)::rest
      algorithm
        false := Expression.expHasCref(e, cr);
        hs := BaseHashSet.addUnique(cr, iHs);
        exp := BaseHashTable.get(cr, iHt);
        e := Expression.negate(e);
        exp := DAE.IFEXP(condition, e, exp);
        ht := BaseHashTable.add((cr,exp), iHt);
      then
        simplifySolvedIfEqns1(condition,rest,ht, hs);
  end match;
end simplifySolvedIfEqns1;

protected function simplifySolvedIfEqnsElse
"author: Frenkel TUD 2012-10
  helper for simplifyIfEquations"
  input list<BackendDAE.Equation> elseenqs;
  input HashTable2.HashTable iHt;
  output HashTable2.HashTable oHt;
algorithm
  oHt := match elseenqs
    local
      DAE.ComponentRef cr;
      DAE.Exp e;
      HashTable2.HashTable ht;
      list<BackendDAE.Equation> rest;
    case {}
      then
        iHt;
    case BackendDAE.EQUATION(exp=DAE.CREF(componentRef=cr), scalar=e)::rest guard not BaseHashTable.hasKey(cr, iHt)
      algorithm
        false := Expression.expHasCref(e, cr);
        ht := BaseHashTable.add((cr,e), iHt);
      then
        simplifySolvedIfEqnsElse(rest,ht);
    case BackendDAE.EQUATION(exp=DAE.UNARY(operator=DAE.UMINUS(), exp=DAE.CREF(componentRef=cr)), scalar=e)::rest guard not BaseHashTable.hasKey(cr, iHt)
      algorithm
        false := Expression.expHasCref(e, cr);
        e := Expression.negate(e);
        ht := BaseHashTable.add((cr,e), iHt);
      then
        simplifySolvedIfEqnsElse(rest,ht);
  end match;
end simplifySolvedIfEqnsElse;

protected function simplifyIfEquationAsserts
"author: Frenkel TUD 2012-07
  helper for simplifyIfEquations"
  input list<DAE.Exp> conditions;
  input list<list<BackendDAE.Equation>> theneqns;
  input list<BackendDAE.Equation> elseenqs;
  input list<DAE.Exp> conditions1;
  input list<list<BackendDAE.Equation>> theneqns1;
  input list<BackendDAE.Equation> inEqns;
  output list<list<BackendDAE.Equation>> otheneqns;
  output list<BackendDAE.Equation> oelseenqs;
  output list<BackendDAE.Equation> outEqns;
algorithm
  (otheneqns,oelseenqs,outEqns) := match(conditions, theneqns)
    local
      DAE.Exp e;
      list<DAE.Exp> explst;
      list<BackendDAE.Equation> eqns,eqns1,beqns;
      list<list<BackendDAE.Equation>> eqnslst,eqnslst1;

    case (_, {})
      algorithm
        (beqns,eqns) := simplifyIfEquationAsserts1(elseenqs,NONE(),conditions1,{},inEqns);
      then
        (listReverse(theneqns1),beqns,eqns);
    case (e::explst, eqns::eqnslst)
      algorithm
        (beqns,eqns) := simplifyIfEquationAsserts1(eqns,SOME(e),conditions1,{},inEqns);
        (eqnslst1,eqns1,eqns) := simplifyIfEquationAsserts(explst,eqnslst,elseenqs,e::conditions1,beqns::theneqns1,eqns);
      then
        (eqnslst1,eqns1,eqns);
  end match;
end simplifyIfEquationAsserts;

protected function simplifyIfEquationAsserts1
"author: Frenkel TUD 2012-07
  helper for simplifyIfEquationAsserts"
  input list<BackendDAE.Equation> brancheqns;
  input Option<DAE.Exp> condition;
  input list<DAE.Exp> conditions "reversed";
  input list<BackendDAE.Equation> brancheqns1;
  input list<BackendDAE.Equation> inEqns;
  output list<BackendDAE.Equation> obrancheqns;
  output list<BackendDAE.Equation> outEqns;
algorithm
  (obrancheqns,outEqns) := match(brancheqns, condition)
    local
      DAE.Exp e,cond,msg,level;
      BackendDAE.Equation eqn;
      list<BackendDAE.Equation> eqns,beqns;
      Integer size;
      DAE.ElementSource source,source1;
      DAE.Expand crefExpand;
      BackendDAE.EquationAttributes eqAttr;

    case ({}, _)
      then
        (listReverse(brancheqns1),inEqns);

    case (BackendDAE.ALGORITHM(size=size,alg=DAE.ALGORITHM_STMTS({DAE.STMT_ASSERT(cond=cond,msg=msg,level=level,source=source1)}),source=source,expand=crefExpand,attr=eqAttr)::eqns, NONE())
      algorithm
        e := List.fold(conditions,makeIfExp,cond);
        (beqns,eqns) :=  simplifyIfEquationAsserts1(eqns,condition,conditions,brancheqns1,BackendDAE.ALGORITHM(size,DAE.ALGORITHM_STMTS({DAE.STMT_ASSERT(e,msg,level,source1)}),source,crefExpand,eqAttr)::inEqns);
      then
        (beqns,eqns);

    case (BackendDAE.ALGORITHM(size=size,alg=DAE.ALGORITHM_STMTS({DAE.STMT_ASSERT(cond=cond,msg=msg,level=level,source=source1)}),source=source,expand=crefExpand,attr=eqAttr)::eqns, SOME(e))
      algorithm
        e := DAE.IFEXP(e,cond,DAE.BCONST(true));
        e := List.fold(conditions,makeIfExp,e);
        (beqns,eqns) := simplifyIfEquationAsserts1(eqns,condition,conditions,brancheqns1,BackendDAE.ALGORITHM(size,DAE.ALGORITHM_STMTS({DAE.STMT_ASSERT(e,msg,level,source1)}),source,crefExpand,eqAttr)::inEqns);
      then
        (beqns,eqns);

    case (BackendDAE.ALGORITHM(size=size,alg=DAE.ALGORITHM_STMTS({DAE.STMT_TERMINATE(msg=msg,source=source1)}),source=source,expand=crefExpand,attr=eqAttr)::eqns, NONE())
      algorithm
        e := List.fold(conditions,makeIfExp,DAE.BCONST(true));
        (beqns,eqns) :=  simplifyIfEquationAsserts1(eqns,condition,conditions,brancheqns1,BackendDAE.ALGORITHM(size,DAE.ALGORITHM_STMTS({DAE.STMT_IF(e,{DAE.STMT_TERMINATE(msg,source1)},DAE.NOELSE(),source1)}),source,crefExpand,eqAttr)::inEqns);
      then
        (beqns,eqns);

    case (BackendDAE.ALGORITHM(size=size,alg=DAE.ALGORITHM_STMTS({DAE.STMT_TERMINATE(msg=msg,source=source1)}),source=source,expand=crefExpand,attr=eqAttr)::eqns, SOME(e))
      algorithm
        e := List.fold(conditions,makeIfExp,e);
        (beqns,eqns) := simplifyIfEquationAsserts1(eqns,condition,conditions,brancheqns1,BackendDAE.ALGORITHM(size,DAE.ALGORITHM_STMTS({DAE.STMT_IF(e,{DAE.STMT_TERMINATE(msg,source1)},DAE.NOELSE(),source1)}),source,crefExpand,eqAttr)::inEqns);
      then
        (beqns,eqns);

    case (eqn::eqns, _)
      algorithm
        (beqns,eqns) := simplifyIfEquationAsserts1(eqns,condition,conditions,eqn::brancheqns1,inEqns);
      then
        (beqns,eqns);
  end match;
end simplifyIfEquationAsserts1;

protected function makeIfExp
  input DAE.Exp cond;
  input DAE.Exp else_;
  output DAE.Exp oExp;
algorithm
  oExp := DAE.IFEXP(cond,DAE.BCONST(true),else_);
end makeIfExp;

protected function countEquationsInBranches "
Checks that the number of equations is the same in all branches
of an if-equation"
  input list<list<BackendDAE.Equation>> trueBranches;
  input list<BackendDAE.Equation> falseBranch;
  input DAE.ElementSource source;
  output Integer nrOfEquations;
algorithm
  nrOfEquations := matchcontinue falseBranch
    local
      list<Boolean> b;
      list<String> strs;
      String str,eqstr;
      list<Integer> nrOfEquationsBranches;

    case _
      algorithm
        nrOfEquations := BackendEquation.equationLstSize(falseBranch);
        nrOfEquationsBranches := List.map(trueBranches, BackendEquation.equationLstSize);
        b := List.map1(nrOfEquationsBranches, intEq, nrOfEquations);
        true := List.reduce(b,boolAnd);
      then
        nrOfEquations;

    // An if-equation with non-parameter conditions must have an else-clause.
    case {}
      algorithm
        Error.addSourceMessage(Error.IF_EQUATION_MISSING_ELSE, {},
          ElementSource.getElementSourceFileInfo(source));
      then
        fail();

    // If if-equation with non-parameter conditions must have the same number of
    // equations in each branch.
    case _ :: _
      algorithm
        nrOfEquations := BackendEquation.equationLstSize(falseBranch);
        nrOfEquationsBranches := List.map(trueBranches, BackendEquation.equationLstSize);
        eqstr := stringDelimitList(List.map(listAppend(trueBranches,{falseBranch}),BackendDump.dumpEqnsStr),"\n");
        strs := List.map(nrOfEquationsBranches, intString);
        str := stringDelimitList(strs,",");
        str := "{" + str + "," + intString(nrOfEquations) + "}";
        Error.addSourceMessage(Error.IF_EQUATION_UNBALANCED_2,{str,eqstr},ElementSource.getElementSourceFileInfo(source));
      then
        fail();

  end matchcontinue;
end countEquationsInBranches;

protected function makeEquationLstToResidualExpLst
  input list<BackendDAE.Equation> eqLst;
  output list<DAE.Exp> oExpLst;
algorithm
  oExpLst := matchcontinue eqLst
    local
      list<BackendDAE.Equation> rest;
      list<DAE.Exp> exps1,exps2,exps;
      BackendDAE.Equation eq;
      DAE.ElementSource source;
      String str;
    case {} then {};
    case (eq as BackendDAE.ALGORITHM(source = source))::rest
      algorithm
        str := BackendDump.equationString(eq);
        str := Util.stringReplaceChar(str,"\n","");
        Error.addSourceMessage(Error.IF_EQUATION_WARNING,{str},ElementSource.getElementSourceFileInfo(source));
        exps := makeEquationLstToResidualExpLst(rest);
      then exps;
    case eq::rest
      algorithm
        exps1 := makeEquationToResidualExpLst(eq);
        exps2 := makeEquationLstToResidualExpLst(rest);
        exps := listAppend(exps1,exps2);
      then
        exps;
  end matchcontinue;
end makeEquationLstToResidualExpLst;

protected function makeEquationToResidualExpLst "
If-equations with more than 1 equation in each branch cannot be transformed
to a single equation with residual if-expression. This function translates such
equations to a list of residual if-expressions. Normal equations are translated
to a list with a single residual expression."
  input BackendDAE.Equation eq;
  output list<DAE.Exp> oExpLst;
algorithm
  oExpLst := matchcontinue eq
    local
      list<list<BackendDAE.Equation>> tbs;
      list<BackendDAE.Equation> fbs;
      list<DAE.Exp> conds, fbsExp,exps;
      list<list<DAE.Exp>> tbsExp;
      BackendDAE.Equation elt;
      DAE.Exp exp;

    case BackendDAE.IF_EQUATION(conditions=conds,eqnstrue=tbs,eqnsfalse=fbs)
      algorithm
        fbsExp := makeEquationLstToResidualExpLst(fbs);
        tbsExp := List.map(tbs, makeEquationLstToResidualExpLst);
        exps := makeResidualIfExpLst(conds,tbsExp,fbsExp);
      then
        exps;
    case elt
      algorithm
        exp:=makeEquationToResidualExp(elt);
      then
        {exp};
  end matchcontinue;
end makeEquationToResidualExpLst;

protected function makeResidualIfExpLst
  input list<DAE.Exp> inExp1;
  input list<list<DAE.Exp>> inExpLst2;
  input list<DAE.Exp> inExpLst3;
  output list<DAE.Exp> outExpLst;
algorithm
  outExpLst := match (inExp1,inExpLst2,inExpLst3)
    local
      list<list<DAE.Exp>> tbs,tbsRest;
      list<DAE.Exp> tbsFirst,fbs,rest_res;
      list<DAE.Exp> conds;
      DAE.Exp ifexp,fb;

    case (_,tbs,{})
      algorithm
        true := List.all(tbs, listEmpty);
      then {};

    case (conds,tbs,fb::fbs)
      algorithm
        tbsRest := List.map(tbs, listRest);
        rest_res := makeResidualIfExpLst(conds, tbsRest, fbs);

        tbsFirst := List.map(tbs,listHead);

        ifexp := Expression.makeNestedIf(conds,tbsFirst,fb);
      then
        (ifexp :: rest_res);
  end match;
end makeResidualIfExpLst;

public function makeEquationToResidualExp ""
  input BackendDAE.Equation eq;
  output DAE.Exp oExp;
algorithm
  oExp := matchcontinue eq
    local
      DAE.Exp e1,e2, e;
      list<DAE.Exp> expl, expl1;
      DAE.ComponentRef cr1;
      String str;
      DAE.Type ty;
      Integer idx;
      list<Integer> idxs;
    // normal equation
    case BackendDAE.EQUATION(exp=e1,scalar=e2)
      algorithm
        ty := Expression.typeof(e1);
        true := Types.isIntegerOrRealOrSubTypeOfEither(ty);
        oExp := Expression.expSub(e1,e2);
      then
        oExp;
    // equation from array TODO! check if this works!
    case BackendDAE.ARRAY_EQUATION(left=e1,right=e2)
      algorithm
        oExp := Expression.expSub(e1,e2);
      then
        oExp;
    // solved equation
    case BackendDAE.SOLVED_EQUATION(componentRef=cr1, exp=e2)
      algorithm
        e1 := Expression.crefExp(cr1);
        oExp := Expression.expSub(e1,e2);
      then
        oExp;
    // residual equation
    case BackendDAE.RESIDUAL_EQUATION(exp = oExp)
      then
        oExp;
    // complex equation
    // (x,_) = f(.)
    case BackendDAE.COMPLEX_EQUATION(left = DAE.TUPLE(expl), right = e2)
      algorithm
        expl1 := {};
        idxs := {};
        idx := 1;
        for elem in expl loop
          if Expression.isNotWild(elem) then
            idxs := idx :: idxs;
            expl1 := elem :: expl1;
          end if;
          idx := idx + 1;
        end for;
        {e} :=  expl1;
        {idx} := idxs;
        oExp := Expression.expSub(e, DAE.TSUB(e2,idx,Expression.typeof(e)));
        //print("\n" + ExpressionDump.dumpExpStr(oExp,0));
      then oExp;
    case BackendDAE.COMPLEX_EQUATION(left = e1, right = e2)
      algorithm
        oExp := Expression.expSub(e1,e2);
      then
        oExp;
    // failure
    case _
      algorithm
        str := "- BackendDAEOptimize.makeEquationToResidualExp failed to transform equation: " + BackendDump.equationString(eq) + " to residual form!";
        Error.addMessage(Error.INTERNAL_ERROR, {str});
      then fail();
  end matchcontinue;
end makeEquationToResidualExp;

protected function makeEquationsFromResiduals
  input list<DAE.Exp> inExp1 "conds";
  input list<list<DAE.Exp>> inExpLst2 "tbs";
  input list<DAE.Exp> inExpLst3;
  input DAE.ElementSource inSource "the origin of the element";
  input BackendDAE.EquationAttributes inEqAttr;
  output list<BackendDAE.Equation> outExpLst;
algorithm
  outExpLst := match inExpLst3
    local
      list<list<DAE.Exp>> tbsRest;
      list<DAE.Exp> tbsFirst, fbs;
      DAE.Exp ifexp, fb;
      BackendDAE.Equation eq;
      list<BackendDAE.Equation> rest_res;
      DAE.Exp zeroExp;
      Integer size;

    case {}
      algorithm
        true := List.all(inExpLst2, listEmpty);
      then {};

    case fb::fbs
      algorithm
        size := Expression.sizeOf(Expression.typeof(fb));
        tbsRest := List.map(inExpLst2, listRest);
        rest_res := makeEquationsFromResiduals(inExp1, tbsRest, fbs, inSource, inEqAttr);
        tbsFirst := List.map(inExpLst2, listHead);
        ifexp := Expression.makeNestedIf(inExp1,tbsFirst,fb);
        if size==1 then
          eq := BackendDAE.EQUATION(DAE.RCONST(0.0), ifexp, inSource, inEqAttr);
        else
          zeroExp := Expression.createZeroExpression(Expression.typeof(fb));
          eq := BackendDAE.COMPLEX_EQUATION(size, zeroExp, ifexp, inSource, inEqAttr);
        end if;

      then (eq::rest_res);
  end match;
end makeEquationsFromResiduals;


// =============================================================================
// simplify semiLinear calls
//
// =============================================================================

public function simplifysemiLinear "author: Frenkel TUD 2012-08
  This function traveres all equations and tries to simplify calls to semiLinear"
  input BackendDAE.BackendDAE dae;
  output BackendDAE.BackendDAE odae;
algorithm
  odae := BackendDAEUtil.mapEqSystem(dae,simplifysemiLinearWork);
end simplifysemiLinear;

protected function simplifysemiLinearWork "author: Frenkel TUD 2012-08
  This function traveres all equations and tries to simplify calls to semiLinear"
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared ishared;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
algorithm
  (osyst,oshared) := matchcontinue isyst
    local
      BackendDAE.EquationArray eqns;
      list<tuple<BackendDAE.Equation,Integer>> eqnslst;
      BackendDAE.EqSystem syst;
      array<list<tuple<BackendDAE.Equation,Integer>>> eqnsarray;
      BackendDAE.EqSystem syst;

    case syst as BackendDAE.EQSYSTEM(orderedEqs=eqns)
      algorithm
        // traverse the equations and collect all semiLinear calls  y=semiLinear(x,sa,sb)
        (eqns, (eqnslst,_,true)) := BackendEquation.traverseEquationArray_WithUpdate(eqns,simplifysemiLinearFinder,({},0,false));
        // sort for (y,x) pairs
        eqnsarray := semiLinearSort(eqnslst, HashTableExpToIndex.emptyHashTable(), 1, arrayCreate(5, {}));
        eqnsarray := semiLinearSort1(arrayList(eqnsarray), 1, arrayCreate(5, {}));
        // optimize
        // y = semiLinear(x,sa,s1)
        // y = semiLinear(x,s1,s2)
        // y = semiLinear(x,s2,s3)
        // ...
        // y = semiLinear(x,sn,sb)
        // ->
        // s1 = if (x>=0) then sa else sb
        // s2 = s1
        // s3 = s2
        // ..
        // sn = sn-1
        // y = semiLinear(x,sa,sb)
        eqnslst := Array.fold(eqnsarray, semiLinearOptimize, {});
        // replace the equations in the system
        syst.orderedEqs := List.fold(eqnslst, semiLinearReplaceEqns, eqns);
      then (BackendDAEUtil.clearEqSyst(syst), ishared);

    else
      then (isyst,ishared);
  end matchcontinue;
end simplifysemiLinearWork;

protected function semiLinearReplaceEqns "author: Frenkel TUD 2012-08
  helper for simplifysemiLinear"
  input tuple<BackendDAE.Equation, Integer /*zero-based*/> iTpl;
  input BackendDAE.EquationArray iEqns;
  output BackendDAE.EquationArray oEqns;
protected
  BackendDAE.Equation eqn;
  Integer index;
algorithm
  (eqn, index) := iTpl;
  if Flags.isSet(Flags.SEMILINEAR) then
    BackendDump.debugStrEqnStr("Replace with ", eqn, "\n");
  end if;
  oEqns := BackendEquation.setAtIndex(iEqns, index+1, eqn);
end semiLinearReplaceEqns;

protected function semiLinearOptimize
"author: Frenkel TUD 2012-08
  helper for simplifysemiLinear"
  input list<tuple<BackendDAE.Equation,Integer>> eqnslst;
  input list<tuple<BackendDAE.Equation,Integer>> iAcc;
  output list<tuple<BackendDAE.Equation,Integer>> oAcc;
algorithm
  oAcc := matchcontinue eqnslst
    local
      HashTableExpToIndex.HashTable ht,ht1;
      array<tuple<BackendDAE.Equation,Integer>> eqnsarray;
      list<DAE.Exp> explst;
    case _::{} then iAcc;
    case _
      algorithm
        // get HashMab sa-> index
        ht := HashTableExpToIndex.emptyHashTable();
        ht1 := HashTableExpToIndex.emptyHashTable();
        (ht,ht1) := semiLinearOptimize1(eqnslst,1,ht,ht1);
        // get sa
        explst := List.fold1(BaseHashTable.hashTableKeyList(ht),semiLinearGetSA,ht1,{});
        eqnsarray := listArray(eqnslst);
        // optimize
      then
        semiLinearOptimize2(explst,ht,eqnsarray,iAcc);
    case _ then iAcc;
  end matchcontinue;
end semiLinearOptimize;

protected function semiLinearOptimize2
"author: Frenkel TUD 2012-08
  helper for simplifysemiLinear"
  input list<DAE.Exp> saLst;
  input HashTableExpToIndex.HashTable iHt;
  input array<tuple<BackendDAE.Equation,Integer>> IEqnsarray;
  input list<tuple<BackendDAE.Equation,Integer>> iAcc;
  output list<tuple<BackendDAE.Equation,Integer>> oAcc;
algorithm
  oAcc := matchcontinue saLst
    local
      DAE.Exp sa,sb,s1,y,x;
      list<DAE.Exp> rest;
      list<tuple<DAE.Exp,Integer,DAE.ElementSource>> explst;
      list<tuple<BackendDAE.Equation,Integer>> acc;
      BackendDAE.Equation eqn,eqn1;
      Integer i1,index,index1;
      Absyn.Path path;
      DAE.CallAttributes attr;
      DAE.ElementSource source,source1;
      BackendDAE.EquationAttributes eqAttr;
    case {} then iAcc;
    case sa::rest
      algorithm
        i1 := BaseHashTable.get(sa,iHt);
        (BackendDAE.EQUATION(exp=y,scalar=DAE.CALL(path=path,expLst = {x,_,s1},attr=attr),source=source,attr=eqAttr),index) := IEqnsarray[i1];
        // get Order of s1,s2,s3,..,sn,sb
        (sb,source1,index1,explst) := semiLinearOptimize3(s1,source,index,iHt,IEqnsarray,{});
        // generate optimized equations
        // s1 = if (x>=0) then sa else sb
        // s2 = s1
        // ..
        // sn = sn-1
        // y = semiLinear(x,sa,sb)
        eqn := BackendDAE.EQUATION(s1,DAE.IFEXP(DAE.CALL(Absyn.IDENT("noEvent"),{DAE.RELATION(x,DAE.GREATEREQ(DAE.T_REAL_DEFAULT),DAE.RCONST(0.0),-1,NONE())},DAE.callAttrBuiltinBool),sa,sb),source,eqAttr);
        eqn1 := BackendDAE.EQUATION(y,DAE.CALL(path,{x,sa,sb},attr),source1,eqAttr);
        acc := semiLinearOptimize4(explst,(eqn1,index1)::iAcc, eqAttr);
      then
        semiLinearOptimize2(rest,iHt,IEqnsarray,(eqn,index)::acc);
    case _::rest
      then
        semiLinearOptimize2(rest,iHt,IEqnsarray,iAcc);
  end matchcontinue;
end semiLinearOptimize2;

protected function semiLinearOptimize4
"author: Frenkel TUD 2012-08
  helper for simplifysemiLinear"
  input list<tuple<DAE.Exp,Integer,DAE.ElementSource>> explst;
  input list<tuple<BackendDAE.Equation,Integer>> iAcc;
  input BackendDAE.EquationAttributes inEqAttr;
  output list<tuple<BackendDAE.Equation,Integer>> oAcc;
algorithm
  oAcc := match explst
    local
      DAE.Exp s1,s2;
      list<tuple<DAE.Exp,Integer,DAE.ElementSource>> rest;
      Integer index;
      BackendDAE.Equation eqn;
      DAE.ElementSource source;
    case {} then iAcc;
    case _::{} then iAcc;
    case (s2,index,source)::(rest as ((s1,_,_)::_))
      algorithm
        eqn := BackendDAE.EQUATION(s2, s1, source, inEqAttr);
      then
        semiLinearOptimize4(rest, (eqn, index)::iAcc, inEqAttr);
  end match;
end semiLinearOptimize4;

protected function semiLinearOptimize3
"author: Frenkel TUD 2012-08
  helper for simplifysemiLinear"
  input DAE.Exp exp;
  input DAE.ElementSource isource;
  input Integer iIndex;
  input HashTableExpToIndex.HashTable iHt;
  input array<tuple<BackendDAE.Equation,Integer>> IEqnsarray;
  input list<tuple<DAE.Exp,Integer,DAE.ElementSource>> iAcc;
  output DAE.Exp slast;
  output DAE.ElementSource osource;
  output Integer oIndex;
  output list<tuple<DAE.Exp,Integer,DAE.ElementSource>> oAcc;
algorithm
  (slast,osource,oIndex,oAcc) := matchcontinue iAcc
    local
      DAE.Exp sb;
      Integer i,index;
      DAE.ElementSource source;
    case _
      algorithm
        i := BaseHashTable.get(exp,iHt);
        (BackendDAE.EQUATION(scalar=DAE.CALL(expLst = {_,_,sb}),source=source),index) := IEqnsarray[i];
        (sb,source,index,oAcc) := semiLinearOptimize3(sb,source,index,iHt,IEqnsarray,(exp,iIndex,source)::iAcc);
      then
        (sb,source,index,oAcc);
    case _
      then
        (exp,isource,iIndex,iAcc);
  end matchcontinue;
end semiLinearOptimize3;

protected function semiLinearGetSA
"author: Frenkel TUD 2012-08
  helper for simplifysemiLinear"
  input DAE.Exp key;
  input HashTableExpToIndex.HashTable iHt1;
  input list<DAE.Exp> iAcc;
  output list<DAE.Exp> oAcc;
algorithm
  oAcc := if BaseHashTable.hasKey(key, iHt1) then iAcc else key::iAcc;
end semiLinearGetSA;

protected function semiLinearOptimize1
"author: Frenkel TUD 2012-08
  helper for simplifysemiLinear"
  input list<tuple<BackendDAE.Equation,Integer>> eqnslst;
  input Integer i;
  input HashTableExpToIndex.HashTable iHt;
  input HashTableExpToIndex.HashTable iHt1;
  output HashTableExpToIndex.HashTable oHt;
  output HashTableExpToIndex.HashTable oHt1;
algorithm
  (oHt,oHt1) := match eqnslst
    local
      list<tuple<BackendDAE.Equation,Integer>> rest;
      HashTableExpToIndex.HashTable ht,ht1;
      DAE.Exp sa,sb;
    case {} then (iHt,iHt1);
    case (BackendDAE.EQUATION(scalar=DAE.CALL(expLst = {_,sa,sb})),_)::rest
      algorithm
        ht := BaseHashTable.add((sa,i), iHt);
        ht1 := BaseHashTable.add((sb,i), iHt1);
        (ht,ht1) := semiLinearOptimize1(rest,i+1,ht,ht1);
      then
        (ht,ht1);
  end match;
end semiLinearOptimize1;

protected function semiLinearSort "author: Frenkel TUD 2012-08
  helper for simplifysemiLinear"
  input  list<tuple<BackendDAE.Equation,Integer>> eqnslst;
  input  HashTableExpToIndex.HashTable iHt;
  input  Integer size;
  input  array<list<tuple<BackendDAE.Equation,Integer>>> iEqnsarray;
  output  array<list<tuple<BackendDAE.Equation,Integer>>> oEqnsarray;
algorithm
  oEqnsarray := matchcontinue eqnslst
    local
     BackendDAE.Equation eqn;
     Integer index,i;
     list<tuple<BackendDAE.Equation,Integer>> rest,eqns;
     HashTableExpToIndex.HashTable ht;
     DAE.Exp y;
     array<list<tuple<BackendDAE.Equation,Integer>>> eqnsarray;
    case {} then iEqnsarray;
    case (eqn as BackendDAE.EQUATION(exp=y),index)::rest
      algorithm
        i := BaseHashTable.get(y,iHt);
        eqns := iEqnsarray[i];
        eqnsarray := arrayUpdate(iEqnsarray,i,(eqn,index)::eqns);
      then
        semiLinearSort(rest,iHt,size,eqnsarray);
    case (eqn as BackendDAE.EQUATION(exp=y),index)::rest
      algorithm
        ht := BaseHashTable.add((y,size), iHt);
        // expand if necesarray
        eqnsarray := if intGt(size,arrayLength(iEqnsarray)) then Array.expand(5, iEqnsarray, {}) else iEqnsarray;
        eqnsarray := arrayUpdate(eqnsarray,size,{(eqn,index)});
      then
        semiLinearSort(rest,ht,size+1,eqnsarray);
  end matchcontinue;
end semiLinearSort;

protected function semiLinearSort1
"author: Frenkel TUD 2012-08
  helper for simplifysemiLinear"
  input  list<list<tuple<BackendDAE.Equation,Integer>>> eqnslstlst;
  input  Integer size;
  input  array<list<tuple<BackendDAE.Equation,Integer>>> iEqnsarray;
  output  array<list<tuple<BackendDAE.Equation,Integer>>> oEqnsarray;
algorithm
  oEqnsarray := match eqnslstlst
    local
     Integer size1;
     tuple<BackendDAE.Equation,Integer> tpl;
     list<tuple<BackendDAE.Equation,Integer>> eqns;
     list<list<tuple<BackendDAE.Equation,Integer>>> rest;
     HashTableExpToIndex.HashTable ht;
     array<list<tuple<BackendDAE.Equation,Integer>>> eqnsarray;
    case {} then iEqnsarray;
    case (tpl::{})::rest
      algorithm
        // expand if necesarray
        eqnsarray := if intGt(size,arrayLength(iEqnsarray)) then Array.expand(5, iEqnsarray, {}) else iEqnsarray;
        eqnsarray := arrayUpdate(eqnsarray,size,{tpl});
      then
        semiLinearSort1(rest,size+1,eqnsarray);
    case eqns::rest
      algorithm
        ht := HashTableExpToIndex.emptyHashTable();
        (size1,eqnsarray) := semiLinearSort2(eqns,ht,size,iEqnsarray);
      then
        semiLinearSort1(rest,size1,eqnsarray);
  end match;
end semiLinearSort1;

protected function semiLinearSort2
"author: Frenkel TUD 2012-08
  helper for simplifysemiLinear"
  input  list<tuple<BackendDAE.Equation,Integer>> eqnslst;
  input  HashTableExpToIndex.HashTable iHt;
  input  Integer size;
  input  array<list<tuple<BackendDAE.Equation,Integer>>> iEqnsarray;
  output  Integer osize;
  output  array<list<tuple<BackendDAE.Equation,Integer>>> oEqnsarray;
algorithm
  (osize,oEqnsarray) := matchcontinue eqnslst
    local
     BackendDAE.Equation eqn;
     Integer index,i;
     list<tuple<BackendDAE.Equation,Integer>> rest,eqns;
     HashTableExpToIndex.HashTable ht;
     DAE.Exp x;
     array<list<tuple<BackendDAE.Equation,Integer>>> eqnsarray;
    case {} then (size,iEqnsarray);
    case (eqn as BackendDAE.EQUATION(scalar=DAE.CALL(expLst = x::_)),index)::rest
      algorithm
        i := BaseHashTable.get(x,iHt);
        eqns := iEqnsarray[i];
        eqnsarray := arrayUpdate(iEqnsarray,i,(eqn,index)::eqns);
        (i,eqnsarray) := semiLinearSort2(rest,iHt,size,eqnsarray);
      then
        (i,eqnsarray);
    case (eqn as BackendDAE.EQUATION(scalar=DAE.CALL(expLst = x::_)),index)::rest
      algorithm
        ht := BaseHashTable.add((x,size), iHt);
        // expand if necesarray
        eqnsarray := if intGt(size,arrayLength(iEqnsarray)) then Array.expand(5, iEqnsarray, {}) else iEqnsarray;
        eqnsarray := arrayUpdate(eqnsarray,size,{(eqn,index)});
        (i,eqnsarray) := semiLinearSort2(rest,ht,size+1,eqnsarray);
      then
        (i,eqnsarray);
  end matchcontinue;
end semiLinearSort2;

protected function simplifysemiLinearFinder
"helper for simplifysemiLinear"
  input BackendDAE.Equation inEq;
  input tuple<list<tuple<BackendDAE.Equation,Integer>>,Integer,Boolean> inTpl;
  output BackendDAE.Equation outEq;
  output tuple<list<tuple<BackendDAE.Equation,Integer>>,Integer,Boolean> outTpl;
algorithm
  (outEq,outTpl) := matchcontinue (inEq,inTpl)
    local
      BackendDAE.Equation eqn;
      list<tuple<BackendDAE.Equation,Integer>> eqnslst;
      Integer index;
      Boolean b;
      DAE.Exp x,y,sa,sb;
      DAE.ElementSource source;
      Absyn.Path path;
      DAE.CallAttributes attr;
      BackendDAE.EquationAttributes eqAttr;

    // 0 = semiLinear(0,sa,sb) -> sa=sb
    case (BackendDAE.EQUATION(exp=y,scalar=DAE.CALL(path=Absyn.IDENT("semiLinear"),expLst={x,sa,sb}),source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        true := Expression.isZero(y);
        true := Expression.isZero(x);
      then (BackendDAE.EQUATION(sa,sb,source,eqAttr),(eqnslst,index+1,true));
    case (BackendDAE.EQUATION(exp=DAE.CALL(path=Absyn.IDENT("semiLinear"),expLst={x,sa,sb}),scalar=y,source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        true := Expression.isZero(y);
        true := Expression.isZero(x);
      then (BackendDAE.EQUATION(sa,sb,source,eqAttr),(eqnslst,index+1,true));
    case (BackendDAE.EQUATION(exp=y,scalar=DAE.UNARY(exp=DAE.CALL(path=Absyn.IDENT("semiLinear"),expLst={x,sa,sb})),source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        true := Expression.isZero(y);
        true := Expression.isZero(x);
      then (BackendDAE.EQUATION(sa,sb,source,eqAttr),(eqnslst,index+1,true));
    case (BackendDAE.EQUATION(exp=DAE.UNARY(exp=DAE.CALL(path=Absyn.IDENT("semiLinear"),expLst={x,sa,sb})),scalar=y,source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        true := Expression.isZero(y);
        true := Expression.isZero(x);
      then (BackendDAE.EQUATION(sa,sb,source,eqAttr),(eqnslst,index+1,true));
    // y = -semiLinear(-x,sb,sa) -> y = semiLinear(x,sa,sb)
    case (BackendDAE.EQUATION(exp=y,scalar=DAE.UNARY(exp=DAE.CALL(path=path as Absyn.IDENT("semiLinear"),expLst={DAE.UNARY(exp=x),sb,sa},attr=attr)),source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        eqn := BackendDAE.EQUATION(y,DAE.CALL(path,{x,sa,sb},attr),source,eqAttr);
        if Flags.isSet(Flags.SEMILINEAR) then
          BackendDump.debugStrEqnStr("Found semiLinear ",eqn,"\n");
        end if;
      then (eqn,((eqn,index)::eqnslst,index+1,true));
    case (BackendDAE.EQUATION(exp=DAE.UNARY(exp=DAE.CALL(path=path as Absyn.IDENT("semiLinear"),expLst={DAE.UNARY(exp=x),sb,sa},attr=attr)),scalar=y,source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        eqn := BackendDAE.EQUATION(y,DAE.CALL(path,{x,sa,sb},attr),source,eqAttr);
        if Flags.isSet(Flags.SEMILINEAR) then
          BackendDump.debugStrEqnStr("Found semiLinear ",eqn,"\n");
        end if;
      then (eqn,((eqn,index)::eqnslst,index+1,true));
    // -y = semiLinear(-x,sb,sa) -> y = semiLinear(x,sa,sb)
    case (BackendDAE.EQUATION(exp=DAE.UNARY(exp=y),scalar=DAE.CALL(path = path as Absyn.IDENT("semiLinear"), expLst = {DAE.UNARY(exp=x),sb,sa},attr=attr),source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        eqn := BackendDAE.EQUATION(y,DAE.CALL(path,{x,sa,sb},attr),source,eqAttr);
        if Flags.isSet(Flags.SEMILINEAR) then
          BackendDump.debugStrEqnStr("Found semiLinear ",eqn,"\n");
        end if;
      then (eqn,((eqn,index)::eqnslst,index+1,true));
    case (BackendDAE.EQUATION(exp=DAE.CALL(path = path as Absyn.IDENT("semiLinear"), expLst = {DAE.UNARY(exp=x),sb,sa},attr=attr),scalar=DAE.UNARY(exp=y),source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        eqn := BackendDAE.EQUATION(y,DAE.CALL(path,{x,sa,sb},attr),source,eqAttr);
        if Flags.isSet(Flags.SEMILINEAR) then
          BackendDump.debugStrEqnStr("Found semiLinear ",eqn,"\n");
        end if;
      then (eqn,((eqn,index)::eqnslst,index+1,true));
    // y = semiLinear(-x,sb,sa) -> -y = semiLinear(x,sa,sb)
    case (BackendDAE.EQUATION(exp=y,scalar=DAE.CALL(path = path as Absyn.IDENT("semiLinear"), expLst = {DAE.UNARY(exp=x),sb,sa},attr=attr),source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        y := Expression.negate(y);
        eqn := BackendDAE.EQUATION(y,DAE.CALL(path,{x,sa,sb},attr),source,eqAttr);
        if Flags.isSet(Flags.SEMILINEAR) then
          BackendDump.debugStrEqnStr("Found semiLinear ",eqn,"\n");
        end if;
      then (eqn,((eqn,index)::eqnslst,index+1,true));
    case (BackendDAE.EQUATION(exp=DAE.CALL(path = path as Absyn.IDENT("semiLinear"), expLst = {DAE.UNARY(exp=x),sb,sa},attr=attr),scalar=y,source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        y := Expression.negate(y);
        eqn := BackendDAE.EQUATION(y,DAE.CALL(path,{x,sa,sb},attr),source,eqAttr);
        if Flags.isSet(Flags.SEMILINEAR) then
          BackendDump.debugStrEqnStr("Found semiLinear ",eqn,"\n");
        end if;
      then (eqn,((eqn,index)::eqnslst,index+1,true));
    // y = semiLinear(x,sa,sb)
    case (eqn as BackendDAE.EQUATION(scalar=DAE.CALL(path =Absyn.IDENT("semiLinear"))),(eqnslst,index,_))
      algorithm
        if Flags.isSet(Flags.SEMILINEAR) then
          BackendDump.debugStrEqnStr("Found semiLinear ",eqn,"\n");
        end if;
      then (eqn,((eqn,index)::eqnslst,index+1,true));
    case (eqn as BackendDAE.EQUATION(exp=DAE.CALL(path =Absyn.IDENT("semiLinear"))),(eqnslst,index,_))
      algorithm
        if Flags.isSet(Flags.SEMILINEAR) then
          BackendDump.debugStrEqnStr("Found semiLinear ",eqn,"\n");
        end if;
      then (eqn,((eqn,index)::eqnslst,index+1,true));
    case (BackendDAE.EQUATION(exp=y,scalar=DAE.UNARY(exp= x as DAE.CALL(path = Absyn.IDENT("semiLinear"))),source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        y := Expression.negate(y);
        eqn := BackendDAE.EQUATION(y,x,source,eqAttr);
        if Flags.isSet(Flags.SEMILINEAR) then
          BackendDump.debugStrEqnStr("Found semiLinear ",eqn,"\n");
        end if;
      then (eqn,((eqn,index)::eqnslst,index+1,true));
    case (BackendDAE.EQUATION(exp=DAE.UNARY(exp= x as DAE.CALL(path = Absyn.IDENT("semiLinear"))),scalar=y,source=source,attr=eqAttr),(eqnslst,index,_))
      algorithm
        y := Expression.negate(y);
        eqn := BackendDAE.EQUATION(y,x,source,eqAttr);
        if Flags.isSet(Flags.SEMILINEAR) then
          BackendDump.debugStrEqnStr("Found semiLinear ",eqn,"\n");
        end if;
      then (eqn,((eqn,index)::eqnslst,index+1,true));

    case (eqn,(eqnslst,index,b)) then (eqn,(eqnslst,index+1,b));
  end matchcontinue;
end simplifysemiLinearFinder;

// =============================================================================
// remove constants stuff
//
// =============================================================================

public function removeConstants "author: Frenkel TUD"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := match inDAE
    local
      BackendDAE.Variables globalKnownVars;
      BackendVarTransform.VariableReplacements repl;
      BackendDAE.EqSystems systs;
      BackendDAE.Shared shared;
      list<BackendDAE.Equation> lsteqns;
      Boolean b;
    case BackendDAE.DAE(systs, shared as BackendDAE.SHARED(globalKnownVars=globalKnownVars))
      algorithm
        repl := BackendVarTransform.emptyReplacements();
        repl := BackendVariable.traverseBackendDAEVars(globalKnownVars, removeConstantsFinder, repl);

        (globalKnownVars, (repl, _)) := BackendVariable.traverseBackendDAEVarsWithUpdate(globalKnownVars, replaceFinalVarTraverser, (repl, 0));

        if Flags.isSet(Flags.DUMP_CONST_REPL) then
          BackendVarTransform.dumpReplacements(repl);
        end if;

        lsteqns := BackendEquation.equationList(shared.initialEqs);
        (lsteqns, b) := BackendVarTransform.replaceEquations(lsteqns, repl, NONE());
        shared.initialEqs := if b then BackendEquation.listEquation(lsteqns) else shared.initialEqs;

        lsteqns := BackendEquation.equationList(shared.removedEqs);
        (lsteqns, b) := BackendVarTransform.replaceEquations(lsteqns, repl, NONE());
        shared.removedEqs := if b then BackendEquation.listEquation(lsteqns) else shared.removedEqs;


        systs := List.map1(systs, removeConstantsWork, repl);

      then BackendDAE.DAE(systs, shared);
  end match;
end removeConstants;

protected function removeConstantsWork "author: Frenkel TUD"
  input BackendDAE.EqSystem inEqSystem;
  input BackendVarTransform.VariableReplacements repl;
  output BackendDAE.EqSystem outEqSystem;
algorithm
  outEqSystem := match inEqSystem
    local
      BackendDAE.Variables vars;
      list<BackendDAE.Equation> lsteqns;
      Boolean b;
      BackendDAE.EqSystem syst;
    case syst as BackendDAE.EQSYSTEM(orderedVars=vars)
      algorithm
        BackendVariable.traverseBackendDAEVarsWithUpdate(vars, replaceFinalVarTraverser, (repl, 0));

        (lsteqns, b) := BackendVarTransform.replaceEquations(BackendEquation.equationList(syst.orderedEqs), repl, NONE());
        if b then
          syst.orderedEqs := BackendEquation.listEquation(lsteqns);
          syst := BackendDAEUtil.clearEqSyst(syst);
        end if;

        (lsteqns, b) := BackendVarTransform.replaceEquations(BackendEquation.equationList(syst.removedEqs), repl, NONE());
        if b then
          syst.removedEqs := BackendEquation.listEquation(lsteqns);
        end if;

      then syst;
  end match;
end removeConstantsWork;

protected function removeConstantsFinder
  input BackendDAE.Var inVar;
  input BackendVarTransform.VariableReplacements inRepl;
  output BackendDAE.Var outVar;
  output BackendVarTransform.VariableReplacements outRepl;
algorithm
  (outVar,outRepl) := matchcontinue (inVar,inRepl)
    local
      BackendDAE.Var v;
      BackendVarTransform.VariableReplacements repl, repl_1;
      DAE.ComponentRef varName;
      DAE.Exp exp;

    case (v as BackendDAE.VAR(varName=varName, varKind=BackendDAE.CONST(), bindExp=SOME(exp)), repl)
      algorithm
        repl_1 := BackendVarTransform.addReplacement(repl, varName, exp, NONE());
      then (v, repl_1);

    else (inVar,inRepl);
  end matchcontinue;
end removeConstantsFinder;


// =============================================================================
// reaplace edge and change with (b and not pre(b)) and (v <> pre(v))
//
// =============================================================================

public function replaceEdgeChange "author: Frenkel TUD 2012-11
  edge(b) = b and not pre(b)
  change(b) = v <> pre(v)"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  (outDAE,_) := BackendDAEUtil.mapEqSystemAndFold(inDAE, replaceEdgeChange0, false);
  outDAE := replaceEdgeChangeShared(outDAE);
end replaceEdgeChange;

protected function replaceEdgeChange0 "author: Frenkel TUD 2012-11"
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared inShared;
  input Boolean inChanged;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared outShared = inShared;
  output Boolean outChanged;
algorithm
  (osyst, outChanged) := matchcontinue isyst
    local
      BackendDAE.EquationArray orderedEqs, removedEqs;

    case BackendDAE.EQSYSTEM(orderedEqs=orderedEqs, removedEqs=removedEqs)
    algorithm
      BackendDAEUtil.traverseBackendDAEExpsEqns(orderedEqs, traverserreplaceEdgeChange, false);
      BackendDAEUtil.traverseBackendDAEExpsEqns(removedEqs, traverserreplaceEdgeChange, false);
    then (isyst, true);

    else (isyst, inChanged);
  end matchcontinue;
end replaceEdgeChange0;

protected function traverserreplaceEdgeChange "author: Frenkel TUD 2012-11"
  input DAE.Exp e;
  input Boolean b;
  output DAE.Exp oe;
  output Boolean ob;
algorithm
  (oe,ob) := Expression.traverseExpBottomUp(e,traverserExpreplaceEdgeChange,b);
end traverserreplaceEdgeChange;

protected function traverserExpreplaceEdgeChange "author: Frenkel TUD 2012-11"
  input DAE.Exp inExp;
  input Boolean inB;
  output DAE.Exp outExp;
  output Boolean outB;
algorithm
  (outExp,outB) := matchcontinue inExp
    local
      DAE.Exp e;
      DAE.Type ty;

    // change(v) -> v <> pre(v)
    case DAE.CALL(path=Absyn.IDENT(name = "change"), expLst={e})
      algorithm
        ty := Expression.typeof(e);
      then (DAE.RELATION(e, DAE.NEQUAL(ty), DAE.CALL(Absyn.IDENT("pre"), {e}, DAE.CALL_ATTR(ty, false, true, false, false, DAE.NO_INLINE(), DAE.NO_TAIL(), DAE.NoReturn.RETURNS)), -1, NONE()), true);

    // edge(b) = b and not pre(b)
    case DAE.CALL(path=Absyn.IDENT(name = "edge"), expLst={e})
      algorithm
        ty := Expression.typeof(e);
      then (DAE.LBINARY(e, DAE.AND(ty), DAE.LUNARY(DAE.NOT(ty), DAE.CALL(Absyn.IDENT("pre"), {e}, DAE.CALL_ATTR(ty, false, true, false, false, DAE.NO_INLINE(), DAE.NO_TAIL(), DAE.NoReturn.RETURNS)))), true);

    else (inExp,inB);
  end matchcontinue;
end traverserExpreplaceEdgeChange;

protected function replaceEdgeChangeShared "author: Frenkel TUD 2012-11"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := match inDAE
    local
      BackendDAE.EquationArray remeqns;
      BackendDAE.EqSystems systs;
      BackendDAE.Shared shared;
    case BackendDAE.DAE(systs, shared as BackendDAE.SHARED(removedEqs=remeqns))
      algorithm
        BackendDAEUtil.traverseBackendDAEExpsEqns(remeqns, traverserreplaceEdgeChange, false);
      then BackendDAE.DAE(systs, shared);
  end match;
end replaceEdgeChangeShared;


// =============================================================================
// section for preOptModule >>removeLocalKnownVars<<
//
// =============================================================================

public function removeLocalKnownVars "Looks for equations only depending on one variable and save them in localKnownVars."
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := BackendDAEUtil.mapEqSystem(inDAE, removeLocalKnownVars2);
end removeLocalKnownVars;


public function removeLocalKnownVars2
  input output BackendDAE.EqSystem syst;
  input output BackendDAE.Shared shared;
protected
  BackendDAE.AdjacencyMatrix m;
  BackendDAE.Var potentialLocalKnownVar;
  BackendDAE.Equation potentialGlobalKnownEquation;
  BackendDAE.Variables orderedVars = syst.orderedVars;
  BackendDAE.EquationArray orderedEqs = syst.orderedEqs;
  DAE.Exp lhs;
  DAE.Exp rhs;
  DAE.Exp crefExp;
  DAE.Exp binding;
  list<Integer> localKnownVars={};
  list<Integer> localKnownEqns={};
  Integer eindex=0;
  Integer vindex;
algorithm
  (_,m,_,_,_) := BackendDAEUtil.getAdjacencyMatrixScalar(syst, BackendDAE.NORMAL(),NONE(), BackendDAEUtil.isInitializationDAE(shared));

  // Delete negative entries from adjacency matrix
  m := Array.map(m,Tearing.deleteNegativeEntries);

  for row in m loop
    eindex := eindex+1;
    if listLength(row) == 1 then
      {vindex} := row;
      //print("Variable: " + intString(vindex) + "\n");
      //print("Equation: " + intString(eindex) + "\n\n");

      potentialLocalKnownVar := BackendVariable.getVarAt(orderedVars,vindex);
      potentialGlobalKnownEquation := BackendEquation.get(orderedEqs,eindex);

      try
        BackendDAE.EQUATION(exp = lhs, scalar = rhs) := potentialGlobalKnownEquation;
        crefExp := BackendVariable.varExp(potentialLocalKnownVar);
        (binding,_) := ExpressionSolve.solve(lhs,rhs,crefExp, NONE());
        potentialLocalKnownVar := BackendVariable.setBindExp(potentialLocalKnownVar, SOME(binding));
        localKnownVars := vindex::localKnownVars;
        localKnownEqns := eindex::localKnownEqns;
        shared.localKnownVars := BackendVariable.addVar(potentialLocalKnownVar, shared.localKnownVars);
      else
      end try;
    end if;
  end for;
  localKnownVars := List.sort(localKnownVars, intLt);
  localKnownEqns := listReverse(localKnownEqns);


  for var in localKnownVars loop
    orderedVars := BackendVariable.removeVar(var, orderedVars);
  end for;

  for eqn in localKnownEqns loop
    orderedEqs := BackendEquation.delete(eqn, orderedEqs);
  end for;

  // delete adjacency matrix
  syst.m := NONE();
  syst.mT := NONE();
  syst.matching := BackendDAE.NO_MATCHING();

  // TODO: remove this
  syst.orderedVars := BackendVariable.listVar(BackendVariable.varList(orderedVars));
  syst.orderedEqs := orderedEqs;
end removeLocalKnownVars2;


// =============================================================================
// section for postOptModule >>addInitialStmtsToAlgorithms<<
//
//   Real a[3];
// algorithm       -->  algorithm
//   a[1] := 1.0;         a[1] := $START.a[1];
//                        a[2] := $START.a[2];
//                        a[3] := $START.a[3];
//                        a[1] := 1.0;
// =============================================================================

public function addInitialStmtsToAlgorithms "
  section are executed in the order of appearance. Whenever an algorithm section is invoked, all variables appearing
  on the left hand side of the assignment operator := are initialized (at least conceptually):
    - A non-discrete variable is initialized with its start value (i.e. the value of the start-attribute).
    - A discrete variable v is initialized with pre(v)."
  input BackendDAE.BackendDAE inDAE;
  input Boolean isInitialSystem;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := BackendDAEUtil.mapEqSystem1(inDAE, addInitialStmtsToAlgorithms1, isInitialSystem);
end addInitialStmtsToAlgorithms;

protected function addInitialStmtsToAlgorithms1 "Helper function to addInitialStmtsToAlgorithms."
  input BackendDAE.EqSystem syst;
  input Boolean isInitialSystem;
  input BackendDAE.Shared shared;
  output BackendDAE.EqSystem osyst = syst;
  output BackendDAE.Shared oshared = shared;
protected
  BackendDAE.Variables ordvars;
  BackendDAE.EquationArray ordeqns;
algorithm
  BackendDAE.EQSYSTEM(orderedVars=ordvars, orderedEqs=ordeqns) := osyst;
  BackendEquation.traverseEquationArray_WithUpdate(ordeqns, eaddInitialStmtsToAlgorithms1Helper, (ordvars, isInitialSystem));
end addInitialStmtsToAlgorithms1;

protected function eaddInitialStmtsToAlgorithms1Helper "Helper function to addInitialStmtsToAlgorithms1."
  input BackendDAE.Equation inEq;
  input tuple<BackendDAE.Variables, Boolean> inTpl;
  output BackendDAE.Equation outEq;
  output tuple<BackendDAE.Variables, Boolean> outTpl = inTpl;
algorithm
  outEq := match (inEq, inTpl)
    local
      DAE.Algorithm alg;
      list<DAE.Statement> statements;
      BackendDAE.Variables vars;
      Integer size;
      list<DAE.Exp> outputs;
      DAE.ElementSource source;
      list<DAE.ComponentRef> crlst;
      DAE.Expand crExpand;
      BackendDAE.EquationAttributes attr;
      Boolean isInitialEquations;

    case (BackendDAE.ALGORITHM(size=size, alg=alg as DAE.ALGORITHM_STMTS(statements), source=source, expand=crExpand, attr=attr), (vars, isInitialEquations))
      algorithm
        crlst := CheckModel.checkAndGetAlgorithmOutputs(alg, source, crExpand);
        outputs := List.map(crlst, Expression.crefExp);
        statements := BackendDAEUtil.expandAlgorithmStmts(statements, outputs, vars, isInitialEquations);
      then BackendDAE.ALGORITHM(size, DAE.ALGORITHM_STMTS(statements), source, crExpand, attr);

    else inEq;
  end match;
end eaddInitialStmtsToAlgorithms1Helper;


// =============================================================================
// section for expandDerOperator
//
// =============================================================================

public function expandDerOperator "
  Expands der(expr) using Derive.differentiteExpTime.
  This can not be done in Static, since we need all time-
  dependent variables, which is only available in BackendDAE."
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := BackendDAEUtil.mapEqSystem(inDAE, expandDerOperatorWork);
end expandDerOperator;

protected function expandDerOperatorWork "
  expands der(expr) using Derive.differentiteExpTime.
  This can not be done in Static, since we need all time-
  dependent variables, which is only available in BackendDAE."
  input output BackendDAE.EqSystem syst;
  input output BackendDAE.Shared shared;
algorithm
  (syst, shared) := match (syst, shared)
    local
      BackendDAE.Variables vars;
      BackendDAE.EquationArray eqns, inieqns, remeqns;
      Mutable<BackendDAE.Shared> shared_arr;

    case (syst as BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqns, removedEqs=remeqns), BackendDAE.SHARED(initialEqs=inieqns))
      algorithm
        shared_arr := Mutable.create(shared);
        (_, vars) := BackendEquation.traverseEquationArray_WithUpdate(eqns, function traverserexpandDerEquation(shared=shared_arr), vars);
        (_, vars) := BackendEquation.traverseEquationArray_WithUpdate(inieqns, function traverserexpandDerEquation(shared=shared_arr), vars);
        // A side-effect-only when-equation is a removed equation, but its
        // condition is still evaluated.
        (remeqns, vars) := BackendEquation.traverseEquationArray_WithUpdate(remeqns, function traverserexpandDerEquation(shared=shared_arr), vars);
        syst.removedEqs := remeqns;
        syst.orderedVars := vars;
      then (syst, Mutable.access(shared_arr));
  end match;
end expandDerOperatorWork;

protected function traverserexpandDerEquation "
  Help function to e.g. traverserexpandDerEquation"
  input output BackendDAE.Equation eq;
  input output BackendDAE.Variables vars;
  input Mutable<BackendDAE.Shared> shared;
protected
   list<DAE.SymbolicOperation> ops;
algorithm
  (eq, (vars, ops)) := BackendEquation.traverseExpsOfEquation(eq, function traverserexpandDerExp(shared=shared), (vars, {}));
  eq := List.foldr(ops, BackendEquation.addOperation, eq);
end traverserexpandDerEquation;

protected function traverserexpandDerExp "
  Help function to e.g. traverserexpandDerExp"
  input output DAE.Exp exp;
  input output tuple<BackendDAE.Variables, list<DAE.SymbolicOperation>> tpl;
  input Mutable<BackendDAE.Shared> shared;
protected
  DAE.Exp exp_1;
  BackendDAE.Variables vars1, vars2;
  list<DAE.SymbolicOperation> ops;
algorithm
  (vars1, ops) := tpl;
  (exp_1, vars2) := Expression.traverseExpBottomUp(exp, function expandDerExp(inShared=shared), vars1);
  if not (referenceEq(vars1, vars2) and referenceEq(exp, exp_1)) then
    ops := DAE.OP_DIFFERENTIATE(DAE.crefTime, exp, exp_1)::ops;
    exp := exp_1;
    tpl := (vars2, ops);
  end if;
end traverserexpandDerExp;

protected function expandDerExp "
  Help function to e.g. expandDerOperatorEqn"
  input output DAE.Exp exp;
  input output BackendDAE.Variables vars;
  input Mutable<BackendDAE.Shared> inShared;
protected
  Boolean failed = false;
algorithm
  () := match exp
    local
      DAE.ComponentRef cr;
      String str;
    case DAE.CALL(path=Absyn.IDENT(name = "der"), expLst={DAE.CALL(path=Absyn.IDENT(name = "der"), expLst={DAE.CREF(componentRef=cr)})})
      algorithm
        str := ComponentReference.crefStr(cr);
        str := stringAppendList({"The model includes derivatives of order > 1 for: ", str, ". That is not supported. Adding 'Real d", str, " = der(", str, ");' *might* result in a solvable model"});
        Error.addMessage(Error.INTERNAL_ERROR, {str});
      then fail();
    else ();
  end match;
  (exp,vars) := matchcontinue exp
    local
      DAE.Exp e1, e2;
      DAE.ComponentRef cr;
      list<BackendDAE.Var> varlst;
      BackendDAE.Var v;
      BackendDAE.Shared shared;
    // case for arrays
    case e1 as DAE.CALL(path=Absyn.IDENT(name = "der"), expLst={DAE.CREF(ty = DAE.T_ARRAY())})
      algorithm
        (e2, true) := Expression.extendArrExp(e1, false);
        (exp,vars) := Expression.traverseExpBottomUp(e2, function expandDerExp(inShared=inShared), vars);
      then (exp,vars);
    // case for records
    case e1 as DAE.CALL(path=Absyn.IDENT(name = "der"), expLst={DAE.CREF(ty = DAE.T_COMPLEX(complexClassType=ClassInf.RECORD(_)))})
      algorithm
        (e2, true) := Expression.extendArrExp(e1, false);
        (exp,vars) := Expression.traverseExpBottomUp(e2, function expandDerExp(inShared=inShared), vars);
      then (exp,vars);
    case e1 as DAE.CALL(path=Absyn.IDENT(name = "der"), expLst={DAE.CREF(componentRef=cr)})
      algorithm
        (v, _) := BackendVariable.getVarSingle(cr, vars);
        try
          (vars, e1) := updateStatesVar(vars, v, e1);
        else
          failed := true;
        end try;
      then (e1, vars);
    case e1 as DAE.CALL(path=Absyn.IDENT(name = "der"), expLst={DAE.CREF(componentRef=cr)})
      algorithm
        (varlst, _) := BackendVariable.getVar(cr, vars);
        vars := updateStatesVars(vars, varlst, false);
      then (e1, vars);
    case DAE.CALL(path=Absyn.IDENT(name = "der"), expLst={e1})
      algorithm
        (e2, shared) := Differentiate.differentiateExpTime(e1, vars, Mutable.access(inShared));
        false := Expression.isZero(e2);
        Mutable.update(inShared, shared);
        (e2, _) := ExpressionSimplify.simplify(e2);
        (_, vars) := Expression.traverseExpBottomUp(e2, derCrefsExp, vars);
      then (e2, vars);
    else (exp,vars);
  end matchcontinue;

  // FIXME dumb hack to make matchcontinue fail
  // I don't want to rewrite the damn thing
  if failed then
    fail();
  end if;
end expandDerExp;

protected function derCrefsExp "helper for statesExp"
  input DAE.Exp inExp;
  input BackendDAE.Variables inVars;
  output DAE.Exp outExp;
  output BackendDAE.Variables outVars;
algorithm
  (outExp,outVars) := matchcontinue (inExp,inVars)
  local
    DAE.ComponentRef cr;
    BackendDAE.Variables vars;
    list<BackendDAE.Var> varlst;
    BackendDAE.Var v;
    DAE.Exp e;
    case (e as DAE.CALL(path = Absyn.IDENT(name = "der"), expLst = {DAE.CREF(componentRef = cr)}), vars)
    algorithm
      (v, _) := BackendVariable.getVarSingle(cr, vars);
      (vars, e) := updateStatesVar(vars, v, e);
      then (e, vars);
    case (e as DAE.CALL(path = Absyn.IDENT(name = "der"), expLst = {DAE.CREF(componentRef = cr)}), vars)
    algorithm
      (varlst, _) := BackendVariable.getVar(cr, vars);
      vars := updateStatesVars(vars, varlst, false);
      then (e, vars);
    else (inExp,inVars);
end matchcontinue;
end derCrefsExp;

protected function updateStatesVar "
  Help function to expandDerExp"
  input BackendDAE.Variables inVars;
  input BackendDAE.Var var;
  input DAE.Exp iExp;
  output BackendDAE.Variables outVars = inVars;
  output DAE.Exp oExp = iExp;
protected
  BackendDAE.Var var1;
  DAE.Exp arg;
algorithm
  if BackendVariable.isVarNonDifferentiable(var) then
    DAE.CALL(expLst = {arg}) := iExp;
    Error.addSourceMessageAndFail(Error.DER_OF_NONDIFFERENTIABLE_EXP,
      {ExpressionBasics.printExpStr(arg)}, var.source.info);
  elseif BackendVariable.isVarDiscrete(var) then
    oExp := DAE.RCONST(0.0);
  elseif not BackendVariable.isStateVar(var) or BackendVariable.varStateSelectForced(var) then
    var1 := BackendVariable.setVarKind(var, BackendDAE.STATE(1, NONE(), true));
    outVars := BackendVariable.addVar(var1, inVars);
    oExp := iExp;
  else
    /* Might be part of a different equation-system...
    str = "BackendDAECreate.updateStatesVars failed for: " + ComponentReferenceBasics.printComponentRefStr(cr);
    Error.addMessage(Error.INTERNAL_ERROR, {str});
    */
  end if;
end updateStatesVar;

protected function updateStatesVars "
  Help function to expandDerExp"
  input BackendDAE.Variables inVars;
  input list<BackendDAE.Var> inNewStates;
  input Boolean noStateFound;
  output BackendDAE.Variables outVars;
algorithm
  outVars := matchcontinue(inNewStates, noStateFound)
    local
      BackendDAE.Var var;
      list<BackendDAE.Var> newStates;
      BackendDAE.Variables vars;
      //DAE.ComponentRef cr;
      //String str;

    case({}, true) then inVars;
    case(var::newStates, _)
      algorithm
        false := BackendVariable.isVarDiscrete(var) "do not change discrete vars to states, because they have no derivative" ;
        false := BackendVariable.isStateVar(var);
        var := BackendVariable.setVarKind(var, BackendDAE.STATE(1,NONE(),true));
        vars := BackendVariable.addVar(var, inVars);
        vars := updateStatesVars(vars, newStates, true);
      then vars;
    case(_::newStates, _)
      algorithm
        /* Might be part of a different equation-system...
        str = "BackendDAECreate.updateStatesVars failed for: " + ComponentReferenceBasics.printComponentRefStr(cr);
        Error.addMessage(Error.INTERNAL_ERROR, {str});
        */
        vars := updateStatesVars(inVars, newStates, noStateFound);
      then vars;
  end matchcontinue;
end updateStatesVars;

// =============================================================================
// section for addedScaledVars
//
// =============================================================================

public function addedScaledVars_states
  "added var_norm = var/nominal, where var is state."
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  list<BackendDAE.EqSystem> systlst;
  list<BackendDAE.EqSystem> osystlst = {};
  BackendDAE.Variables vars;
  BackendDAE.EquationArray eqns;
  list<BackendDAE.Var> lst_states;
  BackendDAE.Var tmpv;
  DAE.ComponentRef cref;
  DAE.Exp norm, y_norm, y, lhs;
  BackendDAE.Equation eqn;
  BackendDAE.Shared oshared;
  BackendDAE.EqSystem syst;
algorithm
  BackendDAE.DAE(systlst, oshared) := inDAE;

  for syst in systlst loop
    syst := match syst
      local
        BackendDAE.EqSystem syst1;
      case syst1 as BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqns)
        algorithm
          // get vars
          lst_states := List.select(BackendVariable.varList(vars), BackendVariable.isStateVar);
          //BackendDump.printVarList(lst_states);
          for v in lst_states loop
            cref := BackendVariable.varCref(v);
            tmpv := BackendVariable.createVar(cref, "__OMC$scaled_state");
            y := Expression.crefExp(cref);
            norm := BackendVariable.getVarNominalValue(v);
            y_norm := Expression.expDiv(y,norm);
            (y_norm,_) := ExpressionSimplify.simplify(y_norm);
            // lhs
            cref := BackendVariable.varCref(tmpv);
            lhs := Expression.crefExp(cref);
            eqn := BackendDAE.EQUATION(lhs, y_norm, DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
            //print("\n" + BackendDump.equationString(eqn));
            eqns := BackendEquation.add(eqn, eqns);
            vars := BackendVariable.addVar(tmpv, vars);
          end for;
          syst1.orderedVars := vars;
          syst1.orderedEqs := eqns;
        then BackendDAEUtil.clearEqSyst(syst1);
    end match;
    osystlst := syst::osystlst;
  end for;

  outDAE := BackendDAE.DAE(osystlst, oshared);
end addedScaledVars_states;

public function addedScaledVars_inputs
  "added var_norm = var/nominal, where var is state."
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  list<BackendDAE.EqSystem> systlst;
  list<BackendDAE.EqSystem> osystlst = {};
  BackendDAE.Variables vars;
  BackendDAE.EquationArray eqns;
  list<BackendDAE.Var> kvarlst, lst_inputs;
  BackendDAE.Var tmpv;
  DAE.ComponentRef cref;
  DAE.Exp norm, y_norm, y, lhs;
  BackendDAE.Equation eqn;
  BackendDAE.Shared oshared;
  BackendDAE.EqSystem syst;
algorithm
  BackendDAE.DAE(systlst, oshared) := inDAE;
  kvarlst := BackendVariable.varList(oshared.globalKnownVars);
  lst_inputs := List.select(kvarlst, BackendVariable.isVarOnTopLevelAndInputNoDerInput);

  //BackendDump.printVarList(lst_inputs);
  syst :: osystlst := systlst;
  syst := match syst
    local
      BackendDAE.EqSystem syst1;
    case syst1 as BackendDAE.EQSYSTEM(orderedEqs=eqns, orderedVars=vars)
      algorithm
        for v in lst_inputs loop
          cref := BackendVariable.varCref(v);
          tmpv := BackendVariable.createVar(cref, "__OMC$scaled_input");
          y := Expression.crefExp(cref);
          norm := BackendVariable.getVarNominalValue(v);
          y_norm := Expression.expDiv(y,norm);
          (y_norm,_) := ExpressionSimplify.simplify(y_norm);
          // lhs
          cref := BackendVariable.varCref(tmpv);
          lhs := Expression.crefExp(cref);
          eqn := BackendDAE.EQUATION(lhs, y_norm, DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
          //print("\n" + BackendDump.equationString(eqn));
          eqns := BackendEquation.add(eqn, eqns);
          vars := BackendVariable.addVar(tmpv, vars);
        end for;
        syst1.orderedEqs := eqns;
        syst1.orderedVars := vars;
      then BackendDAEUtil.clearEqSyst(syst1);
  end match;
  osystlst := syst::osystlst;

  outDAE := BackendDAE.DAE(osystlst, oshared);
end addedScaledVars_inputs;

// =============================================================================
// section for sortEqnsVars
//
// author: Vitalij Ruge
// =============================================================================

public function sortEqnsVars
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE = inDAE;
protected
  list<BackendDAE.EqSystem> systlst, new_systlst = {};
  BackendDAE.Shared shared;
  BackendDAE.Variables vars;
  BackendDAE.EquationArray eqns;
  BackendDAE.AdjacencyMatrix m;
  BackendDAE.AdjacencyMatrixT mT;
  Integer ne,nv;
  array<Integer> w_vars, w_eqns;
  AvlTreePathFunction.Tree functionTree;
  list<tuple<Integer,Integer>> tplIndexWeight;
  list<Integer> indexs;
  list<BackendDAE.Var> var_lst;
  list<BackendDAE.Equation> eqn_lst;
algorithm
  //BackendDump.bltdump("Start", outDAE);
  BackendDAE.DAE(systlst, shared) := inDAE;
  BackendDAE.SHARED(functionTree=functionTree) := shared;
  for syst in systlst loop
    syst := match syst
      local
        BackendDAE.EqSystem syst1;
      case syst1 as BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqns)
        algorithm
          (_, m, mT) := BackendDAEUtil.getAdjacencyMatrix(syst, BackendDAE.ABSOLUTE(), SOME(functionTree), BackendDAEUtil.isInitializationDAE(shared));
          //debug
          if Flags.isSet(Flags.SORT_EQNS_AND_VARS) then
            BackendDump.dumpAdjacencyMatrix(m);
            BackendDump.dumpAdjacencyMatrixT(mT);
          end if;

          BackendDAE.VARIABLES(varArr = BackendDAE.VARIABLE_ARRAY(numberOfElements = nv)) := vars;
          ne := ExpandableArray.getNumberOfElements(eqns);
          //init weights
          w_vars := arrayCreate(nv, -1);
          w_eqns := arrayCreate(ne, -1);
          //weights vars, TODO: improve me!
          sortEqnsVarsWeights(w_vars, nv, mT);
          //weights eqns, TODO: improve me!
          sortEqnsVarsWeights(w_eqns, ne, m);
          //sort vars
          tplIndexWeight := list((i, w_vars[i]) for i in 1:nv);
          //sorted vars
          tplIndexWeight := List.sort(tplIndexWeight, Util.compareTuple2IntLt);
          //new order vars indexs
          indexs := sortEqnsVarsWorkTpl(tplIndexWeight);
          var_lst := list(BackendVariable.getVarAt(vars, i) for i in indexs);
          // new vars
          vars := BackendVariable.listVar1(var_lst);
          //sort eqns
          tplIndexWeight := list((i, w_eqns[i]) for i in 1:ne);
          //sorted eqns
          tplIndexWeight := List.sort(tplIndexWeight, Util.compareTuple2IntGt);
          //new order eqns indexs
          indexs := sortEqnsVarsWorkTpl(tplIndexWeight);
          eqn_lst := list(BackendEquation.get(eqns, i) for i in indexs);
          //new eqns
          eqns := BackendEquation.listEquation(eqn_lst);
          syst1.orderedEqs := eqns;
          syst1.orderedVars := vars;

          //debug
          if Flags.isSet(Flags.SORT_EQNS_AND_VARS) then
            (_, m, mT) := BackendDAEUtil.getAdjacencyMatrix(syst1, BackendDAE.ABSOLUTE(), SOME(functionTree), BackendDAEUtil.isInitializationDAE(shared));
            BackendDump.dumpAdjacencyMatrix(m);
            BackendDump.dumpAdjacencyMatrixT(mT);
          end if;
        then BackendDAEUtil.clearEqSyst(syst1);
    end match;
    new_systlst := syst :: new_systlst;
  end for; //syst

  outDAE:= BackendDAE.DAE(new_systlst, shared);
  //BackendDump.bltdump("End", outDAE);
end sortEqnsVars;

protected function sortEqnsVarsWorkTpl
  input list<tuple<Integer,Integer>> tplIndexWeight;
  output list<Integer> outIndexs;
algorithm
  outIndexs := list(Util.tuple21(elem) for elem in tplIndexWeight);
end sortEqnsVarsWorkTpl;

protected function sortEqnsVarsWeights
  input array<Integer> inW;
  input Integer n;
  input BackendDAE.AdjacencyMatrix m;
  output array<Integer> outW = inW;
protected
  Integer i;
algorithm
  for i in 1:n loop
    outW[i] := listLength(m[i]);
  end for;
end sortEqnsVarsWeights;

// =============================================================================
// fix some bugs for complex function
//
// e.g. (a,-b) = f(.) -> (a,c) = f(.) with c = -b
//      (a,b) = (c,d) -> a=c and b = d
//      {a,b} = {c,d} -> a=c and b = d
//      {a*b,c} = f(.) -> d = f(.) with d[1] = a*b and d[2] = c
//      (a,b) = f(a) fixed iterration var
// author: Vitalij Ruge
// =============================================================================


public function simplifyComplexFunction
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := simplifyComplexFunction1(inDAE, true);
end simplifyComplexFunction;

public function simplifyComplexFunction1
  input BackendDAE.BackendDAE inDAE;
  input Boolean withTmpVars = false;
  output BackendDAE.BackendDAE outDAE = inDAE;
protected
  list<BackendDAE.EqSystem> systlst = {};
  BackendDAE.Shared shared;
  BackendDAE.EquationArray eqns;
  BackendDAE.Variables vars;
  Integer n, size, idx = 1, j;
  BackendDAE.Equation eqn = BackendDAE.DUMMY_EQUATION(), eqn1;
  DAE.Exp left, right, e1, e2, e, e3;
  list<DAE.Exp> left_lst, right_lst;
  list<Integer> indRemove, dims;
  list<BackendDAE.Equation> eqnLst;
  DAE.ElementSource source "origin of equation";
  BackendDAE.EquationAttributes attr;
  Boolean update, split;
  Absyn.Path path;
  list<DAE.Exp> arrayLst, expLst;
  DAE.CallAttributes cattr;
  DAE.ComponentRef cr;
  BackendDAE.Var tmpvar;
  String tmpVarPrefix;
algorithm
  shared := inDAE.shared;
  tmpVarPrefix := match shared
    case BackendDAE.SHARED(backendDAEType=BackendDAE.SIMULATION()) then "$OMC$CF$sim";
    case BackendDAE.SHARED(backendDAEType=BackendDAE.INITIALSYSTEM()) then "$OMC$CF$init";
    else "$OMC$CF$unknown";
  end match;

  for syst in inDAE.eqs loop
    BackendDAE.EQSYSTEM(orderedVars=vars,orderedEqs=eqns) := syst;
    n := ExpandableArray.getNumberOfElements(eqns);
    update := false;
    indRemove := {};

    for i in 1:n loop
      try
        eqn := BackendEquation.get(eqns, i);
      else
        continue;
      end try;
      if BackendEquation.isComplexEquation(eqn) or BackendEquation.isArrayEquation(eqn) then
        if BackendEquation.isComplexEquation(eqn) then
          BackendDAE.COMPLEX_EQUATION(size=size,left=left, right=right, attr= attr, source=source) := eqn;
        else
          BackendDAE.ARRAY_EQUATION(left=left, right=right, attr= attr, source=source) := eqn;
        end if;

        if Expression.isTuple(left) and Expression.isTuple(right) then // tuple() = tuple()
          //print(BackendDump.equationString(eqn) + "--In--\n");
          DAE.TUPLE(PR = left_lst) := left;
          DAE.TUPLE(PR = right_lst) := right;
          update := true;
          indRemove := i :: indRemove;
          for e1 in left_lst loop
            e2 :: right_lst := right_lst;
            //print("=>" +  ExpressionBasics.printExpStr(e2) + " = " +  ExpressionBasics.printExpStr(e1) + "\n");
            if not Expression.isWild(e1) then
              if Expression.isScalar(e2) then
                eqn1 := BackendEquation.generateEquation(e1, e2, source, attr);
                eqns := BackendEquation.add(eqn1, eqns);
                //print(BackendDump.equationString(eqn1) + "--new--\n");
              else
                expLst := simplifyComplexFunction2(e1);
                arrayLst := simplifyComplexFunction2(e2);
                for e_asub in arrayLst loop
                  e3 :: expLst := expLst;
                  eqn1 := BackendEquation.generateEquation(e_asub, e3, source, attr);
                  eqns := BackendEquation.add(eqn1, eqns);
                  //print(BackendDump.equationString(eqn1) + "--new--\n");
                end for;
              end if; //isScalar
            end if; // isWild
          end for;
        elseif isArrayLiteral(left) and isArrayLiteral(right)
        then // array{} = array{}
          (eqnLst, split) := InlineArrayEquations.getScalarArrayEqns({eqn});
          // An element equation without variables, e.g. 0 = 0, cannot be matched.
          if split and List.all(eqnLst, function equationHasVariable(vars = vars)) then
            update := true;
            indRemove := i :: indRemove;
            eqns := BackendEquation.addList(eqnLst, eqns);
          end if;
        elseif withTmpVars and  Expression.isTuple(left) and Expression.isCall(right)  //tuple() = call()
        then
          DAE.TUPLE(PR = left_lst) := left;
          DAE.CALL(path=path,expLst = expLst, attr= cattr) := right;
          expLst := {};
          for e1 in left_lst loop
            if Expression.isCref(e1) then
              DAE.CREF(componentRef = cr) := e1;
              if Expression.expHasCrefNoPreOrStart(right, cr) then
                update := true;
                cr  := ComponentReferenceBasics.makeCrefIdent(tmpVarPrefix + intString(idx), Expression.typeof(e1) , {});
                idx := idx + 1;
                e := Expression.crefExp(cr);
                tmpvar := BackendVariable.makeVar(cr);
                tmpvar := BackendVariable.setVarTS(tmpvar,SOME(BackendDAE.AVOID()));
                vars := BackendVariable.addVar(tmpvar, vars);

                eqn1 := BackendDAE.EQUATION(e, e1, DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
                eqns := BackendEquation.add(eqn1, eqns);
              else
                e := e1;
              end if;
            elseif Expression.isUnaryCref(e1) then
              update := true;
              cr  := ComponentReferenceBasics.makeCrefIdent(tmpVarPrefix + intString(idx), Expression.typeof(e1) , {});
              idx := idx + 1;
              e := Expression.crefExp(cr);
              tmpvar := BackendVariable.makeVar(cr);
              tmpvar := BackendVariable.setVarTS(tmpvar,SOME(BackendDAE.AVOID()));
              vars := BackendVariable.addVar(tmpvar, vars);
              eqn1 := BackendDAE.EQUATION(e, e1, DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
              //print(BackendDump.equationString(eqn1) + "--new--\n");
              eqns := BackendEquation.add(eqn1, eqns);
            elseif isArrayLiteral(e1) and Types.dimensionsKnown(Expression.typeof(e1)) then
              dims := Expression.dimensionsSizes(Expression.arrayDimension(Expression.typeof(e1)));
              (e, idx, vars, eqns) := replaceArrayLiteralWithTmpVar(e1, dims, tmpVarPrefix, source, attr, BackendDAE.AVOID(), idx, vars, eqns);
              update := update or not referenceEq(e, e1);
              //BackendDump.printVariables(vars);
            else
              e := e1;
            end if;
            expLst := e :: expLst;
          end for; // lhs
          left := DAE.TUPLE(MetaModelica.Dangerous.listReverseInPlace(expLst));
          eqn := BackendEquation.generateEquation(left, right, source, attr);
          eqns := BackendEquation.setAtIndex(eqns, i, eqn);
        elseif withTmpVars and BackendEquation.isArrayEquation(eqn) and
               not (Expression.isCref(left) or Expression.isCref(right))
        then // {a*b, c} = f(.)
          BackendDAE.ARRAY_EQUATION(dimSize = dims) := eqn;
          j := idx;
          (left, idx, vars, eqns) := replaceArrayLiteral(left, dims, tmpVarPrefix, source, attr, idx, vars, eqns);
          (right, idx, vars, eqns) := replaceArrayLiteral(right, dims, tmpVarPrefix, source, attr, idx, vars, eqns);
          if idx > j then
            eqn := BackendEquation.generateEquation(left, right, source, attr);
            eqns := BackendEquation.setAtIndex(eqns, i, eqn);
            update := true;
          end if;
        end if; // lhs <-> rhs
      end if; // complex
    end for; //1:n


    if update then
      for i in listReverse(indRemove) loop
      //print("\neqns:" + intString(i) + "\n");
      //BackendDump.printEquationArray(eqns);
        eqns := BackendEquation.delete(i,eqns);
      end for;
      eqns := BackendEquation.listEquation(BackendEquation.equationList(eqns));
      systlst := BackendDAEUtil.createEqSystem(vars, eqns, syst.stateSets, syst.partitionKind, syst.removedEqs) :: systlst;
    else
      systlst := syst :: systlst;
    end if;
  end for; // syst

  outDAE.eqs := systlst;
end simplifyComplexFunction1;

function simplifyComplexFunction2
  input DAE.Exp e1;
  output list<DAE.Exp> out_lst_e1 = {};
protected
  list<DAE.Exp> lst_e;
algorithm
  try
    if Expression.isArray(e1) or Expression.isArrayType(Expression.typeof(e1)) then
      lst_e := Expression.getArrayOrRangeContents(e1);
      for e in lst_e loop
        out_lst_e1 := listAppend(simplifyComplexFunction2(e),out_lst_e1);
      end for;
    elseif Expression.isRecord(e1) then
      lst_e := Expression.splitRecord(e1, Expression.typeof(e1));
      for e in lst_e loop
        out_lst_e1 := listAppend(simplifyComplexFunction2(e),out_lst_e1);
      end for;
      out_lst_e1 := {e1};
    else
     out_lst_e1 := {e1};
   end if;
  else
     out_lst_e1 := {e1};
  end try;

end simplifyComplexFunction2;

protected function replaceArrayLiteral
  "Replaces an array literal that has an element other than x, der(x) or -x with
   a new array variable, and adds the equations for the elements of the new
   variable."
  input DAE.Exp exp;
  input list<Integer> dims "the dimensions of the equation";
  input String tmpVarPrefix;
  input DAE.ElementSource source;
  input BackendDAE.EquationAttributes attr;
  output DAE.Exp outExp = exp;
  input output Integer idx;
  input output BackendDAE.Variables vars;
  input output BackendDAE.EquationArray eqns;
algorithm
  if isArrayLiteral(exp) and not isVariableArrayLiteral(exp) then
    (outExp, idx, vars, eqns) := replaceArrayLiteralWithTmpVar(exp, dims, tmpVarPrefix, source, attr, BackendDAE.NEVER(), idx, vars, eqns);
  end if;
end replaceArrayLiteral;

protected function replaceArrayLiteralWithTmpVar
  "Replaces an array literal with a new array variable, and adds the equations
   for the elements of the new variable."
  input DAE.Exp exp;
  input list<Integer> dims "the dimensions of the array";
  input String tmpVarPrefix;
  input DAE.ElementSource source;
  input BackendDAE.EquationAttributes attr;
  input BackendDAE.TearingSelect tearingSelect;
  output DAE.Exp outExp = exp;
  input output Integer idx;
  input output BackendDAE.Variables vars;
  input output BackendDAE.EquationArray eqns;
protected
  list<BackendDAE.Equation> elementEqns;
  DAE.Exp arrayExp;
  DAE.Type ty;
  Boolean split;
  BackendDAE.Var var;
algorithm
  ty := DAEUtil.expTypeElementType(Expression.typeof(exp));
  if not Types.isSimpleType(ty) then
    return;
  end if;
  // The type of the literal can have unknown dimensions, e.g. from an inlined function.
  arrayExp := Expression.crefExp(ComponentReferenceBasics.makeCrefIdent(tmpVarPrefix + intString(idx),
    DAE.T_ARRAY(ty, list(DAE.DIM_INTEGER(d) for d in dims)), {}));
  (elementEqns, split) := InlineArrayEquations.getScalarArrayEqns({BackendDAE.ARRAY_EQUATION(dims, arrayExp, exp, source, attr, NONE())});
  if split then
    for cr in ComponentReference.expandCref(Expression.expCref(arrayExp), true) loop
      var := BackendVariable.createCSEArrayVar(cr, ty, ComponentReferenceBasics.crefDims(cr));
      vars := BackendVariable.addVar(BackendVariable.setVarTS(var, SOME(tearingSelect)), vars);
    end for;
    eqns := BackendEquation.addList(elementEqns, eqns);
    idx := idx + 1;
    outExp := arrayExp;
  end if;
end replaceArrayLiteralWithTmpVar;

protected function isArrayLiteral
  input DAE.Exp exp;
  output Boolean b = Expression.isArray(exp) or Expression.isMatrix(exp);
end isArrayLiteral;

protected function equationHasVariable
  input BackendDAE.Equation eqn;
  input BackendDAE.Variables vars;
  output Boolean b = not listEmpty(BackendEquation.equationVars(eqn, vars));
end equationHasVariable;

protected function isVariableArrayLiteral
  "Returns true if all scalar elements of the array literal are x, der(x) or -x."
  input DAE.Exp exp;
  output Boolean b;
algorithm
  try
    _ := List.map(List.map(InlineArrayEquations.scalarizeArrayExp(exp), Expression.replaceDerOpInExp), Expression.expCrefNegCref);
    b := true;
  else
    b := false;
  end try;
end isVariableArrayLiteral;

// =============================================================================
// section for hets
//
// (h)euristic (e)quation (t)erms (s)ort
// heuristic sorting of terms for better numeric in equations(res, torn,...)
//
// author: Vitalij Ruge
// =============================================================================

public function hets
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  if Flags.getConfigString(Flags.HETS)<> "none" then
    outDAE := hetsWork(inDAE);
  else
    outDAE := inDAE;
  end if;
end hets;

protected function hetsWork
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE = inDAE;
protected
  BackendDAE.EquationArray eqns;
  BackendDAE.Variables vars;
  BackendDAE.Matching matching;
  BackendDAE.StateSets stateSets;
  BackendDAE.BaseClockPartitionKind partitionKind;
  BackendDAE.InnerEquations innerEquations;
  BackendDAE.InnerEquation innerEquation;
  Integer i,j;
  BackendDAE.Equation eqn;
  list<Integer> tvars "be careful with states, this are solved for der(x)";
  list<Integer> teqns;
  DAE.ComponentRef cr;
  BackendDAE.StrongComponents comps;
  BackendDAE.Shared shared;
algorithm
  shared := outDAE.shared;
  for syst in outDAE.eqs loop
    BackendDAE.EQSYSTEM(orderedVars=vars,orderedEqs=eqns,matching=matching as BackendDAE.MATCHING(comps=comps),stateSets=stateSets,partitionKind=partitionKind) := syst;

    for comp in comps loop
      if BackendEquation.isTornSystem(comp) then

        BackendDAE.TORNSYSTEM(strictTearingSet = BackendDAE.TEARINGSET(tearingvars=tvars, residualequations=teqns, innerEquations = innerEquations)) := comp;
        for innerEquation in innerEquations loop
           try
            (i,{j},_) := BackendDAEUtil.getEqnAndVarsFromInnerEquation(innerEquation);
            eqn := BackendEquation.get(eqns, i);
            BackendDAE.VAR(varName = cr) := BackendVariable.getVarAt(vars, j);
            eqn := BackendEquation.solveEquation(eqn, Expression.crefExp(cr), SOME(shared.functionTree));
            eqn := hetsSplitRhs(eqn);
            eqns := BackendEquation.setAtIndex(eqns, i, eqn);
           else
           end try;
        end for;

        for i in teqns loop
          eqn := BackendEquation.get(eqns, i);
          eqn := hetsSplitRes(eqn);
          eqns := BackendEquation.setAtIndex(eqns, i, eqn);
        end for;
      elseif BackendEquation.isEquationsSystem(comp) then
        BackendDAE.EQUATIONSYSTEM(eqns=teqns) := comp;
        for i in teqns loop
          eqn := BackendEquation.get(eqns, i);
          eqn := hetsSplitRes(eqn);
          eqns := BackendEquation.setAtIndex(eqns, i, eqn);
        end for;
      end if;
    end for;
  end for;
end hetsWork;

function hetsSplitRes
 input BackendDAE.Equation iEqn;
 output BackendDAE.Equation oEqn;

algorithm
  oEqn := match iEqn
          local DAE.Exp e1,e2, e;
          DAE.ElementSource source;
          BackendDAE.EquationAttributes attr;

          case BackendDAE.EQUATION(exp=e1, scalar=e2, source=source, attr=attr)
            algorithm
            e := Expression.createResidualExp(e1, e2);
            e := hetsSplitExp(e);
          then BackendDAE.RESIDUAL_EQUATION(e, source, attr);

          case BackendDAE.RESIDUAL_EQUATION(e, source, attr)
            algorithm
            e := hetsSplitExp(e);
          then BackendDAE.RESIDUAL_EQUATION(e, source, attr);

          else iEqn;
          end match;
end hetsSplitRes;

function hetsSplitRhs
 input BackendDAE.Equation iEqn;
 output BackendDAE.Equation oEqn;

algorithm
  oEqn := match iEqn
          local DAE.Exp e1,e2;
          DAE.ElementSource source;
          BackendDAE.EquationAttributes attr;

          case BackendDAE.EQUATION(exp=e1, scalar=e2, source=source, attr=attr)
            algorithm
            e2 := hetsSplitExp(e2);
          then BackendDAE.EQUATION(e1, e2, source, attr);

          else iEqn;
          end match;
end hetsSplitRhs;

function hetsSplitExp
  input DAE.Exp iExp;
  output DAE.Exp oExp;
algorithm
  oExp := match iExp
          local DAE.Exp e,e1,e2; DAE.Operator op;
          list<DAE.Exp> terms, termsDer;

          case DAE.BINARY(e1, op, e2)
          guard Expression.isMulOrDiv(op)
            algorithm
              e1 := hetsSplitExp(e1);
              e2 := hetsSplitExp(e2);
            then DAE.BINARY(e1, op, e2);

          case e as DAE.BINARY(_, op, _)
          guard Expression.isAddOrSub(op)
            algorithm
              terms := Expression.terms(e);
              terms := list(hetsSplitExp(t) for t in terms);
              (termsDer, terms) := List.splitOnTrue(terms, Expression.expHasDer);
            then Expression.expAdd(Expression.makeSum1(terms), Expression.makeSum1(termsDer));
          else iExp;
          end match;
end hetsSplitExp;

// =============================================================================
// section inlineFunctionInLoops
// force inlining function of loop
// author: Vitalij Ruge
// motivation see #3997 library devs introduce annotation(Inline=true) for simplify loops
// =============================================================================
public function inlineFunctionInLoops
  input output BackendDAE.BackendDAE dae;
algorithm
  dae := inlineFunctionInLoopsMain(dae);
end inlineFunctionInLoops;

protected function inlineFunctionInLoopsMain
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  BackendDAE.Shared shared;
  AvlTreePathFunction.Tree functionTree;
  BackendDAE.EqSystems eqs;
  BackendDAE.EqSystem _syst;
algorithm
  shared := inDAE.shared;
  functionTree := shared.functionTree;
  eqs := {};
  for syst in inDAE.eqs loop
    (_syst, shared) :=  inlineFunctionInLoopsWork(syst, functionTree, shared);
     eqs := _syst :: eqs;
  end for;
  outDAE := BackendDAE.DAE(eqs, shared);
end inlineFunctionInLoopsMain;

protected function inlineFunctionInLoopsWork
  input output BackendDAE.EqSystem syst;
  input AvlTreePathFunction.Tree functionTree;
  input output BackendDAE.Shared shared;
protected
  BackendDAE.Variables vars;
  BackendDAE.EquationArray eqns;
  BackendDAE.BaseClockPartitionKind partitionKind;
  BackendDAE.StateSets stateSets;
  BackendDAE.StrongComponents comps;
  BackendDAE.Matching matching;
  BackendDAE.StateSets stateSets;
  Inline.Functiontuple fns = (SOME(functionTree),{DAE.NORM_INLINE(),DAE.AFTER_INDEX_RED_INLINE(), DAE.DEFAULT_INLINE()});
  Boolean inlined;
  BackendDAE.Equation eq, eqNew;
  BackendDAE.EqSystem tmpEqs, tmpEqs1;
  list<Integer> idEqns;
  Boolean inlined1;
  Integer id;
algorithm
  inlined := false;
  inlined1 := false;
  tmpEqs1 := BackendDAEUtil.createEqSystem( BackendVariable.listVar({}), BackendEquation.listEquation({}));
  BackendDAE.EQSYSTEM(orderedVars=vars,orderedEqs=eqns,matching=matching as BackendDAE.MATCHING(comps=comps),stateSets=stateSets,partitionKind=partitionKind) := syst;
  for comp in comps
  loop
      if BackendEquation.isEquationsSystem(comp) or BackendEquation.isTornSystem(comp)  or
      (match comp case BackendDAE.SINGLECOMPLEXEQUATION() then true; else false; end match)
      then
         idEqns := match comp
                   case BackendDAE.EQUATIONSYSTEM(eqns=idEqns) then idEqns;
                   case BackendDAE.SINGLECOMPLEXEQUATION(eqn = id) then {id};
                   end match;
         for id in idEqns
         loop
           eq := BackendEquation.get(eqns, id);
           //eqn := BackendInline.inlineEqOpt(SOME(eq), fns);
           //eqns := BackendEquation.setAtIndexFirst(id, eq, eqns);
           (eqNew, tmpEqs, inlined, shared) := BackendInline.inlineEqAppend_debug(eq, fns, shared);
           if inlined or not BackendEquation.equationEqual(eq, eqNew)
           then
             tmpEqs1 := BackendDAEUtil.mergeEqSystems(tmpEqs, tmpEqs1);
             eqns := BackendEquation.setAtIndexFirst(id, eqNew, eqns);
             //BackendDump.printEquation(BackendEquation.get(eqns, id));
             inlined1 := true;
           end if;
         end for;
      end if;
  end for;
  syst.orderedEqs := eqns;
  if inlined1 then
    syst := BackendDAEUtil.clearEqSyst(syst);
    syst := BackendDAEUtil.mergeEqSystems(tmpEqs1, syst);
  end if;
end inlineFunctionInLoopsWork;

// =============================================================================
// section for simplifyLoops
//
// simplify(hopful) loops for simulation/optimization
// author: Vitalij Ruge
// =============================================================================

public function simplifyLoops
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := if Flags.getConfigInt(Flags.SIMPLIFY_LOOPS) > 0 then simplifyLoopsMain(inDAE) else inDAE;
end simplifyLoops;

protected function simplifyLoopsMain
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE = inDAE;
protected
  list<BackendDAE.EqSystem> new_systlst = {};
  BackendDAE.Shared shared;
  BackendDAE.Variables vars;
  BackendDAE.EquationArray eqns;
  BackendDAE.BaseClockPartitionKind partitionKind;
  BackendDAE.StateSets stateSets;
  BackendDAE.StrongComponents comps;
  BackendDAE.Matching matching;
  AvlTreePathFunction.Tree functionTree;
  Boolean update;
  Integer index = 1, ii;
  BackendDAE.EqSystem nSyst;
  list<Integer> ass1;
  list<Integer> ass2;
  list<Integer> compOrders;
  Integer ne, nv;
  Boolean simDAE;
algorithm
  //BackendDump.bltdump("START:", outDAE);
  shared := inDAE.shared;
  functionTree := shared.functionTree;

  simDAE := match shared
            case BackendDAE.SHARED(backendDAEType=BackendDAE.SIMULATION()) then true;
            case BackendDAE.SHARED(backendDAEType=BackendDAE.INITIALSYSTEM()) then true;
            else false;
            end match;

  if Flags.isSet(Flags.DUMP_SIMPLIFY_LOOPS) then
    print("START: simplifyLoops\n");
    if not simDAE then
      print("\n***noSIM***\n");
    end if;
  end if;
  for syst in inDAE.eqs loop
    update := false;
    ass1 := {};
    ass2 := {};
    compOrders := {};
    ii := 1;
    BackendDAE.EQSYSTEM(orderedVars=vars,orderedEqs=eqns,matching=matching as BackendDAE.MATCHING(comps=comps),stateSets=stateSets,partitionKind=partitionKind) := syst;
    ne := ExpandableArray.getNumberOfElements(eqns);
    BackendDAE.VARIABLES(numberOfVars= nv) := vars;

    for comp in comps loop
      if BackendEquation.isEquationsSystem(comp) or BackendEquation.isTornSystem(comp) then
        (index,vars,eqns,shared,update, ass1, ass2,compOrders) := simplifyLoopsWork(comp, index, vars, eqns, shared, update, ass1, ass2, simDAE, ii, compOrders);
      end if;
      ii := ii + 1;
    end for; // comp
    nSyst := if update then simplifyLoopsUpdateMatching(vars, eqns, syst, listReverse(ass1), listReverse(ass2), ne, nv, functionTree, listReverse(compOrders)) else syst;
    new_systlst := nSyst :: new_systlst;
  end for; //syst
  outDAE:= BackendDAE.DAE(new_systlst, shared);
  //outDAE:= BackendDAE.DAE(listReverse(new_systlst), shared);
  //BackendDump.bltdump("ENDE:", outDAE);

  if Flags.isSet(Flags.DUMP_SIMPLIFY_LOOPS) then
    print("END: simplifyLoops\n");
  end if;

end simplifyLoopsMain;

protected function simplifyLoopsUpdateMatching
"
TODO: check me!
"
  input BackendDAE.Variables inVars "vars array";
  input BackendDAE.EquationArray inEqns "eqns array";
  input BackendDAE.EqSystem inSyst;
  input list<Integer> ass1_;
  input list<Integer> ass2_;
  input Integer nEqns;
  input Integer nVars;
  input AvlTreePathFunction.Tree functionTree;
  input list<Integer> compOrders;
  output BackendDAE.EqSystem outSyst = inSyst;

protected
  array<Integer> ass1 "eqn := ass1[var]";
  array<Integer> ass2 "var := ass2[eqn]";
  Integer n1, n2;
  BackendDAE.Matching matching;
  BackendDAE.StrongComponents comps;
algorithm
  //print("\nStart simplifyLoopsUpdateMatching");
  matching := inSyst.matching;
  BackendDAE.MATCHING(comps=comps, ass1=ass1, ass2=ass2) := matching;

  n1 := listLength(ass1_);
  n2 := listLength(ass2_);

  ass1 := Array.expand(n1, ass1, -1);
  ass2 := Array.expand(n2, ass2, -1);

  //print("ass1 :" + intString(arrayLength(ass1)) + "/" + intString(n1) + "/" + intString(nEqns));
  //print("\nass2 :" + intString(arrayLength(ass2)) + "/" + intString(n2) + "/" + intString(nVars) + "\n");
  //alg fix

  ass1 := simplifyLoopsUpdateAss(ass1, ass1_, nVars);
  ass2 := simplifyLoopsUpdateAss(ass2, ass2_, nEqns);

  comps := simplifyLoopsUpdateComps(comps, ass1_, ass2_, compOrders);

  outSyst.matching := BackendDAE.MATCHING(ass1, ass2, comps);
  outSyst.orderedEqs := inEqns;
  outSyst.orderedVars := inVars;
  outSyst := BackendDAEUtil.setEqSystMatrices(outSyst);

  //print("\nEnde simplifyLoopsUpdateMatching");
end simplifyLoopsUpdateMatching;

protected function simplifyLoopsUpdateAss
  input array<Integer> inAss;
  input list<Integer> new_ass;
  input Integer n;
  output array<Integer> outAss = inAss;
protected
  Integer i = 1;
algorithm
  for a in new_ass loop
    outAss[i+n] := a;
    i := i + 1;
  end for;
end simplifyLoopsUpdateAss;

protected function simplifyLoopsUpdateComps
  input BackendDAE.StrongComponents inComps;
  input list<Integer> inAss1;
  input list<Integer> inAss2;
  input list<Integer> inCompOrders;
  output BackendDAE.StrongComponents outComps = inComps;
protected
  Integer a1, a2, shift = 0, o;
  BackendDAE.StrongComponent comp;
  list<Integer> ass1 = inAss1, ass2 = inAss2, compOrders = inCompOrders;
algorithm
  for a1 in ass1 loop
    o :: compOrders := compOrders;
    a2 :: ass2 := ass2;
    comp := BackendDAE.SINGLEEQUATION(a1, a2);
    //print("comp: " + intString(a1) + " <->" + intString(a2) + "\n");
    outComps := List.insert(outComps, o + shift, comp);
    shift := shift + 1;
    //outComps := comp :: outComps;
  end for;
end simplifyLoopsUpdateComps;

protected function simplifyLoopsWork
  input BackendDAE.StrongComponent inComp;
  input Integer inIndx;
  input BackendDAE.Variables inVars "vars array";
  input BackendDAE.EquationArray inEqns "eqns array";
  input BackendDAE.Shared inShared;
  input Boolean inUpdate;
  input list<Integer> ass1_;
  input list<Integer> ass2_;
  input Boolean simDAE;
  input Integer ii;
  input list<Integer> inCompOrders;
  output Integer outIndx = inIndx;
  output BackendDAE.Variables outVars = inVars "vars array";
  output BackendDAE.EquationArray outEqns  = inEqns "eqns array";
  output BackendDAE.Shared outShared = inShared;
  output Boolean outUpdate = inUpdate;
  output list<Integer> ass1 = ass1_;
  output list<Integer> ass2 = ass2_;
  output list<Integer> outCompOrders = inCompOrders;
protected
  list<Integer> eqns;
  list<Integer> vv;
  list<Integer> vars "be careful with states, this are solved for der(x)";
  list<DAE.ComponentRef> var_lst = {} "varName";
  DAE.ComponentRef cr;
  BackendDAE.Equation eqn;
  Boolean update, linear;
  Integer i, k;
  BackendDAE.InnerEquations innerEquations;
  BackendDAE.InnerEquation innerEquation;
algorithm

  if BackendEquation.isEquationsSystem(inComp) then
    BackendDAE.EQUATIONSYSTEM(eqns=eqns,vars=vars) := inComp;

    //linear system need simplifications?
    if BackendDAEUtil.isLinearEqSystemComp(inComp) then
      return;
    end if;
    if Flags.isSet(Flags.DUMP_SIMPLIFY_LOOPS) then
        print("------ EquationsSystem ------\n");
    end if;

  else
    BackendDAE.TORNSYSTEM(linear=linear, strictTearingSet = BackendDAE.TEARINGSET(tearingvars=vars, residualequations=eqns, innerEquations = innerEquations)) := inComp;
    if linear then
      return;
    end if;
    if Flags.isSet(Flags.DUMP_SIMPLIFY_LOOPS) then
        print("------ Tearing ------\n");
    end if;

    for innerEquation in innerEquations loop
      (k,vv) := BackendDAEUtil.getEqnAndVarsFromInnerEquation(innerEquation);
      eqns := k :: eqns;
      vars := listAppend(vv,vars);
    end for;
  end if; //comp

  if Flags.isSet(Flags.DUMP_SIMPLIFY_LOOPS) then
    print("------ loop-vars ------\n");
  end if;

  for i in vars loop
    BackendDAE.VAR(varName = cr) := BackendVariable.getVarAt(outVars, i);
    var_lst := cr :: var_lst;
    if Flags.isSet(Flags.DUMP_SIMPLIFY_LOOPS) then
        print(ComponentReferenceBasics.printComponentRefStr(cr) +"\n");
    end if;
  end for;

  if Flags.isSet(Flags.DUMP_SIMPLIFY_LOOPS) then
    print("------------\n");
  end if;

  for i in eqns loop
    try
      eqn := BackendEquation.get(outEqns, i);
      if Flags.isSet(Flags.DUMP_SIMPLIFY_LOOPS) then
        print("update eqn[" + intString(i) + "]\n");
        print(BackendDump.equationString(eqn) + "--old--\n");
      end if;
      (outIndx, outVars, outEqns, outShared, update, eqn, ass1, ass2, outCompOrders) := simplifyLoopEqn(outIndx, outVars, outEqns, outShared, var_lst, eqn, ass1, ass2, simDAE, ii, outCompOrders);
      outUpdate := outUpdate or update;
      //if update then
        outEqns := BackendEquation.setAtIndex(outEqns, i, eqn);
      //end if;
      if Flags.isSet(Flags.DUMP_SIMPLIFY_LOOPS) then
        print("=> ");
        print(BackendDump.equationString(eqn) + "--new--\n");
      end if;
    else
    end try;
  end for;

end simplifyLoopsWork;

protected function simplifyLoopEqn
  input Integer inIndx;
  input BackendDAE.Variables inVars "vars array";
  input BackendDAE.EquationArray inEqns "eqns array";
  input BackendDAE.Shared inShared;
  input list<DAE.ComponentRef> var_lst "filter vars";
  input BackendDAE.Equation inEqn "filter eqn";
  input list<Integer> ass1_;
  input list<Integer> ass2_;
  input Boolean simDAE;
  input Integer ii;
  input list<Integer> inCompOrders;
  output Integer outIndx = inIndx;
  output BackendDAE.Variables outVars = inVars "vars array";
  output BackendDAE.EquationArray outEqns  = inEqns "eqns array";
  output BackendDAE.Shared outShared = inShared;
  output Boolean outUpdate = false;
  output BackendDAE.Equation outEqn = inEqn;
  output list<Integer> ass1 = ass1_;
  output list<Integer> ass2 = ass2_;
  output list<Integer> outCompOrder = inCompOrders;
protected
  DAE.Exp rhs, lhs, e;
  Boolean update_lhs, update_rhs;
  list<DAE.Exp> loopTerms_lhs, noLoopTerms_lhs, loopTerms_rhs, noLoopTerms_rhs;
  Boolean useTmpVars = Flags.getConfigInt(Flags.SIMPLIFY_LOOPS) > 1;
algorithm

  if BackendEquation.isAlgorithm(outEqn) then
    return;
  end if;

  //get
  lhs := BackendEquation.getEquationLHS(outEqn);
  //check
  if not Types.isIntegerOrRealOrSubTypeOfEither(Expression.typeof(lhs)) then
    return ;
  end if;
  rhs := BackendEquation.getEquationRHS(outEqn);

  (loopTerms_lhs, noLoopTerms_lhs) := simplifyLoops_SplitTerms(var_lst, lhs);
  (loopTerms_rhs, noLoopTerms_rhs) := simplifyLoops_SplitTerms(var_lst, rhs);

  if listLength(loopTerms_lhs) > listLength(loopTerms_rhs) then
    lhs := Expression.expSub(Expression.makeSum1(loopTerms_lhs), Expression.makeSum1(loopTerms_rhs));
    rhs := Expression.expSub(Expression.makeSum1(noLoopTerms_rhs), Expression.makeSum1(noLoopTerms_lhs));
  else
    lhs := Expression.expSub(Expression.makeSum1(loopTerms_rhs), Expression.makeSum1(loopTerms_lhs));
    rhs := Expression.expSub(Expression.makeSum1(noLoopTerms_lhs), Expression.makeSum1(noLoopTerms_rhs));
  end if;

  //
  (lhs,rhs,_) := Expression.createResidualExp3(lhs,rhs);
  (lhs,e) := Expression.makeFraction(lhs);
  (lhs, _) := ExpressionSimplify.simplify(lhs);
  (e, _) := ExpressionSimplify.simplify(e);

  //rhs := Expression.expMul(rhs,e);
  rhs := ExpressionSimplify.simplifySumOperatorExpression(rhs, DAE.MUL(Expression.typeof(rhs)), e);

  //update
  (outIndx, outVars, outEqns, outShared, update_rhs, rhs, ass1, ass2, outCompOrder) := simplifyLoopExp(outIndx, outVars, outEqns, outShared, var_lst, rhs, ass1, ass2, simDAE, useTmpVars,ii,outCompOrder);
  (outIndx, outVars, outEqns, outShared, update_lhs, lhs, ass1, ass2, outCompOrder) := simplifyLoopExp(outIndx, outVars, outEqns, outShared, var_lst, lhs, ass1, ass2, simDAE, useTmpVars,ii,outCompOrder);

  //
  outEqn := BackendEquation.setEquationLHS(outEqn, lhs);
  outEqn := BackendEquation.setEquationRHS(outEqn, rhs);

  outUpdate := outUpdate or update_rhs or update_lhs;
end simplifyLoopEqn;


public function simplifyLoopExp
  input Integer inIndx;
  input BackendDAE.Variables inVars "vars array";
  input BackendDAE.EquationArray inEqns "eqns array";
  input BackendDAE.Shared inShared;
  input list<DAE.ComponentRef> var_lst "filter vars";
  input DAE.Exp inExp;
  input list<Integer> ass1_;
  input list<Integer> ass2_;
  input Boolean simDAE;
  input Boolean useTmpVars = true;
  input Integer ii;
  input list<Integer> inCompOrders;
  input String tmpVarName = "LOOP";
  input Boolean noPara = false;
  output Integer outIndx = inIndx;
  output BackendDAE.Variables outVars = inVars "vars array";
  output BackendDAE.EquationArray outEqns  = inEqns "eqns array";
  output BackendDAE.Shared outShared = inShared;
  output Boolean outUpdate = false;
  output DAE.Exp outExp = inExp;
  output list<Integer> ass1 = ass1_;
  output list<Integer> ass2 = ass2_;
  output list<Integer> outCompOrder = inCompOrders;
protected
  list<DAE.Exp> loopTerms, noLoopTerms, loopFactors, noLoopFactors, loopTermsUpdatedFactors, loopFacotrsUpdatedTerms;
  DAE.Exp res, noLoopTerm, noLoopFactor, e1, e2;
  Boolean update;
  DAE.Operator op;
  Boolean para;
algorithm

  (loopTerms, noLoopTerms) := simplifyLoops_SplitTerms(var_lst, outExp);

  //terms
  (noLoopTerm,_) := ExpressionSimplify.simplify1(Expression.makeSum1(noLoopTerms));
  if useTmpVars and simDAE then
    (noLoopTerm, outEqns, outVars, outShared, update, para) :=  BackendEquation.makeTmpEqnForExp(noLoopTerm, tmpVarName + "T", System.tmpTickIndex(Global.tmpVariableIndex), outEqns, outVars, outShared);
    (outUpdate, ass1, ass2, outIndx, outCompOrder) := simplifyLoopExpHelper(update, outUpdate, para, ass1, ass2, outVars, outEqns, outIndx, ii, outCompOrder);
  end if;

   //factors
   loopTermsUpdatedFactors := {};
   for factor in loopTerms loop
     (loopFactors, noLoopFactors) := simplifyLoops_SplitFactors(var_lst, factor);
     (noLoopFactor,_) :=  ExpressionSimplify.simplify1(Expression.makeProductLst(noLoopFactors));

     if useTmpVars and simDAE then
      if (match noLoopFactor case DAE.BINARY(operator = DAE.DIV()) then true; case DAE.BINARY(operator = DAE.POW()) then true; else false; end match) then
         DAE.BINARY(e1,op,e2) := noLoopFactor;
        (e1, outEqns, outVars, outShared, update, para) :=  BackendEquation.makeTmpEqnForExp(e1, "LOOPF", if simDAE then outIndx else -outIndx, outEqns, outVars, outShared,noPara);
        (outUpdate, ass1, ass2, outIndx, outCompOrder) := simplifyLoopExpHelper(update, outUpdate, para, ass1, ass2, outVars, outEqns, outIndx, ii, outCompOrder);
        (e2, outEqns, outVars, outShared, update, para) :=  BackendEquation.makeTmpEqnForExp(e2, "LOOPF", if simDAE then outIndx else -outIndx, outEqns, outVars, outShared,noPara);
        (outUpdate, ass1, ass2, outIndx, outCompOrder) := simplifyLoopExpHelper(update, outUpdate, para, ass1, ass2, outVars, outEqns, outIndx, ii, outCompOrder);
        noLoopFactor := DAE.BINARY(e1,op,e2);
      else
        (noLoopFactor, outEqns, outVars, outShared, update, para) :=  BackendEquation.makeTmpEqnForExp(noLoopFactor, tmpVarName + "F", if simDAE then outIndx else -outIndx, outEqns, outVars, outShared);
        (outUpdate, ass1, ass2, outIndx, outCompOrder) := simplifyLoopExpHelper(update, outUpdate, para, ass1, ass2, outVars, outEqns, outIndx, ii, outCompOrder);
      end if;
     end if;

     //recursive
     loopFacotrsUpdatedTerms := {};
     for term in loopFactors loop
        res := term;
        if Expression.isBinary(res) then
          DAE.BINARY(operator=op) := res;
          if Expression.isAddOrSub(op) or Expression.isMulOrDiv(op) or Expression.isPow(op) then
            if not ExpressionBasics.expEqual(res, inExp) then
              if Expression.isDiv(op) or Expression.isPow(op) then
                DAE.BINARY(e1,op,e2) := res;
                (outIndx, outVars, outEqns, outShared, update, e1, ass1, ass2, outCompOrder) := simplifyLoopExp(outIndx, outVars, outEqns, outShared, var_lst, e1, ass1, ass2, simDAE, useTmpVars, ii, outCompOrder);
                outUpdate := update or outUpdate;
                (outIndx, outVars, outEqns, outShared, update, e2, ass1, ass2, outCompOrder) := simplifyLoopExp(outIndx, outVars, outEqns, outShared, var_lst, e2, ass1, ass2, simDAE, useTmpVars, ii, outCompOrder);
                outUpdate := update or outUpdate;
                (e2,_) := ExpressionSimplify.simplify1(e2);
                res := DAE.BINARY(e1,op,e2);
              else
                (outIndx, outVars, outEqns, outShared, update, res, ass1, ass2, outCompOrder) := simplifyLoopExp(outIndx, outVars, outEqns, outShared, var_lst, res, ass1, ass2, simDAE, useTmpVars, ii, outCompOrder);
                outUpdate := update or outUpdate;
              end if; // DIV, POW
            end if; // equal
          end if; // *, /, +, -, ^
        end if; // BINARY
        loopFacotrsUpdatedTerms := res :: loopFacotrsUpdatedTerms;
     end for; //term2
     loopTermsUpdatedFactors := Expression.makeProductLst(noLoopFactor :: loopFacotrsUpdatedTerms) :: loopTermsUpdatedFactors;
   end for; //factor

   outExp := ExpressionSimplify.simplify(Expression.makeSum1(noLoopTerm::loopTermsUpdatedFactors,true));

end simplifyLoopExp;

protected function simplifyLoopExpHelper
  input Boolean update;
  input Boolean update_;
  input Boolean para;
  input list<Integer> ass1_;
  input list<Integer> ass2_;
  input BackendDAE.Variables inVars "vars array";
  input BackendDAE.EquationArray inEqns "eqns array";
  input Integer inIndex;
  input Integer ii;
  input list<Integer> inCompOrders;
  output Boolean outUpdate = update_;
  output list<Integer> ass1 = ass1_;
  output list<Integer> ass2 = ass2_;
  output Integer outIndx = inIndex;
  output list<Integer> outCompOrder = inCompOrders;
protected
  Integer ne, nv;
algorithm
   if update then
    outIndx := outIndx + 1;
    outUpdate := update;
    if not para then
      ne := ExpandableArray.getNumberOfElements(inEqns);
      BackendDAE.VARIABLES(numberOfVars= nv) := inVars;
      ass1 := ne :: ass1;
      ass2 := nv :: ass2;
      outCompOrder := ii :: outCompOrder;
    end if;
   end if;
end simplifyLoopExpHelper;

public function simplifyLoops_SplitTerms
  input list<DAE.ComponentRef> var_lst;
  input DAE.Exp inExp;
  output list<DAE.Exp> loopTerms = {};
  output list<DAE.Exp> noLoopTerms;
protected
  list<DAE.Exp> tmp_loopTerms;
algorithm
  noLoopTerms := Expression.terms(inExp);
  for cr in var_lst loop
    if listEmpty(noLoopTerms) then
      break;
    else
      (tmp_loopTerms, noLoopTerms) := List.split1OnTrue(noLoopTerms, simplifyLoops_HasVar, cr);
      loopTerms := listAppend(tmp_loopTerms, loopTerms);
    end if;
  end for;
end simplifyLoops_SplitTerms;

protected function simplifyLoops_SplitFactors
  input list<DAE.ComponentRef> var_lst;
  input DAE.Exp inExp;
  output list<DAE.Exp> loopTerms = {};
  output list<DAE.Exp> noLoopTerms;
protected
  list<DAE.Exp> tmp_loopTerms;
algorithm
  noLoopTerms := Expression.factors(inExp);
  for cr in var_lst loop
    if listEmpty(noLoopTerms) then
      break;
    else
      (tmp_loopTerms, noLoopTerms) := List.split1OnTrue(noLoopTerms, simplifyLoops_HasVar, cr);
      loopTerms := listAppend(tmp_loopTerms, loopTerms);
    end if;
  end for;

end simplifyLoops_SplitFactors;

protected function simplifyLoops_HasVar
  "True if the expression uses the variable, also through its whole array,
   e.g. y in sum(y) or in the subscripted array y[1]."
  input DAE.Exp inExp;
  input DAE.ComponentRef inCr;
  output Boolean hasVar;
algorithm
  hasVar := Expression.expHasCrefNoPreOrStart(inExp, inCr);
  if not hasVar and not listEmpty(ComponentReference.crefLastSubs(inCr)) then
    hasVar := Expression.expHasCrefNoPreOrStart(inExp, ComponentReferenceBasics.crefStripLastSubs(inCr));
  end if;
end simplifyLoops_HasVar;

// =============================================================================
// section for introduceDerAlias
//
// =============================================================================

public function introduceDerAlias
" This module introduces alias for derivatove call in the form
  dx = der(x);
  This helps tearing and non-linear solvers to handle them more efficent."
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := BackendDAEUtil.mapEqSystem(inDAE, introduceDerAliasWork);
end introduceDerAlias;

protected function introduceDerAliasWork
  input BackendDAE.EqSystem inSyst;
  input BackendDAE.Shared shared;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared = shared;
protected
  BackendDAE.Variables vars;
  BackendDAE.EquationArray eqns;
  list<BackendDAE.Equation> eqnsList;
algorithm
  osyst := match inSyst
    local
      BackendDAE.EqSystem syst;
    case syst as BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqns)
      algorithm
        (eqns, (vars, eqnsList, _, _)) :=
              BackendEquation.traverseEquationArray_WithUpdate( eqns, traverserintroduceDerAliasEquation,
                                                                (vars, {}, shared, true) );
        eqns := BackendEquation.addList(eqnsList, eqns);
        syst.orderedEqs := eqns; syst.orderedVars := vars;
      then syst;
  end match;
end introduceDerAliasWork;

protected function traverserintroduceDerAliasEquation "
  Help function to e.g. introduceDerAliasWork"
  input BackendDAE.Equation inEq;
  input tuple<BackendDAE.Variables, list<BackendDAE.Equation>, BackendDAE.Shared, Boolean> tpl;
  output BackendDAE.Equation outEq;
  output tuple<BackendDAE.Variables, list<BackendDAE.Equation>, BackendDAE.Shared, Boolean> outTpl;
protected
  BackendDAE.Equation e;
  BackendDAE.Variables vars;
  Boolean b;
  list<DAE.SymbolicOperation> ops;
  BackendDAE.Shared shared;
  list<BackendDAE.Equation> eqnLst;
algorithm
  (vars, eqnLst, shared, b) := tpl;
  (e, (vars, eqnLst, shared, ops, _)) := BackendEquation.traverseExpsOfEquation(inEq, traverserintroduceDerAliasExp, (vars, eqnLst, shared, {}, b));
  outEq := List.foldr(ops, BackendEquation.addOperation, e);
  outTpl := (vars, eqnLst, shared, b);
end traverserintroduceDerAliasEquation;

protected function traverserintroduceDerAliasExp "
  Help function to e.g. traverserintroduceDerAliasEquation"
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables, list<BackendDAE.Equation>, BackendDAE.Shared, list<DAE.SymbolicOperation>, Boolean> tpl;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables, list<BackendDAE.Equation>, BackendDAE.Shared, list<DAE.SymbolicOperation>, Boolean> outTpl;
protected
  DAE.Exp e, e1;
  tuple<BackendDAE.Variables, list<BackendDAE.Equation>, BackendDAE.Shared, Boolean, Boolean> ext_arg;
  BackendDAE.Variables vars;
  list<DAE.SymbolicOperation> ops;
  Boolean b, addVars;
  BackendDAE.Shared shared;
  list<BackendDAE.Equation> eqnLst;
algorithm
  e := inExp;
  (vars, eqnLst, shared, ops, addVars) := tpl;
  ext_arg := (vars, eqnLst, shared, addVars, false);
  (e1, (vars, eqnLst, shared, _, b)) := Expression.traverseExpBottomUp(e, introDerAlias, ext_arg);
  ops := List.consOnTrue(b, DAE.SUBSTITUTION({e1}, e), ops);
  outExp := e1;
  outTpl := (vars, eqnLst, shared, ops, addVars);
end traverserintroduceDerAliasExp;

protected function introDerAlias "
  Help function to e.g. traverserintroduceDerAliasExp"
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables, list<BackendDAE.Equation>, BackendDAE.Shared, Boolean, Boolean> itpl;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables, list<BackendDAE.Equation>, BackendDAE.Shared, Boolean, Boolean> tpl;
algorithm
  (outExp,tpl) := matchcontinue (inExp, itpl)
    local
      BackendDAE.Variables vars;
      DAE.ComponentRef cr,cref;
      DAE.Type ty;
      String str;
      BackendDAE.Shared shared;
      BackendDAE.Var v, v1;
      Boolean addVar;
      list<BackendDAE.Equation> eqnLst;
      Integer numVars;
      list<DAE.Exp> expLst;
      String str;

    case (DAE.CALL(path=Absyn.IDENT(name="der"), expLst={DAE.CREF(componentRef=cr, ty=ty)}), (vars, eqnLst, shared, addVar, _)) algorithm
      (v, _) := BackendVariable.getVarSingle(cr, vars);
      cref := BackendVariable.varCref(v);
      v1 := BackendVariable.createAliasDerVar(cref);
      v1 := BackendVariable.mergeNominalAttribute(v, v1, false);
      cref := BackendVariable.varCref(v1);
      outExp := DAE.CREF(cref,ty);
      if addVar then
        numVars := BackendVariable.varsSize(vars);
        vars := BackendVariable.addVar(v1, vars);
        eqnLst := if numVars < BackendVariable.varsSize(vars) then BackendDAE.EQUATION(inExp, outExp, DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC)::eqnLst else eqnLst;
      end if;
    then (outExp, (vars, eqnLst, shared, addVar, true));

    case (DAE.CALL(path=Absyn.IDENT(name="der")), _) algorithm
      str := "BackendDAEOptimize.introduceDerAlias failed for: " + ExpressionBasics.printExpStr(inExp) + "\n";
      Error.addMessage(Error.INTERNAL_ERROR, {str});
    then fail();

    else (inExp, itpl);
  end matchcontinue;
end introDerAlias;


// =============================================================================
// section for replaceDerCall
//
// =============================================================================

public function replaceDerCalls
" This module replaces all der(cref)-calls by $DER.cref crefs expression."
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := BackendDAEUtil.mapEqSystem(inDAE, replaceDerCallWork);
end replaceDerCalls;

protected function replaceDerCallWork
  input BackendDAE.EqSystem inSyst;
  input BackendDAE.Shared shared;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared = shared;
algorithm
  osyst := match inSyst
    local
      BackendDAE.EqSystem syst;
      BackendDAE.Variables localKnowns;
      BackendDAE.Variables vars;
      BackendDAE.EquationArray eqns;
    case syst as BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqns)
      algorithm
        (eqns, vars) :=
          BackendEquation.traverseEquationArray_WithUpdate(eqns, traverserreplaceDerCall, vars);
        (localKnowns, vars) := BackendVariable.traverseBackendDAEVars(vars,
          moveStatesVariables, (oshared.localKnownVars, vars));
        oshared.localKnownVars := localKnowns;
        syst.orderedEqs := eqns;
        syst.orderedVars := vars;
      then syst;
  end match;
end replaceDerCallWork;

protected function traverserreplaceDerCall "
  Help function to e.g. replaceDerCall"
  input BackendDAE.Equation inEq;
  input BackendDAE.Variables inVars;
  output BackendDAE.Equation outEq;
  output BackendDAE.Variables outVars = inVars;
protected
  BackendDAE.Equation e;
  list<DAE.SymbolicOperation> ops;
algorithm
  (e, ops) := BackendEquation.traverseExpsOfEquation(inEq, traverserreplaceDerCallExp, {});
  outEq := List.foldr(ops, BackendEquation.addOperation, e);
end traverserreplaceDerCall;

protected function traverserreplaceDerCallExp "
  Help function to e.g. traverserreplaceDerCall"
  input DAE.Exp inExp;
  input list<DAE.SymbolicOperation> tpl;
  output DAE.Exp outExp;
  output list<DAE.SymbolicOperation> outTpl;
protected
  DAE.Exp e, e1;
  Boolean b;
algorithm
  e := inExp;
  (e1, b) := Expression.traverseExpBottomUp(e, replaceDerCall, false);
  outTpl := List.consOnTrue(b, DAE.SUBSTITUTION({e1}, e), tpl);
  outExp := e1;
end traverserreplaceDerCallExp;

protected function replaceDerCall "
  Help function to e.g. traverserreplaceDerCallExp"
  input DAE.Exp inExp;
  input Boolean itpl;
  output DAE.Exp outExp;
  output Boolean tpl;
algorithm
  (outExp,tpl) := matchcontinue inExp
    local
      DAE.ComponentRef cr,cref;
      DAE.Type ty;

    case DAE.CALL(path=Absyn.IDENT(name="der"), expLst={DAE.CREF(componentRef=cr, ty=ty)}) algorithm
      cref := ComponentReference.crefPrefixDer(cr);
      outExp := DAE.CREF(cref,ty);
    then (outExp, true);

    case DAE.CALL(path=Absyn.IDENT(name="der")) algorithm
      Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed for: " + ExpressionBasics.printExpStr(inExp) + "\n"});
    then fail();

    else (inExp, itpl);
  end matchcontinue;
end replaceDerCall;

protected function moveStatesVariables
  input BackendDAE.Var inVar;
  input tuple<BackendDAE.Variables, BackendDAE.Variables> inTpl;
  output BackendDAE.Var outVar = inVar;
  output tuple<BackendDAE.Variables, BackendDAE.Variables> outTpl = inTpl;
algorithm
  () := match inVar
    local
      DAE.ComponentRef cref;
      BackendDAE.Var newVar;
      BackendDAE.Variables localKnowns, newVars;
    case BackendDAE.VAR(varKind = BackendDAE.STATE(), varName=cref) algorithm
      (localKnowns, newVars) := inTpl;
      // remove the state from variables
      newVars := BackendVariable.deleteVar(cref, newVars);
      // push it to the local knows
      localKnowns := BackendVariable.addVar(inVar, localKnowns);

      cref := ComponentReference.crefPrefixDer(cref);
      newVar := BackendVariable.copyVarNewName(cref, inVar);
      newVar := BackendVariable.setVarKind(newVar, BackendDAE.STATE_DER());

      newVars := BackendVariable.addVar(newVar, newVars);
      outTpl := (localKnowns, newVars);
    then ();
    else ();
  end match;
end moveStatesVariables;


// =============================================================================
// replace expression with rewritten expression
//
// =============================================================================

public function applyRewriteRulesBackend
"@author: adrpo"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  (outDAE, _) := BackendDAEUtil.mapEqSystemAndFold(inDAE, applyRewriteRulesBackend0, false);
  outDAE := applyRewriteRulesBackendShared(outDAE);
end applyRewriteRulesBackend;

protected function applyRewriteRulesBackend0
"@author: adrpo"
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared inShared;
  input Boolean inChanged;
  output BackendDAE.EqSystem osyst = isyst;
  output BackendDAE.Shared outShared = inShared;
  output Boolean outChanged;
algorithm
  try
    BackendDAEUtil.traverseBackendDAEExpsVarsWithUpdate(isyst.orderedVars, traverserapplyRewriteRulesBackend, false);
    BackendDAEUtil.traverseBackendDAEExpsEqns(isyst.orderedEqs, traverserapplyRewriteRulesBackend, false);
    BackendDAEUtil.traverseBackendDAEExpsEqns(isyst.removedEqs, traverserapplyRewriteRulesBackend, false);
    outChanged := true;
  else
    outChanged := false;
  end try;
end applyRewriteRulesBackend0;

protected function traverserapplyRewriteRulesBackend
"@author: adrpo"
  input DAE.Exp inExp;
  input Boolean inB;
  output DAE.Exp outExp;
  output Boolean outB;
algorithm
  (outExp,outB) := Expression.traverseExpBottomUp(inExp,traverserExpapplyRewriteRulesBackend,inB);
end traverserapplyRewriteRulesBackend;

protected function traverserExpapplyRewriteRulesBackend
"@author: adrpo"
  input DAE.Exp inExp;
  input Boolean inB;
  output DAE.Exp outExp;
  output Boolean outB;
algorithm
  (outExp,outB) := matchcontinue inExp
    local
      DAE.Exp e;

    // apply rewrite rule
    case e algorithm
      (e, true) := RewriteRules.rewriteBackEnd(e);
    then (e, true);

    else (inExp,inB);
  end matchcontinue;
end traverserExpapplyRewriteRulesBackend;

protected function applyRewriteRulesBackendShared "@author: adrpo"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  BackendDAE.Shared shared;
algorithm
  shared := inDAE.shared;
  BackendDAEUtil.traverseBackendDAEExpsVarsWithUpdate(shared.globalKnownVars, traverserapplyRewriteRulesBackend, false);
  BackendDAEUtil.traverseBackendDAEExpsEqns(shared.initialEqs, traverserapplyRewriteRulesBackend, false);
  BackendDAEUtil.traverseBackendDAEExpsEqns(shared.removedEqs, traverserapplyRewriteRulesBackend, false);
  // not sure if we should apply the rules on the event info!
  // (ei, _) := traverseEventInfoExps(eventInfo, traverserapplyRewriteRulesBackend, false);
  outDAE := BackendDAE.DAE(inDAE.eqs, shared);
end applyRewriteRulesBackendShared;

// =============================================================================
// generates a list with all iteration variables
//
// =============================================================================

public function addTimeAsState
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE = inDAE;
protected
  BackendDAE.EqSystems eqs;
  BackendDAE.EqSystem eq;
  BackendDAE.Shared shared;
  BackendDAE.Variables orderedVars "ordered Variables, only states and alg. vars";
  BackendDAE.EquationArray orderedEqs "ordered Equations";
  BackendDAE.Var var;
algorithm
  (BackendDAE.DAE(eqs, shared), _) := BackendDAEUtil.mapEqSystemAndFold(inDAE, addTimeAsState1, 0);
  orderedVars := BackendVariable.emptyVars();
  var := BackendDAE.VAR(DAE.crefTimeState, BackendDAE.STATE(1, NONE(), true), DAE.BIDIR(), DAE.NON_PARALLEL(), DAE.T_REAL_DEFAULT, NONE(), NONE(), {}, DAE.emptyElementSource, NONE(), NONE(), NONE(), NONE(), DAE.NON_CONNECTOR(), DAE.NOT_INNER_OUTER(), true, false, false);
  var := BackendVariable.setVarFixed(var, true);
  var := BackendVariable.setVarStartValue(var, DAE.CREF(DAE.crefTime, DAE.T_REAL_DEFAULT));
  orderedVars := BackendVariable.addVar(var, orderedVars);
  orderedEqs := BackendEquation.emptyEqnsSized(1);
  orderedEqs := BackendEquation.add(BackendDAE.EQUATION(DAE.CALL(Absyn.IDENT("der"), {DAE.CREF(DAE.crefTimeState, DAE.T_REAL_DEFAULT)}, DAE.callAttrBuiltinReal), DAE.RCONST(1.0), DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC), orderedEqs);
  eq := BackendDAEUtil.createEqSystem(orderedVars, orderedEqs, {}, BackendDAE.CONTINUOUS_TIME_PARTITION());
  outDAE := BackendDAE.DAE(eq::eqs, shared);
end addTimeAsState;

protected function addTimeAsState1
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input Integer inFoo;
  output BackendDAE.EqSystem outSystem;
  output BackendDAE.Shared outShared = inShared;
  output Integer outFoo = inFoo;
algorithm
  outSystem := matchcontinue inSystem
    local
      BackendDAE.EquationArray orderedEqs;
      BackendDAE.EqSystem syst;

    case syst as BackendDAE.EQSYSTEM( orderedEqs=orderedEqs)
      algorithm
        BackendEquation.traverseEquationArray_WithUpdate(orderedEqs, addTimeAsState2, inFoo);
      then syst;

    else inSystem;
  end matchcontinue;
end addTimeAsState1;

protected function addTimeAsState2
  input BackendDAE.Equation inEq;
  input Integer inFoo;
  output BackendDAE.Equation outEq;
  output Integer outFoo = inFoo;
algorithm
  (outEq, _) := BackendEquation.traverseExpsOfEquation(inEq, addTimeAsState3, inFoo);
end addTimeAsState2;

protected function addTimeAsState3
  input DAE.Exp inExp;
  input Integer inTuple;
  output DAE.Exp outExp;
  output Integer outTuple;
algorithm
  (outExp, outTuple) := Expression.traverseExpTopDown(inExp, addTimeAsState4, inTuple);
end addTimeAsState3;

protected function addTimeAsState4
  input DAE.Exp inExp;
  input Integer inTuple;
  output DAE.Exp outExp;
  output Boolean cont = true;
  output Integer outTuple = inTuple;
algorithm
  outExp := match inExp
    local
      DAE.Type ty;

    case DAE.CREF(componentRef=DAE.CREF_IDENT(ident="time"), ty=ty) algorithm
    then DAE.CREF(DAE.crefTimeState, ty);

    else inExp;
  end match;
end addTimeAsState4;

// =============================================================================
// section for initOptModule >>inlineHomotopy<<
//
// =============================================================================

public function inlineHomotopy
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE = inDAE;
protected
  BackendDAE.EquationArray orderedEqs;
  Boolean foundHomotopy;
algorithm
  for syst in inDAE.eqs loop
    orderedEqs := syst.orderedEqs;
    (orderedEqs, foundHomotopy) := BackendEquation.traverseEquationArray_WithUpdate(orderedEqs, inlineHomotopy2, false);
    syst.orderedEqs := orderedEqs;
  end for;
end inlineHomotopy;

protected function inlineHomotopy2
  input BackendDAE.Equation inEq;
  input Boolean inFoundHomotopy;
  output BackendDAE.Equation outEq;
  output Boolean outFoundHomotopy = inFoundHomotopy;
algorithm
  (outEq, outFoundHomotopy) := BackendEquation.traverseExpsOfEquation(inEq, inlineHomotopy3, inFoundHomotopy);
end inlineHomotopy2;

protected function inlineHomotopy3
  input DAE.Exp inExp;
  input Boolean inFoundHomotopy;
  output DAE.Exp outExp;
  output Boolean outFoundHomotopy = inFoundHomotopy;
algorithm
  (outExp, outFoundHomotopy) := Expression.traverseExpTopDown(inExp, replaceHomotopyWithLambdaExpression, inFoundHomotopy);
end inlineHomotopy3;

protected function replaceHomotopyWithLambdaExpression
  input DAE.Exp inExp;
  input Boolean inFoundHomotopy;
  output DAE.Exp outExp = inExp;
  output Boolean cont = true;
  output Boolean outFoundHomotopy;
algorithm
  outFoundHomotopy := match inExp
    local
      DAE.Exp actual, simplified, lambda;

    case DAE.CALL(path=Absyn.IDENT("homotopy"), expLst={actual,simplified})
      algorithm
        lambda := Expression.crefExp(ComponentReferenceBasics.makeCrefIdent(BackendDAE.homotopyLambda, DAE.T_REAL_DEFAULT, {}));
        outExp := DAE.BINARY(DAE.BINARY(simplified, DAE.MUL(DAE.T_REAL_DEFAULT), DAE.BINARY(DAE.RCONST(1.0), DAE.SUB(DAE.T_REAL_DEFAULT), lambda)), DAE.ADD(DAE.T_REAL_DEFAULT), DAE.BINARY(actual, DAE.MUL(DAE.T_REAL_DEFAULT), lambda));
     then true;

    else inFoundHomotopy;
  end match;
end replaceHomotopyWithLambdaExpression;

// =============================================================================
// section for initOptModule >>generateHomotopyComponents<<
//
// =============================================================================

public function generateHomotopyComponents " finds the smallest homotopy loop and creates a component out of it
  author: ptaeuber 2017"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE = inDAE;
protected
  BackendDAE.StrongComponents comps;
  BackendDAE.EqSystems newEqSystems={};
  array<Integer> ass1, ass2;
algorithm
  if Config.adaptiveHomotopy() then
    for syst in outDAE.eqs loop
      BackendDAE.MATCHING(ass1=ass1, ass2=ass2, comps=comps) := syst.matching;
      if Config.globalHomotopy() then
        (comps, syst) := traverseStrongComponentsForHomotopyLoop(comps, syst);
      else
        (comps, syst) := traverseStrongComponentsAddLambda(comps, syst);
      end if;
      syst.matching := BackendDAE.MATCHING(ass1=ass1, ass2=ass2, comps=comps);
      newEqSystems := syst::newEqSystems;
    end for;
    outDAE.eqs := listReverse(newEqSystems);
  else
    Error.addCompilerWarning("InitOptModule generateHomotopyComponents is activated for an equidistant homotopy method and will therefore be ignored.");
  end if;
end generateHomotopyComponents;

protected function traverseStrongComponentsForHomotopyLoop " traverses all the strong components and finds the smallest homotopy loop
  author: ptaeuber 2017"
  input output BackendDAE.StrongComponents comps;
  input output BackendDAE.EqSystem system;
protected
  Integer nComps, compIndex=0, homotopyLoopBeginning=0, homotopyLoopEnd=0;
  BackendDAE.StrongComponents preHomotopyComponents, homotopyComponents, postHomotopyComponents;
  BackendDAE.StrongComponent homotopyComponent;
  BackendDAE.Var lambda;
  Integer lambdaIdx;
algorithm
  nComps := listLength(comps);
  for comp in comps loop
    compIndex := compIndex + 1;
    () := match comp
      local
        Integer eqnIndex;
        list<Integer> eqnIndexes, resEqnIndexes, innerEqnIndexes;
        BackendDAE.InnerEquations innerEquations;
        BackendDAE.Equation eqn;
        list<BackendDAE.Equation> eqnLst;
        Boolean hasHomotopy;

      case BackendDAE.SINGLEEQUATION(eqn=eqnIndex)
        algorithm
          eqn := BackendEquation.get(system.orderedEqs, eqnIndex);
          (_, hasHomotopy) := BackendEquation.traverseExpsOfEquation(eqn, BackendDAEUtil.containsHomotopyCall, false);
          if hasHomotopy then
            homotopyLoopEnd := compIndex;
            if (homotopyLoopBeginning == 0) then
              homotopyLoopBeginning := compIndex;
            end if;
          end if;
        then();

      case BackendDAE.EQUATIONSYSTEM(eqns=eqnIndexes)
        algorithm
          if (homotopyLoopBeginning == 0) then
            eqnLst := BackendEquation.getList(eqnIndexes, system.orderedEqs);
            (_, hasHomotopy) := BackendEquation.traverseExpsOfEquationList(eqnLst, BackendDAEUtil.containsHomotopyCall, false);

            if hasHomotopy then
              homotopyLoopBeginning := compIndex;
              homotopyLoopEnd := compIndex;
            end if;
          else
            homotopyLoopEnd := compIndex;
          end if;
        then();

      case BackendDAE.SINGLEARRAY(eqn=eqnIndex)
        algorithm
          eqn := BackendEquation.get(system.orderedEqs, eqnIndex);
          (_, hasHomotopy) := BackendEquation.traverseExpsOfEquation(eqn, BackendDAEUtil.containsHomotopyCall, false);

          if hasHomotopy then
            homotopyLoopEnd := compIndex;
            if (homotopyLoopBeginning == 0) then
              homotopyLoopBeginning := compIndex;
            end if;
          end if;
        then();

      case BackendDAE.SINGLEALGORITHM(eqn=eqnIndex)
        algorithm
          eqn := BackendEquation.get(system.orderedEqs, eqnIndex);
          (_, hasHomotopy) := BackendEquation.traverseExpsOfEquation(eqn, BackendDAEUtil.containsHomotopyCall, false);

          if hasHomotopy then
            homotopyLoopEnd := compIndex;
            if (homotopyLoopBeginning == 0) then
              homotopyLoopBeginning := compIndex;
            end if;
          end if;
        then();

      case BackendDAE.SINGLECOMPLEXEQUATION(eqn=eqnIndex)
        algorithm
          eqn := BackendEquation.get(system.orderedEqs, eqnIndex);
          (_, hasHomotopy) := BackendEquation.traverseExpsOfEquation(eqn, BackendDAEUtil.containsHomotopyCall, false);

          if hasHomotopy then
            homotopyLoopEnd := compIndex;
            if (homotopyLoopBeginning == 0) then
              homotopyLoopBeginning := compIndex;
            end if;
          end if;
        then();

      case BackendDAE.SINGLEWHENEQUATION(eqn=eqnIndex)
        algorithm
          eqn := BackendEquation.get(system.orderedEqs, eqnIndex);
          (_, hasHomotopy) := BackendEquation.traverseExpsOfEquation(eqn, BackendDAEUtil.containsHomotopyCall, false);

          if hasHomotopy then
            homotopyLoopEnd := compIndex;
            if (homotopyLoopBeginning == 0) then
              homotopyLoopBeginning := compIndex;
            end if;
          end if;
        then();

      case BackendDAE.SINGLEIFEQUATION(eqn=eqnIndex)
        algorithm
          eqn := BackendEquation.get(system.orderedEqs, eqnIndex);
          (_, hasHomotopy) := BackendEquation.traverseExpsOfEquation(eqn, BackendDAEUtil.containsHomotopyCall, false);

          if hasHomotopy then
            homotopyLoopEnd := compIndex;
            if (homotopyLoopBeginning == 0) then
              homotopyLoopBeginning := compIndex;
            end if;
          end if;
        then();

      case BackendDAE.TORNSYSTEM(strictTearingSet=BackendDAE.TEARINGSET(residualequations=resEqnIndexes, innerEquations=innerEquations))
        algorithm
          if (homotopyLoopBeginning == 0) then
            eqnLst := BackendEquation.getList(resEqnIndexes, system.orderedEqs);
            (_, hasHomotopy) := BackendEquation.traverseExpsOfEquationList(eqnLst, BackendDAEUtil.containsHomotopyCall, false);

            if not hasHomotopy then
              (innerEqnIndexes,_,_) := List.map_3(innerEquations, BackendDAEUtil.getEqnAndVarsFromInnerEquation);
              eqnLst := BackendEquation.getList(innerEqnIndexes, system.orderedEqs);
              (_, hasHomotopy) := BackendEquation.traverseExpsOfEquationList(eqnLst, BackendDAEUtil.containsHomotopyCall, false);
            end if;

            if hasHomotopy then
              homotopyLoopBeginning := compIndex;
              homotopyLoopEnd := compIndex;
            end if;
          else
            homotopyLoopEnd := compIndex;
          end if;
        then();
    end match;
  end for;

  if homotopyLoopBeginning > 0 then
    // Add homotopy lambda to system
    lambda := BackendDAE.VAR(ComponentReferenceBasics.makeCrefIdent(BackendDAE.homotopyLambda, DAE.T_REAL_DEFAULT, {}), BackendDAE.VARIABLE(), DAE.BIDIR(), DAE.NON_PARALLEL(), DAE.T_REAL_DEFAULT, NONE(), NONE(), {}, DAE.emptyElementSource, NONE(), NONE(), NONE(), NONE(), DAE.NON_CONNECTOR(), DAE.NOT_INNER_OUTER(), true, false, false);
    system.orderedVars := BackendVariable.addVar(lambda, system.orderedVars);
    lambdaIdx := BackendVariable.varsSize(system.orderedVars);

    (preHomotopyComponents, homotopyComponents, postHomotopyComponents) := getHomotopyComponents(List.intRange(nComps), comps, homotopyLoopBeginning, homotopyLoopEnd);

    homotopyComponent := createOneHomotopyComponent(homotopyComponents, system, lambdaIdx);

    comps := homotopyComponent::postHomotopyComponents;
    comps := listAppend(preHomotopyComponents, comps);
  end if;
end traverseStrongComponentsForHomotopyLoop;


protected function getHomotopyComponents " divides the components into pre-homotopy, homotopy and post-homotopy parts
  author: ptaeuber 2017"
  input list<Integer> componentIndexes;
  input BackendDAE.StrongComponents components;
  input Integer homotopyLoopBeginning;
  input Integer homotopyLoopEnd;
  input output BackendDAE.StrongComponents outPreHomotopyComponents = {};
  input output BackendDAE.StrongComponents outHomotopyComponents = {};
  input output BackendDAE.StrongComponents outPostHomotopyComponents = {};
algorithm
  (outPreHomotopyComponents, outHomotopyComponents, outPostHomotopyComponents) := match(componentIndexes, components)
    local
      Integer i;
      list<Integer> indexes;
      BackendDAE.StrongComponent comp;
      BackendDAE.StrongComponents comps;

    case(i::{}, comp::{})
      algorithm
        if intLt(i, homotopyLoopBeginning) then
          outPreHomotopyComponents := comp::outPreHomotopyComponents;
        elseif intGt(i, homotopyLoopEnd) then
          outPostHomotopyComponents := comp::outPostHomotopyComponents;
        else
          outHomotopyComponents := comp::outHomotopyComponents;
        end if;
      then (listReverse(outPreHomotopyComponents), listReverse(outHomotopyComponents), listReverse(outPostHomotopyComponents));

    case(i::indexes, comp::comps)
      algorithm
        if intLt(i, homotopyLoopBeginning) then
          outPreHomotopyComponents := comp::outPreHomotopyComponents;
        elseif intGt(i, homotopyLoopEnd) then
          outPostHomotopyComponents := comp::outPostHomotopyComponents;
        else
          outHomotopyComponents := comp::outHomotopyComponents;
        end if;
      then getHomotopyComponents(indexes, comps, homotopyLoopBeginning, homotopyLoopEnd, outPreHomotopyComponents, outHomotopyComponents, outPostHomotopyComponents);
  end match;
end getHomotopyComponents;

protected function createOneHomotopyComponent " creates one BackendDAE.TORNSYSTEM out of all homotopy components
  author: ptaeuber 2017"
  input BackendDAE.StrongComponents homotopyComponents;
  input BackendDAE.EqSystem inSystem;
  input Integer lambdaIdx;
  output BackendDAE.StrongComponent outHomotopyComponent;
protected
  BackendDAE.InnerEquations newInnerEquations = {};
  list<Integer> newResEquations = {};
  list<Integer> newIterationVars = {};
  Boolean isMixed = false;
algorithm
  for comp in homotopyComponents loop
    (newInnerEquations, newResEquations, newIterationVars) := match comp
      local
        Integer eqnIndex, varIndex;
        list<Integer> eqnIndexes, varIndexes, resEqnIndexes, tVarIndexes;
        BackendDAE.InnerEquations innerEquations;
        BackendDAE.InnerEquation newInnerEquation;
        Boolean mixedSystem;

      case BackendDAE.SINGLEEQUATION(eqn=eqnIndex, var=varIndex)
        algorithm
          newInnerEquation := BackendDAE.INNEREQUATION(eqn=eqnIndex, vars={varIndex});
        then (newInnerEquation::newInnerEquations, newResEquations, newIterationVars);

      case BackendDAE.EQUATIONSYSTEM(eqns=eqnIndexes, vars=varIndexes, mixedSystem=mixedSystem)
        algorithm
          if mixedSystem then
            isMixed := true;
          end if;
        then (newInnerEquations, listAppend(newResEquations, eqnIndexes), listAppend(newIterationVars, varIndexes));

      case BackendDAE.SINGLEARRAY(eqn=eqnIndex, vars=varIndexes)
        algorithm
          newInnerEquation := BackendDAE.INNEREQUATION(eqn=eqnIndex, vars=varIndexes);
        then (newInnerEquation::newInnerEquations, newResEquations, newIterationVars);

      case BackendDAE.SINGLEALGORITHM(eqn=eqnIndex, vars=varIndexes)
        algorithm
          newInnerEquation := BackendDAE.INNEREQUATION(eqn=eqnIndex, vars=varIndexes);
        then (newInnerEquation::newInnerEquations, newResEquations, newIterationVars);

      case BackendDAE.SINGLECOMPLEXEQUATION(eqn=eqnIndex, vars=varIndexes)
        algorithm
          newInnerEquation := BackendDAE.INNEREQUATION(eqn=eqnIndex, vars=varIndexes);
        then (newInnerEquation::newInnerEquations, newResEquations, newIterationVars);

      case BackendDAE.SINGLEWHENEQUATION(eqn=eqnIndex, vars=varIndexes)
        algorithm
          newInnerEquation := BackendDAE.INNEREQUATION(eqn=eqnIndex, vars=varIndexes);
        then (newInnerEquation::newInnerEquations, newResEquations, newIterationVars);

      case BackendDAE.SINGLEIFEQUATION(eqn=eqnIndex, vars=varIndexes)
        algorithm
          newInnerEquation := BackendDAE.INNEREQUATION(eqn=eqnIndex, vars=varIndexes);
        then (newInnerEquation::newInnerEquations, newResEquations, newIterationVars);

      case BackendDAE.TORNSYSTEM(strictTearingSet=BackendDAE.TEARINGSET(residualequations=resEqnIndexes, tearingvars=tVarIndexes, innerEquations=innerEquations), mixedSystem=mixedSystem)
        algorithm
          if mixedSystem then
            isMixed := true;
          end if;
          for innerEquation in innerEquations loop
            newInnerEquations := innerEquation::newInnerEquations;
          end for;
        then (newInnerEquations, listAppend(newResEquations, resEqnIndexes), listAppend(newIterationVars, tVarIndexes));
    end match;
  end for;

  outHomotopyComponent := BackendDAE.TORNSYSTEM(BackendDAE.TEARINGSET(listAppend(newIterationVars,{lambdaIdx}), newResEquations, listReverse(newInnerEquations), BackendDAE.EMPTY_JACOBIAN()), NONE(), false, isMixed);
end createOneHomotopyComponent;

protected function traverseStrongComponentsAddLambda " traverses all the strong components and adds lambda as the last variable if the system contains homotopy
  author: ptaeuber 2017"
  input output BackendDAE.StrongComponents comps;
  input output BackendDAE.EqSystem system;
protected
  BackendDAE.StrongComponents newComps={};
  BackendDAE.Var lambda;
  Integer lambdaIdx;
  Boolean hasAnyHomotopy = false;
algorithm
  lambdaIdx := BackendVariable.varsSize(system.orderedVars) + 1;

  for comp in comps loop
    comp := match comp
      local
        list<Integer> eqnIndexes, varIndexes, resEqnIndexes, tVarIndexes, innerEqnIndexes;
        Option<BackendDAE.TearingSet> casualTearingSet;
        BackendDAE.InnerEquations innerEquations;
        BackendDAE.Jacobian jac;
        BackendDAE.JacobianType jacType;
        list<BackendDAE.Equation> eqnLst;
        Boolean linear, mixedSystem, hasHomotopy;

      case BackendDAE.EQUATIONSYSTEM(eqns=eqnIndexes, vars=varIndexes, jac=jac, jacType=jacType, mixedSystem=mixedSystem)
        algorithm
          eqnLst := BackendEquation.getList(eqnIndexes, system.orderedEqs);
          (_, hasHomotopy) := BackendEquation.traverseExpsOfEquationList(eqnLst, BackendDAEUtil.containsHomotopyCall, false);

          if hasHomotopy then
            hasAnyHomotopy := true;
            // Add lambda in front of the list, list seems to be reversed later for EQUATIONSYSTEM
            comp := BackendDAE.EQUATIONSYSTEM(eqnIndexes, lambdaIdx::varIndexes, jac, jacType, mixedSystem);
          end if;
        then comp;

      case BackendDAE.TORNSYSTEM(strictTearingSet=BackendDAE.TEARINGSET(residualequations=resEqnIndexes, tearingvars=tVarIndexes, innerEquations=innerEquations, jac=jac), casualTearingSet=casualTearingSet, linear=linear, mixedSystem=mixedSystem)
        algorithm
          eqnLst := BackendEquation.getList(resEqnIndexes, system.orderedEqs);
          (_, hasHomotopy) := BackendEquation.traverseExpsOfEquationList(eqnLst, BackendDAEUtil.containsHomotopyCall, false);

          if not hasHomotopy then
            (innerEqnIndexes,_,_) := List.map_3(innerEquations, BackendDAEUtil.getEqnAndVarsFromInnerEquation);
            eqnLst := BackendEquation.getList(innerEqnIndexes, system.orderedEqs);
            (_, hasHomotopy) := BackendEquation.traverseExpsOfEquationList(eqnLst, BackendDAEUtil.containsHomotopyCall, false);
          end if;

          if hasHomotopy then
            hasAnyHomotopy := true;
            comp := BackendDAE.TORNSYSTEM(BackendDAE.TEARINGSET(listAppend(tVarIndexes, {lambdaIdx}), resEqnIndexes, innerEquations, jac), casualTearingSet, linear, mixedSystem);
          end if;
        then comp;
      else comp;
    end match;
    newComps := comp::newComps;
  end for;

  if hasAnyHomotopy then
    // Add homotopy lambda to system
    lambda := BackendDAE.VAR(ComponentReferenceBasics.makeCrefIdent(BackendDAE.homotopyLambda, DAE.T_REAL_DEFAULT, {}), BackendDAE.VARIABLE(), DAE.BIDIR(), DAE.NON_PARALLEL(), DAE.T_REAL_DEFAULT, NONE(), NONE(), {}, DAE.emptyElementSource, NONE(), NONE(), NONE(), NONE(), DAE.NON_CONNECTOR(), DAE.NOT_INNER_OUTER(), true, false, false);
    system.orderedVars := BackendVariable.addVar(lambda, system.orderedVars);
  end if;
  comps := listReverse(newComps);
end traverseStrongComponentsAddLambda;

// =============================================================================
// normal inline functions stuff
//
// =============================================================================
public function normalInlineFunction
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
algorithm
  if Flags.getConfigEnum(Flags.INLINE_METHOD) == 1 then
    outDAE := BackendInline.inlineCalls({DAE.NORM_INLINE()}, inDAE);
  else
    outDAE := inlineCallsBDAE({DAE.NORM_INLINE()}, inDAE);
  end if;
end normalInlineFunction;

protected function inlineCallsBDAE
"searches for calls where the inline flag is true, and inlines them"
  input list<DAE.InlineType> inITLst;
  input BackendDAE.BackendDAE inBackendDAE;
  output BackendDAE.BackendDAE outBackendDAE;
protected
  Inline.Functiontuple tpl;
  BackendDAE.EqSystems eqs;
  BackendDAE.Shared shared;
algorithm
  try

    if Flags.isSet(Flags.DUMPBACKENDINLINE) then
      if Flags.getConfigEnum(Flags.INLINE_METHOD) == 1 then
        print("\n############ BackendInline Method: replace ############");
      elseif Flags.getConfigEnum(Flags.INLINE_METHOD) == 2 then
        print("\n############ BackendInline Method: append ############");
      end if;
    end if;

    shared := inBackendDAE.shared;
    eqs := inBackendDAE.eqs;
    tpl := (SOME(shared.functionTree), inITLst);
    if Flags.getConfigEnum(Flags.INLINE_METHOD) == 1 then
      eqs := List.map1(eqs, BackendInline.inlineEquationSystem, tpl);
    elseif Flags.getConfigEnum(Flags.INLINE_METHOD) == 2 then
      eqs := List.map2(eqs, inlineEquationSystemAppend, tpl, shared);
    end if;
    if Flags.isSet(Flags.DUMPBACKENDINLINE) then
      BackendDump.dumpEqSystems(eqs, "Result DAE after Inline.");
    end if;
    // TODO: use new BackendInline also for other parts
    shared.globalKnownVars := BackendInline.inlineVariables(shared.globalKnownVars, tpl);
    shared.externalObjects := BackendInline.inlineVariables(shared.externalObjects, tpl);
    shared.initialEqs := BackendInline.inlineEquationArray(shared.initialEqs, tpl);
    shared.removedEqs := BackendInline.inlineEquationArray(shared.removedEqs, tpl);

    outBackendDAE := BackendDAE.DAE(eqs, shared);
  else
    if Flags.isSet(Flags.FAILTRACE) then
        Debug.traceln("inlineCallsBDAE failed");
    end if;
    fail();
  end try;

  // fix "tuple = tuple" expression after inline functions
  outBackendDAE := BackendDAEOptimize.simplifyComplexFunction1(outBackendDAE, false);
end inlineCallsBDAE;

protected function inlineEquationSystemAppend
  input BackendDAE.EqSystem eqs;
  input Inline.Functiontuple tpl;
  input BackendDAE.Shared ishared;
  output BackendDAE.EqSystem oeqs = eqs;
protected
  BackendDAE.Shared shared = ishared;
  BackendDAE.EqSystem new;
  Boolean inlined=true;
  BackendDAE.EquationArray eqnsArray;
algorithm
  //inlineVariables(oeqs.orderedVars, tpl);
  (eqnsArray, new, inlined, shared) := inlineEquationArrayAppend(oeqs.orderedEqs, tpl, shared);
  //inlineEquationArray(oeqs.removedEqs, tpl);
  if inlined then
    oeqs.orderedEqs := eqnsArray;
    new := inlineEquationSystemAppend(new, tpl, shared);
    oeqs := BackendDAEUtil.mergeEqSystems(new, oeqs);
  end if;
end inlineEquationSystemAppend;

protected function inlineEquationArrayAppend "
function: inlineEquationArray
  inlines function calls in an equation array"
  input BackendDAE.EquationArray inEquationArray;
  input Inline.Functiontuple fns;
  input BackendDAE.Shared iShared;
  output BackendDAE.EquationArray outEquationArray = inEquationArray;
  output BackendDAE.EqSystem outEqs;
  output Boolean oInlined;
  output BackendDAE.Shared shared = iShared;
algorithm
  try
    (outEqs, oInlined, shared) := inlineEquationOptArrayAppend(outEquationArray, fns, shared);
 else
   oInlined := false;
   outEqs := BackendDAEUtil.createEqSystem( BackendVariable.listVar({}), BackendEquation.listEquation({}));
   if Flags.isSet(Flags.FAILTRACE) then
      Debug.trace("inlineEquationArrayAppend failed\n");
   end if;
 end try;

end inlineEquationArrayAppend;

protected function inlineEquationOptArrayAppend
"functio: inlineEquationrOptArray
  inlines calls in a equation option"
  input BackendDAE.EquationArray inEqnArray;
  input Inline.Functiontuple fns;
  input BackendDAE.Shared iShared;
  output BackendDAE.EqSystem outEqs;
  output Boolean oInlined = false;
  output BackendDAE.Shared shared = iShared;
protected
  BackendDAE.Equation eqn;
  Boolean inlined;
  BackendDAE.EqSystem tmpEqs;
algorithm
  outEqs := BackendDAEUtil.createEqSystem(BackendVariable.listVar({}), BackendEquation.listEquation({}));
  for i in 1:ExpandableArray.getLastUsedIndex(inEqnArray) loop
    if ExpandableArray.occupied(i, inEqnArray) then
      (eqn, tmpEqs, inlined, shared) := BackendInline.inlineEqAppend_debug(ExpandableArray.get(i, inEqnArray), fns, shared);
      if inlined then
        outEqs := BackendDAEUtil.mergeEqSystems(tmpEqs, outEqs);
        ExpandableArray.update(i, eqn, inEqnArray);
        oInlined := true;
      end if;
    end if;
  end for;
end inlineEquationOptArrayAppend;

public function evalFunctions "backend optmization module to evaluate functions completely or partially.
partial constant outputs are added as extra equations. Therefore removeSimpleEquations is necessary afterwards
author:Waurich TUD 2014-04"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  Boolean changed;
  BackendDAE.EqSystems eqSysts;
  BackendDAE.Shared shared;
algorithm
  try
    BackendDAE.DAE(eqs=eqSysts, shared=shared) := inDAE;
    (eqSysts, (shared, _, changed, _)) := List.mapFold(eqSysts, evalFunctions_main, (shared, 1, false, {}));

    if changed then
      outDAE := updateVarKinds(RemoveSimpleEquations.fastAcausal(BackendDAE.DAE(eqSysts, shared)));
    else
      outDAE := inDAE;
    end if;
  else
    outDAE := inDAE;
  end try;
end evalFunctions;

protected function evalFunctions_main "traverses the eqSystems for function calls and tries to evaluate them"
  input BackendDAE.EqSystem eqSysIn;
  input tuple<BackendDAE.Shared,Integer,Boolean, list<EvaluateFunctions.CallSignature>> tplIn;
  output BackendDAE.EqSystem eqSysOut;
  output tuple<BackendDAE.Shared,Integer,Boolean, list<EvaluateFunctions.CallSignature>> tplOut;
protected
  Boolean changed;
  Integer sysIdx;
  BackendDAE.Shared sharedIn, shared;
  BackendDAE.EquationArray eqs;
  list<BackendDAE.Equation> eqLst, addEqs;
  list<EvaluateFunctions.CallSignature> callSign;
  Integer recursion_limit;
algorithm
  (sharedIn,sysIdx,changed,callSign) := tplIn;
  BackendDAE.EQSYSTEM(orderedEqs=eqs) := eqSysIn;
  eqLst := BackendEquation.equationList(eqs);

  //traverse the eqSystem for function calls
  recursion_limit := Flags.getConfigInt(Flags.EVAL_RECURSION_LIMIT);
  (eqLst, shared, addEqs, _, changed, callSign) := List.mapFold5(eqLst, function evalFunctions_findFuncs(recursionLimit = recursion_limit), sharedIn, {}, 1, changed, callSign);
  eqs := BackendEquation.listEquation(listAppend(eqLst, addEqs));
  eqSysOut := BackendDAEUtil.setEqSystEqs(eqSysIn, eqs);

  tplOut := (shared, sysIdx+1, changed, callSign);
end evalFunctions_main;

protected function evalFunctions_findFuncs "traverses the lhs and rhs exps of an equation and tries to evaluate function calls "
  input output BackendDAE.Equation eqIn;
  input output BackendDAE.Shared shared;
  input output list<BackendDAE.Equation> addEqs;
  input output Integer idx;
  input output Boolean changed;
  input output list<EvaluateFunctions.CallSignature> callSign;
  input Integer recursionLimit;
algorithm
  eqIn := matchcontinue eqIn
    local
      Boolean b1,b2, changed1;
      BackendDAE.Equation eq;
      BackendDAE.EquationAttributes attr;
      DAE.Exp exp1,exp2,lhsExp = DAE.ICONST(0),rhsExp = DAE.ICONST(0);
      DAE.ElementSource source;
      AvlTreePathFunction.Tree funcs;
      list<BackendDAE.Equation> addEqs1, addEqs2;
    case BackendDAE.EQUATION(exp=exp1, scalar=exp2,source=source,attr=attr)
      algorithm
        b1 := Expression.containFunctioncall(exp1);
        b2 := Expression.containFunctioncall(exp2);
        true := b1 or b2;
        funcs := BackendDAEUtil.getFunctions(shared);

        if b1 then
          (rhsExp, lhsExp, addEqs1, funcs, idx, changed1, callSign) :=
            EvaluateFunctions.evaluateConstantFunction(exp1, exp2, funcs, idx, callSign, recursionLimit);
          changed := changed or changed1;
          addEqs := listAppend(addEqs1, addEqs);
        end if;

        if b2 then
          (rhsExp, lhsExp, addEqs2, funcs, idx, changed1, callSign) :=
            EvaluateFunctions.evaluateConstantFunction(exp2, exp1, funcs, idx, callSign, recursionLimit);
          changed := changed or changed1;
          addEqs := listAppend(addEqs2, addEqs);
        end if;

        eq := BackendEquation.generateEquation(lhsExp,rhsExp,source,attr);
        //if changed then print("FROM EQ "+BackendDump.equationString(eqIn)+"\n");print("GOT EQ "+BackendDump.equationString(eq)+"\n"); end if;
        idx := idx+1;
      then
        eq;
    case BackendDAE.ARRAY_EQUATION()
      algorithm
        if Flags.isSet(Flags.EVAL_FUNC_DUMP) then
          print("this is an array equation. update evalFunctions_findFuncs\n");
        end if;
      then
        eqIn;
    case BackendDAE.COMPLEX_EQUATION(left=exp1, right=exp2, source=source, attr=attr)
      algorithm
        b1 := Expression.containFunctioncall(exp1);
        b2 := Expression.containFunctioncall(exp2);
        true := b1 or b2;
        funcs := BackendDAEUtil.getFunctions(shared);

        if b1 then
          (rhsExp, lhsExp, addEqs1, funcs, idx, changed1, callSign) :=
            EvaluateFunctions.evaluateConstantFunction(exp1, exp2, funcs, idx, callSign, recursionLimit);
          changed := changed or changed1;
          addEqs := listAppend(addEqs1, addEqs);
        end if;

        if b2 then
          (rhsExp, lhsExp, addEqs1, funcs, idx, changed1, callSign) :=
            EvaluateFunctions.evaluateConstantFunction(exp2, exp1, funcs, idx, callSign, recursionLimit);
          changed := changed or changed1;
          addEqs := listAppend(addEqs1, addEqs);
        end if;

        shared := BackendDAEUtil.setSharedFunctionTree(shared, funcs);
        eq := BackendEquation.generateEquation(lhsExp,rhsExp,source,attr);
        //since tuple=tuple is not supported, these equations are converted into a list of simple equations
        (eq,addEqs) := convertTupleEquations(eq,addEqs);
        //if changed then print("FROM EQ "+BackendDump.equationString(eqIn)+"\n");print("GOT EQ "+BackendDump.equationString(eq)+"\n"); end if;
        idx := idx+1;
      then
        eq;

    else eqIn;
  end matchcontinue;
end evalFunctions_findFuncs;

protected function updateVarKinds "if there is a variable declared as a state that is not longer present inside a der-call or selected as a state, change the status to VARIABLE
author:Waurich TUD 2014-04"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  BackendDAE.EqSystems systs;
  BackendDAE.Shared shared;
algorithm
  BackendDAE.DAE(eqs=systs,shared=shared) := inDAE;
  systs := List.map1(systs,updateVarKinds_eqSys,shared);
  outDAE := BackendDAE.DAE(systs,shared);
end updateVarKinds;

protected function updateVarKinds_eqSys "author:Waurich TUD 2014-04"
  input BackendDAE.EqSystem sysIn;
  input BackendDAE.Shared shared;
  output BackendDAE.EqSystem sysOut;
protected
  BackendDAE.Variables vars;
  list<BackendDAE.Var> states,varLst,ssVarLst;
  BackendDAE.EquationArray eqs, initEqs;
  list<DAE.ComponentRef> derVars,ssVars,derVarsInit;

algorithm
  BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqs) := sysIn;
  varLst := BackendVariable.varList(vars);
  initEqs := BackendEquation.getInitialEqnsFromShared(shared);
  states := List.filterOnTrue(varLst, BackendVariable.isStateorStateDerVar);
  (_, derVarsInit) := BackendDAEUtil.traverseBackendDAEExpsEqns(initEqs, Expression.traverseSubexpressionsHelper, (findDerVarCrefs, {}));
  (_, derVars) := BackendDAEUtil.traverseBackendDAEExpsEqns(eqs, Expression.traverseSubexpressionsHelper, (findDerVarCrefs, derVarsInit));
    //print("derVars\n"+stringDelimitList(List.map(derVars,ComponentReferenceBasics.printComponentRefStr),"\n")+"\n\n");
  ssVarLst := List.filterOnTrue(varLst, varSSisPreferOrHigher);
  ssVars := List.map(ssVarLst,BackendVariable.varCref);
    //print("ssVars\n"+stringDelimitList(List.map(ssVars,ComponentReferenceBasics.printComponentRefStr),"\n")+"\n\n");
  derVars := List.unique(listAppend(derVars, ssVars));
  (vars, _) := BackendVariable.traverseBackendDAEVarsWithUpdate(vars, setVarKindForStates, derVars);
  sysOut := BackendDAEUtil.setEqSystVars(sysIn, vars);
end updateVarKinds_eqSys;

protected function varSSisPreferOrHigher "outputs true if the stateSelect attribute is prefer or always
author:Waurich TUD 2014-04"
  input BackendDAE.Var varIn;
  output Boolean ssOut;
protected
  Integer i;
  DAE.StateSelect ss;
algorithm
  ss := BackendVariable.varStateSelect(varIn);
  i := BackendVariable.stateSelectToInteger(ss);
  ssOut := intGe(i,2);
end varSSisPreferOrHigher;

protected function setVarKindForStates "if a state var is a memeber of the list of state-crefs, it remains a state. otherwise it will be changed to VarKind.Variable
waurich TUD 2014-04"
  input BackendDAE.Var inVar;
  input list<DAE.ComponentRef> inCrefs;
  output BackendDAE.Var outVar;
  output list<DAE.ComponentRef> outCrefs;
algorithm
  (outVar,outCrefs) := matchcontinue (inVar,inCrefs)
    local
      Boolean isState;
      DAE.ComponentRef cr1;
      BackendDAE.Var varOld,varNew;
      list<DAE.ComponentRef> derVars;
    case (varOld as BackendDAE.VAR(varName=cr1,varKind=BackendDAE.STATE()),derVars)
      algorithm
        isState := List.isMemberOnTrue(cr1,derVars,ComponentReferenceBasics.crefEqual);
        varNew := if not isState then BackendVariable.setVarKind(varOld,BackendDAE.VARIABLE()) else varOld;
      then (varNew,derVars);
    else (inVar,inCrefs);
  end matchcontinue;
end setVarKindForStates;

protected function findDerVarCrefs "traverses all the sub expressions and searches for der(var)"
  input output DAE.Exp exp;
  input list<DAE.ComponentRef> inCrefs;
  output list<DAE.ComponentRef> outCrefs;
algorithm
  outCrefs := match exp
    local
      DAE.ComponentRef cr;
    case DAE.CALL(path = Absyn.IDENT(name = "der"), expLst = {DAE.CREF(componentRef = cr)})
      then cr :: inCrefs;
    else inCrefs;
  end match;
end findDerVarCrefs;

protected function convertTupleEquations "author:Waurich TUD 2014-04
  converts an equation tupleExp=tupleExp to several simple equations of exp=const"
  input BackendDAE.Equation eqIn;
  input list<BackendDAE.Equation> addEqsIn;
  output BackendDAE.Equation eqOut;
  output list<BackendDAE.Equation> addEqsOut;
algorithm
  (eqOut, addEqsOut) := match eqIn
    local
      list<DAE.Exp> lhs, rhs;
      BackendDAE.Equation eq;
      list<BackendDAE.Equation> eqs;

    case BackendDAE.COMPLEX_EQUATION(left = DAE.TUPLE(lhs), right = DAE.TUPLE(rhs))
      algorithm
        lhs := List.mapFlat(lhs, Expression.getComplexContents);
        rhs := List.mapFlat(rhs, Expression.getComplexContents);
        eq :: eqs := list(makeBackendEquation(lh, rh) threaded for lh in lhs, rh in rhs);
      then
        (eq, listAppend(eqs, addEqsIn));

    else (eqIn, addEqsIn);
  end match;
end convertTupleEquations;

protected function makeBackendEquation "author:Waurich TUD 2014-04
  builds a backendEquation for the lhs-exp and rhs-exp"
  input DAE.Exp ls;
  input DAE.Exp rs;
  output BackendDAE.Equation eq;
algorithm
  eq := BackendDAE.EQUATION(rs, ls, DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
end makeBackendEquation;

annotation(__OpenModelica_Interface="backend_opt");
end BackendDAEOptimize;

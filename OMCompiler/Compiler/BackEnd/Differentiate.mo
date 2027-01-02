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

encapsulated package Differentiate
" file:        Differentiate.mo
  package:     Differentiate
  description: Differentiation of equations from BackendDAE.BackendDAE


  This module is responsible for symbolic differentiation of equations and
  expressions.

  The symbolic differentiation is used in the Newton-Raphson method and in
  index reduction."

// public imports
public import Absyn;
public import BackendDAE;
public import DAE;
public import DAEUtil;
public import AvlTreePathFunction;

// protected imports
protected import AbsynUtil;
protected import Algorithm;
protected import Array;
protected import BackendDump;
protected import BackendDAECreate;
protected import BackendDAEUtil;
protected import BackendEquation;
protected import BackendUtil;
protected import BackendVariable;
protected import ClassInf;
protected import ComponentReference;
protected import ComponentReferenceBasics;
protected import DAEDump;
protected import Debug;
protected import ElementSource;
protected import Error;
protected import Ceval;
protected import Expression;
protected import ExpressionBasics;
protected import ExpressionSimplify;
protected import Flags;
protected import Inline;
protected import List;
protected import Pointer;
protected import MetaModelica.Dangerous.listReverseInPlace;
protected import SCode;
protected import StringUtil;
protected import TypesDump;
protected import Types;
protected import Util;
protected import SymbolicJacobianUtil.DAE_CJ;

constant Integer defaultMaxIter = 20;

// =============================================================================
// differentiation interfaces:
//  - createDifferentiatedCrefName
//  - createSeedCrefName
//  - differentiateEquation
//  - differentiateEquationTime
//  - differentiateExpCrefFullJacobian
//  - differentiateExpSolve
//  - differentiateExpTime
// =============================================================================

public function differentiateEquationTime
  "Differentiates an equation with respect to time.
  Returns NONE() if it was not possible to calculate a derivative."
  input BackendDAE.Equation inEquation;
  input BackendDAE.Variables inVariables;
  input BackendDAE.Shared inShared;
  output Option<BackendDAE.Equation> outEquation;
  output BackendDAE.Shared outShared = inShared;
protected
  BackendDAE.DifferentiateInputData diffData;
  BackendDAE.Equation eqn;
  BackendDAE.Variables knvars;
  DAE.ElementSource source;
  AvlTreePathFunction.Tree funcs;
algorithm
  try
    if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
      BackendDump.debugStrEqnStr("### differentiateEquationTime\n", inEquation, " w.r.t. time\n");
    end if;
    funcs := BackendDAEUtil.getFunctions(inShared);
    knvars := BackendDAEUtil.getGlobalKnownVarsFromShared(inShared);
    diffData := BackendDAE.emptyInputData;
    diffData.dependenentVars := SOME(inVariables);
    diffData.knownVars := SOME(knvars);
    diffData.allVars := SOME(inVariables);
    (eqn, funcs) := differentiateEquation(inEquation, DAE.crefTime, diffData, BackendDAE.DIFFERENTIATION_TIME(), funcs);
    outEquation := SOME(eqn);
    outShared := BackendDAEUtil.setSharedFunctionTree(inShared, funcs);
    if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
      BackendDump.debugStrEqnStr("### Result of differentiateEquationTime\n --> ", eqn, "\n");
    end if;
  else
    source := BackendEquation.equationSource(inEquation);
    Error.addSourceMessage(Error.INTERNAL_ERROR, {"\nDifferentiate.differentiateEquationTime failed for " + BackendDump.equationString(inEquation) + "\n\n"}, ElementSource.getElementSourceFileInfo(source));
    outEquation := NONE();
  end try;
end differentiateEquationTime;

public function differentiateExpTime
  "Differentiates an expression with respect to time."
  input DAE.Exp inExp;
  input BackendDAE.Variables inVariables;
  input BackendDAE.Shared inShared;
  output DAE.Exp outExp;
  output BackendDAE.Shared outShared;
protected
  DAE.Exp dexp;
  AvlTreePathFunction.Tree funcs;
  BackendDAE.DifferentiateInputData diffData;
  BackendDAE.Variables knvars;
algorithm
  try
    if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
      BackendDump.debugStrExpStr("### differentiateExpTime\n ", inExp, " w.r.t. time\n");
    end if;
    funcs := BackendDAEUtil.getFunctions(inShared);
    knvars := BackendDAEUtil.getGlobalKnownVarsFromShared(inShared);
    diffData := BackendDAE.emptyInputData;
    diffData.dependenentVars := SOME(inVariables);
    diffData.knownVars := SOME(knvars);
    (dexp, funcs) := differentiateExpShared(inExp, DAE.crefTime, diffData, BackendDAE.DIFFERENTIATION_TIME(), funcs, defaultMaxIter);
    (outExp, _) := ExpressionSimplify.simplify(dexp);
    outShared := BackendDAEUtil.setSharedFunctionTree(inShared, funcs);
    if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
      BackendDump.debugStrExpStr("### Result of differentiateExpTime\n --> ", outExp, "n");
    end if;
  else
    // expandDerOperator expects sometime that differentiate fails,
    // so the calling function need to take care of the error messages.
    // TODO: change that in expandDerOperator
    //Error.addSourceMessage(Error.INTERNAL_ERROR, {msg}, ElementSource.getElementSourceFileInfo(DAE.emptyElementSource));

    if Flags.isSet(Flags.FAILTRACE) then
      Error.addSourceMessage(Error.NON_EXISTING_DERIVATIVE, {ExpressionBasics.printExpStr(inExp), "time"}, sourceInfo());
    end if;
    fail();
  end try;
end differentiateExpTime;

public function differentiateExpSolve
  "Differentiates an expression with respect to inCref."
  input DAE.Exp inExp;
  input DAE.ComponentRef inCref;
  input Option<AvlTreePathFunction.Tree> functions;
  output DAE.Exp outExp;
protected
  list<DAE.Exp> fac = Expression.factors(inExp);
  DAE.Exp dexp;
  AvlTreePathFunction.Tree fun;
algorithm
  ({}, _) := List.split1OnTrue(fac, Expression.expHasCrefInIf, inCref); // check if differentiateExpSolve is allowed

  try
    fun := match functions
      local
        AvlTreePathFunction.Tree fun_;
      case SOME(fun_) then fun_;
      else AvlTreePathFunction.Tree.EMPTY();
    end match;

    if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
      BackendDump.debugStrExpStrCrefStr("### differentiateExpSolve\n ", inExp, " w.r.t. ", inCref, "\n");
    end if;
    (dexp, _) := differentiateExp(inExp, inCref, BackendDAE.emptyInputData, BackendDAE.SIMPLE_DIFFERENTIATION(), fun, defaultMaxIter);
    (outExp, _) := ExpressionSimplify.simplify(dexp);
    if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
      BackendDump.debugStrExpStr("### Result of differentiateExpSolve\n --> ", outExp, "\n");
    end if;
  else
    if Flags.isSet(Flags.FAILTRACE) then
      Error.addSourceMessage(Error.NON_EXISTING_DERIVATIVE, {ExpressionBasics.printExpStr(inExp), ComponentReference.crefStr(inCref)}, sourceInfo());
    end if;
    fail();
  end try;
end differentiateExpSolve;


public function differentiateExpCrefFullJacobian
  "Differentiates an expression inExp with respect to inCref."
  input DAE.Exp inExp;
  input DAE.ComponentRef inCref;
  input BackendDAE.Variables inVariables;
  input BackendDAE.Shared inShared;
  output DAE.Exp outExp;
  output BackendDAE.Shared outShared;
protected
  DAE.Exp dexp;
  AvlTreePathFunction.Tree funcs;
  BackendDAE.DifferentiateInputData diffData;
  BackendDAE.Variables knvars;
algorithm
  try
    funcs := BackendDAEUtil.getFunctions(inShared);
    knvars := BackendDAEUtil.getGlobalKnownVarsFromShared(inShared);
    diffData := BackendDAE.emptyInputData;
    diffData.dependenentVars := SOME(inVariables);
    diffData.knownVars := SOME(knvars);
    (dexp, funcs) := differentiateExp(inExp, inCref, diffData, BackendDAE.DIFF_FULL_JACOBIAN(), funcs, defaultMaxIter);
    (outExp,_) := ExpressionSimplify.simplify(dexp);
    outShared := BackendDAEUtil.setSharedFunctionTree(inShared, funcs);
  else
    // expandDerOperator expects sometimes that differentiate fails,
    // so the calling function need to take care of the error messages.
    // TODO: change that in expandDerOperator
    //Error.addSourceMessage(Error.INTERNAL_ERROR, {msg}, ElementSource.getElementSourceFileInfo(DAE.emptyElementSource));

    if Flags.isSet(Flags.FAILTRACE) then
      Error.addSourceMessage(Error.NON_EXISTING_DERIVATIVE, {ExpressionBasics.printExpStr(inExp), ComponentReference.crefStr(inCref)}, sourceInfo());
    end if;
    fail();
  end try;
end differentiateExpCrefFullJacobian;


// =============================================================================
// further interface functions to differentiation
//  - differentiateEquation
//  - differentiateBackendDAE
//
// =============================================================================


public function differentiateEquation
  "Differentiates an equation with respect to a cref."
  input BackendDAE.Equation inEquation;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  output BackendDAE.Equation outEquation;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  try
    (outEquation, outFunctionTree) := differentiateEquationFragile(inEquation, inDiffwrtCref, inInputData, inDiffType, inFunctionTree);
  else
    Error.addSourceMessage(Error.NON_EXISTING_DERIVATIVE, {BackendDump.equationString(inEquation), ComponentReference.crefStr(inDiffwrtCref)}, sourceInfo());
    fail();
  end try;
end differentiateEquation;

public function differentiateEquationFragile
  "author: kabdelhak 2019-09
  Differentiates an equation with respect to a cref, fails if it can't be differentiated."
  input BackendDAE.Equation inEquation;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  output BackendDAE.Equation outEquation;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  // Debug dump
  if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
    BackendDump.debugStrEqnStr("### differentiateEquation\n ", inEquation, " w.r.t. " + ComponentReference.crefStr(inDiffwrtCref) + "\n");
  end if;
  (outEquation, outFunctionTree) := match inEquation
    local
      DAE.Exp e1_1, e2_1, e1, e2;
      DAE.ComponentRef cref;
      DAE.ElementSource source;
      Integer size;
      Option<Integer> recordSize;
      list<DAE.Exp> expExpLst;
      list<Integer> dimSize;
      DAE.SymbolicOperation op1, op2;
      AvlTreePathFunction.Tree funcs;
      DAE.Algorithm alg;
      list<BackendDAE.Equation> eqns;
      list<list<BackendDAE.Equation>> eqnslst;
      list<DAE.Statement> statementLst;
      DAE.Expand expand;
      BackendDAE.WhenEquation whenEqn;
      BackendDAE.EquationAttributes eqAttr;

    // equations
    case BackendDAE.EQUATION(exp=e1, scalar=e2, source=source, attr=eqAttr)
      algorithm
        (e1_1, funcs) := differentiateExpShared(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, defaultMaxIter);
        (e1_1, _) := ExpressionSimplify.simplify(e1_1);

        (e2_1, funcs) := differentiateExpShared(e2, inDiffwrtCref, inInputData, inDiffType, funcs, defaultMaxIter);
        (e2_1, _) := ExpressionSimplify.simplify(e2_1);

        op1 := DAE.OP_DIFFERENTIATE(inDiffwrtCref, e1, e1_1);
        op2 := DAE.OP_DIFFERENTIATE(inDiffwrtCref, e2, e2_1);
        source := List.foldr({op1, op2}, ElementSource.addSymbolicTransformation, source);

      then
        (BackendDAE.EQUATION(e1_1, e2_1, source, eqAttr), funcs);

    // solved equations
    case BackendDAE.SOLVED_EQUATION(componentRef=cref, exp=e2, source=source, attr=eqAttr)
      algorithm
        e1 := Expression.crefExp(cref);

        (e1_1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, defaultMaxIter);
        (e1_1, _) := ExpressionSimplify.simplify(e1_1);

        (e2_1, funcs) := differentiateExpShared(e2, inDiffwrtCref, inInputData, inDiffType, funcs, defaultMaxIter);
        (e2_1, _) := ExpressionSimplify.simplify(e2_1);

        op1 := DAE.OP_DIFFERENTIATE(inDiffwrtCref, e1, e1_1);
        op2 := DAE.OP_DIFFERENTIATE(inDiffwrtCref, e2, e2_1);
        source := List.foldr({op1, op2}, ElementSource.addSymbolicTransformation, source);

      then
        (BackendDAE.EQUATION(e1_1, e2_1, source, eqAttr), funcs);

    // RESIDUAL_EQUATION
    case BackendDAE.RESIDUAL_EQUATION(exp=e1, source=source, attr=eqAttr)
      algorithm

        (e1_1, funcs) := differentiateExpShared(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, defaultMaxIter);
        (e1_1, _) := ExpressionSimplify.simplify(e1_1);

        op1 := DAE.OP_DIFFERENTIATE(inDiffwrtCref, e1, e1_1);
        source := List.foldr({op1}, ElementSource.addSymbolicTransformation, source);

      then
        (BackendDAE.RESIDUAL_EQUATION(e1_1, source, eqAttr), funcs);

    // complex equations
    case BackendDAE.COMPLEX_EQUATION(size=size, left=e1, right=e2, source=source, attr=eqAttr)
      algorithm
        (e1_1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, defaultMaxIter);
        (e1_1, _) := ExpressionSimplify.simplify(e1_1);

        (e2_1, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, defaultMaxIter);
        (e2_1, _) := ExpressionSimplify.simplify(e2_1);

        if valueEq(inDiffType, BackendDAE.DIFFERENTIATION_TIME()) then
          (e1_1, e2_1) := keepDiscreteElements(e1, e2, e1_1, e2_1);
        end if;

        op1 := DAE.OP_DIFFERENTIATE(inDiffwrtCref, e1, e1_1);
        op2 := DAE.OP_DIFFERENTIATE(inDiffwrtCref, e2, e2_1);
        source := List.foldr({op1, op2}, ElementSource.addSymbolicTransformation, source);

      then
        (BackendDAE.COMPLEX_EQUATION(size, e1_1, e2_1, source, eqAttr), funcs);

    // Array Equations
    case BackendDAE.ARRAY_EQUATION(dimSize=dimSize, left=e1, right=e2, source=source, attr=eqAttr, recordSize=recordSize)
      algorithm
        (e1_1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, defaultMaxIter);
        (e1_1, _) := ExpressionSimplify.simplify(e1_1);

        (e2_1, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, defaultMaxIter);
        (e2_1, _) := ExpressionSimplify.simplify(e2_1);

        op1 := DAE.OP_DIFFERENTIATE(inDiffwrtCref, e1, e1_1);
        op2 := DAE.OP_DIFFERENTIATE(inDiffwrtCref, e2, e2_1);
        source := List.foldr({op1, op2}, ElementSource.addSymbolicTransformation, source);

      then
        (BackendDAE.ARRAY_EQUATION(dimSize, e1_1, e2_1, source, eqAttr, recordSize), funcs);

    // differentiate algorithm
    case BackendDAE.ALGORITHM(size=size, alg=DAE.ALGORITHM_STMTS(statementLst=statementLst), source=source, expand=expand, attr=eqAttr)
      algorithm
        // get Allgorithm
        (statementLst, funcs) := differentiateStatements(statementLst, inDiffwrtCref, inInputData, inDiffType, {}, inFunctionTree, defaultMaxIter);
        alg := DAE.ALGORITHM_STMTS(statementLst);

        //op1 = DAE.OP_DIFFERENTIATE(cr, before, after)
        //op1 = DAE.OP_DIFFERENTIATE(inDiffwrtCref, e1, e2);
        //source = ElementSource.addSymbolicTransformation(source, op1);

       then
        (BackendDAE.ALGORITHM(size, alg, source, expand, eqAttr), funcs);

    // if-equations
    case BackendDAE.IF_EQUATION(conditions=expExpLst, eqnstrue=eqnslst, eqnsfalse=eqns, source=source, attr=eqAttr)
      algorithm
        (eqnslst, funcs) := differentiateEquationsLst(eqnslst, inDiffwrtCref, inInputData, inDiffType, {}, inFunctionTree);
        (eqns, funcs) := differentiateEquations(eqns, inDiffwrtCref, inInputData, inDiffType, {}, funcs);

      then
        (BackendDAE.IF_EQUATION(expExpLst, eqnslst, eqns, source, eqAttr), funcs);

    case BackendDAE.WHEN_EQUATION(size=size, whenEquation=whenEqn, source=source, attr=eqAttr)
      algorithm
        (whenEqn, funcs) := differentiateWhenEquations(whenEqn, inDiffwrtCref, inInputData, inDiffType, inFunctionTree);

      then
        (BackendDAE.WHEN_EQUATION(size, whenEqn, source, eqAttr), funcs);
    else algorithm
      Error.addSourceMessage(Error.NON_EXISTING_DERIVATIVE, {BackendDump.equationString(inEquation), ComponentReference.crefStr(inDiffwrtCref)}, sourceInfo());
     then fail();
  end match;
  // Debug dump
  if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
    BackendDump.debugStrEqnStr("### Result of differentiateEquation\n --> ", outEquation,"\n");
  end if;
end differentiateEquationFragile;


protected function keepDiscreteElements
  "Discrete elements of a tuple or record equation keep their undifferentiated equation,
  so the derivative still solves for them and keeps the size of the original."
  input DAE.Exp lhs;
  input DAE.Exp rhs;
  input DAE.Exp dlhs;
  input DAE.Exp drhs;
  output DAE.Exp outLhs = dlhs;
  output DAE.Exp outRhs = drhs;
protected
  list<DAE.Exp> lhsLst, dlhsLst, rhsLst, drhsLst;
  list<Boolean> isDiscrete;
  DAE.Type ty = Expression.typeof(lhs);
  Boolean isRecord = Types.isRecord(ty);
algorithm
  (lhsLst, dlhsLst) := match (lhs, dlhs)
    case (DAE.TUPLE(PR = lhsLst), DAE.TUPLE(PR = dlhsLst)) then (lhsLst, dlhsLst);
    case (_, _) guard isRecord then (BackendEquation.recordElements(lhs, ty), BackendEquation.recordElements(dlhs, ty));
    else ({}, {});
  end match;
  isDiscrete := list(BackendEquation.isDiscreteElement(e) for e in lhsLst);
  if not listMember(true, isDiscrete) then
    return;
  end if;

  if isRecord then
    rhsLst := BackendEquation.recordElements(rhs, ty);
    drhsLst := BackendEquation.recordElements(drhs, ty);
  else
    rhsLst := BackendEquation.tupleElements(rhs, lhsLst);
    drhsLst := BackendEquation.tupleElements(drhs, dlhsLst);
  end if;
  outLhs := DAE.TUPLE(list(if d then l else dl threaded for d in isDiscrete, l in lhsLst, dl in dlhsLst));
  outRhs := DAE.TUPLE(list(if d then r else dr threaded for d in isDiscrete, r in rhsLst, dr in drhsLst));
end keepDiscreteElements;

protected function differentiateEquations
  "Differentiates an equation with respect to a cref."
  input list<BackendDAE.Equation> inEquations;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input list<BackendDAE.Equation> inEquationsAccum;
  input AvlTreePathFunction.Tree inFunctionTree;
  output list<BackendDAE.Equation> outEquations;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  (outEquations,outFunctionTree) := matchcontinue inEquations
    local
      AvlTreePathFunction.Tree funcs;
      list<BackendDAE.Equation> rest, eqns;
      BackendDAE.Equation eqn;

    case {} then (listReverse(inEquationsAccum), inFunctionTree);

    // equations
    case eqn::rest
      algorithm
        (eqn, funcs) := differentiateEquation(eqn,  inDiffwrtCref, inInputData, inDiffType, inFunctionTree);
        eqns := eqn::inEquationsAccum;
        (eqns, funcs) := differentiateEquations(rest, inDiffwrtCref, inInputData, inDiffType, eqns, funcs);
      then (eqns, funcs);

    case eqn::_
      algorithm
        Error.addSourceMessage(Error.NON_EXISTING_DERIVATIVE, {BackendDump.equationString(eqn), ComponentReference.crefStr(inDiffwrtCref)}, sourceInfo());
      then
        fail();
  end matchcontinue;
end differentiateEquations;

protected function differentiateEquationsLst
  "Differentiates a list of an equation list with respect to a cref.
  Helper function to differentiate a IF-EQUATION."
  input list<list<BackendDAE.Equation>> inEquationsLst;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input list<list<BackendDAE.Equation>> inEquationsLstAccum;
  input AvlTreePathFunction.Tree inFunctionTree;
  output list<list<BackendDAE.Equation>> outEquationsLst;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  (outEquationsLst, outFunctionTree) := matchcontinue inEquationsLst
    local
      AvlTreePathFunction.Tree funcs;
      list<list<BackendDAE.Equation>> rest, eqnsLst;
      list<BackendDAE.Equation> eqns;

    case {} then (listReverse(inEquationsLstAccum), inFunctionTree);

    // equations
    case eqns::rest
      algorithm
        (eqns, funcs) := differentiateEquations(eqns,  inDiffwrtCref, inInputData, inDiffType, {}, inFunctionTree);
        eqnsLst := eqns::inEquationsLstAccum;
        (eqnsLst, funcs) := differentiateEquationsLst(rest, inDiffwrtCref, inInputData, inDiffType, eqnsLst, funcs);
      then (eqnsLst, funcs);

    case eqns::_
      algorithm
        Error.addSourceMessage(Error.NON_EXISTING_DERIVATIVE, {BackendDump.equationListString(eqns, "equation list"), ComponentReference.crefStr(inDiffwrtCref)}, sourceInfo());
      then
        fail();
  end matchcontinue;
end differentiateEquationsLst;

protected function differentiateWhenEquations
  "Differentiates a when equation with respect to a cref."
  input BackendDAE.WhenEquation inWhenEquations;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  output BackendDAE.WhenEquation outWhenEquations;
  output AvlTreePathFunction.Tree outFunctionTree;
protected
  BackendDAE.WhenEquation elsewhenPart, delsewhenPart;
  Option<BackendDAE.WhenEquation> oelsepart;
  list<BackendDAE.WhenOperator> whenStmtLst, stmtLst;
  AvlTreePathFunction.Tree funcs;
  DAE.Exp condition, dleft;
  Boolean isGradient = match inDiffType case BackendDAE.GENERIC_GRADIENT() then true; else false; end match;
algorithm
  BackendDAE.WHEN_STMTS(condition = condition, whenStmtLst = whenStmtLst, elsewhenPart = oelsepart) := inWhenEquations;
  funcs := inFunctionTree;
  stmtLst := {};
  for rs in whenStmtLst loop
    // the variables do not change between events, so they have a zero derivative
    if isGradient then
      () := match rs
        local
          DAE.ElementSource src;
          DAE.Exp eleft;
        case BackendDAE.ASSIGN(left=eleft, source=src) algorithm
          for e in (match eleft case DAE.TUPLE() then eleft.PR; else {eleft}; end match) loop
            if not Expression.isWild(e) then
              (dleft, funcs) := differentiateExp(e, inDiffwrtCref, inInputData, inDiffType, funcs, defaultMaxIter);
              stmtLst := BackendDAE.ASSIGN(dleft, derivativeBetweenEvents(e), src)::stmtLst;
            end if;
          end for;
        then ();
        else algorithm
          stmtLst := rs::stmtLst;
        then ();
      end match;
      continue;
    end if;

    rs := match rs
      local
        DAE.ElementSource src;
        DAE.Exp right, dright, eleft, dleft;

      case BackendDAE.ASSIGN(eleft, right, src) algorithm
        (dleft, funcs) := differentiateExp(eleft, inDiffwrtCref, inInputData, inDiffType, funcs, defaultMaxIter);
        (dright, funcs) := differentiateExp(right, inDiffwrtCref, inInputData, inDiffType, funcs, defaultMaxIter);
      then BackendDAE.ASSIGN(dleft, dright, src);

      else rs;
    end match;

    stmtLst := rs::stmtLst;
  end for;
  if isSome(oelsepart) then
    SOME(elsewhenPart) := oelsepart;
    (delsewhenPart, funcs) := differentiateWhenEquations(elsewhenPart, inDiffwrtCref, inInputData, inDiffType, funcs);
    oelsepart := SOME(delsewhenPart);
  else
    oelsepart := NONE();
  end if;

  outWhenEquations := BackendDAE.WHEN_STMTS(condition, stmtLst, oelsepart);
  outFunctionTree := funcs;
end differentiateWhenEquations;

protected function derivativeBetweenEvents
  "Zero for a Real variable. Variables of other types have no derivative."
  input DAE.Exp discreteVar;
  output DAE.Exp derivative;
protected
  DAE.Type ty = Expression.typeof(discreteVar);
algorithm
  derivative := matchcontinue Types.arrayElementType(ty)
    case DAE.T_REAL() then Expression.createZeroExpression(ty);
    case DAE.T_COMPLEX() then Expression.createZeroExpression(ty);
    else discreteVar;
  end matchcontinue;
end derivativeBetweenEvents;

// =============================================================================
// main differentiation functions
//  - differentiateExp
//  - differentiateStatements
//
// =============================================================================

protected function differentiateExp
  input DAE.Exp inExp;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output DAE.Exp outDiffedExp;
  output AvlTreePathFunction.Tree outFunctionTree;
protected
  constant Boolean debug = false;
algorithm
  if debug then print("\nDifferentiate Exp: "+ExpressionBasics.printExpStr(inExp)+
                      " w.r.t. "+ComponentReferenceBasics.printComponentRefStr(inDiffwrtCref)+"\n"); end if;

/*
  // This check does not seem to be necessary since looking through the stack of expression seems to stop iteration in most cases, and you get a spam of messages from this check.
  if maxIter < 1 then
    Error.addInternalError("Differentiation reached maximum number of iterations ("+String(defaultMaxIter)+"). Current expression is: " + ExpressionBasics.printExpStr(inExp) + " w.r.t. " + ComponentReferenceBasics.printComponentRefStr(inDiffwrtCref), sourceInfo());
    fail();
  end if;
*/
  (outDiffedExp, outFunctionTree) := match inExp
    local
      Absyn.Path p, p1, p2;
      Boolean b;
      DAE.CallAttributes attr;
      DAE.Exp e1, e2, e3, actual, simplified, lambda;
      DAE.Exp res, res1, res2;
      AvlTreePathFunction.Tree functionTree;
      DAE.Operator op;
      DAE.Type tp;
      Integer i;
      String s1, s2, stp;
      list<String> strLst;
      list<DAE.Var> varLst;
      //String se1;
      list<DAE.Exp> sub, expl;
      list<list<DAE.Exp>> matrix, dmatrix;
      DAE.ComponentRef cref;
      list<DAE.Subscript> subs;

    // types that are not differentiated
    case DAE.SCONST()       then (inExp, inFunctionTree);
    case DAE.BCONST()       then (inExp, inFunctionTree);
    case DAE.CLKCONST()     then (inExp, inFunctionTree);
    case DAE.ENUM_LITERAL() then (inExp, inFunctionTree);

    // constants => results in zero
    case DAE.ICONST() then (DAE.ICONST(0), inFunctionTree);
    case DAE.RCONST() then (DAE.RCONST(0.0), inFunctionTree);

    // a let expression is closed, so the name is bound by an enclosing let
    case DAE.CREF(componentRef=DAE.CREF_IDENT(ident=s1, subscriptLst={}), ty=tp)
      guard isTimeDifferentiation(inDiffType) and Expression.isLetName(s1)
      then (DAE.CREF(DAE.CREF_IDENT(Expression.letDerivativeName(s1), tp, {}), tp), inFunctionTree);

    case DAE.CREF(componentRef=cref, ty=tp) algorithm
      if ComponentReference.isStartCref(cref) then
        // differentiate start value
        res := Expression.makeConstZero(tp);
        functionTree := inFunctionTree;
      else
        (res, functionTree) := differentiateCrefs(inExp, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);
      end if;
    then (res, functionTree);

    case DAE.BINARY() algorithm
      (res, functionTree) := differentiateBinary(inExp, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);
      res := ExpressionSimplify.simplifyBinaryExp(res);
    then (res, functionTree);

    case DAE.UNARY(operator=op, exp=e1) algorithm
      (res, functionTree) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);
      res := DAE.UNARY(op, res);
      res := ExpressionSimplify.simplifyUnaryExp(res);
    then (res, functionTree);

    // boolean expression, e.g. relation, are left as they are
    case DAE.LBINARY()  then (inExp, inFunctionTree);
    case DAE.LUNARY()   then (inExp, inFunctionTree);
    case DAE.RELATION() then (inExp, inFunctionTree);

    case DAE.IFEXP(expCond=e1, expThen=e2, expElse=e3) algorithm
      (res1, functionTree) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);
      (res2, functionTree) := differentiateExp(e3, inDiffwrtCref, inInputData, inDiffType, functionTree, maxIter-1);
      res := DAE.IFEXP(e1, res1, res2);
      (res, _) := ExpressionSimplify.simplify1(res);
    then (res, functionTree);

    // differentiate homotopy
    // the code generators use the trivial implementation homotopy(a, s) = a in functions
    case DAE.CALL(path=Absyn.IDENT(name="homotopy"), expLst={actual, _})
      guard valueEq(inDiffType, BackendDAE.DIFFERENTIATION_FUNCTION())
      then differentiateExp(actual, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);

    case DAE.CALL(path=Absyn.IDENT(name="homotopy"), expLst={actual, simplified}) algorithm
      lambda := Expression.crefExp(ComponentReferenceBasics.makeCrefIdent(BackendDAE.homotopyLambda, DAE.T_REAL_DEFAULT, {}));
      (e1, functionTree) := differentiateExp(actual, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      (e2, functionTree) := differentiateExp(simplified, inDiffwrtCref, inInputData, inDiffType, functionTree, maxIter);
      e3 := DAE.BINARY(
        DAE.BINARY(lambda, DAE.MUL(DAE.T_REAL_DEFAULT), e1),                                                          /* lambda*e1 */
        DAE.ADD(DAE.T_REAL_DEFAULT),                                                                                  /* + */
        DAE.BINARY(DAE.BINARY(DAE.RCONST(1.0),DAE.SUB(DAE.T_REAL_DEFAULT),lambda), DAE.MUL(DAE.T_REAL_DEFAULT), e2)   /* (lambda-1)*e2*/
      );
    then (e3, functionTree);

    /*
      do not differentiate semiLinear, if the second or third expression contains the diff cref
      ticket: #5595
    */
    case DAE.CALL(path=Absyn.IDENT(name="semiLinear"), expLst={_, e2, e3})
      guard(Expression.expHasCref(e2, inDiffwrtCref) or Expression.expHasCref(e3, inDiffwrtCref))
    then fail();

    // differentiate call
    case DAE.CALL() algorithm
      (res, functionTree) := differentiateCalls(inExp, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);
      (res, _) := ExpressionSimplify.simplify1(res);
    then (res, functionTree);

    case DAE.RECORD(path = p, exps = expl, comp = strLst, ty=tp) algorithm
      sub := {};
      functionTree := inFunctionTree;
      for e in expl loop
        (e1, functionTree) := differentiateExp(e, inDiffwrtCref, inInputData, inDiffType, functionTree, maxIter);
        sub := e1 :: sub;
      end for;
    then (DAE.RECORD(p, listReverse(sub), strLst, tp), functionTree);

    case DAE.ARRAY(ty=tp, scalar=b, array=expl) algorithm
      (expl, functionTree) := List.map3Fold(expl, function differentiateExp(maxIter=maxIter-1), inDiffwrtCref, inInputData, inDiffType, inFunctionTree);
      res := DAE.ARRAY(tp, b, expl);
      (res, _) := ExpressionSimplify.simplify1(res);
    then (res, functionTree);

    case DAE.MATRIX(ty=tp, integer=i, matrix=matrix) algorithm
      (dmatrix, functionTree) := List.mapFoldList(matrix, function differentiateExp(maxIter=maxIter-1, inDiffwrtCref = inDiffwrtCref, inInputData = inInputData, inDiffType = inDiffType), inFunctionTree);
      res := DAE.MATRIX(tp, i, dmatrix);
      (res, _) := ExpressionSimplify.simplify1(res);
    then (res, functionTree);

    case DAE.RANGE() then (inExp, inFunctionTree);

    case DAE.TUPLE(PR=expl) algorithm
      (expl, functionTree) := List.map3Fold(expl, function differentiateExp(maxIter=maxIter-1), inDiffwrtCref, inInputData, inDiffType, inFunctionTree);
      res := DAE.TUPLE(expl);
      (res, _) := ExpressionSimplify.simplify1(res);
    then (res, functionTree);

    case DAE.CAST(ty=tp, exp=e1) algorithm
      (res, functionTree) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);
      (res, _) := ExpressionSimplify.simplify1(res);
    then (DAE.CAST(tp, res), functionTree);

    case DAE.ASUB(exp=e1, sub=subs) algorithm
      (res1, functionTree) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);
      res := Expression.makeASUB(res1, list(Expression.getSubscriptExp(s) for s in subs));
      (res, _) := ExpressionSimplify.simplify1(res);
    then (res, functionTree);

    case DAE.TSUB(exp=e1, ix=i, ty=tp)
      algorithm
        (res1, functionTree) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);

        if not referenceEq(e1, res1) then
          res := DAE.TSUB(res1, i, tp);
          (res,_) := ExpressionSimplify.simplify1(res);
        else
          res := inExp;
        end if;
      then (res, functionTree);

    case DAE.LET() guard isTimeDifferentiation(inDiffType)
      then differentiateLet(inExp, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);

    case DAE.LET()
      then differentiateExp(Expression.expandLets(inExp), inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);

    case e1 as DAE.RSUB()
      algorithm
        // Try simplifying first.
        (res, b) := ExpressionSimplify.simplify(e1);
        if b then
          (res, functionTree) := differentiateExp(res, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);
        else
          (res1, functionTree) := differentiateExp(e1.exp, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter-1);
          // This might not be needed anymore. If it is simplifiable
          // Then it would have been simplified above.
          if not referenceEq(e1.exp, res1) then
            try
              (expl, strLst) := match res1
                case DAE.RECORD(exps=expl,comp=strLst) then (expl, strLst);
                case DAE.CALL(path=p1,expLst=expl,attr=DAE.CALL_ATTR(ty=DAE.T_COMPLEX(complexClassType=ClassInf.RECORD(path=p2), varLst=varLst)))
                guard AbsynUtil.pathEqual(p1,p2)
                then (expl, list(v.name for v in varLst));
              end match;
              res := listGet(expl, List.position1OnTrue(strLst, stringEq, e1.fieldName));
            else
              e1.exp := res1;
              (res,_) := ExpressionSimplify.simplify1(e1);
            end try;
          end if;
        end if;
      then (res, functionTree);

    case DAE.SIZE() then (inExp, inFunctionTree);

    // a linear reduction over discrete iterators, which have no derivative
    case DAE.REDUCTION(reductionInfo = DAE.REDUCTIONINFO(path = Absyn.IDENT(s1)))
      guard s1 == "array" or s1 == "sum"
      algorithm
        (res1, functionTree) := differentiateExp(inExp.expr, inDiffwrtCref,
          addGlobalVars(list(reductionIteratorVar(iter) for iter in inExp.iterators), inInputData),
          inDiffType, inFunctionTree, maxIter-1);

        if not referenceEq(inExp.expr, res1) then
          res := DAE.REDUCTION(inExp.reductionInfo, res1, inExp.iterators);
          res := ExpressionSimplify.simplify1(res);
        else
          res := inExp;
        end if;
      then
        (res, functionTree);

    else algorithm
      true := Flags.isSet(Flags.FAILTRACE);
      s1 := ExpressionBasics.printExpStr(inExp);
      s2 := ComponentReferenceBasics.printComponentRefStr(inDiffwrtCref);
      stp := TypesDump.printTypeStr(Expression.typeof(inExp));
      Debug.trace("- differentiateExp " + s1 + " type: " + stp + " w.r.t " + s2 + " failed\n");
    then fail();
  end match;
  if debug then print("Differentiate-Exp-result: " + ExpressionBasics.printExpStr(outDiffedExp) + "\n"); end if;
end differentiateExp;

protected function differentiateLet
  "d(let v = e in b) = let v = e in let v$DER = de in db, where db uses v$DER
   for the derivative of v. A body that already binds v$DER is kept as it is."
  input DAE.Exp inExp;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output DAE.Exp outExp;
  output AvlTreePathFunction.Tree outFunctionTree;
protected
  String name, der_name;
  DAE.Exp binding, body, der_binding, der_body;
algorithm
  DAE.LET(name = name, binding = binding, body = body) := inExp;
  der_name := Expression.letDerivativeName(name);
  (der_body, outFunctionTree) := differentiateExp(body, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);

  outExp := match body
    case DAE.LET() guard body.name == der_name then DAE.LET(name, binding, der_body);
    else
      algorithm
        (der_binding, outFunctionTree) := differentiateExp(binding, inDiffwrtCref, inInputData, inDiffType, outFunctionTree, maxIter);
        (der_binding, _) := ExpressionSimplify.simplify(der_binding);
      then DAE.LET(name, binding, DAE.LET(der_name, der_binding, der_body));
  end match;
end differentiateLet;

protected function isTimeDifferentiation
  input BackendDAE.DifferentiationType diffType;
  output Boolean b;
algorithm
  b := match diffType
    case BackendDAE.DIFFERENTIATION_TIME() then true;
    else false;
  end match;
end isTimeDifferentiation;

protected function differentiateExpShared
  "Differentiates an expression with respect to time. The subexpressions are
   bound with let expressions first, so that the derivative refers to them and
   does not copy them. The bindings that are not shared are put back."
  input DAE.Exp inExp;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output DAE.Exp outExp;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  if isTimeDifferentiation(inDiffType) then
    (outExp, outFunctionTree) := differentiateExp(Expression.letBindSubExps(inExp), inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
    (outExp, _) := ExpressionSimplify.simplify(Expression.simplifyLets(outExp));
  else
    (outExp, outFunctionTree) := differentiateExp(inExp, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
  end if;
end differentiateExpShared;

protected function differentiateStatements
  input list<DAE.Statement> inStmts;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input list<DAE.Statement> inStmtsAccum;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output list<DAE.Statement> outDiffedStmts;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  (outDiffedStmts, outFunctionTree) := matchcontinue inStmts
    local
      DAE.ComponentRef cref;
      DAE.ElementSource source;
      DAE.Exp lhs, rhs, derivedLHS, derivedRHS;
      AvlTreePathFunction.Tree functions;
      DAE.Statement currStatement, stmt, dstmt;
      DAE.Type type_;
      BackendDAE.DifferentiateInputData inputData;
      BackendDAE.Var controlVar;
      Boolean iterIsArray,initialCall;
      DAE.Ident ident;
      DAE.Exp exp;
      DAE.Exp elseif_exp;
      DAE.Else elseif_else_;
      list<DAE.Exp> expLst, dexpLst, expLstRHS;
      list<tuple<DAE.Exp, DAE.Exp>> exptl;
      list<DAE.Statement> statementLst, restStatements, derivedStatements1, derivedStatements2, else_statementLst, elseif_statementLst;
      String s1,s2;
      list<Option<DAE.Statement>> optDerivedStatements1;
      list<tuple<DAE.ComponentRef, array<DAE.Exp>>> sub_iters;

    case {} then (listReverse(inStmtsAccum), inFunctionTree);

    case (currStatement as DAE.STMT_ASSIGN(type_=type_, exp1=lhs, exp=rhs, source=source))::restStatements
      algorithm
        (derivedLHS, functions) := differentiateExp(lhs, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (derivedRHS, functions) := differentiateExp(rhs, inDiffwrtCref, inInputData, inDiffType, functions, maxIter);
        (derivedRHS,_) := ExpressionSimplify.simplify(derivedRHS);
        // inStmtsAccum is reversed. The derivative goes before the statement,
        // since it needs the values from before the assignment.
        derivedStatements2 := currStatement :: List.append_reverse(makeDerivedAssignment(type_, derivedLHS, derivedRHS, source, false), inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements2, functions, maxIter);
      then (derivedStatements2, functions);

    case (currStatement as DAE.STMT_TUPLE_ASSIGN(expExpLst= expLst, exp=rhs, source=source))::restStatements
      algorithm
        (dexpLst,functions) := List.map3Fold(expLst, function differentiateExp(maxIter=maxIter), inDiffwrtCref, inInputData, inDiffType, inFunctionTree);
        (derivedRHS as DAE.TUPLE(expLstRHS), functions) := differentiateExp(rhs, inDiffwrtCref, inInputData, inDiffType, functions, maxIter);
        (DAE.TUPLE(expLstRHS),_) := ExpressionSimplify.simplify(derivedRHS);
        exptl := List.zip(dexpLst, expLstRHS);
        optDerivedStatements1 := List.map2(exptl, makeAssignmentfromTuple, source, inFunctionTree);
        derivedStatements1 := list(Util.getOption(s) for s guard isSome(s) in optDerivedStatements1);
        derivedStatements1 := orderSimultaneousAssignments(derivedStatements1);
        derivedStatements1 := currStatement :: List.append_reverse(derivedStatements1, inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements1, functions, maxIter);
      then (derivedStatements2, functions);

    case (currStatement as DAE.STMT_TUPLE_ASSIGN(expExpLst=expLst, exp=rhs as DAE.CALL(), type_= type_, source=source))::restStatements
      algorithm
        (dexpLst,functions) := List.map3Fold(expLst, function differentiateExp(maxIter=maxIter), inDiffwrtCref, inInputData, inDiffType, inFunctionTree);
        (derivedRHS as DAE.CALL(attr=DAE.CALL_ATTR(ty=type_)), functions) := differentiateExp(rhs, inDiffwrtCref, inInputData, inDiffType, functions, maxIter);
        optDerivedStatements1 := {SOME(DAE.STMT_TUPLE_ASSIGN(type_, dexpLst, derivedRHS, source))};
        derivedStatements1 := list(Util.getOption(s) for s guard isSome(s) in optDerivedStatements1);
        derivedStatements1 := currStatement :: List.append_reverse(derivedStatements1, inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements1, functions, maxIter);
      then (derivedStatements2, functions);

    case (currStatement as DAE.STMT_ASSIGN_ARR(lhs=lhs, exp=rhs, type_=type_, source=source))::restStatements
      algorithm
        (derivedLHS, functions) := differentiateExp(lhs, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (derivedRHS, functions) := differentiateExp(rhs, inDiffwrtCref, inInputData, inDiffType, functions, maxIter);
        (derivedRHS,_) := ExpressionSimplify.simplify(derivedRHS);
        derivedStatements2 := currStatement :: List.append_reverse(makeDerivedAssignment(type_, derivedLHS, derivedRHS, source, true), inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements2, functions, maxIter);
      then (derivedStatements2, functions);

    case DAE.STMT_FOR(type_=type_, iterIsArray=iterIsArray, iter=ident, range=exp, statementLst=statementLst, source=source, sub_iters=sub_iters)::restStatements
      algorithm
        cref := ComponentReferenceBasics.makeCrefIdent(ident, DAE.T_INTEGER_DEFAULT, {});
        controlVar := BackendDAE.VAR(cref, BackendDAE.DISCRETE(), DAE.BIDIR(), DAE.NON_PARALLEL(), DAE.T_REAL_DEFAULT, NONE(), NONE(), {}, DAE.emptyElementSource, NONE(), NONE(), NONE(), NONE(), DAE.NON_CONNECTOR(), false, false, false);
        inputData := addGlobalVars({controlVar}, inInputData);
        (derivedStatements1, functions) := differentiateStatements(statementLst, inDiffwrtCref, inputData, inDiffType, {}, inFunctionTree, maxIter);

        derivedStatements1 := {DAE.STMT_FOR(type_, iterIsArray, ident, exp, derivedStatements1, source, sub_iters)};

        derivedStatements2 := listAppend(derivedStatements1, inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements2, functions, maxIter);
      then (derivedStatements2, functions);

    case DAE.STMT_IF(exp=exp, statementLst=statementLst, else_=DAE.NOELSE(), source=source)::restStatements
      algorithm
        (derivedStatements1, functions) := differentiateStatements(statementLst, inDiffwrtCref, inInputData, inDiffType, {}, inFunctionTree, maxIter);
        derivedStatements1 := {DAE.STMT_IF(exp, derivedStatements1, DAE.NOELSE(), source)};
        derivedStatements2 := listAppend(derivedStatements1, inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements2, functions, maxIter);
      then (derivedStatements2, functions);

    case DAE.STMT_IF(exp=exp, statementLst=statementLst, else_=DAE.ELSEIF(exp=elseif_exp, statementLst=elseif_statementLst, else_=elseif_else_), source=source)::restStatements
      algorithm
        (derivedStatements1, functions) := differentiateStatements(statementLst, inDiffwrtCref, inInputData, inDiffType, {}, inFunctionTree, maxIter);
        (derivedStatements2, functions) := differentiateStatements({DAE.STMT_IF(elseif_exp, elseif_statementLst, elseif_else_, source)}, inDiffwrtCref, inInputData, inDiffType, {}, functions, maxIter);
        derivedStatements1 := {DAE.STMT_IF(exp, derivedStatements1, DAE.ELSE(derivedStatements2), source)};
        derivedStatements2 := listAppend(derivedStatements1, inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements2, functions, maxIter);
      then (derivedStatements2, functions);

    case DAE.STMT_IF(exp=exp, statementLst=statementLst, else_=DAE.ELSE(statementLst=else_statementLst), source=source)::restStatements
      algorithm
        (derivedStatements1, functions) := differentiateStatements(statementLst, inDiffwrtCref, inInputData, inDiffType, {}, inFunctionTree, maxIter);
        (derivedStatements2, functions) := differentiateStatements(else_statementLst, inDiffwrtCref, inInputData, inDiffType, {}, functions, maxIter);
        derivedStatements1 := {DAE.STMT_IF(exp, derivedStatements1, DAE.ELSE(derivedStatements2), source)};
        derivedStatements2 := listAppend(derivedStatements1, inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements2, functions, maxIter);
      then (derivedStatements2, functions);

    case DAE.STMT_WHILE(exp=exp, statementLst=statementLst, source=source)::restStatements
      algorithm
        (derivedStatements1, functions) := differentiateStatements(statementLst, inDiffwrtCref, inInputData, inDiffType, {}, inFunctionTree, maxIter);
        derivedStatements1 := {DAE.STMT_WHILE(exp, derivedStatements1, source)};
        derivedStatements2 := listAppend(derivedStatements1, inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements2, functions, maxIter);
      then (derivedStatements2, functions);

    // The variables are discrete. addInitialStmtsToAlgorithms sets d := pre(d) before,
    // which gives the derivative zero.
    case DAE.STMT_WHEN()::restStatements guard(match inDiffType case BackendDAE.GENERIC_GRADIENT() then true; else false; end match)
      then differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, inStmtsAccum, inFunctionTree, maxIter);

    case DAE.STMT_WHEN(exp=exp, initialCall=initialCall, statementLst=statementLst, elseWhen= NONE(), source=source)::restStatements
      algorithm
        (derivedStatements1, functions) := differentiateStatements(statementLst, inDiffwrtCref, inInputData, inDiffType, {}, inFunctionTree, maxIter);
        derivedStatements1 := {DAE.STMT_WHEN(exp, {}, initialCall, derivedStatements1, NONE(), source)};
        derivedStatements2 := listAppend(derivedStatements1, inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements2, functions, maxIter);
      then (derivedStatements2, functions);

    case DAE.STMT_WHEN(exp=exp, initialCall=initialCall, statementLst=statementLst, elseWhen= SOME(stmt), source=source)::restStatements
      algorithm
        (derivedStatements1, functions) := differentiateStatements(statementLst, inDiffwrtCref, inInputData, inDiffType, {}, inFunctionTree, maxIter);
        ({dstmt}, functions) := differentiateStatements({stmt}, inDiffwrtCref, inInputData, inDiffType, {}, functions, maxIter);
        derivedStatements1 := {DAE.STMT_WHEN(exp, {}, initialCall, derivedStatements1, SOME(dstmt), source)};
        derivedStatements2 := listAppend(derivedStatements1, inStmtsAccum);
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements2, functions, maxIter);
      then (derivedStatements2, functions);

    case (DAE.STMT_ASSERT())::restStatements
      algorithm
        (derivedStatements1, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, inStmtsAccum, inFunctionTree, maxIter);
      then (derivedStatements1, functions);

    case (currStatement as DAE.STMT_TERMINATE())::restStatements
      algorithm
        derivedStatements1 := currStatement::inStmtsAccum;
        (derivedStatements2, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements1, inFunctionTree, maxIter);
      then (derivedStatements2, functions);

    case (currStatement as DAE.STMT_REINIT())::restStatements
      algorithm
        derivedStatements1 := currStatement::inStmtsAccum;
        (derivedStatements1, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements1, inFunctionTree, maxIter);
      then (derivedStatements1, functions);

    case (currStatement as DAE.STMT_NORETCALL())::restStatements
      algorithm
        derivedStatements1 := currStatement::inStmtsAccum;
        (derivedStatements1, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements1, inFunctionTree, maxIter);
      then (derivedStatements1, functions);

    case (currStatement as DAE.STMT_RETURN())::restStatements
      algorithm
        derivedStatements1 := currStatement::inStmtsAccum;
        (derivedStatements1, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements1, inFunctionTree, maxIter);
      then (derivedStatements1, functions);

    case (currStatement as DAE.STMT_BREAK())::restStatements
      algorithm
        derivedStatements1 := currStatement::inStmtsAccum;
        (derivedStatements1, functions) := differentiateStatements(restStatements, inDiffwrtCref, inInputData, inDiffType, derivedStatements1, inFunctionTree, maxIter);
      then (derivedStatements1, functions);

    else
      algorithm
        if Flags.isSet(Flags.FAILTRACE) then
          currStatement::_ := inStmts;
          s1 := DAEDump.ppStatementStr(currStatement);
          s2 := ComponentReferenceBasics.printComponentRefStr(inDiffwrtCref);
          Debug.trace("- differentiateStatements " + s1 + " w.r.t: " + s2 + " failed\n");
        end if;
      then fail();
  end matchcontinue;
end differentiateStatements;

protected function orderSimultaneousAssignments
  "Orders assignments that are simultaneous, such as the parts of a tuple
   assignment, so that none reads a variable that an earlier one assigns.
   Fails if there is no such order."
  input list<DAE.Statement> inStmts;
  output list<DAE.Statement> outStmts = {};
protected
  list<DAE.Statement> rest = inStmts;
  Option<DAE.Statement> first;
algorithm
  while not listEmpty(rest) loop
    (rest, first) := List.deleteMemberOnTrue(rest, rest, isUnreadAssignment);
    outStmts := Util.getOption(first) :: outStmts;
  end while;
  outStmts := listReverseInPlace(outStmts);
end orderSimultaneousAssignments;

protected function isUnreadAssignment
  "Returns true if no other statement in stmts reads what stmt assigns."
  input list<DAE.Statement> stmts;
  input DAE.Statement stmt;
  output Boolean unread = true;
protected
  DAE.Exp lhs, rhs;
  list<DAE.ComponentRef> crefs;
algorithm
  DAE.STMT_ASSIGN(exp1 = lhs) := stmt;
  crefs := Expression.extractCrefsFromExp(lhs);
  for other in stmts loop
    if not referenceEq(other, stmt) then
      DAE.STMT_ASSIGN(exp = rhs) := other;
      if List.any(crefs, function expHasRelatedCref(exp = rhs)) then
        unread := false;
        return;
      end if;
    end if;
  end for;
end isUnreadAssignment;

protected function makeDerivedAssignment
  "An assignment to the derivative of a cref with a variable index, which is an
   if-expression, becomes an if-statement. The index has a known value in each
   branch, which simplifies the right-hand side. Assignments to zero are removed."
  input DAE.Type ty;
  input DAE.Exp lhs;
  input DAE.Exp rhs;
  input DAE.ElementSource source;
  input Boolean isArray;
  output list<DAE.Statement> stmts;
protected
  DAE.Exp then_rhs, else_rhs;
algorithm
  stmts := match lhs
    local
      DAE.Exp cond, index, value;
    case _ guard Expression.isZero(lhs) then {};
    case DAE.IFEXP(expCond = cond as DAE.RELATION(exp1 = index, operator = DAE.EQUAL(), exp2 = value))
      algorithm
        (then_rhs, _) := Expression.replaceExp(rhs, index, value);
        (then_rhs, _) := ExpressionSimplify.simplify(then_rhs);
        (else_rhs, _) := Expression.replaceExp(rhs, cond, DAE.BCONST(false));
        (else_rhs, _) := ExpressionSimplify.simplify(else_rhs);
      then {DAE.STMT_IF(cond, makeDerivedAssignment(ty, lhs.expThen, then_rhs, source, isArray),
                        DAE.ELSE(makeDerivedAssignment(ty, lhs.expElse, else_rhs, source, isArray)), source)};
    case _ guard isArray then {DAE.STMT_ASSIGN_ARR(ty, lhs, rhs, source)};
    else {DAE.STMT_ASSIGN(ty, lhs, rhs, source)};
  end match;
end makeDerivedAssignment;

protected function makeAssignmentfromTuple
"Help function for differentiateStatements"
  input tuple<DAE.Exp, DAE.Exp> inTpl;
  input DAE.ElementSource source;
  input AvlTreePathFunction.Tree inFunctionTree;
  output Option<DAE.Statement> outStmt;
algorithm
  outStmt := match inTpl
    local
      DAE.Exp e1, e2;
      DAE.Type tp;

      case (e1 as DAE.CREF(ty=tp), e2)
        then SOME(DAE.STMT_ASSIGN(tp, e1, e2, source));

      case (e1 as DAE.CALL(), e2) guard( Expression.isRecordCall(e1, inFunctionTree))
        algorithm
          tp := Expression.typeof(e1);
        then SOME(DAE.STMT_ASSIGN(tp, e1, e2, source));

      case (e1, e2) guard Expression.isZero(e1)
        then NONE();

      // the time derivative of an output, der(x)
      case (e1 as DAE.CALL(path=Absyn.IDENT("der")), e2)
        then SOME(DAE.STMT_ASSIGN(Expression.typeof(e1), e1, e2, source));

  end match;
end makeAssignmentfromTuple;

// =============================================================================
// help functions for differentiation
//  - differentiateCrefs
//  - differentiateCalls
//  - differentiateBinary (e.g.: ADD, SUB, MUL, DIV, POW, ...
//
// =============================================================================

protected function differentiateCrefs
  input DAE.Exp inExp;   // in as DAE.CREF(_)
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output DAE.Exp outDiffedExp;
  output AvlTreePathFunction.Tree outFunctionTree;
protected
  constant Boolean debug = false;
algorithm
  if debug then print("\nDifferentiate Exp-Cref: "+ExpressionBasics.printExpStr(inExp)+
                      " w.r.t. "+ComponentReferenceBasics.printComponentRefStr(inDiffwrtCref)+"\n"); end if;
  (outDiffedExp, outFunctionTree) :=
    matchcontinue(inExp, inDiffwrtCref, inInputData, inDiffType)
    local

      BackendDAE.DifferentiationType diffType;
      Absyn.Path path;

      BackendDAE.Variables timevars;
      BackendDAE.Variables knvars;
      BackendDAE.Var var;
      BackendDAE.VarKind kind;

      list<BackendDAE.Var> scalarLst;
      DAE.Type tp, arrayType, compType;
      DAE.Exp e, e1, zero, one;
      DAE.Exp res, res1;
      DAE.ComponentRef cr, cr1;
      list<DAE.Exp> expl, expl_1, diffed_exps = {};

      list<DAE.Var> varLst;
      list<DAE.ComponentRef> scalarCrefs;

      String s1, s2, serr, se1, matrixName;

    //
    // This part contains general rules for differentation crefs
    //

    // case for records without expanding the record
    case ((DAE.CREF(componentRef = cr,ty = tp as DAE.T_COMPLEX(complexClassType=ClassInf.RECORD(_)))), _, BackendDAE.DIFFINPUTDATA(matrixName=SOME(matrixName)), BackendDAE.DIFFERENTIATION_FUNCTION())
      guard not isDependentVar(cr, inInputData)
      algorithm
        cr := ComponentReference.prependStringCref(BackendDAE.functionDerivativeNamePrefix, cr);
        cr := ComponentReference.prependStringCref(matrixName, cr);

        res := Expression.makeCrefExp(cr, tp);
      then
        (res, inFunctionTree);

    // case for Records
    case ((DAE.CREF(componentRef = cr,ty = tp as DAE.T_COMPLEX(varLst=varLst,complexClassType=ClassInf.RECORD(path)))), _, _, _)
      algorithm
        expl := List.map1(varLst,Expression.generateCrefsExpFromExpVar,cr);
        expl_1 := {};
        outFunctionTree := inFunctionTree;
        for comp in expl loop
          (e1, outFunctionTree) := differentiateExp(comp, inDiffwrtCref, inInputData, inDiffType, outFunctionTree, maxIter);
          compType := Expression.typeof(comp);
          if Expression.isZero(e1) and (Types.isString(compType) or Types.isBoolean(compType) or Types.isEnumeration(compType)) then
            // a String, Boolean or enumeration component has no derivative and
            // is differentiated to a real zero, which is not type correct in
            // its slot. Use a zero of its own type instead.
            // Only the constant is replaced, a differentiation that yields a
            // seed variable, as the Jacobian does, has to be kept as it is.
            e1 := zeroOfType(compType);
          end if;
          expl_1 := e1 :: expl_1;
        end for;
        res := DAE.CALL(path,listReverse(expl_1),DAE.CALL_ATTR(tp,false,false,false,false,DAE.NO_INLINE()));
      then
        (res, outFunctionTree);


   // case for array without expanding the array
   case (DAE.CREF(componentRef = cr,ty=tp as DAE.T_ARRAY()), _, BackendDAE.DIFFINPUTDATA(matrixName=SOME(matrixName)), BackendDAE.DIFFERENTIATION_FUNCTION())
      guard not isDependentVar(cr, inInputData)
      algorithm
        cr := ComponentReference.prependStringCref(BackendDAE.functionDerivativeNamePrefix, cr);
        cr := ComponentReference.prependStringCref(matrixName, cr);

        res := Expression.makeCrefExp(cr, tp);
      then
        (res, inFunctionTree);

    // case for arrays
    case ((e as DAE.CREF(ty = tp as DAE.T_ARRAY())), _, _, diffType)
      guard ( match diffType case BackendDAE.GENERIC_GRADIENT() then false; else true; end match )
        and List.all(Expression.arrayDimension(tp), Expression.dimensionKnown)
      algorithm
        true := Flags.isSet(Flags.NF_SCALARIZE); // only expand if scalarize
        (e1,true) := Expression.extendArrExp(e,false);
        (res, outFunctionTree) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      then
        (res, outFunctionTree);

    // let WILD() => WILD()
    case ((e as DAE.CREF(componentRef = DAE.WILD())), _, _, _)
      then
        (e, inFunctionTree);

    // D(x)/dx => 1
    case (DAE.CREF(componentRef = cr, ty = tp), _, _, _)
      algorithm
        true := ComponentReferenceBasics.crefEqual(cr, inDiffwrtCref);
        (one,_) := Expression.makeOneExpression(Expression.arrayDimension(tp));
      then
        (one, inFunctionTree);

    // D(y)/dx => 0
    case (DAE.CREF(ty = tp), _, _, BackendDAE.SIMPLE_DIFFERENTIATION())
      algorithm
        (zero,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));

      then
        (zero, inFunctionTree);

    // D(y)/dx => 0
    case (DAE.CREF(ty = tp), _, _, BackendDAE.DIFF_FULL_JACOBIAN())
      algorithm
        (zero,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (zero, inFunctionTree);

    // Constants, known variables, parameters and discrete variables have a 0-derivative, not the inputs
    case ((DAE.CREF(componentRef = cr, ty = tp)), _, BackendDAE.DIFFINPUTDATA(knownVars=SOME(knvars)), _)
      algorithm
        //print("\nExp-Cref\n known vars: " + ExpressionBasics.printExpStr(e));
        (var,_) := BackendVariable.getVarSingle(cr, knvars);
        false := BackendVariable.isVarOnTopLevelAndInput(var);
        (zero,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (zero, inFunctionTree);

    // d(discrete)/d(x) = 0
    case ((DAE.CREF(componentRef = cr,ty = tp)), _, BackendDAE.DIFFINPUTDATA(allVars=SOME(timevars)), BackendDAE.DIFFERENTIATION_TIME())
      algorithm
        (BackendDAE.VAR(varKind = kind),_) := BackendVariable.getVarSingle(cr, timevars);
        //print("\nExp-Cref\n known vars: " + ComponentReferenceBasics.printComponentRefStr(cr));
        true := listMember(kind,{BackendDAE.DISCRETE()}) or not Types.isReal(tp);
        (zero,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (zero, inFunctionTree);
    //
    // This part contains special rules for DIFFERENTIATION_TIME()
    //

    // special rule for DUMMY_STATES, they become DUMMY_DER
    case ((DAE.CREF(componentRef = cr,ty = tp)), _, BackendDAE.DIFFINPUTDATA(dependenentVars=SOME(timevars)), BackendDAE.DIFFERENTIATION_TIME())
      algorithm
        (var,_) := BackendVariable.getVarSingle(cr, timevars);
        true := BackendVariable.isDummyStateVar(var);
        cr := ComponentReference.crefPrefixDer(cr);
        res := Expression.makeCrefExp(cr, tp);
      then
        (res, inFunctionTree);

    // Continuous-time variables (and for shared eq-systems, also unknown variables: keep them as-they-are)
    case ((e as DAE.CREF(componentRef = cr,ty = tp)), _, BackendDAE.DIFFINPUTDATA(dependenentVars=SOME(timevars)), BackendDAE.DIFFERENTIATION_TIME())
      algorithm
        //({BackendDAE.VAR(varKind = BackendDAE.STATE(index=_))},_) = BackendVariable.getVar(cr, timevars);
        BackendVariable.getVarSingle(cr, timevars);
        res := DAE.CALL(Absyn.IDENT("der"),{e},DAE.CALL_ATTR(tp,false,true,false,false,DAE.NO_INLINE()));
      then
        (res, inFunctionTree);

    // array element with variable indices, e.g. x[i] in a for loop, if all the elements are of the same kind
    case ((e as DAE.CREF(componentRef = cr,ty = tp)), _, BackendDAE.DIFFINPUTDATA(dependenentVars=SOME(timevars)), BackendDAE.DIFFERENTIATION_TIME())
      guard ComponentReference.crefIsScalarWithVariableSubs(cr)
      algorithm
        (scalarLst, _) := BackendVariable.getVar(cr, timevars);
        if not Types.isReal(tp) or List.all(scalarLst, BackendVariable.isVarDiscrete) then
          (res,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
        elseif List.all(scalarLst, BackendVariable.isDummyStateVar) then
          res := Expression.makeCrefExp(ComponentReference.crefPrefixDer(cr), tp);
        else
          false := List.any(scalarLst, BackendVariable.isVarDiscrete) or List.any(scalarLst, BackendVariable.isDummyStateVar);
          res := DAE.CALL(Absyn.IDENT("der"),{e},DAE.CALL_ATTR(tp,false,true,false,false,DAE.NO_INLINE()));
        end if;
      then
        (res, inFunctionTree);

    //
    // This part contains special rules for DIFFERENTIATION_FUNCTION()
    //
    // dependenent variable cref without subscript
    case ((e as DAE.CREF(componentRef = cr,ty=tp)), _, BackendDAE.DIFFINPUTDATA(dependenentVars=SOME(timevars)), BackendDAE.DIFFERENTIATION_FUNCTION())
      algorithm
        cr1 := ComponentReferenceBasics.crefStripLastSubs(cr);
        BackendVariable.getVar(cr1, timevars);
      then
        (makeZeroOfCref(e, tp), inFunctionTree);

    // dependenent variable cref
    case ((e as DAE.CREF(componentRef = cr,ty=tp)), _, BackendDAE.DIFFINPUTDATA(dependenentVars=SOME(timevars)), BackendDAE.DIFFERENTIATION_FUNCTION())
      algorithm
        BackendVariable.getVar(cr, timevars);
      then
        (makeZeroOfCref(e, tp), inFunctionTree);

    // component of a dependent record
    case ((e as DAE.CREF(componentRef = cr as DAE.CREF_QUAL(),ty=tp)), _, BackendDAE.DIFFINPUTDATA(dependenentVars=SOME(timevars)), BackendDAE.DIFFERENTIATION_FUNCTION())
      algorithm
        cr1 := ComponentReference.crefStripSubs(ComponentReferenceBasics.crefFirstCref(cr));
        BackendVariable.getVar(cr1, timevars);
      then
        (makeZeroOfCref(e, tp), inFunctionTree);

    // all other variable crefs are needed to differentiate
    case ((DAE.CREF(componentRef = cr,ty=tp)), _, BackendDAE.DIFFINPUTDATA(matrixName=SOME(matrixName)), BackendDAE.DIFFERENTIATION_FUNCTION())
      algorithm
        cr := ComponentReference.prependStringCref(BackendDAE.functionDerivativeNamePrefix, cr);
        cr := ComponentReference.prependStringCref(matrixName, cr);
        res := Expression.makeCrefExp(cr, tp);
      then
        (res, inFunctionTree);

    //
    // This part contains special rules for GENERIC_GRADIENT()
    //
    case (DAE.CREF(ty=tp), DAE.CREF_IDENT(ident="$"), _, BackendDAE.GENERIC_GRADIENT())
      algorithm
          (res,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (res, inFunctionTree);

    // d(u[k])/d(x) => if k == 1 then d(u[1])/d(x) elseif ... else d(u[n])/d(x)
    case (DAE.CREF(componentRef = cr, ty = tp), _, _, BackendDAE.GENERIC_GRADIENT())
      guard hasVariableIndex(cr)
      algorithm
        (e, expl, scalarCrefs) := expandFirstVariableIndex(cr);
        outFunctionTree := inFunctionTree;
        diffed_exps := {};
        for cref in scalarCrefs loop
          (res1, outFunctionTree) := differentiateCrefs(Expression.makeCrefExp(cref, tp), inDiffwrtCref, inInputData, inDiffType, outFunctionTree, maxIter);
          diffed_exps := res1 :: diffed_exps;
        end for;
        res :: diffed_exps := diffed_exps;
        _ :: expl := listReverse(expl);
        for i in expl loop
          res1 :: diffed_exps := diffed_exps;
          res := DAE.IFEXP(DAE.RELATION(e, DAE.EQUAL(Expression.typeof(e)), i, -1, NONE()), res1, res);
        end for;
      then
        (res, outFunctionTree);

    // d(x)/d(x) => generate seed variables
    case ((DAE.CREF(componentRef = cr,ty = tp)), _, BackendDAE.DIFFINPUTDATA(independenentVars=SOME(timevars),matrixName=SOME(matrixName)), BackendDAE.GENERIC_GRADIENT())
      algorithm
        //true = List.isMemberOnTrue(cr, diffCref, ComponentReferenceBasics.crefEqual);
        (scalarLst, _) := BackendVariable.getVar(cr, timevars);
        // fix for ticket #7550
        // if not all elements (but some of them) are iteration variables
        // we scalarize the cref and treat them individually. afterwards
        // thread them to an DAE.ARRAY()
        arrayType := ComponentReference.crefTypeFull(cr);
        if not listEmpty(scalarLst) and listLength(scalarLst) <> Types.getDimensionProduct(arrayType) then
          scalarCrefs := ComponentReference.expandCref(cr, true);
          outFunctionTree := inFunctionTree;
          for cref in scalarCrefs loop
            (res1, outFunctionTree) := differentiateCrefs(Expression.crefExp(cref), inDiffwrtCref, inInputData, inDiffType, outFunctionTree, maxIter);
            diffed_exps := res1 :: diffed_exps;
          end for;
          res := Expression.listToArray(listReverse(diffed_exps), TypesDump.getDimensions(arrayType));
        else
          cr := createSeedCrefName(cr, matrixName);
          res := DAE.CREF(cr, tp);
        end if;

      then
        (res, inFunctionTree);


    // d(x)/d(z) = CREF(d(x)/d(dummy))
    case (DAE.CREF(componentRef=cr, ty=tp), _, BackendDAE.DIFFINPUTDATA(allVars=SOME(timevars),matrixName=SOME(matrixName)), BackendDAE.GENERIC_GRADIENT())
      algorithm
        (var::_, _) := BackendVariable.getVar(cr, timevars);
        //Take care! state means => der(state)
        false := BackendVariable.isStateVar(var);

        cr := ComponentReference.createDifferentiatedCrefName(cr, inDiffwrtCref, matrixName);
        res := DAE.CREF(cr, tp);
      then
        (res, inFunctionTree);

    // d(x)/d(z) = CREF(d(x)/d(dummy))
    case (DAE.CREF(componentRef=cr, ty=tp), _, BackendDAE.DIFFINPUTDATA(dependenentVars=SOME(timevars),matrixName=SOME(matrixName)), BackendDAE.GENERIC_GRADIENT())
      algorithm
        (var::_, _) := BackendVariable.getVar(cr, timevars);
        //Take care! state means => der(state)
        false := BackendVariable.isStateVar(var);

        cr := ComponentReference.createDifferentiatedCrefName(cr, inDiffwrtCref, matrixName);
        res := DAE.CREF(cr, tp);
      then
        (res, inFunctionTree);

    // d(state)/d(x) = 0
    // d(input)/d(x) = 0
    // d(all other)/d(x) = 0
    case (DAE.CREF(ty=tp), _, _, BackendDAE.GENERIC_GRADIENT())
      algorithm
        (zero, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (zero, inFunctionTree);

    // fallback case -> not known cref results in zero
    // D(y)/dx => 0
    case (DAE.CREF(componentRef = cr, ty = tp), _, _, BackendDAE.DIFFERENTIATION_TIME())
      guard not (ComponentReference.crefIsScalarWithVariableSubs(cr) and isDependentVar(cr, inInputData))
      algorithm
        (zero,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (zero, inFunctionTree);

   else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        s1 := ExpressionBasics.printExpStr(inExp);
        se1 := TypesDump.printTypeStr(Expression.typeof(inExp));
        s2 := ComponentReferenceBasics.printComponentRefStr(inDiffwrtCref);
        serr := stringAppendList({"\n- differentiateCrefs ",s1," type:", se1 ," w.r.t: ",s2," failed\n"});
        Debug.trace(serr);
      then
        fail();
  end matchcontinue;
  if debug then print("Differentiate-ExpCref-result: " + ExpressionBasics.printExpStr(outDiffedExp) + "\n"); end if;
end differentiateCrefs;

public function createDiffedCrefName
  input DAE.ComponentRef inCref;
  input String inMatrixName;
  output DAE.ComponentRef outCref;
protected
 list<DAE.Subscript> subs;
algorithm
  subs := ComponentReference.crefLastSubs(inCref);

  outCref := ComponentReferenceBasics.crefStripLastSubs(inCref);

  outCref := ComponentReference.prependStringCref(BackendDAE.functionDerivativeNamePrefix, outCref);
  outCref := ComponentReference.prependStringCref(inMatrixName, outCref);
  outCref := ComponentReference.crefSetLastSubs(outCref, subs);
  outCref := ComponentReference.crefSetLastType(outCref, ComponentReference.crefLastType(inCref));
end createDiffedCrefName;

public function createSeedCrefName
  input DAE.ComponentRef inCref;
  input String inMatrixName;
  output DAE.ComponentRef outCref;
protected
  list<DAE.Subscript> subs;
  constant Boolean debug = false;
algorithm
  if debug then print("inCref: " + ComponentReferenceBasics.printComponentRefStr(inCref) +"\n"); end if;
  if debug then print("after full type  " + TypesDump.printTypeStr(ComponentReference.crefTypeConsiderSubs(inCref)) + "\n"); end if;
  subs := ComponentReference.crefLastSubs(inCref);
  outCref := ComponentReferenceBasics.crefStripLastSubs(inCref);
  outCref := ComponentReference.crefSetLastType(outCref, DAE.T_UNKNOWN_DEFAULT);
  outCref := ComponentReference.joinCrefs(outCref, ComponentReferenceBasics.makeCrefIdent("Seed" + inMatrixName, DAE.T_UNKNOWN_DEFAULT, {}));
  if debug then print("after join: " + ComponentReferenceBasics.printComponentRefListStr(ComponentReference.expandCref(outCref, true)) + "\n"); end if;
  outCref := ComponentReference.crefSetLastSubs(outCref, subs);
  outCref := ComponentReference.crefSetLastType(outCref, ComponentReference.crefLastType(inCref));
  if debug then print("outCref: " + ComponentReferenceBasics.printComponentRefStr(outCref) +"\n"); end if;
end createSeedCrefName;

protected function isVariableIndex
  input DAE.Subscript sub;
  output Boolean b;
algorithm
  b := match sub
    case DAE.INDEX() then not Expression.subscriptConstant(sub);
    else false;
  end match;
end isVariableIndex;

protected function hasVariableIndex
  input DAE.ComponentRef cr;
  output Boolean b;
algorithm
  b := match cr
    case DAE.CREF_IDENT() then List.any(cr.subscriptLst, isVariableIndex);
    case DAE.CREF_QUAL() then List.any(cr.subscriptLst, isVariableIndex) or hasVariableIndex(cr.componentRef);
    else false;
  end match;
end hasVariableIndex;

protected function expandFirstVariableIndex
  "Returns the first index of the cref that is not a literal, the values of its
   dimension, and the cref with the index replaced by each of the values."
  input DAE.ComponentRef inCref;
  output DAE.Exp index;
  output list<DAE.Exp> values;
  output list<DAE.ComponentRef> crefs;
protected
  list<list<DAE.Subscript>> subsl;
algorithm
  (index, values, crefs) := match inCref
    case DAE.CREF_IDENT() guard List.any(inCref.subscriptLst, isVariableIndex)
      algorithm
        (index, values, subsl) := expandFirstVariableIndexSubs(inCref.subscriptLst, inCref.identType);
      then (index, values, list(DAE.CREF_IDENT(inCref.ident, inCref.identType, s) for s in subsl));
    case DAE.CREF_QUAL() guard List.any(inCref.subscriptLst, isVariableIndex)
      algorithm
        (index, values, subsl) := expandFirstVariableIndexSubs(inCref.subscriptLst, inCref.identType);
      then (index, values, list(DAE.CREF_QUAL(inCref.ident, inCref.identType, s, inCref.componentRef) for s in subsl));
    case DAE.CREF_QUAL()
      algorithm
        (index, values, crefs) := expandFirstVariableIndex(inCref.componentRef);
      then (index, values, list(DAE.CREF_QUAL(inCref.ident, inCref.identType, inCref.subscriptLst, cr) for cr in crefs));
  end match;
end expandFirstVariableIndex;

protected function expandFirstVariableIndexSubs
  input list<DAE.Subscript> inSubs;
  input DAE.Type inType;
  output DAE.Exp index;
  output list<DAE.Exp> values;
  output list<list<DAE.Subscript>> outSubs;
protected
  Integer pos;
algorithm
  pos := List.positionOnTrue(inSubs, isVariableIndex);
  DAE.INDEX(exp = index) := listGet(inSubs, pos);
  values := list(Expression.getSubscriptExp(s) for s in Expression.expandDimension(listGet(TypesDump.getDimensions(inType), pos)));
  false := listEmpty(values);
  outSubs := list(List.replaceAt(DAE.INDEX(v), pos, inSubs) for v in values);
end expandFirstVariableIndexSubs;

protected function differentiateCalls
"
function: differentiateCalls
"
  input DAE.Exp inExp;   // in as DAE.CALL(_)
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output DAE.Exp outDiffedExp;
  output AvlTreePathFunction.Tree outFunctionTree;
protected
  constant Boolean debug = false;
algorithm
  if debug then print("\nDifferentiate Exp-Call: "+ExpressionBasics.printExpStr(inExp)+
                      " w.r.t. "+ComponentReferenceBasics.printComponentRefStr(inDiffwrtCref)+"\n"); end if;

  (outDiffedExp, outFunctionTree) :=
    match(inExp, inDiffwrtCref, inInputData, inDiffType)
    local

      Absyn.Path path;

      BackendDAE.Variables timevars;

      DAE.CallAttributes attr;
      DAE.ComponentRef cr, cj;
      DAE.Exp e, e1, zero;
      DAE.Exp res, actual, simplified;
      DAE.Type tp;
      AvlTreePathFunction.Tree funcs;

      Integer i;

      list<DAE.Exp> expl;


      String s1, s2, serr, matrixName, name;

    // differentiate homotopy
    case (DAE.CALL(path=Absyn.IDENT(name="homotopy"), expLst={actual, simplified}), _, _, _) algorithm
      (e1, funcs) := differentiateExp(actual, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      (_, funcs) := differentiateExp(simplified, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
    then (e1, funcs);

    /* with previous are the actaully states marked in synchronous */
    case (DAE.CALL(path=Absyn.IDENT(name = "previous"), expLst = {DAE.CREF(componentRef=cr, ty=tp)}), _, BackendDAE.DIFFINPUTDATA(independenentVars=SOME(timevars),matrixName=SOME(matrixName)), BackendDAE.GENERIC_GRADIENT()) algorithm

      cr := ComponentReferenceBasics.makeCrefQual(DAE.previousNamePrefix, tp, {}, cr);
      if BackendVariable.containsCref(cr, timevars) then
        res := DAE.CREF(createSeedCrefName(cr, matrixName), tp);
      else
        res := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      end if;
    then (res, inFunctionTree);

    /* these only depend on the clock */
    case (DAE.CALL(path=Absyn.IDENT(name), attr=DAE.CALL_ATTR(ty=tp)), _, _, _)
      guard name == "interval" or name == "firstTick"
      algorithm
        (zero,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (zero, inFunctionTree);

    case (DAE.CALL(path = path as Absyn.IDENT(name = "der"),expLst = {e},attr=attr), _, _, BackendDAE.DIFFERENTIATION_TIME())
      then
        (DAE.CALL(path,{e,DAE.ICONST(2)},attr),  inFunctionTree);

    case (DAE.CALL(path = (path as Absyn.IDENT(name = "der")),expLst = {e,DAE.ICONST(i)},attr=attr), _, _, BackendDAE.DIFFERENTIATION_TIME())
      algorithm
        i := i + 1;
      then
        (DAE.CALL(path,{e,DAE.ICONST(i)},attr), inFunctionTree);

    // special case for daeMode:
    // der(x) gets differentiated to $cj * x.Seed
    // (cj aka alpha, provided by the dae mode integrator)
    case (DAE.CALL(path = Absyn.IDENT(name = "der"),expLst = {e}), _, BackendDAE.DIFFINPUTDATA(matrixName=SOME(matrixName)), BackendDAE.GENERIC_GRADIENT(true))
      algorithm
        cj := DAE.CREF_IDENT(SymbolicJacobianUtil.DAE_CJ, DAE.T_REAL_DEFAULT, {});
        cr := Expression.expCref(e);
        tp := Expression.typeof(e);
        cr := createSeedCrefName(cr, matrixName);
        res := Expression.makeCrefExp(cr, tp);
        res := DAE.BINARY(Expression.makeCrefExp(cj, DAE.T_REAL_DEFAULT), DAE.MUL(DAE.T_REAL_DEFAULT), res);
      then
        (res, inFunctionTree);

    case (DAE.CALL(path=Absyn.IDENT(name = "der"),expLst = {e}), _, BackendDAE.DIFFINPUTDATA(matrixName=SOME(matrixName)), _)
      algorithm
        cr := Expression.expCref(e);
        tp := Expression.typeof(e);
        cr := ComponentReference.crefPrefixDer(cr);
        cr := ComponentReference.createDifferentiatedCrefName(cr, inDiffwrtCref, matrixName);
        res := Expression.makeCrefExp(cr, tp);

        if ComponentReferenceBasics.crefEqual(DAE.CREF_IDENT("$",DAE.T_REAL_DEFAULT,{}), inDiffwrtCref) then
          (res,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
        end if;
      then
        (res, inFunctionTree);

    /* Differentiate with respect to DAE.CREF_IDENT(ident="$") demands zero expressions */
    case (DAE.CALL(path=Absyn.IDENT(name = "der"),expLst = {e}), DAE.CREF_IDENT(ident="$"), _, _)
      algorithm
        (zero,_) := Expression.makeZeroExpression(Expression.arrayDimension(Expression.typeof(e)));
      then
        (zero,  inFunctionTree);

    /* Exclude records here, they are handled component-wise in differentiateFunctionCall
       and builtin function are handled in differentiateCall* */
    case (e as DAE.CALL(attr=DAE.CALL_ATTR(ty=tp,builtin=false)), DAE.CREF_IDENT(ident="$"), _, _)
      guard ( not Expression.isRecordCall(e, inFunctionTree) )
      algorithm
        (zero,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (zero, inFunctionTree);

    case (e as DAE.CALL(attr=DAE.CALL_ATTR(ty=tp,builtin=false)), _, _, BackendDAE.DIFF_FULL_JACOBIAN())
      guard not (Expression.isRecordCall(e, inFunctionTree) or expHasRelatedCref(e, inDiffwrtCref))
      algorithm
        (zero,_) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (zero, inFunctionTree);

    // differentiate builtin calls with 1 argument
    case (DAE.CALL(path=Absyn.IDENT(name),attr=DAE.CALL_ATTR(builtin=true),expLst={e}), _, _, _)
      algorithm
        (res,  funcs) := differentiateCallExp1Arg(name, e, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      then (res,  funcs);

    // differentiate builtin calls with N arguments with match
    // der(arctan2(y,0)) = der(sign(y)*pi/2) = 0
    case (DAE.CALL(path=Absyn.IDENT("atan2"),attr=DAE.CALL_ATTR(builtin=true),expLst={_,e1 as  DAE.RCONST(real=0.0)}), _, _, _)
      then
        (e1,  inFunctionTree);

    // differentiate builtin calls with N arguments as match
    case (DAE.CALL(path=Absyn.IDENT(name),attr=(attr as DAE.CALL_ATTR(builtin=true)),expLst= (expl as (_::_::_))), _, _, _)
      algorithm
        (res,  funcs) := differentiateCallExpNArg(name, expl, attr, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      then (res,  funcs);

    case (e as DAE.CALL(), _, _, _)
      algorithm
        (e1, funcs) := differentiateFunctionCall(e, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (e1,_,_,_) := Inline.inlineExp(e1,(SOME(funcs),{DAE.NORM_INLINE()}),DAE.emptyElementSource/*TODO:Can we propagate source?*/);
      then
        (e1, funcs);
/*
    case (e as DAE.CALL(expLst = _), _, _, _, _)
      algorithm
        Error.addMessage(Error.NON_EXISTING_DERIVATIVE, {ExpressionBasics.printExpStr(e), ComponentReferenceBasics.printComponentRefStr(inDiffwrtCref)});
      then
        fail();
*/
    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        s1 := ExpressionBasics.printExpStr(inExp);
        s2 := ComponentReferenceBasics.printComponentRefStr(inDiffwrtCref);
        serr := stringAppendList({"\n- Function differentiateCalls failed. differentiateExp ",s1," w.r.t: ",s2," failed\n"});
        Debug.trace(serr);
      then
        fail();
  end match;
  if debug then print("Differentiate-ExpCall-result: " + ExpressionBasics.printExpStr(outDiffedExp) + "\n"); end if;
end differentiateCalls;

protected function expHasRelatedCref
  "Returns true if the expression contains a cref that is cr, an array or
   record containing cr, or a part of cr, ignoring subscripts."
  input DAE.Exp exp;
  input DAE.ComponentRef cr;
  output Boolean hasCref;
algorithm
  (_, hasCref) := Expression.traverseExpTopDown(exp, function expHasRelatedCrefWork(cr = cr), false);
end expHasRelatedCref;

protected function expHasRelatedCrefWork
  input output DAE.Exp exp;
  output Boolean cont;
  input output Boolean hasCref;
  input DAE.ComponentRef cr;
algorithm
  if not hasCref then
    hasCref := match exp
      case DAE.CREF() then ComponentReferenceBasics.crefEqualWithoutSubs(exp.componentRef, cr) or
                           ComponentReferenceBasics.crefPrefixOfIgnoreSubscripts(cr, exp.componentRef) or
                           (Types.isArray(exp.ty) or Types.isComplexType(exp.ty)) and
                           ComponentReferenceBasics.crefPrefixOfIgnoreSubscripts(exp.componentRef, cr);
      else false;
    end match;
  end if;
  cont := not hasCref;
end expHasRelatedCrefWork;

protected function differentiateCallExp1Arg
  "This function differentiates built-in call expressions with 1 argument
  with respect to a given variable,given as third argument."
  input String name;
  input DAE.Exp exp;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFuncs;
  input Integer maxIter;
  output DAE.Exp outDiffedExp;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  (outDiffedExp,outFunctionTree) := match (name, exp)
    local
      DAE.Exp exp_1,exp_2;
      AvlTreePathFunction.Tree funcs;
      DAE.Type tp;

    case ("pre",_) algorithm
      tp := Expression.typeof(exp);
      exp_1 := Expression.makeZeroExpression(Expression.arrayDimension(tp));
    then (exp_1, inFuncs);

    case ("previous",_) algorithm
      tp := Expression.typeof(exp);
      exp_1 := Expression.makeZeroExpression(Expression.arrayDimension(tp));
    then (exp_1, inFuncs);

    case ("$getPart",_) algorithm
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
    then (exp_1, funcs);

    case ("noEvent",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData, inDiffType, inFuncs, maxIter);
        exp_1 := Expression.makePureBuiltinCall("noEvent", {exp_1}, tp);
      then (exp_1, funcs);

    // diff(sin(x)) = cos(x)*der(x)
    case ("sin",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("cos", {exp}, tp);
      then (DAE.BINARY(exp_2, DAE.MUL(tp), exp_1), funcs);

    // diff(cos(x)) = -sin(x)*der(x)
    case ("cos",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("sin", {exp}, tp);
      then (DAE.BINARY(DAE.UNARY(DAE.UMINUS(tp),exp_2), DAE.MUL(tp), exp_1), funcs);

    // diff(tan(x)) = (2*der(x)/(cos(2*x)+1))
    case ("tan",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("cos", {DAE.BINARY(DAE.RCONST(2.0),DAE.MUL(tp),exp)}, tp);
      then
        (DAE.BINARY(
          DAE.BINARY(DAE.RCONST(2.0), DAE.MUL(tp), exp_1), DAE.DIV(tp),
          DAE.BINARY(exp_2, DAE.ADD(tp), DAE.RCONST(1.0))), funcs);

    // der(arcsin(x)) = der(x)/sqrt(1-x^2)
    case ("asin",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("sqrt", {DAE.BINARY(DAE.RCONST(1.0),DAE.SUB(tp),DAE.BINARY(exp,DAE.MUL(tp),exp))}, tp);
      then (DAE.BINARY(exp_1,DAE.DIV(tp),exp_2), funcs);

    // der(arccos(x)) = -der(x)/sqrt(1-x^2)
    case ("acos",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("sqrt", {DAE.BINARY(DAE.RCONST(1.0),DAE.SUB(tp),DAE.BINARY(exp,DAE.MUL(tp),exp))}, tp);
      then (DAE.UNARY(DAE.UMINUS(tp),DAE.BINARY(exp_1,DAE.DIV(tp),exp_2)), funcs);

    // der(arctan(x)) = der(x)/(1+x^2)
    case ("atan",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
      then (DAE.BINARY(exp_1,DAE.DIV(tp),DAE.BINARY(DAE.RCONST(1.0),DAE.ADD(tp),DAE.BINARY(exp,DAE.MUL(tp),exp))), funcs);

    // der(sinh(x)) => der(x)sinh(x)
    case ("sinh",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("cosh",{exp},tp);
      then (DAE.BINARY(exp_1,DAE.MUL(tp),exp_2), funcs);

    // der(cosh(x)) => der(x)sinh(x)
    case ("cosh",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("sinh",{exp},tp);
      then (DAE.BINARY(exp_1,DAE.MUL(tp),exp_2), funcs);

    // der(tanh(x)) = der(x) / cosh(x)^2
    case ("tanh",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType, inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("cosh", {exp}, tp);
      then (DAE.BINARY(exp_1, DAE.DIV(tp),
                      DAE.BINARY(exp_2, DAE.POW(tp, true), DAE.RCONST(2.0))), funcs);

    // diff(exp(x)) = der(x)*exp(x)
    case ("exp",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("exp",{exp},tp);
      then (DAE.BINARY(exp_2, DAE.MUL(tp), exp_1), funcs);

    // diff(log(x)) = der(x)/x
    case ("log",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
      then
        (DAE.BINARY(exp_1, DAE.DIV(tp), exp), funcs);

    // diff(log10(x)) = der(x)/(x*log(10))
    case ("log10",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("log",{DAE.RCONST(10.0)},tp);
      then
        (DAE.BINARY(exp_1, DAE.DIV(tp),
          DAE.BINARY(exp, DAE.MUL(tp), exp_2)), funcs);

    // diff(sqrt(x)) = der(x)/(2*sqrt(x))
    case ("sqrt",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("sqrt",{exp},tp);
      then
        (DAE.BINARY(exp_1, DAE.DIV(tp),
          DAE.BINARY(DAE.RCONST(2.0), DAE.MUL(tp), exp_2)), funcs);

    // der(abs(x)) = sign(x)der(x)
    case ("abs",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("sign",{exp}, tp);
      then (DAE.BINARY(exp_2, DAE.MUL(tp), exp_1), funcs);

    case ("sign",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then (exp_1, inFuncs);

    case ("transpose",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("transpose",{exp_1},tp);
      then
       (exp_2, funcs);

    case ("sum",_)
      algorithm
        tp := Types.arrayElementType(Expression.typeof(exp));
        (exp_1, funcs) := differentiateExp(exp, inDiffwrtCref, inInputData,inDiffType,inFuncs, maxIter);
        exp_2 := Expression.makePureBuiltinCall("sum",{exp_1},tp);
      then
       (exp_2, funcs);

    case ("max",_)
      algorithm
        tp := Types.arrayElementType(Expression.typeof(exp));
        exp_1 := createFromNCall2ArgsCall("max", Expression.arrayElements(exp), tp);
        (exp_2, funcs) := differentiateExp(exp_1, inDiffwrtCref, inInputData, inDiffType, inFuncs, maxIter);
      then
       (exp_2, funcs);

    case ("min",_)
      algorithm
        tp := Types.arrayElementType(Expression.typeof(exp));
        exp_1 := createFromNCall2ArgsCall("min", Expression.arrayElements(exp), tp);
        (exp_2, funcs) := differentiateExp(exp_1, inDiffwrtCref, inInputData, inDiffType, inFuncs, maxIter);
      then
       (exp_2, funcs);

    case ("floor",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
       (exp_1, inFuncs);

    case ("ceil",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
       (exp_1, inFuncs);

    case ("integer",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
       (exp_1, inFuncs);

    case ("Integer",_)
      algorithm
        tp := Expression.typeof(exp);
        (exp_1, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
       (exp_1, inFuncs);

  end match;
end differentiateCallExp1Arg;

protected function createFromNCall2ArgsCall
  input String funcName;
  input list<DAE.Exp> expl;
  input DAE.Type tp;
  output DAE.Exp result;
protected
  list<DAE.Exp> rest;
algorithm
 result::rest := expl;
 // an array element means that the argument could not be expanded
 false := Types.isArray(Expression.typeof(result));
 for elem in rest loop
   result := Expression.makePureBuiltinCall(funcName,{result,elem},tp);
 end for;
end createFromNCall2ArgsCall;

protected function differentiateCallExpNArg "
  This function differentiates built-in call expressions with N argument
  with respect to a given variable,given as third argument."
  input String name;
  input list<DAE.Exp> inExpl;
  input DAE.CallAttributes inAttr;
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output DAE.Exp outDiffedExp;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  (outDiffedExp,outFunctionTree) := match(name,inExpl,inAttr)
    local
      DAE.Exp e, e1, e2, e3, e4, etmp;
      DAE.Exp res, res1, res2;
      DAE.Type tp;
      AvlTreePathFunction.Tree funcs;
      Integer i;

    case ("smooth",{DAE.ICONST(i),e2}, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, funcs) := differentiateExp(e2,inDiffwrtCref,inInputData,inDiffType,inFunctionTree, maxIter);
        e1 := DAE.ICONST(i-1);
        res2 := match inDiffType
          case _ guard intGe(i,1) then Expression.makePureBuiltinCall("smooth", {e1, res1}, tp);
          case BackendDAE.DIFFERENTIATION_TIME() then res1;
          // the relations in smooth are not held, so the Jacobian must not hold them
          else Expression.makeNoEvent(res1);
        end match;
      then
        (res2, funcs);

    // der(atan2(y,x)) = (x*der(y) - y*der(x))/(x^2+y^2), 0 at (0,0)
    case ("atan2",{e,e1}, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res, funcs) := differentiateExp(e, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (res1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
        res1 := Expression.expSub(Expression.expMul(e1, res), Expression.expMul(e, res1));
        e2 := Expression.expAdd(Expression.expMul(e, e), Expression.expMul(e1, e1));
        res2 := Expression.addNoEventToRelations(DAE.IFEXP(DAE.RELATION(e2,DAE.EQUAL(tp),DAE.RCONST(0.0),-1,NONE()),
                DAE.RCONST(0.0),
                Expression.makeDiv(res1, e2)));
      then
        (res2,  funcs);

    // der(semiLinear(x,a,b)) = if (x>=0) then a*x else b*x -> if (x>=0) then da*x+a*dx else db*x+b*dx
    case ("semiLinear", {e,e1,e2}, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res, funcs) := differentiateExp(e, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (res1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
        (res2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
        res1 := Expression.expAdd(Expression.expMul(res1, e),Expression.expMul(e1, res));
        res2 := Expression.expAdd(Expression.expMul(res2, e),Expression.expMul(e2, res));
        (res, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
        res := DAE.RELATION(e, DAE.GREATEREQ(tp), res, -1, NONE());
      then
        (DAE.IFEXP(res, res1, res2), funcs);

    case ("cross", {e1,e2}, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (res2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
        res2 := Expression.makePureBuiltinCall("cross",{e1,res2},tp);
        res1 := Expression.makePureBuiltinCall("cross",{res1,e2},tp);
      then
        (DAE.BINARY(res2, DAE.ADD_ARR(tp), res1), funcs);

    case ("promote", {e1,e2}, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      then
        (Expression.makePureBuiltinCall("promote", {res1, e2}, tp), funcs);

    case ("max", {e1,e2}, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (res2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.IFEXP(DAE.CALL(Absyn.IDENT("noEvent"),{DAE.RELATION(e1,DAE.GREATER(tp),e2,-1,NONE())},DAE.callAttrBuiltinBool), res1, res2), funcs);

    case ("min", {e1,e2}, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (res2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.IFEXP(DAE.CALL(Absyn.IDENT("noEvent"),{DAE.RELATION(e1,DAE.LESS(tp),e2,-1,NONE())},DAE.callAttrBuiltinBool), res1, res2), funcs);

    // diff(div(e1,e2)) = diff(if noEvent(e1 > 0) then floor(e1/e2) else ceil(e1/e2)) = 0.0;
    case ("div", {_,_}, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (res1, inFunctionTree);

    // diff(mod(e1,e2)) = diff(e1 - e2*floor(e1/e2))
    case ("mod", {e1,e2}, DAE.CALL_ATTR(ty=tp))
      algorithm
        etmp := Expression.makePureBuiltinCall("floor", {DAE.BINARY(e1, DAE.DIV(tp), e2)}, tp);
        e := DAE.BINARY(e1, DAE.SUB(tp), DAE.BINARY(e2, DAE.MUL(tp),  etmp));
        (res1, funcs) := differentiateExp(e, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      then
        (res1, funcs);

    // diff(rem(e1,e2)) = diff(e1 -div(e1,e2)*e2)
    case ("rem", {e1,e2}, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      then
        (res1, funcs);

    case ("delay", {_, e2, e3, e4}, DAE.CALL_ATTR(ty=tp))
      algorithm
        res1 := match inDiffType
          case BackendDAE.DIFFERENTIATION_TIME()  then DAE.RCONST(1.0);
                                                  else DAE.RCONST(0.0);
        end match;
        (res2, funcs) := differentiateExp(e3, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        res2 := DAE.BINARY(res1, DAE.SUB(tp), res2);
        (res2, _) := ExpressionSimplify.simplify(res2);
        if Expression.isZero(res2) then
          res := Expression.makeZeroExpression(Expression.arrayDimension(tp));
        else
          // differentiate delayed expression w.r.t. time
          (e, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, BackendDAE.DIFFERENTIATION_TIME(), funcs, maxIter);
          e := DAE.CALL(Absyn.IDENT(name), {DAE.ICONST(-1), e, e3, e4}, inAttr);
          res := DAE.BINARY(res2, DAE.MUL(tp), e);
          (res, _) := ExpressionSimplify.simplify(res);
        end if;
      then
        (res, funcs);

    case ("sample", _, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
       (res1, inFunctionTree);

    /* floor ceil and interger are expanded by the zeroCrossing index, thus they
       have 2 arguments */
    case ("floor", _, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
       (res1, inFunctionTree);

    case ("ceil", _, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
       (res1, inFunctionTree);

    case ("integer", _, DAE.CALL_ATTR(ty=tp))
      algorithm
        (res1, _) := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
       (res1, inFunctionTree);

  end match;
end differentiateCallExpNArg;

protected function differentiateBinary
  input DAE.Exp inExp;   // in as DAE.BINARY(_)
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output DAE.Exp outDiffedExp;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  (outDiffedExp, outFunctionTree) := match inExp
    local
      DAE.ComponentRef cr;
      DAE.Exp e, e0, e1, e2, zero, etmp;
      DAE.Exp de1, de2;
      AvlTreePathFunction.Tree funcs;
      DAE.Type tp, tp1;
      Integer i;
      Real r;
      String s1, s2, serr;
      Boolean int_rhs;

    case DAE.BINARY(exp1 = e1,operator = DAE.ADD(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(de1,DAE.ADD(tp),de2), funcs);

    case DAE.BINARY(exp1 = e1,operator = DAE.ADD_ARR(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(de1,DAE.ADD_ARR(tp),de2), funcs);

    case DAE.BINARY(exp1 = e1,operator = DAE.ADD_ARRAY_SCALAR(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(de1,DAE.ADD_ARRAY_SCALAR(tp),de2), funcs);

    case DAE.BINARY(exp1 = e1,operator = DAE.SUB(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(de1,DAE.SUB(tp),de2), funcs);

    case DAE.BINARY(exp1 = e1,operator = DAE.SUB_ARR(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(de1,DAE.SUB_ARR(tp),de2), funcs);

    case DAE.BINARY(exp1 = e1,operator = DAE.SUB_SCALAR_ARRAY(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(de1,DAE.SUB_SCALAR_ARRAY(tp),de2), funcs);

    // fg\' + f\'g
    case DAE.BINARY(exp1 = e1,operator = DAE.MUL(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(DAE.BINARY(e1,DAE.MUL(tp),de2),DAE.ADD(tp),
          DAE.BINARY(de1,DAE.MUL(tp),e2)), funcs);

    // fg\' + f\'g
    case DAE.BINARY(exp1 = e1,operator = DAE.MUL_ARR(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(DAE.BINARY(e1,DAE.MUL_ARR(tp),de2),DAE.ADD(tp),
          DAE.BINARY(de1,DAE.MUL_ARR(tp),e2)), funcs);

    // fg\' + f\'g
    case DAE.BINARY(exp1 = e1,operator = DAE.MUL_ARRAY_SCALAR(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(DAE.BINARY(e1,DAE.MUL_ARRAY_SCALAR(tp),de2),DAE.ADD_ARR(tp),
          DAE.BINARY(de1,DAE.MUL_ARRAY_SCALAR(tp),e2)), funcs);

    // fg\' + f\'g
    case DAE.BINARY(exp1 = e1,operator = DAE.MUL_SCALAR_PRODUCT(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(DAE.BINARY(e1,DAE.MUL_SCALAR_PRODUCT(tp),de2),DAE.ADD(tp),
          DAE.BINARY(de1,DAE.MUL_SCALAR_PRODUCT(tp),e2)), funcs);

    // fg\' + f\'g
    case DAE.BINARY(exp1 = e1,operator = DAE.MUL_MATRIX_PRODUCT(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(DAE.BINARY(e1,DAE.MUL_MATRIX_PRODUCT(tp),de2),DAE.ADD_ARR(tp),
          DAE.BINARY(de1,DAE.MUL_MATRIX_PRODUCT(tp),e2)), funcs);

    // (f\'g - fg\') / g^2
    case DAE.BINARY(exp1 = e1,operator = DAE.DIV(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(
             DAE.BINARY(DAE.BINARY(de1,DAE.MUL(tp),e2), DAE.SUB(tp),
             DAE.BINARY(e1,DAE.MUL(tp),de2)), DAE.DIV(tp), DAE.BINARY(e2,DAE.MUL(tp),e2)), funcs);

    // (f\'g - fg\') / g^2
    case DAE.BINARY(exp1 = e1,operator = DAE.DIV_ARR(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(
          DAE.BINARY(DAE.BINARY(de1,DAE.MUL_ARR(tp),e2),DAE.SUB_ARR(tp),
          DAE.BINARY(e1,DAE.MUL_ARR(tp),de2)), DAE.DIV_ARR(tp), DAE.BINARY(e2,DAE.MUL_ARR(tp),e2)), funcs);


    // (f\'g - fg\') / g^2
    case DAE.BINARY(exp1 = e1,operator = DAE.DIV_ARRAY_SCALAR(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
        tp1 := Expression.typeof(e2);
      then
        (DAE.BINARY(
          DAE.BINARY(DAE.BINARY(de1,DAE.MUL_ARRAY_SCALAR(tp),e2),DAE.SUB_ARR(tp),
          DAE.BINARY(e1,DAE.MUL_ARRAY_SCALAR(tp),de2)),DAE.DIV_ARRAY_SCALAR(tp),DAE.BINARY(e2,DAE.MUL(tp1),e2)), funcs);

    // (f\'g - fg\') / g^2
    case DAE.BINARY(exp1 = e1,operator = DAE.DIV_SCALAR_ARRAY(ty = tp),exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, funcs, maxIter);
      then
        (DAE.BINARY(
          DAE.BINARY(DAE.BINARY(de1,DAE.MUL_ARRAY_SCALAR(tp),e2),DAE.SUB_ARR(tp),
          DAE.BINARY(e1,DAE.MUL_ARRAY_SCALAR(tp),de2)),DAE.DIV_ARR(tp),DAE.BINARY(e2,DAE.MUL_ARR(tp),e2)), funcs);

    // x^r
    case DAE.BINARY(exp1 = e1,operator = DAE.POW(tp,int_rhs),exp2 = (e2 as DAE.RCONST(real=r)))
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        r := r - 1.0;
        e := DAE.BINARY(DAE.BINARY(e2,DAE.MUL(tp),
                       DAE.BINARY(e1,DAE.POW(tp,int_rhs),DAE.RCONST(r))),
                       DAE.MUL(tp),de1);
      then
        (e, funcs);
    // x^i
  case DAE.BINARY(exp1 = e1,operator = DAE.POW(tp,int_rhs),exp2 = (e2 as DAE.ICONST(integer = i)))
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        i := i - 1;
        e := DAE.BINARY(DAE.BINARY(e2,DAE.MUL(tp),
                       DAE.BINARY(e1,DAE.POW(tp,int_rhs),DAE.ICONST(i))),
                       DAE.MUL(tp),de1);
      then
        (e, funcs);
    // der(0^x) = 0
    case DAE.BINARY(exp1 = (DAE.RCONST(real=0.0)),operator = DAE.POW(tp))
      algorithm
        zero := Expression.makeZeroExpression(Expression.arrayDimension(tp));
      then
        (zero, inFunctionTree);

    // der(r^x)  = r^x*ln(r)*der(x)
    case e0 as DAE.BINARY(exp1 = DAE.RCONST(real=r),operator = DAE.POW(tp),exp2 = e1)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        r := log(r);
        e := DAE.BINARY(DAE.BINARY(e0,DAE.MUL(tp),DAE.RCONST(r)),DAE.MUL(tp),de1);
      then
        (e, funcs);

    // added for ticket #6068
    // (p is a parameter)
    // x^p
    case DAE.BINARY(exp1 = e1,operator = DAE.POW(tp,int_rhs),exp2 = (e2 as DAE.CREF(componentRef = cr)))
      guard(isParamOrConstant(cr, inInputData))
      algorithm
        etmp := match tp
          case DAE.T_INTEGER()  then DAE.BINARY(e2, DAE.SUB(tp), DAE.ICONST(1));
          else DAE.BINARY(e2, DAE.SUB(tp), DAE.RCONST(1.0));
        end match;
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        e := DAE.BINARY(DAE.BINARY(e2,DAE.MUL(tp),
                       DAE.BINARY(e1,DAE.POW(tp,int_rhs),etmp)),
                       DAE.MUL(tp),de1);
      then
        (e, funcs);

    // added for ticket #6068
    // (p is a parameter)
    // der(p^x)  = p^x*ln(p)*der(x)
    // if p == 0 then 0;
    case e0 as DAE.BINARY(exp1 = e1 as DAE.CREF(componentRef = cr), operator = DAE.POW(tp), exp2 = e2)
      guard(isParamOrConstant(cr, inInputData))
      algorithm
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        etmp := Expression.makePureBuiltinCall("log", {e1}, tp);
        // if p is equal to zero, then return zero (do not search for event)
        e := Expression.addNoEventToRelations(
          DAE.IFEXP(DAE.RELATION(e1, DAE.EQUAL(tp), DAE.RCONST(0.0), -1, NONE()), DAE.RCONST(0.0),
          DAE.BINARY(DAE.BINARY(e0,DAE.MUL(tp),etmp),DAE.MUL(tp),de2)));
      then
        (e, funcs);


    // der(x^y) = x^(y-1) * ( x*ln(x)*der(y)+(y*der(x)))
    // if x == 0 then 0;
    case DAE.BINARY(exp1 = e1,operator = DAE.POW(tp, int_rhs), exp2 = e2)
      algorithm
        (de1, funcs) := differentiateExp(e1, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (de2, funcs) := differentiateExp(e2, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        etmp := Expression.makePureBuiltinCall("log", {e1}, tp);
        // if x is equal to zero, then return zero (do not search for event)
        e := Expression.addNoEventToRelations(DAE.IFEXP(DAE.RELATION(e1, DAE.EQUAL(tp), DAE.RCONST(0.0), -1, NONE()),
                       DAE.RCONST(0.0), DAE.BINARY(DAE.BINARY(e1, DAE.POW(tp, int_rhs), DAE.BINARY(e2, DAE.SUB(tp), DAE.RCONST(1.0))),
                       DAE.MUL(tp), DAE.BINARY(DAE.BINARY(DAE.BINARY(e1, DAE.MUL(tp), etmp), DAE.MUL(tp), de2),
                                    DAE.ADD(tp), DAE.BINARY(e2, DAE.MUL(tp), de1)))));
      then
        (e, funcs);

   else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        s1 := ExpressionBasics.printExpStr(inExp);
        s2 := ComponentReferenceBasics.printComponentRefStr(inDiffwrtCref);
        serr := stringAppendList({"\n- Function differentiateBinary failed. differentiateExp ",s1," w.r.t: ",s2," failed\n"});
        Debug.trace(serr);
      then
        fail();

    end match;
end differentiateBinary;

// =============================================================================
// functions to generate derivative of a function
// =============================================================================

protected function differentiateFunctionCall"
Author: Frenkel TUD, wbraun

"
  input DAE.Exp inExp;   // in as DAE.CALL(_)
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output DAE.Exp outDiffedExp;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  (outDiffedExp, outFunctionTree) :=
    matchcontinue(inExp, inDiffType)
    local


      DAE.Exp e, de, zero;
      list<DAE.Exp> expl,expl1,dexpl;
      Absyn.Path path,dpath;
      Boolean b,c,isImpure;
      DAE.InlineType dinl;
      DAE.Type ty;
      AvlTreePathFunction.Tree functions;
      DAE.FunctionDefinition mapper;
      DAE.Type tp, dtp;
      list<Boolean> blst;
      list<DAE.Type> tlst;
      String typstring, dastring;
      list<String> typlststring;
      DAE.CallAttributes attr;



    /* ticket5459
    if the function call does not contain the cref, the derivative is zero
    prevents failing of this function
    - Maybe not only for SIMPLE_DIFFERENTIATION ?
    */
    case (_, BackendDAE.SIMPLE_DIFFERENTIATION())
      guard(not expHasRelatedCref(inExp, inDiffwrtCref))
      algorithm
        (e, _) := Expression.makeZeroExpression(Expression.arrayDimension(Expression.typeof(inExp)));
    then (e, inFunctionTree);

    case (DAE.CALL(path=path,expLst=expl,attr=DAE.CALL_ATTR(tuple_=b,builtin=c,isImpure=isImpure,ty=ty)), BackendDAE.DIFFERENTIATION_TIME())
      algorithm
        // get function mapper
        //print("Search for function mapper\n");
        (mapper, tp) := getFunctionMapper(path, inFunctionTree);
        (dpath, blst) := differentiateFunction1(path,mapper, tp, expl, (inDiffwrtCref, inInputData, inDiffType, inFunctionTree));
        SOME(DAE.FUNCTION(type_=dtp,inlineType=dinl)) := AvlTreePathFunction.get(inFunctionTree, dpath);
        // check if derivativ function has all expected inputs
        (true,_) := checkDerivativeFunctionInputs(blst, tp, dtp);
        (expl1,_) := List.splitOnBoolList(expl, blst);
        (dexpl, outFunctionTree) := List.map3Fold(expl1, function differentiateExp(maxIter=maxIter), inDiffwrtCref, inInputData, inDiffType, inFunctionTree);
        false := isGeneratedDerivative(dpath) and List.any(dexpl, isZeroDerivative);
        expl1 := listAppend(expl,dexpl);
      then
        (DAE.CALL(dpath,expl1,DAE.CALL_ATTR(ty,b,c,isImpure,false,dinl)),outFunctionTree);

    case (DAE.CALL(path=path,expLst=expl), BackendDAE.DIFFERENTIATION_TIME())
      algorithm
        // get function mapper
        //print("Search for function mapper2\n");
        (mapper, tp) := getFunctionMapper(path, inFunctionTree);
        (dpath, blst) := differentiateFunction1(path, mapper, tp, expl, (inDiffwrtCref, inInputData, inDiffType, inFunctionTree));
        SOME(DAE.FUNCTION(type_ = dtp)) := AvlTreePathFunction.get(inFunctionTree, dpath);
        // check if derivativ function has all expected inputs
        (false, tlst) := checkDerivativeFunctionInputs(blst, tp, dtp);
        // add Warning
        typlststring := List.map(tlst, TypesDump.unparseType);
        typstring := "\n" + stringDelimitList(typlststring,";\n");
        dastring := AbsynUtil.pathString(dpath);
        print("Input warnings for function mapper2\n");
        Error.addMessage(Error.UNEXPECTED_FUNCTION_INPUTS_WARNING, {dastring,typstring});
      then
        fail();

    // try to inline
    case (DAE.CALL(attr=DAE.CALL_ATTR(builtin=false)), _)
      algorithm
        failure(BackendDAE.DIFF_FULL_JACOBIAN() := inDiffType);
        (e,_,true) := Inline.forceInlineExp(inExp,(SOME(inFunctionTree),{DAE.NORM_INLINE(),DAE.DEFAULT_INLINE()}),DAE.emptyElementSource,Ceval.cevalSimpleWithFunctionTreeReturnExp);
        (e, functions) := differentiateExpShared(e, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      then
        (e, functions);

    // differentiate record call
    case (e as DAE.CALL(path=path, expLst=expl, attr=attr), _) guard( Expression.isRecordCall(e, inFunctionTree))
      algorithm
        (dexpl, functions) := List.map3Fold(expl, function differentiateExp(maxIter=maxIter), inDiffwrtCref, inInputData, inDiffType, inFunctionTree);
      then (DAE.CALL(path, dexpl, attr), functions);

    //differentiate function partial
    case (e, _)
      algorithm
        // Debug dump
        if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
          BackendDump.debugStrExpStr("### Differentiate call\n ", e, " w.r.t. " + ComponentReference.crefStr(inDiffwrtCref) + "\n");
        end if;
        (de, functions) := differentiateFunctionCallPartial(e, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
        (e,_,b) := Inline.forceInlineExp(de,(SOME(functions),{DAE.NORM_INLINE(),DAE.DEFAULT_INLINE()}),DAE.emptyElementSource,Ceval.cevalSimpleWithFunctionTreeReturnExp);
        if b then
          de := e;
        end if;
        // Debug dump
        if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
          BackendDump.debugStrExpStr("### result output :\n", de, " w.r.t. " + ComponentReference.crefStr(inDiffwrtCref) + "\n");
        end if;
      then
        (de, functions);

    // A call that cannot be differentiated has a zero derivative only if its
    // result is discrete or none of its arguments has a derivative.
    case (DAE.CALL(expLst = expl), _)
      algorithm
        tp := Expression.typeof(inExp);
        if not isDiscreteValued(tp) then
          for arg in expl loop
            if not isDiscreteValued(Expression.typeof(arg)) then
              (de, _) := differentiateExp(arg, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
              (de, _) := ExpressionSimplify.simplify(de);
              true := isZeroDerivative(de);
            end if;
          end for;
        end if;
        zero := Expression.createZeroExpression(tp);
      then (zero, inFunctionTree);

      else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace(getInstanceName() + " failed for " + ExpressionBasics.printExpStr(inExp) + "\n");
      then fail();
  end matchcontinue;
end differentiateFunctionCall;

protected function isDiscreteValued
  input DAE.Type ty;
  output Boolean isDiscrete = Types.isDiscreteType(Types.arrayElementType(ty));
end isDiscreteValued;

protected function differentiateFunctionCallPartial"
Author: Frenkel TUD, wbraun

"
  input DAE.Exp inExp;   // in as DAE.CALL(_)
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output DAE.Exp outDiffedExp;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  (outDiffedExp, outFunctionTree) :=
    matchcontinue inExp
    local

      BackendDAE.DifferentiateInputData diffFuncData;

      DAE.Exp e, exp;
      list<DAE.Exp> expl,expl1,dexpl,dexplZero;
      Absyn.Path path,dpath;
      Boolean b,c,isImpure;
      DAE.InlineType dinl;
      DAE.Type ty, dtp;
      AvlTreePathFunction.Tree functions;
      DAE.FunctionDefinition mapper;
      DAE.Type tp, dtp;
      list<Boolean> blst;
      list<DAE.Type> tlst;
      String typstring, dastring, funstring, str;
      list<String> typlststring;

      list<DAE.Element> inputVarsDer, zeroInputs;
      list<DAE.Element> outputVarsDer;
      list<Boolean> keep;

      DAE.Function func,dfunc;
      String funcname;
      Boolean success;

    case DAE.CALL(path=path,expLst=expl,attr=DAE.CALL_ATTR(tuple_=b,builtin=c,isImpure=isImpure,ty=ty))
      algorithm
        // get function mapper
        //print("Search for function mapper\n");
        (mapper, tp) := getFunctionMapper(path, inFunctionTree);
        (dpath, blst) := differentiateFunction1(path,mapper, tp, expl, (inDiffwrtCref, inInputData, inDiffType, inFunctionTree));
        SOME(DAE.FUNCTION(type_=dtp,inlineType=dinl)) := AvlTreePathFunction.get(inFunctionTree, dpath);
        // check if derivative function has all expected inputs
        (true,_) := checkDerivativeFunctionInputs(blst, tp, dtp);
        (expl1,_) := List.splitOnBoolList(expl, blst);
        (dexpl, functions) := List.map3Fold(expl1, function differentiateExp(maxIter=maxIter), inDiffwrtCref, inInputData, inDiffType, inFunctionTree);
        false := isGeneratedDerivative(dpath) and List.any(dexpl, isZeroDerivative);
        funcname := BackendUtil.modelicaStringToCStr(AbsynUtil.pathString(path), false);
        diffFuncData := BackendDAE.emptyInputData;
         diffFuncData.matrixName := SOME(funcname);
        (dexplZero, functions) := List.map3Fold(expl1, function differentiateExp(maxIter=maxIter), DAE.CREF_IDENT("$",DAE.T_REAL_DEFAULT,{}), diffFuncData, BackendDAE.GENERIC_GRADIENT(false), functions);
        dexplZero := list(typedZeroSeed(a, z) threaded for a in expl1, z in dexplZero);
        // debug dump
        if Flags.isSet(Flags.DEBUG_DIFFERENTIATION) then
          print("### differentiated argument list:\n");
          print("Diffed ExpList: \n");
          print(stringDelimitList(List.map(dexpl, ExpressionBasics.printExpStr), ", ") + "\n");
        end if;
        e := DAE.CALL(dpath,expl1,DAE.CALL_ATTR(ty,b,c,isImpure,false,dinl));
        e := createPartialArguments(ty, dexpl, dexplZero, expl, e, inDiffType);
      then
        (e,functions);

    case DAE.CALL(path=path,expLst=expl)
      algorithm
        // get function mapper
        //print("Search for function mapper2\n");
        (mapper, tp) := getFunctionMapper(path, inFunctionTree);
        (dpath, blst) := differentiateFunction1(path, mapper, tp, expl, (inDiffwrtCref, inInputData, inDiffType, inFunctionTree));
        SOME(DAE.FUNCTION(type_=dtp)) := AvlTreePathFunction.get(inFunctionTree, dpath);
        // check if derivativ function has all expected inputs
        (false, tlst) := checkDerivativeFunctionInputs(blst, tp, dtp);
        // add Warning
        typlststring := List.map(tlst, TypesDump.unparseType);
        typstring := "\n" + stringDelimitList(typlststring,";\n");
        dastring := AbsynUtil.pathString(dpath);
        print("Input warnings for function mapper2\n");
        Error.addMessage(Error.UNEXPECTED_FUNCTION_INPUTS_WARNING, {dastring,typstring});
      then
        fail();

    // differentiate function
    case e as DAE.CALL(path=path,expLst=expl,attr=DAE.CALL_ATTR(tuple_=b,builtin=false,isImpure=isImpure,ty=ty))
      algorithm
        // TODO: FIXIT! expressionSolve and analyticJacobian don't
        // return  new functionTree, so we can't differentiate functions then.
        failure(BackendDAE.SIMPLE_DIFFERENTIATION() := inDiffType);
        failure(BackendDAE.DIFF_FULL_JACOBIAN() := inDiffType);

        // get algorithm of the function
        SOME(func) := AvlTreePathFunction.get(inFunctionTree,path);
        // an external function has no algorithm to differentiate
        false := DAEUtil.isExtFunction(func);

        (functions, inputVarsDer, _, outputVarsDer, _, blst) := getFunctionInOutVars(func, inFunctionTree, inDiffwrtCref, maxIter);
        (expl1, _) := List.splitOnBoolList(expl, blst);
        (dexpl, functions) := List.map3Fold(expl1, function differentiateExp(maxIter=maxIter), inDiffwrtCref, inInputData, inDiffType, functions);
        if Flags.isSet(Flags.DEBUG_DIFFERENTIATION_VERBOSE) then
          print("### Diffed ExpList: \n");
          print(stringDelimitList(List.map(dexpl, ExpressionBasics.printExpStr), ", ") + "\n");
        end if;

        // inputs with a zero derivative at this call site get no derivative input
        keep := list(not isZeroDerivative(de) for de in dexpl);
        (inputVarsDer, zeroInputs, blst) := removeZeroDerivativeInputs(DAEUtil.getFunctionInputVars(func), inputVarsDer, blst, keep);
        (expl1, _) := List.splitOnBoolList(expl1, keep);
        (dexpl, _) := List.splitOnBoolList(dexpl, keep);
        (dpath, dtp) := getDiffedTypeandName(func, inputVarsDer, outputVarsDer, blst, zeroInputs);
        DAE.T_FUNCTION(funcResultType = dtp) := dtp;

        // a variant is generated once; one in progress is a recursive call
        if not listEmpty(dexpl) and not AvlTreePathFunction.hasKey(functions, dpath)
           and not AvlSetPath.hasKey(inInputData.diffedFunctions, dpath) then
          inInputData.diffedFunctions := AvlSetPath.add(inInputData.diffedFunctions, dpath);
          (dfunc, functions) := differentiatePartialFunction(func, keep, inDiffwrtCref, inInputData, inDiffType, functions, maxIter);

          if Flags.isSet(Flags.DEBUG_DIFFERENTIATION_VERBOSE) then
            funstring := DAEDump.dumpFunctionStr(dfunc);
            print("### Differentiate function: \n" + funstring + "\n\n");
          end if;

          functions := AvlTreePathFunction.addDaeFunction({dfunc}, functions);
          // only the variant with all derivative inputs may serve every call site
          if listEmpty(zeroInputs) then
            func := DAEUtil.addFunctionDefinition(func, DAE.FUNCTION_DER_MAPPER(path, dpath, 1, {}, NONE(), {}));
            functions := AvlTreePathFunction.add(functions, path, SOME(func));
          end if;
        end if;

        if Flags.isSet(Flags.DEBUG_DIFFERENTIATION_VERBOSE) then
          print("### Detailed arguments list: \n");
          print(stringDelimitList(List.map(expl, ExpressionBasics.printExpStr), ", ") + "\n");
          print("### and argument types: \n");
          print(stringDelimitList(List.mapMap(expl, Expression.typeof, TypesDump.printTypeStr), " | ") + "\n");
          print("### and output type: \n"  + TypesDump.printTypeStr(dtp) + "\n");
          print("### Selected Arguments: \n");
          print(stringDelimitList(List.map(expl1, ExpressionBasics.printExpStr), ", ") + "\n");
        end if;

        // try to create zero expression to fill up the arguments, if it fails use the total differentiation
        (dexplZero, functions, success) := tryZeroDiff(expl1, functions, maxIter);
        if success then
          e := DAE.CALL(dpath,dexpl,DAE.CALL_ATTR(dtp,b,false,isImpure,false,DAE.NO_INLINE()));
          exp := createPartialArguments(ty, dexpl, dexplZero, expl, e, inDiffType);
        else
          exp := DAE.CALL(dpath,listAppend(expl,dexpl),DAE.CALL_ATTR(dtp,b,false,isImpure,false,DAE.NO_INLINE()));
        end if;

        if Flags.isSet(Flags.DEBUG_DIFFERENTIATION_VERBOSE) then
          print("### differentiated result CALL :\n");
          print(ExpressionBasics.printExpStr(exp) + "\n");
        end if;
      then
        (exp, functions);

      else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        str := "Differentiate.differentiateFunctionCallPartial failed for " + ExpressionBasics.printExpStr(inExp) + "\n";
        Debug.trace(str);
      then fail();
  end matchcontinue;
end differentiateFunctionCallPartial;

function addFunctionConstantsAndParameters
  input output Option<BackendDAE.Variables> knownVars_opt;
  input DAE.Function func;
algorithm
  knownVars_opt := match func
    local
      list<DAE.Element> body;
      Option<BackendDAE.Var> var_opt;
      list<BackendDAE.Var> body_knowns = {};

    case DAE.FUNCTION(functions = DAE.FUNCTION_DEF(body = body)::_)
      algorithm
        for element in body loop
          var_opt := BackendDAECreate.lowerKnownVarSingle(element);
          if isSome(var_opt) then
            body_knowns := Util.getOption(var_opt) :: body_knowns;
          end if;
        end for;
        if listEmpty(body_knowns) then
          // basically do nothing, just for visualization
          knownVars_opt := knownVars_opt;
        elseif isSome(knownVars_opt) then
          // add to current variable vector
          knownVars_opt := SOME(BackendVariable.addVars(body_knowns, Util.getOption(knownVars_opt)));
        else
          // create new variable vector
          knownVars_opt := SOME(BackendVariable.listVar(body_knowns));
        end if;
    then knownVars_opt;

    else knownVars_opt;
  end match;
end addFunctionConstantsAndParameters;

function tryZeroDiff
  input output list<DAE.Exp> explist;
  input output AvlTreePathFunction.Tree functions;
  input Integer maxIter;
  output Boolean success;
protected
  list<DAE.Exp> args = explist;
algorithm
  try
   (explist, functions) := List.map3Fold(explist, function differentiateExp(maxIter=maxIter), DAE.CREF_IDENT("$",DAE.T_REAL_DEFAULT,{}), BackendDAE.emptyInputData, BackendDAE.GENERIC_GRADIENT(false), functions);
   explist := list(typedZeroSeed(a, z) threaded for a in args, z in explist);
   success := true;
  else
   explist := {};
   success := false;
  end try;
end tryZeroDiff;

protected function createPartialArguments
  input DAE.Type outputType;
  input list<DAE.Exp> inArgs;
  input list<DAE.Exp> inDiffedArgs;
  input list<DAE.Exp> inOrginalExpl;
  input DAE.Exp inCall;
  input BackendDAE.DifferentiationType inDiffType;
  output DAE.Exp outExp;
algorithm
  outExp := matchcontinue(outputType, inCall)
    local
      Absyn.Path path, rPath;
      DAE.CallAttributes attr;
      list<DAE.Exp> expLst;
      DAE.Exp ezero, e;
      DAE.Dimensions dims;
      list<DAE.Type> tys;
      list<DAE.Var> varLst;
      list<String> varNames;

    case (DAE.T_COMPLEX(complexClassType=ClassInf.RECORD(path=rPath),varLst=varLst), DAE.CALL(path=path, attr=attr))
    algorithm
      // In a function body the result is a statement, so one call with the
      // actual seeds gives the whole record - the derivative function is linear
      // in them. Collecting the partials per component instead costs a call per
      // (component, argument) pair. Everywhere else the result becomes an
      // equation that BackendEquation.scalarComplexEquations has to be able to
      // split, and that needs the record.
      if boolAnd(not List.all(inArgs, isZeroDerivative),
                 valueEq(inDiffType, BackendDAE.DIFFERENTIATION_FUNCTION())) then
        e := DAE.CALL(path, listAppend(inOrginalExpl, inArgs), attr);
      else
        tys := list(DAEUtil.varType(v) for v in varLst);
        varNames := list(DAEUtil.typeVarIdent(v) for v in varLst);
        expLst := createPartialArgumentsRecord(tys, varNames, inArgs, inDiffedArgs, inOrginalExpl, inCall, inDiffType);
        e := DAE.RECORD(rPath, expLst, varNames, outputType);
      end if;
    then e;

    case (DAE.T_COMPLEX(complexClassType=ClassInf.RECORD()), DAE.TSUB(exp=DAE.CALL(path=path, attr=attr)))
    then DAE.CALL(path, listAppend(inOrginalExpl,inArgs), attr);

    case (DAE.T_TUPLE(types = tys), _) algorithm
      expLst := createPartialArgumentsTuple(tys, inArgs, inDiffedArgs, inOrginalExpl, inCall, inDiffType);
    then DAE.TUPLE(expLst);

    case (_, _)
    algorithm
      dims := Expression.arrayDimension(outputType);
      (ezero,_) := Expression.makeZeroExpression(dims);
      e := createPartialDifferentiatedExp(inArgs, inDiffedArgs, inOrginalExpl, inCall, 1, ezero);
    then if Types.isRecord(outputType) and Expression.isZero(e) then zeroOfType(outputType) else e;

    //else case as fallback create total differentiation call
    case (_, DAE.CALL(path=path, attr=attr))
    then DAE.CALL(path, listAppend(inOrginalExpl,inArgs), attr);

  end matchcontinue;
end createPartialArguments;

protected function createPartialArgumentsTuple
  input list<DAE.Type> inTypesLst;
  input list<DAE.Exp> inArgs;
  input list<DAE.Exp> inDiffedArgs;
  input list<DAE.Exp> inOrginalExpl;
  input DAE.Exp inCall;
  input BackendDAE.DifferentiationType inDiffType;
  output list<DAE.Exp> outExpLst;
algorithm
  outExpLst := list( createPartialArguments(
                                             tp, inArgs, inDiffedArgs, inOrginalExpl, (DAE.TSUB(inCall, number, tp)), inDiffType
                                           )
                     threaded  for tp in inTypesLst, number  in 1:listLength(inTypesLst));
end createPartialArgumentsTuple;

protected function createPartialArgumentsRecord
  input list<DAE.Type> inTypesLst;
  input list<DAE.String> inVarNames;
  input list<DAE.Exp> inArgs;
  input list<DAE.Exp> inDiffedArgs;
  input list<DAE.Exp> inOrginalExpl;
  input DAE.Exp inCall;
  input BackendDAE.DifferentiationType inDiffType;
  output list<DAE.Exp> outExpLst;
algorithm
  outExpLst := list( createPartialArguments(tp, inArgs, inDiffedArgs, inOrginalExpl, (DAE.RSUB(inCall, -1, name, tp)), inDiffType )
                     threaded  for tp in inTypesLst, name in inVarNames);
end createPartialArgumentsRecord;

protected function createPartialDifferentiatedExp
  "Generates an expression with a sum partial derivatives."
  input list<DAE.Exp> inDiffExpl;
  input list<DAE.Exp> inDiffExplZero;
  input list<DAE.Exp> inOrginalExpl;
  input DAE.Exp inCall;
  input Integer currentLstElement;
  input DAE.Exp inAccum;
  output DAE.Exp outExp = inAccum;
protected
  Integer i = currentLstElement;
algorithm
for de in inDiffExpl loop
  outExp := match(de, inCall)
    local
      DAE.Exp e,  eone, eArray;
      list<list<DAE.Subscript>> subsLst;
      list<DAE.Exp> expl, expLst, dexpLst;
      DAE.Type tp;
      DAE.Dimensions dims;
      Integer n, k;
      Absyn.Path path;
      DAE.CallAttributes attr;

    case (_, DAE.CALL(path=path, attr=attr))
    guard(Types.isRecord(Expression.typeof(de)))
      algorithm
      // A record valued argument cannot be seeded component-wise with a one,
      // the derivative of the record itself is passed as seed instead. The
      // resulting term has to be added to the partial derivatives collected so
      // far, it must not replace them.
      if isZeroDerivative(de) then
        // this argument does not contribute to the derivative
        e := outExp;
      else
        dexpLst := List.set(inDiffExplZero, i, de);
        expLst := listAppend(inOrginalExpl,dexpLst);
        e := Expression.expAdd(outExp, DAE.CALL(path, expLst, attr));
      end if;
    then e;

    case (_, _)
    guard(Types.isArray(Expression.typeof(de)))
      algorithm
      dims := Expression.arrayDimension(Expression.typeof(de));
      subsLst := Expression.rangesToSubscripts(list(Expression.dimensionSizeSubscripts(Expression.dimensionSize(d)) for d in dims));
      expl := ExpressionSimplify.simplifyList(list(Expression.applyExpSubscripts(de, subs) for subs in subsLst));
      n := listLength(expl);
      e := outExp;
      k := 1;
      for el in expl loop
        if not Expression.isZero(el) then
          eArray := Expression.listToArray(list(if j == k then DAE.RCONST(1.0) else DAE.RCONST(0.0) for j in 1:n), dims);
          e := createPartialSum({listAppend(inOrginalExpl, List.set(inDiffExplZero, i, eArray))}, {el}, inCall, e);
        end if;
        k := k + 1;
      end for;
    then e;

    else
     algorithm
      tp := Expression.typeof(de);
      dims := Expression.arrayDimension(tp);
      (eone,_) := Expression.makeOneExpression(dims);
      dexpLst := List.set(inDiffExplZero, i, eone);
      expLst := listAppend(inOrginalExpl,dexpLst);
      e := createPartialSum({expLst}, {de}, inCall, outExp);
    then e;
  end match;
  i := i + 1;
end for;
end createPartialDifferentiatedExp;

protected function createPartialSum
  "Generates an expression with a sum partial derivatives"
  input list<list<DAE.Exp>> inArgsLst;
  input list<DAE.Exp> inDiff;
  input DAE.Exp inCall;
  input DAE.Exp inAccum;
  output DAE.Exp outExp = inAccum;
protected
   list<DAE.Exp> restDiff = inDiff;
   DAE.Exp de, res;
algorithm
  for expLst in inArgsLst loop
    de::restDiff := restDiff;

    // skip for zero differentiation
    if not Expression.isZero(de) then
      res := match inCall
       local
         Absyn.Path path;
         DAE.CallAttributes attr;
         DAE.Type ty;
         Integer ix;
         String name;

      case DAE.RSUB(exp=DAE.CALL(path=path, attr=attr), ix=ix, fieldName=name, ty=ty)
        then DAE.RSUB(DAE.CALL(path, expLst, attr), ix, name, ty);

      case DAE.TSUB(exp=DAE.CALL(path=path, attr=attr), ix=ix, ty=ty)
        then DAE.TSUB(DAE.CALL(path, expLst, attr), ix, ty);

      case DAE.CALL(path=path, attr=attr) algorithm
        then DAE.CALL(path, expLst, attr);
      end match;

      res := Expression.expMul(de, res);
      outExp := Expression.expAdd(outExp, res);

    end if;
  end for;

end createPartialSum;

protected function differentiatePartialFunction "Author: wbraun"
  input DAE.Function inFunction;
  input list<Boolean> inKeep "per Real or record input, false if it gets no derivative input";
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input Integer maxIter;
  output DAE.Function outDerFunction;
  output AvlTreePathFunction.Tree outFunctionTree;
algorithm
  (outDerFunction, outFunctionTree) := matchcontinue inFunction
    local
      BackendDAE.DifferentiateInputData inputData, diffFuncData;

      Absyn.Path path, dpath;
      Boolean isImpure;
      DAE.InlineType dinl;
      AvlTreePathFunction.Tree functions;
      DAE.Type dtp;
      String  str;

      list<DAE.Element> funcbodyDer;
      list<DAE.Element> inputVars, inputVarsNoDer, inputVarsDer, zeroInputs;
      list<DAE.Element> outputVars, outputVarsNoDer, outputVarsDer;
      list<DAE.Element> protectedVars, protectedVarsNoDer, protectedVarsDer, newProtectedVars;
      list<DAE.Statement> bodyStmts, derbodyStmts;

      DAE.Function func,dfunc;

      String funcname, funstring;
      list<Boolean> blst;
      SCode.Visibility visibility;

    // differentiate function
    case func algorithm
      // debug
      if Flags.isSet(Flags.DEBUG_DIFFERENTIATION_VERBOSE) then
        funstring := DAEDump.dumpFunctionStr(func);
        print("### Differentiate differentiateFunctionCallPartial: \n" + funstring + "\n\n");
      end if;

      inputVars := DAEUtil.getFunctionInputVars(func);
      outputVars :=  DAEUtil.getFunctionOutputVars(func);
      protectedVars  := DAEUtil.getFunctionProtectedVars(func);
      bodyStmts := DAEUtil.getFunctionAlgorithmStmts(func);
      visibility := DAEUtil.getFunctionVisibility(func);

      (functions, inputVarsDer, inputVarsNoDer, outputVarsDer, outputVarsNoDer, blst) := getFunctionInOutVars(func, inFunctionTree, inDiffwrtCref, maxIter);
      (inputVarsDer, zeroInputs, blst) := removeZeroDerivativeInputs(inputVars, inputVarsDer, blst, inKeep);
      inputVarsNoDer := listAppend(zeroInputs, inputVarsNoDer);

      // prepare diffData
      path := DAEUtil.functionName(func);
      funcname := BackendUtil.modelicaStringToCStr(AbsynUtil.pathString(path), false);
      diffFuncData := BackendDAE.emptyInputData;
      diffFuncData.matrixName := SOME(funcname);
      diffFuncData.diffedFunctions := inInputData.diffedFunctions;

      //add protected variables to dependent Vars
      (inputData,_) := addElementVars2Dep(inputVarsNoDer, functions, diffFuncData);
      (inputData,_) := addElementVars2Dep(outputVarsNoDer, functions, inputData);

      (inputData, protectedVarsDer) := addConstantVars2Dep(protectedVars, bodyStmts, functions, inputData);
      (protectedVarsDer, functions, protectedVarsNoDer, _) := differentiateElementVars(protectedVarsDer, inDiffwrtCref, inputData, BackendDAE.DIFFERENTIATION_FUNCTION(), functions, {}, {}, {}, maxIter, false);

      //add protected variables to dependent Vars
      (inputData,_) := addElementVars2Dep(protectedVarsNoDer, functions, inputData);

      if Flags.isSet(Flags.DEBUG_DIFFERENTIATION_VERBOSE) then
        dumpInputData(inputData);
      end if;

      inputData.knownVars := addFunctionConstantsAndParameters(inputData.knownVars, func);

      // differentiate algorithm statemeants
      //print("Function diff: statemeants");
      (derbodyStmts, functions) := differentiateStatements(bodyStmts, inDiffwrtCref, inputData, BackendDAE.DIFFERENTIATION_FUNCTION(), {}, functions, maxIter);

      if Flags.isSet(Flags.DEBUG_DIFFERENTIATION_VERBOSE) then
        funstring := DAEDump.ppStmtListStr(derbodyStmts, 0);
        print("### Differentiate differentiateFunctionCallPartial stmts: \n" + funstring + "\n\n");
      end if;

      // create function and add it to function tree
      (dpath, dtp) := getDiffedTypeandName(func, inputVarsDer, outputVarsDer, blst, zeroInputs);

      //change output vars to protected vars and direction bidir
      newProtectedVars := List.map1(outputVars, DAEUtil.setElementVarVisibility, DAE.PROTECTED());
      newProtectedVars := List.map1(newProtectedVars, DAEUtil.setElementVarDirection, DAE.BIDIR());

      funcbodyDer := listAppend(newProtectedVars, {DAE.ALGORITHM(DAE.ALGORITHM_STMTS(derbodyStmts), DAE.emptyElementSource)});
      funcbodyDer := listAppend(protectedVarsDer, funcbodyDer);
      funcbodyDer := listAppend(protectedVars, funcbodyDer);
      funcbodyDer := listAppend(outputVarsDer, funcbodyDer);
      funcbodyDer := listAppend(inputVarsDer, funcbodyDer);
      funcbodyDer := listAppend(inputVars, funcbodyDer);

      isImpure := DAEUtil.getFunctionImpureAttribute(func);
      dinl := DAEUtil.getFunctionInlineType(func);
      dfunc := DAE.FUNCTION(dpath, {DAE.FUNCTION_DEF(funcbodyDer)}, dtp, visibility, false, isImpure, dinl, {}, DAE.emptyElementSource, NONE(),
        Pointer.create(DAE.SideEffects.UNKNOWN));
    then (dfunc, functions);

    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        path := DAEUtil.functionName(inFunction);
        str := "\nDifferentiate.differentiatePartialFunction failed for function: " + AbsynUtil.pathString(path) + "\n";
        Debug.trace(str);
      then fail();
  end matchcontinue;
end differentiatePartialFunction;

protected function getDiffedTypeandName
  input DAE.Function inFunction;
  input list<DAE.Element> inputVarsDer;
  input list<DAE.Element> outputVarsDer;
  input list<Boolean> blst;
  input list<DAE.Element> zeroInputs;
  output Absyn.Path diffedName;
  output DAE.Type diffedType;
protected
  String name;
algorithm
  diffedType := Types.extendsFunctionTypeArgs(DAEUtil.getFunctionType(inFunction), inputVarsDer, outputVarsDer, blst);
  name := "$DER" + BackendUtil.modelicaStringToCStr(AbsynUtil.pathString(DAEUtil.functionName(inFunction)), false);
  if not listEmpty(zeroInputs) then
    name := name + "$zero" + stringAppendList(list(BackendUtil.modelicaStringToCStr(ComponentReference.crefStr(DAEUtil.varCref(v)), false) for v in zeroInputs));
  end if;
  diffedName := AbsynUtil.stringPath(name);
end getDiffedTypeandName;

protected function makeZeroOfCref
  "The zero derivative of a cref, of the same size as the cref."
  input DAE.Exp inExp;
  input DAE.Type inType;
  output DAE.Exp outZero;
protected
  DAE.Dimensions dims = Expression.arrayDimension(inType);
algorithm
  if List.all(dims, Expression.dimensionKnown) then
    (outZero, _) := Expression.makeZeroExpression(dims);
  else
    outZero := Expression.makePureBuiltinCall("fill",
      DAE.RCONST(0.0) :: list(DAE.SIZE(inExp, SOME(DAE.ICONST(i))) for i in 1:listLength(dims)),
      DAE.T_ARRAY(DAE.T_REAL_DEFAULT, dims));
  end if;
end makeZeroOfCref;

protected function isDependentVar
  input DAE.ComponentRef cr;
  input BackendDAE.DifferentiateInputData inputData;
  output Boolean b;
algorithm
  b := match inputData
    local
      BackendDAE.Variables vars;
    case BackendDAE.DIFFINPUTDATA(dependenentVars = SOME(vars))
      then BackendVariable.containsCref(cr, vars);
    else false;
  end match;
end isDependentVar;

protected function isGeneratedDerivative
  "A generated derivative has derivative inputs for all Real and record inputs,
   a call with a zero derivative argument needs its own variant."
  input Absyn.Path path;
  output Boolean b = StringUtil.startsWith(AbsynUtil.pathString(path), "$DER");
end isGeneratedDerivative;

protected function removeZeroDerivativeInputs
  "Removes the derivative inputs whose argument has a zero derivative.
   keep has one entry per true entry in blst."
  input list<DAE.Element> inputVars;
  input output list<DAE.Element> inputVarsDer;
  output list<DAE.Element> zeroInputs;
  input output list<Boolean> blst;
  input list<Boolean> keep;
protected
  list<DAE.Element> diffInputs;
  list<Boolean> rest = keep, bl = {};
  Boolean k;
algorithm
  (diffInputs, _) := List.splitOnBoolList(inputVars, blst);
  (_, zeroInputs) := List.splitOnBoolList(diffInputs, keep);
  (inputVarsDer, _) := List.splitOnBoolList(inputVarsDer, keep);
  for b in blst loop
    if b then
      k :: rest := rest;
      bl := k :: bl;
    else
      bl := false :: bl;
    end if;
  end for;
  blst := listReverse(bl);
end removeZeroDerivativeInputs;

protected function getFunctionInOutVars
  input DAE.Function inFunction;
  input AvlTreePathFunction.Tree inFunctionTree;
  input DAE.ComponentRef inDiffwrtCref;
  input Integer maxIter;
  output AvlTreePathFunction.Tree functions = inFunctionTree;
  output list<DAE.Element> inputVarsDer;
  output list<DAE.Element> inputVarsNoDer;
  output list<DAE.Element> outputVarsDer;
  output list<DAE.Element> outputVarsNoDer;
  output list<Boolean> blst;
protected
  list<DAE.Element> inputVars, outputVars;
  BackendDAE.DifferentiateInputData diffData;
algorithm
  inputVars := DAEUtil.getFunctionInputVars(inFunction);
  outputVars := DAEUtil.getFunctionOutputVars(inFunction);
  diffData := BackendDAE.emptyInputData;
  diffData.matrixName := SOME(BackendUtil.modelicaStringToCStr(AbsynUtil.pathString(DAEUtil.functionName(inFunction)), false));

  (inputVarsDer, functions, inputVarsNoDer, blst) := differentiateElementVars(inputVars, inDiffwrtCref, diffData, BackendDAE.DIFFERENTIATION_FUNCTION(), functions, {}, {}, {}, maxIter, true);
  (outputVarsDer, functions, outputVarsNoDer, _) := differentiateElementVars(outputVars, inDiffwrtCref, diffData, BackendDAE.DIFFERENTIATION_FUNCTION(), functions, {}, {}, {}, maxIter, false);
end getFunctionInOutVars;

protected function differentiateElementVars
  input list<DAE.Element> inElements;   // in as DAE.VAR(_)
  input DAE.ComponentRef inDiffwrtCref;
  input BackendDAE.DifferentiateInputData inInputData;
  input BackendDAE.DifferentiationType inDiffType;
  input AvlTreePathFunction.Tree inFunctionTree;
  input list<DAE.Element>  inElementsDer;
  input list<DAE.Element>  inElementsNoDer;
  input list<Boolean>  inBooleanLst;
  input Integer maxIter;
  input Boolean elementListInputs; // filter discrete variables out for inputs
  output list<DAE.Element>  outElements;
  output AvlTreePathFunction.Tree outFunctionTree;
  output list<DAE.Element>  outElementsNoDer;
  output list<Boolean>  outBooleanLst;
algorithm
  (outElements, outFunctionTree, outElementsNoDer, outBooleanLst) := matchcontinue(inElements, inInputData)
  local
    BackendDAE.Variables timevars;
    list<DAE.Element> rest, vars, elementsNoDer;
    DAE.Element var, var1;
    DAE.ComponentRef cref, dcref;
    list<DAE.ComponentRef> crefLst;
    DAE.Exp e;
    AvlTreePathFunction.Tree functions;
    DAE.Type tp;
    DAE.Exp binding, dbinding;
    list<Boolean> blst;
    Option<DAE.Exp> e_opt;
    String matrixName;

    case ({}, _)
    then (MetaModelica.Dangerous.listReverseInPlace(inElementsDer), inFunctionTree, MetaModelica.Dangerous.listReverseInPlace(inElementsNoDer), MetaModelica.Dangerous.listReverseInPlace(inBooleanLst));

    case ((var1 as DAE.VAR(componentRef = cref, ty= (DAE.T_COMPLEX(complexClassType=ClassInf.RECORD())),  binding=SOME(binding)))::rest, BackendDAE.DIFFINPUTDATA(matrixName=SOME(matrixName))) algorithm
      dcref := createDiffedCrefName(cref, matrixName);
      var := DAEUtil.replaceCrefInVar(dcref, var1);
      (dbinding,_) := differentiateExp(binding, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      var := DAEUtil.replaceBindungInVar(dbinding, var);
      vars := var::inElementsDer;
      blst := true::inBooleanLst;
      (vars, functions, elementsNoDer, blst) := differentiateElementVars(rest, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, vars, inElementsNoDer, blst, maxIter, elementListInputs);
    then (vars, functions, elementsNoDer, blst);

    case ((var1 as DAE.VAR(componentRef = cref, ty= (DAE.T_COMPLEX(complexClassType=ClassInf.RECORD()))))::rest, BackendDAE.DIFFINPUTDATA(matrixName=SOME(matrixName))) algorithm
      dcref := createDiffedCrefName(cref, matrixName);
      var := DAEUtil.replaceCrefInVar(dcref, var1);

      //crefLst = List.map1(varLst,Expression.generateCrefsFromExpVar,dcref);
      //tpLst = List.map(varLst,Types.getVarType);
      //newVars = List.threadMap1(crefLst, tpLst, DAEUtil.replaceCrefandTypeInVar, var);
      //elementsNoDer = List.append_reverse(newVars,inElementsNoDer);

      vars := var::inElementsDer;
      blst := true::inBooleanLst;
      (vars, functions, elementsNoDer, blst) := differentiateElementVars(rest, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, vars, inElementsNoDer, blst, maxIter, elementListInputs);
    then (vars, functions, elementsNoDer, blst);

    case((var as DAE.VAR(binding=SOME(binding)))::rest, BackendDAE.DIFFINPUTDATA(independenentVars=SOME(timevars))) algorithm
      // check if bindung depends on independentVars
      crefLst := Expression.extractCrefsFromExp(binding);
      ({},{}) := BackendVariable.getVarLst(crefLst, timevars);

      vars := var::inElementsNoDer;
      blst := false::inBooleanLst;
      (vars, functions, elementsNoDer, blst) := differentiateElementVars(rest, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, inElementsDer, vars, blst, maxIter, elementListInputs);
    then (vars, functions, elementsNoDer, blst);

    case((var1 as DAE.VAR(componentRef = cref, ty=tp, binding=SOME(binding)))::rest, _) algorithm
      if elementListInputs then
        true := Types.isRealOrSubTypeReal(tp);
      end if;
      e := Expression.crefExp(cref);
      (e, functions) := differentiateCrefs(e, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      dcref := Expression.expCref(e);
      var := DAEUtil.replaceCrefInVar(dcref, var1);
      (dbinding, functions) := differentiateExp(binding, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      var := DAEUtil.replaceBindungInVar(dbinding, var);
      vars := var::inElementsDer;
      blst := true::inBooleanLst;
      (vars, functions, elementsNoDer, blst) := differentiateElementVars(rest, inDiffwrtCref, inInputData, inDiffType, functions, vars, inElementsNoDer, blst, maxIter, elementListInputs);
    then (vars, functions, elementsNoDer, blst);

    case((var1 as DAE.VAR(componentRef = cref, ty=tp, binding=NONE()))::rest, _) algorithm
      if elementListInputs then
        true := Types.isRealOrSubTypeReal(tp);
      end if;
      e := Expression.crefExp(cref);
      (e, functions) := differentiateCrefs(e, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, maxIter);
      dcref := Expression.expCref(e);
      var := DAEUtil.replaceCrefInVar(dcref, var1);
      vars := var::inElementsDer;
      blst := true::inBooleanLst;
      (vars, functions, elementsNoDer, blst) := differentiateElementVars(rest, inDiffwrtCref, inInputData, inDiffType, functions, vars, inElementsNoDer, blst, maxIter, elementListInputs);
    then (vars, functions, elementsNoDer, blst);

    // a Real variable whose binding has no derivative is an error
    case((var as DAE.VAR(ty=tp, binding=e_opt))::rest, _)
      guard isNone(e_opt) or not Types.isRealOrSubTypeReal(Types.arrayElementType(tp))
      algorithm
      elementsNoDer := var::inElementsNoDer;
      blst := false::inBooleanLst;
      (vars, functions, elementsNoDer, blst) := differentiateElementVars(rest, inDiffwrtCref, inInputData, inDiffType, inFunctionTree, inElementsDer, elementsNoDer, blst, maxIter, elementListInputs);
    then (vars, functions, elementsNoDer, blst);
  end matchcontinue;
end differentiateElementVars;

protected function differentiateFunction1 "Author: Frenkel TUD"
  input Absyn.Path inFuncName;
  input DAE.FunctionDefinition inMapper;
  input DAE.Type inTp;
  input list<DAE.Exp> expl;
  input BackendDAE.DifferentiateInputArguments inDiffArgs;
  output Absyn.Path outFuncName;
  output list<Boolean> blst;
algorithm
  (outFuncName,blst) := matchcontinue (inMapper, inTp, inDiffArgs)
    local
      AvlTreePathFunction.Tree functions;
      Absyn.Path default,fname,da,inDFuncName;
      list<tuple<Integer,DAE.derivativeCond>> cr;
      Integer derivativeOrder;
      list<DAE.FuncArg> funcArg;
      list<DAE.Type> tplst;
      list<Boolean> bl;
      list<Absyn.Path> lowerOrderDerivatives;
      DAE.FunctionDefinition mapper;
      DAE.Type tp;
      array<Boolean> ba;

    // check conditions, order=1
    case (DAE.FUNCTION_DER_MAPPER(derivativeFunction=inDFuncName,derivativeOrder=derivativeOrder,conditionRefs=cr), DAE.T_FUNCTION(funcArg=funcArg), _)
      guard intEq(1,derivativeOrder)
      algorithm
         tplst := List.map(funcArg,Types.funcArgType);
         ba := Array.mapList(tplst, diffableTypes);
         bl := checkDerFunctionConds(ba,cr,expl,inDiffArgs);
      then
        (inDFuncName,bl);
    // check conditions, order>1
    case (DAE.FUNCTION_DER_MAPPER(derivativeFunction=inDFuncName,derivativeOrder=derivativeOrder,conditionRefs=cr), tp, (_,_,_,functions))
      guard not intEq(1,derivativeOrder)
      algorithm
         // get n-1 func name
         fname := getlowerOrderDerivative(inFuncName,functions);
         // get mapper
         (mapper,tp) := getFunctionMapper(fname,functions);
         // get bool list
         (_,blst) := differentiateFunction1(fname,mapper,tp,expl,inDiffArgs);
         // count true
         (bl,_) := List.split1OnTrue(blst, valueEq, true);
         ba := arrayAppend(arrayCreate(listLength(blst), false), listArray(bl));
         bl := checkDerFunctionConds(ba,cr,expl,inDiffArgs);
      then
        (inDFuncName,bl);
    // conditions failed use default
    case (DAE.FUNCTION_DER_MAPPER(derivedFunction=fname,derivativeOrder=derivativeOrder,defaultDerivative=SOME(default),lowerOrderDerivatives=lowerOrderDerivatives), tp, _)
      algorithm
          (da,bl) := differentiateFunction1(inFuncName,DAE.FUNCTION_DER_MAPPER(fname,default,derivativeOrder,{},SOME(default),lowerOrderDerivatives),tp,expl,inDiffArgs);
      then
        (da,bl);
  end matchcontinue;
end differentiateFunction1;

protected function checkDerivativeFunctionInputs "Author: Frenkel TUD"
  input list<Boolean> blst;
  input DAE.Type tp;
  input DAE.Type dtp;
  output Boolean outBoolean;
  output list<DAE.Type> outExpectedTypeLst;
algorithm
  (outBoolean,outExpectedTypeLst) := matchcontinue(tp, dtp)
    local
      list<DAE.FuncArg> falst,falst1,falst2,dfalst;
      list<DAE.Type> tlst,dtlst;
      Boolean ret;

    case (DAE.T_FUNCTION(funcArg=falst), DAE.T_FUNCTION(funcArg=dfalst)) algorithm
      // generate expected function inputs
      (falst1,_) := List.splitOnBoolList(falst,blst);
      falst2 := listAppend(falst,falst1);
      // compare with derivative function inputs
      tlst := List.map(falst2,Types.funcArgType);
      dtlst := List.map(dfalst,Types.funcArgType);
      ret := List.isEqualOnTrue(tlst,dtlst,Types.equivtypes);
    then (ret,tlst);

    case (_, _)
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("-Differentiate.checkDerivativeFunctionInputs failed\n");
      then fail();
  end matchcontinue;
end checkDerivativeFunctionInputs;

protected function checkDerFunctionConds "Author: Frenkel TUD"
  input array<Boolean> inbarr;
  input list<tuple<Integer,DAE.derivativeCond>> icrlst;
  input list<DAE.Exp> expl;
  input BackendDAE.DifferentiateInputArguments inDiffArgs;
  output list<Boolean> outblst;
protected
  Integer i;
  DAE.derivativeCond dc;
  DAE.Exp e;
  Absyn.Path p1, p2;
  array<Boolean> ba = inbarr;
  DAE.ComponentRef diffwrtCref;
  BackendDAE.DifferentiateInputData inputData;
  BackendDAE.DifferentiationType diffType;
  AvlTreePathFunction.Tree functionTree;
algorithm
  (diffwrtCref, inputData, diffType, functionTree) := inDiffArgs;

  for tpl in icrlst loop
    (i, dc) := tpl;

    () := matchcontinue dc
      // Zero derivative, check that it's actually zero.
      case DAE.ZERO_DERIVATIVE()
        algorithm
          // Get expression.
          e := listGet(expl, i);
          // Differentiate exp.
          (e, functionTree) := differentiateExp(e, diffwrtCref, inputData, diffType, functionTree, defaultMaxIter);
          true := isZeroDerivative(e);
        then
          ();

      case DAE.NO_DERIVATIVE(binding = DAE.CALL(path = p1))
        algorithm
          // Get expression.
          DAE.CALL(path = p2) := listGet(expl, i);
          true := AbsynUtil.pathEqual(p1, p2);
        then
          ();

      case DAE.NO_DERIVATIVE(binding = DAE.ICONST()) then ();

      else
        algorithm
          true := Flags.isSet(Flags.FAILTRACE);
          Debug.traceln("-Differentiate.checkDerFunctionConds failed");
        then
          fail();

    end matchcontinue;

    // Remove input from array.
    arrayUpdate(ba, i, false);
  end for;

  outblst := arrayList(ba);
end checkDerFunctionConds;

protected function zeroOfType
  "Zero seed of the given type, for arguments and record components that have no
   derivative of their own. Differentiation yields a real zero for those, which
   is not type correct in a String, Boolean, enumeration or record slot."
  input DAE.Type inType;
  output DAE.Exp outZero;
algorithm
  outZero := match inType
    local
      Absyn.Path path;
      String name;
      list<DAE.Var> varLst;

    case DAE.T_STRING() then DAE.SCONST("");
    case DAE.T_BOOL() then DAE.BCONST(false);

    case DAE.T_ENUMERATION(path = path, names = name :: _)
      then DAE.ENUM_LITERAL(AbsynUtil.suffixPath(path, name), 1);

    case DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(path = path), varLst = varLst)
      then DAE.CALL(path, list(zeroOfType(DAEUtil.varType(v)) for v in varLst),
                    DAE.CALL_ATTR(inType, false, false, false, false, DAE.NO_INLINE()));

    case DAE.T_ARRAY() guard Types.isRealOrSubTypeReal(Types.arrayElementType(inType))
      then Expression.createZeroExpression(inType);

    else Expression.makeConstZero(inType);
  end match;
end zeroOfType;

protected function typedZeroSeed
  "The zero seeds of the arguments of a partially differentiated call are made
   by differentiating them with respect to a dummy variable, which yields a real
   zero for an argument that has no derivative of its own. A record, String,
   Boolean or enumeration argument needs a seed of its own type, a real zero in
   such a slot does not compile."
  input DAE.Exp inArg;
  input DAE.Exp inZero;
  output DAE.Exp outZero = inZero;
protected
  DAE.Type ty;
algorithm
  if Expression.isZero(inZero) then
    ty := Expression.typeof(inArg);
    if Types.isRecord(ty) or Types.isString(ty) or Types.isBoolean(ty) or Types.isEnumeration(ty) then
      outZero := zeroOfType(ty);
    end if;
  end if;
end typedZeroSeed;

protected function isZeroDerivative
  "Returns true if the given differentiated expression is zero. In contrast to
   Expression.isZero this also handles record valued derivatives, which are
   built as record constructors with one zero per component, and the seeds of
   String, Boolean and enumeration components, which have no derivative."
  input DAE.Exp inExp;
  output Boolean outZero;
algorithm
  outZero := match inExp
    local
      list<DAE.Exp> expl;
      Absyn.Path path, rpath;

    case DAE.RECORD(exps = expl)
      then List.all(expl, isZeroDerivative);

    // a record constructor call, i.e. the call path is the record path
    case DAE.CALL(path = path, expLst = expl, attr = DAE.CALL_ATTR(ty = DAE.T_COMPLEX(complexClassType = ClassInf.RECORD(path = rpath))))
      guard AbsynUtil.pathEqual(path, rpath)
      then List.all(expl, isZeroDerivative);

    case DAE.ARRAY(array = expl)
      then List.all(expl, isZeroDerivative);

    // the seed of a String, Boolean or enumeration component, which has no
    // derivative of its own. A component reference is not one of these, a
    // Jacobian differentiates such a component to a seed variable.
    case DAE.SCONST() then true;
    case DAE.BCONST() then true;
    case DAE.ENUM_LITERAL() then true;

    else Expression.isZero(inExp);
  end match;
end isZeroDerivative;

protected function getlowerOrderDerivative "Author: Frenkel TUD"
  input Absyn.Path fname;
  input AvlTreePathFunction.Tree functions;
  output Absyn.Path outFName;
algorithm
  outFName := match functions
    local
      list<DAE.FunctionDefinition> flst;
      list<Absyn.Path> lowerOrderDerivatives;
      Absyn.Path name;
    case _
      algorithm
          SOME(DAE.FUNCTION(functions=flst)) := AvlTreePathFunction.get(functions,fname);
          DAE.FUNCTION_DER_MAPPER(lowerOrderDerivatives=lowerOrderDerivatives) := getFunctionMapper1(flst);
          name := List.last(lowerOrderDerivatives);
      then name;
  end match;
end getlowerOrderDerivative;

public function getFunctionMapper "Author: Frenkel TUD"
  input Absyn.Path fname;
  input AvlTreePathFunction.Tree functions;
  output DAE.FunctionDefinition mapper;
  output DAE.Type tp;
algorithm
  (mapper,tp) := matchcontinue functions
    local
      list<DAE.FunctionDefinition> flst;
      DAE.Type t;
      DAE.FunctionDefinition m;
      String s;
    case _
      algorithm
        SOME(DAE.FUNCTION(functions=flst,type_=t)) := AvlTreePathFunction.get(functions,fname);
        m := getFunctionMapper1(flst);
      then (m,t);
    case _
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        s := AbsynUtil.pathString(fname);
        s := stringAppend("-Differentiate.getFunctionMapper failed for function ",s);
        Debug.traceln(s);
      then
        fail();
  end matchcontinue;
end getFunctionMapper;

protected function getFunctionMapper1 "Author: Frenkel TUD"
  input list<DAE.FunctionDefinition> inFuncDefs;
  output DAE.FunctionDefinition mapper;
algorithm
  mapper := matchcontinue inFuncDefs
    local
      DAE.FunctionDefinition m;
      list<DAE.FunctionDefinition> funcDefs;

    case (m as DAE.FUNCTION_DER_MAPPER())::_ then m;
    case _::funcDefs
    algorithm
      m := getFunctionMapper1(funcDefs);
    then m;
    case _
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        Debug.trace("-Differentiate.getFunctionMapper1 failed\n");
      then
        fail();
  end matchcontinue;
end getFunctionMapper1;

protected function diffableTypes
  input DAE.Type inType;
  output Boolean out = Types.isRealOrSubTypeReal(inType) or Types.isRecord(inType);
end diffableTypes;


//
// util functions for Types: DifferentiateInputData, DifferentiateInputArguments, DifferentiationType
//

protected function addDependentVars
  input list<BackendDAE.Var> inVarsLst;
  input BackendDAE.DifferentiateInputData inDiffData;
  output BackendDAE.DifferentiateInputData outDiffData = inDiffData;
protected
  BackendDAE.Variables depVars;
algorithm
  if isSome(outDiffData.dependenentVars) then
    depVars := BackendVariable.addVars(inVarsLst, Util.getOption(outDiffData.dependenentVars));
  else
    depVars := BackendVariable.listVar(inVarsLst);
  end if;
  outDiffData.dependenentVars := SOME(depVars);
end addDependentVars;

protected function reductionIteratorVar
  "Returns a discrete reduction iterator as a variable. Fails for other iterators."
  input DAE.ReductionIterator iter;
  output BackendDAE.Var var;
protected
  String id;
  DAE.Type ty;
algorithm
  DAE.REDUCTIONITER(id = id, ty = ty) := iter;
  true := Types.isDiscreteType(ty);
  var := BackendDAE.VAR(ComponentReferenceBasics.makeCrefIdent(id, ty, {}), BackendDAE.DISCRETE(), DAE.BIDIR(), DAE.NON_PARALLEL(), ty, NONE(), NONE(), {}, DAE.emptyElementSource, NONE(), NONE(), NONE(), NONE(), DAE.NON_CONNECTOR(), false, false, false);
end reductionIteratorVar;

protected function addGlobalVars
  input list<BackendDAE.Var> inVarsLst;
  input BackendDAE.DifferentiateInputData inDiffData;
  output BackendDAE.DifferentiateInputData outDiffData = inDiffData;
protected
  BackendDAE.Variables glVars;
algorithm
  if isSome(outDiffData.knownVars) then
    // addVars updates the arrays of the shared known variables in place
    glVars := BackendVariable.addVars(inVarsLst, BackendVariable.copyVariables(Util.getOption(outDiffData.knownVars)));
  else
    glVars := BackendVariable.listVar(inVarsLst);
  end if;
  outDiffData.knownVars := SOME(glVars);
end addGlobalVars;

protected function lowerVarsElementVars
  input list<DAE.Element> inElementLstVars;
  input AvlTreePathFunction.Tree functions;
  output list< BackendDAE.Var> varsLst;
  output list< BackendDAE.Equation> eqnsLst;
  output list< BackendDAE.Equation> reqnsLst;
protected
  list<BackendDAE.Var> vars, knvars, exvars;
algorithm
  try
    (vars, knvars, exvars, eqnsLst, reqnsLst) :=
      BackendDAECreate.lowerVars(inElementLstVars, functions);
    varsLst := listAppend(exvars, listAppend(vars, knvars));
  else
    true := Flags.isSet(Flags.FAILTRACE);
    Debug.traceln("- Differentiate.lowerVarsElementVars failed.");
    fail();
  end try;
end lowerVarsElementVars;

protected function addElementVars2Dep
  input list<DAE.Element> inElementLstVars;
  input AvlTreePathFunction.Tree inFunctions;
  input BackendDAE.DifferentiateInputData inDiffData;
  output BackendDAE.DifferentiateInputData outDiffData;
  output list< BackendDAE.Equation> outEqnsLst;
protected
  list<BackendDAE.Var> varsLst;
algorithm
  try
    (varsLst, outEqnsLst) := lowerVarsElementVars(inElementLstVars, inFunctions);
    outDiffData := addDependentVars(varsLst, inDiffData);
  else
    Error.addMessage(Error.INTERNAL_ERROR, {"Differentiate.addElementVars2Dep failed"});
    fail();
  end try;
end addElementVars2Dep;

protected function addConstantVars2Dep
  "Adds the local variables that no statement changes and whose binding has a
  zero derivative to the dependent variables, which have a zero derivative."
  input list<DAE.Element> localVars;
  input list<DAE.Statement> body;
  input AvlTreePathFunction.Tree functions;
  input output BackendDAE.DifferentiateInputData diffData;
  output list<DAE.Element> otherVars = {};
protected
  list<DAE.Ident> assigned;
  Boolean constant_;
algorithm
  assigned := list(ComponentReferenceBasics.crefFirstIdent(cr)
    for cr guard not ComponentReference.isWild(cr) in CheckModel.algorithmStatementListOutputs(body, DAE.NOT_EXPAND()));

  for var in localVars loop
    constant_ := match var
      local
        DAE.Exp binding;
      case DAE.VAR(binding = SOME(binding))
        then not listMember(ComponentReferenceBasics.crefFirstIdent(var.componentRef), assigned)
          and List.all(Expression.extractUniqueCrefsFromExp(binding), function isDependentVarNoSubs(inputData = diffData));
      else false;
    end match;

    if constant_ then
      (diffData, _) := addElementVars2Dep({var}, functions, diffData);
    else
      otherVars := var :: otherVars;
    end if;
  end for;
  otherVars := listReverse(otherVars);
end addConstantVars2Dep;

protected function isDependentVarNoSubs
  input DAE.ComponentRef cr;
  input BackendDAE.DifferentiateInputData inputData;
  output Boolean b = isDependentVar(ComponentReference.crefStripSubs(cr), inputData);
end isDependentVarNoSubs;

protected function dumpInputData
  input BackendDAE.DifferentiateInputData inDiffData;
protected
  Option<BackendDAE.Variables> independenentVars;
  Option<BackendDAE.Variables> dependenentVars;
  Option<BackendDAE.Variables> knownVars;
  Option<BackendDAE.Variables> allVars;
  list<BackendDAE.Var> controlVars;
  list<.DAE.ComponentRef> diffCrefs;
  Option<String> matrixName;
algorithm
   print("### dumpInputData ###\n");
   if isSome(inDiffData.matrixName) then
     print("### for " + Util.getOption(inDiffData.matrixName) +" ###\n");
   end if;
   if isSome(inDiffData.independenentVars) then
     print("independentVars:\n");
     BackendDump.printVariables(Util.getOption(inDiffData.independenentVars));
   end if;
   if isSome(inDiffData.dependenentVars) then
     print("dependenentVars:\n");
     BackendDump.printVariables(Util.getOption(inDiffData.dependenentVars));
   end if;
   if isSome(inDiffData.knownVars) then
     print("knownVars:\n");
     BackendDump.printVariables(Util.getOption(inDiffData.knownVars));
   end if;
   if isSome(inDiffData.allVars) then
     print("allVars:\n");
     BackendDump.printVariables(Util.getOption(inDiffData.allVars));
   end if;
   if not listEmpty(inDiffData.controlVars) then
     print("controlVars:\n");
     BackendDump.printVarList(inDiffData.controlVars);
   end if;
   if not listEmpty(inDiffData.diffCrefs) then
     print("diffCrefs:\n" + ComponentReferenceBasics.printComponentRefListStr(inDiffData.diffCrefs) + "\n");
   end if;
end dumpInputData;

protected function isParamOrConstant
  input DAE.ComponentRef cref;
  input BackendDAE.DifferentiateInputData diffData;
  output Boolean b;
algorithm
  b := match diffData
    local
      BackendDAE.Variables knownVars;
      Option<list<BackendDAE.Var>> var_lst;
      BackendDAE.Var var;
    case BackendDAE.DIFFINPUTDATA(knownVars = SOME(knownVars)) algorithm
      var_lst := BackendVariable.getVarTryHard(cref, knownVars);
      if isSome(var_lst) then
        var :: _ := Util.getOption(var_lst);
        b := BackendVariable.isParamOrConstant(var);
      else
        b := false;
      end if;
    then b;
    else false;
  end match;
end isParamOrConstant;

annotation(__OpenModelica_Interface="backend");
end Differentiate;

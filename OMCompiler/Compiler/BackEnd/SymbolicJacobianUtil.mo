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

encapsulated package SymbolicJacobianUtil
"Jacobians of equation systems that the causalization and the code generation need: their analysis, sparsity patterns and the evaluation of constant Jacobians."

public import BackendDAE;
public import BackendVarTransform;
public import DAE;

protected import Absyn;
protected import Array;
protected import BackendDAEUtil;
protected import BackendDump;
protected import BackendEquation;
protected import BackendVariable;
protected import Ceval;
protected import Coloring;
protected import ComponentReference;
protected import ComponentReferenceBasics;
protected import Debug;
protected import Differentiate;
protected import Error;
protected import ExpandableArray;
protected import ExecStat.execStat;
protected import Expression;
protected import ExpressionBasics;
protected import ExpressionSimplify;
protected import Flags;
protected import List;
protected import UnorderedMap;
protected import UnorderedSet;
protected import Util;
protected import Values;
protected import Vector;

// From User Documentation for ida v5.4.0 equation (2.5) aka Alpha
// is the scalar in the system Jacobian, proportional to the inverse of the step
// size used for DAE_Mode symbolic jacobians
public constant String DAE_CJ = "$DAE_CJ";

public function stateOutputCref
  "The name of the output variable that the linearization adds for an output that
   is a state."
  input DAE.ComponentRef state;
  output DAE.ComponentRef cref = ComponentReference.prependStringCref("$OUT_", state);
end stateOutputCref;

public function evaluateConstantJacobian
  "Evaluate a constant Jacobian so we can solve a linear system during runtime"
  input Integer size;
  input list<tuple<Integer,Integer,BackendDAE.Equation>> jac;
  output list<list<Real>> vals;
protected
  array<array<Real>> valarr;
  list<array<Real>> tmp2;
algorithm
  valarr := evaluateConstantJacobianArray(size, jac);
  tmp2 := arrayList(valarr);
  vals := List.map(tmp2,arrayList);
end evaluateConstantJacobian;

public function evaluateConstantJacobianArray
  "Evaluate a constant Jacobian so we can solve a linear system during runtime"
  input Integer size;
  input list<tuple<Integer,Integer,BackendDAE.Equation>> jac;
  output array<array<Real>> valarr;
protected
  array<Real> tmp;
  list<array<Real>> tmp2;
algorithm
  tmp := arrayCreate(size,0.0);
  tmp2 := List.map(List.fill(tmp,size),arrayCopy);
  valarr := listArray(tmp2);
  List.map1_0(jac,evaluateConstantJacobian2,valarr);
end evaluateConstantJacobianArray;

protected function evaluateConstantJacobian2
  input tuple<Integer,Integer,BackendDAE.Equation> jac;
  input array<array<Real>> vals;
algorithm
  () := match jac
    local
      DAE.Exp exp;
      Integer i1,i2;
      Real r;
    case (i1,i2,BackendDAE.RESIDUAL_EQUATION(exp=exp))
      algorithm
        Values.REAL(r) := Ceval.cevalSimple(exp);
        arrayUpdate(arrayGet(vals,i1),i2,r);
      then ();
  end match;
end evaluateConstantJacobian2;

public function constantJacobianZeroPivot
  "Returns the first k with U(k,k) = 0 in the LU factorization with partial
  pivoting of a constant Jacobian, as INFO of LAPACK dgetrf, or 0. Only the
  non-zero elements are stored."
  input Integer size;
  input list<tuple<Integer,Integer,BackendDAE.Equation>> jac;
  output Integer info = 0;
protected
  array<list<tuple<Integer,Real>>> rows = arrayCreate(size, {});
  array<list<Integer>> colRows = arrayCreate(size, {});
  array<Boolean> pivoted = arrayCreate(size, false);
  Integer i, j, p;
  Real r, piv;
  DAE.Exp exp;
  list<tuple<Integer,Real>> row, pivotRow;
algorithm
  for e in jac loop
    (i, j, BackendDAE.RESIDUAL_EQUATION(exp = exp)) := e;
    Values.REAL(r) := Ceval.cevalSimple(exp);
    if r <> 0.0 then
      arrayUpdate(rows, i, (j, r) :: rows[i]);
      arrayUpdate(colRows, j, i :: colRows[j]);
    end if;
  end for;

  for i in 1:size loop
    arrayUpdate(rows, i, List.sort(rows[i], sparseElementColumnGt));
  end for;

  // colRows[k] holds every row that has a non-zero in column k, and also rows
  // that are pivoted or lost that non-zero.
  for k in 1:size loop
    p := 0;
    piv := 0.0;
    for i in colRows[k] loop
      r := sparseRowLeadingValue(rows[i], k);
      if not pivoted[i] and abs(r) > abs(piv) then
        p := i;
        piv := r;
      end if;
    end for;

    if p == 0 then
      info := k;
      return;
    end if;

    arrayUpdate(pivoted, p, true);
    _ :: pivotRow := rows[p];
    for i in colRows[k] loop
      if not pivoted[i] then
        r := sparseRowLeadingValue(rows[i], k);
        if r <> 0.0 then
          _ :: row := rows[i];
          arrayUpdate(rows, i, sparseRowSubtract(row, pivotRow, r / piv, i, colRows));
        end if;
      end if;
    end for;
    arrayUpdate(colRows, k, {});
  end for;
end constantJacobianZeroPivot;

protected function sparseElementColumnGt
  input tuple<Integer,Real> e1;
  input tuple<Integer,Real> e2;
  output Boolean gt = Util.tuple21(e1) > Util.tuple21(e2);
end sparseElementColumnGt;

protected function sparseRowLeadingValue
  "The value in column col of a row whose columns before col are eliminated."
  input list<tuple<Integer,Real>> row;
  input Integer col;
  output Real value;
algorithm
  value := match row
    local
      Integer c;
      Real v;
    case (c, v) :: _ guard c == col then v;
    else 0.0;
  end match;
end sparseRowLeadingValue;

protected function sparseRowSubtract
  "Returns row - factor * pivotRow. Adds rowIndex to colRows for each fill-in."
  input list<tuple<Integer,Real>> row;
  input list<tuple<Integer,Real>> pivotRow;
  input Real factor;
  input Integer rowIndex;
  input array<list<Integer>> colRows;
  output list<tuple<Integer,Real>> outRow = {};
protected
  list<tuple<Integer,Real>> r1 = row, r2 = pivotRow, rest1, rest2;
  Integer c1, c2;
  Real v1, v2, v;
algorithm
  while not (listEmpty(r1) or listEmpty(r2)) loop
    (c1, v1) :: rest1 := r1;
    (c2, v2) :: rest2 := r2;
    if c1 < c2 then
      outRow := (c1, v1) :: outRow;
      r1 := rest1;
    elseif c2 < c1 then
      outRow := (c2, -factor * v2) :: outRow;
      arrayUpdate(colRows, c2, rowIndex :: colRows[c2]);
      r2 := rest2;
    else
      v := v1 - factor * v2;
      if v <> 0.0 then
        outRow := (c1, v) :: outRow;
      end if;
      r1 := rest1;
      r2 := rest2;
    end if;
  end while;

  for e in r2 loop
    (c2, v2) := e;
    outRow := (c2, -factor * v2) :: outRow;
    arrayUpdate(colRows, c2, rowIndex :: colRows[c2]);
  end for;
  outRow := List.append_reverse(outRow, r1);
end sparseRowSubtract;

public function generateSparsePattern "author: wbraun
  Function generated for a given set of variables and
  equations the sparsity pattern and a coloring of Jacobian matrix A^(NxM).
    col: N = size(diffVars)
    rows : M = size(diffedVars)
  The sparsity pattern is represented basically as a list of lists, every list
  represents the non-zero elements of a row.

  The coloring is saved as a list of lists, every list contains the
  cols with the same color."
  input BackendDAE.BackendDAE inBackendDAE;
  input list<BackendDAE.Var> inIndependentVars "vars";
  input list<BackendDAE.Var> inDependentVars "eqns";
  input Boolean nonlinearPattern = false;
  input Boolean withColoring = true "false gives one colour per column";
  output BackendDAE.SparsePattern outSparsePattern;
  output BackendDAE.SparseColoring outColoredCols;
protected
  constant Boolean debug = false;
  String patternName = if nonlinearPattern then "Nonlinear" else "Sparsity";
algorithm
  (outSparsePattern,outColoredCols) := matchcontinue(inBackendDAE,inIndependentVars,inDependentVars)
    local
      BackendDAE.Shared shared;
      BackendDAE.EqSystem syst, syst1;
      BackendDAE.StrongComponents comps;
      BackendDAE.AdjacencyMatrix adjMatrix, adjMatrixT;
      BackendDAE.Matching bdaeMatching;

      Integer sizeN, sizeM, adjSize, adjSizeT;
      Integer nonZeroElements;
      list<Integer> nodesEqnsIndex;
      list<list<Integer>> sparsepattern,sparsepatternT;
      list<BackendDAE.Var> jacDiffVars, dependentVars, independentVars;
      BackendDAE.Variables varswithDiffs;
      BackendDAE.EquationArray orderedEqns;
      array<Integer> ass1;
      array<list<Integer>> coloredArray;

      list<DAE.ComponentRef> depCompRefsLst, inDepCompRefsLst;
      array<DAE.ComponentRef> depCompRefs, inDepCompRefs;

      array<list<Integer>> eqnSparse, varSparse, sparseArray, sparseArrayT;
      array<Integer> mark, usedvar;

      BackendDAE.SparseColoring coloring;
      list<list<DAE.ComponentRef>> translated;
      list<tuple<DAE.ComponentRef,list<DAE.ComponentRef>>> sparsetuple, sparsetupleT;

    // if there are no independent var, no pattern needed, otherwise there
    // is an empty pattern for the dependent variables
    case (_,_,{}) then (({},{},({},{}),-1),{});
    case(BackendDAE.DAE(eqs = (syst as BackendDAE.EQSYSTEM(matching=bdaeMatching as BackendDAE.MATCHING(comps=comps, ass1=ass1)))::{}),independentVars,dependentVars)
      algorithm
        if Flags.isSet(Flags.DUMP_SPARSE_VERBOSE) then
          print(" start getting " + patternName + " pattern for variables : " + intString(listLength(dependentVars))  + " and the independent vars: " + intString(listLength(independentVars)) +"\n");
        end if;
        if debug then execStat("generateSparsePattern -> do start "); end if;
        // prepare crefs
        depCompRefsLst := List.map(dependentVars, BackendVariable.varCref);
        depCompRefs := listArray(depCompRefsLst);
        sizeM := arrayLength(depCompRefs);

        // create jacobian vars
        (jacDiffVars,inDepCompRefsLst) := createInDepVars(independentVars);
        inDepCompRefs := listArray(inDepCompRefsLst);
        sizeN := arrayLength(inDepCompRefs);

        // generate adjacency matrix including diff vars
        syst1 as BackendDAE.EQSYSTEM(orderedVars=varswithDiffs,orderedEqs=orderedEqns) := BackendDAEUtil.addVarsToEqSystem(syst,jacDiffVars);
        (adjMatrix, adjMatrixT) := BackendDAEUtil.adjacencyMatrix(syst1,BackendDAE.SPARSE(),NONE(),BackendDAEUtil.isInitializationDAE(inBackendDAE.shared));
        adjSize := arrayLength(adjMatrix) "number of equations";
        adjSizeT := arrayLength(adjMatrixT) "number of variables";

        // Debug dumping
        if Flags.isSet(Flags.DUMP_SPARSE_VERBOSE) then
          BackendDump.printVarList(BackendVariable.varList(varswithDiffs));
          BackendDump.printEquationList(BackendEquation.equationList(orderedEqns));
          BackendDump.dumpAdjacencyMatrix(adjMatrix);
          BackendDump.dumpAdjacencyMatrixT(adjMatrixT);
          BackendDump.dumpFullMatching(bdaeMatching);
        end if;

        // get indexes of diffed vars (rows)
        nodesEqnsIndex := BackendVariable.getVarIndexFromVars(dependentVars,varswithDiffs);
        nodesEqnsIndex := List.map1(nodesEqnsIndex, Array.getIndexFirst, ass1);

        // debug dump
        if Flags.isSet(Flags.DUMP_SPARSE_VERBOSE) then
          print("nodesEqnsIndexs: ");
          BackendDump.dumpAdjacencyRow(nodesEqnsIndex);
          print("\n");
          print("analytical Jacobians[" + patternName + "] -> build sparse graph: " + realString(clock()) + "\n");
        end if;

        // prepare data for getSparsePattern
        eqnSparse := arrayCreate(adjSize, {});
        varSparse := arrayCreate(adjSizeT, {});
        mark := arrayCreate(adjSizeT, 0);
        usedvar := arrayCreate(adjSizeT, 0);

        // make dependent variables as used if there are some
        // otherwise Array.setRange fails start is greater than end
        if (sizeN>0) then
          usedvar := Array.setRange(adjSizeT-(sizeN-1), adjSizeT, usedvar, 1);
        end if;

        if debug then execStat("generateSparsePattern -> start "); end if;
        eqnSparse := getSparsePattern(comps, eqnSparse, varSparse, mark, usedvar, 1, adjMatrix, adjMatrixT);
        if debug then execStat("generateSparsePattern -> end "); end if;
        // debug dump
        if Flags.isSet(Flags.DUMP_SPARSE_VERBOSE) then
          BackendDump.dumpSparsePatternArray(eqnSparse);
          print("analytical Jacobians[" + patternName + "] -> prepared arrayList for transpose list: " + realString(clock()) + "\n");
        end if;

        // select nodesEqnsIndex and map index to incoming vars
        sparseArray := Array.select(eqnSparse, nodesEqnsIndex);
        sparsepattern := arrayList(sparseArray);

        sparsepattern := List.map1List(sparsepattern, intSub, adjSizeT-sizeN);
        sparseArray := listArray(sparsepattern);

        if debug then execStat("generateSparsePattern -> postProcess "); end if;

        // transpose the column-based pattern to row-based pattern
        sparseArrayT := arrayCreate(sizeN,{});
        sparseArrayT := transposeSparsePattern(sparsepattern, sparseArrayT, 1);
        sparsepatternT := arrayList(sparseArrayT);
        nonZeroElements := List.lengthListElements(sparsepattern);
        if debug then execStat("generateSparsePattern -> transpose done "); end if;

        if Flags.isSet(Flags.DUMP_SPARSE_VERBOSE) then
          // dump statistics
          dumpSparsePatternStatistics(nonZeroElements,sparsepatternT);
          BackendDump.dumpSparsePattern(sparsepattern);
          BackendDump.dumpSparsePattern(sparsepatternT);
          //execStat("generateSparsePattern -> nonZeroElements: " + intString(nonZeroElements) + " " ,ClockIndexes.RT_CLOCK_EXECSTAT_BACKEND_MODULES);
        end if;

        // translated to DAE.ComRefs
        if listEmpty(sparsepattern) then
          sparsetuple := {};
          sparsetupleT := {};
        else
          translated := list(list(arrayGet(inDepCompRefs, i) for i in lst) for lst in sparsepattern);
          sparsetuple := list((cr,t) threaded for cr in depCompRefs, t in translated);
          translated := list(list(arrayGet(depCompRefs, i) for i in lst) for lst in sparsepatternT);
          sparsetupleT := list((cr,t) threaded for cr in inDepCompRefs, t in translated);
        end if;

        if debug then execStat("generateSparsePattern -> coloring start "); end if;
        if nonlinearPattern or not withColoring or Flags.isSet(Flags.DISABLE_COLORING) then
          //without coloring
          coloring := list({arrayGet(inDepCompRefs, i)} for i in 1:sizeN);
        else
          // get coloring based on sparse pattern
          coloredArray := Coloring.createColoring(sparseArray, sparseArrayT, sizeN, sizeM);
          coloring := list(list(arrayGet(inDepCompRefs, i) for i in lst) for lst in coloredArray);
        end if;
        if debug then execStat("generateSparsePattern -> coloring done "); end if;

        if Flags.isSet(Flags.DUMP_SPARSE_VERBOSE) then
          print("analytical Jacobians[" + patternName + "] -> ready! " + realString(clock()) + "\n");
        end if;

        outSparsePattern := (sparsetupleT, sparsetuple, (inDepCompRefsLst, depCompRefsLst), nonZeroElements);
        if Flags.isSet(Flags.DUMP_SPARSE) then
          BackendDump.dumpSparsityPattern(outSparsePattern, " --- " + patternName + " Pattern ---");
          BackendDump.dumpSparseColoring(coloring, " --- " + patternName + " Coloring ---");
        end if;
        if debug then execStat("generateSparsePattern -> final end "); end if;
      then (outSparsePattern, coloring);
    else
      algorithm
        Error.addInternalError("function generateSparsePattern failed", sourceInfo());
      then fail();
  end matchcontinue;
end generateSparsePattern;

protected function dumpSparsePatternStatistics
  input Integer nonZeroElements;
  input list<list<Integer>> sparsepatternT;
protected
  Integer maxDegree;
algorithm
  (_, maxDegree) := List.mapFold(sparsepatternT, findDegrees, 0);
  print("analytical Jacobians[SPARSE] -> got sparse pattern nonZeroElements: "+ String(nonZeroElements) + " maxNodeDegree: " + String(maxDegree) + " time : " + String(clock()) + "\n");
end dumpSparsePatternStatistics;

protected function findDegrees<T>
  input list<T> inList;
  input Integer inValue;
  output Integer outDegree;
  output Integer outMaxDegree;
algorithm
  outDegree := listLength(inList);
  outMaxDegree := intMax(inValue, outDegree);
end findDegrees;

protected function getSparsePattern
  input BackendDAE.StrongComponents inComponents;
  input array<list<Integer>> ineqnSparse; //
  input array<list<Integer>> invarSparse; //
  input array<Integer> inMark; //
  input array<Integer> inUsed; //
  input Integer inmarkValue;
  input BackendDAE.AdjacencyMatrix inMatrix;
  input BackendDAE.AdjacencyMatrix inMatrixT;
  output array<list<Integer>> outSparsePattern;
algorithm
  outSparsePattern := match (inComponents, ineqnSparse)
  local
    list<Integer> vars, vars1, eqns, eqns1;
    list<Integer> inputVars;
    list<list<Integer>> inputVarsLst;
    list<Integer> solvedVars;
    array<list<Integer>> result;
    Integer var, eqn;
    BackendDAE.StrongComponents rest;
    BackendDAE.StrongComponent comp;
    BackendDAE.InnerEquations innerEquations;
    case ({}, result) then result;

    case(BackendDAE.SINGLEEQUATION(eqn=eqn,var=var)::rest, result)
      algorithm
        inputVars := arrayGet(inMatrix, eqn);
        inputVars := List.removeOnTrue(var, intEq, inputVars);

        getSparsePattern2(inputVars, {var}, {eqn}, ineqnSparse, invarSparse, inMark, inUsed, inmarkValue);

        result := getSparsePattern(rest, result,  invarSparse, inMark, inUsed, inmarkValue+1, inMatrix, inMatrixT);
      then result;
    case(BackendDAE.SINGLEARRAY(eqn=eqn,vars=solvedVars)::rest, result)
      algorithm
        inputVars := arrayGet(inMatrix, eqn);
        inputVars := removeSolvedVars(inputVars, solvedVars);

        getSparsePattern2(inputVars, solvedVars, {eqn}, ineqnSparse, invarSparse, inMark, inUsed, inmarkValue);

        result := getSparsePattern(rest, result,  invarSparse, inMark, inUsed, inmarkValue+1, inMatrix, inMatrixT);
      then result;
    case(BackendDAE.SINGLEIFEQUATION(eqn=eqn,vars=solvedVars)::rest, result)
      algorithm
        inputVars := arrayGet(inMatrixT, eqn);
        inputVars := removeSolvedVars(inputVars, solvedVars);

        getSparsePattern2(inputVars, solvedVars, {eqn}, ineqnSparse, invarSparse, inMark, inUsed, inmarkValue);

        result := getSparsePattern(rest, result,  invarSparse, inMark, inUsed, inmarkValue+1, inMatrix, inMatrixT);
      then result;
    case(BackendDAE.SINGLEALGORITHM(eqn=eqn,vars=solvedVars)::rest, result)
      algorithm
        inputVars := arrayGet(inMatrix, eqn);
        inputVars := removeSolvedVars(inputVars, solvedVars);

        getSparsePattern2(inputVars, solvedVars, {eqn}, ineqnSparse, invarSparse, inMark, inUsed, inmarkValue);

        result := getSparsePattern(rest, result,  invarSparse, inMark, inUsed, inmarkValue+1, inMatrix, inMatrixT);
      then result;
    case(BackendDAE.SINGLECOMPLEXEQUATION(eqn=eqn,vars=solvedVars)::rest, result)
      algorithm
        inputVars := arrayGet(inMatrix, eqn);
        inputVars := removeSolvedVars(inputVars, solvedVars);

        getSparsePattern2(inputVars, solvedVars, {eqn}, ineqnSparse, invarSparse, inMark, inUsed, inmarkValue);

        result := getSparsePattern(rest, result,  invarSparse, inMark, inUsed, inmarkValue+1, inMatrix, inMatrixT);
      then result;
    case(BackendDAE.SINGLEWHENEQUATION(eqn=eqn,vars=solvedVars)::rest, result)
      algorithm
        inputVars := arrayGet(inMatrix, eqn);
        inputVars := removeSolvedVars(inputVars, solvedVars);

        getSparsePattern2(inputVars, solvedVars, {eqn}, ineqnSparse, invarSparse, inMark, inUsed, inmarkValue);

        result := getSparsePattern(rest, result,  invarSparse, inMark, inUsed, inmarkValue+1, inMatrix, inMatrixT);
      then result;
    case(BackendDAE.SINGLEIFEQUATION(eqn=eqn,vars=solvedVars)::rest, result)
      algorithm
        inputVars := arrayGet(inMatrix, eqn);
        inputVars := removeSolvedVars(inputVars, solvedVars);

        getSparsePattern2(inputVars, solvedVars, {eqn}, ineqnSparse, invarSparse, inMark, inUsed, inmarkValue);

        result := getSparsePattern(rest, result,  invarSparse, inMark, inUsed, inmarkValue+1, inMatrix, inMatrixT);
      then result;
    case(BackendDAE.EQUATIONSYSTEM(eqns=eqns,vars=solvedVars)::rest, result)
      algorithm
        inputVarsLst := List.map1(eqns, Array.getIndexFirst, inMatrix);
        inputVars := List.flatten(inputVarsLst);
        inputVars := removeSolvedVars(inputVars, solvedVars);

        getSparsePattern2(inputVars, solvedVars, eqns, ineqnSparse, invarSparse, inMark, inUsed, inmarkValue);

        result := getSparsePattern(rest, result,  invarSparse, inMark, inUsed, inmarkValue+1, inMatrix, inMatrixT);
      then result;
    case(BackendDAE.TORNSYSTEM(BackendDAE.TEARINGSET(residualequations=eqns,tearingvars=vars,innerEquations=innerEquations))::rest, result)
      algorithm
        (eqns1,inputVarsLst,_) := List.map_3(innerEquations, BackendDAEUtil.getEqnAndVarsFromInnerEquation);
        vars1 := List.flatten(inputVarsLst);
        eqns1 := listAppend(eqns, eqns1);
        solvedVars := listAppend(vars, vars1);

        inputVarsLst := List.map1(eqns1, Array.getIndexFirst, inMatrix);
        inputVars := List.flatten(inputVarsLst);
        inputVars := removeSolvedVars(inputVars, solvedVars);

        getSparsePattern2(inputVars, solvedVars, eqns1, ineqnSparse, invarSparse, inMark, inUsed, inmarkValue);

        result := getSparsePattern(rest, result,  invarSparse, inMark, inUsed, inmarkValue+1, inMatrix, inMatrixT);
      then result;
    else
       algorithm
         comp::_ := inComponents;
         BackendDump.dumpComponent(comp);
         Error.addInternalError("function getSparsePattern failed", sourceInfo());
       then fail();
  end match;
end getSparsePattern;

protected function removeSolvedVars
  input list<Integer> inputVars;
  input list<Integer> solvedVars;
  output list<Integer> outVars;
protected
  UnorderedSet<Integer> solved = UnorderedSet.fromList(solvedVars, Util.id, intEq);
algorithm
  outVars := list(v for v guard not UnorderedSet.contains(v, solved) in inputVars);
end removeSolvedVars;

protected function getSparsePattern2
  input list<Integer> inInputVars;
  input list<Integer> inSolvedVars;
  input list<Integer> inEqns;
  input array<list<Integer>> ineqnSparse;
  input array<list<Integer>> invarSparse;
  input array<Integer> inMark;
  input array<Integer> inUsed;
  input Integer inmarkValue;
protected
  list<Integer> localList;
algorithm
  localList := getSparsePatternHelp(inInputVars, invarSparse, inMark, inUsed, inmarkValue);
  List.map2_0(inSolvedVars, Array.updateIndexFirst, localList, invarSparse);
  List.map2_0(inEqns, Array.updateIndexFirst, localList, ineqnSparse);
end getSparsePattern2;

protected function getSparsePatternHelp
  input list<Integer> inInputVars;
  input array<list<Integer>> invarSparse;
  input array<Integer> inMark;
  input array<Integer> inUsed;
  input Integer inmarkValue;
  output list<Integer> outLocalList = {};
protected
  Integer arrayElement;
  list<Integer> varSparse;
algorithm
  for var in inInputVars loop
    arrayElement := arrayGet(inUsed, var);
    if intEq(1, arrayElement) then
      arrayElement := arrayGet(inMark, var);
      if not intEq(inmarkValue, arrayElement) then
        arrayUpdate(inMark, var, inmarkValue);
        outLocalList := var::outLocalList;
      end if;
    end if;

    varSparse := arrayGet(invarSparse, var);
    for v in varSparse loop
      arrayElement := arrayGet(inMark, v);
      if not intEq(inmarkValue, arrayElement) then
        arrayUpdate(inMark, v, inmarkValue);
        outLocalList := v::outLocalList;
      end if;
    end for;
  end for;
end getSparsePatternHelp;

public function transposeSparsePattern
  input list<list<Integer>> inSparsePattern;
  input array<list<Integer>> inAccumList;
  input Integer inValue;
  output array<list<Integer>> outSparsePattern = inAccumList;
protected
  Integer value = inValue;
  list<Integer> tmplist;
algorithm
  for oneList in inSparsePattern loop
    for oneElem in oneList loop
      tmplist := arrayGet(outSparsePattern,oneElem);
      MetaModelica.Dangerous.arrayUpdateNoBoundsChecking(outSparsePattern, oneElem, value::tmplist);
    end for;
    value := value + 1;
  end for;
end transposeSparsePattern;

public function createInDepVars
"This function creates variables for the dependecy
analysis, this needs to cosider different behavoir
clock stated and continuous states.
continuous states: der(x) > dependent and x > independent
clocked states: previous(x) > independent and x > dependent
"
  input list<BackendDAE.Var> independentVars;
  input Boolean createpDerStates = true;
  output list<BackendDAE.Var> outVars = {};
  output list<DAE.ComponentRef> outCrefs = {};
protected
  BackendDAE.Var var;
algorithm
  for v in independentVars loop
    if BackendVariable.isClockedStateVar(v) then
      var :=  BackendVariable.createClockedState(v);
      outVars := var::outVars;
      outCrefs := var.varName::outCrefs;
    elseif createpDerStates then
      outVars := BackendVariable.createpDerVar(v)::outVars;
      outCrefs := v.varName::outCrefs;
    else
      outVars := v::outVars;
      outCrefs := v.varName::outCrefs;
    end if;
  end for;
  outVars := listReverse(outVars);
  outCrefs := listReverse(outCrefs);
end createInDepVars;

public function getJacobianMatrixbyName
  input BackendDAE.SymbolicJacobians injacobianMatrices;
  input String inJacobianName;
  output Option<tuple<Option<BackendDAE.SymbolicJacobian>, BackendDAE.SparsePattern, BackendDAE.SparseColoring, BackendDAE.NonlinearPattern>> outMatrix;
algorithm
  outMatrix := match injacobianMatrices
    local
      tuple<Option<BackendDAE.SymbolicJacobian>, BackendDAE.SparsePattern, BackendDAE.SparseColoring, BackendDAE.NonlinearPattern> matrix;
      BackendDAE.SymbolicJacobians rest;
      String name;

    case (matrix as (SOME((_,name,_,_,_,_)), _, _, _))::_ guard
      stringEq(name, inJacobianName)
    then SOME(matrix);

    case _::rest
    then getJacobianMatrixbyName(rest, inJacobianName);

    else NONE();
  end match;
end getJacobianMatrixbyName;

public function getNonLinearVariables
  "Returns all nonlinear variables for the jacobian."
  input BackendDAE.Jacobian jacobian;
  output list<BackendDAE.Var> nonLin = {};
algorithm
    nonLin := match jacobian
      local
        list<BackendDAE.Var> diffVars;
        list<DAE.ComponentRef> dependentVarsCref;

      case BackendDAE.GENERIC_JACOBIAN(jacobian = SOME((_, _,diffVars, _, _, dependentVarsCref)))
        algorithm
          // nonlinear variables are those appearing in the jacobian
          for varCref in dependentVarsCref loop
            for var in diffVars loop
              if ComponentReferenceBasics.crefEqual(varCref, var.varName) then
                var.initNonlinear := true;
                nonLin := var::nonLin;
                break;
              end if;
            end for;
          end for;
      then nonLin;

      else {};
    end match;
  // ToDo
  // BackendDAE.FULL_JACOBIAN()
end getNonLinearVariables;

public function calculateJacobian "This function takes an array of equations and the variables of the equation
  and calculates the Jacobian of the equations."
  input BackendDAE.Variables inVariables;
  input BackendDAE.EquationArray inEquationArray;
  input BackendDAE.AdjacencyMatrix inAdjacencyMatrix;
  input Boolean differentiateIfExp "If true, allow differentiation of if-expressions";
  input BackendDAE.Shared iShared;
  output Option<list<tuple<Integer, Integer, BackendDAE.Equation>>> outTplIntegerIntegerEquationLstOption;
  output BackendDAE.Shared oShared;
algorithm
  (outTplIntegerIntegerEquationLstOption, oShared):=
  matchcontinue (inVariables, inEquationArray, inAdjacencyMatrix)
    local
      list<tuple<Integer, Integer, BackendDAE.Equation>> jac;
      BackendDAE.Variables vars;
      BackendDAE.EquationArray eqns;
      BackendDAE.AdjacencyMatrix m;
      BackendDAE.Shared shared;
    case (vars, eqns, m)
      algorithm
        (jac, shared) := calculateJacobianRows(eqns,vars,m,1,1,differentiateIfExp,iShared,BackendDAEUtil.varsInEqn);
      then
        (SOME(jac),shared);
    else (NONE(), iShared);  /* no analytic jacobian available */
  end matchcontinue;
end calculateJacobian;

protected function calculateJacobianRows "author: PA
  This function takes a list of Equations and a set of variables and
  calculates the Jacobian expression for each variable over each equations,
  returned in a sparse matrix representation.
  For example, the equation on index e1: 3ax+5yz+ zz  given the
  variables {x,y,z} on index x1,y1,z1 gives
  {(e1,x1,3a), (e1,y1,5z), (e1,z1,5y+2z)}"
  replaceable type Type_a subtypeof Any;
  input BackendDAE.EquationArray inEquationArray;
  input BackendDAE.Variables vars;
  input Type_a m;
  input Integer eqn_indx;
  input Integer scalar_eqn_indx;
  input Boolean differentiateIfExp "If true, allow differentiation of if-expressions";
  input BackendDAE.Shared iShared;
  input varsInEqnFunc varsInEqn;
  output list<tuple<Integer, Integer, BackendDAE.Equation>> outLst = {};
  output BackendDAE.Shared oShared = iShared;
  partial function varsInEqnFunc
    input Type_a m;
    input Integer indx;
    output list<Integer> outIntegerLst;
  end varsInEqnFunc;
protected
  Integer size, i, j, n, k;
  BackendDAE.Equation eqn;
algorithm
  i := eqn_indx;
  j := scalar_eqn_indx;
  size := 0;
  n := ExpandableArray.getLastUsedIndex(inEquationArray);
  // print("CalcJac(Eqs:" + intString(n) + ")\n");
  for k in 1:n loop
    if ExpandableArray.occupied(k, inEquationArray) then
      eqn := ExpandableArray.get(k, inEquationArray);
      (outLst, size, oShared) := calculateJacobianRow(eqn, vars,  m, i, j, differentiateIfExp, oShared, varsInEqn, outLst);
      i := i+1;
      j := j+size;
    end if;
  end for;
  outLst := MetaModelica.Dangerous.listReverseInPlace(outLst);
  // print("END_CalcJac(Size:" + intString(listLength(outLst)) + ")\n");
end calculateJacobianRows;

protected function calculateJacobianRow "author: PA
  Calculates the Jacobian for one equation. See calculateJacobianRows.
  inputs:  (Equation,
              BackendDAE.Variables,
              AdjacencyMatrix,
              AdjacencyMatrixT,
              int /* eqn index */)
  outputs: ((int  int  Equation) list option)"
  replaceable type Type_a subtypeof Any;
  input BackendDAE.Equation inEquation;
  input BackendDAE.Variables vars;
  input Type_a m;
  input Integer eqn_indx;
  input Integer scalar_eqn_indx;
  input Boolean differentiateIfExp "If true, allow differentiation of if-expressions";
  input BackendDAE.Shared iShared;
  input varsInEqnFunc fvarsInEqn;
  input list<tuple<Integer, Integer, BackendDAE.Equation>> iAcc;
  output list<tuple<Integer, Integer, BackendDAE.Equation>> outLst;
  output Integer size;
  output BackendDAE.Shared oShared;
  partial function varsInEqnFunc
    input Type_a m;
    input Integer indx;
    output list<Integer> outIntegerLst;
  end varsInEqnFunc;
algorithm
  (outLst, size, oShared):=  match inEquation
    local
      list<Integer> var_indxs,var_indxs_1,ds;
      list<tuple<Integer, Integer, BackendDAE.Equation>> eqns;
      DAE.Exp e,e1,e2;
      list<DAE.Exp> expl;
      list<list<DAE.Subscript>> subslst;
      DAE.ElementSource source;
      DAE.ComponentRef cr;
      String str;
      BackendDAE.Shared shared;

    // residual equations
    case BackendDAE.EQUATION(exp = e1,scalar=e2,source=source)
      algorithm
        var_indxs := fvarsInEqn(m, eqn_indx);
        // Remove duplicates and get in correct order: ascending index
        var_indxs_1 := List.sort(var_indxs,intGt);
        var_indxs_1 := List.sortedUnique(var_indxs_1, intEq);
        (eqns, shared) := calculateJacobianRow2(Expression.expSub(e1,e2), vars, scalar_eqn_indx, var_indxs_1,differentiateIfExp,iShared,source,iAcc);
      then
        (eqns, 1, shared);

    // residual equations
    case BackendDAE.RESIDUAL_EQUATION(exp=e,source=source)
      algorithm
        var_indxs := fvarsInEqn(m, eqn_indx);
        // Remove duplicates and get in correct order: ascending index
        var_indxs_1 := List.sort(var_indxs,intGt);
        var_indxs_1 := List.sortedUnique(var_indxs_1, intEq);
        (eqns, shared) := calculateJacobianRow2(e, vars, scalar_eqn_indx, var_indxs_1,differentiateIfExp,iShared,source,iAcc);
      then
        (eqns, 1, shared);

    // solved equations
    case BackendDAE.SOLVED_EQUATION(componentRef=cr,exp=e2,source=source)
      algorithm
        e1 := Expression.crefExp(cr);

        var_indxs := fvarsInEqn(m, eqn_indx);
        // Remove duplicates and get in correct order: ascending index
        var_indxs_1 := List.sort(var_indxs,intGt);
        var_indxs_1 := List.sortedUnique(var_indxs_1, intEq);
        (eqns, shared) := calculateJacobianRow2(Expression.expSub(e1,e2), vars, scalar_eqn_indx, var_indxs_1,differentiateIfExp,iShared,source,iAcc);
      then
        (eqns, 1, shared);

    // array equations
    case BackendDAE.ARRAY_EQUATION(dimSize=ds,left=e1,right=e2,source=source)
      algorithm
        e := Expression.expSub(e1,e2);
        (e,_) := Expression.extendArrExp(e,false);
        subslst := Expression.dimensionSizesSubscripts(ds);
        subslst := Expression.rangesToSubscripts(subslst);
        expl := List.map1r(subslst,Expression.applyExpSubscripts,e);

        var_indxs := fvarsInEqn(m, eqn_indx);
        // Remove duplicates and get in correct order: ascending index
        var_indxs_1 := List.sort(var_indxs,intGt);
        var_indxs_1 := List.sortedUnique(var_indxs_1, intEq);
        (eqns, shared) := calculateJacobianRowLst(expl, vars, scalar_eqn_indx, var_indxs_1,differentiateIfExp,iShared,source,iAcc);
        size := List.fold(ds,intMul,1);
      then
        (eqns, size, shared);

    else
      algorithm
        true := Flags.isSet(Flags.FAILTRACE);
        str := BackendDump.dumpEqnsStr({inEquation});
        Debug.traceln("- BackendDAE.calculateJacobianRow failed on " + str);
      then
        fail();
  end match;
end calculateJacobianRow;

protected function calculateJacobianRowLst "author: Frenkel TUD 2012-06
  calls calculateJacobianRow2 for a list of DAE.Exp"
  input list<DAE.Exp> inExps;
  input BackendDAE.Variables vars;
  input Integer eqn_indx;
  input list<Integer> inIntegerLst;
  input Boolean differentiateIfExp "If true, allow differentiation of if-expressions";
  input BackendDAE.Shared iShared;
  input DAE.ElementSource source;
  input list<tuple<Integer, Integer, BackendDAE.Equation>> iAcc;
  output list<tuple<Integer, Integer, BackendDAE.Equation>> outLst = iAcc;
  output BackendDAE.Shared oShared = iShared;
protected
  Integer eqn_indx_arr = eqn_indx;
algorithm
  for e in inExps loop
    (outLst, oShared) := calculateJacobianRow2(e,vars,eqn_indx_arr,inIntegerLst,differentiateIfExp,oShared,source,outLst);
    eqn_indx_arr := eqn_indx_arr + 1;
  end for;
end calculateJacobianRowLst;

protected function calculateJacobianRow2 "author: PA
  Differentiates expression for each variable cref.
  inputs: (DAE.Exp,
             BackendDAE.Variables,
             int, /* equation index */
             int list) /* var indexes */
  outputs: ((int int Equation) list option)"
  input DAE.Exp inExp;
  input BackendDAE.Variables vars;
  input Integer eqn_indx;
  input list<Integer> inIntegerLst;
  input Boolean differentiateIfExp "If true, allow differentiation of if-expressions";
  input BackendDAE.Shared iShared;
  input DAE.ElementSource source;
  input list<tuple<Integer, Integer, BackendDAE.Equation>> iAcc;
  output list<tuple<Integer, Integer, BackendDAE.Equation>> outLst = iAcc;
  output BackendDAE.Shared oShared = iShared;
protected
  DAE.Exp e, e_1, dcrexp;
  BackendDAE.Var v;
  DAE.ComponentRef cr, dcr;
  Integer vindx;
  String str;
algorithm
  try
    for vindx in inIntegerLst loop
      v := BackendVariable.getVarAt(vars, vindx);
      cr := BackendVariable.varCref(v);
      if BackendVariable.isStateVar(v) then
        dcr := ComponentReference.crefPrefixDer(cr);
        dcrexp := Expression.crefExp(cr);
        dcrexp := DAE.CALL(Absyn.IDENT("der"), {dcrexp}, DAE.callAttrBuiltinReal);
        (e, _) := Expression.replaceExp(inExp, dcrexp, Expression.crefExp(dcr));
      end if;
      (e_1, oShared) := Differentiate.differentiateExpCrefFullJacobian(inExp, cr, vars, oShared);
      // e_1 already simplified in Differentiate.differentiateExpCrefFullJacobian!
      if not Expression.isZero(e_1) then
        outLst := (eqn_indx,vindx,BackendDAE.RESIDUAL_EQUATION(e_1,source,BackendDAE.EQ_ATTR_DEFAULT_UNKNOWN))::outLst;
      end if;
    end for;
  else
    if Flags.isSet(Flags.FAILTRACE) then
      str := ExpressionBasics.printExpStr(inExp);
      Debug.traceln("- BackendDAE.calculateJacobianRow2 failed on " + str);
    end if;
    fail();
  end try;
end calculateJacobianRow2;

public function analyzeJacobian "author: PA
  Analyse the Jacobian to find out if the Jacobian of system of equations
  can be solved at compile time or runtime or if it is a non-linear system
  of equations."
  input BackendDAE.Variables vars;
  input BackendDAE.EquationArray eqns;
  input Option<list<tuple<Integer, Integer, BackendDAE.Equation>>> inTplIntegerIntegerEquationLstOption;
  output BackendDAE.JacobianType outJacobianType;
  output Boolean jacConstant "true if jac is constant, does not check rhs";
algorithm
  (outJacobianType,jacConstant):=
  matchcontinue inTplIntegerIntegerEquationLstOption
    local
      list<tuple<Integer, Integer, BackendDAE.Equation>> jac;
      Boolean b;
      BackendDAE.JacobianType jactype;
    case SOME(jac)
      algorithm
        //str = BackendDump.dumpJacobianStr(SOME(jac));
        //print("analyze Jacobian: \n" + str + "\n");
        b := jacobianNonlinear(vars, jac);
        // check also if variables occur in if expressions
        (_,false) := if not b then BackendDAEUtil.traverseBackendDAEExpsEqnsWithStop(eqns,varsNotInRelations,(vars,true)) else (vars,false);
        //print("jac type: JAC_NONLINEAR() \n");
      then
        (BackendDAE.JAC_NONLINEAR(),false);

    case SOME(jac)
      algorithm
        true := jacobianConstant(jac);
        b := rhsConstant(vars,eqns);
        jactype := if b then BackendDAE.JAC_CONSTANT() else BackendDAE.JAC_LINEAR();
        //print("jac type: " + if_(b,"JAC_CONSTANT()","JAC_LINEAR()")  + "\n");
      then
        (jactype,true);

    case SOME(_) then (BackendDAE.JAC_LINEAR(),false);
    case NONE() then (BackendDAE.JAC_NO_ANALYTIC(),false);
  end matchcontinue;
end analyzeJacobian;

protected function jacobianNonlinear "author: PA
  Check if Jacobian indicates a non-linear system.
  TODO: Algorithms and array equations"
  input BackendDAE.Variables vars;
  input list<tuple<Integer, Integer, BackendDAE.Equation>> inTplIntegerIntegerEquationLst;
  output Boolean isNonLinear = false;
protected
  DAE.Exp e1,e2,e;
  BackendDAE.Equation eq;
  tuple<Integer, Integer, BackendDAE.Equation> tpl;
algorithm
  for tpl in inTplIntegerIntegerEquationLst loop
    (_,_,eq) := tpl;
    isNonLinear := match eq
      case BackendDAE.EQUATION(exp = e1,scalar = e2)
        then jacobianNonlinearExp(vars, e1) or jacobianNonlinearExp(vars, e2);
      case BackendDAE.RESIDUAL_EQUATION(exp = e)
        then jacobianNonlinearExp(vars, e);
      end match;
    if isNonLinear then
      return;
    end if;
  end for;
end jacobianNonlinear;

protected function jacobianNonlinearExp "author: PA
  Checks whether the Jacobian indicates a non-linear system.
  This is true if the Jacobian contains any of the variables
  that is solved for."
  input BackendDAE.Variables vars;
  input DAE.Exp inExp;
  output Boolean outBoolean;
algorithm
  (_,(_,outBoolean)) := Expression.traverseExpTopDown(inExp,traverserjacobianNonlinearExp,(vars,false));
end jacobianNonlinearExp;

protected function traverserjacobianNonlinearExp "author: Frenkel TUD 2012-08"
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables,Boolean> tpl;
  output DAE.Exp outExp;
  output Boolean cont;
  output tuple<BackendDAE.Variables,Boolean> outTpl;
algorithm
  (outExp,cont,outTpl) := matchcontinue (inExp,tpl)
    local
      BackendDAE.Variables vars;
      DAE.Exp e;
      DAE.ComponentRef cr;
      Boolean b;
    case (e as DAE.CREF(componentRef=cr),(vars,_))
      algorithm
        (_::_,_) := BackendVariable.getVar(cr, vars);
      then (e,false,(vars,true));

    case (e as DAE.CALL(path=Absyn.IDENT(name = "der"),expLst={DAE.CREF(componentRef=cr)}),(vars,_))
      algorithm
        BackendVariable.getVar(cr, vars);
      then (e,false,(vars,true));

    case (e as DAE.CALL(path=Absyn.IDENT(name = "pre")),_)
      then (e,false,tpl);

    case (e as DAE.CALL(path=Absyn.IDENT(name = "previous")),_)
      then (e,false,tpl);

    case (e,(_,b)) then (e,not b,tpl);
  end matchcontinue;
end traverserjacobianNonlinearExp;

protected function jacobianConstant "author: PA
  Checks if Jacobian is constant, i.e. all expressions in each equation are constant."
  input list<tuple<Integer, Integer, BackendDAE.Equation>> inTplIntegerIntegerEquationLst;
  output Boolean outBoolean=true;
protected
  DAE.Exp e1,e2, e;
  tuple<Integer, Integer, BackendDAE.Equation> tpl;
  BackendDAE.Equation eqn;
algorithm
  /* TODO: Algorithms and ArrayEquations */

  for tpl in inTplIntegerIntegerEquationLst loop
    eqn := Util.tuple33(tpl);
    outBoolean := match eqn
      case BackendDAE.EQUATION(exp = e1,scalar = e2)
        then Expression.isConst(e1) and Expression.isConst(e2);
      case BackendDAE.RESIDUAL_EQUATION(exp = e)
        then Expression.isConst(e);
      case BackendDAE.SOLVED_EQUATION(exp = e)
        then Expression.isConst(e);
      case BackendDAE.ARRAY_EQUATION(left=e1, right=e2)
        then Expression.isConst(e1) and Expression.isConst(e2);
      case BackendDAE.COMPLEX_EQUATION(left=e1, right=e2)
        then Expression.isConst(e1) and Expression.isConst(e2);
      else false;
      end match;

    if not outBoolean then
      break;
    end if;

  end for;

end jacobianConstant;

public function isJacobianGeneric
  input BackendDAE.Jacobian inJac;
  output Boolean result;
algorithm
  result := match inJac
  case BackendDAE.GENERIC_JACOBIAN() then true;
  else false;
  end match;
end isJacobianGeneric;

protected function varsNotInRelations
  input output DAE.Exp exp;
  output Boolean cont;
  input output tuple<BackendDAE.Variables,Boolean> tpl;
algorithm
  (exp,cont,tpl) := match (exp,tpl)
    local
      DAE.Exp cond,t,f,e1;
      BackendDAE.Variables vars;
      Boolean b;
      Absyn.Path path;
      list<DAE.Exp> expLst;
      list<DAE.Subscript> subs;

    case (DAE.IFEXP(cond,t,f),(vars,b))
      algorithm
        // check if vars not in condition
        (_,(_,b)) := Expression.traverseExpTopDown(cond, BackendDAEUtil.getEqnsysRhsExp2, (vars,b));
        (t,(_,b)) := Expression.traverseExpTopDown(t, varsNotInRelations, (vars,b));
        (f,(_,b)) := Expression.traverseExpTopDown(f, varsNotInRelations, (vars,b));
      then (DAE.IFEXP(cond,t,f),false,(vars,b));

    case (DAE.CALL(path=Absyn.IDENT(name = "der")),_)
      then (exp,true,tpl);
    case (DAE.CALL(path = Absyn.IDENT(name = "pre")),_)
      then (exp,false,tpl);
    case (DAE.CALL(path = Absyn.IDENT(name = "previous")),_)
      then (exp,false,tpl);
    case (DAE.CALL(path = Absyn.IDENT(name = "smooth")),_)
      then (exp,true,tpl);
    case (DAE.CALL(path = Absyn.IDENT(name = "noEvent")),_)
      then (exp,true,tpl);
    case (DAE.CALL(expLst=expLst),_)
      algorithm
        // check if vars occurs not in argument list
        (_,tpl) := Expression.traverseExpListTopDown(expLst, BackendDAEUtil.getEqnsysRhsExp2, tpl);
      then (exp,false,tpl);
    case (DAE.LBINARY(),_)
      algorithm
        // check if vars not in condition
        (_,tpl) := Expression.traverseExpTopDown(exp, BackendDAEUtil.getEqnsysRhsExp2, tpl);
      then (exp,false,tpl);
    case (DAE.LUNARY(),tpl)
      algorithm
        // check if vars not in condition
        (_,tpl) := Expression.traverseExpTopDown(exp, BackendDAEUtil.getEqnsysRhsExp2, tpl);
      then (exp,false,tpl);
    case (DAE.RELATION(),tpl)
      algorithm
        // check if vars not in condition
        (_,tpl) := Expression.traverseExpTopDown(exp, BackendDAEUtil.getEqnsysRhsExp2, tpl);
      then (exp,false,tpl);
    case (DAE.ASUB(exp=e1,sub=subs),_)
      algorithm
        expLst := list(Expression.getSubscriptExp(sub) for sub in subs);
        // check if vars not in condition
        (_,tpl as (_,b)) := Expression.traverseExpTopDown(e1, varsNotInRelations, tpl);
        if b then
          (_,tpl) := Expression.traverseExpListTopDown(expLst, BackendDAEUtil.getEqnsysRhsExp2, tpl);
        end if;
      then (exp,false,tpl);
    case (_,(_,b)) then (exp,b,tpl);
  end match;
end varsNotInRelations;

protected function rhsConstant "author: PA
  Determines if the right hand sides of an equation system,
  represented as a BackendDAE, is constant."
  input BackendDAE.Variables vars;
  input BackendDAE.EquationArray eqns;
  output Boolean outBoolean;
protected
  BackendVarTransform.VariableReplacements repl;
algorithm
  if BackendEquation.equationArraySize(eqns) == 0 then
    outBoolean:= true;
  else
    repl := BackendDAEUtil.makeZeroReplacements(vars);
    (_,outBoolean,_) := BackendEquation.traverseEquationArray_WithStop(eqns,rhsConstant2,(vars,true,repl));
  end if;
end rhsConstant;

protected function rhsConstant2 "Helper function to rhsConstant, traverses equation list."
  input BackendDAE.Equation inEq;
  input tuple<BackendDAE.Variables,Boolean,BackendVarTransform.VariableReplacements> inTpl;
  output BackendDAE.Equation outEq;
  output Boolean cont;
  output tuple<BackendDAE.Variables,Boolean,BackendVarTransform.VariableReplacements> outTpl;
algorithm
  (outEq,cont,outTpl) := matchcontinue (inEq,inTpl)
    local
      DAE.Exp new_exp,rhs_exp,e1,e2,e;
      Boolean b,res;
      BackendDAE.Equation eqn;
      BackendDAE.Variables vars;
      BackendVarTransform.VariableReplacements repl;
    // check rhs for for EQUATION nodes.
    case (eqn as BackendDAE.EQUATION(exp = e1,scalar = e2),(vars,b,repl))
      algorithm
        new_exp := Expression.expSub(e1, e2);
        rhs_exp := BackendDAEUtil.getEqnsysRhsExp(new_exp, vars,NONE(),SOME(repl));
        res := Expression.isConst(rhs_exp);
      then (eqn,res,(vars,b and res,repl));
    // check rhs for for ARRAY_EQUATION nodes. check rhs for for RESIDUAL_EQUATION nodes.
    case (eqn as BackendDAE.ARRAY_EQUATION(left=e1,right=e2),(vars,b,repl))
      algorithm
        new_exp := Expression.expSub(e1, e2);
        rhs_exp := BackendDAEUtil.getEqnsysRhsExp(new_exp, vars,NONE(),SOME(repl));
        res := Expression.isConst(rhs_exp);
      then (eqn,res,(vars,b and res,repl));

    case (eqn as BackendDAE.COMPLEX_EQUATION(left=e1,right=e2),(vars,b,repl))
      algorithm
        new_exp := Expression.expSub(e1, e2);
        rhs_exp := BackendDAEUtil.getEqnsysRhsExp(new_exp, vars,NONE(),SOME(repl));
        res := Expression.isConst(rhs_exp);
      then (eqn,res,(vars,b and res,repl));

    case (eqn as BackendDAE.RESIDUAL_EQUATION(exp = e),(vars,b,repl)) /* check rhs for for RESIDUAL_EQUATION nodes. */
      algorithm
        rhs_exp := BackendDAEUtil.getEqnsysRhsExp(e, vars,NONE(),SOME(repl));
        res := Expression.isConst(rhs_exp);
      then (eqn,res,(vars,b and res,repl));

    case (eqn,(vars,_,repl)) then (eqn,false,(vars,false,repl));
  end matchcontinue;
end rhsConstant2;

public type LinearJacobianRow = UnorderedMap<Integer, Real>;

public type LinearJacobianRhs = array<.DAE.Exp>;

public type LinearJacobianInd = array<tuple<Integer, Integer>>;

public uniontype LinearJacobian
  record LINEAR_REAL_JACOBIAN
    array<LinearJacobianRow> rows   "all loop variables entries";
    LinearJacobianRhs rhs           "the expression containing all non loop variable entries";
    LinearJacobianInd ind           "equation indices  <array, scalar>";
    array<Boolean> eq_marks             "changed equations";
  end LINEAR_REAL_JACOBIAN;

  public function toString
    input LinearJacobian linJac;
    input String heading = "";
    output String str;
  algorithm
    str := "######################################################\n" +
        " LinearJacobian sparsity pattern: " + heading + "\n" +
        "######################################################\n" +
        "(scal_idx|arr_idx|changed) [var_index, value] || RHS_EXPRESSION\n";
    for idx in 1:arrayLength(linJac.rows) loop
      str := str + rowToString(linJac.rows[idx], linJac.rhs[idx], linJac.ind[idx], linJac.eq_marks[idx]);
    end for;
    str := str + "\n";
  end toString;

  protected function rowToString
    input LinearJacobianRow row;
    input DAE.Exp rhs;
    input tuple<Integer, Integer> indices;
    input Boolean changed;
    output String str;
  protected
    Integer i_arr, i_scal, index;
    Real value;
    list<tuple<Integer, Real>> row_lst = UnorderedMap.toList(row);
  algorithm
    (i_arr, i_scal) := indices;
    str := "(" + intString(i_arr) + "|" + intString(i_scal) + "|" + boolString(changed) +"):    ";
    if listEmpty(row_lst) then
      str := str + "EMPTY ROW     ";
    else
      for element in row_lst loop
        (index, value) := element;
        str := str + "[" + intString(index) + "|" + realString(value) + "] ";
      end for;
    end if;
    str := str + "    || RHS: " + ExpressionBasics.printExpStr(ExpressionSimplify.simplify(rhs)) + "\n";
  end rowToString;

  public function generate
    "author: kabdelhak FHB 03-2021
     Generates a jacobian from algebraic loop equations which are linear
     w.r.t. all loopVars. Fails if these criteria are not met."
    input list<tuple<BackendDAE.Equation, tuple<Integer, Integer>>> loopEqs;
    input list<tuple<BackendDAE.Var, Integer>> loopVars;
    input array<Integer> ass1;
    output LinearJacobian linJac;
  protected
    Integer eqn_index = 1, var_index;
    Real constReal;
    LinearJacobianRow row;
    list<LinearJacobianRow> tmp_mat = {};
    list<DAE.Exp> tmp_rhs = {};
    list<tuple<Integer, Integer>> tmp_idx = {};
    BackendDAE.Equation eqn;
    tuple<Integer, Integer> index;
    Integer scal_idx;
    BackendDAE.Var var;
    DAE.Exp res, pDer;
    BackendVarTransform.VariableReplacements varRep;

    // Helper functions to either have integer or real valued coefficients
    evaluateFunc eFunc = if Flags.getConfigBool(Flags.REAL_ASSC) then Expression.getEvaluatedConstReal else intWrapperFunc;

    partial function evaluateFunc
      input DAE.Exp e;
      output Real v;
    end evaluateFunc;

    function intWrapperFunc extends evaluateFunc;
    algorithm
      v := intReal(Expression.getEvaluatedConstInteger(e));
    end intWrapperFunc;

  algorithm
    /* Add a replacement rule var->0 for each loopVar, so that the RHS can be determined afterwards */
    varRep := BackendVarTransform.emptyReplacements();
    for loopVar in loopVars loop
      (var, _) := loopVar;
      varRep := BackendVarTransform.addReplacement(varRep, BackendVariable.varCref(var), DAE.ICONST(0), NONE());
    end for;

    /* Loop over all equations and create residual expression. */
    for loopEq in loopEqs loop
      row := UnorderedMap.new<Real>(Util.id, intEq);
      (eqn, index) := loopEq;
      res := BackendEquation.createResidualExp(eqn);
      /* Loop over all variables and differentiate residual expression for each. */
      try
        for loopVar in loopVars loop
          (var, var_index) := loopVar;
          pDer := Differentiate.differentiateExpSolve(res, BackendVariable.varCref(var), NONE());
          (pDer, _) := ExpressionSimplify.simplify(pDer);
          constReal := eFunc(pDer);
          if not realEq(constReal, 0.0) then
            UnorderedMap.add(var_index, constReal, row);
          end if;
        end for;
        /*
          Save the full row.
            - row entries
            - rhs
            - equation index
          Perform var replacements, multiply by -1 and simplify for rhs.
          NOTE: Multiplication with -1 is not really necessary for the
                conversion of analytical to structural singularity, but
                would be necessary if used for anything else.
        */
        res := BackendVarTransform.replaceExp(res, varRep, NONE());
        tmp_mat := row :: tmp_mat;
        tmp_rhs := ExpressionSimplify.simplify(DAE.BINARY(DAE.ICONST(-1), DAE.MUL(DAE.T_UNKNOWN_DEFAULT), res)) :: tmp_rhs;
        tmp_idx := index :: tmp_idx;

        /* set var as matched so that it can be chosen as pivot element for gaussian elimination */
        (_, scal_idx) := index;
        eqn_index := eqn_index + 1;
      else
        /*
          Differentiation not possible or not convertible to a real.
          Purposely fails.
        */
      end try;
    end for;
    /* convert and store all data */
    linJac := LINEAR_REAL_JACOBIAN(
      rows      = listArray(tmp_mat),
      rhs       = listArray(tmp_rhs),
      ind       = listArray(tmp_idx),
      eq_marks  = arrayCreate(listLength(tmp_mat), false)
    );
  end generate;

  public function emptyOrSingle
    "author: kabdelhak FHB 03-2021
     Returns true if the linear real jacobian is empty or has only one single row."
    input LinearJacobian linJac;
    output Boolean empty = (arrayLength(linJac.rows) < 2)
                       and (arrayLength(linJac.rhs) < 2)
                       and (arrayLength(linJac.ind) < 2)
                       and (arrayLength(linJac.eq_marks) < 2);
  end emptyOrSingle;

  public function solve
    "author: kabdelhak FHB 03-2021
     Performs a gaussian elimination algorithm on the jacobian without reducing the
     pivot elements to one to maintain the integer structure. This guarantees that
     no numerical errors can occur and analytical singularities will be detected.
     Also keeps track of the RHS for later equation replacement.

    Performs gaussian elimination for one pivot row and all following rows to reduce.
    new_row = old_row * pivot_element - pivot_row * row_element
    Example:
      pivot idx: 2, because the first is zero
      pivot row:     |  0 -1 -4 |
      row-to change: | -3  2  3 |
      new_row:       |  3  0  5 |"
    input output LinearJacobian linJac;
  protected
    Integer col_index;
    Real piv_value, row_value;
  algorithm
    /*
      Gaussian Algorithm without rearranging rows.
    */
    for i in 1:arrayLength(linJac.rows) loop
      try
        /*
          no pivot element can be chosen?
          jump over all manipulations, nothing to do
        */
        (col_index, piv_value) := getPivot(linJac.rows[i]);

        //updatePivotRow(linJac.rows[i], piv_value);
        // ToDo: updating the pivot row would also need an update for the rhs!

        for j in i+1:arrayLength(linJac.rows) loop
          row_value := UnorderedMap.getOrDefault(col_index, linJac.rows[j], 0.0);
          if not realEq(row_value, 0.0) then
            // set row to processed and perform pivot step
            linJac.eq_marks[j] := true;
            solveRow(linJac.rows[i], linJac.rows[j], piv_value, row_value);
            //perform multiplication inside? use simplification of multiplication afterwards?
            linJac.rhs[j] := DAE.BINARY(
                                  DAE.BINARY(linJac.rhs[j], DAE.MUL(DAE.T_REAL_DEFAULT), DAE.RCONST(piv_value)),       // row_rhs * piv_elem
                                  DAE.SUB(DAE.T_REAL_DEFAULT),                                                    // -
                                  DAE.BINARY(linJac.rhs[i], DAE.MUL(DAE.T_REAL_DEFAULT), DAE.RCONST(row_value))   // piv_rhs * row_elem
                              );
          end if;
        end for;
      else
        /* no pivot element, nothing to do */
      end try;
    end for;
  end solve;

  public function solveRow
  "author: kabdelhak FHB 03-2021
   performs one single row update : new_row = old_row * pivot_element - pivot_row * row_element"
    input LinearJacobianRow pivot_row;
    input LinearJacobianRow row;
    input Real piv_value;
    input Real row_value;
  protected
    Integer idx;
    Real val, diag_val;
  algorithm
    // update all elements that are in the pivot row
    for idx in UnorderedMap.keyList(pivot_row) loop
      () := match (UnorderedMap.get(idx, row), UnorderedMap.get(idx, pivot_row))

        // row to be updated has and element at this position
        case (SOME(val), SOME(diag_val)) algorithm
          val := val * piv_value - diag_val * row_value;
          if realAbs(val) < 1e-12 then
            /* delete element if zero */
            UnorderedMap.remove(idx, row);
          else
            UnorderedMap.add(idx, val, row);
          end if;
        then ();

        // row to be updated does not have an element at this position
        case (NONE(), SOME(diag_val)) algorithm
          UnorderedMap.add(idx, -diag_val * row_value, row);
        then ();

        else algorithm
          Error.terminate(getInstanceName() + " key does not have an element in pivot row.", sourceInfo());
        then ();
       end match;
    end for;

    // update all row elements that are not in pivot row
    for idx in UnorderedMap.keyList(row) loop
      () := match (UnorderedMap.get(idx, row), UnorderedMap.get(idx, pivot_row))
        case (SOME(val), NONE()) algorithm
          val := val * piv_value;
          UnorderedMap.add(idx, val, row);
        then ();
        else ();
      end match;
    end for;
  end solveRow;

  public function updatePivotRow
  "author: kabdelhak FHB 03-2021
   updates the pivot row by dividing everything by its pivot value"
    input LinearJacobianRow pivot_row;
    input Real piv_value;
  protected
    Real value;
  algorithm
    if not realEq(piv_value, 1.0) then
      for idx in UnorderedMap.keyList(pivot_row) loop
        value := UnorderedMap.getOrFail(idx, pivot_row);
        UnorderedMap.add(idx, value/piv_value, pivot_row);
      end for;
    end if;
  end updatePivotRow;

  protected function getPivot
  "author: kabdelhak FHB 03-2021
   Returns the first element that can be chosen as pivot, fails if none can be chosen."
    input LinearJacobianRow pivot_row;
    output Integer idx;
    output Real value;
  algorithm
    if Vector.isEmpty(pivot_row.keys) then
      /* singular row */
      fail();
    else
      idx := UnorderedMap.firstKey(pivot_row);
      value := UnorderedMap.getOrFail(idx, pivot_row);
    end if;
  end getPivot;

  public function resolveASSC
  "author: kabdelhak FHB 03-2021
   Resolves analytical singularities by replacing the equations with
   zero rows in the jacobian with new equations. Needs preceeding
   solving of the linear real jacobian."
    input LinearJacobian linJac;
    input output array<Integer> ass1;
    input output array<Integer> ass2;
    input output BackendDAE.EqSystem syst;
    input Boolean init;
  protected
    Integer i_arr, i_scal;
    DAE.Exp lhs, rhs;
    BackendDAE.Equation newEqn;
    list<Integer> updateList_arr = {};
    array<list<Integer>> mapEqnIncRow;
    array<Integer> mapIncRowEqn;
    BackendDAE.IndexType indexType;
    Boolean fullASSC = Flags.getConfigBool(Flags.FULL_ASSC);
  algorithm
    for r in 1:arrayLength(linJac.rows) loop
      /*
        check if row has been changed
        for now also only resolve singularities and not replace full loop
        otherwise it sometimes leads to mixed determined systems
      */
      if linJac.eq_marks[r] and (UnorderedMap.isEmpty(linJac.rows[r]) or fullASSC) then
        (i_arr, i_scal) := linJac.ind[r];
        /* remove assignments */
        ass2[ass1[i_scal]] := -1;
        ass1[i_scal] := -1;

        /* replace equation */
        rhs := ExpressionSimplify.simplify(linJac.rhs[r]);
        lhs := generateLHSfromList(
          row_indices     = UnorderedMap.keyArray(linJac.rows[r]),
          row_values      = UnorderedMap.valueArray(linJac.rows[r]),
          vars            = syst.orderedVars
        );
        newEqn := BackendEquation.generateEquation(lhs, rhs);

        /* dump replacements */
        if Flags.isSet(Flags.DUMP_ASSC) or (Flags.isSet(Flags.BLT_DUMP) and UnorderedMap.isEmpty(linJac.rows[r])) then
          print("[ASSC] The equation: " + BackendDump.equationString(BackendEquation.get(syst.orderedEqs, i_arr)) + "\n");
          print("[ASSC] Gets replaced by equation: " + BackendDump.equationString(newEqn) + "\n");
        end if;

        syst.orderedEqs := BackendEquation.setAtIndex(syst.orderedEqs, i_arr, newEqn);
        updateList_arr := i_arr :: updateList_arr;
      end if;
    end for;
      /*
        update adjacency matrix and transposed adjacency matrix
      */
      if not listEmpty(updateList_arr) then
        try
          /* scalar = true */
          SOME((mapEqnIncRow, mapIncRowEqn, indexType, true, _)) := syst.mapping;
          syst := BackendDAEUtil.updateAdjacencyMatrixScalar(syst, indexType, NONE(), updateList_arr, mapEqnIncRow, mapIncRowEqn, false);
        else
          /*
            scalar = false,
            should never occur, just to have a fallback option if someone wants to use this algorithm somewhere else
          */
          syst := BackendDAEUtil.updateAdjacencyMatrix(syst, BackendDAE.SOLVABLE(), NONE(), updateList_arr, false);
        end try;
      end if;

      if not listEmpty(updateList_arr) and not Flags.isSet(Flags.DUMP_ASSC) and Flags.isSet(Flags.BLT_DUMP) then
        print("--- Some equations have been changed, for more information please use -d=dumpASSC.---\n\n");
      end if;
  end resolveASSC;

  protected function generateLHSfromList
  "author: kabdelhak FHB 03-2021
   Generates the LHS expression from a flattened linear real jacobian row.
   Only used for full replacement of causalized loop."
    input array<Integer> row_indices;
    input array<Real> row_values;
    input BackendDAE.Variables vars;
    output DAE.Exp lhs;
  protected
    Integer length = arrayLength(row_indices);
  algorithm
    // add first expression
    if length == 0 then
      lhs := DAE.RCONST(0.0);
    else
      lhs := DAE.BINARY(
                DAE.RCONST(row_values[1]),
                DAE.MUL(DAE.T_REAL_DEFAULT),
                BackendVariable.varExp(BackendVariable.getVarAt(vars, row_indices[1]))
             );
    end if;

    // add subsequent expressions
    for i in 2:arrayLength(row_indices) loop
      lhs := DAE.BINARY(lhs, DAE.ADD(DAE.T_REAL_DEFAULT), DAE.BINARY(
                DAE.RCONST(row_values[i]),
                DAE.MUL(DAE.T_REAL_DEFAULT),
                BackendVariable.varExp(BackendVariable.getVarAt(vars, row_indices[i]))
             ));
    end for;
  end generateLHSfromList;

  public function anyChanges
  "author: kabdelhak FHB 03-2021
   Returns true if any row of the jacobian got changed during gaussian elimination."
    input LinearJacobian linJac;
    output Boolean changed = false;
  algorithm
    for i in 1:arrayLength(linJac.eq_marks) loop
      if linJac.eq_marks[i] then
        changed := true;
        return;
      end if;
    end for;
  end anyChanges;
end LinearJacobian;

annotation(__OpenModelica_Interface="backend");
end SymbolicJacobianUtil;

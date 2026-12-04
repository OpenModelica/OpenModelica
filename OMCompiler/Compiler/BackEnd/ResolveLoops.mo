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

encapsulated package ResolveLoops
" file:        ResolveLoops.mo
  package:     ResolveLoops
  description: This package contains functions for the optimization module
               resolveLoops."


import BackendDAE;
import DAE;

protected
import Array;
import AvlSetInt;
import AvlTreePathFunction;
import BackendDAEUtil;
import BackendEquation;
import BackendVariable;
import BackendVarTransform;
import BackendDump;
import ComponentReference;
protected import ComponentReferenceBasics;
import Expression;
import ExpressionBasics;
import ExpressionSimplify;
import ExpressionSolve;
import Flags;
import HpcOmTaskGraph;
import List;
import Tearing;
import Util;

protected type IntList = list<Integer>;

public function resolveLoops "author:Waurich TUD 2013-12
  traverses the equations and finds simple equations(i.e. linear functions
  withcoefficients of 1 or -1). if these equations form loops, they will be
  contracted.
  This happens especially in eletrical models. Here, kirchhoffs voltage and
  current law can be applied."
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  BackendDAE.EqSystems eqSysts;
  BackendDAE.Shared shared;
algorithm
  (eqSysts, shared, _) := List.mapFold2(inDAE.eqs, resolveLoops_main, inDAE.shared, 1);
  outDAE := BackendDAE.DAE(eqSysts, shared);
end resolveLoops;

protected function resolveLoops_main "author: Waurich TUD 2014-01
  Collects the linear equations of the whole DAE. bipartite graphs of the
  eqSystem can be output. All variables and equations which do not belong to a
  loop will be removed. the loops will be analysed and resolved"
  input BackendDAE.EqSystem inEqSys;
  input BackendDAE.Shared inShared "unused, just for dumping graphml";
  input Integer inSysIdx;
  output BackendDAE.EqSystem outEqSys;
  output BackendDAE.Shared outShared = inShared "unused";
  output Integer outSysIdx;
algorithm
  (outEqSys, outSysIdx) := matchcontinue inEqSys
    local
      Integer numSimpEqs, numVars;
      array<Integer> eqMapArr,varMapArr,nonLoopEqMark,markLinEqVars;
      list<Integer> eqMapping;
      list<list<Integer>> partitions;
      list<tuple<Boolean,String>> varAtts,eqAtts;
      BackendDAE.Variables vars,simpVars;
      BackendDAE.EquationArray eqs,simpEqs;
      BackendDAE.EqSystem syst;
      BackendDAE.AdjacencyMatrix m,mT,m_cut, mT_cut, m_after;
      list<BackendDAE.Equation> simpEqLst;
      list<BackendDAE.Var> simpVarLst;

    case syst as BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqs)
      algorithm
      (m,_) := BackendDAEUtil.adjacencyMatrix(syst, BackendDAE.ABSOLUTE(), NONE(), BackendDAEUtil.isInitializationDAE(inShared));
      if Flags.isSet(Flags.RESOLVE_LOOPS_DUMP) then
        BackendDump.dumpBipartiteGraphEqSystem(syst,inShared, "whole System_"+intString(inSysIdx));
      end if;
        //BackendDump.dumpEqSystem(syst,"the complete DAE");

      // get the linear equations and their vars
      markLinEqVars := arrayCreate(BackendVariable.varsSize(vars),-1);
      (simpEqLst,eqMapping,_,_,markLinEqVars,_) := BackendEquation.traverseEquationArray(eqs, getSimpleEquations, ({},{},1,vars,markLinEqVars,m));
      eqMapArr := listArray(eqMapping);
      (simpVarLst,varMapArr) := getSimpleEquationVariables(markLinEqVars,vars);

      simpEqs := BackendEquation.listEquation(simpEqLst);
      simpVars := BackendVariable.listVar1(simpVarLst);

      // build the adjacency matrix for the linear equations
      numSimpEqs := listLength(simpEqLst);
      numVars := listLength(simpVarLst);
      (m,mT) := BackendDAEUtil.adjacencyMatrixDispatch(simpVars,simpEqs, BackendDAE.ABSOLUTE(), NONE(), BackendDAEUtil.isInitializationDAE(inShared));

      if Flags.isSet(Flags.RESOLVE_LOOPS_DUMP) then
        varAtts := List.threadMap(List.fill(false,numVars),List.fill("",numVars),Util.makeTuple);
        eqAtts := List.threadMap(List.fill(false,numSimpEqs),List.fill("",numSimpEqs),Util.makeTuple);
        BackendDump.dumpBipartiteGraphStrongComponent2(simpVars,simpEqs,m,varAtts,eqAtts,"rL_simpEqs_"+intString(inSysIdx));
      end if;

      //partition graph
      partitions := partitionBipartiteGraph(m,mT);
      partitions := List.filterOnTrue(partitions,List.hasSeveralElements);
        //print("the partitions for system "+intString(inSysIdx)+" : \n"+stringDelimitList(List.map(partitions,HpcOmTaskGraph.intLstString),"\n")+"\n");

      // cut the deadends (vars and eqs outside of the loops)
      m_cut := arrayCopy(m);
      mT_cut := arrayCopy(mT);
      (_,nonLoopEqMark) := resolveLoops_cutNodes(m_cut,mT_cut); // this is pretty memory intensive

      if Flags.isSet(Flags.RESOLVE_LOOPS_DUMP) then
        varAtts := List.threadMap(List.fill(false,numVars),List.fill("",numVars),Util.makeTuple);
        eqAtts := List.threadMap(List.fill(false,numSimpEqs),List.fill("",numSimpEqs),Util.makeTuple);
        BackendDump.dumpBipartiteGraphStrongComponent2(simpVars,simpEqs,m_cut,varAtts,eqAtts,"rL_loops_"+intString(inSysIdx));
      end if;

      // handle the partitions separately, resolve the loops in the partitions, insert the resolved equation
      eqs := resolveLoops_resolvePartitions(partitions,m_cut,mT_cut,m,mT,eqMapArr,varMapArr,eqs,vars,nonLoopEqMark);
      syst.orderedEqs := eqs;
        //BackendDump.dumpEquationList(eqLst,"the complete DAE after resolving");

      if Flags.isSet(Flags.RESOLVE_LOOPS_DUMP) then
        // get the graphML for the resolved System
        simpEqLst := BackendEquation.getList(eqMapping,eqs);
        simpEqs := BackendEquation.listEquation(simpEqLst);
        numSimpEqs := listLength(simpEqLst);
        numVars := listLength(simpVarLst);
        m_after := BackendDAEUtil.adjacencyMatrixDispatch(simpVars,simpEqs, BackendDAE.ABSOLUTE(),NONE(),BackendDAEUtil.isInitializationDAE(inShared));
        varAtts := List.threadMap(List.fill(false,numVars),List.fill("",numVars),Util.makeTuple);
        eqAtts := List.threadMap(List.fill(false,numSimpEqs),List.fill("",numSimpEqs),Util.makeTuple);
        BackendDump.dumpBipartiteGraphStrongComponent2(simpVars,simpEqs,m_after,varAtts,eqAtts,"rL_after_"+intString(inSysIdx));
      end if;

      syst := BackendDAEUtil.clearEqSyst(syst);
        //BackendDump.dumpEqSystem(eqSys,"the complete DAE after");
    then (syst, inSysIdx+1);

    else (inEqSys, inSysIdx+1);
  end matchcontinue;
end resolveLoops_main;

protected function resolveLoops_resolvePartitions "author:Waurich TUD 2014-02
  checks every partition for loops and resolves them if its worth to."
  input list<list<Integer>> partitionsIn;
  input BackendDAE.AdjacencyMatrix mIn;
  input BackendDAE.AdjacencyMatrixT mTIn;
  input BackendDAE.AdjacencyMatrix m_uncut;
  input BackendDAE.AdjacencyMatrixT mT_uncut;
  input array<Integer> eqMap;
  input array<Integer> varMap;
  input BackendDAE.EquationArray daeEqs;
  input BackendDAE.Variables daeVars;
  input array<Integer> nonLoopEqMark;
  output BackendDAE.EquationArray daeEqsOut;
algorithm
  daeEqsOut := match partitionsIn
    local
      Option<tuple<list<Integer>,BackendDAE.AdjacencyMatrix,list<list<Integer>>>> optStructureMapping;
      list<Integer> partition, eqCrossLst, varCrossLst, mapIndices;
      list<list<Integer>> rest, loops;
      BackendDAE.EquationArray eqs;
      BackendDAE.AdjacencyMatrix map;
    case partition::rest
      algorithm
        // search the partitions for loops
        partition := List.filter1OnTrue(partition,arrayIsZeroAt,nonLoopEqMark);  //the eqs that are loops
        if listEmpty(partition) then
          eqs := resolveLoops_resolvePartitions(rest,mIn,mTIn,m_uncut,mT_uncut,eqMap,varMap,daeEqs,daeVars,nonLoopEqMark);
        else
          //print("\nanalyse the partition "+stringDelimitList(List.map(partition,intString),",")+"\n");
          (loops,eqCrossLst,varCrossLst,optStructureMapping) := resolveLoops_findLoops({partition},mIn,mTIn);
          //print("the loops in this partition: \n"+stringDelimitList(List.map(loops,HpcOmTaskGraph.intLstString),"\n")+"\n");

          // check if its worth to resolve the loops
          if isSome(optStructureMapping) then
            SOME((mapIndices,map,loops)) := optStructureMapping;
            loops := List.filter1OnTrueAndUpdate(loops,evaluateTripleLoop,updateTripleLoop,tripleLoopInfo(m_uncut,arrayLength(mT_uncut),mapIndices,map));
          else
            loops := List.filterOnFalse(loops,listEmpty);
            loops := List.filter1OnTrue(loops,evaluateLoop,(m_uncut,mT_uncut,eqCrossLst));
          end if;
          //print("the loops that will be resolved: \n"+stringDelimitList(List.map(loops,HpcOmTaskGraph.intLstString),"\n")+"\n");
          // resolve the loops
          (eqs,_) := resolveLoops_resolveAndReplace(loops,eqCrossLst,varCrossLst,mIn,mTIn,eqMap,varMap,daeEqs,daeVars,{}); //KAB4
          eqs := resolveLoops_resolvePartitions(rest,mIn,mTIn,m_uncut,mT_uncut,eqMap,varMap,eqs,daeVars,nonLoopEqMark);
        end if;
      then
        eqs;
    case {}
      algorithm
      then
        daeEqs;
  end match;
end resolveLoops_resolvePartitions;

protected function resolveLoops_cutNodes "author: Waurich TUD 2014-01
  cut the deadend nodes from the partitions"
  input BackendDAE.AdjacencyMatrix mIn;
  input BackendDAE.AdjacencyMatrix mTIn;
  output array<Integer> deadEndVarsMark;
  output array<Integer> deadEndEqsMark;
algorithm
  (deadEndVarsMark,deadEndEqsMark) := matchcontinue mTIn
   local
     Integer numVars, numEqs, idx;
     list<Integer>  loopVars, loopEqs, nonLoopVars;
   case _
     algorithm
       // get the outer deadEnd variables
       numVars := arrayLength(mTIn);
       numEqs := arrayLength(mIn);
       nonLoopVars := List.filter2OnTrue(List.intRange(numVars),arrayEntryLengthIs,mTIn,1);
         //print("nonLoopVars: \n"+stringDelimitList(List.map(nonLoopVars,intString)," / ")+"\n");

       deadEndVarsMark := arrayCreate(numVars,0);
       deadEndEqsMark := arrayCreate(numVars,0);

       for idx in nonLoopVars loop
         arrayUpdate(deadEndVarsMark,idx,1);
       end for;

       for idx in nonLoopVars loop
         // DFS
         markDeadEndsInBipartiteGraph(idx,mIn,mTIn,deadEndEqsMark,deadEndVarsMark);
       end for;

       idx := 1;
       while idx <= numVars loop
         // non-loop var
         if arrayGet(deadEndVarsMark,idx) == 1 then
           arrayUpdate(mTIn,idx,{});
         //loop var
         else
           loopEqs := arrayGet(mTIn,idx);
           loopEqs := List.filter1OnTrue(loopEqs,arrayIsZeroAt,deadEndEqsMark);  //the loop equations
           arrayUpdate(mTIn,idx,loopEqs);
         end if;
         idx := idx+1;
       end while;

        idx := 1;
        while idx <= numEqs loop
         // non-loop eq
         if arrayGet(deadEndEqsMark,idx) == 1 then
           arrayUpdate(mIn,idx,{});
         //loop eq
         else
           loopVars := arrayGet(mIn,idx);
           loopVars := List.filter1OnTrue(loopVars,arrayIsZeroAt,deadEndVarsMark);  //the loop vars
           arrayUpdate(mIn,idx,loopVars);
         end if;
         idx := idx+1;
       end while;

   then (deadEndVarsMark,deadEndEqsMark);
    else
      algorithm
        Error.addInternalError("function resolveLoops_cutNodes failed", sourceInfo());
      then
        fail();
  end matchcontinue;
end resolveLoops_cutNodes;

protected function arrayEntryLengthIs "author:Waurich TUD 2014-01
  gets the indexed entry of the array and compares the length with the given value."
  input Integer idx;
  input array<list<Integer>> arr;
  input Integer len;
  output Boolean eqLen;
protected
  list<Integer> entry;
  Integer len1;
algorithm
  entry := arrayGet(arr,idx);
  len1 := listLength(entry);
  eqLen := intEq(len,len1);
end arrayEntryLengthIs;

protected function getSimpleEquations
"if the linear equation contains only variables with factor 1 or -1 except for the states."
  input BackendDAE.Equation inEq;
  input tuple<list<BackendDAE.Equation>, list<Integer>, Integer, BackendDAE.Variables, array<Integer>, BackendDAE.AdjacencyMatrix> inTpl;
  output BackendDAE.Equation outEq = inEq;
  output tuple<list<BackendDAE.Equation>, list<Integer>, Integer, BackendDAE.Variables, array<Integer>, BackendDAE.AdjacencyMatrix> outTpl;
protected
  Boolean isSimple;
  Integer idx;
  BackendDAE.Equation eq;
  BackendDAE.AdjacencyMatrix m;
  BackendDAE.Variables vars;
  array<Integer> markLinEqVars;
  list<BackendDAE.Equation> eqLst;
  list<Integer> idxMap;
algorithm
  (eqLst, idxMap, idx, vars, markLinEqVars, m) := inTpl;
  if BackendEquation.isEquation(inEq) and not eqIsConst(inEq)/*simple assignments should not occur here, they cannot be improved any further*/ then
    (eq,(isSimple,_)) := BackendEquation.traverseExpsOfEquation(inEq,isAddOrSubExp,(true,vars));
    if isSimple then
      eqLst := eq::eqLst;
      idxMap := idx::idxMap;
      for varIdx in m[idx] loop
        arrayUpdate(markLinEqVars,intAbs(varIdx),1);
      end for;
    end if;
  end if;
  outTpl := (eqLst,idxMap,idx+1,vars,markLinEqVars,m);
end getSimpleEquations;

protected function getSimpleEquationVariables"
Get the variables which occur in the linear equations and have been marked in the markLinEqVars array.
author:Waurich 2017-07"
  input array<Integer> markLinEqVars;
  input BackendDAE.Variables vars;
  output list<BackendDAE.Var> simpVars={};
  output array<Integer> varMapArr;
protected
  Integer varIdx;
  list<Integer> varMap;
algorithm
  varMap := {};
  for varIdx in 1:arrayLength(markLinEqVars) loop
  if markLinEqVars[varIdx] > 0 then
    varMap := varIdx::varMap;
    simpVars := BackendVariable.getVarAt(vars, varIdx)::simpVars;
  end if;
  end for;
  varMapArr := listArray(varMap);
end getSimpleEquationVariables;

public function resolveLoops_findLoops "author:Waurich TUD 2014-02
  gets the crossNodes for the partitions and searches for loops"
  input list<list<Integer>> partitionsIn;
  input BackendDAE.AdjacencyMatrix mIn;  // the whole system of simpleEquations
  input BackendDAE.AdjacencyMatrixT mTIn;
  input Boolean findExactlyOneLoop=false;
  output list<list<Integer>> loopsOut = {};
  output list<Integer> crossEqsOut = {};
  output list<Integer> crossVarsOut = {};
  output Option<tuple<list<Integer>,BackendDAE.AdjacencyMatrix,list<list<Integer>>>> optStructureMapping = NONE();
protected
  list<list<Integer>> loops, eqVars;
  list<Integer> eqCrossLst, varCrossLst, partitionVars;
  AvlSetInt.Tree set;
algorithm
  for partition in partitionsIn loop
    try
      // get the eqCrossNodes and varCrossNodes i.e. nodes with more than 2 edges
      eqVars := List.map1(partition,Array.getIndexFirst,mIn);
      set := AvlSetInt.EMPTY();
      for vars in eqVars loop
        set := AvlSetInt.addList(set, vars);
      end for;
      partitionVars := AvlSetInt.listKeys(set);
      eqCrossLst := List.fold2(partition,gatherCrossNodes,mIn,mTIn,{});
      varCrossLst := List.fold2(partitionVars,gatherCrossNodes,mTIn,mIn,{});

      // search the partitions for loops
      (loops,optStructureMapping) := resolveLoops_findLoops2(partition,eqCrossLst,varCrossLst,mIn,mTIn,findExactlyOneLoop);
      if if findExactlyOneLoop then (not listEmpty(loops) and not listEmpty(loopsOut)) else false then
        fail();
      end if;
      loopsOut := listAppend(loops,loopsOut);
      if isPresent(crossEqsOut) then
        crossEqsOut := listAppend(eqCrossLst,crossEqsOut);
      end if;
      if isPresent(crossVarsOut) then
        crossVarsOut := listAppend(varCrossLst,crossVarsOut);
      end if;
    else
      return;
    end try;
  end for;
end resolveLoops_findLoops;

protected function resolveLoops_findLoops2 "author: Waurich TUD 2014-01
  handles the given partition of eqs and vars depending whether there are only varCrossNodes, only EqCrossNodes, both of them or none of them."
  input list<Integer> eqsIn;
  input list<Integer> eqCrossLstIn;
  input list<Integer> varCrossLstIn;
  input BackendDAE.AdjacencyMatrix mIn;  // the whole system of simpleEquations
  input BackendDAE.AdjacencyMatrixT mTIn;
  input Boolean findExactlyOneLoop;
  output list<list<Integer>> loopsOut;
  output Option<tuple<list<Integer>,BackendDAE.AdjacencyMatrix,list<list<Integer>>>> structureMapping;
algorithm
  (loopsOut,structureMapping) := match(eqCrossLstIn, varCrossLstIn)
    local
      Boolean isNoSingleLoop;
      list<Integer> eqCrossLst, subLoop, mapIndices;
      list<list<Integer>> paths, allPaths, simpleLoops, tripleLoops, paths0, paths1, closedPaths, loopConnectors, connectedPaths;
      AvlSetInt.Tree eqCrossSet;
      BackendDAE.AdjacencyMatrix minAdj,map;
      tuple<list<Integer>,BackendDAE.AdjacencyMatrix> mapping;
      Option<tuple<list<Integer>,BackendDAE.AdjacencyMatrix,list<list<Integer>>>> optTripleMapping;
    case(_::_, {})
      algorithm //KAB1
        //print("partition has only eqCrossNodes\n");
        // get the paths between the crossEqNodes and order them according to their length
        allPaths := getPathTillNextCrossEq(eqCrossLstIn,mIn,mTIn,eqCrossLstIn,{},{});
        allPaths := List.sort(allPaths,List.listIsLonger);
        //print("all paths: \n"+stringDelimitList(List.map(allPaths,HpcOmTaskGraph.intLstString)," / ")+"\n");
        paths1 := List.fold1(allPaths,getReverseDoubles,allPaths,{});   // all paths with just one direction
        //UNUSED paths0 := List.unique(paths1);  // only the paths between the eqs without concerning the vars in between

        simpleLoops := getDoubles(paths1,{});  // get 2 adjacent equations which form a simple loop i.e. they share 2 variables
        //print("all simpleLoop-paths: \n"+stringDelimitList(List.map(simpleLoops,HpcOmTaskGraph.intLstString)," / ")+"\n");
        (_,paths,_) := List.intersection1OnTrue(paths1,simpleLoops,intLstIsEqual);

        // special case to find more complex structures (arrays and triple loops)
        if listEmpty(simpleLoops) then
          (eqCrossLst,paths1,mapping,minAdj) := findEqualPathStructure(eqCrossLstIn,paths1);
          //print("crossNodes: " + HpcOmTaskGraph.intLstString(eqCrossLst) + "\n");
          (mapIndices,map) := mapping;
          (tripleLoops,paths0) := getTriples(eqCrossLst,minAdj);
          optTripleMapping := SOME((mapIndices,map,tripleLoops));
          //print("all tripleLoop-paths after equal structure: \n"+stringDelimitList(List.map(tripleLoops,HpcOmTaskGraph.intLstString)," / ")+"\n");
        else
          optTripleMapping := NONE();
          paths0 := List.sort(paths,List.listIsLonger);  // solve the small loops first
          (connectedPaths,loopConnectors) := connect2PathsToLoops(paths0,{},{});
          loopConnectors := List.filter1OnTrue(loopConnectors,connectsLoops,simpleLoops);
          simpleLoops := listAppend(simpleLoops,loopConnectors) annotation(__OpenModelica_DisableListAppendWarning=true);

          //print("all simpleLoop-paths: \n"+stringDelimitList(List.map(simpleLoops,HpcOmTaskGraph.intLstString)," / ")+"\n");
          subLoop := connectPathsToOneLoop(simpleLoops,{});  // try to build a a closed loop from these paths
          isNoSingleLoop := listEmpty(subLoop);
          simpleLoops := if isNoSingleLoop then simpleLoops else {subLoop};
          paths0 := listAppend(simpleLoops,connectedPaths);
          paths0 := sortPathsAsChain(paths0);
          if findExactlyOneLoop then
            if not listEmpty(paths0) then
              {_} := paths0;
            end if;
          end if;
        end if;

        //print("all paths to be resolved: \n"+stringDelimitList(List.map(paths0,HpcOmTaskGraph.intLstString)," / ")+"\n");
      then
        (paths0, optTripleMapping);
    case({}, _::_)
      algorithm
          //print("partition has only varCrossNodes\n");
        // get the paths between the crossVarNodes and order them according to their length
        paths := getPathTillNextCrossEq(varCrossLstIn,mTIn,mIn,varCrossLstIn,{},{});
        paths := List.sort(paths,List.listIsLonger);
        paths := listReverse(paths);
          //print("from all the paths: \n"+stringDelimitList(List.map(paths,HpcOmTaskGraph.intLstString)," / ")+"\n");

        (paths0,paths1) :=  List.extract1OnTrue(paths,listLengthIs,listLength(List.last(paths)));
          //print("the shortest paths: \n"+stringDelimitList(List.map(paths0,HpcOmTaskGraph.intLstString)," / ")+"\n");

        paths1 := if listEmpty(paths1) then paths0 else paths1;
        closedPaths := List.map1(paths1,closePathDirectly,paths0);
        closedPaths := List.fold1(closedPaths,getReverseDoubles,closedPaths,{});   // all paths with just one direction
        closedPaths := List.map(closedPaths,List.unique);
        closedPaths := List.map1(closedPaths,getEqNodesForVarLoop,mTIn);// get the eqs for these varLoops
          //print("solve the smallest loops: \n"+stringDelimitList(List.map(closedPaths,HpcOmTaskGraph.intLstString)," / ")+"\n");
        if findExactlyOneLoop then
          if not listEmpty(closedPaths) then
            {_} := closedPaths;
          end if;
        end if;
      then (closedPaths,NONE());
    case({}, {})
      algorithm
        // no crossNodes
          //print("no crossNodes\n");
        subLoop := eqsIn;
        for e in eqsIn loop
          if listEmpty(mIn[e]) then
            subLoop := {};
            break;
          end if;
        end for;
      then ({subLoop},NONE());
    case(_::_, _::_)
      algorithm
        //print("there are both varCrossNodes and eqNodes\n");
        //at least get paths of length 2 between eqCrossNodes
        for i in 1:arrayLength(mIn) loop
          arrayUpdate(mIn, i, List.heapSortIntList(mIn[i]));
        end for;
        for i in 1:arrayLength(mTIn) loop
          arrayUpdate(mTIn, i, List.heapSortIntList(mTIn[i]));
        end for;
        eqCrossSet := AvlSetInt.addList(AvlSetInt.EMPTY(), eqCrossLstIn);
        paths := getShortPathsBetweenEqCrossNodes(AvlSetInt.listKeysReverse(eqCrossSet), eqCrossSet, mIn, mTIn, {}, findExactlyOneLoop);
        //
         //print("GOT SOME NEW LOOPS: \n"+stringDelimitList(List.map(paths,HpcOmTaskGraph.intLstString)," / ")+"\n");
      then (paths,NONE());
    else
      algorithm
        Error.addInternalError("function resolveLoops_findLoops2 failed", sourceInfo());
      then
        fail();
  end match;
end resolveLoops_findLoops2;

protected function findEqualPathStructure //KAB2
  "author: kabdelhak FHB 2019-06
  Resolves seemingly hard structures mostly formed through array connectors.
  By finding equally connected crossNodes and merging them to one single
  node, the loop becomes way simpler. All merged nodes will get treated the
  same as the super node. The mapping contains the information which nodes
  got merged and which index contains the super node."
  input output list<Integer> crossNodes;
  input output list<list<Integer>> uniquePaths;
  output tuple<list<Integer>,BackendDAE.AdjacencyMatrix> mapping;
  output BackendDAE.AdjacencyMatrix minAdj;
protected
  list<Integer> mapIndices;
  BackendDAE.AdjacencyMatrix map;
algorithm
  minAdj := getMinimalAdjacencyMatrix(crossNodes,uniquePaths);
  (minAdj,uniquePaths,mapIndices,map,crossNodes) := removeEqualPaths(crossNodes,minAdj,uniquePaths,{},arrayCreate(max(cn for cn in crossNodes),{}));
  mapping := (mapIndices,map);
end findEqualPathStructure;

protected function getMinimalAdjacencyMatrix
  "author: kabdelhak FHB 2019-06
  Returns the minimal adjacency matrix of connected equations in the partition.
  NOTE: Rows AND Columns represent equations. No variables involved."
  input list<Integer> crossNodes;
  input list<list<Integer>> uniquePaths;
  output BackendDAE.AdjacencyMatrix minAdj;
algorithm
    minAdj := arrayCreate(max(cn for cn in crossNodes),{});
  for path in uniquePaths loop
    _ := match path
      local
        Integer a, b;
      case a::{b} algorithm // a::rest ?
        minAdj := Array.consToElement(a, b, minAdj);
        minAdj := Array.consToElement(b, a, minAdj);
      then 0;
      else 1;
    end match;
  end for;

  //sort
  for cn in crossNodes loop
    arrayUpdate(minAdj,cn,List.sort(arrayGet(minAdj,cn),intGt));
  end for;
end getMinimalAdjacencyMatrix;

protected function removeEqualPaths
  "author: kabdelhak FHB 2019-06
  Helper function for findEqualPathStructure. It removes the superfluous nodes
  and declares the index first as super node."
  input list<Integer> crossNodes;
  input output BackendDAE.AdjacencyMatrix minAdj;
  input output list<list<Integer>> uniquePaths;
  input output list<Integer> mapIndices;
  input output BackendDAE.AdjacencyMatrix map;
  output list<Integer> accCrossNodes = {};
protected
  UnorderedMap<IntList, Integer> groups;
  array<Integer> groupOf = arrayCreate(arrayLength(minAdj), 0);
  array<Boolean> merged = arrayCreate(arrayLength(minAdj), false), collected = arrayCreate(arrayLength(minAdj), false);
  Integer cn1, numGroups = 0, numMerged = 0;
  list<Integer> row, nodes = crossNodes, rest, assigned, unassigned;
algorithm
  groups := UnorderedMap.new<Integer>(hashIntList, HpcOmTaskGraph.equalLists);
  for node in crossNodes loop
    row := arrayGet(minAdj, node);
    if not UnorderedMap.contains(row, groups) then
      numGroups := numGroups + 1;
      UnorderedMap.add(row, numGroups, groups);
    end if;
    arrayUpdate(groupOf, node, UnorderedMap.getOrFail(row, groups));
  end for;
  while not listEmpty(nodes) loop
    cn1 :: rest := nodes;
    if not collected[cn1] then
      arrayUpdate(collected, cn1, true);
      accCrossNodes := cn1 :: accCrossNodes;
    end if;
    assigned := {};
    unassigned := {};
    for cn2 in rest loop
      if groupOf[cn2] == groupOf[cn1] then
        assigned := cn2 :: assigned;
        arrayUpdate(minAdj, cn2, {});
        arrayUpdate(merged, cn2, true);
        numMerged := numMerged + 1;
      else
        unassigned := cn2 :: unassigned;
        if not collected[cn2] then
          arrayUpdate(collected, cn2, true);
          accCrossNodes := cn2 :: accCrossNodes;
        end if;
      end if;
    end for;
    if not listEmpty(assigned) then
      mapIndices := cn1 :: mapIndices;
      map := Array.appendToElement(cn1, assigned, map);
    end if;
    nodes := unassigned;
  end while;
  uniquePaths := list(path for path guard not pathContainsMerged(path, merged) in uniquePaths);
  // removing them one at a time reversed the list once per node
  if intMod(numMerged, 2) == 1 then
    uniquePaths := listReverse(uniquePaths);
  end if;
end removeEqualPaths;

protected function hashIntList
  input list<Integer> lst;
  output Integer hash = 17;
algorithm
  for i in lst loop
    hash := intMod(hash * 31 + i, 65599);
  end for;
end hashIntList;

protected function pathContainsMerged
  input list<Integer> path;
  input array<Boolean> merged;
  output Boolean c = false;
algorithm
  for n in path loop
    if n <= arrayLength(merged) and merged[n] then
      c := true;
      return;
    end if;
  end for;
end pathContainsMerged;

 protected function listContains
    input list<Integer> lst;
    input Integer int;
    output Boolean res = false;
  algorithm
    for i in lst loop
      if intEq(i,int) then
        res := true;
        return;
      end if;
    end for;
end listContains;

protected function hasSameIntSortedExcept
  input list<Integer> inList1;
  input list<Integer> inList2;
  input Integer excl;
  output Boolean rv = false;
protected
  Integer i1, i2;
  list<Integer> l1 = inList1, l2 = inList2;
algorithm
  if listEmpty(inList1) or listEmpty(inList2) then
    return;
  end if;
  i1::l1 := l1;
  i2::l2 := l2;
  while true loop
    if i1 > i2 then
      if listEmpty(l2) then
        return;
      end if;
      i2::l2 := l2;
    elseif i1 < i2 then
      if listEmpty(l1) then
        return;
      end if;
      i1::l1 := l1;
    else
      if i1 <> excl then
        rv := true;
        return;
      end if;
      if listEmpty(l1) or listEmpty(l2) then
        return;
      end if;
      i1::l1 := l1;
      i2::l2 := l2;
    end if;
  end while;
end hasSameIntSortedExcept;

protected function getShortPathsBetweenEqCrossNodes"find closedLoops between 2 eqCrossNode, no matter whether there are var cross nodes between them.
author: vwaurich TUD 12-2016"
  input list<Integer> eqCrossLstIn;
  input AvlSetInt.Tree eqCrossSet;
  input BackendDAE.AdjacencyMatrix mIn "rows sorted ascending";
  input BackendDAE.AdjacencyMatrixT mTIn "rows sorted ascending";
  input list<list<Integer>> pathsIn;
  input Boolean findExactlyOneLoop;
  output list<list<Integer>> pathsOut = pathsIn;
protected
  Integer hub;
  list<Integer> adjVars, adjEqs, newPath;
  list<list<Integer>> paths;
algorithm
  for crossEq in eqCrossLstIn loop
    paths := {};
    adjVars := arrayGet(mIn, crossEq);
    // the row of a variable shared by most equations is not walked
    hub := longestRow(adjVars, mTIn);
    for adjVar in adjVars loop
      adjEqs := if adjVar == hub then eqsSharingVia(adjVars, hub, mIn, mTIn) else arrayGet(mTIn, adjVar);
      //all adjEqs which are crossnodes as well
      for adjEq in adjEqs loop
        if if adjEq > crossEq then (not AvlSetInt.hasKey(eqCrossSet, adjEq)) else true then
          continue;
        end if;
        if hasSameIntSortedExcept(adjVars, arrayGet(mIn, adjEq), adjVar) then
          newPath := adjEq::{crossEq};
          paths := List.unionElt(newPath, paths);
          if if findExactlyOneLoop then (not listEmpty(pathsOut)) else false then
            fail();
          end if;
        end if;
      end for;
    end for;
    pathsOut := listAppend(paths, pathsOut);
  end for;
end getShortPathsBetweenEqCrossNodes;

protected function longestRow "walks the rows in lockstep, so a long row costs no more than the others"
  input list<Integer> vars;
  input BackendDAE.AdjacencyMatrixT mT;
  output Integer var = 0;
protected
  list<tuple<Integer, list<Integer>>> rows = list((v, arrayGet(mT, v)) for v in vars), left;
  Integer v;
  list<Integer> row;
algorithm
  while not listEmpty(rows) loop
    (var, _) := listHead(rows);
    if listEmpty(listRest(rows)) then
      return;
    end if;
    left := {};
    for r in rows loop
      (v, row) := r;
      if not listEmpty(row) then
        left := (v, listRest(row)) :: left;
      end if;
    end for;
    rows := listReverse(left);
  end while;
end longestRow;

protected function eqsSharingVia "the equations containing var and another of vars, ascending like the rows of mT"
  input list<Integer> vars;
  input Integer var;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrixT mT;
  output list<Integer> eqs = {};
algorithm
  for v in vars loop
    if v <> var then
      for eq in arrayGet(mT, v) loop
        if sortedListContains(arrayGet(m, eq), var) then
          eqs := eq :: eqs;
        end if;
      end for;
    end if;
  end for;
  eqs := List.sortedUnique(List.sort(eqs, intGt), intEq);
end eqsSharingVia;

protected function sortedListContains
  input list<Integer> lst "ascending";
  input Integer x;
  output Boolean found = false;
algorithm
  for i in lst loop
    if i >= x then
      found := i == x;
      return;
    end if;
  end for;
end sortedListContains;

protected function connectsLoops "author:Waurich TUD 2014-02
  checks if the given path connects 2 closed simple Loops"
  input list<Integer> path;
  input list<list<Integer>> allLoops;
  output Boolean connected;
protected
  Boolean b1, b2;
  Integer startNode, endNode;
  list<list<Integer>> loops1, loops2;
algorithm
  startNode := listHead(path);
  endNode := List.last(path);
  // the startNode is connected to a loop
  loops1 := List.filter1OnTrue(allLoops,firstInListIsEqual,startNode);
  loops2 := List.filter1OnTrue(allLoops,lastInListIsEqual,startNode);
  b1 := (not listEmpty(loops1)) or (not listEmpty(loops2));
  // the endNode is connected to a loop
  loops1 := List.filter1OnTrue(allLoops,firstInListIsEqual,endNode);
  loops2 := List.filter1OnTrue(allLoops,lastInListIsEqual,endNode);
  b2 := (not listEmpty(loops1)) or (not listEmpty(loops2));
  connected := b1 and b2;
end connectsLoops;

protected function connectPathsToOneLoop "author:Waurich TUD 2014-02
  tries to connect various paths to one closed, simple loop"
  input list<list<Integer>> allPathsIn;
  input list<Integer> loopIn;
  output list<Integer> loopOut;
algorithm
  loopOut := matchcontinue(allPathsIn,loopIn)
    local
      Integer startNode, endNode;
      list<Integer> path, nextPath, restPath;
      list<list<Integer>> rest, nextPaths1, nextPaths2;
    case(_,startNode::path)
      algorithm
        endNode := List.last(path);
        true := intEq(startNode,endNode);
      then
        path;
    case(_,startNode::_)
      algorithm
        // TODO: This makes a list of all matching paths when it seems to really
        //       only need the first matching. Same in the case below.
        nextPaths1 := List.filter1OnTrue(allPathsIn, firstInListIsEqual, startNode);
        nextPaths2 := List.filter1OnTrue(allPathsIn, lastInListIsEqual, startNode);
        nextPaths2 := listAppend(nextPaths1,nextPaths2);
        nextPath := listHead(nextPaths2);
        rest := List.deleteMemberOnTrue(nextPath,allPathsIn, function List.isEqualOnTrue(inCompFunc = intEq));
        nextPath := List.deleteMemberOnTrue(startNode,nextPath,intEq);
        path := listAppend(nextPath,loopIn);
        path := connectPathsToOneLoop(rest,path);
      then
        path;
    case(path::rest,{})
      algorithm
        startNode::restPath := path;
        nextPaths1 := List.filter1OnTrue(rest, firstInListIsEqual, startNode);
        nextPaths2 := List.filter1OnTrue(rest, lastInListIsEqual, startNode);
        nextPaths2 := listAppend(nextPaths1,nextPaths2);
        nextPath := listHead(nextPaths2);
        rest := List.deleteMemberOnTrue(nextPath,rest, function List.isEqualOnTrue(inCompFunc = intEq));
        path := listAppend(nextPath,restPath);
        path := connectPathsToOneLoop(rest,path);
      then
        path;
    else
      algorithm
      then
        {};
  end matchcontinue;
end connectPathsToOneLoop;

protected function resolveLoops_resolveAndReplace "author:Waurich TUD 2014-01
  resolves a singleLoop. depending on whether there are only eqCrossNodes, varCrossNodes, both or none."
  input list<list<Integer>> loopsIn;
  input list<Integer> eqCrossLstIn;
  input list<Integer> varCrossLstIn;
  input BackendDAE.AdjacencyMatrix mIn;
  input BackendDAE.AdjacencyMatrixT mTIn;
  input array<Integer> eqMap;
  input array<Integer> varMap;
  input BackendDAE.EquationArray daeEqsIn;
  input BackendDAE.Variables daeVarsIn;
  input list<Integer> replEqsIn;
  output BackendDAE.EquationArray daeEqsOut;
  output list<Integer> replEqsOut;
algorithm
  (daeEqsOut,replEqsOut) := match(loopsIn, eqCrossLstIn, varCrossLstIn)
    local
      Integer pos,eq1,eq2;
      list<Integer> loop1, eqs, vars, crossEqs, crossVars, replEqs, loopVars, adjVars, m_row;
      list<list<Integer>> rest, eqVars;
      BackendDAE.Equation resolvedEq;
      BackendDAE.EquationArray daeEqs;
  case({}, _, _)
    algorithm
      then
        (daeEqsIn,replEqsIn);
  case(loop1::rest, _::crossEqs, {})
    algorithm
      // only eqCrossNodes
      //print("only eqCrossNodes\n");
      loop1 := List.unique(loop1);
      (resolvedEq, m_row) := resolveClosedLoop(loop1,mIn,mTIn,eqMap,varMap,daeEqsIn,daeVarsIn);

      // get the equation that will be replaced and the rest
      (crossEqs,eqs,_) := List.intersection1OnTrue(loop1,eqCrossLstIn,intEq);  // replace a crossEq in the loop
      replEqs := List.intersectionOnTrue(replEqsIn,loop1,intEq);  // just consider the already replaced equations in this loop

      // first try to replace a non cross node, otherwise an already replaced eq, or if none of them is available take a crossnode (THIS IS NOT YET CLEAR)
      if not listEmpty(eqs) then
        pos := listHead(eqs);
      elseif not listEmpty(replEqs) then
        pos := listHead(replEqs);
      elseif not listEmpty(crossEqs) then
        pos := listHead(crossEqs);
      else
        pos := -1;
      end if;

      eqs := List.deleteMemberOnTrue(pos,loop1,intEq);
        //print("contract eqs: "+stringDelimitList(List.map(eqs,intString),",")+" to eq "+intString(pos)+"\n");

      // get the corresponding vars
      eqVars := List.map1(loop1,Array.getIndexFirst,mIn);
      vars := List.flatten(eqVars);
      loopVars := doubleEntriesInLst(vars);  // the vars in the loop
      (_,adjVars,_) := List.intersection1OnTrue(vars,loopVars,intEq); // the vars adjacent to the loop

      // update adjacencyMatrix
      List.map2_0(loopVars,Array.updateIndexFirst,{},mTIn);  //delete the vars in the loop
      List.map2_0(adjVars,arrayGetDeleteInLst,loop1,mTIn);  // remove the loop eqs from the adjacent vars
      List.map2_0(adjVars,arrayGetAppendLst,{pos},mTIn);  // redirect the adjacent vars to the replaced eq
      List.map2_0(loop1,Array.updateIndexFirst,{},mIn);  //delete the eqs in the loop
      arrayUpdate(mIn,pos,adjVars);  // redirect the replaced equation to the vars outside of the loops

      // update remaining paths
      rest := List.map2(rest,replaceContractedNodes,pos,eqs);
      rest := List.unique(rest);
        //print("the remaining paths: "+stringDelimitList(List.map(rest,HpcOmTaskGraph.intLstString),"\n")+"\n\n");

      // replace Equation
        //print("replace equation "+intString(pos)+"\n");
      replEqs := pos::replEqsIn;
      arrayUpdate(mIn,pos,m_row);
      pos := arrayGet(eqMap,pos);
      daeEqs := BackendEquation.setAtIndex(daeEqsIn,pos,resolvedEq);

      (daeEqs,replEqs) := resolveLoops_resolveAndReplace(rest,eqCrossLstIn,varCrossLstIn,mIn,mTIn,eqMap,varMap,daeEqs,daeVarsIn,replEqs);
    then
      (daeEqs,replEqs);
  case(loop1::rest, {}, _::crossVars)
    algorithm
      // only varCrossNodes
        //print("only varCrossNodes\n");
      loop1 := List.unique(loop1);
      (resolvedEq, m_row) := resolveClosedLoop(loop1,mIn,mTIn,eqMap,varMap,daeEqsIn,daeVarsIn);

      // get the equation that will be replaced and the rest
      (replEqs,_,eqs) := List.intersection1OnTrue(replEqsIn,loop1,intEq);  // just consider the already replaced equations in this loop

      //priorize the not yet replaced equations
      eqs := priorizeEqsWithVarCrosses(eqs,mIn,varCrossLstIn);
        //print("priorized eqs: "+stringDelimitList(List.map(eqs,intString),",")+"\n");

      // first try to replace a non cross node, otherwise an already replaced eq
      pos := if not listEmpty(replEqs) then listHead(replEqs) else -1;
      pos := if not listEmpty(eqs) then listHead(eqs) else pos;

      eqs := List.deleteMemberOnTrue(pos,loop1,intEq);
        //print("contract eqs: "+stringDelimitList(List.map(eqs,intString),",")+" to eq "+intString(pos)+"\n");

      // get the corresponding vars
      eqVars := List.map1(loop1,Array.getIndexFirst,mIn);
      vars := List.flatten(eqVars);
      loopVars := doubleEntriesInLst(vars);  // the vars in the loop
      (crossVars,loopVars,_) := List.intersection1OnTrue(loopVars,varCrossLstIn,intEq);  // some crossVars have to remain
      //print("loopVars: "+stringDelimitList(List.map(loopVars,intString),",")+"\n");

      (_,adjVars,_) := List.intersection1OnTrue(vars,loopVars,intEq); // the vars adjacent to the loop
      adjVars := listAppend(crossVars,adjVars);
      adjVars := List.unique(adjVars);

      // update adjacencyMatrix
      List.map2_0(loopVars,Array.updateIndexFirst,{},mTIn);  //delete the vars in the loop
      List.map2_0(adjVars,arrayGetDeleteInLst,loop1,mTIn);  // remove the loop eqs from the adjacent vars
      List.map2_0(adjVars,arrayGetAppendLst,{pos},mTIn);  // redirect the adjacent vars to the replaced eq
      List.map2_0(loop1,Array.updateIndexFirst,{},mIn);  //delete the eqs in the loop
      arrayUpdate(mIn,pos,adjVars);  // redirect the replaced equation to the vars outside of the loops

      // update remaining paths
      rest := List.map2(rest,replaceContractedNodes,pos,eqs);
      rest := List.unique(rest);
        //print("the remaining paths: "+stringDelimitList(List.map(rest,HpcOmTaskGraph.intLstString),"\n")+"\n\n");

      // replace Equation
        //print("replace equation "+intString(pos)+"\n");
      replEqs := pos::replEqsIn;
      arrayUpdate(mIn,pos,m_row);
      pos := arrayGet(eqMap,pos);
      daeEqs := BackendEquation.setAtIndex(daeEqsIn,pos,resolvedEq);

      (daeEqs,replEqs) := resolveLoops_resolveAndReplace(rest,eqCrossLstIn,varCrossLstIn,mIn,mTIn,eqMap,varMap,daeEqs,daeVarsIn,replEqs);
    then
      (daeEqs,replEqs);
  case(loop1::rest, {}, {})
    algorithm
      // single Loop
      loop1 := List.unique(loop1);
        //print("single loop\n");
      (resolvedEq, m_row) := resolveClosedLoop(loop1,mIn,mTIn,eqMap,varMap,daeEqsIn,daeVarsIn);

      // update AdjacencyMatrix
      (_,crossEqs,_) := List.intersection1OnTrue(loop1,replEqsIn,intEq);  // do not replace an already replaced Eq
      pos::_ := crossEqs;  // the equation that will be replaced = pos
      eqVars := List.map1(loop1,Array.getIndexFirst,mIn);
      vars := List.flatten(eqVars);
        //print("delete vars: "+stringDelimitList(List.map(vars,intString),",")+" in the eqs: "+stringDelimitList(List.map(crossEqs,intString),",")+"\n");
      List.map2_0(loop1,Array.updateIndexFirst,{},mIn);  //delete the equations in the loop
      List.map2_0(vars,Array.updateIndexFirst,{},mTIn);  //delete the vars from the loop

      // replace Equation
        //print("replace equation "+intString(pos)+"\n");
      replEqs := pos::replEqsIn;
      arrayUpdate(mIn,pos,m_row);
      pos := arrayGet(eqMap,pos);
      daeEqs := BackendEquation.setAtIndex(daeEqsIn,pos,resolvedEq);

      (daeEqs,replEqs) := resolveLoops_resolveAndReplace(rest,eqCrossLstIn,varCrossLstIn,mIn,mTIn,eqMap,varMap,daeEqs,daeVarsIn,replEqs);
    then
      (daeEqs,replEqs);
  case(loop1::rest, _::_, _::_)
    algorithm
      // both eqCrossNodes and varCrossNodes, at least try the small loops
        //print("both eqCrossNodes and varCrossNodes, loopLength"+intString(listLength(loop1))+"\n");
      loop1 := List.unique(loop1);
      true := listLength(loop1) == 2;
      (resolvedEq, m_row) := resolveClosedLoop(loop1,mIn,mTIn,eqMap,varMap,daeEqsIn,daeVarsIn);
      //print("resolved eq to "+BackendDump.equationString(resolvedEq)+"\n");

      if eqIsConst(resolvedEq)then
        //replace the equations that had the most vars
        {eq1, eq2} := loop1;
        //print("eq1 "+intString(eq1)+" has vars: "+stringDelimitList(List.map(arrayGet(mIn,eq1),intString),",")+"\n");
        //print("eq2 "+intString(eq2)+" has vars: "+stringDelimitList(List.map(arrayGet(mIn,eq2),intString),",")+"\n");

        //TODO: check if the assigned cref occurs in this equation!!!!

        if listLength(BackendEquation.equationVars(BackendEquation.get(daeEqsIn,arrayGet(eqMap,eq1)),daeVarsIn)) >= listLength(BackendEquation.equationVars(BackendEquation.get(daeEqsIn,arrayGet(eqMap,eq2)),daeVarsIn)) then
          pos := eq1;
        else
          pos := eq2;
        end if;
        replEqs := pos::replEqsIn;
          //print("contract eqs: "+stringDelimitList(List.map(loop1,intString),",")+" to eq "+intString(pos)+"\n");
        arrayUpdate(mIn,pos,m_row);
        pos := arrayGet(eqMap,pos);
        daeEqs := BackendEquation.setAtIndex(daeEqsIn,pos,resolvedEq);
      else
        replEqs := replEqsIn;
        daeEqs := daeEqsIn;
      end if;
      (daeEqs,replEqs) := resolveLoops_resolveAndReplace(rest,eqCrossLstIn,varCrossLstIn,mIn,mTIn,eqMap,varMap,daeEqs,daeVarsIn,replEqs);
  then
      (daeEqs,replEqs);
  end match;
end resolveLoops_resolveAndReplace;

protected function eqIsConst"outputs true if the equation is a constant assignment.
author: vwaurich TUD 2017-01"
  input BackendDAE.Equation eq;
  output Boolean b;
algorithm
  b :=match eq
    case BackendDAE.EQUATION(exp=DAE.RCONST(),scalar=DAE.CREF())
      then true;
    case BackendDAE.EQUATION(exp=DAE.CREF(),scalar=DAE.RCONST())
      then true;
  else then false;
  end match;
end eqIsConst;

protected function arrayIsZeroAt
  input Integer pos;
  input array<Integer> arr;
  output Boolean isZero;
algorithm
  isZero := intEq(0,arr[pos]);
end arrayIsZeroAt;

protected function markDeadEndsInBipartiteGraph "author:Waurich TUD 2017-01
creates marking arrays for the equations and variables.
if the node is a non-loop not its marked with 1, otherwise with0
update the adjacencymatrix.
"
  input Integer varIdx;  //deadEnd
  input BackendDAE.AdjacencyMatrix mIn;  // the rows correspond to the primary nodes
  input BackendDAE.AdjacencyMatrixT mTIn;
  input array<Integer> deadEndEqs; //marks all equations which are not in a loop with 1, otherwise 0
  input array<Integer> deadEndVars; //marks all variables which are not in a loop with 1, otherwise 0
protected
  Integer eqIdx, var = varIdx;
  list<Integer> adjEqs, adjVars;
  Boolean walk = true;
algorithm
  while walk loop
    walk := false;
    adjEqs := arrayGet(mTIn,var);
    adjEqs := List.filter1OnTrue(adjEqs,arrayIsZeroAt,deadEndEqs);  //the eqs that are not yet marked
    if listLength(adjEqs) == 1 then  // the var is a dead end var
      eqIdx := listHead(adjEqs);
      arrayUpdate(deadEndVars,var,1);
      adjVars := arrayGet(mIn,eqIdx);
      adjVars := List.filter1OnTrue(adjVars,arrayIsZeroAt,deadEndVars);  //the vars that are not yet marked
      if listLength(adjVars) == 1 then //the adjacent equation is a dead end eq
        arrayUpdate(deadEndEqs,eqIdx,1);
        var := listHead(adjVars);
        walk := true;
      end if;
    end if;
  end while;
end markDeadEndsInBipartiteGraph;

protected function arrayGetDeleteInLst "deletes all entries given in delEntries from the indexed list<Integer> of the array"
  input Integer idx;
  input list<Integer> delEntries;
  input array<list<Integer>> arrIn;
protected
  list<Integer> entry;
algorithm
  entry := arrayGet(arrIn,idx);
  (_,entry,_) := List.intersection1OnTrue(entry,delEntries,intEq);
  arrayUpdate(arrIn,idx,entry);
end arrayGetDeleteInLst;

protected function arrayGetAppendLst "appends appLst to the indexed list<Integer> of the array"
  input Integer idx;
  input list<Integer> appLst;
  input array<list<Integer>> arrIn;
protected
  list<Integer> entry;
algorithm
  entry := arrayGet(arrIn,idx);
  arrayUpdate(arrIn,idx,listAppend(entry,appLst));
end arrayGetAppendLst;

protected function getReverseDoubles "author: Waurich TUD 2014-01
  fold function to get the reversed doubles in a list."
  input list<Integer> elem;
  input list<list<Integer>> elemLst;
  input list<list<Integer>> foldLstIn;
  output list<list<Integer>> foldLstOut;
replaceable type ElementType subtypeof Any;
algorithm
  foldLstOut := matchcontinue foldLstIn
    local
      list<Integer> elemR;
      list<list<Integer>> foldLst;
    case _
      algorithm
        elemR := listReverse(elem);
        elemR := List.getMember(elemR,elemLst);
        foldLst := List.deleteMemberOnTrue(elem,foldLstIn,function List.isEqualOnTrue(inCompFunc = intEq));
      then
        elemR::foldLst;
    else
      algorithm
      then
        foldLstIn;
  end matchcontinue;
end getReverseDoubles;

protected function getDoubles "author: Waurich TUD 2014-01
  function to get the reversed doubles in a list."
  input list<list<Integer>> elemLstIn;
  input list<list<Integer>> lstIn;
  output list<list<Integer>> lstOut = lstIn;
replaceable type ElementType subtypeof Any;
protected
  list<Integer> elem;
  list<list<Integer>> elemLst = elemLstIn;
algorithm
  while not listEmpty(elemLst) loop
    elem::elemLst := elemLst;
    if listMember(elem,elemLst) then
      lstOut := elem::lstOut;
    end if;
  end while;
end getDoubles;

protected function getTriples
  "author: kabdelhak FHB 2019-07
  function to get loops containing three eqCrossNodes."
  input list<Integer> crossNodes;
  input BackendDAE.AdjacencyMatrix minAdj;
  output list<list<Integer>> tripleLoops = {};
  output list<list<Integer>> allPaths = {};
protected
  list<Integer> path1, path2, path3;
algorithm
  for c0 in crossNodes loop
    path1 := arrayGet(minAdj,c0);
    for c1 in path1 loop
      if intGt(c1,c0) then
        path2 := arrayGet(minAdj,c1);
        for c2 in path2 loop
          if intGt(c2,c1) then
            path3 := arrayGet(minAdj,c2);
            if listContains(path3,c0) then
              tripleLoops := {c0,c1,c2}::tripleLoops;
              allPaths := {c1,c2}::allPaths;
              allPaths := {c0,c2}::allPaths;
              allPaths := {c0,c1}::allPaths;
            end if;
          end if;
        end for;
      end if;
    end for;
  end for;
end getTriples;

protected function getEqNodesForVarLoop "author: Waurich TUD 2013-01
  fold function to get the eqs in a loop that is given by the varNodes."
  input list<Integer> varIdcs;
  input BackendDAE.AdjacencyMatrixT mTIn;
  output list<Integer> eqIdcs;
protected
  list<list<Integer>> varEqLst;
  list<Integer> eqLst;
algorithm
  varEqLst := List.map1(varIdcs,Array.getIndexFirst,mTIn);  // get the eqNodes from these loops
  eqLst := List.flatten(varEqLst);
  eqIdcs := doubleEntriesInLst(eqLst);
end getEqNodesForVarLoop;

protected function resolveClosedLoop "author:Waurich TUD 2014-02
  sums up all equations in a loop so that the variables shared by the equations disappear."
  input list<Integer> loopIn;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrixT mT;
  input array<Integer> eqMap;
  input array<Integer> varMap;
  input BackendDAE.EquationArray daeEqsIn;
  input BackendDAE.Variables daeVarsIn;
  output BackendDAE.Equation eqOut;
  output list<Integer> m_row;
protected
  Integer startEqIdx,startEqDaeIdx;
  list<Integer> loop1, restLoop;
  BackendDAE.Equation eq;
algorithm
  startEqIdx::restLoop := loopIn;
  startEqDaeIdx := arrayGet(eqMap,startEqIdx);
  loop1 := sortLoop(restLoop,m,mT,{startEqIdx});
  if Flags.isSet(Flags.RESOLVE_LOOPS_DUMP) and listLength(loop1) > 1 then
    print("solve the loop: " + List.toString(loop1, intString) + "\n");
  end if;
  eq := BackendEquation.get(daeEqsIn,startEqDaeIdx);
  (eqOut, m_row) := resolveClosedLoop2(eq,loop1,m, arrayGet(m,startEqIdx), eqMap,varMap,daeEqsIn,daeVarsIn);
end resolveClosedLoop;

protected function resolveClosedLoop2 "author:Waurich TUD 2013-12"
  input output BackendDAE.Equation eq;
  input list<Integer> loopIn;
  input BackendDAE.AdjacencyMatrix m;
  input output list<Integer> m_row "row of eq in m";
  input array<Integer> eqMap;
  input array<Integer> varMap;
  input BackendDAE.EquationArray daeEqsIn;
  input BackendDAE.Variables daeVarsIn;
algorithm
  (eq, m_row) := match loopIn
    local
      Boolean algSign;
      Integer eqIdx2;
      list<Integer> adjVars, adjVars1, adjVars2, restLoop, posVars, negVars, nonUnitVars;
      list<DAE.ComponentRef> adjCrefs;
      BackendDAE.Equation eq2, eq3, resolvedEq;
      BackendVarTransform.VariableReplacements replacements;
    case {_} then (eq, m_row);
    case _::eqIdx2::restLoop algorithm
      // the equation to add
      eq2 := BackendEquation.get(daeEqsIn, arrayGet(eqMap,eqIdx2));

      // get the vars that are shared of the 2 equations
      adjVars1 := m_row;
      adjVars2 := arrayGet(m,eqIdx2);
      (adjVars, adjVars1, adjVars2) := List.intersection1OnTrue(adjVars1, adjVars2, intEq);

      // Only shared variables with a +/-1 coefficient in BOTH equations can be cancelled by
      // adding/subtracting the equations (the cancellation below replaces them with zero).
      // A variable scaled by a non-unit factor (e.g. a state, or a zero-sequence current
      // n*i0 = sum(i)) must NOT be cancelled this way, otherwise its coefficient would be
      // silently dropped and the resolved equation would be wrong (#13292). Keep such vars.
      (adjVars, nonUnitVars) := List.splitOnTrue(adjVars, function varIsUnitCoeff(varMap = varMap, daeVarsIn = daeVarsIn, eq1 = eq, eq2 = eq2));

      // split shared vars by sign
      (posVars, negVars) := List.splitOnTrue(adjVars, function varSign(varMap = varMap, daeVarsIn = daeVarsIn, eq1 = eq, eq2 = eq2));
      algSign := listLength(posVars) > listLength(negVars); // choose set with more canceling vars
      adjCrefs := list(crefFromIndex(idx, varMap, daeVarsIn) for idx in (if algSign then posVars else negVars));

      // cancelled crefs are removed from adjacency; non-cancellable shared vars are kept
      m_row := List.flatten({adjVars1, adjVars2, nonUnitVars, (if algSign then negVars else posVars)});

      // replace `cref` with zero to make the job easier for `simplify`
      replacements := BackendVarTransform.emptyReplacementsSized(listLength(adjCrefs));
      replacements := BackendVarTransform.addReplacements(replacements, adjCrefs, list(Expression.createZeroExpression(ComponentReference.crefTypeFull(c)) for c in adjCrefs), NONE());
      ({resolvedEq, eq3}, _) := BackendVarTransform.replaceEquations({eq, eq2}, replacements, NONE());

      resolvedEq := sumUp2Equations(algSign,resolvedEq,eq3);
      if Flags.isSet(Flags.RESOLVE_LOOPS_DUMP) then
        print("From eqs \n"+BackendDump.equationString(eq)+"\n"+BackendDump.equationString(eq2)+"\n");
        print("resolved the eq \n"+BackendDump.equationString(resolvedEq)+"\n\n");
      end if;
    then resolveClosedLoop2(resolvedEq,eqIdx2::restLoop,m, m_row, eqMap,varMap,daeEqsIn,daeVarsIn);
  end match;
end resolveClosedLoop2;

protected function crefFromIndex
  input Integer varIdx;
  input array<Integer> varMap;
  input BackendDAE.Variables daeVarsIn;
  output DAE.ComponentRef cref;
protected
  Integer daeVarIdx;
  BackendDAE.Var var;
algorithm
  daeVarIdx := arrayGet(varMap, varIdx);
  var := BackendVariable.getVarAt(daeVarsIn, daeVarIdx);
  cref := BackendVariable.varCref(var);
end crefFromIndex;

protected function varSign
  input Integer index;
  input array<Integer> varMap;
  input BackendDAE.Variables daeVarsIn;
  input BackendDAE.Equation eq1;
  input BackendDAE.Equation eq2;
  output Boolean algSign;
protected
  DAE.ComponentRef cref = crefFromIndex(index, varMap, daeVarsIn);
algorithm
  algSign := CRefIsPosOnRHS(cref, eq1) <> CRefIsPosOnRHS(cref, eq2) "check the algebraic signs"; // XOR
end varSign;

protected function varIsUnitCoeff "author: #13292
  true if the variable (given by its loop-local index) occurs with a +/-1 coefficient in
  both equations and can therefore be cancelled by adding/subtracting the two equations."
  input Integer index;
  input array<Integer> varMap;
  input BackendDAE.Variables daeVarsIn;
  input BackendDAE.Equation eq1;
  input BackendDAE.Equation eq2;
  output Boolean isUnit;
protected
  DAE.ComponentRef cref = crefFromIndex(index, varMap, daeVarsIn);
algorithm
  isUnit := crefHasUnitCoeff(cref, eq1) and crefHasUnitCoeff(cref, eq2);
end varIsUnitCoeff;

protected function crefHasUnitCoeff "author: #13292
  true unless the cref appears scaled by a constant other than +/-1 in the equation."
  input DAE.ComponentRef cref;
  input BackendDAE.Equation eq;
  output Boolean isUnit;
algorithm
  isUnit := match eq
    local
      DAE.Exp e1, e2;
    case BackendDAE.EQUATION(exp = e1, scalar = e2)
      then crefUnitCoeffInExp(e1, cref) and crefUnitCoeffInExp(e2, cref);
    else true;
  end match;
end crefHasUnitCoeff;

protected function crefUnitCoeffInExp "author: #13292
  false if cref appears multiplied by a non-(+/-1) constant in exp; true otherwise
  (cref absent, or present with a +/-1 coefficient)."
  input DAE.Exp exp;
  input DAE.ComponentRef cref;
  output Boolean isUnit;
algorithm
  isUnit := match exp
    local
      DAE.Exp e1, e2;
      DAE.ComponentRef c;
    case DAE.BINARY(exp1 = e1, operator = DAE.ADD(), exp2 = e2)
      then crefUnitCoeffInExp(e1, cref) and crefUnitCoeffInExp(e2, cref);
    case DAE.BINARY(exp1 = e1, operator = DAE.SUB(), exp2 = e2)
      then crefUnitCoeffInExp(e1, cref) and crefUnitCoeffInExp(e2, cref);
    case DAE.UNARY(exp = e1)
      then crefUnitCoeffInExp(e1, cref);
    case DAE.BINARY(exp1 = DAE.CREF(componentRef = c), operator = DAE.MUL(), exp2 = e2)
      then not ComponentReferenceBasics.crefEqualNoStringCompare(cref, c) or Expression.isOne(e2) or Expression.isConstMinusOne(e2);
    case DAE.BINARY(exp1 = e1, operator = DAE.MUL(), exp2 = DAE.CREF(componentRef = c))
      then not ComponentReferenceBasics.crefEqualNoStringCompare(cref, c) or Expression.isOne(e1) or Expression.isConstMinusOne(e1);
    else true;
  end match;
end crefUnitCoeffInExp;

public function sortLoop "author:Waurich TUD 2014-01
  sorts the equations in a loop so that they are solved in a row."
  input list<Integer> loopIn;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrixT mT;
  input list<Integer> sortLoopIn;
  output list<Integer> sortLoopOut;
algorithm
  sortLoopOut := match(loopIn, sortLoopIn)
    local
      Integer start, next;
      list<Integer> rest, vars, eqs;
      list<list<Integer>> varEqs;
    case({}, _)
      algorithm
      then
        listReverse(sortLoopIn);
    case(_, start::_)
      algorithm
        vars := arrayGet(m,start);
        varEqs := List.map1(vars,Array.getIndexFirst,mT);
        eqs := List.flatten(varEqs);
        eqs := List.unique(eqs);
        eqs := List.intersectionOnTrue(eqs,loopIn,intEq);
        if listEmpty(eqs) then
          next := listHead(loopIn);
        else
          next := listHead(eqs);
        end if;
        rest := List.deleteMemberOnTrue(next,loopIn,intEq);
      then sortLoop(rest,m,mT,next::sortLoopIn);
  end match;
end sortLoop;

protected function closePathDirectly "author:Waurich TUD 2014-01
  tries to close the given path with the one of the paths from the list. It outputs the whole loop"
  input list<Integer> pathIn;
  input list<list<Integer>> pathLstIn;
  output list<Integer> pathOut;
algorithm
  pathOut := matchcontinue pathLstIn
    local
      Boolean closed;
      Integer startNode,endNode;
      list<Integer> path;
    case _
      algorithm
        // the path is already closed
        startNode := listHead(pathIn);
        endNode := List.last(pathIn);
        true := intEq(startNode,endNode);
      then
        pathIn;
    case _
      algorithm
        // it is an open path
        startNode::_ := pathIn;
        endNode := List.last(pathIn);
        path := findPathByEnds(pathLstIn,startNode,endNode);
        closed := not listEmpty(path);
        path := if closed then path else {};
        path := listAppend(pathIn,path);
        path := List.unique(path);
      then
        path;
    else
      algorithm
        Error.addInternalError("function ResolveLoops.closePathDirectly failed", sourceInfo());
      then
        fail();
  end matchcontinue;
end closePathDirectly;

protected function findPathByEnds "author:Waurich TUD 2014-01
  searches the list<list<Integer>> for the first list<Integer> on which the start and end Node fit."
  input list<list<Integer>> pathLstIn;
  input Integer startNodeIn;
  input Integer endNodeIn;
  output list<Integer> pathOut;
algorithm
  pathOut := matchcontinue pathLstIn
    local
      Boolean b1, b2;
      Integer startNode,endNode;
      list<Integer> path;
      list<list<Integer>> pathLst;
    case path::pathLst
      algorithm
        startNode := listHead(path);
        b1 := intEq(startNode,endNodeIn);
        endNode := List.last(path);
        b2 := intEq(endNode,startNodeIn);
        path := if not(b1 and b2) then findPathByEnds(pathLst,startNodeIn,endNodeIn) else path;
      then
        path;
    case {}
      algorithm
      then
        {};
    else
      algorithm
        Error.addInternalError("function ResolveLoops.findPathByEnds failed", sourceInfo());
      then
        fail();
  end matchcontinue;
end findPathByEnds;

protected function countDoubleEntriesInLst "author:hkiel
  get the number of entries in the list which occur multiple times.
  Is there an entry from lstIn found in checkLst, it will be countew as doubled"
  input list<Integer> lstIn;
  output Integer num = 0;
  input output list<Integer> checkLst;
  input output list<Integer> dupLst;
replaceable type ElementType subtypeof Any;
algorithm
  for elem in lstIn loop
    if listMember(elem, checkLst) then
      num := num + 1;
      if not listMember(elem, dupLst) then
        dupLst := elem::dupLst;
      end if;
    else
      checkLst := elem::checkLst;
    end if;
  end for;
end countDoubleEntriesInLst;

protected function countDoubleEntriesInLstLst "author:hkiel
  get the number of entries in the list of lists which occur multiple times.
  Is there an entry from lstIn found in checkLst, it will be countew as doubled"
  input list<list<Integer>> lstIn;
  output Integer num = 0;
  input output list<Integer> checkLst;
  input output list<Integer> dupLst;
algorithm
  for lst in lstIn loop
    for elem in lst loop
      if listMember(elem, checkLst) then
        num := num + 1;
        if not listMember(elem, dupLst) then
          dupLst := elem::dupLst;
        end if;
      else
        checkLst := elem::checkLst;
      end if;
    end for;
  end for;
end countDoubleEntriesInLstLst;

protected function doubleEntriesInLst "author:Waurich TUD 2014-01
  get the entries in the list which occur multiple times.
  Is there an entry from lstIn found in checkLst, it will be output as doubled"
  input list<Integer> lstIn;
  output list<Integer> doubleLst = {};
protected
  list<Integer> checkLst = {};
algorithm
  for i in lstIn loop
    if listMember(i, checkLst) then
      doubleLst := i::doubleLst;
    else
      checkLst := i::checkLst;
    end if;
  end for;
end doubleEntriesInLst;

protected function getPathTillNextCrossEq "author:Waurich TUD 2013-12
  collects the paths from the given crossEq to the next."
  input list<Integer> checkEqCrossNodes; //these will be traversed
  input BackendDAE.AdjacencyMatrix mIn;
  input BackendDAE.AdjacencyMatrixT mTIn;
  input list<Integer> allEqCrossNodes;
  input list<list<Integer>> unfinPathsIn;
  input list<list<Integer>> eqPathsIn;
  output list<list<Integer>> eqPathsOut = eqPathsIn;
protected
  Integer crossEq, lastEq, prevEq;
  list<Integer> adjVars, nextEqs, endEqs, unfinEqs, crossNodes = checkEqCrossNodes, pathStart;
  list<list<Integer>> paths, adjEqs, unfinPaths = unfinPathsIn;
algorithm
  while true loop
    if not listEmpty(unfinPaths) then
      pathStart::unfinPaths := unfinPaths;
      lastEq := listHead(pathStart);
      prevEq := List.second(pathStart);
      adjVars := arrayGet(mIn,lastEq);
      adjEqs := List.map1(adjVars,Array.getIndexFirst,mTIn);
      adjEqs := list(List.deleteMemberOnTrue(lastEq, eq, intEq) for eq in adjEqs); // REMARK: this works only if there are no varCrossNodes
      adjEqs := List.filterOnFalse(adjEqs,listEmpty);
      nextEqs := List.map(adjEqs,listHead);
      (nextEqs,_) := List.deleteMemberOnTrue(prevEq,nextEqs,intEq); //do not take the path back to the previous node
      (endEqs,unfinEqs,_) := List.intersection1OnTrue(nextEqs,allEqCrossNodes,intEq);
      paths := List.map1(endEqs,cons1,pathStart); //TODO: replace this stupid cons1
      eqPathsOut := listAppend(paths,eqPathsOut) annotation(__OpenModelica_DisableListAppendWarning=true);
      paths := List.map1(unfinEqs,cons1,pathStart);
      unfinPaths := listAppend(paths,unfinPaths) annotation(__OpenModelica_DisableListAppendWarning=true);
    elseif not listEmpty(crossNodes) then
      crossEq::crossNodes := crossNodes;
      // check the next eqNode of the crossEq whether the paths is finished here or the path goes on to another crossEq
      adjVars := arrayGet(mIn,crossEq);
      adjEqs := List.map1(adjVars,Array.getIndexFirst,mTIn);
      adjEqs := list(List.deleteMemberOnTrue(crossEq, eq, intEq) for eq in adjEqs); // REMARK: this works only if there are no varCrossNodes
      adjEqs := List.filterOnFalse(adjEqs,listEmpty);
      nextEqs := List.flatten(adjEqs);
      (endEqs,unfinEqs,_) := List.intersection1OnTrue(nextEqs,allEqCrossNodes,intEq);
      paths := List.map1(endEqs,cons1,{crossEq}); //TODO: replace this stupid cons1
      eqPathsOut := listAppend(paths,eqPathsOut) annotation(__OpenModelica_DisableListAppendWarning=true);
      paths := List.map1(unfinEqs,cons1,{crossEq});
      unfinPaths := listAppend(paths,unfinPaths) annotation(__OpenModelica_DisableListAppendWarning=true);
    else
      return;
    end if;
  end while;
end getPathTillNextCrossEq;

protected function cons1
  input Integer elem;
  input list<Integer> lst;
  output list<Integer> outLst;
algorithm
  outLst := elem::lst;
end cons1;

protected function replaceContractedNodes "replaces the replNodes in the pathIn with the nodeIn"
  input list<Integer> pathIn;
  input Integer nodeIn;
  input list<Integer> replNodes;
  output list<Integer> pathOut;
algorithm
  pathOut := List.map2(pathIn,replaceContractedNodes2,nodeIn,replNodes);
end replaceContractedNodes;

protected function replaceContractedNodes2 "replaces the replNodes in the pathIn with the nodeIn"
  input Integer entryIn;
  input Integer nodeIn;
  input list<Integer> replNodes;
  output Integer entryOut;
protected
  Boolean repl;
algorithm
  repl := List.isMemberOnTrue(entryIn,replNodes,intEq);
  entryOut := if repl then nodeIn else entryIn;
end replaceContractedNodes2;

protected function priorizeEqsWithVarCrosses "author:Waurich TUD 2014-02
  the equations with the least number of varCrossNodes are the best."
  input list<Integer> eqsIn;
  input BackendDAE.AdjacencyMatrix mIn;
  input list<Integer> varCrossLst;
  output list<Integer> eqsOut;
protected
  array<list<Integer>> priorities; //[0]eqs with no adjVarCross, [1] eqs with one adjVarCross, [2]rest
algorithm
  priorities := arrayCreate(3,{});
  for eq in eqsIn loop
    priorizeEqsWithVarCrosses2(eq, mIn, varCrossLst, priorities);
  end for;
  eqsOut := List.flatten(arrayList(priorities));
end priorizeEqsWithVarCrosses;

protected function priorizeEqsWithVarCrosses2
  input Integer eq;
  input BackendDAE.AdjacencyMatrix mIn;
  input list<Integer> varCrossLst;
  input array<list<Integer>> priorities;
protected
  list<Integer> eqVars,crossVars;
algorithm
  eqVars := arrayGet(mIn,eq);
  crossVars := List.intersectionOnTrue(eqVars,varCrossLst,intEq);
  if listEmpty(crossVars) then
    arrayGetAppendLst(1,{eq},priorities);
  elseif List.hasOneElement(crossVars) then
    arrayGetAppendLst(2,{eq},priorities);
  else
    arrayGetAppendLst(3,{eq},priorities);
  end if;
end priorizeEqsWithVarCrosses2;

protected function evaluateLoop
  input list<Integer> loopIn;
  input tuple<BackendDAE.AdjacencyMatrix,BackendDAE.AdjacencyMatrixT,list<Integer>> tplIn;
  output Boolean resolve = true;
protected
  Boolean r1,r2;
  Integer numInLoop,numOutLoop;
  list<Integer> eqCrossLst,chk={},dup={};
  list<list<Integer>> eqVars;
  BackendDAE.AdjacencyMatrix m;
algorithm
  if not intEq(Flags.getConfigInt(Flags.RESHUFFLE),3) then
    (m,_,eqCrossLst) := tplIn;
    eqVars := List.map1(loopIn,Array.getIndexFirst,m);

    // check if its worth to resolve the loop. Therefore compare the amount of vars in and outside the loop
    (numInLoop, chk, dup) := countDoubleEntriesInLstLst(eqVars, chk, dup);
    numOutLoop := listLength(chk)-listLength(dup);
    r1 := intGe(numInLoop,numOutLoop-1) and intLe(numInLoop,6);
    r2 := intGe(numInLoop,numOutLoop-2);
    r1 := if intEq(Flags.getConfigInt(Flags.RESHUFFLE),1) then r1 else false;
    resolve := if intEq(Flags.getConfigInt(Flags.RESHUFFLE),2) then r2 else r1;
  end if;
end evaluateLoop;

protected uniontype TripleLoopInfo
  record TRIPLE_LOOP_INFO
    BackendDAE.AdjacencyMatrix m;
    list<Integer> mapIndices;
    BackendDAE.AdjacencyMatrix map;
    array<Integer> count "occurrences of each variable in the merged nodes' rows";
    Integer entries, distinct, singles "of those rows";
  end TRIPLE_LOOP_INFO;
end TripleLoopInfo;

protected function tripleLoopInfo
  "Every triple loop is evaluated together with the rows of all merged nodes,
   so those are counted once."
  input BackendDAE.AdjacencyMatrix m;
  input Integer numVars;
  input list<Integer> mapIndices;
  input BackendDAE.AdjacencyMatrix map;
  output TripleLoopInfo info;
protected
  array<Integer> count = arrayCreate(numVars, 0);
  Integer entries = 0, distinct = 0, singles = 0;
algorithm
  for i in mapIndices loop
    for j in arrayGet(map,i) loop
      (entries, distinct, singles) := countRow(arrayGet(m,j), count, entries, distinct, singles, 1);
    end for;
  end for;
  info := TRIPLE_LOOP_INFO(m, mapIndices, map, count, entries, distinct, singles);
end tripleLoopInfo;

protected function countRow
  input list<Integer> row;
  input array<Integer> count;
  input output Integer entries, distinct, singles;
  input Integer delta "1 to add the row, -1 to remove it again";
protected
  Integer c;
algorithm
  for v in row loop
    c := count[v] + delta;
    arrayUpdate(count, v, c);
    entries := entries + delta;
    if delta > 0 then
      if c == 1 then
        distinct := distinct + 1;
        singles := singles + 1;
      elseif c == 2 then
        singles := singles - 1;
      end if;
    else
      if c == 0 then
        distinct := distinct - 1;
        singles := singles - 1;
      elseif c == 1 then
        singles := singles + 1;
      end if;
    end if;
  end for;
end countRow;

protected function evaluateTripleLoop
  "author:kabdelhak FHB 2019-07
  Special case for loops containing three eqCrossNodes"
  input list<Integer> loopIn;
  input TripleLoopInfo info;
  output Boolean resolve = true;
protected
  Boolean r1,r2;
  Integer entries, distinct, singles, numInLoop, numOutLoop;
algorithm
  if not intEq(Flags.getConfigInt(Flags.RESHUFFLE),3) then
    (entries, distinct, singles) := (info.entries, info.distinct, info.singles);
    for j in loopIn loop
      (entries, distinct, singles) := countRow(arrayGet(info.m,j), info.count, entries, distinct, singles, 1);
    end for;
    for j in loopIn loop
      countRow(arrayGet(info.m,j), info.count, 0, 0, 0, -1);
    end for;
    numInLoop := entries - distinct;
    numOutLoop := singles;

    // check if its worth to resolve the loop. Therefore compare the amount of vars in and outside the loop
    r1 := intGe(numInLoop,numOutLoop-1) and intLe(numInLoop,10);
    r2 := intGe(numInLoop,numOutLoop-2);
    r1 := if intEq(Flags.getConfigInt(Flags.RESHUFFLE),1) then r1 else false;
    resolve := if intEq(Flags.getConfigInt(Flags.RESHUFFLE),2) then r2 else r1;
  end if;
end evaluateTripleLoop;

protected function updateTripleLoop
  "author:kabdelhak FHB 2019-07
  Update function for special case including for loops containing three eqCrossNodes"
  input output list<Integer> loopFull;
  input TripleLoopInfo info;
algorithm
  for i in info.mapIndices loop
    loopFull := listAppend(arrayGet(info.map,i),loopFull);
  end for;
end updateTripleLoop;

protected function sumUp2Equations "author:Waurich TUD 2013-12
  sums up or subtracts 2 equations, depending on the boolean (true=+, false =-)"
  input Boolean sumUp;
  input BackendDAE.Equation eq1;
  input BackendDAE.Equation eq2;
  output BackendDAE.Equation eqOut;
protected
  DAE.Exp exp1, exp2, exp3, exp4;
algorithm
  BackendDAE.EQUATION(exp=exp1, scalar=exp2) := eq1;
  BackendDAE.EQUATION(exp=exp3, scalar=exp4) := eq2;
  exp1 := sumUp2Expressions(sumUp, exp1, exp3);
  exp2 := sumUp2Expressions(sumUp, exp2, exp4);
  exp2 := sumUp2Expressions(false, exp2, exp1);
  (exp2, _) := ExpressionSimplify.simplify(exp2);
  exp1 := Expression.createZeroExpression(Expression.typeof(exp2));
  eqOut := BackendDAE.EQUATION(exp1, exp2, DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_UNKNOWN);
  eqOut := simplifyZeroAssignment(eqOut);
end sumUp2Equations;

protected function simplifyZeroAssignment
  input BackendDAE.Equation eIn;
  output BackendDAE.Equation eOut;
algorithm
  eOut := match eIn
    local
      DAE.Exp e;
      DAE.ElementSource source;
      BackendDAE.EquationAttributes attr;
  case BackendDAE.EQUATION(exp = DAE.RCONST(0.0), scalar = DAE.BINARY(exp1 = DAE.RCONST(_), operator = DAE.MUL(), exp2 = e as DAE.CREF()), source=source, attr=attr)
    then BackendDAE.EQUATION(DAE.RCONST(0.0),e,source, attr);
  case BackendDAE.EQUATION(scalar = DAE.RCONST(0.0), exp = DAE.BINARY(exp1 = DAE.RCONST(_), operator = DAE.MUL(), exp2 = e as DAE.CREF()), source=source, attr=attr)
    then BackendDAE.EQUATION(DAE.RCONST(0.0),e,source, attr);
  else
    then eIn;
  end match;
end simplifyZeroAssignment;

protected function CRefIsPosOnRHS "author:Waurich TUD 2013-12
  checks if the given cref occurs with a positiv algebraic sign on the right
  hand side of the equation. if its on the left hand side the algebraic sign
  has to be negated."
  input DAE.ComponentRef crefIn;
  input BackendDAE.Equation eqIn;
  output Boolean isPos;
algorithm
  isPos := matchcontinue eqIn
    local
      Boolean exists1, sign1, sign2;
      DAE.Exp e1, e2;

  case BackendDAE.EQUATION(exp=e1, scalar=e2) algorithm
    (exists1, sign1) := expIsCref(e1, crefIn);
    (_, sign2) := expIsCref(e2, crefIn);
    sign1 := if exists1 then not sign1 else sign2;
  then sign1;

  else algorithm
    print("add a case to CRefIsPosOnRHS"+BackendDump.equationString(eqIn)+"\n");
    then fail();
  end matchcontinue;
end CRefIsPosOnRHS;

protected function expIsCref "author: Waurich TUD 2013-12
  checks if the cref is in the exp.
  if it occurs with a plus sign then true if its with a minus sign then false."
  input DAE.Exp expIn;
  input DAE.ComponentRef crefIn;
  output Boolean isInExp;
  output Boolean algSign;
algorithm
  (isInExp,algSign) := match expIn
  local
    Real r;
    Boolean sameCref,sign, sign1, sign2, exists, exists1, exists2;
    DAE.ComponentRef cref;
    DAE.Exp exp1, exp2;
  case DAE.CREF(componentRef=cref)
    algorithm
      // just a cref
      sameCref := ComponentReferenceBasics.crefEqualNoStringCompare(crefIn,cref);
    then
      (sameCref,true);
  case DAE.BINARY(exp1=exp1, operator = DAE.SUB(), exp2=exp2)
    algorithm
      //exp1-exp2
      (exists1,sign1) := expIsCref(exp1,crefIn);
      (exists2,sign2) := expIsCref(exp2,crefIn);
      sign2 := boolNot(sign2);
      exists := boolOr(exists1,exists2);
      sign := exists1 and sign1;
      sign := if exists2 then sign2 else sign;
    then
      (exists,sign);
  case DAE.BINARY(exp1=exp1, operator = DAE.ADD(), exp2=exp2)
    algorithm
      //exp1+exp2
      (exists1,sign1) := expIsCref(exp1,crefIn);
      (exists2,sign2) := expIsCref(exp2,crefIn);
      exists := boolOr(exists1,exists2);
      sign := exists1 and sign1;
      sign := if exists2 then sign2 else sign;
    then
      (exists,sign);
  case DAE.BINARY(exp1=exp1 as DAE.CREF(), operator = DAE.MUL(), exp2=DAE.RCONST(r))
    algorithm
      //exp1*rconst
      (exists,_) := expIsCref(exp1,crefIn);
      sign := r > 0;
    then
      (exists,sign);
  case DAE.BINARY(exp1=exp1 as DAE.RCONST(r), operator = DAE.MUL(), exp2=DAE.CREF())
    algorithm
      //rconst*exp2
      (exists,_) := expIsCref(exp1,crefIn);
      sign := r > 0;
    then
      (exists,sign);
  case DAE.UNARY(operator=DAE.UMINUS(),exp=exp1)
    algorithm
      // -(exp)
      (exists,sign) := expIsCref(exp1,crefIn);
      sign := boolNot(sign);
    then
      (exists,sign);
  case DAE.RCONST()
    algorithm
      // constant
    then
      (false,false);
  case DAE.ICONST()
    algorithm
      // constant
    then
      (false,false);
  else
    algorithm
      print("add a case to expIsCref:"+ExpressionBasics.printExpStr(expIn)+"\n");
    then
      (false,false);
  end match;
end expIsCref;

protected function listLengthIs
  input list<Integer> lst;
  input Integer value;
  output Boolean bOut;
algorithm
  bOut := intEq(listLength(lst),value);
end listLengthIs;

public function partitionBipartiteGraph "author: Waurich TUD 2013-12
  checks if there are independent subgraphs in the BIPARTITE graph. the given
  indeces refer to the equation indeces (rows in the adjacencyMatrix)."
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrixT mT;
  output list<list<Integer>> partitions;
protected
  Integer numEqs, numVars;
  array<Integer> markEqs, markVars;
algorithm
  numEqs := arrayLength(m);
  numVars := arrayLength(mT);

  if numEqs == 0 or numVars == 0 then
    partitions := {{}};
  else
    markEqs := arrayCreate(numEqs,-1);
    markVars := arrayCreate(numVars,-1);
    (_,partitions) := colorNodePartitions(m,mT,{1},markEqs,markVars,1,{});
  end if;
end partitionBipartiteGraph;

protected function colorNodePartitions "author:Waurich TUD 2013-12
  helper for partitionsGraph1. Traverse the graph in a BFS manner.
  mark all visited nodes, gather partitions, color mark-arrays"
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrixT mT;
  input list<Integer> checkNextIn;
  input array<Integer> markEqs;
  input array<Integer> markVars;
  input Integer currNumberIn;
  input list<list<Integer>> partitionsIn;
  input Integer nextIndex = 1;
  output Integer currNumberOut;
  output list<list<Integer>> partitionsOut;
protected
  Integer eq, next_index;
  list<Integer> rest, vars, eqs, part;
  list<list<Integer>> restPart, partitions;
algorithm
  (currNumberOut,partitionsOut) := match checkNextIn
    //found no unassigned eqnode
    case {0}
      then (currNumberIn - 1, partitionsIn);

    case eq::rest
      algorithm
        //check unassigned node
        if arrayGetIsNotPositive(eq,markEqs) then
          //mark this eq and add to partition
          arrayUpdate(markEqs, eq, currNumberIn);
          if listEmpty(partitionsIn) then
            partitions := {{eq}};
          else
            part::restPart := partitionsIn;
            part := eq::part;
            partitions := part::restPart;
          end if;

          // get adjacent equation nodes
          vars := arrayGet(m,eq);
          true := not listEmpty(vars);

          //all vars that havent been traversed
          vars := List.filter1OnTrue(vars,arrayGetIsNotPositive,markVars);
          List.map2_0(vars,Array.updateIndexFirst,currNumberIn,markVars);

          //all eqs that havent been traversed
          eqs := List.fold1(vars,getArrayEntryAndAppend,mT,{});
          eqs := List.filter1OnTrue(eqs,arrayGetIsNegative,markEqs); // all new equations which havent been queued
          List.map2_0(eqs,Array.updateIndexFirst,0,markEqs);

          // check them later
          rest := listAppend(rest,eqs) annotation(__OpenModelica_DisableListAppendWarning=true);
        else
          //the node has been investigated already
          partitions := partitionsIn;
        end if;
      then
        colorNodePartitions(m,mT,rest,markEqs,markVars,currNumberIn,partitions,nextIndex);

    case {}
      algorithm
        //nothing left in this partition
        eq := 0;
        next_index := nextIndex;

        // Search for the next unmarked equation, starting from the next unsearched index.
        for i in nextIndex:arrayLength(markEqs) loop
          if markEqs[i] == -1 then
            eq := i;
            next_index := i + 1;
            break;
          end if;
        end for;
      then
        colorNodePartitions(m,mT,{eq},markEqs,markVars,currNumberIn+1,{}::partitionsIn, next_index);

  end match;
end colorNodePartitions;

protected function arrayGetIsNotPositive" outputs true if the indexed entry is not zero."
  input Integer idx;
  input array<Integer> arrayIn;
  output Boolean isNonZero;
algorithm
  isNonZero := arrayGet(arrayIn,idx) <= 0;
end arrayGetIsNotPositive;

protected function arrayGetIsNegative" outputs true if the indexed entry is negative."
  input Integer idx;
  input array<Integer> arrayIn;
  output Boolean isNonZero;
algorithm
  isNonZero := arrayGet(arrayIn,idx) < 0;
end arrayGetIsNegative;

protected function getArrayEntryAndAppend
  input Integer entry;
  input BackendDAE.AdjacencyMatrixT m;
  input list<Integer> lstIn;
  output list<Integer> lstOut;
protected
  list<Integer> lst;
algorithm
  lst := arrayGet(m,entry);
  lstOut := listAppend(lst,lstIn);
end getArrayEntryAndAppend;

protected function gatherCrossNodes "author: Waurich TUD 2014-02
  checks if the indexed node has more than 2 neighbours (its a crossroad)."
  input Integer idx;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrix mT;
  input list<Integer> lstIn;
  output list<Integer> lstOut;
protected
  Boolean isCross;
  Integer num;
  list<Integer> row;
algorithm
  // the node has more than 2 edges, it might be a crossnode
  row := arrayGet(m,idx);
  num := listLength(row);
  isCross := intGt(num,2);
  lstOut := if isCross then idx::lstIn else lstIn;
end gatherCrossNodes;

protected function isAddOrSubExp
  input DAE.Exp inExp;
  input tuple<Boolean,BackendDAE.Variables> inTuple;
  output DAE.Exp outExp;
  output tuple<Boolean,BackendDAE.Variables> outTuple;
algorithm
  (outExp,outTuple) := match(inExp,inTuple)
    local
      Boolean b;
      BackendDAE.Variables vars;
      DAE.Exp exp,exp1,exp2;
      DAE.ComponentRef cref;
    case (DAE.CREF(componentRef=cref),(true,vars))
      algorithm
        //x, but reject array elements with non-constant indices since
        //resolveLoops cannot map them to a single scalar variable
        b := Expression.subscriptConstants(ComponentReferenceBasics.crefSubs(cref));
      then (inExp,(b,vars));

    case (DAE.UNARY(exp=exp1),(true,vars))
      algorithm
        // (-x)
        (_,(b,_)) := isAddOrSubExp(exp1,(true,vars));
      then (inExp,(b,vars));

    case (DAE.RCONST(),(true,vars))  // maybe we have to remove this, because this is just for kirchhoffs current law
      algorithm
        //const.
      then (inExp,(true,vars));

    case (DAE.BINARY(exp1 = exp1,operator = DAE.ADD(),exp2 = exp2),(true,vars))
      algorithm
        //x + y
        (_,(b,_)) := isAddOrSubExp(exp1,(true,vars));
        (_,(b,_)) := isAddOrSubExp(exp2,(b,vars));
      then (inExp,(b,vars));

    case (DAE.BINARY(exp1=exp1,operator = DAE.SUB(),exp2=exp2),(true,vars))
      algorithm
        //x - y
        (_,(b,_)) := isAddOrSubExp(exp1,(true,vars));
        (_,(b,_)) := isAddOrSubExp(exp2,(b,vars));
      then (inExp,(b,vars));

    case (DAE.BINARY(exp1=DAE.CREF(componentRef=cref),operator = DAE.MUL(),exp2=exp2),(true,vars))
      algorithm
        //state*const. is allowed
        b := BackendVariable.isState(cref, vars) and Expression.isConst(exp2);
      then (inExp,(b,vars));

    case (DAE.BINARY(exp1 = exp1,operator = DAE.MUL(),exp2=DAE.CREF(componentRef=cref)),(true,vars))
      algorithm
        //const*state. is allowed
        b := Expression.isConst(exp1) and BackendVariable.isState(cref, vars);
      then (inExp,(b,vars));
    else
    algorithm
      then
      (inExp,(false,Util.tuple22(inTuple)));
  end match;
end isAddOrSubExp;

protected function sumUp2Expressions "author:Waurich TUD 2013-12
  sums up or subtracts 2 expressions, depending on the boolen (true=+, false =-)"
  input Boolean sumUp;
  input DAE.Exp exp1;
  input DAE.Exp exp2;
  output DAE.Exp expOut;
protected
  DAE.Operator op;
  DAE.Type ty;
algorithm
  ty := DAE.T_REAL_DEFAULT;
  op := if sumUp then DAE.ADD(ty) else DAE.SUB(ty);
  expOut := DAE.BINARY(exp1,op,exp2);
  (expOut,_) := ExpressionSimplify.simplify(expOut);
end sumUp2Expressions;

protected function intLstIsEqual
  input list<Integer> lst1;
  input list<Integer> lst2;
  output Boolean bOut;
algorithm
  bOut := List.isEqualOnTrue(lst1,lst2,intEq);
end intLstIsEqual;

protected function sortPathsAsChain "author: Waurich TUD 2014-01
  sorts the paths, so that the endNode of the next Path is an endNode of one of
  all already sorted path.
  the contractedNodes represent the endNodes of the already sorted path"
  input list<list<Integer>> pathsIn;
  output list<list<Integer>> pathsOut;
algorithm
  pathsOut := matchcontinue pathsIn
    local
      list<list<Integer>> pathLst;
    case {}
      then
       {};
    case _
      algorithm
        pathLst := sortPathsAsChain1(pathsIn,0,0,{});
      then
        pathLst;
    else
      algorithm
      then
        pathsIn;
  end matchcontinue;
end sortPathsAsChain;

protected function sortPathsAsChain1 "author: Waurich TUD 2014-01
  sorts the paths, so that the endNode of the next Path is an endNode of one of
  all already sorted path.
  the contractedNodes represent the endNodes of the already sorted path"
  input list<list<Integer>> pathsIn;
  input Integer firstNode;
  input Integer lastNode;
  input list<list<Integer>> sortedPathsIn;
  output list<list<Integer>> sortedPathsOut;
algorithm
  sortedPathsOut := matchcontinue(pathsIn,firstNode,lastNode,sortedPathsIn)
    local
      Integer startNode,endNode;
      list<Integer> path;
      list<list<Integer>> rest, paths1, paths2, allPaths, sortedPaths;
    case({},_,_,_)
      algorithm
      then
        sortedPathsIn;
    case(_,-1,-1,_)
      algorithm
      then
        sortedPathsIn;
    case(path::rest,_,_,{})
      algorithm
        // the first node
        startNode := listHead(path);
        endNode := List.last(path);
        sortedPaths := sortPathsAsChain1(rest,startNode,endNode,{path});
      then
        sortedPaths;
    case(_,_,_,_)
      algorithm
        // check if theres a path that continues the endNode
        paths1 := List.filter1OnTrue(pathsIn, firstInListIsEqual, lastNode);
        paths2 := List.filter1OnTrue(pathsIn, lastInListIsEqual, lastNode);
        allPaths := listAppend(paths1,paths2);
        false := listEmpty(allPaths);
        path := listHead(allPaths);
        endNode := if not listEmpty(allPaths) then List.last(path) else -1;
        endNode := if not listEmpty(paths2) then listHead(path) else -1;
        rest := List.deleteMemberOnTrue(path,pathsIn,function List.isEqualOnTrue(inCompFunc = intEq));
        sortedPaths := listAppend(sortedPathsIn,{path});
        sortedPaths := sortPathsAsChain1(rest,firstNode,endNode,sortedPaths);

      then
        sortedPaths;
    case(_,_,_,_)
      algorithm
        // check if theres a path that continues the startNode
        paths1 := List.filter1OnTrue(pathsIn, firstInListIsEqual, firstNode);
        paths2 := List.filter1OnTrue(pathsIn, lastInListIsEqual, firstNode);
        allPaths := listAppend(paths1,paths2);
        false := listEmpty(allPaths);
        path := listHead(allPaths);
        startNode := if not listEmpty(allPaths) then List.last(path) else -1;
        startNode := if not listEmpty(paths2) then listHead(path) else -1;
        rest := List.deleteMemberOnTrue(path,pathsIn,function List.isEqualOnTrue(inCompFunc = intEq));
        sortedPaths := path::sortedPathsIn;
        sortedPaths := sortPathsAsChain1(rest,startNode,lastNode,sortedPaths);
      then
        sortedPaths;
    else
      algorithm// TODO: this case just put another, unconnectable path to the front of the list.
              //this path is currently only appendable through the startNode but it has to be also appendable throught the endNode.
              //this might have no effect because in those partitions is either one long path or none.
        path::rest := pathsIn;
        sortedPaths := path::sortedPathsIn;
        startNode := listHead(path);
        sortedPaths := sortPathsAsChain1(rest,startNode,lastNode,sortedPaths);
        then
          sortedPaths;
  end matchcontinue;
end sortPathsAsChain1;

protected function firstInListIsEqual "author:Waurich TUD 2014-01
  checks if the first element in a list is equal to the given value"
  input list<Integer> lstIn;
  input Integer value;
  output Boolean isEq;
protected
  Integer first;
algorithm
  first := listHead(lstIn);
  isEq := intEq(first,value);
end firstInListIsEqual;

protected function lastInListIsEqual "author:Waurich TUD 2014-01
  checks if the last element in a list is equal to the given value"
  input list<Integer> lstIn;
  input Integer value;
  output Boolean isEq;
protected
  Integer last;
algorithm
  last := List.last(lstIn);
  isEq := intEq(last,value);
end lastInListIsEqual;

protected function connect2PathsToLoops "author:Waurich TUD 2014-01
  connects 2 paths to a closed loop"
  input list<list<Integer>> pathsIn;
  input list<list<Integer>> loopsIn;  //empty input
  input list<list<Integer>> restPathsIn;  // empt input
  output list<list<Integer>> pathsOut = loopsIn;
  output list<list<Integer>> restPathsOut = restPathsIn;
protected
  Boolean closedALoop;
  Integer startNode, endNode;
  list<Integer> path;
  list<list<Integer>> rest = pathsIn, endPaths, startPaths, newLoops;
algorithm
  if listEmpty(pathsIn) then
    pathsOut := {};
    restPathsOut := {};
    return;
  end if;

  while not listEmpty(rest) loop
    path::rest := rest;
    startNode := listHead(path);
    endNode := List.last(path);

    if intEq(startNode,endNode) then
      // the loop closes itself
      pathsOut := path::pathsOut;
    elseif listEmpty(rest) then
      restPathsOut := path::restPathsOut;
    else
      // check if there is another path that closes the Loop. if not: put the path to the restPaths
      startPaths := List.filter1OnTrue(rest,firstInListIsEqual,startNode);
      startPaths := List.filter1OnTrue(startPaths,lastInListIsEqual,endNode);
      endPaths := List.filter1OnTrue(rest,firstInListIsEqual,endNode);
      endPaths := List.filter1OnTrue(endPaths,lastInListIsEqual,startNode);
      endPaths := listAppend(startPaths,endPaths);
      closedALoop := not listEmpty(endPaths);
      newLoops := if closedALoop then connectPaths(path,endPaths) else {};
      if not closedALoop then
        restPathsOut := path::restPathsOut;
      end if;
      pathsOut := listAppend(newLoops,pathsOut);
    end if;
  end while;
end connect2PathsToLoops;

protected function connectPaths "author:Waurich TUD 2014-02
  connects a given paths with the closing paths i.e. delete the first and last
  node of the path and append it to the given paths"
  input list<Integer> pathIn;
  input list<list<Integer>> closingPaths;
  output list<list<Integer>> loopsOut;
protected
  list<Integer> path;
algorithm
  _::path := pathIn;
  path := List.stripLast(path);
  loopsOut := List.map1(closingPaths,listAppend,path);
end connectPaths;


//____________________________________________________
//reshuffle systems of equations, not yet finished
//____________________________________________________

public function reshuffling_post
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  BackendDAE.EqSystems eqSystems;
algorithm
  if Flags.isSet(Flags.RESHUFFLE_POST) then
    //print("RESHUFFLING\n");
    //BackendDump.dumpBackendDAE(inDAE,"INDAE");
    eqSystems := List.map1(inDAE.eqs,reshuffling_post0, inDAE.shared);
    outDAE := BackendDAE.DAE(eqSystems, inDAE.shared);
    //BackendDump.dumpBackendDAE(outDAE,"OUTDAE");
  else
    outDAE := inDAE;
  end if;
end reshuffling_post;

protected function reshuffling_post0 "author: waurich TUD 2014-09"
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared shared;
  output BackendDAE.EqSystem osyst;
protected
  BackendDAE.StrongComponents comps;
algorithm
  BackendDAE.EQSYSTEM(matching=BackendDAE.MATCHING(comps=comps)):=isyst;
  osyst := List.fold1(comps,reshuffling_post1,shared,isyst);
end reshuffling_post0;

protected function reshuffling_post1
  input BackendDAE.StrongComponent compIn;
  input BackendDAE.Shared shared;
  input BackendDAE.EqSystem systIn;
  output BackendDAE.EqSystem systOut;
algorithm
  systOut := matchcontinue compIn
    local
      list<Integer> vIdcs,eqIdcs;
      BackendDAE.EqSystem eqSys;
      BackendDAE.JacobianType jacType;
      Option<list<tuple<Integer, Integer, BackendDAE.Equation>>> ojac;
    case BackendDAE.EQUATIONSYSTEM(eqns=eqIdcs, vars=vIdcs, jac=BackendDAE.FULL_JACOBIAN(ojac), jacType=jacType as BackendDAE.JAC_LINEAR())
      algorithm
        (eqSys,_) := reshuffling_post2(eqIdcs, vIdcs, systIn, shared,  ojac, jacType);
      then eqSys;
    else
      then systIn;
  end matchcontinue;
end reshuffling_post1;

protected function reshuffling_post2 ""
  input list<Integer> eqIdcs;
  input list<Integer> varIdcs;
  input BackendDAE.EqSystem dae;
  input BackendDAE.Shared shared;
  input Option<list<tuple<Integer, Integer, BackendDAE.Equation>>> ojac;
  input BackendDAE.JacobianType jacType;
  output BackendDAE.EqSystem daeOut;
  output Boolean outRunMatching;
protected
  Integer size;
  list<list<Integer>> resEqs;
  array<Integer> ass1, ass2, ass1Sys, ass2Sys;
  list<tuple<Boolean,String>> varAtts,eqAtts;
  BackendDAE.EquationArray eqs,daeEqs;
  BackendDAE.Variables vars, daeVars;
  BackendDAE.EqSystem subSys;
  BackendDAE.AdjacencyMatrixEnhanced me, meT;
  BackendDAE.AdjacencyMatrix m;
  AvlTreePathFunction.Tree funcs;
  list<BackendDAE.Equation> eqLst,eqsInLst;
  list<BackendDAE.Var> varLst;
algorithm
  //prepare everything
  size := listLength(varIdcs);
  BackendDAE.EQSYSTEM(orderedVars=daeVars, orderedEqs=daeEqs, matching=BackendDAE.MATCHING(ass1=ass1Sys,ass2=ass2Sys)) := dae;
  funcs := BackendDAEUtil.getFunctions(shared);
  eqLst := BackendEquation.getList(eqIdcs,daeEqs);
  eqs := BackendEquation.listEquation(eqLst);
  varLst := List.map1r(varIdcs, BackendVariable.getVarAt, daeVars);
  vars := BackendVariable.listVar1(varLst);
  subSys := BackendDAEUtil.createEqSystem(vars, eqs);
  (me,meT,_,_) := BackendDAEUtil.getAdjacencyMatrixEnhancedScalar(subSys,shared,false);
  (_,m,_,_,_) := BackendDAEUtil.getAdjacencyMatrixScalar(subSys,BackendDAE.SOLVABLE(),SOME(BackendDAEUtil.getFunctions(shared)), BackendDAEUtil.isInitializationDAE(shared));
  ass1 := arrayCreate(size,-1);
  ass2 := arrayCreate(size,-1);

  // dump system as graphML
  varAtts := List.threadMap(List.fill(false,listLength(varLst)),List.map(eqIdcs,intString),Util.makeTuple);
  eqAtts := List.threadMap(List.fill(false,listLength(eqLst)),List.map(varIdcs,intString),Util.makeTuple);
  BackendDump.dumpBipartiteGraphStrongComponent2(vars,eqs,m,varAtts,eqAtts,"shuffle_pre");

  //start reshuffling
  resEqs := reshuffling_post3_selectShuffleEqs(me,meT);
  //print("selected equation pairs: "+stringDelimitList(List.map(resEqs,HpcOmTaskGraph.intLstString)," | ")+"\n");

  eqsInLst := reshuffling_post4_resolveAndReplace(resEqs,eqLst,varLst,me,meT);

  // dump system as graphML
  //subSys := BackendDAEUtil.createEqSystem(vars, replEqs);
  //(me2,_,_,_) := BackendDAEUtil.getAdjacencyMatrixEnhancedScalar(subSys,shared,false);
  //BackendDump.dumpBipartiteGraphStrongComponentSolvable(vars,replEqs,me2,varAtts,eqAtts,"shuffle_post");

  // the new eqSystem
  daeEqs := List.threadFold(eqIdcs,eqsInLst,BackendEquation.setAtIndexFirst,daeEqs);
  daeOut := BackendDAEUtil.setEqSystEqs(dae, daeEqs);
  daeOut := BackendDAEUtil.setEqSystMatching(daeOut, BackendDAE.MATCHING(ass1Sys, ass2Sys, {}));

  (daeOut,_,_,_,_) := BackendDAEUtil.getAdjacencyMatrixScalar(daeOut, BackendDAE.NORMAL(), SOME(funcs), BackendDAEUtil.isInitializationDAE(shared));

  outRunMatching := true;
end reshuffling_post2;

protected function reshuffling_post3_selectShuffleEqs
  input BackendDAE.AdjacencyMatrixEnhanced me;
  input BackendDAE.AdjacencyMatrixEnhanced meT;
  output list<list<Integer>> resolveEqs;
algorithm
  resolveEqs := matchcontinue meT
    local
      array<Boolean> bArr;
      list<Integer> suitableEqs;
      list<list<Integer>> eqPairs;
    case _
      algorithm
        bArr := Array.map1(me,chooseEquation,meT);
        (_,suitableEqs) := List.filter1OnTrueSync(arrayList(bArr),boolEq,true,List.intRange(arrayLength(me)));
        //print("suitableEqs: \n"+stringDelimitList(List.map(suitableEqs,intString)," / ")+"\n");
        eqPairs := List.map2(suitableEqs,getEqPairs,me,meT);
        eqPairs := List.filterOnTrue(eqPairs,List.hasSeveralElements);
      then eqPairs;
    else
      algorithm
        print("reshuffling_post3_selectShuffleEqs failed!\n");
     then {};
  end matchcontinue;
end reshuffling_post3_selectShuffleEqs;

protected function reshuffling_post4_resolveAndReplace
  input list<list<Integer>> resolveEqLst;
  input list<BackendDAE.Equation> unassEqsIn;
  input list<BackendDAE.Var> unassVarsIn;
  input BackendDAE.AdjacencyMatrixEnhanced me;
  input BackendDAE.AdjacencyMatrixEnhanced meT;
  output list<BackendDAE.Equation> unassEqsOut;
algorithm
  unassEqsOut := matchcontinue resolveEqLst
    local
      Integer maxNum, replEqIdx;
      list<Integer> numOfAdjVars, resolveEqs;
      list<list<Integer>> rest;
      list<BackendDAE.Equation> unassEqs;
      BackendDAE.Equation resolvedEq;
    case {}
      then unassEqsIn;
    case resolveEqs::rest
      algorithm
        resolvedEq := resolveEquations(NONE(),resolveEqs,me,meT,unassEqsIn,unassVarsIn);
            //BackendDump.dumpEquationList({resolvedEq},"resolvedEq");

        //replace a former equation
        numOfAdjVars := List.map(List.map1(resolveEqs,Array.getIndexFirst,me),listLength);
        maxNum := List.fold(numOfAdjVars,intMax,listHead(numOfAdjVars));
        replEqIdx := listGet(resolveEqs,List.position(maxNum,numOfAdjVars));
            //BackendDump.dumpEquationList(unassEqsIn," not updated unassEqs");
        unassEqs := List.replaceAt(resolvedEq,replEqIdx,unassEqsIn);
        //print("replace equation "+intString(replEqIdx)+"\n");
            //BackendDump.dumpEquationList(unassEqs,"updated unassEqs");
      then reshuffling_post4_resolveAndReplace(rest,unassEqs,unassVarsIn,me,meT);
   else
     algorithm
       print("reshuffling_post4_resolveAndReplace failed!\n");
     then fail();
  end matchcontinue;
end reshuffling_post4_resolveAndReplace;

protected function getEqPairs
  input Integer eq;
  input BackendDAE.AdjacencyMatrixEnhanced me;
  input BackendDAE.AdjacencyMatrixEnhanced meT;
  output list<Integer> lstOut;
protected
  list<Integer> vars,eqs;
algorithm
  vars := List.map(arrayGet(me,eq),Util.tuple31);
          //print("vars: \n"+stringDelimitList(List.map(vars,intString)," / ")+"\n");
  eqs := List.map(List.flatten(List.map1(vars,Array.getIndexFirst,meT)),Util.tuple31);
          //print("eqs: \n"+stringDelimitList(List.map(eqs,intString)," / ")+"\n");
  eqs := getDoublicates(eqs);
          //print("eqs: \n"+stringDelimitList(List.map(eqs,intString)," / ")+"\n");
  lstOut := List.consOnTrue(not listMember(eq, eqs), eq, eqs);
end getEqPairs;

protected function chooseEquation
  input list<BackendDAE.AdjacencyMatrixElementEnhancedEntry> row;
  input BackendDAE.AdjacencyMatrixEnhanced meT;
  output Boolean chooseThis;
protected
  Boolean b1,b2,b3;
  list<Integer> vars,eqs,numEqs;
  list<list<Integer>> eqLst;
algorithm
  vars := List.map(row,Util.tuple31);
  b1 := intEq(listLength(row),2);  // only two variables
  eqLst := List.mapList((List.map1(vars,Array.getIndexFirst,meT)),Util.tuple31);
  numEqs := List.map(eqLst,listLength);
  b3 := List.applyAndFold1(numEqs,boolOr,intEq,2,false);  // at least one adjacent variable hast only 2 adj equations
  eqs := List.flatten(eqLst);
  b2 := intEq(listLength(eqs),listLength(List.unique(eqs))+2);
  b1 := b1 and b2 and b3;
  chooseThis := b1 and List.applyAndFold(row,boolAnd,isSolvable,true);
end chooseEquation;

protected function getDoublicates
  input list<Integer> lstIn;  // only positive Integer
  output list<Integer> lstOut;
protected
  Integer max;
  array<Integer> arr;
algorithm
  max := List.fold(lstIn,intMax,listHead(lstIn));
  arr := arrayCreate(max,-1);
  List.map1_0(lstIn,getDoublicates2,arr);
  (_,lstOut) := List.filter1OnTrueSync(arrayList(arr),intGe,1,List.intRange(arrayLength(arr)));
end getDoublicates;

protected function getDoublicates2
  input Integer idx;
  input array<Integer> arr;
protected
  Integer entry;
algorithm
  entry := arrayGet(arr,idx);
  arrayUpdate(arr,idx,entry+1);
end getDoublicates2;

protected function isSolvable
  input BackendDAE.AdjacencyMatrixElementEnhancedEntry entry;
  output Boolean solvable;
algorithm
  solvable := not Tearing.unsolvable({entry});
end isSolvable;

public function resolveEquations
  input Option<BackendDAE.Equation> eq;
  input list<Integer> loopIn;
  input BackendDAE.AdjacencyMatrixEnhanced me;
  input BackendDAE.AdjacencyMatrixEnhanced meT;
  input list<BackendDAE.Equation> eqsIn;
  input list<BackendDAE.Var> varsIn;
  output BackendDAE.Equation eqOut;
protected
algorithm
  eqOut := matchcontinue(eq, loopIn)
    local
      Integer startEq,nextEq,sharedVar;
      list<Integer> rest,vars1,vars2,numEqs;
      BackendDAE.Equation eq1,eq2;
      BackendDAE.Var var;
      BackendDAE.EquationAttributes attr;
      DAE.Exp lhs1, lhs2, rhs1, rhs2 ,varExp,eqExp;
      DAE.ElementSource source;
    case(SOME(eq1), {})
      algorithm
        // resolved the whole cycle
        then eq1;
    case(NONE(), startEq::rest)
      algorithm
        // start resolving the first 2 equations
        nextEq::rest := rest;
        vars1 := List.map(arrayGet(me,startEq),Util.tuple31);
        vars2 := List.map(arrayGet(me,nextEq),Util.tuple31);
        vars1 := List.intersectionOnTrue(vars1,vars2,intEq);
        numEqs := List.map(List.map1(vars1,Array.getIndexFirst,meT),listLength);
        (_,vars1) := List.filter1OnTrueSync(numEqs,intEq,2,vars1);
        sharedVar := listHead(vars1);
        eq1 := listGet(eqsIn,startEq);
        eq2 := listGet(eqsIn,nextEq);
        var := listGet(varsIn,sharedVar);
        varExp := Expression.crefExp(BackendVariable.varCref(var));
            //BackendDump.dumpEquationList({eq1},"eq1");
            //BackendDump.dumpEquationList({eq2},"eq2");
            //BackendDump.dumpVarList({var},"var");

        BackendDAE.EQUATION(exp=lhs1,scalar=rhs1,source=source,attr=attr) := eq1;
        BackendDAE.EQUATION(exp=lhs2,scalar=rhs2) := eq2;
        (eqExp,_) := ExpressionSolve.solve(lhs1,rhs1,varExp);
          //BackendDump.dumpEquationList({eq1},"solved Eq");

        (lhs2,_) := Expression.replaceExp(lhs2,varExp,eqExp);
        (rhs2,_) := Expression.replaceExp(rhs2,varExp,eqExp);
        (lhs2,_) := ExpressionSimplify.simplify(lhs2);
        (rhs2,_) := ExpressionSimplify.simplify(rhs2);
          eq2 := BackendDAE.EQUATION(lhs2,rhs2,source,attr);
          //BackendDump.dumpEquationList({eq2},"resolved Eq");
     then resolveEquations(SOME(eq2),rest,me,meT,eqsIn,varsIn);
    else
      algorithm
      print("resolveEquations failed!\n");
    then fail();
  end matchcontinue;
end resolveEquations;

// =============================================================================
// section for postOptModule >solveLinearSystem<<
//
// solve linear system of equations (A x = b)
// =============================================================================

public function solveLinearSystem
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  Integer maxSize =  Flags.getConfigInt(Flags.MAX_SIZE_FOR_SOLVE_LINIEAR_SYSTEM);
  Boolean b = 1 < maxSize;
algorithm
  if b then
    (outDAE,_) := BackendDAEUtil.mapEqSystemAndFold(inDAE, solveLinearSystem0, (false,1,maxSize));
  else
    outDAE := inDAE;
  end if;
end solveLinearSystem;

protected function solveLinearSystem0
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared inShared;
  input tuple<Boolean,Integer,Integer> inTpl;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared outShared;
  output tuple<Boolean,Integer,Integer> outTpl;
protected
  BackendDAE.StrongComponents comps;
algorithm
  BackendDAE.EQSYSTEM(matching=BackendDAE.MATCHING(comps=comps)) := isyst;
  (osyst, outShared, outTpl) := solveLinearSystem1(isyst, inShared, comps, inTpl);
end solveLinearSystem0;

protected function solveLinearSystem1
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared ishared;
  input BackendDAE.StrongComponents inComps;
  input tuple<Boolean,Integer,Integer> inTpl;
  output BackendDAE.EqSystem osyst = isyst;
  output BackendDAE.Shared oshared = ishared;
  output tuple<Boolean,Integer,Integer> outTpl;
protected
  Boolean b;
  Boolean runMatching;
  list<Integer> ii = {};
  Integer offset, maxSize;
algorithm
  (runMatching, offset, maxSize) := inTpl;
  for comp in inComps loop
     (osyst,oshared,b,ii,offset) := solveLinearSystem2(osyst,oshared,comp,ii, offset, maxSize);
     runMatching := runMatching or b;
  end for;
  outTpl := (runMatching, offset,maxSize);

  if runMatching then
  osyst := match osyst
    local
      BackendDAE.Variables vars;
      BackendDAE.EquationArray eqns;
      BackendDAE.EqSystem syst;
    case syst as BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqns)
      algorithm
        // remove empty entries from vars/eqns
        eqns := List.fold(ii,BackendEquation.delete,eqns);
        syst.orderedVars := BackendVariable.listVar1(BackendVariable.varList(vars));
        syst.orderedEqs := BackendEquation.listEquation(BackendEquation.equationList(eqns));
      then
        BackendDAEUtil.clearEqSyst(syst);
    end match;
  end if;
end solveLinearSystem1;

protected function solveLinearSystem2
  input BackendDAE.EqSystem isyst;
  input BackendDAE.Shared ishared;
  input BackendDAE.StrongComponent comp;
  input list<Integer> ii;
  input Integer offset;
  input Integer maxSize;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output Boolean outRunMatching;
  output list<Integer> oi;
  output Integer offset_;
algorithm
  (osyst,oshared,outRunMatching, oi, offset_):=
  matchcontinue (isyst,ishared,comp)
    local
      BackendDAE.Variables vars;
      BackendDAE.EquationArray eqns;
      list<BackendDAE.Equation> eqn_lst;
      list<BackendDAE.Var> var_lst;
      list<Integer> eindex,vindx;
      list<tuple<Integer, Integer, BackendDAE.Equation>> jac;
      BackendDAE.EqSystem syst;
      BackendDAE.Shared shared;
      Integer toffset;

    case ( syst as BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqns), shared,
           (BackendDAE.EQUATIONSYSTEM( eqns=eindex, vars=vindx, jac=BackendDAE.FULL_JACOBIAN(SOME(jac)), jacType=BackendDAE.JAC_LINEAR()))
         )
      algorithm
        eqn_lst := BackendEquation.getList(eindex,eqns);
        var_lst := List.map1r(vindx, BackendVariable.getVarAt, vars);
        true := listLength(var_lst) <= maxSize;
        ({},_) := List.splitOnTrue(var_lst, BackendVariable.isStateVar) "TODO: fix BackendDAEUtil.getEqnSysRhs for x and der(x)";
        (syst,shared, toffset) := solveLinearSystem3(syst,shared,eqn_lst,eindex,var_lst,vindx,jac,offset);
      then (syst,shared,true, listAppend(eindex, ii), toffset);
    else (isyst,ishared,false, ii, offset);
  end matchcontinue;
end solveLinearSystem2;

protected function solveLinearSystem3
  input BackendDAE.EqSystem inSyst;
  input BackendDAE.Shared ishared;
  input list<BackendDAE.Equation> eqn_lst;
  input list<Integer> eqn_indxs;
  input list<BackendDAE.Var> var_lst;
  input list<Integer> var_indxs;
  input list<tuple<Integer, Integer, BackendDAE.Equation>> jac;
  input Integer offset;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output Integer offset_;
algorithm
  (osyst,oshared, offset_):=
  match (inSyst, ishared)
    local
      BackendDAE.Variables vars;
      BackendDAE.EquationArray eqns;
      list<DAE.Exp> beqs;
      list<DAE.ComponentRef> names;
      AvlTreePathFunction.Tree funcs;
      BackendDAE.Shared shared;
      BackendDAE.EqSystem syst;
      Integer n;

    case ( syst as BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqns),
           shared as BackendDAE.SHARED(functionTree=funcs) )
      algorithm
        (beqs, _) := BackendDAEUtil.getEqnSysRhs( BackendEquation.listEquation(eqn_lst),
                                                  BackendVariable.listVar1(var_lst), SOME(funcs) );
        beqs := listReverse(beqs);
        n := listLength(beqs);
        names := List.map(var_lst, BackendVariable.varCref);
        (eqns, vars, n, shared) := solveLinearSystem4(beqs, jac, names, var_lst, n, eqns, vars, offset, shared);
        syst.orderedVars := vars; syst.orderedEqs := eqns;
        syst := BackendDAEUtil.setEqSystMatrices(syst);
        //eqns = List.fold(eqn_indxs,BackendEquation.delete,eqns);
      then
        (syst, shared, n);
  end match;
end solveLinearSystem3;

protected function solveLinearSystem4
"
  author: Vitalij Ruge
"
  input list<DAE.Exp> b_lst;
  input list<tuple<Integer, Integer, BackendDAE.Equation>> jac;
  input list<DAE.ComponentRef> cr_x;
  input list<BackendDAE.Var> var_lst;
  input Integer n;
  input BackendDAE.EquationArray ieqns;
  input BackendDAE.Variables ivars;
  input Integer offset;
  input BackendDAE.Shared ishared;
  output BackendDAE.EquationArray oeqns = ieqns;
  output BackendDAE.Variables ovars = ivars;
  output Integer offset_ = offset + 1;
  output BackendDAE.Shared oshared = ishared;
protected
  array<DAE.Exp> R;
  array<DAE.Exp> Qb = arrayCreate(n,DAE.RCONST(0.0));
  array<DAE.Exp> b = arrayCreate(n,DAE.RCONST(0.0));
  array<DAE.Exp> A = arrayCreate(n*n,DAE.RCONST(0.0));
  array<DAE.Exp> ax = arrayCreate(n,DAE.RCONST(0.0));
  array<DAE.Exp> scaled_x = arrayCreate(n,DAE.RCONST(0.0));
  array<DAE.Exp> scaleA = arrayCreate(n,DAE.RCONST(0.0));

  DAE.Exp a;
  Integer m, ii, jj, mm;
  list<DAE.Exp> x_lst = List.map(cr_x, Expression.crefExp);
  list<BackendDAE.Var> vars = var_lst;
  BackendDAE.Var var;
  BackendDAE.Equation eqn;
  list<tuple<Integer, Integer, BackendDAE.Equation>> jac_ = jac;
algorithm
  mm := listLength(jac);
  //A
  for i in 1:mm loop
    (jj,ii,BackendDAE.RESIDUAL_EQUATION(exp = a)) :: jac_ := jac_; // jac(1) = a11, jac(2)=a12,.., jac(n+1) = an1
    m := ii + (jj-1)*n;
    (a, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(a, "QR$A$" + intString(m), offset, oeqns, ovars, oshared);
    arrayUpdate(A,m,a);
  end for;

  // calc scale A
  for i in 1:n loop
    m := (i-1)*n;
    a :=  Expression.makeSum1(list(Expression.makeAbs(arrayGet(A, m+j)) for j in 1:n));
    arrayUpdate(scaleA,i,a);
  end for;

  // update A scaling
  for i in 1:n loop
    m := (i-1)*n;
    for j in 1:n loop
      a := arrayGet(A,j+m);
      if not Expression.isZero(a) then
        a := Expression.expDiv(a, arrayGet(scaleA,j));
        (a, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(a, "QR$sA$" + intString(i + (j-1)*n), offset, oeqns, ovars, oshared);
        arrayUpdate(A, j+m, a);
      end if;
    end for;
  end for;

  // b
  m := 1;
  for b_ in b_lst loop
     (a, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(b_, "QR$b$" + intString(m), offset, oeqns, ovars, oshared);
     arrayUpdate(b, m, a);
     m := m + 1;
  end for;
  //qrDecomposition3(b, n, false, "b");

  // x
  m := 1;
  for xx in x_lst loop
    var :: vars := vars;
    if BackendVariable.isStateVar(var) then
      arrayUpdate(ax,m,Expression.expDer(xx));
    else
      arrayUpdate(ax,m,xx);
    end if;
    m := m + 1;
  end for;

  //rescale x
  // scale_x = x/factor
  for i in 1:n loop
    a := Expression.expMul(arrayGet(ax,i), arrayGet(scaleA,i));
    (a, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(a, "QR$sx$" + intString(i), offset, oeqns, ovars, oshared);
    arrayUpdate(scaled_x,i,a);
  end for;

  //qrDecomposition3(ax, n, false, "x");

  // A*x = b -> R*x = Q'b
  //(R, Qb, oeqns, ovars, oshared) := qrDecomposition(A, n, b, oeqns, ovars, offset, oshared);
  (R, Qb, oeqns, ovars, oshared) := qrDecompositionHouseholder(A, n, b, oeqns, ovars, offset, oshared);

  // R*x = Q'*b where x is scaled
  for i in n:-1:1 loop
    m := (i-1)*n;
    a := Expression.makeSum1(list(Expression.expMul(arrayGet(R, m + j), arrayGet(scaled_x, j)) for j in i:n));
    eqn := BackendDAE.EQUATION(a, arrayGet(Qb,i), DAE.emptyElementSource, BackendDAE.EQ_ATTR_DEFAULT_UNKNOWN);
    eqn := BackendEquation.solveEquation(eqn, arrayGet(scaled_x,i), NONE());
    oeqns := BackendEquation.add(eqn, oeqns);
  end for;

end solveLinearSystem4;

protected function qrDecompositionHouseholder
"
  QR-Decomposition based on Householder
  author: Vitalij Ruge
"
  input array<DAE.Exp> A;
  input Integer n;
  input array<DAE.Exp> ib;
  input BackendDAE.EquationArray ieqns;
  input BackendDAE.Variables ivars;
  input Integer offset;
  input BackendDAE.Shared ishared;
  output array<DAE.Exp> R = A;
  output array<DAE.Exp> b = ib;
  output BackendDAE.EquationArray oeqns = ieqns;
  output BackendDAE.Variables ovars = ivars;
  output BackendDAE.Shared oshared = ishared;

protected
  array<DAE.Exp> cA = arrayCreate(n,DAE.RCONST(0.0)) "column of A";
  array<DAE.Exp> v = arrayCreate(n,DAE.RCONST(0.0)) "vec in dyadic tensor";
  DAE.Exp alpha;
  DAE.Exp y1;
  DAE.Exp h,h2;
  DAE.Exp e1,e2,e;
  Integer m "cuurrent size";
  Integer nn = n-1;
  Integer idxVars = 1 "index for tmp vars";
  Integer shift;
algorithm
  //qrDecomposition3(A,n,true,"A");

  for iter in 1:nn loop
    m := n - iter + 1;

    //first column
    qrGet_cA(A,iter,1,n,v);
    y1 := arrayGet(v,1);

    alpha :=  qrCalc_alpha(v,y1,m);
    (alpha, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(alpha, "QR$a$" + intString(iter), offset, oeqns, ovars, oshared);

    // calc v
    e := Expression.expAdd(y1,alpha);
    (e, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(e, "QR$y1$" + intString(iter), offset, oeqns, ovars, oshared);
    arrayUpdate(v,1, e);

    // helper for const factor
    h := Expression.expAdd(y1,alpha);
    h := Expression.expMul(alpha,h);
    h := Expression.negate(h);
    (h, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(h, "QR$h$" + intString(iter), offset, oeqns, ovars, oshared);

    shift := (iter-1)*n + iter;
    //update R
    arrayUpdate(R, shift, Expression.negate(alpha));
    for j in 2:m loop
      arrayUpdate(R, shift + (j-1)*n, DAE.RCONST(0.0));
    end for;

    for col in 2:m loop
      qrGet_cA(A,iter,col,n,cA);
      h2 := Expression.makeScalarProduct(v, cA);
      h2 := Expression.expDiv(h2,h);
     (h2, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(h2, "QR$h2$" + intString(idxVars), offset, oeqns, ovars, oshared);
      idxVars := idxVars + 1;
      //vec add
      for j in 1:m loop
         e1 := arrayGet(cA,j);
         e2 := arrayGet(v,j);
         e := Expression.expAdd(e1,Expression.expMul(h2, e2));
         (e, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(e, "QR$R$" + intString(idxVars), offset, oeqns, ovars, oshared);
         idxVars := idxVars + 1;
         //update A
         arrayUpdate(A, shift + (j-1)*n + col-1, e);
      end for;
    end for;
    //update b
    for j in 1:m loop
      arrayUpdate(cA,j, arrayGet(b,iter-1 + j));
    end for;

    h2 := Expression.makeScalarProduct(v, cA);
    h2 := Expression.expDiv(h2, h);
    (h2, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(h2, "QR$b_$" + intString(idxVars), offset, oeqns, ovars, oshared);
    idxVars := idxVars + 1;

    //vec add
    for j in 1:m loop
      e1 := arrayGet(cA, j);
      e2 := arrayGet(v,j);
      e := Expression.expAdd(e1,Expression.expMul(h2, e2));
      e := Expression.expand(e);
      e := ExpressionSimplify.simplify2(e);
      (e, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(e, "QR$b$" + intString(idxVars), offset, oeqns, ovars, oshared);
      idxVars := idxVars + 1;
      //update b
      arrayUpdate(b, iter-1+j, e);
    end for;

  end for;
  //qrDecomposition3(A,n,true,"R");

end qrDecompositionHouseholder;

protected function qrGet_cA
"
  helper for QR-Decomposition based on Householder
  return column j in A for iteration iter
  author: Vitalij Ruge
"
  input array<DAE.Exp> A;
  input Integer iter "iteration";
  input Integer j "column";
  input Integer n "size";
  input array<DAE.Exp> cA "output";
protected
  Integer shift = (iter-1)*n + iter + j - 1;
  Integer m = n-iter+1;
algorithm

  for i in 1:m loop
    arrayUpdate(cA, i, arrayGet(A,shift+(i-1)*n));
  end for;

  for i in m+1:n loop
    arrayUpdate(cA, i, DAE.RCONST(0.0));
  end for;

end qrGet_cA;

protected function qrCalc_alpha
"
  helper for QR-Decomposition based on Householder
  calculate -> min loss of significance
  author: Vitalij Ruge
"
  input array<DAE.Exp> y;
  input DAE.Exp y1;
  input Integer m;
  output DAE.Exp alpha;
protected
  DAE.Exp sgn_y1 = Expression.makeSign(y1);
  DAE.Exp norm_y = Expression.lenVec(y);
algorithm
  norm_y := Expression.makeSum1(list( Expression.expPow(arrayGet(y,j), DAE.RCONST(2.0)) for j in 1:m ));
  norm_y := Expression.makePureBuiltinCall("sqrt",{norm_y},DAE.T_REAL_DEFAULT);
  alpha := Expression.expMul(sgn_y1,norm_y);
end qrCalc_alpha;


protected function qrDecomposition
"
  author: Vitalij Ruge
"
  input array<DAE.Exp> A;
  input Integer n;
  input array<DAE.Exp> ib;
  input BackendDAE.EquationArray ieqns;
  input BackendDAE.Variables ivars;
  input Integer offset;
  input BackendDAE.Shared ishared;
  output array<DAE.Exp> R = arrayCreate(n*n,DAE.RCONST(0.0));
  output array<DAE.Exp> b = arrayCreate(n,DAE.RCONST(0.0));
  output BackendDAE.EquationArray oeqns = ieqns;
  output BackendDAE.Variables ovars = ivars;
  output BackendDAE.Shared oshared;
protected
  array<DAE.Exp> Q = arrayCreate(n*n,DAE.RCONST(0.0));
  array<DAE.Exp> v = arrayCreate(n,DAE.RCONST(0.0));
  array<DAE.Exp> u = arrayCreate(n,DAE.RCONST(0.0));
  array<DAE.Exp> x,y;
  DAE.Exp a;
  Integer kk = 1;
  Integer m = n-1;
  Integer nn;
algorithm
//Gram–Schmidt process
  v := qrDecomposition1(A,n,kk);
  (u, oeqns, ovars, oshared) := BackendEquation.normalizationVec(v,"QR$NOM$" + intString(kk), offset, oeqns, ovars, ishared);

  for j in 1:n loop
    (a,_) := ExpressionSimplify.simplify(arrayGet(u,j));
    (a, oeqns, ovars,oshared) := BackendEquation.makeTmpEqnForExp(a, "QR$Q$" + intString(kk + (j-1)*n), offset, oeqns, ovars,oshared);
    arrayUpdate(Q, kk + (j-1)*n, a);
  end for;

  for k in 1:m loop
    v := qrDecomposition1(A,n,k+1);
    for j in 1:k loop
      u := qrDecomposition1(Q,n,j);
      (v, oeqns, ovars,oshared) := gramSchmidtProcessHelper(v,u,"QR$W$" + intString(kk) + "$" + intString(kk), offset, oeqns, ovars,oshared);
      kk := kk +1;
    end for;
    (u, oeqns, ovars, oshared) := BackendEquation.normalizationVec(v,"QR$NOM$" + intString(k+1), offset, oeqns, ovars, oshared);
    //qrDecomposition3(u, n, false, "u");
    for j in 1:n loop
      nn := k+1 + (j-1)*n;
      (a,_) := ExpressionSimplify.simplify(arrayGet(u,j));
      (a, oeqns, ovars, oshared) := BackendEquation.makeTmpEqnForExp(a, "QR$Q$" + intString(nn), offset, oeqns, ovars, oshared);
      arrayUpdate(Q, nn, a);
    end for;

  end for;
  //qrDecomposition3(Q, n, true, "Q");


  // R
  for i in 1:n loop
    x := qrDecomposition1(Q,n,i);
    m := (i-1)*n;
    //qrDecomposition3(x, n, false, "x" + intString(i));
    for j in i:n loop
      y := qrDecomposition1(A,n,j);
      a := Expression.makeScalarProduct(x,y);
      (a, oeqns, ovars,oshared) := BackendEquation.makeTmpEqnForExp(a, "QR$R$" + intString(m + j), offset, oeqns, ovars,oshared);
      arrayUpdate(R, m+j, a);
    end for;
  end for;

  //qrDecomposition3(R, n, true, "R");
  //qrDecomposition3(Q, n, true, "Q");
  // Q*b
  for i in 1:n loop
     x := qrDecomposition1(Q,n,i);
     //qrDecomposition3(x, n, false, "x" + intString(i));
     a := Expression.makeScalarProduct(x,ib);
     (a, oeqns, ovars,oshared) := BackendEquation.makeTmpEqnForExp(a, "QR$Qb$" + intString(i), offset, oeqns, ovars, oshared);
     arrayUpdate(b, i, a);
  end for;
  //qrDecomposition3(b, n, false, "Qb");

end qrDecomposition;

protected function qrDecomposition1
"return column of A"
  input array<DAE.Exp> A;
  input Integer sizeA;
  input Integer i;
  output array<DAE.Exp> column = arrayCreate(sizeA,DAE.RCONST(0.0)) "A(:,i)";
algorithm
  for j in 1:sizeA loop
    arrayUpdate(column, j, arrayGet(A,i + (j-1)*sizeA));
  end for;
end qrDecomposition1;

protected function qrDecomposition2
"return row of A"
  input array<DAE.Exp> A;
  input Integer sizeA;
  input Integer i "row";
  output array<DAE.Exp> row = arrayCreate(sizeA,DAE.RCONST(0.0)) "A(:,i)";
protected
  Integer k = i - 1;
algorithm
  for j in 1:sizeA loop
    arrayUpdate(row, j, arrayGet(A,j + k*sizeA));
  end for;
end qrDecomposition2;

protected function qrDecomposition3
"for debug"
input array<DAE.Exp> A;
input Integer sizeA;
input Boolean isMat;
input String s;
protected
 Integer n = sizeA;
 Integer m = if isMat then sizeA else 1;
algorithm
     print("\n");
  for i in 1:n loop
     print("\n");
     for j in 1:m loop
       print(s + "(" + intString(i) + "," + intString(j) + ") = " + ExpressionBasics.printExpStr(arrayGet(A, (i-1)*m + j)) + "\t");
     end for;
  end for;
     print("\n");
end qrDecomposition3;

protected function gramSchmidtProcessHelper
"
  author: Vitalij Ruge
  small step inside gram–schmidt process
"
  input array<DAE.Exp> w;
  input array<DAE.Exp> u;
  input String name "var name";
  input Integer offset;
  input BackendDAE.EquationArray ieqns;
  input BackendDAE.Variables ivars;
  input BackendDAE.Shared ishared;
  output array<DAE.Exp> v;
  output BackendDAE.EquationArray oeqns;
  output BackendDAE.Variables ovars;
  output BackendDAE.Shared oshared;
protected
  DAE.Exp h = Expression.makeScalarProduct(w,u);
  Integer n = arrayLength(w);
algorithm
  (h,oeqns,ovars,oshared) := BackendEquation.makeTmpEqnForExp(h, name + "_h", offset, ieqns, ivars, ishared);
  v := Array.map1(u, Expression.expMul, h);
  v := Expression.subVec(w,v);
  for i in 1:n loop
     (h,oeqns,ovars,oshared) := BackendEquation.makeTmpEqnForExp(arrayGet(v,i), name + "_" + intString(i), offset, oeqns, ovars, oshared);
     arrayUpdate(v,i,h);
  end for;

end gramSchmidtProcessHelper;

annotation(__OpenModelica_Interface="backend");
end ResolveLoops;


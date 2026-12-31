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

encapsulated package IndexReduction
" file:        IndexReduction.mo
  package:     IndexReduction
  description: IndexReduction contains functions that are needed to perform
               index reduction


"

public import BackendDAE;
public import DAE;

protected
import Absyn;
import AdjacencyMatrix;
import Array;
import AvlTreePathFunction;
import BackendDAEEXT;
import BackendDAEUtil;
import BackendDump;
import BackendEquation;
import BackendInline;
import BackendVariable;
import BackendVarTransform;
import BaseHashTable;
import ComponentReference;
protected import ComponentReferenceBasics;
import Differentiate;
import ElementSource;
import Error;
import ErrorExt;
import Ceval;
import Expression;
import ExpressionBasics;
import ExpressionSimplify;
import Flags;
import HashTable2;
import HashTable3;
import HashTableCG;
import HashTableCrIntToExp;
import Inline;
import InlineArrayEquations;
import List;
import Matching;
import SCode;
import Sorting;
import System;
import UnorderedSet;
import Util;
import Config;


// =============================================================================
// Pantelides index reduction method .
// see:
// C Pantelides, The Consistent Initialization of Differential-Algebraic Systems, SIAM J. Sci. and Stat. Comput. Volume 9, Issue 2, pp. 213–231 (March 1988)
// Soares, R. de P.; Secchi, A. R.: Direct Initialisation and Solution of High-Index DAESystems. in Proceedings of the European Symbosium on Computer Aided Process Engineering - 15, Barcelona, Spain,
// =============================================================================

public function pantelidesIndexReduction "author: Frenkel TUD 2012-04
  Index Reduction algorithm to get a index 1 or 0 system."
  input list<list<Integer>> inEqns; // the MSSS
  input Integer inActualEqn;
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input array<Integer> inAssignments1;
  input array<Integer> inAssignments2;
  input BackendDAE.StructurallySingularSystemHandlerArg inArg;
  output list<Integer> changedEqns;
  output Integer continueEqn;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output array<Integer> oass1;
  output array<Integer> oass2;
  output BackendDAE.StructurallySingularSystemHandlerArg outArg;
protected
  array<Integer> markarr;
  Integer size, newsize;
  list<list<Integer>> eqns_1, unassignedStates, unassignedEqns;
algorithm
  Error.checkCancel();
  if listEmpty(inEqns) then
    Error.addMessage(Error.INTERNAL_ERROR, {"- IndexReduction.pantelidesIndexReduction called with empty list of equations!"});
    if Flags.isSet(Flags.OPT_DAE_DUMP) then
      print("Index reduction done.\n");
    end if;
    fail();
  end if;

  try
    if Flags.isSet(Flags.OPT_DAE_DUMP) then
      print("\n\nIndex reduction:\n");
    end if;

    //  BackendDump.printEqSystem(inSystem);
    //  BackendDump.dumpMatching(inAssignments1);
    //  BackendDump.dumpMatching(inAssignments2);
    //  syst = BackendDAEUtil.setEqSystMatching(inSystem, BackendDAE.MATCHING(inAssignments1, inAssignments2, {}));
    //  dumpSystemGraphML(syst, inShared, NONE(), "ConstrainRevoluteJoint" + intString(listLength(List.flatten(inEqns))) + ".graphml");
    // check by count vars of equations, if len(inEqns) > len(vars) stop because of structural singular system
    ErrorExt.setCheckpoint("Pantelides");
    (eqns_1, unassignedStates, unassignedEqns, _) := minimalStructurallySingularSystem(inEqns, inSystem, inShared, inAssignments1, inAssignments2, inArg);
    size := BackendDAEUtil.systemSize(inSystem);
    ErrorExt.delCheckpoint("Pantelides");
    ErrorExt.setCheckpoint("Pantelides");
    markarr := arrayCreate(size, -1);
    (osyst, oshared, oass1, oass2, outArg, _) := pantelidesIndexReduction1(unassignedStates, unassignedEqns, inEqns, eqns_1, inActualEqn, inSystem, inShared, inAssignments1, inAssignments2, 1, markarr, inArg, {});
    ErrorExt.rollBack("Pantelides");
    ErrorExt.setCheckpoint("Pantelides");

    // get from inEqns indexes the scalar indexes
    newsize := BackendDAEUtil.systemSize(osyst);
    changedEqns := if newsize>size then List.intRange2(size+1, newsize) else {};
    (changedEqns, continueEqn) := getChangedEqnsAndLowest(newsize, oass2, changedEqns, size);
    ErrorExt.delCheckpoint("Pantelides");

    if Flags.isSet(Flags.OPT_DAE_DUMP) then
      BackendDump.dumpEqSystemShort(osyst, "pantelidesIndexReduction");
      print("Index reduction done.\n");
    end if;
  else
    ErrorExt.delCheckpoint("Pantelides");
    Error.addMessage(Error.INTERNAL_ERROR, {"- IndexReduction.pantelidesIndexReduction failed!"});
    if Flags.isSet(Flags.OPT_DAE_DUMP) then
      print("Index reduction done.\n");
    end if;
    fail();
  end try;
end pantelidesIndexReduction;

public function failIfIndexReduction "author: lochel
  This function is used as dummy index reduction function if no index reduction
  should be performed.
  This function fails if it is called."
  input list<list<Integer>> inEqns;
  output list<Integer> changedEqns = {};
  input output Integer inActualEqn;
  input output BackendDAE.EqSystem inSystem;
  input output BackendDAE.Shared inShared;
  input output array<Integer> inAssignments1;
  input output array<Integer> inAssignments2;
  input output BackendDAE.StructurallySingularSystemHandlerArg inArg;
algorithm
  Error.addCompilerError("Structurally singular system detected, but no index reduction method has been selected.");
  fail();
end failIfIndexReduction;

protected function getChangedEqnsAndLowest
  input Integer index;
  input array<Integer> ass2;
  input list<Integer> iAcc;
  input Integer iLowest;
  output list<Integer> oAcc = iAcc;
  output Integer oLowest = iLowest;
algorithm
  for i in index:-1:1 loop
    oAcc := List.consOnTrue(intLt(ass2[i], 1), i, oAcc);
    oLowest := i;
  end for;
end getChangedEqnsAndLowest;

protected function pantelidesIndexReduction1
"author: Frenkel TUD 2012-04
  Index Reduction algorithm to get a index 1 or 0 system."
  input list<list<Integer>> unassignedStates;
  input list<list<Integer>> unassignedEqns;
  input list<list<Integer>> alleqns;
  input list<list<Integer>> iEqns;
  input Integer actualEqn;
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input array<Integer> inAssignments1;
  input array<Integer> inAssignments2;
  input Integer mark;
  input array<Integer> markarr;
  input BackendDAE.StructurallySingularSystemHandlerArg inArg;
  input list<tuple<list<Integer>,list<Integer>,list<Integer>>> iNotDiffableMSS;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output array<Integer> outAssignments1;
  output array<Integer> outAssignments2;
  output BackendDAE.StructurallySingularSystemHandlerArg outArg;
  output list<tuple<list<Integer>,list<Integer>,list<Integer>>> oNotDiffableMSS;
algorithm
  (osyst,oshared,outAssignments1,outAssignments2,outArg,oNotDiffableMSS) :=
  match (unassignedStates, unassignedEqns, alleqns, iEqns)
    local
      list<Integer> states,eqns,eqns_1,ueqns;
      list<list<Integer>> statelst,ueqnsrest,eqnsrest,eqnsrest_1;
      array<Integer>  ass1,ass2;
      BackendDAE.EqSystem syst;
      BackendDAE.Shared shared;
      BackendDAE.StructurallySingularSystemHandlerArg arg;
      list<tuple<list<Integer>,list<Integer>,list<Integer>>> notDiffableMSS;
    case (_, _, _, {})
      algorithm
        (syst,shared,ass1,ass2,arg) := handleundifferntiableMSSLst(iNotDiffableMSS,inSystem,inShared,inAssignments1,inAssignments2,inArg);
      then
        (syst,shared,ass1,ass2,arg,{});
    case (states::statelst, ueqns::ueqnsrest, eqns::eqnsrest, eqns_1::eqnsrest_1)
      algorithm
        (syst,shared,ass1,ass2,arg,notDiffableMSS) :=
         pantelidesIndexReductionMSS(states,ueqns,eqns,eqns_1,actualEqn,inSystem,inShared,inAssignments1,inAssignments2,mark,markarr,inArg,iNotDiffableMSS);
        // next MSS
        (syst,shared,ass1,ass2,arg,notDiffableMSS) :=
         pantelidesIndexReduction1(statelst,ueqnsrest,eqnsrest,eqnsrest_1,actualEqn,syst,shared,ass1,ass2,mark,markarr,arg,notDiffableMSS);
      then
       (syst,shared,ass1,ass2,arg,notDiffableMSS);
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {"- IndexReduction.pantelidesIndexReduction1 failed! Use -d=bltdump to get more information."});
      then
        fail();
  end match;
end pantelidesIndexReduction1;

protected function pantelidesIndexReductionMSS
"author: Frenkel TUD 2012-04
  Index Reduction algorithm to get a index 1 or 0 system."
  input list<Integer> unassignedStates;
  input list<Integer> unassignedEqns;
  input list<Integer> alleqns;
  input list<Integer> MSSSeqs;
  input Integer actualEqn;
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input array<Integer> inAssignments1;
  input array<Integer> inAssignments2;
  input Integer mark;
  input array<Integer> markarr;
  input BackendDAE.StructurallySingularSystemHandlerArg inArg;
  input list<tuple<list<Integer>,list<Integer>,list<Integer>>> iNotDiffableMSS;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output array<Integer> outAssignments1;
  output array<Integer> outAssignments2;
  output BackendDAE.StructurallySingularSystemHandlerArg outArg;
  output list<tuple<list<Integer>,list<Integer>,list<Integer>>> oNotDiffableMSS;
algorithm
  (osyst,oshared,outAssignments1,outAssignments2,outArg,oNotDiffableMSS):=
  matchcontinue (MSSSeqs, inSystem, inArg)
    local
      list<Integer> MSSSeqs1;
      BackendDAE.StateOrder so;
      BackendDAE.ConstraintEquations orgEqnsLst,orgEqnsLst1;
      BackendDAE.EqSystem syst;
      BackendDAE.Shared shared;
      array<list<Integer>> mapEqnIncRow;
      array<Integer> mapIncRowEqn,ass1,ass2;
      Integer noofeqns;
      BackendDAE.EquationArray eqnsarray;
      BackendDAE.Variables vars;
      list<tuple<Integer,Option<BackendDAE.Equation>,BackendDAE.Equation>> eqnstpl;//<originalIdx, SOME<derivedEq>, OrigEq>
      list<tuple<list<Integer>,list<Integer>,list<Integer>>> notDiffableMSS;

    case (_::_, BackendDAE.EQSYSTEM(orderedVars=vars,orderedEqs=eqnsarray), (so,orgEqnsLst,mapEqnIncRow,mapIncRowEqn,noofeqns))
      algorithm
        // get from scalar eqns indexes the indexes in the equation array
        MSSSeqs1 := List.map1r(MSSSeqs,arrayGet,mapIncRowEqn);
        MSSSeqs1 := List.uniqueIntN(MSSSeqs1,arrayLength(mapIncRowEqn));

        // do not differentiate self generated equations $_DER.x = der(x)
        MSSSeqs1 := List.select1(MSSSeqs1,intLe,noofeqns);
        if Flags.isSet(Flags.BLT_DUMP) then
          print("##############--MSSS--##############\n"
                + "Indices of constraint equations: ");
          BackendDump.debuglst(MSSSeqs1,intString," ","\n");
          print("\n");
        end if;

        //try to differentiate all equations from the MSSS, eqnstpl is empty if thats not possible
        (eqnstpl, shared) := differentiateEqnsLst(MSSSeqs1,vars,eqnsarray,inShared);
           //print("\ndifferentiated equations: \n"+stringDelimitList(List.map(eqnstpl,eqnstplDebugString),"\n")+"\n\n");

        //try to assemble a system with these differentiated eqs
        (syst,shared,ass1,ass2,orgEqnsLst1,mapEqnIncRow,mapIncRowEqn,notDiffableMSS) := differentiateEqns(eqnstpl,MSSSeqs1,unassignedStates,unassignedEqns,inSystem, shared,inAssignments1,inAssignments2,orgEqnsLst,mapEqnIncRow,mapIncRowEqn,iNotDiffableMSS);
      then
        (syst,shared,ass1,ass2,(so,orgEqnsLst1,mapEqnIncRow,mapIncRowEqn,noofeqns),notDiffableMSS);
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {"- IndexReduction.pantelidesIndexReductionMSS failed! Use -d=bltdump to get more information."});
      then
        fail();
  end matchcontinue;
end pantelidesIndexReductionMSS;

public function minimalStructurallySingularSystem "author: Frenkel TUD - 2012-04,
  checks if the subset of equations is minimal structurally singular. The
  check is done for all equations and variables and for each subset.
  The number of states must be larger or equal to the number of unmatched
  equations."
  input list<list<Integer>> inEqnsLst;
  input BackendDAE.EqSystem syst;
  input BackendDAE.Shared shared;
  input array<Integer> inAssignments1;
  input array<Integer> inAssignments2;
  input BackendDAE.StructurallySingularSystemHandlerArg inArg;
  output list<list<Integer>> outEqnsLst "subsets without discrete equations";
  output list<list<Integer>> outStateIndxs "states contained in each subset";
  output list<list<Integer>> outunassignedEqns "the unassigned eqns of each subset";
  output list<Integer> discEqns "discrete equations of all subsets";
protected
  list<Integer> unassignedEqns, eqnslst, stateindxs;
  BackendDAE.AdjacencyMatrix m;
  BackendDAE.Variables vars;
  BackendDAE.EquationArray eqns;
  array<Integer> statemark;
  Integer size;
  Boolean b;
algorithm

  BackendDAE.EQSYSTEM(orderedVars=vars, orderedEqs=eqns, m=SOME(m)) := syst;
  size := BackendVariable.varsSize(vars);
  statemark := arrayCreate(size, -1);
  // check over all mss
  unassignedEqns := List.flatten(inEqnsLst);
  stateindxs := List.fold2(unassignedEqns, statesInEquations, (m, statemark, 0), inAssignments1, {});
  (unassignedEqns, eqnslst, discEqns) := List.fold3(unassignedEqns, unassignedContinuesEqns, vars, inAssignments2, m, ({}, {}, {}));
  b := intGe(listLength(stateindxs), listLength(unassignedEqns));
  singularSystemError(b, stateindxs, unassignedEqns, eqnslst, List.flatten(inEqnsLst), syst, shared, inAssignments1, inAssignments2, inArg);
  // check each mss
  (outEqnsLst, outStateIndxs, outunassignedEqns, discEqns) := minimalStructurallySingularSystemMSS(inEqnsLst, syst, shared, inAssignments1, inAssignments2, inArg, statemark, 1, m, vars, {}, {}, {}, {});
end minimalStructurallySingularSystem;

protected function minimalStructurallySingularSystemMSS
"author: Frenkel TUD - 2012-11,
  helper for minimalStructurallySingularSystem"
  input list<list<Integer>> inEqnsLst;
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input array<Integer> inAssignments1;
  input array<Integer> inAssignments2;
  input BackendDAE.StructurallySingularSystemHandlerArg inArg;
  input array<Integer> statemark;
  input Integer mark;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.Variables vars;
  input list<list<Integer>> inEqnsLstAcc;
  input list<list<Integer>> inStateIndxsAcc;
  input list<list<Integer>> inUnassEqnsAcc;
  input list<Integer> inDiscEqnsAcc;
  output list<list<Integer>> outEqnsLst = inEqnsLstAcc;
  output list<list<Integer>> outStateIndxs = inStateIndxsAcc;
  output list<list<Integer>> outUnassEqnsAcc = inUnassEqnsAcc;
  output list<Integer> outDiscEqns = inDiscEqnsAcc;
protected
  Integer markIdx = mark;
  list<Integer> unassignedEqns, eqnsLst, stateIndxs;
  Boolean b;
algorithm
  for ilst in inEqnsLst loop
    (unassignedEqns, eqnsLst, outDiscEqns) := List.fold3(ilst, unassignedContinuesEqns, vars, inAssignments2, m, ({}, {}, outDiscEqns));
    stateIndxs := List.fold2(ilst, statesInEquations, (m, statemark, markIdx), inAssignments1, {});
    b := intGe(listLength(stateIndxs), listLength(unassignedEqns));
    singularSystemError(b, stateIndxs, unassignedEqns, eqnsLst, ilst, inSystem, inShared, inAssignments1, inAssignments2, inArg);
    outEqnsLst := eqnsLst::outEqnsLst;
    outStateIndxs := stateIndxs::outStateIndxs;
    outUnassEqnsAcc := unassignedEqns::outUnassEqnsAcc;
    markIdx := markIdx + 1;
  end for;
end minimalStructurallySingularSystemMSS;

protected function singularSystemError "author: Frenkel TUD 2012-04
  Index Reduction algorithm to get a index 1 or 0 system."
  input Boolean b;
  input list<Integer> unassignedStates;
  input list<Integer> unassignedEqns;
  input list<Integer> eqns;
  input list<Integer> allEqns "all equations of the singular system, also the discrete ones";
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input array<Integer> inAssignments1;
  input array<Integer> inAssignments2;
  input BackendDAE.StructurallySingularSystemHandlerArg inArg;
algorithm
  () := match(b, eqns, inArg)
    local
      list<BackendDAE.Var> varlst;
      list<Integer> eqns1;
      BackendDAE.EqSystem syst;
      array<Integer> mapIncRowEqn;

    // OK
    case (true, _::_, _) then ();

    // Failure
    case (_, {}, (_, _, _, mapIncRowEqn, _)) algorithm
      if Flags.isSet(Flags.BLT_DUMP) then
        print("Reduce Index failed! Found empty set of continuous equations.\nmarked equations:\n");
      end if;
      // get from scalar eqns indexes the indexes in the equation array
      eqns1 := List.map1r(eqns, arrayGet, mapIncRowEqn);
      eqns1 := List.uniqueIntN(eqns1, arrayLength(mapIncRowEqn));
      if Flags.isSet(Flags.BLT_DUMP) then
        print(BackendDump.dumpMarkedEqns(inSystem, eqns1));
      end if;
      syst := BackendDAEUtil.setEqSystMatching(inSystem, BackendDAE.MATCHING(inAssignments1, inAssignments2, {}));
      if Flags.isSet(Flags.BLT_DUMP) then
        BackendDump.printBackendDAE(BackendDAE.DAE({syst}, inShared));
      end if;
      reportSingularSystem(allEqns, mapIncRowEqn, inSystem, inAssignments1);
    then fail();

    case (false, _::_, (_, _, _, mapIncRowEqn, _)) algorithm
      if Flags.isSet(Flags.BLT_DUMP) then
        print("Reduce Index failed! System is structurally singular and cannot be handled because the number of unassigned continuous equations is larger than the number of states.\nmarked equations:\n");
        // get from scalar eqns indexes the indexes in the equation array
        BackendDump.debuglst(eqns, intString, " ", "\n");
      end if;
      eqns1 := List.map1r(eqns, arrayGet, mapIncRowEqn);
      eqns1 := List.uniqueIntN(eqns1, arrayLength(mapIncRowEqn));
      if Flags.isSet(Flags.BLT_DUMP) then
        print(BackendDump.dumpMarkedEqns(inSystem, eqns1));
        print("\n\nunassigned states:\n");
      end if;
      varlst := List.map1r(unassignedStates, BackendVariable.getVarAt, BackendVariable.daeVars(inSystem));
      if Flags.isSet(Flags.BLT_DUMP) then
        BackendDump.printVarList(varlst);
      end if;
      syst := BackendDAEUtil.setEqSystMatching(inSystem, BackendDAE.MATCHING(inAssignments1, inAssignments2, {}));
      if Flags.isSet(Flags.BLT_DUMP) then
        BackendDump.printBackendDAE(BackendDAE.DAE({syst}, inShared));
      end if;
      reportSingularSystem(allEqns, mapIncRowEqn, inSystem, inAssignments1);
    then fail();
  end match;
end singularSystemError;

protected function reportSingularSystem
  "Reports the equations that can not be assigned and the variables without an equation."
  input list<Integer> scalarEqns;
  input array<Integer> mapIncRowEqn;
  input BackendDAE.EqSystem syst;
  input array<Integer> ass1 "the equation of each variable";
protected
  list<Integer> eqns, vars;
  SourceInfo info;
algorithm
  eqns := List.uniqueIntN(list(mapIncRowEqn[e] for e in scalarEqns), arrayLength(mapIncRowEqn));
  vars := list(v for v guard ass1[v] < 1 in 1:BackendVariable.daenumVariables(syst));
  info := ElementSource.getElementSourceFileInfo(BackendEquation.markedEquationSource(syst, listHead(eqns)));
  Error.addSourceMessage(Error.STRUCT_SINGULAR_SYSTEM,
    {BackendDump.dumpMarkedEqns(syst, eqns), BackendDump.dumpMarkedVars(syst, vars)}, info);
end reportSingularSystem;

protected function unassignedContinuesEqns
"author: Frenkel TUD - 2012-11,
  check if it is an discrete equation and extract the
  states of the equation.
  Helper for minimalStructurallySingularSystem."
  input Integer eindx;
  input BackendDAE.Variables vars;
  input array<Integer> ass2;
  input BackendDAE.AdjacencyMatrix m;
  input tuple<list<Integer>,list<Integer>,list<Integer>> inFold;
  output tuple<list<Integer>,list<Integer>,list<Integer>> outFold;
algorithm
  outFold := matchcontinue inFold
    local
      Integer vindx;
      list<Integer> unassignedEqns,eqnsLst,varlst,discEqns;
      list<BackendDAE.Var> vlst;
      Boolean b,ba;
/*    case((unassignedEqns,eqnsLst))
      algorithm
        vindx = ass2[eindx];
        true = intGt(vindx,0);
        v = BackendVariable.getVarAt(vars, vindx);
        b = BackendVariable.isVarDiscrete(v);
        eqnsLst = List.consOnTrue(not b, eindx, eqnsLst);
      then
       ((unassignedEqns,eqnsLst));
*/    case (unassignedEqns,eqnsLst,discEqns)
      algorithm
        vindx := ass2[eindx];
        ba := intLt(vindx,1);
        varlst := m[eindx];
        varlst := List.map(varlst,intAbs);
        vlst := List.map1r(varlst,BackendVariable.getVarAt,vars);
        // if there is a continuous variable then b is false
        b := List.all(vlst,BackendVariable.isVarDiscrete);
        eqnsLst := List.consOnTrue(not b, eindx, eqnsLst);
        unassignedEqns := List.consOnTrue(ba and not b, eindx, unassignedEqns);
        discEqns := List.consOnTrue(b, eindx, discEqns);
      then
       ((unassignedEqns,eqnsLst,discEqns));
    case (unassignedEqns,eqnsLst,discEqns)
      algorithm
        vindx := ass2[eindx];
        false := intGt(vindx,0);
      then
       ((eindx::unassignedEqns,eindx::eqnsLst,discEqns));
  end matchcontinue;
end unassignedContinuesEqns;

protected function statesInEquations
"author: Frenkel TUD 2012-04"
  input Integer eindx;
  input tuple<BackendDAE.AdjacencyMatrix,array<Integer>,Integer> inTpl;
  input array<Integer> ass1;
  input list<Integer> inStateLst;
  output list<Integer> outStateLst;
protected
  list<Integer> vars;
  BackendDAE.AdjacencyMatrix m;
  array<Integer> statemark;
  Integer mark;
algorithm
  (m,statemark,mark) := inTpl;
  // get States;
  vars := List.removeOnTrue(0, intLt, m[eindx]);
  // get unassigned
//  vars := List.removeOnTrue(ass1, Matching.isUnAssigned, vars);
  vars := List.map(vars,intAbs);
  vars := List.removeOnTrue((statemark,mark), isMarked, vars);
  List.fold1(vars, markTrue, mark, statemark);
  // add states to list
  outStateLst := listAppend(inStateLst,vars);
end statesInEquations;

protected function isMarked
"author: Frenkel TUD 2012-05"
  input tuple<array<Integer>,Integer> ass;
  input Integer indx;
  output Boolean b;
protected
  array<Integer> arr;
  Integer mark;
algorithm
  (arr,mark) := ass;
  b := intEq(arr[intAbs(indx)],mark);
end isMarked;

protected function markTrue
"author: Frenkel TUD 2012-05"
  input Integer indx;
  input Integer mark;
  input output array<Integer> arr;
algorithm
  arrayUpdate(arr,intAbs(indx),mark);
end markTrue;

protected function differentiateEqns
"author: Frenkel TUD 2011-05
  differentiates the constraint equations for
  Pantelides index reduction method."
  input list<tuple<Integer,Option<BackendDAE.Equation>,BackendDAE.Equation>> inEqnsTpl;
  input list<Integer> MSSSeqs;
  input list<Integer> unassignedStates;
  input list<Integer> unassignedEqns;
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input array<Integer> inAss1;
  input array<Integer> inAss2;
  input BackendDAE.ConstraintEquations inOrgEqnsLst;
  input array<list<Integer>> imapEqnIncRow;
  input array<Integer> imapIncRowEqn;
  input list<tuple<list<Integer>,list<Integer>,list<Integer>>> iNotDiffableMSS;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output array<Integer> outAss1;
  output array<Integer> outAss2;
  output BackendDAE.ConstraintEquations outOrgEqnsLst;
  output array<list<Integer>> omapEqnIncRow;
  output array<Integer> omapIncRowEqn;
  output list<tuple<list<Integer>,list<Integer>,list<Integer>>> oNotDiffableMSS;
protected
  BackendDAE.EqSystem syst;
  BackendDAE.EquationArray eqns_1, eqns;
  BackendDAE.AdjacencyMatrix m;
  BackendDAE.AdjacencyMatrix mt;
  BackendDAE.Variables v, v1;
  AvlTreePathFunction.Tree funcs;
  Integer numEqs, numEqs1;
  list<Integer> changedVars, eqnslst, eqnslst1, assEqs;
algorithm
  if listEmpty(inEqnsTpl) then
    // not all equations are differentiated
    osyst := inSystem;
    oshared := inShared;
    outAss1 := inAss1;
    outAss2 := inAss2;
    outOrgEqnsLst := inOrgEqnsLst;
    omapEqnIncRow := imapEqnIncRow;
    omapIncRowEqn := imapIncRowEqn;
    oNotDiffableMSS := (MSSSeqs,unassignedStates,unassignedEqns)::iNotDiffableMSS;
  else
    // all equations are differentiated
    syst := inSystem;
    BackendDAE.EQSYSTEM(orderedVars=v, orderedEqs=eqns, m=SOME(m), mT=SOME(mt)) := syst;
    numEqs := BackendEquation.getNumberOfEquations(eqns);
    (v1,eqns_1,changedVars,outOrgEqnsLst) := replaceDifferentiatedEqns(inEqnsTpl,v,eqns,mt,imapIncRowEqn,{},inOrgEqnsLst);
    numEqs1 := BackendEquation.getNumberOfEquations(eqns_1);
    eqnslst := if intGt(numEqs1,numEqs) then List.intRange2(numEqs+1,numEqs1) else {};
    // set the assignments for the changed vars and for the assigned equations to -1
    assEqs := List.map1r(changedVars,arrayGet,inAss1);
    assEqs := List.select1(assEqs,intGt,0);
    outAss2 := List.fold1r(assEqs,arrayUpdate,-1,inAss2);
    outAss1 := List.fold1r(changedVars,arrayUpdate,-1,inAss1);
    //get adjacent equations for the changed vars
    eqnslst1 := collectVarEqns(changedVars,mt,arrayLength(mt),arrayLength(m));
    syst.orderedVars := v1;
    syst.orderedEqs := eqns_1;
    eqnslst1 := List.map1r(eqnslst1,arrayGet,imapIncRowEqn);
    eqnslst1 :=  List.uniqueIntN(listAppend(MSSSeqs,eqnslst1),numEqs1);
    eqnslst := listAppend(eqnslst1,eqnslst);
    if Flags.isSet(Flags.BLT_DUMP) then
      print("Update Adjacency Matrix: ");
      BackendDump.debuglst(eqnslst,intString," ","\n");
      print("\n");
    end if;
    funcs := BackendDAEUtil.getFunctions(inShared);
    (syst,omapEqnIncRow,omapIncRowEqn) :=
      BackendDAEUtil.updateAdjacencyMatrixScalar(syst, BackendDAE.SOLVABLE(), SOME(funcs), eqnslst, imapEqnIncRow, imapIncRowEqn, BackendDAEUtil.isInitializationDAE(inShared));
    osyst := syst;
    oshared := inShared;
    oNotDiffableMSS := iNotDiffableMSS;
  end if;
end differentiateEqns;

protected function collectVarEqns
"author: Frenkel TUD 2011-05, waurich 12-15
  collect all equations of a list with var indexes"
  input list<Integer> varIdcsIn;
  input BackendDAE.AdjacencyMatrixT mT;
  input Integer numVars;
  input Integer numEqs "size of equations array, maximal entry in inMT";
  output list<Integer> eqIdcsOut = {};
protected
  Integer varIdx;
  list<Integer> eqIdcs;
algorithm
  for varIdx in varIdcsIn loop
    if intLt(varIdx,numVars) then
      eqIdcs := List.map(mT[varIdx],intAbs);
      eqIdcsOut := listAppend(eqIdcs,eqIdcsOut);
    end if;
  end for;
  eqIdcsOut := List.uniqueIntN(eqIdcsOut,numEqs);
end collectVarEqns;

protected function searchDerivativesExp "author: Frenkel TUD 2012-11"
  input DAE.Exp inExp;
  input tuple<list<Integer>,BackendDAE.Variables> tpl;
  output DAE.Exp outExp;
  output tuple<list<Integer>,BackendDAE.Variables> outTpl;
algorithm
  (outExp,outTpl) := matchcontinue (inExp,tpl)
    local
      BackendDAE.Variables vars;
      list<Integer> ilst,i1lst;
      DAE.Exp e;
      DAE.ComponentRef cr;
    case (e as DAE.CALL(path=Absyn.IDENT(name = "der"),expLst={DAE.CREF(componentRef=cr)}),(ilst,vars))
      algorithm
        (_,i1lst) := BackendVariable.getVar(cr,vars);
        ilst := List.fold1(i1lst,List.removeOnTrue, intEq, ilst);
      then (e,(ilst,vars));
    else (inExp,tpl);
  end matchcontinue;
end searchDerivativesExp;


protected function differentiateEqnsLst
"differentiates the constraint equations for
  Pantelides index reduction method. waurich: if one of these equation cannot be derived, output an empty list -> not differentiable MSS"
  input list<Integer> inEqns;
  input BackendDAE.Variables vars;
  input BackendDAE.EquationArray eqns;
  input BackendDAE.Shared inShared;
  output list<tuple<Integer,Option<BackendDAE.Equation>,BackendDAE.Equation>> outEqnTpl; //<originalIdx, SOME<derivedEq>, OrigEq>
  output BackendDAE.Shared oShared;
protected
  Integer e;
  list<Integer> eqs;
  Option<tuple<Integer,Option<BackendDAE.Equation>,BackendDAE.Equation>> eqTplOpt;
algorithm
  outEqnTpl := {};
  oShared := inShared;
  eqs := inEqns;
  while not listEmpty(eqs) loop
    e::eqs := eqs;
      (eqTplOpt, oShared) := differentiateEqnsLst1(e,vars,eqns,oShared);
      if isSome(eqTplOpt) then
         outEqnTpl := Util.getOption(eqTplOpt)::outEqnTpl;
      else
        outEqnTpl := {};
        oShared := inShared;
       return;
      end if;
  end while;
end differentiateEqnsLst;

protected function differentiateEqnsLst1
"author: Frenkel TUD 2012-11
  differentiates the constraint equations for
  Pantelides index reduction method."
  input Integer eqIdx;
  input BackendDAE.Variables vars;
  input BackendDAE.EquationArray eqns;
  input BackendDAE.Shared inShared;
  output Option<tuple<Integer,Option<BackendDAE.Equation>,BackendDAE.Equation>> oEqTpl;
  output BackendDAE.Shared oshared;
protected
  BackendDAE.Equation eqn;
  Option<BackendDAE.Equation> diffEqn;
algorithm
  eqn := BackendEquation.get(eqns, eqIdx);

  if BackendEquation.isDifferentiated(eqn) then
    if Flags.isSet(Flags.BLT_DUMP) then
      BackendDump.debugStrEqnStr("Skip already differentiated equation\n",eqn,"\n");
    end if;
    oEqTpl := SOME((eqIdx, NONE(), eqn));
    oshared := inShared;
  else
    //if Flags.isSet(Flags.BLT_DUMP) then print("differentiate equation " + intString(eqIdx) + " " + BackendDump.equationString(eqn) + "\n"); end if;
    (diffEqn, oshared) := Differentiate.differentiateEquationTime(eqn, vars, inShared);
    //if Flags.isSet(Flags.BLT_DUMP) then print("differentiated equation " + intString(eqIdx) + " " + BackendDump.equationString(diffEqn) + "\n"); end if;
    eqn := BackendEquation.markDifferentiated(eqn);

    if isSome(diffEqn) then
      oEqTpl := SOME((eqIdx, diffEqn, eqn));
    else
      oEqTpl := NONE();
      oshared := inShared;
    end if;
  end if;
end differentiateEqnsLst1;

protected function replaceDifferentiatedEqns
"author: Frenkel TUD 2012-11, waurich 2015-12
  replace the original equations with the derived, updated var-types, stores all former equations in inOrgEqnsLst"
  input list<tuple<Integer, Option<BackendDAE.Equation>, BackendDAE.Equation>> inEqnTplLst; //<origIdx, SOME<derivedEq>, original Eq>
  input BackendDAE.Variables vars;
  input BackendDAE.EquationArray eqns;
  input BackendDAE.AdjacencyMatrix mt;
  input array<Integer> imapIncRowEqn;
  input list<Integer> inChangedVars;
  input BackendDAE.ConstraintEquations inOrgEqns;
  output BackendDAE.Variables outVars;
  output BackendDAE.EquationArray outEqns;
  output list<Integer> outChangedVars;
  output BackendDAE.ConstraintEquations outOrgEqns;
protected
  Integer eqIdx;
  BackendDAE.Equation eqOrig, eqDiff;
  tuple<Integer, Option<BackendDAE.Equation>, BackendDAE.Equation> eqTpl;
algorithm
  outVars := vars;
  outEqns := eqns;
  outChangedVars := inChangedVars;
  outOrgEqns := inOrgEqns;
  for eqTpl in inEqnTplLst loop
    if isSome(Util.tuple32(eqTpl)) then
      // replace der-calls with the derivatives
      (eqIdx, SOME(eqDiff), eqOrig) := eqTpl;
      (eqDiff, _) := BackendEquation.traverseExpsOfEquation(eqDiff, replaceStateOrderExp, outVars);
      // change the variable types (algebraic -> state, 1.der -> 2.der, ...)
      (eqDiff, (_, (outVars, outEqns, outChangedVars, _, _, _))) := BackendEquation.traverseExpsOfEquation(eqDiff, Expression.traverseSubexpressionsHelper, (changeDerVariablesToStatesFinder, (outVars, outEqns, outChangedVars, eqIdx, imapIncRowEqn, mt)));
        if Flags.isSet(Flags.BLT_DUMP) then
          debugdifferentiateEqns((eqOrig, eqDiff, eqIdx));
        end if;
      outEqns := BackendEquation.setAtIndex(outEqns, eqIdx, eqDiff);
      //collect original equations
      outOrgEqns := addOrgEqn(eqIdx, BackendEquation.removeDiscreteElements(eqOrig), outOrgEqns);
    end if;
  end for;
end replaceDifferentiatedEqns;

protected function replaceStateOrderExp
  input DAE.Exp inExp;
  input BackendDAE.Variables inVars;
  output DAE.Exp e;
  output BackendDAE.Variables vars;
algorithm
  (e, vars) := Expression.traverseExpTopDown(inExp, replaceStateOrderExpFinder, inVars);
end replaceStateOrderExp;

protected function replaceStateOrderExpFinder
"author: Frenkel TUD 2011-05 "
  input DAE.Exp inExp;
  input BackendDAE.Variables inVars;
  output DAE.Exp outExp;
  output Boolean cont;
  output BackendDAE.Variables outVars;
algorithm
  (outExp,cont,outVars) := matchcontinue (inExp,inVars)
    local
      DAE.Exp e;
      BackendDAE.Variables vars;
      DAE.ComponentRef dcr,cr;
      DAE.CallAttributes attr;
      Integer index;
      //if der(x) = y, replace all der(x) with y
     case (DAE.CALL(path = Absyn.IDENT(name = "der"),expLst = {DAE.CREF(componentRef = cr)}),vars)
      algorithm
        (BackendDAE.VAR(varKind=BackendDAE.STATE(derName=SOME(dcr))),_) := BackendVariable.getVarSingle(cr,vars);
        e := Expression.crefExp(dcr);
      then
        (e,false,vars);
     case (DAE.CALL(path = Absyn.IDENT(name = "der"),expLst = {DAE.CREF(componentRef = cr),DAE.ICONST(index)},attr=attr),vars)
      algorithm
        true := intEq(index,2);
        (BackendDAE.VAR(varKind=BackendDAE.STATE(derName=SOME(dcr))),_) := BackendVariable.getVarSingle(cr,vars);
        e := Expression.crefExp(dcr);
      then
        (DAE.CALL(Absyn.IDENT("der"),{e},attr),false,vars);
     case (DAE.CALL(path = Absyn.IDENT(name = "der"),expLst = {DAE.CALL(path = Absyn.IDENT(name = "der"),expLst = {DAE.CREF(componentRef = cr)})},attr=attr),vars)
      algorithm
        (BackendDAE.VAR(varKind=BackendDAE.STATE(derName=SOME(dcr))),_) := BackendVariable.getVarSingle(cr,vars);
        e := Expression.crefExp(dcr);
      then
        (DAE.CALL(Absyn.IDENT("der"),{e},attr),false,vars);
     case (e,vars) then (e,true,vars);
  end matchcontinue;
end replaceStateOrderExpFinder;

protected function statesWithUnusedDerivative
"author Frenkel TUD 2012-11
  add to iAcc all states with no positiv rows in mt"
  input Integer state;
  input BackendDAE.AdjacencyMatrix mt;
  input list<Integer> iAcc;
  output list<Integer> oAcc;
algorithm
  oAcc := matchcontinue state
    case _
      algorithm
        true := List.all(mt[state], function intLt(i2 = 0));
      then
        state::iAcc;
    else iAcc;
  end matchcontinue;
end statesWithUnusedDerivative;

protected function isStateonIndex
  input Integer index;
  input BackendDAE.Variables vars;
  output Boolean b;
protected
  BackendDAE.Var v;
algorithm
  v := BackendVariable.getVarAt(vars,index);
  b := BackendVariable.isStateVar(v);
end isStateonIndex;

protected function handleundifferntiableMSSLst
"author: Frenkel TUD 2012-12
  handle list of undifferentiatable equations for
  Pantelides index reduction method."
  input list<tuple<list<Integer>,list<Integer>,list<Integer>>> iNotDiffableMSS;
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input array<Integer> inAss1;
  input array<Integer> inAss2;
  input BackendDAE.StructurallySingularSystemHandlerArg iArg;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output array<Integer> outAss1;
  output array<Integer> outAss2;
  output BackendDAE.StructurallySingularSystemHandlerArg oArg;
algorithm
  (osyst,oshared,outAss1,outAss2,oArg):=
  match (iNotDiffableMSS, inSystem, iArg)
    local
      list<tuple<list<Integer>,list<Integer>,list<Integer>>> notDiffableMSS;
      list<Integer> unassignedEqns,unassignedStates,eqns,ilst;
      BackendDAE.Variables v;
      BackendDAE.EqSystem syst;
      BackendDAE.Shared shared;
      BackendDAE.StateOrder so;
      BackendDAE.ConstraintEquations orgEqnsLst;
      array<list<Integer>> mapEqnIncRow;
      array<Integer> mapIncRowEqn;
      Integer noofeqns;
      BackendDAE.StructurallySingularSystemHandlerArg arg;
      BackendDAE.AdjacencyMatrixT mt;
      array<Integer> ass1,ass2;
    case ({}, _, _)
      then (inSystem,inShared,inAss1,inAss2,iArg);
    case ((eqns,unassignedStates,unassignedEqns)::notDiffableMSS, BackendDAE.EQSYSTEM(orderedVars=v,mT=SOME(mt)), (so,orgEqnsLst,mapEqnIncRow,mapIncRowEqn,noofeqns))
      algorithm
        if Flags.isSet(Flags.BLT_DUMP) then
          print("not differentiable minimal singular subset:\n");
          print("unassignedEqns:\n");
          BackendDump.debuglst(unassignedEqns, intString, ", ", "\n");
          print("unassignedStates:\n");
          BackendDump.debuglst(unassignedStates,intString, ", ", "\n");
        end if;
        ilst := List.fold1(unassignedStates, statesWithUnusedDerivative, mt, {});
        ilst := List.select1(ilst, isStateonIndex, v);
        // check also initial equations (this could be done also once before)
        (_,(ilst,_)) := BackendDAEUtil.traverseBackendDAEExpsEqns(BackendEquation.getInitialEqnsFromShared(inShared),Expression.traverseSubexpressionsHelper,(searchDerivativesExp,(ilst,v)));
        if Flags.isSet(Flags.BLT_DUMP) then
          print("states without used derivative:\n");
          BackendDump.debuglst(ilst,intString,", ","\n");
        end if;
        (syst,shared,ass1,ass2,so,orgEqnsLst,mapEqnIncRow,mapIncRowEqn) :=
          handleundifferntiableMSS(intLe(listLength(ilst),listLength(unassignedEqns)),ilst,eqns,unassignedStates,unassignedEqns,inSystem,inShared,inAss1,inAss2,so,orgEqnsLst,mapEqnIncRow,mapIncRowEqn);
        (syst,shared,ass1,ass2,arg) := handleundifferntiableMSSLst(notDiffableMSS,syst,shared,ass1,ass2,(so,orgEqnsLst,mapEqnIncRow,mapIncRowEqn,noofeqns));
      then
        (syst,shared,ass1,ass2,arg);
  end match;
end handleundifferntiableMSSLst;

protected function handleundifferntiableMSS
"author: Frenkel TUD 2012-11
  try to solve a undifferentiable MSS."
  input Boolean b "true if length(unassignedEqns) == length(statesWithUnusedDerivative)";
  input list<Integer> statesWithUnusedDer;
  input list<Integer> inEqns;
  input list<Integer> unassignedStates;
  input list<Integer> unassignedEqns;
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input array<Integer> inAss1;
  input array<Integer> inAss2;
  input BackendDAE.StateOrder inStateOrd;
  input BackendDAE.ConstraintEquations inOrgEqnsLst;
  input array<list<Integer>> imapEqnIncRow;
  input array<Integer> imapIncRowEqn;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output array<Integer> outAss1;
  output array<Integer> outAss2;
  output BackendDAE.StateOrder outStateOrd;
  output BackendDAE.ConstraintEquations outOrgEqnsLst;
  output array<list<Integer>> omapEqnIncRow;
  output array<Integer> omapIncRowEqn;
algorithm
  (osyst,oshared,outAss1,outAss2,outStateOrd,outOrgEqnsLst,omapEqnIncRow,omapIncRowEqn):=
  matchcontinue (b, statesWithUnusedDer, inSystem)
    local
      Integer i;
      BackendDAE.EquationArray eqns;
      list<Integer> ilst, eqnslst, eqnslst1;
      BackendDAE.Variables v;
      BackendDAE.AdjacencyMatrix m;
      BackendDAE.AdjacencyMatrix mt;
      BackendDAE.EqSystem syst;
      array<Integer> ass1, ass2, mapIncRowEqn;
      array<list<Integer>> mapEqnIncRow;
      list<BackendDAE.Var> varlst;
      BackendDAE.Var var;
      AvlTreePathFunction.Tree funcs;
    // 1th try to replace final parameter
    case (_, _, syst as BackendDAE.EQSYSTEM(m=SOME(_), mT=SOME(_)))
      algorithm
        (eqns, eqnslst as _::_, _) := List.fold1( inEqns, replaceFinalVars, BackendVariable.daeGlobalKnownVars(inShared),
                                                   (syst.orderedEqs, {}, BackendVarTransform.emptyReplacements()));
        syst.orderedEqs := eqns;
        // unassign changed equations and assigned vars
        eqnslst1 := List.flatten(List.map1r(eqnslst, arrayGet, imapEqnIncRow));
        ilst := List.map1r(eqnslst1, arrayGet, inAss2);
        ilst := List.select1(ilst, intGt, 0);
        ass2 := List.fold1r(eqnslst1, arrayUpdate, -1, inAss2);
        ass1 := List.fold1r(ilst, arrayUpdate, -1, inAss1);
        // update AdjacencyMatrix
        if Flags.isSet(Flags.BLT_DUMP) then
          print("Replaced final Parameter in Eqns\n");
          print("Update Adjacency Matrix: ");
          BackendDump.debuglst(eqnslst, intString, " ", "\n");
        end if;
        funcs := BackendDAEUtil.getFunctions(inShared);
        (syst, mapEqnIncRow, mapIncRowEqn) :=
            BackendDAEUtil.updateAdjacencyMatrixScalar(syst, BackendDAE.SOLVABLE(), SOME(funcs), eqnslst, imapEqnIncRow, imapIncRowEqn, BackendDAEUtil.isInitializationDAE(inShared));
      then
        (syst, inShared, ass1, ass2, inStateOrd, inOrgEqnsLst, mapEqnIncRow, mapIncRowEqn);

    // if size of unmatched eqns is equal to size of states without used derivative change all to algebraic
    case (true, _::_, syst as BackendDAE.EQSYSTEM(orderedVars=v, m=SOME(m), mT=SOME(mt)))
      algorithm
        // change varKind
        varlst := List.map1r(statesWithUnusedDer,BackendVariable.getVarAt,v);
        if Flags.isSet(Flags.BLT_DUMP) then
          print("Change varKind to algebraic for\n");
          BackendDump.printVarList(varlst);
        end if;
        varlst := BackendVariable.setVarsKind(varlst, BackendDAE.VARIABLE());
        syst.orderedVars := BackendVariable.addVars(varlst, syst.orderedVars);
        // update AdjacencyMatrix
        eqnslst1 := collectVarEqns(statesWithUnusedDer, mt, arrayLength(mt), arrayLength(m));
        eqnslst1 := List.map1r(eqnslst1, arrayGet, imapIncRowEqn);
        if Flags.isSet(Flags.BLT_DUMP) then
          print("Update Adjacency Matrix: ");
          BackendDump.debuglst(eqnslst1,intString," ","\n");
        end if;
        funcs := BackendDAEUtil.getFunctions(inShared);
        (syst,mapEqnIncRow,mapIncRowEqn) := BackendDAEUtil.updateAdjacencyMatrixScalar(syst, BackendDAE.SOLVABLE(), SOME(funcs), eqnslst1, imapEqnIncRow, imapIncRowEqn, BackendDAEUtil.isInitializationDAE(inShared));
      then
        (syst,inShared,inAss1,inAss2,inStateOrd,inOrgEqnsLst,mapEqnIncRow,mapIncRowEqn);

/* Debugging case
    case (false,_,_,_,_,BackendDAE.EQSYSTEM(v,eqns,SOME(m),SOME(mt),matching,stateSets))
      algorithm
        varlst = BackendEquation.equationsLstVars(notDiffedEquations,v);
        varlst = List.select(varlst,BackendVariable.isStateVar);
        fcall(Flags.BLT_DUMP, print, "state vars of undiffed Eqns\n");
        fcall(Flags.BLT_DUMP, BackendDump.printVarList, varlst);

        syst = BackendDAEUtil.setEqSystMatching(inSystem,BackendDAE.MATCHING(inAss1,inAss2,{}));
        dumpSystemGraphML(syst,inShared,NONE(),"test.graphml");
      then
        fail();
*/

    // if size of unmatched eqns is not equal to size of states without used derivative change first to algebraic
    // until I have a better sulution
    case (false, i::ilst, syst as BackendDAE.EQSYSTEM(orderedVars=v, m=SOME(m), mT=SOME(mt)))
      algorithm
        // change varKind
        var := BackendVariable.getVarAt(v,i);
        varlst := {var};
        if Flags.isSet(Flags.BLT_DUMP) then
          print("Change varKind to algebraic for\n");
          BackendDump.printVarList(varlst);
        end if;
        varlst := BackendVariable.setVarsKind(varlst,BackendDAE.VARIABLE());
        syst.orderedVars := BackendVariable.addVars(varlst, v);
        if Flags.isSet(Flags.BLT_DUMP) then
          varlst := List.map1r(ilst, BackendVariable.getVarAt, v);
          print("Other Candidates are\n");
          BackendDump.printVarList(varlst);
        end if;
        // update AdjacencyMatrix
        eqnslst1 := collectVarEqns({i}, mt, arrayLength(mt), arrayLength(m));
        eqnslst1 := List.map1r(eqnslst1, arrayGet, imapIncRowEqn);
        if Flags.isSet(Flags.BLT_DUMP) then
          print("Update Adjacency Matrix: ");
          BackendDump.debuglst(eqnslst1,intString," ","\n");
        end if;
        funcs := BackendDAEUtil.getFunctions(inShared);
        (syst,mapEqnIncRow,mapIncRowEqn) := BackendDAEUtil.updateAdjacencyMatrixScalar(syst, BackendDAE.SOLVABLE(), SOME(funcs), eqnslst1, imapEqnIncRow, imapIncRowEqn, BackendDAEUtil.isInitializationDAE(inShared));
      then
        (syst,inShared,inAss1,inAss2,inStateOrd,inOrgEqnsLst,mapEqnIncRow,mapIncRowEqn);

    // if no state with unused derivative is in the set check global
    case (_, {}, BackendDAE.EQSYSTEM(orderedVars=v, m=SOME(_), mT=SOME(mt)))
      algorithm
        ilst := Matching.getUnassigned(BackendVariable.varsSize(v), inAss1, {});
        ilst := List.fold1(ilst, statesWithUnusedDerivative, mt, {});
        varlst := List.map1r(ilst,BackendVariable.getVarAt,v);
        // check also initial equations (this could be done alse once before
        (_,(ilst,_)) := BackendDAEUtil.traverseBackendDAEExpsEqns(BackendEquation.getInitialEqnsFromShared(inShared),Expression.traverseSubexpressionsHelper,(searchDerivativesExp,(ilst,v)));
        // check if there are states with unused derivative
        _::_ := ilst;
        if Flags.isSet(Flags.BLT_DUMP) then
          print("All unassignedStates without Derivative: " + stringDelimitList(List.map(ilst,intString),", ")  + "\n");
          BackendDump.printVarList(varlst);
        end if;
        (syst,oshared,outAss1,outAss2,outStateOrd,outOrgEqnsLst,omapEqnIncRow,omapIncRowEqn) := handleundifferntiableMSS(intLe(listLength(ilst),listLength(unassignedEqns)),ilst,inEqns,unassignedStates,unassignedEqns,inSystem,inShared,inAss1,inAss2,inStateOrd,inOrgEqnsLst,imapEqnIncRow,imapIncRowEqn);
      then
        (syst,oshared,outAss1,outAss2,outStateOrd,outOrgEqnsLst,omapEqnIncRow,omapIncRowEqn);

    case (_, _, BackendDAE.EQSYSTEM(orderedVars=v, m=SOME(_), mT=SOME(_)))
      algorithm
        varlst := List.map1r(unassignedStates,BackendVariable.getVarAt,v);
        if Flags.isSet(Flags.BLT_DUMP) then
          print("unassignedStates\n");
          BackendDump.printVarList(varlst);
        end if;

        //  syst = BackendDAEUtil.setEqSystMatching(inSystem,BackendDAE.MATCHING(inAss1,inAss2,{}));
        //  dumpSystemGraphML(syst,inShared,NONE(),"IndexReductionFailed.graphml");
      then
        fail();
  end matchcontinue;
end handleundifferntiableMSS;

protected function replaceFinalVars
  input Integer e;
  input BackendDAE.Variables vars;
  input tuple<BackendDAE.EquationArray, list<Integer>, BackendVarTransform.VariableReplacements> inTpl;
  output tuple<BackendDAE.EquationArray, list<Integer>, BackendVarTransform.VariableReplacements> outTpl;
protected
  BackendDAE.EquationArray eqns;
  list<Integer> changedEqns;
  BackendDAE.Equation eqn;
  Boolean b;
  BackendVarTransform.VariableReplacements repl;
algorithm
  (eqns, changedEqns, repl) := inTpl;
  // get the equation
  eqn := BackendEquation.get(eqns, e);
  // reaplace final vars
  (eqn, (_, b, repl)) := BackendEquation.traverseExpsOfEquation(eqn, replaceFinalVarsEqn, (vars, false, repl));
  // if replaced set eqn
  eqns := if b then BackendEquation.setAtIndex(eqns, e, eqn) else eqns;
  changedEqns := List.consOnTrue(b, e, changedEqns);
  outTpl := (eqns, changedEqns, repl);
end replaceFinalVars;

protected function replaceFinalVarsEqn
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables,Boolean,BackendVarTransform.VariableReplacements> inTpl;
  output DAE.Exp e;
  output tuple<BackendDAE.Variables,Boolean,BackendVarTransform.VariableReplacements> tpl;
protected
  Boolean b;
algorithm
  (e,tpl as (_,b,_)) := Expression.traverseExpBottomUp(inExp,replaceFinalVarsExp,inTpl);
  (e,_) := ExpressionSimplify.condsimplify(b,e);
end replaceFinalVarsEqn;

protected function replaceFinalVarsExp "
Author: Frenkel TUD 2012-11
replace final parameter."
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables,Boolean,BackendVarTransform.VariableReplacements> inTpl;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables,Boolean,BackendVarTransform.VariableReplacements> outTpl;
algorithm
  (outExp,outTpl) := matchcontinue (inExp,inTpl)
    local
      BackendDAE.Variables vars;
      DAE.ComponentRef cr;
      list<BackendDAE.Var> vlst;
      DAE.Exp e,e2;
      BackendVarTransform.VariableReplacements repl;

    case (e as DAE.CREF(componentRef=cr), (vars,_,repl))
      algorithm
        (vlst as _::_,_) := BackendVariable.getVar(cr,vars);
        (repl,true) := List.fold20(vlst,replaceFinalVarsGetExp,repl,false);
        (e2,true) := BackendVarTransform.replaceExp(e,repl,NONE());
      then (e2, (vars,true,repl));
    else (inExp,inTpl);
  end matchcontinue;
end replaceFinalVarsExp;

protected function replaceFinalVarsGetExp
"author: Frenkel TUD 2012-11"
 input BackendDAE.Var inVar;
 input output BackendVarTransform.VariableReplacements repl;
 input output Boolean b;
algorithm
  (repl, b) := matchcontinue inVar
    local
      BackendVarTransform.VariableReplacements repl1;
      DAE.ComponentRef cr;
      Option< .DAE.VariableAttributes> values;
      DAE.Exp exp;

    case BackendDAE.VAR(varName=cr,bindExp=SOME(exp))
      guard BackendVariable.isFinalVar(inVar)
      algorithm
        repl1 := BackendVarTransform.addReplacement(repl,cr,exp,NONE());
    then
      (repl1,true);

    case BackendDAE.VAR(varName=cr,bindExp=NONE(),values=values)
      guard BackendVariable.isFinalVar(inVar)
      algorithm
        exp := DAEUtil.getStartAttrFail(values);
        repl1 := BackendVarTransform.addReplacement(repl,cr,exp,NONE());
    then
      (repl1,true);

    else (repl, b);
  end matchcontinue;
end replaceFinalVarsGetExp;

public function getStructurallySingularSystemHandlerArg
"author: Frenkel TUD 2012-04
  return initial the StructurallySingularSystemHandlerArg."
  input BackendDAE.EqSystem inSystem "updates the state differentation indexes";
  input BackendDAE.Shared inShared;
  input array<list<Integer>> mapEqnIncRow;
  input array<Integer> mapIncRowEqn;
  output BackendDAE.StructurallySingularSystemHandlerArg outArg;
protected
  HashTableCG.HashTable ht;
  HashTable3.HashTable dht;
  BackendDAE.StateOrder so;
  BackendDAE.EquationArray eqns;
  Integer count;
algorithm
  if Config.getIndexReductionMethod()=="uode" then
    // Disabled state selection, so do not allocate expensive tables
    so := BackendDAE.NOSTATEORDER();
  else
    // Get a rough count of number of states before allocating the table
    // TODO: Only allocate the table once and clear it for each new matching. Currently, the same variables are allocated over and over again.
    count := integer(/* 8/3 determined by scientifically guessing */ (8/3)*BackendVariable.getNumStateVarFromVariables(inSystem.orderedVars));
    if count==0 then
      so := BackendDAE.NOSTATEORDER();
    else
      ht := HashTableCG.emptyHashTableSized(count);
      dht := HashTable3.emptyHashTableSized(count);
      so := BackendDAE.STATEORDER(ht,dht);
    end if;
  end if;
  eqns := BackendEquation.getEqnsFromEqSystem(inSystem);
  outArg := (so,arrayCreate(BackendEquation.getNumberOfEquations(eqns),{}),mapEqnIncRow,mapIncRowEqn,BackendEquation.getNumberOfEquations(eqns));
end getStructurallySingularSystemHandlerArg;

// =============================================================================
// No State deselection Method.
// use the index 1/0 system as it is
// =============================================================================

public function noStateDeselection "author: Frenkel TUD 2012-04
  use the index 1/0 system as it is"
  input BackendDAE.BackendDAE inDAE;
  input list<Option<BackendDAE.StructurallySingularSystemHandlerArg>> inArgs;
  output BackendDAE.BackendDAE outDAE;
algorithm
  outDAE := inDAE;
end noStateDeselection;

// =============================================================================
// dynamic state selection method
// see
// - Mattsson, S.E.; Söderlind, G.: A new technique for solving high-index differential-algebraic equations using dummy derivatives, Computer-Aided Control System Design, 1992. (CACSD),1992 IEEE Symposium on , pp.218-224, 17-19 Mar 1992
// - Mattsson, S.E.; Olsson, H; Elmqviste, H. Dynamic Selection of States in Dymola. In: Proceedings of the Modelica Workshop 2000, Lund, Sweden, Modelica Association, 23-24 Oct. 2000.
// - Mattsson, S.; Söderlind, G.: Index reduction in differential-Algebraic equations using dummy derivatives, SIAM J. Sci. Comput. 14, 677-692, 1993.
// =============================================================================

public function dynamicStateSelection
  input BackendDAE.BackendDAE inDAE;
  input list<Option<BackendDAE.StructurallySingularSystemHandlerArg>> inArgs;
  output BackendDAE.BackendDAE outDAE;
protected
  list<BackendDAE.EqSystem> systs;
  BackendDAE.Shared shared;
  HashTableCrIntToExp.HashTable ht;
algorithm
  BackendDAE.DAE(systs, shared) := inDAE;
  // do state selection
  ht := HashTableCrIntToExp.emptyHashTable();
  (systs, shared, ht) := dynamicStateSelection_mapEqsystem(systs, shared, inArgs, 1, ht);
  if intGt(BaseHashTable.hashTableCurrentSize(ht), 0) then
    for syst in systs loop
      BackendDAEUtil.traverseBackendDAEExpsEqns(syst.removedEqs, Expression.traverseSubexpressionsHelper,
                                                (replaceDummyDerivativesExp, ht));
    end for;
    replaceDummyDerivativesShared(shared, ht);
  end if;
  outDAE := BackendDAE.DAE(systs, shared);
end dynamicStateSelection;

protected function dynamicStateSelection_mapEqsystem
"Run the state selection Algorithm."
  input list<BackendDAE.EqSystem> isysts;
  input BackendDAE.Shared inShared;
  input list<Option<BackendDAE.StructurallySingularSystemHandlerArg>> iargs;
  input Integer setIndex;
  input HashTableCrIntToExp.HashTable iHt;
  output list<BackendDAE.EqSystem> osysts = {};
  output BackendDAE.Shared oshared = inShared;
  output HashTableCrIntToExp.HashTable oHt = iHt;
protected
  BackendDAE.EqSystem syst_;
  Option<BackendDAE.StructurallySingularSystemHandlerArg> oarg;
  BackendDAE.StructurallySingularSystemHandlerArg arg;
  list<Option<BackendDAE.StructurallySingularSystemHandlerArg>> args = iargs;
  Integer index = setIndex;
algorithm
  for syst in isysts loop
    oarg :: args := args;
    if isSome(oarg) then
       SOME(arg) := oarg;
      (syst_, oshared, oHt, index) := dynamicStateSelectionWork(syst, oshared, arg, oHt, index);
       osysts := syst_ :: osysts;
    else
      osysts := syst :: osysts;
    end if;
  end for;
  osysts := MetaModelica.Dangerous.listReverseInPlace(osysts);
end dynamicStateSelection_mapEqsystem;

protected function dynamicStateSelectionWork
"author: Frenkel TUD 2012-04
  dynamic state deselect of the system."
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input BackendDAE.StructurallySingularSystemHandlerArg inArg;
  input HashTableCrIntToExp.HashTable iHt;
  input Integer iSetIndex;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output HashTableCrIntToExp.HashTable oHt;
  output Integer oSetIndex=iSetIndex;
protected
  BackendDAE.StateOrder so;
  BackendDAE.ConstraintEquations orgEqnsLst;
  array<list<Integer>> mapEqnIncRow;
  array<Integer> mapIncRowEqn;
  BackendDAE.Variables vars;
  AvlTreePathFunction.Tree funcs;
  Integer numFreeStates,numOrgEqs;
algorithm
  (so,orgEqnsLst,mapEqnIncRow,mapIncRowEqn,_) := inArg;
  if Array.all(orgEqnsLst, listEmpty) then
    // no state selection necessary (OrgEqnsLst is Empty)
    osyst := inSystem;
    oshared := inShared;
    oHt := iHt;
  else
  try
    // do state selection
    BackendDAE.EQSYSTEM(orderedVars=vars) := inSystem;
    BackendDAE.SHARED(functionTree=funcs) := inShared;
    // do late Inline also in orgeqnslst
    orgEqnsLst := inlineOrgEqns(orgEqnsLst,(SOME(funcs),{DAE.NORM_INLINE(), DAE.AFTER_INDEX_RED_INLINE()}));
    if Flags.isSet(Flags.BLT_DUMP) then
      print("########################### STATE SELECTION ###########################\n");
    end if;
    // geth the number of states without stateSelect.always (free states), if the number of differentiated equations is equal to the number of free states no selection is necessary

    numFreeStates := BackendVariable.traverseBackendDAEVars(vars,countStateCandidates,0);
    //numNeverStates := BackendVariable.traverseBackendDAEVars(vars,countStateCandidatesWithNever,0);
    numOrgEqs := countOrgEqns(orgEqnsLst,0);
    //print("got "+ intString(numNeverStates) + " never states and " +  intString(numFreeStates)+" free states and "+intString(numOrgEqs)+" orgeqns.\n");

    // select dummy states
    (osyst,oshared,oHt,oSetIndex) := selectStates(numFreeStates,numOrgEqs,inSystem,inShared,so,orgEqnsLst,mapEqnIncRow,mapIncRowEqn,iHt,iSetIndex);
  else
    Error.addMessage(Error.INTERNAL_ERROR, {"- IndexReduction.dynamicStateSelectionWork failed!"});
    fail();
  end try;
  end if;

end dynamicStateSelectionWork;

protected function countStateCandidates
"author: Frenkel TUD 2013-01
  count the number of states in variables"
  input BackendDAE.Var inVar;
  input Integer inCount;
  output BackendDAE.Var outVar = inVar;
  output Integer outCount;
algorithm
  outCount := match inVar
    local
      Integer diffcount,statecount;
      Boolean b;
    case BackendDAE.VAR(varKind=BackendDAE.STATE(index=1))
      algorithm
        // do not count states with stateSelect.always
        b := BackendVariable.varStateSelectAlways(inVar);
        statecount := if not b then inCount+1 else inCount;
      then statecount;

    case BackendDAE.VAR(varKind=BackendDAE.STATE(derName=SOME(_)))
      algorithm
        // do not count states with stateSelect.always, but ignore only higest state
        b := BackendVariable.varStateSelectAlways(inVar);
        statecount := if b then inCount+1 else inCount;
      then statecount;

    case BackendDAE.VAR(varKind=BackendDAE.STATE(index=diffcount,derName=NONE()))
      algorithm
        statecount := diffcount + inCount;
        // do not count states with stateSelect.always, but ignore only higest state
        b := BackendVariable.varStateSelectAlways(inVar);
        statecount := if b then statecount-1 else statecount;
      then statecount;

    else inCount;
  end match;
end countStateCandidates;

protected function countOrgEqns
"author: Frenkel TUD 2012-06
  return the number of orgens."
  input BackendDAE.ConstraintEquations inOrgEqns;
  input Integer iCount;
  output Integer oCount = iCount;
protected
  list<BackendDAE.Equation> orgeqns;
  Integer size, numEqs, e;
algorithm
  numEqs := arrayLength(inOrgEqns);
  for e in 1:numEqs loop
    orgeqns := arrayGet(inOrgEqns,e);
    size := BackendEquation.equationLstSize(orgeqns);
    oCount := oCount + size;
  end for;
end countOrgEqns;

protected function inlineOrgEqns
"author: Frenkel TUD 2012-08
  add an equation to the ConstrainEquations."
  input BackendDAE.ConstraintEquations inOrgEqns;
  input Inline.Functiontuple inA;
  output BackendDAE.ConstraintEquations outOrgEqns;
  replaceable type Type_a subtypeof Any;
protected
  list<BackendDAE.Equation> orgeqns;
  Integer e, numEqs;
algorithm
  outOrgEqns := inOrgEqns;
  numEqs := arrayLength(inOrgEqns);
  for e in 1:numEqs loop
   orgeqns := arrayGet(inOrgEqns,e);
    (orgeqns,_) := BackendInline.inlineEqs(orgeqns, inA,{},false);
     arrayUpdate(outOrgEqns,e,orgeqns);
  end for;
  //outOrgEqns := listReverse(outOrgEqns);
end inlineOrgEqns;

protected function replaceDerStatesStatesExp
"author: Frenkel TUD 2012-06
  helper for replaceDerStatesStates.
  replaces all der(x) with dx"
  input DAE.Exp inExp;
  input BackendDAE.StateOrder inOrder;
  output DAE.Exp outExp;
  output BackendDAE.StateOrder outOrder;
algorithm
  (outExp,outOrder) := matchcontinue (inExp,inOrder)
    local
      BackendDAE.StateOrder so;
      DAE.Exp e;
      DAE.ComponentRef cr,dcr;
    // replace it
    case (DAE.CALL(path = Absyn.IDENT(name = "der"),expLst={DAE.CREF(componentRef = cr)}),so)
      algorithm
        dcr := getStateOrder(cr,so);
        e := Expression.crefExp(dcr);
      then
        (e,so);
    else (inExp,inOrder);
  end matchcontinue;
end replaceDerStatesStatesExp;

protected function highestOrderDerivatives
"author: Frenkel TUD 2012-05
  collect all highest order derivatives from ODE"
  input BackendDAE.Variables v;
  input BackendDAE.StateOrder iSo;
  output list<BackendDAE.Var> outVars;
  output BackendDAE.StateOrder oSo;
algorithm
  (oSo,_,outVars) := BackendVariable.traverseBackendDAEVars(v,traversinghighestOrderDerivativesFinder,(iSo,v,{}));
end highestOrderDerivatives;

protected function traversinghighestOrderDerivativesFinder "helper for highestOrderDerivatives"
 input BackendDAE.Var inVar;
 input tuple<BackendDAE.StateOrder,BackendDAE.Variables,list<BackendDAE.Var>> inTpl;
 output BackendDAE.Var outVar;
 output tuple<BackendDAE.StateOrder,BackendDAE.Variables,list<BackendDAE.Var>> outTpl;
algorithm
  (outVar,outTpl) := matchcontinue (inVar,inTpl)
    local
      BackendDAE.Var v;
      DAE.ComponentRef cr,dcr;
      BackendDAE.StateOrder so;
      BackendDAE.Variables vars;
      list<BackendDAE.Var> varlst;
      Boolean b;
    case (v as BackendDAE.VAR(varKind=BackendDAE.STATE(derName=NONE())),(so,vars,varlst))
      then (v,(so,vars,v::varlst));
     case (v as BackendDAE.VAR(varName=cr,varKind=BackendDAE.STATE(derName=SOME(dcr))),(so,vars,varlst))
      algorithm
        b := BackendVariable.isState(dcr,vars);
        varlst := List.consOnTrue(not b, v, varlst);
        so := addStateOrder(cr, dcr, so);
      then (v,(so,vars,varlst));
    else (inVar,inTpl);
  end matchcontinue;
end traversinghighestOrderDerivativesFinder;

protected function getVar
"author: Frnekel TUD 2012-05
  helper for traversinglowerOrderDerivativesFinder"
  input DAE.ComponentRef cr;
  input BackendDAE.Variables vars;
  output BackendDAE.Var v;
algorithm
  (v,_) := BackendVariable.getVarSingle(cr,vars);
end getVar;

protected type StateSets = list<tuple<Integer,Integer,Integer,Integer,list<BackendDAE.Var>,list<BackendDAE.Equation>,list<BackendDAE.Var>,list<BackendDAE.Equation>>> "Level,nStates,nStateCandidates,nUnassignedEquations,StateCandidates,ConstraintEqns,OtherVars,OtherEqns";

protected function reduceStateSets
  "Replaces the state sets with fixed dummy states for the dummy derivatives
   method: removes the state candidates of the sets from the dummy states
   and adds the dummy states selected from each set."
  input StateSets iTplLst;
  input list<BackendDAE.Var> idummyStates "static dummy states and all state candidates of the sets";
  output list<BackendDAE.Var> odummyStates = idummyStates;
protected
  list<BackendDAE.Var> stateCandidates;
algorithm
  for tpl in iTplLst loop
    (_,_,_,_,stateCandidates,_,_,_) := tpl;
    odummyStates := List.setDifferenceOnTrue(odummyStates, stateCandidates, BackendVariable.varEqual);
  end for;
  odummyStates := listAppend(reduceStateSets2(iTplLst), odummyStates);
end reduceStateSets;

protected function reduceStateSets2
  input StateSets iTplLst;
  output list<BackendDAE.Var> dummyStates = {};
protected
  tuple<Integer,Integer,Integer,Integer,list<BackendDAE.Var>,list<BackendDAE.Equation>,list<BackendDAE.Var>,list<BackendDAE.Equation>> tpl;
  Integer rang, nStateCandidates, nUnassignedEquations;
  list<BackendDAE.Var> stateCandidates;
algorithm
  for tpl in iTplLst loop
    (_,_,nStateCandidates,nUnassignedEquations,stateCandidates,_,_,_) := tpl;
    rang := nStateCandidates - nUnassignedEquations;
    (_,stateCandidates) := List.split(stateCandidates, rang);
    dummyStates := listAppend(stateCandidates, dummyStates);
  end for;
end reduceStateSets2;


protected function addStateSets
"author: Frenkel TUD 2013-01
  add the found state set to the system"
  input StateSets iTplLst;
  input Integer iSetIndex;
  input BackendDAE.EqSystem inSystem;
  output Integer oSetIndex=iSetIndex;
  output BackendDAE.EqSystem oSystem;
algorithm
  (oSetIndex,oSystem) := match(iTplLst,inSystem)
    local
      BackendDAE.EqSystem syst;
      Integer setIndex;
      BackendDAE.EquationArray eqs;
      BackendDAE.Variables vars;
      BackendDAE.StateSets stateSets;
    case ({},_) then (iSetIndex,inSystem);
    case (_::_, syst)
      algorithm
        (setIndex, vars, eqs, stateSets) :=
          generateStateSets(iTplLst, iSetIndex, syst.orderedVars, syst.orderedEqs, syst.stateSets);
        syst.orderedVars := vars;
        syst.orderedEqs := eqs;
        syst.stateSets := stateSets;
      then
        (setIndex, syst);
  end match;
end addStateSets;

protected function generateStateSets
"author: Frenkel TUD 2013-01
  generate the found state sets for the system"
  input StateSets iTplLst "level,nStates,nStateCandidates,nUnassignedEquations,StateCandidates,ConstraintEqns,OtherVars,OtherEqns";
  input Integer iSetIndex;
  input BackendDAE.Variables iVars;
  input BackendDAE.EquationArray iEqns;
  input BackendDAE.StateSets iStateSets;
  output Integer oSetIndex = iSetIndex;
  output BackendDAE.Variables oVars = iVars;
  output BackendDAE.EquationArray oEqns = iEqns;
  output BackendDAE.StateSets oStateSets = iStateSets;
protected
 tuple<Integer,Integer,Integer,Integer,list<BackendDAE.Var>,list<BackendDAE.Equation>,list<BackendDAE.Var>,list<BackendDAE.Equation>> tpl;
 list<BackendDAE.Var> setVars,aVars,varJ,otherVars,stateCandidates;
 list<DAE.ComponentRef> crset;
 DAE.ComponentRef crA,crJ;
 DAE.Type tp, tyExpCrStates;
 Integer rang,nStateCandidates,nUnassignedEquations,level;
 Option<Integer> recordSize;

 DAE.Exp expcrA,mulAstates,mulAdstates,expset,expderset,expsetstart;
 list<DAE.Exp> expcrstates,expcrdstates,expcrset,expcrdset,expcrstatesstart;
 list<DAE.ComponentRef> crstates;
 DAE.Operator op;
 BackendDAE.Equation eqn,deqn;
 list<BackendDAE.Equation> cEqnsLst,oEqnLst;
 DAE.ElementSource source;

 Boolean b;
algorithm

  for tpl in iTplLst loop
    (level,_,nStateCandidates,nUnassignedEquations,stateCandidates,cEqnsLst,otherVars,oEqnLst) := tpl;
    rang := nStateCandidates - nUnassignedEquations;
    b := intGt(rang,1);
    // generate Set Vars
    (_,crset,setVars,crA,aVars,tp,crJ,varJ) := getSetVars(oSetIndex,rang,nStateCandidates,nUnassignedEquations,level);
    // add Equations
    // set.x = set.A*set.statecandidates
    // der(set.x) = set.A*der(set.candidates)
    expcrstates := List.map(stateCandidates, BackendVariable.varExp);
    crstates := List.map(stateCandidates, BackendVariable.varCref);
    expcrstatesstart := List.map(crstates, makeStartExp);
    expcrdstates := List.map1(stateCandidates,makeStateCandidateDer,oVars);
    expcrset := List.map(crset,Expression.crefExp);
    expcrdset := List.map(expcrset,makeder);
    expcrA := Expression.crefExp(crA);
    expcrA := DAE.CAST(tp,expcrA);
    tyExpCrStates := DAE.T_ARRAY(DAE.T_REAL_DEFAULT,{DAE.DIM_INTEGER(nStateCandidates)});
    op := if b then DAE.MUL_MATRIX_PRODUCT(DAE.T_ARRAY(DAE.T_REAL_DEFAULT,{DAE.DIM_INTEGER(rang)})) else DAE.MUL_SCALAR_PRODUCT(DAE.T_REAL_DEFAULT);
    mulAstates := DAE.BINARY(expcrA,op,DAE.ARRAY(tyExpCrStates,true,expcrstates));
    (mulAstates,_) := Expression.extendArrExp(mulAstates,false);
    mulAdstates := DAE.BINARY(expcrA,op,DAE.ARRAY(tyExpCrStates,true,expcrdstates));
    (mulAdstates,_) := Expression.extendArrExp(mulAdstates,false);
    expset := if b then DAE.ARRAY(DAE.T_ARRAY(DAE.T_REAL_DEFAULT,{DAE.DIM_INTEGER(rang)}),true,expcrset) else listHead(expcrset);
    expderset := if b then DAE.ARRAY(DAE.T_ARRAY(DAE.T_REAL_DEFAULT,{DAE.DIM_INTEGER(rang)}),true,expcrdset) else listHead(expcrdset);
    source := DAE.SOURCE(SOURCEINFO("stateselection",false,0,0,0,0,0.0),{},DAE.NOCOMPPRE(),{},{},{},{});

    tp := ComponentReference.crefTypeFull(crA);
    tp := DAEUtil.expTypeElementType(tp);
    if DAEUtil.expTypeComplex(tp) then
      recordSize := SOME(Expression.sizeOf(tp));
    else
      recordSize := NONE();
    end if;

    // set.x = set.A*set.statecandidates
    eqn := if b then BackendDAE.ARRAY_EQUATION({rang},expset,mulAstates,source,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC,recordSize)
                                else BackendDAE.EQUATION(expset,mulAstates,source,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
    // der(set.x) = set.A*der(set.candidates)
    deqn := if b then BackendDAE.ARRAY_EQUATION({rang},expderset,mulAdstates,DAE.emptyElementSource,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC,recordSize)
                                 else BackendDAE.EQUATION(expderset,mulAdstates,DAE.emptyElementSource,BackendDAE.EQ_ATTR_DEFAULT_DYNAMIC);
    // start values for the set
    expsetstart := DAE.BINARY(expcrA,op,DAE.ARRAY(tyExpCrStates,true,expcrstatesstart));
   (expsetstart,_) := Expression.extendArrExp(expsetstart,false);
   (setVars,_) := List.map2Fold(setVars,setStartExp,expsetstart,rang,1);
    // add set states
    oVars := BackendVariable.addVars(setVars,oVars);
    // add equations
    oEqns := BackendEquation.add(eqn, oEqns);
    oEqns := BackendEquation.add(deqn, oEqns);
    // set varkind to dummy_state
    stateCandidates := List.map1(stateCandidates,BackendVariable.setVarKind,BackendDAE.DUMMY_STATE());
    otherVars := List.map1(otherVars,BackendVariable.setVarKind,BackendDAE.DUMMY_STATE());

    oStateSets := BackendDAE.STATESET(oSetIndex,rang,crset,crA,aVars,stateCandidates,otherVars,cEqnsLst,oEqnLst,crJ,varJ,BackendDAE.EMPTY_JACOBIAN())::oStateSets;
    oSetIndex := oSetIndex + 1;
  end for;
  if Flags.isSet(Flags.BLT_DUMP) then
    BackendDump.dumpStateSets(oStateSets,"Generated StateSets:");
  end if;
end generateStateSets;

public function makeStartExp
"generate the expression: $START.inCref"
  input DAE.ComponentRef inCref;
  output DAE.Exp outExp;
algorithm
  outExp := Expression.crefExp(ComponentReference.crefPrefixStart(inCref));
end makeStartExp;

protected function setStartExp
  input BackendDAE.Var inVar;
  input DAE.Exp startExp;
  input Integer size;
  input Integer iIndex;
  output BackendDAE.Var outVar;
  output Integer oIndex=iIndex;
protected
  DAE.Exp e;
algorithm
  e := if intGt(size,1) then Expression.makeASUB(startExp, {DAE.ICONST(iIndex)}) else startExp;
  (e,_) := ExpressionSimplify.simplify(e);
  outVar := BackendVariable.setVarStartValue(inVar,e);
  oIndex := iIndex + 1;
end setStartExp;

protected function selectStates
"author: Frenkel TUD 2013-01
  check if size of states (without stateSelect.always) is equal to the number of
  differentiated equations, if this is the case no stateselection is neccesary"
  input Integer nfreeStates;
  input Integer nOrgEqns;
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input BackendDAE.StateOrder iSo;
  input BackendDAE.ConstraintEquations orgEqnsLst;
  input array<list<Integer>> iMapEqnIncRow;
  input array<Integer> iMapIncRowEqn;
  input HashTableCrIntToExp.HashTable iHt;
  input Integer iSetIndex;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output HashTableCrIntToExp.HashTable oHt;
  output Integer oSetIndex=iSetIndex;
algorithm
  (osyst,oshared,oHt,oSetIndex) := matchcontinue inSystem
    local
      list<BackendDAE.Equation> eqnslst;
      HashTableCrIntToExp.HashTable ht;
      BackendDAE.EqSystem syst;
      AvlTreePathFunction.Tree funcs;
      BackendDAE.AdjacencyMatrix m;
      array<Integer> ass1,ass2;
      Integer ne,nv,setIndex;
      BackendDAE.Shared shared;
      list<BackendDAE.Var> hov;
      array<list<Integer>> mapEqnIncRow;
      array<Integer> mapIncRowEqn;
      BackendDAE.StateOrder so;
    // number of free states and differentiated equations equal -> no state selection necessary
    case BackendDAE.EQSYSTEM(matching=BackendDAE.MATCHING(ass1=ass1,ass2=ass2))
      guard intEq(nfreeStates,nOrgEqns)
      algorithm
        // add the original equations to the systems
        eqnslst := List.flatten(arrayList(orgEqnsLst));
        syst := BackendEquation.equationsAddDAE(eqnslst, inSystem);
        // change dummy states
        (syst,ht) := addAllDummyStates(syst,iSo,iHt);
        // update AdjacencyMatrix
        funcs := BackendDAEUtil.getFunctions(inShared);
        (syst,m,_,_,_) := BackendDAEUtil.getAdjacencyMatrixScalar(syst,BackendDAE.SOLVABLE(), SOME(funcs), BackendDAEUtil.isInitializationDAE(inShared));
        // expand the matching
        ass1 := Array.expand(nfreeStates,ass1,-1);
        ass2 := Array.expand(nOrgEqns,ass2,-1);
        nv := BackendVariable.varsSize(BackendVariable.daeVars(syst));
        ne := BackendDAEUtil.systemSize(syst);
        true := BackendDAEEXT.setAssignment(ne,nv,ass2,ass1);
        Matching.matchingExternalsetAdjacencyMatrix(nv, ne, m);
        BackendDAEEXT.matching(nv, ne, 5, -1, 0.0, 0);
        BackendDAEEXT.getAssignment(ass2, ass1);
        syst := BackendDAEUtil.setEqSystMatching(syst,BackendDAE.MATCHING(ass1,ass2,{}));
        if Flags.isSet(Flags.BLT_DUMP) then
          BackendDump.dumpEquationList(eqnslst, "No state selection needed for following equations:");
        end if;
      then
        (syst,inShared,ht,iSetIndex);
    // select states
    case _
      algorithm
        ErrorExt.setCheckpoint("DynamicStateSelection");
        // get highest order derivatives
        (hov,so) := highestOrderDerivatives(BackendVariable.daeVars(inSystem),iSo);
        if Flags.isSet(Flags.BLT_DUMP) then
          BackendDump.dumpStateOrder(so);
        end if;
        // get scalar adjacency matrix solvable
        funcs := BackendDAEUtil.getFunctions(inShared);
        // replace der(x,n) with DERn.Der(n-1)..DER.x and add variables
        syst := replaceHigherDerivatives(inSystem);
        (syst,_,_,mapEqnIncRow,mapIncRowEqn) := BackendDAEUtil.getAdjacencyMatrixScalar(syst,BackendDAE.SOLVABLE(), SOME(funcs), BackendDAEUtil.isInitializationDAE(inShared));
        // do state selection for each level
          //BackendDump.dumpVarList(hov,"HOV");
          //print("ORGEQNS "+BackendDump.constraintEquationString(orgEqnsLst)+"\n");

        (syst,shared,ht,setIndex) := selectStatesWork(1,hov,syst,inShared,so,orgEqnsLst,mapEqnIncRow,mapIncRowEqn,iHt,iSetIndex);
        ErrorExt.rollBack("DynamicStateSelection");
      then
        (syst,shared,ht,setIndex);
    else
      algorithm
        ErrorExt.delCheckpoint("DynamicStateSelection");
      then
        fail();
  end matchcontinue;
end selectStates;

protected function selectStatesWork
"author: Frenkel TUD 2013-01
  process differentiated equations of the system and collect the information
  for dummy states"
  input Integer level;
  input list<BackendDAE.Var> iHov "the states candidates of that level";
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input BackendDAE.StateOrder so;
  input BackendDAE.ConstraintEquations iOrgEqnsLst;
  input array<list<Integer>> iMapEqnIncRow;
  input array<Integer> iMapIncRowEqn;
  input HashTableCrIntToExp.HashTable iHt;
  input Integer iSetIndex;
  output BackendDAE.EqSystem osyst;
  output BackendDAE.Shared oshared;
  output HashTableCrIntToExp.HashTable oHt;
  output Integer oSetIndex=iSetIndex;
algorithm
  (osyst,oshared,oHt,oSetIndex) :=
  match inSystem
    local
      BackendDAE.EqSystem syst;
      BackendDAE.Shared shared;
      list<BackendDAE.Equation> eqnslst,eqnslst1;
      list<BackendDAE.Var> varlst,dummyVars,lov,hov,lower;
      array<list<Integer>> mapEqnIncRow;
      array<Integer> mapIncRowEqn,ass1,ass2;
      Integer nfreeStates,neqns,setIndex,ne,ne1,nv,nv1;
      StateSets stateSets;
      AvlTreePathFunction.Tree funcs;
      BackendDAE.Variables vars;
      BackendDAE.AdjacencyMatrix m;
      BackendDAE.ConstraintEquations orgEqnsLst;
      HashTableCrIntToExp.HashTable ht;
      HashTable2.HashTable repl;
      list<Integer> orgIdxs;
      array<Boolean> canReplace;
      list<tuple<Integer, BackendDAE.Equation>> combined;
      Integer k, e;
      BackendDAE.Equation eqn;
      Option<BackendDAE.Equation> deqn;
    case _
      guard Array.all(iOrgEqnsLst, listEmpty)
      then (inSystem,inShared,iHt,iSetIndex);
    case BackendDAE.EQSYSTEM(orderedVars=vars,matching=BackendDAE.MATCHING(ass1=ass1,ass2=ass2))
      algorithm
        // get orgequations of that level
        (eqnslst1,orgEqnsLst,orgIdxs) := removeFirstOrgEqns(iOrgEqnsLst);
        // replace final parameter
        (eqnslst,_) := BackendEquation.traverseExpsOfEquationList(eqnslst1, replaceFinalVarsEqn,(BackendVariable.daeGlobalKnownVars(inShared),false,BackendVarTransform.emptyReplacements()));
        // replace all der(x) with dx
        (eqnslst,_) := BackendEquation.traverseExpsOfEquationList(eqnslst, Expression.traverseSubexpressionsHelper, (replaceDerStatesStatesExp,so));
        // force inline
        funcs := BackendDAEUtil.getFunctions(inShared);
        (eqnslst,_) := BackendEquation.traverseExpsOfEquationList(eqnslst, forceInlinEqn,funcs);
        // try to make scalar, also the tuple equations (a, b) = (f(x), g(x)) the
        // inlining produced, else no variable is solvable in them
        eqnslst := List.flatten(list(BackendEquation.scalarComplexEquations(eq, funcs) for eq in eqnslst));
        (eqnslst,_) := InlineArrayEquations.getScalarArrayEqns(eqnslst);
        // convert x:STATE(n) if n>1 to DER.DER....x
        (hov,ht) := List.map1Fold(iHov,getLevelStates,level,HashTableCrIntToExp.emptyHashTable());
        (eqnslst,_) := BackendEquation.traverseExpsOfEquationList(eqnslst, Expression.traverseSubexpressionsHelper, (replaceDummyDerivativesExp, ht));
        (eqnslst1,_) := BackendEquation.traverseExpsOfEquationList(eqnslst1, Expression.traverseSubexpressionsHelper, (replaceDummyDerivativesExp, ht));
        // remove stateSelect=StateSelect.always vars
        varlst := list(var for var guard BackendVariable.notVarStateSelectAlways(var, level) in hov);
        neqns := BackendEquation.equationLstSizeKeepAlgorithmAsOne(eqnslst); //vwaurich: algorithms are handled as single equations, like a function call
        (varlst, lower) := lowerOrderCandidates(varlst, hov, eqnslst, neqns, so, vars);
        hov := listAppend(lower, hov);
        nfreeStates := listLength(varlst);
        // do state selection of that level
        // a constraint equation can be replaced by a combination if its derivative is in the system
        canReplace := if listLength(eqnslst) == listLength(eqnslst1)
          then listArray(list(listEmpty(orgEqnsLst[i]) for i in orgIdxs)) else arrayCreate(0, false);
        (dummyVars,stateSets,combined) := selectStatesWork1(nfreeStates,varlst,neqns,eqnslst,level,inSystem,inShared,so,iMapEqnIncRow,iMapIncRowEqn,hov,{},{},canReplace);
        syst := inSystem;
        shared := inShared;
        for c in combined loop
          (k, eqn) := c;
          e := listGet(orgIdxs, k);
          (deqn, shared) := Differentiate.differentiateEquationTime(eqn, vars, shared);
          if isSome(deqn) then
            eqnslst1 := List.set(eqnslst1, k, eqn);
            (eqn, _) := BackendEquation.traverseExpsOfEquation(Util.getOption(deqn), replaceStateOrderExp, vars);
            syst := BackendDAEUtil.setEqSystEqs(syst, BackendEquation.setAtIndex(syst.orderedEqs, e, eqn));
          end if;
        end for;
        // get derivatives one order less
        lov := List.fold3(iHov, getlowerOrderDerivatives, level, so, vars, {});
        lov := list(var for var guard not List.any(lower, function BackendVariable.varEqual(inVar2 = var)) in lov);
        // remove DummyStates DER.x from States with v_d>1 with unkown derivative dummyVars
        repl := HashTable2.emptyHashTable();
        (dummyVars,repl) := removeFirstOrderDerivatives(dummyVars,vars,so,repl);
        nv := BackendVariable.varsSize(vars);
        ne := BackendDAEUtil.systemSize(inSystem);
        // add the original equations to the systems
        syst := BackendEquation.equationsAddDAE(eqnslst1, syst);
        // Dummy Derivatives
        if Flags.getConfigString(Flags.INDEX_REDUCTION_METHOD) == "dummyDerivatives" and neqns < nfreeStates then
          //print("BEFORE:\n");
          //BackendDump.printVarList(dummyVars);
          dummyVars := reduceStateSets(stateSets, dummyVars);
          //print("AFTER:\n");
          //BackendDump.printVarList(dummyVars);
          stateSets := {};
        end if;
        // add the found state sets for dynamic state selection to the system
        (setIndex,syst) := addStateSets(stateSets,iSetIndex,syst);
        // change dummy states, update Assignments
        (syst,ht) := addDummyStates(dummyVars,level,repl,syst,iHt);
        // fix derivative indexes
        List.fold1(iHov, fixDerivativeIndex, level, BackendVariable.daeVars(syst));
        // update AdjacencyMatrix
        (syst,m,_,mapEqnIncRow,mapIncRowEqn) := BackendDAEUtil.getAdjacencyMatrixScalar(syst,BackendDAE.SOLVABLE(), SOME(funcs), BackendDAEUtil.isInitializationDAE(shared));
        // genereate new Matching
        nv1 := BackendVariable.varsSize(BackendVariable.daeVars(syst));
        ne1 := BackendDAEUtil.systemSize(syst);
        ass1 := Array.expand(nv1-nv,ass1,-1);
        ass2 := Array.expand(ne1-ne,ass2,-1);
        true := BackendDAEEXT.setAssignment(ne1,nv1,ass2,ass1);
        Matching.matchingExternalsetAdjacencyMatrix(nv1, ne1, m);
        BackendDAEEXT.matching(nv1, ne1, 5, -1, 0.0, 0);
        BackendDAEEXT.getAssignment(ass2, ass1);
        syst := BackendDAEUtil.setEqSystMatching(syst,BackendDAE.MATCHING(ass1,ass2,{}));
        //  BackendDump.dumpEqSystem(syst,"Next Level");
        // next level
        (syst,shared,ht,setIndex) := selectStatesWork(level+1,lov,syst,shared,so,orgEqnsLst,mapEqnIncRow,mapIncRowEqn,ht,setIndex);
      then
        (syst,shared,ht,setIndex);
  end match;
end selectStatesWork;

protected function lowerOrderCandidates
  "The candidates are the highest derivatives, thus v and not y if there is an
   equation der(y) = v. This needs constraint equations that are differentiated
   until they contain der(v). If the equations contain less candidates than needed,
   e.g. in y = 2*x with x as a preselected state, use y instead of v."
  input output list<BackendDAE.Var> candidates "without the preselected states";
  input list<BackendDAE.Var> hov "all candidates";
  input list<BackendDAE.Equation> eqns "the constraint equations";
  input Integer neqns "the scalar size of eqns";
  input BackendDAE.StateOrder so;
  input BackendDAE.Variables vars;
  output list<BackendDAE.Var> lower = {} "the candidates that were added";
protected
  HashTable3.HashTable states;
  UnorderedSet<DAE.ComponentRef> constrained, unused;
  list<BackendDAE.Var> lov;
algorithm
  BackendDAE.STATEORDER(invHashTable = states) := so;
  constrained := UnorderedSet.fromList(list(var.varName for var in BackendEquation.equationsLstVars(eqns, vars)),
    ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual);
  unused := UnorderedSet.new(ComponentReferenceBasics.hashComponentRef, ComponentReferenceBasics.crefEqual);

  for var in hov loop
    if BaseHashTable.hasKey(var.varName, states) and not UnorderedSet.contains(var.varName, constrained) then
      lov := list(getVar(cr, vars) for cr guard UnorderedSet.contains(cr, constrained) in BaseHashTable.get(var.varName, states));
      if not listEmpty(lov) then
        UnorderedSet.add(var.varName, unused);
        lower := listAppend(lov, lower);
      end if;
    end if;
  end for;

  if not listEmpty(lower) then
    lov := list(var for var guard not UnorderedSet.contains(var.varName, unused) in candidates);
    if listLength(lov) < neqns then
      candidates := listAppend(list(var for var guard BackendVariable.notVarStateSelectAlways(var, 1) in lower), lov);
    else
      lower := {};
    end if;
  end if;
end lowerOrderCandidates;

protected function removeFirstOrderDerivatives
"author Frenkel TUD 2013-01
  remove dummy derivatives from states with higher derivatives and no known derivative variable"
  input list<BackendDAE.Var> iDummyVars;
  input BackendDAE.Variables iVars;
  input BackendDAE.StateOrder so;
  input HashTable2.HashTable iRepl;
  output list<BackendDAE.Var> oDummyVars = {};
  output HashTable2.HashTable oRepl = iRepl;
algorithm

  for var in iDummyVars loop
     (oDummyVars, oRepl) := match var
      local
       DAE.ComponentRef cr,dcr;
       DAE.Exp exp;
    // dummy derivatives from states with higher derivatives and no known derivative variable
    case BackendDAE.VAR(varName=dcr as DAE.CREF_QUAL(ident=DAE.derivativeNamePrefix,componentRef=cr),varKind=BackendDAE.STATE(index=1))
    guard not intEq(System.strncmp(ComponentReferenceBasics.crefFirstIdent(cr),DAE.derivativeNamePrefix,4),0)
      algorithm
        exp := Expression.crefExp(cr);
        exp := Expression.makePureBuiltinCall("der", {exp}, Expression.typeof(exp));
        oRepl := BaseHashTable.add((dcr,exp),oRepl);
      then (oDummyVars,oRepl);
    // keep it
    else (var::oDummyVars,oRepl);
    end match;
  end for;

end removeFirstOrderDerivatives;

protected function getlowerOrderDerivatives
"author Frenkel TUD 2013-01"
  input BackendDAE.Var inVar;
  input Integer level;
  input BackendDAE.StateOrder so;
  input BackendDAE.Variables vars;
  input list<BackendDAE.Var> iVars;
  output list<BackendDAE.Var> oVars;
algorithm
  oVars := matchcontinue inVar
    local
      Integer diffindx;
      DAE.ComponentRef dcr;
      list<DAE.ComponentRef> crlst;
      list<BackendDAE.Var> vlst;
    case BackendDAE.VAR(varName=dcr,varKind=BackendDAE.STATE(index=diffindx))
      guard intEq(diffindx,1)
      algorithm
        crlst := getDerStateOrder(dcr,so);
        vlst := List.map1(crlst,getVar,vars);
      then
        listAppend(vlst,iVars);
    case BackendDAE.VAR(varKind=BackendDAE.STATE(index=diffindx))
      then
         List.consOnTrue(intGt(diffindx,level),inVar,iVars);
    else iVars;
  end matchcontinue;
end getlowerOrderDerivatives;

protected function fixDerivativeIndex
"author Frenkel TUD 2013-01"
  input BackendDAE.Var inVar;
  input Integer level;
  input BackendDAE.Variables iVars;
  output BackendDAE.Variables oVars;
algorithm
  oVars := matchcontinue inVar
    local
      Integer diffindx;
      BackendDAE.Variables vars;
      BackendDAE.Var v;
      Option<DAE.ComponentRef> derName;
      Boolean natural;
    case BackendDAE.VAR(varKind=BackendDAE.STATE(index=diffindx,derName=derName,natural=natural))
      algorithm
        true := intGt(diffindx,level);
        diffindx := diffindx-level;
        v := BackendVariable.setVarKind(inVar, BackendDAE.STATE(diffindx,derName,natural));
        vars := BackendVariable.addVar(v, iVars);
      then
         vars;
    else iVars;
  end matchcontinue;
end fixDerivativeIndex;

protected function selectStatesWork1
"author: Frenkel TUD 2013-01
  collect the additional equations of the system for state selection.
  This is neccessary to have the full constrained equations sets"
  input Integer nfreeStates;
  input list<BackendDAE.Var> statecandidates;
  input Integer neqns "scalar length of eqnslst";
  input list<BackendDAE.Equation> eqnslst;
  input Integer level;
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.Shared inShared;
  input BackendDAE.StateOrder so;
  input array<list<Integer>> iMapEqnIncRow;
  input array<Integer> iMapIncRowEqn;
  input list<BackendDAE.Var> iHov;
  input list<BackendDAE.Var> inDummyVars;
  input StateSets iStateSets;
  input array<Boolean> canReplace "constraint equations that can be replaced by a combination";
  output list<BackendDAE.Var> outDummyVars;
  output StateSets oStateSets;
  output list<tuple<Integer, BackendDAE.Equation>> combined = {} "replaced constraint equations";
algorithm
  (outDummyVars,oStateSets,combined) :=
  match inSystem
    local
      list<BackendDAE.Var> dummyVars,stateVars,vlst;
      array<list<Integer>> mapEqnIncRow;
      array<Integer> mapIncRowEqn;
      Integer nv,nv1,ne,ne1,neqnarr;
      BackendDAE.Variables vars,hovvars;
      BackendDAE.EquationArray eqns,eqns1;
      BackendDAE.EqSystem syst;
      BackendDAE.AdjacencyMatrixEnhanced me;
      BackendDAE.AdjacencyMatrixTEnhanced meT;
      StateSets stateSets;
      String msg;
      array<Integer> indexmap,invindexmap,vec1,vec2,ass1,ass2;
      list<Integer> ilst,unassigned;
      BackendDAE.AdjacencyMatrix m,m1;
      BackendDAE.AdjacencyMatrixT mT,mT1;
      list<list<Integer>> comps;
      list<BackendDAE.Equation> eqnslst1;
      list<tuple<DAE.ComponentRef, Integer>> states,dstates;
      AvlTreePathFunction.Tree funcs;

    // number of free states equal to number of differentiated equations -> no state selection necessary, all dummy states
    case _
      guard intEq(nfreeStates,neqns)
      then
        (statecandidates,iStateSets,{});
    // do state selection
    case BackendDAE.EQSYSTEM(orderedVars=vars,orderedEqs=eqns,m=SOME(m),mT=SOME(mT),matching=BackendDAE.MATCHING(ass1=ass1,ass2=ass2))
      guard intGt(nfreeStates,1) and not intGt(neqns,nfreeStates)
      algorithm
        // try to select dummy vars
        //  print("nVars " + intString(nfreeStates) + " nEqns " + intString(neqns) + "\n");
        // sort vars with heuristic
        hovvars := BackendVariable.listVar1(statecandidates);
        eqns1 := BackendEquation.listEquation(eqnslst);
        syst := BackendDAEUtil.createEqSystem(hovvars, eqns1);
        (me,meT,_,_) :=  BackendDAEUtil.getAdjacencyMatrixEnhancedScalar(syst,inShared,false);
        m1 := adjacencyMatrixfromEnhancedStrict(me,hovvars);
        mT1 := AdjacencyMatrix.transposeAdjacencyMatrix(m1,nfreeStates);
        //  BackendDump.printEqSystem(syst);
        hovvars := sortStateCandidatesVars(hovvars,BackendVariable.daeVars(inSystem),SOME(mT1));
        if Flags.isSet(Flags.BLT_DUMP) then
          print("########## Try static state selection ##########\n"
                + "Try to select dummy vars with natural matching (newer)\n"
                + "Select " + intString(listLength(eqnslst)) + " dummy states from "
                + intString(BackendVariable.varsSize(hovvars)) + " candidates.\n");
          BackendDump.dumpVariables(hovvars,"Highest order derivatives (state candidates):");
          BackendDump.dumpEquationList(eqnslst, "Constraint equations:");
        end if;
        // generate adjacency matrix from system and equations of that level and the states of that level
        nv := BackendVariable.varsSize(vars);
        ne := BackendEquation.equationArraySize(eqns);
        neqnarr := BackendEquation.getNumberOfEquations(eqns);
        ne1 := ne + neqns;
        indexmap := arrayCreate(nfreeStates  + nv,-1);
        invindexmap := arrayCreate(nfreeStates,-1);
        // workaround to get state indexes
        nv1 := nv + nfreeStates;
        (vars,(indexmap,invindexmap,_,_,_,_)) := BackendVariable.traverseBackendDAEVarsWithUpdate(vars,getStateIndexes,(indexmap,invindexmap,1,nv,hovvars,{}));
        //  BackendDump.dumpMatching(indexmap);
        m1 := arrayCreate(ne1,{});
        mT1 := arrayCreate(nv1,{});
        mapEqnIncRow := Array.expand(neqns,iMapEqnIncRow,{});
        mapIncRowEqn := Array.expand(neqns,iMapIncRowEqn,-1);
        // replace state indexes in original adjacencymatrix
        getAdjacencyMatrixSelectStates(ne,m1,mT1,m,indexmap);
        // add level equations
        funcs := BackendDAEUtil.getFunctions(inShared);
        getAdjacencyMatrixLevelEquations(eqnslst,vars,neqnarr,ne,m1,mT1,m,mapEqnIncRow,mapIncRowEqn,indexmap,funcs,BackendDAEUtil.isInitializationDAE(inShared));
        // match the variables not the equations, to have preferred states unmatched
        vec1 := Array.expand(nfreeStates,ass1,-1);
        vec2 := Array.expand(neqns,ass2,-1);
        true := BackendDAEEXT.setAssignment(nv1,ne1,vec1,vec2);
        Matching.matchingExternalsetAdjacencyMatrix(ne1, nv1, mT1);
        BackendDAEEXT.matching(ne1, nv1, 3, -1, 0.0, 0);
        BackendDAEEXT.getAssignment(vec1, vec2);
        comps := Sorting.TarjanTransposed(mT1, vec2);
        // remove blocks without differentiated equations
        comps := List.select1(comps, selectBlock, ne);
        //  BackendDump.dumpComponentsOLD(comps);
        //  eqns1 = BackendEquation.listEquation(BackendEquation.equationList(eqns));
        //  eqns1 = BackendEquation.addList(eqnslst, eqns1);
        //  List.map3_0(comps, dumpBlock, mapIncRowEqn, nv, BackendDAE.EQSYSTEM(vars,eqns1,SOME(m1),NONE(),BackendDAE.MATCHING(invindexmap,vec2,{}),{}) );
        // traverse the blocks and collect the additional equations and vars
        ilst := List.fold1(comps,getCompsExtraEquations,ne,{});
        ilst := List.map1r(ilst,arrayGet,iMapIncRowEqn);
        ilst := List.uniqueIntN(ilst, ne);
        eqnslst1 := BackendEquation.getList(ilst,eqns);
        ilst := List.fold2(comps,getCompsExtraVars,nv,vec2,{});
        vlst := List.map1r(ilst,BackendVariable.getVarAt,vars);
        // generate system
        eqns := BackendEquation.listEquation(eqnslst);
        eqns := BackendEquation.addList(eqnslst1, eqns);
        vars := BackendVariable.listVar1(vlst);
        vars := BackendVariable.addVars(BackendVariable.varList(hovvars), vars);
        (eqns, combined) := eliminateCancellingVars(eqns, vars, inShared, canReplace);
        syst := BackendDAEUtil.createEqSystem(vars, eqns);
        // get advanced adjacency Matrix
        (me,meT,mapEqnIncRow,mapIncRowEqn) := BackendDAEUtil.getAdjacencyMatrixEnhancedScalar(syst,inShared,false);
        if Flags.isSet(Flags.BLT_DUMP) then
          BackendDump.dumpAdjacencyMatrixEnhanced(me);
          print("\n");
          BackendDump.dumpAdjacencyMatrixTEnhanced(meT);
        end if;
        // get indicenceMatrix from Enhanced
        m := adjacencyMatrixfromEnhancedStrict(me,vars);
        nv := BackendVariable.varsSize(vars);
        ne := BackendEquation.equationArraySize(eqns);
        mT := AdjacencyMatrix.transposeAdjacencyMatrix(m,nv);
        // match the variables not the equations, to have preferred states unmatched
        Matching.matchingExternalsetAdjacencyMatrix(ne,nv,mT);
        BackendDAEEXT.matching(ne,nv,3,-1,1.0,1);
        vec1 := arrayCreate(nv,-1);
        vec2 := arrayCreate(ne,-1);
        BackendDAEEXT.getAssignment(vec1,vec2);
        // get the matched state candidates -> dummys
        // get the unmatched state candidates -> actual states
        // force StateSelect.never vars
        (dstates, states, vec1, vec2) := forceStateSelectNever(vec1, vec2, vars, eqns, me, inShared, so);
        if Flags.isSet(Flags.BLT_DUMP) then
          print("\n");
          BackendDump.dumpMatchingVars(vec1);
          print("\n");
          BackendDump.dumpMatchingEqns(vec2);
        end if;
        (dstates,_) := checkAssignment(1,nv,vec1,vars);
        dummyVars := List.map1r(List.map(dstates,Util.tuple22),BackendVariable.getVarAt,vars);
        stateVars := List.map1r(List.map(states,Util.tuple22),BackendVariable.getVarAt,vars);
        dummyVars := List.select(dummyVars, BackendVariable.isStateVar);
        // get assigned and unassigned equations
        unassigned := Matching.getUnassigned(ne, vec2, {});
        Matching.getAssigned(ne, vec2, {});
        if Flags.isSet(Flags.BLT_DUMP) then
          if listEmpty(unassigned) then
            print("Perfect Matching, no dynamic index reduction needed! There are no unassigned equations.\n\n");
            if Flags.isSet(Flags.BLT_DUMP) then
              BackendDump.dumpVarList(dummyVars, "Selected dummy states:");
              BackendDump.dumpVarList(stateVars, "Selected continuous states:");
            end if;
          else
            print("No perfect matching possible, dynamic index reduction needed.\n");
            unassigned := list(mapIncRowEqn[unassigned_eq] for unassigned_eq in unassigned);
            BackendDump.dumpEquationList(BackendEquation.getEquationArraySubsetLst(eqns,unassigned),"Unassigned equations:");
            BackendDump.dumpVarList(dummyVars, "Statically selected dummy states:");
            print("\n");
          end if;
        end if;
        // splitt it into sets
        syst := BackendDAEUtil.setEqSystMatching(syst, BackendDAE.MATCHING(vec1,vec2,{}));
        //  dumpSystemGraphML(syst,inShared,NONE(),"StateSelection" + intString(arrayLength(m)) + ".graphml");
        (syst,m,mT,mapEqnIncRow,mapIncRowEqn) := BackendDAEUtil.getAdjacencyMatrixScalar(syst,BackendDAE.ABSOLUTE(), SOME(funcs), BackendDAEUtil.isInitializationDAE(inShared));
        // TODO: partition the system
        comps := partitionSystem(m,mT);
        //  print("Sets:\n");
        //  BackendDump.dumpAdjacencyMatrix(listArray(comps));
        //  BackendDump.printEqSystem(syst);
        (vlst,_,stateSets) := processComps4New(comps,nv,ne,vars,eqns,m,mT,mapEqnIncRow,mapIncRowEqn,vec2,vec1,level,inShared,iStateSets);
        vlst := List.select(vlst, BackendVariable.isStateVar);
      then
        (listAppend(dummyVars, vlst), stateSets, combined);
    // to much equations this is an error
    // number of differentiated equations exceeds number of free states, add StateSelect.always states and try again
    case _
      guard intGt(neqns,nfreeStates)
      algorithm
        if Flags.isSet(Flags.BLT_DUMP) then
          hovvars := BackendVariable.listVar1(statecandidates);
          print("########## Try static state selection ##########\n"
                + "Try to select dummy vars with natural matching (newer)\n"
                + "Select " + intString(listLength(eqnslst)) + " dummy states from "
                + intString(BackendVariable.varsSize(hovvars)) + " andidates.\n");
          BackendDump.dumpVariables(hovvars,"Highest order derivatives (state candidates):");
          BackendDump.dumpEquationList(eqnslst, "Constraint equations:");
        end if;
        // no chance, to much equations
        msg := "It is not possible to select continuous time states because Number of Equations " + intString(neqns) + " greater than number of States " + intString(nfreeStates) + " to select from.";
        Error.addMessage(Error.INTERNAL_ERROR, {msg});
        // try again and add also stateSelect.always vars.
        nv := listLength(iHov);
        if not intGe(nv,neqns) then
          fail();
        end if;
        (dummyVars,stateSets,combined) := selectStatesWork1(nv,iHov,neqns,eqnslst,level,inSystem,inShared,so,iMapEqnIncRow,iMapIncRowEqn,iHov,inDummyVars,iStateSets,canReplace);
      then
        (dummyVars,stateSets,combined);
  end match;
end selectStatesWork1;

protected function eliminateCancellingVars
"Equations that are linear with constant coefficients are combined by Gaussian
  elimination of the variables that occur in such equations only. An equation whose
  coefficients of these variables cancel, although the structure of the combination
  still contains some of them, is replaced by the combination: the structural
  matching would otherwise solve it for one of them, e.g. for the phase currents of
  a delta connection fed by a line current."
  input BackendDAE.EquationArray inEqns;
  input BackendDAE.Variables vars;
  input BackendDAE.Shared shared;
  input array<Boolean> canReplace;
  output BackendDAE.EquationArray outEqns = inEqns;
  output list<tuple<Integer, BackendDAE.Equation>> combined = {};
protected
  Integer ne = BackendEquation.getNumberOfEquations(inEqns), nv = BackendVariable.varsSize(vars);
  AvlTreePathFunction.Tree funcs = BackendDAEUtil.getFunctions(shared);
  array<Option<list<tuple<Integer, Real>>>> coefs = arrayCreate(ne, NONE());
  array<Integer> occurrence "1: only in linear equations with constant coefficients, 2: also elsewhere";
  array<Integer> pivotOf "pivot index of a variable";
  array<tuple<Real, list<tuple<Integer, Real>>, list<tuple<Integer, Real>>, list<Integer>>> pivots;
  BackendDAE.AdjacencyMatrix m;
  array<Integer> mapIncRowEqn;
  list<tuple<Integer, Real>> row, comb, prow, pcomb;
  list<Integer> pattern "eliminated variables in the structure of the combination", ppattern;
  Integer v, pcol, npivots = 0;
  Real a, pval, scale;
  BackendDAE.Equation eqn;
algorithm
  if arrayEmpty(canReplace) then
    return;
  end if;
  for i in 1:ne loop
    coefs[i] := linearConstantCoefficients(BackendEquation.get(inEqns, i), vars, funcs);
  end for;
  if not Array.any(coefs, isSome) then
    return;
  end if;

  (_, m, _, _, mapIncRowEqn) := BackendDAEUtil.getAdjacencyMatrixScalar(BackendDAEUtil.createEqSystem(vars, inEqns),
    BackendDAE.ABSOLUTE(), SOME(funcs), BackendDAEUtil.isInitializationDAE(shared));
  occurrence := arrayCreate(nv, 0);
  for r in 1:arrayLength(m) loop
    for i in m[r] loop
      v := intAbs(i);
      occurrence[v] := if isSome(coefs[mapIncRowEqn[r]]) then max(occurrence[v], 1) else 2;
    end for;
  end for;

  pivotOf := arrayCreate(nv, 0);
  pivots := arrayCreate(ne, (0.0, {}, {}, {}));
  for i in 1:ne loop
    if isSome(coefs[i]) then
      SOME(row) := coefs[i];
      if List.any(row, function isEliminatedEntry(occurrence = occurrence)) then
        comb := {(i, 1.0)};
        scale := maxAbsEntry(row);
        pattern := list(Util.tuple21(e) for e guard isEliminatedEntry(e, occurrence) in row);
        pcol := firstPivot(pattern, pivotOf);
        while pcol > 0 loop
          (pval, prow, pcomb, ppattern) := pivots[pivotOf[pcol]];
          a := -sparseGet(row, pcol) / pval;
          if a <> 0.0 then
            scale := max(scale, abs(a) * maxAbsEntry(prow));
            row := list(e for e guard Util.tuple21(e) <> pcol in sparseAxpy(row, a, prow));
            comb := sparseAxpy(comb, a, pcomb);
          end if;
          pattern := sortedUnionWithout(pattern, ppattern, pcol);
          pcol := firstPivot(pattern, pivotOf);
        end while;
        row := list(e for e guard abs(Util.tuple22(e)) > 1e-10 * scale in row);

        pcol := 0;
        pval := 0.0;
        for e in row loop
          if isEliminatedEntry(e, occurrence) and abs(Util.tuple22(e)) > abs(pval) then
            (pcol, pval) := e;
          end if;
        end for;
        if pcol > 0 then
          npivots := npivots + 1;
          pivots[npivots] := (pval, row, comb, pattern);
          pivotOf[pcol] := npivots;
        elseif not listEmpty(pattern) and not listEmpty(row) and List.all(comb, function isReplaceableEntry(canReplace = canReplace)) then
          eqn := BackendEquation.get(inEqns, i);
          eqn := BackendDAE.EQUATION(DAE.RCONST(0.0), combinedResidual(row, comb, inEqns, vars, funcs, scale),
            BackendEquation.equationSource(eqn), BackendEquation.getEquationAttributes(eqn));
          outEqns := BackendEquation.setAtIndex(outEqns, i, eqn);
          combined := (i, eqn) :: combined;
        end if;
      end if;
    end if;
  end for;

  if Flags.isSet(Flags.BLT_DUMP) and not listEmpty(combined) then
    BackendDump.dumpEquationList(list(Util.tuple22(c) for c in listReverse(combined)), "Constraint equations combined to eliminate variables with cancelling coefficients:");
  end if;
end eliminateCancellingVars;

protected function linearConstantCoefficients
"The coefficients of the variables of a scalar equation that is linear in them with
  constant coefficients, sorted by variable index."
  input BackendDAE.Equation eqn;
  input BackendDAE.Variables vars;
  input AvlTreePathFunction.Tree funcs;
  output Option<list<tuple<Integer, Real>>> coefs = NONE();
protected
  DAE.Exp res;
  Integer idx;
  Real value;
  list<tuple<Integer, Real>> lst = {};
algorithm
  if not isScalarEquation(eqn) then
    return;
  end if;
  try
    BackendDAE.RESIDUAL_EQUATION(exp = res) := BackendEquation.equationToResidualForm(eqn);
    false := Expression.expHasDer(res);
    for cr in Expression.extractUniqueCrefsFromExp(res, false) loop
      if BackendVariable.existsVar(cr, vars, false) then
        (_, idx) := BackendVariable.getVarSingle(cr, vars);
        value := Expression.toReal(Differentiate.differentiateExpSolve(res, cr, SOME(funcs)));
        if value <> 0.0 then
          lst := (idx, value) :: lst;
        end if;
      end if;
    end for;
    coefs := SOME(List.sort(lst, sparseEntryGt));
  else
  end try;
end linearConstantCoefficients;

protected function isScalarEquation
  input BackendDAE.Equation eqn;
  output Boolean b;
algorithm
  b := match eqn
    case BackendDAE.EQUATION() then BackendEquation.equationSize(eqn) == 1;
    case BackendDAE.RESIDUAL_EQUATION() then BackendEquation.equationSize(eqn) == 1;
    else false;
  end match;
end isScalarEquation;

protected function combinedResidual
  "sum(f * res) for the combination of equations, with the variables replaced by
  their combined coefficients. Other crefs whose coefficients cancel are removed."
  input list<tuple<Integer, Real>> row;
  input list<tuple<Integer, Real>> comb;
  input BackendDAE.EquationArray eqns;
  input BackendDAE.Variables vars;
  input AvlTreePathFunction.Tree funcs;
  input Real scale;
  output DAE.Exp res;
protected
  DAE.Exp e;
  list<DAE.Exp> terms = {};
algorithm
  for c in comb loop
    BackendDAE.RESIDUAL_EQUATION(exp = e) := BackendEquation.equationToResidualForm(BackendEquation.get(eqns, Util.tuple21(c)));
    e := Expression.traverseExpBottomUp(e, zeroVariable, vars);
    terms := Expression.expMul(DAE.RCONST(Util.tuple22(c)), e) :: terms;
  end for;
  (e, _) := ExpressionSimplify.simplify(Expression.makeSum(terms));
  for cr in Expression.extractUniqueCrefsFromExp(e, false) loop
    try
      true := abs(Expression.toReal(Differentiate.differentiateExpSolve(e, cr, SOME(funcs)))) <= 1e-10 * scale;
      e := Expression.traverseExpBottomUp(e, Expression.replaceCref, (cr, DAE.RCONST(0.0)));
    else
    end try;
  end for;
  terms := {e};
  for c in row loop
    e := Expression.crefExp(BackendVariable.varCref(BackendVariable.getVarAt(vars, Util.tuple21(c))));
    terms := Expression.expMul(DAE.RCONST(Util.tuple22(c)), e) :: terms;
  end for;
  (res, _) := ExpressionSimplify.simplify(Expression.makeSum(listReverse(terms)));
end combinedResidual;

protected function zeroVariable
  input DAE.Exp inExp;
  input BackendDAE.Variables vars;
  output DAE.Exp outExp;
  output BackendDAE.Variables outVars = vars;
algorithm
  outExp := match inExp
    case DAE.CREF() guard BackendVariable.existsVar(inExp.componentRef, vars, false) then DAE.RCONST(0.0);
    else inExp;
  end match;
end zeroVariable;

protected function isReplaceableEntry
  input tuple<Integer, Real> entry;
  input array<Boolean> canReplace;
  output Boolean b = if Util.tuple21(entry) <= arrayLength(canReplace) then canReplace[Util.tuple21(entry)] else false;
end isReplaceableEntry;

protected function isEliminatedEntry
  input tuple<Integer, Real> entry;
  input array<Integer> occurrence;
  output Boolean b = occurrence[Util.tuple21(entry)] == 1;
end isEliminatedEntry;

protected function firstPivot
  "the variable with the earliest pivot, 0 if there is none"
  input list<Integer> vars;
  input array<Integer> pivotOf;
  output Integer col = 0;
protected
  Integer first = 0, p;
algorithm
  for v in vars loop
    p := pivotOf[v];
    if p > 0 and (first == 0 or p < first) then
      first := p;
      col := v;
    end if;
  end for;
end firstPivot;

protected function sortedUnionWithout
  "union of two sorted lists without the given element"
  input list<Integer> l1;
  input list<Integer> l2;
  input Integer removed;
  output list<Integer> r = {};
protected
  list<Integer> rest1 = l1, rest2 = l2;
  Integer i, j;
algorithm
  while not listEmpty(rest1) and not listEmpty(rest2) loop
    i := listHead(rest1);
    j := listHead(rest2);
    if i <= j then
      rest1 := listRest(rest1);
      if i == j then
        rest2 := listRest(rest2);
      end if;
    else
      i := j;
      rest2 := listRest(rest2);
    end if;
    if i <> removed then
      r := i :: r;
    end if;
  end while;
  r := List.append_reverse(r, list(e for e guard e <> removed in (if listEmpty(rest1) then rest2 else rest1)));
end sortedUnionWithout;

protected function maxAbsEntry
  input list<tuple<Integer, Real>> v;
  output Real m = 0.0;
algorithm
  for e in v loop
    m := max(m, abs(Util.tuple22(e)));
  end for;
end maxAbsEntry;

protected function sparseEntryGt
  input tuple<Integer, Real> e1;
  input tuple<Integer, Real> e2;
  output Boolean b = Util.tuple21(e1) > Util.tuple21(e2);
end sparseEntryGt;

protected function sparseGet
  input list<tuple<Integer, Real>> v;
  input Integer index;
  output Real value = 0.0;
algorithm
  for e in v loop
    if Util.tuple21(e) == index then
      value := Util.tuple22(e);
      return;
    end if;
  end for;
end sparseGet;

protected function sparseAxpy
  "v + f*w for sparse vectors sorted by index"
  input list<tuple<Integer, Real>> v;
  input Real f;
  input list<tuple<Integer, Real>> w;
  output list<tuple<Integer, Real>> r = {};
protected
  list<tuple<Integer, Real>> v_rest = v, w_rest = w;
  Integer i, j;
  Real x, y;
algorithm
  while not listEmpty(v_rest) and not listEmpty(w_rest) loop
    (i, x) := listHead(v_rest);
    (j, y) := listHead(w_rest);
    if i < j then
      r := (i, x) :: r;
      v_rest := listRest(v_rest);
    elseif j < i then
      r := (j, f * y) :: r;
      w_rest := listRest(w_rest);
    else
      if x + f * y <> 0.0 then
        r := (i, x + f * y) :: r;
      end if;
      v_rest := listRest(v_rest);
      w_rest := listRest(w_rest);
    end if;
  end while;
  r := List.append_reverse(r, if listEmpty(v_rest) then list((Util.tuple21(e), f * Util.tuple22(e)) for e in w_rest) else v_rest);
end sparseAxpy;

protected function forceStateSelectNever
  input array<Integer> vec_old1;
  input array<Integer> vec_old2;
  input BackendDAE.Variables vars;
  input BackendDAE.EquationArray eqns;
  input BackendDAE.AdjacencyMatrixEnhanced me;
  input BackendDAE.Shared inShared;
  input BackendDAE.StateOrder so;
  output list<tuple<DAE.ComponentRef,Integer>> dummyStates;
  output list<tuple<DAE.ComponentRef,Integer>> states;
  output array<Integer> vec1 = vec_old1;
  output array<Integer> vec2 = vec_old2;
protected
  Integer nv, nv2, ne, never_i, eq_i, old_i;
  BackendDAE.Var var;
  HashTable3.HashTable ht;
  array<Integer> vec_res1, vec_res2;
  list<BackendDAE.Var> neverVars = {};
  BackendDAE.Variables neverVarsArray;
  list<Integer> neverIdx = {};
  BackendDAE.EqSystem syst2;
  BackendDAE.AdjacencyMatrixEnhanced me2;
  BackendDAE.AdjacencyMatrix m, mT;
  list<tuple<Integer,Integer>> tplLst;
  String msg;
algorithm
  nv := BackendVariable.varsSize(vars);
  ne := BackendEquation.equationArraySize(eqns);
  BackendDAE.STATEORDER(invHashTable = ht) := so;
  (dummyStates,states) := checkAssignment(1,nv,vec_old1,vars);

  for state in states loop
    var := BackendVariable.getVarAt(vars,Util.tuple22(state));
    if BackendVariable.varStateSelectNever(var) and not BaseHashTable.hasKey(BackendVariable.varCref(var), ht) then

      neverVars := var::neverVars;
      neverIdx := Util.tuple22(state)::neverIdx;
    end if;
  end for;

  // If there are any unmatched stateSelect.never vars dump them and start algorithm
  if not listEmpty(neverVars) then
    if Flags.isSet(Flags.BLT_DUMP) then
      BackendDump.dumpVarList(neverVars, "StateSelect.never variables that will tried to be forced as dummys");
    end if;

    // If there are unmatched equations try to match full system with casual rules for stateSelect.never vars
    if Matching.anyUnassigned(ne, vec2) then
      // non strict rules to be able to solve for nonlinear stateSelect.never states
      m := adjacencyMatrixfromEnhanced(me,vars,so);
      mT := AdjacencyMatrix.transposeAdjacencyMatrix(m,nv);

      BackendDAEEXT.setAssignment(ne,nv,vec2,vec1);
      Matching.matchingExternalsetAdjacencyMatrix(ne,nv,mT);
      /* Call with clearMatching = 0 to reuse old information */
      BackendDAEEXT.matching(ne,nv,3,-1,1.0,1);
      BackendDAEEXT.getAssignment(vec1,vec2);
      //(vec2,vec1,_) := Matching.ContinueMatching(mT,ne,nv,vec2,vec1);
      (dummyStates,states) := checkAssignment(1,nv,vec1,vars);

      // look for leftover unmatched stateSelect.never vars
      neverVars := {};
      neverIdx := {};
      for state in states loop
        var := BackendVariable.getVarAt(vars,Util.tuple22(state));
        if BackendVariable.varStateSelectNever(var) and not BaseHashTable.hasKey(BackendVariable.varCref(var), ht) then
          neverVars := var::neverVars;
          neverIdx := Util.tuple22(state)::neverIdx;
        end if;
      end for;
    end if;

    // if there are (still) unmatched never vars try to solve them individually and swap out in original matching
    if not listEmpty(neverVars) then
      neverVarsArray := BackendVariable.listVar1(neverVars);

      nv2 := BackendVariable.varsSize(neverVarsArray);
      syst2 := BackendDAEUtil.createEqSystem(neverVarsArray, eqns);
      (me2,_,_,_) :=  BackendDAEUtil.getAdjacencyMatrixEnhancedScalar(syst2,inShared,false);

      // non strict rules to be able to solve for nonlinear stateSelect.never states
      m := adjacencyMatrixfromEnhancedPartial(me2,vars,neverVarsArray,vec2,so);

      if not AdjacencyMatrix.isEmpty(m) then
        mT := AdjacencyMatrix.transposeAdjacencyMatrix(m,nv2);
        vec_res1 := arrayCreate(nv2,-1);
        vec_res2 := arrayCreate(ne,-1);
        BackendDAEEXT.setAssignment(ne,nv2,vec_res2,vec_res1);
        Matching.matchingExternalsetAdjacencyMatrix(ne,nv2,mT);
        BackendDAEEXT.matching(ne,nv2,3,-1,1.0,1);
        BackendDAEEXT.getAssignment(vec_res1,vec_res2);

        // swap out new matchings
        tplLst := List.zip(neverIdx,List.intRange(listLength(neverIdx)));
        for tpl in tplLst loop
          (never_i, eq_i) := tpl;
          // assigning matched never var to matched eq
          vec1[never_i] := vec_res1[eq_i];
          old_i := vec2[vec_res1[eq_i]];
          vec2[vec_res1[eq_i]] := never_i;
          // unassigning old matched var if the equation was matched
          if not intEq(old_i,-1) then
            vec1[old_i] := -1;
          end if;
        end for;
      end if;

      // look for leftover unmatched natural stateSelect.never vars and report them
      neverVars := {};
      neverIdx := {};
      for state in states loop
        var := BackendVariable.getVarAt(vars,Util.tuple22(state));
        if BackendVariable.varStateSelectNever(var)
          and BackendVariable.isNaturalState(var)
          and not BaseHashTable.hasKey(BackendVariable.varCref(var), ht) then
          neverVars := var::neverVars;
          neverIdx := Util.tuple22(state)::neverIdx;
        end if;
      end for;

      if not listEmpty(neverVars) then
        msg := BackendDump.varListStringShort(neverVars,"") +
        "They could not be forced to be statically selected as dummys, this could lead to errors during simulation, please use -d=bltdump for more information.\n";
        Error.addMessage(Error.STATE_STATESELECT_NEVER_FORCED, {msg});
      end if;
    end if;

    if Flags.isSet(Flags.BLT_DUMP) then
      print("\n###################################\n" +
            "INCLUDES FORCED STATESELECT.NEVER()\n" +
            "###################################\n");
    end if;

    (dummyStates,states) := checkAssignment(1,nv,vec1,vars);
  end if;
end forceStateSelectNever;

protected function selectBlock
  input list<Integer> comp;
  input Integer ne;
  output Boolean b;
algorithm
  b := match comp
    local
      Integer c;
      list<Integer> rest;
    case {} then false;
    case c::rest
      algorithm
        b := if intLe(c,ne) then selectBlock(rest,ne) else true;
      then
        b;
  end match;
end selectBlock;

protected function getCompsExtraEquations
  input list<Integer> comp;
  input Integer neqns;
  input list<Integer> iAcc;
  output list<Integer> oAcc;
protected
  list<Integer> eqns;
algorithm
  eqns := List.select1(comp,intLe,neqns);
  oAcc := listAppend(eqns,iAcc);
end getCompsExtraEquations;

protected function getCompsExtraVars
  input list<Integer> comp;
  input Integer nvars;
  input array<Integer> ass2;
  input list<Integer> iAcc;
  output list<Integer> oAcc;
protected
  list<Integer> vars;
algorithm
  vars := List.map1r(comp,arrayGet,ass2);
  vars := List.select1(vars,intLe,nvars);
  vars := List.select1(vars,intGt,0);
  oAcc := listAppend(vars,iAcc);
end getCompsExtraVars;

protected function getStateIndexes
  input BackendDAE.Var inVar;
  input tuple<array<Integer>,array<Integer>,Integer,Integer,BackendDAE.Variables,list<Integer>> inTpl;
  output BackendDAE.Var outVar;
  output tuple<array<Integer>,array<Integer>,Integer,Integer,BackendDAE.Variables,list<Integer>> outTpl;
algorithm
  (outVar,outTpl) := matchcontinue (inVar,inTpl)
    local
      DAE.ComponentRef cr;
      array<Integer> stateindexs,invmap;
      Integer indx,s,nv,newindx;
      BackendDAE.Variables hov;
      list<Integer> derstatesindexs;
    case (BackendDAE.VAR(varName=cr,varKind=BackendDAE.STATE()),(stateindexs,invmap,indx,nv,hov,derstatesindexs))
      algorithm
        (_,s) := BackendVariable.getVarSingle(cr, hov);
        newindx := nv+s;
        arrayUpdate(stateindexs,indx,newindx);
        arrayUpdate(invmap,s,indx);
      then (inVar,(stateindexs,invmap,indx+1,nv,hov,indx::derstatesindexs));
   case (_,(stateindexs,invmap,indx,nv,hov,derstatesindexs))
      then (inVar,(stateindexs,invmap,indx+1,nv,hov,derstatesindexs));
  end matchcontinue;
end getStateIndexes;

protected function getAdjacencyMatrixSelectStates
  input Integer nEqns;
  input BackendDAE.AdjacencyMatrix m "input/output";
  input BackendDAE.AdjacencyMatrixT mT "input/output";
  input BackendDAE.AdjacencyMatrix mo;
  input array<Integer> stateindexs;
protected
  list<Integer> row, negrow;
algorithm
  for i in nEqns:-1:1 loop
    // get row
    row := mo[i];
    // replace negative index with index from stateindexs
    row := List.map1(row,replaceStateIndex,stateindexs);
    // update m
    arrayUpdate(m,i,row);
    // update mT
    (row, negrow) := List.split1OnTrue(row, intGt, 0);
    List.fold1(row,Array.consToElement,i,mT);
    row := List.map(negrow,intAbs);
    List.fold1(row,Array.consToElement,-i,mT);
  end for;
end getAdjacencyMatrixSelectStates;

protected function replaceStateIndex
  input Integer iR;
  input array<Integer> stateindexs;
  output Integer oR;
protected
  Integer s,r;
algorithm
  oR := iR;
  if not intGt(iR,0) then
    r := intAbs(iR);
    s := stateindexs[r];
    if intGt(s,0) then
      oR := s;
    end if;
  end if;
end replaceStateIndex;

protected function getAdjacencyMatrixLevelEquations
"@author: Frenkel TUD 2013-01
  Calculates the adjacency matrix as an array of list of integers"
  input list<BackendDAE.Equation> iEqns;
  input BackendDAE.Variables vars;
  input Integer index "index";
  input Integer sindex "scalar index";
  input BackendDAE.AdjacencyMatrix m "input/output";
  input BackendDAE.AdjacencyMatrixT mT "input/output";
  input BackendDAE.AdjacencyMatrix om;
  input array<list<Integer>> mapEqnIncRow "input/output";
  input array<Integer> mapIncRowEqn "input/output";
  input array<Integer> stateindexs;
  input AvlTreePathFunction.Tree functionTree;
  input Boolean isInitial;
protected
  list<Integer> row, rowindxs, negrow;
  Integer i1, rowSize, size, idx = index, sidx = sindex;
algorithm
  for e in iEqns loop
    // compute the row
    (row, size) := BackendDAEUtil.adjacencyRow(e, vars, BackendDAE.SOLVABLE(), SOME(functionTree), {}, isInitial);
    row := BackendDAEUtil.uniqueRow(row);
    rowSize := sidx + size;
    i1 := idx+1;
    rowindxs := List.intRange2(sidx+1, rowSize);
    List.fold1r(rowindxs,arrayUpdate,i1,mapIncRowEqn);
    arrayUpdate(mapEqnIncRow,i1,rowindxs);
    // replace state indexes
    row := List.map1(row,replaceStateIndex,stateindexs);
    // update m
    List.fold1r(rowindxs,arrayUpdate,row,m);
    // update mT
    (row,negrow) := List.split1OnTrue(row, intGt, 0);
    List.fold1(row,Array.appendToElement,rowindxs,mT);
    row := List.map(negrow,intAbs);
    rowindxs := List.map(rowindxs,intNeg);
    List.fold1(row,Array.appendToElement,rowindxs,mT);
    // next equation
    idx := i1;
    sidx := rowSize;
  end for;
end getAdjacencyMatrixLevelEquations;

protected function partitionSystem
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrixT mT;
  output list<list<Integer>> systs;
protected
  array<Integer> rowmarkarr,collmarkarr;
  Integer nsystems,neqns;
  array<list<Integer>> systsarr;
algorithm
  neqns := arrayLength(m);
  // array to mark the independent systems
  rowmarkarr := arrayCreate(neqns,0);
  collmarkarr := arrayCreate(arrayLength(mT),0);
  // mark the systems
  nsystems := partitionSystem1(neqns,m,mT,rowmarkarr,collmarkarr,1);
  // splitt it in independen systems
  systsarr := arrayCreate(nsystems,{});
  systsarr := partitionSystemSplitt(neqns,rowmarkarr,systsarr);
  systs := arrayList(systsarr);
end partitionSystem;

protected function partitionSystem1
  input Integer index;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrix mT;
  input array<Integer> rowmarkarr;
  input array<Integer> collmarkarr;
  input Integer iNSystems;
  output Integer oNSystems = iNSystems;
protected
  list<Integer> rows;
algorithm
  for i in index:-1:1 loop
    if not intGt(rowmarkarr[i],0) then
      // if unmarked then increse nsystems
      arrayUpdate(rowmarkarr,i,oNSystems);
      rows := List.select(m[i], Util.intPositive);
      oNSystems := partitionSystemstraverseRows(rows,{},m,mT,rowmarkarr,collmarkarr,oNSystems);
    end if;
  end for;
  oNSystems := oNSystems-1;
end partitionSystem1;

protected function partitionSystemstraverseRows
  input list<Integer> iRows;
  input list<Integer> iQueue;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrix mT;
  input array<Integer> rowmarkarr;
  input array<Integer> collmarkarr;
  input Integer iNSystems;
  output Integer oNSystems;
protected
  list<Integer> rows = iRows, queue = iQueue, colls;
  Integer r;
algorithm
  while true loop
    if listEmpty(rows) then
      if listEmpty(queue) then
        oNSystems := iNSystems+1;
        return;
      end if;
      rows := queue;
      queue := {};
    else
      r::rows := rows;
      if not intGt(collmarkarr[r],0) then
        // if unmarked then add
        arrayUpdate(collmarkarr,r,iNSystems);
        colls := List.select(mT[r], Util.intPositive);
        colls := List.select1r(colls,Matching.isUnAssigned, rowmarkarr);
        List.fold1(colls, markTrue, iNSystems, rowmarkarr);
        queue := listAppend(List.select1r(List.flatten(List.map1r(colls,arrayGet,m)),Matching.isUnAssigned, collmarkarr), queue);
      end if;
    end if;
  end while;
end partitionSystemstraverseRows;

protected function partitionSystemSplitt
  input Integer index;
  input array<Integer> rowmarkarr;
  input array<list<Integer>> systsarr;
  output array<list<Integer>> osystsarr = systsarr;
algorithm
  for i in index:-1:1 loop
    osystsarr := Array.consToElement(rowmarkarr[i], i, osystsarr);
  end for;
end partitionSystemSplitt;

protected function processComps4New
"author: Frenkel TUD 2012-12
  process all strong connected components of the system and collect the
  derived equations for dummy state selection"
  input list<list<Integer>> iSets;
  input Integer inVarSize;
  input Integer inEqnsSize;
  input BackendDAE.Variables iVars;
  input BackendDAE.EquationArray iEqns;
  input BackendDAE.AdjacencyMatrix inM;
  input BackendDAE.AdjacencyMatrixT inMT;
  input array<list<Integer>> inMapEqnIncRow;
  input array<Integer> inMapIncRowEqn;
  input array<Integer> vec1;
  input array<Integer> vec2;
  input Integer level;
  input BackendDAE.Shared iShared;
  input StateSets iStateSets;
  output list<BackendDAE.Var> outDummyVars = {};
  output list<DAE.ComponentRef> outDummyStates = {};
  output StateSets oStateSets = iStateSets;
protected
  array<Integer> mapIncRowEqn1,ass1arr;
  list<DAE.ComponentRef> dummyStates;
  BackendDAE.Variables vars;
  BackendDAE.EquationArray eqns,eqns1 = iEqns;
  BackendDAE.EqSystem syst;
  list<Integer> seteqns,unassigned,assigned,set,statevars,ass1,ass2,assigend1,range;
  list<BackendDAE.Var> varlst;
  array<Boolean> flag;
  list<BackendDAE.Equation> eqnlst;
  list<tuple<DAE.ComponentRef, Integer>> states1,dstates1;
  Integer nstatevars,nassigned,nunassigned,nass1arr,n,nv,ne;
algorithm
  try
    for seteqns in iSets loop
      if not listEmpty(List.select1r(seteqns,Matching.isUnAssigned,vec1)) then  // ignore sets without unassigned equations, because all assigned states already in dummy states
        //  print("seteqns: " + intString(listLength(seteqns)) + "\n");
        //  print(stringDelimitList(List.map(seteqns,intString),", ") + "\n");
        unassigned := List.select1r(seteqns,Matching.isUnAssigned,vec1);
        n := arrayLength(inM);
        set := getEqnsforDynamicStateSelection(unassigned,n,inM,inMT,vec1,vec2,inMapEqnIncRow,inMapIncRowEqn);
        assigned := List.select1r(set,Matching.isAssigned,vec1);
        //  print("Set: " + intString(listLength(set)) + "\n");
        //  print(stringDelimitList(List.map(set,intString),", ") + "\n");
        //  print("assigned: " + intString(listLength(assigned)) + "\n");
        //  print(stringDelimitList(List.map(assigned,intString),", ") + "\n");
        flag := arrayCreate(inVarSize,true);
        (statevars,_) := List.fold3(set,getSetStates,flag,inM,vec2,({},{}));
        //  print("Statevars: " + intString(listLength(statevars)) + "\n");
        //  print(stringDelimitList(List.map(statevars,intString),", ") + "\n");
        //  print("Select " + intString(listLength(unassigned)) + " from " + intString(listLength(statevars)) + "\n");
        nstatevars := listLength(statevars);
        ass1 := List.consN(nstatevars, -1, {});
        nunassigned := listLength(unassigned);
        ass2 := List.consN(nunassigned, -1, {});
        varlst := List.map1r(statevars,BackendVariable.getVarAt,iVars);
        assigend1 := List.map1r(unassigned,arrayGet,inMapIncRowEqn);
        n := arrayLength(inMapIncRowEqn);
        assigend1 := List.uniqueIntN(assigend1,n);
        //  print("BackendEquation.getList " + stringDelimitList(List.map(assigend1,intString),", ") + "\n");
        eqnlst := BackendEquation.getList(assigend1, eqns1);
        //  print("BackendEquation.delete " + stringDelimitList(List.map(assigend1,intString),", ") + "\n");
        eqns1 := List.fold(assigend1,BackendEquation.delete,eqns1);
        nassigned := listLength(assigned);
        flag := arrayCreate(inEqnsSize,true);
        (eqnlst,varlst,ass1,ass2,eqns1) := getSetSystem(assigned,inMapEqnIncRow,inMapIncRowEqn,vec1,iVars,eqns1,flag,nassigned,eqnlst,varlst,ass1,ass2);
        eqns := BackendEquation.listEquation(eqnlst);
        vars := BackendVariable.listVar1(varlst);
        syst := BackendDAEUtil.createEqSystem(vars, eqns);
        //  BackendDump.printEqSystem(syst);
        //  BackendDump.dumpMatching(listArray(ass1));
        //  BackendDump.dumpMatching(listArray(ass2));
        (_,_,_,mapIncRowEqn1) := BackendDAEUtil.getAdjacencyMatrixEnhancedScalar(syst,iShared,false);
        ass1arr := listArray(ass1);
        nass1arr := arrayLength(ass1arr);
        (dstates1,states1) := checkAssignment(1,nass1arr,ass1arr,vars);
        assigend1 := if not listEmpty(assigned) then List.intRange2(1,nassigned) else {};
        nunassigned := nassigned+nunassigned;
        nassigned := nassigned+1;
        range := List.intRange2(nassigned,nunassigned);
        nv := BackendVariable.varsSize(vars);
        ne := BackendEquation.equationArraySize(eqns);
        (varlst,oStateSets) := selectDummyDerivatives2new(dstates1,states1,range,assigend1,vars,nv,eqns,ne,mapIncRowEqn1,level,oStateSets);
        dummyStates := List.map(varlst,BackendVariable.varCref);
        outDummyStates := List.append_reverse(dummyStates, outDummyStates);
        outDummyVars := listAppend(varlst, outDummyVars);
      end if;
    end for;

    outDummyStates := MetaModelica.Dangerous.listReverseInPlace(outDummyStates);
  else
    Error.addMessage(Error.INTERNAL_ERROR, {"- IndexReduction.processComps4New failed!"});
    fail();
  end try;
end processComps4New;

protected function forceInlinEqn
  input DAE.Exp inExp;
  input AvlTreePathFunction.Tree inFuncs;
  output DAE.Exp e;
  output AvlTreePathFunction.Tree funcs;
algorithm
  funcs := inFuncs;
  (e,_,_) := Inline.forceInlineExp(inExp,(SOME(funcs),{DAE.NORM_INLINE(),DAE.DEFAULT_INLINE()}),DAE.emptyElementSource,Ceval.cevalSimpleWithFunctionTreeReturnExp);
end forceInlinEqn;

protected function getSetSystem
  input list<Integer> iEqns;
  input array<list<Integer>> inMapEqnIncRow;
  input array<Integer> inMapIncRowEqn;
  input array<Integer> vec1;
  input BackendDAE.Variables iVars;
  input BackendDAE.EquationArray iEqnsArr;
  input array<Boolean> flag;
  input Integer n;
  input list<BackendDAE.Equation> iEqnsLst;
  input list<BackendDAE.Var> iVarsLst;
  input list<Integer> iAss1;
  input list<Integer> iAss2;
  output list<BackendDAE.Equation> oEqnsLst;
  output list<BackendDAE.Var> oVarsLst;
  output list<Integer> oAss1;
  output list<Integer> oAss2;
  output BackendDAE.EquationArray oEqnsArr;
algorithm
  (oEqnsLst,oVarsLst,oAss1,oAss2,oEqnsArr) :=
  match iEqns
    local
      Integer e,e1;
      list<Integer> rest,eqns,vindx,ass,ass1,ass2;
      BackendDAE.Equation eqn;
      list<BackendDAE.Var> varlst;
      BackendDAE.EquationArray eqnarr;
    case {} then (iEqnsLst,iVarsLst,iAss1,iAss2,iEqnsArr);
    case e::rest
      guard flag[e] and intGt(vec1[e],0)
      algorithm
        e1 := inMapIncRowEqn[e];
        // print("BackendEquation.get " + intString(e1) + "\n");
        eqn := BackendEquation.get(iEqnsArr,e1);
        eqnarr := BackendEquation.delete(e1,iEqnsArr);
        eqns := inMapEqnIncRow[e1];
        List.fold1r(eqns,arrayUpdate,false,flag);
        vindx := List.map1r(eqns,arrayGet,vec1);
        varlst := listAppend(List.map1r(vindx,BackendVariable.getVarAt,iVars), iVarsLst);
        ass := List.intRange2(n-listLength(eqns)+1, n);
        ass1 := listAppend(ass,iAss1);
        ass2 := listAppend(ass,iAss2);
        (oEqnsLst,oVarsLst,ass1,ass2,eqnarr) := getSetSystem(rest,inMapEqnIncRow,inMapIncRowEqn,vec1,iVars,eqnarr,flag,n-listLength(eqns),eqn::iEqnsLst,varlst,ass1,ass2);
      then
        (oEqnsLst,oVarsLst,ass1,ass2,eqnarr);
    case _::rest
      algorithm
        (oEqnsLst,oVarsLst,ass1,ass2,eqnarr) := getSetSystem(rest,inMapEqnIncRow,inMapIncRowEqn,vec1,iVars,iEqnsArr,flag,n,iEqnsLst,iVarsLst,iAss1,iAss2);
      then
        (oEqnsLst,oVarsLst,ass1,ass2,eqnarr);
  end match;
end getSetSystem;

protected function getSetStates
  input Integer e;
  input array<Boolean> flag;
  input BackendDAE.AdjacencyMatrix inM;
  input array<Integer> vec2;
  input tuple<list<Integer>,list<Integer>> iStates;
  output tuple<list<Integer>,list<Integer>> oStates;
algorithm
  oStates := List.fold3(inM[e],getSetEqnStates,flag,inM,vec2,iStates);
end getSetStates;

protected function getSetEqnStates
  input Integer v;
  input array<Boolean> flag;
  input BackendDAE.AdjacencyMatrix inM;
  input array<Integer> vec2;
  input tuple<list<Integer>,list<Integer>> iStates;
  output tuple<list<Integer>,list<Integer>> oStates;
protected
 list<Integer> states,dstates;
algorithm
  (states,dstates) := iStates;
  states := List.consOnTrue(intLt(vec2[v],1) and flag[v],v,states);
  dstates := List.consOnTrue(intGt(vec2[v],0) and flag[v],v,dstates);
  arrayUpdate(flag,v,false);
  oStates := (states,dstates);
end getSetEqnStates;

protected function getEqnsforDynamicStateSelection
"function getEqnsforDynamicStateSelection, collect all equations for the dynamic state selection set from the
 unmatched equations
 author: Frenkel TUD 2012-12"
  input list<Integer> U;
  input Integer neqns;
  input BackendDAE.AdjacencyMatrix m "m[eqnindx] = list(varindx)";
  input BackendDAE.AdjacencyMatrixT mT "mT[varindx] = list(eqnindx)";
  input array<Integer> ass1 "ass[eqnindx]=varindx";
  input array<Integer> ass2 "ass[varindx]=eqnindx";
  input array<list<Integer>> mapEqnIncRow;
  input array<Integer> mapIncRowEqn;
  output list<Integer> eqns;
algorithm
  eqns := match U
    local
      array<Integer> colummarks;
    case {} then {};
    case _
      algorithm
        colummarks := arrayCreate(neqns,0);
      then
        getEqnsforDynamicStateSelection1(U,m,mT,1,colummarks,ass1,ass2,mapEqnIncRow,mapIncRowEqn,{});
  end match;
end getEqnsforDynamicStateSelection;

protected function getEqnsforDynamicStateSelection1
"function getEqnsforDynamicStateSelection1, helper for getEqnsforDynamicStateSelection
 author: Frenkel TUD 2012-12"
  input list<Integer> U;
  input BackendDAE.AdjacencyMatrix m "m[eqnindx] = list(varindx)";
  input BackendDAE.AdjacencyMatrixT mT "mT[varindx] = list(eqnindx)";
  input Integer mark;
  input array<Integer> colummarks;
  input array<Integer> ass1 "ass[eqnindx]=varindx";
  input array<Integer> ass2 "ass[varindx]=eqnindx";
  input array<list<Integer>> mapEqnIncRow "eqn indx -> skalar Eqn indexes";
  input array<Integer> mapIncRowEqn "scalar eqn index -> eqn indx";
  input list<Integer> inSubset;
  output list<Integer> outSubset;
algorithm
  outSubset:= match U
    local
      list<Integer> rest,eqns,set;
      Integer e,e1;
    case {} then inSubset;
    case e::rest
      guard intEq(colummarks[e],0)
      algorithm
        // row is not visited
        // if it is a multi dim equation take all scalare equations
        e1 := mapIncRowEqn[e];
        eqns := mapEqnIncRow[e1];
        List.fold1r(eqns,arrayUpdate,mark,colummarks);
        //  print("Seach for unassigned Eqns " + stringDelimitList(List.map(eqns,intString),", ") + "\n");
        (set,_) := getEqnsforDynamicStateSelectionPhase(eqns,m,mT,mark,colummarks,ass1,ass2,mapEqnIncRow,mapIncRowEqn,inSubset,false);
      then
        getEqnsforDynamicStateSelection1(rest,m,mT,mark+1,colummarks,ass1,ass2,mapEqnIncRow,mapIncRowEqn,set);
    case _::rest
      then
        getEqnsforDynamicStateSelection1(rest,m,mT,mark,colummarks,ass1,ass2,mapEqnIncRow,mapIncRowEqn,inSubset);
  end match;
end getEqnsforDynamicStateSelection1;

protected function getEqnsforDynamicStateSelectionPhase
"author: Frenkel TUD 2012-12"
  input list<Integer> elst;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrixT mT;
  input Integer mark;
  input array<Integer> colummarks;
  input array<Integer> ass1;
  input array<Integer> ass2;
  input array<list<Integer>> mapEqnIncRow "eqn indx -> skalar Eqn indexes";
  input array<Integer> mapIncRowEqn "scalar eqn index -> eqn indx";
  input list<Integer> inSubset;
  input Boolean iFound;
  output list<Integer> outSubset;
  output Boolean oFound;
algorithm
  (outSubset,oFound) :=
  match elst
    local
      Integer e;
      list<Integer> rows,rest,set;
      Boolean found;
    case {} then (inSubset,iFound);
    case e::rest
      algorithm
        // traverse all adiacent rows but not the assigned
        rows := List.select(m[e], Util.intPositive);
        rows := List.removeOnTrue(ass1[e], intEq, rows);
        // print("search in Rows " + stringDelimitList(List.map(rows,intString),", ") + " from " + intString(e) + "\n");
        (set,found) := getEqnsforDynamicStateSelectionRows(rows,m,mT,mark,colummarks,ass1,ass2,mapEqnIncRow,mapIncRowEqn,inSubset,false);
        // print("add " + boolString(found) + " equation " + intString(e) + "\n");
        set := List.consOnTrue(found, e, set);
        arrayUpdate(colummarks,e,if found then mark else colummarks[e]);
        (set,found) := getEqnsforDynamicStateSelectionPhase(rest,m,mT,mark,colummarks,ass1,ass2,mapEqnIncRow,mapIncRowEqn,set,found or iFound);
      then
        (set,found);
  end match;
end getEqnsforDynamicStateSelectionPhase;

protected function getEqnsforDynamicStateSelectionRows
"author: Frenkel TUD 2012-12"
  input list<Integer> rows;
  input BackendDAE.AdjacencyMatrix m;
  input BackendDAE.AdjacencyMatrixT mT;
  input Integer mark;
  input array<Integer> colummarks;
  input array<Integer> ass1;
  input array<Integer> ass2;
  input array<list<Integer>> mapEqnIncRow "eqn indx -> skalar Eqn indexes";
  input array<Integer> mapIncRowEqn "scalar eqn index -> eqn indx";
  input list<Integer> inSubset;
  input Boolean iFound;
  output list<Integer> outSubset;
  output Boolean oFound;
algorithm
  (outSubset,oFound):=
  match rows
    local
      list<Integer> rest,set,eqns;
      Integer rc,r,e;
      Boolean b;
    case {} then (inSubset,iFound);
    case r::rest
      guard not intGt(ass2[r],0)
      algorithm
        // row is free
        // print("check Row " + intString(r) + "\n");
        // print("check Colum " + intString(rc) + "\n");
        // print("Found free eqn " + intString(rc) + "\n");
        (set,b) := getEqnsforDynamicStateSelectionRows(rest,m,mT,mark,colummarks,ass1,ass2,mapEqnIncRow,mapIncRowEqn,inSubset,true);
      then
        (set,b);
    case r::rest
      guard intGt(ass2[r],0) and intEq(colummarks[ass2[r]],0)
      algorithm
        // row is matched
        rc := ass2[r];
        // print("check Row " + intString(r) + "\n");
        // print("check Colum " + intString(rc) + "\n");
        // if it is a multi dim equation take all scalare equations
        e := mapIncRowEqn[rc];
        eqns := mapEqnIncRow[e];
        List.fold1r(eqns,arrayUpdate,if iFound then mark else -mark,colummarks);
        // print("traverse Eqns " + stringDelimitList(List.map(eqns,intString),", ") + "\n");
        (set,b) := getEqnsforDynamicStateSelectionPhase(eqns,m,mT,mark,colummarks,ass1,ass2,mapEqnIncRow,mapIncRowEqn,inSubset,false);
        eqns := if b and not iFound then eqns else {};
        List.fold1r(eqns,arrayUpdate,mark,colummarks);
        (set,b) := getEqnsforDynamicStateSelectionRows(rest,m,mT,mark,colummarks,ass1,ass2,mapEqnIncRow,mapIncRowEqn,set,b or iFound);
      then
        (set,b);
    case r::rest
      guard intGt(ass2[r],0)
      algorithm
        // row is matched
        rc := ass2[r];
        // print("check Row " + intString(r) + "\n");
        // print("check Colum " + intString(rc) + "\n");
        b := intGt(colummarks[rc],0);
        // print("Found " + boolString(b) + " equation " + intString(rc) + "\n");
        (set,b) := getEqnsforDynamicStateSelectionRows(rest,m,mT,mark,colummarks,ass1,ass2,mapEqnIncRow,mapIncRowEqn,inSubset,b or iFound);
      then
        (set,b);
  end match;
end getEqnsforDynamicStateSelectionRows;

protected function removeFirstOrgEqns
"author: Frenkel TUD 2011-11
  removes the first equation of each the orgeqn list."
  input BackendDAE.ConstraintEquations inOrgEqns;
  output list<BackendDAE.Equation> outEqnsLst = {};
  output BackendDAE.ConstraintEquations outOrgEqns;
  output list<Integer> outIndices = {} "system index of each equation";
protected
  list<BackendDAE.Equation> orgeqns;
  Integer e, numEqs;
algorithm
  outOrgEqns := inOrgEqns;
  numEqs := arrayLength(inOrgEqns);
  for e in 1:numEqs loop
    orgeqns := arrayGet(outOrgEqns,e);
    if not listEmpty(orgeqns) then
      (outEqnsLst, orgeqns) := match orgeqns
                               local BackendDAE.Equation eqn; list<BackendDAE.Equation> eqns;
                               case {eqn} then (eqn :: outEqnsLst, {});
                               case eqn::eqns then (eqn :: outEqnsLst, eqns);
                               end match;
      arrayUpdate(outOrgEqns,e,orgeqns);
      outIndices := e :: outIndices;
    end if;
  end for;
end removeFirstOrgEqns;

protected function sortStateCandidatesVars
"author: Frenkel TUD 2012-08
  sort the state candidates"
  input BackendDAE.Variables inVars;
  input BackendDAE.Variables allVars;
  input Option<BackendDAE.AdjacencyMatrix> m;
  output BackendDAE.Variables outStates;
protected
  Integer varsize;
  list<Integer> varIndices;
  list<tuple<Integer,Real>> prioTuples;
  BackendDAE.Var v;
  DAE.ComponentRef varCref;
  Real prio1,prio2;
  array<Real> prio;
  array<Integer> index;
  Integer idx;
  list<BackendDAE.Var> vlst;
algorithm
  varsize := BackendVariable.varsSize(inVars);
  index := arrayCreate(varsize, -1);
  prio := arrayCreate(varsize, -1.0);

  for idx in 1:varsize loop
    v := BackendVariable.getVarAt(inVars,idx);
    (prio1, prio2) := varStateSelectPrio(v,allVars,idx,m);
    prio[idx] := prio1 + prio2;
    index[idx] := idx;
    if Flags.isSet(Flags.DUMMY_SELECT) then
      varCref := BackendVariable.varCref(v);
      BackendDump.debugStrCrefStrRealStrRealStrRealStr("Calc Prio for ",varCref,"\n Prio StateSelect : ",prio1,"\n Prio Heuristik : ",prio2,"\n ### Prio Result : ",prio[idx],"\n");
    end if;
  end for;

  //sort
  prioTuples := list( (index[idx] ,prio[idx]) for idx in varsize:-1:1);
  prioTuples := List.sort(prioTuples,sortprioTuples);
  varIndices := list(Util.tuple21(elem)  for elem in prioTuples);
  vlst := list(BackendVariable.getVarAt(inVars,idx) for idx in varIndices);
  outStates := BackendVariable.listVar1(vlst);

end sortStateCandidatesVars;

protected function sortprioTuples
"author: Frenkel TUD 2011-05
  helper for sortStateCandidates"
  input tuple<Integer,Real> inTpl1;
  input tuple<Integer,Real> inTpl2;
  output Boolean b;
algorithm
  b:=  Util.tuple22(inTpl1) > Util.tuple22(inTpl2);
end sortprioTuples;

protected function varStateSelectPrio
"
Calculates a priority contribution bases on the stateSelect attribute and heuristic.
"
  input BackendDAE.Var v;
  input BackendDAE.Variables vars;
  input Integer index;
  input Option<BackendDAE.AdjacencyMatrix> m;
  output Real prio_att;
  output Real prio_heu;
algorithm
  prio_att := varStateSelectPrioAttribute(v);
  prio_heu := varStateSelectHeuristicPrio(v, vars, index, m);
end varStateSelectPrio;

protected function varStateSelectHeuristicPrio
"author: Frenkel TUD 2012-08"
  input BackendDAE.Var v;
  input BackendDAE.Variables vars;
  input Integer index;
  input Option<BackendDAE.AdjacencyMatrix> m;
  output Real prio;
protected
  Real prio1,prio2,prio3,prio4,prio5;
  Boolean bstart, bfixed;
algorithm
  // start?
  bstart := isSome(BackendVariable.varStartValueOption(v));
  // fixed?
  bfixed := BackendVariable.varFixed(v);
  if bstart and bfixed then
    prio1 := 0.5;
    prio2 := 0.5;
  elseif bfixed then
    prio1 := 0.1;
    prio2 := 0.5;
  elseif bstart then
    prio1 := 0.1;
    prio2 := 0.0;
  else
    prio1 := 0.0;
    prio2 := 0.0;
  end if;

  prio3 := varStateSelectHeuristicPrio3(v);
  prio4 := varStateSelectHeuristicPrio4(v,vars);
  prio5 := varStateSelectHeuristicPrio5(v,index,m);
  prio := prio1 + prio2 + prio3 + prio4 + prio5;
  printVarListtateSelectHeuristicPrio(prio1,prio2,prio3,prio4,prio5);

end varStateSelectHeuristicPrio;

protected function printVarListtateSelectHeuristicPrio
  input Real Prio1;
  input Real Prio2;
  input Real Prio3;
  input Real Prio4;
  input Real Prio5;
algorithm
  if Flags.isSet(Flags.DUMMY_SELECT) then
    print("Prio 1 : " + realString(Prio1) + "\n");
    print("Prio 2 : " + realString(Prio2) + "\n");
    print("Prio 3 : " + realString(Prio3) + "\n");
    print("Prio 4 : " + realString(Prio4) + "\n");
    print("Prio 5 : " + realString(Prio5) + "\n");
  end if;
end printVarListtateSelectHeuristicPrio;

protected function varStateSelectHeuristicPrio5
"author: Frenkel TUD 2013-01
  Helper function to varStateSelectHeuristicPrio.
  added prio for states/variables, good state have much edges -> brackes loops"
  input BackendDAE.Var v;
  input Integer index;
  input Option<BackendDAE.AdjacencyMatrix> om;
  output Real prio;
algorithm
  prio := match om
    local
      list<Integer> row;
      BackendDAE.AdjacencyMatrix m;
      Real n;
    case NONE() then 0.0;
    case SOME(m)
      algorithm
        row := m[index];
        n := intReal(arrayLength(m)) + 1.0;
        n := intReal(listLength(row))/n;
      then 0.3*n;
  end match;
end varStateSelectHeuristicPrio5;

protected function varStateSelectHeuristicPrio4
"author: Frenkel TUD 2012-08
  Helper function to varStateSelectHeuristicPrio.
  added prio for states/variables wich are derivatives of deselected states"
  input BackendDAE.Var inVar;
  input BackendDAE.Variables vars;
  output Real prio;
algorithm
  prio := matchcontinue inVar
    local
      DAE.ComponentRef cr;
      BackendDAE.Var v;
      Boolean b;
    case BackendDAE.VAR(varKind=BackendDAE.STATE(derName=SOME(cr)))
      algorithm
        (v,_) := BackendVariable.getVarSingle(cr, vars);
        b := BackendVariable.isDummyStateVar(v);
        prio := if b then 0.0 else 0.55;
      then prio;
    else 0.0;
  end matchcontinue;
end varStateSelectHeuristicPrio4;

protected function varStateSelectHeuristicPrio3
"author: Frenkel TUD 2012-04
  Helper function to varStateSelectHeuristicPrio.
  added prio for variables with $DER. name. Thouse are dummy_states
  added by index reduction from normal variables"
  input BackendDAE.Var v;
  output Real prio;
algorithm
  prio := matchcontinue v
    local
      DAE.ComponentRef cr;
    case BackendDAE.VAR(varName=cr)
      guard stringEq( ComponentReferenceBasics.crefFirstIdent(cr),DAE.derivativeNamePrefix)
      then -5.0;
    else 0.0;
  end matchcontinue;
end varStateSelectHeuristicPrio3;

protected function varStateSelectPrioAttribute
"Helper function to calculateVarPriorities.
  Calculates a priority contribution bases on the stateSelect attribute."
  input BackendDAE.Var v;
  output Real prio;
  protected
  DAE.StateSelect ss;
algorithm
  ss := BackendVariable.varStateSelect(v);
  prio := match ss
          case DAE.NEVER() then if BackendVariable.isArtificialState(v) then -15.0 else -20.0;
          case DAE.AVOID() then -1.5;
          case DAE.DEFAULT() then 0.0;
          case DAE.PREFER() then 1.5;
          case DAE.ALWAYS() then 20.0;
          end match;
end varStateSelectPrioAttribute;

protected function selectDummyDerivatives2new
"author: Frenkel TUD 2012-05
  select dummy derivatives from strong connected component"
  input list<tuple<DAE.ComponentRef, Integer>> dstates;
  input list<tuple<DAE.ComponentRef, Integer>> states;
  input list<Integer> unassignedEqns;
  input list<Integer> assignedEqns;
  input BackendDAE.Variables vars;
  input Integer varSize;
  input BackendDAE.EquationArray eqns;
  input Integer eqnsSize;
  input array<Integer> mapIncRowEqn;
  input Integer level;
  input StateSets iStateSets;
  output list<BackendDAE.Var> outDummyVars;
  output StateSets oStateSets;
algorithm
  (outDummyVars,oStateSets) :=
  matchcontinue dstates
      local
        list<BackendDAE.Var> varlst,statecandidates,ovarlst;
        Integer unassignedEqnsSize,size,rang;
        list<BackendDAE.Equation> eqnlst,oeqnlst;
        list<Integer> unassignedEqns1,assignedEqns1;
    case _
      guard intEq(listLength(dstates),eqnsSize)
      algorithm
        if Flags.isSet(Flags.BLT_DUMP) then
          print("Select as States(1):\n");
          BackendDump.debuglst(states,dumpStates,"\n","\n");
          print("Select as dummyStates(1):\n");
          BackendDump.debuglst(dstates,dumpStates,"\n","\n");
        end if;
      then
        ({},iStateSets);
    case _
      algorithm
        unassignedEqnsSize := listLength(unassignedEqns);
        size := listLength(states);
        rang := size-unassignedEqnsSize;
        true := intGt(rang,0);
        if Flags.isSet(Flags.BLT_DUMP) then
          BackendDump.debugStrIntStrIntStr("Select ",rang," from ",size," States\n");
          BackendDump.debuglst(states,dumpStates,"\n","\n");
          print("Select as dummyStates(2):\n");
          BackendDump.debuglst(dstates,dumpStates,"\n","\n");
        end if;
        // collect information for stateset
        statecandidates := List.map1r(List.map(states,Util.tuple22),BackendVariable.getVarAt,vars);
        unassignedEqns1 := List.uniqueIntN(List.map1r(unassignedEqns,arrayGet,mapIncRowEqn), eqnsSize);
        eqnlst := BackendEquation.getList(unassignedEqns1, eqns);
        ovarlst := List.map1r(List.map(dstates,Util.tuple22),BackendVariable.getVarAt,vars);
        assignedEqns1 := List.uniqueIntN(List.map1r(assignedEqns,arrayGet,mapIncRowEqn), eqnsSize);
        oeqnlst := BackendEquation.getList(assignedEqns1, eqns);
        // add dummy states
        varlst := List.map1r(List.map(states,Util.tuple22),BackendVariable.getVarAt,vars);
      then
        (varlst,(level,rang,size,unassignedEqnsSize,statecandidates,eqnlst,ovarlst,oeqnlst)::iStateSets);
   // dummy derivative case - no dynamic state selection
   case _
      algorithm
        unassignedEqnsSize := listLength(unassignedEqns);
        size := listLength(states);
        rang := size-unassignedEqnsSize;
        if intLt(rang,0) then
          Error.addMessage(Error.INTERNAL_ERROR, {"Selection of DummyDerivatives failed due to negative system rank of "+intString(rang)+"!
           There are "+intString(unassignedEqnsSize)+" unassigned equations and "+intString(size)+" potential states.\n"}); end if;
        true := intEq(rang,0);
        if Flags.isSet(Flags.BLT_DUMP) then
          print("Select as dummyStates(3):\n");
          BackendDump.debuglst(states,dumpStates,"\n","\n");
        end if;
        // add dummy states
        varlst := List.map1r(List.map(states,Util.tuple22),BackendVariable.getVarAt,vars);
      then
        (varlst,iStateSets);
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {"- IndexReduction.selectDummyDerivatives2new failed!"});
      then
        fail();
  end matchcontinue;
end selectDummyDerivatives2new;

protected function makeStateCandidateDer
  "der(x), or $DER.x if it already exists: nothing replaces der($DER.x) afterwards."
  input BackendDAE.Var inVar;
  input BackendDAE.Variables inVars;
  output DAE.Exp outExp;
protected
  DAE.ComponentRef dcr = ComponentReference.crefPrefixDer(BackendVariable.varCref(inVar));
algorithm
  outExp := if BackendVariable.containsCref(dcr, inVars) then Expression.crefExp(dcr)
                                                         else makeder(BackendVariable.varExp(inVar));
end makeStateCandidateDer;

public function makeder "Author: Frenkel TUD 2012-09"
  input DAE.Exp inExp;
  output DAE.Exp outExp;
protected
  DAE.Type tp;
algorithm
  tp := Expression.typeof(inExp);
  outExp := DAE.CALL(Absyn.IDENT("der"), {inExp}, DAE.CALL_ATTR(tp, false, true, false, false, DAE.NO_INLINE()));
end makeder;

protected function adjacencyMatrixfromEnhancedStrict
"author: Frenkel TUD 2012-11
  converts an AdjacencyMatrixEnhanced into a AdjacencyMatrix"
  input BackendDAE.AdjacencyMatrixEnhanced me;
  input BackendDAE.Variables vars;
  output BackendDAE.AdjacencyMatrix m;
algorithm
  m := Array.map1(me,adjacencyMatrixElementfromEnhancedStrict,vars);
end adjacencyMatrixfromEnhancedStrict;

protected function adjacencyMatrixElementfromEnhancedStrict
"author: Frenkel TUD 2012-11
  helper for adjacencyMatrixfromEnhancedStrict"
  input BackendDAE.AdjacencyMatrixElementEnhanced iRow;
  input BackendDAE.Variables vars;
  output BackendDAE.AdjacencyMatrixElement oRow;
algorithm
  oRow := List.fold1(iRow, adjacencyMatrixElementElementfromEnhancedStrict, vars, {});
  oRow := List.map(oRow,intAbs);
  oRow := listReverse(oRow);
end adjacencyMatrixElementfromEnhancedStrict;

protected function adjacencyMatrixElementElementfromEnhancedStrict
"author: Frenkel TUD 2012-11
  converts an AdjacencyMatrix entry into a AdjacencyMatrix entry"
  input tuple<Integer, BackendDAE.Solvability, BackendDAE.Constraints> inTpl;
  input BackendDAE.Variables vars;
  input list<Integer> iRow;
  output list<Integer> oRow;
algorithm
  oRow := match inTpl
    local Integer i;
    case (i,BackendDAE.SOLVABILITY_SOLVED(),_) then i::iRow;
    case (i,BackendDAE.SOLVABILITY_CONSTONE(),_) then i::iRow;
    case (i,BackendDAE.SOLVABILITY_CONST(),_) then i::iRow;
    case (i,BackendDAE.SOLVABILITY_PARAMETER(b=true),_) then i::iRow;
    else iRow;
  end match;
end adjacencyMatrixElementElementfromEnhancedStrict;

protected function adjacencyMatrixNonzeroDerivative
  "All variables with a partial derivative that is not identically zero."
  input BackendDAE.AdjacencyMatrixEnhanced me;
  output BackendDAE.AdjacencyMatrix m;
algorithm
  m := listArray(list(list(intAbs(Util.tuple31(e)) for e guard hasNonzeroDerivative(Util.tuple32(e)) in row) for row in me));
end adjacencyMatrixNonzeroDerivative;

protected function hasNonzeroDerivative
  input BackendDAE.Solvability solvability;
  output Boolean b;
algorithm
  b := match solvability
    case BackendDAE.SOLVABILITY_PARAMETER() then solvability.b;
    case BackendDAE.SOLVABILITY_LINEAR() then solvability.b;
    case BackendDAE.SOLVABILITY_UNSOLVABLE() then false;
    else true;
  end match;
end hasNonzeroDerivative;

protected function adjacencyMatrixfromEnhanced
"author: kabdelhak FHB 2019-08
  converts an AdjacencyMatrixEnhanced into a AdjacencyMatrix"
  input BackendDAE.AdjacencyMatrixEnhanced me;
  input BackendDAE.Variables vars;
  input BackendDAE.StateOrder so;
  output BackendDAE.AdjacencyMatrix m;
algorithm
  m := Array.map1(me,adjacencyMatrixElementfromEnhanced,(vars,so));
end adjacencyMatrixfromEnhanced;

protected function adjacencyMatrixElementfromEnhanced
"author: kabdelhak FHB 2019-08
  helper for adjacencyMatrixfromEnhanced"
  input BackendDAE.AdjacencyMatrixElementEnhanced iRow;
  input tuple<BackendDAE.Variables, BackendDAE.StateOrder> tpl;
  output BackendDAE.AdjacencyMatrixElement oRow;
algorithm
  oRow := List.fold1(iRow, adjacencyMatrixElementElementfromEnhanced, tpl, {});
  oRow := List.map(oRow,intAbs);
  oRow := listReverse(oRow);
end adjacencyMatrixElementfromEnhanced;

protected function adjacencyMatrixfromEnhancedPartial
"author: kabdelhak FHB 2019-08
  converts an AdjacencyMatrixEnhanced into a AdjacencyMatrix.
  does not allow unmatching of stateSelect.never variables."
  input BackendDAE.AdjacencyMatrixEnhanced me;
  input BackendDAE.Variables vars;
  input BackendDAE.Variables neverVars;
  input array<Integer> ass;
  input BackendDAE.StateOrder so;
  output BackendDAE.AdjacencyMatrix m;
algorithm
  m := Array.map1Ind(me,adjacencyMatrixElementfromEnhancedPartial,(vars,neverVars,ass,so));
end adjacencyMatrixfromEnhancedPartial;

protected function adjacencyMatrixElementfromEnhancedPartial
"author: kabdelhak FHB 2019-08
  helper for adjacencyMatrixfromEnhanced
  does not allow unmatching of stateSelect.never variables."
  input BackendDAE.AdjacencyMatrixElementEnhanced iRow;
  input Integer index;
  input tuple<BackendDAE.Variables,BackendDAE.Variables,array<Integer>,BackendDAE.StateOrder> varsAssTpl;
  output BackendDAE.AdjacencyMatrixElement oRow;
protected
  BackendDAE.Variables vars;
  BackendDAE.Variables neverVars;
  array<Integer> ass;
  BackendDAE.StateOrder so;
algorithm
  (vars, neverVars, ass, so) := varsAssTpl;
  if intEq(ass[index], -1) or (not BackendVariable.varStateSelectNever(BackendVariable.getVarAt(vars,ass[index]))) then
    oRow := List.fold1(iRow, adjacencyMatrixElementElementfromEnhanced, (neverVars, so), {});
    oRow := List.map(oRow,intAbs);
    oRow := listReverse(oRow);
  else
    oRow := {};
  end if;
end adjacencyMatrixElementfromEnhancedPartial;

protected function adjacencyMatrixElementElementfromEnhanced
"author: kabdelhak FHB 2019-08
  converts an AdjacencyMatrix entry into an AdjacencyMatrix entry
  ToDo: remove nonlinear (?)"
  input tuple<Integer, BackendDAE.Solvability, BackendDAE.Constraints> inTpl;
  input tuple<BackendDAE.Variables, BackendDAE.StateOrder> tpl;
  input list<Integer> iRow;
  output list<Integer> oRow;
algorithm
  oRow := match inTpl
    local Integer i;
    case (i,BackendDAE.SOLVABILITY_SOLVED(),_) then i::iRow;
    case (i,BackendDAE.SOLVABILITY_CONSTONE(),_) then i::iRow;
    case (i,BackendDAE.SOLVABILITY_CONST(),_) then i::iRow;
    case (i,BackendDAE.SOLVABILITY_PARAMETER(b=true),_) then i::iRow;
    case (i,BackendDAE.SOLVABILITY_PARAMETER(b=false),_) then adjacencyMatrixElementElementfromEnhanced_1(i,tpl,iRow);
    case (i,BackendDAE.SOLVABILITY_LINEAR(b=true),_) then adjacencyMatrixElementElementfromEnhanced_1(i,tpl,iRow);
    case (i,BackendDAE.SOLVABILITY_NONLINEAR(),_) then adjacencyMatrixElementElementfromEnhanced_1(i,tpl,iRow);
    else iRow;
  end match;
end adjacencyMatrixElementElementfromEnhanced;

protected function adjacencyMatrixElementElementfromEnhanced_1
  "author: kabdelhak FHB 2019-08
  Only append if stateSelect.never and the state is not the derivative of another state
  - ticket #5459
  Non-strict rules can only be applied on stateSelect.never, since they are forced in by the user.
  If they are derivatives of another state, this rule does not apply, since (theoretically) the derivative
  of the other state is actually what is simulated and the original state with stateSelect.never is not
  considered anyways."
  input Integer i;
  input tuple<BackendDAE.Variables, BackendDAE.StateOrder> tpl;
  input list<Integer> iRow;
  output list<Integer> oRow;
protected
  BackendDAE.Variables vars;
  BackendDAE.StateOrder so;
  HashTable3.HashTable ht;
  BackendDAE.Var v;
  Boolean b;
algorithm
  (vars, so as BackendDAE.STATEORDER(invHashTable = ht)) := tpl;
  v := BackendVariable.getVarAt(vars,intAbs(i));
  b := BackendVariable.varStateSelectNever(v) and not BaseHashTable.hasKey(BackendVariable.varCref(v), ht);
  oRow := List.consOnTrue(b,i,iRow);
end adjacencyMatrixElementElementfromEnhanced_1;

protected function checkAssignment
"author: Frenkel TUD 2012-05
  selects the assigned vars"
  input Integer index;
  input Integer len;
  input array<Integer> ass;
  input BackendDAE.Variables vars;
  output list<tuple<DAE.ComponentRef, Integer>> outAssigned = {};
  output list<tuple<DAE.ComponentRef, Integer>> outUnassigned = {};
protected
  DAE.ComponentRef cr;
algorithm
   for indx in index:len loop
     BackendDAE.VAR(varName=cr) := BackendVariable.getVarAt(vars,indx);
     if  intGt(ass[indx],0) then
       outAssigned := (cr,indx) :: outAssigned;
     else
       outUnassigned := (cr,indx) :: outUnassigned;
     end if;
   end for;
end checkAssignment;

protected function getLevelStates
  input BackendDAE.Var inVar;
  input Integer level;
  input HashTableCrIntToExp.HashTable iHt;
  output BackendDAE.Var outVar;
  output HashTableCrIntToExp.HashTable oHt;
algorithm
  (outVar,oHt) := matchcontinue inVar
    local
      HashTableCrIntToExp.HashTable ht;
      DAE.ComponentRef name,cr;
      Boolean natural;
      DAE.VarDirection dir;
      DAE.VarParallelism prl;
      DAE.Type tp;
      DAE.InstDims dim;
      DAE.ElementSource source;
      Option<DAE.VariableAttributes> odattr;
      Option<BackendDAE.TearingSelect> ts;
      Option<DAE.Exp> hideResult;
      DAE.VariableAttributes dattr;
      Option<SCode.Comment> comment;
      DAE.ConnectorType ct;
      BackendDAE.Var var;
      DAE.Exp e;
      Integer diffcount,n;
      Option<DAE.ComponentRef> derName;
      Boolean encrypted;
   // state no derivative known
    case BackendDAE.VAR(varName=name,varKind=BackendDAE.STATE(index=diffcount,derName=NONE(),natural=natural),varDirection=dir,varParallelism=prl,varType=tp,arryDim=dim,source=source,tearingSelectOption=ts,hideResult=hideResult,comment=comment,connectorType=ct,encrypted=encrypted)
      guard intGt(diffcount,1)
      algorithm
        n := diffcount-level;
        true := intGt(n,0);
        cr := Util.foldcallN(n, ComponentReference.crefPrefixDer, name);
        // generate replacement
        e := Expression.crefExp(cr);
        ht := BaseHashTable.add(((name,n),e),iHt);
        // generate Dummy Var
        /* Dummy variables are algebraic variables without start value, min/max, .., hence fixed = false */
        dattr := BackendVariable.getVariableAttributefromType(tp);
        odattr := DAEUtil.setFixedAttr(SOME(dattr), SOME(DAE.BCONST(false)));
        //kind = if_(intGt(n,1),BackendDAE.DUMMY_DER(),BackendDAE.STATE(1,NONE()));
        var := BackendDAE.VAR(cr,BackendDAE.STATE(1,NONE(),natural),dir,prl,tp,NONE(),NONE(),dim,source,odattr,ts,hideResult,comment,ct,false,false,encrypted);
      then (var,ht);
   // state
    case BackendDAE.VAR(varKind=BackendDAE.STATE(index=diffcount,derName=derName,natural=natural))
      guard intGt(diffcount,1)
      algorithm
        var := BackendVariable.setVarKind(inVar, BackendDAE.STATE(1,derName,natural));
      then (var,iHt);
    else (inVar,iHt);
  end matchcontinue;
end getLevelStates;

protected function replaceHigherDerivatives
"author: Frenkel TUD 2013-01
  change for var:STATE(2): der(var,2) to der($DER.var), der(var) -> DER.var, add Var $DER.var:STATE(1)"
  input BackendDAE.EqSystem inSystem;
  output BackendDAE.EqSystem osyst = inSystem;
protected
  BackendDAE.Variables vars;
  HashTableCrIntToExp.HashTable ht;
  list<BackendDAE.Var> dummyvars;
  array<Integer> ass1, ass2;
  list<tuple<Integer,Integer>> addassign;
  Integer nv1, nv;
algorithm
  // traverse vars and generate dummy vars and replacement rules
  ht := HashTableCrIntToExp.emptyHashTable();
  nv := BackendVariable.varsSize(osyst.orderedVars);
  BackendDAE.MATCHING(ass1=ass1, ass2=ass2) := osyst.matching;

  (vars, (_, _, nv1, addassign, dummyvars, ht)) :=
      BackendVariable.traverseBackendDAEVarsWithUpdate( osyst.orderedVars, makeHigherStatesRepl,
                                                        (osyst.orderedVars, 1, nv, {}, {}, ht) );
  // BaseHashTable.dumpHashTable(ht);
  // add dummy Vars;
  dummyvars := listReverse(dummyvars);
  vars := BackendVariable.addVars(dummyvars, vars);
  // perform replacement rules
  (osyst.orderedVars, _) := BackendVariable.traverseBackendDAEVarsWithUpdate(vars, replaceDummyDerivativesVar, ht);
  BackendDAEUtil.traverseBackendDAEExpsEqns( osyst.orderedEqs, Expression.traverseSubexpressionsHelper,
                                                       (replaceDummyDerivativesExp, ht) );
  // extend assignments
  ass1 := Array.expand(nv1-nv, ass1, -1);
  // set the new assignments
  List.map2_0(addassign, setHigerDerivativeAssignment, ass1, ass2);
  osyst.matching := BackendDAE.MATCHING(ass1, ass2, {});
end replaceHigherDerivatives;

protected function setHigerDerivativeAssignment
  input tuple<Integer,Integer> inTpl;
  input array<Integer> ass1;
  input array<Integer> ass2;
protected
  Integer i,j,e;
algorithm
  (i,j) := inTpl;
  e := ass1[i];
  arrayUpdate(ass1,i,-1);
  arrayUpdate(ass1,j,e);
  arrayUpdate(ass2,e,j);
end setHigerDerivativeAssignment;

protected function makeHigherStatesRepl
"author: Frenkel TUD 2013-01
  This function creates a new variable named
  der+<varname> and adds it to the dae. The kind of the
  var with varname is changed to dummy_state"
  input BackendDAE.Var inVar;
  input tuple<BackendDAE.Variables,Integer,Integer,list<tuple<Integer,Integer>>,list<BackendDAE.Var>,HashTableCrIntToExp.HashTable> inTpl;
  output BackendDAE.Var outVar;
  output tuple<BackendDAE.Variables,Integer,Integer,list<tuple<Integer,Integer>>,list<BackendDAE.Var>,HashTableCrIntToExp.HashTable> oTpl;
algorithm
  (outVar,oTpl) := matchcontinue (inVar,inTpl)
    local
      BackendDAE.Variables vars;
      HashTableCrIntToExp.HashTable ht;
      DAE.ComponentRef name,cr;
      BackendDAE.Var var;
      Integer diffcount,i,j;
      list<BackendDAE.Var> varlst;
      list<tuple<Integer,Integer>> addassign;
    // state diffed more than once
    case (var as BackendDAE.VAR(varName=name,varKind=BackendDAE.STATE(index=diffcount,derName=NONE())),(vars,i,j,addassign,varlst,ht))
      algorithm
        true := intGt(diffcount,1);
        // dummy_der name
        cr := ComponentReference.crefPrefixDer(name);
        // add replacement for each derivative
        (varlst,ht,j) := makeHigherStatesRepl1(diffcount-2,2,name,cr,var,vars,varlst,ht,j);
      then (var,(vars,i+1,j,(i,j)::addassign,varlst,ht));
    case (var,(vars,i,j,addassign,varlst,ht)) then (var,(vars,i+1,j,addassign,varlst,ht));
  end matchcontinue;
end makeHigherStatesRepl;

protected function makeHigherStatesRepl1
"author: Frenkel TUD 2013-01
  This function creates a new variable named
  der+<varname> and adds it to the var list. The kind of the
  var with varname is changed to dummy_state"
  input Integer diffCount;
  input Integer diffedCount;
  input DAE.ComponentRef iOrigName;
  input DAE.ComponentRef iName;
  input BackendDAE.Var inVar;
  input BackendDAE.Variables vars;
  input list<BackendDAE.Var> iVarLst;
  input HashTableCrIntToExp.HashTable iHt;
  input Integer iN;
  output list<BackendDAE.Var> oVarLst;
  output HashTableCrIntToExp.HashTable oHt;
  output Integer oN;
algorithm
  (oVarLst,oHt,oN) := match inVar
    local
      HashTableCrIntToExp.HashTable ht;
      DAE.ComponentRef name;
      DAE.VarDirection dir;
      DAE.VarParallelism prl;
      DAE.Type tp;
      DAE.InstDims dim;
      DAE.ElementSource source;
      BackendDAE.VarKind kind;
      Option<DAE.VariableAttributes> odattr;
      Option<BackendDAE.TearingSelect> ts;
      Option<DAE.Exp> hideResult;
      DAE.VariableAttributes dattr;
      Option<SCode.Comment> comment;
      DAE.ConnectorType ct;
      BackendDAE.Var var;
      list<BackendDAE.Var> vlst;
      DAE.Exp e;
      Integer n;
      Boolean encrypted;
   // state no derivative known
    case BackendDAE.VAR(varName=name,varDirection=dir,varParallelism=prl,varType=tp,arryDim=dim,source=source,tearingSelectOption=ts,hideResult=hideResult,comment=comment,connectorType=ct,encrypted=encrypted)
      guard intGt(diffCount,-1)
      algorithm
        name := ComponentReference.crefPrefixDer(iName);
        // generate replacement
        e := Expression.crefExp(name);
        ht := BaseHashTable.add(((iOrigName,diffedCount),e),iHt);
        // generate Dummy Var
        /* Dummy variables are algebraic variables without start value, min/max, .., hence fixed = false */
        dattr := BackendVariable.getVariableAttributefromType(tp);
        odattr := DAEUtil.setFixedAttr(SOME(dattr), SOME(DAE.BCONST(false)));
        // inherit the isProtected attribute. ticket #12110
        odattr := DAEUtil.setProtectedAttr(odattr, DAEUtil.getProtectedAttr(inVar.values));
        kind := if intGt(diffCount,0) then BackendDAE.STATE(diffCount,NONE(),true) else BackendDAE.DUMMY_DER();
        var := BackendDAE.VAR(name,kind,dir,prl,tp,NONE(),NONE(),dim,source,odattr,ts,hideResult,comment,ct,false,false,encrypted);
        (vlst,ht,n) := makeHigherStatesRepl1(diffCount-1,diffedCount+1,iOrigName,name,inVar,vars,var::iVarLst,ht,iN+1);
      then (vlst,ht,n);
    // finished
    case _ then (iVarLst,iHt,iN);
  end match;
end makeHigherStatesRepl1;

protected function addAllDummyStates
"author: Frenkel TUD 2013-01
  change all states not stateSelect.always to dummy states
  and add them to the system and generate replacement rules"
  input BackendDAE.EqSystem inSystem;
  input BackendDAE.StateOrder so;
  input HashTableCrIntToExp.HashTable iHt;
  output BackendDAE.EqSystem osyst = inSystem;
  output HashTableCrIntToExp.HashTable oHt;
protected
  BackendDAE.Variables vars;
  list<BackendDAE.Var> dummvars;
algorithm
  // traverse vars and generate dummy vars and replacement rules
  (vars, (_, _, dummvars, oHt)) :=
      BackendVariable.traverseBackendDAEVarsWithUpdate( osyst.orderedVars, makeAllDummyVarandDummyDerivativeRepl,
                                                        (osyst.orderedVars, so, {}, iHt) );
  // BaseHashTable.dumpHashTable(oHt);
  // add dummy Vars;
  vars := BackendVariable.addVars(dummvars,vars);
  // perform replacement rules
  (osyst.orderedVars, _) := BackendVariable.traverseBackendDAEVarsWithUpdate(vars, replaceDummyDerivativesVar, oHt);
  BackendDAEUtil.traverseBackendDAEExpsEqns( osyst.orderedEqs, Expression.traverseSubexpressionsHelper,
                                                       (replaceDummyDerivativesExp, oHt) );
end addAllDummyStates;

protected function makeAllDummyVarandDummyDerivativeRepl
"author: Frenkel TUD 2013-01
  This function creates a new variable named
  der+<varname> and adds it to the dae. The kind of the
  var with varname is changed to dummy_state"
  input BackendDAE.Var inVar;
  input tuple<BackendDAE.Variables,BackendDAE.StateOrder,list<BackendDAE.Var>,HashTableCrIntToExp.HashTable> inTpl;
  output BackendDAE.Var outVar;
  output tuple<BackendDAE.Variables,BackendDAE.StateOrder,list<BackendDAE.Var>,HashTableCrIntToExp.HashTable> oTpl;
algorithm
  (outVar,oTpl) := matchcontinue (inVar,inTpl)
    local
      BackendDAE.Variables vars;
      BackendDAE.StateOrder so;
      HashTableCrIntToExp.HashTable ht;
      DAE.ComponentRef name,cr;
      Boolean natural;
      DAE.VarDirection dir;
      DAE.VarParallelism prl;
      DAE.Type tp;
      Option<DAE.Exp> bind;
      Option<DAE.Exp> tplExp;
      DAE.InstDims dim;
      DAE.ElementSource source;
      Option<DAE.VariableAttributes> attr;
      Option<BackendDAE.TearingSelect> ts;
      Option<DAE.Exp> hideResult;
      Option<SCode.Comment> comment;
      DAE.ConnectorType ct;
      BackendDAE.Var var;
      Integer diffcount;
      list<BackendDAE.Var> varlst;
    // state with stateSelect.always, diffed once
    case (var as BackendDAE.VAR(varKind=BackendDAE.STATE(index=diffcount),values = SOME(DAE.VAR_ATTR_REAL(stateSelectOption = SOME(DAE.ALWAYS())))),_)
      guard intEq(diffcount,1)
      then (var,inTpl);
    // state with stateSelect.always, diffed more than once, known derivative
    case (var as BackendDAE.VAR(varKind=BackendDAE.STATE(derName=SOME(cr),natural=natural),values = SOME(DAE.VAR_ATTR_REAL(stateSelectOption = SOME(DAE.ALWAYS())))),_)
      algorithm
        var := BackendVariable.setVarKind(var, BackendDAE.STATE(1,SOME(cr),natural));
      then (var,inTpl);
    // state with stateSelect.always, diffed more than once, unknown derivative
    case (var as BackendDAE.VAR(varName=name,varKind=BackendDAE.STATE(index=diffcount,derName=NONE(), natural=natural),values = SOME(DAE.VAR_ATTR_REAL(stateSelectOption = SOME(DAE.ALWAYS())))),(vars,so,varlst,ht))
      algorithm
        // then replace not the highest state but the lower
        cr := ComponentReference.crefPrefixDer(name);
        // add replacement for each derivative
        (varlst,ht) := makeAllDummyVarandDummyDerivativeRepl1(diffcount-1,2,name,cr,var,vars,so,varlst,ht);
        var := BackendVariable.setVarKind(var, BackendDAE.STATE(1,NONE(),natural));
      then (var,(vars,so,varlst,ht));
    // state, replaceable with known derivative
    case (var as BackendDAE.VAR(name,BackendDAE.STATE(derName=SOME(_)),dir,prl,tp,bind,tplExp,dim,source,attr,ts,hideResult,comment,ct),(vars,so,varlst,ht))
      algorithm
        // add replacement for each derivative
        (varlst,ht) := makeAllDummyVarandDummyDerivativeRepl1(1,1,name,name,var,vars,so,varlst,ht);
        cr := ComponentReference.crefPrefixDer(name);
        source := ElementSource.addSymbolicTransformation(source,DAE.NEW_DUMMY_DER(cr));
      then (BackendDAE.VAR(name,BackendDAE.DUMMY_STATE(),dir,prl,tp,bind,tplExp,dim,source,attr,ts,hideResult,comment,ct,false,false,var.encrypted),(vars,so,varlst,ht));
    // state replacable without unknown derivative
    case (var as BackendDAE.VAR(name,BackendDAE.STATE(index=diffcount,derName=NONE()),dir,prl,tp,bind,tplExp,dim,source,attr,ts,hideResult,comment,ct),(vars,so,varlst,ht))
      algorithm
        // add replacement for each derivative
        (varlst,ht) := makeAllDummyVarandDummyDerivativeRepl1(diffcount,1,name,name,var,vars,so,varlst,ht);
        // dummy_der name vor Source information
        cr := ComponentReference.crefPrefixDer(name);
        source := ElementSource.addSymbolicTransformation(source,DAE.NEW_DUMMY_DER(cr));
      then (BackendDAE.VAR(name,BackendDAE.DUMMY_STATE(),dir,prl,tp,bind,tplExp,dim,source,attr,ts,hideResult,comment,ct,false,false,var.encrypted),(vars,so,varlst,ht));
    else (inVar,inTpl);
  end matchcontinue;
end makeAllDummyVarandDummyDerivativeRepl;

protected function makeAllDummyVarandDummyDerivativeRepl1
"author: Frenkel TUD 2013-01
  This function creates a new variable named
  der+<varname> and adds it to the var list. The kind of the
  var with varname is changed to dummy_state"
  input Integer diffCount;
  input Integer diffedCount;
  input DAE.ComponentRef iOrigName;
  input DAE.ComponentRef iName;
  input BackendDAE.Var inVar;
  input BackendDAE.Variables vars;
  input BackendDAE.StateOrder so;
  input list<BackendDAE.Var> iVarLst;
  input HashTableCrIntToExp.HashTable iHt;
  output list<BackendDAE.Var> oVarLst;
  output HashTableCrIntToExp.HashTable oHt;
algorithm
  (oVarLst,oHt) := match (diffCount, inVar)
    local
      HashTableCrIntToExp.HashTable ht;
      DAE.ComponentRef name;
      DAE.VarDirection dir;
      DAE.VarParallelism prl;
      DAE.Type tp;
      DAE.InstDims dim;
      .DAE.ElementSource source;
      Option<DAE.VariableAttributes> odattr;
      Option<BackendDAE.TearingSelect> ts;
      Option<DAE.Exp> hideResult;
      DAE.VariableAttributes dattr;
      Option<SCode.Comment> comment;
      DAE.ConnectorType ct;
      BackendDAE.Var var;
      list<BackendDAE.Var> vlst;
      DAE.Exp e;
      Boolean encrypted;
    // finished
    case (0, _) then (iVarLst,iHt);
    // state
/*    case (_,_,_,_,_,_,_,_,_)
      algorithm
        // check state order and use the derivative
        cr = getStateOrder(iName,so);
        ({var},_) = BackendVariable.getVar(cr,vars);
        // generate replacement
        e = Expression.crefExp(cr);
        ht = BaseHashTable.add(((iOrigName,diffedCount),e),iHt);
        name = ComponentReference.crefPrefixDer(iName);
        (vlst,ht) = makeAllDummyVarandDummyDerivativeRepl1(diffCount-1,diffedCount+1,iOrigName,name,inVar,vars,so,iVarLst,ht);
      then (vlst,ht);
*/  // state no derivative known
    case (_, BackendDAE.VAR(varName=name,varDirection=dir,varParallelism=prl,varType=tp,arryDim=dim,source=source,tearingSelectOption=ts,hideResult=hideResult,comment=comment,connectorType=ct,encrypted=encrypted))
      algorithm
        name := ComponentReference.crefPrefixDer(iName);
        // generate replacement
        e := Expression.crefExp(name);
        ht := BaseHashTable.add(((iOrigName,diffedCount),e),iHt);
        // generate Dummy Var
        /* Dummy variables are algebraic variables without start value, min/max, .., hence fixed = false */
        dattr := BackendVariable.getVariableAttributefromType(tp);
        odattr := DAEUtil.setFixedAttr(SOME(dattr), SOME(DAE.BCONST(false)));
        // inherit the isProtected attribute. ticket #12110
        odattr := DAEUtil.setProtectedAttr(odattr, DAEUtil.getProtectedAttr(inVar.values));
        var := BackendDAE.VAR(name,BackendDAE.DUMMY_DER(),dir,prl,tp,NONE(),NONE(),dim,source,odattr,ts,hideResult,comment,ct,false,false,encrypted);
        (vlst,ht) := makeAllDummyVarandDummyDerivativeRepl1(diffCount-1,diffedCount+1,iOrigName,name,inVar,vars,so,var::iVarLst,ht);
      then (vlst,ht);
    else
      algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {"IndexReduction.makeAllDummyVarandDummyDerivativeRepl1 failed!"});
      then
        fail();
  end match;
end makeAllDummyVarandDummyDerivativeRepl1;

protected function addDummyStates
"author: Frenkel TUD 2012-05
  add the dummy states to the system"
  input list<BackendDAE.Var> dummyStates;
  input Integer level;
  input HashTable2.HashTable repl;
  input BackendDAE.EqSystem inSystem;
  input HashTableCrIntToExp.HashTable iHt;
  output BackendDAE.EqSystem osyst;
  output HashTableCrIntToExp.HashTable oHt;
algorithm
  (osyst,oHt) := match (dummyStates, inSystem)
    local
      HashTableCrIntToExp.HashTable ht;
      BackendDAE.Variables vars;
      BackendDAE.EqSystem syst;
    case ({}, _)
      then (inSystem, iHt);
    case (_, syst)
      algorithm
        // create dummy_der vars and change deselected states to dummy states
        (vars, ht) := List.fold1(dummyStates, makeDummyVarandDummyDerivative, level, (syst.orderedVars, iHt));
        (syst.orderedVars, _) := BackendVariable.traverseBackendDAEVarsWithUpdate(vars, replaceDummyDerivativesVar, ht);
        BackendDAEUtil.traverseBackendDAEExpsEqns( syst.orderedEqs, Expression.traverseSubexpressionsHelper,
                                                                 (replaceDummyDerivativesExp, ht) );
        BackendDAEUtil.traverseBackendDAEExpsEqns( syst.orderedEqs, Expression.traverseSubexpressionsHelper,
                                                                 (replaceFirstOrderDerivativesExp, repl) );
      then (syst, ht);
  end match;
end addDummyStates;

protected function makeDummyVarandDummyDerivative
"author: Frenkel TUD
  This function creates a new variable named
  der+<varname> and adds it to the dae. The kind of the
  var with varname is changed to dummy_state"
  input BackendDAE.Var inVar;
  input Integer level;
  input tuple<BackendDAE.Variables,HashTableCrIntToExp.HashTable> inTpl;
  output tuple<BackendDAE.Variables,HashTableCrIntToExp.HashTable> oTpl;
algorithm
  oTpl := matchcontinue (inVar, inTpl)
    local
      HashTableCrIntToExp.HashTable ht;
      BackendDAE.Variables vars;
      DAE.ComponentRef name,dummyderName;
      DAE.VarDirection dir;
      DAE.VarParallelism prl;
      DAE.Type tp;
      DAE.InstDims dim;
      .DAE.ElementSource source;
      Option<DAE.VariableAttributes> odattr;
      Option<BackendDAE.TearingSelect> ts;
      Option<DAE.Exp> hideResult;
      DAE.VariableAttributes dattr;
      Option<SCode.Comment> comment;
      DAE.ConnectorType ct;
      BackendDAE.Var dummy_state,dummy_derstate;
      Integer diffindex,dn;
      BackendDAE.VarKind kind;
      String msg;
      Boolean e;
    case (BackendDAE.VAR(varName=name,varKind=BackendDAE.STATE(index=diffindex),varDirection=dir,varParallelism=prl,varType=tp,arryDim=dim,source=source,tearingSelectOption=ts,hideResult=hideResult,comment=comment,connectorType=ct,encrypted=e), (vars,ht))
      algorithm
        dn := intMax(diffindex-level,0);
        // generate names
        (name,dummyderName) := crefPrefixDerN(dn,name);
        /* Dummy variables are algebraic variables, hence fixed = false */
        dattr := BackendVariable.getVariableAttributefromType(tp);
        odattr := DAEUtil.setFixedAttr(SOME(dattr), SOME(DAE.BCONST(false)));
        // inherit the isProtected attribute. ticket #12110
        odattr := DAEUtil.setProtectedAttr(odattr, DAEUtil.getProtectedAttr(inVar.values));
        dummy_derstate := BackendDAE.VAR(dummyderName,BackendDAE.DUMMY_DER(),DAE.BIDIR(),prl,tp,NONE(),NONE(),dim,source,odattr,ts,hideResult,comment,ct,false,false,e);
        kind := if intEq(dn,0) then BackendDAE.DUMMY_STATE() else BackendDAE.DUMMY_DER();
        dummy_state := BackendDAE.VAR(name,kind,dir,prl,tp,NONE(),NONE(),dim,source,odattr,ts,hideResult,comment,ct,false,false,e);
        dummy_state := if intEq(dn,0) then inVar else dummy_state;
        dummy_state := BackendVariable.setVarKind(dummy_state, kind);
        vars := BackendVariable.addVar(dummy_derstate, vars);
        vars := BackendVariable.addVar(dummy_state, vars);
        diffindex := dn+1;
        ht := BaseHashTable.add(((name,diffindex),Expression.crefExp(dummyderName)),ht);
      then
        ((vars,ht));
    else
      algorithm
        msg := "IndexReduction.makeDummyVarandDummyDerivative failed " + BackendDump.varString(inVar) + "!";
        Error.addMessage(Error.INTERNAL_ERROR, {msg});
      then
        fail();
  end matchcontinue;
end makeDummyVarandDummyDerivative;

protected function crefPrefixDerN
"author Frenkel TUD 2013-01
  add n times $DER to name"
  input Integer n;
  input DAE.ComponentRef iName;
  output DAE.ComponentRef oName;
  output DAE.ComponentRef oDerName;
algorithm
  (oName,oDerName) := match n
    local
      DAE.ComponentRef name,dername;
    case 0
      guard not intGt(n,0)
      algorithm
        dername := ComponentReference.crefPrefixDer(iName);
      then
        (iName,dername);
    else
      algorithm
        dername := ComponentReference.crefPrefixDer(iName);
        (name,dername) := crefPrefixDerN(n-1,dername);
      then
        (name,dername);
  end match;
end crefPrefixDerN;

protected function replaceFirstOrderDerivativesExp "author: Frenkel TUD 2013-01"
  input DAE.Exp inExp;
  input HashTable2.HashTable iht;
  output DAE.Exp outExp;
  output HashTable2.HashTable ht;
algorithm
  (outExp,ht) := matchcontinue (inExp,iht)
    local
      DAE.Exp e;
      DAE.ComponentRef cr;
    case (DAE.CREF(componentRef=cr),ht)
      algorithm
        e := BaseHashTable.get(cr,ht);
      then (e,ht);
    else (inExp,iht);
  end matchcontinue;
end replaceFirstOrderDerivativesExp;

protected function replaceDummyDerivativesExp "author: Frenkel TUD 2012-08"
  input output DAE.Exp exp;
  input output HashTableCrIntToExp.HashTable ht;
protected
  DAE.ComponentRef cr;
  Integer i;
  DAE.Exp e;
algorithm
  exp := match exp
    case DAE.CALL(path=Absyn.IDENT(name = "der"),expLst={DAE.CREF(componentRef=cr),DAE.ICONST(i)})
      algorithm
        try
          e := BaseHashTable.get((cr,i),ht);
        else
          warnDummyDerivativeFailed(exp);
          e := exp;
        end try;
      then e;
    case DAE.CALL(path=Absyn.IDENT(name = "der"),expLst={DAE.CREF(componentRef=cr)})
      algorithm
        try
          e := BaseHashTable.get((cr,1),ht);
        else
          e := if ComponentReference.crefIsScalarWithVariableSubs(cr) then replaceDummyDerivativeVariableSubs(exp, cr, ht) else exp;
        end try;
      then e;
    case DAE.CALL(path=Absyn.IDENT(name = "der"),expLst=_::_::_)
      algorithm
        warnDummyDerivativeFailed(exp);
      then exp;
    else exp;
  end match;
end replaceDummyDerivativesExp;

protected function replaceDummyDerivativeVariableSubs
  "der(x[i]) with variable indices is $DER.x[i] if all the elements x[i] can
   refer to are dummy states."
  input DAE.Exp exp;
  input DAE.ComponentRef cr;
  input HashTableCrIntToExp.HashTable ht;
  output DAE.Exp outExp = exp;
protected
  list<DAE.ComponentRef> crs;
  Integer dummies;
algorithm
  try
    crs := BackendVariable.expandVariableSubscripts(cr);
  else
    return;
  end try;
  dummies := 0;
  for c in crs loop
    if BaseHashTable.hasKey((c,1), ht) then
      if not ExpressionBasics.expEqual(BaseHashTable.get((c,1), ht), Expression.crefExp(ComponentReference.crefPrefixDer(c))) then
        warnDummyDerivativeFailed(exp);
        return;
      end if;
      dummies := dummies + 1;
    end if;
  end for;
  if dummies > 0 and dummies == listLength(crs) then
    outExp := Expression.crefExp(ComponentReference.crefPrefixDer(cr));
  elseif dummies > 0 then
    warnDummyDerivativeFailed(exp);
  end if;
end replaceDummyDerivativeVariableSubs;

protected function warnDummyDerivativeFailed
  input DAE.Exp exp;
algorithm
  Error.addMessage(Error.COMPILER_WARNING, {"IndexReduction.replaceDummyDerivativesExp failed for " + ExpressionBasics.printExpStr(exp) + "!"});
end warnDummyDerivativeFailed;

protected function replaceDummyDerivativesShared
"author Frenkel TUD 2012-08"
  input BackendDAE.Shared shared;
  input HashTableCrIntToExp.HashTable ht;
algorithm
  BackendVariable.traverseBackendDAEVarsWithUpdate(shared.aliasVars, replaceDummyDerivativesVar, ht);
  BackendVariable.traverseBackendDAEVarsWithUpdate(shared.globalKnownVars, replaceDummyDerivativesVar, ht);
  BackendDAEUtil.traverseBackendDAEExpsEqns( shared.initialEqs, Expression.traverseSubexpressionsHelper,
                                                       (replaceDummyDerivativesExp, ht) );
  BackendDAEUtil.traverseBackendDAEExpsEqns( shared.removedEqs, Expression.traverseSubexpressionsHelper,
                                                       (replaceDummyDerivativesExp, ht) );
end replaceDummyDerivativesShared;

protected function replaceDummyDerivativesVar
"author: Frenkel TUD 2012-08"
  input output BackendDAE.Var var;
  input output HashTableCrIntToExp.HashTable ht;
protected
  DAE.Exp e, e1;
  Option<DAE.VariableAttributes> attr;
algorithm
  () := match var.bindExp
    case SOME(e)
      algorithm
        (e1, _) := Expression.traverseExpBottomUp(e, replaceDummyDerivativesExp, ht);
        if not referenceEq(e, e1) then
          var := BackendVariable.setBindExp(var, SOME(e1));
        end if;
      then ();
    else ();
  end match;
  (attr, _) := BackendDAEUtil.traverseBackendDAEVarAttr(var.values, replaceDummyDerivativesExp, ht);
  if not referenceEq(attr, var.values) then
    var := BackendVariable.setVarAttributes(var, attr);
  end if;
end replaceDummyDerivativesVar;

public function splitEqnsinConstraintAndOther "author: Frenkel TUD 2013-01
  splitt the list of set equations in constrained equations and other equations"
  input list<BackendDAE.Var> inVarLst;
  input list<BackendDAE.Equation> inEqnsLst;
  input BackendDAE.Shared shared;
  output list<BackendDAE.Equation> outCEqnsLst;
  output list<BackendDAE.Equation> outOEqnsLst;
protected
  list<BackendDAE.Equation> eqnslst;
  BackendDAE.Variables vars;
  BackendDAE.EquationArray eqns;
  BackendDAE.EqSystem syst;
  BackendDAE.AdjacencyMatrixEnhanced me;
  array<list<Integer>> mapEqnIncRow;
  array<Integer> mapIncRowEqn;
  BackendDAE.AdjacencyMatrix m;
  Integer ne,nv;
  array<Integer> vec1,vec2;
  list<Integer> unassigned,assigned;
algorithm
  vars := BackendVariable.listVar1(inVarLst);
  (eqnslst, _) := InlineArrayEquations.getScalarArrayEqns(inEqnsLst);
  eqns := BackendEquation.listEquation(eqnslst);
  syst := BackendDAEUtil.createEqSystem(vars, eqns);
  (me, _, mapEqnIncRow, mapIncRowEqn) := BackendDAEUtil.getAdjacencyMatrixEnhancedScalar(syst, shared, false);
  m := adjacencyMatrixfromEnhancedStrict(me, vars);
  // match the equations, umatched are constrained equations
  nv := BackendVariable.varsSize(vars);
  ne := BackendEquation.equationArraySize(eqns);
  vec1 := arrayCreate(nv,-1);
  vec2 := arrayCreate(ne,-1);
  Matching.matchingExternalsetAdjacencyMatrix(nv,ne,m);
  BackendDAEEXT.matching(nv,ne,5,-1,1.0,1);
  BackendDAEEXT.getAssignment(vec2,vec1);
  if Matching.anyUnassigned(nv, vec1) then
    // The state selection also solves nonlinear equations for StateSelect.never variables.
    true := BackendDAEEXT.setAssignment(ne,nv,vec2,vec1);
    Matching.matchingExternalsetAdjacencyMatrix(nv,ne,adjacencyMatrixNonzeroDerivative(me));
    BackendDAEEXT.matching(nv,ne,5,-1,1.0,0);
    BackendDAEEXT.getAssignment(vec2,vec1);
  end if;
  unassigned := Matching.getUnassigned(ne, vec2, {});
  assigned := Matching.getAssigned(ne, vec2, {});
  unassigned := List.map1r(unassigned,arrayGet,mapIncRowEqn);
  unassigned := List.uniqueIntN(unassigned, ne);
  outCEqnsLst := BackendEquation.getList(unassigned, eqns);
  assigned := List.map1r(assigned,arrayGet,mapIncRowEqn);
  assigned := List.uniqueIntN(assigned, ne);
  outOEqnsLst := BackendEquation.getList(assigned, eqns);
end splitEqnsinConstraintAndOther;

protected function changeDerVariablesToStatesFinder
"author: Frenkel TUD 2011-05
  helper for changeDerVariablestoStates"
  input DAE.Exp inExp;
  input tuple<BackendDAE.Variables,BackendDAE.EquationArray,list<Integer>,Integer,array<Integer>,BackendDAE.AdjacencyMatrix> inTpl;
  output DAE.Exp outExp;
  output tuple<BackendDAE.Variables,BackendDAE.EquationArray,list<Integer>,Integer,array<Integer>,BackendDAE.AdjacencyMatrixT> outTpl;
algorithm
  (outExp,outTpl) := match (inExp,inTpl)
    local
      DAE.Exp e;
      DAE.ComponentRef cr;
      BackendDAE.Variables vars;
      list<Integer> ilst,changedVars;
      list<BackendDAE.Var> varlst;
      array<Integer> mapIncRowEqn;
      BackendDAE.AdjacencyMatrixT mt;
      BackendDAE.EquationArray eqns;
      Integer index,eindx;
     /* der(var), change algebraic to states */
     case (e as DAE.CALL(path = Absyn.IDENT(name = "der"),expLst = {DAE.CREF(componentRef = cr)}),(vars,eqns,ilst,eindx,mapIncRowEqn,mt))
      algorithm
        (varlst,changedVars) := BackendVariable.getVar(cr,vars);
        (vars,ilst) := algebraicState(varlst,changedVars,vars,ilst);
      then
        (e, (vars,eqns,ilst,eindx,mapIncRowEqn,mt));
    /* der(der(var)), set differentiation counter = 2 */
    case (DAE.CALL(path = Absyn.IDENT(name = "der"),expLst = {DAE.CALL(path = Absyn.IDENT(name = "der"),expLst = {e as DAE.CREF(componentRef = cr)})}),(vars,eqns,ilst,eindx,mapIncRowEqn,mt))
      algorithm
        (varlst,changedVars) := BackendVariable.getVar(cr,vars);
        (vars,ilst) := increaseDifferentiation(varlst,changedVars,2,vars,ilst);
      then
        (DAE.CALL(Absyn.IDENT("der"),{e,DAE.ICONST(2)},DAE.callAttrBuiltinReal), (vars,eqns,ilst,eindx,mapIncRowEqn,mt));
    /* der(var,index), set differentiation counter = index+1 */
    case (e as DAE.CALL(path = Absyn.IDENT(name = "der"),expLst = {DAE.CREF(componentRef = cr),DAE.ICONST(index)}),(vars,eqns,ilst,eindx,mapIncRowEqn,mt))
      algorithm
        (varlst,changedVars) := BackendVariable.getVar(cr,vars);
        (vars,ilst) := increaseDifferentiation(varlst,changedVars,index,vars,ilst);
      then
        (e, (vars,eqns,ilst,eindx,mapIncRowEqn,mt));
    else (inExp,inTpl);
  end match;
end changeDerVariablesToStatesFinder;

protected function algebraicState
"author Frenkel TUD 2013-01
  change all algebraic vars to states and add
  them to the list of changed vars and update
  variables"
  input list<BackendDAE.Var> inVarLst;
  input list<Integer> inIndxLst;
  input BackendDAE.Variables inVars;
  input list<Integer> iChangedVars;
  output BackendDAE.Variables oVars;
  output list<Integer> oChangedVars;
algorithm
  (oVars,oChangedVars) := match(inVarLst, inIndxLst)
    local
      BackendDAE.Var v;
      Integer index;
      list<BackendDAE.Var> vlst;
      list<Integer> ilst,changedVars;
      BackendDAE.Variables vars;
    case({}, {}) then (inVars,iChangedVars);
    case((BackendDAE.VAR(varKind = BackendDAE.STATE()))::vlst, _::ilst)
      algorithm
        (vars,changedVars) := algebraicState(vlst,ilst,inVars,iChangedVars);
      then
        (vars,changedVars);
    case(v::vlst, index::ilst)
      algorithm
        v := BackendVariable.setVarKind(v, BackendDAE.STATE(1,NONE(),false));
        if not BackendVariable.varHasStateSelect(v) then
          v := BackendVariable.setVarStateSelect(v, DAE.NEVER());
        end if;
        vars := BackendVariable.addVar(v, inVars);
        (vars,changedVars) := algebraicState(vlst,ilst,vars,index::iChangedVars);
      then
        (vars,changedVars);
  end match;
end algebraicState;

protected function increaseDifferentiation "author: Frenkel TUD 2013-01
  increase the differentiation counter"
  input list<BackendDAE.Var> inVarLst;
  input list<Integer> iVarIndxs;
  input Integer counter;
  input BackendDAE.Variables inVars;
  input list<Integer> iChangedVars;
  output BackendDAE.Variables oVars;
  output list<Integer> oChangedVars;
algorithm
  (oVars,oChangedVars) := match (inVarLst, iVarIndxs)
    local
      Option<DAE.ComponentRef> dcr;
      BackendDAE.Var var;
      BackendDAE.Variables vars;
      Integer diffcounter;
      Boolean b, natural;
      Integer i;
      list<Integer> ilst,changedVars;
      list<BackendDAE.Var> vlst;
    case ({}, _) then (inVars,iChangedVars);
    case ((var as BackendDAE.VAR())::vlst, i::ilst)
      algorithm
        if BackendVariable.isStateVar(var) then
          BackendDAE.STATE(diffcounter, dcr, natural) := var.varKind;
        else
          (diffcounter, dcr, natural) := (0, NONE(), false);
      end if;
      b := intGt(counter,diffcounter);
      diffcounter := if b then counter else diffcounter;
      var := BackendVariable.setVarKind(var, BackendDAE.STATE(diffcounter, dcr, natural));
      vars := if b then BackendVariable.addVar(var, inVars) else inVars;
      changedVars := List.consOnTrue(b,i,iChangedVars);
      (vars,ilst) := increaseDifferentiation(vlst,ilst,counter,vars,changedVars);
    then
      (vars,ilst);
   else
     algorithm
       print("IndexReduction.increaseDifferentiation failt because of wrong input:\n");
       BackendDump.printVar(listHead(inVarLst));
     then
       fail();
  end match;
end increaseDifferentiation;

protected function debugdifferentiateEqns
  input tuple<BackendDAE.Equation,BackendDAE.Equation,Integer> inTpl;
protected
  BackendDAE.Equation a,b;
  Integer idx;
algorithm
  (a,b,idx) := inTpl;
  print("------------------" + intString(idx) + "------------------\n"
        + "Constraint equation to be differentiated:\n" + BackendDump.equationString(a) + "\n"
        + "Differentiated equation:\n" + BackendDump.equationString(b) + "\n\n");
end debugdifferentiateEqns;

protected function getSetVars
"author: Frenkel TUD 2012-12"
  input Integer index;
  input Integer setsize;
  input Integer nCandidates;
  input Integer nCEqns;
  input Integer level;
  output DAE.ComponentRef crstates;
  output list<DAE.ComponentRef> crset;
  output list<BackendDAE.Var> oSetVars;
  output DAE.ComponentRef ocrA;
  output list<BackendDAE.Var> oAVars;
  output DAE.Type realtp;
  output DAE.ComponentRef ocrJ;
  output list<BackendDAE.Var> oJVars;
protected
  DAE.ComponentRef set;
  DAE.Type tp;
algorithm
//  set := ComponentReferenceBasics.makeCrefIdent("$STATESET",DAE.T_COMPLEX_DEFAULT,{DAE.INDEX(DAE.ICONST(index))});
  set := ComponentReferenceBasics.makeCrefIdent("$STATESET" + intString(index),DAE.T_COMPLEX_DEFAULT,{});
  tp := if intGt(setsize,1) then DAE.T_ARRAY(DAE.T_REAL_DEFAULT,{DAE.DIM_INTEGER(setsize)}) else DAE.T_REAL_DEFAULT;
  crstates := ComponentReference.joinCrefs(set,ComponentReferenceBasics.makeCrefIdent("x",tp,{}));
  oSetVars := BackendVariable.generateArrayVar(crstates,BackendDAE.STATE(1,NONE(),false),tp,NONE());
  oSetVars := List.map1(oSetVars,BackendVariable.setVarFixed,false);
  crset := List.map(oSetVars,BackendVariable.varCref);
  tp := if intGt(setsize,1) then DAE.T_ARRAY(DAE.T_INTEGER_DEFAULT,{DAE.DIM_INTEGER(setsize),DAE.DIM_INTEGER(nCandidates)})
                            else DAE.T_ARRAY(DAE.T_INTEGER_DEFAULT,{DAE.DIM_INTEGER(nCandidates)});
  realtp := if intGt(setsize,1) then DAE.T_ARRAY(DAE.T_REAL_DEFAULT,{DAE.DIM_INTEGER(setsize),DAE.DIM_INTEGER(nCandidates)})
                                else DAE.T_ARRAY(DAE.T_REAL_DEFAULT,{DAE.DIM_INTEGER(nCandidates)});
  ocrA := ComponentReference.joinCrefs(set,ComponentReferenceBasics.makeCrefIdent("A",tp,{}));
  oAVars := BackendVariable.generateArrayVar(ocrA,BackendDAE.VARIABLE(),tp,NONE());
  oAVars := List.map1(oAVars,BackendVariable.setVarFixed,true);
  // add start value A[i,j] = if i==j then 1 else 0 via initial equations
  oAVars := List.map1(oAVars,BackendVariable.setVarStartValue,DAE.ICONST(0));
  oAVars := setSetAStart(oAVars,1,1,nCandidates,{});
  tp := if intGt(nCEqns,1) then DAE.T_ARRAY(DAE.T_REAL_DEFAULT,{DAE.DIM_INTEGER(nCEqns)}) else DAE.T_REAL_DEFAULT;
  ocrJ := ComponentReference.joinCrefs(set,ComponentReferenceBasics.makeCrefIdent("J",tp,{}));
  oJVars := BackendVariable.generateArrayVar(ocrJ,BackendDAE.VARIABLE(),tp,NONE());
  oJVars := List.map1(oJVars,BackendVariable.setVarFixed,false);
end getSetVars;


protected function setSetAStart
  input list<BackendDAE.Var> iVars;
  input Integer n;
  input Integer r;
  input Integer nCandidates;
  input list<BackendDAE.Var> iAcc;
  output list<BackendDAE.Var> oAcc;
algorithm
  oAcc := match iVars
    local
      BackendDAE.Var v;
      list<BackendDAE.Var> rest;
      Integer n1,r1,start;
    case {} then listReverse(iAcc);
    case v::rest
      algorithm
        start := if intEq(n,r) then 1 else 0;
        v := BackendVariable.setVarStartValue(v,DAE.ICONST(start));
        n1 := if intEq(n,nCandidates) then 1 else (n+1);
        r1 := if intEq(n,nCandidates) then (r+1) else r;
      then
        setSetAStart(rest,n1,r1,nCandidates,v::iAcc);
  end match;
end setSetAStart;



// =============================================================================
// set the derivative information to the states
// use equations der(s) = v and set s:STATE(derivativeName=v)
// =============================================================================

public function findStateOrder "author Frenkel TUD 2013-01"
  input BackendDAE.BackendDAE inDAE;
  output BackendDAE.BackendDAE outDAE;
protected
  list<BackendDAE.EqSystem> systs;
  BackendDAE.Shared shared;
algorithm
  BackendDAE.DAE(systs, shared) := inDAE;
  // find der(s) = v
  systs := List.map(systs, findStateOrderWork);
  outDAE := BackendDAE.DAE(systs, shared);
end findStateOrder;

protected function findStateOrderWork "author Frenkel TUD 2013-01"
  input BackendDAE.EqSystem inSystem;
  output BackendDAE.EqSystem outSystem = inSystem;
algorithm
  // find der(s) = v
  outSystem.orderedVars := BackendEquation.traverseEquationArray( inSystem.orderedEqs, traverseFindStateOrder,
                                                                  inSystem.orderedVars );
end findStateOrderWork;

protected function traverseFindStateOrder
"author: Frenkel TUD 2013-01
  collect all states and there derivatives"
 input BackendDAE.Equation inEq;
 input BackendDAE.Variables inVars;
 output BackendDAE.Equation outEq;
 output BackendDAE.Variables outVars;
algorithm
  (outEq,outVars) := matchcontinue (inEq,inVars)
    local
      BackendDAE.Equation e;
      BackendDAE.Variables v;
      DAE.ComponentRef cr,dcr;
      list<BackendDAE.Var> vlst,dvlst;
    case (e,v)
      algorithm
        (cr,dcr,_,_,false) := BackendEquation.derivativeEquation(e);
        (vlst,_) := BackendVariable.getVar(cr,v);
        (dvlst,_) := BackendVariable.getVar(dcr,v);
        v := addStateOrderFinder(vlst,dvlst,v);
      then (e,v);
    else (inEq,inVars);
  end matchcontinue;
end traverseFindStateOrder;

protected function addStateOrderFinder
  input list<BackendDAE.Var> iVlst;
  input list<BackendDAE.Var> iDerVlst;
  input BackendDAE.Variables inVars;
  output BackendDAE.Variables oVars;
algorithm
  oVars := match(iVlst,iDerVlst)
    local
      DAE.ComponentRef dcr;
      BackendDAE.Var var,dvar;
      list<BackendDAE.Var> vlst,dvlst;
      BackendDAE.Variables vars;
      String msg;

    case ({}, _) then inVars;

    case ((var as BackendDAE.VAR(varKind=BackendDAE.STATE()))::vlst, BackendDAE.VAR(varName=dcr)::dvlst) algorithm
      var := BackendVariable.setStateDerivative(var, SOME(dcr));
      vars := BackendVariable.addVar(var, inVars);
    then addStateOrderFinder(vlst, dvlst, vars);

    case (var::_, dvar::_) algorithm
      msg := "IndexReduction.addStateOrderFinder failed for " + BackendDump.varString(var) + " with derivative " + BackendDump.varString(dvar) + "\n";
      Error.addMessage(Error.INTERNAL_ERROR, {msg});
    then fail();

    else algorithm
      Error.addMessage(Error.INTERNAL_ERROR, {"IndexReduction.addStateOrderFinder failed!"});
    then fail();
  end match;
end addStateOrderFinder;

protected function dumpStates
"author: Frenkel TUD"
  input tuple<DAE.ComponentRef,Integer> state;
  output String outStr;
algorithm
  outStr := intString(Util.tuple22(state)) + " " + ComponentReferenceBasics.printComponentRefStr(Util.tuple21(state));
end dumpStates;

/******************************************
 DAEHandler stuff
 *****************************************/

protected function addStateOrder
"author: Frenkel TUD 2011-05
  add state and state derivative to the
  stateorder."
  input DAE.ComponentRef cr;
  input DAE.ComponentRef dcr;
  input BackendDAE.StateOrder inStateOrder;
  output BackendDAE.StateOrder outStateOrder;
algorithm
 outStateOrder :=
  matchcontinue inStateOrder
    local
        HashTableCG.HashTable ht,ht1;
        HashTable3.HashTable dht,dht1;
        list<DAE.ComponentRef> crlst;
    case BackendDAE.STATEORDER(ht,dht)
      algorithm
        ht1 := BaseHashTable.add((cr, dcr),ht);
        failure(getDerStateOrder(dcr,inStateOrder));
        dht1 := BaseHashTable.add((dcr, {cr}),dht);
      then
       BackendDAE.STATEORDER(ht1,dht1);
    case BackendDAE.STATEORDER(ht,dht)
      algorithm
        ht1 := BaseHashTable.add((cr, dcr),ht);
        crlst := getDerStateOrder(dcr,inStateOrder);
        dht1 := BaseHashTable.add((dcr, cr::crlst),dht);
      then
       BackendDAE.STATEORDER(ht1,dht1);
  end matchcontinue;
end addStateOrder;

protected function getStateOrder
"author: Frenkel TUD 2011-05
  returns the derivative of a state.
  Fails if there is none"
  input DAE.ComponentRef cr;
  input BackendDAE.StateOrder inStateOrder;
  output DAE.ComponentRef dcr;
protected
  HashTableCG.HashTable ht;
algorithm
  BackendDAE.STATEORDER(hashTable=ht) := inStateOrder;
  dcr := BaseHashTable.get(cr,ht);
end getStateOrder;

protected function getDerStateOrder
"author: Frenkel TUD 2011-05
  returns the states of a state derivative.
  Fails if there is none"
  input DAE.ComponentRef dcr;
  input BackendDAE.StateOrder inStateOrder;
  output list<DAE.ComponentRef> crlst;
protected
  HashTable3.HashTable dht;
algorithm
  BackendDAE.STATEORDER(invHashTable=dht) := inStateOrder;
  crlst := BaseHashTable.get(dcr,dht);
end getDerStateOrder;

protected function addOrgEqn
"author: Frenkel TUD 2011-05
  add an equation to the ConstrainEquations."
  input Integer e;
  input BackendDAE.Equation inEqn;
  input BackendDAE.ConstraintEquations inOrgEqns;
  output BackendDAE.ConstraintEquations outOrgEqns;
protected
  list<BackendDAE.Equation> eqs;
algorithm
  outOrgEqns := inOrgEqns;
  eqs := arrayGet(inOrgEqns,e);
  eqs := inEqn::eqs;
  arrayUpdate(outOrgEqns,e,eqs);
  /*
  outOrgEqns :=
  matchcontinue (e,inEqn, inOrgEqns)
    local
      list<BackendDAE.Equation> orgeqns;
      Integer e1;
      BackendDAE.ConstraintEquations rest,orgeqnslst;

    case ({},_,_) then {(e,{inEqn})};
    case ((e1,_)::_,_,_)
      algorithm
        true = intGt(e1,e);
      then
        (e,{inEqn})::inOrgEqns;
    case ((e1,orgeqns)::rest,_,_)
      algorithm
        true = intEq(e1,e);
      then
        (e1,inEqn::orgeqns)::rest;
    case ((e1,orgeqns)::rest,_,_)
      algorithm
        orgeqnslst = addOrgEqn(rest,e,inEqn);
      then
        (e1,orgeqns)::orgeqnslst;
  end matchcontinue;
  */
end addOrgEqn;

annotation(__OpenModelica_Interface="backend");
end IndexReduction;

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

encapsulated uniontype NBMatching
"file:        NBMatching.mo
 package:     NBMatching
 description: This file contains the functions which perform the matching process;
"
  // self import
  import Matching = NBMatching;

protected
  // OF imports
  import Absyn.Path;

  // NF import
  import NFFunction.Function;
  import Variable = NFVariable;
  import ComponentRef = NFComponentRef;

  // NB import
  import Adjacency = NBAdjacency;
  import NBEquation.{Equation, EqData, EquationPointer, EquationPointers};
  import Module = NBModule;
  import ResolveSingularities = NBResolveSingularities;
  import Partition = NBPartition;
  import BVariable = NBVariable;
  import NBVariable.{VarData, VariablePointer, VariablePointers};

  // OB import
  import BackendDAEEXT;

  // Util import
  import BackendUtil = NBBackendUtil;
  import Slice = NBSlice;
  import NBSlice.IntLst;
  import StringUtil;
public
  // =======================================
  //                MATCHING
  // =======================================
  record MATCHING
    array<Integer> var_to_eqn   "eqn := var_to_eqn[var]";
    array<Integer> eqn_to_var   "var := eqn_to_var[eqn]";
  end MATCHING;

  constant Matching EMPTY_MATCHING = MATCHING(listArray({}), listArray({}));

  function toString
    input Matching matching;
    input output String str = "";
  algorithm
    str := StringUtil.headline_2(str + "Scalar Matching") + "\n";
    str := str + toStringSingle(matching.var_to_eqn, false) + "\n";
    str := str + toStringSingle(matching.eqn_to_var, true) + "\n";
  end toString;

  function trivial
    "produces a trivial soluation where e1 matches v1 etc."
    input Integer n;
    output Matching matching;
  protected
    array<Integer> arr = Array.createIntRange(n);
  algorithm
    matching := MATCHING(arr, arr);
  end trivial;

  function regular
    "author: kabdelhak
    Regular matching algorithm for bipartite graphs by Constantinos C. Pantelides.
    First published in doi:10.1137/0909014"
    input output Matching matching;
    input Adjacency.Matrix adj;
    input Boolean transposed = false        "transpose matching if true";
    input Boolean partially = false         "do not fail on singular partitions and return partial matching if true";
    input Boolean clear = true              "start from scratch if true";
  protected
    list<list<Integer>> marked_eqns;
  algorithm
    (matching, marked_eqns, _, _) := continue_(matching, adj, transposed, clear);
    if not partially and not listEmpty(List.flatten(marked_eqns)) then
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the partition is structurally singular."});
      fail();
    end if;
  end regular;

  constant Integer MAX_INDEX_REDUCTION_RESTARTS = 20 "index reduction restarts after which the system is considered unresolvable";

  function singular
    "author: kabdelhak
    Matching algorithm for bipartite graphs by Constantinos C. Pantelides.
    First published in doi:10.1137/0909014
    In the case of singular partitions in tries to resolve it by applying index reduction
    using the dummy derivative method by Sven E. Mattsson and Gustaf Söderlind
    First published in doi:10.1137/0914043

    algorithm:
      1. apply pantelides but carry list of singular markings (eqs)
         whenever singular - add all current marks to singular markings
      2. if done and not everything is matched -> index reduction / balance initialization
      3. restart matching if step 2. changed the partition
    "
    input output Matching matching;
    input output Adjacency.Matrix adj;
    input output Adjacency.Matrix full;
    input output VariablePointers vars;
    input output EquationPointers eqns;
    input UnorderedMap<Path, Function> funcMap;
    input output VarData varData;
    input output EqData eqData;
    input Partition.Kind kind;
    input Boolean transposed = false        "transpose matching if true";
    input Boolean clear = true              "start from scratch if true";
    input Integer restarts = 0              "number of index reduction restarts so far";
  protected
    list<list<Integer>> marked_eqns;
    Option<Adjacency.Mapping> mapping;
    Adjacency.MatrixStrictness matrixStrictness;
    Boolean changed;
    list<Slice<VariablePointer>> unmatched_vars;
    list<Slice<EquationPointer>> unmatched_eqns;
  algorithm
    // 1. match the partition
    try
      (matching, marked_eqns, mapping, matrixStrictness) := continue_(matching, adj, transposed, clear);
    else
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed to match partition:\n"
        + VariablePointers.toString(vars, "partition vars") + "\n"
        + EquationPointers.toString(eqns, "partition eqns") + "\n"
        + Adjacency.Matrix.toString(adj)});
      fail();
    end try;

    // 2. Resolve singular partitions if necessary
    if Partition.kindIsInitial(kind) then
      // ####### BALANCE INITIALIZATION #######
      (adj, full, vars, eqns, varData, eqData, changed) := ResolveSingularities.balanceInitialization(adj, full, vars, eqns, varData, eqData, kind, funcMap, matching, mapping);
    else
      // ####### INDEX REDUCTION #######
      (adj, full, vars, eqns, varData, eqData, changed) := ResolveSingularities.indexReduction(adj, full, vars, eqns, varData, eqData, kind, funcMap, matching, mapping);
    end if;

    // 3. Recompute adjacency and restart matching if something changed in step 2.
    if changed then
      // ToDo: keep more of old information by only updating changed stuff
      full  := Adjacency.Matrix.createFull(vars, eqns, kind);
      adj   := Adjacency.Matrix.fullToFinal(full, vars.map, eqns.map, eqns, matrixStrictness);
      if Partition.kindIsInitial(kind) then
        // ####### DO NOT REDO BALANCING INITIALIZATION #######
        matching := regular(EMPTY_MATCHING, adj);
      else
        // ####### REDO INDEX REDUCTION IF NECESSARY #######
        // a structurally singular system (e.g. over-determined) never becomes regular by differentiation
        if restarts >= MAX_INDEX_REDUCTION_RESTARTS then
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " could not resolve the structural singularity after "
            + intString(restarts) + " index reduction steps. The system is probably over-determined or has a too high index."});
          fail();
        end if;
        (matching, adj, full, vars, eqns, varData, eqData) := singular(EMPTY_MATCHING, adj, full, vars, eqns, funcMap, varData, eqData, kind, transposed, restarts = restarts + 1);
      end if;
    elseif not Partition.kindIsInitial(kind) then
      // e.g. a discrete variable that can't be solved from its when-equation
      (_, unmatched_vars, _, unmatched_eqns) := getMatches(matching, mapping, vars, eqns);
      if not (listEmpty(unmatched_vars) or listEmpty(unmatched_eqns)) then
        Error.addMessage(Error.STRUCT_SINGULAR_SYSTEM, {
          Slice.lstToString(unmatched_eqns, function Equation.pointerToString(str = "")),
          Slice.lstToString(unmatched_vars, BVariable.pointerToString)});
        fail();
      end if;
    end if;
  end singular;

  function fromSeed
    "the matching of a causalized partition with nearly the same equations and
    variables, transferred by name. A pair is kept when the variable is still a
    solvable occurrence of the equation, the rest is left for the matching
    algorithm to repair."
    input Partition.Partition seed;
    input Adjacency.Matrix adj;
    input VariablePointers vars;
    input EquationPointers eqns;
    output Matching matching = EMPTY_MATCHING;
  protected
    Matching seed_matching;
    Adjacency.Mapping seed_map, map;
    array<Integer> var_to_eqn, eqn_to_var, var_index;
    Integer e, v, eqn, var, eqn_start, eqn_len, seed_start, seed_len, seed_var_start, var_start, var_len, offset;
  algorithm
    if isNone(seed.matching) or isNone(seed.adjacencyMatrix) then return; end if;
    seed_matching := Util.getOption(seed.matching);
    () := match (Adjacency.Matrix.getMappingOpt(Util.getOption(seed.adjacencyMatrix)), adj)
      case (SOME(seed_map), Adjacency.Matrix.FINAL(mapping = map)) algorithm
        var_index := arrayCreate(arrayLength(seed_map.var_AtS), -1);
        for i in 1:arrayLength(var_index) loop
          var_index[i] := VariablePointers.getVarIndex(vars, BVariable.getVarName(VariablePointers.getVarAt(seed.unknowns, i)));
        end for;
        var_to_eqn := arrayCreate(arrayLength(map.var_StA), -1);
        eqn_to_var := arrayCreate(arrayLength(map.eqn_StA), -1);
        for i in 1:arrayLength(seed_map.eqn_AtS) loop
          e := EquationPointers.getEqnIndex(eqns, Equation.getEqnName(EquationPointers.getEqnAt(seed.equations, i)));
          if e < 1 then continue; end if;
          (seed_start, seed_len) := seed_map.eqn_AtS[i];
          (eqn_start, eqn_len) := map.eqn_AtS[e];
          for k in 0:min(seed_len, eqn_len) - 1 loop
            v := seed_matching.eqn_to_var[seed_start + k];
            if v < 1 then continue; end if;
            (seed_var_start, _) := seed_map.var_AtS[seed_map.var_StA[v]];
            offset := v - seed_var_start;
            v := var_index[seed_map.var_StA[v]];
            if v < 1 then continue; end if;
            (var_start, var_len) := map.var_AtS[v];
            if offset >= var_len then continue; end if;
            var := var_start + offset;
            eqn := eqn_start + k;
            if Adjacency.IntMatrix.rowContains(adj.m, eqn, var) then
              eqn_to_var[eqn] := var;
              var_to_eqn[var] := eqn;
            end if;
          end for;
        end for;
        matching := MATCHING(var_to_eqn, eqn_to_var);
      then ();
      else ();
    end match;
  end fromSeed;

  function continue_
    input output Matching matching;
    input Adjacency.Matrix adj;
    input Boolean transposed;
    input Boolean clear;
    output list<list<Integer>> marked_eqns;
    output Option<Adjacency.Mapping> mapping;
    output Adjacency.MatrixStrictness matrixStrictness;
  protected
    array<Integer> var_to_eqn, eqn_to_var;
  algorithm
    // 1. Match the partition
    (matching, marked_eqns, mapping, matrixStrictness) := match adj
      // PSEUDO ARRAY
      case Adjacency.Matrix.FINAL() algorithm
        (var_to_eqn, eqn_to_var) := getAssignments(matching, adj.m, adj.mT);
        (var_to_eqn, eqn_to_var, marked_eqns) := PFPlusExternal(adj.m, var_to_eqn, eqn_to_var, clear);
        matching := MATCHING(var_to_eqn, eqn_to_var);
      then (matching, marked_eqns, SOME(adj.mapping), adj.st);

      // EMPTY
      case Adjacency.Matrix.EMPTY()
      then (EMPTY_MATCHING, {}, NONE(), NBAdjacency.MatrixStrictness.FULL);

      // FAIL
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end continue_;

  function isEmpty
    input Matching matching;
    output Boolean b = arrayEmpty(matching.eqn_to_var) and arrayEmpty(matching.var_to_eqn);
  end isEmpty;

  function isPerfect
    "returns true if all variables OR equations have been matched
    Note: if it's not a square problem, it returns true if one of the two is fully matched"
    input Matching matching;
    output Boolean b;
  algorithm
    if arrayLength(matching.var_to_eqn) > arrayLength(matching.eqn_to_var) then
      b := Array.all(matching.eqn_to_var, function intGt(i2 = 0));
    else
      b := Array.all(matching.var_to_eqn, function intGt(i2 = 0));
    end if;
  end isPerfect;

  function getAssignments
    "expands the assignments with -1 if needed"
    input Matching matching;
    input Adjacency.IntMatrix m;
    input Adjacency.IntMatrix mT;
    output array<Integer> var_to_eqn;
    output array<Integer> eqn_to_var;
  protected
    Integer nVars = Adjacency.IntMatrix.rows(mT);
    Integer nEqns = Adjacency.IntMatrix.rows(m);
  algorithm
    var_to_eqn := Array.expandToSize(nVars, matching.var_to_eqn, -1);
    eqn_to_var := Array.expandToSize(nEqns, matching.eqn_to_var, -1);
  end getAssignments;

  function getMatches
    input Matching matching;
    input Option<Adjacency.Mapping> mapping_opt;
    input VariablePointers variables;
    input EquationPointers equations;
    output list<Slice<VariablePointer>> matched_vars = {}, unmatched_vars = {};
    output list<Slice<EquationPointer>> matched_eqns = {}, unmatched_eqns = {};
  protected
    Adjacency.Mapping mapping;
    UnorderedMap<VariablePointer, IntLst> var_map_matched, var_map_unmatched;
    UnorderedMap<EquationPointer, IntLst> eqn_map_matched, eqn_map_unmatched;
    Pointer<Variable> arr_var;
    Pointer<Equation> arr_eqn;
    Integer start_idx;
  algorithm
    // pseudo array case
    if isSome(mapping_opt) then
      mapping := Util.getOption(mapping_opt);

      var_map_matched   := UnorderedMap.new<IntLst>(BVariable.hash, BVariable.equalName);
      var_map_unmatched := UnorderedMap.new<IntLst>(BVariable.hash, BVariable.equalName);
      eqn_map_matched   := UnorderedMap.new<IntLst>(Equation.hash, Equation.equalName);
      eqn_map_unmatched := UnorderedMap.new<IntLst>(Equation.hash, Equation.equalName);

      // check if variables are matched and sort them accordingly
      for var in 1:arrayLength(matching.var_to_eqn) loop
        arr_var := ExpandableArray.get(mapping.var_StA[var], variables.varArr);
        (start_idx, _) := mapping.var_AtS[mapping.var_StA[var]];
        if matching.var_to_eqn[var] > 0 then
          Slice.addToSliceMap(arr_var, (var - start_idx), var_map_matched);
        else
          Slice.addToSliceMap(arr_var, (var - start_idx), var_map_unmatched);
        end if;
      end for;

      // check if equations are matched and sort them accordingly
      for eqn in 1:arrayLength(matching.eqn_to_var) loop
        arr_eqn := ExpandableArray.get(mapping.eqn_StA[eqn], equations.eqArr);
        (start_idx, _) := mapping.eqn_AtS[mapping.eqn_StA[eqn]];
        if matching.eqn_to_var[eqn] > 0 then
          Slice.addToSliceMap(arr_eqn, (eqn - start_idx), eqn_map_matched);
        else
          Slice.addToSliceMap(arr_eqn, (eqn - start_idx), eqn_map_unmatched);
        end if;
      end for;

      // get the slice lists while sorting indices and simplifying whole slices to {}
      matched_vars    := list(Slice.simplify(slice, function BVariable.size(resize = true)) for slice in Slice.fromMap(var_map_matched));
      unmatched_vars  := list(Slice.simplify(slice, function BVariable.size(resize = true)) for slice in Slice.fromMap(var_map_unmatched));
      matched_eqns    := list(Slice.simplify(slice, function Equation.size(resize = true)) for slice in Slice.fromMap(eqn_map_matched));
      unmatched_eqns  := list(Slice.simplify(slice, function Equation.size(resize = true)) for slice in Slice.fromMap(eqn_map_unmatched));
    else
      // check if variables are matched and sort them accordingly
      for var in 1:arrayLength(matching.var_to_eqn) loop
        if matching.var_to_eqn[var] > 0 then
          matched_vars    := Slice.SLICE(ExpandableArray.get(var, variables.varArr),{}) :: matched_vars;
        else
          unmatched_vars  := Slice.SLICE(ExpandableArray.get(var, variables.varArr),{}) :: unmatched_vars;
        end if;
      end for;

      // check if equations are matched and sort them accordingly
      for eqn in 1:arrayLength(matching.eqn_to_var) loop
        if matching.eqn_to_var[eqn] > 0 then
          matched_eqns    := Slice.SLICE(ExpandableArray.get(eqn, equations.eqArr),{}) :: matched_eqns;
        else
          unmatched_eqns  := Slice.SLICE(ExpandableArray.get(eqn, equations.eqArr),{}) :: unmatched_eqns;
        end if;
      end for;
    end if;
  end getMatches;

  function getMatchedVars
    "returns the variables from the map that have at least one matched scalar element"
    input Matching matching;
    input Option<Adjacency.Mapping> mapping_opt;
    input UnorderedMap<ComponentRef, Integer> vars_map;
    input VariablePointers variables;
    output list<VariablePointer> matched = {};
  protected
    Integer start, size;
  algorithm
    for arr_idx in UnorderedMap.valueList(vars_map) loop
      (start, size) := match mapping_opt
        local
          Adjacency.Mapping mapping;
        case SOME(mapping) then mapping.var_AtS[arr_idx];
        else (arr_idx, 1);
      end match;
      for scal_idx in start:start+size-1 loop
        if scal_idx <= arrayLength(matching.var_to_eqn) and matching.var_to_eqn[scal_idx] > 0 then
          matched := ExpandableArray.get(arr_idx, variables.varArr) :: matched;
          break;
        end if;
      end for;
    end for;
  end getMatchedVars;

protected
  function toStringSingle
    input array<Integer> mapping;
    input Boolean inverse;
    output String str;
  protected
    String head = if inverse then "equation to variable" else "variable to equation";
    String from = if inverse then "eqn" else "var";
    String to   = if inverse then "var" else "eqn";
  algorithm
    str := StringUtil.headline_4(head);
    for i in 1:arrayLength(mapping) loop
      str := str + "\t" + from + " " + intString(i) + " --> " + to + " " + intString(mapping[i]) + "\n";
    end for;
  end toStringSingle;

  // ######################################
  //            SCALAR MATCHING
  // ######################################
  function scalarMatching
    input array<list<Integer>> m;
    input array<list<Integer>> mT;
    input Boolean transposed = false        "transpose matching if true";
    input Boolean partially = false         "do not fail on singular partitions and return partial matching if true";
    output Matching matching;
    // this needs partially = true to get computed. Otherwise it fails on singular partitions
    output list<list<Integer>> marked_eqns = {}   "marked equations for index reduction in the case of a singular partition";
  protected
    Integer nVars = arrayLength(mT), nEqns = arrayLength(m);
    array<Integer> var_to_eqn;
    array<Integer> eqn_to_var;
    array<Boolean> var_marks = arrayCreate(0, false);
    array<Boolean> eqn_marks = arrayCreate(0, false);
    Boolean pathFound;
  algorithm
    var_to_eqn := arrayCreate(nVars, -1);
    // loop over all equations and try to find an augmenting path
    // to match each uniquely to a variable
    for eqn in 1:nEqns loop
      var_marks := arrayCreate(nVars, false);
      eqn_marks := arrayCreate(nEqns, false);
      (var_to_eqn, var_marks, eqn_marks, pathFound) := augmentPath(eqn, m, mT, var_to_eqn, var_marks, eqn_marks);
      // if it is not possible index reduction needs to be applied
      if not pathFound then
        if not partially then
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the partition is structurally singular. Index Reduction is not yet supported"});
        elseif transposed then
          // if transposed the variable marks represent equations
          marked_eqns := BackendUtil.findTrueIndices(var_marks) :: marked_eqns;
        else
          marked_eqns := BackendUtil.findTrueIndices(eqn_marks) :: marked_eqns;
        end if;
      end if;
    end for;

    // create inverse matching
    eqn_to_var := arrayCreate(nEqns, -1);
    for var in 1:nVars loop
      if var_to_eqn[var] > 0 then
        eqn_to_var[var_to_eqn[var]] := var;
      end if;
    end for;

    // create the matching structure
    matching := if transposed then MATCHING(eqn_to_var, var_to_eqn) else MATCHING(var_to_eqn, eqn_to_var);
  end scalarMatching;

  function augmentPath
    input Integer eqn;
    input array<list<Integer>> m;
    input array<list<Integer>> mT;
    input output array<Integer> var_to_eqn;
    input output array<Boolean> var_marks;
    input output array<Boolean> eqn_marks;
    output Boolean pathFound = false;
  algorithm
    eqn_marks[eqn] := true;
    // loop over each edge and try to find an unmatched variable
    for var in m[eqn] loop
      if var_to_eqn[var] <= 0 then
        pathFound := true;
        var_to_eqn[var] := eqn;
        return;
      end if;
    end for;

    // if no umatched variable can be found, loop over all edges again
    // and try to recursively revoke an old matching decision
    for var in m[eqn] loop
      if not var_marks[var] then
        var_marks[var] := true;
        // recursive call
        (var_to_eqn, var_marks, eqn_marks, pathFound) := augmentPath(var_to_eqn[var], m, mT, var_to_eqn, var_marks, eqn_marks);
        if pathFound then
          var_to_eqn[var] := eqn;
          return;
        end if;
      end if;
    end for;
  end augmentPath;

  function PFPlusExternal
    input Adjacency.IntMatrix m;
    input output array<Integer> ass1;
    input output array<Integer> ass2;
    input Boolean clear;
    // this needs partially = true to get computed. Otherwise it fails on singular partitions
    output list<list<Integer>> marked_eqns = {}   "marked equations for index reduction in the case of a singular partition";
  protected
    Integer n1 = arrayLength(ass1), n2 = arrayLength(ass2);
    Integer cheap = 0, algIndx = 5 "PFPlusExternal index";
  algorithm
    BackendDAEEXT.setAssignment(n2, n1, ass2, ass1);
    BackendDAEEXT.setAdjacencyMatrixPieces(n1, n2, m.first, m.pieces, Adjacency.IntMatrix.pieceStarts(m),
      Adjacency.IntMatrix.pieceLengths(m), Adjacency.IntMatrix.entries(m));
    BackendDAEEXT.matching(n1, n2, algIndx, cheap, 1.0, if clear then 1 else 0);
    BackendDAEEXT.getAssignment(ass2, ass1);
  end PFPlusExternal;

  annotation(__OpenModelica_Interface="nbackend");
end NBMatching;

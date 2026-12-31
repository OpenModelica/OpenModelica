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

encapsulated package NBResolveSingularities
"file:        NBResolveSingularities.mo
 package:     NBResolveSingularities
 description: This file contains the functions to resolve structurally singular systems.
"
public
  import Module = NBModule;

protected
  // NF imports
  import NFBackendExtension.{BackendInfo, VariableAttributes, StateSelect};
  import ComponentRef = NFComponentRef;
  import Dimension = NFDimension;
  import Expression = NFExpression;
  import SimplifyExp = NFSimplifyExp;
  import Call = NFCall;
  import NFFunction.Function;
  import FunctionDerivative = NFFunctionDerivative;
  import NFInstNode.InstNode;
  import Operator = NFOperator;
  import Subscript = NFSubscript;
  import Type = NFType;

  // NB imports
  import Adjacency = NBAdjacency;
  import NBAdjacency.{IntMatrix, Mapping};
  import ASSC = NBASSC;
  import BackendDAE = NBackendDAE;
  import NBFunctionAlias.Call_Aux;
  import Differentiate = NBDifferentiate;
  import NBEquation.{Equation, EqData, EquationAttributes, EquationKind, EquationPointer, EquationPointers, IfEquationBody, SlicingStatus, Iterator};
  import Initialization = NBInitialization;
  import Matching = NBMatching;
  import Partition = NBPartition;
  import Resizable = NBResizable;
  import Variable = NFVariable;
  import BVariable = NBVariable;
  import DetectStates = NBDetectStates;
  import PointerWeak;
  import NBVariable.{StateOrder, VarData, VariablePointer, VariablePointers};

  // util imports
  import Array;
  import BackendUtil = NBBackendUtil;
  import Slice = NBSlice;
  import StringUtil;
  import UnorderedSet;

public
  function indexReduction
    "algorithm
        1. IR
        - get unkowns and eqs from markings and arrays
        - collect state candidates from constraint eqs
        - differentiate all eqs and collect new derivatives

        2. DUMMY DERIVATIVE
        - sort vars with priority (StateSelect)
        - (ToDo: remove always vars)
        - create adjacency matrix from original vars/eqs
        - match the system with inverse matching to respect ordering
        - do not kick out never variables (provided by ordering)
        - (ToDo: fail if a never variable could not be chosen)
        - see if any equations are unmatched
          - none unmatched -> static state selection
          - any unmatched -> dynamic state selection with remaining eqs and vars

        3. STATIC AND DYNAMIC
        - make all matched variables DUMMY_STATES and all corresponding derivatives DUMMY_DERIVATIVES
        - move DUMMY_STATES to algebraic vars

        4. STATIC
        - no additional tasks

        (ToDo: 5. DYNAMIC)
        - make ALL variables (besides StateSelect = always) DUMMY_STATES and corresponding derivatives DUMMY_DERIVATIVES
        - create state set from remaining eqs and vars
        - create a state and derivative variable for each remaining eq ($SET.x, $SET.dx)
        - create state selection matrix $SET.A (parameter)
        - create equations $SET.x[i] = sum($SET.A[i,j]*DUMMY_STATE[j] | forall j)
        - create equations $SET.dx[i] = sum($SET.A[i,j]*DUMMY_DERIVATIVE[j] | forall j)

        6. AFTER IR
        - add differentiated equations
        - add adjacency matrix entries
        - add new variables in correct arrays
      "
  extends Module.resolveSingularitiesInterface;
  protected
    Adjacency.Mapping mapping;
    array<Boolean> excluded_eqns, differentiated_eqns;
    list<Integer> old_indices;
    Integer constraint_size;
    Boolean enough;
    EquationPointers joint_constraints, old_constraints;
    VariablePointers joint_candidates, old_candidates;
    list<Slice<EquationPointer>> old_sliced;
    array<list<Integer>> msss;
    list<Integer> marked_eqns;
    Pointer<Equation> constraint, diffed_eqn;
    list<Slice<VariablePointer>> states, dummy_states;
    list<Pointer<Variable>> sliced_states, sliced_dummy_states, state_derivatives, dummy_derivatives = {}, dummy_slice_vars, dummy_discrete_vars, dummy_algebraic_vars;
    list<Slice<EquationPointer>> constraint_eqns, unmatched_eqns;
    list<Pointer<Equation>> new_eqns = {}, der_alias_eqns;
    list<Pointer<Variable>> der_aliases, all_der_aliases = {};
    Differentiate.DifferentiationArguments diffArguments;
    Pointer<Differentiate.DifferentiationArguments> diffArguments_ptr;
    VariablePointers candidate_ptrs;
    EquationPointers constraint_ptrs;
    list<tuple<String, BVariable.checkVar>> stages;

    // slice handling
    type SliceSet = UnorderedSet<Integer>;
    UnorderedMap<ComponentRef, SliceSet> slice_map = UnorderedMap.new<SliceSet>(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedSet<ComponentRef> dummy_slice_set = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual) "dummy variables to fill unslicable equations";

    // sliced state candidates get materialized as a whole alias variable + linking
    // equation (see resolveSlicedCandidates); aux_index reuses VarData.getUniqueIndex
    // (model-wide, already used for equation naming below) instead of a fresh counter,
    // to avoid colliding with an alias from an earlier indexReduction call.
    UnorderedMap<ComponentRef, Expression> alias_subst = UnorderedMap.new<Expression>(ComponentRef.hash, ComponentRef.isEqual);
    list<Pointer<Equation>> alias_eqns, dummy_alias_eqns;
    UnorderedSet<ComponentRef> dummy_aliased;
    UnorderedMap<ComponentRef, SliceSet> unreferenced;
  algorithm
    // get the mapping and fail if there is none
    mapping := match mapping_opt
      case SOME(mapping) then mapping;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because no mapping was provided."});
      then fail();
    end match;

    // mark the forbidden equations (discrete and already differentiated in previous index reduction steps)
    excluded_eqns := listArray(list(Equation.isDiscrete(eqn) or Equation.hasDerivative(eqn) for eqn in EquationPointers.toList(equations)));
    differentiated_eqns := listArray(list(Equation.hasDerivative(eqn) and not Equation.isDiscrete(eqn) for eqn in EquationPointers.toList(equations)));

    // get the minimally structurally singular subset
    msss := match adj
      case Adjacency.FINAL() algorithm
        (msss, old_indices) := getMSSS(adj.m, adj.mT, matching, excluded_eqns, differentiated_eqns, mapping);
      then msss;
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " expected final matrix as adj input but got :\n"
          + Adjacency.Matrix.toString(adj)});
      then fail();
    end match;

    if not arrayLength(msss) == 0 then
      changed := true;
      // msss to flat unique list (via UnorderedSet)
      marked_eqns := UnorderedSet.unique_list(List.flatten(arrayList(msss)), Util.id, intEq);
      // order of importance for variables to not be states:
      stages := {
        ("1. StateSelect.NEVER",    function BVariable.isStateSelect(stateSelect = StateSelect.NEVER)),
        ("2. StateSelect.AVOID",    function BVariable.isStateSelect(stateSelect = StateSelect.AVOID)),
        ("3. Artificial Variables", BVariable.isArtificial),
        ("4. StateSelect.DEFAULT without state order", function isDefaultWithoutStateOrder(state_order = VarData.getStateOrder(varData))),
        ("5. StateSelect.DEFAULT",  function BVariable.isStateSelect(stateSelect = StateSelect.DEFAULT)),
        ("6. StateSelect.PREFER",   function BVariable.isStateSelect(stateSelect = StateSelect.PREFER))
      };

      // The derivative of r = resolve1(R, r_rel) does not need the derivative of R (noDerivative). The equations
      // of R are only necessary if there are not enough dummy states without them, e.g. the angles of a planar loop.
      for strictness in {NBAdjacency.MatrixStrictness.DERIVATIVE, NBAdjacency.MatrixStrictness.SORTING} loop
        (marked_eqns, old_indices) := addDeterminingConstraints(marked_eqns, old_indices, variables, excluded_eqns, differentiated_eqns,
          Adjacency.Matrix.fullToFinal(full, variables.map, equations.map, equations, strictness), matching, mapping);

        // --------------------------------------------------------
        //      1. BASIC INDEX REDUCTION
        // --------------------------------------------------------

        // get all unmatched eqns and state candidates
        // state candidates and constraint equations are lists of slices
        // adjacency matrix and arrays are only full based
        // slice them before matching
        (constraint_ptrs, candidate_ptrs, constraint_eqns) := getConstraintsAndCandidates(equations, marked_eqns, mapping);

        UnorderedMap.clear(slice_map);
        for eq in constraint_eqns loop
          UnorderedMap.add(Equation.getEqnName(Slice.getT(eq)), UnorderedSet.fromList(eq.indices, Util.id, intEq), slice_map);
        end for;

        // a state derivative has to stay the derivative of its state, its state order partner or an alias takes its place as candidate
        (candidate_ptrs, constraint_ptrs, der_aliases, der_alias_eqns) := aliasStateDerivatives(candidate_ptrs, constraint_ptrs, VarData.getStateOrder(varData), VarData.getUniqueIndex(varData));
        constraint_eqns := list(eq for eq guard(EquationPointers.getEqnIndex(constraint_ptrs, Equation.getEqnName(Slice.getT(eq))) > 0) in constraint_eqns);
        if not listEmpty(der_aliases) then
          varData := VarData.addTypedList(varData, der_aliases, NBVariable.VarData.VarType.ALGEBRAIC);
          new_eqns := listAppend(der_alias_eqns, new_eqns);
          all_der_aliases := listAppend(der_aliases, all_der_aliases);
        end if;

        // ToDo: differ between user dumping and developer dumping
        if Flags.isSet(Flags.DUMMY_SELECT) then
          print(StringUtil.headline_1("Index Reduction") + "\n"
              + VariablePointers.toString(candidate_ptrs, "State Candidate")
              + EquationPointers.toString(constraint_ptrs, "Constraint"));
        end if;

        // --------------------------------------------------------
        //  2. DUMMY DERIVATIVE
        // --------------------------------------------------------
        unmatched_eqns := {};
        constraint_size := constraintSize(constraint_eqns);
        enough := VariablePointers.scalarSize(candidate_ptrs, true) >= constraint_size;
        if enough then
          (dummy_states, states, unmatched_eqns, unreferenced) := selectDummyStates(candidate_ptrs, constraint_ptrs, stages, kind);
        end if;

        // the constraints can depend on the dummy states of constraints differentiated in an
        // earlier pass. Select again for all of them, the earlier dummy states stay dummy states.
        if (not enough or not listEmpty(unmatched_eqns)) and not listEmpty(old_indices) then
          if Flags.isSet(Flags.DUMMY_SELECT) then
            print("[dummyselect] select again with the constraints of earlier passes\n");
          end if;
          (old_constraints, old_candidates, old_sliced) := getConstraintsAndCandidates(equations, old_indices, mapping);
          joint_constraints := EquationPointers.fromList(listAppend(EquationPointers.toList(old_constraints), EquationPointers.toList(constraint_ptrs)));
          joint_candidates := VariablePointers.fromList(UnorderedSet.unique_list(List.flatten({VariablePointers.toList(candidate_ptrs),
            VariablePointers.toList(old_candidates), getDummyStates(EquationPointers.toList(joint_constraints))}), BVariable.hash, BVariable.equalName));
          enough := VariablePointers.scalarSize(joint_candidates, true) >= constraint_size + constraintSize(old_sliced);
          if enough then
            (dummy_states, states, unmatched_eqns, unreferenced) := selectDummyStates(joint_candidates, joint_constraints,
              ("0. Dummy States", BVariable.isDummyState) :: stages, kind);
            dummy_states := list(dummy for dummy guard(not BVariable.isDummyState(Slice.getT(dummy))) in dummy_states);
            states := list(state for state guard(not BVariable.isDummyState(Slice.getT(state))) in states);
            for eq in old_sliced loop
              UnorderedMap.add(Equation.getEqnName(Slice.getT(eq)), UnorderedSet.fromList(eq.indices, Util.id, intEq), slice_map);
            end for;
            // the dummy states have to balance out the constraint equations
            enough := not listEmpty(unmatched_eqns) or sum(Slice.size(dummy, function BVariable.size(resize = true)) for dummy in dummy_states) == constraint_size;
          end if;
        end if;

        unmatched_eqns := resolveSlicedUnmatched(unmatched_eqns, slice_map);
        if enough and listEmpty(unmatched_eqns) then
          break;
        end if;
      end for;
      variables := VariablePointers.addList(all_der_aliases, variables);

      if not enough then
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because there was not enough state candidates to balance out the constraint equations.\n"
          + EquationPointers.toString(constraint_ptrs, "Constraint") + "\n" + VariablePointers.toString(candidate_ptrs, "State Candidate")});
        fail();
      end if;

      // sliced state/dummy candidates have to be resolved before differentiation, so the
      // constraint equations reference the whole alias rather than a slice of the
      // original by the time they get differentiated below. Dummy and state sides are
      // not symmetric: a sliced state gets its own alias (resolveSlicedCandidates);
      // a sliced dummy is upgraded to the whole variable instead once its sibling state
      // slice(s) cover the rest, and only gets an alias if the rest occurs in no
      // constraint equation (resolveSlicedDummyStates) -- see their docstrings.
      // Elements that occur in no constraint equation are never selected as states.
      states := removeUnreferencedElements(states, unreferenced);
      (dummy_states, dummy_alias_eqns, dummy_aliased) := resolveSlicedDummyStates(dummy_states, states, unreferenced, alias_subst, VarData.getUniqueIndex(varData), VarData.getUniqueIndex(varData));
      new_eqns := listAppend(dummy_alias_eqns, new_eqns);
      (states, alias_eqns) := resolveSlicedCandidates(states, alias_subst, VarData.getUniqueIndex(varData), VarData.getUniqueIndex(varData));
      if not UnorderedMap.isEmpty(alias_subst) then
        for constraint in EquationPointers.toList(constraint_ptrs) loop
          substituteSlicedDummyEqn(constraint, alias_subst);
        end for;
        checkSlicedDummySubstitution(constraint_ptrs, dummy_aliased);
      end if;
      new_eqns := listAppend(alias_eqns, new_eqns);
      // alias linking equations must be differentiated too (their derivative side needs
      // linking as well, e.g. $DER.theta), so fold them into constraint_ptrs and let the
      // loop below handle them; slice_map needs a matching (empty) entry so
      // removeSlicedDerivatives treats them as unsliced.
      for eqn in alias_eqns loop
        UnorderedMap.add(Equation.getEqnName(eqn), UnorderedSet.new(Util.id, intEq), slice_map);
      end for;
      constraint_ptrs := EquationPointers.addList(alias_eqns, constraint_ptrs);

      // Build differentiation argument structure
      diffArguments           := Differentiate.DifferentiationArguments.default(NBDifferentiate.DifferentiationType.TIME, funcMap);
      diffArguments.state_order := SOME(VarData.getStateOrder(varData));
      diffArguments_ptr       := Pointer.create(diffArguments);

      if Flags.isSet(Flags.DUMMY_SELECT) then
        print(StringUtil.headline_3("[dummyselect] 1. Differentiate the constraint equations"));
      end if;

      // differentiate all eqns
      for constraint in EquationPointers.toList(constraint_ptrs) loop
        diffed_eqn := Differentiate.differentiateEquationPointer(constraint, diffArguments_ptr);
        diffed_eqn := removeSlicedDerivatives(diffed_eqn, UnorderedMap.getSafe(Equation.getEqnName(constraint), slice_map, sourceInfo()), dummy_slice_set, VarData.getUniqueIndex(varData));
        new_eqns := diffed_eqn :: new_eqns;
        if Flags.isSet(Flags.DUMMY_SELECT) then
          print("[dummyselect] constraint eqn:\t\t" + Equation.toString(Pointer.access(constraint)) + "\n");
          print("[dummyselect] differentiated eqn:\t" + Equation.toString(Pointer.access(diffed_eqn)) + "\n\n");
        end if;
      end for;
      diffArguments := Pointer.access(diffArguments_ptr);

      // --------------------------------------------------------
      //  3. STATIC AND DYNAMIC STATE SELECTION
      // --------------------------------------------------------
      // for both static and dynamic state selection all matched states are regarded dummys
      // note: sliced candidates were already upgraded to whole above (resolveSlicedDummyStates);
      // the else branch is a defensive fallback, not an expected path.
      for dummy in dummy_states loop
        if listEmpty(dummy.indices) then
          dummy_derivatives := BVariable.makeDummyState(Slice.getT(dummy)) :: dummy_derivatives;
        else
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because slicing during index reduction is not yet supported.\n"
            + Slice.toString(dummy, BVariable.pointerToString, 10)});
          fail();
        end if;
      end for;

      if Flags.isSet(Flags.DUMMY_SELECT) then
        print(StringUtil.headline_4("[dummyselect] (" + intString(listLength(states)) + ") Selected States"));
        print(Slice.lstToString(states, BVariable.pointerToString) + "\n\n");
      end if;
      if Flags.isSet(Flags.DUMP_STATESELECTION_INFO) then
        print(StringUtil.headline_4("[stateselection] (" + intString(listLength(diffArguments.new_vars)) + ") State Derivatives Created by Differentiation"));
        print(List.toString(diffArguments.new_vars, BVariable.pointerToString, List.Style.NEWLINE_TAB) + "\n\n");
        print(StringUtil.headline_4("[stateselection] (" + intString(listLength(dummy_states)) + ") Selected Dummy States"));
        print(Slice.lstToString(dummy_states, BVariable.pointerToString) + "\n\n");
      end if;

      if listEmpty(unmatched_eqns) then
        // --------------------------------------------------------
        //  4. STATIC STATE SELECTION
        // --------------------------------------------------------
        if Flags.isSet(Flags.DUMMY_SELECT) then
          print(StringUtil.headline_2("\t STATIC STATE SELECTION\n\t(no unmatched equations)") + "\n");
        end if;
      else
        // --------------------------------------------------------
        //  5. DYNAMIC STATE SELECTION
        // --------------------------------------------------------
        if Flags.isSet(Flags.DUMMY_SELECT) then
          print(toStringDynamicSelect(dummy_states, unmatched_eqns));
        end if;
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because dynamic state selection is not yet supported."});
        fail();
      end if;

      // --------------------------------------------------------
      //     6. UPDATE VARIABLE AND EQUATION ARRAYS
      // --------------------------------------------------------
      // filter all variables that were created during differentiation for state derivatives
      // ToDo: these have to be slices as well! check if new created variables are whole dim of arrays
      (state_derivatives, _) := List.extractOnTrue(diffArguments.new_vars, BVariable.isStateDerivative);

      // cleanup varData and expand eqData
      // some algebraics -> states (to states)
      sliced_states := list(Slice.getT(slice) for slice in states);
      varData := VarData.addTypedList(varData, sliced_states, NBVariable.VarData.VarType.STATE);
      // new derivatives (to derivatives)
      varData := VarData.addTypedList(varData, state_derivatives, NBVariable.VarData.VarType.STATE_DER);
      // some states -> dummy states (to algebraics)
      sliced_dummy_states := list(Slice.getT(slice) for slice in dummy_states);
      varData := VarData.addTypedList(varData, sliced_dummy_states, NBVariable.VarData.VarType.ALGEBRAIC);
      // some derivatives -> dummy derivatives (to algebraics)
      varData := VarData.addTypedList(varData, dummy_derivatives, NBVariable.VarData.VarType.ALGEBRAIC);
      // new equations
      eqData := EqData.addTypedList(eqData, new_eqns, EqData.EqType.CONTINUOUS);

      // add all new differentiated variables
      variables := VariablePointers.addList(diffArguments.new_vars, variables);
      // add all dummy states
      variables := VariablePointers.addList(sliced_dummy_states, variables);
      // remove all states
      variables := VariablePointers.removeList(sliced_states, variables);
      // add new equations (after cleanup because equation names are added there)
      equations := EquationPointers.addList(new_eqns, equations);

      // add all slice dummies that were added to fill equations which cannot be split
      dummy_slice_vars := list(BVariable.getVarPointer(cref, sourceInfo()) for cref in UnorderedSet.toList(dummy_slice_set));
      // dummies of non-real outputs (e.g. the derivative of an Integer output) are discrete
      (dummy_discrete_vars, dummy_algebraic_vars) := List.splitOnTrue(dummy_slice_vars, BVariable.isDiscrete);
      varData := VarData.addTypedList(varData, dummy_algebraic_vars, NBVariable.VarData.VarType.ALGEBRAIC);
      varData := VarData.addTypedList(varData, dummy_discrete_vars, NBVariable.VarData.VarType.DISCRETE);
      variables := VariablePointers.addList(dummy_slice_vars, variables);
    else
      changed := false;
    end if;
  end indexReduction;

  function keptResizableIterations
    "the iterations of a resizable for-equation with a scalar body that are not
     in indices, as for-equations over symbolic sub-ranges"
    input Pointer<Equation> eqn_ptr;
    input list<Integer> indices;
    input Pointer<Integer> eq_index;
    output Option<list<Pointer<Equation>>> kept = NONE();
  protected
    UnorderedSet<Integer> removed = UnorderedSet.fromList(indices, Util.id, intEq);
    list<Integer> remaining;
  algorithm
    if Equation.isForEquation(eqn_ptr) then
      remaining := list(i for i guard not UnorderedSet.contains(i, removed) in 0:Equation.size(eqn_ptr, true) - 1);
      kept := Resizable.restrictedFors(eqn_ptr, remaining, eq_index, NBEquation.SIMULATION_STR);
    end if;
  end keptResizableIterations;

  function balanceInitialization
    extends Module.resolveSingularitiesInterface;
  protected
    list<Slice<VariablePointer>> unmatched_vars;
    list<Slice<EquationPointer>> unmatched_eqns;
    list<Pointer<Variable>> start_vars, failed_vars = {};
    list<Pointer<Equation>> sliced_eqns, start_eqns, kept_eqns;
    Pointer<Variable> var_ptr;
    Pointer<list<Pointer<Variable>>> ptr_start_vars = Pointer.create({});
    Pointer<list<Pointer<Equation>>> ptr_start_eqns = Pointer.create({});
    Pointer<Integer> idx;
    String error_msg;
    UnorderedMap<ComponentRef, Integer> vo, vn, eo, en;
  algorithm
    (_, unmatched_vars, _, unmatched_eqns) := Matching.getMatches(matching, mapping_opt, variables, equations);
    if Flags.isSet(Flags.INITIALIZATION) then
      print(toStringUnmatched(unmatched_vars, unmatched_eqns));
    end if;
    if not (listEmpty(unmatched_vars) and listEmpty(unmatched_eqns)) then
      changed := true;
      // --------------------------------------------------------
      //            1. Resolve Overdetermination
      // --------------------------------------------------------
      // ToDo: unmatched eq -> dependencies -> matched eqns -> ... until no further dependencies
      // dependency found twice on one branch --> loop --> fail
      // recursively replace cref with solved equations
      // simplify equation and check for 0 = 0
      if not listEmpty(unmatched_eqns) then
        Error.addMessage(Error.COMPILER_WARNING, {getInstanceName()
          + " reports an overdetermined initialization!\nChecking for consistency is not yet supported, following equations had to be removed:\n"
          + Slice.lstToString(unmatched_eqns, function Equation.pointerToString(str = ""))});
        // copy old map to update adjacency matrix correctly
        eo          := UnorderedMap.copy(equations.map);
        // get all unmatched equations and remove them from the system and overall equations
        sliced_eqns := list(Slice.getT(eqn) for eqn in unmatched_eqns);
        equations   := EquationPointers.removeList(sliced_eqns, equations);
        // only some indices of a for equation can be redundant, keep the other ones
        kept_eqns := {};
        for eqn_slice in unmatched_eqns loop
          if not listEmpty(eqn_slice.indices) then
            sliced_eqns := match keptResizableIterations(Slice.getT(eqn_slice), eqn_slice.indices, EqData.getUniqueIndex(eqData))
              case SOME(sliced_eqns) then sliced_eqns;
              else Equation.sliceComplement(Slice.getT(eqn_slice), eqn_slice.indices, EqData.getUniqueIndex(eqData));
            end match;
            kept_eqns := listAppend(sliced_eqns, kept_eqns);
          end if;
        end for;
        // also update adjacency matrices
        if listEmpty(kept_eqns) then
          (adj, full) := Adjacency.Matrix.compress(adj, full, equations, variables, eo);
        else
          equations := EquationPointers.addList(kept_eqns, equations);
          full := Adjacency.Matrix.createFull(variables, equations, kind);
          adj  := Adjacency.Matrix.fullToFinal(full, variables.map, equations.map, equations, NBAdjacency.MatrixStrictness.MATCHING);
        end if;
      end if;

      // --------------------------------------------------------
      //            2. Resolve Underdetermination
      // --------------------------------------------------------
      idx := EqData.getUniqueIndex(eqData);
      for var in unmatched_vars loop
        var_ptr := Slice.getT(var);
        if BVariable.isFixable(var_ptr) then
          // var = $START.var ($PRE.d = $START.d for previous vars)
          // DO NOT SET VARIABLE TO FIXED! we might have to fix it again for Lambda=0 system
          Initialization.createStartEquationSlice(var, ptr_start_vars, ptr_start_eqns, idx, true);
        else
          failed_vars := var_ptr :: failed_vars;
        end if;
      end for;

      if listEmpty(failed_vars) then
        start_vars  := Pointer.access(ptr_start_vars);
        start_eqns  := Pointer.access(ptr_start_eqns);

        // copy old equation map to update adjacency matrices correctly
        vo          := variables.map;
        eo          := UnorderedMap.copy(equations.map);

        // add new vars and equations to overall data
        varData := VarData.addTypedList(varData, start_vars, VarData.VarType.START);
        eqData := EqData.addTypedList(eqData, start_eqns, EqData.EqType.INITIAL);

        // add new equations to system pointer arrays
        equations := EquationPointers.addList(start_eqns, equations);

        // update adjacency matrices
        vn := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
        en := UnorderedMap.subMap(equations.map, list(Equation.getEqnName(eqn) for eqn in start_eqns));
        (adj, full) := Adjacency.Matrix.expand(adj, full, vo, vn, eo, en, variables, equations, kind);

        if Flags.isSet(Flags.INITIALIZATION) then
          print(List.toStringCustom(start_eqns, function Equation.pointerToString(str = ""),
            StringUtil.headline_4("Created Start Equations for balancing the Initialization (" + intString(listLength(start_eqns)) + "):"), "\t", "\n\t", "", false) + "\n\n");
        end if;
      else
        error_msg := getInstanceName()
          + " failed because following non-fixable variables could not be solved:\n"
          + List.toString(failed_vars, BVariable.pointerToString, List.Style.NEWLINE_TAB) + "\n";
        if Flags.isSet(Flags.INITIALIZATION) then
          error_msg := error_msg + "\nFollowing equations were created by fixing variables:\n"
            + List.toString(Pointer.access(ptr_start_eqns), function Equation.pointerToString(str = "\t"), List.Style.NEWLINE_TAB) + "\n";
        else
          error_msg := error_msg + "\nUse -d=initialization for more debug output.";
        end if;
        if Flags.isSet(Flags.BLT_DUMP) then
          error_msg := error_msg + "\n" + VariablePointers.toString(variables, "All") + EquationPointers.toString(equations, "All")
            + Adjacency.Mapping.toString(Util.getOptionOrDefault(mapping_opt, Adjacency.Mapping.empty()))
            + Adjacency.Matrix.toString(adj) + "\n" + Matching.toString(matching);
        else
          error_msg := error_msg + "\nUse -d=bltdump for more verbose debug output.";
        end if;
        Error.addMessage(Error.INTERNAL_ERROR,{error_msg});
        fail();
      end if;
    else
      changed := false;
    end if;
  end balanceInitialization;

protected
  function getMSSS
    "finds the minimal structurally singular subsets"
    input Adjacency.IntMatrix m               "eqn -> vars";
    input Adjacency.IntMatrix mT              "var -> eqns";
    input Matching matching;
    input array<Boolean> excluded_eqns;
    input array<Boolean> differentiated_eqns;
    input Adjacency.Mapping mapping;
    output array<list<Integer>> msss;
    output list<Integer> old_eqns = {} "the differentiated equations in the subsets, scalar indices";
  protected
    list<Integer> eqn_candidates = {};
    array<Integer> color_clustering;
    array<Integer> eqn_coloring = arrayCreate(Adjacency.IntMatrix.rows(m), -1);
    array<Integer> var_coloring = arrayCreate(Adjacency.IntMatrix.rows(mT), -1);
    Integer color = 0;
  algorithm
    // find all unmatched equation indices
    for eqn in 1:arrayLength(matching.eqn_to_var) loop
      if matching.eqn_to_var[eqn] == -1 then
        eqn_candidates := eqn :: eqn_candidates;
      end if;
    end for;
    color_clustering := Array.createIntRange(listLength(eqn_candidates));

    // use a new color for each uncolored equation
    for eqn in eqn_candidates loop
      if eqn_coloring[eqn] == -1 then
        color := color + 1;
        fillColorEqn(eqn, color, eqn_coloring, var_coloring, color_clustering, m, mT, matching, mapping);
      end if;
    end for;

    resolveClustering(color_clustering);

    // fill the msss array, sorting each equation to their respective color
    msss := arrayCreate(color, {});
    for eqn in 1:arrayLength(eqn_coloring) loop
      if eqn_coloring[eqn] <> -1 and not excluded_eqns[mapping.eqn_StA[eqn]] then
        color := color_clustering[eqn_coloring[eqn]];
        msss[color] := eqn :: msss[color];
      elseif eqn_coloring[eqn] <> -1 and differentiated_eqns[mapping.eqn_StA[eqn]] then
        old_eqns := eqn :: old_eqns;
      end if;
    end for;

    // remove all empty colors (purely discrete)
    msss := Array.filter(msss, listEmpty);
  end getMSSS;

  function fillColorEqn
    "finds all connected equation nodes and colors them equally
    starts at an equation"
    input Integer eqn;
    input Integer color;
    input array<Integer> eqn_coloring;
    input array<Integer> var_coloring;
    input array<Integer> color_clustering;
    input Adjacency.IntMatrix m               "eqn -> vars";
    input Adjacency.IntMatrix mT              "var -> eqns";
    input Matching matching;
    input Adjacency.Mapping mapping;
  protected
    array<Integer> data = Adjacency.IntMatrix.entries(m);
    array<Integer> pstart = Adjacency.IntMatrix.pieceStarts(m);
    array<Integer> plen = Adjacency.IntMatrix.pieceLengths(m);
  algorithm
    arrayUpdate(eqn_coloring, eqn, color);
    for p in m.first[eqn]:m.first[eqn] + m.pieces[eqn] - 1 loop
      for k in pstart[p]:pstart[p] + plen[p] - 1 loop
        fillColorVar(data[k], color, eqn_coloring, var_coloring, color_clustering, m, mT, matching, mapping);
      end for;
    end for;
  end fillColorEqn;

  function fillColorVar
    "finds all connected equation nodes and colors them equally
    starts at a variable"
    input Integer var;
    input Integer color;
    input array<Integer> eqn_coloring;
    input array<Integer> var_coloring;
    input array<Integer> color_clustering;
    input Adjacency.IntMatrix m               "eqn -> vars";
    input Adjacency.IntMatrix mT              "var -> eqns";
    input Matching matching;
    input Adjacency.Mapping mapping;
  protected
    Integer eqn = matching.var_to_eqn[var];
  algorithm
    if var_coloring[var] == -1 then
      arrayUpdate(var_coloring, var, color);
      if eqn <> -1 then
        if eqn_coloring[eqn] == -1 then
          fillColorEqn(eqn, color, eqn_coloring, var_coloring, color_clustering, m, mT, matching, mapping);
        end if;
      end if;
    else
      colorClustering(var_coloring[var], color, color_clustering);
    end if;
  end fillColorVar;

  function colorClustering
    input Integer old_color;
    input Integer new_color;
    input array<Integer> color_clustering;
  algorithm
    if color_clustering[old_color] <> old_color then
      colorClustering(color_clustering[old_color], new_color, color_clustering);
    end if;
    arrayUpdate(color_clustering, old_color, new_color);
  end colorClustering;

  function resolveClustering
    input array<Integer> color_clustering;
  protected
    Integer color;
  algorithm
    for i in 1:arrayLength(color_clustering) loop
      color := i;
      while color_clustering[color] <> color loop
        color := color_clustering[color];
      end while;
      arrayUpdate(color_clustering, i, color);
    end for;
  end resolveClustering;

  function aliasStateDerivatives
    "replaces state derivative candidates, e.g. $DER.x in v = 2*$DER.x, by (y - c)/k of the
    state order y = k*$DER.x + c or by an alias a = $DER.x. Otherwise the derivative would
    become a (dummy) state and stop being the derivative of x. The equations of the state
    order define y and are no longer constraints."
    input output VariablePointers candidates;
    input output EquationPointers constraints;
    input UnorderedMap<ComponentRef, StateOrder> state_order;
    input Pointer<Integer> uniqueIndex;
    output list<Pointer<Variable>> aliases = {};
    output list<Pointer<Equation>> alias_eqns = {};
  protected
    UnorderedMap<ComponentRef, StateOrder> subst = UnorderedMap.new<StateOrder>(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedSet<ComponentRef> occurring = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    list<Pointer<Variable>> ders;
    list<Pointer<Equation>> defining = {};
    Pointer<Variable> alias_var;
    ComponentRef der_cref, alias_cref;
    Option<StateOrder> order;
  algorithm
    ders := list(v for v guard(BVariable.isStateDerivative(v)) in VariablePointers.toList(candidates));
    if listEmpty(ders) then
      return;
    end if;

    for der_var in ders loop
      order := statePartner(der_var, state_order);
      if isSome(order) then
        UnorderedMap.add(BVariable.getVarName(der_var), Util.getOption(order), subst);
      end if;
    end for;

    if not UnorderedMap.isEmpty(subst) then
      for constraint in EquationPointers.toList(constraints) loop
        if isStateOrderEquation(Pointer.access(constraint), subst) then
          defining := constraint :: defining;
        else
          Pointer.update(constraint, substituteStateOrders(Pointer.access(constraint), subst));
        end if;
      end for;
      if listLength(defining) < EquationPointers.size(constraints) then
        constraints := EquationPointers.removeList(defining, constraints);
      end if;
    end if;

    for constraint in EquationPointers.toList(constraints) loop
      for cref in Equation.collectCrefs(Pointer.access(constraint), getStateCandidate) loop
        UnorderedSet.add(cref, occurring);
      end for;
    end for;

    UnorderedMap.clear(subst);
    candidates := VariablePointers.empty();
    for cref in UnorderedSet.toList(occurring) loop
      candidates := VariablePointers.add(BVariable.getVarPointer(cref, sourceInfo()), candidates);
    end for;
    for der_var in ders loop
      der_cref := BVariable.getVarName(der_var);
      if UnorderedSet.contains(der_cref, occurring) then
        (alias_var, alias_cref) := BVariable.makeAuxVar(NBVariable.DUMMY_ALIAS_STR, Pointer.access(uniqueIndex), Variable.typeOf(Pointer.access(der_var)), false);
        Pointer.update(uniqueIndex, Pointer.access(uniqueIndex) + 1);
        alias_eqns := Equation.makeAssignment(Expression.fromCref(alias_cref), Expression.fromCref(der_cref), uniqueIndex, "DUM", Iterator.EMPTY(), EquationAttributes.default(EquationKind.CONTINUOUS, false)) :: alias_eqns;
        UnorderedMap.add(der_cref, StateOrder.STATE_ORDER(alias_cref, NONE(), NONE()), subst);
        aliases := alias_var :: aliases;
      end if;
    end for;

    candidates := VariablePointers.compress(VariablePointers.addList(aliases, VariablePointers.removeList(ders, candidates)));
    if not UnorderedMap.isEmpty(subst) then
      for constraint in EquationPointers.toList(constraints) loop
        Pointer.update(constraint, substituteStateOrders(Pointer.access(constraint), subst));
      end for;
    end if;
  end aliasStateDerivatives;

  function statePartner
    "Returns the state order y = k*der(x) + c for $DER.x, if y can replace der(x)."
    input Pointer<Variable> der_var;
    input UnorderedMap<ComponentRef, StateOrder> state_order;
    output Option<StateOrder> order;
  protected
    Pointer<Variable> var;
    ComponentRef partner;
  algorithm
    order := match BVariable.getVarState(der_var)
      case SOME(var) then UnorderedMap.get(BVariable.getVarName(var), state_order);
      else NONE();
    end match;
    order := match order
      case SOME(StateOrder.STATE_ORDER(partner = partner)) algorithm
        var := BVariable.getVarPointer(partner, sourceInfo());
      then if BVariable.isStateDerivative(var) or not BVariable.isContinuous(var, false) then NONE() else order;
      else order;
    end match;
  end statePartner;

  function isStateOrderEquation
    "true if the equation is y = k*$DER.x + c of the state order of $DER.x in subst."
    input Equation eqn;
    input UnorderedMap<ComponentRef, StateOrder> subst;
    input list<Iterator> iters = {} "the surrounding for-loops";
    output Boolean b;
  algorithm
    b := match eqn
      case Equation.SCALAR_EQUATION() then isStateOrderRelation(DetectStates.stateRelation(eqn.lhs, eqn.rhs), subst, iters);
      case Equation.ARRAY_EQUATION() then isStateOrderRelation(DetectStates.stateRelation(eqn.lhs, eqn.rhs), subst, iters);
      case Equation.FOR_EQUATION() then List.all(eqn.body, function isStateOrderEquation(subst = subst, iters = eqn.iter :: iters));
      else false;
    end match;
  end isStateOrderEquation;

  function isStateOrderRelation
    input Option<tuple<ComponentRef, ComponentRef, Option<tuple<Expression, Expression>>>> relation;
    input UnorderedMap<ComponentRef, StateOrder> subst;
    input list<Iterator> iters;
    output Boolean b;
  protected
    ComponentRef der_cref, alias;
    Option<tuple<Expression, Expression>> coefficients;
  algorithm
    b := match relation
      case SOME((der_cref, alias, coefficients)) then match UnorderedMap.get(ComponentRef.stripSubscriptsAll(der_cref), subst)
        local
          StateOrder order;
        case SOME(order) then StateOrder.isEqual(order, StateOrder.STATE_ORDER(ComponentRef.stripSubscriptsAll(alias), coefficients, NONE()))
          and StateOrder.covers(order, der_cref, iters)
          and List.isEqualOnTrue(ComponentRef.subscriptsAllWithWholeFlat(der_cref), ComponentRef.subscriptsAllWithWholeFlat(alias), Subscript.isEqual);
        else false;
      end match;
      else false;
    end match;
  end isStateOrderRelation;

  function substituteStateOrders
    input output Equation eqn;
    input UnorderedMap<ComponentRef, StateOrder> subst;
  protected
    list<Iterator> iters;
  algorithm
    iters := match eqn
      case Equation.FOR_EQUATION() then {eqn.iter};
      else {};
    end match;
    eqn := Equation.map(eqn, function substituteDerivativeAlias(subst = subst, iters = iters));
  end substituteStateOrders;

  function substituteDerivativeAlias
    input output Expression exp;
    input UnorderedMap<ComponentRef, StateOrder> subst;
    input list<Iterator> iters "the surrounding for-loops";
  protected
    StateOrder order;
  algorithm
    exp := match exp
      case Expression.CREF() then match UnorderedMap.get(ComponentRef.stripSubscriptsAll(exp.cref), subst)
        case SOME(order) guard(StateOrder.covers(order, exp.cref, iters)) then StateOrder.derivative(order, exp.cref);
        else exp;
      end match;
      else exp;
    end match;
  end substituteDerivativeAlias;

  function constraintSize
    input list<Slice<EquationPointer>> constraints;
    output Integer size = sum(Slice.size(eq, function Equation.size(resize = true)) for eq in constraints);
  end constraintSize;

  function selectDummyStates
    "matches the constraints to the candidates stage by stage, the matched candidates are the dummy states"
    input VariablePointers candidate_ptrs;
    input EquationPointers constraint_ptrs;
    input list<tuple<String, BVariable.checkVar>> stages;
    input Partition.Kind kind;
    output list<Slice<VariablePointer>> dummy_states, states;
    output list<Slice<EquationPointer>> unmatched_eqns;
    output UnorderedMap<ComponentRef, UnorderedSet<Integer>> unreferenced;
  protected
    Adjacency.Matrix set_adj, full_local;
    Matching set_matching;
    UnorderedMap<ComponentRef, Integer> vo, vn, eo, en;
    list<Pointer<Variable>> current_candidates, rest_candidates;
    Option<list<Pointer<Variable>>> numeric_dummies;
    UnorderedSet<ComponentRef> dummy_set;
    BVariable.checkVar stageFunc;
    String stageStr;
    Boolean debug = false;
  algorithm
    // create full adjacency matrix and prepare data
    full_local      := Adjacency.Matrix.createFull(candidate_ptrs, constraint_ptrs, kind);
    set_adj         := Adjacency.Matrix.EMPTY(NBAdjacency.MatrixStrictness.LINEAR);
    rest_candidates := VariablePointers.toList(candidate_ptrs);
    eo              := constraint_ptrs.map;
    en              := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
    vo              := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
    vn              := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
    set_matching    := NBMatching.EMPTY_MATCHING;

    // linear constraints with constant coefficients: choose the dummy states numerically,
    // a structural matching can choose dummy states with a singular Jacobian
    numeric_dummies := numericDummySelection(constraint_ptrs, candidate_ptrs, orderCandidates(rest_candidates, stages), full_local);
    if isSome(numeric_dummies) then
      SOME(current_candidates) := numeric_dummies;
      dummy_set := UnorderedSet.fromList(list(BVariable.getVarName(var) for var in current_candidates), ComponentRef.hash, ComponentRef.isEqual);
      dummy_states := list(Slice.SLICE(var, {}) for var guard(UnorderedSet.contains(BVariable.getVarName(var), dummy_set)) in VariablePointers.toList(candidate_ptrs));
      states := list(Slice.SLICE(var, {}) for var guard(not UnorderedSet.contains(BVariable.getVarName(var), dummy_set)) in VariablePointers.toList(candidate_ptrs));
      unmatched_eqns := {};
      if Flags.isSet(Flags.DUMMY_SELECT) then
        print("[dummyselect] numeric selection of dummy states for linear constraints with constant coefficients\n");
      end if;
    else
      for stage in stages loop
        (stageStr, stageFunc) := stage;
        // split the candidates to get all currently relevant ones
        (current_candidates, rest_candidates) := List.splitOnTrue(rest_candidates, stageFunc);

        if listEmpty(current_candidates) then
          // nothing to do, no candidates for this stage or matching is already perfect
          if debug then
            print(StringUtil.headline_2("Nothing done for (" + stageStr + ") Index Reduction") + "\n");
          end if;
        else
          // prepare the current maps
          vo := UnorderedMap.merge(vo, UnorderedMap.copy(vn), sourceInfo());
          vn := UnorderedMap.subMap(candidate_ptrs.map, list(BVariable.getVarName(var) for var in current_candidates));
          // expand the adjacency matrix
          (set_adj, full_local)   := Adjacency.Matrix.expand(set_adj, full_local, vo, vn, eo, en, candidate_ptrs, constraint_ptrs, kind);
          // continue matching
          set_matching            := Matching.regular(set_matching, set_adj, false, true, false);

          if debug then
            print(Adjacency.Matrix.toString(set_adj, "(" + stageStr + ") Index Reduction"));
            print(Matching.toString(set_matching, "(" + stageStr + ") Index Reduction"));
          end if;

          if Matching.isEmpty(set_matching) and Matching.isPerfect(set_matching) then
            if debug then
              print(StringUtil.headline_2("Finished with perfect matching in stage " + stageStr + ".") + "\n");
            end if;
            break;
          end if;
        end if;
      end for;

      if not Matching.isEmpty(set_matching) and Array.any(set_matching.eqn_to_var, function intLt(i2 = 1)) then
        vn := UnorderedMap.merge(vo, UnorderedMap.copy(vn), sourceInfo());
        set_matching := matchNonlinear(set_matching, set_adj,
          Adjacency.Matrix.fullToFinal(full_local, vn, constraint_ptrs.map, constraint_ptrs, NBAdjacency.MatrixStrictness.SORTING), vn, candidate_ptrs);
      end if;

      // parse the result of the matching
      (dummy_states, states, _, unmatched_eqns) := Matching.getMatches(set_matching, Adjacency.Matrix.getMappingOpt(set_adj), candidate_ptrs, constraint_ptrs);
    end if;
    unreferenced := getUnreferencedElements(Adjacency.Matrix.fullToFinal(full_local, candidate_ptrs.map, constraint_ptrs.map, constraint_ptrs, NBAdjacency.MatrixStrictness.SORTING), candidate_ptrs);
  end selectDummyStates;

  function matchNonlinear
    "Matches the remaining constraints to candidates that occur nonlinearly, e.g. the angles of a planar loop.
    The dummy states can only be chosen statically if there is no other choice: no candidate that is left as
    state can take the place of a nonlinear one. Otherwise the linear matching is returned, the remaining
    constraints need dynamic state selection."
    input output Matching matching;
    input Adjacency.Matrix linear;
    input Adjacency.Matrix nonlinear;
    input UnorderedMap<ComponentRef, Integer> vars_map  "the candidates that can be dummy states";
    input VariablePointers candidates;
  protected
    Adjacency.IntMatrix l, m, mT;
    Adjacency.Mapping mapping;
    Matching full_matching;
    array<Boolean> visited;
    list<Integer> open = {};
    Integer var;
  algorithm
    Adjacency.FINAL(m = l) := linear;
    Adjacency.FINAL(m = m, mT = mT, mapping = mapping) := nonlinear;
    full_matching := Matching.regular(NBMatching.MATCHING(arrayCopy(matching.var_to_eqn), arrayCopy(matching.eqn_to_var)), nonlinear, false, true, false);
    visited := arrayCreate(arrayLength(full_matching.eqn_to_var), false);
    for v in 1:arrayLength(full_matching.var_to_eqn) loop
      if full_matching.var_to_eqn[v] < 1 and UnorderedMap.contains(BVariable.getVarName(VariablePointers.getVarAt(candidates, mapping.var_StA[v])), vars_map) then
        open := v :: open;
      end if;
    end for;
    while not listEmpty(open) loop
      var :: open := open;
      for eqn in Adjacency.IntMatrix.toList(mT, var) loop
        if not visited[eqn] then
          visited[eqn] := true;
          var := full_matching.eqn_to_var[eqn];
          if var > 0 then
            if not listMember(var, Adjacency.IntMatrix.toList(l, eqn)) then
              return;
            end if;
            open := var :: open;
          end if;
        end if;
      end for;
    end while;
    matching := full_matching;
  end matchNonlinear;

  function getDummyStates
    "the dummy states of the equations"
    input list<Pointer<Equation>> eqns;
    output list<Pointer<Variable>> dummies;
  protected
    UnorderedSet<ComponentRef> crefs = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    function getDummyState
      input output ComponentRef cref;
      input UnorderedSet<ComponentRef> acc;
    algorithm
      if BVariable.isDummyState(BVariable.getVarPointer(cref, sourceInfo())) then
        UnorderedSet.add(cref, acc);
      end if;
    end getDummyState;
  algorithm
    for eqn in eqns loop
      for cref in Equation.collectCrefs(Pointer.access(eqn), getDummyState) loop
        UnorderedSet.add(cref, crefs);
      end for;
    end for;
    dummies := list(BVariable.getVarPointer(cref, sourceInfo()) for cref in UnorderedSet.toList(crefs));
  end getDummyStates;

  function getConstraintsAndCandidates
    input EquationPointers equations;
    input list<Integer> marked_eqns;
    input Adjacency.Mapping mapping;
    output EquationPointers constr = EquationPointers.empty();
    output VariablePointers states = VariablePointers.empty();
    output list<Slice<EquationPointer>> sliced_constr = {};
  protected
    UnorderedSet<Integer> eqn_indices = UnorderedSet.new(Util.id, intEq);
    array<list<Integer>> eqn_slices = arrayCreate(EquationPointers.size(equations), {});
    UnorderedSet<ComponentRef> state_candidates = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    Pointer<Equation> eqn_ptr;
    Pointer<Variable> var_ptr;
    Integer start_idx;
  algorithm
    // collect all relevant constraint equations
    for eqn in marked_eqns loop
      UnorderedSet.add(mapping.eqn_StA[eqn], eqn_indices);
      // local element index, like the slices of Matching.getMatches
      (start_idx, _) := mapping.eqn_AtS[mapping.eqn_StA[eqn]];
      eqn_slices[mapping.eqn_StA[eqn]] := (eqn - start_idx) :: eqn_slices[mapping.eqn_StA[eqn]];
    end for;

    // get the constraint equation, add it to the array and add all slices of it to the slice list
    // furthermore, get all contained constrained equations
    for eqn in UnorderedSet.toList(eqn_indices) loop
      eqn_ptr := EquationPointers.getEqnAt(equations, eqn);
      constr  := EquationPointers.add(eqn_ptr, constr);
      sliced_constr := Slice.SLICE(eqn_ptr, eqn_slices[eqn]) :: sliced_constr;
      for candidate in Equation.collectCrefs(Equation.map(Pointer.access(eqn_ptr), stripNoDerivativeArguments), getStateCandidate) loop
        UnorderedSet.add(candidate, state_candidates);
      end for;
    end for;

    // add all state candidates to the array
    for candidate in UnorderedSet.toList(state_candidates) loop
      var_ptr := BVariable.getVarPointer(candidate, sourceInfo());
      states  := VariablePointers.add(var_ptr, states);
    end for;
  end getConstraintsAndCandidates;

  function addDeterminingConstraints
    "Adds the equations that determine the algebraic variables of the constraints, follows the matching like getMSSS.
    A sliced constraint equation is differentiated as a whole and its variables become dummy states as a whole."
    input output list<Integer> marked_eqns    "scalar equation indices";
    input output list<Integer> old_eqns       "the same for differentiated equations";
    input VariablePointers variables;
    input array<Boolean> excluded_eqns;
    input array<Boolean> differentiated_eqns;
    input Adjacency.Matrix adj;
    input Matching matching;
    input Adjacency.Mapping mapping;
  protected
    Adjacency.IntMatrix m;
    UnorderedSet<Integer> marked = UnorderedSet.fromList(listAppend(old_eqns, marked_eqns), Util.id, intEq);
    UnorderedSet<Integer> arr_eqns = UnorderedSet.new(Util.id, intEq);
    UnorderedSet<Integer> visited = UnorderedSet.new(Util.id, intEq);
    list<Integer> open;
    Integer arr, start, size, eqn;
  algorithm
    Adjacency.FINAL(m = m) := adj;
    open := list(mapping.eqn_StA[e] for e in UnorderedSet.toList(marked));
    while not listEmpty(open) loop
      arr :: open := open;
      if not UnorderedSet.contains(arr, arr_eqns) then
        UnorderedSet.add(arr, arr_eqns);
        (start, size) := mapping.eqn_AtS[arr];
        for row in start:start + size - 1 loop
          for var in Adjacency.IntMatrix.toList(m, row) loop
            eqn := matching.var_to_eqn[var];
            if eqn > 0 and not UnorderedSet.contains(var, visited)
              and BVariable.isContinuous(VariablePointers.getVarAt(variables, mapping.var_StA[var]), false) then
              UnorderedSet.add(var, visited);
              if UnorderedSet.contains(eqn, marked) then
                // already added
              elseif not excluded_eqns[mapping.eqn_StA[eqn]] then
                UnorderedSet.add(eqn, marked);
                marked_eqns := eqn :: marked_eqns;
                open := mapping.eqn_StA[eqn] :: open;
              elseif differentiated_eqns[mapping.eqn_StA[eqn]] then
                UnorderedSet.add(eqn, marked);
                old_eqns := eqn :: old_eqns;
                open := mapping.eqn_StA[eqn] :: open;
              end if;
            end if;
          end for;
        end for;
      end if;
    end while;
  end addDeterminingConstraints;

  function stripNoDerivativeArguments
    "removes the noDerivative arguments of a call, its derivative does not
    contain their derivatives and they are no state candidates"
    input output Expression exp;
  protected
    list<Integer> nd_inputs;
    list<Expression> args = {};
    Integer ind = 1;
  algorithm
    exp := match exp
      local
        Call call;
      case Expression.CALL(call = call as Call.TYPED_CALL()) algorithm
        nd_inputs := FunctionDerivative.noDerivativeInputs(call.fn.derivatives);
        if not listEmpty(nd_inputs) then
          for arg in call.arguments loop
            args := (if listMember(ind, nd_inputs) then Expression.EMPTY(Expression.typeOf(arg)) else arg) :: args;
            ind := ind + 1;
          end for;
          call.arguments := listReverse(args);
        end if;
      then Expression.CALL(call);
      else exp;
    end match;
  end stripNoDerivativeArguments;

  function getStateCandidate
    input output ComponentRef cref          "the cref to check";
    input UnorderedSet<ComponentRef> acc    "accumulator for relevant crefs";
  protected
    Pointer<Variable> var;
    function getStateCandidateVar
      input Pointer<Variable> var;
      input UnorderedSet<ComponentRef> acc    "accumulator for relevant crefs";
    algorithm
      if (BVariable.isContinuous(var, false) and not (BVariable.isTime(var) or BVariable.isDummyVariable(var) or BVariable.isDummyState(var) or (BVariable.isForcedState(var) and not BVariable.isStateSelect(var, StateSelect.PREFER)) )) then
        UnorderedSet.add(BVariable.getVarName(var), acc);
      end if;
    end getStateCandidateVar;
  algorithm
    var := BVariable.getVarPointer(cref, sourceInfo());
    if BVariable.isRecord(var) then
      for child in BVariable.getRecordChildrenCells(var) loop
        getStateCandidateVar(PointerWeak.upgrade(child), acc);
      end for;
    else
      getStateCandidateVar(var, acc);
    end if;
  end getStateCandidate;

  function isDefaultWithoutStateOrder
    "StateSelect.DEFAULT candidates whose derivative is not bound to a variable by an
    equation der(x) = y. States with such an explicit derivative are kept as states if
    possible: choosing other dummy states can make the constraint equations numerically
    singular for them, e.g. for x1 = x2 + c*x3 and c*x3 = x2 - x4 the dummy states x2, x3
    leave the dependent states x1 = x4."
    extends BVariable.checkVar;
    input UnorderedMap<ComponentRef, StateOrder> state_order;
  protected
    StateOrder order;
  algorithm
    b := BVariable.isStateSelect(var_ptr, StateSelect.DEFAULT) and (match UnorderedMap.get(BVariable.getVarName(var_ptr), state_order)
      case SOME(order) then isSome(order.elements);
      else true;
    end match);
  end isDefaultWithoutStateOrder;

  function orderCandidates
    "orders the candidates by the stages, the preferred dummy states first. Arrays go
    first in their stage, since they can only be a dummy state as a whole."
    input list<Pointer<Variable>> candidates;
    input list<tuple<String, BVariable.checkVar>> stages;
    output list<Pointer<Variable>> ordered;
  protected
    list<Pointer<Variable>> rest = candidates, current, arrays;
    list<list<Pointer<Variable>>> parts = {};
    BVariable.checkVar stageFunc;
  algorithm
    for stage in stages loop
      (_, stageFunc) := stage;
      (current, rest) := List.splitOnTrue(rest, stageFunc);
      (arrays, current) := List.splitOnTrue(current, BVariable.isArray);
      parts := current :: arrays :: parts;
    end for;
    ordered := List.flatten(listReverse(rest :: parts));
  end orderCandidates;

  function numericDummySelection
    "Selects the dummy states for constraint equations that are linear in the candidates
    with constant coefficients: a candidate in the given order becomes a dummy state if it
    increases the numerical rank of the coefficients of the dummy states. Returns NONE()
    if the constraints are not of this kind or have no full rank. The structural matching
    can choose dummy states with a singular Jacobian, e.g. for x1 = x2 + c*x3 and
    c*x3 = x2 - x4 the dummy states x2, x3, since the coefficients cancel.
    Coefficients can only cancel in cycles of the constraint graph. Without a cycle the
    structural matching is sufficient and NONE() is returned."
    input EquationPointers constraints;
    input VariablePointers candidates;
    input list<Pointer<Variable>> ordered "preferred dummy states first";
    input Adjacency.Matrix full;
    output Option<list<Pointer<Variable>>> dummies = NONE();
  protected
    type SparseVector = list<tuple<Integer, Real>>;
    IntMatrix m, linear;
    Mapping mapping;
    Integer n_rows, n_cols, start, size, rank = 0, old_rank, pivot, k;
    Real scale, pivot_val;
    array<Boolean> cyclic;
    array<SparseVector> rows, cols, basis_vec;
    SparseVector col;
    array<Integer> basis_piv, basis_of_row "row -> index of the basis vector with this pivot, 0 if none";
    array<Real> basis_val;
    list<Pointer<Variable>> selected = {};
    Boolean independent;
  algorithm
    (m, mapping) := match Adjacency.Matrix.fullToFinal(full, candidates.map, constraints.map, constraints, NBAdjacency.MatrixStrictness.SORTING)
      local
        Adjacency.Matrix adj;
      case adj as Adjacency.Matrix.FINAL() then (adj.m, adj.mapping);
      else (IntMatrix.new(0), Mapping.empty());
    end match;
    n_rows := IntMatrix.rows(m);
    n_cols := arrayLength(mapping.var_StA);
    if n_rows == 0 then
      return;
    end if;
    cyclic := cyclicRows(m, n_cols);
    if not Array.any(cyclic, Util.id) then
      return;
    end if;

    linear := match Adjacency.Matrix.fullToFinal(full, candidates.map, constraints.map, constraints, NBAdjacency.MatrixStrictness.LINEAR)
      local
        Adjacency.Matrix adj;
      case adj as Adjacency.Matrix.FINAL() then adj.m;
      else IntMatrix.new(n_rows);
    end match;
    for r in 1:n_rows loop
      if IntMatrix.rowLength(m, r) <> IntMatrix.rowLength(linear, r) then
        return;
      end if;
    end for;

    // coefficients of the candidates. Outside of the cycles any nonzero value will do
    rows := arrayCreate(n_rows, {});
    for r in 1:n_rows loop
      if not cyclic[r] then
        rows[r] := list((c, 1.0) for c in UnorderedSet.unique_list(IntMatrix.toList(m, r), Util.id, intEq));
      end if;
    end for;
    try
      cyclicCoefficients(cyclic, constraints, candidates, mapping, rows);
    else
      return;
    end try;
    cols := arrayCreate(n_cols, {});
    for r in n_rows:-1:1 loop
      for e in rows[r] loop
        cols[Util.tuple21(e)] := (r, Util.tuple22(e)) :: cols[Util.tuple21(e)];
      end for;
    end for;

    // greedy selection by incremental elimination
    basis_piv := arrayCreate(n_rows, 0);
    basis_val := arrayCreate(n_rows, 0.0);
    basis_vec := arrayCreate(n_rows, {});
    basis_of_row := arrayCreate(n_rows, 0);
    for var in ordered loop
      (start, size) := mapping.var_AtS[UnorderedMap.getSafe(BVariable.getVarName(var), candidates.map, sourceInfo())];
      old_rank := rank;
      independent := rank + size <= n_rows;
      for c in start:start + size - 1 loop
        if not independent then
          break;
        end if;
        col := cols[c];
        scale := List.fold(list(abs(Util.tuple22(e)) for e in col), realMax, 0.0);
        k := firstBasisIndex(col, basis_of_row);
        while k > 0 loop
          col := sparseAxpy(col, -sparseGet(col, basis_piv[k]) / basis_val[k], basis_vec[k], basis_piv[k]);
          k := firstBasisIndex(col, basis_of_row);
        end while;
        // the largest remaining entry is the pivot
        pivot := 0;
        pivot_val := 0.0;
        for e in col loop
          if abs(Util.tuple22(e)) > abs(pivot_val) then
            (pivot, pivot_val) := e;
          end if;
        end for;
        independent := pivot > 0 and abs(pivot_val) > 1e-10 * scale;
        if independent then
          rank := rank + 1;
          basis_piv[rank] := pivot;
          basis_val[rank] := pivot_val;
          basis_vec[rank] := col;
          basis_of_row[pivot] := rank;
        end if;
      end for;
      if independent then
        selected := var :: selected;
        if rank == n_rows then
          dummies := SOME(listReverse(selected));
          return;
        end if;
      else
        for i in old_rank + 1:rank loop
          basis_of_row[basis_piv[i]] := 0;
        end for;
        rank := old_rank;
      end if;
    end for;
  end numericDummySelection;

  function cyclicRows
    "true for the rows that are left after repeatedly removing rows and columns with a single entry"
    input IntMatrix m;
    input Integer n_cols;
    output array<Boolean> cyclic;
  protected
    Integer n_rows = IntMatrix.rows(m), node;
    array<list<Integer>> neighbors = arrayCreate(n_rows + n_cols, {}) "rows, then columns";
    array<Integer> degree;
    list<Integer> queue;
  algorithm
    for r in 1:n_rows loop
      neighbors[r] := list(n_rows + c for c in UnorderedSet.unique_list(IntMatrix.toList(m, r), Util.id, intEq));
      for c in neighbors[r] loop
        neighbors[c] := r :: neighbors[c];
      end for;
    end for;
    degree := listArray(list(listLength(n) for n in neighbors));
    queue := list(i for i guard(degree[i] == 1) in 1:arrayLength(degree));
    while not listEmpty(queue) loop
      node :: queue := queue;
      degree[node] := 0;
      for n in neighbors[node] loop
        if degree[n] > 0 then
          degree[n] := degree[n] - 1;
          if degree[n] == 1 then
            queue := n :: queue;
          end if;
        end if;
      end for;
    end while;
    cyclic := listArray(list(degree[r] > 0 for r in 1:n_rows));
  end cyclicRows;

  function cyclicCoefficients
    "sets the coefficients of the candidates in the cyclic rows. Fails if one is not
    constant or if an equation can not be scalarized."
    input array<Boolean> cyclic;
    input EquationPointers constraints;
    input VariablePointers candidates;
    input Mapping mapping;
    input array<list<tuple<Integer, Real>>> rows;
  protected
    Integer start, size, row, col;
    list<Integer> indices;
    list<Expression> residuals;
    Expression coeff;
    Option<Expression> opt_coeff;
    Differentiate.DifferentiationArguments args = Differentiate.DifferentiationArguments.default(NBDifferentiate.DifferentiationType.SIMPLE);
    array<Boolean> all_cols = arrayCreate(arrayLength(mapping.var_StA), true);
    Real value;
  algorithm
    for i in 1:arrayLength(mapping.eqn_AtS) loop
      (start, size) := mapping.eqn_AtS[i];
      indices := list(r - start for r guard(cyclic[r]) in start:start + size - 1);
      if not listEmpty(indices) then
        residuals := ASSC.IntegerRows.scalarRows(EquationPointers.getEqnAt(constraints, i), indices);
        true := listLength(residuals) == listLength(indices);
        for res in residuals loop
          row :: indices := indices;
          row := start + row;
          // user functions can not be differentiated here and are hardly linear
          false := Expression.contains(res, isUserFunctionCall);
          for cref in UnorderedSet.toList(Expression.extractCrefs(res)) loop
            if UnorderedMap.contains(ComponentRef.stripSubscriptsAll(cref), candidates.map) then
              col := ASSC.IntegerRows.column(cref, candidates.map, mapping, all_cols);
              true := col > 0;
              (args, opt_coeff) := Adjacency.Solvability.coefficient(res, cref, args);
              SOME(coeff) := opt_coeff;
              coeff := Adjacency.Solvability.evaluateCoefficient(coeff);
              value := match coeff
                case Expression.REAL() then coeff.value;
                case Expression.INTEGER() then intReal(coeff.value);
                else fail();
              end match;
              if value <> 0.0 then
                rows[row] := (col, value) :: rows[row];
              end if;
            end if;
          end for;
        end for;
      end if;
    end for;
  end cyclicCoefficients;

  function firstBasisIndex
    "the smallest index of a basis vector with its pivot in the column, 0 if there is none"
    input list<tuple<Integer, Real>> col;
    input array<Integer> basis_of_row;
    output Integer index = 0;
  protected
    Integer i;
  algorithm
    for e in col loop
      i := basis_of_row[Util.tuple21(e)];
      if i > 0 and (index == 0 or i < index) then
        index := i;
      end if;
    end for;
  end firstBasisIndex;

  function isUserFunctionCall
    input Expression exp;
    output Boolean b;
  algorithm
    b := match exp
      local
        Function fn;
      case Expression.CALL(call = Call.TYPED_CALL(fn = fn)) then not Function.isBuiltin(fn);
      else false;
    end match;
  end isUserFunctionCall;

  function sparseGet
    input list<tuple<Integer, Real>> v;
    input Integer index;
    output Real value = 0.0;
  algorithm
    for e in v loop
      if Util.tuple21(e) == index then
        value := Util.tuple22(e);
        return;
      elseif Util.tuple21(e) > index then
        return;
      end if;
    end for;
  end sparseGet;

  function sparseAxpy
    "v + f*w for sparse vectors sorted by index, the entry at the eliminated index is removed"
    input list<tuple<Integer, Real>> v;
    input Real f;
    input list<tuple<Integer, Real>> w;
    input Integer eliminated;
    output list<tuple<Integer, Real>> r = {};
  protected
    list<tuple<Integer, Real>> v_rest = v, w_rest = w;
    Integer i, j;
    Real x, y;
  algorithm
    while not (listEmpty(v_rest) and listEmpty(w_rest)) loop
      if listEmpty(w_rest) then
        r := listAppend(listReverse(v_rest), r);
        v_rest := {};
      elseif listEmpty(v_rest) then
        r := listAppend(listReverse(list((Util.tuple21(e), f * Util.tuple22(e)) for e in w_rest)), r);
        w_rest := {};
      else
        (i, x) := listHead(v_rest);
        (j, y) := listHead(w_rest);
        if i < j then
          r := (i, x) :: r;
          v_rest := listRest(v_rest);
        elseif j < i then
          r := (j, f * y) :: r;
          w_rest := listRest(w_rest);
        else
          if i <> eliminated and x + f * y <> 0.0 then
            r := (i, x + f * y) :: r;
          end if;
          v_rest := listRest(v_rest);
          w_rest := listRest(w_rest);
        end if;
      end if;
    end while;
    r := listReverse(r);
  end sparseAxpy;

  function candidatePriority
    "returns the priority of a variable for state selection.
    higher priority -> better chance of getting picked as a state."
    input Pointer<Variable> candidate;
    output Integer prio;
  algorithm
    prio := match Pointer.access(candidate)
      local
        VariableAttributes attributes;
      case Variable.VARIABLE(backendinfo = BackendInfo.BACKEND_INFO(attributes = attributes))
      then match VariableAttributes.getStateSelect(attributes)
        case NFBackendExtension.StateSelect.NEVER   then -200;
        case NFBackendExtension.StateSelect.AVOID   then -100;
        case NFBackendExtension.StateSelect.DEFAULT then 0;
        case NFBackendExtension.StateSelect.PREFER  then 100;
        case NFBackendExtension.StateSelect.ALWAYS  then 200;
                                                    else 0;
      end match;
      else algorithm
      then fail();
    end match;
  end candidatePriority;

  function sortCandidates
    "sorts the state candidates"
    input output list<Pointer<Variable>> candidates;
  protected
    list<tuple<Integer,Pointer<Variable>>> priorities = {};
  algorithm
    for candidate in candidates loop
      priorities := (candidatePriority(candidate), candidate) :: priorities;
    end for;
    priorities := List.sort(priorities, BackendUtil.indexTplGt);
    candidates := List.unzipSecond(priorities);
  end sortCandidates;

  function resolveSlicedDummyStates
    "unlike a sliced state candidate (resolveSlicedCandidates), a sliced dummy candidate
    is not given its own alias -- a for-loop-indexed cref can't always be statically
    resolved to one slice. Instead, once the combined state+dummy indices for a variable
    cover its full extent, the candidate is upgraded to the whole variable so the
    existing whole-variable BVariable.makeDummyState/isDummyState exclusion applies.
    If the rest of the variable occurs in no constraint equation, the candidate gets
    its own alias instead (resolveSlicedDummy), so that only the referenced elements
    get a derivative. Fails loudly if coverage is incomplete rather than wrongly
    excluding the rest of the variable from future candidacy."
    input output list<Slice<VariablePointer>> dummy_states;
    input list<Slice<VariablePointer>> states;
    input UnorderedMap<ComponentRef, UnorderedSet<Integer>> unreferenced;
    input UnorderedMap<ComponentRef, Expression> subst;
    input Pointer<Integer> aux_index;
    input Pointer<Integer> eq_index;
    output list<Pointer<Equation>> alias_eqns = {};
    output UnorderedSet<ComponentRef> aliased = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  protected
    type SliceSet = UnorderedSet<Integer>;
    UnorderedMap<ComponentRef, SliceSet> covered = UnorderedMap.new<SliceSet>(ComponentRef.hash, ComponentRef.isEqual);
    ComponentRef cref;
    SliceSet cover_set;
    Integer full_size;
    list<Slice<VariablePointer>> resolved = {};
    list<Pointer<Variable>> alias_vars;
    list<Pointer<Equation>> new_eqns;
  algorithm
    // gather, per variable, every index matched as either state or dummy in this call
    for cand in listAppend(states, dummy_states) loop
      if not listEmpty(cand.indices) then
        cref := BVariable.getVarName(Slice.getT(cand));
        if UnorderedMap.contains(cref, covered) then
          cover_set := UnorderedMap.getSafe(cref, covered, sourceInfo());
          for idx in cand.indices loop
            UnorderedSet.add(idx, cover_set);
          end for;
        else
          UnorderedMap.add(cref, UnorderedSet.fromList(cand.indices, Util.id, intEq), covered);
        end if;
      end if;
    end for;

    for dummy in dummy_states loop
      if listEmpty(dummy.indices) then
        resolved := dummy :: resolved;
      else
        cref      := BVariable.getVarName(Slice.getT(dummy));
        cover_set := UnorderedMap.getSafe(cref, covered, sourceInfo());
        full_size := BVariable.size(Slice.getT(dummy), true);
        if UnorderedSet.size(cover_set) == full_size then
          resolved := Slice.SLICE(Slice.getT(dummy), {}) :: resolved;
        elseif UnorderedMap.contains(cref, unreferenced) and
               UnorderedSet.size(cover_set) + UnorderedSet.size(UnorderedMap.getSafe(cref, unreferenced, sourceInfo())) == full_size then
          (alias_vars, new_eqns) := resolveSlicedDummy(dummy, subst, aux_index, eq_index);
          alias_eqns := listAppend(new_eqns, alias_eqns);
          UnorderedSet.add(cref, aliased);
          resolved := listAppend(list(Slice.SLICE(v, {}) for v in listReverse(alias_vars)), resolved);
        else
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the partially matched array variable "
            + ComponentRef.toString(cref) + " could not be fully accounted for during index reduction ("
            + intString(UnorderedSet.size(cover_set)) + " of " + intString(full_size)
            + " elements matched as state or dummy state) -- the remainder belongs to a different, currently unresolved part of the system.\n"
            + Slice.toString(dummy, BVariable.pointerToString, 10)});
          fail();
        end if;
      end if;
    end for;
    dummy_states := listReverse(resolved);
  end resolveSlicedDummyStates;

  function getUnreferencedElements
    "returns the local indices of the candidate elements that occur in none of the
    constraint equations, e.g. the second ports of an array of volumes whose first
    ports form the constraints. They are not part of the singular subset."
    input Adjacency.Matrix adj                "final sorting matrix of the constraints";
    input VariablePointers candidates;
    output UnorderedMap<ComponentRef, UnorderedSet<Integer>> unreferenced;
  protected
    type SliceSet = UnorderedSet<Integer>;
    Integer start, size;
    SliceSet set;
  algorithm
    unreferenced := UnorderedMap.new<SliceSet>(ComponentRef.hash, ComponentRef.isEqual);
    () := match adj
      case Adjacency.Matrix.FINAL() algorithm
        for i in 1:arrayLength(adj.mapping.var_AtS) loop
          // all elements of a state have a derivative, even if they are not referenced
          if BVariable.isState(VariablePointers.getVarAt(candidates, i)) then continue; end if;
          (start, size) := adj.mapping.var_AtS[i];
          set := UnorderedSet.new(Util.id, intEq);
          for j in start:start + size - 1 loop
            if Adjacency.IntMatrix.rowLength(adj.mT, j) == 0 then
              UnorderedSet.add(j - start, set);
            end if;
          end for;
          if not UnorderedSet.isEmpty(set) then
            UnorderedMap.add(BVariable.getVarName(VariablePointers.getVarAt(candidates, i)), set, unreferenced);
          end if;
        end for;
      then ();
      else ();
    end match;
  end getUnreferencedElements;

  function removeUnreferencedElements
    "removes the elements that occur in no constraint equation from the state candidates"
    input output list<Slice<VariablePointer>> states;
    input UnorderedMap<ComponentRef, UnorderedSet<Integer>> unreferenced;
  protected
    UnorderedSet<Integer> set;
    list<Integer> indices;
    list<Slice<VariablePointer>> result = {};
  algorithm
    for state in states loop
      set := UnorderedMap.getOrDefault(BVariable.getVarName(Slice.getT(state)), unreferenced, UnorderedSet.new(Util.id, intEq));
      if UnorderedSet.isEmpty(set) then
        result := state :: result;
      else
        indices := if listEmpty(state.indices) then List.intRange2(0, BVariable.size(Slice.getT(state), true) - 1) else state.indices;
        indices := list(i for i guard(not UnorderedSet.contains(i, set)) in indices);
        if not listEmpty(indices) then
          result := Slice.simplify(Slice.SLICE(Slice.getT(state), indices), function BVariable.size(resize = true)) :: result;
        end if;
      end if;
    end for;
    states := listReverse(result);
  end removeUnreferencedElements;

  function resolveSlicedCandidates
    "resolves sliced entries of a *state* candidate list into a whole alias variable
    (sized to the selected indices) plus a linking equation, same technique as
    NBFunctionAlias.introduceSlicedStateAlias. Whole entries pass through unchanged.
    Must run before differentiation so the substitution rules in subst apply first.
    Not used for sliced dummy candidates -- see resolveSlicedDummyStates."
    input output list<Slice<VariablePointer>> candidates;
    input UnorderedMap<ComponentRef, Expression> subst;
    input Pointer<Integer> aux_index;
    input Pointer<Integer> eq_index;
    output list<Pointer<Equation>> alias_eqns = {};
  protected
    list<Slice<VariablePointer>> resolved = {};
    list<Pointer<Variable>> alias_vars;
    list<Pointer<Equation>> new_eqns;
  algorithm
    for cand in candidates loop
      if listEmpty(cand.indices) then
        resolved := cand :: resolved;
      else
        (alias_vars, new_eqns) := resolveSlicedDummy(cand, subst, aux_index, eq_index);
        alias_eqns := listAppend(new_eqns, alias_eqns);
        resolved := listAppend(list(Slice.SLICE(v, {}) for v in listReverse(alias_vars)), resolved);
      end if;
    end for;
    candidates := listReverse(resolved);
  end resolveSlicedCandidates;

  function resolveSlicedDummy
    "materializes one sliced candidate as its own whole alias variable (see
    resolveSlicedCandidates): creates the alias, records cref substitution rules in
    subst for each selected index, and returns the linking equation. A resizable
    variable gets one alias per box of the indices instead, see resolveSlicedResizable."
    input Slice<VariablePointer> dummy;
    input UnorderedMap<ComponentRef, Expression> subst;
    input Pointer<Integer> aux_index;
    input Pointer<Integer> eq_index;
    output list<Pointer<Variable>> alias_vars;
    output list<Pointer<Equation>> alias_eqns = {};
  protected
    Pointer<Variable> alias_var;
    Variable var = Pointer.access(Slice.getT(dummy));
    ComponentRef orig_cref = BVariable.getVarName(Slice.getT(dummy));
    Type elem_ty = Type.arrayElementType(Variable.typeOf(var));
    list<Integer> sizes = list(Dimension.size(d, true) for d in Type.arrayDims(Variable.typeOf(var)));
    Integer n = listLength(dummy.indices);
    Type alias_ty;
    ComponentRef alias_cref, elem_cref, alias_elem_cref;
    list<Integer> loc;
    list<Subscript> subs;
    Integer i = 1;
    Option<list<tuple<Pointer<Variable>, Pointer<Equation>>>> resizable_alias;
  algorithm
    // one alias per box keeps the elements in for-equations, the substitution only holds for fixed sizes
    resizable_alias := if BVariable.isResizable(Slice.getT(dummy)) then resolveSlicedResizable(dummy, aux_index, eq_index, NONE())
      elseif n > 1 then resolveSlicedResizable(dummy, aux_index, eq_index, SOME(subst)) else NONE();
    if isSome(resizable_alias) then
      (alias_vars, alias_eqns) := List.unzip(Util.getOption(resizable_alias));
      return;
    end if;

    alias_ty := if n == 1 then elem_ty else Type.ARRAY(elem_ty, {Dimension.fromInteger(n)});
    (alias_var, alias_cref) := BVariable.makeAuxVar(NBVariable.DUMMY_ALIAS_STR, Pointer.access(aux_index), alias_ty, false);
    Pointer.update(aux_index, Pointer.access(aux_index) + 1);

    for idx in dummy.indices loop
      // idx is a zero-based flat index into the (possibly multi-dimensional) original
      // array; convert it back to a per-dimension, one-based subscript.
      loc  := Slice.indexToLocation(idx, sizes);
      subs := list(Subscript.INDEX(Expression.INTEGER(l + 1)) for l in loc);
      // the subscripts belong to the array of records if the variable is a member of one
      elem_cref := ComponentRef.mergeSubscripts(subs, orig_cref, true, true, true);
      alias_elem_cref := if n == 1 then alias_cref else ComponentRef.setSubscripts({Subscript.INDEX(Expression.INTEGER(i))}, alias_cref);
      UnorderedMap.add(elem_cref, Expression.fromCref(alias_elem_cref), subst);
      // scalar equations, the elements are arbitrary and the alias is not resizable
      alias_eqns := Equation.makeAssignment(Expression.fromCref(alias_elem_cref), Expression.fromCref(elem_cref), eq_index, "DUM",
        Iterator.EMPTY(), EquationAttributes.default(EquationKind.CONTINUOUS, false)) :: alias_eqns;
      i := i + 1;
    end for;
    alias_eqns := listReverse(alias_eqns);

    // the alias starts at the start values of the elements it replaces
    () := match BVariable.getStartAttribute(Slice.getT(dummy))
      local
        Expression start_exp;
        list<Expression> starts;
      case SOME(start_exp) guard(Type.isArray(Expression.typeOf(start_exp))) algorithm
        starts := list(BVariable.startElement(list(Subscript.INDEX(Expression.INTEGER(l + 1))
          for l in Slice.indexToLocation(idx, sizes)), start_exp, Variable.typeOf(var)) for idx in dummy.indices);
        if not List.any(starts, Expression.isEmpty) then
          Pointer.update(alias_var, BVariable.setStartAttribute(Pointer.access(alias_var),
            if n == 1 then listHead(starts) else Expression.makeArray(alias_ty, listArray(starts)), true));
        end if;
      then ();
      case SOME(start_exp) algorithm
        // a scalar start value applies to all elements
        Pointer.update(alias_var, BVariable.setStartAttribute(Pointer.access(alias_var),
          if n == 1 then start_exp else Expression.fillType(alias_ty, start_exp), true));
      then ();
      else ();
    end match;
    alias_vars := {alias_var};
  end resolveSlicedDummy;

  function resolveSlicedResizable
    "x[1:N-1] of a resizable x becomes the whole alias $DUM[1:N-1] with
     for i in 1:N-1 loop $DUM[i] = x[i]; end for, one alias per box of the indices.
     The indices only hold for the analysis sizes, the iterators for every size.
     NONE() if a box can not be restricted."
    input Slice<VariablePointer> slice;
    input Pointer<Integer> aux_index;
    input Pointer<Integer> eq_index;
    input Option<UnorderedMap<ComponentRef, Expression>> subst "the elements by their alias elements";
    output Option<list<tuple<Pointer<Variable>, Pointer<Equation>>>> res = NONE();
  protected
    Variable var = Pointer.access(Slice.getT(slice));
    list<Dimension> dims = Type.arrayDims(var.ty);
    list<ComponentRef> iters;
    list<Expression> ranges;
    Iterator full_iter;
    list<Option<Iterator>> o_iters;
    list<list<Integer>> parts;
    list<tuple<Pointer<Variable>, Pointer<Equation>>> aliases = {};
  algorithm
    iters := list(BackendDAE.lowerIteratorCref(ComponentRef.makeIterator(InstNode.newUniqueIterator(), Type.INTEGER())) for d in dims);
    ranges := list(Expression.RANGE(Type.ARRAY(Type.INTEGER(), {d}), Expression.INTEGER(1), NONE(), Dimension.sizeExp(d)) for d in dims);
    full_iter := Iterator.fromFrames(List.zip3(iters, ranges, list(NONE() for d in dims)));
    parts := Resizable.boxes(slice.indices, Iterator.sizes(full_iter, true));
    o_iters := list(Resizable.restrictIterator(full_iter, part) for part in parts);
    if listEmpty(o_iters) or List.any(o_iters, isNone) then
      return;
    end if;
    for tpl in List.zip(o_iters, parts) loop
      aliases := resolveSlicedBox(slice, iters, Util.getOption(Util.tuple21(tpl)), aux_index, eq_index) :: aliases;
      if isSome(subst) then
        addSlicedBoxSubst(slice, Util.tuple22(tpl), Util.tuple22(listHead(aliases)), Util.getOption(subst));
      end if;
    end for;
    res := SOME(listReverse(aliases));
  end resolveSlicedResizable;

  function addSlicedBoxSubst
    "adds the substitution rules of the elements of a box of a sliced variable by the elements
    of its alias, see resolveSlicedResizable"
    input Slice<VariablePointer> slice;
    input list<Integer> part "the flat indices of the box, in the order of its iterations";
    input Pointer<Equation> eqn "the equation of the alias";
    input UnorderedMap<ComponentRef, Expression> subst;
  protected
    Equation e = Pointer.access(eqn);
    Iterator iter = Equation.getForIterator(e);
    ComponentRef alias_cref = Expression.toCref(Util.getOption(Equation.getLHS(e)));
    ComponentRef orig_cref = BVariable.getVarName(Slice.getT(slice));
    list<Integer> sizes = list(Dimension.size(d, true) for d in Type.arrayDims(Variable.typeOf(Pointer.access(Slice.getT(slice)))));
    ComponentRef elem_cref;
    Integer k = 0;
  algorithm
    for idx in part loop
      elem_cref := ComponentRef.mergeSubscripts(list(Subscript.INDEX(Expression.INTEGER(l + 1)) for l in Slice.indexToLocation(idx, sizes)), orig_cref, true, true, true);
      UnorderedMap.add(elem_cref, Expression.fromCref(if Iterator.isEmpty(iter) then alias_cref
        else Resizable.bindCref(alias_cref, Util.getOption(Resizable.pointValues(iter, k)))), subst);
      k := k + 1;
    end for;
  end addSlicedBoxSubst;

  function resolveSlicedBox
    "the alias of one box of a sliced variable, see resolveSlicedResizable"
    input Slice<VariablePointer> slice;
    input list<ComponentRef> iters  "the iterators of the full variable";
    input Iterator iter             "restricted to the box";
    input Pointer<Integer> aux_index;
    input Pointer<Integer> eq_index;
    output tuple<Pointer<Variable>, Pointer<Equation>> alias;
  protected
    Variable var = Pointer.access(Slice.getT(slice));
    list<ComponentRef> names;
    list<Expression> ranges;
    Pointer<Variable> alias_var;
    ComponentRef alias_cref;
    list<Subscript> alias_subs = {};
    Expression start;
    Pointer<Equation> eqn;
  algorithm
    (names, ranges, _) := Iterator.getFrames(iter);
    (alias_var, alias_cref) := BVariable.makeAuxVar(NBVariable.DUMMY_ALIAS_STR, Pointer.access(aux_index),
      Type.ARRAY(Type.arrayElementType(var.ty), list(Type.nthDimension(Expression.typeOf(r), 1) for r in ranges)), false);
    Pointer.update(aux_index, Pointer.access(aux_index) + 1);

    for tpl in List.zip(names, ranges) loop
      Expression.RANGE(start = start) := Util.tuple22(tpl);
      alias_subs := Subscript.INDEX(SimplifyExp.simplify(Expression.MULTARY({Expression.fromCref(Util.tuple21(tpl)), Expression.INTEGER(1)},
        {start}, Operator.makeAdd(Type.INTEGER())))) :: alias_subs;
    end for;
    eqn := Equation.makeAssignment(
      Expression.fromCref(ComponentRef.mergeSubscripts(listReverse(alias_subs), alias_cref, true, true)),
      Expression.fromCref(ComponentRef.mergeSubscripts(list(Subscript.INDEX(Expression.fromCref(i)) for i in iters), var.name, true, true)),
      eq_index, "DUM", iter, EquationAttributes.default(EquationKind.CONTINUOUS, false));
    if not Equation.isForEquation(eqn) then
      Pointer.update(eqn, Equation.simplify(Pointer.access(eqn)));
    end if;

    () := match BVariable.getStartAttribute(Slice.getT(slice))
      case SOME(start) algorithm
        Pointer.update(alias_var, BVariable.setStartAttribute(Pointer.access(alias_var),
          Resizable.sliceAttribute(start, list(Subscript.SLICE(r) for r in ranges)), true));
      then ();
      else ();
    end match;
    alias := (alias_var, eqn);
  end resolveSlicedBox;

  function substituteSlicedDummyEqn
    "applies the sliced-dummy alias substitution rules (see resolveSlicedCandidates) to
    one constraint equation, in place, before it is differentiated."
    input Pointer<Equation> eqn_ptr;
    input UnorderedMap<ComponentRef, Expression> subst;
  protected
    Equation eqn = Pointer.access(eqn_ptr);
  algorithm
    eqn := Equation.map(eqn, function substituteSlicedDummyExp(subst = subst));
    Pointer.update(eqn_ptr, eqn);
  end substituteSlicedDummyEqn;

  function checkSlicedDummySubstitution
    "fails if a constraint equation still references a variable that was replaced by a
    sliced dummy alias. The substitution only replaces crefs with constant subscripts."
    input EquationPointers constraints;
    input UnorderedSet<ComponentRef> aliased;
  protected
    function collectAliased
      input output ComponentRef cref;
      input UnorderedSet<ComponentRef> acc;
      input UnorderedSet<ComponentRef> aliased;
    algorithm
      if UnorderedSet.contains(ComponentRef.stripSubscriptsAll(cref), aliased) then
        UnorderedSet.add(cref, acc);
      end if;
    end collectAliased;
    list<ComponentRef> remaining;
  algorithm
    if UnorderedSet.isEmpty(aliased) then
      return;
    end if;
    for constraint in EquationPointers.toList(constraints) loop
      remaining := Equation.collectCrefs(Pointer.access(constraint), function collectAliased(aliased = aliased));
      if not listEmpty(remaining) then
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the partially matched array variable "
          + ComponentRef.toString(ComponentRef.stripSubscriptsAll(listHead(remaining)))
          + " is accessed with non-constant subscripts in a constraint equation, which is not yet supported for dummy states.\n"
          + Equation.toString(Pointer.access(constraint))});
        fail();
      end if;
    end for;
  end checkSlicedDummySubstitution;

  function substituteSlicedDummyExp
    input output Expression exp;
    input UnorderedMap<ComponentRef, Expression> subst;
  algorithm
    exp := match exp
      case Expression.CREF() guard(UnorderedMap.contains(exp.cref, subst))
      then UnorderedMap.getSafe(exp.cref, subst, sourceInfo());
      else exp;
    end match;
  end substituteSlicedDummyExp;

  function resolveSlicedUnmatched
    "removes all the unmatched slices that are irrelevant"
    input list<Slice<EquationPointer>> old_unmatched;
    output list<Slice<EquationPointer>> filtered_unmatched = {};
    input UnorderedMap<ComponentRef, UnorderedSet<Integer>> slice_map;
    function resolveSlicedUnmatchedSingle
      input Slice<EquationPointer> eq;
      input output list<Slice<EquationPointer>> acc;
      input UnorderedMap<ComponentRef, UnorderedSet<Integer>> slice_map;
    protected
      UnorderedSet<Integer> relevant_indices;
    algorithm
      relevant_indices := UnorderedMap.getSafe(Equation.getEqnName(Slice.getT(eq)), slice_map, sourceInfo());
      // empty set indicates everything is relevant (just like slices without indices indicate everything)
      if UnorderedSet.isEmpty(relevant_indices) then
        // case 1.
        acc := eq :: acc;
      else
        // case 2.
        eq.indices := list(ind for ind guard(UnorderedSet.contains(ind, relevant_indices)) in eq.indices);
        // if the list is empty, none are relevant. full relevance does not have to be considered here, would have been case 1.
        if not listEmpty(eq.indices) then acc := eq :: acc; end if;
      end if;
    end resolveSlicedUnmatchedSingle;
  algorithm
    for eq in old_unmatched loop
      filtered_unmatched := resolveSlicedUnmatchedSingle(eq, filtered_unmatched, slice_map);
    end for;
  end resolveSlicedUnmatched;

  function removeSlicedDerivatives
    input output Pointer<Equation> derivative;
    input UnorderedSet<Integer> slice_set;
    input UnorderedSet<ComponentRef> dummy_slice_set;
    input Pointer<Integer> aux_index;
  protected
    Equation eqn;
  algorithm
    // only do something if the set is not empty implying full occurence
    if not UnorderedSet.isEmpty(slice_set) then
      eqn := removeSlicedDerivateEqn(Pointer.access(derivative), Iterator.EMPTY(), dummy_slice_set, aux_index);
      Pointer.update(derivative, eqn);
    end if;
  end removeSlicedDerivatives;

  function removeSlicedDerivateEqn
    input output Equation eqn;
    input Iterator iter;
    input UnorderedSet<ComponentRef> dummy_slice_set;
    input Pointer<Integer> aux_index;
  protected
    function replaceTupleLiterals
      input output Expression exp;
      input Iterator iter;
      input UnorderedSet<ComponentRef> dummy_slice_set;
      input Pointer<Integer> aux_index;
    protected
      ComponentRef aux;
    algorithm
      if Expression.isLiteral(exp) then
        aux := Call_Aux.createName(Expression.typeOf(exp), iter, aux_index, NBVariable.DERIVATIVE_STR, false);
        exp := Expression.CREF(ComponentRef.getSubscriptedType(aux), aux);
        UnorderedSet.add(aux, dummy_slice_set);
      end if;
    end replaceTupleLiterals;
  algorithm
      eqn := match eqn
        local
          Expression lhs;

        // apply to each body equation
        case Equation.FOR_EQUATION() algorithm
          eqn.body := list(removeSlicedDerivateEqn(b, eqn.iter, dummy_slice_set, aux_index) for b in eqn.body);
        then eqn;

        // replace everything that evaluated to a literal expression with wildcard outputs
        case Equation.RECORD_EQUATION(lhs = lhs as Expression.TUPLE()) algorithm
          lhs.elements := list(replaceTupleLiterals(e, iter, dummy_slice_set, aux_index) for e in lhs.elements);
          eqn.lhs := lhs;
        then eqn;

        // ToDo: more cases and fail if not doable

        else eqn;
      end match;
  end removeSlicedDerivateEqn;

  function toStringCandidatesConstraints
    input list<Slice<VariablePointer>> state_candidates;
    input list<Slice<EquationPointer>> constraint_eqns;
    output String str;
  algorithm
    str := StringUtil.headline_1("Index Reduction") + "\n"
            + StringUtil.headline_4("(" + intString(listLength(state_candidates)) + ") Sorted State Candidates")
            + Slice.lstToString(state_candidates, BVariable.pointerToString) + "\n"
            + StringUtil.headline_4("(" + intString(listLength(constraint_eqns)) + ") Constraint Equations")
            + Slice.lstToString(constraint_eqns, function Equation.pointerToString(str = "")) + "\n";
  end toStringCandidatesConstraints;

  function toStringDynamicSelect
    input list<Slice<VariablePointer>>  dummy_states;
    input list<Slice<EquationPointer>> unmatched_eqns;
    output String str;
  algorithm
    str := StringUtil.headline_2("\t  DYNAMIC STATE SELECTION\n\t(some unmatched equations)")
            + StringUtil.headline_4("(" + intString(listLength(dummy_states)) + ") Remaining State Candidates")
            + Slice.lstToString(dummy_states, BVariable.pointerToString) + "\n"
            + StringUtil.headline_4("(" + intString(listLength(unmatched_eqns)) + ") Remaining Equations")
            + Slice.lstToString(unmatched_eqns, function Equation.pointerToString(str = "")) + "\n";
  end toStringDynamicSelect;

  function toStringUnmatched
    input list<Slice<VariablePointer>> unmatched_vars;
    input list<Slice<EquationPointer>> unmatched_eqns;
    output String str;
  protected
    String s1, s2, s3, s4;
  algorithm
    if listEmpty(unmatched_vars) then
      s1 := StringUtil.headline_4("Not underdetermined.");
      s3 := "";
    else
      s1 := "Stage " + intString(listLength(unmatched_vars)) + " underdetermined.\n";
      s3 := "\n" + StringUtil.headline_4("(" + intString(listLength(unmatched_vars)) + ") Unmatched variables:")
            + Slice.lstToString(unmatched_vars, BVariable.pointerToString) + "\n";
    end if;
    if listEmpty(unmatched_eqns) then
      s2 := StringUtil.headline_4("Not overdetermined.");
      s4 := "";
    else
      s2 := "Stage " + intString(listLength(unmatched_eqns)) + " overdetermined.\n";
      s4 := "\n" + StringUtil.headline_4("(" + intString(listLength(unmatched_eqns)) + ") Unmatched equations:")
          + Slice.lstToString(unmatched_eqns, function Equation.pointerToString(str = "")) + "\n";
    end if;
    str := s1 + s2 + s3 + s4 + "\n";
  end toStringUnmatched;

  annotation(__OpenModelica_Interface="nbackend");
end NBResolveSingularities;

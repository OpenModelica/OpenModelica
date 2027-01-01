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

encapsulated package NSimJacobian
"file:        NSimJacobian.mo
 package:     NSimJacobian
 description: This file contains the functions for creating simcode jaobians and sparsity patterns.
"

public
  // NF imports
  import ComponentRef = NFComponentRef;
  import Dimension = NFDimension;
  import Expression = NFExpression;
  import NFInstNode.InstNode;
  import Subscript = NFSubscript;
  import Type = NFType;

  // Backend imports
  import Adjacency = NBAdjacency;
  import NBAdjacency.Dependency;
  import BackendDAE = NBackendDAE;
  import NBEquation.{Equation, Iterator, EquationPointer, EquationPointers, EqData};
  import BEquation = NBEquation;
  import NBVariable.{VariablePointers, VarData};
  import BVariable = NBVariable;
  import Variable = NFVariable;
  import NFPrefixes.Variability;
  import DataReconciliation = NBDataReconciliation;
  import Jacobian = NBJacobian;
  import Partition = NBPartition;
  import NFBackendExtension.VariableKind;

  // SimCode imports
  import SimCodeUtil = NSimCodeUtil;
  import SimCode = NSimCode;
  import SimGenericCall = NSimGenericCall;
  import NSimCode.Identifier;
  import SimStrongComponent = NSimStrongComponent;
  import NSimVar.{SimVar, SimVars, VarType, ConvertMemo};

  // Old SimCode imports
  import OldSimCode = SimCode;
  import OldBackendDAE = BackendDAE;

  // Util imports
  import StringUtil;
  import System;

  uniontype SparsityRow
    record SPARSITY_ROW
      ComponentRef equation_name "only for debugging";
      list<SimGenericCall.SimIterator> equation_iterators;
      list<tuple<ComponentRef, Dependency, Boolean /*true=repeated*/>> dependencies;
      list<ComponentRef> solved_crefs;
    end SPARSITY_ROW;

    function create
      input ComponentRef equation_name;
      input Iterator equation_iterator;
      input UnorderedMap<ComponentRef, Dependency> dependencies;
      input UnorderedSet<ComponentRef> repetitions;
      input list<ComponentRef> solved_crefs;
      output SparsityRow row;
    protected
      list<ComponentRef> crefs;
      list<Dependency> deps;
      list<Boolean> reps;
    algorithm
      crefs := UnorderedMap.keyList(dependencies);
      deps  := UnorderedMap.valueList(dependencies);
      reps  := list(UnorderedSet.contains(cref, repetitions) or hasVariableIndex(cref) for cref in crefs);

      // add whole subscripts for code gen purposes
      crefs := list(ComponentRef.fillSubscripts(ComponentRef.mapSubscripts(cref, wholeIfVariable, true)) for cref in crefs);

      row := SPARSITY_ROW(
        equation_name       = equation_name,
        equation_iterators  = SimGenericCall.SimIterator.fromIterator(equation_iterator),
        dependencies        = list((cref, dep, rep) threaded for cref in crefs, dep in deps, rep in reps),
        solved_crefs        = list(ComponentRef.fillSubscripts(cref) for cref in solved_crefs));
    end create;

    function hasVariableIndex
      input ComponentRef cref;
      output Boolean b = List.any(ComponentRef.subscriptsAllFlat(cref), isVariableIndex);
    end hasVariableIndex;

    function wholeIfVariable
      input output Subscript sub;
    algorithm
      if isVariableIndex(sub) then
        sub := Subscript.WHOLE();
      end if;
    end wholeIfVariable;

    function isVariableIndex
      "The pattern is evaluated once, so an index that changes during the simulation
      stands for all elements."
      input Subscript sub;
      output Boolean b = not Subscript.isWhole(sub)
        and UnorderedSet.any(Expression.extractCrefs(Subscript.toExp(sub)), isVariable);
    end isVariableIndex;

    function isVariable
      input ComponentRef cref;
      output Boolean b = not ComponentRef.isIterator(cref)
        and ComponentRef.nodeVariability(cref) > Variability.NON_STRUCTURAL_PARAMETER;
    end isVariable;

    function member
      "the row of an element of an algebraic loop that depends on itself, it marks the positions
      of its elements (see resolveLoopPairs). Whole variables keep their name."
      input Iterator iter;
      input ComponentRef cref;
      output SparsityRow row;
    algorithm
      row := SPARSITY_ROW(
        equation_name       = cref,
        equation_iterators  = SimGenericCall.SimIterator.fromIterator(iter),
        dependencies        = {(cref, Adjacency.Dependency.DEPENDENCY(arrayCreate(0, {}), {}), false)},
        solved_crefs        = {cref});
    end member;

    function convert
      input SparsityRow row;
      output OldSimCode.SparsityRow oldrow;
    algorithm
      oldrow := OldSimCode.SPARSITY_ROW(
        equation_name       = ComponentRef.toDAE(row.equation_name),
        equation_iterators  = list(SimGenericCall.SimIterator.convert(iter) for iter in row.equation_iterators),
        dependencies        = list((ComponentRef.toDAE(Util.tuple31(tpl)), Dependency.convert(Util.tuple32(tpl)), Util.tuple33(tpl)) for tpl in row.dependencies),
        solved_crefs        = list(ComponentRef.toDAE(cref) for cref in row.solved_crefs)
      );
    end convert;

    function toString
      input SparsityRow row;
      output String str;
      function dependencyString
        input tuple<ComponentRef, Dependency, Boolean> tpl;
        output String str = "(" + ComponentRef.toString(Util.tuple31(tpl)) + ", " + Dependency.toString(Util.tuple32(tpl)) + ", " + boolString(Util.tuple33(tpl)) + ")";
      end dependencyString;
    algorithm
      str := ComponentRef.toString(row.equation_name) + " ... " + List.toString(row.solved_crefs, ComponentRef.toString) + " ... " + List.toString(row.dependencies, dependencyString);
    end toString;

    function mergeDuplicateRows
      "Index reduction can occasionally produce more residual equations than
      there are physical Jacobian rows (numberOfResultVars, the runtime's
      fixed row capacity) -- e.g. static_IR.mos, where an over-determined
      algebraic subsystem yields several equivalent constraints that all end
      up tagged with the same solved_crefs. In that situation resizable
      Jacobian codegen would still assign each extra equation
      its own incrementing row index, writing past the runtime's
      numberOfResultVars-sized buffers.
      This is NOT the same as a legitimately coupled multi-row system (e.g.
      algebraicLoop.mos), where several genuinely different equations validly
      share the same solved_crefs set (one row each, all coupled to the same
      variables) with row count already matching numberOfResultVars -- such
      cases must be left untouched, hence the row-count guard below."
      input list<SparsityRow> rows_in;
      input Integer numberOfResultVars;
      output list<SparsityRow> rows_out;
    protected
      UnorderedMap<String, SparsityRow> row_map;
      list<String> order;
      String key;
      SparsityRow existing, merged;
    algorithm
      if listLength(rows_in) <= numberOfResultVars then
        rows_out := rows_in;
      else
        row_map := UnorderedMap.new<SparsityRow>(stringHashDjb2, stringEq);
        order := {};
        for row in rows_in loop
          // rows of other iterations (e.g. restricted to some of them) are no duplicates
          key := stringDelimitList(listAppend(list(ComponentRef.toString(c) for c in row.solved_crefs),
            list(SimGenericCall.SimIterator.toString(i) for i in row.equation_iterators)), ",");
          if UnorderedMap.contains(key, row_map) then
            existing := UnorderedMap.getSafe(key, row_map, sourceInfo());
            merged := existing;
            merged.dependencies := List.unionOnTrue(existing.dependencies, row.dependencies, dependencyCrefEqual);
            UnorderedMap.add(key, merged, row_map);
          else
            UnorderedMap.add(key, row, row_map);
            order := key :: order;
          end if;
        end for;
        order := listReverse(order);
        rows_out := list(UnorderedMap.getSafe(k, row_map, sourceInfo()) for k in order);
      end if;
    end mergeDuplicateRows;

    function mergeScalarRows
      "Merges rows that solve the same scalar variables. The rows of these variables
      are their absolute positions, so every equation of an algebraic loop, which
      solves all its unknowns, would add the same rows again with its dependencies.
      This multiplied the non-zeros (with duplicates) and the generated code by the
      number of loop equations. The merged row has the union of the dependencies.
      Rows with equation iterators or array solved variables keep their own rows."
      input list<SparsityRow> rows_in;
      output list<SparsityRow> rows_out = {};
    protected
      UnorderedMap<String, SparsityRow> row_map = UnorderedMap.new<SparsityRow>(stringHashDjb2, stringEq);
      type DepSet = UnorderedSet<ComponentRef>;
      UnorderedMap<String, DepSet> dep_map = UnorderedMap.new<DepSet>(stringHashDjb2, stringEq);
      UnorderedSet<ComponentRef> deps;
      String key;
      SparsityRow merged;
    algorithm
      for row in rows_in loop
        if isScalarRow(row) then
          key := stringDelimitList(list(ComponentRef.toString(c) for c in row.solved_crefs), ",");
          if UnorderedMap.contains(key, row_map) then
            merged := UnorderedMap.getSafe(key, row_map, sourceInfo());
            deps := UnorderedMap.getSafe(key, dep_map, sourceInfo());
            for dep in row.dependencies loop
              if not UnorderedSet.contains(Util.tuple31(dep), deps) then
                UnorderedSet.add(Util.tuple31(dep), deps);
                merged.dependencies := dep :: merged.dependencies;
              end if;
            end for;
            UnorderedMap.add(key, merged, row_map);
          else
            UnorderedMap.add(key, row, row_map);
            UnorderedMap.add(key, UnorderedSet.fromList(list(Util.tuple31(dep) for dep in row.dependencies), ComponentRef.hash, ComponentRef.isEqual), dep_map);
            rows_out := row :: rows_out;
          end if;
        else
          rows_out := row :: rows_out;
        end if;
      end for;
      // replace the first occurrences by the merged rows
      rows_out := listReverse(list(if isScalarRow(row) then UnorderedMap.getSafe(stringDelimitList(list(ComponentRef.toString(c) for c in row.solved_crefs), ","), row_map, sourceInfo()) else row for row in rows_out));
    end mergeScalarRows;

    function isScalarRow
      "true if the rows of the solved variables are absolute positions: no equation
      iterators and only index subscripts"
      input SparsityRow row;
      output Boolean b;
    algorithm
      b := listEmpty(row.equation_iterators) and not listEmpty(row.solved_crefs)
        and List.all(row.solved_crefs, crefHasOnlyIndexSubscripts);
    end isScalarRow;

    function crefHasOnlyIndexSubscripts
      input ComponentRef cref;
      output Boolean b = List.all(ComponentRef.subscriptsAllFlat(cref), Subscript.isIndex);
    end crefHasOnlyIndexSubscripts;

    function sortByResultVars
      "Orders the rows like the result variables. The runtime reads row i of the
      pattern as result variable i, but the rows come in equation order.
      Leaves the rows unchanged if a solved variable is not a result variable."
      input list<SparsityRow> rows_in;
      input list<SimVar> resVars;
      output list<SparsityRow> rows_out = rows_in;
    protected
      UnorderedMap<ComponentRef, Integer> first_index = UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
      ComponentRef name;
      list<tuple<Integer, Integer, SparsityRow>> keyed = {};
      Integer key, pos = 0;
    algorithm
      for sv in resVars loop
        name := ComponentRef.stripSubscriptsAll(sv.name);
        UnorderedMap.add(name, intMin(sv.index, UnorderedMap.getOrDefault(name, first_index, sv.index)), first_index);
      end for;

      for row in rows_in loop
        key := -1;
        for cref in row.solved_crefs loop
          () := match UnorderedMap.get(ComponentRef.stripSubscriptsAll(cref), first_index)
            local
              Integer idx;
            case SOME(idx) algorithm
              key := if key < 0 then idx else intMin(key, idx);
            then ();
            else ();
          end match;
        end for;
        if key < 0 then
          // the rows of the equations of algebraic loops are virtual and come last
          if not List.all(row.solved_crefs, Adjacency.Matrix.sparsityIsVirtual) then
            return;
          end if;
          key := System.intMaxLit();
        end if;
        keyed := (key, pos, row) :: keyed;
        pos := pos + 1;
      end for;

      keyed := List.sort(keyed, rowKeyGreater);
      rows_out := list(Util.tuple33(t) for t in keyed);
    end sortByResultVars;

    function rowKeyGreater
      input tuple<Integer, Integer, SparsityRow> row1;
      input tuple<Integer, Integer, SparsityRow> row2;
      output Boolean b;
    protected
      Integer key1, key2, pos1, pos2;
    algorithm
      (key1, pos1, _) := row1;
      (key2, pos2, _) := row2;
      b := key1 > key2 or (key1 == key2 and pos1 > pos2);
    end rowKeyGreater;

    function dependencyCrefEqual
      input tuple<ComponentRef, Dependency, Boolean> dep1;
      input tuple<ComponentRef, Dependency, Boolean> dep2;
      output Boolean b;
    algorithm
      b := ComponentRef.isEqual(Util.tuple31(dep1), Util.tuple31(dep2));
    end dependencyCrefEqual;
  end SparsityRow;

  uniontype Sparsity
    record SPARSITY
      list<SparsityRow> rows;
      Boolean resizable "the model has variables with resizable dimensions";
      list<list<SparsityRow>> loops "the elements of each algebraic loop, as rows of themselves";
    end SPARSITY;

    record EMPTY
    end EMPTY;

    function create
      input Adjacency.Matrix mat;
      input list<SimVar> vars;
      input Boolean resizable;
      output Sparsity sparsity;
    protected
      list<SparsityRow> rows;
    algorithm
      sparsity := match mat
        case Adjacency.SPARSITY() algorithm
          rows := SparsityRow.mergeDuplicateRows(
            list(SparsityRow.create(e, i, d, r, s) threaded for e in mat.equation_names, i in mat.equation_iterators, d in mat.dependencies, r in mat.repetitions, s in mat.solved_crefs),
            SimVars.numScalarElems(vars));
          rows := SparsityRow.mergeScalarRows(rows);
          rows := SparsityRow.sortByResultVars(rows, vars);
        then SPARSITY(rows, resizable, list(list(SparsityRow.member(Util.tuple21(m), Util.tuple22(m)) for m in l) for l in mat.loops));
        case Adjacency.EMPTY() then EMPTY();

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " can only handle sparsity or empty matrices but got:\n" + Adjacency.Matrix.toString(mat)});
        then fail();
      end match;
    end create;

    function convert
      input Sparsity sparsity;
      output OldSimCode.Sparsity oldsparsity;
    algorithm
      oldsparsity := match sparsity
        case SPARSITY() then OldSimCode.SPARSITY(list(SparsityRow.convert(row) for row in sparsity.rows), sparsity.resizable,
          list(list(SparsityRow.convert(r) for r in l) for l in sparsity.loops));
        case EMPTY() then OldSimCode.EMPTY();
      end match;
    end convert;

    function toString
      input Sparsity sparsity;
      output String str = StringUtil.headline_3("Resizable Sparsity Pattern");
    algorithm
      str := match sparsity
        case SPARSITY() then str + List.toString(sparsity.rows, SparsityRow.toString, List.Style.NEWLINE) + "\n";
        else str + " -- EMPTY -- \n";
      end match;
    end toString;
  end Sparsity;

  uniontype SimJacobian
    record SIM_JAC
      String name                                         "unique matrix name";
      Integer jacobianIndex                               "unique jacobian index";
      Integer partitionIndex                              "index of partition it belongs to";
      Integer numberOfResultVars                          "corresponds to the number of rows";
      list<SimStrongComponent.Block> columnEqns           "column equations equals in size to column vars";
      list<SimStrongComponent.Block> constantEqns         "List of constant equations independent of seed variables";
      list<SimVar> columnVars                             "all column vars, none results vars index -1, the other corresponding to rows index";
      list<SimVar> seedVars                               "corresponds to the number of columns";
      Sparsity sparsityMatrix                             "new sparsity pattern";
      list<SimGenericCall> generic_loop_calls             "Generic for-loop and array calls";
      Option<UnorderedMap<ComponentRef, SimVar>> jac_map  "hash table for cref -> simVar";
      Boolean isAdjoint                                   "indicates if this is an adjoint jacobian";
      Boolean isBidirectional                              "indicates if this jacobian is part of a bidirectional pair";
      Integer adjointJacobianIndex                         "index of the adjoint jacobian for bidirectional (-1 if not bidirectional)";
      String adjointMatrixName                              "matrix name of the adjoint jacobian for bidirectional";
    end SIM_JAC;

    function toString
      input SimJacobian simJac;
      output String str = "";
    algorithm
      str := match simJac
        case SIM_JAC() algorithm
          if isEmpty(simJac) then
            str := StringUtil.headline_2("[EMPTY] SimCode Jacobian " + simJac.name + "(idx = " + intString(simJac.jacobianIndex) + ", partition = " + intString(simJac.partitionIndex) + ")") + "\n";
          else
            str := StringUtil.headline_2("SimCode Jacobian " + simJac.name + "(idx = " + intString(simJac.jacobianIndex) + ", partition = " + intString(simJac.jacobianIndex) + ")") + "\n";
            str := str + StringUtil.headline_4("SeedVars (size = " + intString(listLength(simJac.seedVars)) + ")");
            for var in simJac.seedVars loop
              str := str + SimVar.toString(var, "  ") + "\n";
            end for;
            str := str + "\n" + StringUtil.headline_4("TmpVars (size = " + intString(listLength(simJac.columnVars)) + ")");
            for var in simJac.columnVars loop
              str := str + SimVar.toString(var, "  ") + "\n";
            end for;
            // TODO: print list of ResultVars
            str := str + "\n" + StringUtil.headline_4("ResultVars (size = " + intString(simJac.numberOfResultVars) + ")");

            // TODO: count equations properly, e.g. linear systems are falsely counted as a single equation
            str := str + "\n" + StringUtil.headline_3("Column Equations (size = " + intString(listLength(simJac.columnEqns)) + ")");
            for eq in simJac.columnEqns loop
              str := str + SimStrongComponent.Block.toString(eq, "  ");
            end for;
            if not listEmpty(simJac.constantEqns) then
              str := str + StringUtil.headline_3("Constant Equations");
              for eq in simJac.constantEqns loop
                str := str + SimStrongComponent.Block.toString(eq, "  ");
              end for;
            end if;
            str := str + "\n" + Sparsity.toString(simJac.sparsityMatrix);

            if not listEmpty(simJac.generic_loop_calls) then
              str := str + StringUtil.headline_3("Generic Calls");
              str := str + List.toString(simJac.generic_loop_calls, SimGenericCall.toString, List.Style.NEWLINE_INDENT);
            end if;
            str := str + "\n";
          end if;
        then str;
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
        then fail();
      end match;
    end toString;

    function isEmpty
      input SimJacobian simJac;
      output Boolean b;
    algorithm
      b := match simJac
        case SIM_JAC() then simJac.numberOfResultVars == 0;
        else false;
      end match;
    end isEmpty;

/*
    function fromSystems
      input list<System.System> partitions;
      output Option<SimJacobian> simJacobian;
      input output SimCode.SimCodeIndices indices;
    protected
      list<BackendDAE> jacobians = {};
    algorithm
      for partition in partitions loop
        if isSome(partition.jacobian) then
          jacobians := Util.getOption(partition.jacobian) :: jacobians;
        end if;
      end for;

      if listEmpty(jacobians) then
        simJacobian := NONE();
      else
        (simJacobian, indices) := create(Jacobian.combine(jacobians, "A"), indices);
      end if;
    end fromSystems;

    function fromSystemsSparsity
      input list<System.System> partitions;
      input output Option<SimJacobian> simJacobian;
      input UnorderedMap<ComponentRef, SimVar> sim_map;
      input output SimCode.SimCodeIndices indices;
    algorithm
      (simJacobian, indices) := match (partitions, simJacobian)
        local
          BackendDAE jacobian;

        case (_, NONE())                                      then (NONE(), indices);
        case ({System.SYSTEM(jacobian = NONE())}, _)          then (NONE(), indices);
        case ({System.SYSTEM(jacobian = SOME(jacobian))}, _)  then createSparsity(jacobian, Util.getOption(simJacobian), sim_map, indices);
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed! Partitioned partitions are not yet supported by this function."});
        then fail();

      end match;
    end fromSystemsSparsity;
*/
    function create
      input BackendDAE jacobian;
      output Option<SimJacobian> simJacobian;
      input output SimCode.SimCodeIndices indices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
    algorithm
      simJacobian := match jacobian
        local
          // dummy map for strong component creation (no alias possible here)
          UnorderedMap<ComponentRef, SimStrongComponent.Block> dummy_eqn_map = UnorderedMap.new<SimStrongComponent.Block>(ComponentRef.hash, ComponentRef.isEqual);
          SimStrongComponent.Block columnEqn;
          list<SimStrongComponent.Block> columnEqns = {};
          VarData varData;
          list<Pointer<Variable>> seed_lst, res_lst, tmp_lst;
          list<SimVar> seedVars, resVars, tmpVars;
          UnorderedMap<ComponentRef, SimVar> jac_map;
          SimJacobian jac;
          UnorderedMap<Identifier, Integer> sim_map;
          list<SimGenericCall> generic_loop_calls;
          UnorderedMap<ComponentRef, Integer> min_sub_map;
          UnorderedMap<ComponentRef, SimVar> min_sv_map;

        case BackendDAE.JACOBIAN(varData = varData as BVariable.VAR_DATA_JAC()) algorithm
          if Flags.getConfigBool(Flags.SIM_CODE_SCALARIZE) then
            seed_lst := VariablePointers.toList(VariablePointers.scalarize(varData.seedVars));
            res_lst  := VariablePointers.toList(VariablePointers.scalarize(varData.resultVars));
            // arrays stay whole, else many small loops with slices of the same arrays have all their elements each
            tmp_lst  := List.flatten(list(if isRealTmpArray(var) then {var} else VariablePointers.scalarizeList({var}) for var in VariablePointers.toList(varData.tmpVars)));
          else
            seed_lst := VariablePointers.toList(varData.seedVars);
            res_lst  := VariablePointers.toList(varData.resultVars);
            tmp_lst  := VariablePointers.toList(varData.tmpVars);
          end if;

          // the runtime reads column and row i of the ODE Jacobian as state i, also for the
          // adjoint one (seeds der(x), results x) whose pattern is mapped onto the forward one.
          // the columns of the DAE Jacobian are the states and then the algebraic variables,
          // its rows the residuals
          if jacobian.jacType == NBJacobian.JacobianType.ODE or jacobian.jacType == NBJacobian.JacobianType.DAE then
            seed_lst := sortByStateIndex(seed_lst, simcode_map);
            res_lst  := sortByStateIndex(res_lst, simcode_map);
          end if;

          // column and seed var indices always start at 0. The Jacobian has no index map
          // like the simulation variables, so the index of an array variable is the position
          // of its first element in seedVars, resultVars and tmpVars, and in the columns and
          // rows of the sparsity pattern. Also scalarized, e.g. residuals of for-equations
          seedVars := SimVar.createList(seed_lst, VarType.SIMULATION, NSimCode.EMPTY_SIM_CODE_INDICES(), true);
          resVars  := SimVar.createList(res_lst,  VarType.SIMULATION, NSimCode.EMPTY_SIM_CODE_INDICES(), true);
          tmpVars  := SimVar.createList(tmp_lst,  VarType.SIMULATION, NSimCode.EMPTY_SIM_CODE_INDICES(), true);

          jac_map := UnorderedMap.new<SimVar>(ComponentRef.hash, ComponentRef.isEqual, listLength(seedVars) + listLength(resVars) + listLength(tmpVars));
          for var in List.flatten({seedVars, resVars, tmpVars}) loop
            var.matrixName := SOME(jacobian.name);
            UnorderedMap.add(var.name, var, jac_map);
          end for;

          // For per-element seed groups that start above index [1] (partial-slice
          // NLS iter vars), add a virtual SimVar keyed on the base cref (no
          // subscripts).  Templates look up $SEED.x when they see $SEED.x[$i1]
          // with an iterator subscript; the virtual SimVar's index encodes the
          // offset so (&seedVars[index])[$i1-1] reaches the correct element.
          //
          // Two-pass: first find the MINIMUM outer subscript per base-cref group
          // (the hash-ordered seedVars traversal does not guarantee ascending
          // module order), then create virtual SimVars using that minimum seed so
          // the base index is always non-negative.
          min_sub_map := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
          min_sv_map  := UnorderedMap.new<SimVar>(ComponentRef.hash, ComponentRef.isEqual);

          for sv in seedVars loop
            if ComponentRef.hasSubscripts(sv.name) then
              () := match ComponentRef.outermostIntegerSubscript(sv.name)
                local
                  ComponentRef base_cref;
                  Integer sub_val, cur_min;
                case sub_val guard sub_val > 1
                  algorithm
                    base_cref := ComponentRef.stripSubscriptsAll(sv.name);
                    if UnorderedMap.contains(base_cref, min_sub_map) then
                      cur_min := UnorderedMap.getSafe(base_cref, min_sub_map, sourceInfo());
                      if sub_val < cur_min then
                        UnorderedMap.add(base_cref, sub_val, min_sub_map);
                        UnorderedMap.add(base_cref, sv, min_sv_map);
                      end if;
                    else
                      UnorderedMap.add(base_cref, sub_val, min_sub_map);
                      UnorderedMap.add(base_cref, sv, min_sv_map);
                    end if;
                  then ();
                else ();
              end match;
            end if;
          end for;

          for tpl in UnorderedMap.toList(min_sv_map) loop
            () := match tpl
              local
                ComponentRef base_cref;
                SimVar min_sv, virtual_sv;
                Integer cur_min;
              case (base_cref, min_sv)
                algorithm
                  cur_min := UnorderedMap.getSafe(base_cref, min_sub_map, sourceInfo());
                  if not UnorderedMap.contains(base_cref, jac_map) then
                    virtual_sv := min_sv;
                    virtual_sv.name := base_cref;
                    virtual_sv.index := min_sv.index - crefFlatOffset(min_sv.name);
                    virtual_sv.arrayCref := NONE();
                    UnorderedMap.add(base_cref, virtual_sv, jac_map);
                  end if;
                then ();
            end match;
          end for;

          addVirtualLoopVars(jacobian.sparsity, tmpVars, jac_map);

          // temporarily save the generic call map from simcode to recover it afterwards
          // we use a local map to have seperated generic call lists for each jacobian
          sim_map := indices.generic_call_map;
          indices.generic_call_map := UnorderedMap.new<Integer>(Identifier.hash, Identifier.isEqual);
          for i in arrayLength(jacobian.comps):-1:1 loop
            (columnEqn, indices, _) := SimStrongComponent.Block.fromStrongComponent(jacobian.comps[i], indices, NBPartition.Kind.JAC, jac_map, dummy_eqn_map);
            columnEqns := columnEqn :: columnEqns;
          end for;

          // extract generic loop calls and put the old generic call map back
          generic_loop_calls := list(SimGenericCall.fromIdentifier(tpl) for tpl in UnorderedMap.toList(indices.generic_call_map));
          indices.generic_call_map := sim_map;

          jac := SIM_JAC(
            name                = jacobian.name,
            jacobianIndex       = indices.jacobianIndex,
            partitionIndex      = 0,
            numberOfResultVars  = SimVars.numScalarElems(resVars),
            columnEqns          = columnEqns,
            constantEqns        = {},
            columnVars          = tmpVars,
            seedVars            = seedVars,
            sparsityMatrix      = Sparsity.create(jacobian.sparsity, if jacobian.isAdjoint then seedVars else resVars, indices.resizable),
            generic_loop_calls  = generic_loop_calls,
            jac_map             = SOME(jac_map),
            isAdjoint           = jacobian.isAdjoint,
            isBidirectional     = false,
            adjointJacobianIndex = -1,
            adjointMatrixName   = ""
          );

          indices.jacobianIndex := indices.jacobianIndex + 1;
          simJacobian := SOME(jac);
        then simJacobian;

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
        then fail();
      end match;
    end create;

    function createSimulationJacobian
      input list<Partition.Partition> partitions;
      output SimJacobian simJac;
      output SimJacobian simJacAdjoint;
      input output SimCode.SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
    protected
      list<BackendDAE> jacobians = {}, jacobiansAdjoint = {};
      BackendDAE simJacobian, simJacobianAdjoint;
      Option<SimJacobian> simJac_opt, simJacAdj_opt;
      Option<BackendDAE> jacobian, jacobianAdjoint;
    algorithm
      for partition in partitions loop
        // save jacobian if existent
        jacobian := Partition.Partition.getJacobian(partition);
        if isSome(jacobian) then
          jacobians := Util.getOption(jacobian) :: jacobians;
        end if;
        jacobianAdjoint := Partition.Partition.getJacobianAdjoint(partition);
        if isSome(jacobianAdjoint) then
          jacobiansAdjoint := Util.getOption(jacobianAdjoint) :: jacobiansAdjoint;
        end if;
      end for;

      // create empty jacobian as fallback
      // ToDo: handle simCodeIndices correctly here
      if listEmpty(jacobians) then
        (simJac, simCodeIndices) := SimJacobian.empty("A", simCodeIndices);
      else
        simJacobian := Jacobian.combine(jacobians, "A");
        (simJac_opt, simCodeIndices) := SimJacobian.create(simJacobian, simCodeIndices, simcode_map);
        if isSome(simJac_opt) then
          simJac := Util.getOption(simJac_opt);
        else
          (simJac, simCodeIndices) := SimJacobian.empty("A", simCodeIndices);
        end if;
      end if;

      // create empty adjoint jacobian as fallback
      if listEmpty(jacobiansAdjoint) then
        (simJacAdjoint, simCodeIndices) := SimJacobian.empty("ADJ", simCodeIndices);
      else
        simJacobianAdjoint := Jacobian.combine(jacobiansAdjoint, "ADJ");
        (simJacAdj_opt, simCodeIndices) := SimJacobian.create(simJacobianAdjoint, simCodeIndices, simcode_map);
        if isSome(simJacAdj_opt) then
          simJacAdjoint := Util.getOption(simJacAdj_opt);
        else
          (simJacAdjoint, simCodeIndices) := SimJacobian.empty("ADJ", simCodeIndices);
        end if;
      end if;

      // Link forward and adjoint for bidirectional mode
      if Flags.getConfigString(Flags.GENERATE_DYNAMIC_JACOBIAN) == "bidirectional" then
        simJac := match simJac
          case SIM_JAC() algorithm
            simJac.isBidirectional := true;
            simJac.adjointJacobianIndex := match simJacAdjoint case SIM_JAC() then simJacAdjoint.jacobianIndex; else -1; end match;
            simJac.adjointMatrixName   := match simJacAdjoint case SIM_JAC() then simJacAdjoint.name; else ""; end match;
          then simJac;
          else simJac;
        end match;
      end if;
    end createSimulationJacobian;

    function createOptimizationJacobian
      input list<Partition.Partition> partitions;
      output SimJacobian simJacLfg;
      output SimJacobian simJacMrf;
      output SimJacobian simJacR0;
      input output SimCode.SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
    protected
      list<BackendDAE> jacobiansLfg = {}, jacobiansMrf = {}, jacobiansR0 = {};
      BackendDAE simJacobianLfg, simJacobianMrf, simJacobianR0;
      Option<SimJacobian> simJacLfg_opt, simJacMrf_opt, simJacR0_opt;
      Option<BackendDAE> jacobianLfg, jacobianMrf, jacobianR0;
    algorithm
      for partition in partitions loop
        // collect
        jacobianLfg := Partition.Partition.getJacobianLfg(partition);
        if isSome(jacobianLfg) then
          jacobiansLfg := Util.getOption(jacobianLfg) :: jacobiansLfg;
        end if;
        jacobianMrf := Partition.Partition.getJacobianMrf(partition);
        if isSome(jacobianMrf) then
          jacobiansMrf := Util.getOption(jacobianMrf) :: jacobiansMrf;
        end if;
        jacobianR0 := Partition.Partition.getJacobianR0(partition);
        if isSome(jacobianR0) then
          jacobiansR0 := Util.getOption(jacobianR0) :: jacobiansR0;
        end if;
      end for;

      // create empty Lfg jacobian as fallback
      if listEmpty(jacobiansLfg) then
        (simJacLfg, simCodeIndices) := SimJacobian.empty("OPT_LFG", simCodeIndices);
      else
        simJacobianLfg := Jacobian.combine(jacobiansLfg, "OPT_LFG");
        (simJacLfg_opt, simCodeIndices) := SimJacobian.create(simJacobianLfg, simCodeIndices, simcode_map);
        if isSome(simJacLfg_opt) then
          simJacLfg := Util.getOption(simJacLfg_opt);
        else
          (simJacLfg, simCodeIndices) := SimJacobian.empty("OPT_LFG", simCodeIndices);
        end if;
      end if;

      // create empty Mrf jacobian as fallback
      if listEmpty(jacobiansMrf) then
        (simJacMrf, simCodeIndices) := SimJacobian.empty("OPT_MRF", simCodeIndices);
      else
        simJacobianMrf := Jacobian.combine(jacobiansMrf, "OPT_MRF");
        (simJacMrf_opt, simCodeIndices) := SimJacobian.create(simJacobianMrf, simCodeIndices, simcode_map);
        if isSome(simJacMrf_opt) then
          simJacMrf := Util.getOption(simJacMrf_opt);
        else
          (simJacMrf, simCodeIndices) := SimJacobian.empty("OPT_MRF", simCodeIndices);
        end if;
      end if;

      // create empty R0 jacobian as fallback
      if listEmpty(jacobiansR0) then
        (simJacR0, simCodeIndices) := SimJacobian.empty("OPT_R0", simCodeIndices);
      else
        simJacobianR0 := Jacobian.combine(jacobiansR0, "OPT_R0");
        (simJacR0_opt, simCodeIndices) := SimJacobian.create(simJacobianR0, simCodeIndices, simcode_map);
        if isSome(simJacR0_opt) then
          simJacR0 := Util.getOption(simJacR0_opt);
        else
          (simJacR0, simCodeIndices) := SimJacobian.empty("OPT_R0", simCodeIndices);
        end if;
      end if;
    end createOptimizationJacobian;

    function createDataReconciliationJacobian
      input Option<DataReconciliation.ReconciliationData> data_opt;
      output SimJacobian simJac;
      input output SimCode.SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
    protected
      Option<SimJacobian> simJac_opt = NONE();
    algorithm
      (simJac_opt, simCodeIndices) := match data_opt
        local
          BackendDAE jacobian;
        case SOME(DataReconciliation.RECONCILIATION_DATA(jacobian = SOME(jacobian)))
        then SimJacobian.create(jacobian, simCodeIndices, simcode_map);
        else (NONE(), simCodeIndices);
      end match;

      if isSome(simJac_opt) then
        SOME(simJac) := simJac_opt;
      else
        (simJac, simCodeIndices) := SimJacobian.empty("F", simCodeIndices);
      end if;
    end createDataReconciliationJacobian;

    function empty
      input String name = "";
      output SimJacobian emptyJac = EMPTY_SIM_JAC;
      input output SimCode.SimCodeIndices indices;
    algorithm
      emptyJac := match emptyJac
        case SIM_JAC() algorithm
          emptyJac.name := name;
          emptyJac.jacobianIndex := indices.jacobianIndex;
          indices.jacobianIndex := indices.jacobianIndex + 1;
        then emptyJac;
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
        then fail();
      end match;
    end empty;

    function getJacobianBlocks
      input SimJacobian jacobian;
      output list<SimStrongComponent.Block> blcks;
    algorithm
      blcks := match jacobian
        case SIM_JAC() then listAppend(jacobian.constantEqns, jacobian.columnEqns);
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
        then fail();
      end match;
    end getJacobianBlocks;

    function getJacobiansBlocks
      input list<SimJacobian> jacobians;
      output list<SimStrongComponent.Block> blcks = {};
    algorithm
      for jacobian in jacobians loop
        blcks := listAppend(getJacobianBlocks(jacobian), blcks);
      end for;
    end getJacobiansBlocks;

    function getJacobianHT
      input SimJacobian jacobian;
      output Option<UnorderedMap<ComponentRef, SimVar>> jac_map;
    algorithm
      jac_map := match jacobian
        case SIM_JAC() then jacobian.jac_map;
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
        then fail();
      end match;
    end getJacobianHT;

    function mapExp
      input output SimJacobian jacobian;
      input expFunc func;
      partial function expFunc
        input output Expression exp;
      end expFunc;
    algorithm
      jacobian := match jacobian
        case SIM_JAC() algorithm
          jacobian.columnEqns := list(SimStrongComponent.Block.mapShallow(blck, func) for blck in jacobian.columnEqns);
          jacobian.constantEqns := list(SimStrongComponent.Block.mapShallow(blck, func) for blck in jacobian.constantEqns);
          jacobian.generic_loop_calls := list(SimGenericCall.mapShallow(call, func) for call in jacobian.generic_loop_calls);
        then jacobian;
        else jacobian;
      end match;
    end mapExp;

    function mapGenericCalls
      input output SimJacobian jacobian;
      input callFunc func;
      partial function callFunc
        input output SimGenericCall call;
      end callFunc;
    algorithm
      jacobian := match jacobian
        case SIM_JAC() algorithm
          jacobian.generic_loop_calls := list(func(call) for call in jacobian.generic_loop_calls);
        then jacobian;
        else jacobian;
      end match;
    end mapGenericCalls;

    function convert
      input SimJacobian simJac;
      output OldSimCode.JacobianMatrix oldJac;
    protected
      OldSimCode.JacobianColumn oldJacCol;
    algorithm
      oldJac := match simJac
        local
          ConvertMemo memo;
        case SIM_JAC() algorithm
          memo := SimVar.newConvertMemo(listLength(simJac.seedVars) + listLength(simJac.columnVars));
          oldJacCol := OldSimCode.JAC_COLUMN(
            columnEqns          = list(SimStrongComponent.Block.convert(blck) for blck in simJac.columnEqns),
            columnVars          = SimVar.convertListMemo(simJac.columnVars, memo),
            numberOfResultVars  = simJac.numberOfResultVars,
            constantEqns        = list(SimStrongComponent.Block.convert(blck) for blck in simJac.constantEqns)
          );

          oldJac := OldSimCode.JAC_MATRIX(
            columns             = {oldJacCol},
            seedVars            = SimVar.convertListMemo(simJac.seedVars, memo),
            matrixName          = simJac.name,
            sparsityMatrix      = Sparsity.convert(simJac.sparsityMatrix),
            sparsity            = {},
            sparsityT           = {},
            nonlinear           = {},
            nonlinearT          = {},
            coloredCols         = {},
            coloredRows         = {},
            maxColorCols        = 0,
            jacobianIndex       = simJac.jacobianIndex,
            partitionIndex      = simJac.partitionIndex,
            generic_loop_calls  = list(SimGenericCall.convert(gc) for gc in simJac.generic_loop_calls),
            crefsHT             = Util.applyOption(simJac.jac_map, function SimCodeUtil.convertSimCodeMap(memo = memo)),
            isAdjoint           = simJac.isAdjoint,
            isBidirectional     = simJac.isBidirectional,
            adjointJacobianIndex = simJac.adjointJacobianIndex,
            adjointMatrixName   = simJac.adjointMatrixName
          );
        then oldJac;

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
        then fail();
      end match;
    end convert;
  end SimJacobian;

  constant SimJacobian EMPTY_SIM_JAC = SIM_JAC("", 0, 0, 0, {}, {}, {}, {},
    Sparsity.EMPTY(), {}, NONE(), false, false, -1, "");

  protected function collectNodeSubDimPairsOuterFirst
    "Collect (sub_val, dim_size) pairs for a single CREF node's subscripts and
     dimension list, in outer→inner (natural subscript) order. Only INTEGER
     subscripts are included; non-integer subscripts consume their dimension slot
     without emitting a pair. Always has an else case."
    input list<Subscript> subs;
    input list<Dimension> dims;
    output list<tuple<Integer, Integer>> pairs;
  algorithm
    pairs := match (subs, dims)
      local
        Subscript s;
        list<Subscript> rest_subs;
        Dimension d;
        list<Dimension> rest_dims;
        Integer v, v3;
        list<tuple<Integer, Integer>> rest_pairs;
      case ({}, _) then {};
      case ({Subscript.INDEX(index = Expression.INTEGER(v3))}, {}) then {(v3, 1)};
        // InstNode.getType(node) can come back without array dims for a seed's own
        // node (e.g. an INIT-partition per-element seed cref, whose leaf node's
        // declared type resolves to a bare scalar even though it indexes an array
        // -- see the ODE partition's equivalent cref, whose node keeps its proper
        // Real[n] type, for the same conceptual variable). When this is the node's
        // ONLY subscript, falling all the way through to `{}` (as the general
        // multi-subscript case below still does) would silently drop this
        // dimension's contribution to the flat offset entirely -- exactly the
        // "sizeCols/size mismatch" class of bug this whole file exists to avoid.
        // A dim_size of 1 is always safe here: this pair is the innermost/only
        // one from this node, so nothing multiplies by it going outward, and
        // (v3-1)*1 is exactly the correct offset contribution.
      case (_, {}) then {};
      case (s :: rest_subs, d :: rest_dims)
        algorithm
          rest_pairs := collectNodeSubDimPairsOuterFirst(rest_subs, rest_dims);
        then
          match s
            local Integer v2;
            case Subscript.INDEX(index = Expression.INTEGER(v2)) then (v2, Dimension.size(d)) :: rest_pairs;
            else rest_pairs;
          end match;
      else {};
    end match;
  end collectNodeSubDimPairsOuterFirst;

  protected function crefSubDimPairsLeafToRoot
    "Collect (integer_subscript_value, dimension_size) pairs from the innermost
     (leaf) CREF node to the outermost (root), in inner-first order globally.
     Within each node, multiple subscripts are handled in inner→outer order
     (reversed from the outer→inner subscript list so the accumulation works).
     Uses InstNode.getType(node) (the pre-subscript type) rather than cref.ty
     (the post-subscript element type) so that record-field subscripts like
     module[2] (where cref.ty = Module, not Module[10]) recover the full array
     dimension needed to compute correct flat offsets."
    input ComponentRef cref;
    output list<tuple<Integer, Integer>> pairs;
  algorithm
    pairs := match cref
      local
        list<Subscript> subs;
        Type node_ty;
        ComponentRef rest;
        list<tuple<Integer, Integer>> rest_pairs, node_pairs;
        list<Dimension> dims;
        Integer own;
      case ComponentRef.CREF(subscripts = subs, restCref = rest)
        algorithm
          rest_pairs := crefSubDimPairsLeafToRoot(rest);
          // Use the node's own declared type (before applying these subscripts)
          // so record-valued fields also expose their array dimensions.
          node_ty := InstNode.getType(ComponentRef.node(cref));
          // the type of a record field can have the dimensions of its parents lifted in front
          dims := Type.arrayDims(node_ty);
          own := listLength(dims) - listLength(ComponentRef.subscriptsAllFlat(rest));
          if own >= listLength(subs) and own < listLength(dims) then
            dims := List.lastN(dims, own);
          end if;
          // Collect this node's pairs outer-first, then reverse to get inner-first.
          // Append rest_pairs (which are from the outer/restCref direction) after.
          node_pairs := listReverse(collectNodeSubDimPairsOuterFirst(subs, dims));
        then
          listAppend(node_pairs, rest_pairs);
      else {};
    end match;
  end crefSubDimPairsLeafToRoot;

  protected function isRealTmpArray
    "The tmp variables of a numeric Jacobian are variables of the model, not of the Jacobian."
    input Pointer<Variable> var;
    output Boolean b;
  protected
    Type ty = Variable.typeOf(Pointer.access(var));
  algorithm
    b := BVariable.isPDer(var) and Type.isArray(ty) and Type.isReal(Type.arrayElementType(ty));
  end isRealTmpArray;

  protected function addVirtualLoopVars
    "The variables of algebraic loops in the sparsity pattern are the tmp variables of
    the Jacobian under their virtual name, see Adjacency.Matrix.sparsityVirtualCref.
    Scalarized variables get one entry at the position of their first element, like the
    seed variables, with the number of their elements as size."
    input Adjacency.Matrix sparsity;
    input list<SimVar> tmpVars;
    input UnorderedMap<ComponentRef, SimVar> jac_map;
  protected
    UnorderedMap<ComponentRef, SimVar> first_map;
    UnorderedMap<ComponentRef, Integer> count_map;
    ComponentRef name;
    SimVar var;
    Integer count;
  algorithm
    () := match sparsity
      case Adjacency.SPARSITY(loops = _ :: _) algorithm
        first_map := UnorderedMap.new<SimVar>(ComponentRef.hash, ComponentRef.isEqual, listLength(tmpVars));
        count_map := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual, listLength(tmpVars));
        for v in tmpVars loop
          name := if StringUtil.startsWith(ComponentRef.firstName(ComponentRef.last(v.name)), "$pDER") then ComponentRef.stripFirst(v.name) else v.name;
          name := ComponentRef.stripSubscriptsAll(name);
          UnorderedMap.add(name, UnorderedMap.getOrDefault(name, count_map, 0) + 1, count_map);
          var := UnorderedMap.getOrDefault(name, first_map, v);
          if v.index <= var.index then
            UnorderedMap.add(name, v, first_map);
          end if;
        end for;
        for c in UnorderedSet.unique_list(list(ComponentRef.stripSubscriptsAll(Util.tuple22(m)) for m in List.flatten(sparsity.loops)), ComponentRef.hash, ComponentRef.isEqual) loop
          name := ComponentRef.stripFirst(c);
          var := UnorderedMap.getSafe(name, first_map, sourceInfo());
          count := UnorderedMap.getSafe(name, count_map, sourceInfo());
          if count > 1 or ComponentRef.hasSubscripts(var.name) then
            var.index := var.index - crefFlatOffset(var.name);
            var.type_ := Type.liftArrayLeft(Type.arrayElementType(var.type_), Dimension.fromInteger(count));
          end if;
          var.name := c;
          var.arrayCref := NONE();
          var.varKind := VariableKind.JAC_TMP_VAR();
          UnorderedMap.add(c, var, jac_map);
        end for;
      then ();
      else ();
    end match;
  end addVirtualLoopVars;

  protected function sortByStateIndex
    "Orders seed or result variables like the simulation variables they belong to.
    Unchanged if one of them is not a simulation variable."
    input list<Pointer<Variable>> vars;
    input UnorderedMap<ComponentRef, SimVar> simcode_map;
    output list<Pointer<Variable>> sorted = vars;
  protected
    list<tuple<Integer, Pointer<Variable>>> keyed = {};
    Option<SimVar> osv;
    SimVar sv;
    ComponentRef name;
    Integer offset;
  algorithm
    for v in vars loop
      name := stripRootNode(BVariable.getVarName(v));
      // an element of an array that is one variable, e.g. the residual of a for-equation
      osv := if ComponentRef.hasSubscripts(name) then UnorderedMap.get(ComponentRef.stripSubscriptsAll(name), simcode_map) else NONE();
      offset := if isSome(osv) then crefFlatOffset(name) else 0;
      if isNone(osv) then
        osv := UnorderedMap.get(name, simcode_map);
      end if;
      if isNone(osv) then
        return;
      end if;
      SOME(sv) := osv;
      keyed := (sv.index + offset, v) :: keyed;
    end for;
    keyed := List.sort(keyed, indexGreater);
    sorted := list(Util.tuple22(t) for t in keyed);
  end sortByStateIndex;

  protected function indexGreater
    input tuple<Integer, Pointer<Variable>> t1;
    input tuple<Integer, Pointer<Variable>> t2;
    output Boolean b = Util.tuple21(t1) > Util.tuple21(t2);
  end indexGreater;

  protected function stripRootNode
    "$SEED_ODE_JAC.x -> x"
    input ComponentRef cref;
    output ComponentRef stripped;
  algorithm
    stripped := match cref
      case ComponentRef.CREF(restCref = ComponentRef.EMPTY()) then ComponentRef.EMPTY();
      case ComponentRef.CREF() algorithm
        cref.restCref := stripRootNode(cref.restCref);
      then cref;
      else cref;
    end match;
  end stripRootNode;

  public function crefFlatOffset
    "Compute the 0-based flat array index encoded by all integer subscripts in
     the cref chain, using row-major (C-style) layout. For example, x[2][1] in
     a 10×10 array returns (2-1)*10 + (1-1) = 10. Used to compute the virtual
     SimVar index so that (&seedVars[virtual.idx])[(i1-1)*d2+...+(iN-1)] maps
     correctly to the actual seed index for every valid subscript combination."
    input ComponentRef cref;
    output Integer offset = 0;
  protected
    list<tuple<Integer, Integer>> pairs;
    Integer inner_prod = 1, sub_val, dim_sz;
  algorithm
    // pairs is in inner-first order: process each pair with accumulated inner_prod.
    // flat = sum_i (sub[i]-1) * product_of_dims_more_inner_than_i
    pairs := crefSubDimPairsLeafToRoot(cref);
    for pair in pairs loop
      (sub_val, dim_sz) := pair;
      offset := offset + (sub_val - 1) * inner_prod;
      inner_prod := inner_prod * dim_sz;
    end for;
  end crefFlatOffset;

  annotation(__OpenModelica_Interface="nbackend");
end NSimJacobian;

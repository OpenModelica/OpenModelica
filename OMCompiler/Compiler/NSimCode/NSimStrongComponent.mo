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

encapsulated package NSimStrongComponent
"file:        NSimStrongComponent.mo
 package:     NSimStrongComponent
 description: This file contains the data types and functions for strong
              components in simulation code phase.
"

protected
  // OF imports
  import AbsynUtil;
  import BackendExtension = NFBackendExtension;
  import DAE;

  // NF imports
  import ComponentRef = NFComponentRef;
  import ConvertDAE = NFConvertDAE;
  import Expression = NFExpression;
  import NFFunction.Function;
  import Binding = NFBinding;
  import InstNode = NFInstNode.InstNode;
  import Operator = NFOperator;
  import Scalarize = NFScalarize;
  import Statement = NFStatement;
  import Subscript = NFSubscript;
  import Type = NFType;
  import Dimension = NFDimension;
  import Variable = NFVariable;

  // old backend imports
  import OldBackendDAE = BackendDAE;

  // Backend imports
  import AliasInfo = NBStrongComponent.AliasInfo;
  import BackendDAE = NBackendDAE;
  import BEquation = NBEquation;
  import NBEquation.{Equation, EquationAttributes, EquationKind, EquationPointer, EquationPointers, WhenEquationBody, WhenStatement, IfEquationBody, Iterator, SlicingStatus};
  import Solve = NBSolve;
  import StrongComponent = NBStrongComponent;
  import Partition = NBPartition;
  import Partitioning = NBPartitioning;
  import Resizable = NBResizable;
  import NBPartitioning.{BClock, ClockedInfo};
  import Tearing = NBTearing;
  import BVariable = NBVariable;
  import NBVariable.VariablePointers;

  // Old SimCode imports
  import OldSimCode = SimCode;

  // SimCode imports
  import SimCode = NSimCode;
  import NSimCode.{Identifier, SimCodeIndices};
  import NSimGenericCall;
  import NSimGenericCall.SimIterator;
  import NSimJacobian;
  import NSimJacobian.SimJacobian;
  import SimPartition = NSimPartition;
  import NSimVar.{SimVar, SimVars, VarType};

  // Util imports
  import Error;
  import Slice = NBSlice;
  import StringUtil;

public
  uniontype Block
    "A single blck from BLT transformation."

    record RESIDUAL
      "Single residual equation of the form
      0 = exp"
      Integer index;
      Integer res_index;
      Expression exp;
      DAE.ElementSource source;
      EquationAttributes attr;
    end RESIDUAL;

    record ARRAY_RESIDUAL
      "Single residual array equation of the form
      0 = exp. Structurally equal to RESIDUAL, but the destinction is important
      for code generation."
      Integer index;
      Integer res_index;
      Expression exp;
      DAE.ElementSource source;
      EquationAttributes attr;
    end ARRAY_RESIDUAL;

    record FOR_RESIDUAL
      "for-loop residual equation of the form
      for {i in 1:n, j in 1:m, ...} loop
        0 = exp;
      end for;"
      Integer index;
      Integer res_index;
      list<SimIterator> iterators;
      Expression exp;
      DAE.ElementSource source;
      EquationAttributes attr;
    end FOR_RESIDUAL;

    record GENERIC_RESIDUAL
      "a generic residual calling a for loop body function with an index list."
      Integer index;
      Integer res_index;
      list<Integer> scal_indices;
      list<SimIterator> iterators;
      Expression exp;
      DAE.ElementSource source;
      EquationAttributes attr;
    end GENERIC_RESIDUAL;

    record SIMPLE_ASSIGN
      "Simple assignment or solved inner equation of (casual) tearing set
      (Dynamic Tearing) with constraints on the solvability
      lhs := rhs"
      Integer index;
      ComponentRef lhs "left hand side of equation";
      Expression rhs;
      DAE.ElementSource source;
      // ToDo: this needs to be added for tearing later on
      //Option<BackendDAE.Constraints> constraints;
      EquationAttributes attr;
    end SIMPLE_ASSIGN;

    record ARRAY_ASSIGN
      "Array assignment where the left hand side can be an array constructor.
      {a, b, ...} := rhs"
      Integer index;
      Expression lhs;
      Expression rhs;
      DAE.ElementSource source;
      EquationAttributes attr;
    end ARRAY_ASSIGN;

    record RESIZABLE_ASSIGN
      "a resizable assignment calling a for loop body function."
      Integer index;
      Integer call_index;
      list<SimIterator> iters;
      DAE.ElementSource source;
      EquationAttributes attr;
    end RESIZABLE_ASSIGN;

    record GENERIC_ASSIGN
      "a generic assignment calling a for loop body function with an index list."
      Integer index;
      Integer call_index;
      list<Integer> scal_indices;
      DAE.ElementSource source;
      EquationAttributes attr;
    end GENERIC_ASSIGN;

    record ENTWINED_ASSIGN
      "entwined generic assignments calling for loop body functions with an index list and a call order.
      with a direction the call order is one period k and each call gets the iterator value
      direction * k + offset, see StrongComponent.PeriodicOrder."
      Integer index;
      list<Integer> call_order;
      list<Block> single_calls;
      Integer direction           "0 for a fixed call order";
      list<Integer> offsets;
      list<Integer> start_shifts  "per single call: its first iteration is the start of its range plus this";
      list<Integer> stop_shifts   "per single call: its last iteration is the stop of its range minus this";
      list<Integer> scalar_calls  "single calls of scalar slices in call order, see StrongComponent.ScalarAnchor";
      list<Integer> scalar_entries;
      list<Integer> scalar_positions;
      list<Boolean> scalar_after;
      DAE.ElementSource source;
      EquationAttributes attr;
    end ENTWINED_ASSIGN;

    record ALIAS
      "Simple alias assignment pointing to the alias equation.
      - alias of will be -1 at the point of creation and computed afterwards"
      Integer index;
      AliasInfo aliasInfo     "backend alias info";
      Integer aliasOf         "final alias index";
      Boolean isDiscrete;
    end ALIAS;

    record ALGORITHM
      "An algorithm section."
      // ToDo: do we need to keep inputs/outputs here?
      Integer index;
      list<Statement> stmts;
      EquationAttributes attr;
    end ALGORITHM;

    record INVERSE_ALGORITHM
      "An algorithm section that had to be inverted."
      Integer index;
      list<Statement> stmts;
      list<ComponentRef> knownOutputs "this is a subset of output crefs of the original algorithm, which are already known";
      Boolean insideNonLinearSystem;
      EquationAttributes attr;
    end INVERSE_ALGORITHM;

    record IF
      "An if section."
      Integer index;
      list<tuple<Expression, list<Block>>> branches;
      DAE.ElementSource source;
      EquationAttributes attr;
    end IF;

    record WHEN
      "A when section."
      Integer index;
      Boolean initialCall "true, if top-level branch with initial()";
      list<ComponentRef> conditions;
      list<WhenStatement> when_stmts;
      Option<Block> else_when;
      DAE.ElementSource source;
      EquationAttributes attr;
    end WHEN;

    record LINEAR
      "Linear algebraic loop."
      LinearSystem system;
      Option<LinearSystem> alternativeTearing;
    end LINEAR;

    record NONLINEAR
      "Nonlinear algebraic loop."
      NonlinearSystem system;
      Option<NonlinearSystem> alternativeTearing;
    end NONLINEAR;

    record HYBRID
      "Hybrid system containing both continuous and discrete equations."
      Integer index;
      Block continuous;
      list<SimVar> discreteVars;
      list<Block> discreteEqs;
      Integer indexHybridSystem;
    end HYBRID;

    function toString
      // ToDo: Update alias string to print actual name. Update structure?
      input Block blck;
      input output String str = "";
    algorithm
      str := match blck
        case RESIDUAL()           then str + "(" + intString(blck.index) + ") 0 = " + Expression.toString(blck.exp) + "\n";
        case ARRAY_RESIDUAL()     then str + "(" + intString(blck.index) + ") 0 = " + Expression.toString(blck.exp) + "\n";
        case FOR_RESIDUAL()       then str + "(" + intString(blck.index) + ") For-Loop-Residual:\n" + str + "for " + List.toString(blck.iterators, forTplStr) + " loop\n" + str + "  0 = " + Expression.toString(blck.exp) + ";\n" + str + "end for;\n";
        case GENERIC_RESIDUAL()   then str + "(" + intString(blck.index) + ") Generic For-Loop-Residual:\n" + str + List.toStringCustom(blck.scal_indices, intString, "slice", "{", ", ", "}", true, 10) + "\n" + str + "for " + List.toString(blck.iterators, forTplStr) + " loop\n" + str + "  0 = " + Expression.toString(blck.exp) + ";\n" + str + "end for;\n";
        case SIMPLE_ASSIGN()      then str + "(" + intString(blck.index) + ") " + ComponentRef.toString(blck.lhs) + " := " + Expression.toString(blck.rhs) + "\n";
        case ARRAY_ASSIGN()       then str + "(" + intString(blck.index) + ") " + Expression.toString(blck.lhs) + " := " + Expression.toString(blck.rhs) + "\n";
        case RESIZABLE_ASSIGN()   then str + "(" + intString(blck.index) + ") " + "resizable call [index  " + intString(blck.call_index) + "]\n";
        case GENERIC_ASSIGN()     then str + "(" + intString(blck.index) + ") " + "single generic call [index  " + intString(blck.call_index) + "] " + List.toStringCustom(inList = blck.scal_indices, inPrintFunc = intString, maxLength = 10) + "\n";
        case ENTWINED_ASSIGN()    then str + List.toStringCustom(blck.single_calls, function toString(str=""), "### entwined call (" + intString(blck.index) + ") ###", "\n    ", "    ", "");
        case ALIAS()              then str + "(" + intString(blck.index) + ") Alias of " + intString(blck.aliasOf) + "\n";
        case ALGORITHM()          then str + "(" + intString(blck.index) + ") Algorithm\n" + Statement.toStringList(blck.stmts, str);
        case INVERSE_ALGORITHM()  then str + "(" + intString(blck.index) + ") Inverse Algorithm\n" + Statement.toStringList(blck.stmts, str) + "\n";
        case IF()                 then str + "(" + intString(blck.index) + ") " + List.toStringCustom(blck.branches, function ifTplStr(str = str), "", str, str + "else ", str + "end if;\n");
        case WHEN()               then str + "(" + intString(blck.index) + ") " + whenString(blck.conditions, blck.when_stmts, blck.else_when, str);
        case LINEAR()             then str + "(" + intString(blck.system.index) + ") " + LinearSystem.toString(blck.system, str);
        case NONLINEAR()          then str + "(" + intString(blck.system.index) + ") " + NonlinearSystem.toString(blck.system, str);
        case HYBRID()             then str + "(" + intString(blck.index) + ") Hybrid\n"; // ToDo!
                                  else getInstanceName() + " failed.\n";
      end match;
    end toString;

    function forTplStr
      input SimIterator iter;
      output String str = SimIterator.toString(iter);
    end forTplStr;

    function ifTplStr
      input tuple<Expression, list<Block>> tpl;
      input output String str;
    protected
      Expression condition;
      list<Block> blcks;
    algorithm
      (condition, blcks) := tpl;
      str := "if " + Expression.toString(condition) + " then\n  "
         + List.toString(blcks, function toString(str = str + "  "), List.Style.NEWLINE);
    end ifTplStr;

    function getIndex
      input Block blck;
      output Integer index;
    algorithm
      index := match blck
        case RESIDUAL()           then blck.index;
        case ARRAY_RESIDUAL()     then blck.index;
        case FOR_RESIDUAL()       then blck.index;
        case SIMPLE_ASSIGN()      then blck.index;
        case ARRAY_ASSIGN()       then blck.index;
        case RESIZABLE_ASSIGN()   then blck.index;
        case GENERIC_ASSIGN()     then blck.index;
        case ENTWINED_ASSIGN()    then blck.index;
        case ALIAS()              then blck.index;
        case ALGORITHM()          then blck.index;
        case INVERSE_ALGORITHM()  then blck.index;
        case IF()                 then blck.index;
        case WHEN()               then blck.index;
        case LINEAR()             then blck.system.index;
        case NONLINEAR()          then blck.system.index;
        case HYBRID()             then blck.index;
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + toString(blck)});
        then fail();
      end match;
    end getIndex;

    function isDiscrete
      input Block blck;
      output Boolean b;
    algorithm
      b := match blck
        local
          EquationAttributes attr;
        case RESIDUAL(attr = attr)          then attr.kind == EquationKind.DISCRETE;
        case ARRAY_RESIDUAL(attr = attr)    then attr.kind == EquationKind.DISCRETE;
        case FOR_RESIDUAL(attr = attr)      then attr.kind == EquationKind.DISCRETE;
        case SIMPLE_ASSIGN(attr = attr)     then attr.kind == EquationKind.DISCRETE;
        case ARRAY_ASSIGN(attr = attr)      then attr.kind == EquationKind.DISCRETE;
        case RESIZABLE_ASSIGN(attr = attr)  then attr.kind == EquationKind.DISCRETE;
        case GENERIC_ASSIGN(attr = attr)    then attr.kind == EquationKind.DISCRETE;
        case ENTWINED_ASSIGN(attr = attr)   then attr.kind == EquationKind.DISCRETE;
        case ALIAS()                        then blck.isDiscrete;
        case ALGORITHM(attr = attr)         then attr.kind == EquationKind.DISCRETE;
        case INVERSE_ALGORITHM(attr = attr) then attr.kind == EquationKind.DISCRETE;
        case IF(attr = attr)                then attr.kind == EquationKind.DISCRETE;
        case WHEN(attr = attr)              then attr.kind == EquationKind.DISCRETE; // should hopefully always be true
        else false;
      end match;
    end isDiscrete;

    function filterWhen
      input list<Block> blcks;
      input output list<Block> out_blcks;
      input output list<Block> new_blcks;
      input output SimCodeIndices indices;
      input UnorderedSet<Integer> zc_indices "a new block is in it if the block it replaces is";
    protected
      Block blck, new_blck;
      list<Block> rest;
      list<Statement> stmts;
    algorithm
      (out_blcks, new_blcks, indices) := match blcks
        case WHEN() :: rest then filterWhen(rest, out_blcks, new_blcks, indices, zc_indices);
        case (blck as ALGORITHM()) :: rest algorithm
          stmts := Statement.filterDiscrete(blck.stmts);
          if listEmpty(stmts) then
            // filtered everything out, skip entire block
            (out_blcks, new_blcks, indices) := filterWhen(rest, out_blcks, new_blcks, indices, zc_indices);
          elseif List.compareLength(stmts, blck.stmts) <> 0 then
            // filtered part of it out, create new block
            new_blck := ALGORITHM(indices.equationIndex, stmts, blck.attr);
            if UnorderedSet.contains(blck.index, zc_indices) then
              UnorderedSet.add(indices.equationIndex, zc_indices);
            end if;
            indices.equationIndex := indices.equationIndex + 1;
            (out_blcks, new_blcks, indices) := filterWhen(rest, new_blck :: out_blcks, new_blck :: new_blcks, indices, zc_indices);
            //UnorderedMap.add(Equation.getEqnName(Pointer.create(eqn)), blck, equation_map);
          else
            // filtered nothing out, keep block as it is
            (out_blcks, new_blcks, indices) := filterWhen(rest, blck :: out_blcks, new_blcks, indices, zc_indices);
          end if;
        then (out_blcks, new_blcks, indices);
        case blck :: rest then filterWhen(rest, blck :: out_blcks, new_blcks, indices, zc_indices);
        else (out_blcks, new_blcks, indices);
      end match;
    end filterWhen;

    function mapShallow
      "applies func to the top level expressions of the block, including
      inner blocks and jacobians of algebraic loops"
      input output Block blck;
      input expFunc func;
      partial function expFunc
        input output Expression exp;
      end expFunc;
    algorithm
      blck := match blck
        case RESIDUAL() algorithm
          blck.exp := func(blck.exp);
        then blck;

        case ARRAY_RESIDUAL() algorithm
          blck.exp := func(blck.exp);
        then blck;

        case FOR_RESIDUAL() algorithm
          blck.exp := func(blck.exp);
        then blck;

        case GENERIC_RESIDUAL() algorithm
          blck.exp := func(blck.exp);
        then blck;

        case SIMPLE_ASSIGN() algorithm
          blck.rhs := func(blck.rhs);
        then blck;

        case ARRAY_ASSIGN() algorithm
          blck.rhs := func(blck.rhs);
        then blck;

        case ENTWINED_ASSIGN() algorithm
          blck.single_calls := list(mapShallow(b, func) for b in blck.single_calls);
        then blck;

        case ALGORITHM() algorithm
          blck.stmts := list(Statement.mapExp(stmt, func) for stmt in blck.stmts);
        then blck;

        case INVERSE_ALGORITHM() algorithm
          blck.stmts := list(Statement.mapExp(stmt, func) for stmt in blck.stmts);
        then blck;

        case IF() algorithm
          blck.branches := list((func(Util.tuple21(br)), list(mapShallow(b, func) for b in Util.tuple22(br))) for br in blck.branches);
        then blck;

        case WHEN() algorithm
          blck.when_stmts := list(WhenStatement.map(stmt, func, NONE(), Expression.fakeMap) for stmt in blck.when_stmts);
          blck.else_when := Util.applyOption(blck.else_when, function mapShallow(func = func));
        then blck;

        case LINEAR() algorithm
          blck.system := LinearSystem.mapShallow(blck.system, func);
          blck.alternativeTearing := Util.applyOption(blck.alternativeTearing, function LinearSystem.mapShallow(func = func));
        then blck;

        case NONLINEAR() algorithm
          blck.system := NonlinearSystem.mapShallow(blck.system, func);
          blck.alternativeTearing := Util.applyOption(blck.alternativeTearing, function NonlinearSystem.mapShallow(func = func));
        then blck;

        case HYBRID() algorithm
          blck.continuous := mapShallow(blck.continuous, func);
          blck.discreteEqs := list(mapShallow(b, func) for b in blck.discreteEqs);
        then blck;

        else blck;
      end match;
    end mapShallow;

    function listToString
      input list<Block> blcks;
      input output String str = "";
      input String header = "";
    protected
      String indent = str;
    algorithm
      str := if header <> "" then StringUtil.headline_3(header) else "";
      for blck in blcks loop
        str := str + Block.toString(blck, indent);
      end for;
    end listToString;

    function createBlocks
      input list<Partition.Partition> partitions;
      output list<list<Block>> blcks = {};
      input output list<Block> all_blcks;
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      list<Block> tmp;
    algorithm
      for partition in partitions loop
        (tmp, simCodeIndices) := fromPartition(partition, simCodeIndices, simcode_map, equation_map);
        blcks := tmp :: blcks;
        all_blcks := listAppend(tmp, all_blcks);
      end for;
      blcks := listReverse(blcks);
    end createBlocks;

    function createDiscreteBlocks
      input list<Partition.Partition> partitions;
      input UnorderedSet<ComponentRef> event_crefs "Partitioning.eventCrefs";
      input output list<list<Block>> blcks;
      input output list<Block> all_blcks;
      input output list<Block> event_dependencies;
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      list<Block> tmp, new_blcks;
      array<Block> blck_arr;
      array<Boolean> needed;
      UnorderedSet<Integer> zc_indices;
    algorithm
      for partition in partitions loop
        (tmp, simCodeIndices) := fromPartition(partition, simCodeIndices, simcode_map, equation_map);
        // add all
        all_blcks := listAppend(tmp, all_blcks);
        // the blocks the zero crossings depend on, fromPartition makes one per component
        needed := Partitioning.neededComponents(Util.getOption(partition.strongComponents), function Partitioning.isEventSeed(event_crefs = event_crefs));
        blck_arr := listArray(tmp);
        zc_indices := UnorderedSet.fromList(list(getIndex(blck_arr[i]) for i guard(needed[i]) in 1:arrayLength(needed)), Util.id, intEq);
        // filter all when equations and add to blcks (ode or algebraic)
        (tmp, new_blcks, simCodeIndices) := filterWhen(listReverse(tmp), {}, {}, simCodeIndices, zc_indices);
        all_blcks := listAppend(new_blcks, all_blcks);
        blcks := tmp :: blcks;
        // the continuous blocks the zero crossings depend on
        tmp := list(blck for blck guard(not isDiscrete(blck) and UnorderedSet.contains(getIndex(blck), zc_indices)) in tmp);
        event_dependencies := listAppend(tmp, event_dependencies);
      end for;
      blcks := listReverse(blcks);
    end createDiscreteBlocks;

    function createInitialBlocks
      input list<Partition.Partition> partitions;
      output list<Block> blcks;
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      list<Block> tmp;
      list<list<Block>> tmp_lst = {};
    algorithm
      for partition in listReverse(partitions) loop
        (tmp, simCodeIndices) := fromPartition(partition, simCodeIndices, simcode_map, equation_map);
        tmp_lst := tmp :: tmp_lst;
      end for;
      blcks := List.flatten(listReverse(tmp_lst));
    end createInitialBlocks;

    function createParameterBlocks
      "creates the blocks of the explicitly solved primary parameter bindings, in evaluation order"
      input list<StrongComponent> comps;
      output list<Block> blcks = {};
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      Block tmp;
      Integer index;
    algorithm
      for comp in comps loop
        (tmp, simCodeIndices, index) := fromStrongComponent(comp, simCodeIndices, NBPartition.Kind.INI, simcode_map, equation_map);
        blcks := tmp :: blcks;
      end for;
      blcks := listReverse(blcks);
    end createParameterBlocks;

    function createAttributeBlocks
      "Creates the assignments of min, max and nominal attributes that are not
      literals and therefore not part of the init XML, e.g. `Real x(min = p)`.
      The attributes are evaluated in updateBoundVariableAttributes. An array
      variable with scalarized elements gets one block for all elements: the
      left side is its first element and the right side an array.
      The indices are consecutive per attribute in the order of the info file:
      nominal, min, max."
      input list<VariablePointers> vars;
      output list<Block> min_blcks = {};
      output list<Block> max_blcks = {};
      output list<Block> nominal_blcks = {};
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input list<StrongComponent> params "primary parameters, solved before the attributes";
    protected
      list<Variable> sim_vars = {};
      Variable var;
      UnorderedSet<ComponentRef> bound = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    algorithm
      // a component of a for-equation has no variable, its equation has them
      for comp in params loop
        for v in Equation.getLHSVars(Pointer.access(StrongComponent.toSolvedEquation(comp))) loop
          UnorderedSet.add(BVariable.getVarName(Slice.getT(v)), bound);
        end for;
      end for;
      for var_ptrs in vars loop
        for var_ptr in VariablePointers.toList(var_ptrs) loop
          var := Pointer.access(var_ptr);
          if UnorderedMap.contains(var.name, simcode_map) or
            (Type.isArray(var.ty) and UnorderedMap.contains(ComponentRef.firstScalar(var.name), simcode_map)) then
            sim_vars := var :: sim_vars;
          end if;
        end for;
      end for;
      sim_vars := listReverse(sim_vars);
      for var in sim_vars loop
        (nominal_blcks, simCodeIndices) := createAttributeBlock(var, BackendExtension.VariableAttributes.getNominal(var.backendinfo.attributes), nominal_blcks, simCodeIndices, bound, simcode_map);
      end for;
      for var in sim_vars loop
        (min_blcks, simCodeIndices) := createAttributeBlock(var, BackendExtension.VariableAttributes.getMin(var.backendinfo.attributes), min_blcks, simCodeIndices, bound, simcode_map);
      end for;
      for var in sim_vars loop
        (max_blcks, simCodeIndices) := createAttributeBlock(var, BackendExtension.VariableAttributes.getMax(var.backendinfo.attributes), max_blcks, simCodeIndices, bound, simcode_map);
      end for;
      min_blcks := listReverse(min_blcks);
      max_blcks := listReverse(max_blcks);
      nominal_blcks := listReverse(nominal_blcks);
    end createAttributeBlocks;

    function createAttributeBlock
      input Variable var;
      input Option<Expression> attribute;
      input output list<Block> blcks;
      input output SimCodeIndices simCodeIndices;
      input UnorderedSet<ComponentRef> bound;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
    algorithm
      _ := match attribute
        local
          Expression exp;
          ComponentRef name;
        // attributes depending on parameters of the initialization are unknown at this point
        case SOME(exp) guard not Expression.isLiteralXML(exp) and not Expression.contains(exp, function isUnknownBeforeInit(bound = bound)) algorithm
          if Type.isArray(var.ty) and not UnorderedMap.contains(var.name, simcode_map) then
            // the elements have consecutive indices, the code generators loop over them
            name := ComponentRef.firstScalar(var.name);
            if not Type.isArray(Expression.typeOf(exp)) then
              exp := Expression.fillType(var.ty, exp);
            end if;
          else
            name := var.name;
          end if;
          blcks := SIMPLE_ASSIGN(simCodeIndices.equationIndex, name, exp, DAE.emptyElementSource,
            EquationAttributes.default(EquationKind.CONTINUOUS, false)) :: blcks;
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then ();
        else ();
      end match;
    end createAttributeBlock;

    function isUnknownBeforeInit
      "true for variables whose value is not known before the initialization"
      input Expression exp;
      input UnorderedSet<ComponentRef> bound;
      output Boolean b;
    protected
      Pointer<Variable> var_ptr;
      Variable var;
      Option<Expression> value;
    algorithm
      b := match exp
        case Expression.CREF() guard InstNode.isVar(ComponentRef.node(exp.cref)) algorithm
          var_ptr := BVariable.getVarPointer(exp.cref, sourceInfo());
          if BVariable.isConst(var_ptr) or BVariable.isIterator(var_ptr) or UnorderedSet.contains(BVariable.getVarName(var_ptr), bound) then
            b := false;
          elseif BVariable.isParamOrConst(var_ptr) then
            var := Pointer.access(var_ptr);
            value := Binding.getExpOpt(var.binding);
            if isNone(value) then
              value := BackendExtension.VariableAttributes.getStartAttribute(var.backendinfo.attributes);
            end if;
            b := not Util.applyOptionOrDefault(value, Expression.isLiteralXML, false);
          else
            b := true;
          end if;
        then b;
        else false;
      end match;
    end isUnknownBeforeInit;

    function createDAEModeBlocks
      input list<Partition.Partition> partitions;
      output list<list<Block>> blcks = {};
      output list<SimVar> vars = {};
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      Pointer<SimCodeIndices> indices_ptr;
      Pointer<list<SimVar>> vars_ptr = Pointer.create({});
      list<Block> tmp;
    algorithm
      for partition in listReverse(partitions) loop
        indices_ptr := Pointer.create(simCodeIndices);
        //VariablePointers.map(partition.unknowns, function SimVar.traverseCreate(acc = vars_ptr, indices_ptr = indices_ptr, varType = VarType.RESIDUAL));
        Partition.Partition.mapStrongComponents(partition, function SimVar.createFromResidualComponent(acc = vars_ptr, indices_ptr = indices_ptr, varType = VarType.RESIDUAL));
        (tmp, simCodeIndices) := fromPartition(partition, Pointer.access(indices_ptr), simcode_map, equation_map);
        blcks := tmp :: blcks;
      end for;
      vars := listReverse(Pointer.access(vars_ptr));
    end createDAEModeBlocks;

    function createClockedBlocks
      input list<Partition.Partition> partitions;
      output list<SimPartition> baseParts;
      output list<Block> eventClocks;
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
      input ClockedInfo info;
    protected
      // type for for double map. base clock -> {sub_clock -> partition}
      type SimPartitions = list<SimPartition>;
      UnorderedMap<BClock, SimPartitions> clock_collector = UnorderedMap.new<SimPartitions>(BClock.hash, BClock.isEqual);
      // set to collect the dependencies of a block
      list<Block> blcks;
      list<SimVar> vars;
      BClock clock, subClock, baseClock;
      Boolean holdEvents;
      Option<BClock> baseClock_opt;
      SimPartition subPart;
    algorithm
      // initialize all base clocks
      for c in UnorderedMap.valueList(info.baseClocks) loop
        UnorderedMap.add(c, {}, clock_collector);
      end for;

      // create all sub partition blocks and find the base partitions
      for partition in listReverse(sortClocked(partitions)) loop
        // create the partition and get all clock dependencies
        (blcks, simCodeIndices)             := fromPartition(partition, simCodeIndices, simcode_map, equation_map);
        vars                                := SimVars.getPartitionVars(partition, simcode_map);
        (clock, baseClock_opt, holdEvents)  := Partition.Partition.getClocks(partition);
        if isSome(baseClock_opt) then
          // it is a sub clock
          SOME(baseClock) := baseClock_opt;
          subClock        := clock;
        else
          // it is a base clock, use the default sub clock
          baseClock       := clock;
          subClock        := NBPartitioning.DEFAULT_SUB_CLOCK;
        end if;

        // create and add sub partition
        subPart := SimPartition.createSubPartition(subClock, blcks, vars, holdEvents);
        UnorderedMap.add(baseClock, subPart :: UnorderedMap.getSafe(baseClock, clock_collector, sourceInfo()), clock_collector);
      end for;

      // create base partitions
      (baseParts, eventClocks, simCodeIndices) := SimPartition.createBasePartitions(clock_collector, simCodeIndices);
    end createClockedBlocks;

    function sortClocked
      "brings the clocked partitions in the execution order: a sub-clock comes after the
      sub-clocks whose variables it uses, because they can tick at the same time"
      input output list<Partition.Partition> partitions;
    protected
      array<Partition.Partition> parts = listArray(partitions);
      Integer n = arrayLength(parts);
      UnorderedMap<ComponentRef, Integer> owner = UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
      array<list<Integer>> dependencies = arrayCreate(n, {});
      array<Boolean> visited = arrayCreate(n, false);
      UnorderedSet<Integer> used;
      list<Integer> order = {};
    algorithm
      for i in 1:n loop
        for var in VariablePointers.toList(parts[i].unknowns) loop
          UnorderedMap.add(ComponentRef.stripSubscriptsAll(BVariable.getVarName(var)), i, owner);
        end for;
      end for;
      for i in 1:n loop
        used := UnorderedSet.new(Util.id, intEq);
        EquationPointers.mapExp(parts[i].equations, function collectOwners(owner = owner, used = used));
        dependencies[i] := List.sort(UnorderedSet.toList(used), intGt);
      end for;
      for i in 1:n loop
        order := visitClocked(i, dependencies, visited, order);
      end for;
      partitions := list(parts[i] for i in listReverse(order));
    end sortClocked;

    function visitClocked
      input Integer i;
      input array<list<Integer>> dependencies;
      input array<Boolean> visited;
      input output list<Integer> order;
    algorithm
      if not visited[i] then
        visited[i] := true;
        for j in dependencies[i] loop
          order := visitClocked(j, dependencies, visited, order);
        end for;
        order := i :: order;
      end if;
    end visitClocked;

    function collectOwners
      input output Expression exp;
      input UnorderedMap<ComponentRef, Integer> owner;
      input UnorderedSet<Integer> used;
    protected
      Integer i;
    algorithm
      () := match exp
        case Expression.CREF() algorithm
          i := UnorderedMap.getOrDefault(ComponentRef.stripSubscriptsAll(exp.cref), owner, 0);
          if i > 0 then
            UnorderedSet.add(i, used);
          end if;
        then ();
        else ();
      end match;
    end collectOwners;

    function createNoReturnBlocks
      input EquationPointers equations;
      output list<Block> blcks = {};
      input output SimCodeIndices simCodeIndices;
      input Partition.Kind kind;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      Equation eqn;
      Block tmp;
    algorithm
      for i in 1:ExpandableArray.getLastUsedIndex(equations.eqArr) loop
        if ExpandableArray.occupied(i, equations.eqArr) then
          eqn := Pointer.access(ExpandableArray.get(i, equations.eqArr));
          (tmp, simCodeIndices) := match eqn
            local
              ComponentRef cref;

            case Equation.SCALAR_EQUATION(lhs = Expression.CREF(cref = cref))
            then createEquation(NBVariable.getVar(cref, sourceInfo()), eqn, NBSolve.Status.EXPLICIT, simCodeIndices, kind, simcode_map, equation_map);

            case Equation.ARRAY_EQUATION(lhs = Expression.CREF(cref = cref))
            then createEquation(NBVariable.getVar(cref, sourceInfo()), eqn, NBSolve.Status.EXPLICIT, simCodeIndices, kind, simcode_map, equation_map);

            case Equation.RECORD_EQUATION(lhs = Expression.CREF(cref = cref))
            then createEquation(NBVariable.getVar(cref, sourceInfo()), eqn, NBSolve.Status.EXPLICIT, simCodeIndices, kind, simcode_map, equation_map);

            case Equation.WHEN_EQUATION()
            then createEquation(NBVariable.DUMMY_VARIABLE, eqn, NBSolve.Status.EXPLICIT, simCodeIndices, kind, simcode_map, equation_map);

            case Equation.ALGORITHM()
            then createAlgorithm(eqn, simCodeIndices, equation_map);

            case Equation.FOR_EQUATION()
            then createAlgorithm(eqn, simCodeIndices, equation_map);

            /* ToDo: other equations ... */

            else algorithm
              Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + Equation.toString(eqn)});
            then fail();
          end match;

          blcks := tmp :: blcks;
          // list reverse necessary? they are unordered anyway
        end if;
      end for;
    end createNoReturnBlocks;

    function fromPartition
      input Partition.Partition partition;
      output list<Block> blcks;
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
    algorithm
      blcks := match partition.strongComponents
        local
          array<StrongComponent> comps;
          Partition.Kind kind;
          Block tmp;
          list<Block> result = {};
          Integer index, alias_index;

        case SOME(comps) algorithm
          kind := Partition.Partition.getKind(partition);
          for i in 1:arrayLength(comps) loop
            (tmp, simCodeIndices, index) := fromStrongComponent(comps[i], simCodeIndices, kind, simcode_map, equation_map);
            // add it to the alias map. correctly map the alias index if itself is an alias
            alias_index := match comps[i]
              local
                StrongComponent.AliasInfo aliasInfo;
              case StrongComponent.ALIAS(aliasInfo = aliasInfo) then UnorderedMap.getOrDefault(aliasInfo, simCodeIndices.alias_map, -1);
              else index;
            end match;
            UnorderedMap.add(AliasInfo.ALIAS_INFO(kind, partition.index, i), alias_index, simCodeIndices.alias_map);
            result := tmp :: result;
          end for;
        then listReverse(result);

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + Partition.Partition.toString(partition)});
        then fail();
      end match;
    end fromPartition;

    function blockSource
      "The DAE.ElementSource of a block, for block kinds that track one."
      input Block blck;
      output DAE.ElementSource source;
    algorithm
      source := match blck
        case RESIDUAL()         then blck.source;
        case ARRAY_RESIDUAL()   then blck.source;
        case FOR_RESIDUAL()     then blck.source;
        case GENERIC_RESIDUAL() then blck.source;
        case SIMPLE_ASSIGN()    then blck.source;
        case ARRAY_ASSIGN()     then blck.source;
        case RESIZABLE_ASSIGN() then blck.source;
        case GENERIC_ASSIGN()   then blck.source;
        case ENTWINED_ASSIGN()  then blck.source;
        case IF()               then blck.source;
        case WHEN()             then blck.source;
        else DAE.emptyElementSource;
      end match;
    end blockSource;

    function isNumericJacobian
      input BackendDAE jac;
      output Boolean b;
    algorithm
      b := match jac
        case BackendDAE.JACOBIAN() then arrayEmpty(jac.comps);
        else false;
      end match;
    end isNumericJacobian;

    function hasRuntimeSize
      "a resizable dimension whose size depends on the resizable parameters,
      unlike e.g. the range N:N (same as SimCodeCodegenUtil.isSymbolicArrayVar)"
      input Dimension dim;
      output Boolean b = Dimension.isResizable(dim) and not Expression.isInteger(Dimension.sizeExp(dim));
    end hasRuntimeSize;

    function solvesConstant
      "true if the strong component solves a constant variable"
      input StrongComponent comp;
      output Boolean b;
    algorithm
      b := match comp
        case StrongComponent.SINGLE_COMPONENT() then BVariable.isConst(comp.var);
        case StrongComponent.SLICED_COMPONENT() then BVariable.isConst(Slice.getT(comp.var));
        case StrongComponent.RESIZABLE_COMPONENT() then BVariable.isConst(Slice.getT(comp.var));
        case StrongComponent.GENERIC_COMPONENT() then BVariable.isConst(Slice.getT(comp.var));
        else false;
      end match;
    end solvesConstant;

    function fromStrongComponent
      input StrongComponent comp;
      output Block blck;
      input output SimCodeIndices simCodeIndices;
      output Integer index;
      input Partition.Kind kind;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
      input Boolean entwined = false "a slice of an entwined component, which needs its index list";
    algorithm
      (blck, index) := match comp
        local
          Tearing strict;
          NonlinearSystem system;
          LinearSystem linSystem;
          list<Block> eqns = {};
          list<ComponentRef> crefs = {};
          list<SimVar> linVars = {};
          Integer sysIndex;
          Boolean allLinVarsFound;
          Integer resizable_size "the static size of whole resizable iteration arrays beyond 1 each";
          Option<SimVar> osimvar;
          SimVar scalar_simvar;
          Block tmp;
          Variable var;
          Option<SimJacobian> jacobian;
          BackendDAE.BackendDAE coefficientJacobian;
          EquationPointer eqn_ptr;
          Equation eqn;
          SlicingStatus status;
          ComponentRef var_cref;
          Integer aliasOf, generic_call_index, residual_index = 0;
          Block single_call;
          list<Block> single_calls = {};
          list<Integer> call_order = {}, offsets = {}, start_shifts = {}, stop_shifts = {};
          list<Integer> scalar_calls = {}, scalar_entries = {}, scalar_positions = {};
          list<Boolean> scalar_after = {};
          Integer direction = 0;
          list<tuple<Integer, Integer>> period = {}, bounds = {};
          list<StrongComponent.ScalarAnchor> scalars = {};
          Identifier ident;
          list<SimIterator> iters;

        // constants are known, an equation that solves one (e.g. a constant record field
        // in the initial system) has nothing to compute
        case _ guard(solvesConstant(comp)) algorithm
          tmp := ALGORITHM(simCodeIndices.equationIndex, {Statement.ASSERT(Expression.BOOLEAN(true), Expression.STRING(""),
            NFBuiltin.ASSERTIONLEVEL_ERROR, DAE.emptyElementSource)}, EquationAttributes.default(EquationKind.CONTINUOUS, false));
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then (tmp, getIndex(tmp));

        case StrongComponent.SINGLE_COMPONENT() algorithm
          (tmp, simCodeIndices) := createEquation(Pointer.access(comp.var), Pointer.access(comp.eqn), comp.status, simCodeIndices, kind, simcode_map, equation_map);
        then (tmp, getIndex(tmp));

        case StrongComponent.MULTI_COMPONENT() algorithm
          (tmp, simCodeIndices) := createEquation(NBVariable.DUMMY_VARIABLE, Pointer.access(Slice.getT(comp.eqn)), comp.status, simCodeIndices, kind, simcode_map, equation_map);
        then (tmp, getIndex(tmp));

        case StrongComponent.SLICED_COMPONENT() guard(Equation.isForEquation(Slice.getT(comp.eqn))) algorithm
          (tmp, simCodeIndices) := createAlgorithm(Pointer.access(Slice.getT(comp.eqn)), simCodeIndices, equation_map);
        then (tmp, getIndex(tmp));

        case StrongComponent.SLICED_COMPONENT() algorithm
          // just a regular equation solved for a sliced variable
          // use cref instead of var because it has subscripts!
          eqn := Pointer.access(Slice.getT(comp.eqn));
          (tmp, simCodeIndices) := createEquation(Variable.fromCref(comp.var_cref), eqn, comp.status, simCodeIndices, kind, simcode_map, equation_map);
        then (tmp, getIndex(tmp));

        case StrongComponent.RESIZABLE_COMPONENT() guard(Equation.isForEquation(Slice.getT(comp.eqn))) algorithm
          // create a resizable equation
          eqn_ptr := Slice.getT(comp.eqn);
          eqn     := Pointer.access(eqn_ptr);
          ident   := Identifier.IDENTIFIER(eqn_ptr, comp.var_cref, true);
          iters   := SimIterator.fromIterator(Equation.getForIterator(eqn));
          generic_call_index := UnorderedMap.tryAdd(ident, UnorderedMap.size(simCodeIndices.generic_call_map), simCodeIndices.generic_call_map);
          tmp     := RESIZABLE_ASSIGN(simCodeIndices.equationIndex, generic_call_index, iters, Equation.getSource(eqn), Equation.getAttributes(eqn));
          UnorderedMap.add(Equation.getEqnName(eqn_ptr), tmp, equation_map);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then (tmp, getIndex(tmp));

        // a slice of a for-equation over a resizable range that contains every
        // iteration (at the analysis sizes; the call computes the whole body of an
        // iteration) is the whole loop for every size
        case StrongComponent.GENERIC_COMPONENT() guard not entwined and coversAllResizableIterations(comp.eqn) algorithm
          eqn_ptr := Slice.getT(comp.eqn);
          eqn     := Pointer.access(eqn_ptr);
          ident   := Identifier.IDENTIFIER(eqn_ptr, comp.var_cref, true);
          iters   := SimIterator.fromIterator(Equation.getForIterator(eqn));
          generic_call_index := UnorderedMap.tryAdd(ident, UnorderedMap.size(simCodeIndices.generic_call_map), simCodeIndices.generic_call_map);
          tmp     := RESIZABLE_ASSIGN(simCodeIndices.equationIndex, generic_call_index, iters, Equation.getSource(eqn), Equation.getAttributes(eqn));
          UnorderedMap.add(Equation.getEqnName(eqn_ptr), tmp, equation_map);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then (tmp, getIndex(tmp));

        // a slice of a for-equation over a resizable range that is a box of
        // iterations is the loop over symbolic sub-ranges for every size
        case StrongComponent.GENERIC_COMPONENT() guard not entwined and isSome(restrictedResizableIterator(comp.eqn)) algorithm
          eqn_ptr := Slice.getT(comp.eqn);
          eqn     := Pointer.access(eqn_ptr);
          ident   := Identifier.IDENTIFIER(eqn_ptr, comp.var_cref, true);
          iters   := SimIterator.fromIterator(Util.getOption(restrictedResizableIterator(comp.eqn)));
          generic_call_index := UnorderedMap.tryAdd(ident, UnorderedMap.size(simCodeIndices.generic_call_map), simCodeIndices.generic_call_map);
          tmp     := RESIZABLE_ASSIGN(simCodeIndices.equationIndex, generic_call_index, iters, Equation.getSource(eqn), Equation.getAttributes(eqn));
          UnorderedMap.add(Equation.getEqnName(eqn_ptr), tmp, equation_map);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then (tmp, getIndex(tmp));

        case StrongComponent.GENERIC_COMPONENT() algorithm
          // create a generic index list call of a for-loop equation
          eqn_ptr := Slice.getT(comp.eqn);
          eqn     := Pointer.access(eqn_ptr);
          ident   := Identifier.IDENTIFIER(eqn_ptr, comp.var_cref, false);
          generic_call_index := UnorderedMap.tryAdd(ident, UnorderedMap.size(simCodeIndices.generic_call_map), simCodeIndices.generic_call_map);
          tmp     := GENERIC_ASSIGN(simCodeIndices.equationIndex, generic_call_index, comp.eqn.indices, Equation.getSource(eqn), Equation.getAttributes(eqn));
          UnorderedMap.add(Equation.getEqnName(eqn_ptr), tmp, equation_map);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then (tmp, getIndex(tmp));

        case StrongComponent.ENTWINED_COMPONENT() algorithm
          // create index list calls for entwined equations (position-based dispatch)
          if isSome(comp.periodic_order) then
            SOME(StrongComponent.PERIODIC_ORDER(direction = direction, period = period, bounds = bounds, scalars = scalars)) := comp.periodic_order;
            scalar_calls := list(sc.slice for sc in scalars);
          end if;
          for slice in comp.entwined_slices loop
            if isSome(comp.periodic_order) and not List.isMemberOnTrue(listLength(single_calls), scalar_calls, intEq) then
              // every for-equation slice is called with the values of the iterator of its equation
              (single_call, simCodeIndices) := resizableEntwinedCall(slice, simCodeIndices, equation_map);
            else
              (single_call, simCodeIndices, _) := fromStrongComponent(slice, simCodeIndices, kind, simcode_map, equation_map, entwined = true);
            end if;
            single_calls := single_call :: single_calls;
          end for;
          single_calls := listReverse(single_calls);
          if isSome(comp.periodic_order) then
            call_order := list(Util.tuple21(c) for c in period);
            offsets := list(Util.tuple22(c) for c in period);
            start_shifts := list(Util.tuple21(c) for c in bounds);
            stop_shifts := list(Util.tuple22(c) for c in bounds);
            scalar_entries := list(sc.entry for sc in scalars);
            scalar_positions := list(sc.position for sc in scalars);
            scalar_after := list(sc.after for sc in scalars);
          else
            call_order := comp.call_order;
          end if;
          // todo: eq attributes and source
          tmp := ENTWINED_ASSIGN(simCodeIndices.equationIndex, call_order, single_calls, direction, offsets, start_shifts, stop_shifts, scalar_calls, scalar_entries, scalar_positions, scalar_after, DAE.emptyElementSource, EquationAttributes.default(EquationKind.CONTINUOUS, false));
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then (tmp, getIndex(tmp));

        case StrongComponent.ALGEBRAIC_LOOP(strict = strict) algorithm
          for i in 1:arrayLength(strict.innerEquations) loop
            (tmp, simCodeIndices, _) := fromStrongComponent(strict.innerEquations[i], simCodeIndices, kind, simcode_map, equation_map);
            eqns := tmp :: eqns;
          end for;
          for slice in strict.residual_eqns loop
            // kabdelhak: we need to actually slice here -> generic slices are needed for residuals
            (tmp, simCodeIndices, residual_index) := createResidual(slice, simCodeIndices, residual_index, equation_map);
            eqns := tmp :: eqns;
          end for;
          allLinVarsFound := true;
          resizable_size := 0;
          for slice in strict.iteration_vars loop
            var := Pointer.access(Slice.getT(slice));
            if listEmpty(slice.indices) and Type.isArray(var.ty) and
               List.any(Type.arrayDims(var.ty), hasRuntimeSize) then
              // a whole resizable array: its elements are only known at runtime,
              // the system is sized at runtime
              crefs := var.name :: crefs;
              osimvar := UnorderedMap.get(var.name, simcode_map);
              if isSome(osimvar) and kind <> NBPartition.Kind.JAC then
                linVars := Util.getOption(osimvar) :: linVars;
              else
                allLinVarsFound := false;
              end if;
              resizable_size := resizable_size + BVariable.size(Slice.getT(slice), true) - 1;
            elseif Type.isArray(var.ty) then
              // the slice indices refer to the resized sizes of resizable dimensions
              for scal_var in Scalarize.scalarizeBackendVariable(var, slice.indices, resize = true) loop
                crefs := scal_var.name :: crefs;
                osimvar := UnorderedMap.get(scal_var.name, simcode_map);
                if isNone(osimvar) and kind == NBPartition.Kind.JAC then
                  scalar_simvar := UnorderedMap.getSafe(ComponentRef.stripSubscriptsAll(scal_var.name), simcode_map, sourceInfo());
                  scalar_simvar.name := scal_var.name;
                  scalar_simvar.type_ := scal_var.ty;
                  scalar_simvar.index := scalar_simvar.index + NSimJacobian.crefFlatOffset(scal_var.name);
                  scalar_simvar.arrayCref := NONE();
                  scalar_simvar.numArrayElement := {};
                  osimvar := SOME(scalar_simvar);
                end if;
                if isSome(osimvar) then
                  linVars := Util.getOption(osimvar) :: linVars;
                else
                  allLinVarsFound := false;
                end if;
              end for;
            else
              crefs := var.name :: crefs;
              osimvar := UnorderedMap.get(var.name, simcode_map);
              if isSome(osimvar) then
                linVars := Util.getOption(osimvar) :: linVars;
              else
                allLinVarsFound := false;
              end if;
            end if;
          end for;

          // a jacobian without equations is the numeric fallback, the runtime differentiates numerically
          if isSome(strict.jac) and not isNumericJacobian(Util.getOption(strict.jac)) and (kind == NBPartition.Kind.JAC or Flags.isSet(Flags.NLS_ANALYTIC_JACOBIAN)) then
            coefficientJacobian := Util.getOption(strict.jac);
            if kind == NBPartition.Kind.JAC then
              coefficientJacobian := match coefficientJacobian
                case BackendDAE.JACOBIAN() algorithm
                  coefficientJacobian.name := coefficientJacobian.name + "_" + intString(simCodeIndices.jacobianIndex);
                then coefficientJacobian;
              end match;
            end if;
            (jacobian, simCodeIndices) := SimJacobian.create(coefficientJacobian, simCodeIndices, simcode_map);
          else
            jacobian := NONE();
          end if;

          if kind == NBPartition.Kind.JAC and not (comp.linear and isSome(jacobian) and allLinVarsFound) then
            // loops inside a Jac column should always be linear
            Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " could not create a linear system in a Jacobian column:\n" + StrongComponent.toString(comp)});
            fail();
          end if;

          if comp.linear and isSome(jacobian) and allLinVarsFound and (kind == NBPartition.Kind.JAC or (not comp.homotopy and not comp.mixed)) then
            // Linear torn systems with an analytic Jacobian get solved directly (A*x=b)
            // instead of via Newton (#16458). Homotopy and mixed (discrete-coupled,
            // e.g. ideal-diode switching networks) systems fall back below -- a one-shot direct solve has
            // no damping across the discrete state, and coarser NBackend tearing than OB's
            // for these networks makes that chatter across event iterations instead of
            // settling (see newInst-newBackend library-testing regressions after #16463).
            linSystem := LINEAR_SYSTEM(
              index         = simCodeIndices.equationIndex,
              mixed         = comp.mixed,
              torn          = true,
              vars          = listReverse(linVars),
              beqs          = {},
              simJac        = {},
              residual      = listReverse(eqns),
              jacobian      = jacobian,
              sources       = list(blockSource(b) for b in listReverse(eqns)),
              indexSystem   = simCodeIndices.linearSystemIndex,
              size          = listLength(crefs) + resizable_size,
              partOfJac     = kind == NBPartition.Kind.JAC
            );
            simCodeIndices.linearSystemIndex := simCodeIndices.linearSystemIndex + 1;
            simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
            tmp := LINEAR(linSystem, NONE());
            sysIndex := linSystem.index;
          else
            system := NONLINEAR_SYSTEM(
              index         = simCodeIndices.equationIndex,
              blcks         = listReverse(eqns),
              crefs         = listReverse(crefs),
              indexSystem   = simCodeIndices.nonlinearSystemIndex,
              size          = listLength(crefs) + resizable_size,
              jacobian      = Pointer.create(jacobian),
              homotopy      = comp.homotopy,
              mixed         = comp.mixed,
              torn          = true
            );
            simCodeIndices.nonlinearSystemIndex := simCodeIndices.nonlinearSystemIndex + 1;
            simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
            tmp := NONLINEAR(system, NONE());
            sysIndex := system.index;
          end if;
        then (tmp, sysIndex);

        case StrongComponent.ALIAS() algorithm
          aliasOf := UnorderedMap.getOrDefault(comp.aliasInfo, simCodeIndices.alias_map, -1);
          tmp := ALIAS(simCodeIndices.equationIndex, comp.aliasInfo, aliasOf,
            StrongComponent.isDiscrete(comp) and not StrongComponent.isAlgebraicLoop(comp.original));
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then (tmp, getIndex(tmp));

        case StrongComponent.ENTWINED_COMPONENT() algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because entwined equations have to be resolved beforehand in Solve.solve(). Failed for:\n"
            + StrongComponent.toString(comp)});
        then fail();

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed with unknown reason for\n" + StrongComponent.toString(comp)});
        then fail();
      end match;
    end fromStrongComponent;

    function resizableEntwinedCall
      "the call of the body of the for-equation of a slice of a resizable entwined component"
      input StrongComponent slice;
      output Block blck;
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      Slice<EquationPointer> eqn_slice;
      ComponentRef var_cref;
      EquationPointer eqn_ptr;
      Equation eqn;
      Integer generic_call_index;
    algorithm
      (eqn_slice, var_cref) := match slice
        case StrongComponent.RESIZABLE_COMPONENT() then (slice.eqn, slice.var_cref);
        case StrongComponent.GENERIC_COMPONENT()   then (slice.eqn, slice.var_cref);
        case StrongComponent.SLICED_COMPONENT()    then (slice.eqn, slice.var_cref);
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for:\n" + StrongComponent.toString(slice)});
        then fail();
      end match;
      eqn_ptr := Slice.getT(eqn_slice);
      eqn := Pointer.access(eqn_ptr);
      generic_call_index := UnorderedMap.tryAdd(Identifier.IDENTIFIER(eqn_ptr, var_cref, true), UnorderedMap.size(simCodeIndices.generic_call_map), simCodeIndices.generic_call_map);
      blck := RESIZABLE_ASSIGN(simCodeIndices.equationIndex, generic_call_index, SimIterator.fromIterator(Equation.getForIterator(eqn)), Equation.getSource(eqn), Equation.getAttributes(eqn));
      UnorderedMap.add(Equation.getEqnName(eqn_ptr), blck, equation_map);
      simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
    end resizableEntwinedCall;

    function restrictedResizableIterator
      "the iterator of a slice of a for-equation with a scalar body over a
       resizable range, restricted to the iterations of the slice (whole if empty)"
      input Slice<EquationPointer> slice;
      output Option<Iterator> iter = NONE();
    protected
      Equation eqn = Pointer.access(Slice.getT(slice));
      Iterator it;
    algorithm
      if not Flags.getConfigBool(Flags.RESIZABLE_ARRAYS) or not Equation.isForEquation(Slice.getT(slice)) then
        return;
      end if;
      it := Equation.getForIterator(eqn);
      if Iterator.isResizable(it) and Equation.size(Slice.getT(slice), true) == Iterator.size(it, true) then
        // an empty slice is the whole loop
        iter := if listEmpty(slice.indices) then SOME(it) else Resizable.restrictIterator(it, slice.indices);
      end if;
    end restrictedResizableIterator;

    function coversAllResizableIterations
      "true if the slice of a for-equation over a resizable range contains every
       iteration at the analysis sizes. The generated call decodes an index as the
       position of an iteration and computes the whole body of it."
      input Slice<EquationPointer> slice;
      output Boolean b = false;
    protected
      Equation eqn = Pointer.access(Slice.getT(slice));
      Iterator iter;
      Integer n;
      array<Boolean> seen;
    algorithm
      if not Equation.isForEquation(Slice.getT(slice)) or listEmpty(slice.indices) then
        return;
      end if;
      iter := Equation.getForIterator(eqn);
      if not Iterator.isResizable(iter) then
        return;
      end if;
      n := Iterator.size(iter, true);
      if n <= 0 then
        return;
      end if;
      seen := arrayCreate(n, false);
      for i in slice.indices loop
        arrayUpdate(seen, mod(i, n) + 1, true);
      end for;
      b := Array.all(seen, Util.id);
    end coversAllResizableIterations;

    function createResidual
      input Slice<EquationPointer> slice;
      output Block blck;
      input output SimCodeIndices simCodeIndices;
      input output Integer res_idx;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      Equation eqn = Pointer.access(Slice.getT(slice));
    algorithm
      blck := match (eqn, slice.indices)
        local
          Block tmp;
          Integer i;
          list<Subscript> subs;
          Equation body_eqn;

        // a scalar equation has size 1, so a slice {1} is the same as no slice
        case (BEquation.SCALAR_EQUATION(), _) algorithm
          tmp := RESIDUAL(simCodeIndices.equationIndex, res_idx, eqn.rhs, eqn.source, eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
          res_idx := res_idx + 1;
        then tmp;

        case (BEquation.IF_EQUATION(), _) algorithm
          (tmp, simCodeIndices, res_idx) := createResidual(Slice.SLICE(Pointer.create(IfEquationBody.inline(eqn.body, eqn)), slice.indices), simCodeIndices, res_idx, equation_map);
        then tmp;

        // unsliced array equation
        case (BEquation.ARRAY_EQUATION(), {}) algorithm
          tmp := ARRAY_RESIDUAL(simCodeIndices.equationIndex, res_idx, eqn.rhs, eqn.source, eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
          res_idx := res_idx + Equation.size(Slice.getT(slice));
        then tmp;

        // single slice array equation
        case (BEquation.ARRAY_EQUATION(), {i}) algorithm
          // get subscripts and apply them to rhs
          subs := list(Subscript.fromExp(Expression.INTEGER(s)) for s in Slice.indexToLocation(i, Equation.sizes(Slice.getT(slice))));
          tmp := ARRAY_RESIDUAL(simCodeIndices.equationIndex, res_idx, Expression.applySubscripts(subs, eqn.rhs), eqn.source, eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
          res_idx := res_idx + listLength(slice.indices);
        then tmp;

        // handle large slice array equation as full slice
        // Note: could be improved -> scalarize? find good pattern?
        case (BEquation.ARRAY_EQUATION(), _) algorithm
          tmp := ARRAY_RESIDUAL(simCodeIndices.equationIndex, res_idx, eqn.rhs, eqn.source, eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
          res_idx := res_idx + Equation.size(Slice.getT(slice));
        then tmp;

        // for equations have to be split up before. Since they are not causalized
        // they can be executed in any order
        case (BEquation.FOR_EQUATION(body = {_}), {}) algorithm
          tmp := FOR_RESIDUAL(simCodeIndices.equationIndex, res_idx, SimIterator.fromIterator(eqn.iter), Util.getOption(Equation.getRHS(eqn)), eqn.source, eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
          res_idx := res_idx + Equation.size(Slice.getT(slice));
        then tmp;

        // the generic residual writes one value per index, an array valued body would overflow the residual array
        case (BEquation.FOR_EQUATION(body = {body_eqn}), _) guard(Equation.size(Pointer.create(body_eqn)) > 1) algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " does not support a part of a for equation with an array valued body:\n"
            + Slice.toString(slice, function Equation.pointerToString(str = ""))});
        then fail();

        // generic residual, for loop could not be fully recovered
        case (BEquation.FOR_EQUATION(body = {_}), _) algorithm
          tmp := GENERIC_RESIDUAL(simCodeIndices.equationIndex, res_idx, slice.indices, SimIterator.fromIterator(eqn.iter), Util.getOption(Equation.getRHS(eqn)), eqn.source, eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
          res_idx := res_idx + listLength(slice.indices);
        then tmp;

        // WHEN equations can appear as residuals in event-iteration algebraic loops.
        // They are evaluated (not minimized) during the iteration — create a WHEN block.
        // res_idx is NOT incremented since this is not a numerical residual.
        case (BEquation.WHEN_EQUATION(), _) algorithm
          (tmp, simCodeIndices) := createWhenBody(eqn.body, eqn.source, eqn.attr, simCodeIndices);
        then tmp;

        // ToDo: add all other cases!

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + Slice.toString(slice, function Equation.pointerToString(str = ""))});
        then fail();

      end match;
      UnorderedMap.add(Equation.getEqnName(Pointer.create(eqn)), blck, equation_map);
    end createResidual;

    function createEquation
      "Creates a single equation"
      input Variable var;
      input Equation eqn;
      input Solve.Status status;
      output Block blck;
      input output SimCodeIndices simCodeIndices;
      input Partition.Kind kind;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
    algorithm
      blck := match (eqn, status)
        local
          Operator operator;
          Expression lhs, rhs;
          Block tmp;
          list<tuple<Expression, list<Block>>> branches;

        case (BEquation.SCALAR_EQUATION(), NBSolve.Status.EXPLICIT) algorithm
          tmp := SIMPLE_ASSIGN(simCodeIndices.equationIndex, var.name, eqn.rhs, eqn.source, eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then tmp;

        // external object arrays have no array representation in C, assign them element-wise
        case (BEquation.ARRAY_EQUATION(lhs = Expression.CREF(), rhs = Expression.CREF()), NBSolve.Status.EXPLICIT)
          guard(Type.isExternalObject(Type.arrayElementType(eqn.ty))) algorithm
          tmp := ALGORITHM(simCodeIndices.equationIndex, list(Statement.ASSIGNMENT(Expression.fromCref(l), Expression.fromCref(r), Type.arrayElementType(eqn.ty), eqn.source)
            threaded for l in ComponentRef.scalarizeAll(Expression.toCref(eqn.lhs), false), r in ComponentRef.scalarizeAll(Expression.toCref(eqn.rhs), false)), eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then tmp;

        case (BEquation.ARRAY_EQUATION(), NBSolve.Status.EXPLICIT) algorithm
          // expand scalar rhs to array when lhs is array (implicit broadcast in Modelica)
          rhs := if Type.isArray(Expression.typeOf(eqn.rhs)) then eqn.rhs else Expression.fillType(eqn.ty, eqn.rhs);
          tmp := ARRAY_ASSIGN(simCodeIndices.equationIndex, eqn.lhs, rhs, eqn.source, eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then tmp;

        case (BEquation.RECORD_EQUATION(), NBSolve.Status.EXPLICIT) algorithm
          (tmp, simCodeIndices) := createAlgorithm(eqn, simCodeIndices, equation_map);
        then tmp;

        case (BEquation.FOR_EQUATION(), NBSolve.Status.EXPLICIT) algorithm
          (tmp, simCodeIndices) := createAlgorithm(eqn, simCodeIndices, equation_map);
        then tmp;

        case (BEquation.WHEN_EQUATION(), NBSolve.Status.EXPLICIT) algorithm
          (tmp, simCodeIndices) := createWhenBody(eqn.body, eqn.source, eqn.attr, simCodeIndices);
        then tmp;

        case (BEquation.IF_EQUATION(), NBSolve.Status.EXPLICIT) algorithm
          (branches, simCodeIndices) := createIfBody(eqn.body, {}, simCodeIndices, kind, simcode_map, equation_map);
          tmp := IF(simCodeIndices.equationIndex, listReverse(branches), eqn.source, eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then tmp;

        case (BEquation.ALGORITHM(), NBSolve.Status.EXPLICIT) algorithm
          tmp := ALGORITHM(simCodeIndices.equationIndex, eqn.alg.statements, eqn.attr);
          simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then tmp;

        // ToDo: add all other cases!

        // fallback implicit solving
        case (_, NBSolve.Status.IMPLICIT) algorithm
          (tmp, simCodeIndices) := createImplicitEquation(var, eqn, simCodeIndices, kind, simcode_map, equation_map);
         then tmp;

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed with status " + Solve.statusString(status) + " for\n" + Equation.toString(eqn)});
        then fail();

      end match;
      UnorderedMap.add(Equation.getEqnName(Pointer.create(eqn)), blck, equation_map);
    end createEquation;

    function createImplicitEquation
      "Creates a single implicit equation"
      input BVariable.Variable var;
      input Equation eqn;
      output Block blck;
      input output SimCodeIndices simCodeIndices;
      input Partition.Kind kind;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      StrongComponent comp;
      Integer index;
    algorithm
      (comp, index) := Tearing.implicit(
        comp    = StrongComponent.SINGLE_COMPONENT(Pointer.create(var), Pointer.create(eqn), NBSolve.Status.IMPLICIT),
        funcMap = UnorderedMap.new<Function>(AbsynUtil.pathHash, AbsynUtil.pathEqual),
        index   = simCodeIndices.implicitIndex,
        kind    = kind
      );
      simCodeIndices.implicitIndex := index;
      (blck, simCodeIndices) := fromStrongComponent(comp, simCodeIndices, kind, simcode_map, equation_map);
    end createImplicitEquation;

    function createWhenBody
      input WhenEquationBody body;
      output Block blck;
      input DAE.ElementSource source;
      input EquationAttributes attr;
      input output SimCodeIndices simCodeIndices;
    protected
      list<ComponentRef> conditions;
      list<WhenStatement> when_stmts;
      Option<WhenEquationBody> else_when;
      Block tmp;
      Option<Block> else_when_block;
      Integer index = simCodeIndices.equationIndex;
    algorithm
      simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
      (conditions, when_stmts, else_when) := WhenEquationBody.getBodyAttributes(body);
      if isSome(else_when) then
        (tmp, simCodeIndices) := createWhenBody(Util.getOption(else_when), source, attr, simCodeIndices);
        else_when_block := SOME(tmp);
      else
        else_when_block := NONE();
      end if;
      blck := WHEN(index, false, conditions, when_stmts, else_when_block, source, attr);
    end createWhenBody;

    function createIfBody
      input IfEquationBody body;
      input output list<tuple<Expression, list<Block>>> branches;
      input output SimCodeIndices simCodeIndices;
      input Partition.Kind kind;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      list<StrongComponent> comps;
      Block blck;
      list<Block> blcks = {};
    algorithm
      comps := list(StrongComponent.fromSolvedEquationSlice(Slice.SLICE(eqn, {})) for eqn in body.then_eqns);

      for comp in listReverse(comps) loop
        (blck, simCodeIndices, _) := Block.fromStrongComponent(comp, simCodeIndices, kind, simcode_map, equation_map);
        blcks := blck :: blcks;
      end for;

      branches := (body.condition, blcks) :: branches;
      if isSome(body.else_if) then
        (branches, simCodeIndices) := createIfBody(Util.getOption(body.else_if), branches, simCodeIndices, kind, simcode_map, equation_map);
      end if;
    end createIfBody;

    function createAlgorithm
      input Equation eqn;
      output Block blck;
      input output SimCodeIndices indices;
      input UnorderedMap<ComponentRef, Block> equation_map;
    protected
      list<Statement> stmts;
    algorithm
      stmts := match eqn
        case Equation.ALGORITHM() then eqn.alg.statements;
        else Equation.toStatement(eqn);
      end match;

      blck := ALGORITHM(indices.equationIndex, stmts, Equation.getAttributes(eqn));
      indices.equationIndex := indices.equationIndex + 1;
      UnorderedMap.add(Equation.getEqnName(Pointer.create(eqn)), blck, equation_map);
    end createAlgorithm;

    function createAssignment
      "Creates an assignment equation."
      input Equation eqn;
      output Block blck;
      input output SimCodeIndices simCodeIndices;
    algorithm
      blck := match eqn
        local
          Equation qual;
          Operator operator;
          ComponentRef cref;
          Expression lhs, rhs;
          Block tmp;

        case qual as BEquation.SCALAR_EQUATION(lhs = Expression.CREF(cref = cref))
          algorithm
            tmp := SIMPLE_ASSIGN(simCodeIndices.equationIndex, cref, qual.rhs, qual.source, qual.attr);
            simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then tmp;

        case qual as BEquation.ARRAY_EQUATION(lhs = Expression.CREF(cref = cref))
          algorithm
            tmp := SIMPLE_ASSIGN(simCodeIndices.equationIndex, cref, qual.rhs, qual.source, qual.attr);
            simCodeIndices.equationIndex := simCodeIndices.equationIndex + 1;
        then tmp;

        // ToDo: add all other cases!

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + Equation.toString(eqn)});
        then fail();

      end match;
    end createAssignment;

    function collectAlgebraicLoops
      input list<list<Block>> blcks;
      input output list<Block> linearLoops;
      input output list<Block> nonlinearLoops;
      input output list<SimJacobian> jacobians;
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
    algorithm
      for blck_lst in blcks loop
        (linearLoops, nonlinearLoops, jacobians, simCodeIndices) := collectAlgebraicLoopsSingle(blck_lst, linearLoops, nonlinearLoops, jacobians, simCodeIndices, simcode_map);
      end for;
    end collectAlgebraicLoops;

    function collectAlgebraicLoopsSingle
      input list<Block> blck_lst;
      input output list<Block> linearLoops;
      input output list<Block> nonlinearLoops;
      input output list<SimJacobian> jacobians;
      input output SimCodeIndices simCodeIndices;
      input UnorderedMap<ComponentRef, SimVar> simcode_map;
    algorithm
      for blck in blck_lst loop
        (linearLoops, nonlinearLoops) := match blck
          local
            Option<SimJacobian> opt_jacobian;
            SimJacobian jacobian;

          case LINEAR() algorithm
            if isSome(blck.system.jacobian) then
              jacobians := Util.getOption(blck.system.jacobian) :: jacobians;
            end if;
          then (blck :: linearLoops, nonlinearLoops);
          case NONLINEAR() algorithm
            opt_jacobian := NonlinearSystem.getJacobian(blck.system);
            if isSome(opt_jacobian) then
              jacobian := Util.getOption(opt_jacobian);
              jacobians := jacobian :: jacobians;
            end if;
            blck.system := NonlinearSystem.setJacobian(blck.system, opt_jacobian);
          then (linearLoops, blck :: nonlinearLoops);
          else (linearLoops, nonlinearLoops);
        end match;
      end for;
    end collectAlgebraicLoopsSingle;

    function convert
      input Block blck;
      output OldSimCode.SimEqSystem oldBlck;
    algorithm
      oldBlck := match blck
        local
          Expression exp;
          list<Block> blcks;
          list<tuple<DAE.Exp, list<OldSimCode.SimEqSystem>>> oldBranches = {};
          list<OldSimCode.SimEqSystem> else_branch = {};

        case RESIDUAL()         then OldSimCode.SES_RESIDUAL(blck.index, blck.res_index, Expression.toDAE(blck.exp), blck.source, EquationAttributes.convert(blck.attr));
        case ARRAY_RESIDUAL()   then OldSimCode.SES_RESIDUAL(blck.index, blck.res_index, Expression.toDAE(blck.exp), blck.source, EquationAttributes.convert(blck.attr));
        case FOR_RESIDUAL() then OldSimCode.SES_FOR_RESIDUAL(blck.index, blck.res_index, list(SimIterator.convert(it) for it in blck.iterators), Expression.toDAE(blck.exp), blck.source, EquationAttributes.convert(blck.attr));
        case GENERIC_RESIDUAL() then OldSimCode.SES_GENERIC_RESIDUAL(blck.index, blck.res_index, blck.scal_indices, list(SimIterator.convert(it) for it in blck.iterators), Expression.toDAE(blck.exp), blck.source, EquationAttributes.convert(blck.attr));
        case SIMPLE_ASSIGN()    then OldSimCode.SES_SIMPLE_ASSIGN(blck.index, ComponentRef.toDAE(blck.lhs), Expression.toDAE(blck.rhs), blck.source, EquationAttributes.convert(blck.attr));
        case ARRAY_ASSIGN()     then OldSimCode.SES_ARRAY_CALL_ASSIGN(blck.index, Expression.toDAE(blck.lhs), Expression.toDAE(blck.rhs), blck.source, EquationAttributes.convert(blck.attr));
        case RESIZABLE_ASSIGN() then OldSimCode.SES_RESIZABLE_ASSIGN(blck.index, blck.call_index, list(SimIterator.convert(it) for it in blck.iters), blck.source, EquationAttributes.convert(blck.attr));
        case GENERIC_ASSIGN()   then OldSimCode.SES_GENERIC_ASSIGN(blck.index, blck.call_index, blck.scal_indices, blck.source, EquationAttributes.convert(blck.attr));
        case ENTWINED_ASSIGN()  then OldSimCode.SES_ENTWINED_ASSIGN(blck.index, blck.call_order, list(convert(single_call) for single_call in blck.single_calls), blck.direction, blck.offsets, blck.start_shifts, blck.stop_shifts, blck.scalar_calls, blck.scalar_entries, blck.scalar_positions, blck.scalar_after, blck.source, EquationAttributes.convert(blck.attr));
        case IF() algorithm
          for branch in blck.branches loop
            (exp, blcks) := branch;
            if Expression.isEnd(exp) then
              if listEmpty(else_branch) then
                else_branch := list(convert(blck_) for blck_ in blcks);
              else
                Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because there is
                  at least two non-conditional branches in:\n" + Block.toString(blck)});
                fail();
              end if;
            elseif listEmpty(else_branch) then
              oldBranches := (Expression.toDAE(exp), list(convert(blck_) for blck_ in blcks)) :: oldBranches;
            else
              Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because there is a
                conditional branch after a non-conditional branch in:\n" + Block.toString(blck)});
              fail();
            end if;
          end for;
          if listEmpty(else_branch) then
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because there "
              + "is no non-conditional branch in:\n" + Block.toString(blck)});
            fail();
          end if;
        then OldSimCode.SES_IFEQUATION(
          index = blck.index,
          ifbranches = listReverse(oldBranches),
          elsebranch = else_branch,
          source = blck.source,
          eqAttr = EquationAttributes.convert(blck.attr)
        );

        case WHEN() then OldSimCode.SES_WHEN(
          index       = blck.index,
          conditions  = list(ComponentRef.toDAE(cr) for cr in blck.conditions),
          initialCall = blck.initialCall,
          whenStmtLst = list(WhenStatement.convert(stmt) for stmt in blck.when_stmts),
          elseWhen    = Util.applyOption(blck.else_when, convert),
          source      = blck.source,
          eqAttr      = EquationAttributes.convert(blck.attr)
        );

        case LINEAR()            then OldSimCode.SES_LINEAR(LinearSystem.convert(blck.system), NONE(), EquationAttributes.convert(EquationAttributes.default(EquationKind.CONTINUOUS, false)) /* dangerous! */);

        case NONLINEAR()        then OldSimCode.SES_NONLINEAR(NonlinearSystem.convert(blck.system), NONE(), EquationAttributes.convert(EquationAttributes.default(EquationKind.CONTINUOUS, false)) /* dangerous! */);

        case ALGORITHM()        then OldSimCode.SES_ALGORITHM(blck.index, NSimGenericCall.setRelationAsubStatements(ConvertDAE.convertStatements(blck.stmts)), EquationAttributes.convert(blck.attr));

        case ALIAS() guard(blck.aliasOf > 0) then OldSimCode.SES_ALIAS(blck.index, blck.aliasOf);

        // ToDo: add all the other cases here!


        case ALIAS() guard(blck.aliasOf == -1) algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for following alias block because the index has not been updated:\n" + toString(blck)});
        then fail();

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + toString(blck)});
        then fail();
      end match;
    end convert;

    function convertList
      input list<Block> blck_lst;
      output list<OldSimCode.SimEqSystem> oldBlck_lst = list(convert(blck) for blck in blck_lst);
    end convertList;

    function convertListList
      input list<list<Block>> blck_lst_lst;
      output list<list<OldSimCode.SimEqSystem>> oldBlck_lst_lst = list(convertList(blck_lst) for blck_lst in blck_lst_lst);
    end convertListList;

    function fixIndices
      input list<Block> blcks;
      input output list<Block> acc;
      input output SimCodeIndices indices;
    algorithm
      (acc, indices) := match blcks
        local
          Block blck;
          list<Block> rest;
        case blck :: rest algorithm
          (blck, indices) := fixIndex(blck, indices);
        then fixIndices(rest, blck :: acc, indices);
        else (acc, indices);
      end match;
    end fixIndices;

    function fixIndex
      input output Block blck;
      input output SimCodeIndices indices;
    algorithm
      blck := match blck
        local
          Block tmp;
          list<Block> tmp_lst;

        case RESIDUAL() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
        then blck;

        case ARRAY_RESIDUAL() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
        then blck;

        case SIMPLE_ASSIGN() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
        then blck;

        case ARRAY_ASSIGN() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
        then blck;

        case RESIZABLE_ASSIGN() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
        then blck;

        case GENERIC_ASSIGN() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
        then blck;

        case ALIAS() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
        then blck;

        case ALGORITHM() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
        then blck;

        case INVERSE_ALGORITHM() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
        then blck;

        case IF() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
        then blck;

        case WHEN() algorithm
          blck.index := indices.equationIndex;
          indices.equationIndex := indices.equationIndex + 1;
          if isSome(blck.else_when) then
            (tmp, indices) := fixIndex(Util.getOption(blck.else_when), indices);
            blck.else_when := SOME(tmp);
          end if;
        then blck;

        case LINEAR() algorithm
          // TODO (these are not really necessary i suppose)
        then blck;

        case NONLINEAR() algorithm
          // TODO (these are not really necessary i suppose)
        then blck;

        case HYBRID() algorithm
          (tmp, indices) := fixIndex(blck.continuous, indices);
          (tmp_lst, indices) := fixIndices(blck.discreteEqs, {}, indices);
          blck.continuous := tmp;
          blck.discreteEqs := tmp_lst;
        then blck;

        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + toString(blck)});
        then fail();
      end match;
    end fixIndex;

    function collectEntwinedEquations
      "collects entwined equations from initial blocks"
      input Block blck;
      output list<Block> lst;
    algorithm
      lst := match blck
        case ENTWINED_ASSIGN() then blck.single_calls;
        else {};
      end match;
    end collectEntwinedEquations;
  protected
    function whenString
      input list<ComponentRef> conditions;
      input list<WhenStatement> when_stmts;
      input Option<Block> else_when;
      input output String str = "";
    protected
      String indent = str;
    algorithm
      str := "when " + List.toString(conditions, ComponentRef.toString) + "\n" +
             List.toString(when_stmts, function WhenStatement.toString(str = indent + "\t"), List.Style.NEWLINE) + "\n";
      if isSome(else_when) then
        str := str + indent + "else" + toString(Util.getOption(else_when));
      else
        str := str + indent + "end when;\n";
      end if;
    end whenString;

    function getGenericAssignIndex
      input Block blck;
      output Integer index;
    algorithm
      index := match blck
        case RESIZABLE_ASSIGN() then blck.call_index;
        case GENERIC_ASSIGN() then blck.call_index;
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + toString(blck)});
        then fail();
      end match;
    end getGenericAssignIndex;

    function getGenericEquationName
      input StrongComponent comp;
      output ComponentRef name;
    algorithm
      name := match comp
        case StrongComponent.GENERIC_COMPONENT() then Equation.getEqnName(Slice.getT(comp.eqn));
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for\n" + StrongComponent.toString(comp)});
        then fail();
      end match;
    end getGenericEquationName;
  end Block;

  uniontype LinearSystem
    record LINEAR_SYSTEM
      Integer index;
      Boolean mixed;
      Boolean torn;
      list<SimVar> vars;
      list<Expression> beqs; //ToDo what is this? binding expressions?
      list<tuple<Integer, Integer, Block>> simJac; // ToDo: is this the old jacobian structure?
      /* solver linear tearing system */
      list<Block> residual;
      Option<SimJacobian> jacobian;
      list<DAE.ElementSource> sources;
      Integer indexSystem;
      Integer size "Number of variables that are solved in this system. Needed because 'crefs' only contains the iteration variables.";
      Boolean partOfJac "if TRUE then this system is part of a jacobian matrix";
    end LINEAR_SYSTEM;

    function toString
      input LinearSystem system;
      input output String str;
    algorithm
      str := "Linear System (size = " + intString(system.size) + ", jacobian = " + boolString(system.partOfJac) + ", mixed = " + boolString(system.mixed) + ", torn = " + boolString(system.torn) + ")\n" + Block.listToString(system.residual, str + "--");
    end toString;

    function convert
      input LinearSystem system;
      output OldSimCode.LinearSystem oldSystem;
    algorithm
      oldSystem := OldSimCode.LINEARSYSTEM(
        index                 = system.index,
        partOfMixed           = system.mixed,
        tornSystem            = system.torn,
        vars                  = SimVar.convertList(system.vars),
        beqs                  = {},
        simJac                = {},
        residual              = Block.convertList(system.residual),
        jacobianMatrix        = Util.applyOption(system.jacobian, SimJacobian.convert),
        sources               = system.sources,
        indexLinearSystem     = system.indexSystem,
        nUnknowns             = system.size,
        partOfJac             = system.partOfJac
        );
    end convert;

    function mapShallow
      input output LinearSystem system;
      input expFunc func;
      partial function expFunc
        input output Expression exp;
      end expFunc;
    algorithm
      system.residual := list(Block.mapShallow(b, func) for b in system.residual);
      system.jacobian := Util.applyOption(system.jacobian, function SimJacobian.mapExp(func = func));
    end mapShallow;
  end LinearSystem;

  uniontype NonlinearSystem
    record NONLINEAR_SYSTEM
      Integer index;
      list<Block> blcks         "equations";
      list<ComponentRef> crefs  "iteration variables";
      Integer indexSystem;
      Integer size "Number of variables that are solved in this system. Needed because 'crefs' only contains the iteration variables.";
      Pointer<Option<SimJacobian>> jacobian;
      Boolean homotopy;
      Boolean mixed;
      Boolean torn;
    end NONLINEAR_SYSTEM;

    function getJacobian
      input NonlinearSystem syst;
      output Option<SimJacobian> jacobian = Pointer.access(syst.jacobian);
    end getJacobian;

    function setJacobian
      input output NonlinearSystem syst;
      input Option<SimJacobian> jacobian;
    algorithm
      Pointer.update(syst.jacobian, jacobian);
    end setJacobian;

    function toString
      input NonlinearSystem system;
      input output String str;
    algorithm
      str := "Nonlinear System (size = " + intString(system.size) + ", homotopy = " + boolString(system.homotopy)
              + ", mixed = " + boolString(system.mixed) + ", torn = " + boolString(system.torn) + ")\n"
              + str + "--" + List.toStringCustom(system.crefs, ComponentRef.toString, "Iteration Vars:", "{", ", ", "}", true, 10) + "\n"
              + Block.listToString(system.blcks, str + "--");
    end toString;

    function convert
      input NonlinearSystem system;
      output OldSimCode.NonlinearSystem oldSystem;
    protected
      list<DAE.ComponentRef> crefs = {};
    algorithm
      for cref in system.crefs loop
        crefs := ComponentRef.toDAE(cref) :: crefs;
      end for;
      oldSystem := OldSimCode.NONLINEARSYSTEM(
        index                 = system.index,
        eqs                   = Block.convertList(system.blcks),
        crefs                 = listReverse(crefs),
        indexNonLinearSystem  = system.indexSystem,
        nUnknowns             = system.size,
        jacobianMatrix        = Util.applyOption(Pointer.access(system.jacobian), SimJacobian.convert), // ToDo update this!
        homotopySupport       = system.homotopy,
        mixedSystem           = system.mixed,
        tornSystem            = system.torn,
        clockIndex            = NONE() // ToDo update this
        );
    end convert;

    function mapShallow
      input output NonlinearSystem system;
      input expFunc func;
      partial function expFunc
        input output Expression exp;
      end expFunc;
    algorithm
      system.blcks := list(Block.mapShallow(b, func) for b in system.blcks);
      Pointer.update(system.jacobian, Util.applyOption(Pointer.access(system.jacobian), function SimJacobian.mapExp(func = func)));
    end mapShallow;
  end NonlinearSystem;

  annotation(__OpenModelica_Interface="nbackend");
end NSimStrongComponent;

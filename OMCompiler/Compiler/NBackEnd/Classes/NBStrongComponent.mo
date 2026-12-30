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

encapsulated uniontype NBStrongComponent
"file:        NBStrongComponent.mo
 package:     NBStrongComponent
 description: This file contains the data-types used save the strong Component
              data after causalization.
"
public
  import NBResizable.EvalOrder;

protected
  // selfimport
  import StrongComponent = NBStrongComponent;

  // NF imports
  import ComponentRef = NFComponentRef;
  import Dimension = NFDimension;
  import Expression = NFExpression;
  import Subscript = NFSubscript;
  import Type = NFType;
  import Variable = NFVariable;

  // Backend imports
  import Adjacency = NBAdjacency;
  import NBAdjacency.Mapping;
  import BackendDAE = NBackendDAE;
  import Causalize = NBCausalize;
  import BVariable = NBVariable;
  import NBEquation.{Equation, EquationPointer, EquationPointers, EquationAttributes, Iterator, IfEquationBody};
  import Initialization = NBInitialization;
  import Inline = NBInline;
  import NBJacobian.JacobianType;
  import Matching = NBMatching;
  import Resizable = NBResizable;
  import Solve = NBSolve;
  import Sorting = NBSorting;
  import NBSorting.SuperNode;
  import BPartition = NBPartition;
  import NBPartition.{Partition};
  import Tearing = NBTearing;
  import NBVariable.{VariablePointer, VariablePointers};

  // Util imports
  import Flags;
  import Pointer;
  import Slice = NBSlice;
  import StringUtil;
  import UnorderedMap;
  import UnorderedSet;

public
  uniontype AliasInfo
    record ALIAS_INFO
      BPartition.Kind kind      "The partition kind";
      Integer partitionIndex    "the partition index";
      Integer componentIndex    "The index in that strong component array";
    end ALIAS_INFO;

    function toString
      input AliasInfo info;
      output String str = Partition.kindToString(info.kind) + "[" + intString(info.partitionIndex) + " | " + intString(info.componentIndex) + "]";
    end toString;

    function hash
      input AliasInfo info;
      output Integer i = stringHashDjb2(toString(info));
    end hash;

    function isEqual
      input AliasInfo info1;
      input AliasInfo info2;
      output Boolean b = (info1.componentIndex == info2.componentIndex) and (info1.partitionIndex == info2.partitionIndex) and (info1.kind == info2.kind);
    end isEqual;
  end AliasInfo;

  record SINGLE_COMPONENT
    "component for all equations that solve for a single (possibly multidimensional) variable
    SCALAR_EQUATION, ARRAY_EQUATION, RECORD_EQUATION."
    Pointer<Variable> var;
    Pointer<Equation> eqn;
    Solve.Status status;
  end SINGLE_COMPONENT;

  record MULTI_COMPONENT
    "component for all equations that can solve for more than one variable instance
    ALGORITHM, WHEN_EQUATION, IF_EQUATION"
    list<Slice<VariablePointer>> vars;
    Slice<EquationPointer> eqn;
    Solve.Status status;
  end MULTI_COMPONENT;

  record SLICED_COMPONENT
    "component for all equations AND/OR variables that need to be sliced (zero based indices)"
    ComponentRef var_cref       "cref to solve for";
    Slice<VariablePointer> var  "sliced variable";
    Slice<EquationPointer> eqn  "sliced equation";
    Solve.Status status;
  end SLICED_COMPONENT;

  record RESIZABLE_COMPONENT
    "component for for-equations with trivial evaluation order"
    ComponentRef var_cref                       "cref to solve for";
    Slice<VariablePointer> var                  "sliced variable";
    Slice<EquationPointer> eqn                  "sliced equation";
    UnorderedMap<ComponentRef, EvalOrder> order "independent, forward, backward";
    Solve.Status status;
  end RESIZABLE_COMPONENT;

  record GENERIC_COMPONENT
    "component for all equations that need to be sliced but where no for-loop could be recovered
    has no status since this is generated by the Solve module and is always status=EXPLICIT."
    ComponentRef var_cref       "cref to solve for";
    Slice<VariablePointer> var  "sliced variable";
    Slice<EquationPointer> eqn  "sliced equation";
  end GENERIC_COMPONENT;

  record ENTWINED_COMPONENT
    "component for entwined equations that have to be called in a specific interleaved order
    but do not form an algebraic loop. Slices can be SLICED_COMPONENT, GENERIC_COMPONENT,
    RESIZABLE_COMPONENT, SINGLE_COMPONENT or MULTI_COMPONENT."
    list<StrongComponent> entwined_slices                     "one entry per bucket of an equation (for-loop or scalar)";
    list<Integer> call_order                                  "the slice (0 based) of each scalar call - fallback scalarization";
    Option<PeriodicOrder> periodic_order                      "the call order for every size of the ranges";
  end ENTWINED_COMPONENT;

  uniontype ScalarAnchor
    record SCALAR_ANCHOR
      "a scalar slice called before or after the call of a period entry for the iteration value
      start + position (position >= 0) or stop + position + 1 (position < 0) of its range"
      Integer slice;
      Integer entry;
      Integer position;
      Boolean after;
    end SCALAR_ANCHOR;
  end ScalarAnchor;

  uniontype PeriodicOrder
    "the calls of an entwined component as periods k: every for-equation slice is called with
    the iterator value i = direction * k + offset, in the order of the period and only if i is
    within the bounds of the slice. scalar slices are called right before or after one call of
    a for-equation slice. it holds for every size of the ranges."
    record PERIODIC_ORDER
      Integer direction                       "the step of the iterators from one period to the next";
      list<tuple<Integer, Integer>> period    "index of the slice (0 based) and offset of each call";
      list<tuple<Integer, Integer>> bounds    "distance of the first and last iteration of each slice to the start and stop of its range";
      list<ScalarAnchor> scalars                    "the calls of the scalar slices in call order";
    end PERIODIC_ORDER;

    function toString
      input PeriodicOrder order;
      output String str = "direction = " + intString(order.direction)
        + ", period = " + pairsString(order.period) + ", bounds = " + pairsString(order.bounds)
        + (if listEmpty(order.scalars) then "" else ", scalars = {" + stringDelimitList(list(
          intString(sc.slice) + (if sc.after then " after " else " before ") + intString(sc.entry) + " at " + intString(sc.position)
          for sc in order.scalars), ", ") + "}");
    end toString;

    function pairsString
      input list<tuple<Integer, Integer>> pairs;
      output String str = "{" + stringDelimitList(list("(" + intString(Util.tuple21(c)) + ", " + intString(Util.tuple22(c)) + ")" for c in pairs), ", ") + "}";
    end pairsString;

    function fromCalls
      "the order of the scalar calls as periods, if every slice is either a for-equation with a
      single iterator over a range with step 1 or called once, and the calls of the for-equations
      are periodic in their iterators"
      input list<Integer> eqn_indices "scalar equations in call order";
      input list<StrongComponent> slices;
      input UnorderedMap<Integer, Integer> pos_map "the slice of each scalar equation";
      input Mapping mapping;
      output Option<PeriodicOrder> order = NONE();
    protected
      Integer n = listLength(slices);
      array<Integer> starts = arrayCreate(n, 0), stops = arrayCreate(n, 0), offsets = arrayCreate(n, 0);
      array<Integer> first_i = arrayCreate(n, 0), last = arrayCreate(n, 0), rank = arrayCreate(n, -1);
      array<Boolean> seen = arrayCreate(n, false), called = arrayCreate(n, false), is_loop = arrayCreate(n, false);
      list<tuple<Integer, Integer, Integer>> calls = {} "period, slice and iterator value";
      list<Integer> current = {}, longest = {}, pending = {} "scalar slices before the first loop call";
      list<ScalarAnchor> scalars = {}, ranked = {};
      Integer pos = 0, k = 0, p, i, first, dir = 0, stride, loops = 0, prev_k = -1, prev_rank = -1;
      Option<tuple<Integer, Integer>> last_loop = NONE() "slice and iterator value of the last loop call";
      Option<tuple<Integer, Integer>> o_range;
    algorithm
      for s in slices loop
        o_range := match s
          local
            StrongComponent slice;
          case slice as RESIZABLE_COMPONENT() then range(slice.eqn);
          case slice as SLICED_COMPONENT()    then range(slice.eqn);
          case slice as GENERIC_COMPONENT()   then range(slice.eqn);
          else NONE();
        end match;
        if isSome(o_range) then
          SOME((first, i)) := o_range;
          starts[pos + 1] := first;
          stops[pos + 1] := i;
          is_loop[pos + 1] := true;
          loops := loops + 1;
        end if;
        pos := pos + 1;
      end for;
      if loops == 0 then return; end if;

      // a new period starts with the second call of a loop slice, a scalar slice is called once
      // right after the previous loop call or before the first one
      for idx in eqn_indices loop
        p := UnorderedMap.getSafe(idx, pos_map, sourceInfo());
        if not is_loop[p + 1] then
          if called[p + 1] then return; end if;
          called[p + 1] := true;
          if isSome(last_loop) then
            scalars := anchor(p, Util.getOption(last_loop), true, starts, stops) :: scalars;
          else
            pending := p :: pending;
          end if;
          continue;
        end if;
        if seen[p + 1] then
          if listLength(current) > listLength(longest) then longest := listReverse(current); end if;
          for j in current loop seen[j + 1] := false; end for;
          current := {};
          k := k + 1;
        end if;
        seen[p + 1] := true;
        current := p :: current;
        (first, _) := mapping.eqn_AtS[mapping.eqn_StA[idx]];
        i := starts[p + 1] + idx - first;
        if called[p + 1] then
          if dir == 0 then dir := i - last[p + 1]; end if;
          if dir == 0 or i - last[p + 1] <> dir then return; end if;
        else
          first_i[p + 1] := i;
        end if;
        if isNone(last_loop) then
          // the scalar slices before the first loop call
          for sp in listReverse(pending) loop
            scalars := anchor(sp, (p, i), false, starts, stops) :: scalars;
          end for;
        end if;
        called[p + 1] := true;
        last[p + 1] := i;
        last_loop := SOME((p, i));
        calls := (k, p, i) :: calls;
      end for;
      if listLength(current) > listLength(longest) then longest := listReverse(current); end if;
      if listLength(longest) <> loops then return; end if;
      if dir == 0 then dir := 1; end if;

      // every period follows the order of a full one and the offsets are constant
      pos := 0;
      for j in longest loop rank[j + 1] := pos; pos := pos + 1; end for;
      seen := arrayCreate(n, false);
      for c in listReverse(calls) loop
        (k, p, i) := c;
        if k == prev_k and rank[p + 1] <= prev_rank then return; end if;
        (prev_k, prev_rank) := (k, rank[p + 1]);
        if not seen[p + 1] then
          offsets[p + 1] := i - dir * k;
          seen[p + 1] := true;
        elseif offsets[p + 1] <> i - dir * k then
          return;
        end if;
      end for;
      for sc in scalars loop
        ranked := SCALAR_ANCHOR(sc.slice, rank[sc.entry + 1], sc.position, sc.after) :: ranked;
      end for;

      // iterations closer to a bound than the stride are kept apart by the offset
      stride := intAbs(dir);
      order := SOME(PERIODIC_ORDER(dir, list((j, offsets[j + 1]) for j in longest), list(
        if is_loop[j] then (cutBelow(min(first_i[j], last[j]) - starts[j], stride), cutBelow(stops[j] - max(first_i[j], last[j]), stride)) else (0, 0)
        for j in 1:n), ranked));
    end fromCalls;

    function anchor
      "a scalar slice next to the call of a loop slice for an iteration value relative to the
      closer end of its range. entry is the loop slice until the period is known."
      input Integer slice;
      input tuple<Integer, Integer> call "loop slice and iterator value";
      input Boolean after;
      input array<Integer> starts;
      input array<Integer> stops;
      output ScalarAnchor a;
    protected
      Integer p, i;
    algorithm
      (p, i) := call;
      a := SCALAR_ANCHOR(slice, p, if i - starts[p + 1] <= stops[p + 1] - i then i - starts[p + 1] else i - stops[p + 1] - 1, after);
    end anchor;

    function cutBelow
      input Integer d;
      input Integer stride;
      output Integer r = if d < stride then 0 else d;
    end cutBelow;

    function range
      "the start and stop (at the analysis sizes) of the only iterator of a for-equation with step 1"
      input Slice<EquationPointer> slice;
      output Option<tuple<Integer, Integer>> r = NONE();
    protected
      Equation eqn = Pointer.access(Slice.getT(slice));
      Iterator iter;
    algorithm
      r := match eqn
        local
          Expression range;
        case Equation.FOR_EQUATION(iter = iter as Iterator.SINGLE(range = range as Expression.RANGE(start = Expression.INTEGER()), map = NONE()))
          guard(match range.step case NONE() then true; case SOME(Expression.INTEGER(1)) then true; else false; end match)
          then SOME((Expression.integerValue(range.start), Expression.integerValue(range.start) + Iterator.size(iter, true) - 1));
        else NONE();
      end match;
    end range;
  end PeriodicOrder;

  record ALGEBRAIC_LOOP
    "component for equations that have to be solved as a system."
    Integer idx;
    Tearing strict;
    Option<Tearing> casual;
    Boolean linear              "true if the loop is linear";
    Boolean mixed               "true for systems that have discrete variables";
    Boolean homotopy            "true if contains homotopy()";
    Solve.Status status;
    Boolean implicitlyCreated   "true if this component was promoted straight from a
                                 single/multi/resizable component by NBSolve.mo's
                                 Tearing.implicit() rather than found and torn by
                                 NBTearing.mo's own tearing pass. The two are numbered
                                 (idx) via separate counters that can coincide, so this
                                 flag lets the generated Jacobian's name stay unique.";
  end ALGEBRAIC_LOOP;

  record ALIAS
    "Component representing equal strong components in ODE<->INIT<->DAE
    has no status since this is generated by the Solve module and is always status=EXPLICIT."
    AliasInfo aliasInfo       "The strong component array and index it refers to";
    StrongComponent original  "The original strong component for analysis";
  end ALIAS;

  function toString
    input StrongComponent comp;
    input Integer index = -1    "negative indices will not be printed";
    output String str;
  protected
    Integer s = StrongComponent.size(comp, true);
    String indexStr = if index > 0 then " " + intString(index) else "";
    array<ComponentRef> names;
  algorithm
    str := match comp

      case SINGLE_COMPONENT() algorithm
        str := StringUtil.headline_3("BLOCK" + indexStr + ": Single Strong Component (status = " + Solve.statusString(comp.status) + ", size = " + intString(s) + ")");
        str := str + "### Variable:\n" + Variable.toString(Pointer.access(comp.var), "\t") + "\n";
        str := str + "### Equation:\n" + Equation.toString(Pointer.access(comp.eqn), "\t") + "\n";
      then str;

      case MULTI_COMPONENT() algorithm
        str := StringUtil.headline_3("BLOCK" + indexStr + ": Multi Strong Component (status = " + Solve.statusString(comp.status) + ", size = " + intString(s) + ")");
        str := str + "### Variables:\n";
        str := str + List.toString(comp.vars, function Slice.toString(func = BVariable.pointerToString, maxLength = 10), List.Style.NEWLINE_TAB);
        str := str + "\n### Equation:\n" + Slice.toString(comp.eqn, function Equation.pointerToString(str = "\t")) + "\n";
      then str;

      case SLICED_COMPONENT() algorithm
        str := if index == -2 then "" else StringUtil.headline_3("BLOCK" + indexStr + ": Sliced Component (status = " + Solve.statusString(comp.status) + ", size = " + intString(s) + ")");
        str := str + "### Variable:\n\t" + ComponentRef.toString(comp.var_cref) + "\n";
        str := str + "### Equation:\n" + Slice.toString(comp.eqn, function Equation.pointerToString(str = "\t")) + "\n";
      then str;

      case RESIZABLE_COMPONENT() algorithm
        str := StringUtil.headline_3("BLOCK" + indexStr + ": Resizable Component (status = " + Solve.statusString(comp.status) + ", size = " + intString(s) + ")");
        str := str + "### Variable:\n\t" + ComponentRef.toString(comp.var_cref) + "\n";
        str := str + "### Equation:\n" + Equation.pointerToString(Slice.getT(comp.eqn), "\t") + "\n";
      then str;

      case ENTWINED_COMPONENT() algorithm
        str := StringUtil.headline_3("BLOCK" + indexStr + ": Entwined Component (status = Solve.EXPLICIT, size = " + intString(s) + ")");
        names := listArray(list(Equation.getEqnName(listHead(getEquations(slice))) for slice in comp.entwined_slices));
        str := str + "call order: " + List.toString(list(names[i + 1] for i in comp.call_order), ComponentRef.toString, List.Style.FLAT_CURLY_SHORT) + "\n";
        if isSome(comp.periodic_order) then
          str := str + "periodic order: " + PeriodicOrder.toString(Util.getOption(comp.periodic_order)) + "\n";
        end if;
        str := str + List.toString(comp.entwined_slices, function toString(index = -2), List.Style.NONE);
      then str;

      case GENERIC_COMPONENT() algorithm
        str := StringUtil.headline_3("BLOCK" + indexStr + ": Generic Component (status = Solve.EXPLICIT, size = " + intString(s) + ")");
        str := str + "### Variable:\n\t" + ComponentRef.toString(comp.var_cref) + "\n";
        str := str + "### Equation:\n" + Slice.toString(comp.eqn, function Equation.pointerToString(str = "\t")) + "\n";
      then str;

      case ALGEBRAIC_LOOP() algorithm
        str := StringUtil.headline_3("BLOCK" + indexStr + ": Algebraic Loop (Linear = " + boolString(comp.linear) + ", Mixed = " + boolString(comp.mixed) + ", Homotopy = " + boolString(comp.homotopy) + ", size = " + intString(s) + ")");
        str := str + Tearing.toString(comp.strict, "Strict Tearing Set");
        if isSome(comp.casual) then
          str := str + Tearing.toString(Util.getOption(comp.casual), "Casual Tearing Set");
        end if;
      then str;

      case ALIAS() algorithm
        str := "--- Alias of " + AliasInfo.toString(comp.aliasInfo) + " ---\n" + toString(comp.original, index);
      then str;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end toString;

  uniontype CountCollector
    record COUNT_COLLECTOR
      Integer single_scalar;
      Integer single_array;
      Integer single_record;
      Integer multi_algorithm;
      Integer multi_when;
      Integer multi_if;
      Integer multi_tpl;
      Integer resizable_for;
      Integer generic_for;
      Integer entwined_for;
      Integer loop_lin;
      Integer loop_nlin;
    end COUNT_COLLECTOR;
  end CountCollector;

  function strongComponentInfo
    input output StrongComponent comp;
    input Pointer<CountCollector> collector_ptr;
  protected
    CountCollector collector = Pointer.access(collector_ptr);
  algorithm
    () := match comp
      case SINGLE_COMPONENT() algorithm
        () := match Pointer.access(comp.eqn)
          case Equation.SCALAR_EQUATION() algorithm collector.single_scalar := collector.single_scalar + 1; Pointer.update(collector_ptr, collector); then ();
          case Equation.ARRAY_EQUATION()  algorithm collector.single_array := collector.single_array + 1; Pointer.update(collector_ptr, collector);   then ();
          case Equation.RECORD_EQUATION() algorithm collector.single_record := collector.single_record + 1; Pointer.update(collector_ptr, collector); then ();
          else                            algorithm Error.addCompilerWarning("Cannot classify strong component:\n" + toString(comp) + "\n");          then ();
        end match;
      then ();

      case MULTI_COMPONENT() algorithm
        () := match Pointer.access(Slice.getT(comp.eqn))
          case Equation.ALGORITHM()       algorithm collector.multi_algorithm := collector.multi_algorithm + 1; Pointer.update(collector_ptr, collector); then ();
          case Equation.WHEN_EQUATION()   algorithm collector.multi_when := collector.multi_when + 1; Pointer.update(collector_ptr, collector);           then ();
          case Equation.IF_EQUATION()     algorithm collector.multi_if := collector.multi_if + 1; Pointer.update(collector_ptr, collector);               then ();
          case Equation.RECORD_EQUATION() algorithm collector.multi_tpl := collector.multi_tpl + 1; Pointer.update(collector_ptr, collector);             then ();
          else                            algorithm Error.addCompilerWarning("Cannot classify strong component:\n" + toString(comp) + "\n");              then ();
        end match;
      then ();

      case SLICED_COMPONENT() algorithm
        () := match Pointer.access(Slice.getT(comp.eqn))
          case Equation.SCALAR_EQUATION() algorithm collector.single_scalar := collector.single_scalar + 1; Pointer.update(collector_ptr, collector); then ();
          case Equation.ARRAY_EQUATION()  algorithm collector.single_array := collector.single_array + 1; Pointer.update(collector_ptr, collector);   then ();
          case Equation.RECORD_EQUATION() algorithm collector.single_record := collector.single_record + 1; Pointer.update(collector_ptr, collector); then ();
          else                            algorithm Error.addCompilerWarning("Cannot classify strong component:\n" + toString(comp) + "\n");          then ();
        end match;
      then ();

      case RESIZABLE_COMPONENT()                algorithm collector.resizable_for := collector.resizable_for +1; Pointer.update(collector_ptr, collector);  then ();
      case GENERIC_COMPONENT()                  algorithm collector.generic_for := collector.generic_for + 1; Pointer.update(collector_ptr, collector);     then ();
      case ENTWINED_COMPONENT()                 algorithm collector.entwined_for := collector.entwined_for + 1; Pointer.update(collector_ptr, collector);   then ();
      case ALGEBRAIC_LOOP() guard(comp.linear)  algorithm collector.loop_lin := collector.loop_lin + 1; Pointer.update(collector_ptr, collector);           then ();
      case ALGEBRAIC_LOOP()                     algorithm collector.loop_nlin := collector.loop_nlin + 1; Pointer.update(collector_ptr, collector);         then ();
      case ALIAS()                              algorithm strongComponentInfo(comp.original, collector_ptr);                                                then ();
      else                                      algorithm Error.addCompilerWarning("Cannot classify strong component:\n" + toString(comp) + "\n");          then ();
    end match;
  end strongComponentInfo;

  function hash
    "only hashes basic types, isEqual is used to differ between sliced/entwined loops"
    input StrongComponent comp;
    output Integer i;
  algorithm
    i := match comp
      case SINGLE_COMPONENT()   then hashVarEqn(BVariable.hash(comp.var), comp.eqn);
      case MULTI_COMPONENT()    then Equation.hash(Slice.getT(comp.eqn));
      case SLICED_COMPONENT()   then hashVarEqn(ComponentRef.hash(comp.var_cref), Slice.getT(comp.eqn));
      case RESIZABLE_COMPONENT()then hashVarEqn(ComponentRef.hash(comp.var_cref), Slice.getT(comp.eqn));
      case GENERIC_COMPONENT()  then Equation.hash(Slice.getT(comp.eqn));
      case ENTWINED_COMPONENT() then sum(hash(sub_comp) for sub_comp in comp.entwined_slices);
      case ALGEBRAIC_LOOP()     then Tearing.hash(comp.strict);
      case ALIAS()              then AliasInfo.hash(comp.aliasInfo);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end hash;

  function hashVarEqn
    "Continues the hash of the variable with the equation name. The sum of
    both hashes is the same for x1 = f($RES_2) and x2 = f($RES_1)."
    input Integer var_hash;
    input Pointer<Equation> eqn;
    output Integer i = ComponentRef.hashContinue(Equation.getEqnName(eqn), false, var_hash);
  end hashVarEqn;

  function isEqual
    input StrongComponent comp1;
    input StrongComponent comp2;
    output Boolean b;
  algorithm
    b := match(comp1, comp2)
      case (SINGLE_COMPONENT(), SINGLE_COMPONENT())       then BVariable.equalName(comp1.var, comp2.var) and Equation.isEqualPtr(comp1.eqn, comp2.eqn);
      case (MULTI_COMPONENT(), MULTI_COMPONENT())         then Equation.isEqualPtr(Slice.getT(comp1.eqn), Slice.getT(comp2.eqn));
      case (SLICED_COMPONENT(), SLICED_COMPONENT())       then ComponentRef.isEqual(comp1.var_cref, comp2.var_cref) and Slice.isEqual(comp1.eqn, comp2.eqn, Equation.isEqualPtr);
      case (RESIZABLE_COMPONENT(), RESIZABLE_COMPONENT()) then ComponentRef.isEqual(comp1.var_cref, comp2.var_cref) and Slice.isEqual(comp1.eqn, comp2.eqn, Equation.isEqualPtr);
      case (GENERIC_COMPONENT(), GENERIC_COMPONENT())     then Slice.isEqual(comp1.eqn, comp2.eqn, Equation.isEqualPtr);
      case (ENTWINED_COMPONENT(), ENTWINED_COMPONENT())   then List.isEqualOnTrue(comp1.entwined_slices, comp2.entwined_slices, isEqual);
      case (ALGEBRAIC_LOOP(), ALGEBRAIC_LOOP())           then Tearing.isEqual(comp1.strict, comp2.strict);
      case (ALIAS(), ALIAS())                             then AliasInfo.isEqual(comp1.aliasInfo, comp2.aliasInfo);
      else false;
    end match;
  end isEqual;

  function size
    input StrongComponent comp;
    input Boolean resize;
    output Integer s;
  algorithm
    s := match comp
      case SINGLE_COMPONENT()     then Equation.size(comp.eqn, resize);
      case MULTI_COMPONENT()      then Slice.size(comp.eqn, function Equation.size(resize = resize));
      case SLICED_COMPONENT()     then Slice.size(comp.eqn, function Equation.size(resize = resize));
      case RESIZABLE_COMPONENT()  then Slice.size(comp.eqn, function Equation.size(resize = resize));
      case GENERIC_COMPONENT()    then Slice.size(comp.eqn, function Equation.size(resize = resize));
      case ENTWINED_COMPONENT()   then sum(StrongComponent.size(c, resize) for c in comp.entwined_slices);
      case ALGEBRAIC_LOOP()       then Tearing.size(comp.strict, resize);
      case ALIAS()                then StrongComponent.size(comp.original, resize);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed. Cannot determine size of strong component:\n" + toString(comp) + "\n"});
      then fail();
    end match;
  end size;

  function removeAlias
    input output StrongComponent comp;
  algorithm
    comp := match comp
      case ALIAS() then comp.original;
      else comp;
    end match;
  end removeAlias;

  function solvesInsideReduction
    "true if a scalar for-equation is solved for a cref with a whole dimension, e.g. x[i, :] for
    y[i] = sum(x[i, j] for j in 1:n) matched to x[i, 1], or for an unsubscripted array, e.g. v[i].m
    for v[i].mb = sum(v[i].m) matched to v[i].m[1]. The cref does not determine the solved
    elements, they have to be solved one by one. A whole dimension of an array equation inside
    the for-equation, e.g. a[i, :] = b * i, determines them."
    input Pointer<Equation> eqn_ptr;
    input ComponentRef cref;
    output Boolean b;
  algorithm
    b := match Pointer.access(eqn_ptr)
      local
        Equation body;
      // a size one array equation, e.g. a[i, :] = b[1:1, i], determines the elements as well
      case Equation.FOR_EQUATION(body = {body}) then Equation.size(Pointer.create(body)) == 1
        and not Type.isArray(Equation.getType(body))
        and Type.isArray(ComponentRef.getSubscriptedType(cref, true));
      else false;
    end match;
  end solvesInsideReduction;

  function createPseudoSlice
    input Integer var_arr_idx;
    input Integer eqn_arr_idx;
    input ComponentRef cref_to_solve;
    input list<Integer> eqn_scal_indices;
    input array<Integer> eqn_to_var;
    input EquationPointers eqns;
    input Adjacency.Mapping mapping;
    input Boolean independent = false   "true if scalar equations can be solved in any order";
    output StrongComponent comp;
  protected
    Pointer<Variable> var_ptr;
    Pointer<Equation> eqn_ptr;
    Integer first_var, var_size, first_eqn, eqn_size;
    Slice<VariablePointer>var_slice;
    Slice<EquationPointer>eqn_slice;
    list<Integer> var_scal_indices;
    UnorderedMap<ComponentRef, EvalOrder> order;
  algorithm
    // get and save sliced variable and equation
    var_ptr := BVariable.getVarPointer(cref_to_solve, sourceInfo());
    eqn_ptr := EquationPointers.getEqnAt(eqns, eqn_arr_idx);
    (first_var, var_size) := mapping.var_AtS[var_arr_idx];
    (first_eqn, eqn_size) := mapping.eqn_AtS[eqn_arr_idx];
    var_scal_indices := list(eqn_to_var[e] for e in eqn_scal_indices);

    // check if the full variable occurs and its independent
    if independent and Equation.isArrayEquation(eqn_ptr) and listLength(eqn_scal_indices) == eqn_size and listLength(var_scal_indices) == var_size then
      var_slice := Slice.SLICE(var_ptr, {});
      eqn_slice := Slice.SLICE(eqn_ptr, {});
    else
      var_slice := Slice.SLICE(var_ptr, list(idx - first_var for idx in var_scal_indices));
      eqn_slice := Slice.SLICE(eqn_ptr, list(idx - first_eqn for idx in eqn_scal_indices));
    end if;

    // check if it is a resizable component. a variable inside a reduction can only be solved as a slice
    order := Resizable.detect(Pointer.access(eqn_ptr), cref_to_solve);
    if not List.any(UnorderedMap.valueList(order), Resizable.orderFailed) and listLength(eqn_scal_indices) == eqn_size
       and not solvesInsideReduction(eqn_ptr, cref_to_solve) then
      comp := RESIZABLE_COMPONENT(
        var_cref  = subscriptConstantDimensions(cref_to_solve, var_slice, eqn_slice),
        var       = var_slice,
        eqn       = eqn_slice,
        order     = order,
        status    = NBSolve.Status.UNPROCESSED);
    else
      comp := createSliceOrSingle(cref_to_solve, var_slice, eqn_slice);
    end if;
  end createPseudoSlice;

  function createPseudoEntwined
    "uses the first call order with a periodic order, otherwise the last one"
    input list<list<Integer>> candidates "valid call orders of the same scalar equations";
    input array<Integer> eqn_to_var;
    input Mapping mapping;
    input VariablePointers vars;
    input EquationPointers eqns;
    input list<SuperNode> nodes;
    output StrongComponent entwined;
  protected
    UnorderedMap<Integer, Integer> bucket_map = UnorderedMap.new<Integer>(Util.id, intEq);
    UnorderedMap<Integer, ComponentRef> cref_map = UnorderedMap.new<ComponentRef>(Util.id, intEq);
    Option<StrongComponent> opt_entwined = NONE();
    list<Integer> eqn_indices = listHead(candidates);
  algorithm
    // collect the buckets and their crefs to solve for, one equation can have buckets for different crefs
    for node in nodes loop
      () := match node
        case SuperNode.ARRAY_BUCKET() algorithm
          UnorderedMap.add(node.index, node.cref_to_solve, cref_map);
          for i in node.eqn_indices loop
            UnorderedMap.add(i, node.index, bucket_map);
          end for;
        then ();
        else ();
      end match;
    end for;
    for order in candidates loop
      opt_entwined := tryPseudoEntwined(order, eqn_to_var, mapping, vars, eqns, bucket_map, cref_map);
      if hasPeriodicOrder(opt_entwined) then break; end if;
    end for;
    if isNone(opt_entwined) then
      Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed because the order of the entwined equations could not be resolved for every size of the resizable arrays:\n"
        + stringDelimitList(list(Equation.pointerToString(EquationPointers.getEqnAt(eqns, e), "\t") for e in List.unique(list(mapping.eqn_StA[i] for i in eqn_indices))), "\n")});
      fail();
    end if;
    SOME(entwined) := opt_entwined;
  end createPseudoEntwined;

  function hasPeriodicOrder
    input Option<StrongComponent> comp;
    output Boolean b;
  algorithm
    b := match comp
      case SOME(ENTWINED_COMPONENT(periodic_order = SOME(_))) then true;
      else false;
    end match;
  end hasPeriodicOrder;

  function tryPseudoEntwined
    "the entwined component for the scalar equations in call order, none if it has resizable
    equations but no periodic order. equations with a cref to solve become slices."
    input list<Integer> eqn_indices;
    input array<Integer> eqn_to_var;
    input Mapping mapping;
    input VariablePointers vars;
    input EquationPointers eqns;
    input UnorderedMap<Integer, Integer> bucket_map "the array bucket of a scalar equation";
    input UnorderedMap<Integer, ComponentRef> cref_map "the cref to solve for of an array bucket";
    output Option<StrongComponent> entwined = NONE();
  protected
    UnorderedMap<Integer, Slice.IntLst> elem_map = UnorderedMap.new<Slice.IntLst>(Util.id, intEq);
    UnorderedMap<Integer, Slice.IntLst> bucket_elem_map = UnorderedMap.new<Slice.IntLst>(Util.id, intEq);
    UnorderedMap<Integer, Integer> pos_map = UnorderedMap.new<Integer>(Util.id, intEq);
    Integer eqn_arr_idx, var_arr_idx, bucket, pos;
    Slice.IntLst scal_indices;
    list<StrongComponent> entwined_slices = {};
    list<Integer> slice_eqns = {};
    list<Slice.IntLst> slice_indices = {};
    Option<PeriodicOrder> periodic_order;
    list<Integer> call_order;
  algorithm
    // collect individual buckets again
    for idx in eqn_indices loop
      if UnorderedMap.contains(idx, bucket_map) then
        bucket := UnorderedMap.getSafe(idx, bucket_map, sourceInfo());
        UnorderedMap.add(bucket, idx :: UnorderedMap.getOrDefault(bucket, bucket_elem_map, {}), bucket_elem_map);
      else
        UnorderedMap.add(mapping.eqn_StA[idx], idx :: UnorderedMap.getOrDefault(mapping.eqn_StA[idx], elem_map, {}), elem_map);
      end if;
    end for;

    // create individual slices (array bucket → slice component, scalar → scalar component)
    // the calls of a slice consume its indices in order, see the call order below
    for tpl in UnorderedMap.toList(elem_map) loop
      (eqn_arr_idx, scal_indices) := tpl;
      scal_indices := listReverse(scal_indices);
      entwined_slices := createPseudoScalar(scal_indices, eqn_to_var, mapping, vars, eqns) :: entwined_slices;
      slice_eqns := eqn_arr_idx :: slice_eqns;
      slice_indices := scal_indices :: slice_indices;
    end for;
    for tpl in UnorderedMap.toList(bucket_elem_map) loop
      (bucket, scal_indices) := tpl;
      scal_indices := listReverse(scal_indices);
      eqn_arr_idx := mapping.eqn_StA[listHead(scal_indices)];
      var_arr_idx := mapping.var_StA[eqn_to_var[listHead(scal_indices)]];
      entwined_slices := createPseudoSlice(var_arr_idx, eqn_arr_idx, UnorderedMap.getSafe(bucket, cref_map, sourceInfo()), scal_indices, eqn_to_var, eqns, mapping) :: entwined_slices;
      slice_eqns := eqn_arr_idx :: slice_eqns;
      slice_indices := scal_indices :: slice_indices;
    end for;

    pos := 0;
    for indices in slice_indices loop
      for idx in indices loop
        UnorderedMap.add(idx, pos, pos_map);
      end for;
      pos := pos + 1;
    end for;

    // create scalar call order for fallback
    call_order := list(UnorderedMap.getSafe(idx, pos_map, sourceInfo()) for idx in eqn_indices);

    periodic_order := PeriodicOrder.fromCalls(eqn_indices, entwined_slices, pos_map, mapping);
    // the order of the scalar calls only holds for the analysis sizes of resizable arrays
    if isNone(periodic_order) and List.any(list(EquationPointers.getEqnAt(eqns, e) for e in slice_eqns), Equation.isResizable) then
      return;
    end if;
    entwined := SOME(ENTWINED_COMPONENT(entwined_slices, call_order, periodic_order));
  end tryPseudoEntwined;

  function createAlias
    input BPartition.Kind kind;
    input Integer partitionIndex;
    input Pointer<Integer> index_ptr;
    input StrongComponent orig_comp;
    output StrongComponent alias_comp;
  algorithm
    alias_comp := ALIAS(ALIAS_INFO(kind, partitionIndex, Pointer.access(index_ptr)), orig_comp);
    Pointer.update(index_ptr, Pointer.access(index_ptr) + 1);
  end createAlias;

  function createPseudoEntwinedIndices
    input array<list<Integer>> entwined_indices;
    input EquationPointers eqns;
    input Adjacency.Mapping mapping;
    output list<tuple<Pointer<Equation>, Integer>> flat_tpl_indices = {};
  protected
    Integer arr_idx, first_idx;
    array<Integer> eqn_StA        "safe access with iterated integer (void pointer)";
  algorithm
    for tmp in entwined_indices loop
      for scal_idx in tmp loop
        eqn_StA := mapping.eqn_StA;
        arr_idx := eqn_StA[scal_idx];
        (first_idx, _) := mapping.eqn_AtS[arr_idx];
        flat_tpl_indices := (EquationPointers.getEqnAt(eqns, arr_idx), scal_idx-first_idx) :: flat_tpl_indices;
      end for;
    end for;
    flat_tpl_indices := listReverse(flat_tpl_indices);
  end createPseudoEntwinedIndices;

  type DAEType = enumeration(UNPROCESSED, INNER, RESIDUAL);

  function sortDAEModeComponents
    input output Option<array<StrongComponent>> comps;
    input VariablePointers variables;
    input Pointer<Integer> uniqueIndex;
  protected
    list<StrongComponent> residuals = {}, inners = {};
    // used to determine if a sliced equation will be handled as residual or as inner
    UnorderedSet<ComponentRef> slice_set = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
    UnorderedSet<ComponentRef> residual_set = UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
  algorithm
    comps := match comps
        local
          array<StrongComponent> original;
          array<Boolean> solves_state;

      case SOME(original) algorithm
        solves_state := markStateComponents(original);
        for i in 1:arrayLength(original) loop
          (residuals, inners) := sortDAEModeComponent(original[i], residuals, inners, variables, uniqueIndex, slice_set, solves_state[i], residual_set);
        end for;

        /* order of inners matters */
        comps := SOME(listArray(listAppend(listReverse(inners), residuals)));
      then comps;

      else comps;
    end match;
  end sortDAEModeComponents;

  function markStateComponents
    "Marks the components that solve state derivatives. Components that solve other slices
    of the same variable or equation are also marked: a residual always has all elements
    of the equation, and an unknown of the DAE solver all elements of the variable."
    input array<StrongComponent> comps;
    output array<Boolean> marked = arrayCreate(arrayLength(comps), false);
  protected
    UnorderedMap<ComponentRef, Integer> first_users = UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
    array<Integer> parents = listArray(List.intRange(arrayLength(comps)));
    list<Pointer<Variable>> vars;
    Integer root;
  algorithm
    for i in 1:arrayLength(comps) loop
      vars := getVariables(comps[i]);
      root := i;
      // a single component solves the whole variable and equation
      if not isSingleComponent(comps[i]) then
        for var in vars loop
          root := mergeSets(root, UnorderedMap.tryAdd(BVariable.getVarName(var), i, first_users), parents, marked);
        end for;
        for eqn in getEquations(comps[i]) loop
          root := mergeSets(root, UnorderedMap.tryAdd(Equation.getEqnName(eqn), i, first_users), parents, marked);
        end for;
      end if;
      if not marked[root] and List.any(vars, BVariable.isStateDerivative) then
        arrayUpdate(marked, root, true);
      end if;
    end for;

    for i in 1:arrayLength(comps) loop
      arrayUpdate(marked, i, marked[findRoot(i, parents)]);
    end for;
  end markStateComponents;

  function mergeSets
    input output Integer root;
    input Integer other;
    input array<Integer> parents;
    input array<Boolean> marked;
  protected
    Integer other_root = findRoot(other, parents);
  algorithm
    if other_root <> root then
      arrayUpdate(parents, root, other_root);
      arrayUpdate(marked, other_root, marked[root] or marked[other_root]);
      root := other_root;
    end if;
  end mergeSets;

  function findRoot
    input Integer index;
    input array<Integer> parents;
    output Integer root = index;
  algorithm
    while parents[root] <> root loop
      arrayUpdate(parents, root, parents[parents[root]]);
      root := parents[root];
    end while;
  end findRoot;

  function sortDAEModeComponent
    input StrongComponent comp;
    input output list<StrongComponent> residuals;
    input output list<StrongComponent> inners;
    input VariablePointers variables;
    input Pointer<Integer> uniqueIndex;
    input UnorderedSet<ComponentRef> slice_set;
    input Boolean solves_state "see markStateComponents";
    input UnorderedSet<ComponentRef> residual_set "equations that are already residuals";
  protected
    list<StrongComponent> new_residuals;
    DAEType dae_type;
  algorithm
    // like the old backend, equations that do not solve state derivatives are solved explicitly
    // before the residuals, e.g. atan2 is not continuous for the DAE solver
    if Flags.getConfigBool(Flags.CAUSALIZE_DAE_MODE) and not isAlgebraicLoop(comp) and not isDiscrete(comp)
       and not solves_state then
      inners := comp :: inners;
      return;
    end if;

    // discrete equations are inner equations, the DAE solver evaluates them at events
    if isDiscrete(comp) and not isAlgebraicLoop(comp) then
      inners := comp :: inners;
      return;
    end if;

    (new_residuals, dae_type) := match comp
      // single equation fully solved for single variable (not neccessarily scalar)
      case SINGLE_COMPONENT() algorithm
        (new_residuals, dae_type) := singleDAEModeComponent(comp.eqn, variables, uniqueIndex);
      then (new_residuals, dae_type);

      case _ guard(solves_state) algorithm
        (new_residuals, dae_type) := stateDAEModeComponent(comp, variables, uniqueIndex, residual_set);
      then (new_residuals, dae_type);

      case MULTI_COMPONENT() algorithm
        (new_residuals, dae_type) := slicedDAEModeComponent(comp.vars, {comp.eqn}, variables, uniqueIndex, slice_set);
      then (new_residuals, dae_type);

      case SLICED_COMPONENT() algorithm
        // this will always result in inner equation for now as either eqn or var are sliced
        // -> in the future improve this
        (new_residuals, dae_type) := slicedDAEModeComponent({comp.var}, {comp.eqn}, variables, uniqueIndex, slice_set);
      then (new_residuals, dae_type);

      case RESIZABLE_COMPONENT() algorithm
        (new_residuals, dae_type) := slicedDAEModeComponent({comp.var}, {comp.eqn}, variables, uniqueIndex, slice_set);
      then (new_residuals, dae_type);

      case GENERIC_COMPONENT() algorithm
        (new_residuals, dae_type) := slicedDAEModeComponent({comp.var}, {comp.eqn}, variables, uniqueIndex, slice_set);
      then (new_residuals, dae_type);

      case ALGEBRAIC_LOOP() algorithm
        (new_residuals, dae_type) := slicedDAEModeComponent(comp.strict.iteration_vars, comp.strict.residual_eqns, variables, uniqueIndex, slice_set);
      then (new_residuals, dae_type);

      else ({}, DAEType.INNER);
    end match;

    if dae_type == DAEType.RESIDUAL then
      // add residuals
      residuals := listAppend(new_residuals, residuals);
    elseif dae_type == DAEType.INNER then
      // add original to inners
      inners := comp :: inners;
    end if;
  end sortDAEModeComponent;

  function stateDAEModeComponent
    input StrongComponent comp;
    input VariablePointers variables;
    input Pointer<Integer> uniqueIndex;
    input UnorderedSet<ComponentRef> residual_set;
    output list<StrongComponent> new_residuals = {};
    output DAEType dae_type = DAEType.RESIDUAL;
  protected
    list<StrongComponent> eqn_residuals;
    ComponentRef eqn_name;
  algorithm
    for eqn in getEquations(comp) loop
      eqn_name := Equation.getEqnName(eqn);
      if not UnorderedSet.contains(eqn_name, residual_set) then
        (eqn_residuals, dae_type) := singleDAEModeComponent(eqn, variables, uniqueIndex);
        if dae_type == DAEType.INNER then
          new_residuals := {};
          return;
        end if;
        UnorderedSet.add(eqn_name, residual_set);
        new_residuals := listAppend(eqn_residuals, new_residuals);
      end if;
    end for;
  end stateDAEModeComponent;

  function slicedDAEModeComponent
    input list<Slice<Pointer<Variable>>> var_slices;
    input list<Slice<Pointer<Equation>>> eqn_slices;
    input VariablePointers variables;
    input Pointer<Integer> uniqueIndex;
    input UnorderedSet<ComponentRef> slice_set;
    output list<StrongComponent> new_residuals;
    output DAEType dae_type = DAEType.RESIDUAL;
  protected
    Pointer<Equation> eqn;
    ComponentRef eqn_name;
    list<list<StrongComponent>> acc_new_residuals = {};
  algorithm
    if List.all(var_slices, isWholeVariable) then
      for eqn_slice in eqn_slices loop
        eqn       := Slice.getT(eqn_slice);
        eqn_name  := Equation.getEqnName(eqn);
        if isWholeEquation(eqn_slice) and not UnorderedSet.contains(eqn_name, slice_set) then
          // unsliced equation in multi component / equation not found in map
          (new_residuals, dae_type) := singleDAEModeComponent(eqn, variables, uniqueIndex);
          if dae_type == DAEType.RESIDUAL then
            acc_new_residuals := new_residuals :: acc_new_residuals;
          elseif dae_type == DAEType.INNER then
            break;
          end if;
        else
          // this sliced equation cannot be made residual, add it to the map
          dae_type := DAEType.INNER;
          break;
        end if;
      end for;
    else
      dae_type := DAEType.INNER;
    end if;

    if dae_type == DAEType.INNER then
      for eqn_slice in eqn_slices loop
        eqn       := Slice.getT(eqn_slice);
        eqn_name  := Equation.getEqnName(eqn);
        UnorderedSet.add(eqn_name, slice_set);
      end for;
      new_residuals := {};
    else
      new_residuals := List.flatten(acc_new_residuals);
    end if;
  end slicedDAEModeComponent;

  function singleDAEModeComponent
    input Pointer<Equation> eqn_ptr;
    input VariablePointers variables;
    input Pointer<Integer> uniqueIndex;
    output list<StrongComponent> new_residuals;
    output DAEType dae_type = DAEType.RESIDUAL;
  protected
    Pointer<list<Pointer<Equation>>> new_eqns;
    UnorderedSet<VariablePointer> dummy_set;
    Equation eqn;
    list<Pointer<Equation>> eqns;
  algorithm
    new_eqns  := Pointer.create({});
    dummy_set := UnorderedSet.new(BVariable.hash, BVariable.equalName);
    eqn       := Inline.inlineRecordTupleArrayEquation(Pointer.access(eqn_ptr), Iterator.EMPTY(), variables, new_eqns, dummy_set, uniqueIndex, true);
    eqns      := Pointer.access(new_eqns);
    // create equation, deliberately use new pointer. allow creating residual to fail and add original strong component to inners
    eqns := if listEmpty(eqns) then {Pointer.create(eqn)} else eqns;
    (new_residuals, dae_type) := inlinedDAEModeComponent(eqns);
  end singleDAEModeComponent;

  function inlinedDAEModeComponent
    input list<Pointer<Equation>> eqns;
    output list<StrongComponent> comps = {};
    output DAEType dae_type = DAEType.UNPROCESSED;
  protected
    Pointer<Equation> new_eqn;
    StrongComponent new_comp;
  algorithm
    for eqn in eqns loop
      if Equation.isDiscrete(eqn) then
        // a discrete part is evaluated at events, make the whole equation inner
        dae_type := DAEType.INNER; break;
      else
        new_eqn := Equation.createResidual(eqn, NONE(), false, true);
        if Equation.isResidual(new_eqn) then
          // add to residuals
          new_comp := SINGLE_COMPONENT(Equation.getResidualVar(new_eqn), new_eqn, NBSolve.Status.UNPROCESSED);
          comps := new_comp :: comps;
          dae_type := DAEType.RESIDUAL;
        else
          // cannot make residuals for all, make whole equation inner for now
          // might not be neccessary --> needs further solving to get proper sub strong component
          dae_type := DAEType.INNER; break;
        end if;
      end if;
    end for;
  end inlinedDAEModeComponent;

  function fromSolvedEquationSlice
    "creates a strong component assuming the equation is already solved
    todo: if and when equations"
    input Slice<EquationPointer> eqn_slice;
    output StrongComponent comp;
  protected
    Pointer<Equation> eqn_ptr = Slice.getT(eqn_slice);
    Equation eqn = Pointer.access(eqn_ptr);
    IfEquationBody body;
    list<Subscript> subs;
    ComponentRef lhs_cref;
    function simpleSolvedEquation
      input Equation eqn;
      input Pointer<Equation> eqn_ptr;
      output StrongComponent comp;
    algorithm
      comp := match Equation.getLHS(eqn)
        local
          Expression lhs;
          Pointer<Variable> var_ptr;
        case SOME(lhs as Expression.CREF()) algorithm
          var_ptr := BVariable.getVarPointer(lhs.cref, sourceInfo());
          // an element of an array variable keeps its subscripts, e.g. p[2] in an if-equation branch
          comp := if BVariable.isArray(var_ptr) and not Type.isArray(Expression.typeOf(lhs))
            then SLICED_COMPONENT(lhs.cref, Slice.SLICE(var_ptr, {}), Slice.SLICE(eqn_ptr, {}), NBSolve.Status.EXPLICIT)
            else SINGLE_COMPONENT(var_ptr, eqn_ptr, NBSolve.Status.EXPLICIT);
        then comp;
        else MULTI_COMPONENT(Equation.getLHSVars(eqn), Slice.SLICE(eqn_ptr, {}), NBSolve.Status.EXPLICIT);
      end match;
    end simpleSolvedEquation;
  algorithm
    // a genuine partial slice of an array equation (e.g. one row of a torn
    // matrix-shaped subsystem, see NBTearing.scalarSlices) needs a
    // SLICED_COMPONENT, not a SINGLE_COMPONENT -- the latter's .eqn field is a
    // whole Pointer<Equation> with no room for which row this is, so every
    // slice of the same array equation previously collapsed to an identical
    // whole-array component, undercounting rows for the caller's adjacency/
    // sparsity build (e.g. NBJacobian.compJacobian, empty Jacobian columns).
    if not listEmpty(eqn_slice.indices) and Equation.isArrayEquation(eqn_ptr) and List.hasOneElement(eqn_slice.indices) then
      subs := Slice.indexToSubscripts(listHead(eqn_slice.indices), Equation.sizes(eqn_ptr));
      lhs_cref := ComponentRef.setSubscripts(subs, Expression.toCref(Util.getOption(Equation.getLHS(eqn))));
      comp := SLICED_COMPONENT(lhs_cref, Slice.SLICE(BVariable.getVarPointer(lhs_cref, sourceInfo()), {}), eqn_slice, NBSolve.Status.EXPLICIT);
    else
      comp := match eqn
        case Equation.SCALAR_EQUATION() then simpleSolvedEquation(eqn, eqn_ptr);
        case Equation.ARRAY_EQUATION()  then simpleSolvedEquation(eqn, eqn_ptr);
        case Equation.RECORD_EQUATION() then simpleSolvedEquation(eqn, eqn_ptr);
        case Equation.IF_EQUATION(body = body) algorithm
          if IfEquationBody.isSplit(body) then
            comp := SINGLE_COMPONENT(BVariable.getVarPointer(Expression.toCref(Util.getOption(Equation.getLHS(eqn))), sourceInfo()), eqn_ptr, NBSolve.Status.EXPLICIT);
          else
            comp := MULTI_COMPONENT(Equation.getLHSVars(eqn), Slice.SLICE(eqn_ptr, {}), NBSolve.Status.EXPLICIT);
          end if;
        then comp;
        case Equation.FOR_EQUATION()    then SLICED_COMPONENT(ComponentRef.EMPTY(), Slice.SLICE(Pointer.create(NBVariable.DUMMY_VARIABLE), {}), eqn_slice, NBSolve.Status.EXPLICIT);
        // ToDo: the other types
        else algorithm
          Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for:\n" + Slice.toString(eqn_slice, function Equation.pointerToString(str = ""))});
        then fail();
      end match;
    end if;
  end fromSolvedEquationSlice;

  function toSolvedEquation
    "creates a solved equation for an explicitly solved strong component.
    fails if it is not solved explicitly."
    input StrongComponent comp;
    output Pointer<Equation> eqn;
  algorithm
    eqn := match comp
      case SINGLE_COMPONENT(status = NBSolve.Status.EXPLICIT) then comp.eqn;
      case MULTI_COMPONENT(status = NBSolve.Status.EXPLICIT)  then Slice.getT(comp.eqn);
      case SLICED_COMPONENT(status = NBSolve.Status.EXPLICIT) then Slice.getT(comp.eqn);
      case GENERIC_COMPONENT()                                then Slice.getT(comp.eqn);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because strong component could not be
        solved explicitly:\n" + toString(comp)});
      then fail();
    end match;
  end toSolvedEquation;

  function collectCrefs
    "Collects dependent crefs in current comp and saves them in the
     unordered map. Saves both directions."
    input StrongComponent comp                                "strong component to be analyzed";
    input VariablePointers var_rep                            "scalarized variable representatives";
    input VariablePointers eqn_rep                            "scalarized equation representatives";
    input Mapping var_rep_mapping                             "index mapping for variable representatives";
    input Mapping eqn_rep_mapping                             "index mapping for equation representatives";
    input UnorderedMap<ComponentRef, list<ComponentRef>> map  "unordered map to save the dependencies";
    input UnorderedSet<ComponentRef> set                      "unordered set of array crefs to check for relevance (index lookup)";
    input JacobianType jacType                                "sets the context";
  algorithm
    () := match comp
      local
        Pointer<Equation> eqn_ptr;
        ComponentRef cref;
        list<ComponentRef> dependencies, loop_vars, tmp;
        list<tuple<ComponentRef, list<ComponentRef>>> scalarized_dependencies;
        Tearing strict;
        Equation eqn, body;
        Iterator iter;
        UnorderedSet<ComponentRef> deps_set;

      // sliced array equations - create all the single entries
      case SINGLE_COMPONENT() guard(Equation.isArrayEquation(comp.eqn)) algorithm
        dependencies := Equation.collectCrefs(Pointer.access(comp.eqn), function Slice.getDependentCrefCausalized(set = set), Expression.fakeMap);
        scalarized_dependencies := Slice.getDependentCrefsPseudoArrayCausalized(BVariable.getVarName(comp.var), dependencies);
        addScalarizedDependencies(scalarized_dependencies, map, jacType);
      then ();

      case SINGLE_COMPONENT() algorithm
        dependencies := Equation.collectCrefs(Pointer.access(comp.eqn), function Slice.getDependentCrefCausalized(set = set), Expression.fakeMap);
        dependencies := List.flatten(list(ComponentRef.scalarizeAll(dep, true) for dep in dependencies));
        deps_set := prepareDependencies(UnorderedSet.fromList(dependencies, ComponentRef.hash, ComponentRef.isEqual), map, jacType);
        updateDependencyMap(BVariable.getVarName(comp.var), deps_set, map);
      then ();

      case MULTI_COMPONENT() algorithm
        dependencies := Equation.collectCrefs(Pointer.access(Slice.getT(comp.eqn)), function Slice.getDependentCrefCausalized(set = set), Expression.fakeMap);
        dependencies := list(ComponentRef.stripIteratorSubscripts(dep) for dep in dependencies);
        dependencies := List.flatten(list(ComponentRef.scalarizeAll(dep, true) for dep in dependencies));
        deps_set := prepareDependencies(UnorderedSet.fromList(dependencies, ComponentRef.hash, ComponentRef.isEqual), map, jacType);
        for var in comp.vars loop
          for cref in ComponentRef.scalarizeAll(BVariable.getVarName(Slice.getT(var)), true) loop
            updateDependencyMap(cref, deps_set, map);
          end for;
        end for;
      then ();

      // resizable for equations - create all the single entries
      case RESIZABLE_COMPONENT() guard(Equation.isForEquation(Slice.getT(comp.eqn))) algorithm
        addForLoopDependencies(Pointer.access(Slice.getT(comp.eqn)), comp.eqn.indices, comp.var_cref, var_rep, eqn_rep, var_rep_mapping, eqn_rep_mapping, map, set, jacType);
      then ();

      // sliced for equations - create all the single entries
      case SLICED_COMPONENT() guard(Equation.isForEquation(Slice.getT(comp.eqn))) algorithm
        addForLoopDependencies(Pointer.access(Slice.getT(comp.eqn)), comp.eqn.indices, comp.var_cref, var_rep, eqn_rep, var_rep_mapping, eqn_rep_mapping, map, set, jacType);
      then ();

      // sliced array equations - create all the single entries
      case SLICED_COMPONENT() guard(Equation.isArrayEquation(Slice.getT(comp.eqn))) algorithm
        eqn := Pointer.access(Slice.getT(comp.eqn));
        dependencies := Equation.collectCrefs(eqn, function Slice.getDependentCrefCausalized(set = set), Expression.fakeMap);
        scalarized_dependencies := Slice.getDependentCrefsPseudoArrayCausalized(comp.var_cref, dependencies, comp.eqn.indices);
        addScalarizedDependencies(scalarized_dependencies, map, jacType);
      then ();

      // sliced regular equation.
      case SLICED_COMPONENT() algorithm
        eqn := Pointer.access(Slice.getT(comp.eqn));
        dependencies := Equation.collectCrefs(eqn, function Slice.getDependentCrefCausalized(set = set), Expression.fakeMap);
        dependencies := List.flatten(list(ComponentRef.scalarizeAll(dep, true) for dep in dependencies));
        deps_set := prepareDependencies(UnorderedSet.fromList(dependencies, ComponentRef.hash, ComponentRef.isEqual), map, jacType);
        updateDependencyMap(comp.var_cref, deps_set, map);
      then ();

      // sliced for equations - create all the single entries
      case GENERIC_COMPONENT() guard(Equation.isForEquation(Slice.getT(comp.eqn))) algorithm
        addForLoopDependencies(Pointer.access(Slice.getT(comp.eqn)), comp.eqn.indices, comp.var_cref, var_rep, eqn_rep, var_rep_mapping, eqn_rep_mapping, map, set, jacType);
      then ();

      case ALGEBRAIC_LOOP(strict = strict) algorithm
        // traverse residual equations and collect dependencies
        deps_set := UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual);
        for slice in strict.residual_eqns loop
          // ToDo: does this work properly for arrays?
          tmp := Equation.collectCrefs(Pointer.access(Slice.getT(slice)), function Slice.getDependentCrefCausalized(set = set), Expression.fakeMap);
          eqn_ptr := Slice.getT(slice);
          if Equation.isForEquation(eqn_ptr) then
            // if its a for equation get all dependencies corresponding to their residual.
            // we do not really care for order and assume full dependency anyway
            Equation.FOR_EQUATION(iter = iter, body = {body}) := Pointer.access(eqn_ptr);
            cref := Equation.getEqnName(eqn_ptr);
            scalarized_dependencies := Slice.getDependentCrefsPseudoForCausalized(
              cref, tmp, var_rep, eqn_rep, var_rep_mapping, eqn_rep_mapping,
              iter, Equation.size(eqn_ptr), slice.indices, true);
            tmp := List.flatten(list(Util.tuple22(tpl) for tpl in scalarized_dependencies));
          end if;
          for dep in tmp loop
            for scal in ComponentRef.scalarizeAll(dep, true) loop
              UnorderedSet.add(scal, deps_set);
            end for;
          end for;
        end for;
        deps_set := prepareDependencies(deps_set, map, jacType);

        // collect iteration loop vars
        loop_vars := list(BVariable.getVarName(Slice.getT(var)) for var in strict.iteration_vars);

        // traverse inner equations and collect loop vars and dependencies
        for i in 1:arrayLength(strict.innerEquations) loop
          // collect inner equation dependencies
          collectCrefs(strict.innerEquations[i], var_rep, eqn_rep, var_rep_mapping, eqn_rep_mapping, map, set, jacType);

          // collect inner loop variables
          loop_vars := listAppend(list(BVariable.getVarName(var) for var in getVariables(strict.innerEquations[i])), loop_vars);
        end for;

        // add all dependencies
        for cref in loop_vars loop
          updateDependencyMap(cref, deps_set, map);
        end for;

      then ();

      case ALIAS() algorithm
        collectCrefs(comp.original, var_rep, eqn_rep, var_rep_mapping, eqn_rep_mapping, map, set, jacType);
      then ();

      /* ToDo add the others and let else case fail! */

      else ();
    end match;
  end collectCrefs;

  function addScalarizedDependencies
    input list<tuple<ComponentRef, list<ComponentRef>>> scalarized_dependencies;
    input UnorderedMap<ComponentRef, list<ComponentRef>> map  "unordered map to save the dependencies";
    input JacobianType jacType                                "sets the context";
  protected
    ComponentRef cref;
    list<ComponentRef> dependencies;
    UnorderedSet<ComponentRef> deps_set;
  algorithm
    for tpl in listReverse(scalarized_dependencies) loop
      (cref, dependencies) := tpl;
      deps_set := prepareDependencies(UnorderedSet.fromList(dependencies, ComponentRef.hash, ComponentRef.isEqual), map, jacType);
      updateDependencyMap(cref, deps_set, map);
    end for;
  end addScalarizedDependencies;

  function addForLoopDependencies
    input Equation eqn;
    input list<Integer> indices;
    input ComponentRef var_cref;
    input VariablePointers var_rep                            "scalarized variable representatives";
    input VariablePointers eqn_rep                            "scalarized equation representatives";
    input Mapping var_rep_mapping                             "index mapping for variable representatives";
    input Mapping eqn_rep_mapping                             "index mapping for equation representatives";
    input UnorderedMap<ComponentRef, list<ComponentRef>> map  "unordered map to save the dependencies";
    input UnorderedSet<ComponentRef> set                      "unordered set of array crefs to check for relevance (index lookup)";
    input JacobianType jacType                                "sets the context";
  protected
    Iterator iter;
    Equation body;
    list<ComponentRef> dependencies;
    ComponentRef cref;
    list<tuple<ComponentRef, list<ComponentRef>>> scalarized_dependencies;
  algorithm
    try
      Equation.FOR_EQUATION(iter = iter, body = {body}) := eqn;
    else
      Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because the for-loop had more than one body equation:\n" + Equation.toString(eqn)});
      fail();
    end try;

    dependencies := Equation.collectCrefs(eqn, function Slice.getDependentCrefCausalized(set = set), Expression.fakeMap);
    if ComponentRef.isEmpty(var_cref) then
      SOME(Expression.CREF(cref = cref)) := Equation.getLHS(body);
    else
      cref := var_cref;
    end if;
    scalarized_dependencies := Slice.getDependentCrefsPseudoForCausalized(
      cref, dependencies, var_rep, eqn_rep, var_rep_mapping, eqn_rep_mapping,
      iter, Equation.size(Pointer.create(eqn)), indices, false);
    addScalarizedDependencies(scalarized_dependencies, map, jacType);
  end addForLoopDependencies;

  function addLoopJacobian
    input output StrongComponent comp;
    input Option<BackendDAE> jac;
  algorithm
    comp := match comp
      local
        Tearing strict;

      case ALGEBRAIC_LOOP(strict = strict) algorithm
        // ToDo: update linearity here
        strict.jac := jac;
        comp.strict := strict;
      then comp;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of wrong component: " + toString(comp)});
      then fail();
    end match;
  end addLoopJacobian;

  function getLoopResiduals
    input StrongComponent comp;
    output list<Pointer<Variable>> residuals;
  algorithm
    residuals := match comp
      case ALGEBRAIC_LOOP() then Tearing.getResidualVars(comp.strict);
      else {};
    end match;
  end getLoopResiduals;

  function getVariables
    input StrongComponent comp;
    output list<Pointer<Variable>> vars;
  algorithm
    vars := match comp
      case SINGLE_COMPONENT()     then {comp.var};
      case MULTI_COMPONENT()      then list(Slice.getT(v) for v in comp.vars);
      case SLICED_COMPONENT()     then {Slice.getT(comp.var)};
      case RESIZABLE_COMPONENT()  then {Slice.getT(comp.var)};
      case GENERIC_COMPONENT()    then {Slice.getT(comp.var)};
      case ENTWINED_COMPONENT()   then List.flatten(list(getVariables(slice) for slice in comp.entwined_slices));
      case ALGEBRAIC_LOOP()       then Tearing.getVariables(comp.strict);
      case ALIAS()                then getVariables(comp.original);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of wrong component: " + toString(comp)});
      then fail();
    end match;
  end getVariables;

  function getVariableCrefs
    input StrongComponent comp;
    output list<ComponentRef> var_crefs;
  algorithm
    var_crefs := match comp
      case SINGLE_COMPONENT()     then {BVariable.getVarName(comp.var)};
      case MULTI_COMPONENT()      then list(BVariable.getVarName(Slice.getT(v)) for v in comp.vars);
      case SLICED_COMPONENT() algorithm
        // EMPTY var_cref (NLS FOR residuals): use residual var for pder classification in fullToSparsity
        if ComponentRef.isEmpty(comp.var_cref) then
          try
            var_crefs := {BVariable.getVarName(Equation.getResidualVar(Slice.getT(comp.eqn)))};
          else
            var_crefs := {comp.var_cref};
          end try;
        else
          var_crefs := {comp.var_cref};
        end if;
      then var_crefs;
      case RESIZABLE_COMPONENT()  then {comp.var_cref};
      case GENERIC_COMPONENT()    then {comp.var_cref};
      case ENTWINED_COMPONENT()   then List.flatten(list(list(BVariable.getVarName(var) for var in getVariables(slice)) for slice in comp.entwined_slices));
      case ALGEBRAIC_LOOP()       then list(BVariable.getVarName(var) for var in Tearing.getVariables(comp.strict));
      case ALIAS()                then getVariableCrefs(comp.original);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of wrong component: " + toString(comp)});
      then fail();
    end match;
  end getVariableCrefs;

  function getSolvedCrefs
    "Like getVariableCrefs, but the variables of the inner equations of an
    algebraic loop keep the subscripts of the solved slices."
    input StrongComponent comp;
    output list<ComponentRef> crefs;
  algorithm
    crefs := match removeAlias(comp)
      local
        Tearing strict;
      case ALGEBRAIC_LOOP(strict = strict) then listAppend(
        List.flatten(list(sliceCrefs(var) for var in strict.iteration_vars)),
        List.flatten(list(getSolvedCrefs(c) for c in strict.innerEquations)));
      case c as RESIZABLE_COMPONENT() then pointCrefs(c.var_cref, c.eqn);
      case c as GENERIC_COMPONENT()   then pointCrefs(c.var_cref, c.eqn);
      else getVariableCrefs(comp);
    end match;
  end getSolvedCrefs;

  function pointCrefs
    "the elements a for-equation solves in single iterations (a slice of some iterations or
    a range of one), the cref with iterators otherwise"
    input ComponentRef cref;
    input Slice<EquationPointer> eqn_slice;
    output list<ComponentRef> crefs = {};
  protected
    Pointer<Equation> eqn = Slice.getT(eqn_slice);
    Iterator iter = Equation.getForIterator(Pointer.access(eqn));
    Integer size;
    list<Integer> indices = eqn_slice.indices;
    Option<UnorderedMap<ComponentRef, Expression>> values;
  algorithm
    if Iterator.isEmpty(iter) or Equation.size(eqn, true) <> Iterator.size(iter, true) then
      crefs := {cref};
      return;
    end if;
    size := Iterator.size(iter, true);
    if listEmpty(indices) and size == 1 then
      indices := {0};
    end if;
    if listEmpty(indices) or (listLength(indices) >= size and size > 1) then
      crefs := {cref};
      return;
    end if;
    for idx in List.unique(indices) loop
      values := Resizable.pointValues(iter, idx);
      if isNone(values) then
        crefs := {cref};
        return;
      end if;
      crefs := Resizable.bindCref(cref, Util.getOption(values)) :: crefs;
    end for;
  end pointCrefs;

  function sliceCrefs
    "the elements of a partial slice of an array variable, the variable name otherwise.
    Positions in resizable dimensions are counted from the nearer end (x[N - 1]), the
    name is kept if one is ambiguous."
    input Slice<VariablePointer> var_slice;
    output list<ComponentRef> crefs = {};
  protected
    Pointer<Variable> var_ptr = Slice.getT(var_slice);
    ComponentRef name = BVariable.getVarName(var_ptr);
    list<Dimension> dims = Type.arrayDims(Variable.typeOf(Pointer.access(var_ptr)));
    list<Integer> sizes = list(Dimension.size(d, true) for d in dims);
    list<Subscript> subs;
    Option<Expression> bound;
  algorithm
    if listEmpty(var_slice.indices) or listEmpty(sizes) or listLength(var_slice.indices) >= product(s for s in sizes) then
      crefs := {name};
      return;
    end if;
    for i in List.unique(var_slice.indices) loop
      subs := {};
      for tpl in List.zip3(listReverse(Slice.indexToLocation(i, sizes)), sizes, dims) loop
        bound := Resizable.rangeBound(Util.tuple31(tpl), Util.tuple32(tpl), Expression.INTEGER(1), Dimension.sizeExp(Util.tuple33(tpl)));
        if isNone(bound) then
          crefs := {name};
          return;
        end if;
        subs := Subscript.INDEX(Util.getOption(bound)) :: subs;
      end for;
      crefs := ComponentRef.mergeSubscripts(listReverse(subs), name, true, true) :: crefs;
    end for;
  end sliceCrefs;

  function getVarCref
    input StrongComponent comp;
    output ComponentRef var_cref;
  algorithm
    var_cref := match comp
      case SLICED_COMPONENT()     then comp.var_cref;
      case RESIZABLE_COMPONENT()  then comp.var_cref;
      case GENERIC_COMPONENT()    then comp.var_cref;
      case ALIAS()                then getVarCref(comp.original);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of wrong component: " + toString(comp)});
      then fail();
    end match;
  end getVarCref;

  function getEquations
    input StrongComponent comp;
    output list<Pointer<Equation>> eqns;
  algorithm
    eqns := match comp
      case SINGLE_COMPONENT()     then {comp.eqn};
      case MULTI_COMPONENT()      then {Slice.getT(comp.eqn)};
      case SLICED_COMPONENT()     then {Slice.getT(comp.eqn)};
      case RESIZABLE_COMPONENT()  then {Slice.getT(comp.eqn)};
      case GENERIC_COMPONENT()    then {Slice.getT(comp.eqn)};
      case ENTWINED_COMPONENT()   then List.flatten(list(getEquations(slice) for slice in comp.entwined_slices));
      case ALGEBRAIC_LOOP()       then Tearing.getResidualEqns(comp.strict); // + inner?
      case ALIAS()                then getEquations(comp.original);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of wrong component: " + toString(comp)});
      then fail();
    end match;
  end getEquations;

  function getResidualSlices
    "the slices of the residual equations of an algebraic loop, empty for other components"
    input StrongComponent comp;
    output list<Slice<EquationPointer>> slices;
  algorithm
    slices := match comp
      case ALGEBRAIC_LOOP() then comp.strict.residual_eqns;
      case ALIAS()          then getResidualSlices(comp.original);
      else {};
    end match;
  end getResidualSlices;

  function getSolveStatus
    input StrongComponent comp;
    output Solve.Status status;
  algorithm
    status := match comp
      case SINGLE_COMPONENT()     then comp.status;
      case MULTI_COMPONENT()      then comp.status;
      case SLICED_COMPONENT()     then comp.status;
      case RESIZABLE_COMPONENT()  then comp.status;
      case GENERIC_COMPONENT()    then NBSolve.Status.EXPLICIT;
      case ENTWINED_COMPONENT()   then NBSolve.Status.EXPLICIT;
      case ALGEBRAIC_LOOP()       then comp.status;
      case ALIAS()                then getSolveStatus(comp.original);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of wrong component: " + toString(comp)});
      then fail();
    end match;
  end getSolveStatus;

  function isDiscrete
    "checks if all equations are discrete"
    input StrongComponent comp;
    output Boolean b;
  algorithm
    b := match comp
      case SINGLE_COMPONENT()     then Equation.isDiscrete(comp.eqn);
      // mixed algorithms assign both discrete (e.g. $SEV_0) and continuous vars;
      // treat as discrete so Jacobian computation does not try to differentiate boolean assignments
      case MULTI_COMPONENT()      then Equation.isDiscrete(Slice.getT(comp.eqn)) or
        List.any(list(Slice.getT(v) for v in comp.vars), BVariable.isDiscrete);
      case SLICED_COMPONENT()     then Equation.isDiscrete(Slice.getT(comp.eqn));
      case RESIZABLE_COMPONENT()  then Equation.isDiscrete(Slice.getT(comp.eqn));
      case ENTWINED_COMPONENT()   then List.all(comp.entwined_slices, isDiscrete);
      case GENERIC_COMPONENT()    then Equation.isDiscrete(Slice.getT(comp.eqn));
      case ALGEBRAIC_LOOP()       then comp.mixed;
      case ALIAS()                then isDiscrete(comp.original);
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because of wrong component: " + toString(comp)});
      then fail();
    end match;
  end isDiscrete;

  function isDummy
    input StrongComponent comp;
    output Boolean b;
  algorithm
    b := match comp
      case SINGLE_COMPONENT() then Equation.isDummy(Pointer.access(comp.eqn));
      case MULTI_COMPONENT()  then Equation.isDummy(Pointer.access(Slice.getT(comp.eqn)));
      else false;
    end match;
  end isDummy;

  function isAlias
    input StrongComponent comp;
    output Boolean b;
  algorithm
    b := match comp
      case ALIAS() then true;
      else false;
    end match;
  end isAlias;

  function isSingleComponent
    input StrongComponent comp;
    output Boolean b;
  algorithm
    b := match removeAlias(comp)
      case SINGLE_COMPONENT() then true;
      else false;
    end match;
  end isSingleComponent;

  function isWholeSlice
    "true if the slices cover the whole variable and equation"
    input Slice<VariablePointer> var;
    input Slice<EquationPointer> eqn;
    output Boolean b = isWholeVariable(var) and isWholeEquation(eqn);
  end isWholeSlice;

  function isWholeVariable
    input Slice<VariablePointer> var;
    output Boolean b = Slice.isFull(var) or listLength(var.indices) == BVariable.size(Slice.getT(var));
  end isWholeVariable;

  function isWholeEquation
    input Slice<EquationPointer> eqn;
    output Boolean b = Slice.isFull(eqn) or listLength(eqn.indices) == Equation.size(Slice.getT(eqn));
  end isWholeEquation;

  function isAlgebraicLoop
    input StrongComponent comp;
    output Boolean b;
  algorithm
    b := match removeAlias(comp)
      case ALGEBRAIC_LOOP() then true;
      else false;
    end match;
  end isAlgebraicLoop;

  function setHomotopy
    input output StrongComponent comp;
    input Boolean homotopy;
  algorithm
    comp := match comp
      case ALGEBRAIC_LOOP() algorithm
        comp.homotopy := homotopy;
      then comp;
      else comp;
    end match;
  end setHomotopy;

  function createPseudoScalar
    input list<Integer> comp_indices;
    input array<Integer> eqn_to_var;
    input Adjacency.Mapping mapping;
    input VariablePointers vars;
    input EquationPointers eqns;
    output StrongComponent comp;
  algorithm
    comp := match comp_indices
      local
        Integer i, var_scal_idx, var_arr_idx;
        Pointer<Variable> var;
        Pointer<Equation> eqn;
        list<Slice<VariablePointer>> comp_vars;
        list<Slice<EquationPointer>> comp_eqns;
        Tearing tearingSet;
        Slice<VariablePointer> var_slice;
        Slice<EquationPointer> eqn_slice;
        Pointer<Boolean> homotopy = Pointer.create(false);
        ComponentRef resolved_cref;

      // Size 1 strong component
      // - case 1: sliced equation because of for-equation
      // - case 2: multi components for when/if and algorithm although its size 1
      // - case 3: single or sliced strong component
      case {i} algorithm
        var_scal_idx := eqn_to_var[i];
        var_arr_idx := mapping.var_StA[var_scal_idx];
        var := VariablePointers.getVarAt(vars, var_arr_idx);
        eqn := EquationPointers.getEqnAt(eqns, mapping.eqn_StA[i]);

        if Equation.isForEquation(eqn) then
          // - case 1: sliced equation because of for-equation
          try
            ({var_slice}, {eqn_slice}) := getLoopVarsAndEqns(comp_indices, eqn_to_var, mapping, vars, eqns);
          else
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because single indices did not turn out to be single components."});
            fail();
          end try;
          comp := SLICED_COMPONENT(VariablePointers.varSlice(vars, var_scal_idx, mapping.var_StA[var_scal_idx], mapping, true), var_slice, eqn_slice, NBSolve.Status.UNPROCESSED);
        elseif Equation.isCompound(eqn) then
          // - case 2: multi components for when/if and algorithm although its size 1
          if Equation.isAlgorithm(eqn) then
            // the variable can be one element of an array, if it is not an output
            ({var_slice}, _) := getLoopVarsAndEqns(comp_indices, eqn_to_var, mapping, vars, eqns);
          else
            var_slice := Slice.SLICE(var, {});
          end if;
          comp := MULTI_COMPONENT({var_slice}, Slice.SLICE(eqn, {}), NBSolve.Status.UNPROCESSED);
        else
          // - case 3: single or sliced strong component
          try
            ({var_slice}, {eqn_slice}) := getLoopVarsAndEqns(comp_indices, eqn_to_var, mapping, vars, eqns);
          else
            Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed because single indices did not turn out to be single components."});
            fail();
          end try;
          comp := createSliceOrSingle(VariablePointers.varSlice(vars, var_scal_idx, mapping.var_StA[var_scal_idx], mapping, true), var_slice, eqn_slice);
        end if;
      then comp;

      // Size > 1 strong component
      case _ algorithm
        (comp_vars, comp_eqns) := getLoopVarsAndEqns(comp_indices, eqn_to_var, mapping, vars, eqns);
        comp := match (comp_vars, comp_eqns)
          case ({var_slice}, {eqn_slice}) guard(not (Equation.isForEquation(Slice.getT(eqn_slice)) or Equation.isAlgorithm(Slice.getT(eqn_slice))))
          algorithm
            // var_slice can be a genuine partial slice (e.g. i_s[{1, 2}]); the bare
            // declared name loses that, so resolve the cref that actually occurs in the
            // equation with the matching size instead (SLICED_COMPONENT.var_cref is
            // documented to carry subscripts, see NBSolve.solveStrongComponent).
            resolved_cref := if Slice.isFull(var_slice) then BVariable.getVarName(Slice.getT(var_slice))
              else Slice.resolveSlicedCref(BVariable.getVarName(Slice.getT(var_slice)), Pointer.access(Slice.getT(eqn_slice)), Slice.size(var_slice, function BVariable.size(resize = false)));
          then createSliceOrSingle(resolved_cref, var_slice, eqn_slice);

          // for equations that are not algebraic loops are caught earlier! Any for equation
          // getting to this point is an actual algebraic loop, unless it is a tuple that
          // assigns a variable to each of its outputs in every iteration
          case (_, {eqn_slice}) guard(not Equation.isForEquation(Slice.getT(eqn_slice)) or Equation.isRecordOrTupleEquation(Slice.getT(eqn_slice)))
          then MULTI_COMPONENT(
            vars    = comp_vars,
            eqn     = eqn_slice,
            status  = NBSolve.Status.UNPROCESSED
          );

          else algorithm
            tearingSet := Tearing.TEARING_SET(
              iteration_vars  = comp_vars,
              residual_eqns   = comp_eqns,
              innerEquations  = listArray({}),
              jac             = NONE());
            for eqn in comp_eqns loop
              Equation.map(Pointer.access(Slice.getT(eqn)), function Initialization.containsHomotopyCall(b = homotopy));
            end for;
          then ALGEBRAIC_LOOP(
            idx     = -1,
            strict  = tearingSet,
            casual  = NONE(),
            linear  = false,
            mixed   = false,
            homotopy = Pointer.access(homotopy),
            status  = NBSolve.Status.IMPLICIT,
            implicitlyCreated = false);
        end match;
      then comp;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR, {getInstanceName() + " failed."});
      then fail();
    end match;
  end createPseudoScalar;

  function createSliceOrSingle
    input ComponentRef cref;
    input Slice<VariablePointer> var_slice;
    input Slice<EquationPointer> eqn_slice;
    output StrongComponent comp;
  algorithm
    if Slice.isFull(var_slice) and Slice.isFull(eqn_slice) and not ComponentRef.hasSubscripts(cref) then
      comp := SINGLE_COMPONENT(
        var       = Slice.getT(var_slice),
        eqn       = Slice.getT(eqn_slice),
        status    = NBSolve.Status.UNPROCESSED);
    else
      comp := SLICED_COMPONENT(
        var_cref  = subscriptConstantDimensions(cref, var_slice, eqn_slice),
        var       = var_slice,
        eqn       = eqn_slice,
        status    = NBSolve.Status.UNPROCESSED);
    end if;
  end createSliceOrSingle;

  function subscriptConstantDimensions
    "subscripts the non-scalar dimensions of the cref in which all elements of the variable slice
    have the same index, e.g. x[$i1].y for the slice {x[1].y[2], x[2].y[2]} -> x[$i1].y[2].
    only for for-equations, an array equation is solved for the whole cref"
    input output ComponentRef cref;
    input Slice<VariablePointer> var_slice;
    input Slice<EquationPointer> eqn_slice;
  protected
    list<Subscript> subs, new_subs = {};
    list<Dimension> dims;
    list<Integer> sizes;
    list<list<Integer>> locations;
    Integer value;
    Boolean changed = false;
  algorithm
    if listEmpty(var_slice.indices) or not Equation.isForEquation(Slice.getT(eqn_slice)) then return; end if;
    subs := ComponentRef.subscriptsAllWithWholeFlat(cref);
    dims := Type.arrayDims(Variable.typeOf(Pointer.access(Slice.getT(var_slice))));
    sizes := list(Dimension.size(dim, true) for dim in dims);
    if List.all(subs, Subscript.isScalar) or List.compareLength(subs, sizes) <> 0 then return; end if;

    // locations with the outermost dimension first
    locations := list(listReverse(Slice.indexToLocation(i, sizes)) for i in var_slice.indices);
    for sub in subs loop
      // the slice of a resizable dimension refers to the analysis size, size one dimensions are kept
      if not Subscript.isScalar(sub) and not Dimension.isResizable(listHead(dims)) and listHead(sizes) > 1 then
        value := listHead(listHead(locations));
        if List.all(locations, function locationHeadEquals(value = value)) then
          sub := Subscript.INDEX(Expression.INTEGER(value + 1));
          changed := true;
        end if;
      end if;
      new_subs := sub :: new_subs;
      dims := listRest(dims);
      sizes := listRest(sizes);
      locations := list(listRest(l) for l in locations);
    end for;

    if changed then
      cref := ComponentRef.mergeSubscripts(listReverse(new_subs), ComponentRef.stripSubscriptsAll(cref), true, true);
    end if;
  end subscriptConstantDimensions;

  function locationHeadEquals
    input list<Integer> location;
    input Integer value;
    output Boolean b = listHead(location) == value;
  end locationHeadEquals;

  // ############################################################
  //                Protected Functions and Types
  // ############################################################

protected
  function getLoopVarsAndEqns
    "adds the equation and matched variable to accumulated lists.
    used to collect algebraic loops.
    ToDo: currently assumes full dependency - update with Slice structures!"
    input list<Integer> comp_indices;
    input array<Integer> eqn_to_var;
    input Adjacency.Mapping mapping;
    input VariablePointers vars;
    input EquationPointers eqns;
    output list<Slice<VariablePointer>> acc_vars = {};
    output list<Slice<EquationPointer>> acc_eqns = {};
  protected
    Integer var_idx, var_arr_idx, var_scal_idx, eqn_arr_idx, eqn_scal_idx;
    list<Integer> idx_lst;
    Pointer<Variable> var;
    Pointer<Equation> eqn;
    Integer len_comps = listLength(comp_indices);
    UnorderedMap<Integer, Slice.IntLst> var_map = UnorderedMap.new<Slice.IntLst>(Util.id, intEq, len_comps);
    UnorderedMap<Integer, Slice.IntLst> eqn_map = UnorderedMap.new<Slice.IntLst>(Util.id, intEq, len_comps);
  algorithm
    // store all component var and eqn indices in maps
    for eqn_idx in comp_indices loop
      var_idx           := eqn_to_var[eqn_idx];
      var_arr_idx       := mapping.var_StA[var_idx];
      eqn_arr_idx       := mapping.eqn_StA[eqn_idx];

      // collect variable and equation slices
      idx_lst := UnorderedMap.getOrDefault(var_arr_idx, var_map, {});
      UnorderedMap.add(var_arr_idx, var_idx :: idx_lst, var_map);
      idx_lst := UnorderedMap.getOrDefault(eqn_arr_idx, eqn_map, {});
      UnorderedMap.add(eqn_arr_idx, eqn_idx :: idx_lst, eqn_map);
    end for;

    // extract variables and equations from maps
    // check if slices are full and reduce them to base 0 indexing
    // sort the index lists so we can compare two equal loops, order doesn't matter for evaluating inside alg. loops
    for tpl in UnorderedMap.toList(var_map) loop
      (var_arr_idx, idx_lst)  := tpl;
      (var_scal_idx, _)       := mapping.var_AtS[var_arr_idx];
      var                     := VariablePointers.getVarAt(vars, var_arr_idx);
      idx_lst                 := if listLength(idx_lst) == BVariable.size(var, true) then {} else list(i - var_scal_idx for i in idx_lst);
      acc_vars                := Slice.SLICE(var, sortAscending(idx_lst)) :: acc_vars;
    end for;
    for tpl in UnorderedMap.toList(eqn_map) loop
      (eqn_arr_idx, idx_lst)  := tpl;
      (eqn_scal_idx, _)       := mapping.eqn_AtS[eqn_arr_idx];
      eqn                     := EquationPointers.getEqnAt(eqns, eqn_arr_idx);
      idx_lst                 := if listLength(idx_lst) == Equation.size(eqn, true) then {} else list(i - eqn_scal_idx for i in idx_lst);
      acc_eqns                := Slice.SLICE(eqn, sortAscending(idx_lst)) :: acc_eqns;
    end for;
  end getLoopVarsAndEqns;

  function sortAscending
    "List.sort(lst, intGt) without the merge sort's allocations"
    input list<Integer> lst;
    output list<Integer> sorted;
  algorithm
    if listEmpty(lst) or listEmpty(listRest(lst)) then
      sorted := lst;
    else
      sorted := arrayList(Array.heapSort(listArray(lst)));
    end if;
  end sortAscending;

  function updateDependencyMap
    input ComponentRef cref                                   "cref representing current equation";
    input UnorderedSet<ComponentRef> dependencies             "the dependency crefs";
    input UnorderedMap<ComponentRef, list<ComponentRef>> map  "unordered map to save the dependencies";
  protected
    Boolean removed;
  algorithm
    removed := UnorderedSet.remove(cref, dependencies)              "remove self dependency";
    UnorderedMap.add(cref, UnorderedSet.toList(dependencies), map)  "update the current value (res/tmp) --> {independent vars}";
    if removed then UnorderedSet.addNew(cref, dependencies); end if "restore dependencies";
  end updateDependencyMap;

  function prepareDependencies
    input output UnorderedSet<ComponentRef> dependencies;
    input UnorderedMap<ComponentRef, list<ComponentRef>> map;
    input JacobianType jacType;
  protected
    function addSubDependencies
      input ComponentRef dep;
      input UnorderedMap<ComponentRef, list<ComponentRef>> map;
      input BVariable.checkVar checkFn;
      input output UnorderedSet<ComponentRef> set;
    algorithm
      // if the dependency is a state add itself, otherwise add the dependencies already saved
      // (those are known to be states). ToDo: avoid this check by adding state self dependency beforehand?
      if BVariable.checkCref(dep, checkFn, sourceInfo()) then
        UnorderedSet.add(dep, set);
      else
        for tmp in UnorderedMap.getSafe(dep, map, sourceInfo()) loop
          UnorderedSet.add(tmp, set);
        end for;
      end if;
    end addSubDependencies;
  algorithm
    dependencies := UnorderedSet.selfMap(dependencies, function ComponentRef.mapExp(func = Expression.replaceResizableParameter));
    dependencies := UnorderedSet.selfMap(dependencies, function ComponentRef.simplifySubscripts(trim = false));
    // replace non derivative dependencies with their previous dependencies
    // (be careful with algebraic loops. this here assumes that cyclic dependencies have already been resolved)
    dependencies := match jacType
      case NBJacobian.JacobianType.ODE
        then UnorderedSet.fold(dependencies, function addSubDependencies(map = map, checkFn = BVariable.isState), UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual));
      // TODO: for optimization these checks / checkFn are not valid yet, add free time
      case NBJacobian.JacobianType.OPT_LFG
        then UnorderedSet.fold(dependencies, function addSubDependencies(map = map, checkFn = BVariable.isStateOrOptimizable), UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual));
      case NBJacobian.JacobianType.OPT_MRF
        then UnorderedSet.fold(dependencies, function addSubDependencies(map = map, checkFn = BVariable.isStateOrOptimizable), UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual));
      case NBJacobian.JacobianType.OPT_R0
        then UnorderedSet.fold(dependencies, function addSubDependencies(map = map, checkFn = BVariable.isStateOrOptimizable), UnorderedSet.new(ComponentRef.hash, ComponentRef.isEqual));
      else dependencies;
    end match;
  end prepareDependencies;

  annotation(__OpenModelica_Interface="nbackend");
end NBStrongComponent;

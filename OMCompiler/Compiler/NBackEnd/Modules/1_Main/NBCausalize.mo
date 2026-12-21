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

encapsulated package NBCausalize
"file:        NBCausalize.mo
 package:     NBCausalize
 description: This file contains the functions which perform the causalization process;
"

public
  import Module = NBModule;

protected
  // OF imports
  import Absyn.Path;

  // NF imports
  import ComponentRef = NFComponentRef;
  import Dimension = NFDimension;
  import Expression = NFExpression;
  import NFFunction.Function;
  import InstNode = NFInstNode.InstNode;
  import Prefixes = NFPrefixes;
  import Subscript = NFSubscript;
  import Type = NFType;
  import TypeCheck = NFTypeCheck;
  import Variable = NFVariable;
  import NFArrayConnections.NameVertexTable;

  // Backend imports
  import Adjacency = NBAdjacency;
  import ASSC = NBASSC;
  import BackendDAE = NBackendDAE;
  import BEquation = NBEquation;
  import Differentiate = NBDifferentiate;
  import NBEquation.{Equation, EquationPointers, EqData, EquationAttributes, Iterator};
  import Matching = NBMatching;
  import Sorting = NBSorting;
  import StrongComponent = NBStrongComponent;
  import BPartition = NBPartition;
  import NBPartition.Partition;
  import BVariable = NBVariable;
  import NBVariable.{VariablePointers, VarData};

  // util imports
  import BackendUtil = NBBackendUtil;
  import Error;
  import ErrorExt;
  import List;
  import StringUtil;

  // ############################################################
  //                      Main Functions
  // ############################################################

public
  function main extends Module.wrapper;
    input BPartition.Kind kind;
  protected
    Module.causalizeInterface func = getModule();
  algorithm
    bdae := match (kind, bdae)
      local
        list<Partition> partitions, clocked, twins;
        VarData varData;
        EqData eqData;

      case (NBPartition.Kind.ODE, BackendDAE.MAIN(ode = partitions, clocked = clocked, varData = varData, eqData = eqData))
        algorithm
          (partitions, varData, eqData) := applyModule(partitions, kind, varData, eqData, bdae.funcMap, func);
          (clocked, varData, eqData) := applyModule(clocked, kind, varData, eqData, bdae.funcMap, func);
          bdae.ode := partitions;
          bdae.clocked := clocked;
          bdae.varData := varData;
          bdae.eqData := eqData;
      then bdae;

      case (_, BackendDAE.MAIN(init = partitions, varData = varData, eqData = eqData)) guard(Partition.kindIsInitial(kind))
        algorithm
          if Flags.isSet(Flags.INITIALIZATION) then
            print(StringUtil.headline_1("Balance Initialization") + "\n");
          end if;
          // init_0 is init with the homotopy calls replaced by their simplified branch
          (partitions, varData, eqData, twins) := applyModule(partitions, kind, varData, eqData, bdae.funcMap, func, Util.getOptionOrDefault(bdae.init_0, {}));
          bdae.init := partitions;
          if isSome(bdae.init_0) then
            bdae.init_0 := SOME(twins);
          end if;
          bdae.varData := varData;
          bdae.eqData := eqData;
      then bdae;

      case (NBPartition.Kind.DAE, BackendDAE.MAIN(dae = SOME(partitions), varData = varData, eqData = eqData))
        algorithm
          (partitions, varData, eqData) := applyModule(partitions, kind, varData, eqData, bdae.funcMap, causalizeDAEMode);
          bdae.dae := SOME(partitions);
          bdae.varData := varData;
          bdae.eqData := eqData;
      then bdae;

      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed with partition type " + Partition.Partition.kindToString(kind) + "!"});
      then fail();
    end match;
  end main;

  function applyModule
    input list<Partition> partitions;
    input BPartition.Kind kind;
    output list<Partition> new_partitions = {};
    input output VarData varData;
    input output EqData eqData;
    input UnorderedMap<Path, Function> funcMap;
    input Module.causalizeInterface func;
    input list<Partition> twins = {} "partitions of nearly the same systems, paired by index";
    output list<Partition> new_twins = {};
  protected
    Partition new_partition;
    list<Partition> paired, unpaired = twins;
    Boolean violated = false "true if any partition violated variability consistency";
  algorithm
    for partition in partitions loop
      (paired, unpaired) := List.splitOnTrue(unpaired, function Partition.hasIndex(index = partition.index));
      (new_partition, varData, eqData, paired) := func(partition, varData, eqData, funcMap, paired);
      new_partitions := if Partition.isEmpty(new_partition) then new_partitions else new_partition :: new_partitions;
      new_twins := List.append_reverse(list(twin for twin guard(not Partition.isEmpty(twin)) in paired), new_twins);
    end for;
    for twin in unpaired loop
      (new_partition, varData, eqData) := func(twin, varData, eqData, funcMap, {});
      new_twins := if Partition.isEmpty(new_partition) then new_twins else new_partition :: new_twins;
    end for;
    new_partitions := listReverse(new_partitions);
    new_twins := listReverse(new_twins);

    if not Partition.kindIsInitial(kind) then
      for partition in new_partitions loop
        violated := checkSystemVariabilities(partition) or violated;
      end for;
      if violated then fail(); end if;
    end if;
  end applyModule;

  function checkSystemVariabilities
    "checks whether variability is valid. Prevents things like `Integer i = time;`"
    input Partition partition;
    output Boolean violated = false;
  protected
    String err;
  algorithm
    if isSome(partition.strongComponents) then
      for scc in Util.getOption(partition.strongComponents) loop
        () := match scc
          local
            Type ty1, ty2;
            TypeCheck.MatchKind kind;

          case StrongComponent.SINGLE_COMPONENT() algorithm
            ty1 := Type.removeSizeOneArraysAndRecords(Variable.typeOf(Pointer.access(scc.var)));
            ty2 := Type.removeSizeOneArraysAndRecords(Equation.getType(Pointer.access(scc.eqn)));
            (_, _, kind) := TypeCheck.matchTypes(ty1, ty2, Expression.fromCref(BVariable.getVarName(scc.var)));

            if kind <> NFTypeCheck.MatchKind.EXACT then
              // The variability of the equation must be greater or equal to that of the variable it solves.
              // See MLS section 3.8 Variability of Expressions
              err := getInstanceName() + " failed. The following strong component has conflicting types: "
                + Type.toString(ty1) + " != " + Type.toString(ty2) + "\n" + StrongComponent.toString(scc);
              if Flags.isSet(Flags.BLT_DUMP) then
                err := err + "\n" + Partition.toString(partition);
              end if;
              Error.addMessage(Error.COMPILER_ERROR, {err});
              violated := true;
            end if;
          then ();
          /* TODO case StrongComponent.MULTI_COMPONENT() */
          else ();
        end match;
      end for;
    end if;
  end checkSystemVariabilities;

  function simple
    input VariablePointers vars;
    input EquationPointers eqns;
    input BPartition.Kind kind;
    input Adjacency.MatrixStrictness st = NBAdjacency.MatrixStrictness.MATCHING;
    input Iterator iter = Iterator.EMPTY();
    output Matching matching;
    output list<StrongComponent> comps;
  protected
    Adjacency.Matrix full, adj;
  algorithm
    // create full matrix
    full := Adjacency.Matrix.createFull(vars, eqns, kind);

    // create solvable adjacency matrix for matching
    adj := Adjacency.Matrix.fullToFinal(full, vars.map, eqns.map, eqns, st, iter);
    matching := Matching.regular(NBMatching.EMPTY_MATCHING, adj);

    // create all occurence adjacency matrix for sorting, upgrading the matching matrix
    adj := Adjacency.Matrix.upgrade(adj, full, vars.map, eqns.map, eqns, NBAdjacency.MatrixStrictness.SORTING);
    comps := Sorting.tarjan(adj, matching, vars, eqns);
  end simple;

  function getModule
    "Returns the module function that was chosen by the user."
    output Module.causalizeInterface func;
  protected
    String flag = Flags.getConfigString(Flags.MATCHING_ALGORITHM);
  algorithm
    func := match flag
      case "PFPlusExt"  then causalizePseudoArray;
      case "pseudo"     then causalizePseudoArray;
      /* ... New causalize modules have to be added here */
      else algorithm
        Error.addMessage(Error.INTERNAL_ERROR,{getInstanceName() + " failed for unknown option: " + flag});
      then fail();
    end match;
  end getModule;

  // ############################################################
  //                Protected Functions and Types
  // ############################################################

protected
  function causalizePseudoArray extends Module.causalizeInterface;
  protected
    BPartition.Kind kind = Partition.getKind(partition);
    VariablePointers variables;
    EquationPointers equations;
    Adjacency.Matrix full, adj_matching, adj_sorting;
    Matching matching;
    list<StrongComponent> comps;
    list<Partition> new_twins = {};
    Boolean changed;
  algorithm
    (variables, equations, full, matching, comps) := match kind
      local
        list<Pointer<Variable>> fixable, unfixable, no_start;
        list<Pointer<Equation>> initials, simulation;
        UnorderedMap<ComponentRef, Integer> vo, vn, eo, en;

      case kind guard(Partition.kindIsInitial(kind)) algorithm
        // compress the arrays to remove gaps
        partition.unknowns   := VariablePointers.compress(partition.unknowns);
        partition.equations  := EquationPointers.compress(partition.equations);

        // split the variables and equations
        (fixable, unfixable)    := List.splitOnTrue(VariablePointers.toList(partition.unknowns), BVariable.isFixable);
        (initials, simulation)  := List.splitOnTrue(EquationPointers.toList(partition.equations), Equation.isInitial);

        // create full matrix
        full := Adjacency.Matrix.createFull(partition.unknowns, partition.equations, kind);

        // do not resolve potential singular partitions in Phase I or II! -> regular matching
        // #################################################
        // Phase I: match simulation equations <-> unfixable vars
        // #################################################
        vn := UnorderedMap.subMap(partition.unknowns.map, list(BVariable.getVarName(var) for var in unfixable));
        en := UnorderedMap.subMap(partition.equations.map, list(Equation.getEqnName(eqn) for eqn in simulation));
        adj_matching := Adjacency.Matrix.fullToFinal(full, vn, en, partition.equations, NBAdjacency.MatrixStrictness.MATCHING);
        matching := Matching.regular(NBMatching.EMPTY_MATCHING, adj_matching, true, true);

        // #################################################
        // Phase II: match all equations <-> unfixables
        // #################################################
        vo := vn;
        eo := en;
        vn := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
        en := UnorderedMap.subMap(partition.equations.map, list(Equation.getEqnName(eqn) for eqn in initials));
        (adj_matching, full) := Adjacency.Matrix.expand(adj_matching, full, vo, vn, eo, en, partition.unknowns, partition.equations, Partition.getKind(partition));
        matching := Matching.regular(matching, adj_matching, true, true, false);

        // #################################################
        // Phase III: match all equations <-> all vars
        // fixable vars without start value first, matched vars stay matched,
        // so the ones that are left over to be fixed have a start value if possible
        // #################################################
        (fixable, no_start) := List.splitOnTrue(fixable, BVariable.hasStartAttr);
        vo := UnorderedMap.merge(vo, vn, sourceInfo());
        eo := UnorderedMap.merge(eo, en, sourceInfo());
        en := UnorderedMap.new<Integer>(ComponentRef.hash, ComponentRef.isEqual);
        if not listEmpty(no_start) then
          vn := UnorderedMap.subMap(partition.unknowns.map, list(BVariable.getVarName(var) for var in no_start));
          (adj_matching, full) := Adjacency.Matrix.expand(adj_matching, full, vo, vn, eo, en, partition.unknowns, partition.equations, Partition.getKind(partition));
          matching := Matching.regular(matching, adj_matching, true, true, false);
          vo := UnorderedMap.merge(vo, vn, sourceInfo());
        end if;
        vn := UnorderedMap.subMap(partition.unknowns.map, list(BVariable.getVarName(var) for var in fixable));
        (adj_matching, full) := Adjacency.Matrix.expand(adj_matching, full, vo, vn, eo, en, partition.unknowns, partition.equations, Partition.getKind(partition));
        (matching, adj_matching, full, variables, equations, varData, eqData) := Matching.singular(matching, adj_matching, full, partition.unknowns, partition.equations, funcMap, varData, eqData, kind, false, false);

        // create all occurence adjacency matrix for sorting, upgrading the matching matrix
        adj_sorting := Adjacency.Matrix.upgrade(adj_matching, full, variables.map, equations.map, equations, NBAdjacency.MatrixStrictness.SORTING);
        comps := Sorting.tarjan(adj_sorting, matching, variables, equations);
      then (variables, equations, full, matching, comps);

      else algorithm
        // compress the arrays to remove gaps
        variables := VariablePointers.compress(partition.unknowns);
        equations := EquationPointers.compress(partition.equations);

        // create full matrix
        full := Adjacency.Matrix.createFull(variables, equations, kind);

        // create solvable adjacency matrix for matching
        adj_matching := Adjacency.Matrix.fullToFinal(full, variables.map, equations.map, equations, NBAdjacency.MatrixStrictness.MATCHING);

        // make analytical singularities of linear integer cycles structural
        if not Flags.getConfigBool(Flags.NO_ASSC) and (kind == NBPartition.Kind.ODE or kind == NBPartition.Kind.DAE) then
          (equations, eqData, changed) := ASSC.resolveCyclicCores(equations, variables, eqData, adj_matching);
          if changed then
            full := Adjacency.Matrix.createFull(variables, equations, kind);
            adj_matching := Adjacency.Matrix.fullToFinal(full, variables.map, equations.map, equations, NBAdjacency.MatrixStrictness.MATCHING);
          end if;
        end if;

        // perform matching
        (matching, adj_matching, full, variables, equations, varData, eqData) := Matching.singular(NBMatching.EMPTY_MATCHING, adj_matching, full, variables, equations, funcMap, varData, eqData, kind, false);

        // create all occurence adjacency matrix for sorting, upgrading the matching matrix
        adj_sorting := Adjacency.Matrix.upgrade(adj_matching, full, variables.map, equations.map, equations, NBAdjacency.MatrixStrictness.SORTING);
        comps := Sorting.tarjan(adj_sorting, matching, variables, equations);
      then (variables, equations, full, matching, comps);
    end match;

    partition.unknowns := variables;
    partition.equations := equations;
    partition.adjacencyMatrix := SOME(full);
    partition.matching := SOME(matching);
    partition.strongComponents := SOME(listArray(comps));

    for twin in twins loop
      (twin, varData, eqData) := causalizeTwin(twin, partition, adj_matching, adj_sorting, funcMap, varData, eqData);
      new_twins := twin :: new_twins;
    end for;
    twins := listReverse(new_twins);
  end causalizePseudoArray;

  function causalizeTwin
    "causalizes the twin from the seed and falls back to causalizing it from
    scratch if that fails. The seed's matching was not built by the three
    matching phases and can leave a variable that is not fixable unmatched
    in the balancing of the initialization."
    input output Partition twin;
    input Partition seed;
    input Adjacency.Matrix seed_matching;
    input Adjacency.Matrix seed_sorting;
    input UnorderedMap<Path, Function> funcMap;
    input output VarData varData;
    input output EqData eqData;
  protected
    list<Partition> no_twins;
  algorithm
    ErrorExt.setCheckpoint("NBCausalize.causalizeTwin");
    try
      (twin, varData, eqData) := causalizeTwinSeeded(twin, seed, seed_matching, seed_sorting, funcMap, varData, eqData);
      ErrorExt.delCheckpoint("NBCausalize.causalizeTwin");
    else
      ErrorExt.rollBack("NBCausalize.causalizeTwin");
      (twin, varData, eqData, no_twins) := causalizePseudoArray(twin, varData, eqData, funcMap, {});
    end try;
  end causalizeTwin;

  function causalizeTwinSeeded
    "causalizes a partition over the same variables as the causalized seed and
    nearly the same equations: the rows of equal equations are taken from the
    seed's matrices and its matching is the starting point"
    input output Partition twin;
    input Partition seed;
    input Adjacency.Matrix seed_matching;
    input Adjacency.Matrix seed_sorting;
    input UnorderedMap<Path, Function> funcMap;
    input output VarData varData;
    input output EqData eqData;
  protected
    BPartition.Kind kind = Partition.getKind(twin);
    VariablePointers variables;
    EquationPointers equations;
    Adjacency.Matrix full, balanced, adj_matching, adj_sorting;
    Matching matching;
    array<Integer> seed_index;
    list<StrongComponent> comps;
  algorithm
    twin.unknowns  := VariablePointers.compress(twin.unknowns);
    twin.equations := EquationPointers.compress(twin.equations);
    full := Adjacency.Matrix.createFull(twin.unknowns, twin.equations, kind);
    seed_index := Adjacency.Matrix.equalRows(seed.equations, seed.unknowns, twin.equations, twin.unknowns);
    adj_matching := Adjacency.Matrix.upgradeFrom(NBAdjacency.Matrix.EMPTY(NBAdjacency.MatrixStrictness.FULL), full, twin.unknowns.map, twin.equations.map, twin.equations, NBAdjacency.MatrixStrictness.MATCHING, seed_matching, seed_index);
    matching := Matching.fromSeed(seed, adj_matching, twin.unknowns, twin.equations);
    (matching, adj_matching, balanced, variables, equations, varData, eqData) := Matching.singular(matching, adj_matching, full, twin.unknowns, twin.equations, funcMap, varData, eqData, kind, false, false);
    if referenceEq(balanced, full) then
      adj_sorting := Adjacency.Matrix.upgradeFrom(adj_matching, full, variables.map, equations.map, equations, NBAdjacency.MatrixStrictness.SORTING, seed_sorting, seed_index);
    else
      full := balanced;
      adj_sorting := Adjacency.Matrix.upgrade(adj_matching, full, variables.map, equations.map, equations, NBAdjacency.MatrixStrictness.SORTING);
    end if;
    comps := Sorting.tarjan(adj_sorting, matching, variables, equations);

    twin.unknowns := variables;
    twin.equations := equations;
    twin.adjacencyMatrix := SOME(full);
    twin.matching := SOME(matching);
    twin.strongComponents := SOME(listArray(comps));
  end causalizeTwinSeeded;

  function causalizeDAEMode extends Module.causalizeInterface;
  algorithm
    // nothing to do?
  end causalizeDAEMode;

  annotation(__OpenModelica_Interface="nbackend");
end NBCausalize;
